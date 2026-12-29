#![allow(dead_code, unused_imports)]
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::response::Response;
use bytes::Bytes;
use http::HeaderMap;
use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_config::keys::Secret;
use zygo_config::{load, KeyRef, LoadContext, Merged, ModelRow};
use zygo_core::ids::ulid;
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_proxy::provider::KeyResolver;
use zygo_proxy::redact_stage::RedactLimits;
use zygo_proxy::server::StartOpts;
use zygo_proxy::session::{LaunchMode, ManualClock, SessionGrant, SessionRequest, WindowArg};
use zygo_proxy::tee::{Usage, HOLD_MAX};
use zygo_proxy::translate::SseEvent;
use zygo_proxy::window::{agent_window, compact_tool, context_window, one_m, prompt, rewrite_usage, safety, soft_threshold, window, ONE_M_WINDOW};
use zygo_proxy::{Proxy, ProxyHandle};
use zygo_redact::DeadlinePolicy;
use zygo_usage::{RequestRow, Store};

// ---- Harness ----

const M: &str = "anthropic/v1/messages";
/// §20 #25 value; not credential-shaped (two digits must follow `oat`).
const OAT_BEARER: &str = "Bearer sk-ant-oat-x";

fn fixture(name: &str) -> String {
    let p = format!("{}/../../fixtures/claude-code/sse/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(p).unwrap()
}

/// `"event: <t>\ndata: <json>\n\n"` per event, with `"type": <t>` in the data.
fn sse(events: &[(&str, Value)]) -> String {
    events
        .iter()
        .map(|(t, d)| {
            let mut d = d.clone();
            d["type"] = json!(t);
            format!("event: {t}\ndata: {d}\n\n")
        })
        .collect()
}

#[derive(Clone)]
struct Reply {
    status: u16,
    ctype: &'static str,
    body: String,
    /// Chunk size; 0 = three chunks at byte thirds.
    chunk: usize,
    /// One `Body::from(bytes)`: the upstream sends `content-length`.
    cl: bool,
    /// After the body, a `ping` event every 50 ms, never ending.
    pings: bool,
    gate: Option<Arc<tokio::sync::Notify>>,
}

fn sse_reply(s: &str) -> Reply {
    Reply { status: 200, ctype: "text/event-stream", body: s.into(), chunk: 0, cl: false, pings: false, gate: None }
}

fn json_reply(v: Value) -> Reply {
    Reply { status: 200, ctype: "application/json", body: v.to_string(), chunk: 0, cl: false, pings: false, gate: None }
}

#[derive(Clone)]
struct Got {
    path: String,
    body: Vec<u8>,
}

/// Path only.
impl fmt::Debug for Got {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Got").field("path", &self.path).finish()
    }
}

#[derive(Default)]
struct UpState {
    got: Mutex<Vec<Got>>,
    script: Mutex<HashMap<String, VecDeque<Reply>>>,
}

/// A fake upstream on 127.0.0.1:0 with its own runtime thread; records each request.
struct Upstream {
    addr: SocketAddr,
    st: Arc<UpState>,
    _stop: tokio::sync::oneshot::Sender<()>,
}

/// "/a/v1/messages" → "/a", "/v1/messages" → "".
fn prefix(path: &str) -> String {
    if path.starts_with("/v1/") {
        return String::new();
    }
    let rest = &path[1..];
    format!("/{}", &rest[..rest.find('/').unwrap_or(rest.len())])
}

/// The scripted reply for the path's prefix.
async fn upstream_handler(st: Arc<UpState>, req: Request) -> Response {
    let path = req.uri().path_and_query().map(|p| p.as_str().to_string()).unwrap_or_default();
    let body = axum::body::to_bytes(req.into_body(), usize::MAX).await.unwrap().to_vec();
    let p = prefix(&path);
    st.got.lock().unwrap().push(Got { path, body });
    let r = st.script.lock().unwrap().get_mut(&p).and_then(|q| q.pop_front()).unwrap_or_else(|| panic!("no reply at {p:?}"));
    let b = r.body.into_bytes();
    let body = if r.cl {
        Body::from(b)
    } else {
        let parts: Vec<Result<Bytes, std::io::Error>> = if r.chunk == 0 {
            let (a, c) = (b.len() / 3, 2 * b.len() / 3);
            [&b[..a], &b[a..c], &b[c..]].iter().map(|s| Ok(Bytes::copy_from_slice(s))).collect()
        } else {
            b.chunks(r.chunk).map(|s| Ok(Bytes::copy_from_slice(s))).collect()
        };
        let parts = futures_util::stream::iter(parts);
        if let Some(gate) = r.gate {
            let end = futures_util::stream::once(async move {
                gate.notified().await;
                Ok::<_, std::io::Error>(Bytes::from_static(b"event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"))
            });
            Body::from_stream(futures_util::StreamExt::chain(parts, end))
        } else if r.pings {
            Body::from_stream(futures_util::StreamExt::chain(
                parts,
                futures_util::stream::unfold((), |()| async {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    Some((Ok::<_, std::io::Error>(Bytes::from_static(b"event: ping\ndata: {\"type\":\"ping\"}\n\n")), ()))
                }),
            ))
        } else {
            Body::from_stream(parts)
        }
    };
    Response::builder().status(r.status).header("content-type", r.ctype).body(body).unwrap()
}

impl Upstream {
    fn start() -> Upstream {
        let st = Arc::new(UpState::default());
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.set_nonblocking(true).unwrap();
        let addr = l.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let s2 = st.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
            rt.block_on(async move {
                let l = tokio::net::TcpListener::from_std(l).unwrap();
                let app = axum::Router::new().fallback(move |req: Request| upstream_handler(s2.clone(), req));
                tokio::select! {
                    _ = async { axum::serve(l, app).await } => {}
                    _ = rx => {}
                }
            });
        });
        Upstream { addr, st, _stop: tx }
    }
    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.addr.port())
    }
    fn script(&self, prefix: &str, r: Vec<Reply>) {
        self.st.script.lock().unwrap().insert(prefix.to_string(), r.into());
    }
    fn got(&self) -> Vec<Got> {
        self.st.got.lock().unwrap().clone()
    }
    /// The last request under `p`.
    fn at(&self, p: &str) -> Got {
        self.got().into_iter().rfind(|g| prefix(&g.path) == p).unwrap_or_else(|| panic!("no request at {p:?}"))
    }
}

struct TestKeys(HashMap<String, Secret>);

impl KeyResolver for TestKeys {
    fn resolve(&self, r: &KeyRef) -> Option<Secret> {
        match r {
            KeyRef::Keychain(n) => self.0.get(n).cloned(),
            KeyRef::Env(_) => None,
        }
    }
}

/// Built at run time (no credential-shaped literal).
fn keys() -> TestKeys {
    TestKeys(["k-oai"].iter().map(|n| (n.to_string(), Secret::new(format!("test-key-{n}-{}", ulid())))).collect())
}

/// One catalog model: `soft`, `context_window` facts (none for 0), one provider at `url` whose upstream model is the id.
fn model(id: &str, soft: Option<u64>, cw: u64, url: &str, openai: bool) -> String {
    let soft = soft.map(|s| format!("soft_context_window = {s}\n")).unwrap_or_default();
    let facts = if cw > 0 { format!("[model.facts]\ncontext_window = {cw}\nmax_output_tokens = 128000\n\n") } else { String::new() };
    let (dialects, key) = if openai { ("[\"openai\"]", "key = \"keychain:k-oai\"\n") } else { ("[\"anthropic\"]", "") };
    format!(
        "[[model]]\nid = \"{id}\"\n{soft}\n{facts}[[model.route]]\nprovider = \"p-{id}\"\nupstream_model = \"{id}\"\n[provider.\"p-{id}\"]\nbase_url = \"{url}\"\ndialects = {dialects}\n{key}\n"
    )
}

/// A model id of 201 bytes.
fn long_name() -> String {
    format!("x{}", "é".repeat(100))
}

fn config(u: &str, lead: &str) -> String {
    let mut t = String::from("[proxy]\nstrict_schemas = true\n\n");
    for (role, m) in [("lead", lead), ("plan", "claude-ns"), ("triage", "claude-big"), ("code", "gpt-t-1"), ("review", "gpt-t-2"), ("read", "n-t-1")]
    {
        t += &format!("[role.{role}]\nmodel = \"{m}\"\n\n");
    }
    // `claude-t-1` and `long_name()` also route to the built-in `claude` provider (the client's login, A§5.1).
    let claude = |id: &str| format!("[[model.route]]\nprovider = \"claude\"\nupstream_model = \"{id}\"\n\n");
    t += &model("claude-t-1", Some(150_000), 200_000, &format!("{u}/c"), false);
    t += &claude("claude-t-1");
    t += &model(&long_name(), None, 0, &format!("{u}/c"), false);
    t += &claude(&long_name());
    t += &model("claude-ns", None, 200_000, &format!("{u}/ns"), false);
    t += &model("claude-big", Some(900_000), 2_000_000, &format!("{u}/b"), false);
    t += &model("gpt-t-1", None, 400_000, &format!("{u}/g"), false);
    t += &model("gpt-t-2", None, 400_000, &format!("{u}/o"), true);
    t += &model("n-t-1", None, 0, &format!("{u}/n"), false);
    t
}

fn paths(d: &TempDir) -> Paths {
    let d = d.path();
    Paths {
        config_file: d.join("config.toml"),
        cache_dir: d.join("cache"),
        data_dir: d.join("data"),
        sessions_dir: d.join("cache/sessions"),
        marketplaces_dir: d.join("cache/marketplaces"),
        plugin_store: d.join("data/plugins"),
        approvals_file: d.join("data/approvals.toml"),
        usage_db: d.join("data/usage.db"),
    }
}

fn cfg(d: &TempDir, toml: &str) -> Merged {
    std::fs::write(d.path().join("config.toml"), toml).unwrap();
    load(&LoadContext { paths: paths(d), repo: None, team: None }).unwrap()
}

/// A catalog row of the test config.
fn row(id: &str) -> ModelRow {
    let d = TempDir::new().unwrap();
    cfg(&d, &config("http://127.0.0.1:9", "claude-t-1")).config.catalog.get(id).unwrap().clone()
}

/// A pass that must finish never hits its deadline.
fn generous() -> RedactLimits {
    RedactLimits {
        secret: DeadlinePolicy { base: Duration::from_secs(60), per_mib: Duration::ZERO, expire_after_scans: None },
        content_budget: Duration::from_secs(60),
        ..Default::default()
    }
}

struct T {
    d: TempDir,
    up: Upstream,
    anth: Upstream,
    h: ProxyHandle,
    /// Model-route requests sent (one usage row each).
    n: Cell<u64>,
}

fn setup(lead: &str) -> T {
    let d = TempDir::new().unwrap();
    let (up, anth) = (Upstream::start(), Upstream::start());
    let o = StartOpts {
        clock: ManualClock::new(),
        keys: Arc::new(keys()),
        usage_db: Some(d.path().join("data/usage.db")),
        upstream_test: Some(vec![("api.anthropic.com".into(), anth.addr)]),
        redact_limits: Some(generous()),
        ..Default::default()
    };
    let h = Proxy::start_local_with(Arc::new(cfg(&d, &config(&up.url(), lead))), o).unwrap();
    T { d, up, anth, h, n: Cell::new(0) }
}

/// `login`: a login-mode session (A§5.4), else key mode.
fn grant_with(t: &T, agent: Agent, login: bool) -> SessionGrant {
    t.h.create_session(SessionRequest {
        agent,
        agent_version: "2.1.328".into(),
        profile: None,
        mode: if login { LaunchMode::Login } else { LaunchMode::Key },
        repo: None,
        work: None,
        pane_learn_capture: None,
        learn_capture: None,
        stored_values: Vec::new(),
        known_plugins: Default::default(),
        plugin_set: None,
    })
    .unwrap()
}

fn grant(t: &T, agent: Agent) -> SessionGrant {
    grant_with(t, agent, false)
}

fn http_client() -> reqwest::Client {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder().no_proxy().build().unwrap()
}

/// A request to the proxy with exactly `headers` (plus content-type when a body is sent).
fn send(h: &ProxyHandle, method: &str, path: &str, headers: &[(&str, &str)], body: Option<Vec<u8>>) -> (u16, HeaderMap, Vec<u8>) {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let m = reqwest::Method::from_bytes(method.as_bytes()).unwrap();
        let mut rb = http_client().request(m, h.url().join(path).unwrap());
        for (k, v) in headers {
            rb = rb.header(*k, *v);
        }
        if let Some(b) = body {
            rb = rb.header("content-type", "application/json").body(b);
        }
        let r = rb.send().await.unwrap();
        let s = r.status().as_u16();
        let hd = r.headers().clone();
        (s, hd, r.bytes().await.unwrap().to_vec())
    })
}

fn auth(g: &SessionGrant) -> Vec<(&str, &str)> {
    vec![("x-api-key", g.token.as_str()), ("x-zygo-session", g.session.as_str())]
}

fn pt(g: &SessionGrant) -> Vec<(&str, &str)> {
    vec![("x-zygo-token", g.token.as_str()), ("x-zygo-session", g.session.as_str())]
}

fn req_body(role: &str) -> Value {
    json!({"model":role,"max_tokens":64,"stream":true,"messages":[{"role":"user","content":"hi"}]})
}

/// POSTs `body` with the session headers and `extra`.
fn post_body(t: &T, g: &SessionGrant, body: &Value, extra: &[(&str, &str)]) -> (u16, HeaderMap, Vec<u8>) {
    let mut h = auth(g);
    h.extend_from_slice(extra);
    t.n.set(t.n.get() + 1);
    send(&t.h, "POST", M, &h, Some(body.to_string().into_bytes()))
}

fn post(t: &T, g: &SessionGrant, role: &str, extra: &[(&str, &str)]) -> (u16, HeaderMap, Vec<u8>) {
    post_body(t, g, &req_body(role), extra)
}

use zygo_core::session_dir::SessionDir;
use zygo_proxy::client::{ClientError, SessionClient};

#[test]
fn handoff_client_exposes_conversation_counter() {
    let _: fn(&SessionClient) -> Result<Option<u64>, ClientError> = SessionClient::handoff_turns;
    let _: fn(&SessionClient, &str) -> Result<(), ClientError> = SessionClient::start_conversation;
}

#[test]
fn recorded_lead_shapes_are_positively_classified() {
    let samples: serde_json::Value = serde_json::from_str(include_str!("../../../fixtures/claude-code/requests/handoff-lead.json")).unwrap();
    let samples = samples.as_array().unwrap();
    assert_eq!(samples.len(), 4);
    for mode in ["outside", "inside"] {
        for phase in ["original", "successor"] {
            let sample = samples.iter().find(|s| s["mode"] == mode && s["phase"] == phase).unwrap();
            assert_eq!(sample["route"], "/v1/messages");
            assert_eq!(sample["class"], "main");
            assert_eq!(sample["worker_marker_present"], false);
        }
    }
}

fn client(t: &T, g: &SessionGrant) -> SessionClient {
    let dir = t.d.path().join(&g.session);
    let sd = SessionDir::new(dir.clone());
    sd.create().unwrap();
    sd.write_token(&g.token).unwrap();
    std::fs::write(sd.url(), t.h.url().as_str()).unwrap();
    SessionClient::from_session_dir(&dir).unwrap()
}

fn status_wire(t: &T, g: &SessionGrant) -> Value {
    let path = format!("v1/zygo/sessions/{}/status", g.session);
    let bearer = format!("Bearer {}", g.token);
    let (status, _, body) = send(&t.h, "GET", &path, &[("authorization", &bearer), ("x-zygo-session", &g.session)], None);
    assert_eq!(status, 200);
    serde_json::from_slice(&body).unwrap()
}

fn successful_stream() -> String {
    sse(&[
        (
            "message_start",
            json!({"message":{"id":"m","type":"message","role":"assistant","model":"test","content":[],"usage":{"input_tokens":12,"output_tokens":0}}}),
        ),
        ("content_block_start", json!({"index":0,"content_block":{"type":"tool_use","id":"a","name":"one","input":{}}})),
        ("content_block_stop", json!({"index":0})),
        ("content_block_start", json!({"index":1,"content_block":{"type":"tool_use","id":"b","name":"two","input":{}}})),
        ("content_block_stop", json!({"index":1})),
        ("message_delta", json!({"delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":3}})),
        ("message_stop", json!({})),
    ])
}

fn buffered() -> Value {
    json!({"id":"m","type":"message","role":"assistant","model":"test","content":[{"type":"tool_use","id":"a","name":"one","input":{}},{"type":"tool_use","id":"b","name":"two","input":{}}],"stop_reason":"tool_use","usage":{"input_tokens":12,"output_tokens":3}})
}

fn request(t: &T, g: &SessionGrant, reply: Reply, stream: bool, headers: &[(&str, &str)]) -> u16 {
    t.up.script("/c", vec![reply]);
    let mut body = req_body("lead");
    body["stream"] = json!(stream);
    post_body(t, g, &body, headers).0
}

#[test]
fn actual_route_counts_leads_and_excludes_other_requests() {
    let t = setup("claude-t-1");
    let g = grant(&t, "claude-code".parse().unwrap());
    let other = grant(&t, "claude-code".parse().unwrap());
    let c = client(&t, &g);
    let c2 = client(&t, &other);
    c.start_conversation("first").unwrap();
    c2.start_conversation("other").unwrap();
    let shapes: Value = serde_json::from_str(include_str!("../../../fixtures/claude-code/requests/handoff-lead.json")).unwrap();
    let q5: Value = serde_json::from_str(include_str!("../../../fixtures/claude-code/requests/q5-hint-headers.json")).unwrap();
    let main = q5["by_request_class"]["main"]["headers"]["x-claude-code-request-class"]["values"][0].as_str().unwrap();
    let worker = q5["by_request_class"]["subagent"]["headers"]["x-claude-code-request-class"]["values"][0].as_str().unwrap();
    for (index, sample) in shapes.as_array().unwrap().iter().enumerate() {
        assert_eq!(sample["class"], main);
        assert_eq!(sample["worker_marker_present"], false);
        let stream = index % 2 == 0;
        let reply = if stream { sse_reply(&successful_stream()) } else { json_reply(buffered()) };
        assert_eq!(request(&t, &g, reply, stream, &[("x-claude-code-request-class", main)]), 200);
        assert_eq!(c.handoff_turns().unwrap(), Some(index as u64 + 1));
        assert_eq!(status_wire(&t, &g)["handoff_turns"], index as u64 + 1);
    }
    let excluded: &[&[(&str, &str)]] = &[
        &[],
        &[("x-claude-code-request-class", worker), ("x-claude-code-agent-id", "worker")],
        &[("x-claude-code-request-class", "auxiliary")],
        &[("x-claude-code-request-class", "unknown")],
        &[("x-claude-code-request-class", "main"), ("x-claude-code-agent-id", "worker")],
        &[("x-claude-code-request-class", "compaction"), ("x-claude-code-compaction", "auto")],
    ];
    for headers in excluded {
        assert_eq!(request(&t, &g, json_reply(buffered()), false, headers), 200);
        assert_eq!(c.handoff_turns().unwrap(), Some(4));
    }
    t.up.script("/c", vec![json_reply(json!({"input_tokens": 5000}))]);
    let mut token_headers = auth(&g);
    token_headers.push(("x-claude-code-request-class", main));
    let token_body = json!({"model":"lead","messages":[{"role":"user","content":"hi"}]}).to_string().into_bytes();
    assert_eq!(send(&t.h, "POST", "anthropic/v1/messages/count_tokens", &token_headers, Some(token_body)).0, 200);
    assert_eq!(c.handoff_turns().unwrap(), Some(4));
    let path = format!("v1/zygo/sessions/{}/conversation", g.session);
    let other_bearer = format!("Bearer {}", other.token);
    let refused =
        send(&t.h, "POST", &path, &[("authorization", &other_bearer), ("x-zygo-session", &g.session)], Some(br#"{"id":"forged"}"#.to_vec()));
    assert_ne!(refused.0, 200);
    assert_eq!(c.handoff_turns().unwrap(), Some(4));
    let mut rejected = json_reply(json!({"type":"error"}));
    rejected.status = 400;
    assert_eq!(request(&t, &g, rejected, false, &[("x-claude-code-request-class", main)]), 400);
    let incomplete = sse(&[("message_start", json!({"message":{"usage":{"input_tokens":12}}}))]);
    assert_eq!(request(&t, &g, sse_reply(&incomplete), true, &[("x-claude-code-request-class", main)]), 200);
    let failed = sse(&[("error", json!({"error":{"type":"overloaded_error"}})), ("message_stop", json!({}))]);
    assert_eq!(request(&t, &g, sse_reply(&failed), true, &[("x-claude-code-request-class", main)]), 200);
    assert_eq!(c.handoff_turns().unwrap(), Some(4));
    assert_eq!(request(&t, &g, json_reply(buffered()), false, &[("x-claude-code-request-class", main)]), 200);
    assert_eq!(c.handoff_turns().unwrap(), Some(5));
    c.start_conversation("first").unwrap();
    assert_eq!(c.handoff_turns().unwrap(), Some(5));
    let usage = c.status().unwrap().tokens_in.unwrap();
    assert!(usage > 0);
    c.start_conversation("second").unwrap();
    assert_eq!(c.handoff_turns().unwrap(), Some(0));
    assert_eq!(c.status().unwrap().tokens_in, Some(usage));
    assert_eq!(c2.handoff_turns().unwrap(), Some(0));
}

#[test]
fn late_completed_stream_cannot_charge_new_generation() {
    let t = setup("claude-t-1");
    let g = grant(&t, "claude-code".parse().unwrap());
    let c = client(&t, &g);
    c.start_conversation("old").unwrap();
    let gate = Arc::new(tokio::sync::Notify::new());
    let mut reply = sse_reply(&sse(&[("message_start", json!({"message":{"usage":{"input_tokens":12}}}))]));
    reply.gate = Some(gate.clone());
    t.up.script("/c", vec![reply]);
    let url = t.h.url().join(M).unwrap();
    let token = g.token.clone();
    let session = g.session.clone();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let mut response = http_client()
                .post(url)
                .header("x-api-key", token)
                .header("x-zygo-session", session)
                .header("x-claude-code-request-class", "main")
                .json(&req_body("lead"))
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), 200);
            assert!(response.chunk().await.unwrap().is_some());
            ready_tx.send(()).unwrap();
            while response.chunk().await.unwrap().is_some() {}
        });
    });
    ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    c.start_conversation("new").unwrap();
    gate.notify_one();
    thread.join().unwrap();
    assert_eq!(c.handoff_turns().unwrap(), Some(0));
}
