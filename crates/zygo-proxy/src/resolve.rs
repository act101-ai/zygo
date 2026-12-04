//! Stage 2, resolution (§7.4): name → role, custom role or catalog id; profile; candidate providers.

use http::StatusCode;
use serde_json::Value;
use zygo_config::{pin, Dialect, Merged, ModelRow, Prices, Provider};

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
    let (full, one_m) = match name.strip_suffix("[1m]") {
        Some(b) => (b, true),
        None => (name, false),
    };
    let asked = pin::parse(full);
    let base = asked.model.as_str();
    let c = &cfg.config;
    let p = s.profile.as_ref();
    // Disabled providers count (§7.3 note: `zygo_no_provider` = no provider for the dialect).
    let serves = |row: &ModelRow| row.provider.iter().any(|pr| upstream_dialect(pr, dialect).is_some());
    let unknown = || ZygoError::new(StatusCode::BAD_REQUEST, "zygo_unknown_model", "unknown model name");
    let mut adjustments = Vec::new();
    let (role, target) = if let Some(r) = c.role.get(base) {
        if p.is_some_and(|p| p.disabled.iter().any(|d| d == base)) {
            return Err(ZygoError::new(StatusCode::BAD_REQUEST, "zygo_role_disabled", "role disabled by the profile"));
        }
        let mut target = pin::parse(&r.model);
        if let Some(o) = p.and_then(|p| p.overrides.get(base)) {
            let o = pin::parse(o);
            if c.catalog.get(&o.model).is_some_and(serves) {
                target = o;
            } else {
                adjustments.push(Adjustment("profile_override_stale".into()));
            }
        }
        (base.to_string(), target)
    } else if let Some(cr) = p.and_then(|p| p.roles.get(base)) {
        let target = pin::parse(&cr.model);
        if c.catalog.get(&target.model).is_none() {
            return Err(unknown());
        }
        (base.to_string(), target)
    } else if c.catalog.get(base).is_some() {
        ("direct".to_string(), pin::ModelRef { model: base.to_string(), provider: None })
    } else {
        return Err(unknown());
    };
    let model = target.model;
    let pin = asked.provider.or(target.provider);
    let row = c.catalog.get(&model).ok_or_else(unknown)?;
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
        let cached = s.pins.lock().unwrap_or_else(|e| e.into_inner()).get(&model).cloned();
        if let Some(i) = cached.and_then(|n| candidates.iter().position(|pr| pr.name == n)) {
            let pr = candidates.remove(i);
            candidates.insert(0, pr);
        }
    }
    let notional_prices = row.provider.iter().find_map(|pr| pr.price_usd_per_mtok.clone());
    Ok(Resolved { requested: base.to_string(), one_m, role, model, pin, candidates, adjustments, notional_prices })
}

/// The dialect sent upstream, the first the provider speaks (§7.6, K§6.4.3): `anthropic` client → `anthropic`, else
/// `openai`, else `openai-chat`; `openai` client → `openai`, else `anthropic`, else `openai-chat` (same dialect first;
/// then Messages is the pivot: one pass before two, K-C2); `openai-chat` client → `openai-chat`.
pub(crate) fn upstream_dialect(p: &Provider, client: Dialect) -> Option<Dialect> {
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
