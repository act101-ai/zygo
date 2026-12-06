//! The Claude Code hook wiring against the module declarations (feature modules design FM§6.6, acceptance items 12
//! and 15).

mod wiring_kinds;

use std::path::Path;

use serde_json::Value;
use wiring_kinds::{view, KINDS};
use zygo_core::module::tools::SERVER;
use zygo_core::module::{declared, gate_of, order, tool_decl, Contribution, HostCtx, Toggles, PLUGIN_TOOLS};
use zygo_core::overrides::Overrides;
use zygo_core::Agent;

/// The source of the Claude Code adapter names no model-visible tool (FM§6.6 rule 2, item 12): no quoted tool name,
/// no client tool name and no constant that is a tool name behind an identifier.
#[test]
fn wiring_source_names_no_tool() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/client/claude_code/mod.rs");
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let words: Vec<&str> = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).collect();
    let mut found = vec![];
    for name in declared(Contribution::Tool) {
        if text.contains(&format!("\"{name}\"")) {
            found.push(format!("\"{name}\""));
        }
        // The constant of a tool name has the name in upper case (`work_begin`: `WORK_BEGIN`).
        let ident = name.to_ascii_uppercase();
        if words.contains(&ident.as_str()) {
            found.push(ident);
        }
    }
    if text.contains("mcp__") {
        found.push("mcp__".into());
    }
    assert!(found.is_empty(), "{} names tools: {found:?}", p.display());
}

/// For each launch kind of HC-2, the tool-bound `PreToolUse` entries of the stored settings file are the entries of
/// the declarations (FM§6.6 rule 2, item 15): for each listed tool of `order::TOOLS` with a `before`, in that order,
/// directly after the `guard` entry.
#[test]
fn wiring_tool_entries_follow_the_declarations() {
    let agent = "claude-code".parse::<Agent>().unwrap();
    for launch in KINDS {
        let v = view(launch.kind);
        let config = |_: &str| None;
        let view_source = || Some(&v);
        let overrides_source = || None::<&Overrides>;
        let host = HostCtx::new(agent, true, Toggles::new(&config, &view_source, &overrides_source));
        let mut expected = vec![];
        for name in order::TOOLS {
            // A tool of a plugin of the default set whose module left with no descriptor (`PLUGIN_TOOLS` with no
            // `PLUGIN_DECLS` entry, PH§6.13: `compact`, the mail tools, `workspace_down`) has no declaration, so no
            // tool-bound entry.
            let Some(decl) = tool_decl(name) else {
                assert!(PLUGIN_TOOLS.iter().any(|(t, _)| t == name), "tool {name} is not declared");
                continue;
            };
            let (module, _) = gate_of(Contribution::Tool, name).unwrap();
            if let Some(c) = decl.before {
                if host.listed(module, &decl.gate) {
                    expected.push(((agent.spec().mcp_tool)(SERVER, name), format!("<ZYGO> hook {} --event {}", c.hook, c.event)));
                }
            }
        }
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/claude_code").join(launch.file);
        let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let s: Value = serde_json::from_str(&text).unwrap();
        let pre: Vec<(String, String)> = s["hooks"]["PreToolUse"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["matcher"].as_str().unwrap_or_default().to_string(), e["hooks"][0]["command"].as_str().unwrap().to_string()))
            .collect();
        let guard = pre.iter().position(|(_, c)| c == "<ZYGO> hook guard").unwrap_or_else(|| panic!("{}: no guard entry", launch.kind));
        let prefix = (agent.spec().mcp_tool)(SERVER, "");
        let got: Vec<(String, String)> =
            pre[guard + 1..].iter().take_while(|(m, _)| m.starts_with(&prefix) && m.len() > prefix.len()).cloned().collect();
        assert_eq!(got, expected, "{}", launch.kind);
        if launch.kind == "units-off" {
            assert!(expected.is_empty(), "units-off: {expected:?}");
        } else {
            assert!(!expected.is_empty(), "{}: no tool-bound entry, so the test compares nothing", launch.kind);
        }
    }
}
