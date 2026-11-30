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
