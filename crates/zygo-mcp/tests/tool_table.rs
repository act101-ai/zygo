//! The tool behavior table `TOOLS` (feature modules design FM§6.2, FM§5; host contract design HC§6.1, HC§6.7 rule 3;
//! acceptance items 1 and 2).

mod session_kinds;

use std::path::PathBuf;

use session_kinds::{make, set_env};
use zygo_core::module::{declared, order, Contribution};
use zygo_core::registry::{table_faults, Words};
use zygo_core::Agent;
use zygo_mcp::tool::{Tool, ToolDef};
use zygo_mcp::tools::mail::{NO_POLL, NO_WAKE};
use zygo_mcp::tools::workspace_down::WorkspaceDown;
use zygo_mcp::tools::TOOLS;
use zygo_mcp::McpCtx;

const WORDS: Words = Words { entry: "tool", table: "TOOLS", set: "the module registry" };

/// The names of all rows of `TOOLS`, in row order.
fn rows() -> Vec<&'static str> {
    TOOLS.iter().flat_map(|g| g.names.iter().copied()).collect()
}

fn names(defs: &[ToolDef]) -> Vec<String> {
    defs.iter().map(|d| d.name.clone()).collect()
}

#[test]
fn tooltable_rows_match_the_declared_tools() {
    assert_eq!(table_faults(&WORDS, &declared(Contribution::Tool), &rows()), Vec::<String>::new());
}

#[test]
fn tooltable_planted_row_with_an_unknown_name_is_a_fault() {
    let mut rows = rows();
    rows.push("planted");
    assert_eq!(table_faults(&WORDS, &declared(Contribution::Tool), &rows), ["TOOLS row planted: no tool of the module registry has this id"]);
}

#[test]
fn tooltable_declared_tool_with_no_row_is_a_fault() {
    let mut decl = declared(Contribution::Tool);
    decl.push("planted");
    assert_eq!(table_faults(&WORDS, &decl, &rows()), ["tool planted: no row in the TOOLS table"]);
    let less: Vec<&str> = rows().into_iter().filter(|n| *n != "mail_list").collect();
    assert_eq!(table_faults(&WORDS, &declared(Contribution::Tool), &less), ["tool mail_list: no row in the TOOLS table"]);
}

#[test]
fn tooltable_rows_are_in_the_contract_order() {
    assert_eq!(rows(), order::TOOLS);
    let groups: Vec<&[&str]> = TOOLS.iter().map(|g| g.names).collect();
    assert_eq!(
        groups,
        [
            &["compact"][..],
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
            let mut warn = Vec::new();
            let ctx = McpCtx::resolve_with(agent, &s.paths, None, s.session_dir.clone(), &mut warn).unwrap();
            assert_eq!(String::from_utf8(warn).unwrap(), "");
            for g in TOOLS {
                let mut got = (g.make)(&ctx);
                // A cell counts only when `make` made the tool: then `Tool::def` and `defs` could differ.
                let mut counted = true;
                if g.names == ["workspace_down"] && direct {
                    // A direct member gets no `workspace_down` from `make` (premise P4): the public constructor. Both
                    // sides read `down_def`, so this compare cannot fail, and the cell is not counted.
                    assert!(got.is_empty(), "{agent}/{kind}: workspace_down for a direct member");
                    counted = false;
                    let down = WorkspaceDown::new(PathBuf::from("/nonexistent/zygo"), s.paths.clone(), "0123456789abcdef".into(), "s".into());
                    got = vec![Box::new(down) as Box<dyn Tool>];
                }
                let defs = (g.defs)(direct);
                let got_defs: Vec<ToolDef> = got.iter().map(|t| t.def()).collect();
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
        // `compact::tools` applies no gate: with `compact_tool` off it still makes the tool (`build_from` lists it through
        // the gate of the registry: `gate_of`, `listed`).
        let s = make("member-no-compact_tool", agent, &root);
        let mut warn = Vec::new();
        let ctx = McpCtx::resolve_with(agent, &s.paths, None, s.session_dir.clone(), &mut warn).unwrap();
        assert!(!ctx.features.compact_tool, "{agent}: compact_tool is off");
        let got: Vec<ToolDef> = (TOOLS[0].make)(&ctx).iter().map(|t| t.def()).collect();
        assert_eq!(names(&got), ["compact"], "{agent}/member-no-compact_tool: the compact row");
    }
    // Each tool for the two member kinds, less the one `workspace_down` cell of a direct member for each agent.
    assert_eq!(cells, Agent::ALL.len() * (2 * order::TOOLS.len() - 1));
}
