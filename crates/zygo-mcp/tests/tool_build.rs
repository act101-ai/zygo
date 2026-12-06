//! `build_with` lists the tools through the gate and the table `TOOLS` (feature modules design FM§6.4, acceptance
//! items 4, 5 and 6).

mod session_kinds;

use std::cell::Cell;

use zygo_config::Features;
use zygo_core::module::{gate_of, order, Contribution};
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_mcp::tool::{Tool, ToolDef, ToolError};
use zygo_mcp::tools::{self, ToolGroup, TOOLS};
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

/// The words that can come before `fn` in a function header.
const QUALIFIERS: &[&str] = &["pub", "pub(crate)", "pub(super)", "const", "async", "unsafe", "extern", "\"C\"", "\"Rust\""];

/// The name of the function that `line` declares: `fn` at any indent, after any visibility and qualifier words.
fn fn_name(line: &str) -> Option<&str> {
    let mut rest = line.trim_start();
    loop {
        if let Some(r) = rest.strip_prefix("fn ") {
            let r = r.trim_start();
            return Some(&r[..r.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(r.len())]);
        }
        let word = QUALIFIERS.iter().find(|q| rest.starts_with(**q) && rest[q.len()..].starts_with(char::is_whitespace))?;
        rest = rest[word.len()..].trim_start();
    }
}

/// The body of the function `name` of `src`: the text from the first `{` after its header to its `}`.
fn body<'s>(src: &'s str, name: &str) -> &'s str {
    let mut at = 0;
    let header = src
        .split_inclusive('\n')
        .find_map(|l| {
            let start = at;
            at += l.len();
            (fn_name(l) == Some(name)).then_some(start)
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

/// The names of the functions of `src`, at any indent and with any visibility.
fn fns(src: &str) -> Vec<&str> {
    src.lines().filter_map(fn_name).collect()
}

/// The tool modules of `crates/zygo-mcp/src/tools/`.
/// The tool `compact` is a tool of the plugin `zygo-compact` (plugin host design PH§6.1), not of this crate.
const TOOL_MODULES: &[&str] = &["results", "work", "workspace_down", "mail"];

/// `needle` occurs in `text` with no identifier character before it.
fn has_word(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(i, _)| !text[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_'))
}

#[test]
fn toolbuild_source_has_no_feature_if_and_no_tool_function() {
    let src = include_str!("../src/tools/mod.rs");
    // Each function but `build`, which names the two closures of today (`results::tools`, `work::tools`).
    let checked: Vec<&str> = fns(src).into_iter().filter(|f| *f != "build").collect();
    for f in ["build_with", "build_from", "with_host"] {
        assert!(checked.contains(&f), "fn {f} is checked: {checked:?}");
    }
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
        // A literal toggle key, a `Features` value, a read of a descriptor.
        for banned in ["toggle(\"", "Features {", ".spec()"] {
            if b.contains(banned) {
                faults.push(format!("{f}: holds `{banned}`"));
            }
        }
    }
    for l in src.lines().map(str::trim).filter(|l| (l.starts_with("use ") || l.starts_with("pub use ")) && l.contains(" as ")) {
        if TOOL_MODULES.iter().any(|m| has_word(l, m)) {
            faults.push(format!("a use line renames a tool module: {l}"));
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
    assert!(names(&t).is_empty(), "{:?}", names(&t));
}

#[test]
fn toolbuild_results_on_without_a_session_calls_the_closure_and_lists_its_tools() {
    let called = Cell::new(false);
    let work = Cell::new(false);
    let c = ctx(agent("claude-code"), |_| {});
    let t = tools::build_with(&c, fake(&called, &["result_view", "result_tree"]), fake(&work, &[])).unwrap();
    assert!(called.get());
    assert_eq!(names(&t), ["result_view", "result_tree"]);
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
    let root = tempfile::tempdir().unwrap();
    let a = agent("claude-code");
    let s = session_kinds::make("member", a, root.path());
    let c = McpCtx { agent: a, features: s.features.clone(), session_dir: s.session_dir.clone() };
    let table = [ToolGroup { names: &["plan_status"], make: |_| vec![Box::new(Named("mail_send"))], defs: |_| Vec::new() }];
    let e = tools::build_from(&c, &table, never, never).err().expect("a tool not of its row is refused").to_string();
    assert_eq!(e, "zygo mcp: the row `plan_status` made the tool `mail_send`, which is not a name of the row");
}

#[test]
fn toolbuild_a_row_with_no_listed_name_does_not_call_make() {
    // PH-23: `workspace_down` is a plugin tool with a core shim, whose `make` is the gate; `plan_status` with no session
    // is a declared tool that is not listed.
    let table = [ToolGroup { names: &["plan_status"], make: |_| panic!("make of a row with no listed name"), defs: |_| Vec::new() }];
    let c = ctx(agent("claude-code"), |_| {});
    let t = tools::build_from(&c, &table, never, never).unwrap();
    assert!(t.is_empty());
}

#[test]
fn toolbuild_tools_follow_order_tools() {
    let table = [row("work_begin"), row("result_view")];
    let r = Cell::new(false);
    let w = Cell::new(false);
    let c = ctx(agent("claude-code"), |_| {});
    // Seven unlisted names, not in name order, between the listed ones: a sort that is not stable would likely
    // reorder them.
    let work = fake(&w, &["zz_f", "work_verdict", "zz_c", "work_begin", "zz_a"]);
    let results = fake(&r, &["zz_e", "result_tree", "zz_b", "zz_g", "zz_d"]);
    let t = tools::build_from(&c, &table, results, work).unwrap();
    assert_eq!(names(&t), ["result_tree", "work_begin", "work_verdict", "zz_f", "zz_c", "zz_a", "zz_e", "zz_b", "zz_g", "zz_d"]);
}

#[test]
fn toolbuild_two_tools_of_one_name_are_refused_with_the_text_of_today() {
    let r = Cell::new(false);
    let w = Cell::new(false);
    let c = ctx(agent("claude-code"), |_| {});
    let e = tools::build_with(&c, fake(&r, &["result_view", "result_view"]), fake(&w, &[])).err().expect("a duplicate is refused");
    assert_eq!(e.to_string(), "zygo mcp: two tools are named `result_view`");
}

#[test]
fn toolbuild_with_host_lists_the_goldens_names_for_a_member() {
    let root = tempfile::tempdir().unwrap();
    let a = agent("claude-code");
    let s = session_kinds::make("member", a, root.path());
    let c = McpCtx { agent: a, features: s.features.clone(), session_dir: s.session_dir.clone() };
    let mut got = tools::with_host(&c, |h| h.listed_names(Contribution::Tool));
    got.sort_by_key(|n| order::TOOLS.iter().position(|t| t == n).unwrap());
    // The golden lists the plugin tools too (`compact`; PH-21, PH-23: the tools of `PLUGIN_TOOLS`); the host lists only
    // the declared tools: of the modules, and of `PLUGIN_DECLS` (PH-24).
    let modules: Vec<String> = session_kinds::golden_names(a, "member").into_iter().filter(|n| gate_of(Contribution::Tool, n).is_some()).collect();
    assert_eq!(got, modules);
}
