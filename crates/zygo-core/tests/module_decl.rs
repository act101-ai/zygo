//! The declaration types of the module registry (feature modules design FM§6.2, FM§6.7 to FM§6.10, FM§6.14): the
//! `before` of each tool, the four order lists, the owner, the gate and the `capability` of each sentence and each
//! guard, the `listed` of each tool, the `capability` of each hook, each verb and each segment, and the faults of
//! `spec_faults` for a `before` and for a check gate (acceptance items 3 and 23).

use zygo_core::module::{
    declared, gate_of, order, owner, plugin_owner, segments, spec_faults, tool_decl, Clients, Contribution, Decl, Gate, GuardDecl, HookCall,
    HookDecl, Listed, Module, ModuleSpec, Need, SentenceDecl, Toggle, ToolDecl, VerbDecl, OPEN, PLUGIN_DECLS,
};
use zygo_core::registry::{table_faults, Words};
use zygo_core::ClientSpec;

fn m(id: &str) -> Module {
    id.parse().unwrap()
}

/// The descriptors of `Module::ALL`, then those of `PLUGIN_DECLS` (PH-23, PH-24).
fn specs() -> Vec<&'static ModuleSpec> {
    Module::ALL.iter().map(|m| m.spec()).chain(PLUGIN_DECLS.iter().map(|(_, s)| *s)).collect()
}

/// The descriptor of the id `id` in [`specs`].
fn spec(id: &str) -> &'static ModuleSpec {
    specs().into_iter().find(|s| s.id == id).unwrap_or_else(|| panic!("no descriptor {id}"))
}

/// A former module of `PLUGIN_DECLS` (PH-24): its declarations have no owner in `Module::ALL`, and `gate_of` gives
/// `base`.
fn moved(id: &str) -> bool {
    matches!(id, "work_units" | "plan" | "lead_edit")
}

/// Asserts the owner of `name` of `kind`: the module `id`, or for a former module ([`moved`]) no module, the
/// descriptor `id` of `PLUGIN_DECLS` and the gate of `base`.
fn assert_owner(kind: Contribution, name: &str, id: &str) {
    let (o, _) = gate_of(kind, name).unwrap();
    if moved(id) {
        assert!(owner(kind, name).is_none(), "owner of {kind:?} {name}");
        assert_eq!(plugin_owner(kind, name), Some(id), "plugin owner of {kind:?} {name}");
        assert!(o == m("base"), "gate_of owner of {kind:?} {name}");
    } else {
        assert!(owner(kind, name) == Some(m(id)), "owner of {kind:?} {name}");
        assert!(o == m(id), "gate_of owner of {kind:?} {name}");
    }
}

fn never(_: &ClientSpec) -> bool {
    false
}

/// Asserts that `g` has the clients `All`, `needs`, `also` and `listed: WhenActive`.
fn assert_gate(what: &str, g: &Gate, needs: &[Need], also: &[&str]) {
    assert!(matches!(g.clients, Clients::All), "clients of {what}");
    assert_eq!(g.needs, needs, "needs of {what}");
    assert_eq!(g.also, also, "also of {what}");
    assert_eq!(g.listed, Listed::WhenActive, "listed of {what}");
}

/// A planted module with id `plant`, no toggle and the declarations given.
const fn plant(tools: &'static [ToolDecl], doctor_checks: &'static [Decl], config_checks: &'static [Decl]) -> ModuleSpec {
    ModuleSpec {
        id: "plant",
        toggle: Toggle::Always,
        gate: OPEN,
        tools,
        hooks: &[],
        verbs: &[],
        segments: &[],
        sentences: &[],
        doctor_checks,
        config_checks,
        guards: &[],
        metrics: &[],
    }
}

fn faults_with(p: &'static ModuleSpec) -> Vec<String> {
    spec_faults(&[specs(), vec![p]].concat())
}

#[test]
fn decl_before_of_each_tool_matches_fm_6_2() {
    let hooks = declared(Contribution::Hook);
    let tools = declared(Contribution::Tool);
    // PH-21: the three mail tools are of the plugin `zygo-mail`. PH-23: `workspace_down` is of the plugin `zygo-workspace`.
    assert_eq!(tools.len(), 6);
    for name in tools {
        let want = match name {
            "work_begin" => Some(HookCall { hook: "work", event: "begin" }),
            "work_verdict" => Some(HookCall { hook: "work", event: "verdict" }),
            "plan_status" => Some(HookCall { hook: "work", event: "status" }),
            _ => None,
        };
        let before = tool_decl(name).unwrap().before;
        assert_eq!(before, want, "before of {name}");
        if let Some(c) = before {
            assert!(hooks.contains(&c.hook), "before hook {} of {name} is declared", c.hook);
        }
    }
}

static PLANT_BEFORE_NOTHING: ModuleSpec =
    plant(&[ToolDecl { name: "planted_tool", gate: OPEN, before: Some(HookCall { hook: "nothing", event: "x" }), listed: "A-0" }], &[], &[]);

#[test]
fn decl_before_names_a_hook_that_is_not_declared_is_a_fault() {
    assert_eq!(faults_with(&PLANT_BEFORE_NOTHING), ["tool planted_tool of module plant: before nothing is not a declared hook"]);
}

static PLANT_BEFORE_WORK: ModuleSpec =
    plant(&[ToolDecl { name: "planted_tool", gate: OPEN, before: Some(HookCall { hook: "work", event: "x" }), listed: "A-0" }], &[], &[]);

#[test]
fn decl_before_names_a_declared_hook_is_no_fault() {
    assert_eq!(faults_with(&PLANT_BEFORE_WORK), Vec::<String>::new());
}

const VIEW: Gate = Gate { needs: &[Need::View], ..OPEN };
const FACT: Gate = Gate { clients: Clients::Fact(never), ..OPEN };

static PLANT_DOCTOR_NEED: ModuleSpec = plant(&[], &[Decl { name: "d", gate: VIEW }], &[]);
static PLANT_DOCTOR_FACT: ModuleSpec = plant(&[], &[Decl { name: "d", gate: FACT }], &[]);
static PLANT_CONFIG_NEED: ModuleSpec = plant(&[], &[], &[Decl { name: "c", gate: VIEW }]);
static PLANT_CONFIG_FACT: ModuleSpec = plant(&[], &[], &[Decl { name: "c", gate: FACT }]);

#[test]
fn decl_doctor_check_with_a_need_is_a_fault() {
    assert_eq!(faults_with(&PLANT_DOCTOR_NEED), ["doctor check d of module plant: needs [View] (a check has no need)"]);
}

#[test]
fn decl_doctor_check_with_clients_fact_is_a_fault() {
    assert_eq!(faults_with(&PLANT_DOCTOR_FACT), ["doctor check d of module plant: clients is not All"]);
}

#[test]
fn decl_config_check_with_a_need_is_a_fault() {
    assert_eq!(faults_with(&PLANT_CONFIG_NEED), ["config check c of module plant: needs [View] (a check has no need)"]);
}

#[test]
fn decl_config_check_with_clients_fact_is_a_fault() {
    assert_eq!(faults_with(&PLANT_CONFIG_FACT), ["config check c of module plant: clients is not All"]);
}

/// Asserts that `list` holds each declared name of `kind` one time and equals `want`.
fn assert_order(entry: &'static str, table: &'static str, kind: Contribution, list: &[&str], want: &[&str]) {
    let words = Words { entry, table, set: "the module registry" };
    assert_eq!(table_faults(&words, &declared(kind), list), Vec::<String>::new());
    assert_eq!(declared(kind).len(), list.len(), "{table} holds no name that is not declared");
    assert_eq!(list, want, "{table}");
}

#[test]
fn decl_order_sentences_holds_each_declared_sentence_once() {
    assert_order("sentence", "order::SENTENCES", Contribution::Sentence, order::SENTENCES, &["redact", "attribution", "store", "nav", "trailer"]);
}

#[test]
fn decl_order_guards_holds_each_declared_guard_once() {
    assert_order(
        "guard",
        "order::GUARDS",
        Contribution::Guard,
        order::GUARDS,
        &["redaction", "attribution", "scope", "navigation", "output", "trailers", "claims", "repeat", "dispositions", "lead"],
    );
}

#[test]
fn decl_order_doctor_holds_each_declared_doctor_check_once() {
    assert_order(
        "doctor check",
        "order::DOCTOR",
        Contribution::DoctorCheck,
        order::DOCTOR,
        &[
            "agents",
            "act-lite",
            "tmux",
            "secret-store",
            "providers",
            "server",
            "plugins",
            "icons",
            "preview",
            "repo-policy",
            "workspace-files",
            "mail-twin",
            "update",
        ],
    );
}

#[test]
fn decl_order_config_holds_each_declared_config_check_once() {
    assert_order(
        "config check",
        "order::CONFIG",
        Contribution::ConfigCheck,
        order::CONFIG,
        &[
            "catalog",
            "server-token",
            "roles",
            "statusline",
            "limits-members",
            "limits-lead-edit",
            "mail",
            "schema-rules",
            "loadouts",
            "provider-flags",
            "redaction",
            "update-clients",
            "output-style",
        ],
    );
}

fn sentence(owner_id: &str, name: &str) -> SentenceDecl {
    *spec(owner_id).sentences.iter().find(|d| d.name == name).unwrap()
}

fn guard(owner_id: &str, name: &str) -> GuardDecl {
    *spec(owner_id).guards.iter().find(|d| d.name == name).unwrap()
}

#[test]
fn decl_sentences_owner_gate_and_capability_match_the_tables() {
    // FM§6.8, FM§6.14: (name, owner); each gate open, each capability A-8. PH-24: `trailer` is of the former module
    // `work_units`: its gate has `also: ["work_units"]`, the key of the module's toggle.
    let table = [("redact", "base"), ("attribution", "base"), ("store", "results"), ("nav", "base"), ("trailer", "work_units")];
    assert_eq!(declared(Contribution::Sentence).len(), table.len());
    for (name, id) in table {
        assert_owner(Contribution::Sentence, name, id);
        let (_, g) = gate_of(Contribution::Sentence, name).unwrap();
        let also: &[&str] = if id == "work_units" { &["work_units"] } else { &[] };
        assert_gate(&format!("sentence {name}"), g, &[], also);
        assert_eq!(sentence(id, name).capability, "A-8", "capability of sentence {name}");
    }
}

#[test]
fn decl_guards_owner_gate_and_capability_match_the_tables() {
    use Need::*;
    // FM§6.10, FM§6.14: (name, owner, needs, also, capability). PH-24: the guards of the former module `work_units`
    // have `also: ["work_units"]`, the key of the module's toggle.
    let units: &[&str] = &["work_units"];
    let table: [(&str, &str, &[Need], &[&str], &str); 10] = [
        ("redaction", "base", &[], &[], "A-19"),
        ("attribution", "base", &[], &[], "A-19"),
        ("scope", "work_units", &[], units, "A-19"),
        ("navigation", "base", &[], units, "A-19"),
        ("output", "results", &[View], units, "A-19"),
        ("trailers", "work_units", &[], units, "A-19"),
        ("claims", "work_units", &[], units, "A-19"),
        ("repeat", "work_units", &[], units, "A-19"),
        ("dispositions", "work_units", &[], units, "A-19"),
        ("lead", "lead_edit", &[Lead], &[], "A-15"),
    ];
    assert_eq!(declared(Contribution::Guard).len(), table.len());
    for (name, id, needs, also, capability) in table {
        assert_owner(Contribution::Guard, name, id);
        let (_, g) = gate_of(Contribution::Guard, name).unwrap();
        assert_gate(&format!("guard {name}"), g, needs, also);
        assert_eq!(guard(id, name).capability, capability, "capability of guard {name}");
    }
}

#[test]
fn decl_doctor_and_config_checks_are_of_base_with_the_open_gate() {
    for (kind, list) in [(Contribution::DoctorCheck, order::DOCTOR), (Contribution::ConfigCheck, order::CONFIG)] {
        for name in list {
            // FM§6.1: the doctor checks `icons`, `preview` and the config check `statusline` are of the module `statusline`;
            // the doctor checks `tmux`, `workspace-files`, `mail-twin` and the config checks `limits-members`, `mail`,
            // `loadouts` are of the module `workspace` (FM-D16 for `mail` and `mail-twin`); the config check
            // `limits-lead-edit` is of the module `lead_edit`. PH-23: the module `workspace` moved into the plugin
            // `zygo-workspace` (`PLUGIN_DECLS`): no module owns its checks, and `gate_of` gives `base`.
            let id = match (kind, *name) {
                (Contribution::DoctorCheck, "icons" | "preview") | (Contribution::ConfigCheck, "statusline") => "statusline",
                (Contribution::DoctorCheck, "tmux" | "workspace-files" | "mail-twin")
                | (Contribution::ConfigCheck, "limits-members" | "mail" | "loadouts") => "workspace",
                (Contribution::ConfigCheck, "limits-lead-edit") => "lead_edit",
                _ => "base",
            };
            let (o, g) = gate_of(kind, name).unwrap();
            if id == "workspace" {
                assert!(owner(kind, name).is_none(), "owner of {kind:?} {name}");
                assert_eq!(plugin_owner(kind, name), Some("zygo-workspace"), "plugin owner of {kind:?} {name}");
                assert!(o == m("base"), "gate_of owner of {kind:?} {name}");
            } else {
                // PH-24: `limits-lead-edit` is of the former module `lead_edit` (`PLUGIN_DECLS`).
                assert_owner(kind, name, id);
            }
            assert_gate(&format!("{kind:?} {name}"), g, &[], &[]);
        }
    }
}

#[test]
fn decl_tool_listed_matches_fm_6_14() {
    // PH-16: `compact` (A-17.1) is the tool of the plugin `zygo-compact`; no module declares it.
    let table = [
        ("result_view", "A-7.8"),
        ("result_search", "A-7.8"),
        ("result_tree", "A-7.8"),
        ("work_begin", "A-19.5"),
        ("work_verdict", "A-19.5"),
        ("plan_status", "A-9.11"),
        // PH-23: `workspace_down` (WA-4.1) is the tool of the plugin `zygo-workspace`; no module declares it.
    ];
    let tools = declared(Contribution::Tool);
    assert_eq!(tools.len(), table.len());
    for name in tools {
        let want = table.iter().find(|(n, _)| *n == name).map(|(_, l)| *l);
        assert_eq!(Some(tool_decl(name).unwrap().listed), want, "listed of tool {name}");
    }
}

#[test]
fn decl_hook_capability_matches_fm_6_14() {
    let table = [
        ("token", "A-1"),
        ("statusline", "A-9"),
        ("session-start", "A-8"),
        ("execute-run", "A-9"),
        ("role-guard", "A-15"),
        ("prompt", "A-23"),
        ("pre-compact", "A-18"),
        ("guard", "A-19"),
        ("workspace", "WA-2"),
        ("trim", "A-7"),
        ("work", "A-19"),
    ];
    // PH-23: the hook `workspace` is of the plugin `zygo-workspace` (`PLUGIN_DECLS`).
    let specs = Module::ALL.iter().map(|m| m.spec()).chain(PLUGIN_DECLS.iter().map(|(_, s)| *s));
    let hooks: Vec<HookDecl> = specs.flat_map(|s| s.hooks.iter().copied()).collect();
    assert_eq!(hooks.len(), table.len());
    for h in hooks {
        let want = table.iter().find(|(n, _)| *n == h.name).map(|(_, c)| *c);
        assert_eq!(Some(h.capability), want, "capability of hook {}", h.name);
    }
}

#[test]
fn decl_verb_capability_is_a_23() {
    // PH-23: the verbs `down`, `ls` and `workspace` are of the plugin `zygo-workspace` (`PLUGIN_DECLS`).
    let specs = Module::ALL.iter().map(|m| m.spec()).chain(PLUGIN_DECLS.iter().map(|(_, s)| *s));
    let verbs: Vec<VerbDecl> = specs.flat_map(|s| s.verbs.iter().copied()).collect();
    assert_eq!(verbs.len(), declared(Contribution::Verb).len());
    for v in verbs {
        assert_eq!(v.capability, "A-23", "capability of verb {}", v.name);
    }
}

#[test]
fn decl_segment_capability_is_a_9() {
    // FM§6.14: each segment is graded by A-9.
    let segs = segments();
    assert!(!segs.is_empty());
    assert_eq!(segs.len(), declared(Contribution::Segment).len());
    for (_, d) in segs {
        assert_eq!(d.capability, "A-9", "capability of segment {}", d.name);
    }
}

#[test]
fn decl_gate_of_gives_the_owner_and_the_declared_gate() {
    let (o, g) = gate_of(Contribution::Guard, "output").unwrap();
    assert!(o == m("results"));
    let declared_gate = &m("results").spec().guards.iter().find(|d| d.name == "output").unwrap().gate;
    assert!(std::ptr::eq(g, declared_gate), "gate_of gives the declared gate, not a copy");
    let (o, g) = gate_of(Contribution::Hook, "trim").unwrap();
    assert!(o == m("results"));
    assert_eq!(g.listed, Listed::WhenSupported);
    // PH-23: the tool of the plugin `zygo-workspace` has no gate of the registry; the core shim checks the pane member.
    assert!(gate_of(Contribution::Tool, "workspace_down").is_none());
    // PH-21: a tool of the plugin `zygo-mail` has no gate of the registry.
    assert!(gate_of(Contribution::Tool, "mail_send").is_none());
    // PH-24: the verb `units` stays a core verb of `base`.
    let (o, _) = gate_of(Contribution::Verb, "units").unwrap();
    assert!(o == m("base"));
    assert!(gate_of(Contribution::Metric, "x").is_none());
    assert!(gate_of(Contribution::Tool, "nothing").is_none());
    assert!(gate_of(Contribution::Guard, "trim").is_none());
}

#[test]
fn decl_tool_decl_finds_a_declared_tool_only() {
    for name in declared(Contribution::Tool) {
        assert_eq!(tool_decl(name).unwrap().name, name);
    }
    assert!(tool_decl("nothing").is_none());
    assert!(tool_decl("units").is_none());
}
