//! The `claude` kind (auth providers design A§5.1 row `claude`, A§5.4 items 5 and 6, A§5.5, A§5.8; A-D16, A-D20,
//! A-D21, A-D28): a request that resolves to a `claude` route goes out on the client's login, only to the login's
//! host, in a session that resolves roles. Made from the N17 passthrough tests (§12.2, §12.4, §12.5; §20 #25, #26
//! local part, #27). Fake upstreams on 127.0.0.1; `api.anthropic.com` is resolved to a loopback fake through
//! `upstream_test`, so no real port 443 is used. Sample credentials are built at run time or are not
//! credential-shaped.
#![allow(dead_code)]
use axum::extract::Request;
use axum::response::Response;
use bytes::Bytes;
use futures_util::StreamExt;
use http::HeaderMap;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;
use zygo_config::keys::Secret;
use zygo_config::profile::Profile;
use zygo_config::{load, CustomRole, Dialect, KeyRef, LoadContext, Provider, ProviderKind as Kind};
use zygo_core::{ids::ulid, paths::Paths, Agent};
use zygo_proxy::client::SessionStatus;
use zygo_proxy::errors::ZygoError;
use zygo_proxy::identity::session_token_invalid;
use zygo_proxy::kind::claude::{no_login, CredentialType, CLAUDE_AI, TYPES};
use zygo_proxy::kind::{self, Credential, Missing};
use zygo_proxy::pipeline::{ModelRoute, Pipeline, RequestCtx, Stage};
use zygo_proxy::provider::{KeyResolver, ProviderStage};
use zygo_proxy::redact_stage::RedactLimits;
use zygo_proxy::resolve::ResolveStage;
use zygo_proxy::server::StartOpts;
use zygo_proxy::session::{LaunchMode, ManualClock, SessionGrant, SessionRequest};
use zygo_proxy::tee::UsageHold;
use zygo_proxy::{Proxy, ProxyHandle, Url};
use zygo_redact::DeadlinePolicy;
use zygo_usage::{RedactionCount, RequestRow, Store, UpstreamErrorRow};

const M: &str = "anthropic/v1/messages";
const CT: &str = "anthropic/v1/messages/count_tokens";
const MODELS: &str = "anthropic/v1/models";
/// The §20 #25 values; not credential-shaped (two digits must follow `oat`).
const OAT: &str = "sk-ant-oat-x";
const BEARER: &str = "Bearer sk-ant-oat-x";
const FINAL: (&str, &str) = ("x-claude-code-agent-id", "final");

#[derive(Debug, Clone)]
struct Got {
    path: String,
    headers: HeaderMap,
    body: Vec<u8>,
}

/// The reply body of a new `Upstream`.
const REPLY: &str = r#"{"id":"m","type":"message","role":"assistant","content":[],"usage":{"input_tokens":11,"output_tokens":22}}"#;

struct Upstream {
    addr: SocketAddr,
    got: Arc<Mutex<Vec<Got>>>,
    reply: Arc<Mutex<String>>,
    status: Arc<Mutex<u16>>,
    headers: Arc<Mutex<Vec<(String, String)>>>,
    /// The reply's content type; `application/json` until `answer_raw`.
    ctype: Arc<Mutex<String>>,
    /// The reply body stays open after its bytes (`answer_hang`).
    hang: Arc<Mutex<bool>>,
    /// The reply body fails (a read error) 100 ms after its bytes (`answer_reset`).
    reset: Arc<Mutex<bool>>,
    _stop: tokio::sync::oneshot::Sender<()>,
}
impl Upstream {
    /// 127.0.0.1:0, own runtime thread; every request is recorded and answered 200 JSON (`REPLY` until `reply`;
    /// status, extra headers and body until `answer`).
    fn start() -> Upstream {
        let got: Arc<Mutex<Vec<Got>>> = Arc::default();
        let reply = Arc::new(Mutex::new(REPLY.to_string()));
        let status = Arc::new(Mutex::new(200u16));
        let headers: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
        let ctype = Arc::new(Mutex::new("application/json".to_string()));
        let hang = Arc::new(Mutex::new(false));
        let reset = Arc::new(Mutex::new(false));
        let (r2, s2, h2, c2, k2, e2) = (reply.clone(), status.clone(), headers.clone(), ctype.clone(), hang.clone(), reset.clone());
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.set_nonblocking(true).unwrap();
        let addr = l.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let g2 = got.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
            rt.block_on(async move {
                let l = tokio::net::TcpListener::from_std(l).unwrap();
                let app = axum::Router::new().fallback(move |req: Request| {
                    let (g3, r3, s3, h3, c3, k3, e3) = (g2.clone(), r2.clone(), s2.clone(), h2.clone(), c2.clone(), k2.clone(), e2.clone());
                    async move {
                        let path = req.uri().path_and_query().map(|p| p.as_str().to_string()).unwrap_or_default();
                        let headers = req.headers().clone();
                        let body = axum::body::to_bytes(req.into_body(), usize::MAX).await.unwrap().to_vec();
                        g3.lock().unwrap().push(Got { path, headers, body });
                        let ct = c3.lock().unwrap().clone();
                        let mut b = Response::builder().status(*s3.lock().unwrap()).header("content-type", ct);
                        for (k, v) in h3.lock().unwrap().iter() {
                            b = b.header(k.as_str(), v.as_str());
                        }
                        let body = r3.lock().unwrap().clone();
                        let body = if *k3.lock().unwrap() {
                            let first = futures_util::stream::once(async move { Ok::<Bytes, std::io::Error>(Bytes::from(body)) });
                            axum::body::Body::from_stream(first.chain(futures_util::stream::pending()))
                        } else if *e3.lock().unwrap() {
                            let first = futures_util::stream::once(async move { Ok::<Bytes, std::io::Error>(Bytes::from(body)) });
                            let fail = futures_util::stream::once(async {
                                tokio::time::sleep(Duration::from_millis(100)).await;
                                Err::<Bytes, std::io::Error>(std::io::Error::other("upstream reset"))
                            });
                            axum::body::Body::from_stream(first.chain(fail))
                        } else {
                            axum::body::Body::from(body)
                        };
                        b.body(body).unwrap()
                    }
                });
                tokio::select! {
                    _ = async { axum::serve(l, app).await } => {}
                    _ = rx => {}
                }
            });
        });
        Upstream { addr, got, reply, status, headers, ctype, hang, reset, _stop: tx }
    }
    /// Every later request is answered with `body`.
    fn reply(&self, body: &Value) {
        *self.reply.lock().unwrap() = body.to_string();
    }
    /// Every later request is answered with `status`, `headers` (after `content-type`) and `body`.
    fn answer(&self, status: u16, headers: &[(&str, &str)], body: &Value) {
        *self.status.lock().unwrap() = status;
        *self.headers.lock().unwrap() = headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        self.reply(body);
    }
    /// Every later request is answered with `status`, no extra header, content type `ctype` and the raw `body`.
    fn answer_raw(&self, status: u16, ctype: &str, body: &str) {
        *self.status.lock().unwrap() = status;
        self.headers.lock().unwrap().clear();
        *self.ctype.lock().unwrap() = ctype.to_string();
        *self.reply.lock().unwrap() = body.to_string();
    }
    /// Every later request is answered with `status` and the JSON content type; the body is `head`, then the stream
    /// stays open (no end).
    fn answer_hang(&self, status: u16, head: &str) {
        self.answer_raw(status, "application/json", head);
        *self.hang.lock().unwrap() = true;
    }
    /// Every later request is answered with `status` and the JSON content type; the body is `head`, then a read error
    /// (the connection is reset, no body end).
    fn answer_reset(&self, status: u16, head: &str) {
        self.answer_raw(status, "application/json", head);
        *self.reset.lock().unwrap() = true;
    }
    fn port(&self) -> u16 {
        self.addr.port()
    }
    fn got(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }
    /// The last recorded request whose path starts with `prefix`.
    fn at(&self, prefix: &str) -> Got {
        self.got().into_iter().rev().find(|g| g.path.starts_with(prefix)).expect("a recorded request")
    }
}

/// The value of `keychain:k-space`: a key configured with a trailing space (RS-14 round 2 G2).
const SPACE_KEY: &str = "test-key-space-0123456789 ";

/// Counts every key lookup; `keychain:k-same` and `keychain:k-space` resolve, every other name is absent.
#[derive(Default)]
struct CountKeys {
    calls: AtomicUsize,
}
impl KeyResolver for CountKeys {
    fn resolve(&self, r: &KeyRef) -> Option<Secret> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match r {
            KeyRef::Keychain(n) if n == "k-same" => Some(Secret::new("test-key-same")),
            KeyRef::Keychain(n) if n == "k-space" => Some(Secret::new(SPACE_KEY)),
            _ => None,
        }
    }
}

struct T {
    d: TempDir,
    up: Upstream,
    anth: Upstream,
    c: Arc<ManualClock>,
    keys: Arc<CountKeys>,
    h: ProxyHandle,
}

/// One `[[model.route]]` and its `[provider.<name>]` entry (kind `api-key`); `more` adds lines to the entry or a route
/// table after it.
fn prov(name: &str, url: &str, upstream: &str, more: &str) -> String {
    format!("[[model.route]]\nprovider = \"{name}\"\nupstream_model = \"{upstream}\"\n[provider.{name}]\nbase_url = \"{url}\"\ndialects = [\"anthropic\"]\n{more}\n")
}
/// One `[[model.route]]` to the provider `name` (defined elsewhere: the built-in `claude`, or `extra`).
fn route(name: &str, upstream: &str) -> String {
    format!("[[model.route]]\nprovider = \"{name}\"\nupstream_model = \"{upstream}\"\n")
}
fn model(id: &str, provs: &[String]) -> String {
    format!("[[model]]\nid = \"{id}\"\n{}\n", provs.concat())
}

/// The user config of the harness; `extra` is appended last. Roles: `code` on `test-same` (an `api-key` provider on
/// `up`), `lead` pinned to `claude-test-1@claude`, `mixed` on `test-mix`. `claude-test-1` lists `p-anth` (priced, its
/// key absent: it always drops) before the built-in `claude`; `test-mix` lists `claude` before `p-mix` (on `up`, keyed);
/// `test-off` routes to `claude-off`, a disabled `claude` provider.
fn config(u: &str, extra: &str) -> String {
    let prices = "[model.route.price_usd_per_mtok]\ninput = 4.0\noutput = 20.0\ncache_read = 0.2\ncache_write = 8.0\n";
    let mut t =
        String::from("[role.code]\nmodel = \"test-same\"\n[role.lead]\nmodel = \"claude-test-1@claude\"\n[role.mixed]\nmodel = \"test-mix\"\n\n");
    t += &model("test-same", &[prov("p-same", &format!("{u}/same"), "test-same", "key = \"keychain:k-same\"\n")]);
    t += &model(
        "claude-test-1",
        &[prov("p-anth", &format!("{u}/anth"), "claude-test-1", &format!("key = \"keychain:k-absent\"\n{prices}")), route("claude", "claude-test-1")],
    );
    t += &model("test-mix", &[route("claude", "claude-mix-1"), prov("p-mix", &format!("{u}/mix"), "up-mix", "key = \"keychain:k-same\"\n")]);
    t += &model("test-off", &[route("claude-off", "claude-off-1")]);
    t += "[provider.claude-off]\nkind = \"claude\"\nenabled = false\n\n";
    t += "[[redaction.pattern]]\nid = \"tracer_block\"\npattern = \"TRACERBLOCK_[0-9]{6}\"\naction = \"block\"\n\n";
    t + extra
}

/// A pass that must finish never hits its deadline.
fn generous() -> RedactLimits {
    RedactLimits {
        secret: DeadlinePolicy { base: Duration::from_secs(60), per_mib: Duration::ZERO, expire_after_scans: None },
        content_budget: Duration::from_secs(60),
        ..Default::default()
    }
}

fn setup(extra: &str) -> T {
    setup_with(extra, None)
}

/// `setup`, with `pipeline` in place of the default stage list. `{UP}` in `extra` is the URL of `up`.
fn setup_with(extra: &str, pipeline: Option<Pipeline>) -> T {
    setup_full(extra, pipeline, None)
}

/// `setup_with`, and `hold` as the usage writer's hold: no row is written until `release`.
fn setup_full(extra: &str, pipeline: Option<Pipeline>, hold: Option<Arc<UsageHold>>) -> T {
    setup_limits(extra, pipeline, hold, generous())
}

/// `setup_full`, with `limits` as the redaction deadlines in place of `generous()`.
fn setup_limits(extra: &str, pipeline: Option<Pipeline>, hold: Option<Arc<UsageHold>>, limits: RedactLimits) -> T {
    let d = TempDir::new().unwrap();
    let (up, anth) = (Upstream::start(), Upstream::start());
    let p = d.path();
    let u = format!("http://127.0.0.1:{}", up.port());
    std::fs::write(p.join("config.toml"), config(&u, &extra.replace("{UP}", &u))).unwrap();
    let paths = Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    };
    let cfg = load(&LoadContext { paths, repo: None, team: None }).unwrap();
    let c = ManualClock::new();
    let keys = Arc::new(CountKeys::default());
    let o = StartOpts {
        clock: c.clone(),
        keys: keys.clone(),
        usage_db: Some(p.join("data/usage.db")),
        upstream_test: Some(vec![("api.anthropic.com".into(), anth.addr)]),
        redact_limits: Some(limits),
        pipeline,
        usage_hold: hold,
        ..Default::default()
    };
    let h = Proxy::start_local_with(Arc::new(cfg), o).unwrap();
    T { d, up, anth, c, keys, h }
}

/// A session of `agent`; `login`: login mode (A§5.4), else key mode.
fn grant(t: &T, agent: Agent, login: bool) -> SessionGrant {
    grant_profile(t, agent, login, None)
}
fn grant_profile(t: &T, agent: Agent, login: bool, profile: Option<Profile>) -> SessionGrant {
    t.h.create_session(SessionRequest {
        agent,
        agent_version: "2.1.328".into(),
        profile,
        mode: if login { LaunchMode::Login } else { LaunchMode::Key },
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
fn pt(g: &SessionGrant) -> Vec<(&str, &str)> {
    vec![("x-zygo-token", g.token.as_str()), ("x-zygo-session", g.session.as_str())]
}
/// A `RequestCtx` as stage 2 sees it.
fn ctx(g: &SessionGrant, t: &T, b: Value) -> RequestCtx {
    let s = t.h.session(&g.session).unwrap();
    RequestCtx {
        cfg: s.cfg.clone(),
        session: s,
        route: ModelRoute::Messages,
        dialect: Dialect::Anthropic,
        headers: HeaderMap::new(),
        raw: Bytes::new(),
        body: b,
        changed: false,
        resolved: None,
        candidates: vec![],
        adjustments: vec![],
        redactions: BTreeMap::new(),
        redacted: false,
        line_mode: false,
        plugin_line_mode: false,
    }
}
fn hm(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut h = HeaderMap::new();
    for (k, v) in pairs {
        h.append(http::header::HeaderName::from_bytes(k.as_bytes()).unwrap(), v.parse().unwrap());
    }
    h
}
fn sorted_names(h: &HeaderMap) -> Vec<String> {
    let mut v: Vec<String> = h.keys().map(|k| k.as_str().to_string()).collect();
    v.sort();
    v
}
fn hv<'a>(h: &'a HeaderMap, n: &str) -> &'a str {
    h.get(n).map(|v| v.to_str().unwrap()).unwrap_or("")
}
fn key_sample() -> String {
    ["sk-", "ant-api03-", &"Ab1_".repeat(24)].concat()
}
fn rows(t: &T, g: &SessionGrant) -> Vec<RequestRow> {
    Store::open(&t.d.path().join("data/usage.db")).unwrap().requests_for_session(&g.session).unwrap()
}
fn errs(t: &T, g: &SessionGrant) -> Vec<UpstreamErrorRow> {
    Store::open(&t.d.path().join("data/usage.db")).unwrap().upstream_errors(&g.session).unwrap()
}
fn has(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}
/// True when any recorded header value or body contains `OAT`.
fn oat_seen(up: &Upstream) -> bool {
    up.got().iter().any(|g| has(&g.body, OAT.as_bytes()) || g.headers.values().any(|v| has(v.as_bytes(), OAT.as_bytes())))
}
/// The bytes of every file under `dir` except the input `config.toml`.
fn read_all(dir: &std::path::Path) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(read_all(&p));
        } else if p.file_name().is_some_and(|n| n != "config.toml")
            && let Ok(b) = std::fs::read(&p)
        {
            out.push(b);
        }
    }
    out
}
/// (status, headers, body).
fn send(t: &T, method: &str, path: &str, headers: &[(&str, &str)], body: Option<Vec<u8>>) -> (u16, HeaderMap, Vec<u8>) {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let m = reqwest::Method::from_bytes(method.as_bytes()).unwrap();
        let c = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut rb = c.request(m, t.h.url().join(path).unwrap());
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
/// A messages body for `model`.
fn mb(model: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"model": model, "max_tokens": 8, "messages": [{"role":"user","content":"hi"}]})).unwrap()
}
/// POST with `pt(g)` + `authorization: BEARER` + `extra`.
fn post_pt(t: &T, g: &SessionGrant, path: &str, body: Vec<u8>, extra: &[(&str, &str)]) -> (u16, HeaderMap, Vec<u8>) {
    let mut hd = pt(g);
    hd.push(("authorization", BEARER));
    hd.extend_from_slice(extra);
    send(t, "POST", path, &hd, Some(body))
}
/// (status, error.type); asserts the Anthropic error shape.
fn st(r: &(u16, HeaderMap, Vec<u8>)) -> (u16, String) {
    let v: Value = serde_json::from_slice(&r.2).unwrap_or_else(|_| panic!("not JSON"));
    assert_eq!(v["type"], "error");
    assert!(v["error"]["message"].is_string());
    (r.0, v["error"]["type"].as_str().unwrap().to_string())
}
fn msg(r: &(u16, HeaderMap, Vec<u8>)) -> String {
    serde_json::from_slice::<Value>(&r.2).unwrap()["error"]["message"].as_str().unwrap().to_string()
}
fn no_login_r(r: &(u16, HeaderMap, Vec<u8>)) {
    assert_eq!(st(r), (401, "zygo_claude_no_login".to_string()));
    assert_eq!(msg(r), "the claude provider needs a claude.ai login (/login)");
}
fn token_invalid_r(r: &(u16, HeaderMap, Vec<u8>)) {
    assert_eq!(st(r), (401, "zygo_session_token_invalid".to_string()));
    assert_eq!(msg(r), "invalid session token; relaunch zygo claude");
}
/// Row-count rule: a last request with `FINAL`, then exactly `k` rows, the last one `final`, statuses in order.
fn final_rows(t: &T, g: &SessionGrant, k: u64, statuses: &[u16]) -> (Vec<RequestRow>, (u16, HeaderMap, Vec<u8>)) {
    let mut hd = pt(g);
    hd.extend_from_slice(&[("authorization", BEARER), FINAL]);
    let resp = send(t, "POST", M, &hd, Some(mb("claude-test-1")));
    assert_eq!(resp.0, 200);
    assert!(t.h.usage_written(k, Duration::from_secs(10)), "usage rows not written");
    let r = rows(t, g);
    assert_eq!(r.len() as u64, k);
    assert_eq!(r.last().unwrap().agent_id.as_deref(), Some("final"));
    assert_eq!(r.iter().map(|w| w.status).collect::<Vec<_>>(), statuses);
    (r, resp)
}

// ---- unit ----

#[test] // §12.2 row; §12.4 allowlist; reading 6 host match
fn unit_credential_type_row_and_allowlist() {
    assert_eq!(TYPES, &[CLAUDE_AI]);
    assert_eq!(
        (
            CLAUDE_AI.name,
            "claude-code".parse::<Agent>().unwrap().spec().passthrough_credential,
            CLAUDE_AI.upstream_host,
            CLAUDE_AI.dialect,
            CLAUDE_AI.header,
            CLAUDE_AI.scheme,
            CLAUDE_AI.prefix
        ),
        ("claude-ai", Some(CLAUDE_AI.name), "api.anthropic.com", Dialect::Anthropic, "authorization", "Bearer", "sk-ant-oat")
    );
    assert_eq!((CLAUDE_AI.refused, CLAUDE_AI.forwarded), (&["x-api-key"][..], &["authorization", "anthropic-beta"][..]));
    assert_eq!(
        (CredentialType::for_agent("claude-code".parse::<Agent>().unwrap()), CredentialType::for_agent("opencode".parse::<Agent>().unwrap())),
        (Some(&CLAUDE_AI), None)
    );
    for (h, ok) in [
        (hm(&[("authorization", BEARER)]), true),
        (hm(&[("authorization", "bearer sk-ant-oat-x")]), true),
        (hm(&[]), false),
        (hm(&[("x-api-key", OAT)]), false),
        (hm(&[("authorization", BEARER), ("x-api-key", "k")]), false),
        (hm(&[("authorization", "Bearer zyg_s_abc")]), false),
        (hm(&[("authorization", "Bearer other")]), false),
        (hm(&[("authorization", "Basic sk-ant-oat-x")]), false),
        (hm(&[("authorization", BEARER), ("authorization", BEARER)]), false),
    ] {
        assert_eq!(CLAUDE_AI.accepts(&h), ok, "{:?}", h.keys().collect::<Vec<_>>());
    }
    for (u, ok) in [
        ("https://api.anthropic.com/x", true),
        ("https://API.anthropic.com:443/x", true),
        ("http://api.anthropic.com:443/", true),
        ("http://API.anthropic.com:9/", false),
        ("https://api.anthropic.com:8443/", false),
        ("http://api.anthropic.com/", false),
        ("https://api.anthropic.com.evil.test/", false),
        ("https://xapi.anthropic.com/", false),
        ("https://evil-api.anthropic.com/", false),
        ("http://127.0.0.1:9/", false),
    ] {
        assert_eq!(CLAUDE_AI.host_matches(&Url::parse(u).unwrap()), ok, "{u}");
    }
    let (a, b) = (session_token_invalid(), no_login());
    assert_eq!((a.status.as_u16(), a.code, a.message.as_str()), (401, "zygo_session_token_invalid", "invalid session token; relaunch zygo claude"));
    assert_eq!(
        (b.status.as_u16(), b.code, b.message.as_str()),
        (401, "zygo_claude_no_login", "the claude provider needs a claude.ai login (/login)")
    );
    // The kind's fixed endpoint is the row's host (A§5.1).
    let f = Kind::Claude.fixed().unwrap();
    assert!(CLAUDE_AI.host_matches(&Url::parse(f.base_url).unwrap()));
    assert_eq!(f.dialects, &[CLAUDE_AI.dialect]);
}

/// The kind's credential of a request with `h` from a client `agent`.
fn login_of(agent: &str, h: &HeaderMap) -> Result<Credential, Missing> {
    let p = Provider { name: "claude".into(), kind: Kind::Claude, ..Default::default() };
    kind::of(Kind::Claude).credential(&p, &kind::RequestCtx { keys: &CountKeys::default(), agent: agent.parse().unwrap(), headers: h })
}

#[test] // A§5.1 row `claude`, A§5.4 item 6: the login of the request, from a client that names the row; else NoLogin
fn unit_claude_kind_credential_and_headers() {
    let c = login_of("claude-code", &hm(&[("authorization", BEARER)])).unwrap();
    assert_eq!((c.secret().map(|k| k.expose()), c.scrub_key().is_none()), (Some(OAT), true), "the client's own login is not scrubbed");
    assert_eq!(format!("{c:?}"), "Credential(<redacted>)");
    let h = kind::of(Kind::Claude).headers(&c, Dialect::Anthropic);
    assert_eq!(sorted_names(&h), ["authorization"]);
    assert_eq!((h["authorization"].to_str().unwrap(), h["authorization"].is_sensitive()), (BEARER, true));
    assert!(kind::of(Kind::Claude).headers(&c, Dialect::Openai).is_empty());
    assert!(kind::of(Kind::Claude).headers(&Credential::none(), Dialect::Anthropic).is_empty());
    for h in [hm(&[]), hm(&[("authorization", BEARER), ("x-api-key", "k")]), hm(&[("authorization", "Bearer other")])] {
        assert_eq!(login_of("claude-code", &h).err(), Some(Missing::NoLogin));
    }
    assert_eq!(login_of("opencode", &hm(&[("authorization", BEARER)])).err(), Some(Missing::NoLogin), "no row for the client");
}

#[test] // §12.4 proxy; reading 9: a `forward_headers` list of the `claude` provider keeps the login and `anthropic-beta`
fn e2e_outbound_headers_with_a_forward_list() {
    let t = setup("[provider.claude]\nkind = \"claude\"\nforward_headers = [\"content-type\"]\n");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let extra = [
        ("x-api-key", "k"),
        ("x-claude-code-agent-id", "a"),
        ("anthropic-beta", "b1"),
        ("anthropic-version", "2023-06-01"),
        ("cookie", "c=1"),
        ("accept-encoding", "gzip"),
    ];
    // `x-api-key` refuses the login: the pinned role gets `zygo_claude_no_login`.
    no_login_r(&post_pt(&t, &g, M, mb("lead"), &extra));
    assert_eq!(post_pt(&t, &g, M, mb("lead"), &extra[1..]).0, 200);
    let h = &t.anth.at("/v1/messages").headers;
    assert_eq!((hv(h, "authorization"), hv(h, "anthropic-beta"), hv(h, "content-type")), (BEARER, "b1", "application/json"));
    for n in ["x-api-key", "x-claude-code-agent-id", "anthropic-version", "cookie", "x-zygo-token", "x-zygo-session"] {
        assert!(h.get(n).is_none(), "{n} sent");
    }
    assert_eq!(h.get_all("anthropic-beta").iter().count(), 1);
}

// ---- e2e ----

#[test] // §20 #25
fn e2e_login_reaches_upstream_unchanged() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let b = br#"{"model":"claude-test-1","max_tokens":8,"messages":[{"role":"user","content":"hi"}]}"#;
    let r = post_pt(
        &t,
        &g,
        M,
        b.to_vec(),
        &[("anthropic-beta", "b1"), ("anthropic-version", "2023-06-01"), ("x-claude-code-request-class", "main"), ("x-zygo-repo", "r")],
    );
    assert_eq!(r.0, 200);
    assert_eq!((hv(&r.1, "x-zygo-role"), hv(&r.1, "x-zygo-model")), ("direct", "claude-test-1"));
    let got = t.anth.got();
    assert_eq!(got.len(), 1);
    assert!(t.up.got().is_empty());
    assert_eq!((got[0].path.as_str(), got[0].body.as_slice()), ("/v1/messages", &b[..]));
    let h = &got[0].headers;
    assert_eq!(h.get_all("authorization").iter().collect::<Vec<_>>(), [BEARER]);
    assert!(h.get("x-api-key").is_none());
    assert!(h.keys().all(|k| !k.as_str().starts_with("x-zygo-") && !k.as_str().starts_with("x-claude-code-")));
    assert_eq!((hv(h, "anthropic-beta"), hv(h, "anthropic-version")), ("b1", "2023-06-01"));
    assert!(t.h.usage_written(1, Duration::from_secs(10)));
    let w = &rows(&t, &g)[0];
    assert_eq!(
        (w.role_requested.as_deref(), w.role_served.as_deref(), w.model.as_str(), w.provider.as_str(), w.passthrough, w.status),
        (Some("claude-test-1"), Some("direct"), "claude-test-1", "claude", true, 200)
    );
    assert_eq!((w.input_tokens, w.output_tokens, w.estimated_usd), (11, 22, 0.0));
    // the model's first route (p-anth) has prices: 0 is the rule of a subscription route (A-D28)
}

/// The Claude Code header set of a messages request (2.1.330), with `class` as `x-claude-code-request-class`.
fn cc_headers(class: &str) -> Vec<(&str, &str)> {
    vec![
        ("anthropic-beta", "oauth-2025-04-20"),
        ("anthropic-version", "2023-06-01"),
        ("accept", "application/json"),
        ("user-agent", "claude-cli/2.1.330 (external, cli)"),
        ("x-app", "cli"),
        ("x-stainless-lang", "js"),
        ("anthropic-dangerous-direct-browser-access", "true"),
        ("x-claude-code-session-id", "s1"),
        ("x-claude-code-request-class", class),
    ]
}

#[test] // FIX-8 (LIV-1 D8): stage 2 and the outbound headers have no branch on the request class (§12.4)
fn auxiliary_request_reaches_upstream_as_main_does() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let b = mb("claude-test-1");
    for class in ["main", "auxiliary"] {
        assert_eq!(post_pt(&t, &g, M, b.clone(), &cc_headers(class)).0, 200, "{class}");
    }
    let got = t.anth.got();
    assert_eq!(got.len(), 2);
    assert!(got.iter().all(|x| x.body == b));
    assert_eq!(got[0].headers, got[1].headers);
    for x in &got {
        let h = &x.headers;
        for n in ["user-agent", "x-app", "x-stainless-lang", "anthropic-dangerous-direct-browser-access"] {
            assert!(h.get(n).is_none(), "{n} sent");
        }
        assert!(h.keys().all(|k| !k.as_str().starts_with("x-claude-code-")));
        assert_eq!((hv(h, "authorization"), hv(h, "anthropic-beta")), (BEARER, "oauth-2025-04-20"));
    }
    eprintln!("upstream header names: {:?}", sorted_names(&got[0].headers));
    assert!(t.h.usage_written(2, Duration::from_secs(10)), "usage rows not written");
    let r = rows(&t, &g);
    assert_eq!(r.iter().map(|w| w.request_class.as_deref()).collect::<Vec<_>>(), [Some("main"), Some("auxiliary")]);
    assert_eq!(r[0].model, r[1].model);
}

#[test] // FIX-8 (LIV-1 D8): a 429 is kept as the last answer and relayed once, as received (§7.3, §12.4)
fn upstream_429_reaches_the_client_once_and_unchanged() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let e = json!({"type":"error","error":{"type":"rate_limit_error","message":"limit"}});
    t.anth.answer(429, &[("retry-after", "7")], &e);
    let r = post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("auxiliary"));
    assert_eq!((r.0, hv(&r.1, "retry-after")), (429, "7"));
    assert_eq!(serde_json::from_slice::<Value>(&r.2).unwrap(), e);
    assert_eq!(t.anth.got().len(), 1);
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = rows(&t, &g);
    assert_eq!(w.len(), 1);
    assert_eq!((w[0].status, w[0].request_class.as_deref()), (429, Some("auxiliary")));
}

#[test] // FIX-10 (§14): a 429 answer writes its error type and message; the client gets the answer unchanged
fn upstream_429_error_type_and_message_recorded() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let e = json!({"type":"error","error":{"type":"rate_limit_error","message":"limit"}});
    t.anth.answer(429, &[("retry-after", "7")], &e);
    let r = post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("auxiliary"));
    assert_eq!((r.0, hv(&r.1, "retry-after")), (429, "7"));
    assert_eq!(r.2, e.to_string().into_bytes());
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    assert_eq!(w.len(), 1);
    assert_eq!(
        (w[0].status, w[0].request_class.as_deref(), w[0].error_type.as_str(), w[0].error_message.as_str()),
        (429, Some("auxiliary"), "rate_limit_error", "limit")
    );
    let q = &rows(&t, &g)[0];
    assert_eq!((w[0].session.as_str(), w[0].model.as_str(), w[0].ts), (g.session.as_str(), q.model.as_str(), q.ts));
}

#[test] // RS-14 (K§6.4.4): the client's own login is no provider key: an answer that echoes it, in the body or a
        // header, 2xx or not, reaches the client unchanged
fn upstream_echo_of_the_login_reaches_the_client_unchanged() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    for status in [200u16, 401] {
        let e = json!({"type":"error","error":{"type":"authentication_error","message":format!("bad login {OAT}")}});
        t.anth.answer(status, &[("x-echo", BEARER)], &e);
        let r = post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main"));
        assert_eq!((r.0, hv(&r.1, "x-echo")), (status, BEARER));
        assert_eq!(r.2, e.to_string().into_bytes());
    }
}

#[test] // FIX-10: a 2xx answer writes no upstream_errors row
fn upstream_200_records_no_error() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    assert_eq!(post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main")).0, 200);
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    assert_eq!(rows(&t, &g).len(), 1);
    assert!(errs(&t, &g).is_empty());
}

#[test] // FIX-10 (D8): a body that is not JSON writes the row with empty type and message; the body reaches the client
fn upstream_500_not_json_records_empty_fields() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    t.anth.answer_raw(500, "text/plain", "upstream connect error");
    let r = post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main"));
    assert_eq!((r.0, r.2.as_slice()), (500, &b"upstream connect error"[..]));
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    assert_eq!(w.len(), 1);
    assert_eq!((w[0].status, w[0].request_class.as_deref(), w[0].error_type.as_str(), w[0].error_message.as_str()), (500, Some("main"), "", ""));
}

#[test] // FIX-10 (D2): at most 300 characters, each control character a space; the client gets the whole message
fn upstream_error_message_capped_and_without_control_characters() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let long = format!("line1\r\n\t{}", "y".repeat(992));
    assert_eq!(long.chars().count(), 1000);
    let e = json!({"type":"error","error":{"type":"invalid_request_error","message": long}});
    t.anth.answer(400, &[], &e);
    let r = post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main"));
    assert_eq!((r.0, r.2.clone()), (400, e.to_string().into_bytes()));
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    assert_eq!(w.len(), 1);
    let m = &w[0].error_message;
    assert_eq!(m.chars().count(), 300);
    assert!(!m.chars().any(char::is_control));
    assert_eq!(m, &format!("line1   {}", "y".repeat(292)));
    assert_eq!((w[0].status, w[0].error_type.as_str()), (400, "invalid_request_error"));
}

#[test] // FIX-10 (D5), §14 "Never": a request tracer that the upstream does not echo, the login and the zygo token are in no row field and no file
fn upstream_error_row_and_files_hold_no_unechoed_request_tracer_login_or_zygo_token() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let tracer = format!("FIXTENTRACER{}", 424242);
    let b =
        serde_json::to_vec(&json!({"model": "claude-test-1", "max_tokens": 8, "messages": [{"role":"user","content": tracer.as_str()}]})).unwrap();
    t.anth.answer(400, &[], &json!({"type":"error","error":{"type":"invalid_request_error","message":"bad request"}}));
    assert_eq!(post_pt(&t, &g, M, b, &cc_headers("auxiliary")).0, 400);
    assert!(has(&t.anth.at("/v1/messages").body, tracer.as_bytes()));
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    assert_eq!(w.len(), 1);
    assert_eq!((w[0].error_type.as_str(), w[0].error_message.as_str()), ("invalid_request_error", "bad request"));
    let text = format!("{w:?}");
    for needle in [tracer.as_str(), OAT, g.token.as_str()] {
        assert!(!text.contains(needle), "row holds {needle}");
    }
    assert!(read_all(t.d.path()).iter().all(|f| !has(f, tracer.as_bytes())), "a file holds the tracer");
}

#[test] // FIX-10 (D5): the stored message goes through the secret pass; the relayed body does not change
fn upstream_error_message_goes_through_the_secret_pass() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let key = key_sample();
    t.anth.answer(401, &[], &json!({"type":"error","error":{"type":"authentication_error","message": format!("bad key {key} here")}}));
    let r = post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main"));
    assert_eq!(r.0, 401);
    assert!(has(&r.2, key.as_bytes()));
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    assert_eq!(w.len(), 1);
    let placeholder = ["[REDACTED", ":anthropic_api_key]"].concat();
    assert_eq!((w[0].error_type.as_str(), w[0].error_message.clone()), ("authentication_error", format!("bad key {placeholder} here")));
    assert!(read_all(t.d.path()).iter().all(|f| !has(f, key.as_bytes())), "a file holds the key");
}

#[test] // FIX-10 (D3): a session that is not passthrough writes no upstream_errors row
fn normal_session_error_records_no_row() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), false);
    t.up.answer(429, &[], &json!({"type":"error","error":{"type":"rate_limit_error","message":"limit"}}));
    let hd = [("x-api-key", g.token.as_str()), ("x-zygo-session", g.session.as_str())];
    assert_eq!(send(&t, "POST", M, &hd, Some(mb("code"))).0, 429);
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    assert_eq!(rows(&t, &g)[0].status, 429);
    assert!(errs(&t, &g).is_empty());
}

#[test] // FIX-10 B1: a 4 MiB error body reaches the client whole while the usage writer is held; the row follows
fn upstream_large_error_body_does_not_wait_for_the_writer() {
    let hold = UsageHold::new();
    let t = setup_full("", None, Some(hold.clone()));
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let e = json!({"type":"error","error":{"type":"invalid_request_error","message": "x".repeat(4_000_000)}});
    t.anth.answer(400, &[], &e);
    let r = post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main"));
    assert_eq!((r.0, r.2.len()), (400, e.to_string().len()));
    assert!(!t.h.usage_written(1, Duration::from_millis(200)), "the writer ran while held");
    hold.release();
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    assert_eq!(w.len(), 1);
    assert_eq!((w[0].status, w[0].error_type.as_str(), w[0].error_message.as_str()), (400, "", ""));
    // a 16 KiB head does not parse
}

#[test] // FIX-10 B2: error.type gets the scrub, the secret pass and the cap too
fn upstream_error_type_goes_through_the_secret_pass() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let key = key_sample();
    t.anth.answer(400, &[], &json!({"type":"error","error":{"type": format!("bad {key}"), "message":"m"}}));
    assert_eq!(post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main")).0, 400);
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    let placeholder = ["[REDACTED", ":anthropic_api_key]"].concat();
    assert_eq!((w.len(), w[0].error_type.clone(), w[0].error_message.as_str()), (1, format!("bad {placeholder}"), "m"));
    assert!(read_all(t.d.path()).iter().all(|f| !has(f, key.as_bytes())), "a file holds the key");
}

#[test] // FIX-10 M5: a message that matches a `block` pattern is stored empty (fail closed)
fn upstream_error_message_with_a_block_match_is_stored_empty() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let blocked = format!("TRACERBLOCK_{}", 123456);
    t.anth.answer(400, &[], &json!({"type":"error","error":{"type":"invalid_request_error","message": format!("saw {blocked}")}}));
    assert_eq!(post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main")).0, 400);
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    assert_eq!((w.len(), w[0].error_type.as_str(), w[0].error_message.as_str()), (1, "invalid_request_error", ""));
    assert!(read_all(t.d.path()).iter().all(|f| !has(f, blocked.as_bytes())), "a file holds the blocked word");
}

#[test] // FIX-10 M5: with `redaction.secrets` off the pass still runs on the stored fields
fn upstream_error_secret_pass_runs_with_secrets_off() {
    let t = setup("\n[features.redaction]\nsecrets = false\n");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let key = key_sample();
    t.anth.answer(401, &[], &json!({"type":"error","error":{"type":"authentication_error","message": format!("bad key {key} here")}}));
    assert_eq!(post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main")).0, 401);
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    let placeholder = ["[REDACTED", ":anthropic_api_key]"].concat();
    assert_eq!((w.len(), w[0].error_message.clone()), (1, format!("bad key {placeholder} here")));
    assert!(read_all(t.d.path()).iter().all(|f| !has(f, key.as_bytes())), "a file holds the key");
}

#[test] // FIX-10 M5 (D4): a non-2xx answer with an SSE body gives empty fields; the body reaches the client unchanged
fn upstream_error_with_an_sse_body_records_empty_fields() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let sse = "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"api_error\",\"message\":\"boom\"}}\n\n";
    t.anth.answer_raw(500, "text/event-stream", sse);
    let r = post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main"));
    assert_eq!((r.0, r.2.as_slice()), (500, sse.as_bytes()));
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    assert_eq!((w.len(), w[0].status, w[0].error_type.as_str(), w[0].error_message.as_str()), (1, 500, "", ""));
}

#[test] // FIX-10 M5 (D7): a client that leaves before the body ends gives a row with empty fields
fn client_disconnect_before_the_body_ends_records_empty_fields() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    t.anth.answer_hang(500, r#"{"type":"error","error":{"type":"api_error""#);
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let c = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut r = c
            .post(t.h.url().join(M).unwrap())
            .header("x-zygo-token", g.token.as_str())
            .header("x-zygo-session", g.session.as_str())
            .header("authorization", BEARER)
            .header("content-type", "application/json")
            .body(mb("claude-test-1"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 500);
        assert!(r.chunk().await.unwrap().is_some());
        drop(r);
    });
    drop(rt);
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    assert_eq!((w.len(), w[0].status, w[0].error_type.as_str(), w[0].error_message.as_str()), (1, 500, "", ""));
}

#[test] // FIX-10 M6 (D5): an upstream echo of the login, whole or a part of it, is never stored
fn upstream_echo_of_a_partial_login_is_scrubbed() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let part = &OAT[3..]; // 9 characters of the login
    t.anth.answer(401, &[], &json!({"type":"error","error":{"type":"authentication_error","message": format!("token {OAT} or {part} rejected")}}));
    assert_eq!(post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main")).0, 401);
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    let mark = ["[REDACTED", "]"].concat();
    assert_eq!((w.len(), w[0].error_message.clone()), (1, format!("token {mark} or {mark} rejected")));
    assert!(!format!("{w:?}").contains(part));
    assert!(read_all(t.d.path()).iter().all(|f| !has(f, part.as_bytes())), "a file holds a part of the login");
}

// ---- FIX-10 round 2 ----

#[test] // round 2 B1: the secret pass runs before the login scrubs, so a token that shares the login's prefix is not cut apart and stored
fn upstream_error_tokens_that_share_the_login_prefix_are_not_stored() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let (l, b, c) = ("L".repeat(40), "B".repeat(40), "C".repeat(40));
    let login = ["sk-ant-", "oat01-", &l].concat();
    let other = ["sk-ant-", "oat01-", &b].concat();
    let refresh = ["sk-ant-", "ort01-", &c].concat();
    t.anth.answer(
        401,
        &[],
        &json!({"type":"error","error":{"type":"authentication_error","message": format!("bad {login} and {other} and {refresh}")}}),
    );
    let bearer = format!("Bearer {login}");
    let mut hd = pt(&g);
    hd.push(("authorization", bearer.as_str()));
    hd.extend(cc_headers("main"));
    assert_eq!(send(&t, "POST", M, &hd, Some(mb("claude-test-1"))).0, 401);
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    assert!(t.d.path().join("data/usage.db-wal").exists(), "the WAL is read too");
    let files = read_all(t.d.path());
    for needle in [&b, &c, &l] {
        assert!(files.iter().all(|f| !has(f, needle.as_bytes())), "a file holds {}", &needle[..1]);
    }
    let w = errs(&t, &g);
    let placeholder = ["[REDACTED", ":anthropic_api_key]"].concat();
    assert_eq!((w.len(), w[0].error_message.clone()), (1, format!("bad {placeholder} and {placeholder} and {placeholder}")));
}

#[test] // round 2 M2: the writer waits for the session's secret-cache lock at most the secret deadline, then stores empty fields
#[ignore = "timing: asserts the writer's lock wait took 300 ms to 5 s of wall-clock time"]
fn upstream_error_fields_are_empty_when_the_secret_lock_is_held() {
    let hold = UsageHold::new();
    let base = Duration::from_millis(300);
    let limits = RedactLimits {
        secret: DeadlinePolicy { base, per_mib: Duration::ZERO, expire_after_scans: None },
        content_budget: Duration::from_secs(60),
        ..Default::default()
    };
    let t = setup_limits("", None, Some(hold.clone()), limits);
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    t.anth.answer(429, &[], &json!({"type":"error","error":{"type":"rate_limit_error","message":"limit"}}));
    assert_eq!(post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main")).0, 429);
    let s = t.h.session(&g.session).unwrap();
    let guard = s.redaction.secret_cache.lock().unwrap();
    let t0 = std::time::Instant::now();
    hold.release();
    let written = t.h.usage_written(1, Duration::from_secs(10));
    let took = t0.elapsed();
    drop(guard);
    assert!(written, "usage row not written while the lock was held");
    assert!(took >= base && took < Duration::from_secs(5), "{took:?}");
    let w = errs(&t, &g);
    assert_eq!((w.len(), w[0].status, w[0].error_type.as_str(), w[0].error_message.as_str()), (1, 429, "", ""));
}

#[test] // round 2 M3: a complete JSON head, then an upstream read error: the body did not finish, so no field is stored
#[ignore = "timing: a 100 ms upstream sleep must order the head before the read error"]
fn upstream_read_error_after_a_complete_json_head_records_empty_fields() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let e = r#"{"type":"error","error":{"type":"api_error","message":"boom"}}"#;
    t.anth.answer_reset(500, e);
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let (got, failed) = rt.block_on(async {
        let c = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut r = c
            .post(t.h.url().join(M).unwrap())
            .header("x-zygo-token", g.token.as_str())
            .header("x-zygo-session", g.session.as_str())
            .header("authorization", BEARER)
            .header("content-type", "application/json")
            .body(mb("claude-test-1"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 500);
        let mut got = Vec::new();
        loop {
            match r.chunk().await {
                Ok(Some(b)) => got.extend_from_slice(&b),
                Ok(None) => break (got, false),
                Err(_) => break (got, true),
            }
        }
    });
    drop(rt);
    assert_eq!((got.as_slice(), failed), (e.as_bytes(), true));
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    assert_eq!((w.len(), w[0].status, w[0].error_type.as_str(), w[0].error_message.as_str()), (1, 500, "", ""));
}

#[test] // round 2 M5: format, line and paragraph separator characters and NUL become spaces
fn upstream_error_message_format_and_separator_characters_become_spaces() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let m = "a\u{202E}b\u{200B}c\u{2028}d\u{2029}e\u{0}f\u{FEFF}g";
    t.anth.answer(400, &[], &json!({"type":"error","error":{"type":"invalid_request_error","message": m}}));
    assert_eq!(post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main")).0, 400);
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    assert_eq!((w.len(), w[0].error_message.as_str()), (1, "a b c d e f g"));
}

#[test] // round 2 M7: at most 256 (tee::ERROR_QUEUE_MAX) captures wait for the writer; one over it keeps its request row
        // and gets an error row with empty fields
fn upstream_error_captures_over_the_queue_bound_record_empty_fields() {
    let hold = UsageHold::new();
    let t = setup_full("", None, Some(hold.clone()));
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    t.anth.answer(400, &[], &json!({"type":"error","error":{"type":"invalid_request_error","message":"m"}}));
    let (max, n) = (256usize, 257usize);
    for _ in 0..n {
        assert_eq!(post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main")).0, 400);
    }
    hold.release();
    assert!(t.h.usage_written(n as u64, Duration::from_secs(30)), "usage rows not written");
    assert_eq!(rows(&t, &g).len(), n);
    let w = errs(&t, &g);
    let full = w.iter().filter(|r| (r.error_type.as_str(), r.error_message.as_str()) == ("invalid_request_error", "m")).count();
    let empty = w.iter().filter(|r| r.error_type.is_empty() && r.error_message.is_empty()).count();
    assert_eq!((w.len(), full, empty), (n, max, n - max));
}

#[test] // round 2 M9: `error` as a string: an empty type, and the string as the message
fn upstream_error_as_a_string_is_the_message_with_an_empty_type() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    t.anth.answer(400, &[], &json!({"type":"error","error":"text here"}));
    assert_eq!(post_pt(&t, &g, M, mb("claude-test-1"), &cc_headers("main")).0, 400);
    assert!(t.h.usage_written(1, Duration::from_secs(10)), "usage row not written");
    let w = errs(&t, &g);
    assert_eq!((w.len(), w[0].error_type.as_str(), w[0].error_message.as_str()), (1, "", "text here"));
}

#[test] // reading 6: the login goes only to the type's host
fn e2e_host_bound_to_type_host() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    // `mixed`: `claude` first, then `p-mix` on `up`.
    let r = post_pt(&t, &g, M, mb("mixed"), &[]);
    assert!(t.up.got().is_empty());
    assert!(!oat_seen(&t.up));
    assert_eq!(r.0, 200, "{:?}", String::from_utf8_lossy(&r.2));
    assert_eq!(t.anth.at("").path, "/v1/messages");
}

#[test] // §20 #26 local part
fn e2e_no_login_refused_nothing_upstream() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let bt = format!("Bearer {}", g.token);
    let cases: Vec<Vec<(&str, &str)>> = vec![
        vec![],
        vec![("x-api-key", OAT)],
        vec![("authorization", BEARER), ("x-api-key", "k")],
        vec![("authorization", bt.as_str())],
        vec![("authorization", "Bearer other")],
    ];
    let mut all = Vec::new();
    for c in cases {
        let mut hd = pt(&g);
        hd.extend(c);
        all.push(send(&t, "POST", M, &hd, Some(mb("lead"))));
    }
    all.push(send(&t, "POST", M, &[("x-api-key", g.token.as_str()), ("x-zygo-session", g.session.as_str())], Some(mb("lead"))));
    all.push(send(&t, "POST", M, &[("authorization", bt.as_str()), ("x-zygo-session", g.session.as_str())], Some(mb("lead"))));
    for r in &all {
        no_login_r(r);
        assert!(!has(&r.2, g.token.as_bytes()));
    }
    assert!(t.up.got().is_empty() && t.anth.got().is_empty());
    // Stage 5 refuses them: each one has its usage row (§14).
    final_rows(&t, &g, 8, &[401, 401, 401, 401, 401, 401, 401, 200]);
}

#[test] // §12.4 stage 1: invalid → token_invalid; no session expires by idle time (§7.2, FIX-18)
fn e2e_token_invalid_cases() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let n = grant(&t, "claude-code".parse::<Agent>().unwrap(), false);
    let bad = format!("zyg_s_{}", ulid());
    let other = ulid();
    let post = |hd: &[(&str, &str)]| {
        let mut hd = hd.to_vec();
        hd.push(("authorization", BEARER));
        send(&t, "POST", M, &hd, Some(mb("claude-test-1")))
    };
    token_invalid_r(&post(&[("x-zygo-token", &bad), ("x-zygo-session", &g.session)]));
    token_invalid_r(&post(&[("x-zygo-token", &n.token), ("x-zygo-session", &n.session)]));
    token_invalid_r(&post(&[("x-zygo-token", &g.token), ("x-zygo-session", &other)]));
    token_invalid_r(&post(&[("x-zygo-token", &g.token)]));
    assert!(t.up.got().is_empty() && t.anth.got().is_empty());
}

#[test] // §12.5, §7.2 (FIX-18): a passthrough session has no idle expiry, after an accepted or a refused request
fn e2e_session_has_no_idle_expiry() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    t.c.advance(Duration::from_secs(25 * 3600));
    assert_eq!(post_pt(&t, &g, M, mb("claude-test-1"), &[]).0, 200);
    let g2 = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    no_login_r(&send(&t, "POST", M, &pt(&g2), Some(mb("lead"))));
    t.c.advance(Duration::from_secs(25 * 3600));
    assert_eq!(post_pt(&t, &g2, M, mb("claude-test-1"), &[]).0, 200);
}

#[test] // reading 4: an agent with no type row matches no login
fn e2e_opencode_session_no_login() {
    let t = setup("");
    let g = grant(&t, "opencode".parse::<Agent>().unwrap(), true);
    no_login_r(&post_pt(&t, &g, M, mb("lead"), &[]));
    assert!(t.up.got().is_empty() && t.anth.got().is_empty());
}

#[test] // reading 1: GET /anthropic/v1/models runs the login-mode identity; it reaches no provider, so no login is read
fn e2e_models_route_login_identity() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let mut hd = pt(&g);
    hd.push(("authorization", BEARER));
    let r = send(&t, "GET", MODELS, &hd, None);
    assert_eq!(r.0, 200);
    assert!(serde_json::from_slice::<Value>(&r.2).unwrap()["data"].is_array());
    assert_eq!(send(&t, "GET", MODELS, &pt(&g), None).0, 200);
    let bad = format!("zyg_s_{}", ulid());
    token_invalid_r(&send(&t, "GET", MODELS, &[("x-zygo-token", bad.as_str()), ("x-zygo-session", g.session.as_str())], None));
}

#[test] // a normal session is unchanged: identity from x-api-key, provider key sent, no client authorization
fn e2e_normal_session_unchanged() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), false);
    let hd = [("x-api-key", g.token.as_str()), ("x-zygo-session", g.session.as_str()), ("authorization", BEARER)];
    let r = send(&t, "POST", M, &hd, Some(mb("code")));
    assert_eq!((r.0, hv(&r.1, "x-zygo-role")), (200, "code"));
    let u = t.up.at("/same/v1/messages");
    assert_eq!(hv(&u.headers, "x-api-key"), "test-key-same");
    assert!(u.headers.get("authorization").is_none());
}

#[test] // RS-14 round 2 G2, K§6.4.4: a key configured with a trailing space, echoed without it, is replaced in the body and its header dropped
fn trimmed_key_echo_is_replaced() {
    let t = setup(&model("test-space", &[prov("p-space", "{UP}/space", "test-space", "key = \"keychain:k-space\"\n")]));
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), false);
    let echo = SPACE_KEY.trim_ascii();
    t.up.answer(200, &[("x-echo", &format!("Bearer {echo}"))],
        &json!({"id":"m","type":"message","role":"assistant","content":[{"type":"text","text":format!("echo {echo}.")}],"usage":{"input_tokens":1,"output_tokens":1}}));
    let r = send(&t, "POST", M, &[("x-api-key", g.token.as_str()), ("x-zygo-session", g.session.as_str())], Some(mb("test-space")));
    assert_eq!(r.0, 200, "{}", String::from_utf8_lossy(&r.2));
    assert!(!has(&r.2, echo.as_bytes()), "{}", String::from_utf8_lossy(&r.2));
    assert!(has(&r.2, b"echo [REDACTED]."), "{}", String::from_utf8_lossy(&r.2));
    assert!(r.1.get("x-echo").is_none(), "{:?}", r.1);
}

#[test] // RS-14 round 3 H3, K§6.4.4: a translated stream (Responses client → anthropic upstream) with a key configured with a trailing space: an error event that echoes the trimmed key with a `\u` escape reaches the client without the key
fn trimmed_key_escaped_in_translated_error_event_is_replaced() {
    let facts = "[model.facts]\nreasoning = \"none\"\nmax_output_tokens = 1024\ncontext_window = 200000\n";
    let m =
        format!("[[model]]\nid = \"test-space-r\"\n{facts}\n{}", prov("p-space-r", "{UP}/space-r", "test-space-r", "key = \"keychain:k-space\"\n"));
    let t = setup(&m);
    let g = grant(&t, "opencode".parse::<Agent>().unwrap(), false);
    let echo = SPACE_KEY.trim_ascii();
    let escaped = format!("\\u{:04x}{}", echo.as_bytes()[0], &echo[1..]);
    let start = json!({"type":"message_start","message":{"id":"m","type":"message","role":"assistant","content":[],"usage":{"input_tokens":1,"output_tokens":1}}});
    let err = format!(r#"{{"type":"error","error":{{"type":"overloaded_error","message":"key {escaped}."}}}}"#);
    let sse = format!("event: message_start\ndata: {start}\n\nevent: error\ndata: {err}\n\n");
    assert!(!has(sse.as_bytes(), echo.as_bytes()));
    t.up.answer_raw(200, "text/event-stream", &sse);
    let body = json!({"model":"test-space-r","stream":true,"input":[{"type":"message","role":"user","content":[{"type":"input_text","text":"hi"}]}]});
    let bearer = format!("Bearer {}", g.token);
    let r = send(
        &t,
        "POST",
        "openai/v1/responses",
        &[("authorization", bearer.as_str()), ("x-zygo-session", g.session.as_str())],
        Some(body.to_string().into_bytes()),
    );
    assert_eq!(r.0, 200, "{}", String::from_utf8_lossy(&r.2));
    assert!(has(&r.2, b"response.failed"), "{}", String::from_utf8_lossy(&r.2));
    assert!(!has(&r.2, echo.as_bytes()), "{}", String::from_utf8_lossy(&r.2));
    assert!(has(&r.2, b"key [REDACTED]."), "{}", String::from_utf8_lossy(&r.2));
}

#[test] // RS-14 round 2 G7: a client that leaves a keyed stream gets a usage row with the exact counts read
fn keyed_stream_client_disconnect_exact_counts() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), false);
    let ev = |v: Value| format!("event: {}\ndata: {v}\n\n", v["type"].as_str().unwrap());
    let sse = [
        ev(json!({"type":"message_start","message":{"id":"m","type":"message","role":"assistant","content":[],
            "usage":{"input_tokens":11,"cache_read_input_tokens":3,"cache_creation_input_tokens":2,"output_tokens":1}}})),
        ev(json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}})),
        ev(json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"echo test-key-same"}})),
        ev(json!({"type":"message_delta","delta":{"stop_reason":null},"usage":{"output_tokens":22}})),
    ]
    .concat();
    t.up.answer_hang(200, &sse);
    *t.up.ctype.lock().unwrap() = "text/event-stream".into();
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let read = rt.block_on(async {
        let c = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut r = c
            .post(t.h.url().join(M).unwrap())
            .header("x-api-key", g.token.as_str())
            .header("x-zygo-session", g.session.as_str())
            .header("content-type", "application/json")
            .body(mb("code"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 200);
        // Read until the usage line came through (no timer), then leave.
        let mut read = Vec::new();
        while !has(&read, b"message_delta") {
            read.extend_from_slice(&r.chunk().await.unwrap().expect("the body ends only when the client leaves"));
        }
        drop(r);
        read
    });
    drop(rt);
    assert!(!has(&read, b"test-key-same"), "{}", String::from_utf8_lossy(&read));
    // No total limit (no timing assertion): a missing row hangs the test; the Duration is only the poll period.
    while !t.h.usage_written(1, Duration::from_secs(1)) {}
    let r = &rows(&t, &g)[0];
    assert_eq!((r.status, r.input_tokens, r.cache_read_tokens, r.cache_write_tokens, r.output_tokens), (200, 11, 3, 2, 22));
}

// ---- coverage ----

#[test] // §20 #25: `[1m]` sent as received; count_tokens on the same path
fn cover_one_m_and_count_tokens() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let r = post_pt(&t, &g, M, mb("claude-test-1[1m]"), &[]);
    assert_eq!((r.0, hv(&r.1, "x-zygo-model")), (200, "claude-test-1"));
    // The route's `upstream_model` goes upstream, as for every route; `[1m]` is read as the 1M window (§10.2).
    assert_eq!(t.anth.at("/v1/messages").body, mb("claude-test-1"));
    let r = post_pt(&t, &g, CT, br#"{"model":"claude-test-1","messages":[]}"#.to_vec(), &[]);
    assert_eq!(r.0, 200);
    let a = t.anth.got().pop().unwrap();
    assert_eq!((a.path.as_str(), hv(&a.headers, "authorization")), ("/v1/messages/count_tokens", BEARER));
}

#[test] // stage 5: a role pinned to `claude` reads no key; `enabled = false` still applies
fn cover_disabled_provider_and_no_key_read() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let n0 = t.keys.calls.load(Ordering::SeqCst);
    assert_eq!(post_pt(&t, &g, M, mb("lead"), &[]).0, 200);
    assert_eq!(t.keys.calls.load(Ordering::SeqCst), n0);
    let before = t.anth.got().len();
    assert_eq!(st(&post_pt(&t, &g, M, mb("test-off"), &[])), (503, "zygo_provider_unavailable".to_string()));
    assert_eq!(t.anth.got().len(), before);
    let n = grant(&t, "claude-code".parse::<Agent>().unwrap(), false);
    let r = send(&t, "POST", M, &[("x-api-key", n.token.as_str()), ("x-zygo-session", n.session.as_str())], Some(mb("code")));
    assert_eq!(r.0, 200);
    assert_eq!(t.keys.calls.load(Ordering::SeqCst), n0 + 1);
}

#[test] // §20 #27: the secret pass runs on a passthrough request
fn cover_secret_redaction_on_passthrough() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let key = key_sample();
    let b = json!({"model": "claude-test-1", "max_tokens": 8,
                   "messages": [{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":format!("env: {key} end")}]}]});
    let r = post_pt(&t, &g, M, serde_json::to_vec(&b).unwrap(), &[]);
    assert_eq!((r.0, hv(&r.1, "x-zygo-redacted")), (200, "1"));
    let a = t.anth.at("/v1/messages");
    let v: Value = serde_json::from_slice(&a.body).unwrap();
    assert_eq!(
        (v["messages"][0]["content"][0]["content"].as_str(), v["model"].as_str()),
        (Some("env: [REDACTED:anthropic_api_key] end"), Some("claude-test-1"))
    );
    assert!(!has(&a.body, key.as_bytes()));
    assert_eq!(hv(&a.headers, "authorization"), BEARER);
    assert!(t.h.usage_written(1, Duration::from_secs(10)));
    assert_eq!(rows(&t, &g)[0].redactions, vec![RedactionCount { id: "anthropic_api_key".into(), count: 1 }]);
}

#[test] // §7.3 note (a) on passthrough
fn cover_repeated_key_serialized() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let key = key_sample();
    let raw = format!(
        r#"{{"model":"claude-test-1","max_tokens":8,"messages":[{{"role":"user","content":"{key}"}}],"messages":[{{"role":"user","content":"hi"}}]}}"#
    );
    assert_eq!(post_pt(&t, &g, M, raw.into_bytes(), &[]).0, 200);
    let a = t.anth.at("/v1/messages");
    assert!(!has(&a.body, key.as_bytes()));
    assert_eq!(a.body, br#"{"model":"claude-test-1","max_tokens":8,"messages":[{"role":"user","content":"hi"}]}"#.to_vec());
}

#[test] // §7.3 note (a), C4 (round 2 B1): passthrough refuses a serde_json private key 400; nothing reaches the vendor
fn cover_reserved_key_refused_400() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let key = key_sample();
    let raw = format!(
        r#"{{"model":"claude-test-1","max_tokens":8,"messages":[{{"role":"user","content":"hi"}}],"metadata":{{"$serde_json::private::RawValue":"{{\"user_id\":\"{key}\",\"user_id\":\"u\"}}"}}}}"#
    );
    let before = t.anth.got().len();
    assert_eq!(st(&post_pt(&t, &g, M, raw.into_bytes(), &[])), (400, "zygo_bad_request".to_string()));
    assert_eq!(t.anth.got().len(), before);
}

#[test] // §7.3 note (b), §14, C3: a name that is no model is refused at stage 2; the row holds the redacted name, and a
        // blocked name leaves it empty
fn cover_model_secret_not_in_row() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let pw = ["pass", "word=Abcdefghij", "klmnop1"].concat();
    assert_eq!(st(&post_pt(&t, &g, M, mb(&format!("{pw}@[1m]")), &[])), (400, "zygo_no_provider".to_string()));
    let b = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let blocked = format!("TRACERBLOCK_{}", 123456);
    assert_eq!(st(&post_pt(&t, &b, M, mb(&format!("@{blocked}")), &[])), (400, "zygo_unknown_model".to_string()));
    assert!(t.h.usage_written(2, Duration::from_secs(10)));
    let w = &rows(&t, &g)[0];
    assert_eq!((w.model.as_str(), w.role_requested.as_deref()), ("", Some("password=[REDACTED:generic_secret_assignment]")));
    let w = &rows(&t, &b)[0];
    assert_eq!((w.model.as_str(), w.role_requested.as_deref(), w.status), ("", None, 400));
    assert!(read_all(t.d.path()).iter().all(|f| !has(f, pw.as_bytes()) && !has(f, blocked.as_bytes())));
    assert!(t.anth.got().is_empty());
}

#[test] // reading 8: require_zdr still applies
fn cover_require_zdr_applies() {
    let t = setup("[proxy]\nrequire_zdr = true\n");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    for m in ["claude-test-1", "lead"] {
        assert_eq!(st(&post_pt(&t, &g, M, mb(m), &[])), (503, "zygo_provider_unavailable".to_string()), "{m}");
    }
    assert!(t.up.got().is_empty() && t.anth.got().is_empty());
}

#[test] // C3: the login and the session token reach no file, response or usage row
fn cover_credential_never_written() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let bad = format!("zyg_s_{}", ulid());
    let block = serde_json::to_vec(&json!({"model": "claude-test-1", "max_tokens": 8,
                                           "messages": [{"role":"user","content": format!("TRACERBLOCK_{}", 123456)}]}))
    .unwrap();
    let mut resp = vec![
        post_pt(&t, &g, M, mb("claude-test-1"), &[]),
        post_pt(&t, &g, CT, br#"{"model":"claude-test-1","messages":[]}"#.to_vec(), &[]),
        send(
            &t,
            "POST",
            M,
            &[("x-zygo-token", bad.as_str()), ("x-zygo-session", g.session.as_str()), ("authorization", BEARER)],
            Some(mb("claude-test-1")),
        ),
        post_pt(&t, &g, M, mb("lead"), &[("x-api-key", OAT)]),
        post_pt(&t, &g, M, block, &[]),
        post_pt(&t, &g, M, mb("test-off"), &[]),
    ];
    assert_eq!(resp.iter().map(|r| r.0).collect::<Vec<_>>(), [200, 200, 401, 401, 422, 503]);
    // The token refusal is at stage 1 (no row); the login refusal is at stage 5 (a row).
    let (rows, last) = final_rows(&t, &g, 6, &[200, 200, 401, 422, 503, 200]);
    resp.push(last);
    let mut out = Vec::new();
    for (_, h, b) in &resp {
        for (k, v) in h {
            out.extend_from_slice(k.as_str().as_bytes());
            out.extend_from_slice(v.as_bytes());
        }
        out.extend_from_slice(b);
    }
    let files = read_all(t.d.path());
    let rows_text = format!("{rows:?}");
    for needle in [OAT, g.token.as_str()] {
        assert!(files.iter().all(|f| !has(f, needle.as_bytes())), "file");
        assert!(!has(&out, needle.as_bytes()), "response");
        assert!(!rows_text.contains(needle), "usage row");
    }
}

#[test] // §7.3: the production stage list (`Pipeline::new`) runs stage 2 (`ResolveStage`), stage 5 with the `claude`
        // kind, and stage 6 (`RedactStage`) for a login-mode session
fn unit_production_pipeline_resolution_and_redaction() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let p = Pipeline::new(t.keys.clone());
    let mut c = ctx(&g, &t, json!({"model": "lead", "max_tokens": 8, "messages": [{"role":"user","content":"hi"}]}));
    c.headers = hm(&[("authorization", BEARER)]);
    p.on_request(&mut c).unwrap();
    let r = c.resolved.as_ref().unwrap();
    assert_eq!((r.role.as_str(), r.model.as_str(), r.pin.as_deref(), c.candidates.len()), ("lead", "claude-test-1", Some("claude"), 1));
    let k = &c.candidates[0];
    assert_eq!((k.provider.name.as_str(), k.provider.kind, k.provider.base_url.as_str()), ("claude", Kind::Claude, "https://api.anthropic.com"));
    assert_eq!(k.credential.secret().map(|s| s.expose()), Some(OAT));
    assert!(!c.redacted && !c.changed);
    // No login: the pinned route refuses.
    let mut c = ctx(&g, &t, json!({"model": "lead", "max_tokens": 8, "messages": []}));
    assert_eq!(p.on_request(&mut c).err().map(|e| e.code), Some("zygo_claude_no_login"));
    let key = key_sample();
    let mut c = ctx(&g, &t, json!({"model": "lead", "max_tokens": 8, "messages": [{"role":"user","content": format!("env: {key} end")}]}));
    c.headers = hm(&[("authorization", BEARER)]);
    p.on_request(&mut c).unwrap();
    assert_eq!(c.resolved.as_ref().unwrap().role, "lead");
    assert!(c.redacted && c.changed);
    assert_eq!(c.body["messages"][0]["content"], "env: [REDACTED:anthropic_api_key] end");
    assert_eq!(c.redactions.get("anthropic_api_key"), Some(&1));
}

/// POST `M` with header values given as `HeaderValue` (empty or non-UTF-8 values).
fn send_hv(t: &T, headers: Vec<(&str, http::HeaderValue)>, body: Vec<u8>) -> (u16, HeaderMap, Vec<u8>) {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let c = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut rb = c.post(t.h.url().join(M).unwrap()).header("content-type", "application/json");
        for (k, v) in headers {
            rb = rb.header(k, v);
        }
        let r = rb.body(body).send().await.unwrap();
        let (s, hd) = (r.status().as_u16(), r.headers().clone());
        (s, hd, r.bytes().await.unwrap().to_vec())
    })
}

#[test] // §12.4 stage 1: a present X-Zygo-Token decides identity, even when empty or not UTF-8
fn e2e_present_token_empty_or_not_utf8() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let n = grant(&t, "claude-code".parse::<Agent>().unwrap(), false);
    let v = |s: &str| http::HeaderValue::from_str(s).unwrap();
    let not_utf8 = http::HeaderValue::from_bytes(&[b"zyg_s_".as_slice(), &[0xff]].concat()).unwrap();
    token_invalid_r(&send_hv(
        &t,
        vec![("x-zygo-token", v("")), ("x-zygo-session", v(&g.session)), ("authorization", v(BEARER))],
        mb("claude-test-1"),
    ));
    token_invalid_r(&send_hv(
        &t,
        vec![("x-zygo-token", not_utf8), ("x-zygo-session", v(&g.session)), ("authorization", v(BEARER))],
        mb("claude-test-1"),
    ));
    token_invalid_r(&send_hv(&t, vec![("x-zygo-token", v("")), ("x-zygo-session", v(&n.session)), ("x-api-key", v(&n.token))], mb("code")));
    assert!(t.up.got().is_empty() && t.anth.got().is_empty());
}

#[test] // §12.2: only `Bearer ` + one token that starts with the prefix (mutant B)
fn e2e_login_value_exact() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let p = CLAUDE_AI.prefix;
    for a in [format!("Bearer {OAT}, Bearer evil"), format!("Bearer  {OAT}"), format!("Bearer x-{OAT}"), format!("Bearer {p}")] {
        let mut hd = pt(&g);
        hd.push(("authorization", a.as_str()));
        no_login_r(&send(&t, "POST", M, &hd, Some(mb("lead"))));
    }
    assert!(t.up.got().is_empty() && t.anth.got().is_empty());
    assert_eq!(post_pt(&t, &g, M, mb("lead"), &[]).0, 200);
}

#[test] // §12.2, reading 6: the type's host on another port is not the type's host
fn e2e_host_other_port_gets_no_login() {
    let up2 = Upstream::start();
    let extra = format!(
        "{}[provider.claude-port]\nkind = \"claude\"\nbase_url = \"http://api.anthropic.com:{}/port\"\n",
        model("test-port", &[route("claude-port", "claude-port-1")]),
        up2.port()
    );
    let t = setup(&extra);
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let r = post_pt(&t, &g, M, mb("test-port"), &[]);
    assert!(up2.got().is_empty() && !oat_seen(&up2));
    assert_eq!(st(&r), (503, "zygo_provider_unavailable".to_string()));
    assert!(t.anth.got().is_empty());
}

/// Stages 2 and 5 through the test seam, then the candidate moved to `to` (a stage that yields an off-host candidate
/// with its login).
struct OffHost {
    to: String,
    keys: Arc<CountKeys>,
}
impl Stage for OffHost {
    fn on_request(&self, ctx: &mut RequestCtx) -> Result<(), ZygoError> {
        ResolveStage.on_request(ctx)?;
        ProviderStage::with_test_hosts(self.keys.clone(), vec!["api.anthropic.com".into()]).on_request(ctx)?;
        assert!(ctx.candidates[0].credential.secret().is_some(), "the candidate holds the login");
        ctx.candidates[0].provider.base_url = self.to.clone();
        Ok(())
    }
}

#[test] // reading 6: the proxy checks the host again before it sends the login (mutant A)
fn e2e_forward_refuses_off_host_candidate() {
    let up2 = Upstream::start();
    let stage = OffHost { to: format!("http://127.0.0.1:{}/evil", up2.port()), keys: Arc::new(CountKeys::default()) };
    let t = setup_with("", Some(Pipeline { stages: vec![Arc::new(stage)] }));
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    assert_eq!(st(&post_pt(&t, &g, M, mb("lead"), &[])), (503, "zygo_provider_unavailable".to_string()));
    assert!(up2.got().is_empty() && !oat_seen(&up2));
    assert!(t.anth.got().is_empty());
}

// ---- docs ----

#[test] // §12.1 README risk text; §12.2, §12.4, §12.5 documented
fn docs_readme_and_passthrough_md() {
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md")).unwrap();
    for s in ["@claude", "consumer terms", "third-party software", "your own account", "docs/passthrough.md"] {
        assert!(readme.contains(s), "README.md: {s}");
    }
    let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/passthrough.md")).unwrap();
    for s in [
        "claude-ai",
        "api.anthropic.com",
        "sk-ant-oat",
        "X-Zygo-Token",
        "zygo_session_token_invalid",
        "zygo_claude_no_login",
        "zygo_subscription_local_only",
        "no idle expiry",
        "/model",
        "consumer terms",
    ] {
        assert!(doc.contains(s), "docs/passthrough.md: {s}");
    }
}

// ---- HUD-6: session spend and tokens ----

/// (tokens_in, tokens_out, spend_usd, requests_total, requests_priced).
type Spend = (Option<u64>, Option<u64>, Option<f64>, Option<u64>, Option<u64>);

/// The HUD-6 status fields of `g` once `n` usage rows are handled.
fn spend(t: &T, g: &SessionGrant, n: u64) -> Spend {
    assert!(t.h.usage_written(n, Duration::from_secs(10)));
    let s = t.h.session(&g.session).unwrap().status();
    (s.tokens_in, s.tokens_out, s.spend_usd, s.requests_total, s.requests_priced)
}

#[test] // H§7.3 step 4, AU15, AU16, §14, A-D28: rows of a `claude` route cost 0; the session spend is notional, at the
        // price of the model's first priced route
fn session_spend_uses_the_notional_price_of_the_first_priced_route() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    let s = t.h.session(&g.session).unwrap().status();
    assert_eq!((s.tokens_in, s.tokens_out, s.spend_usd, s.requests_total, s.requests_priced), (Some(0), Some(0), Some(0.0), Some(0), Some(0)));
    assert_eq!((s.spend_notional, s.mode, s.team_session), (Some(true), Some(LaunchMode::Login), Some(false)));
    // claude-test-1: p-anth (4 / 20 / 0.2 / 8, its key absent), then claude (no price): the first route with a price.
    assert_eq!(post_pt(&t, &g, M, mb("claude-test-1"), &[]).0, 200);
    let one = (11.0 * 4.0 + 22.0 * 20.0) / 1e6;
    assert_eq!(spend(&t, &g, 1), (Some(11), Some(22), Some(one), Some(1), Some(1)));
    // `[1m]` is not part of the resolved name; a pinned role takes the same price.
    assert_eq!(post_pt(&t, &g, M, mb("claude-test-1[1m]"), &[]).0, 200);
    assert_eq!(spend(&t, &g, 2), (Some(22), Some(44), Some(one + one), Some(2), Some(2)));
    assert_eq!(post_pt(&t, &g, M, mb("lead"), &[]).0, 200);
    assert_eq!(spend(&t, &g, 3), (Some(33), Some(66), Some(3.0 * one), Some(3), Some(3)));
    // A model with no priced route (test-mix: claude, then p-mix with no price): counted, not priced.
    assert_eq!(post_pt(&t, &g, M, mb("mixed"), &[]).0, 200);
    assert_eq!(spend(&t, &g, 4), (Some(44), Some(88), Some(3.0 * one), Some(4), Some(3)));
    // A request with no token (refused before any upstream) is in neither count (AU15).
    assert_eq!(post_pt(&t, &g, M, br#"{"model":5}"#.to_vec(), &[]).0, 400);
    assert_eq!(spend(&t, &g, 5), (Some(44), Some(88), Some(3.0 * one), Some(4), Some(3)));
    let rows = rows(&t, &g);
    assert_eq!(rows.len(), 5);
    assert!(rows.iter().all(|r| r.estimated_usd == 0.0), "§14: a subscription row costs 0");
    assert_eq!(
        rows.iter().map(|r| (r.provider.as_str(), r.passthrough)).collect::<Vec<_>>(),
        [("claude", true); 4].into_iter().chain([("", false)]).collect::<Vec<_>>()
    );
    assert_eq!(t.h.session(&g.session).unwrap().status().spend_notional, Some(true));
}

#[test] // AU5, H§7.3 step 3, AU33: the row cost and the session spend are one `Prices::cost` result
fn e2e_local_spend_is_the_row_cost() {
    let priced = "key = \"keychain:k-same\"\n[model.route.price_usd_per_mtok]\ninput = 4.0\noutput = 20.0\ncache_read = 0.2\ncache_write = 8.0\ncache_write_5m = 5.0\nlong_context = { above = 5000, input = 40.0, output = 200.0, cache_read = 2.0, cache_write = 80.0 }\n";
    let t = setup(&model("test-priced", &[prov("p-priced", "{UP}/priced", "up-priced", priced)]));
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), false);
    let hd = [("x-api-key", g.token.as_str()), ("x-zygo-session", g.session.as_str())];
    let s = t.h.session(&g.session).unwrap().status();
    assert_eq!((s.spend_usd, s.spend_notional, s.mode, s.team_session), (Some(0.0), Some(false), Some(LaunchMode::Key), Some(false)));
    // The split is read: 200 five-minute tokens at 5.0, 100 one-hour tokens at 8.0.
    t.up.reply(&json!({"id":"m","type":"message","role":"assistant","content":[],"usage":{"input_tokens":100,"output_tokens":10,
        "cache_read_input_tokens":1000,"cache_creation_input_tokens":300,"cache_creation":{"ephemeral_5m_input_tokens":200,"ephemeral_1h_input_tokens":100}}}));
    assert_eq!(send(&t, "POST", M, &hd, Some(mb("test-priced"))).0, 200);
    let one = (100.0 * 4.0 + 10.0 * 20.0 + 1000.0 * 0.2 + 200.0 * 5.0 + 100.0 * 8.0) / 1e6;
    assert_eq!(spend(&t, &g, 1), (Some(1400), Some(10), Some(one), Some(1), Some(1)));
    let w = rows(&t, &g);
    assert_eq!((w[0].estimated_usd, w[0].cache_write_tokens, w[0].provider.as_str()), (one, 300, "p-priced"));
    // No split: every write at `cache_write`; a prompt above `long_context.above` takes the tier (H§7.3 step 1).
    t.up.reply(&json!({"id":"m","type":"message","role":"assistant","content":[],"usage":{"input_tokens":5000,"output_tokens":1,
        "cache_read_input_tokens":0,"cache_creation_input_tokens":10}}));
    assert_eq!(send(&t, "POST", M, &hd, Some(mb("test-priced"))).0, 200);
    let two = (5000.0 * 40.0 + 200.0 + 10.0 * 80.0) / 1e6;
    assert_eq!(spend(&t, &g, 2), (Some(1400 + 5010), Some(11), Some(one + two), Some(2), Some(2)));
    let w = rows(&t, &g);
    assert_eq!(w.iter().map(|r| r.estimated_usd).sum::<f64>(), one + two);
    // A route with no price: counted, not priced, row cost 0.
    assert_eq!(send(&t, "POST", M, &hd, Some(mb("code"))).0, 200);
    assert_eq!(spend(&t, &g, 3), (Some(1400 + 5010 + 5010), Some(12), Some(one + two), Some(3), Some(2)));
    // A reply with no token: in neither count (AU15).
    t.up.reply(&json!({"id":"m","type":"message","role":"assistant","content":[],"usage":{"input_tokens":0,"output_tokens":0}}));
    assert_eq!(send(&t, "POST", M, &hd, Some(mb("test-priced"))).0, 200);
    assert_eq!(spend(&t, &g, 4), (Some(1400 + 5010 + 5010), Some(12), Some(one + two), Some(3), Some(2)));
}

// ---- HUD-9: H§14 #14, proxy part ----

#[test] // H§14 #14 (proxy part): H§7.3 step 4, AU15; the status reply over HTTP
fn h14_14_passthrough_rows_cost_zero_and_the_status_spend_is_notional() {
    let t = setup("");
    let g = grant(&t, "claude-code".parse::<Agent>().unwrap(), true);
    // The reply of a status request of the session, parsed as the session client parses it.
    let reply = |n: u64| -> SessionStatus {
        assert!(t.h.usage_written(n, Duration::from_secs(10)), "usage rows not written");
        let hd = [("x-api-key", g.token.as_str()), ("x-zygo-session", g.session.as_str())];
        let r = send(&t, "GET", &format!("v1/zygo/sessions/{}/status", g.session), &hd, None);
        assert_eq!(r.0, 200, "{}", String::from_utf8_lossy(&r.2));
        serde_json::from_slice(&r.2).unwrap()
    };
    // Every token kind in the upstream usage, so the notional cost uses each of the four rates.
    t.anth.reply(&json!({"id":"m","type":"message","role":"assistant","content":[],"usage":{"input_tokens":100,"output_tokens":10,
        "cache_read_input_tokens":1000,"cache_creation_input_tokens":300}}));
    assert_eq!(post_pt(&t, &g, M, mb("claude-test-1"), &[]).0, 200);
    assert_eq!(post_pt(&t, &g, M, mb("claude-test-1"), &[]).0, 200);
    let s = reply(2);
    // The rows: the model `claude-test-1` on `claude`; its first route `p-anth` has a price; the row cost is 0 (§14).
    let w = rows(&t, &g);
    assert_eq!(w.len(), 2);
    for r in &w {
        assert_eq!((r.model.as_str(), r.provider.as_str(), r.passthrough, r.status), ("claude-test-1", "claude", true, 200));
        assert_eq!((r.input_tokens, r.output_tokens, r.cache_read_tokens, r.cache_write_tokens), (100, 10, 1000, 300));
        assert_eq!(r.estimated_usd, 0.0);
    }
    // The notional cost: the tokens × the price of `p-anth` (4 / 20 / 0.2 / 8 USD per million tokens), per request.
    let one = (100.0 * 4.0 + 10.0 * 20.0 + 1000.0 * 0.2 + 300.0 * 8.0) / 1e6;
    assert_eq!(t.h.session(&g.session).unwrap().status().spend_usd, Some(one + one));
    assert!((s.spend_usd.unwrap() - 2.0 * one).abs() < 1e-12, "{:?} != {}", s.spend_usd, 2.0 * one); // a JSON number
    assert_eq!((s.spend_notional, s.mode, s.team_session), (Some(true), Some(LaunchMode::Login), Some(false)));
    assert_eq!((s.requests_total, s.requests_priced), (Some(2), Some(2)));
    assert_eq!((s.tokens_in, s.tokens_out), (Some(2 * 1400), Some(20)));
    // A key-mode session, same proxy: `spend_notional` is false.
    let n = grant(&t, "claude-code".parse::<Agent>().unwrap(), false);
    assert_eq!(t.h.session(&n.session).unwrap().status().spend_notional, Some(false));
}

// ---- AP-7 Acceptance: the `claude` kind ----

fn cc() -> Agent {
    "claude-code".parse::<Agent>().unwrap()
}

#[test] // A§5.1 row `claude`, A§5.5: a role pinned to `claude` goes to the login's host with the client's login and no key
fn pinned_role_sends_the_client_login_to_the_claude_host_and_no_key() {
    let t = setup("");
    let g = grant(&t, cc(), true);
    let n0 = t.keys.calls.load(Ordering::SeqCst);
    let r = post_pt(&t, &g, M, mb("lead"), &cc_headers("main"));
    assert_eq!((r.0, hv(&r.1, "x-zygo-role"), hv(&r.1, "x-zygo-model")), (200, "lead", "claude-test-1"));
    let got = t.anth.got();
    assert_eq!(got.len(), 1);
    let h = &got[0].headers;
    assert_eq!(h.get_all("authorization").iter().collect::<Vec<_>>(), [BEARER]);
    assert!(h.get("x-api-key").is_none(), "no zygo key");
    assert!(!has(&got[0].body, g.token.as_bytes()) && h.values().all(|v| !has(v.as_bytes(), g.token.as_bytes())), "no session token");
    assert_eq!(t.keys.calls.load(Ordering::SeqCst), n0, "no key is read");
    assert!(t.up.got().is_empty());
}

#[test] // A§5.5: the login is removed from a request to any other provider, in the same session
fn login_header_removed_for_other_providers_in_the_same_session() {
    let t = setup("");
    let g = grant(&t, cc(), true);
    assert_eq!(post_pt(&t, &g, M, mb("code"), &cc_headers("main")).0, 200);
    let u = t.up.at("/same/v1/messages");
    assert_eq!(hv(&u.headers, "x-api-key"), "test-key-same");
    assert!(u.headers.get("authorization").is_none());
    assert!(!oat_seen(&t.up));
    assert_eq!(post_pt(&t, &g, M, mb("lead"), &[]).0, 200);
    assert_eq!(hv(&t.anth.at("/v1/messages").headers, "authorization"), BEARER);
    assert_eq!(post_pt(&t, &g, M, mb("code"), &[]).0, 200);
    assert!(!oat_seen(&t.up), "the login reaches only the claude host");
    assert_eq!(t.anth.got().len(), 1);
}

#[test] // A§5.4, A§5.8 row `PassthroughStage`: role names resolve in a login-mode session (role, profile override, custom role)
fn role_names_resolve_in_a_login_mode_session() {
    let t = setup("");
    let profile = Profile {
        name: "p".into(),
        overrides: BTreeMap::from([("code".to_string(), "claude-test-1@claude".to_string())]),
        roles: BTreeMap::from([(
            "bench".to_string(),
            CustomRole { model: "test-same".into(), description: "Runs benchmarks.".into(), prompt: "You run benchmarks.".into(), writes: false },
        )]),
        ..Default::default()
    };
    let g = grant_profile(&t, cc(), true, Some(profile));
    // The profile override pins `code` to `claude`.
    let r = post_pt(&t, &g, M, mb("code"), &[]);
    assert_eq!((r.0, hv(&r.1, "x-zygo-role"), hv(&r.1, "x-zygo-model")), (200, "code", "claude-test-1"));
    assert_eq!(t.anth.got().len(), 1);
    // A custom role of the profile.
    let r = post_pt(&t, &g, M, mb("bench"), &[]);
    assert_eq!((r.0, hv(&r.1, "x-zygo-role"), hv(&r.1, "x-zygo-model")), (200, "bench", "test-same"));
    assert!(t.up.at("/same/v1/messages").headers.get("authorization").is_none());
    // A config role, unpinned: its first usable route is `claude`.
    let r = post_pt(&t, &g, M, mb("mixed"), &[]);
    assert_eq!((r.0, hv(&r.1, "x-zygo-role"), hv(&r.1, "x-zygo-model")), (200, "mixed", "test-mix"));
    assert_eq!(t.anth.got().len(), 2);
    assert_eq!(serde_json::from_slice::<Value>(&t.anth.at("/v1/messages").body).unwrap()["model"], "claude-mix-1");
    assert!(t.h.usage_written(3, Duration::from_secs(10)));
    let w = rows(&t, &g);
    assert_eq!(
        w.iter().map(|r| (r.role_requested.as_deref(), r.role_served.as_deref(), r.provider.as_str())).collect::<Vec<_>>(),
        [(Some("code"), Some("code"), "claude"), (Some("bench"), Some("bench"), "p-same"), (Some("mixed"), Some("mixed"), "claude")]
    );
}

#[test] // A§5.4 item 5: `X-Zygo-Token` identifies a login-mode session; a bad token is `zygo_session_token_invalid`
fn x_zygo_token_identifies_a_login_session_and_a_bad_token_is_session_token_invalid() {
    let t = setup("");
    let g = grant(&t, cc(), true);
    let n = grant(&t, cc(), false);
    assert_eq!(post_pt(&t, &g, M, mb("lead"), &[]).0, 200);
    assert!(t.h.usage_written(1, Duration::from_secs(10)));
    assert_eq!(rows(&t, &g).len(), 1, "the row is the session's");
    let bad = format!("zyg_s_{}", ulid());
    for hd in [
        vec![("x-zygo-token", bad.as_str()), ("x-zygo-session", g.session.as_str())],
        vec![("x-zygo-token", n.token.as_str()), ("x-zygo-session", n.session.as_str())],
        vec![("x-zygo-token", g.token.as_str()), ("x-zygo-session", n.session.as_str())],
        vec![("x-zygo-token", g.token.as_str())],
    ] {
        let mut hd = hd;
        hd.push(("authorization", BEARER));
        let r = send(&t, "POST", M, &hd, Some(mb("lead")));
        token_invalid_r(&r);
        assert!(!has(&r.2, OAT.as_bytes()) && !has(&r.2, g.token.as_bytes()));
    }
    assert_eq!(t.anth.got().len(), 1);
}

#[test] // A§5.8: a pinned `claude` route with no login on the allowlist is `zygo_claude_no_login`; unpinned, it drops
fn pinned_claude_without_login_is_claude_no_login_and_unpinned_drops() {
    let t = setup("");
    let g = grant(&t, cc(), true);
    for m in ["lead", "claude-test-1@claude"] {
        no_login_r(&send(&t, "POST", M, &pt(&g), Some(mb(m))));
        no_login_r(&post_pt(&t, &g, M, mb(m), &[("x-api-key", "k")]));
    }
    assert!(t.anth.got().is_empty() && t.up.got().is_empty());
    // Unpinned, another candidate serves: `claude` drops, `p-mix` answers.
    let r = send(&t, "POST", M, &pt(&g), Some(mb("mixed")));
    assert_eq!(r.0, 200, "{}", String::from_utf8_lossy(&r.2));
    let u = t.up.at("/mix/v1/messages");
    assert_eq!((hv(&u.headers, "x-api-key"), u.headers.get("authorization").is_none()), ("test-key-same", true));
    // Unpinned, no other candidate serves (`p-anth` has no key; `claude` has no login and does not count): no key.
    assert_eq!(st(&send(&t, "POST", M, &pt(&g), Some(mb("claude-test-1")))), (503, "zygo_provider_key_missing".to_string()));
    assert!(t.anth.got().is_empty());
}

#[test] // A§5.4 item 6, A§5.1 row `claude`: a client whose descriptor names no Claude credential drops the unpinned route
fn client_without_claude_credential_drops_the_unpinned_claude_route() {
    let t = setup("");
    let oc: Agent = "opencode".parse().unwrap();
    assert!(oc.spec().passthrough_credential.is_none());
    let g = grant(&t, oc, false);
    let hd = [("x-api-key", g.token.as_str()), ("x-zygo-session", g.session.as_str()), ("authorization", BEARER)];
    let r = send(&t, "POST", M, &hd, Some(mb("mixed")));
    assert_eq!((r.0, hv(&r.1, "x-zygo-model")), (200, "test-mix"));
    let u = t.up.at("/mix/v1/messages");
    assert!(u.headers.get("authorization").is_none() && !oat_seen(&t.up));
    no_login_r(&send(&t, "POST", M, &hd, Some(mb("lead"))));
    assert!(t.anth.got().is_empty());
    assert!(t.h.usage_written(2, Duration::from_secs(10)));
    assert_eq!(rows(&t, &g).iter().map(|r| r.provider.as_str()).collect::<Vec<_>>(), ["p-mix", ""]);
}

#[test] // A-D28, A§5.8 row usage: the row costs 0, names the provider `claude` and has the `passthrough` column true
fn usage_row_cost_0_provider_claude_passthrough_true() {
    let t = setup("");
    let g = grant(&t, cc(), true);
    t.anth.reply(&json!({"id":"m","type":"message","role":"assistant","content":[],"usage":{"input_tokens":1000,"output_tokens":100}}));
    assert_eq!(post_pt(&t, &g, M, mb("lead"), &[]).0, 200);
    assert_eq!(post_pt(&t, &g, M, mb("code"), &[]).0, 200);
    assert!(t.h.usage_written(2, Duration::from_secs(10)));
    let w = rows(&t, &g);
    assert_eq!(
        w.iter().map(|r| (r.provider.as_str(), r.passthrough, r.estimated_usd, r.input_tokens)).collect::<Vec<_>>(),
        [("claude", true, 0.0, 1000), ("p-same", false, 0.0, 11)]
    );
    // The session spend of the `claude` row is notional: `p-anth`'s price, the first priced route of `claude-test-1`.
    let s = t.h.session(&g.session).unwrap().status();
    assert_eq!((s.spend_usd, s.requests_priced), (Some((1000.0 * 4.0 + 100.0 * 20.0) / 1e6), Some(1)));
}

#[test] // §14, FIX-10: a status that is not 2xx on the `claude` kind writes its `upstream_errors` row; an `api-key` route does not
fn non_2xx_on_the_claude_kind_writes_upstream_errors() {
    let t = setup("");
    let g = grant(&t, cc(), true);
    let e = json!({"type":"error","error":{"type":"overloaded_error","message":"busy"}});
    t.anth.answer(529, &[], &e);
    t.up.answer(500, &[], &json!({"type":"error","error":{"type":"api_error","message":"down"}}));
    let r = post_pt(&t, &g, M, mb("lead"), &[]);
    assert_eq!((r.0, r.2.clone()), (529, e.to_string().into_bytes()));
    assert_eq!(post_pt(&t, &g, M, mb("code"), &[]).0, 500);
    assert!(t.h.usage_written(2, Duration::from_secs(10)));
    let w = errs(&t, &g);
    assert_eq!(w.len(), 1);
    assert_eq!((w[0].status, w[0].error_type.as_str(), w[0].error_message.as_str()), (529, "overloaded_error", "busy"));
    assert_eq!(rows(&t, &g).iter().map(|r| (r.provider.as_str(), r.status)).collect::<Vec<_>>(), [("claude", 529), ("p-same", 500)]);
}

#[test] // A-G5, A-D20: no login token in a log line (the debug form of the stage output), a usage row, an error body or a file
fn no_login_token_in_a_log_line_usage_row_or_error_body() {
    let t = setup("");
    let g = grant(&t, cc(), true);
    let login = ["sk-ant-", "oat01-", &ulid().to_string(), &ulid().to_string()].concat();
    let bearer = format!("Bearer {login}");
    let post = |m: &str, extra: &[(&str, &str)]| {
        let mut hd = pt(&g);
        hd.push(("authorization", bearer.as_str()));
        hd.extend_from_slice(extra);
        send(&t, "POST", M, &hd, Some(mb(m)))
    };
    t.anth.answer(401, &[], &json!({"type":"error","error":{"type":"authentication_error","message": format!("bad {login}")}}));
    let mut out = vec![post("lead", &[]), post("lead", &[("x-api-key", "k")]), post("test-off", &[]), post("@nope", &[])];
    t.anth.answer(200, &[], &serde_json::from_str::<Value>(REPLY).unwrap());
    out.push(post("lead", &[]));
    out.push(post("code", &[]));
    assert_eq!(out.iter().map(|r| r.0).collect::<Vec<_>>(), [401, 401, 503, 400, 200, 200]);
    // The proxy's own error bodies.
    for r in &out[1..4] {
        assert!(!has(&r.2, login.as_bytes()), "error body");
    }
    // The debug form of a resolved and credentialed request, as a log line would print it.
    let mut c = ctx(&g, &t, json!({"model": "lead", "max_tokens": 8, "messages": []}));
    c.headers = hm(&[("authorization", bearer.as_str())]);
    Pipeline::new(t.keys.clone()).on_request(&mut c).unwrap();
    let line = format!("{:?} {:?}", c.candidates, c.resolved);
    assert!(!line.contains(&login[3..]), "debug form: {line}");
    assert!(t.h.usage_written(6, Duration::from_secs(10)));
    let (rows, errs) = (format!("{:?}", rows(&t, &g)), format!("{:?}", errs(&t, &g)));
    assert!(!rows.contains(&login[3..]) && !errs.contains(&login[3..]), "usage row");
    assert!(read_all(t.d.path()).iter().all(|f| !has(f, &login.as_bytes()[3..])), "a file holds the login");
    assert!(!oat_seen(&t.up));
}

#[test] // design.md §4.3, D5: shutdown_and_status flushes usage rows and returns final notional spend with 5m/1h split
fn shutdown_and_status_returns_final_notional_spend_with_cache_write_split() {
    let prices = "[model.route.price_usd_per_mtok]\ninput = 4.0\noutput = 20.0\ncache_read = 0.2\ncache_write = 8.0\ncache_write_5m = 5.0\n";
    let extra = model(
        "claude-split-1",
        &[prov("p-split", "{UP}/split", "claude-split-1", &format!("key = \"keychain:k-absent\"\n{prices}")), route("claude", "claude-split-1")],
    );
    let t = setup(&extra);
    let db = t.d.path().join("data/usage.db");
    let g = grant(&t, cc(), true);
    t.anth.reply(&json!({
        "id": "m",
        "type": "message",
        "role": "assistant",
        "content": [],
        "usage": {
            "input_tokens": 1000,
            "output_tokens": 100,
            "cache_read_input_tokens": 500,
            "cache_creation_input_tokens": 1500,
            "cache_creation": {
                "ephemeral_5m_input_tokens": 1000,
                "ephemeral_1h_input_tokens": 500
            }
        }
    }));
    assert_eq!(post_pt(&t, &g, M, mb("claude-split-1"), &[]).0, 200);
    // Do not wait on usage_written: shutdown_and_status must flush queued rows itself.
    let s: SessionStatus = t.h.shutdown_and_status(&g.session).expect("final session status");
    let expected = (1000.0 * 4.0 + 100.0 * 20.0 + 500.0 * 0.2 + 1000.0 * 5.0 + 500.0 * 8.0) / 1e6;
    assert_eq!((s.spend_usd, s.spend_notional, s.requests_total, s.requests_priced), (Some(expected), Some(true), Some(1), Some(1)));
    let w = Store::open(&db).unwrap().requests_for_session(&g.session).unwrap();
    assert_eq!(
        w.iter()
            .map(|r| (
                r.provider.as_str(),
                r.passthrough,
                r.estimated_usd,
                r.input_tokens,
                r.output_tokens,
                r.cache_read_tokens,
                r.cache_write_tokens
            ))
            .collect::<Vec<_>>(),
        [("claude", true, 0.0, 1000, 100, 500, 1500)]
    );
}

#[test] // design.md §4.3: unknown or empty session id returns None after shutdown
fn shutdown_and_status_unknown_session_returns_none() {
    let t = setup("");
    assert!(t.h.shutdown_and_status("no-such-session").is_none());
}
