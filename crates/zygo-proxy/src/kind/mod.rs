//! Provider kinds at stage 5 (auth providers design A§5.1, A§6): a kind gives the credential of a candidate and the
//! headers that carry it. A later kind is a new impl and a new arm of `of`.

use std::fmt;
use std::path::PathBuf;

use http::HeaderMap;
use zygo_config::keys::Secret;
use zygo_config::{Dialect, Provider, ProviderKind as Kind};
use zygo_core::paths::Paths;
use zygo_core::Agent;

use crate::provider::{allowed, KeyResolver};

mod api_key;
pub mod claude;
pub mod codex;

/// Where the login accounts live (A§4 Account, A§5.6 item 1): zygo's data directory (`<data_dir>/auth/<kind>/<name>`)
/// and the home directory (the vendor's default directory, such as `<home>/.codex`). `home` is `None` when the
/// environment gives no absolute home; the default account then has no login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginDirs {
    pub paths: Paths,
    pub home: Option<PathBuf>,
}

impl LoginDirs {
    /// `Paths::from_env()` and `HOME` (else the OS home directory), if absolute.
    pub fn from_env() -> LoginDirs {
        let home = std::env::var_os("HOME").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(std::env::home_dir).filter(|h| h.is_absolute());
        LoginDirs { paths: Paths::from_env(), home }
    }
}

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
    /// The account id of a login (`codex`: `tokens.account_id` of `auth.json`), sent beside the secret.
    account: Option<Secret>,
}

impl Credential {
    /// No credential: the upstream gets no credential header.
    pub fn none() -> Credential {
        Credential { held: None, client: false, account: None }
    }

    /// A provider key that zygo holds; the scrub looks for it in the response.
    pub fn new(secret: Secret) -> Credential {
        Credential { held: Some(secret), client: false, account: None }
    }

    /// A login that zygo reads (A§5.6): its access token, which the scrub looks for, and its account id.
    pub fn login(token: Secret, account: Option<Secret>) -> Credential {
        Credential { held: Some(token), client: false, account }
    }

    /// The client's own credential, taken from its request: the client may see it, so the scrub does not look for it.
    pub fn client(secret: Secret) -> Credential {
        Credential { held: Some(secret), client: true, account: None }
    }

    /// The secret the upstream gets.
    pub fn secret(&self) -> Option<&Secret> {
        self.held.as_ref()
    }

    /// The secret the response scrub looks for: a key zygo holds; none for the client's own credential.
    pub fn scrub_key(&self) -> Option<&Secret> {
        self.held.as_ref().filter(|_| !self.client)
    }

    /// The account id of a login; none for a key.
    pub fn account(&self) -> Option<&Secret> {
        self.account.as_ref()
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

/// The impl of kind `k`.
pub fn of(k: Kind) -> &'static dyn ProviderKind {
    match k {
        Kind::ApiKey => &api_key::ApiKey,
        Kind::Claude => &claude::Claude,
        Kind::Codex => &codex::Codex,
    }
}

/// The stage 5 check without a request: `p` is enabled, its base URL is https or loopback http, and its kind gives a
/// credential. With `require_zdr` (the config value of the caller), a provider without the `zdr` flag is not usable.
pub fn usable(p: &Provider, keys: &dyn KeyResolver, agent: Agent, require_zdr: bool) -> bool {
    let headers = HeaderMap::new();
    p.enabled
        && !(require_zdr && !p.flags.zdr)
        && allowed(&p.base_url, &[])
        && of(p.kind).credential(p, &RequestCtx { keys, agent, headers: &headers }).is_ok()
}
