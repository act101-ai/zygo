//! The proxy's own error replies (§7.3).

use axum::response::{IntoResponse, Response};
use axum::Json;
use http::StatusCode;
use serde_json::{json, Value};
use zygo_config::Dialect;

/// An error the proxy answers itself (§7.3): `type` = `code`. Messages are fixed texts (no header, token or body value),
/// except that a `400 zygo_bad_request` may echo a client field name or type name (K§6.4.3), cut to 64 characters with
/// each control, format, line separator or paragraph separator character (Unicode Cc, Cf, Zl, Zp) replaced by `?`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ZygoError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

impl ZygoError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> ZygoError {
        ZygoError { status, code, message: message.into() }
    }
    pub fn token_invalid() -> ZygoError {
        ZygoError::new(StatusCode::UNAUTHORIZED, "zygo_token_invalid", "invalid session token")
    }
    pub fn session_unknown() -> ZygoError {
        ZygoError::new(StatusCode::UNAUTHORIZED, "zygo_session_unknown", "unknown session")
    }
    pub fn session_suspended() -> ZygoError {
        ZygoError::new(StatusCode::UNAUTHORIZED, "zygo_session_suspended", "session suspended: no heartbeat for 5 min")
    }
    pub fn bad_request(message: impl Into<String>) -> ZygoError {
        ZygoError::new(StatusCode::BAD_REQUEST, "zygo_bad_request", message)
    }
    /// Each candidate dropped and one of them is a login kind with no login in its account (A§5.6 item 7). The
    /// message names the provider: its name with each character outside `[A-Za-z0-9._-]` replaced by `?`, cut to 64.
    pub fn auth_missing(provider: &str) -> ZygoError {
        let p: String = provider.chars().take(64).map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '?' }).collect();
        ZygoError::new(StatusCode::SERVICE_UNAVAILABLE, "zygo_auth_missing", format!("no login for provider {p}; run zygo auth {p} add"))
    }
    /// The login of a `codex` provider could not be renewed (A§5.6 item 3): the provider's name (as in `auth_missing`)
    /// and the vendor's error code of `e`, with the token endpoint's HTTP status when one came. No token.
    pub fn auth_refresh_failed(provider: &str, e: &crate::kind::codex::RefreshFailed) -> ZygoError {
        let p: String = provider.chars().take(64).map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '?' }).collect();
        let status = e.status().map(|s| format!(" (HTTP {s})")).unwrap_or_default();
        ZygoError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "zygo_auth_refresh_failed",
            format!("the login of provider {p} could not be renewed: {}{status}; run zygo auth {p} add", e.code()),
        )
    }
    /// Anthropic: `{"type":"error","error":{"type":code,"message":m}}`; Openai and OpenaiChat: `{"error":{"type":code,"message":m}}`.
    pub fn body(&self, d: Dialect) -> Value {
        let error = json!({ "type": self.code, "message": self.message });
        match d {
            Dialect::Anthropic => json!({ "type": "error", "error": error }),
            Dialect::Openai | Dialect::OpenaiChat => json!({ "error": error }),
        }
    }
}

impl ZygoError {
    /// The error reply in the client's dialect `d`.
    pub fn response(&self, d: Dialect) -> Response {
        (self.status, Json(self.body(d))).into_response()
    }
}

impl IntoResponse for ZygoError {
    fn into_response(self) -> Response {
        (self.status, Json(self.body(Dialect::Anthropic))).into_response()
    }
}

/// Gemini API error status name for an HTTP status code (AP§7.1).
fn google_status(status: StatusCode) -> &'static str {
    match status {
        StatusCode::BAD_REQUEST => "INVALID_ARGUMENT",
        StatusCode::UNAUTHORIZED => "UNAUTHENTICATED",
        StatusCode::FORBIDDEN => "PERMISSION_DENIED",
        StatusCode::NOT_FOUND => "NOT_FOUND",
        StatusCode::TOO_MANY_REQUESTS => "RESOURCE_EXHAUSTED",
        StatusCode::NOT_IMPLEMENTED => "UNIMPLEMENTED",
        StatusCode::INTERNAL_SERVER_ERROR => "INTERNAL",
        StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE => "UNAVAILABLE",
        StatusCode::GATEWAY_TIMEOUT => "DEADLINE_EXCEEDED",
        s if s.is_client_error() => "INVALID_ARGUMENT",
        s if s.is_server_error() => "INTERNAL",
        _ => "UNKNOWN",
    }
}

/// A Gemini-shaped error reply (AP§7.1): `{"error":{"code":<u16>,"message":<message>,"status":<GOOGLE_STATUS>}}`.
pub fn genai_error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": { "code": status.as_u16(), "message": message, "status": google_status(status) } }))).into_response()
}
