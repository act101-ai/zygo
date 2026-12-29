//! Session API client for the CLI, hooks and status line (§10.2.4, §17, §17.1).

use std::fmt;
use std::path::Path;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use zygo_config::ProviderKind;
use zygo_core::session_dir::SessionDir;

pub use crate::session::{LaunchMode, SessionSettings, WindowArg};
use crate::Url;

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("session directory: {0}")]
    Session(String),
    /// A transport error with no HTTP response (a request that cannot be built is `Session`).
    #[error("zygo proxy unreachable: {0}")]
    Unreachable(String),
    /// `error.type` / `error.message` of the reply; "" when absent. With both absent the text is `HTTP <status>`; with
    /// no type, the message alone.
    #[error("{}", reply_text(*.status, .code, .message))]
    Reply { status: u16, code: String, message: String },
    /// A request that cannot be built: a token or session id that is not a valid header or path value.
    #[error("{0}")]
    Request(String),
}

fn reply_text(status: u16, code: &str, message: &str) -> String {
    match (code.is_empty(), message.is_empty()) {
        (true, true) => format!("HTTP {status}"),
        (true, false) => message.to_string(),
        _ => format!("{code}: {message}"),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionStatus {
    pub session: String,
    pub profile: Option<String>,
    pub work: Option<String>,
    pub used_context: Option<u64>,
    pub effective_window: Option<u64>,
    pub compact: Option<WindowArg>,
    pub cache_read_share: Option<f64>,
    /// Always empty: no session expires by idle time (§7.2, FIX-18). Kept on the wire because a client that requires
    /// the field parses this reply; read as empty when absent.
    #[serde(default)]
    pub expires_at: String,
    /// `USAGE_OFF_NOTE` when the usage database did not open.
    #[serde(default)]
    pub usage_note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold: Option<u64>,
    /// Input + cache read + cache write tokens of every request of the session (AU16).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_in: Option<u64>,
    /// Output tokens of every request of the session (AU16).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_out: Option<u64>,
    /// Session spend (H§7.3); 0.0 with no request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spend_usd: Option<f64>,
    /// `spend_usd` is a comparison, not a charge: a login-mode or a team session (AU14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spend_notional: Option<bool>,
    /// Requests whose usage has at least one token (AU15).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requests_total: Option<u64>,
    /// Of `requests_total`, the requests that were priced (AU15).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requests_priced: Option<u64>,
    /// The launch mode of the session (A§5.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<LaunchMode>,
    /// A session created with a team token; the label is not sent (AU13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_session: Option<bool>,
    /// Model requests accepted on the forward path and not yet ended, a streamed body included (AU91).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requests_in_flight: Option<u64>,
    /// The RFC 3339 UTC time at which the last such request ended; `None`: no request ended (AU91).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_request_end: Option<String>,
    /// The name of the first usable candidate of the session's main role, as the proxy resolves it when it answers
    /// (A§5.8, A-D30); `None` when no candidate is usable, and from a proxy older than the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_provider: Option<String>,
    /// The kind of `main_provider`. A kind that this reader does not know reads as `None`, so a newer proxy's reply
    /// still parses.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "known_kind")]
    pub main_provider_kind: Option<ProviderKind>,
    /// The used percent of the Codex seven-day window, from the last served `codex` response that had it (quota HUD
    /// design Q§5.3, D16); `None` before one, and from a proxy older than the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_used_percent: Option<f64>,
    /// The reset time (seconds since the epoch) of that window, when the response gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_resets_at: Option<u64>,
    /// Authenticated `GET /genai/v1beta/models` requests whose `User-Agent` contained `auth_method=gateway` (AP§8.3 step 3).
    #[serde(default)]
    pub genai_model_reads: u64,
}

/// A kind this build knows, else `None`; a value that is not a string is an error, as for the other fields. For
/// `deserialize_with` of a stored `Option<ProviderKind>` that a newer zygo may have written.
pub fn known_kind<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<ProviderKind>, D::Error> {
    let text: Option<String> = Option::deserialize(d)?;
    Ok(text.and_then(|t| ProviderKind::deserialize(serde::de::value::StrDeserializer::<serde::de::value::Error>::new(&t)).ok()))
}

/// Synchronous (call it outside a tokio runtime); owns a current-thread runtime and a reqwest client built with
/// `.no_proxy()` and `.timeout(t)`: the session token never goes through a system proxy (C3).
/// Sends `authorization: Bearer <token>` and `x-zygo-session: <id>`.
pub struct SessionClient {
    base: Url,
    session: String,
    token: String,
    timeout: Duration,
    rt: tokio::runtime::Runtime,
    http: reqwest::Client,
}

impl fmt::Debug for SessionClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionClient")
            .field("base", &self.base.as_str())
            .field("session", &self.session)
            .field("token", &"[redacted]")
            .field("timeout", &self.timeout)
            .finish()
    }
}

/// Default request timeout (§10.2.4: `zygo compact` exits 12 when unreachable within 10 s).
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

fn session_err(what: &str) -> ClientError {
    ClientError::Session(what.to_string())
}

/// `.no_proxy()`: the session token never goes through a system proxy (C3). No redirect is followed: the token goes
/// only to the URL of the session directory.
fn build_http(timeout: Duration) -> Result<reqwest::Client, ClientError> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .build()
        .map_err(|e| ClientError::Session(format!("http client: {e}")))
}

/// C8: HTTPS, or plain HTTP to a loopback address only; no user name or password (reqwest would send them as a
/// second `authorization` header, and the URL is passed on to the agent).
pub fn transport_allowed(u: &Url) -> bool {
    if !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    match u.scheme() {
        "https" => true,
        "http" => u.host_str().is_some_and(|h| {
            h.eq_ignore_ascii_case("localhost")
                || h.trim_start_matches('[').trim_end_matches(']').parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
        }),
        _ => false,
    }
}

impl SessionClient {
    /// Reads `SessionDir::url()` and `SessionDir::read_token()`; the session id is the directory's file name (§8.2 step 2).
    pub fn from_session_dir(dir: &Path) -> Result<SessionClient, ClientError> {
        let sd = SessionDir::new(dir.to_path_buf());
        let session = dir.file_name().and_then(|n| n.to_str()).ok_or_else(|| session_err("no session id in the path"))?.to_string();
        let raw = std::fs::read_to_string(sd.url()).map_err(|_| session_err("cannot read the proxy url file"))?;
        let mut base = Url::parse(raw.trim()).map_err(|_| session_err("the proxy url file holds no valid URL"))?;
        if !base.username().is_empty() || base.password().is_some() {
            return Err(session_err("the proxy url holds a user name or password (C8)"));
        }
        if !transport_allowed(&base) {
            return Err(session_err("the proxy url is not HTTPS and not a loopback address (C8)"));
        }
        if !base.path().ends_with('/') {
            let p = format!("{}/", base.path());
            base.set_path(&p);
        }
        // The token file's content never goes into the error.
        let token = sd.read_token().map_err(|_| session_err("cannot read the session token file"))?;
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| ClientError::Session(format!("runtime: {e}")))?;
        let http = build_http(DEFAULT_TIMEOUT)?;
        Ok(SessionClient { base, session, token, timeout: DEFAULT_TIMEOUT, rt, http })
    }

    /// Default 10 s (§10.2.4).
    pub fn timeout(mut self, d: Duration) -> SessionClient {
        if let Ok(http) = build_http(d) {
            self.http = http;
            self.timeout = d;
        }
        self
    }

    /// `POST …/compact`
    pub fn set_compact(&self, w: WindowArg) -> Result<Option<WindowArg>, ClientError> {
        let r: WindowReply = self.call(reqwest::Method::POST, "compact", Some(json!({ "window": w })))?;
        Ok(r.window)
    }

    /// `DELETE …/compact`
    pub fn clear_compact(&self) -> Result<Option<WindowArg>, ClientError> {
        let r: WindowReply = self.call(reqwest::Method::DELETE, "compact", None)?;
        Ok(r.window)
    }

    /// `GET …/status`
    pub fn status(&self) -> Result<SessionStatus, ClientError> {
        self.call(reqwest::Method::GET, "status", None)
    }

    /// Read the optional handoff counter from session status.
    pub fn handoff_turns(&self) -> Result<Option<u64>, ClientError> {
        #[derive(Deserialize)]
        struct Reply {
            handoff_turns: Option<u64>,
        }
        let reply: Reply = self.call(reqwest::Method::GET, "status", None)?;
        Ok(reply.handoff_turns)
    }

    /// Mark the current conversation, preserving the counter when the id is unchanged.
    pub fn start_conversation(&self, id: &str) -> Result<(), ClientError> {
        let _: Value = self.call(reqwest::Method::POST, "conversation", Some(json!({ "id": id })))?;
        Ok(())
    }

    /// `PATCH …/settings`
    pub fn set_settings(&self, s: &SessionSettings) -> Result<SessionSettings, ClientError> {
        let body = serde_json::to_value(s).map_err(|e| ClientError::Session(e.to_string()))?;
        self.call(reqwest::Method::PATCH, "settings", Some(body))
    }

    /// `PATCH …/settings` clearing `learn_capture` (`{"learn_capture": null}`) back to launch/config layers.
    pub fn reset_learn_capture(&self) -> Result<SessionSettings, ClientError> {
        self.call(reqwest::Method::PATCH, "settings", Some(json!({ "learn_capture": Value::Null })))
    }

    fn call<T: DeserializeOwned>(&self, m: reqwest::Method, leaf: &str, body: Option<Value>) -> Result<T, ClientError> {
        let url = self.base.join(&format!("v1/zygo/sessions/{}/{leaf}", self.session)).map_err(|_| session_err("invalid session id"))?;
        let mut rb = self.http.request(m, url).header("authorization", format!("Bearer {}", self.token)).header("x-zygo-session", &self.session);
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        let (status, bytes) = self
            .rt
            .block_on(async {
                let r = rb.send().await?;
                let status = r.status();
                Ok::<_, reqwest::Error>((status, r.bytes().await?))
            })
            // `without_url`: the error text names no URL; the token is never in one. A builder error is a bad session
            // file (a token or id that is no valid header value), with a fixed text.
            .map_err(|e| {
                if e.is_builder() {
                    session_err("the session token or id is not a valid header value")
                } else {
                    ClientError::Unreachable(e.without_url().to_string())
                }
            })?;
        if !status.is_success() {
            let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            let field = |k: &str| v["error"][k].as_str().unwrap_or_default().to_string();
            return Err(ClientError::Reply { status: status.as_u16(), code: field("type"), message: field("message") });
        }
        serde_json::from_slice(&bytes).map_err(|_| ClientError::Reply {
            status: status.as_u16(),
            code: String::new(),
            message: "invalid reply".into(),
        })
    }
}

#[derive(Deserialize)]
struct WindowReply {
    window: Option<WindowArg>,
}
