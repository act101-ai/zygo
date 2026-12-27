//! Antigravity's native client descriptor.

use serde_json::{json, Value};

use super::{flag, ArgClass, ArgFlag, Arity, ClientSpec, Dialect, HookReply, LiveWindow, PluginForm, PrintMode, ResumeKind, SessionText, TurnEnd};

pub(super) static SPEC: ClientSpec = ClientSpec {
    id: "agy",
    name: "Antigravity",
    program: "agy",
    verb: "agy",
    config_dir: ".antigravity",
    install_hint: "zygo: agy was not found on PATH; install Antigravity",
    min_version: "1.6.1",
    max_version: None,
    refuse_below: None,
    supported: true,
    announces_own_updates: true,
    release_source: None,
    status_line: false,
    hook_input,
    dialect: Some(Dialect::Anthropic),
    request_class_header: None,
    compaction_header: None,
    agent_id_header: None,
    agent_type_header: None,
    window_rewrite: false,
    passthrough_credential: None,
    cache_markers: false,
    redact_skip_tags: &[],
    redact_harness_prefixes: &[],
    redact_harness_spans: &[],
    mcp_server: |_, _| None,
    mcp_tool: |_, _| String::new(),
    lists_compact_tool: false,
    hook_output: |reply| match reply {
        HookReply::Block { reason, .. } => json!({"decision": "continue", "reason": reason}),
        HookReply::Deny { reason } => json!({"decision": "deny", "reason": reason}),
        HookReply::Context { text, .. } => json!({
            "injectSteps": [{"systemMessage": {"systemMessage": text}}]
        }),
        _ => Value::Null,
    },
    session_text: SessionText::StartHook,
    model_aliases: &[],
    blocks_prompt_while_stopping: false,
    arg_flags: ARG_FLAGS,
    cluster_value: |_, letter, rest| {
        if letter == 'r' && !rest.is_empty() {
            Some(rest.strip_prefix('=').map_or(("", rest), |value| ("=", value)))
        } else {
            None
        }
    },
    unlisted_takes_value: |_, _| false,
    subcommand: |_| None,
    session_args_after: &[],
    session_id_flags: &["--conversation"],
    print_mode: PrintMode::Flags(&["-p", "--print"]),
    events_off: |_, _| false,
    bare_env: None,
    resume: ResumeKind::Capture,
    config_dir_env: None,
    turn_end: TurnEnd::Unavailable,
    plugin_form: PluginForm::Converted,
    installed_plugins: None,
    env_deny: &[
        "AGY_LLM_GATEWAY_API_KEY",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_USE_FOUNDRY",
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
        "GOOGLE_GEMINI_BASE_URL",
        "AGY_ADC_AUTH",
    ],
    env_markers: &[],
    env_set: &[],
    live_window: LiveWindow::Refused("Antigravity does not support changing the live window"),
    explicit_profile_proxy: true,
};

/// `fixtures/agy/help.txt` (Antigravity 1.6.1): flags that take a value or are session/print arguments.
const ARG_FLAGS: &[ArgFlag] = &[
    flag(&["-c", "--continue"], Arity::None, ArgClass::Session),
    flag(&["-r", "--resume", "--conversation"], Arity::Required, ArgClass::Session),
    flag(&["-p", "--print"], Arity::None, ArgClass::Remove),
    flag(&["--prompt"], Arity::Required, ArgClass::Remove),
    flag(&["--settings"], Arity::Required, ArgClass::PathOrInline),
    flag(&["--add-dir"], Arity::Required, ArgClass::Path),
    flag(&["--model"], Arity::Required, ArgClass::Keep),
    flag(&["--effort"], Arity::Required, ArgClass::Keep),
    flag(&["--agent"], Arity::Required, ArgClass::Keep),
    flag(&["--mode"], Arity::Required, ArgClass::Keep),
    flag(&["--project"], Arity::Required, ArgClass::Keep),
    flag(&["--log-file"], Arity::Required, ArgClass::Path),
    flag(&["--output-format"], Arity::Required, ArgClass::Keep),
    flag(&["--input-format"], Arity::Required, ArgClass::Keep),
    flag(&["--print-timeout"], Arity::Required, ArgClass::Keep),
    flag(&["--json-schema"], Arity::Required, ArgClass::PathOrInline),
];

fn normalize_tool_name(name: &str) -> &str {
    match name {
        "run_command" => "Bash",
        "write_to_file" => "Write",
        "replace_file_content" | "multi_replace_file_content" => "Edit",
        "view_file" | "read_file" => "Read",
        "grep_search" => "Grep",
        "find_by_name" => "Glob",
        other => other,
    }
}

/// Keeps all original AGY camelCase fields intact while populating the common snake_case fields
/// (`hook_event_name`, `session_id`, `agent_id`, `tool_name`, `tool_input`) when absent.
fn hook_input(mut value: Value) -> Value {
    let Some(obj) = value.as_object_mut() else {
        return value;
    };
    if !obj.contains_key("hook_event_name")
        && let Some(event) = obj.get("hookEventName").and_then(Value::as_str).map(str::to_owned)
    {
        obj.insert("hook_event_name".into(), Value::String(event));
    }
    let conv = obj.get("conversationId").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    let root = obj.get("rootConversationId").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    if !obj.contains_key("session_id")
        && let Some(id) = conv.clone()
    {
        obj.insert("session_id".into(), Value::String(id));
    }
    if !obj.contains_key("agent_id")
        && let (Some(c), Some(r)) = (conv, root)
        && !c.eq_ignore_ascii_case(&r)
    {
        obj.insert("agent_id".into(), Value::String(c));
    }
    let tool_call = obj.get("toolCall").and_then(Value::as_object).cloned();
    if let Some(tc) = tool_call {
        if !obj.contains_key("tool_name")
            && let Some(name) = tc.get("name").and_then(Value::as_str)
        {
            obj.insert("tool_name".into(), Value::String(normalize_tool_name(name).to_owned()));
        }
        if !obj.contains_key("tool_input")
            && let Some(args) = tc.get("args").and_then(Value::as_object)
        {
            let mut input = args.clone();
            if !input.contains_key("command")
                && let Some(cmd) = args.get("CommandLine").cloned()
            {
                input.insert("command".into(), cmd);
            }
            if !input.contains_key("file_path")
                && let Some(path) = args.get("TargetFile").or_else(|| args.get("AbsolutePath")).or_else(|| args.get("Path")).cloned()
            {
                input.insert("file_path".into(), path);
            }
            if !input.contains_key("path")
                && let Some(path) = args.get("SearchPath").cloned()
            {
                input.insert("path".into(), path);
            }
            obj.insert("tool_input".into(), Value::Object(input));
        }
    }
    value
}
