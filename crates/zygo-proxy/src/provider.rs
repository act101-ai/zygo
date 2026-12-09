//! Stage 5, provider (§6.2, §7.3, §7.5): drops disabled, non-ZDR, clear-text remote and keyless providers. The
//! credential of each candidate comes from its kind (A§6).

use std::net::IpAddr;
use std::sync::Arc;

use http::StatusCode;
use zygo_config::keys::{self, Secret};
use zygo_config::{Dialect, KeyRef, Provider, ProviderKind};
use zygo_core::paths::Paths;

use crate::errors::ZygoError;
use crate::kind::{self, Credential, LoginDirs, Missing};
use crate::pipeline::{RequestCtx, Stage};
use crate::Url;

pub trait KeyResolver: Send + Sync {
    fn resolve(&self, r: &KeyRef) -> Option<Secret>;
    /// Where the login accounts of the `codex` kind live (A§5.6 item 1); read per call. The test seam gives a
    /// temporary directory here.
    fn logins(&self) -> LoginDirs {
        LoginDirs::from_env()
    }
}

/// The OS secret store and the environment, read per call; a store error counts as absent.
pub struct SystemKeys;

impl KeyResolver for SystemKeys {
    fn resolve(&self, r: &KeyRef) -> Option<Secret> {
        keys::resolve_with(r, &keys::default_store(&Paths::from_env()), &|n| std::env::var_os(n)).ok().flatten()
    }
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub provider: Provider,
    /// The upstream dialect.
    pub dialect: Dialect,
    /// The kind's credential; none until stage 5.
    pub credential: Credential,
}

pub struct ProviderStage {
    pub keys: Arc<dyn KeyResolver>,
    /// Host names that count as loopback; set only through `with_test_hosts` (feature `test-hooks`).
    test_hosts: Vec<String>,
}

impl ProviderStage {
    pub fn new(keys: Arc<dyn KeyResolver>) -> ProviderStage {
        ProviderStage { keys, test_hosts: Vec::new() }
    }

    /// `new`, with `test_hosts` counted as loopback.
    #[cfg(feature = "test-hooks")]
    pub fn with_test_hosts(keys: Arc<dyn KeyResolver>, test_hosts: Vec<String>) -> ProviderStage {
        ProviderStage { keys, test_hosts }
    }
}

/// https, or http to a loopback literal host or "localhost" (C3: a key never travels in clear text).
pub fn upstream_allowed(base_url: &str) -> bool {
    allowed(base_url, &[])
}

/// `upstream_allowed`, with `test_hosts` counted as loopback.
pub(crate) fn allowed(base_url: &str, test_hosts: &[String]) -> bool {
    let Ok(u) = Url::parse(base_url) else { return false };
    match u.scheme() {
        "https" => true,
        "http" => loopback(&u, test_hosts),
        _ => false,
    }
}

/// The host is a loopback literal (`127.0.0.0/8`, `::1`), "localhost" or one of `test_hosts`.
pub(crate) fn loopback(u: &Url, test_hosts: &[String]) -> bool {
    u.host_str().is_some_and(|h| match h.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>() {
        Ok(ip) => ip.is_loopback(),
        Err(_) => h.eq_ignore_ascii_case("localhost") || test_hosts.iter().any(|t| t.eq_ignore_ascii_case(h)),
    })
}

impl Stage for ProviderStage {
    /// Drops, in order: disabled providers, providers without `zdr` under `require_zdr`, a clear-text remote base URL,
    /// a candidate whose kind gives no credential (§6.2, §7.5; A§6). An `api-key` provider without `key` sends no
    /// credential. A pinned `claude` candidate with no login gives `zygo_claude_no_login`; an unpinned one drops.
    /// When each candidate dropped and a `codex` candidate had no login: `zygo_auth_missing` (A§5.6 item 7).
    fn on_request(&self, ctx: &mut RequestCtx) -> Result<(), ZygoError> {
        let require_zdr = ctx.cfg.config.proxy.require_zdr;
        // §7.4: the candidates are the enabled providers; §6.2: key_missing when each one lacked its key.
        // A candidate skipped by `require_zdr` or a refused base URL counts toward neither number (design §3.6).
        let mut enabled = 0;
        let mut missing = 0;
        // An unpinned `claude` candidate that drops for no login is no cause an operator can fix with a key: it does
        // not count in `enabled` for the key-missing rule (A§5.4).
        let mut unpinned_claude_dropped = 0;
        let mut kept = Vec::new();
        let candidates = std::mem::take(&mut ctx.candidates);
        let req = kind::RequestCtx { keys: &*self.keys, agent: ctx.session.agent, headers: &ctx.headers };
        let pinned = ctx.resolved.as_ref().is_some_and(|r| r.pin.is_some());
        let mut claude_no_login = false;
        let mut codex_no_login: Option<String> = None;
        for mut c in candidates {
            #[cfg(feature = "test-hooks")]
            if c.provider.kind == ProviderKind::Claude
                && ProviderKind::Claude.fixed().is_some_and(|f| f.base_url == c.provider.base_url)
                && kind::claude::is_test_host(&self.test_hosts)
            {
                c.provider.base_url = kind::claude::test_base_url();
            }
            #[cfg(feature = "test-hooks")]
            if c.provider.kind == ProviderKind::Codex
                && ProviderKind::Codex.fixed().is_some_and(|f| f.base_url == c.provider.base_url)
                && kind::codex::is_test_host(&self.test_hosts)
            {
                c.provider.base_url = kind::codex::test_base_url();
            }
            if !c.provider.enabled || (require_zdr && !c.provider.flags.zdr) || !allowed(&c.provider.base_url, &self.test_hosts) {
                continue;
            }
            enabled += 1;
            match kind::of(c.provider.kind).credential(&c.provider, &req) {
                Ok(cr) => c.credential = cr,
                Err(Missing::NoKey) => {
                    missing += 1;
                    continue;
                }
                Err(Missing::NoLogin) => {
                    claude_no_login |= c.provider.kind == ProviderKind::Claude;
                    if c.provider.kind == ProviderKind::Claude && !pinned {
                        unpinned_claude_dropped += 1;
                    }
                    if c.provider.kind == ProviderKind::Codex && codex_no_login.is_none() {
                        codex_no_login = Some(c.provider.name.clone());
                    }
                    continue;
                }
                Err(Missing::RefreshFailed) => continue,
            }
            kept.push(c);
        }
        ctx.candidates = kept;
        if !ctx.candidates.is_empty() {
            return Ok(());
        }
        // A pinned `claude` route without a login (A§5.8): the pin allows no other route, so the client is told why.
        if pinned && claude_no_login {
            return Err(kind::claude::no_login());
        }
        if let Some(p) = codex_no_login {
            return Err(ZygoError::auth_missing(&p));
        }
        let enabled = enabled - unpinned_claude_dropped;
        Err(if enabled > 0 && missing == enabled {
            ZygoError::new(StatusCode::SERVICE_UNAVAILABLE, "zygo_provider_key_missing", "no provider key for this model")
        } else {
            unavailable()
        })
    }
}

pub(crate) fn unavailable() -> ZygoError {
    ZygoError::new(StatusCode::SERVICE_UNAVAILABLE, "zygo_provider_unavailable", "no provider available for this model")
}
