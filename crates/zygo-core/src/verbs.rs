#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    None,
    Session,
    SessionSave,
    Repository,
    NextLaunch,
    UserConfig,
}

#[derive(Debug)]
pub struct VerbSpec {
    /// Whether this verb has a generated slash command.
    pub slash_command: bool,
    pub name: &'static str,
    pub args: &'static str,
    pub summary: &'static str,
    pub scope: Scope,
    /// The argument hint of the slash form, when it differs from `args` (`down`: W§12, OP11; `mail`: M§8).
    pub slash_args: Option<&'static str>,
    /// The body of the command file `commands/<name>.md`, when it differs from the default (`down`, `mail`).
    pub slash_body: Option<&'static str>,
    /// False: the timeout reply of a slow slash form names no shell command (`down` and `workspace`, whose shell form
    /// can name another workspace, OP11).
    pub shell_fallback: bool,
    /// True: the arguments go to the handler with no `--save` parse (`decision`, D§10.1).
    pub raw_args: bool,
}

/// The slash fields of most verbs: no slash data of their own, a shell fallback, the `--save` parse.
const PLAIN: VerbSpec = VerbSpec {
    slash_command: true,
    name: "",
    args: "",
    summary: "",
    scope: Scope::None,
    slash_args: None,
    slash_body: None,
    shell_fallback: true,
    raw_args: false,
};

static SPECS: [VerbSpec; 23] = [
    VerbSpec { name: "help", args: "[<verb>]", summary: "Every verb with its arguments and current value; with a verb, its details", scope: Scope::None, ..PLAIN },
    VerbSpec { name: "status", args: "", summary: "As `zygo status`", scope: Scope::None, ..PLAIN },
    VerbSpec { name: "usage", args: "", summary: "The session's savings", scope: Scope::None, ..PLAIN },
    VerbSpec { name: "compact", args: "<tokens|on|off>", summary: "Set the compaction window for the session", scope: Scope::Session, ..PLAIN },
    VerbSpec { name: "handoff", slash_command: false, args: "<count|off>", summary: "Set the session handoff threshold", scope: Scope::Session, ..PLAIN },
    VerbSpec { name: "results", args: "on|off|threshold <bytes>", summary: "Result trimming", scope: Scope::SessionSave, ..PLAIN },
    VerbSpec {
        name: "redaction",
        args: "[content on|off]",
        summary: "Shows both passes; switches the content pass; the secret pass is status only",
        scope: Scope::SessionSave,
        ..PLAIN
    },
    VerbSpec {
        name: "guards",
        args: "[<guard> <level>]",
        summary: "Levels with their sources; sets one guard's level, never below its floor",
        scope: Scope::SessionSave,
        ..PLAIN
    },
    VerbSpec { name: "units", args: "on|off", summary: "Work units", scope: Scope::SessionSave, ..PLAIN },
    VerbSpec { name: "work", args: "[<id>|clear]", summary: "Current work item", scope: Scope::Repository, ..PLAIN },
    // Status line design SL§6.7 (SL-D12): the form of the plan lines of SL§6.9 and the lead's report.
    VerbSpec {
        name: "plan",
        args: "[report <text>|clear]",
        summary: "The plan lines; report <text> stores the status sentence; clear removes it",
        scope: Scope::Session,
        ..PLAIN
    },
    VerbSpec { name: "plugins", args: "[list|enable|disable|approve <m>:<p>]", summary: "Plugins, act-lite navigation included", scope: Scope::NextLaunch, ..PLAIN },
    VerbSpec { name: "marketplace", args: "[list|add|update|remove …]", summary: "Plugin marketplaces", scope: Scope::UserConfig, ..PLAIN },
    VerbSpec { name: "profile", args: "[<name>|none]", summary: "Default profile", scope: Scope::NextLaunch, ..PLAIN },
    VerbSpec { name: "compact-tool", args: "on|off", summary: "The `compact` MCP tool", scope: Scope::NextLaunch, ..PLAIN },
    VerbSpec { name: "statusline", args: "[line1|drop|icons|line2|color|program …]", summary: "Status line settings", scope: Scope::SessionSave, ..PLAIN },
    VerbSpec {
        name: "learn",
        args: "[capture [on|off|reset]|clear]",
        summary: "Scan friction rules and switch live capture",
        scope: Scope::SessionSave,
        ..PLAIN
    },
    VerbSpec {
        slash_command: true,
        name: "down",
        args: "[--now] [--timeout <dur>] [--wait] [--all] [--] [<name>]",
        summary: "zygo down: stop the workspace of this folder or of <name>, in the foreground (detached from an agent or from a pane of that workspace). /zygo:down takes only --now and stops the workspace of this session, detached",
        scope: Scope::None,
        // The slash form takes only `--now` (W§12, OP11). `zygo down` in a shell names the folder's workspace, not the
        // session's, so the command file does not send the model to the shell.
        slash_args: Some("[--now]"),
        slash_body: Some(
            "zygo handles /zygo:down before the model sees it. If this text reaches you, /zygo:down did not run: tell the user that it failed. Do not run zygo down in a shell: it stops the workspace of the current folder, not the workspace of this session.\n",
        ),
        shell_fallback: false,
        raw_args: false,
    },
    VerbSpec { name: "ls", args: "", summary: "One line per workspace with its state", scope: Scope::None, ..PLAIN },
    VerbSpec {
        name: "workspace",
        args: "[approve [--verification] [--yes] [--digest <hex>]]",
        summary: "Status of this session's or this folder's workspace; approve: approve this repository's workspace files and verification policy on this machine",
        scope: Scope::None,
        shell_fallback: false,
        ..PLAIN
    },
    // D§10.1: the `decision` reply carries `<args>` as given, so its tokens are not split.
    VerbSpec {
        name: "decision",
        args: "ls|show|deps|check …",
        summary: "Decision records; /zygo:decision replies with the shell command",
        scope: Scope::None,
        raw_args: true,
        ..PLAIN
    },
    VerbSpec {
        slash_command: true,
        name: "mail",
        args: "send|read|ls …",
        summary: "Unread mail of this workspace's members; /zygo:mail lists only",
        scope: Scope::None,
        // The slash form lists only (M§8), so the command file runs only `zygo mail ls`; send and read stay MCP tools.
        slash_args: Some("[ls [<name>]]"),
        slash_body: Some(
            "zygo handles /zygo:mail before the model sees it. If this text reaches you, the arguments are: $ARGUMENTS\nIf they are empty or their first word is ls, run: zygo mail ls $ARGUMENTS (take out that first ls, so that ls is not given twice). For any other first word, do not run zygo: tell the user that /zygo:mail only lists, and that send and read are MCP tools (mail_send and mail_read).\n",
        ),
        shell_fallback: true,
        raw_args: false,
    },
    VerbSpec {
        name: "work-size",
        args: "[<id>|none|--json]",
        summary: "Work-size definition for the next session start, or active session JSON",
        scope: Scope::NextLaunch,
        ..PLAIN
    },
];

pub static VERB_SPECS: &[VerbSpec] = &SPECS;

/// The row of the verb `name`. Panics when no row has that name: a caller names a verb of this table.
pub fn spec(name: &str) -> &'static VerbSpec {
    VERB_SPECS.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no verb row `{name}`"))
}
