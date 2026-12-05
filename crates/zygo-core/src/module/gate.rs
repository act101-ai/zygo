//! The gate of the host (HC§6.3): `Toggles`, the one owner of a toggle value in a process, and `HostCtx`, which gives
//! `supported`, `active` and `listed` of a contribution.

use std::cell::OnceCell;

use super::{declared, declared_gates, Clients, Contribution, Gate, Listed, Module, Need, Toggle, ToggleKey, ViewUse, PLUGIN_TOGGLES};
use crate::overrides::Overrides;
use crate::session_view::SessionView;
use crate::Agent;

/// The toggle values of one process (HC§6.3). Each source is read at its first use and at most one time; a source
/// that the rule of `on` does not reach is not read. `new` reads no source. The view and override values are read by
/// key through `SessionView::toggle` and `Overrides::toggle` (FM§6.3).
pub struct Toggles<'a> {
    config: &'a dyn Fn(&str) -> Option<bool>,
    view: &'a dyn Fn() -> Option<&'a SessionView>,
    overrides: &'a dyn Fn() -> Option<&'a Overrides>,
    view_value: OnceCell<Option<&'a SessionView>>,
    overrides_value: OnceCell<Option<&'a Overrides>>,
    config_values: [OnceCell<Option<bool>>; Module::COUNT],
    plugin_config_values: [OnceCell<Option<bool>>; PLUGIN_TOGGLES.len()],
}

impl<'a> Toggles<'a> {
    /// The toggles of the three sources: `config` gives the value of a `[features]` key of the merged config, `view`
    /// the session view (none: no view, or a view that cannot be read), `overrides` the session overrides.
    pub fn new(
        config: &'a dyn Fn(&str) -> Option<bool>,
        view: &'a dyn Fn() -> Option<&'a SessionView>,
        overrides: &'a dyn Fn() -> Option<&'a Overrides>,
    ) -> Toggles<'a> {
        Toggles {
            config,
            view,
            overrides,
            view_value: OnceCell::new(),
            overrides_value: OnceCell::new(),
            config_values: std::array::from_fn(|_| OnceCell::new()),
            plugin_config_values: std::array::from_fn(|_| OnceCell::new()),
        }
    }

    /// The module is on. An `Always` module is on. For a key, the first value that exists: (1) the override value,
    /// when `session` is true; (2) the view value, when `view` is `Replaces` or `Both` (with `Both`, a view value of
    /// true gives on only when the config value exists and is true); (3) the config value; (4) `default`.
    pub fn on(&self, module: Module) -> bool {
        match module.spec().toggle {
            Toggle::Always => true,
            Toggle::Key(k) => self.key_rule(&k, &self.config_values[module.index()]),
        }
    }

    /// The value of the `[features]` key `key` by the rule of [`Toggles::on`]: for the key of a module of
    /// `Module::ALL`, `on` of that module; for a key of `PLUGIN_TOGGLES` (a module that moved into a plugin, PH§6.13),
    /// the same rule over its `ToggleKey`. `None` for any other key.
    pub fn key_on(&self, key: &str) -> Option<bool> {
        if let Some(m) = Module::ALL.into_iter().find(|m| matches!(m.spec().toggle, Toggle::Key(k) if k.key == key)) {
            return Some(self.on(m));
        }
        let i = PLUGIN_TOGGLES.iter().position(|k| k.key == key)?;
        Some(self.key_rule(&PLUGIN_TOGGLES[i], &self.plugin_config_values[i]))
    }

    /// The rule of `on` for the key `k`; `cell` holds its config value, read at the first use.
    fn key_rule(&self, k: &ToggleKey, cell: &OnceCell<Option<bool>>) -> bool {
        let config = || *cell.get_or_init(|| (self.config)(k.key));
        if k.session {
            if let Some(v) = self.overrides().and_then(|o| o.toggle(k.key)) {
                return v;
            }
        }
        if k.view != ViewUse::No {
            if let Some(v) = self.view().and_then(|view| view.toggle(k.key)) {
                return match k.view {
                    ViewUse::Both => v && config() == Some(true),
                    ViewUse::Replaces | ViewUse::No => v,
                };
            }
        }
        config().unwrap_or(k.default)
    }

    /// The session view, read at the first call.
    pub(super) fn view(&self) -> Option<&'a SessionView> {
        *self.view_value.get_or_init(|| (self.view)())
    }

    /// The session overrides, read at the first call.
    fn overrides(&self) -> Option<&'a Overrides> {
        *self.overrides_value.get_or_init(|| (self.overrides)())
    }
}

/// The gate of one process (HC§6.3): the client, the session folder fact and the toggles. The session view is the one
/// that the view source of the toggles gives, read one time. `new` reads nothing.
pub struct HostCtx<'a> {
    agent: Agent,
    session_dir: bool,
    toggles: Toggles<'a>,
}

impl<'a> HostCtx<'a> {
    /// The gate of `agent`; `session_dir`: the process has a session folder.
    pub fn new(agent: Agent, session_dir: bool, toggles: Toggles<'a>) -> HostCtx<'a> {
        HostCtx { agent, session_dir, toggles }
    }

    /// The client.
    pub fn agent(&self) -> Agent {
        self.agent
    }

    /// The toggles.
    pub fn toggles(&self) -> &Toggles<'a> {
        &self.toggles
    }

    /// The gate of `module` and `gate` (the gate of the declaration) accepts the launch: for each of the two gates, in
    /// this order, `clients` accepts the descriptor of the client and each `Need` is present, in the order of `needs`.
    /// The check stops at the first fail, so a later fact is not read.
    pub fn supported(&self, module: Module, gate: &Gate) -> bool {
        self.supported_with(&module.spec().gate, gate)
    }

    /// `supported`, the module is on in the toggles, and each entry of `also` (of the two gates) is on: a module id of
    /// `Module::ALL` by `on`, a key of `PLUGIN_TOGGLES` (a module that moved into a plugin, PH§6.13) by `key_on`. The
    /// toggles are read only when `supported` is true. Any other `also` entry gives false.
    pub fn active(&self, module: Module, gate: &Gate) -> bool {
        self.active_with_module_gate(module, &module.spec().gate, gate)
    }

    /// `active` with `module_gate` in place of the gate of the descriptor of `module`. A test entry: no descriptor has
    /// an `also` in its module gate (D30).
    #[doc(hidden)]
    pub fn active_with_module_gate(&self, module: Module, module_gate: &Gate, gate: &Gate) -> bool {
        self.supported_with(module_gate, gate)
            && self.toggles.on(module)
            && module_gate.also.iter().chain(gate.also).all(|id| match Module::from_id(id) {
                Some(m) => self.toggles.on(m),
                None => PLUGIN_TOGGLES.iter().any(|k| k.key == *id) && self.toggles.key_on(id) == Some(true),
            })
    }

    /// `active`, or `listed` of `gate` (the gate of the declaration; the `listed` of the module gate is not read) is
    /// `WhenSupported` and `supported`.
    pub fn listed(&self, module: Module, gate: &Gate) -> bool {
        self.active(module, gate) || (gate.listed == Listed::WhenSupported && self.supported(module, gate))
    }

    /// The declared names of `kind` that the gate accepts, with the gate of the module and the gate of the declaration,
    /// in `declared` order. The rule of each kind (HC§6.3, HC-D20):
    ///
    /// - `Tool`, `Hook`: `listed`.
    /// - `Segment`, `Sentence`, `Guard`, `DoctorCheck`, `ConfigCheck`: `active`.
    /// - `Verb`: not gated; each declared verb, with no toggle read.
    /// - `Metric`: not gated (a metric has no gate); each declared metric.
    pub fn listed_names(&self, kind: Contribution) -> Vec<&'static str> {
        match rule(kind) {
            Rule::Each => declared(kind),
            r => self.select(r, declared_gates(kind).into_iter()),
        }
    }

    /// The names of `decls` that `rule` accepts, in their order.
    fn select<'g>(&self, rule: Rule, decls: impl Iterator<Item = (Module, &'static str, &'g Gate)>) -> Vec<&'static str> {
        decls
            .filter(|(m, _, g)| match rule {
                Rule::Each => true,
                Rule::Listed => self.listed(*m, g),
                Rule::Active => self.active(*m, g),
            })
            .map(|(_, n, _)| n)
            .collect()
    }

    /// `supported` of the two gates.
    fn supported_with(&self, module_gate: &Gate, gate: &Gate) -> bool {
        [module_gate, gate].into_iter().all(|g| self.accepts(g))
    }

    /// `clients` of `gate` accepts the client, then each `Need` is present, in order.
    fn accepts(&self, gate: &Gate) -> bool {
        let clients = match gate.clients {
            Clients::All => true,
            Clients::Fact(f) => f(self.agent.spec()),
        };
        clients && gate.needs.iter().all(|n| self.has(*n))
    }

    /// The fact `need` is present.
    fn has(&self, need: Need) -> bool {
        let view = || self.toggles.view();
        let member = || view().and_then(|v| v.workspace.as_ref()).map(|w| &w.member);
        match need {
            Need::SessionDir => self.session_dir,
            Need::View => view().is_some(),
            Need::Member => member().is_some(),
            Need::PaneMember => member().is_some_and(|m| !m.direct),
            Need::Lead => view().is_some_and(|v| v.effective_role.as_deref() == Some(v.main_role.as_str())),
        }
    }
}

/// How `listed_names` applies the gate to a declaration of a kind (HC§6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// Not gated: each declared name.
    Each,
    /// `listed`.
    Listed,
    /// `active`.
    Active,
}

/// The rule of `kind`; the exhaustive match makes a new kind name its rule.
const fn rule(kind: Contribution) -> Rule {
    match kind {
        Contribution::Tool | Contribution::Hook => Rule::Listed,
        Contribution::Segment | Contribution::Sentence | Contribution::Guard | Contribution::DoctorCheck | Contribution::ConfigCheck => Rule::Active,
        Contribution::Verb | Contribution::Metric => Rule::Each,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule of each kind (HC§6.3, the table of where the host applies the gate), by a match of its own.
    fn spec_rule(kind: Contribution) -> Rule {
        match kind {
            Contribution::Tool | Contribution::Hook => Rule::Listed,
            Contribution::Segment | Contribution::Sentence | Contribution::Guard | Contribution::DoctorCheck | Contribution::ConfigCheck => {
                Rule::Active
            }
            Contribution::Verb | Contribution::Metric => Rule::Each,
        }
    }

    /// No descriptor declares a segment, a sentence, a guard or a check, so a planted declaration shows the rule: a
    /// `WhenSupported` declaration of `results` with `results` off is in the names of a `Listed` kind only, and an
    /// open declaration with `results` on is in the names of each kind.
    #[test]
    fn hostgate_names_of_each_kind_follow_its_rule() {
        let open = Gate { clients: super::super::Clients::All, needs: &[], also: &[], listed: Listed::WhenActive };
        let when_supported = Gate { listed: Listed::WhenSupported, ..open };
        let results: Module = "results".parse().unwrap();
        let decls = [(results, "a", &when_supported), (results, "b", &open)];
        for on in [false, true] {
            let config = move |k: &str| (k == "results").then_some(on);
            let view = || None;
            let overrides = || None;
            let ctx = HostCtx::new(crate::Agent::DEFAULT, true, Toggles::new(&config, &view, &overrides));
            for kind in super::super::KINDS {
                assert_eq!(rule(kind), spec_rule(kind), "{kind:?}");
                let got = match rule(kind) {
                    Rule::Each => continue,
                    r => ctx.select(r, decls.iter().copied()),
                };
                let want: &[&str] = match (spec_rule(kind), on) {
                    (_, true) => &["a", "b"],
                    (Rule::Listed, false) => &["a"],
                    _ => &[],
                };
                assert_eq!(got, want, "{kind:?}, results {on}");
            }
        }
    }
}
