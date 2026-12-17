//! The `codex` kind (auth providers design A§5.1 row `codex`, A§5.6 items 1, 2, 4 to 7, A§5.2, A§4 Account; A-D25,
//! A-D28, A-G1, A-G3, A-G5): a role pinned to `codex` gets its answer from the Codex backend on the ChatGPT login of
//! the account's `auth.json`. The fake backend (`support/codex.rs`) is reached as `chatgpt.com` and the fake
//! Anthropic upstream as `api.anthropic.com` through `upstream_test`; each account directory is under a temporary
//! directory (the default account is `<home>/.codex` with a temporary home). Tokens and account ids are built at run
//! time; no real login is read.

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

fn has(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn hv<'a>(h: &'a HeaderMap, n: &str) -> &'a str {
    h.get(n).map(|v| v.to_str().unwrap()).unwrap_or("")
}

/// (status, error.type, error.message) of an Anthropic error body.
fn err(r: &Reply) -> (u16, String, String) {
    let v: Value = serde_json::from_slice(&r.2).unwrap_or_else(|_| panic!("not JSON: {}", String::from_utf8_lossy(&r.2)));
    assert_eq!(v["type"], "error");
    (r.0, v["error"]["type"].as_str().unwrap().to_string(), v["error"]["message"].as_str().unwrap().to_string())
}

fn rows(t: &T, g: &SessionGrant, n: u64) -> Vec<RequestRow> {
    assert!(t.h.usage_written(n, Duration::from_secs(10)), "usage rows not written");
    Store::open(&t.d.path().join("data/usage.db")).unwrap().requests_for_session(&g.session).unwrap()
}

/// The text of the Messages body `b` (its text blocks joined).
fn text(b: &[u8]) -> String {
    let v: Value = serde_json::from_slice(b).unwrap_or_else(|_| panic!("not JSON: {}", String::from_utf8_lossy(b)));
    v["content"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str()).collect()
}

/// The text deltas of a Messages SSE body.
fn sse_text(b: &[u8]) -> String {
    String::from_utf8_lossy(b)
        .lines()
        .filter_map(|l| l.strip_prefix("data: "))
        .filter_map(|d| serde_json::from_str::<Value>(d).ok())
        .filter_map(|v| v["delta"]["text"].as_str().map(str::to_string))
        .collect()
}

fn uuid_form(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.iter().map(|p| p.len()).collect::<Vec<_>>() == [8, 4, 4, 4, 12] && parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The bytes of every file under `dir` except the input `config.toml` and the fake `auth.json` files.
fn read_all(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(read_all(&p));
        } else if p.file_name().is_some_and(|n| n != "config.toml" && n != "auth.json")
            && let Ok(b) = std::fs::read(&p)
        {
            out.push((p, b));
        }
    }
    out
}

// ---- Acceptance ----

#[test] // A§5.6 item 4, PA1: the path, the bearer token and the account id of `auth.json`, and each header of PA1
fn pinned_codex_role_reaches_the_backend_on_the_pa1_path_with_the_login_and_the_pa1_headers() {
    let t = setup();
    let g = grant(&t);
    let r = post(&t, &g, &mb("code", false));
    assert_eq!((r.0, hv(&r.1, "x-zygo-role"), hv(&r.1, "x-zygo-model")), (200, "code", "gpt-test"), "{}", String::from_utf8_lossy(&r.2));
    let got = t.cx.got();
    assert_eq!(got.len(), 1);
    let q = &got[0];
    let rec = support::record();
    assert_eq!(rec["pa1"]["base_url"], format!("https://{}/backend-api/codex", support::HOST));
    assert_eq!(q.path, format!("/backend-api/codex{}", rec["pa1"]["path"].as_str().unwrap()));
    assert_eq!(q.path, support::PATH);
    assert_eq!(q.headers.get_all("authorization").iter().collect::<Vec<_>>(), [format!("Bearer {}", t.login.token).as_str()]);
    assert_eq!(q.header("chatgpt-account-id"), t.login.account);
    // Each header of PA1: the plain values of the record as recorded, a uuid for each `uuid` shape word.
    let pa1 = rec["pa1"]["headers"].as_object().unwrap();
    for (name, want) in pa1 {
        let want = want.as_str().unwrap();
        let got = q.header(name);
        match (name.as_str(), want) {
            ("authorization" | "chatgpt-account-id", _) => {}
            (n, _) if codex::NOT_SENT.contains(&n) => assert!(q.headers.get(n).is_none(), "{n} is not sent"),
            (n, "uuid") => assert!(uuid_form(got), "{n}: {got}"),
            (n, w) => assert_eq!(got, w, "{n}"),
        }
    }
    // Each header of PA1 that is not sent has its reason in `NOT_SENT`, and names a header of the record.
    for n in codex::NOT_SENT {
        assert!(pa1.contains_key(*n), "{n}");
    }
    // The client's own Claude login and the zygo token never reach the backend.
    assert!(q.headers.values().all(|v| !has(v.as_bytes(), OAT.as_bytes()) && !has(v.as_bytes(), g.token.as_bytes())));
    assert!(!has(&q.body, OAT.as_bytes()) && !has(&q.body, g.token.as_bytes()));
    assert_eq!(q.json()["model"], "gpt-6.2-sol");
    // read_login and state read the same login.
    let dir = account_dir(&t.paths(), &t.home(), None);
    assert_eq!(dir, t.home().join(".codex"));
    let l = read_login(&dir).unwrap();
    assert_eq!(l.access_token().expose(), t.login.token);
    assert_eq!(l.account_id().map(Secret::expose), Some(t.login.account.as_str()));
    let exp = l.expires();
    assert_eq!(state(&dir, exp - Duration::from_secs(1)), LoginState::Ok(exp));
    assert_eq!(state(&dir, exp), LoginState::Expired(exp));
    // A token expired at read time is renewed before use (AP-14, `codex_refresh`); this harness names no token
    // endpoint, so the refresh is refused and the expired token is not sent.
    let old = Login { token: support::token(support::now_s() - 60), account: t.login.account.clone() };
    support::write_auth(&dir, &old);
    assert!(matches!(state(&dir, SystemTime::now()), LoginState::Expired(_)));
    let r = post(&t, &g, &mb("code", false));
    assert_eq!(err(&r).0, 503);
    assert_eq!(err(&r).1, "zygo_auth_refresh_failed");
    assert_eq!(t.cx.got().len(), 1);
}

#[test] // A§5.6 item 4, PA1 `forced_body_fields`: store false, stream true, instructions present, whatever the client sent
fn the_body_holds_each_forced_field_of_pa1() {
    let t = setup();
    let g = grant(&t);
    let mut with_system = mb("code", false);
    with_system["system"] = json!("be brief");
    assert_eq!(post(&t, &g, &with_system).0, 200);
    assert_eq!(post(&t, &g, &mb("code", true)).0, 200);
    let mut asked = mb("code", false);
    asked["store"] = json!(true);
    asked["instructions"] = json!(7);
    assert_eq!(post(&t, &g, &asked).0, 200);
    let rec = support::record();
    let forced = &rec["pa1"]["forced_body_fields"]["sent_by_codex"];
    let bodies: Vec<Value> = t.cx.got().iter().map(|q| q.json()).collect();
    assert_eq!(bodies.len(), 3);
    for b in &bodies {
        assert_eq!((&b["store"], &b["stream"]), (&forced["store"], &forced["stream"]), "{b}");
        assert!(b["instructions"].is_string(), "{b}");
    }
    assert_eq!(bodies[0]["instructions"], "be brief");
    assert_eq!(bodies[1]["instructions"], "");
    assert_eq!(bodies[2]["instructions"], "");
}

/// AP-17 live run: the Codex backend sends its 2xx stream with no content-type (PA1 `response_content_type` null); zygo
/// reads it as a stream: a streaming client gets Messages events, another client one collected answer.
#[test]
fn a_2xx_stream_with_no_content_type_is_read_as_a_stream() {
    let t = setup();
    let g = grant(&t);
    t.cx.answer(200, "", &[], support::stream(support::TEXT));
    let r = post(&t, &g, &mb("code", false));
    assert_eq!(r.0, 200, "{}", String::from_utf8_lossy(&r.2));
    assert!(hv(&r.1, "content-type").starts_with("application/json"), "{:?}", r.1);
    assert_eq!(text(&r.2), support::TEXT);
    let r = post(&t, &g, &mb("code", true));
    assert_eq!(r.0, 200, "{}", String::from_utf8_lossy(&r.2));
    assert!(hv(&r.1, "content-type").starts_with("text/event-stream"), "{:?}", r.1);
    let body = String::from_utf8_lossy(&r.2);
    assert!(body.contains("event: message_start") && body.contains("event: message_stop"), "{body}");
    assert!(body.contains(support::TEXT), "{body}");
}

/// AP-17 live run: with `x-openai-internal-codex-responses-lite` the backend answers 400 unless `parallel_tool_calls` is
/// false and `reasoning.context` is `all_turns` (PA1 `sent_by_codex`); zygo sends both, whatever the client asked.
#[test]
fn the_body_holds_reasoning_context_all_turns_and_no_parallel_tool_calls() {
    let t = setup();
    let g = grant(&t);
    assert_eq!(post(&t, &g, &mb("code", false)).0, 200);
    let mut thinking = mb("code", false);
    thinking["thinking"] = json!({ "type": "enabled", "budget_tokens": 2048 });
    assert_eq!(post(&t, &g, &thinking).0, 200);
    let rec = support::record();
    let mut tools = mb("code", false);
    tools["tools"] = json!([{ "name": "Read", "description": "r", "input_schema": { "type": "object", "properties": {} } }]);
    tools["tool_choice"] = json!({ "type": "auto" });
    assert_eq!(post(&t, &g, &tools).0, 200);
    let sent = &rec["pa1"]["forced_body_fields"]["sent_by_codex"];
    let bodies: Vec<Value> = t.cx.got().iter().map(|q| q.json()).collect();
    assert_eq!(bodies.len(), 3);
    for b in &bodies {
        assert_eq!(&b["reasoning"]["context"], &sent["reasoning"]["context"], "{b}");
        assert_eq!(&b["parallel_tool_calls"], &sent["parallel_tool_calls"], "{b}");
    }
}

#[test] // A§5.6 item 4: a client request that is not streamed gets one collected answer of the streamed upstream answer
fn a_request_that_is_not_streamed_gets_one_collected_answer() {
    let t = setup();
    let g = grant(&t);
    let r = post(&t, &g, &mb("code", false));
    assert_eq!(r.0, 200);
    assert!(hv(&r.1, "content-type").starts_with("application/json"), "{:?}", r.1);
    let v: Value = serde_json::from_slice(&r.2).unwrap();
    assert_eq!((v["type"].as_str(), v["role"].as_str()), (Some("message"), Some("assistant")));
    assert_eq!(text(&r.2), support::TEXT);
    assert_eq!((v["usage"]["input_tokens"].as_u64(), v["usage"]["output_tokens"].as_u64()), (Some(11), Some(22)));
    // The upstream was asked for a stream, and answered one.
    assert_eq!(t.cx.got()[0].json()["stream"], true);
    // A streamed client request gets the stream.
    let r = post(&t, &g, &mb("code", true));
    assert_eq!(r.0, 200);
    assert!(hv(&r.1, "content-type").starts_with("text/event-stream"), "{:?}", r.1);
    assert_eq!(sse_text(&r.2), support::TEXT);
    // A stream with no completed answer is no answer.
    t.cx.answer(200, "text/event-stream", &[], support::stream("cut").split("event: response.completed").next().unwrap().to_string());
    let r = post(&t, &g, &mb("code", false));
    assert_eq!(err(&r).1, "zygo_upstream_bad_response");
}

#[test] // D6: a non-streamed answer that ends in `response.failed` is a 502 with the upstream message; an empty completed one is a 200
fn non_streamed_codex_failed_end_is_an_upstream_error_and_empty_completed_is_ok() {
    let t = setup();
    let g = grant(&t);
    let failed = |e: Value| format!("event: response.failed\ndata: {}\n\n", json!({"type":"response.failed","sequence_number":1,"response":e}));
    let msg = "The model is overloaded";
    t.cx.answer(200, "text/event-stream", &[], failed(json!({"id":"resp_cx","status":"failed","error":{"code":"server_error","message":msg}})));
    let r = post(&t, &g, &mb("code", false));
    assert_eq!(r.0, 502);
    assert_eq!(err(&r), (502, "zygo_upstream_failed".to_string(), msg.to_string()));
    // No message: a fixed one, still the failure code. The access token in a message is scrubbed.
    t.cx.answer(200, "text/event-stream", &[], failed(json!({"status":"failed"})));
    let r = post(&t, &g, &mb("code", false));
    assert_eq!(err(&r), (502, "zygo_upstream_failed".to_string(), "upstream response failed".to_string()));
    let tk = t.login.token.clone();
    t.cx.answer(200, "text/event-stream", &[], failed(json!({"error":{"message":format!("bad {tk} end")}})));
    let r = post(&t, &g, &mb("code", false));
    assert_eq!(err(&r), (502, "zygo_upstream_failed".to_string(), "bad [REDACTED] end".to_string()));
    // A completed answer with an empty output is a valid answer.
    let done = json!({"type":"response.completed","sequence_number":1,"response":{"id":"resp_cx","object":"response","model":"gpt-6.2-sol","status":"completed","output":[],"usage":{"input_tokens":1,"output_tokens":0,"total_tokens":1}}});
    t.cx.answer(200, "text/event-stream", &[], format!("event: response.completed\ndata: {done}\n\n"));
    let r = post(&t, &g, &mb("code", false));
    assert_eq!(r.0, 200, "{}", String::from_utf8_lossy(&r.2));
    let v: Value = serde_json::from_slice(&r.2).unwrap();
    assert_eq!(v["content"], json!([]));
}

#[test] // A§5.6 item 6, K§6.4.4: the access token in an upstream answer body or header is scrubbed
fn the_access_token_in_an_upstream_body_or_header_is_scrubbed() {
    let t = setup();
    let g = grant(&t);
    let tk = t.login.token.clone();
    let echo = format!("echo {tk} end");
    t.cx.answer(200, "text/event-stream", &[("x-echo", &tk)], support::stream(&echo));
    for stream in [false, true] {
        let r = post(&t, &g, &mb("code", stream));
        assert_eq!(r.0, 200, "stream {stream}");
        assert!(!has(&r.2, tk.as_bytes()), "stream {stream}: {}", String::from_utf8_lossy(&r.2));
        assert!(r.1.values().all(|v| !has(v.as_bytes(), tk.as_bytes())), "stream {stream}");
        assert!(r.1.get("x-echo").is_none());
        let got = if stream { sse_text(&r.2) } else { text(&r.2) };
        assert_eq!(got, "echo [REDACTED] end", "stream {stream}");
    }
    // An error body that echoes the token.
    t.cx.answer(
        400,
        "application/json",
        &[("x-echo", &tk)],
        json!({"error":{"type":"invalid_request_error","message":format!("bad {tk}")}}).to_string(),
    );
    let r = post(&t, &g, &mb("code", false));
    assert_eq!(r.0, 400);
    assert!(!has(&r.2, tk.as_bytes()) && r.1.values().all(|v| !has(v.as_bytes(), tk.as_bytes())), "{}", String::from_utf8_lossy(&r.2));
}

#[test] // A§5.6 item 7: no login in the account drops the candidate; each candidate dropped is 503 zygo_auth_missing
fn an_account_without_a_login_drops_the_candidate_and_all_dropped_is_auth_missing() {
    let t = setup();
    let g = grant(&t);
    // Unpinned: `codex-none` drops, `p-oa` serves.
    t.up.answer(
        200,
        "application/json",
        &[],
        json!({"id":"r","object":"response","status":"completed","output":[],"usage":{"input_tokens":1,"output_tokens":1}}).to_string(),
    );
    let r = post(&t, &g, &mb("gone", false));
    assert_eq!((r.0, hv(&r.1, "x-zygo-model")), (200, "gpt-gone"), "{}", String::from_utf8_lossy(&r.2));
    assert_eq!(t.up.got().iter().map(|q| q.path.clone()).collect::<Vec<_>>(), ["/oa/v1/responses"]);
    // Each candidate dropped: pinned, and unpinned with one route.
    let none = account_dir(&t.paths(), &t.home(), Some("none"));
    assert_eq!(none, t.d.path().join("data/auth/codex/none"));
    let malformed: [&[u8]; 6] = [
        b"{",
        b"[]",
        br#"{"auth_mode":"chatgpt","tokens":{"account_id":"a"}}"#,
        br#"{"auth_mode":"chatgpt","tokens":{"access_token":"","account_id":"a"}}"#,
        br#"{"auth_mode":"chatgpt","tokens":{"access_token":"not-a-jwt","account_id":"a"}}"#,
        br#"{"auth_mode":"chatgpt","tokens":{"access_token":"a.e30.c","account_id":"a"}}"#,
    ];
    let mut cases: Vec<Option<&[u8]>> = vec![None];
    cases.extend(malformed.iter().map(|b| Some(*b)));
    for case in cases {
        if let Some(b) = case {
            std::fs::create_dir_all(&none).unwrap();
            std::fs::write(none.join("auth.json"), b).unwrap();
        }
        assert_eq!(read_login(&none).err(), Some(Missing::NoLogin), "{case:?}");
        assert_eq!(state(&none, SystemTime::now()), LoginState::NoLogin, "{case:?}");
        for m in ["lone", "gpt-only", "gpt-gone@codex-none"] {
            let e = err(&post(&t, &g, &mb(m, false)));
            assert_eq!((e.0, e.1.as_str()), (503, "zygo_auth_missing"), "{m} {case:?}");
            assert!(e.2.contains("run zygo auth codex-none add"), "{}", e.2);
        }
    }
    assert!(t.cx.got().is_empty(), "no dropped candidate reaches the backend");
    assert_eq!(t.up.got().len(), 1);
}

#[test] // A§5.6 item 1, A§4, A-D25, A-G3: a provider with `account = "work"` reads `<data_dir>/auth/codex/work/auth.json`
fn an_account_named_work_reads_its_auth_json_under_the_data_dir() {
    let t = setup();
    let g = grant(&t);
    let work_dir = account_dir(&t.paths(), &t.home(), Some("work"));
    assert_eq!(work_dir, t.d.path().join("data/auth/codex/work"));
    assert_eq!(account_dir(&t.paths(), &t.home(), Some("default")), t.home().join(".codex"));
    let work = Login::new();
    support::write_auth(&work_dir, &work);
    assert_eq!(post(&t, &g, &mb("work", false)).0, 200);
    assert_eq!(post(&t, &g, &mb("code", false)).0, 200);
    let got = t.cx.got();
    assert_eq!(
        got.iter().map(|q| (q.header("authorization").to_string(), q.header("chatgpt-account-id").to_string())).collect::<Vec<_>>(),
        [(format!("Bearer {}", work.token), work.account.clone()), (format!("Bearer {}", t.login.token), t.login.account.clone())]
    );
    let w = rows(&t, &g, 2);
    assert_eq!(w.iter().map(|r| r.provider.as_str()).collect::<Vec<_>>(), ["codex-work", "codex"]);
}

#[test] // A-D28, A§5.2: the usage row has cost 0 and the provider name
fn the_usage_row_has_cost_0_and_the_provider_name() {
    let t = setup();
    let g = grant(&t);
    assert_eq!(post(&t, &g, &mb("code", false)).0, 200);
    assert_eq!(post(&t, &g, &mb("code", true)).0, 200);
    let w = rows(&t, &g, 2);
    assert_eq!(
        w.iter()
            .map(|r| (r.provider.as_str(), r.estimated_usd, r.passthrough, r.input_tokens, r.output_tokens, r.model.as_str()))
            .collect::<Vec<_>>(),
        [("codex", 0.0, true, 11, 22, "gpt-test"), ("codex", 0.0, true, 11, 22, "gpt-test")]
    );
    assert_eq!(ProviderKind::Codex.fixed().map(|f| (f.base_url, f.dialects)), Some((codex::BASE_URL, &[Dialect::Openai][..])));
}

#[test] // A-G1: one session, a role pinned to `claude` and a role pinned to `codex`, each to its own host with its own credential
fn one_session_sends_claude_and_codex_roles_each_to_its_host_with_its_credential() {
    let t = setup();
    let g = grant(&t);
    for _ in 0..2 {
        let r = post(&t, &g, &mb("lead", false));
        assert_eq!((r.0, hv(&r.1, "x-zygo-model")), (200, "claude-test-1"), "{}", String::from_utf8_lossy(&r.2));
        let r = post(&t, &g, &mb("code", false));
        assert_eq!((r.0, hv(&r.1, "x-zygo-model")), (200, "gpt-test"), "{}", String::from_utf8_lossy(&r.2));
    }
    let tk = t.login.token.as_bytes();
    let (a, c) = (t.anth.got(), t.cx.got());
    assert_eq!((a.len(), c.len()), (2, 2));
    for q in &a {
        assert_eq!(q.path, "/v1/messages");
        assert_eq!(q.headers.get_all("authorization").iter().collect::<Vec<_>>(), [BEARER]);
        assert!(q.headers.get("chatgpt-account-id").is_none());
        assert!(q.headers.values().all(|v| !has(v.as_bytes(), tk)) && !has(&q.body, tk), "no codex token to the claude host");
    }
    for q in &c {
        assert_eq!(q.path, support::PATH);
        assert_eq!(q.header("authorization"), format!("Bearer {}", t.login.token));
        assert!(q.headers.values().all(|v| !has(v.as_bytes(), OAT.as_bytes())) && !has(&q.body, OAT.as_bytes()), "no claude login to codex");
    }
    assert!(t.up.got().is_empty());
    let w = rows(&t, &g, 4);
    assert_eq!(w.iter().map(|r| r.provider.as_str()).collect::<Vec<_>>(), ["claude", "codex", "claude", "codex"]);
}

#[test] // A-G5: no token in a log line, a usage row or an error body
fn no_token_in_a_log_line_a_usage_row_or_an_error_body() {
    let t = setup();
    let g = grant(&t);
    let tk = t.login.token.clone();
    let none = account_dir(&t.paths(), &t.home(), Some("none"));
    std::fs::create_dir_all(&none).unwrap();
    std::fs::write(none.join("auth.json"), format!(r#"{{"tokens":{{"access_token":"{tk}x.y"}}}}"#)).unwrap();
    let mut out = vec![post(&t, &g, &mb("code", false)), post(&t, &g, &mb("lone", false))];
    t.cx.answer(
        401,
        "application/json",
        &[("www-authenticate", &format!("Bearer {tk}"))],
        json!({"error":{"message":format!("expired {tk}")}}).to_string(),
    );
    out.push(post(&t, &g, &mb("code", false)));
    out.push(post(&t, &g, &mb("code", true)));
    assert_eq!(out.iter().map(|r| r.0).collect::<Vec<_>>(), [200, 503, 401, 401]);
    for r in &out {
        assert!(!has(&r.2, tk.as_bytes()) && r.1.values().all(|v| !has(v.as_bytes(), tk.as_bytes())), "{}", String::from_utf8_lossy(&r.2));
    }
    // The debug form of a resolved and credentialed request, as a log line would print it; and of the login.
    let s = t.h.session(&g.session).unwrap();
    let mut c = RequestCtx {
        cfg: s.cfg.clone(),
        session: s,
        route: ModelRoute::Messages,
        dialect: Dialect::Anthropic,
        headers: HeaderMap::new(),
        raw: Bytes::new(),
        body: mb("code", false),
        changed: false,
        resolved: None,
        candidates: vec![],
        adjustments: vec![],
        redactions: BTreeMap::new(),
        redacted: false,
        line_mode: false,
        plugin_line_mode: false,
    };
    Pipeline::new(t.keys.clone()).on_request(&mut c).unwrap();
    assert_eq!(c.candidates.len(), 1);
    let login = read_login(&account_dir(&t.paths(), &t.home(), None)).unwrap();
    let line = format!("{:?} {:?} {:?} {:#?} {:?}", c.candidates, c.resolved, login, login, state(&t.home().join(".codex"), UNIX_EPOCH));
    for secret in [tk.as_str(), &tk[tk.len() - 20..], t.login.account.as_str()] {
        assert!(!line.contains(secret), "debug form: {line}");
    }
    let w = format!("{:?}", rows(&t, &g, 4));
    assert!(!w.contains(&tk) && !w.contains(&t.login.account), "usage row");
    for (p, f) in read_all(t.d.path()) {
        assert!(!has(&f, tk.as_bytes()) && !has(&f, t.login.account.as_bytes()), "{} holds the login", p.display());
    }
}
