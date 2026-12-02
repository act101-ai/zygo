//! OpenCode's descriptor and its pure functions.

use serde_json::{json, Map, Value};

use super::{flag, ArgClass, ArgFlag, Arity, ClientSpec, Dialect, LiveWindow, PluginForm, ResumeKind, SessionText, TurnEnd};

pub(super) static SPEC: ClientSpec = ClientSpec {
    id: "opencode",
    name: "OpenCode",
    program: "opencode",
    verb: "opencode",
    config_dir: ".opencode",
    install_hint: "zygo: opencode was not found on PATH; install OpenCode: https://opencode.ai/docs/",
    min_version: "1.18.16",
    // OpenCode 2 moves config to a shared background service, does not run V1 plugins and drops the top-level `-m` and
    // `--agent`; zygo does not support it yet.
    max_version: Some("2.0.0"),
    supported: true,
    status_line: false,
    // The V2 plugin runs `role-guard` for the lead's file edits (OpenCode 2 design V§6.4.5 step 3, L§6.9; P5-35).
    lead_quick_edit: true,
    hook_input: normalize,
    dialect: Dialect::Anthropic,
    request_class_header: None,
    compaction_header: None,
    agent_id_header: None,
    agent_type_header: None,
    window_rewrite: false,
    passthrough_credential: None,
    cache_markers: true,
    redact_skip_tags: &["file", "shell"],
    // The base content pass applied the Claude Code harness rule to every client; OpenCode keeps it (K-D3).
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
    lists_compact_tool: false,
    // The OpenCode plugin reads the Claude Code shape (`hookSpecificOutput`).
    hook_output: super::claude_code::hook_output,
    session_text: SessionText::PerRequest,
    model_aliases: &[],
    blocks_prompt_while_stopping: false,
    arg_flags: ARG_FLAGS,
    cluster_value,
    unlisted_takes_value,
    subcommand,
    session_args_after: Some("run"),
    session_id_flags: &["--session"],
    events_off,
    bare_env: None,
    resume: ResumeKind::Capture,
    config_dir_env: None,
    turn_end: TurnEnd::Wake,
    plugin_form: PluginForm::Converted,
    installed_plugins: None,
    // The base applied these rows to every child; K-D3, K-D27.
    env_deny: &["CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY"],
    env_markers: &[],
    // OpenCode 2 design V§6.1.4 (PV1 holds): zygo does not set OPENCODE_CONFIG_DIR, so the user's own value stays.
    env_set: &["OPENCODE_CONFIG_CONTENT"],
    live_window: LiveWindow::Refused("OpenCode reads its window at start; relaunch with zygo opencode --compact <n>"),
};

/// fixtures/opencode/help.txt, and the subcommand options whose value can hold a secret, a URL, user text or a path. A flag that is not here is kept as typed, with the value that unlisted_takes_value gives it.
const ARG_FLAGS: &[ArgFlag] = &[
    // removed: session and prompt-text arguments
    flag(&["-c", "--continue"], Arity::None, ArgClass::Session),
    flag(&["-s", "--session"], Arity::Required, ArgClass::Session),
    flag(&["--fork"], Arity::None, ArgClass::Session),
    flag(&["--prompt"], Arity::Required, ArgClass::Remove),
    // removed: the options of the subcommands whose value can hold a secret, a URL, user text or a path (W-C7, FIX-31 D3)
    flag(&["-p", "--password"], Arity::Required, ArgClass::Remove), // secret: basic-auth password
    flag(&["-u", "--username"], Arity::Required, ArgClass::Remove), // credential: basic-auth user name
    flag(&["--attach"], Arity::Required, ArgClass::Remove),         // URL of a server; can hold user info
    flag(&["--token"], Arity::Required, ArgClass::Remove),          // secret: GitHub token
    flag(&["--url"], Arity::Required, ArgClass::Remove),            // URL; can hold user info
    flag(&["--env"], Arity::Variadic, ArgClass::Remove),            // secret: KEY=VALUE environment of an MCP server
    flag(&["--header"], Arity::Variadic, ArgClass::Remove),         // secret: KEY=VALUE HTTP header, often a token
    flag(&["-f", "--file"], Arity::Variadic, ArgClass::Remove),     // path to user content attached to the message
    flag(&["--title"], Arity::Required, ArgClass::Remove),          // user text: session title, else the truncated prompt
    flag(&["--dir"], Arity::Required, ArgClass::Remove),            // path; on attach, a remote path of one launch (in doubt)
    flag(&["--description"], Arity::Required, ArgClass::Remove),    // user text: what the agent should do
    flag(&["--path"], Arity::Required, ArgClass::Remove),           // path for the agent file (in doubt)
    flag(&["--query"], Arity::Required, ArgClass::Remove),          // user text: a file query
    flag(&["--params"], Arity::Required, ArgClass::Remove),         // content: tool params as JSON
    flag(&["--event"], Arity::Required, ArgClass::Remove),          // GitHub mock event of one run (in doubt)
    flag(&["--cwd"], Arity::Required, ArgClass::Remove),            // path: working directory (in doubt)
    // kept, required value
    flag(&["--log-level"], Arity::Required, ArgClass::Keep),
    flag(&["--port"], Arity::Required, ArgClass::Keep),
    flag(&["--hostname"], Arity::Required, ArgClass::Keep),
    flag(&["--mdns-domain"], Arity::Required, ArgClass::Keep),
    flag(&["-m", "--model"], Arity::Required, ArgClass::Keep),
    flag(&["--agent"], Arity::Required, ArgClass::Keep),
    flag(&["--replay-limit"], Arity::Required, ArgClass::Keep),
    // kept, variadic value
    flag(&["--cors"], Arity::Variadic, ArgClass::Keep),
];

/// The global boolean options of OpenCode 1.19.6 (`fixtures/opencode/help.txt`, the first block of `Options:`, which
/// also opens `attach --help` and `run --help`). Each takes no value, but a next token `true` or `false` is its value.
const GLOBAL_BOOLEANS: &[&str] = &["-h", "--help", "-v", "--version", "--print-logs", "--pure"];

/// The boolean options of every OpenCode 1.19.6 command that the OpenCode table does not hold (the `[boolean]` rows of
/// `fixtures/opencode/help.txt` and the boolean options of each subcommand builder in the binary). In the restored
/// default command these take no value; a boolean of another command, which the default command does not know, loses
/// only a value that it ignores (AU30, FIX-31). `--no-<x>` is not listed ([`takes_value`] gives it no value),
/// and `-f` is not (the `-f`/`--file` row decides it).
const COMMAND_BOOLEANS: &[&str] = &[
    "-h",
    "--help",
    "-v",
    "--version",
    "--print-logs",
    "--pure",
    "--mdns",
    "--auto",
    "--mini",
    "--replay",
    "--share",
    "--thinking",
    "-i",
    "--interactive",
    "--yolo",
    "--dangerously-skip-permissions",
    "--demo",
    "--major",
    "--keep-config",
    "--keep-data",
    "--dry-run",
    "--force",
    "--verbose",
    "--refresh",
    "--sanitize",
    "-g",
    "--global",
];

/// Whether `s` is a number by the yargs-parser pattern `^-?\d+(\.\d*)?(e-?\d+)?$` (ASCII digits only, as in a
/// JavaScript pattern without the `u` flag).
fn yargs_number(s: &str) -> bool {
    let digits = |t: &str| t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    let s = s.strip_prefix('-').unwrap_or(s);
    let int = digits(s);
    if int == 0 {
        return false;
    }
    let mut r = &s[int..];
    if let Some(f) = r.strip_prefix('.') {
        r = &f[digits(f)..];
    }
    match r.strip_prefix('e') {
        Some(e) => {
            let e = e.strip_prefix('-').unwrap_or(e);
            !e.is_empty() && digits(e) == e.len()
        }
        None => r.is_empty(),
    }
}

/// Whether the OpenCode 1.19.6 flag `token` takes `after`, the next token, as its value (FIX-24 matrix; FIX-31): `=` or
/// a `--no-` prefix: never; the name is the token for a long flag and `-<last letter>` for a short token, because the
/// value goes to the last letter; a name in `booleans` takes only `true` or `false`; any other name takes the next token
/// unless it starts with `-`. The one value rule of [`subcommand`] and of the AU30 walk.
fn takes_value(token: &str, after: Option<&str>, booleans: &[&str]) -> bool {
    if token.contains('=') || token.starts_with("--no-") {
        return false;
    }
    let last;
    let name = if token.starts_with("--") {
        token
    } else {
        last = token.chars().last().map(|c| format!("-{c}")).unwrap_or_default();
        last.as_str()
    };
    if booleans.contains(&name) {
        matches!(after, Some("true" | "false"))
    } else {
        after.is_some_and(|t| !t.starts_with('-'))
    }
}

/// The subcommand names of the pinned OpenCode 2 root help (`fixtures/opencode-v2/help/opencode.txt`, the
/// `SUBCOMMANDS` block, with `update`, the second name of `upgrade`; OpenCode 2 design V§6.1.2).
pub const SUBCOMMANDS: &[&str] = &[
    "upgrade",
    "update",
    "uninstall",
    "acp",
    "api",
    "debug",
    "auth",
    "mcp",
    "plugin",
    "models",
    "stats",
    "mini",
    "run",
    "session",
    "service",
    "reload",
    "machine",
    "pair",
    "serve",
];

/// The command paths whose pinned help lists `--standalone` (V§6.1.2): the root (the TUI, the empty path) first. A
/// test compares the table with the help files of `fixtures/opencode-v2/help/`.
pub const STANDALONE: &[&[&str]] = &[
    &[],
    &["run"],
    &["mini"],
    &["models"],
    &["session"],
    &["api"],
    &["reload"],
    &["stats"],
    &["auth"],
    &["machine"],
    &["debug", "config"],
    &["debug", "agents"],
    &["mcp", "list"],
    &["plugin", "list"],
];

/// The OpenCode subcommand in `args` and its index (V§6.1.2, the one rule for the command path): the token of [`walk`]
/// only when it is a name of [`SUBCOMMANDS`]; each other token is the directory argument of a TUI launch. The launcher
/// (session arguments after `run`) and the adapter (`--standalone`, the refusals) use this one rule.
pub fn subcommand(args: &[String]) -> Option<(usize, &str)> {
    walk(args).filter(|(_, s)| SUBCOMMANDS.contains(s))
}

/// The words of the command path of `args` with their token index: the [`subcommand`], then, only when the two words
/// are a path of [`STANDALONE`], the next token after it that is not a flag and not a flag value (before `--`). Empty
/// for a TUI launch.
pub fn command_path(args: &[String]) -> Vec<(usize, &'static str)> {
    let Some((at, sub)) = subcommand(args) else { return Vec::new() };
    // The static name of the table entry; `subcommand` gives only names of SUBCOMMANDS (the one rule of V§6.1.2).
    let sub = SUBCOMMANDS.iter().copied().find(|n| *n == sub).expect("subcommand gives a name of SUBCOMMANDS");
    let mut path = vec![(at, sub)];
    let mut next = at + 1;
    while next < args.len() {
        let token = args[next].as_str();
        next += 1;
        if token == "--" {
            break;
        }
        if token == "-" || !token.starts_with('-') {
            if let Some(p) = STANDALONE.iter().find(|p| p.len() == 2 && p[0] == sub && p[1] == token) {
                path.push((next - 1, p[1]));
            }
            break;
        }
        if takes_value(token, args.get(next).map(String::as_str), COMMAND_BOOLEANS) {
            next += 1;
        }
    }
    path
}

/// The first token of `args` that does not start with `-` (or is `-`) and is not the value of a flag, and its index,
/// as OpenCode 1.19.6 reads the tokens before its subcommand (W§7.2; FIX-24 diff review round 3, findings 2 and 5).
/// Whether a flag (long or short, listed in the table or not) takes the next token is [`takes_value`] with the global
/// booleans of [`GLOBAL_BOOLEANS`], the value rule that AU30's filter also uses (FIX-31). `--` ends the flags and there
/// is no subcommand after it. [`subcommand`] filters it; `events_off` reads it unfiltered until OC-8.
fn walk(args: &[String]) -> Option<(usize, &str)> {
    let mut next = 0;
    while next < args.len() {
        let token = args[next].as_str();
        next += 1;
        if token == "--" {
            return None;
        }
        if token == "-" || !token.starts_with('-') {
            return Some((next - 1, token));
        }
        if takes_value(token, args.get(next).map(String::as_str), GLOBAL_BOOLEANS) {
            next += 1;
        }
    }
    None
}

/// By the yargs-parser short-flag loop of OpenCode 1.19.6 (binary offset 125729461, quoted in
/// `docs/work/phase2/nodes/FIX-32.md`), for a listed or an unlisted letter alike. The loop sees the next character
/// only when it is not the last one of the token. In this order: the next character is `=`: the text after it;
/// `rest` is `-`: `-`; an ASCII letter and a `rest` that is a number ([`yargs_number`]): that number; the next
/// character is not a word character (`[A-Za-z0-9_]`): all of `rest`, that character included; else nothing. (yargs
/// also refuses the number when it is the name of a boolean option; no OpenCode option name is a number.)
fn cluster_value(_arity: Option<Arity>, letter: char, rest: &str) -> Option<(&'static str, &str)> {
    let mut chars = rest.chars();
    let next = chars.next()?;
    let seen = chars.next().is_some();
    if seen && next == '=' {
        return Some(("=", &rest[1..]));
    }
    let word = next.is_ascii_alphanumeric() || next == '_';
    (rest == "-" || (letter.is_ascii_alphabetic() && yargs_number(rest)) || (seen && !word)).then_some(("", rest))
}

/// [`takes_value`] with [`COMMAND_BOOLEANS`].
fn unlisted_takes_value(token: &str, after: Option<&str>) -> bool {
    takes_value(token, after, COMMAND_BOOLEANS)
}

/// A flag `--pure` or `--attach` is a token before `--` with that name before any `=` (a value never starts with `-`,
/// so such a token is always a flag); the subcommand comes from [`walk`] (the 1.x name `attach` is not in
/// [`SUBCOMMANDS`]; OC-8 changes this rule). Events are off with `--pure`, the subcommand `attach`, or the subcommand
/// `run` with `--attach`. The rule reads only `args`: it never runs the AU30 walk.
fn events_off(args: &[String], _flags: &dyn Fn() -> Vec<&'static str>) -> bool {
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let has = |n: &str| args[..end].iter().any(|t| t.starts_with('-') && t.split('=').next() == Some(n));
    has("--pure")
        || match walk(args).map(|(_, s)| s) {
            Some("attach") => true,
            Some("run") => has("--attach"),
            _ => false,
        }
}

/// The server of `name` when it is the MCP tool `tool` in OpenCode's form `<server>_<tool>`.
pub(super) fn mcp_server<'a>(name: &'a str, tool: &str) -> Option<&'a str> {
    name.strip_suffix(tool)?.strip_suffix('_')
}

/// The model-visible name of the MCP tool `tool` of `server` in OpenCode's form `<server>_<tool>`.
pub(super) fn mcp_tool(server: &str, tool: &str) -> String {
    format!("{server}_{tool}")
}

/// The Claude Code name of an OpenCode tool; any other name is unchanged.
fn tool_name(t: &str) -> &str {
    match t {
        "shell" => "Bash",
        // The 1.x name; OpenCode 2 has no `bash` tool. It stays while the 1.x fixtures are read (OC-5 D49 e).
        "bash" => "Bash",
        "read" => "Read",
        "edit" => "Edit",
        "write" => "Write",
        "grep" => "Grep",
        "glob" => "Glob",
        other => other,
    }
}

/// `filePath`, `newString`, `oldString` and `replaceAll` to their Claude Code keys, and `path` -> `file_path` for the
/// file-edit tools `edit` and `write` (premise PV3; for `grep` and `glob`, `path` is a folder), each when the new
/// name is absent; every other key is copied.
fn map_args(tool: &str, args: &Map<String, Value>) -> Value {
    let mut out = args.clone();
    let path = matches!(tool, "edit" | "write").then_some(("path", "file_path"));
    let keys = [("filePath", "file_path"), ("newString", "new_string"), ("oldString", "old_string"), ("replaceAll", "replace_all")];
    for (from, to) in keys.into_iter().chain(path) {
        if !args.contains_key(to)
            && let Some(v) = out.remove(from)
        {
            out.insert(to.into(), v);
        }
    }
    Value::Object(out)
}

/// The OpenCode plugin payload `{ input, output }` (plus top-level keys) as a Claude-shaped hook input (spec §8.7).
/// Anything that is not a tool hook payload is returned unchanged.
pub(super) fn normalize(v: Value) -> Value {
    let Some(tool) = v.pointer("/input/tool").and_then(Value::as_str) else { return v };
    let out = v.get("output");
    let mut o: Map<String, Value> =
        v.as_object().into_iter().flatten().filter(|(k, _)| *k != "input" && *k != "output").map(|(k, v)| (k.clone(), v.clone())).collect();
    o.insert("tool_name".into(), json!(tool_name(tool)));
    let text = out.and_then(|o| o.get("output")).and_then(Value::as_str);
    match (text, out.and_then(|o| o.get("args")).and_then(Value::as_object)) {
        (None, Some(args)) => {
            o.insert("hook_event_name".into(), json!("PreToolUse"));
            o.insert("tool_input".into(), map_args(tool, args));
        }
        (Some(text), _) => {
            o.insert("hook_event_name".into(), json!("PostToolUse"));
            if let Some(a) = v.pointer("/input/args").and_then(Value::as_object) {
                o.insert("tool_input".into(), map_args(tool, a));
            }
            if matches!(tool, "shell" | "bash") {
                o.insert("tool_response".into(), json!({ "stdout": text }));
            }
        }
        (None, None) => return v,
    }
    Value::Object(o)
}
