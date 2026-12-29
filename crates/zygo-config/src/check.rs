use std::collections::BTreeSet;
use std::fmt;

use zygo_core::ids::{reserved_member_name, valid_member_name};
use zygo_core::module::{gate_of, order, Contribution, HostCtx, Toggles};
use zygo_core::{Agent, ClientSpec};

use crate::layers::{join, seg, Layer, Merged};
use crate::pin;
use crate::profile::valid_name;
use crate::schema::{
    kinds_where, or_list, parse_duration, parse_sync_gap, takes_config_dir, takes_pool, valid_mail_host, valid_sync_branch, Config, Dialect, KeyRef,
    Reasoning, BUILTIN_LOADOUT, JOBS, LOADOUT_KINDS, REPOSITORY_LOADOUT, TERMINALS,
};
use crate::style_name::{StyleName, FORM};

const MAIL_HOST_FORM: &str = "must match ^[a-z0-9][a-z0-9-]{0,31}$";
const MAIL_SYNC_FORM: &str = "must match ^zygo/[a-z0-9][a-z0-9-]{0,31}$";
const MAIL_WORKSPACE_NAME_FORM: &str = "must match ^[a-z0-9-]{1,32}$";
const MAIL_SYNC_GAP_FORM: &str = "must be <n>s, <n>m or <n>h";
/// Mail sync design S§7.1.
const MAIL_NO_HOST: &str = "set [mail] host to turn on mail sync; zygo does not publish the system host name";

/// The `config check` and `up` message for a bad `slice` (workspace slice design WS§6.3 "The value"). It does not
/// hold the value: the value is user text.
pub const SLICE_RULE: &str = "must be a slice unit name, for example \"capped.slice\"";
/// WS§6.3: the longest `slice`, `.slice` included.
const SLICE_MAX: usize = 64;

/// WS§6.3, WS§6.5 hostile input 1: one or more parts of `[A-Za-z0-9_]`, joined by one `-`, then `.slice`; 64
/// characters at most. Pure: it reads no environment and no file.
pub fn valid_slice(value: &str) -> bool {
    value.len() <= SLICE_MAX
        && value
            .strip_suffix(".slice")
            .is_some_and(|stem| stem.split('-').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub severity: Severity,
    pub path: String,
    pub message: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

const BAD_RATE: &str = "must be a finite number >= 0";

/// The keys of one price tier whose rate `config check` refuses: negative, NaN or infinite (AU32).
fn bad_rates(input: f64, output: f64, cache_read: f64, cache_write: f64, cache_write_5m: Option<f64>) -> impl Iterator<Item = &'static str> {
    let rates = [
        ("input", Some(input)),
        ("output", Some(output)),
        ("cache_read", Some(cache_read)),
        ("cache_write", Some(cache_write)),
        ("cache_write_5m", cache_write_5m),
    ];
    rates.into_iter().filter(|(_, r)| r.is_some_and(|r| !r.is_finite() || r < 0.0)).map(|(k, _)| k)
}

/// What the R§10 read of the workspace files gave for their `repository` loadout (workspace definition design R§10
/// `zygo config check` row; node FX-29). It decides `[workspace] default_loadout = "repository"` when the user config
/// has no `[loadout.repository]`, as `zygo up` decides it (`zygo-workspace` `up.rs` `choose`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepositoryLoadout {
    /// The read found approved files that hold `.zygo/workspace.toml`: `zygo up` plans their loadout.
    Added,
    /// The read was made and adds no loadout (absent, not approved, invalid, or profiles only): `zygo up` refuses.
    NotAdded,
    /// No read: no checkout at the folder, or the read failed. The files that `zygo up` will find are not known.
    NotRead,
}

/// The warning for `default_loadout = "repository"` when no workspace files were read (FX-29 author's call).
const REPOSITORY_NOT_READ: &str =
    "no workspace files were read here; zygo up uses \"repository\" only from approved files that hold .zygo/workspace.toml";

/// The variable that lets a client below the conformance bar run (K§6.2.7): its value is one client id.
pub const PREVIEW_CLIENT: &str = "ZYGO_PREVIEW_CLIENT";

/// K§6.2.7: the release gate, a pure function of the descriptor. `Ok` when `spec.supported`, or when `preview` (the
/// value of `ZYGO_PREVIEW_CLIENT`) is `spec.id`; else the text `zygo: <name> is below the conformance bar; see
/// docs/conformance.md`, `<name>` being `spec.name`.
pub fn preview_gate(spec: &ClientSpec, preview: Option<&str>) -> Result<(), String> {
    if spec.supported || preview == Some(spec.id) {
        Ok(())
    } else {
        Err(format!("zygo: {} is below the conformance bar; see docs/conformance.md", spec.name))
    }
}

/// K§6.2.7: the loadout check of the release gate (`zygo config check`): each loadout pane whose kind is the `id` of a
/// descriptor of `specs` that fails [`preview_gate`] is an error at `loadout.<name>.window[<i>].pane[<j>].kind` (the
/// path form of `loadout_violations`), with the gate's text.
pub fn release_violations(cfg: &Config, preview: Option<&str>, specs: &[&ClientSpec]) -> Vec<Violation> {
    let mut v = Vec::new();
    for (name, l) in &cfg.loadout {
        let lp = join(&["loadout", name.as_str()]);
        for (wi, w) in l.window.iter().enumerate() {
            for (pi, p) in w.pane.iter().enumerate() {
                let Some(spec) = specs.iter().find(|s| s.id == p.kind) else { continue };
                if let Err(message) = preview_gate(spec, preview) {
                    v.push(Violation { severity: Severity::Error, path: format!("{lp}.window[{wi}].pane[{pi}].kind"), message });
                }
            }
        }
    }
    v
}

/// `zygo config check` (§6.3, §7.5, §7.6, §16; prices: H§6.1 AU32), for a caller that makes no read of the workspace
/// files: [`check_with`] and [`RepositoryLoadout::NotAdded`].
pub fn check(cfg: &Config) -> Vec<Violation> {
    check_with(cfg, RepositoryLoadout::NotAdded)
}

/// One config check (FM§6.9): a name of `order::CONFIG` and the function that gives its violations.
pub struct ConfigCheck {
    /// The name of the check, as the module registry declares it (`Contribution::ConfigCheck`).
    pub name: &'static str,
    /// The violations of the check, in the order of its rules.
    pub run: fn(&Config, RepositoryLoadout) -> Vec<Violation>,
}

/// The config checks of the modules of the binary (FM§6.9): one row for each name of `order::CONFIG` that a module
/// declares, in that order. The `table_faults` test is `crates/zygo-config/tests/check_table.rs`.
pub const CONFIG_CHECKS: &[ConfigCheck] = &[
    ConfigCheck { name: "catalog", run: catalog },
    ConfigCheck { name: "server-token", run: server_token },
    ConfigCheck { name: "roles", run: roles },
    ConfigCheck { name: "statusline", run: statusline },
    ConfigCheck { name: "schema-rules", run: schema_rules },
    ConfigCheck { name: "provider-flags", run: provider_flags },
    ConfigCheck { name: "redaction", run: redaction },
    ConfigCheck { name: "update-clients", run: update_clients },
    ConfigCheck { name: "output-style", run: output_style },
];

/// The rules of the config checks `limits-members`, `mail` and `loadouts`, whose `zygo config check` contribution is
/// of the plugin `zygo-workspace` (PH-23): the core still calls them for a caller that loads no plugin (`zygo serve`
/// refuses a config with an error; PH§6.13: the team server runs no plugin) and for [`check`].
pub const WORKSPACE_RULES: &[ConfigCheck] = &[
    ConfigCheck { name: "limits-members", run: limits_members },
    ConfigCheck { name: "mail", run: mail },
    ConfigCheck { name: "loadouts", run: loadouts },
];

/// The config check of a caller that loads no plugin, with what the read of the workspace files gave for their
/// `repository` loadout (R§10): the violations of each check of [`CONFIG_CHECKS`] whose gate is active and of each
/// rule of [`WORKSPACE_RULES`] (open, as the module `workspace` declared them), in `order::CONFIG` order (FM§6.9
/// "The gate"). A check has `clients: All` and no need, so the client and the session folder do not change the result;
/// the toggles come from the merged config only.
pub fn check_with(cfg: &Config, repository: RepositoryLoadout) -> Vec<Violation> {
    let rules = |name: &str| WORKSPACE_RULES.iter().filter(|c| c.name == name).flat_map(|c| (c.run)(cfg, repository)).collect();
    // `check_contributed` runs the rows of CONFIG_CHECKS; `rules` gives the rows of WORKSPACE_RULES at their places.
    check_contributed(cfg, repository, &rules)
}

/// `zygo config check` (PH-23): [`check_with`] with the violations of each name of `order::CONFIG` that no row of
/// [`CONFIG_CHECKS`] has from `other` (the checks of the plugins, by contribution name), each at its place.
pub fn check_contributed(cfg: &Config, repository: RepositoryLoadout, other: &dyn Fn(&str) -> Vec<Violation>) -> Vec<Violation> {
    let config = |k: &str| cfg.features.toggle(k);
    let view = || None;
    let overrides = || None;
    let host = HostCtx::new(Agent::DEFAULT, false, Toggles::new(&config, &view, &overrides));
    let mut out = Vec::new();
    for name in order::CONFIG {
        match CONFIG_CHECKS.iter().find(|c| c.name == *name) {
            Some(c) => {
                if gate_of(Contribution::ConfigCheck, name).is_some_and(|(m, g)| host.active(m, g)) {
                    out.extend((c.run)(cfg, repository));
                }
            }
            None => out.extend(other(name)),
        }
    }
    out.extend(handoff_violations(cfg));
    out
}

fn handoff_violations(cfg: &Config) -> Vec<Violation> {
    let mut out = Vec::new();
    for fault in &cfg.handoff_faults {
        let path = fault.split_once(':').map_or(fault.as_str(), |(path, _)| path);
        out.push(error(path.to_string(), "must be off or a positive integer".into()));
    }
    let mut check = |path: String, value: Option<&String>| {
        if value.is_some_and(|v| !crate::handoff::resolve_handoff(&[(&path, v)]).1.is_empty()) {
            out.push(error(path, "must be off or a positive integer".into()));
        }
    };
    check("user.handoff".into(), cfg.user.handoff.as_ref());
    for (name, profile) in &cfg.profile {
        check(format!("profile.{}.handoff", seg(name)), profile.handoff.as_ref());
    }
    for (name, loadout) in &cfg.loadout {
        for (wi, window) in loadout.window.iter().enumerate() {
            for (pi, pane) in window.pane.iter().enumerate() {
                check(format!("loadout.{}.window[{wi}].pane[{pi}].handoff", seg(name)), pane.handoff.as_ref());
            }
        }
    }
    out
}

fn error(path: String, message: String) -> Violation {
    Violation { severity: Severity::Error, path, message }
}

/// The message of the removed loadout pane key `passthrough` (A§5.8, D5): it shows the pin form.
pub const PASSTHROUGH_REMOVED: &str = "passthrough is removed; pin roles to the claude provider: [role.<name>] model = \"<model>@claude\", or a profile's overrides = { <role> = \"<model>@claude\" }";

/// The message of the old form `[[model.provider]]` (A-D19): it shows the new form.
pub const OLD_PROVIDER_FORM: &str = "the old form [[model.provider]] is refused; write the provider once as [provider.<name>] with kind = \"api-key\", base_url, dialects and key, then one [[model.route]] for each provider with provider = \"<name>\", upstream_model and price_usd_per_mtok";

fn check_prices(e: &mut impl FnMut(String, String), rp: &str, pr: &crate::schema::Prices) {
    for k in bad_rates(pr.input, pr.output, pr.cache_read, pr.cache_write, pr.cache_write_5m) {
        e(format!("{rp}.{k}"), BAD_RATE.into());
    }
    if let Some(l) = &pr.long_context {
        let lp = format!("{rp}.long_context");
        if l.above == 0 {
            e(format!("{lp}.above"), "must be > 0".into());
        }
        for k in bad_rates(l.input, l.output, l.cache_read, l.cache_write, l.cache_write_5m) {
            e(format!("{lp}.{k}"), BAD_RATE.into());
        }
    }
}

/// The config text of a dialect.
fn dialect_name(d: Dialect) -> &'static str {
    match d {
        Dialect::Anthropic => "anthropic",
        Dialect::Openai => "openai",
        Dialect::OpenaiChat => "openai-chat",
    }
}

/// The rules of each `[provider.<name>]` (A§5.1, A§5.2): the fields its kind takes and needs.
fn providers(cfg: &Config, e: &mut impl FnMut(String, String)) {
    for (name, p) in &cfg.provider {
        let pp = join(&["provider", name.as_str()]);
        let kind = p.kind;
        let not_taken = || format!("not taken by kind \"{kind}\"");
        if !kind.takes_endpoint() {
            if p.base_url.is_some() {
                e(format!("{pp}.base_url"), not_taken());
            }
            if p.dialects.is_some() {
                e(format!("{pp}.dialects"), not_taken());
            }
        } else {
            if p.base_url.as_deref().is_none_or(str::is_empty) {
                e(format!("{pp}.base_url"), format!("must be set for kind \"{kind}\""));
            }
            if p.dialects.as_ref().is_none_or(Vec::is_empty) {
                e(format!("{pp}.dialects"), format!("must be set for kind \"{kind}\""));
            }
        }
        match &p.key {
            Some(_) if !kind.takes_key() => e(format!("{pp}.key"), not_taken()),
            Some(k) if k.name_is_empty() => e(format!("{pp}.key"), "name must not be empty".into()),
            _ => {}
        }
        match &p.account {
            Some(_) if !kind.takes_account() => e(format!("{pp}.account"), not_taken()),
            Some(a) if a.is_empty() => e(format!("{pp}.account"), "must not be empty".into()),
            // `default` names the Codex program's own directory, so a provider account may be `default`.
            Some(a) if a != "default" && !zygo_core::paths::valid_account_name(a) => e(format!("{pp}.account"), crate::profile::ACCOUNT_NAME.into()),
            _ => {}
        }
    }
}

/// The rules of the provider entries and of each `[[model]]`: the fields, the routes and their prices, the soft window,
/// the facts.
fn catalog(cfg: &Config, _: RepositoryLoadout) -> Vec<Violation> {
    let mut v = Vec::new();
    let mut e = |path: String, message: String| v.push(error(path, message));
    providers(cfg, &mut e);
    for (mi, m) in cfg.catalog.0.iter().enumerate() {
        let mp = format!("model[{mi}]");
        if m.id.is_empty() {
            e(mp.clone(), "id must not be empty".into());
        }
        if m.old_provider.is_some() {
            e(format!("{mp}.provider"), OLD_PROVIDER_FORM.into());
        } else if m.route.is_empty() && !m.from_team {
            e(mp.clone(), "has no route".into());
        }
        // The dialects the model is used on: its own list and those of its routes to providers that set theirs.
        let used: BTreeSet<Dialect> = m
            .dialects
            .iter()
            .copied()
            .chain(
                m.route
                    .iter()
                    .filter_map(|r| cfg.provider.get(&r.provider))
                    .filter(|p| p.kind.fixed().is_none())
                    .flat_map(|p| p.effective_dialects()),
            )
            .collect();
        for (ri, r) in m.route.iter().enumerate() {
            let rp = format!("{mp}.route[{ri}]");
            if let Some(first) = m.route[..ri].iter().position(|o| o.provider == r.provider) {
                e(format!("{rp}.provider"), format!("same provider as {mp}.route[{first}]"));
            }
            let def = cfg.provider.get(&r.provider);
            if r.provider.is_empty() {
                e(format!("{rp}.provider"), "must not be empty".into());
            } else if def.is_none() {
                e(format!("{rp}.provider"), "unknown provider; define it as [provider.<name>]".into());
            }
            if r.upstream_model.is_empty() {
                e(format!("{rp}.upstream_model"), "must not be empty".into());
            }
            if let Some(d) = def
                && let Some(f) = d.kind.fixed()
                && !used.is_empty()
                && !f.dialects.iter().any(|x| used.contains(x))
            {
                let names: Vec<&str> = f.dialects.iter().map(|x| dialect_name(*x)).collect();
                e(format!("{rp}.provider"), format!("kind \"{}\" serves only {}; the model is used on another dialect", d.kind, names.join(", ")));
            }
            if let Some(pr) = &r.price_usd_per_mtok {
                let pp = format!("{rp}.price_usd_per_mtok");
                if let Some(d) = def.filter(|d| d.kind.is_subscription()) {
                    e(pp.clone(), format!("a route of kind \"{}\" has no price; its cost is 0", d.kind));
                }
                check_prices(&mut e, &pp, pr);
            }
        }
        if let Some(soft) = m.soft_context_window {
            let sp = format!("{mp}.soft_context_window");
            match &m.facts {
                _ if soft == 0 => e(sp, "must be > 0".into()),
                None => e(sp, "needs [model.facts]".into()),
                Some(f) if soft > f.context_window => e(sp, "exceeds facts.context_window".into()),
                Some(_) => {}
            }
        }
        if let Some(f) = &m.facts {
            let lp = format!("{mp}.facts.effort_levels");
            if f.effort_levels.is_empty() && f.reasoning != Reasoning::None {
                e(lp, "empty only with reasoning = \"none\"".into());
            } else if f.effort_levels.windows(2).any(|w| w[0] >= w[1]) {
                e(lp, "must follow the ladder order without repeats".into());
            }
            if f.reasoning_default_on.is_some() && f.reasoning != Reasoning::Switchable {
                e(format!("{mp}.facts.reasoning_default_on"), "only with reasoning = \"switchable\"".into());
            }
        }
    }
    v
}

/// `[server] token`; with a `[serve]` token, the config is a server's and [`serve_faults`] applies (A§5.9, D2).
fn server_token(cfg: &Config, _: RepositoryLoadout) -> Vec<Violation> {
    let mut v = Vec::new();
    if cfg.server.token.as_ref().is_some_and(KeyRef::name_is_empty) {
        v.push(error("server.token".into(), "name must not be empty".into()));
    }
    if !cfg.serve.tokens.is_empty() {
        v.extend(serve_faults(cfg));
    }
    v
}

/// The message of a subscription provider, a route to one or a pin to one on a server (A§5.9, D2).
pub const SUBSCRIPTION_LOCAL_ONLY: &str = "subscription providers are local only";

/// The faults of a server's config (A§5.9, D2): one [`SUBSCRIPTION_LOCAL_ONLY`] error for each subscription provider
/// entry, route to one and pin to one that a config file names. A built-in entry or route is not a fault, so the
/// built-in layer is compared: an entry or a route equal to the built-in one is the built-in one, and a server does not
/// load it. The built-in roles hold no pin (A-D21), so each pin is a file's.
pub fn serve_faults(cfg: &Config) -> Vec<Violation> {
    faults(cfg, &|_| false)
}

/// [`serve_faults`] on a loaded config, with the layer origins (A§5.9, D9): an entry or a route that a config file sets
/// is a fault also when it equals the built-in one.
pub fn serve_faults_in(m: &Merged) -> Vec<Violation> {
    faults(&m.config, &|key| m.source_of(key) != Layer::Builtin)
}

/// `zygo config check` on a loaded config (D6): with a `[serve]` token, `v` gains the [`serve_faults_in`] faults that it
/// does not hold yet, so a file entry or route equal to the built-in one is refused as the server refuses it.
pub fn with_serve_origin_faults(m: &Merged, mut v: Vec<Violation>) -> Vec<Violation> {
    if !m.config.serve.tokens.is_empty() {
        for f in serve_faults_in(m) {
            if !v.contains(&f) {
                v.push(f);
            }
        }
    }
    v
}

/// The faults of `cfg`; `from_file(key)` is true when a config file set the provider or route at `key`.
fn faults(cfg: &Config, from_file: &dyn Fn(&str) -> bool) -> Vec<Violation> {
    let builtin = crate::builtin::defaults();
    let subscription = |name: &str| cfg.provider.get(name).is_some_and(|d| d.kind.is_subscription());
    let mut v = Vec::new();
    let mut e = |path: String| v.push(error(path, SUBSCRIPTION_LOCAL_ONLY.into()));
    for (name, d) in &cfg.provider {
        if d.kind.is_subscription() && (builtin.provider.get(name) != Some(d) || from_file(&join(&["provider", name.as_str()]))) {
            e(join(&["provider", name.as_str()]));
        }
    }
    for (mi, m) in cfg.catalog.0.iter().enumerate() {
        let built = builtin.catalog.get(&m.id);
        for (ri, r) in m.route.iter().enumerate() {
            let key = join(&["model", m.id.as_str(), "route", r.provider.as_str()]);
            if subscription(&r.provider) && (!built.is_some_and(|b| b.route.contains(r)) || from_file(&key)) {
                e(format!("model[{mi}].route[{ri}].provider"));
            }
        }
    }
    let pinned = |value: &str| pin::parse(value).provider.is_some_and(|p| subscription(&p));
    for (name, r) in &cfg.role {
        if pinned(&r.model) {
            e(format!("{}.model", join(&["role", name.as_str()])));
        }
    }
    for (pname, p) in &cfg.profile {
        for (role, value) in &p.overrides {
            if pinned(value) {
                e(join(&["profile", pname.as_str(), "overrides", role.as_str()]));
            }
        }
        for (role, r) in &p.roles {
            if pinned(&r.model) {
                e(format!("{}.model", join(&["profile", pname.as_str(), "roles", role.as_str()])));
            }
        }
    }
    v
}

/// The model of each `[role.<name>]`, and the pins (A§5.3, A-D22) of each `[role.<name>] model`, profile `overrides`
/// value and profile `roles.<name>.model`. A model id that the catalog does not hold is not an error.
/// Each profile's `claude_account` name (auth providers design A§5.5): `zygo_core::paths::valid_account_name`, and each
/// profile's `program` (SL§6.6): `zygo_core::statusline::check_program`.
fn roles(cfg: &Config, _: RepositoryLoadout) -> Vec<Violation> {
    let mut v = Vec::new();
    for (name, r) in &cfg.role {
        let path = format!("{}.model", join(&["role", name.as_str()]));
        if let Some(m) = pin_fault(cfg, &r.model) {
            v.push(error(path, m));
        }
    }
    for (pname, p) in &cfg.profile {
        for (role, value) in &p.overrides {
            if let Some(m) = pin_fault(cfg, value) {
                v.push(error(join(&["profile", pname.as_str(), "overrides", role.as_str()]), m));
            }
        }
        for (role, r) in &p.roles {
            if let Some(m) = pin_fault(cfg, &r.model) {
                v.push(error(format!("{}.model", join(&["profile", pname.as_str(), "roles", role.as_str()])), m));
            }
        }
        if p.claude_account.as_deref().is_some_and(|a| !zygo_core::paths::valid_account_name(a)) {
            v.push(error(format!("{}.claude_account", join(&["profile", pname.as_str()])), crate::profile::ACCOUNT_NAME.into()));
        }
        if let Some(Err(reason)) = p.program.as_deref().map(zygo_core::statusline::check_program) {
            v.push(error(format!("{}.program", join(&["profile", pname.as_str()])), reason.into()));
        }
        if p.learn_capture.as_ref().is_some_and(|val| !val.is_bool()) {
            v.push(error(format!("{}.learn_capture", join(&["profile", pname.as_str()])), "must be true or false".into()));
        }
        if p.auto_tmux.as_ref().is_some_and(|val| !val.is_bool()) {
            v.push(error(format!("{}.auto_tmux", join(&["profile", pname.as_str()])), BOOL_RULE.into()));
        }
    }
    v.extend(restore_terminal(cfg));
    v.extend(learn_capture_violations(cfg));
    if cfg.workspace.auto_tmux.as_ref().is_some_and(|val| !val.is_bool()) {
        v.push(error("workspace.auto_tmux".into(), BOOL_RULE.into()));
    }
    v.extend(transport_violations(cfg));
    v.extend(role_effort_violations(cfg));
    v
}

/// True when `v` was emitted by role-effort checking (used by `zygo config check` to avoid duplicating layer checks).
pub fn is_role_effort_violation(v: &Violation) -> bool {
    if !v.path.contains(".role_effort") {
        return false;
    }
    let base = v.message.split(" (").next().unwrap_or(&v.message);
    matches!(
        base,
        crate::role_effort::ROLE_EFFORT_TABLE_MESSAGE
            | crate::role_effort::ROLE_EFFORT_VALUE_MESSAGE
            | crate::role_effort::ROLE_EFFORT_UNKNOWN_ROLE_MESSAGE
    )
}

fn check_role_effort_value(out: &mut Vec<Violation>, base: String, value: Option<&toml::Value>, suffix: &str) {
    let Some(value) = value else { return };
    let Some(table) = value.as_table() else {
        out.push(error(base, format!("{}{suffix}", crate::role_effort::ROLE_EFFORT_TABLE_MESSAGE)));
        return;
    };
    for (role, entry) in table {
        let path = format!("{base}.{}", seg(role));
        if !zygo_core::role_effort::is_builtin_role(role) {
            out.push(error(path, format!("{}{suffix}", crate::role_effort::ROLE_EFFORT_UNKNOWN_ROLE_MESSAGE)));
        } else if crate::role_effort::parse_effort(entry).is_none() {
            out.push(error(path, format!("{}{suffix}", crate::role_effort::ROLE_EFFORT_VALUE_MESSAGE)));
        }
    }
}

fn role_effort_violations(cfg: &Config) -> Vec<Violation> {
    let mut out = Vec::new();
    check_role_effort_value(&mut out, "user.role_effort".into(), cfg.user.role_effort.as_ref(), "");
    for (name, profile) in &cfg.profile {
        check_role_effort_value(&mut out, format!("profile.{}.role_effort", seg(name)), profile.role_effort.as_ref(), "");
    }
    for (name, loadout) in &cfg.loadout {
        for (wi, window) in loadout.window.iter().enumerate() {
            for (pi, pane) in window.pane.iter().enumerate() {
                check_role_effort_value(
                    &mut out,
                    format!("loadout.{}.window[{wi}].pane[{pi}].role_effort", seg(name)),
                    pane.role_effort.as_ref(),
                    "",
                );
            }
        }
    }
    out
}

/// Check `role_effort` in each original local table (team, user), including values shadowed by a higher layer.
pub fn role_effort_layer_violations(merged: &crate::layers::Merged) -> Vec<Violation> {
    let mut out = Vec::new();
    for (layer, table) in merged.role_effort_layers() {
        let suffix = format!(" ({} config)", layer.name());
        check_role_effort_value(&mut out, "user.role_effort".into(), table.get("user").and_then(|v| v.get("role_effort")), &suffix);
        if let Some(profiles) = table.get("profile").and_then(toml::Value::as_table) {
            for (profile, value) in profiles {
                check_role_effort_value(&mut out, format!("profile.{}.role_effort", seg(profile)), value.get("role_effort"), &suffix);
            }
        }
        if let Some(loadouts) = table.get("loadout").and_then(toml::Value::as_table) {
            for (loadout, value) in loadouts {
                if let Some(windows) = value.get("window").and_then(toml::Value::as_array) {
                    for (wi, window) in windows.iter().enumerate() {
                        if let Some(panes) = window.get("pane").and_then(toml::Value::as_array) {
                            for (pi, pane) in panes.iter().enumerate() {
                                check_role_effort_value(
                                    &mut out,
                                    format!("loadout.{}.window[{wi}].pane[{pi}].role_effort", seg(loadout)),
                                    pane.get("role_effort"),
                                    &suffix,
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

const TRANSPORT_MESSAGE: &str = "must be proxy or local-only";

fn transport_violations(cfg: &Config) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut check_value = |path: String, value: &Option<toml::Value>| {
        if value.as_ref().is_some_and(|v| v.as_str().and_then(|s| s.parse::<zygo_core::Transport>().ok()).is_none()) {
            out.push(error(path, TRANSPORT_MESSAGE.into()));
        }
    };
    check_value("user.transport".into(), &cfg.user.transport);
    for (name, profile) in &cfg.profile {
        check_value(format!("profile.{}.transport", seg(name)), &profile.transport);
    }
    for (name, loadout) in &cfg.loadout {
        for (wi, window) in loadout.window.iter().enumerate() {
            for (pi, pane) in window.pane.iter().enumerate() {
                check_value(format!("loadout.{}.window[{wi}].pane[{pi}].transport", seg(name)), &pane.transport);
            }
        }
    }
    out
}

/// Check transport in each local table, including values hidden by a higher layer.
pub fn transport_layer_violations(merged: &crate::layers::Merged) -> Vec<Violation> {
    let mut out = Vec::new();
    for (name, table) in [("team", &merged.team_table), ("user", &merged.user_table)] {
        let mut record = |path: String, value: Option<&toml::Value>| {
            if value.is_some_and(|v| v.as_str().and_then(|s| s.parse::<zygo_core::Transport>().ok()).is_none()) {
                out.push(error(path, format!("{TRANSPORT_MESSAGE} ({name} config)")));
            }
        };
        record("user.transport".into(), table.get("user").and_then(|v| v.get("transport")));
        if let Some(profiles) = table.get("profile").and_then(toml::Value::as_table) {
            for (profile, value) in profiles {
                record(format!("profile.{}.transport", seg(profile)), value.get("transport"));
            }
        }
        if let Some(loadouts) = table.get("loadout").and_then(toml::Value::as_table) {
            for (loadout, value) in loadouts {
                if let Some(windows) = value.get("window").and_then(toml::Value::as_array) {
                    for (wi, window) in windows.iter().enumerate() {
                        if let Some(panes) = window.get("pane").and_then(toml::Value::as_array) {
                            for (pi, pane) in panes.iter().enumerate() {
                                record(format!("loadout.{}.window[{wi}].pane[{pi}].transport", seg(loadout)), pane.get("transport"));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

const BOOL_RULE: &str = "must be true or false";

/// True when `v` is a syntax violation for `auto_tmux` (replaced by `auto_tmux_layer_violations` in `zygo config check`).
pub fn is_auto_tmux_violation(v: &Violation) -> bool {
    v.path.ends_with(".auto_tmux") && v.message == BOOL_RULE
}

/// Each layer's own `auto_tmux` values, which a higher layer can hide in the merged config.
pub fn auto_tmux_layer_violations(merged: &crate::layers::Merged) -> Vec<Violation> {
    let mut out = Vec::new();
    for (layer, table) in merged.output_style_layers() {
        let mut record = |path: String, value: Option<&toml::Value>| {
            if value.is_some_and(|v| !v.is_bool()) {
                out.push(error(path, format!("{BOOL_RULE} ({} config)", layer.name())));
            }
        };
        record("workspace.auto_tmux".into(), table.get("workspace").and_then(|v| v.get("auto_tmux")));
        if let Some(profiles) = table.get("profile").and_then(toml::Value::as_table) {
            for (name, profile) in profiles {
                record(format!("profile.{}.auto_tmux", seg(name)), profile.get("auto_tmux"));
            }
        }
    }
    out
}

/// D5, D12: `[learn] capture` and `[[loadout.<name>.window.pane]] learn_capture` must be booleans.
fn learn_capture_violations(cfg: &Config) -> Vec<Violation> {
    let mut v = Vec::new();
    if cfg.learn.capture.as_ref().is_some_and(|val| !val.is_bool()) {
        v.push(error("learn.capture".into(), "must be true or false".into()));
    }
    for (name, l) in &cfg.loadout {
        let lp = join(&["loadout", name.as_str()]);
        for (wi, w) in l.window.iter().enumerate() {
            for (pi, p) in w.pane.iter().enumerate() {
                if p.learn_capture.as_ref().is_some_and(|val| !val.is_bool()) {
                    v.push(error(format!("{lp}.window[{wi}].pane[{pi}].learn_capture"), "must be true or false".into()));
                }
            }
        }
    }
    v
}

/// zygo-restore D11: `[restore] terminal` is one of [`TERMINALS`]. The message does not hold the value: it is user text.
fn restore_terminal(cfg: &Config) -> Option<Violation> {
    let t = cfg.restore.terminal.as_deref()?;
    (!TERMINALS.contains(&t)).then(|| error("restore.terminal".into(), format!("must be {}", or_list(TERMINALS))))
}

/// The fault of one model value `<model>` or `<model>@<provider>`: an empty part, an unknown provider, or a provider
/// with no route for a catalog model. A model id that the catalog does not hold goes to the provider as written.
fn pin_fault(cfg: &Config, value: &str) -> Option<String> {
    let r = pin::parse(value);
    if let Some(p) = &r.provider {
        if r.model.is_empty() {
            return Some(pin::EMPTY_MODEL.into());
        }
        if p.is_empty() {
            return Some(pin::EMPTY_PROVIDER.into());
        }
    }
    let p = r.provider?;
    if !cfg.provider.contains_key(&p) {
        return Some(format!("unknown provider {p:?} in the pin; define it as [provider.<name>]"));
    }
    let row = cfg.catalog.get(&r.model)?;
    if !row.route.iter().any(|x| x.provider == p) {
        return Some(format!("provider {p:?} has no route for model {:?}", r.model));
    }
    None
}

/// `[statusline]`. `style`: not used since the status line has two lines (status line design SL§6.2); a warning when
/// set. Then one error for each key with a bad value, path `statusline.<key>`, message the reason (SL-D6 rule 1).
fn statusline(cfg: &Config, _: RepositoryLoadout) -> Vec<Violation> {
    let mut v = Vec::new();
    if cfg.statusline.style.is_some() {
        v.push(Violation {
            severity: Severity::Warning,
            path: "statusline.style".into(),
            message: "not used; the status line has two lines (remove the key)".into(),
        });
    }
    for f in cfg.statusline.settings().1 {
        v.push(error(format!("statusline.{}", f.key), f.reason));
    }
    if let Err(f) = cfg.statusline.program_pick() {
        v.push(error(format!("statusline.{}", f.key), f.reason));
    }
    v
}

/// `[limits] max_members`.
fn limits_members(cfg: &Config, _: RepositoryLoadout) -> Vec<Violation> {
    let mut v = Vec::new();
    if !(1..=32).contains(&cfg.limits.max_members) {
        v.push(error("limits.max_members".into(), "must be 1-32".into()));
    }
    v
}

/// The `[mail]` table. It is not of the `mail` module (FM-D16): `[features] mail = false` does not stop it.
fn mail(cfg: &Config, _: RepositoryLoadout) -> Vec<Violation> {
    let mut v = Vec::new();
    let mut e = |path: String, message: String| v.push(error(path, message));
    for (key, text) in [("keep", &cfg.mail.keep), ("wake_gap", &cfg.mail.wake_gap)] {
        if parse_duration(text).is_none() {
            e(format!("mail.{key}"), "must be <n>s, <n>m, <n>h or <n>d".into());
        }
    }
    if cfg.mail.host.as_deref().is_some_and(|h| !valid_mail_host(h)) {
        e("mail.host".into(), MAIL_HOST_FORM.into());
    }
    if parse_sync_gap(&cfg.mail.sync_gap).is_none() {
        e("mail.sync_gap".into(), MAIL_SYNC_GAP_FORM.into());
    }
    let mut sync_without_host = false;
    for (name, ws) in &cfg.mail.workspace {
        let path = join(&["mail", "workspace", name.as_str()]);
        // The table key is a workspace name (workspaces design W§5); zygo-workspace depends on this crate, so the form
        // comes from `profile::valid_name`, the same `^[a-z0-9-]{1,32}$`.
        if !valid_name(name) {
            e(path.clone(), MAIL_WORKSPACE_NAME_FORM.into());
        }
        if ws.sync.as_deref().is_some_and(|b| !valid_sync_branch(b)) {
            e(format!("{path}.sync"), MAIL_SYNC_FORM.into());
        }
        if ws.host.as_deref().is_some_and(|h| !valid_mail_host(h)) {
            e(format!("{path}.host"), MAIL_HOST_FORM.into());
        }
        sync_without_host |= ws.sync.is_some() && ws.host.is_none();
    }
    if cfg.mail.host.is_none() && sync_without_host {
        e("mail.host".into(), MAIL_NO_HOST.into());
    }
    v
}

/// Each `[[schema_rule]]`.
fn schema_rules(cfg: &Config, _: RepositoryLoadout) -> Vec<Violation> {
    let mut v = Vec::new();
    let code_ok = regex::Regex::new("^[a-z0-9_]{1,64}$").expect("static pattern");
    for (i, r) in cfg.schema_rule.iter().enumerate() {
        let rp = format!("schema_rule[{i}]");
        if !code_ok.is_match(&r.code) {
            v.push(error(format!("{rp}.code"), "must be 1-64 of [a-z0-9_]".into()));
        }
        if r.limit == Some(0) {
            v.push(error(format!("{rp}.limit"), "must be > 0".into()));
        }
    }
    v
}

/// `[workspace]` and each `[loadout.<name>]`: [`loadout_violations`].
fn loadouts(cfg: &Config, repository: RepositoryLoadout) -> Vec<Violation> {
    loadout_violations(cfg, repository).into_iter().map(|(severity, path, message)| Violation { severity, path, message }).collect()
}

/// A warning for each flag of a provider that zygo does not know.
fn provider_flags(cfg: &Config, _: RepositoryLoadout) -> Vec<Violation> {
    let mut v = Vec::new();
    for (name, p) in &cfg.provider {
        for k in p.flags.other.keys() {
            let path = format!("{}.flags.{}", join(&["provider", name.as_str()]), seg(k));
            v.push(Violation { severity: Severity::Warning, path, message: "unknown flag".into() });
        }
    }
    v
}

/// The message of a client flag that is on for a client with no release source (K§6.5.4 "Release source").
const NO_RELEASE_SOURCE: &str = "this client has no release source";

/// `[plugins] output_style` and each `[profile.<name>] output_style` (plugin sources design PS§6.8): `"none"` is
/// valid; a value that is not a style name is an error; a style name of a marketplace that is not configured is a
/// warning. The value is user text: no message holds it. First, `plugins_exact` outside a profile (PH§6.9).
fn output_style(cfg: &Config, _: RepositoryLoadout) -> Vec<Violation> {
    let keys =
        [("plugins.output_style".to_string(), cfg.plugins.output_style.as_ref()), ("user.output_style".to_string(), cfg.user.output_style.as_ref())]
            .into_iter()
            .chain(cfg.profile.iter().map(|(name, p)| (format!("profile.{}.output_style", seg(name)), p.output_style.as_ref())));
    let mut v = plugins_exact_outside_profile(cfg);
    v.extend(work_size(cfg, RepositoryLoadout::NotAdded));
    v.extend(legacy_ids(cfg));
    for (path, value) in keys {
        let Some(value) = value else { continue };
        let Some(text) = value.as_str() else {
            v.push(error(path, format!("must be a style name: {FORM}")));
            continue;
        };
        if text == "none" {
            continue;
        }
        match StyleName::parse(text) {
            None => v.push(error(path, format!("must be a style name: {FORM}"))),
            Some(n) if !cfg.marketplaces.iter().any(|m| m.name == n.marketplace) => {
                v.push(Violation { severity: Severity::Warning, path, message: "unknown marketplace".into() })
            }
            Some(_) => {}
        }
    }
    for (name, loadout) in &cfg.loadout {
        for (wi, window) in loadout.window.iter().enumerate() {
            for (pi, pane) in window.pane.iter().enumerate() {
                if pane.output_style.as_ref().is_some_and(|v| !valid_output_style(v)) {
                    v.push(error(format!("loadout.{}.window[{wi}].pane[{pi}].output_style", seg(name)), format!("must be a style name: {FORM}")));
                }
            }
        }
    }
    if let Some(shaping) = cfg.plugin.get(crate::filters_file::SHAPING_PLUGIN)
        && let Err(msg) = crate::filters_file::validate_filters_table("plugin.zygo-shaping", shaping)
    {
        let clean = msg.strip_prefix("plugin.zygo-shaping: ").unwrap_or(&msg).to_string();
        v.push(error("plugin.zygo-shaping".into(), clean));
    }
    v
}

fn valid_output_style(value: &toml::Value) -> bool {
    value.as_str().is_some_and(|text| text == "none" || StyleName::parse(text).is_some())
}

/// True when `v` is a syntax violation for `output_style` (replaced by `output_style_layer_violations` in `zygo config check`).
pub fn is_output_style_syntax_violation(v: &Violation) -> bool {
    v.path.ends_with(".output_style") && v.message == format!("must be a style name: {FORM}")
}

/// True when `v` is a syntax violation for `work_size` (replaced by `work_size_layer_violations` in `zygo config check`).
pub fn is_work_size_syntax_violation(v: &Violation) -> bool {
    v.path.ends_with(".work_size") && v.message == "must be none or a qualified work size id"
}

fn work_size(cfg: &Config, _: RepositoryLoadout) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut record = |path: String, value: Option<&toml::Value>| {
        if value.is_some_and(|v| !v.as_str().is_some_and(crate::work_size::valid_selector)) {
            out.push(error(path, "must be none or a qualified work size id".into()));
        }
    };
    record("user.work_size".into(), cfg.user.work_size.as_ref());
    record("plugins.work_size".into(), cfg.plugins.work_size.as_ref());
    for (name, profile) in &cfg.profile {
        record(format!("profile.{}.work_size", seg(name)), profile.work_size.as_ref());
    }
    for (name, loadout) in &cfg.loadout {
        for (wi, window) in loadout.window.iter().enumerate() {
            for (pi, pane) in window.pane.iter().enumerate() {
                record(format!("loadout.{}.window[{wi}].pane[{pi}].work_size", seg(name)), pane.work_size.as_ref());
            }
        }
    }
    out
}

/// Check source values that can be hidden by a higher configuration layer.
pub fn output_style_layer_violations(merged: &crate::layers::Merged) -> Vec<Violation> {
    let mut out = Vec::new();
    for (layer, table) in merged.output_style_layers() {
        let mut record = |path: String, value: Option<&toml::Value>| {
            if value.is_some_and(|v| !valid_output_style(v)) {
                out.push(error(path, format!("must be a style name: {FORM} ({} config)", layer.name())));
            }
        };
        for section in ["plugins", "user"] {
            record(format!("{section}.output_style"), table.get(section).and_then(|v| v.get("output_style")));
        }
        if let Some(profiles) = table.get("profile").and_then(toml::Value::as_table) {
            for (name, profile) in profiles {
                record(format!("profile.{}.output_style", seg(name)), profile.get("output_style"));
            }
        }
        if let Some(loadouts) = table.get("loadout").and_then(toml::Value::as_table) {
            for (name, loadout) in loadouts {
                if let Some(windows) = loadout.get("window").and_then(toml::Value::as_array) {
                    for (wi, window) in windows.iter().enumerate() {
                        if let Some(panes) = window.get("pane").and_then(toml::Value::as_array) {
                            for (pi, pane) in panes.iter().enumerate() {
                                record(format!("loadout.{}.window[{wi}].pane[{pi}].output_style", seg(name)), pane.get("output_style"));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/// Check source values that can be hidden by a higher configuration layer.
pub fn work_size_layer_violations(merged: &crate::layers::Merged) -> Vec<Violation> {
    let mut out = Vec::new();
    for (layer, table) in merged.output_style_layers() {
        let mut record = |path: String, value: Option<&toml::Value>| {
            if value.is_some_and(|v| !v.as_str().is_some_and(crate::work_size::valid_selector)) {
                out.push(error(path, format!("must be none or a qualified work size id ({} config)", layer.name())));
            }
        };
        for section in ["plugins", "user"] {
            record(format!("{section}.work_size"), table.get(section).and_then(|v| v.get("work_size")));
        }
        if let Some(profiles) = table.get("profile").and_then(toml::Value::as_table) {
            for (name, profile) in profiles {
                record(format!("profile.{}.work_size", seg(name)), profile.get("work_size"));
            }
        }
        if let Some(loadouts) = table.get("loadout").and_then(toml::Value::as_table) {
            for (name, loadout) in loadouts {
                if let Some(windows) = loadout.get("window").and_then(toml::Value::as_array) {
                    for (wi, window) in windows.iter().enumerate() {
                        if let Some(panes) = window.get("pane").and_then(toml::Value::as_array) {
                            for (pi, pane) in panes.iter().enumerate() {
                                record(format!("loadout.{}.window[{wi}].pane[{pi}].work_size", seg(name)), pane.get("work_size"));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/// MK§6.8: one warning for each legacy plugin id (`act101:<moved plugin>`) that the merged config holds, with the new
/// id: `[plugins] enable`, `disable`, `output_style`, and each profile's `plugins` keys and `output_style`. The
/// user config has none after the one-time rewrite; a team or repository file can still have them.
fn legacy_ids(cfg: &Config) -> Vec<Violation> {
    use crate::legacy::{alias, is_legacy};
    let mut found: Vec<(String, &str)> = Vec::new();
    for (key, list) in [("enable", &cfg.plugins.enable), ("disable", &cfg.plugins.disable)] {
        found.extend(list.iter().enumerate().map(|(i, id)| (format!("plugins.{key}[{i}]"), id.as_str())));
    }
    found.extend(cfg.plugins.output_style.as_ref().and_then(toml::Value::as_str).map(|t| ("plugins.output_style".to_string(), t)));
    for (name, p) in &cfg.profile {
        found.extend(p.plugins.keys().map(|k| (format!("profile.{}.plugins.{}", seg(name), seg(k)), k.as_str())));
        found.extend(p.output_style.as_ref().and_then(toml::Value::as_str).map(|t| (format!("profile.{}.output_style", seg(name)), t)));
    }
    found
        .into_iter()
        .filter(|(_, id)| is_legacy(id))
        .map(|(path, id)| Violation { severity: Severity::Warning, path, message: format!("legacy plugin id; use {}", alias(id)) })
        .collect()
}

/// The message of a `plugins_exact` key outside a profile (plugin host design PH§6.9, D22).
pub const PLUGINS_EXACT_OUTSIDE_PROFILE: &str = "plugins_exact is a profile key; set it in [profile.<name>]";

/// An error for `plugins_exact` at the top level or in `[plugins]`: only a profile sets it (PH§6.9, D22).
fn plugins_exact_outside_profile(cfg: &Config) -> Vec<Violation> {
    [("plugins_exact", cfg.misplaced_plugins_exact), ("plugins.plugins_exact", cfg.plugins.misplaced_plugins_exact)]
        .into_iter()
        .filter(|(_, held)| held.is_some())
        .map(|(path, _)| error(path.into(), PLUGINS_EXACT_OUTSIDE_PROFILE.into()))
        .collect()
}

/// `[update.clients.<id>]` (K§6.5.4): an error for each client whose flag is on and that has no release source; a
/// warning for each key that is not a client id.
fn update_clients(cfg: &Config, _: RepositoryLoadout) -> Vec<Violation> {
    let mut v = Vec::new();
    for spec in Agent::ALL.iter().map(|a| a.spec()) {
        if spec.release_source.is_none() && crate::schema::announce_client_updates(cfg, spec) {
            v.push(error(format!("update.clients.{}.announce", seg(spec.id)), NO_RELEASE_SOURCE.into()));
        }
    }
    for id in cfg.update.clients.keys() {
        if id.parse::<Agent>().is_err() {
            v.push(Violation { severity: Severity::Warning, path: format!("update.clients.{}", seg(id)), message: "unknown client".into() });
        }
    }
    v
}

/// `[[redaction.pattern]]` and `[redaction.content]`.
fn redaction(cfg: &Config, _: RepositoryLoadout) -> Vec<Violation> {
    let mut v = Vec::new();
    for (i, p) in cfg.redaction.pattern.iter().enumerate() {
        if let Err(err) = regex::Regex::new(&p.pattern) {
            let path = format!("redaction.pattern[{i}].pattern");
            v.push(error(path, format!("does not compile: {}", regex_error(&p.pattern, &err))));
        }
    }
    let c = &cfg.redaction.content;
    if !(1..=64).contains(&c.replacement.len()) {
        v.push(error("redaction.content.replacement".into(), "must be 1-64 bytes".into()));
    }
    let word_ok = regex::Regex::new("^[a-z]{3,40}$").expect("static pattern");
    for (list, words) in [("allow", &c.allow), ("deny", &c.deny)] {
        for (i, _) in words.iter().enumerate().filter(|(_, w)| !word_ok.is_match(w)) {
            let path = format!("redaction.content.{list}[{i}]");
            v.push(error(path, "must be 3-40 lower-case letters".into()));
        }
    }
    for (i, _) in c.allow.iter().enumerate().filter(|(_, w)| c.deny.contains(w)) {
        v.push(error(format!("redaction.content.allow[{i}]"), "is also in redaction.content.deny".into()));
    }
    v
}

/// The structural rules of `[workspace]` and `[loadout.<name>]` (workspaces design W§11). The rules that need the
/// launch-argument filter or the compact-window parser are not here: this crate depends on neither (AU103).
/// `job` only on an agent pane (a client id) and a refused `job` takes no orchestrator slot (R§9.1).
/// `default_loadout = "repository"` with no user table follows `repository` (R§10 `zygo config check` row, FX-29).
fn loadout_violations(cfg: &Config, repository: RepositoryLoadout) -> Vec<(Severity, String, String)> {
    let quoted = |kinds: &[&str]| kinds.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>();
    let only_with = |f: fn(&zygo_core::ClientSpec) -> bool| format!("only with kind = {}", or_list(&quoted(&kinds_where(f))));
    let config_dir_only = only_with(takes_config_dir);
    let pool_only = only_with(takes_pool);
    let agent_only = only_with(|_| true);
    let mut v = Vec::new();
    let default = cfg.workspace.default_loadout.as_str();
    if default != BUILTIN_LOADOUT && !cfg.loadout.contains_key(default) {
        let path = "workspace.default_loadout".to_string();
        match repository {
            RepositoryLoadout::Added if default == REPOSITORY_LOADOUT => {}
            RepositoryLoadout::NotRead if default == REPOSITORY_LOADOUT => {
                v.push((Severity::Warning, path, REPOSITORY_NOT_READ.into()));
            }
            _ => v.push((Severity::Error, path, "unknown loadout".into())),
        }
    }
    if cfg.workspace.pool.as_deref().is_some_and(|p| !absolute_after_tilde(p)) {
        v.push((Severity::Error, "workspace.pool".into(), "must be absolute after ~ expansion".into()));
    }
    for (name, l) in &cfg.loadout {
        let lp = join(&["loadout", name.as_str()]);
        if l.slice.as_deref().is_some_and(|s| !valid_slice(s)) {
            v.push((Severity::Error, format!("{lp}.slice"), SLICE_RULE.into()));
        }
        if l.window.is_empty() {
            v.push((Severity::Error, lp.clone(), "must have at least one window".into()));
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut orchestrator = false;
        for (wi, w) in l.window.iter().enumerate() {
            let wp = format!("{lp}.window[{wi}]");
            if w.pane.is_empty() {
                v.push((Severity::Error, wp.clone(), "must have at least one pane".into()));
            }
            for (pi, p) in w.pane.iter().enumerate() {
                let pp = format!("{wp}.pane[{pi}]");
                let spec = p.kind.parse::<zygo_core::Agent>().ok().map(zygo_core::Agent::spec);
                let agent = spec.is_some();
                if !LOADOUT_KINDS.contains(&p.kind.as_str()) {
                    v.push((Severity::Error, format!("{pp}.kind"), format!("must be {}", or_list(&quoted(&LOADOUT_KINDS)))));
                }
                if p.old_passthrough.is_some() {
                    v.push((Severity::Error, format!("{pp}.passthrough"), PASSTHROUGH_REMOVED.into()));
                }
                if p.config_dir.is_some() && !spec.is_some_and(takes_config_dir) {
                    v.push((Severity::Error, format!("{pp}.config_dir"), config_dir_only.clone()));
                }
                if let Some(job) = p.job.as_deref() {
                    if !agent {
                        v.push((Severity::Error, format!("{pp}.job"), agent_only.clone()));
                    } else if !JOBS.contains(&job) {
                        let [orch, worker] = JOBS;
                        v.push((Severity::Error, format!("{pp}.job"), format!("must be \"{orch}\" or \"{worker}\"")));
                    } else if job == "orchestrator" {
                        if orchestrator {
                            v.push((Severity::Error, format!("{pp}.job"), "only one orchestrator per loadout".into()));
                        }
                        orchestrator = true;
                    }
                }
                if p.pool && !spec.is_some_and(takes_pool) {
                    v.push((Severity::Error, format!("{pp}.pool"), pool_only.clone()));
                }
                if p.pool && p.config_dir.is_some() {
                    v.push((Severity::Error, format!("{pp}.pool"), "not with config_dir".into()));
                }
                if p.kind.parse::<zygo_core::Agent>().ok().is_some_and(|a| a.spec().explicit_profile_proxy) {
                    if p.server.is_some() {
                        v.push((Severity::Error, format!("{pp}.server"), "not with kind = \"agy\"; agy uses the local proxy only".into()));
                    }
                    if p.transport.as_ref().and_then(toml::Value::as_str).and_then(|s| s.parse::<zygo_core::Transport>().ok())
                        == Some(zygo_core::Transport::Proxy)
                        && p.profile.as_deref().is_none_or(|name| name.is_empty() || name == "none")
                    {
                        v.push((
                            Severity::Error,
                            format!("{pp}.transport"),
                            "agy uses the proxy only with a profile; set profile or remove transport".into(),
                        ));
                    }
                }
                if p.profile.as_ref().is_some_and(|name| !cfg.profile.contains_key(name)) {
                    v.push((Severity::Warning, format!("{pp}.profile"), "unknown profile".into()));
                }
                // M§6; the message never echoes the name (it is user text)
                if let Some(n) = &p.name {
                    // a shell pane has no member record (W AU53): its name has no effect
                    let msg = if p.kind == "shell" {
                        Some(agent_only.as_str())
                    } else if reserved_member_name(n) {
                        Some("is reserved")
                    } else if !valid_member_name(n) {
                        Some("must be 1-32 of [a-z0-9-], starting with a letter")
                    } else if !seen.insert(n) {
                        Some("is used by another pane in the loadout")
                    } else {
                        None
                    };
                    if let Some(msg) = msg {
                        v.push((Severity::Error, format!("{pp}.name"), msg.into()));
                    }
                }
            }
        }
    }
    v
}

/// `[workspace] pool` is absolute once `~` and `~/` expand to the home directory, as `--config-dir` expands them (R§9.5).
/// It reads the text only: no home lookup, no file access.
fn absolute_after_tilde(p: &str) -> bool {
    p == "~" || p.starts_with("~/") || std::path::Path::new(p).is_absolute()
}

/// Why `pattern` does not compile, from the parser's error kind and position; `regex::Error`'s text quotes the
/// pattern, which can hold a literal secret (C3).
pub(crate) fn regex_error(pattern: &str, e: &regex::Error) -> String {
    if let regex::Error::CompiledTooBig(limit) = e {
        return format!("compiled size exceeds the limit of {limit} bytes");
    }
    let (kind, at) = match regex_syntax::Parser::new().parse(pattern) {
        Err(regex_syntax::Error::Parse(p)) => (p.kind().to_string(), p.span().start),
        Err(regex_syntax::Error::Translate(t)) => (t.kind().to_string(), t.span().start),
        _ => return "syntax error".into(),
    };
    format!("{kind} at pattern line {}, column {}", at.line, at.column)
}

/// Validates user `filters.toml` (sibling of `config_file`), when present.
pub fn check_filters_file(config_file: &std::path::Path) -> Vec<Violation> {
    let path = crate::filters_file::user_filters_path(config_file);
    match std::fs::read_to_string(&path) {
        Ok(text) => match crate::filters_file::validate_filters_toml(crate::filters_file::FILTERS_FILE, &text) {
            Ok(_) => Vec::new(),
            Err(msg) => {
                let clean = msg.strip_prefix("filters.toml: ").unwrap_or(&msg).to_string();
                vec![error(crate::filters_file::FILTERS_FILE.into(), clean)]
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => vec![error(crate::filters_file::FILTERS_FILE.into(), format!("could not read: {}", zygo_core::esc(&e.to_string())))],
    }
}
