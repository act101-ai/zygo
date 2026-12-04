//! The `codex` kind (auth providers design A§5.1 row `codex`, A§5.6; A-D25): the ChatGPT login of a Codex account.
//! The account is a `CODEX_HOME` directory; zygo reads the access token and the account id from the vendor's
//! `auth.json` there on each request and keeps no copy. The request facts are those of premise PA1
//! (`fixtures/codex-login/result.json`): the backend URL and path, the headers, and the body fields the backend
//! refuses other values of. A token expired at read time is sent as it is (the backend's 401 reaches the client).

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use bytes::Bytes;
use http::{HeaderMap, HeaderValue};
use serde_json::Value;
use sha2::{Digest, Sha256};
use zygo_config::keys::Secret;
use zygo_config::{Dialect, Provider};
use zygo_core::paths::Paths;

use super::{Credential, Missing, ProviderKind, RequestCtx};
use crate::errors::ZygoError;
use crate::Url;

/// The Codex backend (PA1 `base_url`); `ProviderKind::Codex.fixed()` holds the same value.
pub const BASE_URL: &str = "https://chatgpt.com/backend-api/codex";
/// The path of a model request under `BASE_URL` (PA1 `path`).
pub const PATH: &str = "/responses";
/// The PA1 headers with a plain value in the record, as recorded (Codex 0.173.0).
const PLAIN: &[(&str, &str)] = &[
    ("version", "0.173.0"),
    ("x-openai-internal-codex-responses-lite", "true"),
    ("accept", "text/event-stream"),
    ("content-type", "application/json"),
    ("originator", "codex_exec"),
    ("user-agent", "codex_exec/0.173.0 (os omitted) xterm-256color (codex_exec; 0.173.0)"),
];
/// The PA1 headers zygo does not send: `content-encoding` (the body is sent as plain JSON), `accept-encoding` and
/// `cookie` (never forwarded, §7.3; the cookie is the browser's, not part of `auth.json`), and the headers whose
/// record value is only a shape word (`present`, `json`): the record does not hold a value to send. PA1 `minimal_headers`
/// got the full answer without them.
pub const NOT_SENT: &[&str] =
    &["content-encoding", "accept-encoding", "cookie", "x-codex-beta-features", "x-codex-window-id", "x-codex-turn-metadata", "x-codex-routing-hint"];
/// The largest `auth.json` read.
const AUTH_MAX: u64 = 1 << 20;

/// The account directory (A§5.6 item 1, A-D25): `default` or none = `<home>/.codex`; another name =
/// `<data_dir>/auth/codex/<name>`.
pub fn account_dir(paths: &Paths, home: &Path, account: Option<&str>) -> PathBuf {
    match account {
        None | Some("default") => home.join(".codex"),
        Some(name) => paths.data_dir.join("auth").join("codex").join(name),
    }
}

/// An account name that is one plain path part: no separator, not `.` or `..`, not empty.
fn plain_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

/// The parsed `auth.json` of an account (PA2 form): the access token, the account id and the token's expiry (the
/// `exp` claim of the access token, a JWT). Its `Debug` prints the expiry only.
#[derive(Clone)]
pub struct Login {
    token: Secret,
    account: Option<Secret>,
    expires: SystemTime,
}

impl Login {
    pub fn access_token(&self) -> &Secret {
        &self.token
    }
    /// `tokens.account_id`; none when absent (PA1 `minimal_without_account_id` was answered).
    pub fn account_id(&self) -> Option<&Secret> {
        self.account.as_ref()
    }
    pub fn expires(&self) -> SystemTime {
        self.expires
    }
}

impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Login").field("access_token", &"<redacted>").field("account_id", &"<redacted>").field("expires", &self.expires).finish()
    }
}

/// A value that can go in a header: not empty, visible ASCII only.
fn header_safe(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic())
}

/// The `exp` claim of a JWT, as a time.
fn jwt_exp(token: &str) -> Option<SystemTime> {
    let mut parts = token.split('.');
    let (Some(_), Some(claims), Some(_), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return None };
    let raw = URL_SAFE_NO_PAD.decode(claims.trim_end_matches('=')).ok()?;
    let exp = serde_json::from_slice::<Value>(&raw).ok()?.get("exp")?.as_u64()?;
    UNIX_EPOCH.checked_add(Duration::from_secs(exp))
}

/// The login in `<dir>/auth.json`: `tokens.access_token` (a JWT with an `exp` claim) and `tokens.account_id`. An
/// absent, unreadable, malformed or partial file, or a token without an expiry, is `Missing::NoLogin`.
pub fn read_login(dir: &Path) -> Result<Login, Missing> {
    use std::io::Read;
    let f = std::fs::File::open(dir.join("auth.json")).map_err(|_| Missing::NoLogin)?;
    let mut raw = Vec::new();
    f.take(AUTH_MAX).read_to_end(&mut raw).map_err(|_| Missing::NoLogin)?;
    let v: Value = serde_json::from_slice(&raw).map_err(|_| Missing::NoLogin)?;
    let tokens = v.get("tokens").ok_or(Missing::NoLogin)?;
    let token = tokens.get("access_token").and_then(Value::as_str).filter(|t| header_safe(t)).ok_or(Missing::NoLogin)?;
    let expires = jwt_exp(token).ok_or(Missing::NoLogin)?;
    let account = tokens.get("account_id").and_then(Value::as_str).filter(|a| header_safe(a)).map(Secret::new);
    Ok(Login { token: Secret::new(token), account, expires })
}

/// The state of the login of an account at `now`, with the token's expiry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginState {
    Ok(SystemTime),
    /// The token expired at or before `now`.
    Expired(SystemTime),
    NoLogin,
}

/// The state of the login in `dir` at `now`.
pub fn state(dir: &Path, now: SystemTime) -> LoginState {
    match read_login(dir) {
        Err(_) => LoginState::NoLogin,
        Ok(l) if now >= l.expires => LoginState::Expired(l.expires),
        Ok(l) => LoginState::Ok(l.expires),
    }
}

pub(super) struct Codex;

impl ProviderKind for Codex {
    /// The login of the provider's account, read now; no login (or an account name that is not one plain path
    /// part, or no home for the default account) is `Missing::NoLogin`.
    fn credential(&self, p: &Provider, ctx: &RequestCtx) -> Result<Credential, Missing> {
        let account = p.account.as_deref();
        if account.is_some_and(|a| !plain_name(a)) {
            return Err(Missing::NoLogin);
        }
        let dirs = ctx.keys.logins();
        let home = dirs.home.as_deref().unwrap_or(Path::new(""));
        if !home.is_absolute() && matches!(account, None | Some("default")) {
            return Err(Missing::NoLogin);
        }
        let l = read_login(&account_dir(&dirs.paths, home, account))?;
        Ok(Credential::login(l.token, l.account))
    }

    /// Toward the `openai` backend: `authorization: Bearer <token>` and `chatgpt-account-id`, both marked sensitive,
    /// and the plain PA1 headers. Nothing toward another dialect.
    fn headers(&self, c: &Credential, d: Dialect) -> HeaderMap {
        let mut out = HeaderMap::new();
        let Some(k) = c.secret().filter(|_| d == Dialect::Openai) else { return out };
        let mut sensitive = |name: &'static str, v: &str| {
            if let Ok(mut v) = HeaderValue::from_str(v) {
                v.set_sensitive(true);
                out.insert(name, v);
            }
        };
        sensitive("authorization", &format!("Bearer {}", k.expose()));
        if let Some(a) = c.account() {
            sensitive("chatgpt-account-id", a.expose());
        }
        for (name, v) in PLAIN {
            out.insert(*name, HeaderValue::from_static(v));
        }
        out
    }
}

/// 16 bytes in the uuid text form, with the version 4 and RFC 9562 variant bits.
fn uuid(mut b: [u8; 16]) -> String {
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex::encode(b);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// The per-request PA1 headers of the `uuid` shape: `x-client-request-id` new for each request; `session-id` and
/// `thread-id` the same for each request of the zygo session `session` (a hash of its id, which they do not reveal).
pub(crate) fn add_request_headers(out: &mut HeaderMap, session: &str) {
    let fixed: [u8; 16] = Sha256::digest(format!("zygo-codex-session:{session}").as_bytes())[..16].try_into().unwrap_or_default();
    for (name, id) in [("x-client-request-id", uuid(rand::random())), ("session-id", uuid(fixed)), ("thread-id", uuid(fixed))] {
        if let Ok(v) = HeaderValue::from_str(&id) {
            out.insert(name, v);
        }
    }
}

/// The request body with each forced field of PA1: `store: false` and `stream: true` (the backend refuses other
/// values, 400), and `instructions` (the translated system text; an empty text when the body holds no text).
pub(crate) fn force_fields(body: &Bytes) -> Result<Bytes, ZygoError> {
    let mut v: Value = serde_json::from_slice(body).map_err(|_| ZygoError::bad_request("the body must be a JSON object"))?;
    let o = v.as_object_mut().ok_or_else(|| ZygoError::bad_request("the body must be a JSON object"))?;
    o.insert("store".into(), Value::Bool(false));
    o.insert("stream".into(), Value::Bool(true));
    if !o.get("instructions").is_some_and(Value::is_string) {
        o.insert("instructions".into(), Value::String(String::new()));
    }
    serde_json::to_vec(&v).map(Bytes::from).map_err(|_| ZygoError::bad_request("the body could not be written"))
}

/// The one Response object of a streamed answer (PA1 `event_names`): the `response` of its `response.completed`
/// (or `response.incomplete`) event. None when the stream holds no such event.
pub(crate) fn collect(sse: &[u8]) -> Option<Value> {
    let text = String::from_utf8_lossy(sse).replace("\r\n", "\n");
    text.split("\n\n").find_map(|block| {
        let data: Vec<&str> = block.lines().filter_map(|l| l.strip_prefix("data:")).map(|d| d.strip_prefix(' ').unwrap_or(d)).collect();
        let v: Value = serde_json::from_str(&data.join("\n")).ok()?;
        matches!(v.get("type").and_then(Value::as_str), Some("response.completed" | "response.incomplete"))
            .then(|| v.get("response").filter(|r| r.is_object()).cloned())
            .flatten()
    })
}

/// `url` has the host (ASCII case-insensitive) and the effective port of `base`.
fn same_host_port(url: &Url, base: &str) -> bool {
    Url::parse(base).is_ok_and(|b| {
        url.host_str().zip(b.host_str()).is_some_and(|(h, bh)| h.eq_ignore_ascii_case(bh)) && url.port_or_known_default() == b.port_or_known_default()
    })
}

/// The URL is on the backend's host and port; with the test seam, also `test_base_url()` when `test_hosts` names
/// the host. The login goes nowhere else.
pub(crate) fn on_host(url: &Url, #[allow(unused_variables)] test_hosts: &[String]) -> bool {
    #[cfg(feature = "test-hooks")]
    if is_test_host(test_hosts) && same_host_port(url, &test_base_url()) {
        return true;
    }
    same_host_port(url, BASE_URL)
}

/// The backend's host.
#[cfg(feature = "test-hooks")]
fn host() -> String {
    Url::parse(BASE_URL).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default()
}

/// `test_hosts` names the backend's host.
#[cfg(feature = "test-hooks")]
pub(crate) fn is_test_host(test_hosts: &[String]) -> bool {
    let h = host();
    test_hosts.iter().any(|t| t.eq_ignore_ascii_case(&h))
}

/// `BASE_URL` with `http`: the test seam's base URL of a `codex` provider (port 80, which `upstream_test` resolves to
/// the fake backend's address).
#[cfg(feature = "test-hooks")]
pub(crate) fn test_base_url() -> String {
    BASE_URL.replacen("https://", "http://", 1)
}
