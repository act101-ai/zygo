//! The module data registry (host contract design HC§6.2): the ids, toggles and declarations of the descriptors
//! against the tables of rules 2 and 4, the order lists against the declarations, and the faults of `spec_faults`
//! (rule 5).

use std::time::Duration;

use zygo_core::module::{
    declared, gate_of, order, owner, plugin_owner, spec_faults, tools, Clients, Contribution, Gate, HookCall, HookDecl, Listed, Module, ModuleSpec,
    Need, Toggle, ToggleKey, ToolDecl, VerbDecl, ViewUse, PLUGIN_DECLS,
};
use zygo_core::overrides::Overrides;
use zygo_core::registry::{table_faults, Words};
use zygo_core::session_view::SessionView;

fn m(id: &str) -> Module {
    id.parse().unwrap()
}

/// The descriptors of `Module::ALL`, then those of `PLUGIN_DECLS` (the former modules `work_units`, `plan` and
/// `lead_edit` of PH-24 and the former module `workspace` of PH-23).
fn specs() -> Vec<&'static ModuleSpec> {
    Module::ALL.iter().map(|m| m.spec()).chain(PLUGIN_DECLS.iter().map(|(_, s)| *s)).collect()
}

/// The descriptor of the id `id` in [`specs`].
fn spec(id: &str) -> &'static ModuleSpec {
    specs().into_iter().find(|s| s.id == id).unwrap_or_else(|| panic!("no descriptor {id}"))
}

fn names(decls: &[ToolDecl]) -> Vec<&'static str> {
    decls.iter().map(|d| d.name).collect()
}

fn verb_names(decls: &[VerbDecl]) -> Vec<&'static str> {
    decls.iter().map(|d| d.name).collect()
}

fn hook_names(decls: &[HookDecl]) -> Vec<&'static str> {
    decls.iter().map(|d| d.name).collect()
}

/// The names that `s` declares of `kind`, in declaration order.
fn kind_names(s: &ModuleSpec, kind: Contribution) -> Vec<&'static str> {
    match kind {
        Contribution::Tool => s.tools.iter().map(|d| d.name).collect(),
        Contribution::Hook => s.hooks.iter().map(|d| d.name).collect(),
        Contribution::Verb => s.verbs.iter().map(|d| d.name).collect(),
        Contribution::Segment => s.segments.iter().map(|d| d.name).collect(),
        Contribution::Sentence => s.sentences.iter().map(|d| d.name).collect(),
        Contribution::DoctorCheck => s.doctor_checks.iter().map(|d| d.name).collect(),
        Contribution::ConfigCheck => s.config_checks.iter().map(|d| d.name).collect(),
        Contribution::Guard => s.guards.iter().map(|d| d.name).collect(),
        Contribution::Metric => s.metrics.iter().map(|d| d.name).collect(),
    }
}

/// The gate of a declaration, by kind and name, in the descriptor of `id`.
fn gate(id: &str, kind: &str, name: &str) -> Gate {
    let s = spec(id);
    match kind {
        "tool" => s.tools.iter().find(|d| d.name == name).unwrap().gate,
        "hook" => s.hooks.iter().find(|d| d.name == name).unwrap().gate,
        "verb" => s.verbs.iter().find(|d| d.name == name).unwrap().gate,
        _ => panic!("no kind {kind}"),
    }
}

fn hook(name: &str) -> HookDecl {
    // PH-23: the hook `workspace` is of the plugin `zygo-workspace` (`PLUGIN_DECLS`).
    let specs = Module::ALL.iter().map(|m| m.spec()).chain(PLUGIN_DECLS.iter().map(|(_, s)| *s));
    specs.flat_map(|s| s.hooks.iter()).find(|h| h.name == name).copied().unwrap()
}

#[test]
fn module_ids_toggles_and_flags_match_rule_2() {
    // HC§6.2 rule 2: (id, (key, default, profile, view, session)).
    // PH-23: `workspace_tool` (its key is of the plugin `zygo-workspace`, `PLUGIN_TOGGLES`) and `workspace` moved out.
    // PH-24: `work_units` (its key is of the plugin `zygo-work`, `PLUGIN_TOGGLES`), `plan` and `lead_edit` moved out.
    let table: [(&str, Option<(&str, bool, bool, ViewUse, bool)>); 3] =
        [("base", None), ("results", Some(("results", true, true, ViewUse::Replaces, true))), ("statusline", None)];
    assert_eq!(Module::COUNT, 3);
    assert_eq!(Module::ALL.map(|m| m.as_str()), table.map(|(id, _)| id));
    for (id, row) in table {
        let want = match row {
            None => Toggle::Always,
            Some((key, default, profile, view, session)) => {
                assert_eq!(key, id, "the toggle key of {id} is its id (HC-D7)");
                Toggle::Key(ToggleKey { key, default, profile, view, session })
            }
        };
        assert_eq!(m(id).spec().toggle, want, "toggle of {id}");
    }
    // PH-16, PH-21: the modules `compact_tool` and `mail` moved into the plugins `zygo-compact` and `zygo-mail`; their
    // keys stay (D21).
    assert_eq!(
        zygo_core::module::PLUGIN_TOGGLES,
        [
            ToggleKey { key: "compact_tool", default: true, profile: true, view: ViewUse::Replaces, session: false },
            ToggleKey { key: "mail", default: true, profile: false, view: ViewUse::Both, session: false },
            // PH-23: the module `workspace_tool` moved into the plugin `zygo-workspace`; its key stays.
            ToggleKey { key: "workspace_tool", default: false, profile: false, view: ViewUse::No, session: false },
            // PH-24: the module `work_units` moved into the plugin `zygo-work`; its key stays.
            ToggleKey { key: "work_units", default: true, profile: true, view: ViewUse::Replaces, session: true },
        ]
    );
}

#[test]
fn module_session_flag_is_an_overrides_field() {
    for k in zygo_core::module::toggle_keys() {
        let json = format!("{{\"{}\":false}}", k.key);
        let read = Overrides::parse(Some(json.as_bytes())) != Overrides::default();
        assert_eq!(read, k.session, "session flag of {}", k.key);
    }
}

#[test]
fn module_view_use_matches_a_session_view_field() {
    let view = serde_json::to_value(SessionView::default()).unwrap();
    for k in zygo_core::module::toggle_keys() {
        let field = view.get(k.key).is_some_and(serde_json::Value::is_boolean);
        assert_eq!(field, k.view != ViewUse::No, "view use of {} against the SessionView field", k.key);
    }
}

#[test]
fn module_id_text_debug_and_parse() {
    let ids = ["base", "results", "statusline"];
    assert_eq!(Module::ALL.map(|m| m.to_string()), ids);
    assert_eq!(Module::ALL.map(|m| format!("{m:?}")), ["Base", "Results", "Statusline"]);
    for (i, id) in ids.iter().enumerate() {
        assert!(id.parse::<Module>().unwrap() == Module::ALL[i], "{id}");
    }
    assert_eq!("x".parse::<Module>().unwrap_err().to_string(), "unknown module `x` (base, results or statusline)");
}

#[test]
fn module_declarations_match_rule_4() {
    // HC§6.2 rule 4: (id, tools, hooks, verbs); the metrics of HC§6.9 (HC-12).
    let table: [(&str, &[&str], &[&str], &[&str]); 6] = [
        (
            "base",
            &[],
            &["token", "session-start", "prompt", "pre-compact", "guard"],
            &[
                "help",
                "status",
                "usage",
                "compact",
                "redaction",
                "guards",
                "units",
                "work",
                "plugins",
                "marketplace",
                "profile",
                "compact-tool",
                "decision",
                "mail",
            ],
        ),
        ("results", &["result_view", "result_search", "result_tree"], &["trim"], &["results"]),
        ("work_units", &["work_begin", "work_verdict"], &["work"], &[]),
        ("statusline", &[], &["statusline", "execute-run"], &["statusline"]),
        ("plan", &["plan_status"], &[], &["plan"]),
        ("lead_edit", &[], &["role-guard"], &["lead-edit"]),
    ];
    // PH-24: `work_units`, `plan` and `lead_edit` are descriptors of `PLUGIN_DECLS`; the verb `units` is of `base`.
    for (id, tools, hooks, verbs) in table {
        let s = spec(id);
        assert_eq!(names(s.tools), tools, "tools of {id}");
        assert_eq!(hook_names(s.hooks), hooks, "hooks of {id}");
        assert_eq!(verb_names(s.verbs), verbs, "verbs of {id}");
        let metrics: &[&str] = match id {
            "results" => &["kept_out", "spend_avoided"],
            "work_units" => &["units", "guard_events"],
            _ => &[],
        };
        assert_eq!(kind_names(s, Contribution::Metric), metrics, "metrics of {id}");
    }
}

/// Asserts that `g` is the gate with the clients variant `all` (true: `All`), `needs`, no `also` and `listed`.
fn assert_gate(what: &str, g: Gate, all: bool, needs: &[Need], listed: Listed) {
    assert_gate_also(what, g, all, needs, &[], listed);
}

/// [`assert_gate`] with the `also` list `also`.
fn assert_gate_also(what: &str, g: Gate, all: bool, needs: &[Need], also: &[&str], listed: Listed) {
    assert_eq!(matches!(g.clients, Clients::All), all, "clients of {what}");
    assert_eq!(g.needs, needs, "needs of {what}");
    assert_eq!(g.also, also, "also of {what}");
    assert_eq!(g.listed, listed, "listed of {what}");
}

#[test]
fn module_gates_match_rule_4() {
    use Need::*;
    for module in Module::ALL {
        assert_gate(&format!("module {module}"), module.spec().gate, true, &[], Listed::WhenActive);
    }
    for t in ["result_view", "result_search", "result_tree"] {
        assert_gate(t, gate("results", "tool", t), true, &[SessionDir], Listed::WhenActive);
    }
    // PH-24: the declarations of the former module `work_units` have `also: ["work_units"]`, the key of its toggle.
    for t in ["work_begin", "work_verdict"] {
        assert_gate_also(t, gate("work_units", "tool", t), true, &[SessionDir], &["work_units"], Listed::WhenActive);
    }
    // PH-23: `workspace_down` is of the plugin `zygo-workspace`; the session view and pane member checks are the core
    // shim's (`zygo_mcp::tools::workspace_down`).
    // PH-21: the mail tools are of the plugin `zygo-mail`; the session view and member checks are the plugin's.
    for s in specs() {
        for h in s.hooks {
            let (needs, also, listed): (&[Need], &[&str], Listed) = match h.name {
                "trim" => (&[], &[], Listed::WhenSupported),
                "role-guard" | "execute-run" => (&[Lead], &[], Listed::WhenActive),
                "workspace" => (&[Member], &[], Listed::WhenActive),
                "work" => (&[], &["work_units"], Listed::WhenActive),
                _ => (&[], &[], Listed::WhenActive),
            };
            assert_gate_also(&format!("hook {}", h.name), h.gate, true, needs, also, listed);
        }
        for v in s.verbs {
            assert_gate(&format!("verb {}", v.name), v.gate, true, &[], Listed::WhenActive);
        }
    }
}

#[test]
fn module_hook_stdin_and_deadlines_match_rule_4() {
    let all = declared(Contribution::Hook);
    assert_eq!(all.len(), 11);
    for name in all {
        let h = hook(name);
        assert_eq!(h.reads_stdin, !matches!(name, "token" | "statusline"), "reads_stdin of {name}");
        let deadline = match name {
            "statusline" => Some(Duration::from_secs(3)),
            "prompt" | "role-guard" | "execute-run" => Some(Duration::from_secs(5)),
            _ => None,
        };
        assert_eq!(h.deadline, deadline, "deadline of {name}");
    }
}

#[test]
fn module_tool_constants_name_their_declarations() {
    assert_eq!(
        [tools::COMPACT, tools::WORK_BEGIN, tools::WORK_VERDICT, tools::PLAN_STATUS],
        ["compact", "work_begin", "work_verdict", "plan_status"]
    );
    // PH-16: `compact` is the tool of the plugin `zygo-compact`; no module declares it.
    assert!(owner(Contribution::Tool, tools::COMPACT).is_none());
    // PH-24: the tools of the former modules `work_units` and `plan` are of `PLUGIN_DECLS`; no module declares them.
    for (t, from) in [(tools::WORK_BEGIN, "work_units"), (tools::WORK_VERDICT, "work_units"), (tools::PLAN_STATUS, "plan")] {
        assert!(owner(Contribution::Tool, t).is_none(), "{t}");
        assert_eq!(plugin_owner(Contribution::Tool, t), Some(from), "{t}");
    }
}

#[test]
fn module_order_tools_holds_each_declared_tool_once() {
    let words = Words { entry: "tool", table: "order::TOOLS", set: "the module registry" };
    // PH-16, PH-21: the tools of the plugins of the default set (`PLUGIN_TOOLS`: `compact`, the mail tools) keep
    // their places in the order; no module declares them.
    let with_plugins: Vec<&str> = declared(Contribution::Tool).into_iter().chain(zygo_core::module::PLUGIN_TOOLS.map(|(t, _)| t)).collect();
    assert_eq!(table_faults(&words, &with_plugins, order::TOOLS), Vec::<String>::new());
    assert_eq!(
        order::TOOLS,
        [
            "compact",
            "result_view",
            "result_search",
            "result_tree",
            "work_begin",
            "work_verdict",
            "plan_status",
            "workspace_down",
            "mail_send",
            "mail_read",
            "mail_list",
        ]
    );
}

#[test]
fn module_order_verbs_holds_each_declared_verb_once() {
    let words = Words { entry: "verb", table: "order::VERBS", set: "the module registry" };
    assert_eq!(table_faults(&words, &declared(Contribution::Verb), order::VERBS), Vec::<String>::new());
}

#[test]
fn module_declared_and_owner() {
    assert_eq!(declared(Contribution::Tool), ["result_view", "result_search", "result_tree", "work_begin", "work_verdict", "plan_status",]);
    // PH-21: the mail tools are of the plugin `zygo-mail`; no module declares them.
    for t in ["mail_send", "mail_read", "mail_list"] {
        assert!(owner(Contribution::Tool, t).is_none(), "{t}");
    }
    assert!(owner(Contribution::Tool, "workspace_down").is_none());
    assert!(declared(Contribution::Hook).ends_with(&["trim", "work", "statusline", "execute-run", "workspace", "role-guard"]));
    assert!(owner(Contribution::Verb, "units") == Some(m("base")), "PH-24: the verb units stays a core verb");
    assert!(owner(Contribution::Hook, "units").is_none());
    assert!(owner(Contribution::Tool, "nothing").is_none());
}

#[test] // FM§6.1 the row `statusline`, FM§13 item 32: the module `statusline` holds its row, and `base` holds none of it
fn module_statusline_owns_its_row() {
    let (s, base) = (m("statusline").spec(), m("base").spec());
    assert_eq!(s.toggle, Toggle::Always, "statusline cannot be turned off (FM§6.3)");
    // The doctor checks of this row: `icons`, then `preview` (P5-5, SL-8; FM§6.1 note). Its line 1 segments moved to
    // the plugin `zygo-hud` (PH-18, D31): the module is the frame and declares none (`moved_modules.rs`).
    let row: [(Contribution, &[&str]); 9] = [
        (Contribution::Tool, &[]),
        (Contribution::Hook, &["statusline", "execute-run"]),
        (Contribution::Verb, &["statusline"]),
        (Contribution::Segment, &[]),
        (Contribution::Sentence, &[]),
        (Contribution::DoctorCheck, &["icons", "preview"]),
        (Contribution::ConfigCheck, &["statusline"]),
        (Contribution::Guard, &[]),
        (Contribution::Metric, &[]),
    ];
    for (kind, want) in row {
        assert_eq!(kind_names(s, kind), want, "{kind:?} of statusline");
        for name in want {
            assert!(owner(kind, name) == Some(m("statusline")), "owner of {kind:?} {name}");
            assert!(!kind_names(base, kind).contains(name), "base holds {kind:?} {name}");
        }
    }
}

#[test] // FM§6.1 the row `workspace`, FM§13 item 32, FM-D16: the plugin `zygo-workspace` holds the row of the former module `workspace` (PH-23), and `base` holds none of it
fn module_workspace_owns_its_row() {
    // PH-23: the module `workspace` moved into the plugin `zygo-workspace`; its declarations are of `PLUGIN_DECLS`,
    // after `plan` (PH-24: after `statusline`, after the declarations of the former module `plan`), and no module of
    // `Module::ALL` owns them.
    assert!("workspace".parse::<Module>().is_err(), "workspace is not a module");
    let (after, s) = PLUGIN_DECLS.iter().find(|(_, s)| s.id == "zygo-workspace").copied().expect("zygo-workspace in PLUGIN_DECLS");
    assert_eq!(after, "statusline");
    assert_eq!(
        PLUGIN_DECLS.map(|(after, s)| (after, s.id)),
        [("results", "work_units"), ("statusline", "plan"), ("statusline", "zygo-workspace"), ("statusline", "lead_edit")]
    );
    assert_eq!(s.toggle, Toggle::Always, "workspace cannot be turned off (FM§6.3)");
    let row: [(Contribution, &[&str]); 9] = [
        (Contribution::Tool, &[]),
        (Contribution::Hook, &["workspace"]),
        (Contribution::Verb, &["down", "ls", "workspace"]),
        (Contribution::Segment, &[]),
        (Contribution::Sentence, &[]),
        (Contribution::DoctorCheck, &["tmux", "workspace-files", "mail-twin"]),
        (Contribution::ConfigCheck, &["limits-members", "mail", "loadouts"]),
        (Contribution::Guard, &[]),
        (Contribution::Metric, &[]),
    ];
    for (kind, want) in row {
        assert_eq!(kind_names(s, kind), want, "{kind:?} of workspace");
        for name in want {
            assert!(owner(kind, name).is_none(), "owner of {kind:?} {name}");
            assert_eq!(plugin_owner(kind, *name), Some("zygo-workspace"), "plugin owner of {kind:?} {name}");
            for other in ["base"] {
                assert!(!kind_names(m(other).spec(), kind).contains(name), "{other} holds {kind:?} {name}");
            }
        }
    }
    // HC§6.2 rule 4: the hook keeps `Need::Member`. FM-D16: the config check `mail` and the doctor check `mail-twin`
    // have no gate of the toggle `mail` (no `also`, no need). `gate_of` gives `base`, whose toggle and module gate are
    // the former module's (always on, the open gate).
    let (o, g) = gate_of(Contribution::Hook, "workspace").unwrap();
    assert!(o == m("base"), "gate_of owner of the hook workspace");
    assert_gate("hook workspace", *g, true, &[Need::Member], Listed::WhenActive);
    for (kind, name) in [(Contribution::ConfigCheck, "mail"), (Contribution::DoctorCheck, "mail-twin")] {
        let (o, g) = gate_of(kind, name).unwrap();
        assert!(o == m("base"), "gate_of owner of {kind:?} {name}");
        assert_gate(&format!("{kind:?} {name}"), *g, true, &[], Listed::WhenActive);
    }
}

#[test] // FM§6.1 the row `lead_edit`, FM§6.10 the row `lead`, FM§13 item 32: the plugin `zygo-work` holds the row of the former module `lead_edit` (PH-24), and `base` holds none of it
fn module_lead_edit_owns_its_row() {
    assert!("lead_edit".parse::<Module>().is_err(), "lead_edit is not a module");
    let (s, base) = (spec("lead_edit"), m("base").spec());
    assert_eq!(s.toggle, Toggle::Always, "lead_edit cannot be turned off (FM§6.3)");
    // P5-41 is done: the verb is in the row (FM§6.1 note on a row that is not built).
    let row: [(Contribution, &[&str]); 9] = [
        (Contribution::Tool, &[]),
        (Contribution::Hook, &["role-guard"]),
        (Contribution::Verb, &["lead-edit"]),
        (Contribution::Segment, &[]),
        (Contribution::Sentence, &[]),
        (Contribution::DoctorCheck, &[]),
        (Contribution::ConfigCheck, &["limits-lead-edit"]),
        (Contribution::Guard, &["lead"]),
        (Contribution::Metric, &[]),
    ];
    for (kind, want) in row {
        assert_eq!(kind_names(s, kind), want, "{kind:?} of lead_edit");
        for name in want {
            assert!(owner(kind, name).is_none(), "owner of {kind:?} {name}");
            assert_eq!(plugin_owner(kind, *name), Some("lead_edit"), "plugin owner of {kind:?} {name}");
            assert!(!kind_names(base, kind).contains(name), "base holds {kind:?} {name}");
        }
    }
    // HC§6.2 rule 4, FM§6.10: the hook and the guard keep `Need::Lead`; the verb keeps A-23 (FM§6.14).
    assert_gate("hook role-guard", gate("lead_edit", "hook", "role-guard"), true, &[Need::Lead], Listed::WhenActive);
    let (o, g) = gate_of(Contribution::Guard, "lead").unwrap();
    assert!(o == m("base"), "gate_of owner of guard lead: base, always on as the former module");
    assert_gate("guard lead", *g, true, &[Need::Lead], Listed::WhenActive);
    assert_eq!(s.verbs.iter().map(|v| v.capability).collect::<Vec<_>>(), ["A-23"], "capability of verb lead-edit");
}

#[test] // FM§6.1 the order of `Module::ALL`, FM§13 item 32: the ten modules, less `compact_tool` (PH-16), `mail` (PH-21), `workspace_tool` and `workspace` (PH-23), `work_units`, `plan` and `lead_edit` (PH-24, PH§6.13)
fn module_all_is_the_ten_modules() {
    assert_eq!(Module::COUNT, 3);
    assert_eq!(Module::ALL.map(|m| m.as_str()), ["base", "results", "statusline"]);
}

#[test] // FM§6.1 the row `plan`, FM-D2, FM§13 item 32: the plugin `zygo-work` holds the row of the former module `plan` (PH-24), and `base` and `work_units` hold none of it
fn module_plan_owns_its_row() {
    assert!("plan".parse::<Module>().is_err(), "plan is not a module");
    let s = spec("plan");
    assert_eq!(s.toggle, Toggle::Always, "plan cannot be turned off (FM§6.3)");
    // SL-12, SL-13 and SL-14 are done: each part of the row is built, so no part is absent (node premise). The nine
    // segments are of `PLUGIN_SEGMENTS` (`moved_modules.rs`), and the descriptor declares none.
    let row: [(Contribution, &[&str]); 9] = [
        (Contribution::Tool, &["plan_status"]),
        (Contribution::Hook, &[]),
        (Contribution::Verb, &["plan"]),
        (Contribution::Segment, &[]),
        (Contribution::Sentence, &[]),
        (Contribution::DoctorCheck, &[]),
        (Contribution::ConfigCheck, &[]),
        (Contribution::Guard, &[]),
        (Contribution::Metric, &[]),
    ];
    for (kind, want) in row {
        assert_eq!(kind_names(s, kind), want, "{kind:?} of plan");
        for name in want {
            assert!(owner(kind, name).is_none(), "owner of {kind:?} {name}");
            assert_eq!(plugin_owner(kind, *name), Some("plan"), "plugin owner of {kind:?} {name}");
            for other in ["base", "work_units"] {
                assert!(!kind_names(spec(other), kind).contains(name), "{other} holds {kind:?} {name}");
            }
        }
    }
    // FM§6.1 note `plan`, FM-D2: the gate of the tool is a session folder and `work_units` on; the tool keeps `before`
    // `work`/`status` (FM§6.2) and `listed` A-9.11 (FM§6.14); the verb keeps A-23.
    let t = s.tools[0];
    assert!(matches!(t.gate.clients, Clients::All), "clients of tool plan_status");
    assert_eq!(t.gate.needs, [Need::SessionDir], "needs of tool plan_status");
    assert_eq!(t.gate.also, ["work_units"], "also of tool plan_status");
    assert_eq!(t.gate.listed, Listed::WhenActive, "listed of tool plan_status");
    assert_eq!(t.before, Some(HookCall { hook: "work", event: "status" }), "before of tool plan_status");
    assert_eq!(t.listed, "A-9.11", "listed criterion of tool plan_status");
    let (o, _) = gate_of(Contribution::Tool, tools::PLAN_STATUS).unwrap();
    assert!(o == m("base"), "gate_of owner of tool plan_status: base, always on as the former module");
    assert_eq!(s.verbs.iter().map(|v| v.capability).collect::<Vec<_>>(), ["A-23"], "capability of verb plan");
}

#[test]
fn module_spec_faults_of_all_is_empty() {
    assert_eq!(spec_faults(&specs()), Vec::<String>::new());
}

const OPEN: Gate = Gate { clients: Clients::All, needs: &[], also: &[], listed: Listed::WhenActive };

static PLANT_COMPACT: ModuleSpec = ModuleSpec {
    id: "plant",
    toggle: Toggle::Always,
    gate: OPEN,
    tools: &[ToolDecl { name: "work_begin", gate: OPEN, before: None, listed: "A-17.1" }],
    hooks: &[],
    verbs: &[],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[],
    metrics: &[],
};

#[test]
fn module_spec_faults_reports_a_second_compact() {
    // PH-16: `compact` moved into a plugin; the planted second tool is `work_begin`.
    assert_eq!(spec_faults(&[specs(), vec![&PLANT_COMPACT]].concat()), ["tool work_begin: declared 2 times (work_units, plant)"]);
}

static PLANT_NO_ID: ModuleSpec = ModuleSpec {
    id: "plant",
    toggle: Toggle::Always,
    gate: Gate { clients: Clients::All, needs: &[], also: &["nothing"], listed: Listed::WhenActive },
    tools: &[],
    hooks: &[],
    verbs: &[VerbDecl {
        name: "v",
        gate: Gate { clients: Clients::All, needs: &[], also: &["none"], listed: Listed::WhenActive },
        capability: "A-23",
    }],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[],
    metrics: &[],
};

#[test]
fn module_spec_faults_reports_an_also_that_is_no_module_id() {
    assert_eq!(
        spec_faults(&[specs(), vec![&PLANT_NO_ID]].concat()),
        ["module plant: also nothing is not a module id", "verb v of module plant: also none is not a module id"]
    );
}

static PLANT_SELF: ModuleSpec = ModuleSpec {
    id: "plant",
    toggle: Toggle::Always,
    gate: Gate { clients: Clients::All, needs: &[], also: &["plant"], listed: Listed::WhenActive },
    tools: &[],
    hooks: &[],
    verbs: &[VerbDecl {
        name: "v",
        gate: Gate { clients: Clients::All, needs: &[], also: &["plant"], listed: Listed::WhenActive },
        capability: "A-23",
    }],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[],
    metrics: &[],
};

#[test]
fn module_spec_faults_reports_an_also_that_is_the_module_itself() {
    assert_eq!(
        spec_faults(&[specs(), vec![&PLANT_SELF]].concat()),
        ["module plant: also plant is the module itself", "verb v of module plant: also plant is the module itself"]
    );
}

static PLANT_TWINS: ModuleSpec = ModuleSpec {
    id: "plan",
    toggle: Toggle::Key(ToggleKey { key: "results", default: true, profile: false, view: ViewUse::No, session: false }),
    gate: OPEN,
    tools: &[],
    hooks: &[],
    verbs: &[],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[],
    metrics: &[],
};

#[test]
fn module_spec_faults_reports_a_second_id_and_a_second_toggle_key() {
    assert_eq!(
        spec_faults(&[specs(), vec![&PLANT_TWINS]].concat()),
        ["module id plan: 2 modules have this id", "toggle key results: 2 modules have this key"]
    );
}
