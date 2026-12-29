#![allow(dead_code, unused_imports)]
use serde_json::{json, Value};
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
use tempfile::TempDir;
use zygo_config::keys::Secret;
use zygo_config::{load, KeyRef, LoadContext, Merged};
use zygo_core::ids::ulid;
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_proxy::provider::KeyResolver;
use zygo_proxy::redact_stage::RedactLimits;
use zygo_proxy::server::StartOpts;
use zygo_proxy::session::{LaunchMode, ManualClock, SessionGrant, SessionRequest};
use zygo_proxy::{Proxy, ProxyHandle};
use zygo_redact::DeadlinePolicy;
use zygo_usage::{RequestRow, Store};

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

/// A chat chunk with id `chatcmpl-1` and model `up-fc`.
fn chunk(rest: Value) -> String {
    let mut c = json!({"id":"chatcmpl-1","object":"chat.completion.chunk","model":"up-fc"});
    for (k, v) in rest.as_object().unwrap() {
        c[k] = v.clone();
    }
    format!("data: {c}\n\n")
}

fn chat_delta(d: Value, finish: Value) -> String {
    chunk(json!({"choices":[{"index":0,"delta":d,"finish_reason":finish}]}))
}

const DONE: &str = "data: [DONE]\n\n";
const M: &str = "anthropic/v1/messages";
const ANTH_SSE: &str = concat!(
    "event: message_start\n",
    r#"data: {"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","content":[],"usage":{"input_tokens":120,"cache_read_input_tokens":30,"cache_creation_input_tokens":7,"output_tokens":1}}}"#,
    "\n\n",
    "event: message_delta\n",
    r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":42}}"#,
    "\n\n",
    "event: message_stop\n",
    r#"data: {"type":"message_stop"}"#,
    "\n\n",
);
/// §20 #25 value; not credential-shaped (two digits must follow `oat`).
const OAT_BEARER: &str = "Bearer sk-ant-oat-x";

#[derive(Clone)]
struct Reply {
    status: u16,
    ctype: &'static str,
    body: String,
}

fn sse_reply(s: &str) -> Reply {
    Reply { status: 200, ctype: "text/event-stream", body: s.into() }
}

fn json_reply(status: u16, v: Value) -> Reply {
    Reply { status, ctype: "application/json", body: v.to_string() }
}

/// The content type that makes the fake upstream fail after the body's first third.
const CUT: &str = "application/json; test=cut";

/// A 200 JSON reply whose body read fails mid-body.
fn cut_reply(v: Value) -> Reply {
    Reply { status: 200, ctype: CUT, body: v.to_string() }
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

/// The scripted reply for the path's prefix (default `ANTH_SSE`), in 3 chunks at byte thirds.
async fn upstream_handler(st: Arc<UpState>, req: Request) -> Response {
    let path = req.uri().path_and_query().map(|p| p.as_str().to_string()).unwrap_or_default();
    let body = axum::body::to_bytes(req.into_body(), usize::MAX).await.unwrap().to_vec();
    let p = prefix(&path);
    st.got.lock().unwrap().push(Got { path, body });
    let r = st.script.lock().unwrap().get_mut(&p).and_then(|q| q.pop_front()).unwrap_or_else(|| sse_reply(ANTH_SSE));
    let b = r.body.into_bytes();
    let (a, c) = (b.len() / 3, 2 * b.len() / 3);
    let parts: Vec<Result<Bytes, std::io::Error>> = [&b[..a], &b[a..c], &b[c..]].iter().map(|s| Ok(Bytes::copy_from_slice(s))).collect();
    let body = if r.ctype == CUT {
        // The first third, then (after one yield, so the headers are flushed first) a read error.
        let cut = futures_util::stream::once(async {
            tokio::task::yield_now().await;
            Err::<Bytes, _>(std::io::Error::other("cut"))
        });
        Body::from_stream(futures_util::StreamExt::chain(futures_util::stream::iter(parts.into_iter().take(1)), cut))
    } else {
        Body::from_stream(futures_util::stream::iter(parts))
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
    fn count(&self, p: &str) -> usize {
        self.got().iter().filter(|g| prefix(&g.path) == p).count()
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

/// One `[[model.route]]` and its `[provider.<name>]` entry; an `openai*` provider has `key = "keychain:k-oai"`.
fn prov(name: &str, url: &str, dialects: &str, upstream: &str) -> String {
    let key = if dialects.contains("openai") { "key = \"keychain:k-oai\"\n" } else { "" };
    format!("[[model.route]]\nprovider = \"{name}\"\nupstream_model = \"{upstream}\"\n[provider.{name}]\nbase_url = \"{url}\"\ndialects = {dialects}\n{key}\n")
}

const F: &str =
    "[model.facts]\nreasoning = \"always\"\neffort_levels = [\"low\",\"medium\",\"high\"]\nmax_output_tokens = 128000\ncontext_window = 200000\n\
sampling = true\nvision = true\nstructured_output = \"native\"\nforced_tool_choice = true\n\n";

fn model(id: &str, facts: bool, p: String) -> String {
    format!("[[model]]\nid = \"{id}\"\n{}{p}\n", if facts { F } else { "" })
}

fn config(u: &str, strict: bool) -> String {
    let (o, c, a) = ("[\"openai\"]", "[\"openai-chat\"]", "[\"anthropic\"]");
    let mut t = format!("[proxy]\nstrict_schemas = {strict}\n\n[role.code]\nmodel = \"f-oai\"\n\n");
    t += &model("f-oai", true, prov("p-f", &format!("{u}/f"), o, "up-f"));
    t += &model("retry", true, format!("{}{}", prov("p-r1", &format!("{u}/r1"), o, "up-r1"), prov("p-r2", &format!("{u}/r2"), o, "up-r2")));
    t += &model("limited", true, prov("p-l", &format!("{u}/l"), o, "up-l")).replace("[\"low\",\"medium\",\"high\"]", "[\"low\",\"high\"]");
    t += &model("high-only", true, prov("p-h", &format!("{u}/h"), o, "up-h")).replace("[\"low\",\"medium\",\"high\"]", "[\"high\"]");
    t += &model("f-chat", true, prov("p-fc", &format!("{u}/fc"), c, "up-fc"));
    t += &model("n-oai", false, prov("p-n", &format!("{u}/n"), o, "up-n"));
    t += &model("a-anth", false, prov("p-a", &format!("{u}/a"), a, "a-anth"));
    t += &model("pt-oai", false, prov("p-pt", &format!("{u}/pt"), o, "claude-test-1"));
    // `claude-test-1` on the built-in `claude` provider (the client's login, A§5.1); `p-pt` serves the same upstream
    // model on `openai`.
    t += "[[model]]\nid = \"claude-test-1\"\n[[model.route]]\nprovider = \"claude\"\nupstream_model = \"claude-test-1\"\n\n";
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
}

fn setup(strict: bool) -> T {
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
    let h = Proxy::start_local_with(Arc::new(cfg(&d, &config(&up.url(), strict))), o).unwrap();
    T { d, up, anth, h }
}

/// `login`: a login-mode session (A§5.4), else key mode.
fn grant(t: &T, login: bool) -> SessionGrant {
    t.h.create_session(SessionRequest {
        agent: "claude-code".parse::<Agent>().unwrap(),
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

fn post(t: &T, g: &SessionGrant, body: &Value) -> (u16, HeaderMap, Vec<u8>) {
    send(&t.h, "POST", M, &auth(g), Some(body.to_string().into_bytes()))
}

#[test]
fn compaction_caps_high() {
    let t = setup(false);
    let g = grant(&t, false);
    t.up.script(
        "/f",
        vec![json_reply(
            200,
            json!({"id":"resp_1","object":"response","status":"completed","model":"up-f","output":[],"usage":{"input_tokens":1,"output_tokens":1}}),
        )],
    );
    let body = json!({"model":"f-oai","max_tokens":100,"messages":[{"role":"user","content":"hello"}],"output_config":{"effort":"high"}});
    let mut headers = auth(&g);
    headers.push(("x-claude-code-compaction", "auto"));
    let _ = send(&t.h, "POST", M, &headers, Some(body.to_string().into_bytes()));
    let sent: Value = serde_json::from_slice(&t.up.at("/f").body).unwrap();
    assert_eq!(sent["reasoning"]["effort"], "medium");
}

#[test]
fn limits_and_native_routes() {
    let t = setup(false);
    let g = grant(&t, false);
    let mut headers = auth(&g);
    headers.push(("x-claude-code-compaction", "auto"));
    let mut b = json!({"model":"f-oai","max_tokens":100,"messages":[{"role":"user","content":"hello"}]});
    for (effort, expected) in [(Some("high"), Some("medium")), (Some("medium"), Some("medium")), (Some("low"), Some("low")), (None, None)] {
        if let Some(e) = effort {
            b["output_config"] = json!({"effort":e});
        } else {
            b.as_object_mut().unwrap().remove("output_config");
        }
        let _ = send(&t.h, "POST", M, &headers, Some(b.to_string().into_bytes()));
        let sent: Value = serde_json::from_slice(&t.up.at("/f").body).unwrap();
        assert_eq!(sent.pointer("/reasoning/effort").and_then(Value::as_str), expected);
    }
    b["output_config"] = json!({"effort":"high"});
    b["thinking"] = json!({"type":"disabled"});
    let _ = send(&t.h, "POST", M, &headers, Some(b.to_string().into_bytes()));
    let sent: Value = serde_json::from_slice(&t.up.at("/f").body).unwrap();
    assert!(sent.pointer("/reasoning/effort").and_then(Value::as_str).is_none_or(|e| e == "none"));
    b.as_object_mut().unwrap().remove("thinking");
    let mut lead = auth(&g);
    lead.push(("x-claude-code-request-class", "main"));
    let _ = send(&t.h, "POST", M, &lead, Some(b.to_string().into_bytes()));
    let sent: Value = serde_json::from_slice(&t.up.at("/f").body).unwrap();
    assert_eq!(sent["reasoning"]["effort"], "high");
    b["model"] = json!("limited");
    let _ = send(&t.h, "POST", M, &headers, Some(b.to_string().into_bytes()));
    let sent: Value = serde_json::from_slice(&t.up.at("/l").body).unwrap();
    assert_eq!(sent["reasoning"]["effort"], "low");
    b["model"] = json!("high-only");
    b["output_config"]["effort"] = json!("low");
    let _ = send(&t.h, "POST", M, &headers, Some(b.to_string().into_bytes()));
    let sent: Value = serde_json::from_slice(&t.up.at("/h").body).unwrap();
    assert!(sent.pointer("/reasoning/effort").is_none());
    b["output_config"]["effort"] = json!("high");
    b["output_config"]["effort"] = json!("high");
    let _ = send(&t.h, "POST", M, &headers, Some(b.to_string().into_bytes()));
    let sent: Value = serde_json::from_slice(&t.up.at("/h").body).unwrap();
    assert!(sent.pointer("/reasoning/effort").is_none());
    b["model"] = json!("f-chat");
    let _ = send(&t.h, "POST", M, &headers, Some(b.to_string().into_bytes()));
    let sent: Value = serde_json::from_slice(&t.up.at("/fc").body).unwrap();
    assert_eq!(sent["reasoning_effort"], "medium");
    b["model"] = json!("a-anth");
    let _ = send(&t.h, "POST", M, &headers, Some(b.to_string().into_bytes()));
    let sent: Value = serde_json::from_slice(&t.up.at("/a").body).unwrap();
    assert_eq!(sent["output_config"]["effort"], "high");
}

#[test]
fn retries_limit_each_attempt() {
    let t = setup(false);
    let g = grant(&t, false);
    t.up.script("/r1", vec![json_reply(500, json!({"error":"retry"}))]);
    t.up.script(
        "/r2",
        vec![json_reply(
            200,
            json!({"id":"resp_1","object":"response","status":"completed","model":"up-r2","output":[],"usage":{"input_tokens":1,"output_tokens":1}}),
        )],
    );
    let b = json!({"model":"retry","max_tokens":100,"stream":false,"messages":[{"role":"user","content":"hello"}],"output_config":{"effort":"high"}});
    let mut headers = auth(&g);
    headers.push(("x-claude-code-compaction", "auto"));
    let (status, _, _) = send(&t.h, "POST", M, &headers, Some(b.to_string().into_bytes()));
    assert_eq!(status, 200);
    for p in ["/r1", "/r2"] {
        let sent: Value = serde_json::from_slice(&t.up.at(p).body).unwrap();
        assert_eq!(sent["reasoning"]["effort"], "medium");
    }
}

#[path = "support/codex.rs"]
mod codex_support;

mod codex_cases {
    #![allow(dead_code, unused_imports)]
    use super::codex_support as support;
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
    use zygo_proxy::kind::codex::{self, account_dir, read_login, state, LoginState};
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
    #[test]
    fn collected_codex_compaction_keeps_forced_fields() {
        let t = setup();
        let g = grant(&t);
        let mut b = mb("code", false);
        b["output_config"] = json!({"effort":"high"});
        let r = send(
            &t,
            &[
                ("x-zygo-token", g.token.as_str()),
                ("x-zygo-session", g.session.as_str()),
                ("authorization", BEARER),
                ("x-claude-code-compaction", "auto"),
            ],
            &b,
        );
        assert_eq!(r.0, 200);
        let out = t.cx.got()[0].json();
        assert_eq!(out["reasoning"]["effort"], "medium");
        assert_eq!(out["reasoning"]["context"], "all_turns");
        assert!(out["reasoning"].get("summary").is_none());
        assert_eq!(out["store"], false);
        assert_eq!(out["stream"], true);
        assert_eq!(out["parallel_tool_calls"], false);
    }
}

#[test]
fn native_responses_is_not_capped() {
    let t = setup(false);
    let g = grant(&t, false);
    let mut headers = auth(&g);
    headers.push(("x-claude-code-compaction", "auto"));
    let b = json!({"model":"f-oai","input":"hello","reasoning":{"effort":"high"}});
    let _ = send(&t.h, "POST", "openai/v1/responses", &headers, Some(b.to_string().into_bytes()));
    let sent: Value = serde_json::from_slice(&t.up.at("/f").body).unwrap();
    assert_eq!(sent["reasoning"]["effort"], "high");
}
