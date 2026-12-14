//! Stage 2, resolution (§7.4): name → role, custom role or catalog id; profile; candidate providers.

use http::StatusCode;
use serde_json::Value;
use zygo_config::profile::Profile;
use zygo_config::{pin, Config, Dialect, Merged, ModelRow, Prices, Provider, Route};

use crate::errors::ZygoError;
use crate::kind::Credential;
use crate::pipeline::{Adjustment, RequestCtx, Stage};
use crate::provider::Candidate;
use crate::session::SessionState;

#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    /// The name without `[1m]`.
    pub requested: String,
    pub one_m: bool,
    /// Role, custom role, or "direct".
    pub role: String,
    pub model: String,
    /// The pinned provider of the request (A§5.3): the request name's, else the role's, override's or custom role's.
    pub pin: Option<String>,
    /// Providers that serve `model` on the dialect: with a pin, the pinned route only; else config order with the
    /// cache-pinned one first (§10.4).
    pub candidates: Vec<Provider>,
    pub adjustments: Vec<Adjustment>,
    /// The price of the model's first priced route (H§7.3 step 4): the session spend of a request that a
    /// subscription route serves, whose row costs 0 (A-D28). The usage row does not use it (§14).
    pub notional_prices: Option<Prices>,
}

/// `cfg` is the serving config at request time (a stale override is seen after a reload, §11.3).
///
/// Pins (A§5.3, A-D22): the name, a profile override, a custom role's model and a role's model each take
/// `<model>@<provider>`. The pin of the request name wins, then the pin of the value that gives the model. With a pin,
/// the candidate list is the pinned route only; without one, the routes in config order with the runtime cache pin
/// (§10.4) first.
pub fn resolve(name: &str, dialect: Dialect, s: &SessionState, cfg: &Merged) -> Result<Resolved, ZygoError> {
    let cached = |model: &str| s.pins.lock().unwrap_or_else(|e| e.into_inner()).get(model).cloned();
    resolve_with(name, dialect, s.profile.as_ref(), &cached, cfg)
}

/// The rules of [`resolve`] without a session: `profile` is the session's profile and `cached` gives the runtime cache
/// pin (§10.4) of a model. The launch (A§5.4) calls it with no cache pin.
pub fn resolve_with(
    name: &str,
    dialect: Dialect,
    profile: Option<&Profile>,
    cached: &dyn Fn(&str) -> Option<String>,
    cfg: &Merged,
) -> Result<Resolved, ZygoError> {
    let (full, one_m) = match name.strip_suffix("[1m]") {
        Some(b) => (b, true),
        None => (name, false),
    };
    let asked = pin::parse(full);
    let base = asked.model.as_str();
    let c = &cfg.config;
    let p = profile;
    // Disabled providers count (§7.3 note: `zygo_no_provider` = no provider for the dialect).
    let serves = |row: &ModelRow| row.provider.iter().any(|pr| upstream_dialect(pr, dialect).is_some());
    // `<model>[1m]@<provider>` is not a form: the `[1m]` goes after the provider (design D9).
    let wrong_order = asked.model.ends_with("[1m]");
    let unknown = || {
        let text = if wrong_order { "unknown model name: write the 1m order as <model>@<provider>[1m]" } else { "unknown model name" };
        ZygoError::new(StatusCode::BAD_REQUEST, "zygo_unknown_model", text)
    };
    let mut adjustments = Vec::new();
    let (role, target) = if let Some(r) = c.role.get(base) {
        if p.is_some_and(|p| p.disabled.iter().any(|d| d == base)) {
            return Err(ZygoError::new(StatusCode::BAD_REQUEST, "zygo_role_disabled", "role disabled by the profile"));
        }
        let mut target = pin::parse(&r.model);
        if let Some(o) = p.and_then(|p| p.overrides.get(base)) {
            let o = pin::parse(o);
            if c.catalog.get(&o.model).is_none_or(serves) {
                target = o;
            } else {
                adjustments.push(Adjustment("profile_override_stale".into()));
            }
        }
        (base.to_string(), target)
    } else if let Some(cr) = p.and_then(|p| p.roles.get(base)) {
        (base.to_string(), pin::parse(&cr.model))
    } else if (wrong_order || base.is_empty()) && c.catalog.get(base).is_none() {
        // Not a model id: an empty name, or the form `<model>[1m]@<provider>`.
        return Err(unknown());
    } else {
        ("direct".to_string(), pin::ModelRef { model: base.to_string(), provider: None })
    };
    let model = target.model;
    let pin = asked.provider.or(target.provider);
    let unlisted;
    let row = match c.catalog.get(&model) {
        Some(row) => row,
        None => {
            unlisted = unlisted_row(c, &model, pin.as_deref());
            &unlisted
        }
    };
    let no_provider = || ZygoError::new(StatusCode::BAD_REQUEST, "zygo_no_provider", "no provider serves this model");
    if !serves(row) {
        return Err(no_provider());
    }
    let mut candidates: Vec<Provider> = row
        .provider
        .iter()
        .filter(|pr| upstream_dialect(pr, dialect).is_some())
        .filter(|pr| pin.as_ref().is_none_or(|n| pr.name == *n))
        .cloned()
        .collect();
    if pin.is_some() {
        // The pinned route only; never another route in its place.
        if candidates.is_empty() {
            return Err(no_provider());
        }
    } else {
        // §10.4: the cache-pinned provider first.
        if let Some(i) = cached(&model).and_then(|n| candidates.iter().position(|pr| pr.name == n)) {
            let pr = candidates.remove(i);
            candidates.insert(0, pr);
        }
    }
    let notional_prices = row.provider.iter().find_map(|pr| pr.price_usd_per_mtok.clone());
    Ok(Resolved { requested: base.to_string(), one_m, role, model, pin, candidates, adjustments, notional_prices })
}

/// The row of a model id that the catalog does not hold. zygo does not refuse the id: the provider answers for it. The
/// row has no facts and no price. Its routes send the id as written: to the pinned provider entry, or with no pin to
/// each enabled provider entry, in name order.
fn unlisted_row(c: &Config, model: &str, pin: Option<&str>) -> ModelRow {
    let provider = c
        .provider
        .iter()
        .filter(|(name, def)| pin.map_or(def.enabled, |p| p == name.as_str()))
        .map(|(name, def)| def.join(name, &Route { provider: name.clone(), upstream_model: model.to_string(), price_usd_per_mtok: None }))
        .collect();
    ModelRow { id: model.to_string(), provider, ..ModelRow::default() }
}

/// The dialect sent upstream, the first the provider speaks (§7.6, K§6.4.3): `anthropic` client → `anthropic`, else
/// `openai`, else `openai-chat`; `openai` client → `openai`, else `anthropic`, else `openai-chat` (same dialect first;
/// then Messages is the pivot: one pass before two, K-C2); `openai-chat` client → `openai-chat`.
pub fn upstream_dialect(p: &Provider, client: Dialect) -> Option<Dialect> {
    let order: &[Dialect] = match client {
        Dialect::Anthropic => &[Dialect::Anthropic, Dialect::Openai, Dialect::OpenaiChat],
        Dialect::Openai => &[Dialect::Openai, Dialect::Anthropic, Dialect::OpenaiChat],
        Dialect::OpenaiChat => &[Dialect::OpenaiChat],
    };
    order.iter().copied().find(|d| p.dialects.contains(d))
}

/// Stage 2 (§7.3).
pub struct ResolveStage;

impl Stage for ResolveStage {
    fn on_request(&self, ctx: &mut RequestCtx) -> Result<(), ZygoError> {
        let name = ctx.body.get("model").and_then(Value::as_str).ok_or_else(|| ZygoError::bad_request("model must be a string"))?;
        let r = resolve(name, ctx.dialect, &ctx.session, &ctx.cfg)?;
        ctx.candidates = r
            .candidates
            .iter()
            .filter_map(|p| {
                let dialect = upstream_dialect(p, ctx.dialect)?;
                Some(Candidate { provider: p.clone(), dialect, credential: Credential::none() })
            })
            .collect();
        ctx.adjustments.extend(r.adjustments.iter().cloned());
        ctx.resolved = Some(r);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use tempfile::TempDir;
    use zygo_config::profile::Profile;
    use zygo_config::{load_with_builtin, Dialect, LoadContext, Merged};
    use zygo_core::paths::Paths;

    use super::resolve_with;

    /// Providers `a`, `b`, `c`; model `m` routes to all three. Roles `lead` (`m`) and `code` (`m@b`).
    fn cfg(d: &TempDir) -> Merged {
        let mut t = String::from("[role.lead]\nmodel = \"m\"\n[role.code]\nmodel = \"m@b\"\n[[model]]\nid = \"m\"\n");
        for p in ["a", "b", "c"] {
            t += &format!("[[model.route]]\nprovider = \"{p}\"\nupstream_model = \"up-{p}\"\n");
        }
        for p in ["a", "b", "c"] {
            t += &format!("[provider.{p}]\nkind = \"api-key\"\nbase_url = \"http://127.0.0.1:9/{p}\"\ndialects = [\"anthropic\"]\n");
        }
        let r = d.path();
        std::fs::write(r.join("config.toml"), t).unwrap();
        let paths = Paths {
            config_file: r.join("config.toml"),
            cache_dir: r.join("cache"),
            data_dir: r.join("data"),
            sessions_dir: r.join("cache/sessions"),
            marketplaces_dir: r.join("cache/marketplaces"),
            plugin_store: r.join("data/plugins"),
            approvals_file: r.join("data/approvals.toml"),
            usage_db: r.join("data/usage.db"),
        };
        load_with_builtin(&LoadContext { paths, repo: None, team: None }, toml::Table::new()).unwrap()
    }

    fn names(r: &super::Resolved) -> Vec<&str> {
        r.candidates.iter().map(|p| p.name.as_str()).collect()
    }

    #[test]
    fn unknown_model_error_names_the_one_m_order() {
        let d = TempDir::new().unwrap();
        let cfg = cfg(&d);
        let none = |_: &str| None;
        let e = resolve_with("lead[1m]@anthropic", Dialect::Anthropic, None, &none, &cfg).unwrap_err();
        assert_eq!(e.code, "zygo_unknown_model");
        assert!(e.message.contains("<model>@<provider>[1m]"), "{}", e.message);
        let e = resolve_with("@a", Dialect::Anthropic, None, &none, &cfg).unwrap_err();
        assert_eq!((e.code, e.message.as_str()), ("zygo_unknown_model", "unknown model name"));
    }

    #[test]
    fn resolve_with_takes_the_profile_and_the_cache_pin_as_inputs() {
        let d = TempDir::new().unwrap();
        let cfg = cfg(&d);
        let none = |_: &str| None;
        let to_c = |m: &str| (m == "m").then(|| "c".to_string());
        // No profile, no cache pin: config order. A cache pin puts its route first.
        assert_eq!(names(&resolve_with("lead", Dialect::Anthropic, None, &none, &cfg).unwrap()), ["a", "b", "c"]);
        assert_eq!(names(&resolve_with("lead[1m]", Dialect::Anthropic, None, &to_c, &cfg).unwrap()), ["c", "a", "b"]);
        // A pin wins over the cache pin.
        let r = resolve_with("code", Dialect::Anthropic, None, &to_c, &cfg).unwrap();
        assert_eq!((names(&r), r.pin.as_deref()), (vec!["b"], Some("b")));
        // The profile: a disabled role, an override with a pin, an override on a model that the catalog does not hold.
        let p = Profile { disabled: vec!["lead".into()], overrides: BTreeMap::from([("code".to_string(), "m@a".to_string())]), ..Default::default() };
        let e = resolve_with("lead", Dialect::Anthropic, Some(&p), &none, &cfg).unwrap_err();
        assert_eq!(e.code, "zygo_role_disabled");
        assert_eq!(resolve_with("code", Dialect::Anthropic, Some(&p), &none, &cfg).unwrap().pin.as_deref(), Some("a"));
        let unlisted = Profile { overrides: BTreeMap::from([("code".to_string(), "gone".to_string())]), ..Default::default() };
        let r = resolve_with("code", Dialect::Anthropic, Some(&unlisted), &none, &cfg).unwrap();
        assert_eq!((r.model.as_str(), r.pin.as_deref(), r.adjustments.len(), names(&r)), ("gone", None, 0, vec!["a", "b", "c"]));
        // No provider of the model speaks `openai-chat`.
        assert_eq!(resolve_with("m", Dialect::OpenaiChat, None, &none, &cfg).unwrap_err().code, "zygo_no_provider");
    }
}
