//! The child environment (§8.4): the denylist, then the variables `zygo` sets.

use std::ffi::{OsStr, OsString};

use zygo_config::{KeyRef, Merged};
use zygo_core::{Agent, ClientSpec};

/// Name and value rows. No `Debug`: values may be secrets.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Env(pub Vec<(OsString, OsString)>);

impl Env {
    pub fn from_process() -> Env {
        Env(std::env::vars_os().collect())
    }

    /// The first row named `name` (ASCII case fold on Windows).
    pub fn get(&self, name: &str) -> Option<&OsStr> {
        self.0.iter().find(|(k, _)| same(k, name, cfg!(windows))).map(|(_, v)| v.as_os_str())
    }
}

const PREFIXES: [&str; 4] = ["ANTHROPIC_", "OPENAI_", "OPENROUTER_", "AGY_LLM_GATEWAY_"];
/// The team token's variable and one-shot launcher control vars; the client rows are in the descriptors (K§6.1.2 concern 11).
const EXACT: [&str; 2] = ["ZYGO_TEAM_TOKEN", crate::restore::RESTORE_OF_ENV];
/// Set by a member launch (§8.4 "Set"); removed from every other child (workspaces design AU58).
const MEMBER: [&str; 2] = ["ZYGO_WORKSPACE", "ZYGO_PANE"];
const AGY_GATEWAY_PREFIX: &str = "AGY_LLM_GATEWAY_";
const AGY_GATEWAY_HEADERS: &str = "AGY_LLM_GATEWAY_HEADERS";
const ZYGO_SESSION_HEADER: &str = "x-zygo-session";

fn same(name: &OsStr, other: &str, fold: bool) -> bool {
    match name.to_str() {
        Some(n) if fold => n.eq_ignore_ascii_case(other),
        Some(n) => n == other,
        None => false,
    }
}

fn starts_with(name: &OsStr, prefix: &str, fold: bool) -> bool {
    let Some(n) = name.to_str() else { return false };
    if fold {
        n.get(..prefix.len()).is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    } else {
        n.starts_with(prefix)
    }
}

fn headers_name_zygo_session(raw: &str) -> bool {
    if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw) {
        return map.keys().any(|k| k.eq_ignore_ascii_case(ZYGO_SESSION_HEADER));
    }
    raw.lines().any(|line| line.split_once(':').is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case(ZYGO_SESSION_HEADER)))
}

fn is_zygo_gateway(parent: &Env) -> bool {
    parent.0.iter().any(|(k, v)| same(k, AGY_GATEWAY_HEADERS, cfg!(windows)) && v.to_str().is_some_and(headers_name_zygo_session))
}

/// The parent rows without the denied names and without the names of `set`, then `set`; the second value is the
/// denied names that are not in `set`, sorted (names only, for the session log). The denied names are the common
/// rows, the client's own rows (`ClientSpec::env_deny`) and every client's session markers (`env_markers`).
pub fn child_env(parent: &Env, cfg: &Merged, spec: &ClientSpec, set: &[(String, String)]) -> (Env, Vec<String>) {
    filter(parent, cfg, spec, set, cfg!(windows))
}

/// Preserve native provider settings while removing inherited zygo and client session state.
pub fn local_child_env(parent: &Env, set: &[(String, String)]) -> (Env, Vec<String>) {
    let mut out = Vec::with_capacity(parent.0.len() + set.len());
    let mut removed = Vec::new();
    let proxy_url = parent.get("ZYGO_URL").and_then(OsStr::to_str).map(|s| s.trim_end_matches('/')).filter(|s| !s.is_empty());
    let zygo_gateway = is_zygo_gateway(parent);
    for (k, v) in &parent.0 {
        let is_set = set.iter().any(|(s, _)| same(k, s, cfg!(windows)));
        let stale_endpoint = same(k, "ANTHROPIC_BASE_URL", cfg!(windows))
            && proxy_url
                .zip(v.to_str())
                .is_some_and(|(base, value)| value == base || value.strip_prefix(base).is_some_and(|rest| rest.starts_with('/')));
        let stale_gateway = zygo_gateway && starts_with(k, AGY_GATEWAY_PREFIX, cfg!(windows));
        let denied = stale_endpoint
            || stale_gateway
            || ["ZYGO_URL", "ZYGO_SESSION", "ZYGO_SESSION_DIR", "ZYGO_AGENT", "ZYGO_REPO", "ZYGO_WORK", "ZYGO_MAIN_ROLE"]
                .iter()
                .chain(&EXACT)
                .chain(&MEMBER)
                .chain(Agent::ALL.iter().flat_map(|a| a.spec().env_markers))
                .any(|n| same(k, n, cfg!(windows)));
        if denied {
            if !is_set {
                removed.push(k.to_string_lossy().into_owned());
            }
        } else if !is_set {
            out.push((k.clone(), v.clone()));
        }
    }
    out.extend(set.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))));
    removed.sort();
    (Env(out), removed)
}

/// [`child_env`] with the case rule given (`true` = Windows), with the default client's rows, which hold every row of
/// the base list.
#[cfg(feature = "test-hooks")]
pub fn child_env_with(parent: &Env, cfg: &Merged, set: &[(String, String)], fold_case: bool) -> (Env, Vec<String>) {
    filter(parent, cfg, Agent::DEFAULT.spec(), set, fold_case)
}

fn filter(parent: &Env, cfg: &Merged, spec: &ClientSpec, set: &[(String, String)], fold: bool) -> (Env, Vec<String>) {
    // Provider keys and the team token's variable (§8.4, R3).
    let providers: Vec<&str> = cfg
        .config
        .catalog
        .0
        .iter()
        .flat_map(|m| &m.provider)
        .filter_map(|p| p.key.as_ref())
        .chain(cfg.config.provider.values().filter_map(|d| d.key.as_ref()))
        .chain(&cfg.config.server.token)
        .filter_map(|k| match k {
            KeyRef::Env(n) => Some(n.as_str()),
            KeyRef::Keychain(_) => None,
        })
        .collect();
    let denied = |k: &OsStr| {
        let Some(n) = k.to_str() else { return false };
        let up = if fold { n.to_ascii_uppercase() } else { n.to_string() };
        PREFIXES.iter().any(|p| up.starts_with(p))
            || EXACT
                .iter()
                .chain(&MEMBER)
                .chain(&providers)
                .chain(spec.env_deny)
                .chain(Agent::ALL.iter().flat_map(|a| a.spec().env_markers))
                .any(|e| same(k, e, fold))
    };
    let mut out = Vec::with_capacity(parent.0.len() + set.len());
    let mut removed = Vec::new();
    for (k, v) in &parent.0 {
        let is_set = set.iter().any(|(s, _)| same(k, s, fold));
        if denied(k) {
            if !is_set {
                removed.push(k.to_string_lossy().into_owned());
            }
        } else if !is_set {
            out.push((k.clone(), v.clone()));
        }
    }
    out.extend(set.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))));
    removed.sort();
    (Env(out), removed)
}
