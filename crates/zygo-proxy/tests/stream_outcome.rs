//! The `codex` kind (auth providers design A§5.1 row `codex`, A§5.6 items 1, 2, 4 to 7, A§5.2, A§4 Account; A-D25,
//! A-D28, A-G1, A-G3, A-G5): a role pinned to `codex` gets its answer from the Codex backend on the ChatGPT login of
//! the account's `auth.json`. The fake backend (`support/codex.rs`) is reached as `chatgpt.com` and the fake
//! Anthropic upstream as `api.anthropic.com` through `upstream_test`; each account directory is under a temporary
//! directory (the default account is `<home>/.codex` with a temporary home). Tokens and account ids are built at run
//! time; no real login is read.

#[path = "support/codex.rs"]
mod support;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use http::HeaderMap;
use serde_json::{json, Value};
use support::{Backend, Login};
use tempfile::TempDir;
use zygo_config::keys::Secret;
use zygo_config::{load, KeyRef, LoadContext};
use zygo_core::{paths::Paths, Agent};
use zygo_proxy::kind::LoginDirs;
use zygo_proxy::provider::KeyResolver;
use zygo_proxy::redact_stage::RedactLimits;
use zygo_proxy::server::StartOpts;
use zygo_proxy::session::{LaunchMode, ManualClock, SessionGrant, SessionRequest};
use zygo_proxy::{Proxy, ProxyHandle};
use zygo_redact::DeadlinePolicy;
use zygo_usage::{RequestRow, Store};

const M: &str = "anthropic/v1/messages";
const BEARER: &str = "Bearer sk-ant-oat-x";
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
    _anth: Backend,
    /// An `api-key` upstream on 127.0.0.1.
    up: Backend,
    _keys: Arc<TestKeys>,
    h: ProxyHandle,
    /// The login of the default account (`<home>/.codex`).
    _login: Login,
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
    t += "[role.blocked]\nmodel = \"gpt-blocked@blocked\"\n[provider.blocked]\nkind = \"codex\"\nbase_url = \"https://example.com\"\n";
    t += &format!("[[model]]\nid = \"gpt-blocked\"\n{FACTS}{}\n", route("blocked", "gpt-6.2-sol"));
    t += "[provider.codex-work]\nkind = \"codex\"\naccount = \"work\"\n\n";
    t += "[provider.codex-none]\nkind = \"codex\"\naccount = \"none\"\n\n";
    t += &format!("[provider.p-oa]\nbase_url = \"{u}/oa\"\ndialects = [\"openai\"]\nkey = \"keychain:k-same\"\n\n");
    t += &format!("[[model]]\nid = \"gpt-test\"\n{FACTS}{}{}\n", route("codex", "gpt-6.2-sol"), route("p-oa", "gpt-6.2-sol"));
    t += &format!("[[model]]\nid = \"gpt-gone\"\n{FACTS}{}{}\n", route("codex-none", "gpt-6.2-sol"), route("p-oa", "up-oa"));
    t += &format!("[[model]]\nid = \"gpt-only\"\n{FACTS}{}\n", route("codex-none", "gpt-6.2-sol"));
    t += &format!("[[model]]\nid = \"claude-test-1\"\n{}\n", route("claude", "claude-test-1"));
    t
}

fn setup() -> T {
    setup_at(None)
}

fn setup_at(addr: Option<std::net::SocketAddr>) -> T {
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
        upstream_test: Some(vec![(support::HOST.into(), addr.unwrap_or(cx.addr)), ("api.anthropic.com".into(), anth.addr)]),
        redact_limits: Some(RedactLimits {
            secret: DeadlinePolicy { base: Duration::from_secs(60), per_mib: Duration::ZERO, expire_after_scans: None },
            content_budget: Duration::from_secs(60),
            ..Default::default()
        }),
        ..Default::default()
    };
    let h = Proxy::start_local_with(Arc::new(cfg), o).unwrap();
    T { d, cx, _anth: anth, up, _keys: keys, h, _login: login }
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

fn rows(t: &T, g: &SessionGrant, n: u64) -> Vec<RequestRow> {
    assert!(t.h.usage_written(n, Duration::from_secs(10)), "usage rows not written");
    Store::open(&t.d.path().join("data/usage.db")).unwrap().requests_for_session(&g.session).unwrap()
}

#[test]
fn large_completed_terminal_is_not_provider_failure() {
    let t = setup();
    let g = grant(&t);
    let done = json!({"type":"response.completed","response":{"id":"r","object":"response","status":"completed","output":[],"padding":"x".repeat(4 * 1024 * 1024 + 1024),"usage":{"input_tokens":12,"output_tokens":3,"total_tokens":15}}});
    t.cx.answer(200, "text/event-stream", &[], format!("event: response.completed\ndata: {done}\n\n"));
    assert_eq!(post(&t, &g, &mb("code", true)).0, 200);
    check(&t, &g, false);
    let requests = rows(&t, &g, 1);
    assert_eq!((requests[0].input_tokens, requests[0].output_tokens), (12, 3));
}

#[test]
fn failed_stream_has_a_separate_outcome() {
    let t = setup();
    let g = grant(&t);
    let failed = json!({"type":"response.failed","response":{"status":"failed","error":{"message":"private_marker"}}});
    t.cx.answer(200, "text/event-stream", &[], format!("event: response.failed\ndata: {failed}\n\n"));
    let _ = post(&t, &g, &mb("code", true));
    let requests = rows(&t, &g, 1);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].status, 200);
    assert!(requests[0].adjustments.iter().any(|a| a.starts_with("provider_outcome:")));
    let errors = Store::open(&t.d.path().join("data/usage.db")).unwrap().upstream_errors(&g.session).unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].status, 200);
    assert!(!format!("{errors:?}").contains("private_marker"));
}

fn check(t: &T, g: &SessionGrant, failed: bool) {
    let requests = rows(t, g, 1);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].status, 200);
    assert_eq!(requests[0].adjustments.iter().any(|a| a.starts_with("provider_outcome:")), failed);
    let errors = Store::open(&t.d.path().join("data/usage.db")).unwrap().upstream_errors(&g.session).unwrap();
    assert_eq!(errors.len(), usize::from(failed));
    if failed {
        assert_eq!(errors[0].status, 200);
        let outcome = format!("provider_outcome:{}", errors[0].error_type);
        assert_eq!(requests[0].adjustments.iter().filter(|a| *a == &outcome).count(), 1);
    }
    assert!(!format!("{errors:?}").contains("private_marker"));
}

#[test]
fn terminal_failures_and_clean_zero_usage() {
    let events = [
        (
            r#"event: response.failed
data: {"type":"response.failed","response":{"error":{"message":"private_marker"}}}

"#,
            true,
        ),
        (
            r#"event: error
data: {"type":"error","error":{"message":"private_marker"}}

"#,
            true,
        ),
        ("event: response.created\ndata: {\"type\":\"response.created\"}\n\n", true),
        (
            r#"event: response.completed
data: {"type":"response.completed","response":{"id":"r","object":"response","status":"completed","output":[],"usage":{"input_tokens":0,"output_tokens":0,"total_tokens":0}}}

"#,
            false,
        ),
        (
            r#"event: response.failed
data: {"type":"response.failed","response":{"error":{"message":"private_marker"}}}

event: response.failed
data: {"type":"response.failed"}

"#,
            true,
        ),
    ];
    for stream in [false, true] {
        for (body, failed) in events {
            let t = setup();
            let g = grant(&t);
            t.cx.answer(200, "text/event-stream", &[], body);
            let _ = post(&t, &g, &mb("code", stream));
            check(&t, &g, failed);
        }
    }
}

#[test]
fn successful_fallback_is_not_a_failure() {
    let t = setup();
    let g = grant(&t);
    t.cx.answer(503, "application/json", &[], r#"{"error":{"message":"private_marker"}}"#);
    t.up.answer(200, "text/event-stream", &[], support::stream("ok"));
    assert_eq!(post(&t, &g, &mb("gpt-test", true)).0, 200);
    check(&t, &g, false);
}

fn partial_server(hold: bool) -> (std::net::SocketAddr, std::sync::mpsc::Sender<()>, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut request = [0u8; 4096];
        let _ = socket.read(&mut request).unwrap();
        let event = "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"r\",\"model\":\"gpt-6.2-sol\"}}\n\nevent: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\n";
        write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 100000000\r\nConnection: close\r\n\r\n{event}")
            .unwrap();
        socket.flush().unwrap();
        if hold {
            let delta = format!(
                "event: response.output_text.delta\ndata: {{\"type\":\"response.output_text.delta\",\"delta\":\"{}\"}}\n\n",
                "x".repeat(8192)
            );
            for _ in 0..2000 {
                if rx.recv_timeout(Duration::from_millis(1)).is_ok() || socket.write_all(delta.as_bytes()).is_err() {
                    break;
                }
            }
        }
    });
    (addr, tx, thread)
}

#[test]
fn read_failure_is_recorded_after_headers() {
    for stream in [false, true] {
        let (addr, _release, thread) = partial_server(false);
        let t = setup_at(Some(addr));
        let g = grant(&t);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let response = reqwest::Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .post(t.h.url().join(M).unwrap())
                .header("x-zygo-token", &g.token)
                .header("x-zygo-session", &g.session)
                .header("authorization", BEARER)
                .json(&mb("code", stream))
                .send()
                .await
                .unwrap();
            let _ = response.bytes().await;
        });
        check(&t, &g, true);
        thread.join().unwrap();
    }
}

#[test]
fn cancellation_while_provider_is_in_flight_is_not_a_failure() {
    let (addr, release, thread) = partial_server(true);
    let t = setup_at(Some(addr));
    let g = grant(&t);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let mut response = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(t.h.url().join(M).unwrap())
            .header("x-zygo-token", &g.token)
            .header("x-zygo-session", &g.session)
            .header("authorization", BEARER)
            .json(&mb("code", true))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        assert!(response.chunk().await.unwrap().is_some());
        drop(response);
        tokio::time::sleep(Duration::from_millis(250)).await;
    });
    check(&t, &g, false);
    let _ = release.send(());
    thread.join().unwrap();
}
