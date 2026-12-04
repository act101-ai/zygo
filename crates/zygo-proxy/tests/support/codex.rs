#![allow(dead_code)]
//! The fake Codex backend and the fake ChatGPT logins of the `codex` kind tests (auth providers design A§6, A§5.6).
//! The backend runs on 127.0.0.1; the proxy reaches it as `chatgpt.com` through `upstream_test`, so no real host is
//! used. Its default answer is a stream of the event names that premise PA1 recorded (`pa1.event_names` of
//! `fixtures/codex-login/result.json`). The fake token endpoint answers a refresh in the form of premise PA2 and
//! takes each refresh token once (PA2 `refresh_token_rotates`). Each token and account id is built at run time; no
//! login is read.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::extract::Request;
use axum::response::Response;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use http::HeaderMap;
use serde_json::{json, Value};
use zygo_core::ids::ulid;

/// The host of the Codex backend (PA1 `base_url`).
pub const HOST: &str = "chatgpt.com";
/// The path of PA1 under the host: the base URL's path and `pa1.path`.
pub const PATH: &str = "/backend-api/codex/responses";
/// The text of the default answer.
pub const TEXT: &str = "hello from codex";

/// The record of AP-2.
pub fn record() -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/codex-login/result.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// `pa1.event_names` of the record.
pub fn event_names() -> Vec<String> {
    record()["pa1"]["event_names"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect()
}

/// One recorded request.
#[derive(Debug, Clone)]
pub struct Got {
    pub path: String,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Got {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }
    pub fn header(&self, n: &str) -> &str {
        self.headers.get(n).map(|v| v.to_str().unwrap()).unwrap_or("")
    }
}

#[derive(Clone)]
struct Answer {
    status: u16,
    ctype: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

/// The fake backend: every request is recorded and answered with the current answer.
pub struct Backend {
    pub addr: SocketAddr,
    got: Arc<Mutex<Vec<Got>>>,
    answer: Arc<Mutex<Answer>>,
    _stop: tokio::sync::oneshot::Sender<()>,
}

impl Backend {
    /// 127.0.0.1:0 on its own runtime thread; the answer is `stream(TEXT)` (200, `text/event-stream`) until changed.
    pub fn start() -> Backend {
        let got: Arc<Mutex<Vec<Got>>> = Arc::default();
        let answer =
            Arc::new(Mutex::new(Answer { status: 200, ctype: "text/event-stream".into(), headers: vec![], body: stream(TEXT).into_bytes() }));
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.set_nonblocking(true).unwrap();
        let addr = l.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let (g2, a2) = (got.clone(), answer.clone());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
            rt.block_on(async move {
                let l = tokio::net::TcpListener::from_std(l).unwrap();
                let app = axum::Router::new().fallback(move |req: Request| {
                    let (g3, a3) = (g2.clone(), a2.clone());
                    async move {
                        let path = req.uri().path_and_query().map(|p| p.as_str().to_string()).unwrap_or_default();
                        let headers = req.headers().clone();
                        let body = axum::body::to_bytes(req.into_body(), usize::MAX).await.unwrap().to_vec();
                        g3.lock().unwrap().push(Got { path, headers, body });
                        let a = a3.lock().unwrap().clone();
                        // An empty `ctype` sends no content-type, as the real backend (PA1 `response_content_type` null).
                        let mut b = Response::builder().status(a.status);
                        if !a.ctype.is_empty() {
                            b = b.header("content-type", a.ctype);
                        }
                        for (k, v) in &a.headers {
                            b = b.header(k.as_str(), v.as_str());
                        }
                        b.body(axum::body::Body::from(a.body)).unwrap()
                    }
                });
                tokio::select! {
                    _ = async { axum::serve(l, app).await } => {}
                    _ = rx => {}
                }
            });
        });
        Backend { addr, got, answer, _stop: tx }
    }

    /// Every later request is answered with `status`, content type `ctype` (none when empty), `headers` and `body`.
    pub fn answer(&self, status: u16, ctype: &str, headers: &[(&str, &str)], body: impl Into<Vec<u8>>) {
        *self.answer.lock().unwrap() =
            Answer { status, ctype: ctype.into(), headers: headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), body: body.into() };
    }

    pub fn got(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }
}

/// The Responses event `name` of an answer whose output text is `text`; each name of PA1 has its form.
fn event(name: &str, seq: usize, text: &str) -> Value {
    let item_open = json!({"type":"message","id":"msg_cx","role":"assistant","status":"in_progress","content":[]});
    let part = |t: &str| json!({"type":"output_text","text":t,"annotations":[]});
    let item_done = json!({"type":"message","id":"msg_cx","role":"assistant","status":"completed","content":[part(text)]});
    let response = |status: &str, output: Value, usage: Value| json!({"id":"resp_cx","object":"response","model":"gpt-6.2-sol","status":status,"output":output,"usage":usage});
    let usage = json!({"input_tokens":11,"input_tokens_details":{"cached_tokens":0},"output_tokens":22,
                       "output_tokens_details":{"reasoning_tokens":0},"total_tokens":33});
    let mut v = match name {
        "response.created" | "response.in_progress" => json!({"response": response("in_progress", json!([]), Value::Null)}),
        "response.output_item.added" => json!({"output_index":0,"item":item_open}),
        "response.content_part.added" => json!({"item_id":"msg_cx","output_index":0,"content_index":0,"part":part("")}),
        "response.output_text.delta" => json!({"item_id":"msg_cx","output_index":0,"content_index":0,"delta":text}),
        "response.metadata" => json!({"metadata":{}}),
        "response.output_text.done" => json!({"item_id":"msg_cx","output_index":0,"content_index":0,"text":text}),
        "response.content_part.done" => json!({"item_id":"msg_cx","output_index":0,"content_index":0,"part":part(text)}),
        "response.output_item.done" => json!({"output_index":0,"item":item_done}),
        "response.completed" => json!({"response": response("completed", json!([item_done]), usage)}),
        other => panic!("PA1 event {other} has no form in the fake backend"),
    };
    v["type"] = json!(name);
    v["sequence_number"] = json!(seq);
    v
}

/// The SSE stream of the PA1 event names, in their order, with the output text `text`.
pub fn stream(text: &str) -> String {
    event_names().iter().enumerate().map(|(i, n)| format!("event: {n}\ndata: {}\n\n", event(n, i, text))).collect()
}

/// A JWT-form access token with the claim `exp` (seconds since the epoch), built at run time.
pub fn token(exp: u64) -> String {
    let head = URL_SAFE_NO_PAD.encode(json!({"alg":"RS256","typ":"JWT"}).to_string());
    let claims = URL_SAFE_NO_PAD.encode(json!({"exp":exp,"iat":exp.saturating_sub(864_000),"jti":ulid()}).to_string());
    let sig = URL_SAFE_NO_PAD.encode(ulid().repeat(3));
    format!("{head}.{claims}.{sig}")
}

/// Now, in seconds since the epoch.
pub fn now_s() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

/// An account id in the uuid form, built at run time.
pub fn account_id() -> String {
    let h = ulid().to_ascii_lowercase().bytes().map(|b| format!("{:x}", b % 16)).collect::<String>();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..26].repeat(2))
}

/// One fake login: its access token and its account id.
#[derive(Clone)]
pub struct Login {
    pub token: String,
    pub account: String,
}

impl Login {
    /// A login whose token expires in 10 days.
    pub fn new() -> Login {
        Login { token: token(now_s() + 864_000), account: account_id() }
    }

    /// A login whose token expires `s` seconds after `now_s()` (before it when negative).
    pub fn expiring_in(s: i64) -> Login {
        Login { token: token(now_s().saturating_add_signed(s)), account: account_id() }
    }
}

/// Writes `<dir>/auth.json` in the form of PA2 for `l`; the id and refresh tokens are run-time values too.
pub fn write_auth(dir: &Path, l: &Login) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let v = json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {"id_token": token(now_s() + 3600), "access_token": l.token, "refresh_token": format!("rt-{}", ulid()), "account_id": l.account},
        "last_refresh": "2026-12-04T00:00:00Z"
    });
    let p = dir.join("auth.json");
    std::fs::write(&p, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    p
}

/// `<dir>/auth.json` as JSON.
pub fn auth_json(dir: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join("auth.json")).unwrap()).unwrap()
}

/// `tokens.refresh_token` of `<dir>/auth.json`.
pub fn refresh_token_of(dir: &Path) -> String {
    auth_json(dir)["tokens"]["refresh_token"].as_str().unwrap().to_string()
}

/// The host of the token endpoint (PA2 `refresh_url`).
pub const TOKEN_HOST: &str = "auth.openai.com";
/// The path of the token endpoint (PA2 `refresh_url`).
pub const TOKEN_PATH: &str = "/oauth/token";

/// The fake token endpoint: each request is recorded. A refresh token it holds is taken once and replaced by a new
/// one in the answer, with a new access token (10 days) and a new id token; any other refresh token gets 401
/// `refresh_token_reused`. A fixed answer set by `fail` replaces this.
pub struct TokenEndpoint {
    pub addr: SocketAddr,
    got: Arc<Mutex<Vec<Got>>>,
    valid: Arc<Mutex<HashSet<String>>>,
    issued: Arc<Mutex<Vec<Value>>>,
    fixed: Arc<Mutex<Option<Answer>>>,
    _stop: tokio::sync::oneshot::Sender<()>,
}

impl TokenEndpoint {
    pub fn start() -> TokenEndpoint {
        let got: Arc<Mutex<Vec<Got>>> = Arc::default();
        let valid: Arc<Mutex<HashSet<String>>> = Arc::default();
        let issued: Arc<Mutex<Vec<Value>>> = Arc::default();
        let fixed: Arc<Mutex<Option<Answer>>> = Arc::default();
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.set_nonblocking(true).unwrap();
        let addr = l.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let (g2, v2, i2, f2) = (got.clone(), valid.clone(), issued.clone(), fixed.clone());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
            rt.block_on(async move {
                let l = tokio::net::TcpListener::from_std(l).unwrap();
                let app = axum::Router::new().fallback(move |req: Request| {
                    let (g3, v3, i3, f3) = (g2.clone(), v2.clone(), i2.clone(), f2.clone());
                    async move {
                        let path = req.uri().path_and_query().map(|p| p.as_str().to_string()).unwrap_or_default();
                        let headers = req.headers().clone();
                        let body = axum::body::to_bytes(req.into_body(), usize::MAX).await.unwrap().to_vec();
                        g3.lock().unwrap().push(Got { path, headers, body: body.clone() });
                        let a = match f3.lock().unwrap().clone() {
                            Some(a) => a,
                            None => {
                                let rt = serde_json::from_slice::<Value>(&body).ok().and_then(|v| v["refresh_token"].as_str().map(str::to_string));
                                if rt.is_some_and(|r| v3.lock().unwrap().remove(&r)) {
                                    let new_rt = format!("rt-{}", ulid());
                                    v3.lock().unwrap().insert(new_rt.clone());
                                    let v = json!({"id_token": token(now_s() + 3600), "access_token": token(now_s() + 864_000),
                                                   "refresh_token": new_rt});
                                    i3.lock().unwrap().push(v.clone());
                                    Answer { status: 200, ctype: "application/json".into(), headers: vec![], body: v.to_string().into_bytes() }
                                } else {
                                    let v = json!({"error": {"code": "refresh_token_reused", "message": "This refresh token was already used."}});
                                    Answer { status: 401, ctype: "application/json".into(), headers: vec![], body: v.to_string().into_bytes() }
                                }
                            }
                        };
                        Response::builder().status(a.status).header("content-type", a.ctype).body(axum::body::Body::from(a.body)).unwrap()
                    }
                });
                tokio::select! {
                    _ = async { axum::serve(l, app).await } => {}
                    _ = rx => {}
                }
            });
        });
        TokenEndpoint { addr, got, valid, issued, fixed, _stop: tx }
    }

    /// The endpoint takes the refresh token of `<dir>/auth.json` once.
    pub fn accept(&self, dir: &Path) {
        self.valid.lock().unwrap().insert(refresh_token_of(dir));
    }

    /// Every later request is answered with `status`, `application/json` and `body`.
    pub fn fail(&self, status: u16, body: impl Into<Vec<u8>>) {
        *self.fixed.lock().unwrap() = Some(Answer { status, ctype: "application/json".into(), headers: vec![], body: body.into() });
    }

    /// The URL of the endpoint on 127.0.0.1.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}{TOKEN_PATH}", self.addr.port())
    }

    pub fn got(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }

    /// Each answer of a refresh, in order: `id_token`, `access_token`, `refresh_token`.
    pub fn issued(&self) -> Vec<Value> {
        self.issued.lock().unwrap().clone()
    }
}
