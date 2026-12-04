//! Provider kinds at stage 5 (auth providers design A§5.1, A§6): a kind gives the credential of a candidate and the
//! headers that carry it. A later kind is a new impl and a new arm of `of`.

use std::fmt;

use http::HeaderMap;
use zygo_config::keys::Secret;
use zygo_config::{Dialect, Provider, ProviderKind as Kind};
use zygo_core::Agent;

use crate::provider::{allowed, KeyResolver};

mod api_key;
pub mod claude;

/// What a kind reads of a request: the provider keys, the client agent and the client's headers (empty when there is
/// no request, as in `usable`). Stage 5 builds it from the pipeline's request and its own key resolver.
pub struct RequestCtx<'a> {
    pub keys: &'a dyn KeyResolver,
    pub agent: Agent,
    pub headers: &'a HeaderMap,
}

/// The credential of a candidate: a secret, or none (a provider that sends no credential). Holds the secret for the
/// response scrub (K§6.4.4); its `Debug` never prints it, and it has no `Display`.
#[derive(Clone, Default)]
pub struct Credential {
    held: Option<Secret>,
    /// The client's own credential (a Claude login): sent upstream, not scrubbed from the answer (K§6.4.4).
    client: bool,
}

impl Credential {
    /// No credential: the upstream gets no credential header.
    pub fn none() -> Credential {
        Credential { held: None, client: false }
    }

    /// A provider key that zygo holds; the scrub looks for it in the response.
    pub fn new(secret: Secret) -> Credential {
        Credential { held: Some(secret), client: false }
    }

    /// The client's own credential, taken from its request: the client may see it, so the scrub does not look for it.
    pub fn client(secret: Secret) -> Credential {
        Credential { held: Some(secret), client: true }
    }

    /// The secret the upstream gets.
    pub fn secret(&self) -> Option<&Secret> {
        self.held.as_ref()
    }

    /// The secret the response scrub looks for: a key zygo holds; none for the client's own credential.
    pub fn scrub_key(&self) -> Option<&Secret> {
        self.held.as_ref().filter(|_| !self.client)
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.held.is_some() { "Credential(<redacted>)" } else { "Credential(none)" })
    }
}

/// The reason a candidate drops at stage 5. Only `NoKey` counts toward `zygo_provider_key_missing`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// The provider's `key` does not resolve.
    NoKey,
    /// The kind has no login to send.
    NoLogin,
    /// The kind's token could not be renewed.
    RefreshFailed,
}

/// The auth method of a provider (A§6).
pub trait ProviderKind: Send + Sync {
    /// The credential of provider `p` for the request `ctx`, or the reason the candidate drops.
    fn credential(&self, p: &Provider, ctx: &RequestCtx) -> Result<Credential, Missing>;
    /// The headers that carry `c` to an upstream of dialect `d`; each value is marked sensitive.
    fn headers(&self, c: &Credential, d: Dialect) -> HeaderMap;
}

/// A kind whose impl is not built yet (`codex`: AP-13). It has no login to send, so its candidate
/// drops.
struct NotBuilt;

impl ProviderKind for NotBuilt {
    fn credential(&self, _p: &Provider, _ctx: &RequestCtx) -> Result<Credential, Missing> {
        Err(Missing::NoLogin)
    }

    fn headers(&self, _c: &Credential, _d: Dialect) -> HeaderMap {
        HeaderMap::new()
    }
}

/// The impl of kind `k`.
pub fn of(k: Kind) -> &'static dyn ProviderKind {
    match k {
        Kind::ApiKey => &api_key::ApiKey,
        Kind::Claude => &claude::Claude,
        Kind::Codex => &NotBuilt,
    }
}

/// The stage 5 check without a request: `p` is enabled, its base URL is https or loopback http, and its kind gives a
/// credential. `require_zdr` is a config value and is not part of it.
pub fn usable(p: &Provider, keys: &dyn KeyResolver, agent: Agent) -> bool {
    let headers = HeaderMap::new();
    p.enabled && allowed(&p.base_url, &[]) && of(p.kind).credential(p, &RequestCtx { keys, agent, headers: &headers }).is_ok()
}
