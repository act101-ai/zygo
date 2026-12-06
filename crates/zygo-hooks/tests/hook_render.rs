use serde_json::json;
use zygo_core::hook::{HookOutput, HookReply};
use zygo_core::Agent;
use zygo_hooks::mail::delivery_line;

fn bytes(id: &str, r: &HookReply<'_>) -> String {
    HookOutput::Json((id.parse::<Agent>().unwrap().spec().hook_output)(r)).to_stdout()
}

#[test]
fn hook_output_bytes_equal_the_base_renders() {
    let u = json!({"stdout": "v", "stderr": ""});
    for id in ["claude-code", "opencode"] {
        assert_eq!(
            bytes(id, &HookReply::Context { event: "SessionStart", text: "T" }),
            r#"{"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":"T"}}"#
        );
        assert_eq!(
            bytes(id, &HookReply::Deny { reason: "R" }),
            r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"R"}}"#
        );
        assert_eq!(bytes(id, &HookReply::Block { reason: "R", suppress_prompt: false }), r#"{"decision":"block","reason":"R"}"#);
        assert_eq!(
            bytes(id, &HookReply::Block { reason: "R", suppress_prompt: true }),
            r#"{"decision":"block","reason":"R","hookSpecificOutput":{"hookEventName":"UserPromptSubmit","suppressOriginalPrompt":true}}"#
        );
        assert_eq!(
            bytes(id, &HookReply::ToolOutput { output: &u, context: None }),
            r#"{"hookSpecificOutput":{"hookEventName":"PostToolUse","updatedToolOutput":{"stdout":"v","stderr":""}}}"#
        );
        assert_eq!(
            bytes(id, &HookReply::ToolOutput { output: &u, context: Some("M") }),
            r#"{"hookSpecificOutput":{"hookEventName":"PostToolUse","updatedToolOutput":{"stdout":"v","stderr":""},"additionalContext":"M"}}"#
        );
        // D70: the rewrite of a tool input.
        let i = json!({"command": "x", "run_in_background": true});
        assert_eq!(
            bytes(id, &HookReply::Rewrite { input: &i }),
            r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","updatedInput":{"command":"x","run_in_background":true}}}"#
        );
        // The bytes of `mail::stop_block(3)` at 523402a0 (`mail.rs:119-121`), an independent literal (review round 2 F2).
        assert_eq!(
            bytes(id, &HookReply::Block { reason: &delivery_line(3), suppress_prompt: false }),
            r#"{"decision":"block","reason":"zygo: 3 new messages; read them with mail_read"}"#
        );
    }
}
