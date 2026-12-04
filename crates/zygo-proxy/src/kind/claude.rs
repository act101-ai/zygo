//! The `claude` kind (auth providers design A§5.1 row `claude`, A§5.5): the client's own Claude login, checked against
//! the allowlist of the `CLAUDE_AI` row (§12.2), sent only to the row's host. zygo never reads, stores or renews a
//! Claude login (A-D20): the credential lives for one request and comes from the request's headers.

use http::{HeaderMap, HeaderValue, StatusCode};
use zygo_config::keys::Secret;
use zygo_config::{Dialect, Provider};
use zygo_core::Agent;

use super::{Credential, Missing, ProviderKind, RequestCtx};
use crate::errors::ZygoError;
use crate::Url;

/// One §12.2 row, held as data: the stages and the proxy read the row, not literals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CredentialType {
    pub name: &'static str,
    /// The only host the client's credential is sent to.
    pub upstream_host: &'static str,
    pub dialect: Dialect,
    /// The credential header, its scheme and the token prefix (the allowlist).
    pub header: &'static str,
    pub scheme: &'static str,
    pub prefix: &'static str,
    /// Headers whose presence refuses the login.
    pub refused: &'static [&'static str],
    /// Client headers sent upstream as received.
    pub forwarded: &'static [&'static str],
}

/// The allowlist row of a Claude login (§12.2; A§5.1 row `claude`).
pub const CLAUDE_AI: CredentialType = CredentialType {
    name: "claude-ai",
    upstream_host: "api.anthropic.com",
    dialect: Dialect::Anthropic,
    header: "authorization",
    scheme: "Bearer",
    prefix: "sk-ant-oat",
    refused: &["x-api-key"],
    forwarded: &["authorization", "anthropic-beta"],
};

/// The rows (§12.2).
pub const TYPES: &[CredentialType] = &[CLAUDE_AI];

impl CredentialType {
    /// The row whose `name` is the client's `ClientSpec::passthrough_credential`; `None` when the client names none.
    pub fn for_agent(a: Agent) -> Option<&'static CredentialType> {
        let name = a.spec().passthrough_credential?;
        TYPES.iter().find(|t| t.name == name)
    }

    /// No refused header; exactly one credential header; its value is the scheme (case-insensitive, RFC 9110 §11.1),
    /// one space and one token that starts with the prefix, is longer than it and holds no whitespace and no comma.
    pub fn accepts(&self, h: &HeaderMap) -> bool {
        self.token(h).is_some()
    }

    /// The token of the credential header when `accepts`.
    fn token<'a>(&self, h: &'a HeaderMap) -> Option<&'a str> {
        if self.refused.iter().any(|n| h.contains_key(*n)) {
            return None;
        }
        let mut values = h.get_all(self.header).iter();
        let (Some(v), None) = (values.next(), values.next()) else { return None };
        let v = v.to_str().ok()?;
        let token =
            v.get(..self.scheme.len()).filter(|s| s.eq_ignore_ascii_case(self.scheme)).and_then(|_| v[self.scheme.len()..].strip_prefix(' '))?;
        (token.len() > self.prefix.len() && token.starts_with(self.prefix) && !token.contains(|c: char| c.is_whitespace() || c == ','))
            .then_some(token)
    }

    /// `https://<upstream_host>`.
    fn base_url(&self) -> String {
        format!("https://{}", self.upstream_host)
    }

    /// The URL host is the upstream host (ASCII case-insensitive) and its effective port (explicit, else the scheme
    /// default) is the port of `base_url` (443).
    pub fn host_matches(&self, url: &Url) -> bool {
        same_host_port(url, &self.base_url())
    }

    /// Each header of `forwarded` other than the credential header that `out` does not hold yet, with the client's
    /// values (§12.4): a forward list of the provider never removes them.
    pub(crate) fn add_forwarded(&self, client: &HeaderMap, out: &mut HeaderMap) {
        for name in self.forwarded.iter().filter(|n| **n != self.header) {
            if out.contains_key(*name) {
                continue;
            }
            for v in client.get_all(*name) {
                out.append(*name, v.clone());
            }
        }
    }
}

/// `url` has the host (ASCII case-insensitive) and the effective port of `base`.
fn same_host_port(url: &Url, base: &str) -> bool {
    Url::parse(base).is_ok_and(|b| {
        url.host_str().zip(b.host_str()).is_some_and(|(h, bh)| h.eq_ignore_ascii_case(bh)) && url.port_or_known_default() == b.port_or_known_default()
    })
}

/// `CLAUDE_AI.host_matches`, or, with the test seam, `http://<upstream_host>` when `test_hosts` names the host (port
/// 80, which `upstream_test` resolves to the fake upstream's address).
pub(crate) fn on_host(url: &Url, #[allow(unused_variables)] test_hosts: &[String]) -> bool {
    #[cfg(feature = "test-hooks")]
    if is_test_host(test_hosts) && same_host_port(url, &test_base_url()) {
        return true;
    }
    CLAUDE_AI.host_matches(url)
}

/// `test_hosts` names the row's host.
#[cfg(feature = "test-hooks")]
pub(crate) fn is_test_host(test_hosts: &[String]) -> bool {
    test_hosts.iter().any(|h| h.eq_ignore_ascii_case(CLAUDE_AI.upstream_host))
}

/// `http://<upstream_host>`: the test seam's base URL of a `claude` provider.
#[cfg(feature = "test-hooks")]
pub(crate) fn test_base_url() -> String {
    format!("http://{}", CLAUDE_AI.upstream_host)
}

/// A pinned `claude` route without a login on the allowlist (A§5.8).
pub fn no_login() -> ZygoError {
    ZygoError::new(StatusCode::UNAUTHORIZED, "zygo_claude_no_login", "the claude provider needs a claude.ai login (/login)")
}

pub(super) struct Claude;

impl ProviderKind for Claude {
    /// The client's login: its client names the `CLAUDE_AI` row and its headers pass the allowlist; else
    /// `Missing::NoLogin`. The credential is the client's own, so the response scrub does not look for it (K§6.4.4).
    fn credential(&self, _p: &Provider, ctx: &RequestCtx) -> Result<Credential, Missing> {
        let t = CredentialType::for_agent(ctx.agent).filter(|t| **t == CLAUDE_AI).ok_or(Missing::NoLogin)?;
        t.token(ctx.headers).map(|tk| Credential::client(Secret::new(tk))).ok_or(Missing::NoLogin)
    }

    /// `authorization: Bearer <token>` toward an `anthropic` upstream, marked sensitive; nothing else.
    fn headers(&self, c: &Credential, d: Dialect) -> HeaderMap {
        let mut out = HeaderMap::new();
        let Some(k) = c.secret().filter(|_| d == CLAUDE_AI.dialect) else { return out };
        if let Ok(mut v) = HeaderValue::from_str(&format!("{} {}", CLAUDE_AI.scheme, k.expose())) {
            v.set_sensitive(true);
            out.insert(CLAUDE_AI.header, v);
        }
        out
    }
}
