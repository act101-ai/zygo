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
    assert_eq!(c.model_aliases, &[
        ModelAlias { alias: "haiku", role: AliasRole::Role("read") },
        ModelAlias { alias: "sonnet", role: AliasRole::Role("code") },
        ModelAlias { alias: "opus", role: AliasRole::Premium },
        ModelAlias { alias: "fable", role: AliasRole::Role("design") },
    ]);
    let o = spec("opencode");
    assert_eq!(o.session_text, SessionText::PerRequest);
    assert!(!o.blocks_prompt_while_stopping);
    assert!(o.model_aliases.is_empty());
}

#[test]
fn hook_output_renders_each_reply_in_the_claude_code_shape() {
    let u = json!({"stdout": "v", "stderr": ""});
    for id in ["claude-code", "opencode"] {
        let r = spec(id).hook_output;
        for e in ["SessionStart", "SubagentStart", "UserPromptSubmit", "PostToolUse", "PreToolUse", "SubagentStop"] {
            assert_eq!(r(&HookReply::Context { event: e, text: "T" }),
                json!({"hookSpecificOutput": {"hookEventName": e, "additionalContext": "T"}}), "{id} {e}");
        }
        assert_eq!(r(&HookReply::Deny { reason: "R" }),
            json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": "R"}}), "{id}");
        assert_eq!(r(&HookReply::Block { reason: "R", suppress_prompt: false }), json!({"decision": "block", "reason": "R"}), "{id}");
        assert_eq!(r(&HookReply::Block { reason: "R", suppress_prompt: true }),
            json!({"decision": "block", "reason": "R", "hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "suppressOriginalPrompt": true}}), "{id}");
        assert_eq!(r(&HookReply::ToolOutput { output: &u, context: None }),
            json!({"hookSpecificOutput": {"hookEventName": "PostToolUse", "updatedToolOutput": u}}), "{id}");
        assert_eq!(r(&HookReply::ToolOutput { output: &u, context: Some("M") }),
            json!({"hookSpecificOutput": {"hookEventName": "PostToolUse", "updatedToolOutput": u, "additionalContext": "M"}}), "{id}");
    }
}
