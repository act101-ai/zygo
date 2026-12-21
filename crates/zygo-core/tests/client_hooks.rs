use serde_json::json;
use zygo_core::client::{AliasRole, ModelAlias, SessionText};
use zygo_core::hook::HookReply;
use zygo_core::{Agent, ClientSpec};

fn spec(id: &str) -> &'static ClientSpec {
    id.parse::<Agent>().unwrap().spec()
}

#[test]
fn client_specs_hold_the_concern_4_values() {
    let c = spec("claude-code");
    assert_eq!(c.session_text, SessionText::StartHook);
    assert!(c.blocks_prompt_while_stopping);
    assert_eq!(
        c.model_aliases,
        &[
            ModelAlias { alias: "haiku", role: AliasRole::Role("read") },
            ModelAlias { alias: "sonnet", role: AliasRole::Role("code") },
            ModelAlias { alias: "opus", role: AliasRole::Premium },
            ModelAlias { alias: "fable", role: AliasRole::Role("design") },
        ]
    );
    let o = spec("opencode");
    assert_eq!(o.session_text, SessionText::PerRequest);
    assert!(!o.blocks_prompt_while_stopping);
    assert!(o.model_aliases.is_empty());
}

/// The bytes (key order included) of each reply, compared as strings (review round 2 F2). The literals are the
/// renders of the code at 523402a0, as `crates/zygo-hooks/tests/hook_render.rs` pins them.
#[test]
fn hook_output_renders_each_reply_in_the_claude_code_shape() {
    let u = json!({"stdout": "v", "stderr": ""});
    for id in ["claude-code", "opencode"] {
        let r = |reply: &HookReply<'_>| (spec(id).hook_output)(reply).to_string();
        for e in ["SessionStart", "SubagentStart", "UserPromptSubmit", "PostToolUse", "PreToolUse", "SubagentStop"] {
            assert_eq!(
                r(&HookReply::Context { event: e, text: "T" }),
                format!(r#"{{"hookSpecificOutput":{{"hookEventName":"{e}","additionalContext":"T"}}}}"#),
                "{id} {e}"
            );
        }
        assert_eq!(
            r(&HookReply::Deny { reason: "R" }),
            r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"R"}}"#,
            "{id}"
        );
        assert_eq!(r(&HookReply::Block { reason: "R", suppress_prompt: false }), r#"{"decision":"block","reason":"R"}"#, "{id}");
        assert_eq!(
            r(&HookReply::Block { reason: "R", suppress_prompt: true }),
            r#"{"decision":"block","reason":"R","hookSpecificOutput":{"hookEventName":"UserPromptSubmit","suppressOriginalPrompt":true}}"#,
            "{id}"
        );
        assert_eq!(
            r(&HookReply::ToolOutput { output: &u, context: None }),
            r#"{"hookSpecificOutput":{"hookEventName":"PostToolUse","updatedToolOutput":{"stdout":"v","stderr":""}}}"#,
            "{id}"
        );
        assert_eq!(
            r(&HookReply::ToolOutput { output: &u, context: Some("M") }),
            r#"{"hookSpecificOutput":{"hookEventName":"PostToolUse","updatedToolOutput":{"stdout":"v","stderr":""},"additionalContext":"M"}}"#,
            "{id}"
        );
    }
}

fn oc_normalize(v: serde_json::Value) -> serde_json::Value {
    (spec("opencode").hook_input)(v)
}

/// OC-5, V§6.4.2: the V2 payload `{ input, output }`. `shell` is `Bash`, and only `shell` (and the 1.x alias `bash`)
/// gets `tool_response.stdout`; an MCP tool and `subagent` keep their names and get no `tool_response`.
#[test]
fn oc2_plugin_normalize_maps_shell_to_bash_with_its_response() {
    let input = json!({"tool": "shell", "sessionID": "ses-2", "callID": "c1", "agent": "build"});
    let before = json!({"input": input, "output": {"args": {"command": "ls"}}, "cwd": "/r"});
    assert_eq!(oc_normalize(before), json!({"tool_name": "Bash", "hook_event_name": "PreToolUse", "tool_input": {"command": "ls"}, "cwd": "/r"}));
    for tool in ["shell", "bash"] {
        let after = json!({
            "input": {"tool": tool, "sessionID": "ses-2", "callID": "c1", "agent": "build", "args": {"command": "ls"}, "status": "completed"},
            "output": {"output": "a\n"},
        });
        assert_eq!(
            oc_normalize(after),
            json!({"tool_name": "Bash", "hook_event_name": "PostToolUse", "tool_input": {"command": "ls"}, "tool_response": {"stdout": "a\n"}}),
            "{tool}"
        );
    }
    for tool in ["zygo_probe_tool", "subagent", "execute"] {
        let after = json!({
            "input": {"tool": tool, "sessionID": "ses-2", "callID": "c1", "agent": "build", "args": {}, "status": "completed"},
            "output": {"output": ""},
        });
        let n = oc_normalize(after);
        assert_eq!(n["tool_name"], tool);
        assert_eq!(n["hook_event_name"], "PostToolUse");
        assert!(n.get("tool_response").is_none(), "{tool}");
    }
}

/// OC-5, premise PV3 (`fails`): the keys of the 2.x edit tools map to the keys that the hook `guard` reads. `path` is a
/// file only for `edit` and `write`; for `grep` and `glob` it is a folder and stays.
#[test]
fn oc2_plugin_normalize_maps_the_pv3_keys() {
    let pre = |tool: &str, args: serde_json::Value| oc_normalize(json!({"input": {"tool": tool}, "output": {"args": args}}))["tool_input"].clone();
    assert_eq!(
        pre("edit", json!({"path": "a.rs", "oldString": "x", "newString": "y", "replaceAll": true})),
        json!({"file_path": "a.rs", "old_string": "x", "new_string": "y", "replace_all": true})
    );
    assert_eq!(
        pre("edit", json!({"filePath": "a.rs", "oldString": "x", "newString": "y"})),
        json!({"file_path": "a.rs", "old_string": "x", "new_string": "y"})
    );
    assert_eq!(pre("write", json!({"path": "b.rs", "content": "z"})), json!({"file_path": "b.rs", "content": "z"}));
    assert_eq!(pre("grep", json!({"path": "src", "pattern": "p"})), json!({"path": "src", "pattern": "p"}));
    assert_eq!(pre("glob", json!({"path": "src", "pattern": "*"})), json!({"path": "src", "pattern": "*"}));
    // A present Claude Code key wins.
    assert_eq!(pre("edit", json!({"path": "a", "file_path": "b"})), json!({"path": "a", "file_path": "b"}));
}

#[test]
fn agy_descriptor_supports_start_hook_deny_and_hook_input_normalization() {
    let a = spec("agy");
    assert!(a.supported);
    assert_eq!(a.session_text, SessionText::StartHook);
    assert_eq!((a.hook_output)(&HookReply::Deny { reason: "blocked" }), json!({"decision": "deny", "reason": "blocked"}));
    assert_eq!(
        (a.hook_output)(&HookReply::Context { event: "SessionStart", text: "hello" }),
        json!({"injectSteps": [{"systemMessage": {"systemMessage": "hello"}}]})
    );

    let main_ev = (a.hook_input)(json!({
        "hookEventName": "PreToolUse",
        "conversationId": "11111111-1111-4111-8111-111111111111",
        "rootConversationId": "11111111-1111-4111-8111-111111111111",
        "toolCall": {"id": "c1", "name": "run_command", "args": {"CommandLine": "cargo test"}}
    }));
    assert_eq!(main_ev["hook_event_name"], "PreToolUse");
    assert_eq!(main_ev["session_id"], "11111111-1111-4111-8111-111111111111");
    assert!(main_ev.get("agent_id").is_none());
    assert_eq!(main_ev["tool_name"], "Bash");
    assert_eq!(main_ev["tool_input"]["command"], "cargo test");

    let child_ev = (a.hook_input)(json!({
        "hookEventName": "PreToolUse",
        "conversationId": "22222222-2222-4222-8222-222222222222",
        "rootConversationId": "11111111-1111-4111-8111-111111111111",
        "toolCall": {"id": "c2", "name": "read_file", "args": {"Path": "/tmp/a.rs"}}
    }));
    assert_eq!(child_ev["agent_id"], "22222222-2222-4222-8222-222222222222");
    assert_eq!(child_ev["tool_name"], "Read");
    assert_eq!(child_ev["tool_input"]["file_path"], "/tmp/a.rs");
}
