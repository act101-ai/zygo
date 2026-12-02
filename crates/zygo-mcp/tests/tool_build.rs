//! `build_with` lists the tools through the gate and the table `TOOLS` (feature modules design FM§6.4, acceptance
//! items 4, 5 and 6).

mod session_kinds;

use std::cell::Cell;

use zygo_config::Features;
use zygo_core::module::{order, Contribution};
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_mcp::tool::{Tool, ToolDef, ToolError};
use zygo_mcp::tools::{self, compact, ToolGroup, TOOLS};
use zygo_mcp::McpCtx;

/// A tool with only a name.
struct Named(&'static str);

impl Tool for Named {
    fn def(&self) -> ToolDef {
        ToolDef { name: self.0.into(), description: String::new(), input_schema: serde_json::json!({"type": "object"}) }
    }
    fn call(&self, _: serde_json::Value) -> Result<serde_json::Value, ToolError> {
        unreachable!("the tests do not call a tool")
    }
}

fn agent(id: &str) -> Agent {
    id.parse::<Agent>().unwrap()
}

fn ctx(agent: Agent, f: impl FnOnce(&mut Features)) -> McpCtx {
    let mut features = Features::default();
    f(&mut features);
    McpCtx { agent, features, session_dir: None }
}

fn names(t: &[Box<dyn Tool>]) -> Vec<String> {
    t.iter().map(|t| t.def().name).collect()
}

/// A closure that gives the tools `names` and sets `called`.
fn fake<'c>(called: &'c Cell<bool>, names: &'static [&'static str]) -> impl FnOnce(&McpCtx) -> Vec<Box<dyn Tool>> + 'c {
    move |_| {
        called.set(true);
        names.iter().map(|n| Box::new(Named(n)) as Box<dyn Tool>).collect()
    }
}

fn never(_: &McpCtx) -> Vec<Box<dyn Tool>> {
    panic!("this closure must not be called")
}

/// The row of `TOOLS` whose first name is `first`, as a new value.
fn row(first: &str) -> ToolGroup {
    let r = TOOLS.iter().find(|r| r.names[0] == first).expect("a row of TOOLS");
    ToolGroup { names: r.names, make: r.make, defs: r.defs }
}

/// The body of the function `name` of `src`: the text from the first `{` after the header to its `}`.
fn body<'s>(src: &'s str, name: &str) -> &'s str {
    let header = src
        .match_indices(&format!("fn {name}"))
        .map(|(i, _)| i)
        .find(|&i| {
            let rest = &src[i + 3 + name.len()..];
            rest.starts_with('(') || rest.starts_with('<')
        })
        .unwrap_or_else(|| panic!("no fn {name}"));
    let open = header + src[header..].find('{').expect("a body");
    let mut depth = 0;
    for (i, c) in src[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &src[open..=open + i];
                }
            }
            _ => {}
        }
    }
    panic!("the body of fn {name} has no end")
}

/// The names of the private functions of `src` (a line that starts with `fn `).
fn private_fns(src: &str) -> Vec<&str> {
    src.lines().filter_map(|l| l.strip_prefix("fn ")).map(|l| &l[..l.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(l.len())]).collect()
}

/// `needle` occurs in `text` with no identifier character before it.
fn has_word(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(i, _)| !text[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_'))
}

#[test]
fn toolbuild_source_has_no_feature_if_and_no_tool_function() {
    let src = include_str!("../src/tools/mod.rs");
    let mut checked = vec!["build_with", "build_from"];
    checked.extend(private_fns(src));
    let mut faults = Vec::new();
    for f in &checked {
        let b = body(src, f);
        for (i, _) in b.match_indices("features.") {
            if !b[i + "features.".len()..].starts_with("toggle(") {
                faults.push(format!("{f}: reads a field of Features"));
            }
        }
        for banned in ["lists_compact_tool", "compact::", "results::", "work::", "workspace_down::", "mail::", "Compact"] {
            if has_word(b, banned) {
                faults.push(format!("{f}: names `{banned}`"));
            }
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
    let b = body(src, "build_with");
    assert!(b.contains("build_from") && b.contains("TOOLS"), "build_with calls build_from with TOOLS: {b}");
}

#[test]
fn toolbuild_results_off_does_not_call_the_closure() {
    let called = Cell::new(false);
    let work = Cell::new(false);
    let c = ctx(agent("claude-code"), |f| f.results = false);
    let t = tools::build_with(&c, fake(&called, &["result_view"]), fake(&work, &[])).unwrap();
    assert!(!called.get());
    assert!(work.get());
    assert_eq!(names(&t), ["compact"]);
}

#[test]
fn toolbuild_results_on_without_a_session_calls_the_closure_and_lists_its_tools() {
    let called = Cell::new(false);
    let work = Cell::new(false);
    let c = ctx(agent("claude-code"), |_| {});
    let t = tools::build_with(&c, fake(&called, &["result_view", "result_tree"]), fake(&work, &[])).unwrap();
    assert!(called.get());
    assert_eq!(names(&t), ["compact", "result_view", "result_tree"]);
}

#[test]
fn toolbuild_closure_rows_read_the_ctx_toggle() {
    let root = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(root.path().join("session"));
    dir.create().unwrap();
    let view = SessionView::default();
    assert!(!view.results);
    view.save(&dir).unwrap();
    let called = Cell::new(false);
    let work = Cell::new(false);
    let c = McpCtx { agent: agent("claude-code"), features: Features { results: true, ..Default::default() }, session_dir: Some(dir) };
    let t = tools::build_with(&c, fake(&called, &["result_view"]), fake(&work, &[])).unwrap();
    assert!(called.get(), "the closure follows the McpCtx value, not the view");
    assert!(names(&t).contains(&"result_view".to_string()), "{:?}", names(&t));
}

#[test]
fn toolbuild_a_make_tool_not_of_its_row_is_an_error() {
    let table = [ToolGroup { names: &["compact"], make: |_| vec![Box::new(Named("mail_send"))], defs: compact::defs }];
    let c = ctx(agent("claude-code"), |_| {});
    let e = tools::build_from(&c, &table, never, never).err().expect("a tool not of its row is refused").to_string();
    assert!(e.contains("mail_send") && e.contains("compact"), "{e}");
}

#[test]
fn toolbuild_a_row_with_no_listed_name_does_not_call_make() {
    let table = [ToolGroup { names: &["workspace_down"], make: |_| panic!("make of a row with no listed name"), defs: |_| Vec::new() }];
    let c = ctx(agent("claude-code"), |f| f.workspace_tool = true);
    let t = tools::build_from(&c, &table, never, never).unwrap();
    assert!(t.is_empty());
}

#[test]
fn toolbuild_tools_follow_order_tools() {
    let table = [row("work_begin"), row("result_view"), row("compact")];
    let r = Cell::new(false);
    let w = Cell::new(false);
    let c = ctx(agent("claude-code"), |_| {});
    let t = tools::build_from(&c, &table, fake(&r, &["result_tree", "zz_two"]), fake(&w, &["work_verdict", "work_begin", "zz_one"])).unwrap();
    assert_eq!(names(&t), ["compact", "result_tree", "work_begin", "work_verdict", "zz_one", "zz_two"]);
}

#[test]
fn toolbuild_two_tools_of_one_name_are_refused_with_the_text_of_today() {
    let r = Cell::new(false);
    let w = Cell::new(false);
    let c = ctx(agent("claude-code"), |_| {});
    let e = tools::build_with(&c, fake(&r, &["compact"]), fake(&w, &[])).err().expect("a duplicate is refused");
    assert_eq!(e.to_string(), "zygo mcp: two tools are named `compact`");
}

#[test]
fn toolbuild_with_host_lists_the_goldens_names_for_a_member() {
    let root = tempfile::tempdir().unwrap();
    let a = agent("claude-code");
    let s = session_kinds::make("member", a, root.path());
    let c = McpCtx { agent: a, features: s.features.clone(), session_dir: s.session_dir.clone() };
    let mut got = tools::with_host(&c, |h| h.listed_names(Contribution::Tool));
    got.sort_by_key(|n| order::TOOLS.iter().position(|t| t == n).unwrap());
    assert_eq!(got, session_kinds::golden_names(a, "member"));
}
