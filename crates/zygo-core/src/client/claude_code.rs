//! Claude Code's descriptor and its pure functions.

use serde_json::{json, Value};

use super::{AliasRole, ClientSpec, Dialect, ModelAlias, SessionText};
use crate::hook::HookReply;

pub(super) static SPEC: ClientSpec = ClientSpec {
    id: "claude-code",
    name: "Claude Code",
    program: "claude",
    verb: "claude",
    config_dir: ".claude",
    install_hint: "zygo: claude not found on PATH; install Claude Code: https://code.claude.com/docs/en/setup",
    min_version: "2.1.328",
    supported: true,
    status_line: true,
    hook_input,
    dialect: Dialect::Anthropic,
    request_class_header: Some("x-claude-code-request-class"),
    compaction_header: Some("x-claude-code-compaction"),
    agent_id_header: Some("x-claude-code-agent-id"),
    agent_type_header: Some("x-claude-code-agent-type"),
    window_rewrite: true,
    passthrough_credential: Some("claude-ai"),
    cache_markers: false,
    redact_skip_tags: &[],
    redact_harness_prefixes: &[
        "<system-reminder>",
        "<bash-stdout>",
        "<bash-stderr>",
        "<system-update>",
        "Stop hook feedback:",
        "SubagentStop hook feedback:",
    ],
    redact_harness_spans: &["command-name"],
    mcp_server,
    lists_compact_tool: true,
    hook_output,
    session_text: SessionText::StartHook,
    model_aliases: &[
        ModelAlias { alias: "haiku", role: AliasRole::Role("read") },
        ModelAlias { alias: "sonnet", role: AliasRole::Role("code") },
        ModelAlias { alias: "opus", role: AliasRole::Premium },
        ModelAlias { alias: "fable", role: AliasRole::Role("design") },
    ],
    blocks_prompt_while_stopping: true,
};

/// The server of `name` when it is the MCP tool `tool` in Claude Code's form `mcp__<server>__<tool>`.
pub(super) fn mcp_server<'a>(name: &'a str, tool: &str) -> Option<&'a str> {
    name.strip_suffix(tool)?.strip_prefix("mcp__")?.strip_suffix("__")
}

/// Claude Code's hook JSON is the common form: it is returned unchanged.
pub(super) fn hook_input(v: Value) -> Value {
    v
}

/// Claude Code's hook output of `r`: `hookSpecificOutput` for context, a refusal and a tool output, `decision` for a block.
pub(super) fn hook_output(r: &HookReply<'_>) -> Value {
    match *r {
        HookReply::Context { event, text } => {
            json!({"hookSpecificOutput": {"hookEventName": event, "additionalContext": text}})
        }
        HookReply::Deny { reason } => json!({"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }}),
        HookReply::Block { reason, suppress_prompt: false } => json!({"decision": "block", "reason": reason}),
        HookReply::Block { reason, suppress_prompt: true } => json!({
            "decision": "block",
            "reason": reason,
            "hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "suppressOriginalPrompt": true},
        }),
        HookReply::ToolOutput { output, context: None } => {
            json!({"hookSpecificOutput": {"hookEventName": "PostToolUse", "updatedToolOutput": output}})
        }
        HookReply::ToolOutput { output, context: Some(m) } => json!({"hookSpecificOutput": {
            "hookEventName": "PostToolUse",
            "updatedToolOutput": output,
            "additionalContext": m,
        }}),
    }
}
