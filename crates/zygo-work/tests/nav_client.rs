mod common {
    pub mod work_plugin;
}

use std::path::Path;

use serde_json::{json, Value};
use zygo_config::Merged;
use zygo_core::hook::HookInput;
use zygo_core::session_dir::SessionDir;
use zygo_core::Agent;
use zygo_work::hooks::{self, HookCtx};
use zygo_work::{log, WorkItem};

fn no_config(_: &Path) -> Option<Merged> {
    None
}
fn no_item(_: &Path, _: &Merged) -> Option<WorkItem> {
    None
}
fn no_warn(_: &str) {}

/// True when one `PostToolUse` call of `tool` with `{"path": "src/lib.rs"}`, in a session of the client `id`,
/// writes a `navigated` line to the lead's work log.
fn navigated(id: &str, tool: &str) -> bool {
    navigated_with(id, tool, json!({"path": "src/lib.rs"}))
}

/// [`navigated`] with the tool input `input`.
fn navigated_with(id: &str, tool: &str, input: Value) -> bool {
    let t = tempfile::tempdir().unwrap();
    let sd = SessionDir::new(t.path().join("S1"));
    sd.create().unwrap();
    common::work_plugin::save(&sd);
    let ctx = HookCtx {
        session_dir: &sd,
        session: "S1".into(),
        usage_db: t.path().join("usage.db"),
        now: 1000,
        config: &no_config,
        item: &no_item,
        warn: &no_warn,
        temp_roots: vec![],
    };
    let v = json!({"session_id": "S1", "hook_event_name": "PostToolUse", "tool_name": tool,
        "tool_input": input, "tool_response": {}, "cwd": t.path().to_str().unwrap()});
    let input = HookInput::parse(id.parse::<Agent>().unwrap(), v.to_string().as_bytes()).unwrap();
    hooks::post_tool_with(&input, &ctx).unwrap();
    std::fs::read_to_string(log::log_path(&sd.work(), "main"))
        .unwrap_or_default()
        .lines()
        .any(|l| serde_json::from_str::<Value>(l).unwrap()["t"] == "navigated")
}

#[test]
fn navigation_reads_the_client_tool_names() {
    for (id, tool, want) in [
        ("claude-code", "mcp__act-lite__skeleton", true),
        ("claude-code", "mcp__plugin_act101_act-lite__symbols_batch", true),
        ("claude-code", "act-lite_skeleton", false),
        ("opencode", "act-lite_skeleton", true),
        ("opencode", "act101-act-lite_symbols_batch", true),
        ("opencode", "act-lite_repo_outline", true),
        ("opencode", "mcp__act-lite__skeleton", false),
        ("opencode", "act-lite__skeleton", false),
        ("opencode", "other_skeleton", false),
    ] {
        assert_eq!(navigated(id, tool), want, "{id} {tool}");
    }
}

/// NP-1 (navigation plugin choice design NP§6.3, §10.5; NP§13 item 1): a call of an act101 navigation tool, with its
/// path key, is a navigation call; a tool of another server or another act101 tool is not.
#[test]
fn np_nav_act101_tool_names() {
    for (id, tool, input, want) in [
        ("claude-code", "mcp__plugin_act101_act101__skeleton", json!({"file": "src/lib.rs"}), true),
        ("opencode", "act101-act101_symbols_batch", json!({"files": ["src/lib.rs"]}), true),
        ("claude-code", "mcp__plugin_act101_act101__repo_outline", json!({"path": "src"}), true),
        ("claude-code", "mcp__plugin_act101_other__skeleton", json!({"file": "src/lib.rs"}), false),
        ("claude-code", "mcp__plugin_act101_act101__definition", json!({"file": "src/lib.rs"}), false),
    ] {
        assert_eq!(navigated_with(id, tool, input), want, "{id} {tool}");
    }
}
