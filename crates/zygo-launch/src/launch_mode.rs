//! The launch mode from the config (auth providers design A§5.4, A-D23, A-D24): login mode when the first usable
//! candidate of an effective role is a `claude` provider, else key mode; the refusal of a role pinned to a `claude`
//! provider for a client that sends no Claude login.

use std::fmt;

use zygo_config::keys::{self, Secret};
use zygo_config::profile::Profile;
use zygo_config::{KeyRef, Merged, ProviderKind};
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_proxy::kind::claude::CredentialType;
use zygo_proxy::kind::usable;
use zygo_proxy::provider::{upstream_allowed, KeyResolver};
use zygo_proxy::resolve::resolve_with;
use zygo_proxy::session::LaunchMode;

use crate::env::Env;

/// No key: the source of a kind whose credential needs none.
struct NoKeys;

impl KeyResolver for NoKeys {
    fn resolve(&self, _r: &KeyRef) -> Option<Secret> {
        None
    }
}

/// A role pinned to a `claude` provider in a session whose client sends no Claude login (A§5.4): launch exit 2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinRefused {
    /// The role, custom role or model name that carries the pin.
    pub role: String,
    /// The pinned provider.
    pub provider: String,
}

impl fmt::Display for PinRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is pinned to {}, which needs Claude Code", zygo_core::esc(&self.role), zygo_core::esc(&self.provider))
    }
}

impl std::error::Error for PinRefused {}

/// The provider keys that [`decide`] checks.
#[derive(Clone, Copy)]
pub enum KeySource<'a> {
    /// Local mode: the keys as the local proxy reads them (for example [`LaunchKeys`]).
    Local(&'a dyn KeyResolver),
    /// Serve mode: the team server holds the keys and checks them at stage 5, so each enabled route that is not of
    /// the kind `claude` counts as usable; only a `claude` route decides login mode there.
    Server,
}

/// The launch mode of a session of `agent` on `cfg` with `profile` applied (A§5.4).
///
/// Each effective name goes through stage 2 (`zygo_proxy::resolve::resolve_with`, no cache pin): the main role,
/// every role of the config, the profile's custom roles and the model flag `model_flag`. A name that stage 2 refuses
/// (a role that the profile turns off, an unknown name, no route) does not count. Login mode when the first usable
/// candidate of any of them has the kind `claude`; else key mode. A `claude` route is usable exactly when it is
/// enabled and the client's descriptor names a Claude credential: the login comes with the request, not from `keys`.
/// Another route is usable by the stage 5 check (`zygo_proxy::kind::usable`) in local mode. Under `require_zdr` of
/// `cfg`, a route without the `zdr` flag is never usable, for each kind and each key source.
///
/// For a client that sends no Claude login, a name pinned to a provider of the kind `claude` is refused; an unpinned
/// `claude` route drops, as a candidate with a missing key does.
pub fn decide(cfg: &Merged, profile: Option<&Profile>, agent: Agent, keys: KeySource, model_flag: Option<&str>) -> Result<LaunchMode, PinRefused> {
    let c = &cfg.config;
    let Some(dialect) = agent.spec().dialect else { return Ok(LaunchMode::Key) };
    let require_zdr = c.proxy.require_zdr;
    let login_client = CredentialType::for_agent(agent).is_some();
    let names = std::iter::once(c.main_role.as_str())
        .chain(c.role.keys().map(String::as_str))
        .chain(profile.into_iter().flat_map(|p| p.roles.keys().map(String::as_str)))
        .chain(model_flag);
    let mut login = false;
    for name in names {
        let Ok(r) = resolve_with(name, dialect, profile, &|_| None, cfg) else { continue };
        if let Some(pinned) = &r.pin
            && !login_client
            && r.candidates.iter().any(|p| p.kind == ProviderKind::Claude)
        {
            return Err(PinRefused { role: r.requested, provider: pinned.clone() });
        }
        let first = r.candidates.iter().find(|p| match (p.kind, keys) {
            (ProviderKind::Claude, _) => p.enabled && login_client && !(require_zdr && !p.flags.zdr),
            // The server holds the `api-key` keys and checks them at stage 5; the base URL rule and `require_zdr`
            // still apply. A `codex` route reads the local `auth.json`, which takes no key.
            (ProviderKind::ApiKey, KeySource::Server) => p.enabled && upstream_allowed(&p.base_url) && !(require_zdr && !p.flags.zdr),
            (_, KeySource::Server) => usable(p, &NoKeys, agent, require_zdr),
            (_, KeySource::Local(k)) => usable(p, k, agent, require_zdr),
        });
        login |= first.is_some_and(|p| p.kind == ProviderKind::Claude);
    }
    Ok(if login { LaunchMode::Login } else { LaunchMode::Key })
}

/// The provider keys as the local proxy reads them: an `env:` key from the launch environment `env` (an empty or
/// blank value counts as absent, as `zygo_config::keys::resolve_with` says), a `keychain:` key from the secret store of
/// `paths`. A store error counts as absent. The store is opened only for a `keychain:` key.
pub struct LaunchKeys {
    pub env: Env,
    pub paths: Paths,
}

impl KeyResolver for LaunchKeys {
    fn resolve(&self, r: &KeyRef) -> Option<Secret> {
        match r {
            KeyRef::Env(n) => self.env.get(n).and_then(|v| v.to_str()).filter(|v| !v.trim().is_empty()).map(Secret::new),
            KeyRef::Keychain(_) => {
                let env = |n: &str| self.env.get(n).map(std::ffi::OsStr::to_os_string);
                keys::resolve_with(r, &keys::default_store(&self.paths), &env).ok().flatten()
            }
        }
    }
}
