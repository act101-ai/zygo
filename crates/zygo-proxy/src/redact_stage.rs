//! Stage 6 (§7.3): the redaction passes (§16). Secret pass, then content pass; the last stage before the body leaves.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use http::StatusCode;
use serde_json::Value;
use zygo_config::Dialect;
#[cfg(feature = "test-hooks")]
use zygo_redact::content::filter_with_trie;
use zygo_redact::content::{admits, filter, Layout, Shape};
use zygo_redact::learn::{FrictionEvent, FrictionKind, EPISODE_WINDOW_SECS};
use zygo_redact::secret::{redact, redact_after_wait, RedactError};
use zygo_redact::DeadlinePolicy;

use crate::errors::ZygoError;
use crate::pipeline::{RequestCtx, Stage};
use crate::session::SessionState;

/// Deadlines of the two passes (§16.1: 200 ms + 50 ms/MiB; §16.2: 200 ms).
#[derive(Clone)]
pub struct RedactLimits {
    pub secret: DeadlinePolicy,
    pub content_budget: Duration,
    /// The next run of the pass it names panics once, while holding its cache lock; the other pass leaves it alone.
    #[cfg(feature = "test-hooks")]
    pub panic_once: Option<RedactPass>,
    /// Added to the measured lock wait of both passes (default zero): a deterministic over-long wait.
    #[cfg(feature = "test-hooks")]
    pub extra_wait: Duration,
    /// Test hook: custom classifier trie for the content pass (stand-in for built-in word list).
    #[cfg(feature = "test-hooks")]
    pub content_trie: Option<&'static zygo_redact::content::Trie>,
}

impl std::fmt::Debug for RedactLimits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("RedactLimits");
        d.field("secret", &self.secret).field("content_budget", &self.content_budget);
        #[cfg(feature = "test-hooks")]
        {
            d.field("panic_once", &self.panic_once).field("extra_wait", &self.extra_wait).field("content_trie", &self.content_trie.map(|_| "<Trie>"));
        }
        d.finish()
    }
}

impl Default for RedactLimits {
    fn default() -> Self {
        RedactLimits {
            secret: DeadlinePolicy::default(),
            content_budget: Duration::from_millis(200),
            #[cfg(feature = "test-hooks")]
            panic_once: None,
            #[cfg(feature = "test-hooks")]
            extra_wait: Duration::ZERO,
            #[cfg(feature = "test-hooks")]
            content_trie: None,
        }
    }
}

#[cfg(feature = "test-hooks")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedactPass {
    Secret,
    Content,
}

pub struct RedactStage {
    limits: RedactLimits,
    #[cfg(feature = "test-hooks")]
    panic_once: Mutex<Option<RedactPass>>,
}

impl RedactStage {
    pub fn new() -> RedactStage {
        RedactStage {
            limits: RedactLimits::default(),
            #[cfg(feature = "test-hooks")]
            panic_once: Mutex::new(None),
        }
    }

    #[cfg(feature = "test-hooks")]
    pub fn with_limits(l: RedactLimits) -> RedactStage {
        RedactStage { panic_once: Mutex::new(l.panic_once), limits: l }
    }

    /// The test-only addition to the lock wait; zero in a build without test hooks.
    fn extra_wait(&self) -> Duration {
        #[cfg(feature = "test-hooks")]
        return self.limits.extra_wait;
        #[cfg(not(feature = "test-hooks"))]
        Duration::ZERO
    }

    /// Panics once when the hook names `pass`; the other pass leaves it alone.
    #[cfg(feature = "test-hooks")]
    fn hook(&self, pass: RedactPass) {
        let mut g = lock(&self.panic_once);
        if *g == Some(pass) {
            *g = None;
            panic!("redaction test hook");
        }
    }
}

/// A cache holds plain entries: a lock poisoned by a panic is used again.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `text` through the session's secret pass under `policy`; `None` on a `block` match, a timeout or a panic. The usage
/// row's model name (`forward::row_name`, request path); it waits for the cache lock as stage 6 does.
pub(crate) fn secret_pass(s: &SessionState, text: &str, policy: &DeadlinePolicy) -> Option<String> {
    let mut v = Value::String(text.to_string());
    let r = catch_unwind(AssertUnwindSafe(|| {
        let mut cache = lock(&s.redaction.secret_cache);
        redact(&mut v, &s.redaction.compiled, &mut cache, policy)
    }));
    match (r, v) {
        (Ok(Ok(_)), Value::String(t)) => Some(t),
        _ => None,
    }
}

/// `secret_pass` for the usage writer (FIX-10 round 2 M2): the session's cache lock is tried, not waited on, for at
/// most `policy.budget` of `text`; the wait comes off the pass's budget. `None` when the lock stays held past that
/// bound, and on a `block` match, a timeout or a panic (fail closed).
pub(crate) fn secret_pass_bounded(s: &SessionState, text: &str, policy: &DeadlinePolicy) -> Option<String> {
    let t0 = Instant::now();
    let bound = policy.budget(text.len() as u64);
    let mut v = Value::String(text.to_string());
    let r = catch_unwind(AssertUnwindSafe(|| {
        let mut cache = loop {
            match s.redaction.secret_cache.try_lock() {
                Ok(g) => break g,
                Err(TryLockError::Poisoned(e)) => break e.into_inner(),
                Err(TryLockError::WouldBlock) if t0.elapsed() < bound => std::thread::sleep(Duration::from_millis(1)),
                Err(TryLockError::WouldBlock) => return None,
            }
        };
        Some(redact_after_wait(&mut v, &s.redaction.compiled, &mut cache, policy, t0.elapsed()))
    }));
    match (r, v) {
        (Ok(Some(Ok(_))), Value::String(t)) => Some(t),
        _ => None,
    }
}

fn unavailable(m: &'static str) -> ZygoError {
    ZygoError::new(StatusCode::SERVICE_UNAVAILABLE, "zygo_redaction_unavailable", m)
}

/// Adds `found` to `into` per id, `u64` → `u32` saturating.
fn add_counts(into: &mut BTreeMap<String, u32>, found: &BTreeMap<String, u64>) {
    for (id, n) in found {
        let e = into.entry(id.clone()).or_insert(0);
        *e = e.saturating_add(u32::try_from(*n).unwrap_or(u32::MAX));
    }
}

impl Default for RedactStage {
    fn default() -> Self {
        RedactStage::new()
    }
}

impl Stage for RedactStage {
    fn on_request(&self, ctx: &mut RequestCtx) -> Result<(), ZygoError> {
        let features = ctx.session.features();
        if features.redaction.secrets {
            let t0 = Instant::now();
            // The payload of a panic is dropped (C3).
            let r = catch_unwind(AssertUnwindSafe(|| {
                let red = &ctx.session.redaction;
                let mut cache = lock(&red.secret_cache);
                let waited = t0.elapsed() + self.extra_wait();
                #[cfg(feature = "test-hooks")]
                self.hook(RedactPass::Secret);
                // The lock wait comes off the whole budget (§16.1, C5).
                redact_after_wait(&mut ctx.body, &red.compiled, &mut cache, &self.limits.secret, waited)
            }));
            match r {
                Ok(Ok(f)) => {
                    add_counts(&mut ctx.redactions, &f.counts);
                    ctx.changed |= f.changed;
                    ctx.redacted |= !f.counts.is_empty();
                }
                Ok(Err(RedactError::Blocked { ids })) => {
                    for id in &ids {
                        ctx.redactions.insert(id.clone(), 1);
                    }
                    return Err(ZygoError::new(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "zygo_redaction_block",
                        format!("blocked by redaction pattern: {}", ids.join(", ")),
                    ));
                }
                Ok(Err(RedactError::Timeout)) => return Err(unavailable("redaction did not finish in time")),
                Err(_) => return Err(unavailable("redaction failed")),
            }
        }
        // An absent class admits; a header that is not UTF-8 is a class that is not admitted.
        let class = ctx.session.agent.spec().request_class_header.and_then(|h| ctx.headers.get(h)).map(|v| v.to_str().unwrap_or(""));
        if features.redaction.content && admits(class) {
            let t0 = Instant::now();
            let layout = if ctx.dialect == Dialect::Openai { Layout::Input } else { Layout::Messages };
            let r = catch_unwind(AssertUnwindSafe(|| {
                let red = &ctx.session.redaction;
                let mut cache = lock(&red.content_cache);
                let waited = t0.elapsed() + self.extra_wait();
                #[cfg(feature = "test-hooks")]
                self.hook(RedactPass::Content);
                let shape = Shape { layout, agent: ctx.session.agent };
                let budget = self.limits.content_budget.saturating_sub(waited);
                #[cfg(feature = "test-hooks")]
                if let Some(trie) = self.limits.content_trie {
                    return filter_with_trie(&mut ctx.body, shape, &red.compiled, &mut cache, budget, trie);
                }
                filter(&mut ctx.body, shape, &red.compiled, &mut cache, budget)
            }));
            match r {
                Ok(f) => {
                    add_counts(&mut ctx.redactions, &f.counts);
                    ctx.changed |= f.changed;
                    // A timeout redacts nothing.
                    ctx.redacted |= f.counts.keys().any(|id| id != "content_timeout");
                    if f.changed && !f.matched_tokens.is_empty() && ctx.session.learn_capture() {
                        record_content_redactions(ctx, &f.matched_tokens, &self.limits.secret);
                    }
                }
                Err(_) => return Err(unavailable("redaction failed")),
            }
        }
        Ok(())
    }
}

/// Records secret-cleared `content_redaction` friction events when `learn.capture` is on.
///
/// Fails closed on secret persistence (via `LearnStore::append_redacted`) and fail-open on proxy request handling.
fn record_content_redactions(ctx: &RequestCtx, matched: &BTreeMap<String, BTreeSet<String>>, secret_policy: &DeadlinePolicy) {
    let Some(store) = ctx.session.learn_store() else {
        return;
    };
    let now = ctx.session.utc_timestamp();
    let active_episode =
        ctx.session.active_episode() || body_has_active_episode(&ctx.body) || store.has_recent_episode(&ctx.session.id, now, EPISODE_WINDOW_SECS);
    for (category, tokens) in matched {
        for token in tokens {
            let ev = FrictionEvent {
                ts: now,
                session: ctx.session.id.clone(),
                repo: ctx.session.repo.clone(),
                kind: FrictionKind::ContentRedaction { category: category.clone(), token: token.clone(), active_episode },
            };
            let _ = store.append_redacted(&ev, &ctx.session.redaction.compiled, secret_policy);
        }
    }
}

/// Checks trailing request messages/items for an active guard refusal, hook feedback, error streak, or repeated tool call.
fn body_has_active_episode(body: &Value) -> bool {
    const TAIL_ITEMS: usize = 8;
    let mut error_results = 0usize;
    let mut last_call: Option<(String, String)> = None;

    if let Some(messages) = body.get("messages").and_then(Value::as_array) {
        let start = messages.len().saturating_sub(TAIL_ITEMS);
        for msg in &messages[start..] {
            match msg.get("content") {
                Some(Value::String(t)) => {
                    if (t.starts_with("Stop hook feedback:") || t.starts_with("SubagentStop hook feedback:")) && t.contains("zygo:") {
                        return true;
                    }
                }
                Some(Value::Array(blocks)) => {
                    for b in blocks {
                        match b.get("type").and_then(Value::as_str) {
                            Some("tool_result") => {
                                let is_err = b.get("is_error").and_then(Value::as_bool) == Some(true);
                                let txt = block_text(b.get("content"));
                                if is_err && txt.contains("zygo:") {
                                    return true;
                                }
                                if is_err {
                                    error_results += 1;
                                }
                            }
                            Some("text") => {
                                if let Some(t) = b.get("text").and_then(Value::as_str)
                                    && (t.starts_with("Stop hook feedback:") || t.starts_with("SubagentStop hook feedback:"))
                                    && t.contains("zygo:")
                                {
                                    return true;
                                }
                            }
                            Some("tool_use") => {
                                let name = b.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
                                let input = b.get("input").map(Value::to_string).unwrap_or_default();
                                if !name.is_empty() && last_call.as_ref() == Some(&(name.clone(), input.clone())) {
                                    return true;
                                }
                                last_call = Some((name, input));
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if let Some(items) = body.get("input").and_then(Value::as_array) {
        let start = items.len().saturating_sub(TAIL_ITEMS);
        for it in &items[start..] {
            match it.get("type").and_then(Value::as_str) {
                Some("function_call_output") => {
                    let out = it.get("output").and_then(Value::as_str).unwrap_or_default();
                    if out.contains("zygo:") {
                        return true;
                    }
                }
                Some("function_call") => {
                    let name = it.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
                    let args = it.get("arguments").and_then(Value::as_str).unwrap_or_default().to_string();
                    if !name.is_empty() && last_call.as_ref() == Some(&(name.clone(), args.clone())) {
                        return true;
                    }
                    last_call = Some((name, args));
                }
                _ => {}
            }
        }
    }

    error_results >= 2
}

fn block_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items.iter().filter_map(|x| x.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] // reading 4: u64 → u32 saturating, per value and per sum
    fn add_counts_saturates() {
        let m = |v: &[(&str, u64)]| v.iter().map(|(k, n)| (k.to_string(), *n)).collect::<BTreeMap<String, u64>>();
        let mut into = BTreeMap::from([("c".to_string(), u32::MAX - 1), ("d".to_string(), 2)]);
        add_counts(&mut into, &m(&[("a", u64::MAX), ("b", u64::from(u32::MAX) + 1), ("c", 5), ("d", 3)]));
        let want = BTreeMap::from([("a".to_string(), u32::MAX), ("b".to_string(), u32::MAX), ("c".to_string(), u32::MAX), ("d".to_string(), 5)]);
        assert_eq!(into, want);
    }
}
