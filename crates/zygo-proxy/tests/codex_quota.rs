//! The Codex seven-day quota of the session (quota HUD design Q§5.3, D15, D16, D18; QH-4): the proxy reads the
//! `x-codex-*` rate-limit headers of each served `codex` response and gives the window of 10080 minutes in the status
//! reply. Offline: a fake backend answers; no live call.

#![allow(dead_code, unused_imports)] // the harness is shared in form with codex_kind.rs

#[path = "support/codex.rs"]
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use http::HeaderMap;
use serde_json::{json, Value};
use support::{Backend, Login};
use tempfile::TempDir;
use zygo_config::keys::Secret;
use zygo_config::{load, Dialect, KeyRef, LoadContext, ProviderKind};
use zygo_core::{paths::Paths, Agent};
use zygo_proxy::client::SessionStatus;
use zygo_proxy::kind::codex::{self, seven_day, CodexQuota};
use zygo_proxy::kind::{LoginDirs, Missing};
use zygo_proxy::pipeline::{ModelRoute, Pipeline, RequestCtx};
use zygo_proxy::provider::KeyResolver;
use zygo_proxy::redact_stage::RedactLimits;
use zygo_proxy::server::StartOpts;
use zygo_proxy::session::{LaunchMode, ManualClock, SessionGrant, SessionRequest};
use zygo_proxy::{Proxy, ProxyHandle};
use zygo_redact::DeadlinePolicy;
use zygo_usage::{RequestRow, Store};

const M: &str = "anthropic/v1/messages";
/// A Claude login value of the §20 #25 form; not credential-shaped (two digits must follow `oat`).
const BEARER: &str = "Bearer sk-ant-oat-x";
const OAT: &str = "sk-ant-oat-x";
/// The Messages reply of the fake Anthropic upstream.
const REPLY: &str = r#"{"id":"m","type":"message","role":"assistant","content":[],"usage":{"input_tokens":5,"output_tokens":6}}"#;

/// `keychain:k-same` resolves; the logins live under the test's directory.
struct TestKeys {
    logins: LoginDirs,
}

impl KeyResolver for TestKeys {
    fn resolve(&self, r: &KeyRef) -> Option<Secret> {
        match r {
            KeyRef::Keychain(n) if n == "k-same" => Some(Secret::new("test-key-same")),
            _ => None,
        }
    }
    fn logins(&self) -> LoginDirs {
        self.logins.clone()
    }
}

struct T {
    d: TempDir,
    /// The fake Codex backend (`chatgpt.com`).
    cx: Backend,
    /// The fake Anthropic upstream (`api.anthropic.com`).
    anth: Backend,
    /// An `api-key` upstream on 127.0.0.1.
    up: Backend,
    keys: Arc<TestKeys>,
    h: ProxyHandle,
    /// The login of the default account (`<home>/.codex`).
    login: Login,
}

fn paths(p: &Path) -> Paths {
    Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    }
}

const FACTS: &str = "[model.facts]\nreasoning = \"always\"\neffort_levels = [\"low\", \"medium\", \"high\"]\nmax_output_tokens = 128000\n\
                     context_window = 200000\nsampling = false\nvision = true\nstructured_output = \"native\"\nforced_tool_choice = false\n";

fn route(provider: &str, upstream: &str) -> String {
    format!("[[model.route]]\nprovider = \"{provider}\"\nupstream_model = \"{upstream}\"\n")
}

/// Roles: `code` pinned to `gpt-test@codex` (the default account), `work` pinned to `gpt-test@codex-work` (account
/// `work`), `lead` pinned to `claude-test-1@claude`, `gone` on `gpt-gone` (`codex-none`, an account with no login,
/// then `p-oa`, an `api-key` provider on `up`), `lone` pinned to `gpt-gone@codex-none`; `gpt-only` routes to
/// `codex-none` only.
fn config(u: &str) -> String {
    let mut t = String::from(
        "[role.code]\nmodel = \"gpt-test@codex\"\n[role.work]\nmodel = \"gpt-test@codex-work\"\n\
         [role.lead]\nmodel = \"claude-test-1@claude\"\n[role.gone]\nmodel = \"gpt-gone\"\n[role.lone]\nmodel = \"gpt-gone@codex-none\"\n\n",
    );
    t += "[provider.codex-work]\nkind = \"codex\"\naccount = \"work\"\n\n";
    t += "[provider.codex-none]\nkind = \"codex\"\naccount = \"none\"\n\n";
    t += &format!("[provider.p-oa]\nbase_url = \"{u}/oa\"\ndialects = [\"openai\"]\nkey = \"keychain:k-same\"\n\n");
    t += &format!("[[model]]\nid = \"gpt-test\"\n{FACTS}{}{}\n", route("codex", "gpt-6.2-sol"), route("codex-work", "gpt-6.2-sol"));
    t += &format!("[[model]]\nid = \"gpt-gone\"\n{FACTS}{}{}\n", route("codex-none", "gpt-6.2-sol"), route("p-oa", "up-oa"));
    t += &format!("[[model]]\nid = \"gpt-only\"\n{FACTS}{}\n", route("codex-none", "gpt-6.2-sol"));
    t += &format!("[[model]]\nid = \"claude-test-1\"\n{}\n", route("claude", "claude-test-1"));
    t
}

fn setup() -> T {
    let d = TempDir::new().unwrap();
    let p = d.path();
    let (cx, anth, up) = (Backend::start(), Backend::start(), Backend::start());
    anth.answer(200, "application/json", &[], REPLY);
    let u = format!("http://127.0.0.1:{}", up.addr.port());
    std::fs::write(p.join("config.toml"), config(&u)).unwrap();
    let cfg = load(&LoadContext { paths: paths(p), repo: None, team: None }).unwrap();
    let home = p.join("home");
    let login = Login::new();
    support::write_auth(&home.join(".codex"), &login);
    let keys = Arc::new(TestKeys { logins: LoginDirs { paths: paths(p), home: Some(home) } });
    let o = StartOpts {
        clock: ManualClock::new(),
        keys: keys.clone(),
        usage_db: Some(p.join("data/usage.db")),
        upstream_test: Some(vec![(support::HOST.into(), cx.addr), ("api.anthropic.com".into(), anth.addr)]),
        redact_limits: Some(RedactLimits {
            secret: DeadlinePolicy { base: Duration::from_secs(60), per_mib: Duration::ZERO, expire_after_scans: None },
            content_budget: Duration::from_secs(60),
            ..Default::default()
        }),
        ..Default::default()
    };
    let h = Proxy::start_local_with(Arc::new(cfg), o).unwrap();
    T { d, cx, anth, up, keys, h, login }
}

impl T {
    fn home(&self) -> PathBuf {
        self.d.path().join("home")
    }
    fn paths(&self) -> Paths {
        paths(self.d.path())
    }
}

fn cc() -> Agent {
    "claude-code".parse().unwrap()
}

/// A login-mode session of Claude Code (A§5.4).
fn grant(t: &T) -> SessionGrant {
    t.h.create_session(SessionRequest {
        agent: cc(),
        agent_version: "2.1.328".into(),
        profile: None,
        mode: LaunchMode::Login,
        repo: None,
        work: None,
        pane_learn_capture: None,
        learn_capture: None,
        stored_values: vec![],
        known_plugins: Default::default(),
        plugin_set: None,
    })
    .unwrap()
}

/// (status, headers, body).
type Reply = (u16, HeaderMap, Vec<u8>);

fn send(t: &T, headers: &[(&str, &str)], body: &Value) -> Reply {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let c = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut rb = c.post(t.h.url().join(M).unwrap()).header("content-type", "application/json");
        for (k, v) in headers {
            rb = rb.header(*k, *v);
        }
        let r = rb.body(serde_json::to_vec(body).unwrap()).send().await.unwrap();
        let s = r.status().as_u16();
        let hd = r.headers().clone();
        (s, hd, r.bytes().await.unwrap().to_vec())
    })
}

/// POST as the session `g` with the client's Claude login.
fn post(t: &T, g: &SessionGrant, body: &Value) -> Reply {
    send(t, &[("x-zygo-token", g.token.as_str()), ("x-zygo-session", g.session.as_str()), ("authorization", BEARER)], body)
}

/// A Messages body for `model`; `stream` as given.
fn mb(model: &str, stream: bool) -> Value {
    json!({"model": model, "max_tokens": 8, "stream": stream, "messages": [{"role":"user","content":"hi"}]})
}

const SEVEN: &str = "10080";

fn hm(h: &[(&str, &str)]) -> HeaderMap {
    let mut m = HeaderMap::new();
    for (k, v) in h {
        m.insert(http::HeaderName::from_bytes(k.as_bytes()).unwrap(), v.parse().unwrap());
    }
    m
}

fn q(used: f64, at: Option<u64>) -> Option<CodexQuota> {
    Some(CodexQuota { used_percent: used, resets_at: at })
}

#[test]
fn both_windows_at_seven_days_the_primary_wins() {
    let h = hm(&[
        ("x-codex-primary-window-minutes", SEVEN),
        ("x-codex-primary-used-percent", "12.5"),
        ("x-codex-primary-reset-at", "1800000000"),
        ("x-codex-secondary-window-minutes", SEVEN),
        ("x-codex-secondary-used-percent", "99"),
        ("x-codex-secondary-reset-at", "1900000000"),
    ]);
    assert_eq!(seven_day(&h), q(12.5, Some(1_800_000_000)));
}

#[test]
fn only_the_secondary_at_seven_days() {
    let h = hm(&[
        ("x-codex-primary-window-minutes", "300"),
        ("x-codex-primary-used-percent", "1"),
        ("x-codex-secondary-window-minutes", SEVEN),
        ("x-codex-secondary-used-percent", "40"),
        ("x-codex-secondary-reset-at", "1900000000"),
    ]);
    assert_eq!(seven_day(&h), q(40.0, Some(1_900_000_000)));
}

#[test]
fn neither_window_at_seven_days_stores_nothing() {
    let h = hm(&[
        ("x-codex-primary-window-minutes", "300"),
        ("x-codex-primary-used-percent", "1"),
        ("x-codex-secondary-window-minutes", "1440"),
        ("x-codex-secondary-used-percent", "2"),
    ]);
    assert_eq!(seven_day(&h), None);
    assert_eq!(seven_day(&HeaderMap::new()), None);
}

#[test]
fn a_used_percent_that_is_not_a_number_stores_nothing() {
    for bad in ["abc", "", "NaN", "inf", "-inf"] {
        let h = hm(&[("x-codex-primary-window-minutes", SEVEN), ("x-codex-primary-used-percent", bad), ("x-codex-primary-reset-at", "1800000000")]);
        assert_eq!(seven_day(&h), None, "{bad}");
    }
    let no_used = hm(&[("x-codex-primary-window-minutes", SEVEN)]);
    assert_eq!(seven_day(&no_used), None);
}

#[test]
fn a_reset_at_that_is_not_digits_stores_the_percent_without_a_time() {
    for bad in ["soon", "", "-5", "1.5", "+7", "12 3", "99999999999999999999999"] {
        let h = hm(&[("x-codex-primary-window-minutes", SEVEN), ("x-codex-primary-used-percent", "7"), ("x-codex-primary-reset-at", bad)]);
        assert_eq!(seven_day(&h), q(7.0, None), "{bad}");
    }
    let none = hm(&[("x-codex-primary-window-minutes", SEVEN), ("x-codex-primary-used-percent", "7")]);
    assert_eq!(seven_day(&none), q(7.0, None));
}

fn status(t: &T, g: &SessionGrant) -> (Value, SessionStatus) {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let bytes = rt.block_on(async {
        let c = reqwest::Client::builder().no_proxy().build().unwrap();
        let u = t.h.url().join(&format!("v1/zygo/sessions/{}/status", g.session)).unwrap();
        let r = c.get(u).header("x-api-key", g.token.as_str()).header("x-zygo-session", g.session.as_str()).send().await.unwrap();
        assert_eq!(r.status().as_u16(), 200);
        r.bytes().await.unwrap()
    });
    (serde_json::from_slice(&bytes).unwrap(), serde_json::from_slice(&bytes).unwrap())
}

fn quota(t: &T, g: &SessionGrant) -> (Option<f64>, Option<u64>) {
    let s = status(t, g).1;
    (s.quota_used_percent, s.quota_resets_at)
}

fn rate(used: &str, at: &str) -> Vec<(String, String)> {
    [
        ("x-codex-primary-window-minutes", "300"),
        ("x-codex-primary-used-percent", "3"),
        ("x-codex-secondary-window-minutes", SEVEN),
        ("x-codex-secondary-used-percent", used),
        ("x-codex-secondary-reset-at", at),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

fn answer(b: &Backend, h: &[(String, String)]) {
    let r: Vec<(&str, &str)> = h.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    b.answer(200, "text/event-stream", &r, support::stream(support::TEXT));
}

#[test]
fn a_codex_response_stores_the_window_and_a_later_one_replaces_it() {
    let t = setup();
    let g = grant(&t);
    assert_eq!(quota(&t, &g), (None, None));
    answer(&t.cx, &rate("41.5", "1800000000"));
    assert_eq!(post(&t, &g, &mb("code", false)).0, 200);
    assert_eq!(quota(&t, &g), (Some(41.5), Some(1_800_000_000)));
    answer(&t.cx, &rate("55", "1800000500"));
    assert_eq!(post(&t, &g, &mb("code", false)).0, 200);
    assert_eq!(quota(&t, &g), (Some(55.0), Some(1_800_000_500)));
}

#[test]
fn a_response_without_the_headers_keeps_the_stored_values() {
    let t = setup();
    let g = grant(&t);
    answer(&t.cx, &rate("41.5", "1800000000"));
    post(&t, &g, &mb("code", false));
    t.cx.answer(200, "text/event-stream", &[], support::stream(support::TEXT));
    assert_eq!(post(&t, &g, &mb("code", false)).0, 200);
    assert_eq!(quota(&t, &g), (Some(41.5), Some(1_800_000_000)));
    // An unreadable used percent stores nothing by that response: the stored values stay.
    answer(&t.cx, &rate("abc", "1800000999"));
    assert_eq!(post(&t, &g, &mb("code", false)).0, 200);
    assert_eq!(quota(&t, &g), (Some(41.5), Some(1_800_000_000)));
    // A reset time that is not digits replaces the pair with the percent alone.
    answer(&t.cx, &rate("60", "soon"));
    post(&t, &g, &mb("code", false));
    assert_eq!(quota(&t, &g), (Some(60.0), None));
}

#[test]
fn an_api_key_or_claude_route_stores_nothing() {
    let t = setup();
    let g = grant(&t);
    let h = rate("41.5", "1800000000");
    // `claude` route: the role `lead`.
    t.anth.answer(200, "application/json", &h.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>(), REPLY);
    assert_eq!(post(&t, &g, &mb("lead", false)).0, 200);
    assert_eq!(quota(&t, &g), (None, None));
    // `api-key` route: the role `gone` falls through `codex-none` (no login) to `p-oa`.
    t.up.answer(
        200,
        "application/json",
        &h.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>(),
        json!({"id":"r","object":"response","status":"completed","output":[],"usage":{"input_tokens":1,"output_tokens":1}}).to_string(),
    );
    assert_eq!(post(&t, &g, &mb("gone", false)).0, 200);
    assert_eq!(quota(&t, &g), (None, None));
}

#[test]
fn a_claude_main_role_with_a_codex_role_stores_the_values() {
    // The default main role `lead` is on `claude`; a request of the role `code` reaches `codex` (D18: the HUD ignores it).
    let t = setup();
    let g = grant(&t);
    answer(&t.cx, &rate("8", "1800000000"));
    assert_eq!(post(&t, &g, &mb("code", false)).0, 200);
    let (v, s) = status(&t, &g);
    assert_eq!(s.main_provider_kind, Some(zygo_config::ProviderKind::Claude));
    assert_eq!((s.quota_used_percent, s.quota_resets_at), (Some(8.0), Some(1_800_000_000)));
    assert_eq!(v["main_provider_kind"], "claude");
    assert_eq!((v["quota_used_percent"].as_f64(), v["quota_resets_at"].as_u64()), (Some(8.0), Some(1_800_000_000)));
}

#[test]
fn the_status_reply_holds_the_kind_and_the_fields_and_old_readers_ignore_them() {
    let t = setup();
    let g = grant(&t);
    let (v, _) = status(&t, &g);
    assert!(v.get("quota_used_percent").is_none() && v.get("quota_resets_at").is_none(), "{v}");
    let old: SessionStatus = serde_json::from_value(v).unwrap();
    assert_eq!((old.quota_used_percent, old.quota_resets_at), (None, None));
    let with = serde_json::to_value(SessionStatus { quota_used_percent: Some(1.5), quota_resets_at: Some(9), ..Default::default() }).unwrap();
    assert_eq!((with["quota_used_percent"].as_f64(), with["quota_resets_at"].as_u64()), (Some(1.5), Some(9)));
    // An older reader (a struct without the fields) ignores them.
    #[derive(serde::Deserialize)]
    struct Older {
        session: String,
    }
    let o: Older = serde_json::from_value(with).unwrap();
    assert_eq!(o.session, "");
}

#[test]
fn the_request_and_the_response_bytes_are_unchanged() {
    let t = setup();
    let g = grant(&t);
    t.cx.answer(200, "text/event-stream", &[], support::stream(support::TEXT));
    let plain = post(&t, &g, &mb("code", false));
    answer(&t.cx, &rate("41.5", "1800000000"));
    let rated = post(&t, &g, &mb("code", false));
    assert_eq!((plain.0, rated.0), (200, 200));
    let strip = |b: &[u8]| String::from_utf8_lossy(b).to_string();
    let norm = |s: String| {
        let v: Value = serde_json::from_str(&s).unwrap();
        v["output"].clone()
    };
    assert_eq!(norm(strip(&plain.2)), norm(strip(&rated.2)));
    let got = t.cx.got();
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].body, got[1].body);
    assert!(got[1].headers.keys().all(|k| !k.as_str().starts_with("x-codex-primary") && !k.as_str().starts_with("x-codex-secondary")));
}
