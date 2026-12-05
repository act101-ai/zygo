//! The tool behavior table `TOOLS` (feature modules design FM§6.2, FM§5; host contract design HC§6.1, HC§6.7 rule 3;
//! acceptance items 1 and 2).

mod session_kinds;

use session_kinds::{make, set_env};
use zygo_core::module::{declared, gate_of, order, Contribution, PLUGIN_TOOLS};
use zygo_core::registry::{table_faults, Words};
use zygo_core::Agent;
use zygo_mcp::tool::ToolDef;
use zygo_mcp::tools::mail::{NO_POLL, NO_WAKE};
use zygo_mcp::tools::TOOLS;
use zygo_mcp::McpCtx;

const WORDS: Words = Words { entry: "tool", table: "TOOLS", set: "the module registry" };

/// The names of all rows of `TOOLS`, in row order.
fn rows() -> Vec<&'static str> {
    TOOLS.iter().flat_map(|g| g.names.iter().copied()).collect()
}

/// The names of the rows of `TOOLS` that are declared tools: not the core shims of the plugin tools of
/// `PLUGIN_TOOLS` that no module declares (PH-21: the mail tools; PH-23: `workspace_down`). The tools of `zygo-work`
/// keep their declarations in `PLUGIN_DECLS` (PH-24).
fn module_rows() -> Vec<&'static str> {
    rows().into_iter().filter(|n| gate_of(Contribution::Tool, n).is_some() || !PLUGIN_TOOLS.iter().any(|(t, _)| t == n)).collect()
}

fn names(defs: &[ToolDef]) -> Vec<String> {
    defs.iter().map(|d| d.name.clone()).collect()
}

#[test]
fn tooltable_rows_match_the_declared_tools() {
    assert_eq!(table_faults(&WORDS, &declared(Contribution::Tool), &module_rows()), Vec::<String>::new());
}

#[test]
fn tooltable_planted_row_with_an_unknown_name_is_a_fault() {
    let mut rows = module_rows();
    rows.push("planted");
    assert_eq!(table_faults(&WORDS, &declared(Contribution::Tool), &rows), ["TOOLS row planted: no tool of the module registry has this id"]);
}

#[test]
fn tooltable_declared_tool_with_no_row_is_a_fault() {
    let mut decl = declared(Contribution::Tool);
    decl.push("planted");
    assert_eq!(table_faults(&WORDS, &decl, &module_rows()), ["tool planted: no row in the TOOLS table"]);
    // PH-21, PH-23: `mail_list` is a plugin tool that no module declares; `plan_status` is a module tool.
    let less: Vec<&str> = module_rows().into_iter().filter(|n| *n != "plan_status").collect();
    assert_eq!(table_faults(&WORDS, &declared(Contribution::Tool), &less), ["tool plan_status: no row in the TOOLS table"]);
}

#[test]
fn tooltable_rows_are_in_the_contract_order() {
    // PH-16: `compact`, first in `order::TOOLS`, is the tool of the plugin `zygo-compact`; it has no row.
    let ordered: Vec<&str> = order::TOOLS.iter().copied().filter(|n| *n != "compact").collect();
    assert_eq!(rows(), ordered);
    let groups: Vec<&[&str]> = TOOLS.iter().map(|g| g.names).collect();
    assert_eq!(
        groups,
        [
            &["result_view", "result_search", "result_tree"][..],
            &["work_begin", "work_verdict"][..],
            &["plan_status"][..],
            &["workspace_down"][..],
            &["mail_send", "mail_read", "mail_list"][..],
        ]
    );
}

#[test]
fn tooltable_defs_need_no_session() {
    for g in TOOLS {
        for direct in [false, true] {
            assert_eq!(names(&(g.defs)(direct)), g.names, "row {:?}, direct {direct}", g.names);
        }
    }
}

#[test]
fn tooltable_defs_differ_only_in_the_mail_end() {
    for g in TOOLS {
        let (pane, direct) = ((g.defs)(false), (g.defs)(true));
        if g.names[0] != "mail_send" {
            assert_eq!(serde_json::to_string(&pane).unwrap(), serde_json::to_string(&direct).unwrap(), "row {:?}", g.names);
            continue;
        }
        for (p, d) in pane.iter().zip(&direct) {
            let p_head = p.description.strip_suffix(NO_POLL).unwrap_or_else(|| panic!("{}: no NO_POLL end", p.name));
            let d_head = d.description.strip_suffix(NO_WAKE).unwrap_or_else(|| panic!("{}: no NO_WAKE end", d.name));
            assert_eq!(p_head, d_head, "{}", p.name);
            assert_eq!(serde_json::to_string(&p.input_schema).unwrap(), serde_json::to_string(&d.input_schema).unwrap(), "{}", p.name);
        }
    }
}

/// The only test of this target that writes the process environment and calls a `make` function.
#[test]
fn tooltable_make_gives_the_defs_of_its_member_kind() {
    let root = Box::leak(Box::new(tempfile::tempdir().unwrap())).path().to_path_buf();
    set_env(&root);
    let mut cells = 0;
    for agent in Agent::ALL {
        for (kind, direct) in [("member", false), ("direct", true)] {
            let s = make(kind, agent, &root);
            // PH-21, PH-23: the session's `plugins.json` of the default set, as a launch writes it, for the rows of the
            // plugin tools.
            zygo_plugins::testing::default_set_session(s.session_dir.as_ref(), &["workspace_tool", "mail"]).unwrap();
            let mut warn = Vec::new();
            let ctx = McpCtx::resolve_with(agent, &s.paths, None, s.session_dir.clone(), &mut warn).unwrap();
            assert_eq!(String::from_utf8(warn).unwrap(), "");
            for g in TOOLS {
                let got = (g.make)(&ctx);
                // A cell counts only when `make` made the tool: then `Tool::def` and `defs` could differ.
                let mut counted = true;
                let defs = (g.defs)(direct);
                let mut got_defs: Vec<ToolDef> = got.iter().map(|t| t.def()).collect();
                if g.names == ["workspace_down"] && direct {
                    // A direct member gets no `workspace_down` from `make` (premise P4). PH-23: the tool is of the plugin
                    // `zygo-workspace`, which has no tool for a direct member either, so the row's own definition
                    // stands in; this compare cannot fail, and the cell is not counted.
                    assert!(got.is_empty(), "{agent}/{kind}: workspace_down for a direct member");
                    counted = false;
                    got_defs = defs.clone();
                }
                assert_eq!(names(&got_defs), g.names, "{agent}/{kind}: the tools of row {:?}", g.names);
                for (have, want) in got_defs.iter().zip(&defs) {
                    assert_eq!(
                        serde_json::to_string(have).unwrap(),
                        serde_json::to_string(want).unwrap(),
                        "{agent}/{kind}: tool {}: Tool::def differs from defs({direct})",
                        have.name
                    );
                    assert_eq!(have, want, "{agent}/{kind}: tool {}", have.name);
                    cells += usize::from(counted);
                }
            }
        }
    }
    // Each tool for the two member kinds, less the one `workspace_down` cell of a direct member for each agent.
    assert_eq!(cells, Agent::ALL.len() * (2 * rows().len() - 1));
}
