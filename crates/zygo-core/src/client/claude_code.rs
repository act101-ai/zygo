//! Claude Code's descriptor and its pure functions.

use serde_json::{json, Value};

use super::{
    flag, AliasRole, ArgClass, ArgFlag, Arity, BareEnv, ClientSpec, Dialect, LiveWindow, ModelAlias, PluginForm, PrintMode, ReleaseSource,
    ResumeKind, SessionText, TurnEnd,
};
use crate::hook::HookReply;

pub(super) static SPEC: ClientSpec = ClientSpec {
    id: "claude-code",
    name: "Claude Code",
    program: "claude",
    verb: "claude",
    config_dir: ".claude",
    install_hint: "zygo: claude not found on PATH; install Claude Code: https://code.claude.com/docs/en/setup",
    min_version: "2.1.332",
    max_version: None,
    refuse_below: None,
    supported: true,
    // Premise PU1 (UP-5, `fixtures/claude-code/update/summary.txt`): the client announces its own updates, and the npm
    // registry `latest` document of its package is its release source.
    announces_own_updates: true,
    release_source: Some(ReleaseSource { url: "https://registry.npmjs.org/@anthropic-ai/claude-code/latest", field: "version" }),
    status_line: true,
    hook_input,
    dialect: Some(Dialect::Anthropic),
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
    mcp_tool,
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
    arg_flags: ARG_FLAGS,
    cluster_value,
    unlisted_takes_value,
    subcommand,
    session_args_after: &[],
    session_id_flags: &["--resume", "--session-id"],
    print_mode: PrintMode::Flags(&["-p", "--print"]),
    events_off,
    bare_env: Some(BareEnv { name: "CLAUDE_CODE_SIMPLE", is_on: simple_mode }),
    resume: ResumeKind::Preassign,
    config_dir_env: Some("CLAUDE_CONFIG_DIR"),
    turn_end: TurnEnd::StopBlock,
    plugin_form: PluginForm::Snapshot,
    installed_plugins: Some(&["plugins", "installed_plugins.json"]),
    env_deny: &["CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY"],
    env_markers: &["CLAUDECODE", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_BRIDGE_SESSION_ID", "CLAUDE_CODE_ENTRYPOINT"],
    env_set: &[
        "ANTHROPIC_BASE_URL",
        "ANTHROPIC_CUSTOM_HEADERS",
        "ANTHROPIC_MODEL",
        "ANTHROPIC_DEFAULT_FABLE_MODEL",
        "ANTHROPIC_DEFAULT_OPUS_MODEL",
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "ANTHROPIC_DEFAULT_HAIKU_MODEL",
        "CLAUDE_CODE_SUBAGENT_MODEL",
        "CLAUDE_CODE_GATEWAY_HINT_HEADERS",
        "CLAUDE_CODE_DISABLE_AGENT_VIEW",
        "DISABLE_LOGIN_COMMAND",
        "DISABLE_LOGOUT_COMMAND",
    ],
    live_window: LiveWindow::Changes,
    explicit_profile_proxy: false,
};

/// fixtures/claude-code/help.txt, and every other root option of Claude Code 2.1.331 that takes a value or must be removed (fixtures/claude-code/options-2.1.331.txt, FIX-31). The table is complete for 2.1.331; a flag that is not here is kept as typed and takes no value (unlisted_takes_value).
const ARG_FLAGS: &[ArgFlag] = &[
    // removed: session, print and prompt-text arguments
    flag(&["-c", "--continue"], Arity::None, ArgClass::Session),
    flag(&["-r", "--resume"], Arity::Optional, ArgClass::Session),
    flag(&["--session-id"], Arity::Required, ArgClass::Session),
    flag(&["--fork-session"], Arity::None, ArgClass::Session),
    flag(&["--from-pr"], Arity::Optional, ArgClass::Session),
    flag(&["--cloud"], Arity::Optional, ArgClass::Session),
    flag(&["--teleport"], Arity::Optional, ArgClass::Session),
    flag(&["--remote"], Arity::Optional, ArgClass::Session), // hidden alias of --cloud (FIX-31 minor 2)
    flag(&["-p", "--print"], Arity::None, ArgClass::Remove),
    // removed booleans (FIX-31 D7): one action and exit, an action that a restore would repeat, data of one launch, or the companion of a removed value flag
    flag(&["--init-only"], Arity::None, ArgClass::Remove), // (b) runs the Setup and SessionStart hooks, then exits
    flag(&["--desktop"], Arity::None, ArgClass::Remove),   // (b) opens the Claude Desktop app in place of the terminal
    flag(&["--bg", "--background"], Arity::None, ArgClass::Remove), // (b) starts the session in the background and returns
    flag(&["--init"], Arity::None, ArgClass::Remove),      // (b) runs the Setup hooks with the init trigger again at each restore
    flag(&["--maintenance"], Arity::None, ArgClass::Remove), // (b) runs the Setup hooks with the maintenance trigger again at each restore
    flag(&["--session-mirror"], Arity::None, ArgClass::Remove), // (a) SDK-internal, set by ProcessTransport
    flag(&["--await-claim"], Arity::None, ArgClass::Remove), // (a) pre-warmed spare of an SDK host
    flag(&["--await-initialize"], Arity::None, ArgClass::Remove), // (a) only from the process that writes the initialize request
    flag(&["--enable-auth-status"], Arity::None, ArgClass::Remove), // (a) auth status messages in SDK mode
    flag(&["--deep-link-origin"], Arity::None, ArgClass::Remove), // (a), (c) a deep-link launch; its value flags are removed
    flag(&["--reply-on-resume"], Arity::None, ArgClass::Remove), // (a), (b) set by /background mid-turn; queries at once on resume
    flag(&["--allow-other-models"], Arity::None, ArgClass::Remove), // (c) goes with --client-data-url, which is removed
    flag(&["--managed-settings-in-initialize"], Arity::None, ArgClass::Remove), // (a), (c) SDK only; requires --await-initialize
    flag(&["--host-auth-is-org-sign-in"], Arity::None, ArgClass::Remove), // (a) desktop hosts only
    flag(&["--ignore-persisted-trust"], Arity::None, ArgClass::Remove), // (a) set by an IDE host for one process
    flag(&["--tmux"], Arity::None, ArgClass::Remove),      // (b), (d) creates a tmux session for the worktree; a restore would create another
    flag(&["--agents-view-if-allowed"], Arity::None, ArgClass::Remove), // (a), (d) opens the agents view in place of a session
    flag(&["--plan-mode-required"], Arity::None, ArgClass::Remove), // (a) passed by a team lead with the teammate identity
    flag(&["--hold-repository-while-parked"], Arity::None, ArgClass::Remove), // (a) sent by a host on a spare
    flag(&["--system-prompt"], Arity::Required, ArgClass::Remove),
    flag(&["--append-system-prompt"], Arity::Required, ArgClass::Remove),
    // path value
    flag(&["--system-prompt-file"], Arity::Required, ArgClass::Path),
    flag(&["--append-system-prompt-file"], Arity::Required, ArgClass::Path),
    // content
    flag(&["--agents"], Arity::Required, ArgClass::Content),
    flag(&["--mcp-config"], Arity::Variadic, ArgClass::Content),
    flag(&["--json-schema"], Arity::Required, ArgClass::Content),
    flag(&["--plugin-url"], Arity::Required, ArgClass::Content),
    // kept, required value
    flag(&["--agent"], Arity::Required, ArgClass::Keep),
    flag(&["--autocompact"], Arity::Required, ArgClass::Keep),
    flag(&["--debug-file"], Arity::Required, ArgClass::Keep),
    flag(&["--effort"], Arity::Required, ArgClass::Keep),
    flag(&["--environment"], Arity::Required, ArgClass::Keep),
    flag(&["--fallback-model"], Arity::Required, ArgClass::Keep),
    flag(&["--input-format"], Arity::Required, ArgClass::Keep),
    flag(&["--max-budget-usd"], Arity::Required, ArgClass::Keep),
    flag(&["--model"], Arity::Required, ArgClass::Keep),
    flag(&["-n", "--name"], Arity::Required, ArgClass::Keep),
    flag(&["--output-format"], Arity::Required, ArgClass::Keep),
    flag(&["--permission-mode"], Arity::Required, ArgClass::Keep),
    flag(&["--permission-prompts"], Arity::Required, ArgClass::Keep),
    flag(&["--plugin-dir"], Arity::Required, ArgClass::Keep),
    flag(&["--remote-control-session-name-prefix"], Arity::Required, ArgClass::Keep),
    flag(&["--setting-sources"], Arity::Required, ArgClass::Keep),
    flag(&["--settings"], Arity::Required, ArgClass::PathOrInline), // inline JSON can hold a key (W-C7, FIX-32 B2)
    flag(&["--system-prompt-snapshot"], Arity::Required, ArgClass::Keep),
    // kept, variadic value
    flag(&["--add-dir"], Arity::Variadic, ArgClass::Keep),
    flag(&["--allowedTools", "--allowed-tools"], Arity::Variadic, ArgClass::Keep),
    flag(&["--betas"], Arity::Variadic, ArgClass::Keep),
    flag(&["--disallowedTools", "--disallowed-tools"], Arity::Variadic, ArgClass::Keep),
    flag(&["--file"], Arity::Variadic, ArgClass::Keep),
    flag(&["--tools"], Arity::Variadic, ArgClass::Keep),
    // kept, optional value
    flag(&["-d", "--debug"], Arity::Optional, ArgClass::Keep),
    flag(&["--prompt-suggestions"], Arity::Optional, ArgClass::Keep),
    flag(&["--remote-control"], Arity::Optional, ArgClass::Keep),
    flag(&["-w", "--worktree"], Arity::Optional, ArgClass::Remove),
    // hidden in 2.1.331 (fixtures/claude-code/options-2.1.331.txt), kept with the value: a plain setting (FIX-31 D4)
    flag(&["--thinking"], Arity::Required, ArgClass::Keep), // plain setting: enabled, adaptive or disabled
    flag(&["--thinking-display"], Arity::Required, ArgClass::Keep), // plain setting: a choice
    flag(&["--max-thinking-tokens"], Arity::Required, ArgClass::Keep), // plain setting: a number
    flag(&["--max-turns"], Arity::Required, ArgClass::Keep), // plain setting: a number
    flag(&["--task-budget"], Arity::Required, ArgClass::Keep), // plain setting: a positive integer
    flag(&["--permission-prompt-tool"], Arity::Required, ArgClass::Keep), // plain setting: an MCP tool name
    flag(&["--fast-mode"], Arity::Required, ArgClass::Keep), // plain setting
    flag(&["--advisor"], Arity::Required, ArgClass::Keep),  // plain setting: a model name
    flag(&["--proactivity"], Arity::Required, ArgClass::Keep), // plain setting: a choice
    flag(&["--channels"], Arity::Variadic, ArgClass::Keep), // plain setting: MCP server names
    flag(&["--teammate-mode"], Arity::Required, ArgClass::Keep), // plain setting: a choice
    flag(&["--pool"], Arity::Required, ArgClass::Keep),     // alias of --environment, which the table keeps
    flag(&["--rc"], Arity::Optional, ArgClass::Keep),       // alias of --remote-control, which the table keeps
    // hidden in 2.1.331, removed with the value: a secret, content, a prompt, a path to user content, a URL, or data of one launch (FIX-31 D4)
    flag(&["--append-subagent-system-prompt"], Arity::Required, ArgClass::Remove), // prompt text
    flag(&["--append-subagent-system-prompt-file"], Arity::Required, ArgClass::Remove), // path to user content (a prompt file)
    flag(&["--plan-mode-instructions"], Arity::Required, ArgClass::Remove),        // prompt text
    flag(&["--inherit-permission-mode"], Arity::Required, ArgClass::Remove), // set by a parent session for one launch; can carry bypassPermissions past the AU70 printout
    flag(&["--watch-artifact"], Arity::Required, ArgClass::Remove),          // id or URL; a URL can hold a token
    flag(&["--watch-artifact-no-autoreact"], Arity::Required, ArgClass::Remove), // same as --watch-artifact
    flag(&["--prefill"], Arity::Required, ArgClass::Remove),                 // prompt text
    flag(&["--deep-link-repo"], Arity::Required, ArgClass::Remove),          // data of one deep-link launch
    flag(&["--deep-link-last-fetch"], Arity::Required, ArgClass::Remove),    // data of one deep-link launch
    flag(&["--prefill-b64"], Arity::Required, ArgClass::Remove),             // encoded prompt text
    flag(&["--deep-link-cwd-b64"], Arity::Required, ArgClass::Remove),       // encoded path of one deep-link launch
    flag(&["--resume-session-at"], Arity::Required, ArgClass::Remove),       // belongs to one truncating resume
    flag(&["--resume-drops-turn"], Arity::Required, ArgClass::Remove),       // belongs to one truncating resume
    flag(&["--rewind-files"], Arity::Required, ArgClass::Remove),            // one action: restores files and exits
    flag(&["--workload"], Arity::Required, ArgClass::Remove), // process-scoped billing tag set by SDK daemon callers for cron work; only with --print
    flag(&["--client-data-url"], Arity::Required, ArgClass::Remove), // URL of a signed document; the help says to keep it out of the process list
    flag(&["--managed-settings"], Arity::Required, ArgClass::Remove), // content: policy settings JSON
    flag(&["--project-config-root"], Arity::Required, ArgClass::Remove), // path to user content, set by a host
    flag(&["--plugin-dir-no-mcp"], Arity::Required, ArgClass::Remove), // path to user content; its caller owns the MCP connections
    flag(&["--messaging-socket-path"], Arity::Required, ArgClass::Remove), // socket of one running server
    flag(&["--dangerously-load-development-channels"], Arity::Variadic, ArgClass::Remove), // development only; shows a confirmation dialog at startup
    flag(&["--agent-id"], Arity::Required, ArgClass::Remove), // teammate identity of one launch
    flag(&["--agent-name"], Arity::Required, ArgClass::Remove), // teammate identity of one launch
    flag(&["--team-name"], Arity::Required, ArgClass::Remove), // teammate identity of one launch
    flag(&["--agent-color"], Arity::Required, ArgClass::Remove), // teammate identity of one launch
    flag(&["--parent-session-id"], Arity::Required, ArgClass::Remove), // id of another session
    flag(&["--lead-verify-key"], Arity::Required, ArgClass::Remove), // key material
    flag(&["--agent-type"], Arity::Required, ArgClass::Remove), // teammate identity of one launch
    flag(&["--sdk-url"], Arity::Required, ArgClass::Remove),  // URL of an SDK endpoint; can hold a token or user info
    flag(&["--runner-declares"], Arity::Required, ArgClass::Remove), // set by a runner host for one launch
    flag(&["--session-began-as-copy"], Arity::Required, ArgClass::Remove), // sent by the server for one session
    flag(&["--initialize-fields"], Arity::Required, ArgClass::Remove), // SDK only; needs --await-initialize
    flag(&["--forward-home-settings"], Arity::Required, ArgClass::Remove), // data of one launch ("not saved"); requires --cloud or --environment
    flag(&["--attach-serve"], Arity::Required, ArgClass::Remove), // session id; started by the desktop app, not for interactive use
    flag(&["--correlation-id"], Arity::Required, ArgClass::Remove), // opaque id of one work order
    flag(&["--metadata"], Arity::Required, ArgClass::Remove), // free labels; can hold any text
    flag(&["--ref"], Arity::Required, ArgClass::Remove),      // needs --cloud or --environment; in doubt
    flag(&["--on-branch"], Arity::Required, ArgClass::Remove), // needs --cloud or --environment, as --ref
    // kept, no value: listed so that `flags` and `occurrences` report it (the adapter logs it, AU30 keeps it)
    flag(&["--bare"], Arity::None, ArgClass::Keep),
];

/// Commander: a table letter that takes a value (`arity`) takes all of `rest`; an unlisted letter followed by `=` keeps
/// `rest` as typed. Any other letter, and an empty `rest`, takes nothing.
fn cluster_value(arity: Option<Arity>, _letter: char, rest: &str) -> Option<(&'static str, &str)> {
    if rest.is_empty() {
        return None;
    }
    match arity {
        Some(a) => (a != Arity::None).then_some(("", rest)),
        None => rest.starts_with('=').then_some(("", rest)),
    }
}

/// Never: the table holds every option with a value of 2.1.331, and Claude Code stops at a flag that it does not
/// register.
fn unlisted_takes_value(_token: &str, _after: Option<&str>) -> bool {
    false
}

/// `None`: zygo reads no Claude Code subcommand.
fn subcommand(_args: &[String]) -> Option<(usize, &str)> {
    None
}

/// `--bare` among the table flags of the walk `flags` (a flag value and a token after `--` count as nothing).
fn events_off(_args: &[String], flags: &dyn Fn() -> Vec<&'static str>) -> bool {
    flags().contains(&"--bare")
}

/// Claude Code's rule for `CLAUDE_CODE_SIMPLE` (FIX-24 diff review round 3, finding 1), with one known difference: the
/// installed 2.1.331 binary turns bare mode on with `De(process.env.CLAUDE_CODE_SIMPLE)`, where `De` lowers the case,
/// trims, and accepts one of `1`, `true`, `yes`, `on`. This function trims Rust Unicode `White_Space`, not the
/// whitespace of JavaScript `String.prototype.trim`; the two differ on rare characters (U+FEFF is trimmed only by
/// JavaScript, U+0085 only by Rust). A known limit, the same as before CC-7 (K§6.1.2 row 7). An unset variable
/// (`None`) is not bare mode.
fn simple_mode(value: Option<&str>) -> bool {
    value.is_some_and(|v| ["1", "true", "yes", "on"].contains(&v.to_lowercase().trim()))
}

/// The server of `name` when it is the MCP tool `tool` in Claude Code's form `mcp__<server>__<tool>`.
pub(super) fn mcp_server<'a>(name: &'a str, tool: &str) -> Option<&'a str> {
    name.strip_suffix(tool)?.strip_prefix("mcp__")?.strip_suffix("__")
}

/// The model-visible name of the MCP tool `tool` of `server` in Claude Code's form `mcp__<server>__<tool>`.
pub(super) fn mcp_tool(server: &str, tool: &str) -> String {
    format!("mcp__{server}__{tool}")
}

/// Claude Code's hook JSON is the common form: it is returned unchanged.
pub(super) fn hook_input(v: Value) -> Value {
    v
}

/// Claude Code's hook output of `r`: `hookSpecificOutput` for context, a refusal, a tool output and a tool input
/// (`updatedInput`, which Claude Code applies with or without a `permissionDecision`), `decision` for a block.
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
        HookReply::Rewrite { input } => json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "updatedInput": input}}),
    }
}
