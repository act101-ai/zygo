//! The gate of the host (host contract design HC§6.3): `Toggles` (acceptance item 9) and `HostCtx` (item 10).

use std::cell::Cell;

use zygo_core::module::{declared, gate_of, Clients, Contribution, Gate, HostCtx, Listed, Module, Need, Toggle, Toggles, ViewUse};
use zygo_core::overrides::Overrides;
use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
use zygo_core::{Agent, ClientSpec};

/// The module whose id is `id`.
fn m(id: &str) -> Module {
    id.parse().unwrap()
}

/// The three sources of a `Toggles`, each with a count of its reads.
#[derive(Default)]
struct Src {
    /// The config values by key; a key that is not here gives `None`.
    config: Vec<(&'static str, bool)>,
    view: Option<SessionView>,
    overrides: Option<Overrides>,
    config_reads: Cell<usize>,
    view_reads: Cell<usize>,
    override_reads: Cell<usize>,
}

impl Src {
    /// Gives `f` a `Toggles` that reads the sources of `self` and counts each read.
    fn run<R>(&self, f: impl FnOnce(Toggles<'_>) -> R) -> R {
        let config = |k: &str| {
            self.config_reads.set(self.config_reads.get() + 1);
            self.config.iter().find(|(x, _)| *x == k).map(|(_, v)| *v)
        };
        let view = || {
            self.view_reads.set(self.view_reads.get() + 1);
            self.view.as_ref()
        };
        let overrides = || {
            self.override_reads.set(self.override_reads.get() + 1);
            self.overrides.as_ref()
        };
        f(Toggles::new(&config, &view, &overrides))
    }

    /// `on` of `module` with a new `Toggles`; for a key of a module that moved into a plugin (`PLUGIN_TOGGLES`,
    /// PH-16), `key_on` of the key.
    fn on(&self, module: &str) -> bool {
        match module.parse::<Module>() {
            Ok(m) => self.run(|t| t.on(m)),
            Err(_) => self.run(|t| t.key_on(module)).unwrap_or_else(|| panic!("{module} is no module and no toggle key")),
        }
    }

    /// Gives `f` a `HostCtx` of `agent` over the sources of `self`.
    fn ctx<R>(&self, agent: Agent, session_dir: bool, f: impl FnOnce(&HostCtx<'_>) -> R) -> R {
        self.run(|t| f(&HostCtx::new(agent, session_dir, t)))
    }

    /// The reads of the config, the view and the overrides.
    fn reads(&self) -> [usize; 3] {
        [self.config_reads.get(), self.view_reads.get(), self.override_reads.get()]
    }
}

/// A view whose four toggle copies are each `value`.
fn view_all(value: bool) -> SessionView {
    SessionView { results: value, work_units: value, compact_tool: value, mail: value, ..Default::default() }
}

/// A view where the copy of `key` is `value` and the other three copies are `!value`.
fn view_only(key: &str, value: bool) -> SessionView {
    let mut v = view_all(!value);
    match key {
        "results" => v.results = value,
        "work_units" => v.work_units = value,
        "compact_tool" => v.compact_tool = value,
        "mail" => v.mail = value,
        other => panic!("the view holds no copy of {other}"),
    }
    v
}

#[test]
fn hostgate_toggles_override_alone() {
    for value in [true, false] {
        let s = Src { overrides: Some(Overrides { results: Some(value), work_units: Some(value), ..Default::default() }), ..Default::default() };
        assert_eq!(s.on("results"), value);
        assert_eq!(s.on("work_units"), value);
    }
}

#[test]
fn hostgate_toggles_view_alone() {
    for value in [true, false] {
        let s = Src { view: Some(view_all(value)), ..Default::default() };
        assert_eq!(s.on("results"), value);
        assert_eq!(s.on("work_units"), value);
        assert_eq!(s.on("compact_tool"), value);
        assert_eq!(s.reads()[0], 0, "a `Replaces` view value is not combined with the config");
    }
}

#[test]
fn hostgate_toggles_config_alone() {
    for value in [true, false] {
        let config = vec![("results", value), ("work_units", value), ("compact_tool", value), ("workspace_tool", value), ("mail", value)];
        let s = Src { config, ..Default::default() };
        for id in ["results", "work_units", "compact_tool", "workspace_tool", "mail"] {
            assert_eq!(s.on(id), value, "{id}");
        }
    }
}

#[test]
fn hostgate_toggles_view_over_config() {
    for value in [true, false] {
        let s = Src { config: vec![("results", !value), ("compact_tool", !value)], view: Some(view_all(value)), ..Default::default() };
        assert_eq!(s.on("results"), value);
        assert_eq!(s.on("compact_tool"), value);
    }
}

#[test]
fn hostgate_toggles_override_over_view() {
    for value in [true, false] {
        let s = Src {
            config: vec![("results", !value), ("work_units", !value)],
            view: Some(view_all(!value)),
            overrides: Some(Overrides { results: Some(value), work_units: Some(value), ..Default::default() }),
            ..Default::default()
        };
        assert_eq!(s.on("results"), value);
        assert_eq!(s.on("work_units"), value);
        assert_eq!(s.reads()[..2], [0, 0], "the override decides, so the view and the config are not read");
    }
}

#[test]
fn hostgate_toggles_view_use_no_ignores_the_view() {
    // PH-23: the key of the plugin `zygo-workspace` (`PLUGIN_TOGGLES`).
    let k = zygo_core::module::toggle_key("workspace_tool").expect("workspace_tool has a key");
    assert_eq!(k.view, ViewUse::No);
    for value in [true, false] {
        let s = Src { config: vec![("workspace_tool", value)], view: Some(view_all(!value)), ..Default::default() };
        assert_eq!(s.on("workspace_tool"), value);
        assert_eq!(s.reads()[1], 0, "the view is not read");
    }
}

#[test]
fn hostgate_toggles_both_needs_config_and_view() {
    // PH-21: `mail` is the key of the plugin `zygo-mail` (D21), no longer of a module.
    let k = zygo_core::module::toggle_key("mail").expect("mail has a key");
    assert_eq!(k.view, ViewUse::Both);
    // (view value, config value, on)
    let cases = [
        (Some(true), None, false),
        (Some(true), Some(false), false),
        (Some(true), Some(true), true),
        (Some(false), Some(true), false),
        (None, Some(true), true),
        (None, Some(false), false),
    ];
    for (view, config, want) in cases {
        let s = Src { config: config.map(|c| vec![("mail", c)]).unwrap_or_default(), view: view.map(view_all), ..Default::default() };
        assert_eq!(s.on("mail"), want, "view {view:?}, config {config:?}");
    }
}

#[test]
fn hostgate_toggles_session_false_ignores_the_override() {
    for id in ["compact_tool", "mail"] {
        let k = zygo_core::module::toggle_key(id).unwrap_or_else(|| panic!("{id} has a key"));
        assert!(!k.session, "{id}");
        for value in [true, false] {
            let s = Src {
                config: vec![(id, true)],
                view: Some(view_all(value)),
                overrides: Some(Overrides { results: Some(!value), work_units: Some(!value), ..Default::default() }),
                ..Default::default()
            };
            assert_eq!(s.on(id), value, "{id}");
            assert_eq!(s.reads()[2], 0, "{id}: the overrides are not read");
        }
    }
}

#[test]
fn hostgate_toggles_no_source_gives_default() {
    let mut keys = 0;
    for k in zygo_core::module::toggle_keys() {
        keys += 1;
        let s = Src::default();
        assert_eq!(s.on(k.key), k.default, "{}", k.key);
        let s = Src { view: Some(view_all(!k.default)), ..Default::default() };
        if k.view == ViewUse::No {
            assert_eq!(s.on(k.key), k.default, "{}: a view with no copy", k.key);
        }
    }
    assert_eq!(keys, 5);
    // A key of no module and no plugin toggle has no value.
    assert_eq!(Src::default().run(|t| t.key_on("nope")), None);
}

#[test]
fn hostgate_toggles_always_is_on() {
    let base = m("base");
    assert_eq!(base.spec().toggle, Toggle::Always);
    let s = Src {
        view: Some(view_all(false)),
        overrides: Some(Overrides { results: Some(false), work_units: Some(false), ..Default::default() }),
        ..Default::default()
    };
    assert!(s.on("base"));
    assert_eq!(s.reads(), [0, 0, 0]);
}

#[test]
fn hostgate_toggles_unreached_source_is_not_read() {
    let s = Src {
        config: vec![("results", true), ("workspace_tool", true)],
        view: Some(view_all(true)),
        overrides: Some(Overrides { results: Some(false), ..Default::default() }),
        ..Default::default()
    };
    s.run(|_| {});
    assert_eq!(s.reads(), [0, 0, 0], "`new` reads no source");
    s.run(|t| {
        assert!(!t.on(m("results")));
        assert_eq!(s.reads(), [0, 0, 1], "the override decides: the view and the config are not read");
        assert!(!t.on(m("results")));
        assert_eq!(t.key_on("work_units"), Some(true));
        assert_eq!(s.reads(), [0, 1, 1], "each source is read at most one time");
        assert_eq!(t.key_on("workspace_tool"), Some(true));
        assert_eq!(t.key_on("workspace_tool"), Some(true));
        assert_eq!(t.key_on("work_units"), Some(true));
        assert_eq!(s.reads(), [1, 1, 1], "each source is read at most one time");
    });
}

#[test]
fn hostgate_toggles_view_key_of_each_module() {
    // Each `[features]` key with a view copy: of a module (`t.on`) or of a plugin of the default set (`t.key_on`,
    // PH-16, PH-21).
    let mut keys = 0;
    for k in zygo_core::module::toggle_keys() {
        if k.view == ViewUse::No {
            continue;
        }
        keys += 1;
        for value in [true, false] {
            // With `Both`, the config must be on for a view value of true to give on; with `Replaces`, a config of
            // `!value` proves that the view value decides.
            let config = if k.view == ViewUse::Both { true } else { !value };
            let s = Src { config: vec![(k.key, config)], view: Some(view_only(k.key, value)), ..Default::default() };
            assert_eq!(s.on(k.key), value, "{}: view copy {value}", k.key);
        }
    }
    assert_eq!(keys, 4);
    assert!(Module::ALL.iter().all(|m| !matches!(m.spec().toggle, Toggle::Key(k) if k.key == "mail" || k.key == "compact_tool")));
}

/// The client whose id is `id`.
fn agent(id: &str) -> Agent {
    id.parse().unwrap()
}

/// Each `[features]` key on.
const ALL_ON: [(&str, bool); 5] = [("results", true), ("work_units", true), ("compact_tool", true), ("workspace_tool", true), ("mail", true)];

/// A view with each copy on, the main role `lead` as the effective role, and a workspace marker (`direct` or a pane).
fn member_view(direct: bool) -> SessionView {
    SessionView {
        main_role: "lead".into(),
        effective_role: Some("lead".into()),
        workspace: Some(ViewWorkspace {
            member: Member { ws_id: "0123456789abcdef".into(), pane: "p1".into(), direct, ..Default::default() },
            ..Default::default()
        }),
        ..view_all(true)
    }
}

/// A gate with `clients` and `needs`, no `also`, listed when active.
const fn gate(clients: Clients, needs: &'static [Need]) -> Gate {
    Gate { clients, needs, also: &[], listed: Listed::WhenActive }
}

/// The open gate.
const OPEN: Gate = gate(Clients::All, &[]);

/// A client fact that no client has.
fn never(_: &ClientSpec) -> bool {
    false
}

/// Each `Need`, each at the index of `at`.
static NEEDS: [Need; 5] = [Need::SessionDir, Need::View, Need::Member, Need::PaneMember, Need::Lead];

/// The index of `n` in `NEEDS`; the exhaustive match makes a new variant name its place.
fn at(n: Need) -> usize {
    match n {
        Need::SessionDir => 0,
        Need::View => 1,
        Need::Member => 2,
        Need::PaneMember => 3,
        Need::Lead => 4,
    }
}

#[test]
fn hostgate_needs_are_each_present_and_absent() {
    let cc = agent("claude-code");
    for (i, need) in NEEDS.iter().enumerate() {
        assert_eq!(at(*need), i, "{need:?}");
        let g = gate(Clients::All, std::slice::from_ref(&NEEDS[i]));
        // Each need is present: a session folder and a pane member that is the lead.
        let present = Src { view: Some(member_view(false)), ..Default::default() };
        assert!(present.ctx(cc, true, |c| c.supported(m("base"), &g)), "{need:?} present");
        // Only this need is absent.
        let (absent, session_dir) = match need {
            Need::SessionDir => (Some(member_view(false)), false),
            Need::View => (None, true),
            Need::Member => (Some(SessionView { workspace: None, ..member_view(false) }), true),
            Need::PaneMember => (Some(member_view(true)), true),
            Need::Lead => (Some(SessionView { effective_role: None, ..member_view(false) }), true),
        };
        let absent = Src { view: absent, ..Default::default() };
        assert!(!absent.ctx(cc, session_dir, |c| c.supported(m("base"), &g)), "{need:?} absent");
    }
    // A view with no workspace marker: no member, so no pane member.
    let pane = gate(Clients::All, &[Need::PaneMember]);
    let no_member = Src { view: Some(SessionView { workspace: None, ..member_view(false) }), ..Default::default() };
    assert!(!no_member.ctx(cc, true, |c| c.supported(m("base"), &pane)), "PaneMember absent with no marker");
}

#[test]
fn hostgate_session_dir_need() {
    let results = m("results");
    let tool = results.spec().tools[0].gate;
    assert_eq!(tool.needs, &[Need::SessionDir]);
    let s = Src { config: ALL_ON.to_vec(), ..Default::default() };
    for a in Agent::ALL {
        assert!(s.ctx(a, true, |c| c.supported(results, &tool)));
        assert!(!s.ctx(a, false, |c| c.supported(results, &tool)));
        let names = s.ctx(a, false, |c| c.listed_names(Contribution::Tool));
        assert!(names.iter().all(|n| !n.starts_with("result_") && !n.starts_with("work_")), "{a}: {names:?}");
    }
}

#[test]
fn hostgate_view_need_with_an_unreadable_view() {
    // The view source gives none: no view, or a view that cannot be read (HC§6.13).
    let s = Src { config: vec![("results", false), ("compact_tool", true), ("mail", true)], ..Default::default() };
    let view = gate(Clients::All, &[Need::View]);
    s.ctx(agent("claude-code"), true, |c| {
        assert!(!c.supported(m("base"), &view), "`View` is not supported");
        assert_eq!(c.toggles().key_on("mail"), Some(true), "the toggle takes the config value");
        assert!(!c.toggles().on(m("results")), "the toggle takes the config value");
        assert_eq!(c.toggles().key_on("compact_tool"), Some(true), "the toggle takes the config value");
        let names = c.listed_names(Contribution::Tool);
        assert!(!names.iter().any(|n| n.starts_with("mail_")), "{names:?}");
    });
}

#[test]
fn hostgate_pane_member_against_member() {
    let cc = agent("claude-code");
    let member = gate(Clients::All, &[Need::Member]);
    let pane = gate(Clients::All, &[Need::PaneMember]);
    let direct = Src { config: ALL_ON.to_vec(), view: Some(member_view(true)), ..Default::default() };
    direct.ctx(cc, true, |c| {
        assert!(c.supported(m("base"), &member), "a direct member is a member");
        assert!(!c.supported(m("base"), &pane), "a direct member is not a pane member");
        // PH-21: the mail tools of a direct member are of the plugin `zygo-mail` (`zygo_mcp::tools::mail`).
        let names = c.listed_names(Contribution::Tool);
        assert!(!names.contains(&"workspace_down"), "{names:?}");
    });
    let pane_member = Src { config: ALL_ON.to_vec(), view: Some(member_view(false)), ..Default::default() };
    pane_member.ctx(cc, true, |c| {
        assert!(c.supported(m("base"), &pane));
        // PH-23: `workspace_down` of a pane member is of the plugin `zygo-workspace` (`zygo_mcp::tools::workspace_down`).
        assert!(!c.listed_names(Contribution::Tool).contains(&"workspace_down"));
    });
}

#[test]
fn hostgate_lead_need() {
    let lead = gate(Clients::All, &[Need::Lead]);
    let cases = [(Some(Some("lead")), true), (Some(None), false), (Some(Some("reviewer")), false), (None, false)];
    for (role, want) in cases {
        let view = role.map(|r| SessionView { main_role: "lead".into(), effective_role: r.map(String::from), ..Default::default() });
        let s = Src { view, ..Default::default() };
        assert_eq!(s.ctx(agent("claude-code"), true, |c| c.supported(m("base"), &lead)), want, "{role:?}");
    }
}

#[test]
fn hostgate_clients_fact() {
    // PH-16: the module `compact_tool` moved into a plugin; a planted gate with its client fact.
    let tool = gate(Clients::Fact(|c: &ClientSpec| c.lists_compact_tool), &[]);
    let s = Src::default();
    let got = Agent::ALL.map(|a| s.ctx(a, true, |c| c.supported(m("base"), &tool)));
    assert_eq!(got, Agent::ALL.map(|a| a.spec().lists_compact_tool));
    assert!(got.contains(&true) && got.contains(&false), "one client lists the tool and one does not: {got:?}");
    let none = gate(Clients::Fact(never), &[]);
    assert!(Agent::ALL.iter().all(|a| !s.ctx(*a, true, |c| c.supported(m("base"), &none))));
}

#[test]
fn hostgate_also_of_the_declaration_gate_on_and_off() {
    let also = Gate { also: &["work_units"], ..OPEN };
    for on in [true, false] {
        let s = Src { config: vec![("results", true), ("work_units", on)], ..Default::default() };
        s.ctx(agent("claude-code"), true, |c| {
            assert_eq!(c.active(m("results"), &also), on, "work_units {on}");
            assert_eq!(c.listed(m("results"), &also), on, "work_units {on}");
            assert!(c.active(m("results"), &OPEN), "work_units {on}");
        });
    }
}

#[test]
fn hostgate_also_of_the_module_gate_on_and_off() {
    let also = Gate { also: &["work_units"], ..OPEN };
    for on in [true, false] {
        let s = Src { config: vec![("results", true), ("work_units", on)], ..Default::default() };
        s.ctx(agent("claude-code"), true, |c| {
            assert_eq!(c.active_with_module_gate(m("results"), &also, &OPEN), on, "work_units {on}");
            assert!(c.active_with_module_gate(m("results"), &OPEN, &OPEN), "work_units {on}");
        });
    }
}

#[test]
fn hostgate_also_unknown_id_is_not_active() {
    let unknown = Gate { also: &["no_such_module"], ..OPEN };
    let s = Src { config: ALL_ON.to_vec(), ..Default::default() };
    s.ctx(agent("claude-code"), true, |c| {
        assert!(c.active(m("results"), &OPEN));
        assert!(!c.active(m("results"), &unknown), "declaration gate");
        assert!(!c.active_with_module_gate(m("results"), &unknown, &OPEN), "module gate");
    });
}

#[test]
fn hostgate_when_supported_is_listed_with_the_module_off() {
    let results = m("results");
    let trim = results.spec().hooks.iter().find(|h| h.name == "trim").unwrap().gate;
    assert_eq!(trim.listed, Listed::WhenSupported);
    let unsupported = Gate { needs: &[Need::SessionDir], ..trim };
    let off = Src { config: vec![("results", false)], ..Default::default() };
    off.ctx(agent("claude-code"), true, |c| {
        assert!(!c.toggles().on(results));
        assert!(c.supported(results, &trim));
        assert!(!c.active(results, &trim));
        assert!(c.listed(results, &trim), "`WhenSupported` is listed with the module off");
        assert!(!c.listed(results, &OPEN), "`WhenActive` is not listed with the module off");
        assert!(c.listed(results, &unsupported));
    });
    off.ctx(agent("claude-code"), false, |c| {
        assert!(!c.listed(results, &unsupported), "`WhenSupported` that is not supported is not listed");
    });
}

#[test]
fn hostgate_not_supported_reads_no_toggle() {
    let results = m("results");
    let tool = results.spec().tools[0].gate;
    let s = Src {
        config: ALL_ON.to_vec(),
        view: Some(member_view(false)),
        overrides: Some(Overrides { results: Some(true), ..Default::default() }),
        ..Default::default()
    };
    s.ctx(agent("claude-code"), false, |c| {
        assert!(!c.active(results, &tool));
        assert!(!c.listed(results, &tool));
    });
    assert_eq!(s.reads(), [0, 0, 0], "a contribution that is not supported reads no source");
}

#[test]
fn hostgate_gate_order_module_then_declaration() {
    let view_reads = |module_gate: Gate, decl: Gate| {
        let s = Src { config: ALL_ON.to_vec(), view: Some(member_view(false)), ..Default::default() };
        assert!(!s.ctx(agent("claude-code"), false, |c| c.active_with_module_gate(m("results"), &module_gate, &decl)));
        s.reads()[1]
    };
    let dir = gate(Clients::All, &[Need::SessionDir]);
    let view = gate(Clients::All, &[Need::View]);
    assert_eq!(view_reads(dir, view), 0, "the module gate is checked before the declaration gate");
    assert_eq!(view_reads(OPEN, gate(Clients::Fact(never), &[Need::View])), 0, "`clients` is checked before `needs`");
    assert_eq!(view_reads(OPEN, gate(Clients::All, &[Need::SessionDir, Need::View])), 0, "`needs` stop at the first fail");
    assert_eq!(view_reads(OPEN, gate(Clients::All, &[Need::View, Need::SessionDir])), 1, "`needs` are checked in their order");
}

#[test]
fn hostgate_listed_names_keeps_declared_order() {
    let cc = agent("claude-code");
    let all = Src { config: ALL_ON.to_vec(), view: Some(member_view(false)), ..Default::default() };
    all.ctx(cc, true, |c| {
        assert_eq!(c.listed_names(Contribution::Tool), declared(Contribution::Tool));
        assert_eq!(c.listed_names(Contribution::Hook), declared(Contribution::Hook));
    });
    let units_off = Src { config: ALL_ON.to_vec(), view: Some(SessionView { work_units: false, ..member_view(false) }), ..Default::default() };
    units_off.ctx(cc, true, |c| {
        // Each tool whose gate has `also: ["work_units"]` leaves the list: the tools of the moved `work_units`
        // (PH-24) and `plan_status` of the moved `plan` (FM-D2).
        let want: Vec<&str> = declared(Contribution::Tool)
            .into_iter()
            .filter(|n| gate_of(Contribution::Tool, n).is_some_and(|(_, g)| !g.also.contains(&"work_units")))
            .collect();
        assert_eq!(c.listed_names(Contribution::Tool), want);
        let want: Vec<&str> = declared(Contribution::Hook).into_iter().filter(|n| *n != "work").collect();
        assert_eq!(c.listed_names(Contribution::Hook), want);
    });
    // PH-16: with no session folder no module tool is listed; `compact` is a plugin tool now.
    assert_eq!(Src::default().ctx(cc, false, |c| c.listed_names(Contribution::Tool)), Vec::<&str>::new());
}

#[test]
fn hostgate_listed_names_of_verbs_is_not_gated() {
    // HC§6.3, HC-D20: a verb is not gated, so each declared verb is listed with each module off and no session.
    let verbs = declared(Contribution::Verb);
    for v in ["results", "units", "compact-tool", "mail", "help"] {
        assert!(verbs.contains(&v), "{v} is a declared verb");
    }
    let off = Src { config: ALL_ON.map(|(k, _)| (k, false)).to_vec(), ..Default::default() };
    let on = Src { config: ALL_ON.to_vec(), view: Some(member_view(false)), ..Default::default() };
    for a in Agent::ALL {
        assert_eq!(off.ctx(a, false, |c| c.listed_names(Contribution::Verb)), verbs, "{a}: each module off");
        assert_eq!(on.ctx(a, true, |c| c.listed_names(Contribution::Verb)), verbs, "{a}: each module on");
        assert_eq!(off.ctx(a, false, |c| c.listed_names(Contribution::Metric)), declared(Contribution::Metric));
    }
    assert_eq!(off.reads(), [0, 0, 0], "a verb reads no toggle");
}

#[test]
fn hostgate_agent_and_toggles_accessors() {
    let s = Src { config: vec![("results", false)], ..Default::default() };
    for a in Agent::ALL {
        s.ctx(a, true, |c| {
            assert_eq!(c.agent(), a);
            assert!(!c.toggles().on(m("results")));
            assert!(c.toggles().on(m("base")));
        });
    }
}
