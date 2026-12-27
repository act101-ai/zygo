//! OpenCode's descriptor and its pure functions.

use serde_json::{json, Map, Value};

use super::{flag, ArgClass, ArgFlag, Arity, ClientSpec, Dialect, LiveWindow, PluginForm, PrintMode, ResumeKind, SessionText, TurnEnd};

pub(super) static SPEC: ClientSpec = ClientSpec {
    id: "opencode",
    name: "OpenCode",
    program: "opencode",
    verb: "opencode",
    config_dir: ".opencode",
    install_hint: "zygo: opencode was not found on PATH; install OpenCode: https://opencode.ai/docs/",
    min_version: "2.4.3",
    max_version: None,
    // A 1.x client does not load the V2 plugin, so a session would run with no guard (V§6.5, V-D15).
    refuse_below: Some("2.0.0"),
    supported: true,
    // Premise PU2 (UP-6, `fixtures/opencode/update/summary.txt`): the client announces its own updates. No release
    // source: npm `opencode-ai` is below the pin, and the host that OpenCode itself asks is not verified as a source.
    announces_own_updates: true,
    release_source: None,
    status_line: false,
    hook_input: normalize,
    dialect: Some(Dialect::Anthropic),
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
    session_args_after: &["run", "mini"],
    session_id_flags: &["--session"],
    // `opencode run` is the non-interactive mode; `-p` is `--password` (ARG_FLAGS).
    print_mode: PrintMode::Subcommand("run"),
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
    explicit_profile_proxy: false,
};

/// One row for each flag name of the pinned OpenCode 2 help (`fixtures/opencode/help/*.txt`; OpenCode 2 design
/// V§6.3.1, D61 b-f, u). The class is the V§6.3.1 table; a help flag that the table does not name is Remove, so that no
/// value of a flag that zygo does not know is saved in the workspace state (W-C7). A typed row (`string`, `integer`,
/// `choice`, `key=value`, `<…>`) is `Required`; `--worktree, -w [=name]` takes a value only with `=`, so it is `None`.
/// A short letter with two owners is on the row of the V§6.3.1 table: `-f` on `--file` (not `uninstall --force`), `-m`
/// on `--model` (not `upgrade --method`). The 1.x rows that carry a secret stay as Remove rows (D61 u, aa). A flag that is
/// not here is kept as typed, with the value that unlisted_takes_value gives it.
pub const ARG_FLAGS: &[ArgFlag] = &[
    // Session (V§6.3.1)
    flag(&["-c", "--continue"], Arity::None, ArgClass::Session),
    flag(&["-s", "--session"], Arity::Required, ArgClass::Session),
    flag(&["--resume"], Arity::Required, ArgClass::Session),
    flag(&["--fork"], Arity::None, ArgClass::Session),
    // Keep (V§6.3.1)
    flag(&["-m", "--model"], Arity::Required, ArgClass::Keep),
    flag(&["--agent"], Arity::Required, ArgClass::Keep),
    flag(&["--format"], Arity::Required, ArgClass::Keep),
    flag(&["--log-level"], Arity::Required, ArgClass::Keep),
    flag(&["--port"], Arity::Required, ArgClass::Keep),
    flag(&["--hostname"], Arity::Required, ArgClass::Keep),
    flag(&["--thinking"], Arity::None, ArgClass::Keep),
    flag(&["--auto"], Arity::None, ArgClass::Keep),
    flag(&["--print-logs"], Arity::None, ArgClass::Keep),
    flag(&["--replay"], Arity::None, ArgClass::Keep),
    // Remove, with a value (V§6.3.1 and every help flag that the table does not name)
    flag(&["--prompt"], Arity::Required, ArgClass::Remove),
    flag(&["-f", "--file"], Arity::Required, ArgClass::Remove),
    flag(&["--title"], Arity::Required, ArgClass::Remove),
    flag(&["--server"], Arity::Required, ArgClass::Remove),
    flag(&["--completions"], Arity::Required, ArgClass::Remove),
    flag(&["-d", "--data"], Arity::Required, ArgClass::Remove),
    flag(&["-H", "--header"], Arity::Required, ArgClass::Remove),
    flag(&["--param"], Arity::Required, ArgClass::Remove),
    flag(&["--cors"], Arity::Required, ArgClass::Remove),
    flag(&["--days"], Arity::Required, ArgClass::Remove),
    flag(&["--limit"], Arity::Required, ArgClass::Remove),
    flag(&["-n", "--max-count"], Arity::Required, ArgClass::Remove),
    flag(&["--method"], Arity::Required, ArgClass::Remove),
    flag(&["--project"], Arity::Required, ArgClass::Remove),
    flag(&["--replay-limit"], Arity::Required, ArgClass::Remove),
    flag(&["--url"], Arity::Required, ArgClass::Remove),
    flag(&["--year"], Arity::Required, ArgClass::Remove),
    // Remove, no value
    flag(&["-w", "--worktree"], Arity::None, ArgClass::Remove),
    flag(&["--archived"], Arity::None, ArgClass::Remove),
    flag(&["--standalone"], Arity::None, ArgClass::Remove),
    flag(&["--wizard"], Arity::None, ArgClass::Remove),
    flag(&["-h", "--help"], Arity::None, ArgClass::Remove),
    flag(&["-v", "--version"], Arity::None, ArgClass::Remove),
    flag(&["--all"], Arity::None, ArgClass::Remove),
    flag(&["--builtin"], Arity::None, ArgClass::Remove),
    flag(&["--cost"], Arity::None, ArgClass::Remove),
    flag(&["--dry-run"], Arity::None, ArgClass::Remove),
    flag(&["--force"], Arity::None, ArgClass::Remove),
    flag(&["--full"], Arity::None, ArgClass::Remove),
    flag(&["--json"], Arity::None, ArgClass::Remove),
    flag(&["--login"], Arity::None, ArgClass::Remove),
    flag(&["--models"], Arity::None, ArgClass::Remove),
    flag(&["--remote"], Arity::None, ArgClass::Remove),
    flag(&["--sanitize"], Arity::None, ArgClass::Remove),
    flag(&["--service"], Arity::None, ArgClass::Remove),
    flag(&["--stdio"], Arity::None, ArgClass::Remove),
    flag(&["--tools"], Arity::None, ArgClass::Remove),
    flag(&["-y", "--yes"], Arity::None, ArgClass::Remove),
    // Remove: the 1.x rows that carry a secret, a URL with user info or KEY=VALUE (D61 u, aa; W-C7); not in the 2.x help
    flag(&["-p", "--password"], Arity::Required, ArgClass::Remove), // secret: basic-auth password
    flag(&["-u", "--username"], Arity::Required, ArgClass::Remove), // credential: basic-auth user name
    flag(&["--token"], Arity::Required, ArgClass::Remove),          // secret: GitHub token
    flag(&["--attach"], Arity::Required, ArgClass::Remove),         // URL of a server; can hold user info (D61 aa)
    flag(&["--env"], Arity::Variadic, ArgClass::Remove),            // secret: KEY=VALUE environment of an MCP server (D61 aa)
];

/// The boolean rows of the pinned OpenCode 2 root help (`fixtures/opencode/help/opencode.txt`, FLAGS and GLOBAL
/// FLAGS; D61 c). Each takes no value, but a next token `true` or `false` is its value. Each is also in
/// [`COMMAND_BOOLEANS`], which the walk of [`subcommand`] reads (D61 t).
pub const GLOBAL_BOOLEANS: &[&str] = &["--standalone", "--auto", "-c", "--continue", "-h", "--help", "-v", "--version", "--wizard", "--print-logs"];

/// The boolean rows of every file of `fixtures/opencode/help/` (D61 c, e), without `-f` (the `-f`/`--file` row
/// decides it, D61 d). `--worktree, -w [=name]` takes a value only with `=`, so it is here. `--no-<x>` is not listed
/// ([`takes_value`] gives it no value).
pub const COMMAND_BOOLEANS: &[&str] = &[
    "--standalone",
    "--auto",
    "-c",
    "--continue",
    "-h",
    "--help",
    "-v",
    "--version",
    "--wizard",
    "--print-logs",
    "--fork",
    "--thinking",
    "--replay",
    "-w",
    "--worktree",
    "--archived",
    "--all",
    "--builtin",
    "--cost",
    "--dry-run",
    "--force",
    "--full",
    "--json",
    "--login",
    "--models",
    "--remote",
    "--sanitize",
    "--service",
    "--stdio",
    "--tools",
    "-y",
    "--yes",
];

/// The flags of the pinned OpenCode 2 root help that take a value (`fixtures/opencode/help/opencode.txt`, FLAGS and
/// GLOBAL FLAGS, the rows with a type). Only these take a name of [`SUBCOMMANDS`] as their value in [`walk`] (oc-parse
/// P7, OC-12). A test compares the table with the help.
pub const ROOT_VALUE_FLAGS: &[&str] = &["--server", "-s", "--session", "--resume", "--prompt", "--completions", "--log-level"];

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

/// Whether the OpenCode flag `token` takes `after`, the next token, as its value (FIX-24 matrix; FIX-31): `=` or
/// a `--no-` prefix: never; the name is the token for a long flag and `-<last letter>` for a short token, because the
/// value goes to the last letter; a name in `booleans` takes only `true` or `false`; any other name takes the next token
/// unless it starts with `-`. The one value rule of the AU30 walk. The booleans are the 2.x tables (V§6.3.1). The
/// value rule is the yargs rule of 1.19.6. OpenCode 2.4.3 measured: `run --auto false` takes `false` (OC-PARSE P1);
/// `run --tracer-x val` is refused, `Unrecognized flag`, exit 1 (P2), so an unlisted flag of a command never reaches a
/// launch; at the root an unknown flag takes no word (P8: `--pure X service --help` prints the root help, as does
/// `--model X pair --help`). The walk of [`subcommand`] and [`command_path`] therefore apply this rule only to a flag
/// with a value by the pinned help ([`takes_pinned_value`]).
fn takes_value(token: &str, after: Option<&str>, booleans: &[&str]) -> bool {
    if token.contains('=') || token.starts_with("--no-") {
        return false;
    }
    let name = value_name(token);
    if booleans.contains(&name.as_str()) {
        matches!(after, Some("true" | "false"))
    } else {
        after.is_some_and(|t| !t.starts_with('-'))
    }
}

/// The name of the flag `token` for [`takes_value`]: the token for a long flag, `-<last letter>` for a short token
/// (the value goes to the last letter).
fn value_name(token: &str) -> String {
    if token.starts_with("--") {
        token.to_string()
    } else {
        token.chars().last().map(|c| format!("-{c}")).unwrap_or_default()
    }
}

/// The subcommand names of the pinned OpenCode 2 root help (`fixtures/opencode/help/opencode.txt`, the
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

/// The command paths whose pinned help lists `--standalone` and that accept it on 2.4.3 (V§6.1.2): the root (the TUI,
/// the empty path) first. `machine` is not here: its help lists the flag, and OpenCode 2.4.3 exits 1 with `--standalone
/// starts a server for this command only; a machine needs one that keeps running` for `machine --standalone list` and
/// for `machine list --standalone` (OC-PARSE P12). `session` and `auth` accept the flag after the group word and after
/// the leaf (P12). A test compares the table with the help files of `fixtures/opencode/help/`.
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
/// are a path of [`STANDALONE`], the next token after it that is not a flag and not a flag value (before `--`). A flag
/// takes the next word only when the pinned help says so ([`takes_pinned_value`]); the word that completes a path is
/// the path word after any other flag (`debug --pure config` is `debug config`). Empty for a TUI launch.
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
        if takes_pinned_value(token, args.get(next).map(String::as_str)) {
            next += 1;
        }
    }
    path
}

/// Whether the flag `token` takes `after` as its value by the pinned help: [`takes_value`], and the flag is a
/// boolean of [`COMMAND_BOOLEANS`] before `true` or `false`, a root value flag ([`ROOT_VALUE_FLAGS`]) or a row of
/// [`ARG_FLAGS`] with [`Arity::Required`] or [`Arity::Variadic`]. An unlisted flag takes no word: OpenCode 2.4.3 refuses
/// it in a command and reads the next word as the directory at the root (OC-PARSE P2, P8).
fn takes_pinned_value(token: &str, after: Option<&str>) -> bool {
    if !takes_value(token, after, COMMAND_BOOLEANS) {
        return false;
    }
    let name = value_name(token);
    COMMAND_BOOLEANS.contains(&name.as_str())
        || ROOT_VALUE_FLAGS.contains(&name.as_str())
        || ARG_FLAGS.iter().any(|f| f.arity != Arity::None && f.names.contains(&name.as_str()))
}

/// The first token of `args` that does not start with `-` (or is `-`) and is not the value of a flag, and its index
/// (W§7.2; FIX-24 diff review round 3, findings 2 and 5). Whether a flag (long or short, listed in the table or not)
/// takes the next token is [`takes_value`] with the booleans of [`COMMAND_BOOLEANS`] (OpenCode 2 design V§6.3.1, D61 t):
/// the root booleans of [`GLOBAL_BOOLEANS`] and also each command boolean, which is not a valid root form before a
/// subcommand, so that no boolean hides the subcommand (and so the refusal). Only a flag of [`ROOT_VALUE_FLAGS`] takes
/// the next word, and a boolean takes `true` or `false`: OpenCode 2.4.3 reads the next word after any other flag as the
/// first positional, so `--pure service --help` is the `service` help (oc-parse P7; OC-12) and `--pure X service --help`
/// is the root help, with `X` as the directory (oc-parse P8; [phase5:212]). `--` ends the flags and there is no
/// subcommand after it. [`subcommand`] filters it.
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
        let after = args.get(next).map(String::as_str);
        // OC-12, OP-1 (oc-parse P7, P8): only a root value flag takes the next word, and a boolean takes `true` or
        // `false`; the word after an unknown flag or after a flag that is not a root flag is a positional.
        let name = value_name(token);
        if takes_value(token, after, COMMAND_BOOLEANS) && (ROOT_VALUE_FLAGS.contains(&name.as_str()) || COMMAND_BOOLEANS.contains(&name.as_str())) {
            next += 1;
        }
    }
    None
}

/// By the yargs-parser short-flag loop of OpenCode 1.19.6, kept for 2.x (D61 k; binary offset 125729461, quoted in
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

/// `false` for each argument list (OpenCode 2 design V§6.3.5): `--pure` and `attach` are gone, and `--server` is
/// refused (V§6.1.3); AU27 limit 8 ends. The rule reads no argument and never runs the AU30 walk (`_flags`).
fn events_off(_args: &[String], _flags: &dyn Fn() -> Vec<&'static str>) -> bool {
    false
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
        // The 1.x name; OpenCode 2 has no `bash` tool. It stays until backlog line 101 is done (D49 e, D71 h).
        "bash" => "Bash",
        "read" => "Read",
        "edit" => "Edit",
        "write" => "Write",
        "grep" => "Grep",
        "glob" | "list" => "Glob",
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
            match tool {
                "shell" | "bash" => {
                    o.insert("tool_response".into(), json!({ "stdout": text }));
                }
                "read" => {
                    o.insert("tool_response".into(), json!({ "type": "text", "file": { "content": text } }));
                }
                "grep" => {
                    o.insert("tool_response".into(), json!({ "mode": "content", "content": text }));
                }
                "glob" | "list" => {
                    let filenames: Vec<&str> = text.lines().collect();
                    o.insert("tool_response".into(), json!({ "filenames": filenames, "numFiles": filenames.len() }));
                }
                "webfetch" => {
                    o.insert("tool_response".into(), json!({ "result": text }));
                }
                _ => {}
            }
        }
        (None, None) => return v,
    }
    Value::Object(o)
}
