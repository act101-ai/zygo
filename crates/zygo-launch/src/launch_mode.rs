//! The launch mode from the config (auth providers design A§5.4, A-D23, A-D24): login mode when the first usable
//! candidate of an effective role is a `claude` provider, else key mode; the refusal of a role pinned to a `claude`
//! provider for a client that sends no Claude login.

use std::fmt;

use zygo_config::keys::{self, Secret};
use zygo_config::pin::{self, ModelRef};
use zygo_config::profile::Profile;
use zygo_config::{Dialect, KeyRef, Merged, ModelRow, Provider, ProviderKind};
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_proxy::kind::claude::CredentialType;
use zygo_proxy::kind::usable;
use zygo_proxy::provider::KeyResolver;
use zygo_proxy::session::LaunchMode;

use crate::env::Env;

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

/// The launch mode of a session of `agent` on `cfg` with `profile` applied (A§5.4).
///
/// It resolves each effective role as stage 2 does (`zygo_proxy::resolve::resolve`): the main role, every role that
/// the profile does not turn off (the four model rows and the subagent model of Claude Code each name one of them),
/// the profile's custom roles and the model flag `model_flag` (a role, custom role or catalog id, each with an
/// optional pin). Login mode when the first usable candidate of any of them has the kind `claude`; else key mode.
/// "Usable" is the stage 5 check (`zygo_proxy::kind::usable`), except for the `claude` kind, which is usable exactly
/// when the client's descriptor names a Claude credential: the login comes with the request, not from `keys`.
///
/// For a client that sends no Claude login, a role pinned to a provider of the kind `claude` is refused; an unpinned
/// `claude` route drops, as a candidate with a missing key does.
pub fn decide(
    cfg: &Merged,
    profile: Option<&Profile>,
    agent: Agent,
    keys: &dyn KeyResolver,
    model_flag: Option<&str>,
) -> Result<LaunchMode, PinRefused> {
    let c = &cfg.config;
    let dialect = agent.spec().dialect;
    let login_client = CredentialType::for_agent(agent).is_some();
    let disabled = |r: &str| profile.is_some_and(|p| p.disabled.iter().any(|d| d == r));
    let serves = |row: &ModelRow| row.provider.iter().any(|p| speaks(p, dialect));
    // The target of a role name as stage 2 gives it: a profile override that names a served model, else the role's
    // model; a custom role's model; `None` for a name that is neither.
    let role_target = |name: &str| -> Option<ModelRef> {
        if let Some(r) = c.role.get(name) {
            if disabled(name) {
                return None;
            }
            let over = profile.and_then(|p| p.overrides.get(name)).map(|o| pin::parse(o));
            return Some(over.filter(|o| c.catalog.get(&o.model).is_some_and(serves)).unwrap_or_else(|| pin::parse(&r.model)));
        }
        profile.and_then(|p| p.roles.get(name)).map(|cr| pin::parse(&cr.model))
    };
    let mut targets: Vec<(String, ModelRef)> = Vec::new();
    let names = std::iter::once(c.main_role.as_str())
        .chain(c.role.keys().map(String::as_str))
        .chain(profile.into_iter().flat_map(|p| p.roles.keys().map(String::as_str)));
    for n in names {
        if let Some(t) = role_target(n) {
            targets.push((n.to_string(), t));
        }
    }
    if let Some(flag) = model_flag {
        let full = flag.strip_suffix("[1m]").unwrap_or(flag);
        let asked = pin::parse(full);
        let target = match role_target(&asked.model) {
            Some(t) => Some(ModelRef { model: t.model, provider: asked.provider.clone().or(t.provider) }),
            None if !c.role.contains_key(&asked.model) && c.catalog.get(&asked.model).is_some() => Some(asked.clone()),
            None => None,
        };
        if let Some(t) = target {
            targets.push((asked.model, t));
        }
    }
    let mut login = false;
    for (name, t) in &targets {
        let Some(row) = c.catalog.get(&t.model) else { continue };
        let mut candidates = row.provider.iter().filter(|p| speaks(p, dialect)).filter(|p| t.provider.as_ref().is_none_or(|n| p.name == *n));
        if let Some(pinned) = &t.provider
            && !login_client
            && row.provider.iter().any(|p| p.name == *pinned && p.kind == ProviderKind::Claude)
        {
            return Err(PinRefused { role: name.clone(), provider: pinned.clone() });
        }
        let first = candidates.find(|p| match p.kind {
            ProviderKind::Claude => p.enabled && login_client,
            _ => usable(p, keys, agent),
        });
        login |= first.is_some_and(|p| p.kind == ProviderKind::Claude);
    }
    Ok(if login { LaunchMode::Login } else { LaunchMode::Key })
}

/// Whether `p` speaks a dialect that stage 2 sends a client of `client` to (`zygo_proxy::resolve` `upstream_dialect`):
/// any of the three for an `anthropic` or `openai` client; `openai-chat` only for an `openai-chat` client.
fn speaks(p: &Provider, client: Dialect) -> bool {
    match client {
        Dialect::Anthropic | Dialect::Openai => !p.dialects.is_empty(),
        Dialect::OpenaiChat => p.dialects.contains(&Dialect::OpenaiChat),
    }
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

/// In serve mode the team server holds the provider keys and checks them at stage 5: each key counts as present.
struct ServerKeys;

impl KeyResolver for ServerKeys {
    fn resolve(&self, _r: &KeyRef) -> Option<Secret> {
        Some(Secret::new(String::new()))
    }
}

/// The keys that `decide` checks: the launch environment and the local secret store in local mode
/// ([`LaunchKeys`]); in serve mode (`serve`) the server's, each present, so only a pin gives login mode there.
pub fn launch_keys(env: Env, paths: Paths, serve: bool) -> Box<dyn KeyResolver> {
    if serve {
        Box::new(ServerKeys)
    } else {
        Box::new(LaunchKeys { env, paths })
    }
}
