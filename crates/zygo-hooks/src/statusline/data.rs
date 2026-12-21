//! The data of the status line HUD (H§7): bounded stdin (AU24), the cache `statusline.json` version 2 with its lease
//! `statusline.lock` (AU4, H§7.7), the three workers under the deadline, and the failure display inputs (AU20).
//!
//! This module reads no process environment: each value comes in through `env`, `paths` and `stdin`. The exceptions
//! are the hook's own working directory, the last source of the git directory (H§7.1), and the terminal probe of the
//! width W, read only when the session has plugins (the width of a segment call, `plugins::apply`).

use std::ffi::OsString;
use std::io::{Read, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zygo_config::{Catalog, ModelRow, ProviderKind};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Dialect;
use zygo_proxy::client::{known_kind, ClientError, LaunchMode, SessionClient, SessionStatus, WindowArg};
use zygo_proxy::forward::strip_1m;
use zygo_proxy::kind::claude::CredentialType;
use zygo_proxy::session::MODEL_NAME_MAX;
use zygo_proxy::window::context_window;
use zygo_usage::Store;
use zygo_work::plan::{root_of, roots_of, select_in, Outcome as Selection, Picks, BUDGET};
use zygo_work::repo::{hud_git, HudGit};

use super::render::{display_model, ClientUpdate, HudData, Outcome, Quota};
use super::width::{status_width, terminal_width, tty_columns};
use zygo_core::overrides::Overrides;

/// The cache file in the session directory (H§7.7).
pub const CACHE_FILE: &str = "statusline.json";
/// The lease file in the session directory (H§7.7).
pub const LOCK_FILE: &str = "statusline.lock";
/// The last logged width source and width, in the session directory (`log_width`).
pub const WIDTH_FILE: &str = "statusline.width";

/// The cache format; a file with another `v` counts as no cache.
const VERSION: u32 = 2;
/// Stdin kept for the parse (AU24).
const STDIN_CAP: usize = 64 * 1024;
/// The longest wait for the stdin value (AU24).
const STDIN_WAIT: Duration = Duration::from_millis(200);
/// A part is due when it is this old (AU4).
const REFRESH_SECS: u64 = 30;
/// Status data older than this is stale; up to this age the fetch cap follows the last latency (AU4, AU20).
const STALE_SECS: u64 = 90;
/// The earliest next status fetch after `offline` or `suspended`, and after `ended` (AU20).
const RETRY_SECS: u64 = 30;
const ENDED_RETRY_SECS: u64 = 300;
/// `retry_after` of the lease: longer than the 3 s run (H§7.7).
const LOCK_RETRY_AFTER: u64 = 5;
/// The git worker's budget (AU6), and the time the hook waits past it for the worker's answer.
const GIT_BUDGET: Duration = Duration::from_millis(400);
const GIT_GRACE: Duration = Duration::from_millis(300);
/// The cap of the trimmed query (H§7.4).
const TRIM_CAP: Duration = Duration::from_secs(1);
/// The workers end this long before the deadline: time for the cache write and the print.
const WRITE_RESERVE: Duration = Duration::from_millis(50);
/// A leftover temp file older than this is removed after a cache write (H§7.7).
const TMP_MAX_AGE: Duration = Duration::from_secs(60);

// ---- cache (H§7.7) ----

/// `statusline.json`: `{v: 2, at, outcome, retry_at, latency_ms, status: {at, …}, git: {at, cwd, …}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Cache {
    v: u32,
    /// Unix seconds of the write.
    #[serde(default)]
    at: u64,
    /// The result of the last status fetch (AU20).
    #[serde(default)]
    outcome: Outcome,
    /// The earliest next status fetch, Unix seconds; 0 after a success.
    #[serde(default)]
    retry_at: u64,
    /// The time of the last successful status fetch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    latency_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    status: Option<StatusPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    git: Option<GitPart>,
}

impl Default for Cache {
    fn default() -> Self {
        Cache { v: VERSION, at: 0, outcome: Outcome::Ok, retry_at: 0, latency_ms: None, status: None, git: None }
    }
}

/// What the proxy-derived segments render, and no more (H-C4): no named window field of the status reply.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct StatusPart {
    /// Unix seconds of the fetch.
    at: u64,
    /// The display name: the served model without a leading `claude-` (AU10).
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    profile: Option<String>,
    /// The fallback of `ZYGO_WORK` (AU11).
    #[serde(skip_serializing_if = "Option::is_none")]
    work: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    used: Option<u64>,
    /// The number printed after `/`.
    #[serde(skip_serializing_if = "Option::is_none")]
    window: Option<u64>,
    /// The bar denominator D (AU17); present only with a known window.
    #[serde(skip_serializing_if = "Option::is_none")]
    denominator: Option<u64>,
    /// The threshold value: a number that is below the window, or `off` (AU28).
    #[serde(skip_serializing_if = "Option::is_none")]
    threshold: Option<WindowArg>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tokens_in: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tokens_out: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    spend_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    spend_notional: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    requests_total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    requests_priced: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cache_read_share: Option<f64>,
    /// `mode = login` (A§5.4); the cache key keeps its old name, so a cache of an older zygo reads the same.
    #[serde(rename = "passthrough", skip_serializing_if = "Option::is_none")]
    login: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    team_session: Option<bool>,
    /// The main role's provider and its kind (A§5.8).
    #[serde(skip_serializing_if = "Option::is_none")]
    main_provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "known_kind")]
    main_provider_kind: Option<ProviderKind>,
    /// The `codex` seven-day used percent and its reset (quota HUD design Q§5.3); the payload's values never come here.
    #[serde(skip_serializing_if = "Option::is_none")]
    quota_used_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    quota_resets_at: Option<u64>,
}

impl StatusPart {
    fn of(s: &SessionStatus, now: u64) -> StatusPart {
        let window = s.context_window;
        let denominator = window.filter(|w| *w > 0).map(|w| s.effective_window.filter(|e| *e > 0 && *e < w).unwrap_or(w));
        let threshold = if s.compact == Some(WindowArg::Off) {
            Some(WindowArg::Off)
        } else {
            s.threshold.zip(window).filter(|(t, w)| t < w).map(|(t, _)| WindowArg::Tokens(t))
        };
        let model = s.model.as_deref().map(display_model).filter(|m| !m.is_empty());
        StatusPart {
            at: now,
            model: model.map(str::to_string),
            profile: s.profile.clone(),
            work: s.work.clone(),
            used: s.used_context,
            window,
            denominator,
            threshold,
            tokens_in: s.tokens_in,
            tokens_out: s.tokens_out,
            spend_usd: s.spend_usd,
            spend_notional: s.spend_notional,
            requests_total: s.requests_total,
            requests_priced: s.requests_priced,
            cache_read_share: s.cache_read_share,
            login: s.mode.map(|m| m == LaunchMode::Login),
            team_session: s.team_session,
            main_provider: s.main_provider.clone(),
            main_provider_kind: s.main_provider_kind,
            quota_used_percent: s.quota_used_percent,
            quota_resets_at: s.quota_resets_at,
        }
    }

    /// The status data in the form that `render` takes. The render removes one leading `claude-` from `model`, so a
    /// display name that starts with it gets one more.
    fn to_status(&self) -> SessionStatus {
        let model = self.model.as_ref().map(|m| if m.starts_with("claude-") { format!("claude-{m}") } else { m.clone() });
        SessionStatus {
            profile: self.profile.clone(),
            work: self.work.clone(),
            used_context: self.used,
            effective_window: self.denominator,
            compact: (self.threshold == Some(WindowArg::Off)).then_some(WindowArg::Off),
            cache_read_share: self.cache_read_share,
            model,
            context_window: self.window,
            threshold: match self.threshold {
                Some(WindowArg::Tokens(n)) => Some(n),
                _ => None,
            },
            tokens_in: self.tokens_in,
            tokens_out: self.tokens_out,
            spend_usd: self.spend_usd,
            spend_notional: self.spend_notional,
            requests_total: self.requests_total,
            requests_priced: self.requests_priced,
            mode: self.login.map(|p| if p { LaunchMode::Login } else { LaunchMode::Key }),
            team_session: self.team_session,
            main_provider: self.main_provider.clone(),
            main_provider_kind: self.main_provider_kind,
            quota_used_percent: self.quota_used_percent,
            quota_resets_at: self.quota_resets_at,
            ..Default::default()
        }
    }
}

/// The git part. A failed try has `at`, `cwd` and no data, so it renders no git segment and is not due for 30 s.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct GitPart {
    at: u64,
    /// The stdin cwd of the try; data of another cwd is never rendered (H§7.7, M3).
    cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ahead: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    behind: Option<u32>,
    /// The cwd is in a linked worktree (OP9).
    linked: bool,
    /// The final directory name of the worktree's top-level path.
    #[serde(skip_serializing_if = "Option::is_none")]
    worktree: Option<String>,
    /// The canonical common git folder (`HudGit.common_dir`); the plan root is its parent when its final name is
    /// `.git` (SL§6.6). None in a part of an older zygo and for a path that is not UTF-8.
    #[serde(skip_serializing_if = "Option::is_none")]
    common_dir: Option<String>,
    /// The canonical top folder of the worktree (`HudGit.top`): the first plan root (SL§6.6). None in a part of an
    /// older zygo and for a path that is not UTF-8.
    #[serde(skip_serializing_if = "Option::is_none")]
    top: Option<String>,
}

impl GitPart {
    fn of(now: u64, cwd: &str, found: Option<HudGit>) -> GitPart {
        let Some(g) = found else { return GitPart { at: now, cwd: cwd.to_string(), ..Default::default() } };
        GitPart {
            at: now,
            cwd: cwd.to_string(),
            linked: g.git_dir != g.common_dir,
            worktree: g.top.file_name().map(|n| n.to_string_lossy().into_owned()),
            common_dir: g.common_dir.to_str().map(str::to_string),
            top: g.top.to_str().map(str::to_string),
            branch: g.branch,
            ahead: g.ahead,
            behind: g.behind,
        }
    }
}

fn load_cache(path: &Path) -> Option<Cache> {
    let cache: Cache = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    (cache.v == VERSION).then_some(cache)
}

/// A part with this `at` is due: missing, in the future, or 30 s old or more.
fn part_due(at: Option<u64>, now: u64) -> bool {
    at.is_none_or(|at| at > now || now - at >= REFRESH_SECS)
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// `bytes` to a unique temp file next to `target` (`<name>.<pid>.<n>.tmp`, mode 0600 on unix), then a rename over
/// `target`. A failed write leaves no temp file and is ignored (C6).
pub(super) fn write_atomic(target: &Path, bytes: &[u8]) {
    let Some(name) = target.file_name() else { return };
    let mut tmp_name = name.to_os_string();
    tmp_name.push(format!(".{}.{}.tmp", std::process::id(), TMP_SEQ.fetch_add(1, Ordering::Relaxed)));
    let tmp = target.with_file_name(tmp_name);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let done = o.open(&tmp).and_then(|mut f| f.write_all(bytes)).and_then(|()| std::fs::rename(&tmp, target));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Removes `statusline-*.tmp`, `statusline.json.*.tmp` and `statusline.line2-runs.*.tmp` (the SL-PS2 run count)
/// files older than 60 s (H§7.7).
fn sweep_tmp(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(name) = name.to_str() else { continue };
        let ours = ["statusline-", "statusline.json.", "statusline.line2-runs."].iter().any(|p| name.starts_with(p));
        if !(name.ends_with(".tmp") && ours) {
            continue;
        }
        let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|m| m.elapsed().is_ok_and(|age| age > TMP_MAX_AGE));
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

// ---- lease (H§7.7) ----

#[derive(Serialize, Deserialize)]
struct LockBody {
    tried_at: u64,
    retry_after: u64,
}

/// The lease of one run; the drop removes the lock file.
struct Lease {
    path: PathBuf,
}

impl Lease {
    /// Creates `statusline.lock` with `create_new`. A lock that a dead run left (older than its `retry_after`) is
    /// removed and taken once. `None` when another run holds the lock or the file cannot be created.
    fn take(dir: &Path, now: u64) -> Option<Lease> {
        let path = dir.join(LOCK_FILE);
        let body = serde_json::to_vec(&LockBody { tried_at: now, retry_after: LOCK_RETRY_AFTER }).ok()?;
        for second_try in [false, true] {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut f) => {
                    let _ = f.write_all(&body);
                    return Some(Lease { path });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && !second_try && lock_is_dead(&path, now) => {
                    let _ = std::fs::remove_file(&path);
                }
                Err(_) => return None,
            }
        }
        None
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// A lock older than its `retry_after` (at most 60 s), or with a `tried_at` further in the future than that. A lock
/// with no readable body (its holder has not written it yet) is dead when the file is older than 5 s.
fn lock_is_dead(path: &Path, now: u64) -> bool {
    let body: Option<LockBody> = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok());
    match body {
        Some(b) => {
            let after = b.retry_after.min(60);
            b.tried_at > now.saturating_add(after) || now.saturating_sub(b.tried_at) > after
        }
        None => {
            std::fs::metadata(path).and_then(|m| m.modified()).is_ok_and(|m| m.elapsed().is_ok_and(|age| age > Duration::from_secs(LOCK_RETRY_AFTER)))
        }
    }
}

// ---- stdin (AU24, H§7.1) ----

enum Parsed {
    Complete(Value),
    Incomplete,
    Invalid,
}

/// The first JSON value of `buf`.
fn first_value(buf: &[u8]) -> Parsed {
    match serde_json::Deserializer::from_slice(buf).into_iter::<Value>().next() {
        Some(Ok(v)) => Parsed::Complete(v),
        Some(Err(e)) if e.is_eof() => Parsed::Incomplete,
        None => Parsed::Incomplete,
        Some(Err(_)) => Parsed::Invalid,
    }
}

/// The stdin object: parsed as soon as the value is complete, or at 64 KiB, end of file or `wait`, whichever comes
/// first. A detached thread owns the reader; after the parse it reads and discards the rest, and the hook never joins
/// it (PH11). A value that is not a JSON object, no value, and a value that is not in by `wait` are an empty object.
fn read_stdin(mut stdin: Box<dyn Read + Send + 'static>, wait: Duration) -> Map<String, Value> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("zygo-hud-stdin".into()).spawn(move || {
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 8 * 1024];
        let mut value = None;
        loop {
            let room = STDIN_CAP - buf.len();
            if room == 0 {
                break;
            }
            let n = match stdin.read(&mut chunk[..room.min(8 * 1024)]) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            buf.extend_from_slice(&chunk[..n]);
            // An object can end only at a `}`: no parse for a chunk without one.
            if chunk[..n].contains(&b'}') {
                match first_value(&buf) {
                    Parsed::Complete(v) => {
                        value = Some(v);
                        break;
                    }
                    Parsed::Invalid => break,
                    Parsed::Incomplete => {}
                }
            }
        }
        let value = value.or_else(|| match first_value(&buf) {
            Parsed::Complete(v) => Some(v),
            _ => None,
        });
        let _ = tx.send(value);
        drop(buf);
        let _ = std::io::copy(&mut stdin, &mut std::io::sink());
    });
    if spawned.is_err() {
        return Map::new();
    }
    match rx.recv_timeout(wait) {
        Ok(Some(Value::Object(o))) => o,
        _ => Map::new(),
    }
}

/// The keys that the HUD reads (H§7.1); a missing or mistyped key gives `None` for its own value only.
struct Input {
    /// `cwd`, else `workspace.current_dir`.
    cwd: Option<String>,
    /// `effort`: a string, or an object with a string `level` (PH5); another shape drops the effort part.
    effort: Option<String>,
    /// `model.id`: a string that is not empty (AU10; login mode only).
    model: Option<String>,
    /// `rate_limits.seven_day.used_percentage`: a JSON number; any other shape reads as absent (Q§4).
    quota_used: Option<f64>,
    /// `rate_limits.seven_day.resets_at`: a JSON integer of Unix seconds; any other shape reads as absent.
    quota_resets_at: Option<u64>,
    /// `rate_limits.five_hour.used_percentage`: a JSON number; any other shape reads as absent (quota HUD design Q§5.4, D21).
    five_used: Option<f64>,
}

impl Input {
    fn of(o: &Map<String, Value>) -> Input {
        let text = |v: Option<&Value>| v.and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        let cwd = text(o.get("cwd")).or_else(|| text(o.get("workspace").and_then(|w| w.get("current_dir"))));
        let effort = text(o.get("effort")).or_else(|| text(o.get("effort").and_then(|e| e.get("level"))));
        let model = text(o.get("model").and_then(|m| m.get("id")));
        let seven = o.get("rate_limits").and_then(|r| r.get("seven_day"));
        let quota_used = seven.and_then(|w| w.get("used_percentage")).and_then(Value::as_f64);
        let quota_resets_at = seven.and_then(|w| w.get("resets_at")).and_then(Value::as_u64);
        let five_used = o.get("rate_limits").and_then(|r| r.get("five_hour")).and_then(|w| w.get("used_percentage")).and_then(Value::as_f64);
        Input { cwd, effort, model, quota_used, quota_resets_at, five_used }
    }
}

/// The first row with a provider whose `dialects` holds `dialect` and whose `upstream_model` is `name` (the match of
/// the passthrough stage that AP-7 removed; Claude Code in login mode can send vendor ids, which resolve as catalog
/// ids).
fn passthrough_row<'a>(catalog: &'a Catalog, dialect: Dialect, name: &str) -> Option<&'a ModelRow> {
    catalog.0.iter().find(|row| row.provider.iter().any(|p| p.dialects.contains(&dialect) && p.upstream_model == name))
}

/// `name` as the proxy stores it: cut to `MODEL_NAME_MAX` bytes on a character boundary (`Session::set_main_loop`).
fn served_cut(name: &str) -> &str {
    &name[..name.floor_char_boundary(MODEL_NAME_MAX)]
}

/// A§5.4, P6§7: the status holds `mode = login`. False for `key` and for a status of a proxy older than `mode`; a
/// caller with no status has no login mode. The one test that a segment for login mode uses.
pub fn login_mode(status: &SessionStatus) -> bool {
    status.mode == Some(LaunchMode::Login)
}

/// AU10: in login mode the stdin `model.id` is the model id that Claude Code sends, and the proxy reports the model
/// of a request in its own terms: the `id` of the catalog row whose provider on `dialect` has the id without `[1m]`
/// as `upstream_model`, else that name; cut to `MODEL_NAME_MAX` bytes (`PassthroughStage::on_request`,
/// `Session::set_main_loop`). The stdin id is compared with the status `model` in these terms, both without one
/// leading `claude-`. When they differ, the status takes the resolved name, the `context_window` of the row whose `id`
/// is the resolved name (`Catalog::get`, as the proxy takes the windows in `forward.rs`; unknown with no such row), and
/// no `threshold` and no `effective_window` (they belong to the old model).
///
/// `status` is returned unchanged outside login mode (`login_mode`), with no `dialect`, with no stdin `model.id`, with an empty
/// display name, with the same model, with a stdin name that is neither a catalog row id nor a row's `upstream_model` on
/// `dialect` (a role name, PA5: Claude Code in login mode sends `lead`, `code`; or an unknown name), and when `catalog`
/// gives `None` (the load was not in by the deadline; the next run tries again). A stdin name of at most `MODEL_NAME_MAX` bytes that already equals the status `model` never calls
/// `catalog` (a longer name always does, as the cut cannot tell two such names apart): with a crossover
/// catalog or a name that equals another row's id without `claude-`, the old model stays until the next status fetch
/// (known limit, AU10).
pub fn follow_stdin_model(
    status: SessionStatus,
    stdin: &Map<String, Value>,
    dialect: Option<Dialect>,
    catalog: impl FnOnce() -> Option<Catalog>,
) -> SessionStatus {
    let (true, Some(dialect), Some(id)) = (login_mode(&status), dialect, Input::of(stdin).model) else {
        return status;
    };
    let base = strip_1m(&id);
    let shown = status.model.as_deref().map(display_model);
    let same = |name: &str| {
        let d = display_model(served_cut(name));
        d.is_empty() || shown == Some(d)
    };
    // The fast path, with no catalog read. A name longer than the cut skips it: two such names with the same first
    // `MODEL_NAME_MAX` bytes can be served as different rows, which only the catalog shows.
    if base.len() <= MODEL_NAME_MAX && same(&base) {
        return status;
    }
    let Some(cat) = catalog() else {
        return status;
    };
    let row = passthrough_row(&cat, dialect, &base);
    // A role name (PA5: Claude Code in login mode sends `lead`, `code`) or an unknown name: no row to follow.
    if row.is_none() && cat.get(&base).is_none() {
        return status;
    }
    let resolved = row.map_or(base.as_str(), |r| r.id.as_str());
    if same(resolved) {
        return status;
    }
    SessionStatus {
        model: Some(served_cut(resolved).to_string()),
        context_window: cat.get(resolved).and_then(context_window),
        threshold: None,
        effective_window: None,
        ..status
    }
}

/// AU10: the load of the catalog of the launcher's local proxy, the only proxy of a login-mode session (a server
/// refuses subscription providers, A§5.9): `zygo_config::load` with no repository and no team layer. The
/// launcher loads with the repository top (`launcher.rs` `launch_checkout`), but the repository layer keeps only
/// `[guards]`, `[navigation]`, `[limits]` and `[work]` (`crates/zygo-config/src/layers.rs` `load_with_repo_reader`,
/// `repo_file.rs` `KEPT`), so `repo: None` gives the same catalog with no git call. A config that does not load gives
/// the built-in catalog. The hook reads the config on each run that loads, while the proxy keeps its launch-time
/// catalog (known limit, AU10).
fn catalog_loader(paths: &Paths) -> impl FnOnce() -> Catalog + Send + 'static {
    let paths = paths.clone();
    move || {
        zygo_config::load(&zygo_config::LoadContext { paths, repo: None, team: None })
            .map(|m| m.config.catalog)
            .unwrap_or_else(|_| zygo_config::builtin::defaults().catalog)
    }
}

/// `load` on a worker, as the other slow sources of `collect`: its answer when it is in by `until`, else `None` (AU10).
fn catalog_by(load: impl FnOnce() -> Catalog + Send + 'static, until: Instant) -> Option<Catalog> {
    wait(&worker("catalog", load), until)
}

/// The catalog loader of `collect` (AU10): `catalog_loader(paths)` on a worker by `until` (`catalog_by`). It loads only
/// when it is called, which `follow_stdin_model` does only off its fast path.
fn switch_loader(paths: &Paths, until: Instant) -> impl FnOnce() -> Option<Catalog> {
    let load = catalog_loader(paths);
    move || catalog_by(load, until)
}

/// The status of one render (AU10): the cached status part, with the stdin model applied by `follow_stdin_model` on
/// the dialect of the Claude login of the client in `view` (none with no view). It reads `cache` only, so the
/// stdin never reaches the cache (AU4); `collect` calls it after the cache write.
fn hud_status(
    cache: &Cache,
    stdin: &Map<String, Value>,
    view: Option<&SessionView>,
    catalog: impl FnOnce() -> Option<Catalog>,
) -> Option<SessionStatus> {
    let dialect = view.and_then(|v| CredentialType::for_agent(v.agent)).map(|t| t.dialect);
    cache.status.as_ref().map(StatusPart::to_status).map(|s| follow_stdin_model(s, stdin, dialect, catalog))
}

/// The `HudData` values of one call that come from the cache, the stdin and the view; `collect` takes each field into
/// its `HudData` by name, with the values of the other sources.
#[derive(Debug)]
struct Composed {
    status: Option<SessionStatus>,
    stale: bool,
    outcome: Outcome,
    effort: Option<String>,
    profile: Option<String>,
    member_name: Option<String>,
    quota: Option<Quota>,
    /// The five-hour percent left, for kind `claude` only (D21).
    quota_five_left: Option<u8>,
}

/// The percent left of a used percentage: valid when finite and in 0..=100 (Q§5.3).
fn left_of(used: f64) -> Option<u8> {
    (used.is_finite() && (0.0..=100.0).contains(&used)).then(|| (100.0 - used + 0.5).floor() as u8)
}

/// The five-hour percent left (D21): the payload of kind `claude` only; `codex` status data carries no 300-minute window.
fn five_left_of(status: Option<&SessionStatus>, input: &Input) -> Option<u8> {
    match status?.main_provider_kind? {
        ProviderKind::Claude => left_of(input.five_used?),
        _ => None,
    }
}

/// The quota of the main kind (Q§5.3): `claude` reads the payload, `codex` the status fields, any other kind or no
/// status gives none. U is valid when finite and in 0..=100; R is kept when it is after `now`.
fn quota_of(status: Option<&SessionStatus>, input: &Input, now: u64) -> Option<Quota> {
    let status = status?;
    let (used, resets_at) = match status.main_provider_kind? {
        ProviderKind::Claude => (input.quota_used?, input.quota_resets_at),
        ProviderKind::Codex => (status.quota_used_percent?, status.quota_resets_at),
        ProviderKind::ApiKey => return None,
    };
    Some(Quota { left: left_of(used)?, resets_at: resets_at.filter(|r| *r > now) })
}

/// The whole composition from the cache, the stdin and the view, at `now` (Unix seconds): the status (`hud_status`,
/// AU10), `stale` (AU20), the outcome, the stdin `effort`, the profile of the view (AU12) and its member name, when
/// valid (M§6, M§9a). The phase and the run time are not here: they come from a `workspace.json` read, not from the
/// view. It reads `cache` only; `collect` calls it after the cache write, so the stdin never reaches the cache (AU4).
fn compose(cache: &Cache, stdin: &Map<String, Value>, view: Option<&SessionView>, now: u64, catalog: impl FnOnce() -> Option<Catalog>) -> Composed {
    let status = hud_status(cache, stdin, view, catalog);
    let quota = quota_of(status.as_ref(), &Input::of(stdin), now);
    let quota_five_left = quota.and(five_left_of(status.as_ref(), &Input::of(stdin)));
    Composed {
        status,
        quota,
        quota_five_left,
        stale: cache.status.as_ref().is_some_and(|s| now.saturating_sub(s.at) > STALE_SECS),
        outcome: cache.outcome,
        effort: Input::of(stdin).effort,
        profile: view.and_then(|v| v.profile.clone()),
        member_name: view.and_then(|v| v.workspace.as_ref()?.member.name.clone()).filter(|n| zygo_core::ids::valid_member_name(n)),
    }
}

// ---- test seams ----

/// The seams of the `test-hooks` feature, each read through `env`. Without the feature every field keeps its default.
#[derive(Default)]
struct Seams {
    /// `ZYGO_TEST_NOW`: the clock, Unix seconds.
    now: Option<u64>,
    /// `ZYGO_TEST_STATUSLINE_BLOCK`: the status fetch waits 10 s before it starts.
    block_fetch: bool,
    /// `ZYGO_TEST_FETCH_DELAY_MS`: the status fetch waits this long before it starts (P-HUD-1).
    fetch_delay: Option<Duration>,
    /// `ZYGO_TEST_GIT_DELAY_MS`: the git worker waits this long before it starts.
    git_delay: Option<Duration>,
    /// `ZYGO_TEST_GIT_PANIC=1`: the git worker panics.
    git_panic: bool,
    /// `ZYGO_TEST_GIT_BUDGET_MS`: the git worker's budget in place of 400 ms (a loaded test machine).
    git_budget: Option<Duration>,
    /// `ZYGO_TEST_PLAN_DELAY_MS`: the plan read starts with an `until` moved back this long, as a read that took
    /// this long (SL§6.6 "Bounds").
    plan_delay: Option<Duration>,
    /// `ZYGO_TEST_PLAN_BUDGET_MS`: the plan read's budget in place of 200 ms (a loaded test machine).
    plan_budget: Option<Duration>,
    /// `ZYGO_TEST_HUD_DUMP`: the file that gets the parsed stdin keys and the HUD environment (P-HUD-1).
    dump: Option<PathBuf>,
    /// `ZYGO_TEST_LINE2`: the content of line 2 (SL§6.2); with the seam set, its text takes the place of the plan
    /// content (SL-14).
    #[cfg(feature = "test-hooks")]
    test_line2: Option<String>,
    /// `ZYGO_TEST_LINE2_EVERY`: `ZYGO_TEST_LINE2` gives its text only on each n-th run in one session directory
    /// (premise SL-PS2, SL§11; D67 a). A whole number of 2 or more; any other value, or an empty one, is ignored.
    #[cfg(feature = "test-hooks")]
    line2_every: Option<u64>,
    /// `ZYGO_TEST_IN_RUN=1`: the HUD reads as inside an execute run (L§6.12), so a live premise shows line 2 with no
    /// run record.
    #[cfg(feature = "test-hooks")]
    in_run: bool,
}

impl Seams {
    /// The seam `ZYGO_TEST_IN_RUN`; false in a build with no test hooks.
    fn in_run(&self) -> bool {
        #[cfg(feature = "test-hooks")]
        return self.in_run;
        #[cfg(not(feature = "test-hooks"))]
        false
    }

    #[cfg(feature = "test-hooks")]
    fn read(env: &dyn Fn(&str) -> Option<OsString>) -> Seams {
        let set = |key: &str| env(key).filter(|v| !v.is_empty());
        let number = |key: &str| set(key).and_then(|v| v.to_str()?.trim().parse::<u64>().ok());
        let millis = |key: &str| number(key).map(Duration::from_millis);
        Seams {
            now: number("ZYGO_TEST_NOW"),
            block_fetch: set("ZYGO_TEST_STATUSLINE_BLOCK").is_some(),
            fetch_delay: millis("ZYGO_TEST_FETCH_DELAY_MS"),
            git_delay: millis("ZYGO_TEST_GIT_DELAY_MS"),
            git_panic: set("ZYGO_TEST_GIT_PANIC").is_some_and(|v| v == "1"),
            git_budget: millis("ZYGO_TEST_GIT_BUDGET_MS"),
            plan_delay: millis("ZYGO_TEST_PLAN_DELAY_MS"),
            plan_budget: millis("ZYGO_TEST_PLAN_BUDGET_MS"),
            dump: set("ZYGO_TEST_HUD_DUMP").map(PathBuf::from),
            test_line2: set("ZYGO_TEST_LINE2").map(|v| v.to_string_lossy().into_owned()),
            line2_every: number("ZYGO_TEST_LINE2_EVERY").filter(|n| *n >= 2),
            in_run: set("ZYGO_TEST_IN_RUN").is_some_and(|v| v == "1"),
        }
    }

    #[cfg(not(feature = "test-hooks"))]
    fn read(_env: &dyn Fn(&str) -> Option<OsString>) -> Seams {
        Seams::default()
    }
}

/// The run count of the seam `ZYGO_TEST_LINE2_EVERY`, in the session directory: a decimal number, the hook runs
/// that read both seams so far (premise SL-PS2).
#[cfg(feature = "test-hooks")]
pub const LINE2_RUNS_FILE: &str = "statusline.line2-runs";

/// The line 2 content of this run from the seams `ZYGO_TEST_LINE2` and `ZYGO_TEST_LINE2_EVERY` (premise SL-PS2):
/// the testable form of the step that `collect` takes. Each call with both seams set is one run of the count.
#[cfg(feature = "test-hooks")]
pub fn line2_seam(env: &dyn Fn(&str) -> Option<OsString>, session_dir: &Path) -> Option<String> {
    let seams = Seams::read(env);
    nth_run(seams.test_line2, seams.line2_every, session_dir)
}

/// `text` on each `every`-th run (run k, k from 1, when `k % every == 0`); `text` on each run without `every`. The
/// count is `LINE2_RUNS_FILE` of `session_dir`, a missing or bad file counts as 0. It is a read, then a write: two
/// overlapping runs can lose one step (a test seam; D67 a).
#[cfg(feature = "test-hooks")]
fn nth_run(text: Option<String>, every: Option<u64>, session_dir: &Path) -> Option<String> {
    let text = text?;
    let Some(every) = every else { return Some(text) };
    let path = session_dir.join(LINE2_RUNS_FILE);
    let count = std::fs::read_to_string(&path).ok().and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0);
    let k = count.saturating_add(1);
    write_atomic(&path, k.to_string().as_bytes());
    (k % every == 0).then_some(text)
}

/// The environment variables of H§7 that `dump` records (P-HUD-1). `TERM_PROGRAM` is read by no HUD rule since AU2
/// of 2026-11-22 (the PH8 and PH10 fallback: on Windows the plain set unless `ZYGO_NERD_FONT=1`); the dump records it
/// as evidence for a later Windows run of PH10.
const HUD_ENV: &[&str] =
    &["ZYGO_SESSION_DIR", "ZYGO_WORK", "ZYGO_URL", "NO_COLOR", "ZYGO_NERD_FONT", "TERM", "COLORTERM", "WT_SESSION", "TERM_PROGRAM", "COLUMNS"];

/// `{"stdin_keys": [...], "effort": <the stdin value>, "env": {<name>: <value or null>}}` to `path` (P-HUD-1: PH4,
/// PH5). The key `rate_limits` holds the stdin value of that key as the payload has it, and is absent when the
/// payload has none (premise PQ1).
fn dump(path: &Path, stdin: &Map<String, Value>, env: &dyn Fn(&str) -> Option<OsString>) {
    let vars: Map<String, Value> =
        HUD_ENV.iter().map(|k| (k.to_string(), env(k).map_or(Value::Null, |v| Value::String(v.to_string_lossy().into_owned())))).collect();
    let mut out = serde_json::json!({
        "stdin_keys": stdin.keys().collect::<Vec<_>>(),
        "effort": stdin.get("effort").cloned().unwrap_or(Value::Null),
        "env": vars,
    });
    if let (Some(rate_limits), Some(map)) = (stdin.get("rate_limits"), out.as_object_mut()) {
        map.insert("rate_limits".into(), rate_limits.clone());
    }
    write_atomic(path, out.to_string().as_bytes());
}

// ---- workers ----

/// Runs `f` on a thread that the hook never joins. A panic in `f` writes one stderr line,
/// `zygo hook: statusline <part> failed`, and sends nothing (C6); the receiver then sees a closed channel at once.
fn worker<T: Send + 'static>(part: &'static str, f: impl FnOnce() -> T + Send + 'static) -> mpsc::Receiver<T> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new().name(format!("zygo-hud-{part}")).spawn(move || match panic::catch_unwind(AssertUnwindSafe(f)) {
        Ok(v) => {
            let _ = tx.send(v);
        }
        Err(_) => zygo_core::hook::error_line(&format!("statusline {part} failed")),
    });
    rx
}

/// The worker's answer, or `None` when it is not in by `until` or the worker failed.
fn wait<T>(rx: &mpsc::Receiver<T>, until: Instant) -> Option<T> {
    rx.recv_timeout(until.saturating_duration_since(Instant::now())).ok()
}

/// The result of one status fetch (AU20).
enum Fetched {
    Ok(Box<SessionStatus>, u64),
    Offline,
    Suspended,
    Ended,
}

/// `GET …/status` within `cap`. `401` with `zygo_session_unknown` or `zygo_token_invalid` is `Ended`;
/// `zygo_session_suspended` is `Suspended`; every other failure is `Offline` (H§6.8). No error text is kept (H-C6).
fn fetch_status(root: &Path, cap: Duration) -> Fetched {
    let start = Instant::now();
    let Ok(client) = SessionClient::from_session_dir(root) else { return Fetched::Offline };
    match client.timeout(cap).status() {
        Ok(s) => Fetched::Ok(Box::new(s), u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)),
        Err(ClientError::Reply { status: 401, code, .. }) if code == "zygo_session_unknown" || code == "zygo_token_invalid" => Fetched::Ended,
        Err(ClientError::Reply { code, .. }) if code == "zygo_session_suspended" => Fetched::Suspended,
        Err(_) => Fetched::Offline,
    }
}

/// The wait of a status fetch (AU4): with a status part 90 s old or less, `clamp(1.5 × latency, 1 s, left)`; with
/// none, an older one or no latency, all of `left`.
pub fn fetch_cap(status_age_s: Option<u64>, latency_ms: Option<u64>, left: Duration) -> Duration {
    match (status_age_s, latency_ms) {
        (Some(age), Some(ms)) if age <= STALE_SECS => Duration::from_millis(ms.saturating_mul(3) / 2).max(Duration::from_secs(1)).min(left),
        _ => left,
    }
}

/// The session's trimmed bytes: one indexed query on the store opened read-only (H§7.4). `None` when the store is
/// missing, busy or unreadable.
fn trimmed(usage_db: &Path, session: &str) -> Option<u64> {
    Store::open_read_only(usage_db).ok()?.bytes_trimmed(session).ok()
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The `until` of the plan read that starts at `start` (SL§6.6 "Bounds"): `start + budget`, or `work_end` when that
/// is earlier; `None` when no time is left. The seam `delay` moves it back, to no earlier than `start`.
fn plan_until(start: Instant, work_end: Instant, budget: Duration, delay: Option<Duration>) -> Option<Instant> {
    if start >= work_end {
        return None;
    }
    let until = work_end.min(start + budget);
    Some(delay.map_or(until, |d| until.checked_sub(d).filter(|u| *u > start).unwrap_or(start)))
}

/// The budget of the plan read: `BUDGET` (SL§6.6 "Bounds"), or the seam `ZYGO_TEST_PLAN_BUDGET_MS` when it is set.
fn plan_budget(seams: &Seams) -> Duration {
    seams.plan_budget.unwrap_or(BUDGET)
}

/// A variable that is set and not empty.
fn var(env: &dyn Fn(&str) -> Option<OsString>, key: &str) -> Option<String> {
    env(key).filter(|v| !v.is_empty()).map(|v| v.to_string_lossy().into_owned())
}

/// Everything one render shows (H§7), within `deadline`.
///
/// Fresh on each call: the stdin object (at most 64 KiB, 200 ms; `stdin` moves into a detached thread), the stdin
/// `model.id` in login mode (AU10, `hud_status`: applied after the cache write and never stored, AU4), and the config
/// through `switch_loader` on a worker by the work end, only on a run where `follow_stdin_model` leaves its fast path:
/// the stdin name has a display form that is not empty and differs from the status `model`, or the stdin base is longer than `MODEL_NAME_MAX` bytes
/// (a load that is not in leaves the served model), `view.json`,
/// `ZYGO_WORK` and `ZYGO_URL` through `env`, the trimmed count from `paths.usage_db` for the session of
/// `view.json`, the workspace phase and the run-time start from one read of `paths.workspaces_dir()` (AU25, session run time design T§2.6; never cached), and the member name and the unread count (M§9a, never cached). From the cache `statusline.json` in `session_dir`, refreshed under the lease `statusline.lock` when a
/// part is due: the status part and the git part. The call writes the cache before it returns and nothing after
/// (with `test-hooks`: the SL-PS2 run count, after the cache).
/// It never fails: a source that gives no answer drops only its own segments (H§6.8, C6).
///
/// The pending zygo release (K§6.5.5, never cached): `<paths.cache_dir>/update.json`, read on a worker by the work
/// end or the trimmed cap, the earlier, when the view has a `zygo_version`, and `pending` with `newer(latest, running)`, the caller's version compare
/// (this crate has none). The pending release of the session's client (K§6.5.5, D91, never cached): on the same
/// worker, `<paths.cache_dir>/update-clients.json`, read only when the view's flag `announce_client_updates` is on,
/// the client has a release source and the view has an `agent_version`; `pending` with the same compare against that
/// version.
///
/// The plan of SL§6.6 (never cached): from the `common_dir` of the git part of this render, on a worker by `BUDGET`
/// or the work end, the earlier; it starts no git process. A run with no git try starts it before the waits. The
/// plan report of the session folder (SL§6.7, never cached) is read on this thread; its program is rule 1 of SL-D10.
pub fn collect(
    stdin: Box<dyn Read + Send + 'static>,
    session_dir: &Path,
    paths: &Paths,
    env: &dyn Fn(&str) -> Option<OsString>,
    deadline: Instant,
    newer: &dyn Fn(&str, &str) -> bool,
) -> HudData {
    let seams = Seams::read(env);
    let left = |until: Instant| until.saturating_duration_since(Instant::now());
    let object = read_stdin(stdin, STDIN_WAIT.min(left(deadline)));
    if let Some(path) = &seams.dump {
        dump(path, &object, env);
    }
    let input = Input::of(&object);
    let now = seams.now.unwrap_or_else(unix_now);
    // The plan report (SL§6.7 "Read"), on this thread: at most 4 KiB, no link followed, no wait. Its program is
    // rule 1 of the plan selection (SL-D10).
    let report = zygo_work::plan_report::load(&SessionDir::new(session_dir.to_path_buf()), now);
    let reported = report.as_ref().and_then(|r| r.program.clone());
    let view = SessionView::load(&SessionDir::new(session_dir.to_path_buf())).ok();
    // The program pick (SL-D10 rule 2): the session verb over the launch pick of `view.json`; the graph of the run record
    // (rule 3). Both are read on this thread, with no wait.
    let picked = super::settings(&Overrides::load(&SessionDir::new(session_dir.to_path_buf())), view.as_ref()).program;
    let run_graph = zygo_work::run::run_graph(session_dir);
    // One `workspace.json` read gives the phase and the run-time start (T§2.6, H§7.6).
    let member = view.as_ref().map(|v| super::phase::member_read(paths, v)).unwrap_or_default();
    let cwd: PathBuf = input.cwd.map(PathBuf::from).or_else(|| std::env::current_dir().ok()).unwrap_or_default();
    let cwd_key = cwd.to_string_lossy().into_owned();
    let work_end = deadline.checked_sub(WRITE_RESERVE).unwrap_or(deadline);

    let cache_path = session_dir.join(CACHE_FILE);
    let mut cache = load_cache(&cache_path).unwrap_or_default();
    // A `retry_at` further away than the longest backoff is a clock change, not a backoff.
    let backoff = now < cache.retry_at && cache.retry_at <= now.saturating_add(ENDED_RETRY_SECS);
    let local = view.as_ref().is_some_and(|v| v.transport == zygo_core::Transport::LocalOnly);
    let status_due = !local && part_due(cache.status.as_ref().map(|s| s.at), now) && !backoff;
    let git_here = cache.git.as_ref().is_some_and(|g| g.cwd == cwd_key);
    let git_due = !git_here || part_due(cache.git.as_ref().map(|g| g.at), now);
    let lease = if status_due || git_due { Lease::take(session_dir, now) } else { None };
    let holder = lease.is_some();

    // Worker 3: the trimmed count, never cached (AU4).
    let trimmed_until = work_end.min(Instant::now() + TRIM_CAP);
    let trimmed_rx = view.as_ref().map(|v| {
        let (db, session) = (paths.usage_db.clone(), v.session.clone());
        worker("trimmed", move || trimmed(&db, &session))
    });

    // Worker 4: `update.json` and, with the client flag of the view on, `update-clients.json` (K§6.5.5, D91), never
    // cached. A FIFO or a slow file system there costs at most the trimmed cap, so it does not hold every refresh
    // until the work end (D38).
    let update_until = work_end.min(Instant::now() + TRIM_CAP);
    let client = view
        .as_ref()
        .filter(|v| v.announce_client_updates && v.agent.spec().release_source.is_some())
        .and_then(|v| Some((v.agent.spec(), v.agent_version.clone()?)));
    let running = view.as_ref().and_then(|v| v.zygo_version.clone());
    let update_rx = (running.is_some() || client.is_some()).then(|| {
        let (cache_dir, id) = (paths.cache_dir.clone(), client.as_ref().map(|(s, _)| s.id));
        worker("update", move || (zygo_core::update_state::read_zygo(&cache_dir), id.map(|id| zygo_core::update_state::read_client(&cache_dir, id))))
    });

    // Worker 2: git. A cwd change ignores the lease (M3).
    let git_run = (git_due && (holder || !git_here)).then(|| {
        let budget = seams.git_budget.unwrap_or(GIT_BUDGET).min(left(work_end));
        let (dir, delay, forced) = (cwd.clone(), seams.git_delay, seams.git_panic);
        let rx = worker("git", move || {
            if let Some(d) = delay {
                std::thread::sleep(d);
            }
            if forced {
                panic!("forced by ZYGO_TEST_GIT_PANIC");
            }
            hud_git(&dir, budget)
        });
        (rx, work_end.min(Instant::now() + budget + GIT_GRACE))
    });

    // The plan (SL§6.6): no git process; the roots are the worktree top of the git part, then the parent of its
    // `common_dir` named `.git` (the main worktree).
    let start_plan = |git: &GitPart| {
        let main = git.common_dir.as_deref().and_then(|c| root_of(Path::new(c)));
        let roots = roots_of(git.top.as_deref().map(Path::new), main.as_deref());
        if roots.is_empty() {
            return None;
        }
        let until = plan_until(Instant::now(), work_end, plan_budget(&seams), seams.plan_delay)?;
        let (work, reported, picked, run_graph) = (var(env, "ZYGO_WORK"), reported.clone(), picked.clone(), run_graph.clone());
        let pick = move || {
            let picks = Picks { reported: reported.as_deref(), picked: picked.as_deref(), run_graph: run_graph.as_deref(), work: work.as_deref() };
            let refs: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
            select_in(&refs, &picks, until)
        };
        Some((worker("plan", pick), until))
    };
    // With no git try in this run, the git part of this render is the cached one of this cwd: the plan read starts
    // now, before the waits, so a status fetch that hangs does not take its time (SL-10 review L2).
    let early_plan = if git_run.is_none() { cache.git.as_ref().filter(|g| g.cwd == cwd_key).map(start_plan) } else { None };

    // Worker 1: the status fetch, by the holder of the lease only.
    let fetch = (holder && status_due).then(|| {
        let age = cache.status.as_ref().filter(|s| s.at <= now).map(|s| now - s.at);
        let cap = fetch_cap(age, cache.latency_ms, left(work_end));
        if cap.is_zero() {
            return None;
        }
        let (root, block, delay) = (session_dir.to_path_buf(), seams.block_fetch, seams.fetch_delay);
        let rx = worker("status", move || {
            if block {
                std::thread::sleep(Duration::from_secs(10));
            }
            if let Some(d) = delay {
                std::thread::sleep(d);
            }
            fetch_status(&root, cap)
        });
        Some((rx, Instant::now() + cap))
    });

    // The unread count (M§9a), on this thread while the workers run, so that it never shrinks their budgets.
    let unread = view.as_ref().and_then(|v| super::mail::unread(paths, v, work_end));

    let trimmed_bytes = trimmed_rx.and_then(|rx| wait(&rx, trimmed_until)).flatten();
    let read = update_rx.and_then(|rx| wait(&rx, update_until));
    let update = read.as_ref().zip(running.as_deref()).and_then(|((z, _), r)| z.pending(r, newer).map(str::to_string));
    let client_update = read.as_ref().and_then(|(_, c)| c.as_ref()).zip(client.as_ref()).and_then(|(c, (spec, running))| {
        c.pending(running, newer).map(|latest| ClientUpdate { client: spec.name.into(), latest: latest.into(), pinned: spec.min_version.into() })
    });
    // A try that fails, times out or panics is a git part with no data.
    let git_new = git_run.map(|(rx, until)| GitPart::of(now, &cwd_key, wait(&rx, until).flatten()));
    let fetched = fetch.map(|f| f.and_then(|(rx, until)| wait(&rx, until)).unwrap_or(Fetched::Offline));

    match fetched {
        Some(Fetched::Ok(s, latency_ms)) => {
            cache.status = Some(StatusPart::of(&s, now));
            cache.outcome = Outcome::Ok;
            cache.retry_at = 0;
            cache.latency_ms = Some(latency_ms);
        }
        Some(Fetched::Offline) => {
            cache.outcome = Outcome::Offline;
            cache.retry_at = now.saturating_add(RETRY_SECS);
        }
        Some(Fetched::Suspended) => {
            cache.outcome = Outcome::Suspended;
            cache.retry_at = now.saturating_add(RETRY_SECS);
        }
        Some(Fetched::Ended) => {
            cache.outcome = Outcome::Ended;
            cache.retry_at = now.saturating_add(ENDED_RETRY_SECS);
            cache.status = None;
        }
        None => {}
    }
    // The git data of this render: the new try, else the cached part of this cwd.
    let git = git_new.clone().or_else(|| cache.git.clone().filter(|g| g.cwd == cwd_key)).unwrap_or_default();
    let plan_run = early_plan.unwrap_or_else(|| start_plan(&git));
    let (plan, ambiguous) = match plan_run.and_then(|(rx, until)| wait(&rx, until)) {
        Some(Selection::Plan(p)) => (Some(p), None),
        Some(Selection::Ambiguous(n)) => (None, Some(n)),
        Some(Selection::None) | None => (None, None),
    };
    if holder {
        if git_new.is_some() {
            cache.git = git_new;
        }
        cache.at = now;
        if let Ok(bytes) = serde_json::to_vec(&cache) {
            write_atomic(&cache_path, &bytes);
        }
        sweep_tmp(session_dir);
    }
    drop(lease);

    // After the cache write: the stdin never reaches the cache (AU4).
    // A local session has no proxy status; ignore any proxy data left by an earlier run.
    let local_cache = local.then(|| Cache { outcome: Outcome::Local, ..Cache::default() });
    let Composed { status, stale, outcome, effort, profile, member_name, quota, quota_five_left } =
        compose(local_cache.as_ref().unwrap_or(&cache), &object, view.as_ref(), now, switch_loader(paths, work_end));
    let mut data = HudData {
        status,
        stale,
        outcome,
        work: var(env, "ZYGO_WORK"),
        worktree: git.worktree.filter(|_| git.linked),
        ahead: git.ahead,
        behind: git.behind,
        branch: git.branch,
        profile,
        effort,
        quota,
        // D21: the stacked bar needs colors; with none, the 7d-only bar shows.
        quota_five_left: quota_five_left.filter(|_| super::render::color_mode(env) != super::render::ColorMode::Off),
        trimmed_bytes,
        phase: member.phase,
        member_name,
        unread,
        run_time: member.start.map(|start| now.saturating_sub(start)),
        team_host: var(env, "ZYGO_URL").and_then(|u| zygo_proxy::Url::parse(&u).ok()?.host_str().map(str::to_string)),
        update,
        client_update,
        plan,
        ambiguous,
        report,
        now,
        in_run: zygo_work::run::in_run(session_dir) || seams.in_run(),
        #[cfg(feature = "test-hooks")]
        test_line2: nth_run(seams.test_line2, seams.line2_every, session_dir),
        plugins: Vec::new(),
        plugin_lines: Vec::new(),
        // D68: the launch named a default plugin it did not load; `plugins::apply_with` adds a load failure here.
        plugins_missing: view.as_ref().is_some_and(|v| !v.plugins_missing.is_empty()),
        view: None,
    };
    // The plugin seam (plugin host design PH§6.3 row "HUD segment"), last: each segment gets the data above. The
    // width W and the icon set of the segment call are those of the render (`RenderEnv::from_env`, with the settings
    // of the hook). No plugin: nothing is read.
    super::plugins::apply_with_deadline(&mut data, session_dir, paths, Some(deadline), || {
        let overrides = zygo_core::overrides::Overrides::load(&SessionDir::new(session_dir.to_path_buf()));
        let icons = super::render::icon_set_with(env, super::settings(&overrides, view.as_ref()).icons);
        (status_width(env, &tty_columns), icons)
    });
    data.view = view;
    data
}

// ---- width source log (P-HUD-1, PH4) ----

/// The source that gives the assumed width, and the width: `tty` (the terminal probe), `COLUMNS`, or `default`
/// (H§6.7). The rule is `terminal_width`'s; a source with a value out of range is skipped.
pub fn width_source(env: &dyn Fn(&str) -> Option<OsString>, tty: &dyn Fn() -> Option<u16>) -> (&'static str, u16) {
    let probed = tty();
    let width = terminal_width(env, &|| probed);
    let columns = env("COLUMNS").and_then(|v| v.to_str()?.trim().parse::<u16>().ok());
    // A value out of range is never the width, so a source whose value is the width is the one that answered.
    let source = if probed == Some(width) {
        "tty"
    } else if columns == Some(width) {
        "COLUMNS"
    } else {
        "default"
    };
    (source, width)
}

/// Appends `statusline: width source <source>, width <n>` to the session log when the pair differs from the last
/// logged pair, which `statusline.width` holds. So the log has one line per change, not one per run.
pub fn log_width(dir: &SessionDir, source: &str, width: u16) {
    let state = format!("{source} {width}");
    let file = dir.root.join(WIDTH_FILE);
    if std::fs::read_to_string(&file).is_ok_and(|have| have == state) {
        return;
    }
    write_atomic(&file, state.as_bytes());
    dir.append_log(&format!("statusline: width source {source}, width {width}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zygo_config::{Facts, Provider};
    use zygo_core::Agent;

    /// A client with a passthrough login, the one thing these tests need of the registry; no client is named. The
    /// path of a client with no login is tested at the seam that takes the dialect, with `None`.
    fn agent() -> Agent {
        *Agent::ALL.iter().find(|a| CredentialType::for_agent(**a).is_some()).expect("a client with a passthrough login")
    }

    fn view() -> SessionView {
        SessionView { session: "S1".into(), agent: agent(), ..Default::default() }
    }

    /// SL§6.6 "Bounds", D79 o: the plan read's budget is `BUDGET`; the seam `ZYGO_TEST_PLAN_BUDGET_MS` replaces it.
    #[test]
    fn planhud_budget_is_the_default_or_the_seam() {
        assert_eq!(plan_budget(&Seams::default()), BUDGET);
        assert_eq!(plan_budget(&Seams { plan_budget: Some(GIT_BUDGET), ..Default::default() }), GIT_BUDGET);
    }

    /// SL§6.6 "Bounds", D79: the plan read gets its budget, or the time left before the work end when that is less;
    /// with no time left there is no read. The delay seam moves the `until` back; a delay of the budget or more gives
    /// an `until` that is past when the read starts. No clock is read after `start`.
    #[test]
    fn planhud_until_is_the_budget_or_the_time_left() {
        let start = Instant::now();
        let far = start + Duration::from_secs(3600);
        assert_eq!(plan_until(start, far, BUDGET, None), Some(start + BUDGET));
        let near = start + BUDGET / 2;
        assert_eq!(plan_until(start, near, BUDGET, None), Some(near));
        assert_eq!(plan_until(start, start, BUDGET, None), None);
        assert_eq!(plan_until(far, start, BUDGET, None), None);
        assert_eq!(plan_until(start, far, BUDGET, Some(BUDGET / 4)), Some(start + BUDGET - BUDGET / 4));
        assert_eq!(plan_until(start, far, BUDGET, Some(Duration::from_millis(250))), Some(start));
    }

    /// The dialect of the client with a passthrough login.
    fn dialect() -> Dialect {
        CredentialType::for_agent(agent()).expect("a login").dialect
    }

    fn small_catalog() -> Catalog {
        Catalog(vec![ModelRow {
            id: "claude-t-small".into(),
            facts: Some(Facts { context_window: 200_000, ..Default::default() }),
            provider: vec![Provider { dialects: vec![dialect()], upstream_model: "claude-t-small".into(), ..Default::default() }],
            ..Default::default()
        }])
    }

    /// The cache after a fetch in passthrough: served `claude-t-big`, window 1m, `600k`.
    fn cache() -> Cache {
        let s = SessionStatus {
            session: "S1".into(),
            model: Some("claude-t-big".into()),
            used_context: Some(150_000),
            context_window: Some(1_000_000),
            effective_window: Some(600_000),
            threshold: Some(600_000),
            mode: Some(LaunchMode::Login),
            team_session: Some(false),
            ..Default::default()
        };
        Cache { status: Some(StatusPart::of(&s, 7)), ..Default::default() }
    }

    fn switch() -> Map<String, Value> {
        json!({ "model": { "id": "claude-t-small" } }).as_object().expect("an object").clone()
    }

    fn cached(c: &Cache) -> Option<SessionStatus> {
        c.status.as_ref().map(StatusPart::to_status)
    }

    /// SL§6.2, D59 (c): `ZYGO_TEST_LINE2` is the line 2 seam; unset or empty is no line 2.
    #[test]
    fn twoline_seams_read_zygo_test_line2() {
        let read = |pairs: &'static [(&'static str, &'static str)]| {
            Seams::read(&move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v))).test_line2
        };
        assert_eq!(read(&[("ZYGO_TEST_LINE2", "plan x")]), Some("plan x".to_string()));
        assert_eq!(read(&[("ZYGO_TEST_LINE2", "")]), None);
        assert_eq!(read(&[]), None);
    }

    /// With a view of a client with a passthrough login, a stdin switch shows. The registry has one passthrough login
    /// today (`CredentialType::TYPES`), so this test cannot tell the dialect of the view's client from another source.
    #[test]
    fn hud_status_with_a_passthrough_view_switches() {
        let c = cache();
        let s = hud_status(&c, &switch(), Some(&view()), || Some(small_catalog())).expect("a status");
        assert_eq!((s.model.as_deref(), s.context_window, s.threshold), (Some("claude-t-small"), Some(200_000), None));
    }

    #[test]
    fn hud_status_with_no_view_or_no_cached_status_keeps_the_status() {
        let c = cache();
        let never = || -> Option<Catalog> { panic!("no dialect: the catalog is not read") };
        assert_eq!(hud_status(&c, &switch(), None, never), cached(&c));
        assert_eq!(hud_status(&Cache::default(), &switch(), Some(&view()), never), None);
    }

    #[test]
    fn no_passthrough_login_gives_no_dialect_and_keeps_the_status() {
        // A client with no passthrough login has no dialect (`hud_status`); the seam that takes the dialect keeps the
        // status and reads no catalog.
        let s = cached(&cache()).expect("a status");
        assert_eq!(follow_stdin_model(s.clone(), &switch(), None, || panic!("no dialect: the catalog is not read")), s);
    }

    #[test]
    fn compose_builds_the_render_values_of_the_cache_the_stdin_and_the_view() {
        let c = Cache { outcome: Outcome::Offline, ..cache() };
        let stdin = json!({ "model": { "id": "claude-t-small" }, "effort": "high" }).as_object().expect("an object").clone();
        let member = |name: &str| zygo_core::session_view::ViewWorkspace {
            member: zygo_core::session_view::Member { name: Some(name.into()), ..Default::default() },
            ..Default::default()
        };
        let v = SessionView { profile: Some("p1".into()), workspace: Some(member("mia")), ..view() };
        // The status part was fetched at 7; one second past the stale age.
        let Composed { status, stale, outcome, effort, profile, member_name, .. } =
            compose(&c, &stdin, Some(&v), 7 + STALE_SECS + 1, || Some(small_catalog()));
        let s = status.expect("a status");
        assert_eq!((s.model.as_deref(), s.context_window, s.threshold), (Some("claude-t-small"), Some(200_000), None));
        assert_eq!(
            (stale, outcome, effort.as_deref(), profile.as_deref(), member_name.as_deref()),
            (true, Outcome::Offline, Some("high"), Some("p1"), Some("mia"))
        );
        assert!(!compose(&c, &stdin, Some(&v), 7 + STALE_SECS, || Some(small_catalog())).stale);
        // A member name that is not valid is none (M§6).
        let bad = SessionView { workspace: Some(member("Mia")), ..view() };
        assert_eq!(compose(&c, &stdin, Some(&bad), 7, || Some(small_catalog())).member_name, None);
        // With no view: no status switch, no profile and no member name.
        let none = compose(&c, &stdin, None, 7, || -> Option<Catalog> { panic!("no dialect: the catalog is not read") });
        assert_eq!((none.status, none.profile, none.member_name), (cached(&c), None, None));
    }

    #[test]
    fn catalog_load_not_in_by_the_deadline_keeps_the_status() {
        let c = cache();
        // A loader that never returns while the test runs: nobody sends on `rx`, and `_tx` lives to the end.
        let (_tx, rx) = mpsc::channel::<()>();
        let load = move || {
            let _ = rx.recv();
            small_catalog()
        };
        // `until` is already past when the wait starts.
        let until = Instant::now();
        assert_eq!(hud_status(&c, &switch(), Some(&view()), || catalog_by(load, until)), cached(&c));
    }

    #[test]
    fn catalog_load_in_by_the_deadline_is_used() {
        // The only time dependency is a generous upper bound: the deadline is one hour ahead. No duration is asserted.
        let until = Instant::now() + Duration::from_secs(3600);
        let cat = catalog_by(small_catalog, until).expect("the load is in by the deadline");
        let r = passthrough_row(&cat, dialect(), "claude-t-small").expect("the row");
        assert_eq!((r.id.as_str(), context_window(r)), ("claude-t-small", Some(200_000)));
    }

    fn paths(t: &Path) -> Paths {
        let (cache_dir, data_dir) = (t.join("cache"), t.join("data"));
        Paths {
            config_file: t.join("config.toml"),
            sessions_dir: t.join("sessions"),
            marketplaces_dir: cache_dir.join("m"),
            plugin_store: data_dir.join("p"),
            approvals_file: data_dir.join("a.toml"),
            usage_db: data_dir.join("usage.db"),
            cache_dir,
            data_dir,
        }
    }

    #[test]
    fn catalog_loader_gives_the_builtin_rows_when_the_user_config_does_not_load() {
        let t = tempfile::tempdir().expect("a temp dir");
        let p = paths(t.path());
        std::fs::write(&p.config_file, "[[[").expect("written");
        let cat = catalog_loader(&p)();
        assert!(!cat.0.is_empty());
        assert_eq!(cat, zygo_config::builtin::defaults().catalog);
    }

    #[test]
    fn catalog_loader_gives_the_alias_row_of_the_user_config() {
        let t = tempfile::tempdir().expect("a temp dir");
        let p = paths(t.path());
        // The row is on the dialect of the picked client's passthrough login, written in its config form.
        let d = serde_json::to_string(&dialect()).expect("the dialect serializes");
        let row = format!("[[model]]\nid = \"mine\"\n[model.facts]\ncontext_window = 500000\n[[model.route]]\nprovider = \"p\"\nupstream_model = \"claude-mine-1\"\n[provider.p]\nbase_url = \"https://example.invalid\"\ndialects = [{d}]\n");
        std::fs::write(&p.config_file, row).expect("written");
        let cat = catalog_loader(&p)();
        let r = passthrough_row(&cat, dialect(), "claude-mine-1").expect("the alias row");
        assert_eq!((r.id.as_str(), context_window(r)), ("mine", Some(500_000)));
        // Through the switch: the alias row id shows, with its window.
        let s = hud_status(&cache(), &json!({ "model": { "id": "claude-mine-1" } }).as_object().expect("an object").clone(), Some(&view()), || {
            Some(catalog_loader(&p)())
        })
        .expect("a status");
        assert_eq!((s.model.as_deref(), s.context_window), (Some("mine"), Some(500_000)));
    }

    #[test]
    fn switch_loader_gives_the_alias_row_of_the_user_config() {
        // The loader that `collect` passes to `compose`: the user config read on a worker, used when it is in by
        // `until` (one hour ahead, a generous upper bound; no duration is asserted).
        let t = tempfile::tempdir().expect("a temp dir");
        let p = paths(t.path());
        let d = serde_json::to_string(&dialect()).expect("the dialect serializes");
        let row = format!("[[model]]\nid = \"mine\"\n[model.facts]\ncontext_window = 500000\n[[model.route]]\nprovider = \"p\"\nupstream_model = \"claude-mine-1\"\n[provider.p]\nbase_url = \"https://example.invalid\"\ndialects = [{d}]\n");
        std::fs::write(&p.config_file, row).expect("written");
        let until = Instant::now() + Duration::from_secs(3600);
        let cat = switch_loader(&p, until)().expect("the load is in by the deadline");
        let r = passthrough_row(&cat, dialect(), "claude-mine-1").expect("the alias row");
        assert_eq!((r.id.as_str(), context_window(r)), ("mine", Some(500_000)));
        let s = hud_status(
            &cache(),
            &json!({ "model": { "id": "claude-mine-1" } }).as_object().expect("an object").clone(),
            Some(&view()),
            switch_loader(&p, until),
        )
        .expect("a status");
        assert_eq!((s.model.as_deref(), s.context_window), (Some("mine"), Some(500_000)));
    }

    /// A§5.8: the status part of the cache keeps the main role's provider and its kind, and the login mode under its
    /// old key; a kind that this build does not know reads as none and the part still parses.
    #[test]
    fn status_part_keeps_the_main_provider() {
        let s = SessionStatus {
            mode: Some(LaunchMode::Login),
            team_session: Some(false),
            main_provider: Some("claude".into()),
            main_provider_kind: Some(ProviderKind::Claude),
            ..SessionStatus::default()
        };
        let part = StatusPart::of(&s, 7);
        let v = serde_json::to_value(&part).unwrap();
        assert_eq!(
            (v["passthrough"].as_bool(), v["main_provider"].as_str(), v["main_provider_kind"].as_str()),
            (Some(true), Some("claude"), Some("claude"))
        );
        let back: StatusPart = serde_json::from_value(v).unwrap();
        let t = back.to_status();
        assert_eq!((t.mode, t.main_provider.as_deref(), t.main_provider_kind), (Some(LaunchMode::Login), Some("claude"), Some(ProviderKind::Claude)));
        assert!(login_mode(&t));
        let newer: StatusPart =
            serde_json::from_value(serde_json::json!({"at": 7, "passthrough": false, "main_provider": "x", "main_provider_kind": "grok"})).unwrap();
        assert_eq!((newer.main_provider.as_deref(), newer.main_provider_kind, newer.to_status().mode), (Some("x"), None, Some(LaunchMode::Key)));
        let old: StatusPart = serde_json::from_value(serde_json::json!({"at": 7, "team_session": false})).unwrap();
        assert_eq!((old.main_provider.as_deref(), old.main_provider_kind, old.to_status().mode), (None, None, None));
    }
}
