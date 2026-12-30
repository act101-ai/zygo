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
    _up: Backend,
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
    t += "[role.ping-silence]\nmodel = \"gpt-test@codex\"\n";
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
    T { d, cx, _anth: anth, _up: up, _keys: keys, h, _login: login }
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

struct FakePingClock {
    now: Arc<std::sync::Mutex<std::time::Instant>>,
    changed: tokio::sync::watch::Sender<u64>,
    waiting: std::sync::mpsc::Sender<std::time::Instant>,
}

impl FakePingClock {
    fn advance(&self, duration: Duration) {
        *self.now.lock().unwrap() += duration;
        self.changed.send_modify(|generation| *generation += 1);
    }
}

impl zygo_proxy::forward::PingClock for FakePingClock {
    fn now(&self) -> std::time::Instant {
        *self.now.lock().unwrap()
    }

    fn wait(&self, deadline: std::time::Instant) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        let mut changed = self.changed.subscribe();
        let now = self.now.clone();
        self.waiting.send(deadline).ok();
        Box::pin(async move {
            while *now.lock().unwrap() < deadline {
                if changed.changed().await.is_err() {
                    break;
                }
            }
        })
    }
}

#[test]
fn silent_stream_emits_ping_on_deadline() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (data_tx, data_rx) = mpsc::channel::<String>();
    let provider = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut request = [0; 8192];
        socket.read(&mut request).unwrap();
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n8\r\n: idle\n\n\r\n").unwrap();
        while let Ok(data) = data_rx.recv_timeout(Duration::from_secs(5)) {
            if write!(socket, "{:x}\r\n{}\r\n", data.len(), data).is_err() {
                break;
            }
        }
        let _ = socket.write_all(b"0\r\n\r\n");
    });
    let t = setup_at(Some(addr));
    let g = grant(&t);
    let (waiting_tx, waiting_rx) = mpsc::channel();
    let (changed, _) = tokio::sync::watch::channel(0);
    let clock = Arc::new(FakePingClock { now: Arc::new(std::sync::Mutex::new(std::time::Instant::now())), changed, waiting: waiting_tx });
    let _registration = zygo_proxy::forward::register_ping_clock("ping-silence", clock.clone());
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut response = client
            .post(t.h.url().join(M).unwrap())
            .header("x-zygo-token", g.token.as_str())
            .header("x-zygo-session", g.session.as_str())
            .header("authorization", BEARER)
            .json(&mb("ping-silence", true))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        // Each upstream read waits on the clock again, so the same deadline can be queued more than once.
        let next_deadline = |old| loop {
            let next = waiting_rx.recv_timeout(Duration::from_secs(3)).unwrap();
            if next != old {
                break next;
            }
        };
        let deadline = waiting_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        for _ in 0..2 {
            clock.advance(Duration::from_secs(5));
            data_tx.send(": invisible\n\n".into()).unwrap();
            assert_eq!(waiting_rx.recv_timeout(Duration::from_secs(3)).unwrap(), deadline);
        }
        clock.advance(Duration::from_secs(5));
        let chunk = tokio::time::timeout(Duration::from_secs(3), response.chunk()).await.unwrap().unwrap().unwrap();
        assert_eq!(&chunk[..], b"event: ping\ndata: {\"type\":\"ping\"}\n\n");
        let ping_deadline = next_deadline(deadline);
        assert_eq!(ping_deadline, deadline + Duration::from_secs(15));
        clock.advance(Duration::from_secs(5));
        let stream = support::stream("hello");
        let first = stream.split("\n\n").next().unwrap();
        data_tx.send(format!("{first}\n\n")).unwrap();
        let visible = tokio::time::timeout(Duration::from_secs(3), response.chunk()).await.unwrap().unwrap().unwrap();
        assert!(String::from_utf8_lossy(&visible).contains("event: message_start"));
        let reset_deadline = next_deadline(ping_deadline);
        assert_eq!(reset_deadline, ping_deadline + Duration::from_secs(5));
        drop(response);
    });
    drop(data_tx);
    provider.join().unwrap();
    assert_eq!(rows(&t, &g, 1).len(), 1);
}

#[test]
fn native_stream_has_no_added_ping() {
    let t = setup();
    let g = grant(&t);
    let body = "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
    t._anth.answer(200, "text/event-stream", &[], body);
    let (status, _, response) = post(&t, &g, &mb("lead", true));
    assert_eq!(status, 200);
    assert_eq!(response, body.as_bytes());
    assert_eq!(rows(&t, &g, 1).len(), 1);
}

#[test]
fn collected_response_has_no_ping() {
    let t = setup();
    let g = grant(&t);
    t.cx.answer(200, "text/event-stream", &[], "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"r\",\"object\":\"response\",\"status\":\"completed\",\"output\":[],\"usage\":{\"input_tokens\":0,\"output_tokens\":0,\"total_tokens\":0}}}\n\n");
    let (status, _, body) = post(&t, &g, &mb("code", false));
    assert_eq!(status, 200);
    assert!(!String::from_utf8_lossy(&body).contains("event: ping"));
    assert_eq!(rows(&t, &g, 1).len(), 1);
}

#[test]
fn error_response_has_no_ping() {
    let t = setup();
    let g = grant(&t);
    t.cx.answer(400, "application/json", &[], r#"{"error":{"message":"bad request"}}"#);
    let (status, _, body) = post(&t, &g, &mb("code", true));
    assert_ne!(status, 200);
    assert!(!String::from_utf8_lossy(&body).contains("event: ping"));
    assert_eq!(rows(&t, &g, 1).len(), 1);
}

#[test]
fn terminal_event_has_no_ping() {
    let t = setup();
    let g = grant(&t);
    t.cx.answer(200, "text/event-stream", &[], "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"r\",\"object\":\"response\",\"status\":\"completed\",\"output\":[],\"usage\":{\"input_tokens\":0,\"output_tokens\":0,\"total_tokens\":0}}}\n\n");
    let (status, _, body) = post(&t, &g, &mb("code", true));
    assert_eq!(status, 200);
    assert!(!String::from_utf8_lossy(&body).contains("event: ping"));
    let requests = rows(&t, &g, 1);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].status, 200);
}
