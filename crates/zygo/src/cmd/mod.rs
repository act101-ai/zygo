use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::SystemTime;
use zygo_core::exit::ExitCode;
use zygo_core::hook::set_slash_dispatch;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::Agent;
use zygo_core::ClientSpec;
use zygo_proxy::client::ClientError;

pub mod attach;
pub mod auth;
pub mod auto_tmux;
pub mod client;
pub mod compact;
pub mod compact_tool;
pub mod completions;
pub mod config;
pub mod decision;
pub mod doctor;
pub mod down;
pub mod gc;
pub mod guards;
mod handoff;
pub mod handoff_file;
pub mod help;
pub mod hook;
pub mod init;
pub mod learn;
pub mod loadout;
pub mod ls;
pub mod mail;
mod mail_pair;
pub mod marketplace;
pub mod mcp;
pub mod member;
pub mod models;
pub mod output_style;
pub mod plan;
pub mod plugin;
pub mod plugin_verbs;
pub mod plugins;
pub mod profile;
pub mod redaction;
pub mod restore;
pub mod results;
pub mod role_effort;
pub mod serve;
pub mod session;
pub mod status;
pub mod statusline;
mod transport;
pub mod units;
pub mod up;
pub mod update;
pub mod usage;
pub mod verbs;
pub mod verify;
pub mod work;
pub mod work_size;
pub mod workspace;
mod workspace_approve;
mod workspace_files;
pub mod ws;

use client::agy::LaunchAgy;
use client::claude_code::Launch;
use client::opencode::LaunchOpenCode;
use verbs::{VerbCtx, VERBS};
pub use zygo_config::display::EscapedLines;

/// Writes `text` to stdout and flushes; the error of a failed write is the result.
pub fn write_out(text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    out.write_all(text.as_bytes()).and_then(|()| out.flush())
}

/// Writes `text` to stdout and flushes. A closed reader (`BrokenPipe`) ends the write silently; any other error is one
/// stderr line. Never panics and never changes the exit status (`print!` panics on any write error).
pub fn print_out(text: &str) {
    use std::io::Write;
    if let Err(e) = write_out(text)
        && e.kind() != std::io::ErrorKind::BrokenPipe
    {
        let _ = writeln!(std::io::stderr(), "zygo: cannot write to stdout: {e}");
    }
}

/// Writes `text` to stderr and flushes. Every write error is ignored; never panics and never changes the exit status
/// (`eprint!` panics on any write error).
pub fn print_err(text: &str) {
    use std::io::Write;
    let mut err = std::io::stderr().lock();
    let _ = err.write_all(text.as_bytes()).and_then(|()| err.flush());
}

/// A verb error caused by wrong usage; the process exits 2 (§8.2) instead of 1.
#[derive(Debug)]
pub struct UsageError(pub String);

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UsageError {}

/// The OP5 text: native Windows has no workspace features (W§8.1 step 1).
pub(crate) const OP5: &str = "workspaces need tmux; run zygo in WSL";

/// `Err(UsageError(OP5))` on Windows, else `Ok`. The first call of every workspace verb, before any library call.
pub(crate) fn op5() -> Result<(), UsageError> {
    if cfg!(windows) {
        Err(UsageError(OP5.to_string()))
    } else {
        Ok(())
    }
}

/// `op5` for a CLI arm: on `Err`, prints `<OP5>\n` on stderr and gives `Some(2)`.
pub(crate) fn op5_exit() -> Option<i32> {
    match op5() {
        Ok(()) => None,
        Err(e) => {
            print_err(&format!("{e}\n"));
            Some(ExitCode::Usage as i32)
        }
    }
}

/// The first `tmux` in the absolute entries of `PATH` (D2): the rule of the doctor probes.
pub(crate) fn find_tmux() -> Option<PathBuf> {
    let entries = doctor::absolute_entries(std::env::var_os("PATH").as_deref())?;
    which::which_in("tmux", Some(entries), std::env::current_dir().unwrap_or_default()).ok()
}

/// An absolute path that cannot exist (`/dev/null` is not a folder): the `tmux` when `find_tmux` finds none (D2).
pub(crate) const NO_TMUX_PATH: &str = "/dev/null/tmux";

/// `find_tmux()`, else `PathBuf::from(NO_TMUX_PATH)` (D2). Every workspace verb uses it; never a bare `tmux`.
pub(crate) fn tmux_program() -> PathBuf {
    find_tmux().unwrap_or_else(|| PathBuf::from(NO_TMUX_PATH))
}

/// The merged user config only (D3, AU10, AU22): no repository and no team layer.
pub(crate) fn user_merged(paths: &Paths) -> Result<zygo_config::Merged, zygo_config::ConfigError> {
    zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None })
}

/// `user_merged` for a CLI arm (D3): a load error prints `zygo <verb>: <error escaped>` and gives exit 11.
pub(crate) fn user_merged_or_exit(paths: &Paths, verb: &str) -> Result<zygo_config::Merged, i32> {
    user_merged(paths).map_err(|e| {
        print_err(&format!("zygo {verb}: {}\n", zygo_core::esc(&e.to_string())));
        ExitCode::ConfigInvalid as i32
    })
}

/// The user config only (D3, AU10, AU22): no repository and no team layer.
pub(crate) fn user_config(paths: &Paths) -> Result<zygo_config::Config, zygo_config::ConfigError> {
    user_merged(paths).map(|m| m.config)
}

/// The D10 text of a failed `std::env::current_dir()`, without the `zygo: ` prefix.
pub(crate) fn cwd_error(e: &std::io::Error) -> String {
    format!("cannot read the current folder: {}", zygo_core::esc(&e.to_string()))
}

/// `std::env::current_dir()` for a CLI arm (D10): on error, prints `zygo: <cwd_error>` and gives exit 1.
pub(crate) fn cwd_or_exit() -> Result<PathBuf, i32> {
    std::env::current_dir().map_err(|e| {
        print_err(&format!("zygo: {}\n", cwd_error(&e)));
        1
    })
}

/// The plugin of the default set that gives the workspace verbs, the hook `workspace` and the workspace checks (PH-23).
pub(crate) const WORKSPACE_PLUGIN: &str = "zygo-workspace";

/// The line when the plugin `zygo-workspace` of the default set is not loaded (PH-23).
pub(crate) const NO_WORKSPACE_PLUGIN: &str = "the plugin zygo-workspace is not loaded; zygo plugins shows the plugins of the default set";

/// The reply of a verb of a plugin of the default set (`zygo-workspace`, `zygo-work`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PluginVerbOut {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

/// The plugin of the default set that gives the verb `plan` (PH-24).
pub(crate) const WORK_PLUGIN: &str = "zygo-work";

/// The line when the plugin `zygo-work` of the default set is not loaded (PH-24).
pub(crate) const NO_WORK_PLUGIN: &str = "the plugin zygo-work is not loaded; zygo plugins shows the plugins of the default set";

/// The verb `name` of the plugin `zygo-workspace` (PH-23; the protocol of `plugins/zygo-workspace/src/verb.rs`): the
/// form (`cli` or `slash`) and `save` or `-` before `args`. The plugins are the session's (`ctx.session_dir`), else
/// those of the user config. A CLI call runs in CLI mode, with zygo's stdin, stdout and stderr (D42); a slash call gets
/// the time left of the hook bound (D43). `Err`: the line when the plugin is not loaded or faults.
pub(crate) fn workspace_verb(ctx: &VerbCtx, name: &str, args: &[String]) -> Result<PluginVerbOut, String> {
    workspace_verb_with(ctx, name, args, zygo_plugin_host::session::SessionOpts::default())
}

/// [`workspace_verb`] with the session options `base` (the CLI mode is set from `ctx`): `zygo up` gives the team read
/// of `core-config.team-max-members` there (PH-23).
pub(crate) fn workspace_verb_with(
    ctx: &VerbCtx,
    name: &str,
    args: &[String],
    base: zygo_plugin_host::session::SessionOpts,
) -> Result<PluginVerbOut, String> {
    plugin_verb_with(ctx, WORKSPACE_PLUGIN, NO_WORKSPACE_PLUGIN, name, args, base, true)
}

/// The verb `name` of the plugin `plugin` of the default set, by the protocol of [`workspace_verb`]; `missing` is the
/// line when the plugin is not loaded. With `fallback` false, a call in a session uses the plugins of the session only:
/// the plugins of the user config run in a scratch folder, and a verb that writes the session folder must not write
/// there. The caller holds no lock of stdin: a CLI call gives zygo's stdin to the plugin.
pub(crate) fn plugin_verb_with(
    ctx: &VerbCtx,
    plugin: &str,
    missing: &str,
    name: &str,
    args: &[String],
    base: zygo_plugin_host::session::SessionOpts,
    fallback: bool,
) -> Result<PluginVerbOut, String> {
    use zygo_plugin_host::{Call, Form, Outcome, Point, Reply};
    let mut full = vec![if ctx.slash { "slash" } else { "cli" }.to_string(), if ctx.save { "save" } else { "-" }.to_string()];
    full.extend(args.iter().cloned());
    let form = if ctx.slash {
        Form::Slash { left: zygo_hooks::prompt::verb_time_left().unwrap_or(std::time::Duration::from_millis(4500)) }
    } else {
        Form::Cli
    };
    let opts = zygo_plugin_host::session::SessionOpts { cli: !ctx.slash, ..base };
    let mut tries = vec![ctx.session_dir.as_ref()];
    if ctx.session_dir.is_some() && fallback {
        tries.push(None);
    }
    for sd in tries {
        let Some(plugins) = plugin_verbs::open_with(&ctx.paths, sd, &|| plugin_verbs::local_merged(&ctx.paths), opts.clone()) else { continue };
        let (mut session, _scratch) = plugins.into_parts();
        // D64: the first-party plugin only, never a plugin of that name from another source.
        let Some(c) = session.first_party_contribution(Point::Verb, plugin, name) else {
            continue;
        };
        return match session.call_as(&c, Call::Verb { args: full, tty: !ctx.slash && std::io::IsTerminal::is_terminal(&std::io::stdout()) }, form) {
            Outcome::Contributed(Reply::Verb(o)) => Ok(PluginVerbOut { stdout: o.stdout, stderr: o.stderr, code: o.code }),
            Outcome::Contributed(_) => Err(format!("zygo {name}: plugin {plugin}: not a verb reply")),
            Outcome::Absent(kind) => Err(format!("zygo {name}: plugin {plugin}: verb fault ({}); no result", kind.as_str())),
        };
    }
    Err(format!("zygo {name}: {missing}"))
}

/// [`workspace_verb`] for a verb that gives a text: code 0 is the text, code 2 a [`UsageError`], code 3 an
/// [`EscapedLines`] of the stderr lines, any other code an error with the plugin's stderr; a plugin that is not loaded
/// or faults is an error with its line.
pub(crate) fn workspace_text(ctx: &VerbCtx, name: &str, args: &[String]) -> anyhow::Result<String> {
    verb_text(workspace_verb(ctx, name, args))
}

/// The text of a plugin verb reply by the codes of [`workspace_text`].
pub(crate) fn verb_text(r: Result<PluginVerbOut, String>) -> anyhow::Result<String> {
    match r {
        Ok(o) if o.code == 0 => Ok(o.stdout),
        Ok(o) if o.code == 2 => Err(UsageError(o.stderr).into()),
        Ok(o) if o.code == 3 => Err(EscapedLines::new(o.stderr.lines()).into()),
        Ok(o) => Err(anyhow::anyhow!(o.stderr)),
        Err(line) => Err(anyhow::anyhow!(line)),
    }
}

/// The verb `name` of the plugin `zygo-work` (PH-24) with the facts `facts` of the core's verb seam
/// (`SessionOpts::work_facts`, read by the plugin through `work-units.facts`), by the codes of [`workspace_text`]. In a
/// session only the session's plugins run it: its verbs write the session folder (the plan report).
pub(crate) fn work_text(ctx: &VerbCtx, name: &str, args: &[String], facts: serde_json::Value) -> anyhow::Result<String> {
    let base = zygo_plugin_host::session::SessionOpts { work_facts: Some(facts.to_string()), ..Default::default() };
    verb_text(plugin_verb_with(ctx, WORK_PLUGIN, NO_WORK_PLUGIN, name, args, base, false))
}

/// The `VerbCtx` of a CLI form.
pub(crate) fn cli_ctx() -> VerbCtx {
    VerbCtx { slash: false, save: false, session_dir: SessionDir::from_env(), paths: Paths::from_env() }
}

/// The exit of a verb result: its text on stdout, or its error on stderr with exit 2 for a `UsageError`, the server
/// code for an unreachable server, else 1.
pub(crate) fn finish(r: anyhow::Result<String>) -> i32 {
    match r {
        Ok(out) => {
            if !out.is_empty() {
                print_out(&format!("{out}\n"));
            }
            0
        }
        Err(e) => {
            print_err(&format!("{}\n", zygo_config::display::error_text(&e)));
            if e.downcast_ref::<compact::CompactFailed>().is_some_and(|c| matches!(c.0, ClientError::Unreachable(_)))
                || e.downcast_ref::<zygo_launch::serve_client::Unreachable>().is_some()
            {
                ExitCode::ServerUnreachable as i32
            } else if e.downcast_ref::<verbs::ConfigInvalidError>().is_some() {
                ExitCode::ConfigInvalid as i32
            } else if e.downcast_ref::<UsageError>().is_some() {
                2
            } else {
                1
            }
        }
    }
}

#[derive(Parser)]
#[command(name = "zygo", version, about = "Wraps Claude Code and OpenCode", disable_help_subcommand = true)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

/// The `zygo` command, with the subcommand of each client that is not `client::listed` hidden (K§6.2.7).
pub fn cli_command() -> clap::Command {
    hide_unlisted(Cli::command(), &Agent::ALL.map(Agent::spec))
}

/// `cmd` with the subcommand `spec.verb` of each of `specs` hidden when the client is not `client::listed`, and
/// shown when it is.
pub fn hide_unlisted(cmd: clap::Command, specs: &[&ClientSpec]) -> clap::Command {
    specs.iter().fold(cmd, |cmd, spec| cmd.mut_subcommand(spec.verb, |s| s.hide(!client::listed(spec))))
}

/// Trailing words and `--save` for a verb; the handler gets the raw argv.
#[derive(Args)]
struct VerbArgs {
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    args: Vec<String>,
    /// Also write the change to user config
    #[arg(long)]
    save: bool,
}

/// The `--compact` error line shared by the launch subcommands (exit 2).
pub(crate) fn bad_compact(agent: &str, v: &str) -> String {
    format!("zygo {agent}: bad --compact value `{v}`: use <tokens>, <n>k or <n>m from 100k to 10m, or off")
}

#[derive(Subcommand)]
enum Cmd {
    /// Write a private handoff document
    #[command(hide = true)]
    HandoffFile,
    /// Set the session handoff threshold
    Handoff(VerbArgs),
    /// Launch Claude Code
    Claude(Launch),
    /// Launch OpenCode
    Opencode(LaunchOpenCode),
    /// Launch Antigravity
    Agy(LaunchAgy),
    /// Serve mode
    Serve {
        #[arg(long)]
        listen: Option<String>,
        #[arg(long)]
        tls_cert: Option<String>,
        #[arg(long)]
        tls_key: Option<String>,
        #[command(subcommand)]
        sub: Option<ServeCmd>,
    },
    /// Mode, server, profile, work item, repo policy, session status
    Status {
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Check agents, keys, server and plugins
    Doctor {
        /// Output as JSON
        #[arg(long)]
        json: bool,
        /// Exit 1 when any check reports a failure
        #[arg(long)]
        strict: bool,
    },
    /// First-run setup wizard and environment check
    Init(init::InitArgs),
    /// Generate shell completions (bash, zsh, fish, powershell)
    Completions(completions::CompletionsArgs),
    /// List catalog models, providers, context windows, and role mappings
    Models(models::ModelsArgs),
    /// Reclaim stale plugin caches, orphaned temp dirs, and compact usage.db
    Gc(gc::GcArgs),
    /// Set the compaction window: <tokens|on|off>
    Compact {
        arg: String,
        /// Session id; default `ZYGO_SESSION`
        #[arg(long)]
        session: Option<String>,
    },
    /// Model profiles: [<name>|none], list, show <name>, use <name>
    #[command(args_conflicts_with_subcommands = true)]
    Profile {
        /// Profile name, or `none`
        name: Option<String>,
        #[command(subcommand)]
        sub: Option<ProfileCmd>,
    },
    /// Current work item and report
    #[command(args_conflicts_with_subcommands = true)]
    Work {
        /// Work id, or `clear`
        id: Option<String>,
        #[command(subcommand)]
        sub: Option<WorkCmd>,
    },
    /// The plan lines and the lead's report: [report <text>|clear]
    Plan(VerbArgs),
    /// Usage and savings
    Usage {
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        since: Option<String>,
        #[arg(long)]
        daily: bool,
        #[arg(long)]
        sync: bool,
        #[arg(long)]
        modules: bool,
        #[arg(long)]
        plugins: bool,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Plugin marketplaces
    Marketplace {
        #[command(subcommand)]
        sub: MarketplaceCmd,
    },
    /// Plugins
    Plugins {
        #[command(subcommand)]
        sub: Option<PluginsCmd>,
    },
    /// Plugin tools (hidden alias; prefer `zygo plugins check`)
    #[command(hide = true)]
    Plugin {
        #[command(subcommand)]
        sub: PluginCmd,
    },
    /// Provider credentials: <provider> add|list|status|rm; list (every provider)
    Auth {
        /// A configured provider name, or `list` alone for every provider
        provider: String,
        verb: Option<auth::Verb>,
        name: Option<String>,
    },
    /// Configuration
    Config {
        #[command(subcommand)]
        sub: ConfigCmd,
    },
    /// Run the verification of this commit and record the result
    Verify,
    /// Replace the binary from the latest release
    Update {
        #[arg(long)]
        version: Option<String>,
        #[arg(long)]
        check: bool,
    },
    /// Every verb, or one verb's details
    Help { verb: Option<String> },
    /// Result trimming: on|off|threshold <bytes>
    Results(VerbArgs),
    /// Set the transport for the next session start
    Transport { value: String },
    /// Set the output style for the next session start
    OutputStyle { value: String },
    /// Set a role's reasoning effort for the next session start
    RoleEffort { role: String, level: String },
    /// Work-size definition for the next session start, or active session JSON
    WorkSize(VerbArgs),
    /// Redaction passes: [content on|off]
    Redaction(VerbArgs),
    /// Guard levels: [<guard> <level>]
    Guards(VerbArgs),
    /// Work units: on|off
    Units(VerbArgs),
    /// The compact MCP tool: on|off
    CompactTool(VerbArgs),
    /// Status line settings
    Statusline(VerbArgs),
    /// Scan friction rules, clear captures, or switch live capture
    Learn(learn::LearnArgs),
    /// Start or restore the workspace of this repository
    Up(up::UpArgs),
    /// Stop the workspace of this folder or of <name>: drain, snapshot, stop; in the foreground, detached when run from an agent or from a pane of that workspace
    Down(down::DownArgs),
    /// List workspaces
    #[command(alias = "list")]
    Ls {
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    /// Attach to a running workspace
    Attach(attach::AttachArgs),
    /// List the sessions that a crash or a closed terminal left, delete their records, or resume them as windows of a tmux session
    Restore(restore::RestoreArgs),
    /// Find a session by process id or folder
    Session(session::SessionArgs),
    /// Loadouts and their source
    Loadout(loadout::LoadoutArgs),
    /// Decision records: new, ls, show, deps, check
    // `-h`/`--help` reach `decision::run_in` in any position, which prints the usage line.
    #[command(disable_help_flag = true)]
    Decision {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Status of this session's or this folder's workspace; approve: approve this repository's workspace files
    Workspace(VerbArgs),
    /// Workspace tools: forget, forget-pane
    Ws(ws::WsArgs),
    /// Internal: MCP server started by the agents
    Mcp {
        #[arg(long)]
        agent: Option<Agent>,
    },
    /// Internal: hook entry started by the agents
    Hook {
        name: String,
        /// claude-code or opencode
        #[arg(long)]
        agent: Option<String>,
        #[arg(long)]
        event: Option<String>,
    },
    /// Internal: a previously scheduled handoff sender.
    #[command(hide = true, name = "handoff-send")]
    HandoffSend { dir: std::path::PathBuf, id: String, nonce: String },
    /// Internal: the mark line of a subagent's background command records its process group (D70)
    #[command(hide = true, name = "bg-mark")]
    BgMark { file: std::path::PathBuf },
}

#[derive(Subcommand)]
enum ServeCmd {
    /// Manage serve tokens
    Token {
        #[command(subcommand)]
        sub: TokenCmd,
    },
    /// Reload the server config
    Reload,
}

#[derive(Subcommand)]
enum TokenCmd {
    /// Create a token
    New { label: String },
}

#[derive(Subcommand)]
enum ProfileCmd {
    #[command(alias = "ls")]
    List,
    Show {
        name: String,
    },
    Use {
        name: String,
    },
}

#[derive(Subcommand)]
enum WorkCmd {
    /// Work report
    Report {
        unit: Option<String>,
        #[arg(long)]
        since: Option<String>,
    },
}

#[derive(Subcommand)]
enum MarketplaceCmd {
    Add {
        source: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long = "ref")]
        git_ref: Option<String>,
        // Repeats parse here and reach `parse_add`, which gives the usage error that names the comma form.
        #[arg(long)]
        enable: Vec<String>,
    },
    #[command(alias = "ls")]
    List,
    Update {
        name: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        accept: bool,
    },
    Remove {
        name: String,
    },
}

#[derive(Subcommand)]
enum PluginsCmd {
    #[command(alias = "ls")]
    List {
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    Sync,
    Enable {
        spec: Option<String>,
        #[arg(long)]
        yes: bool,
    },
    Disable {
        spec: Option<String>,
    },
    Approve {
        spec: Option<String>,
        #[arg(long)]
        yes: bool,
    },
    /// Check a plugin directory
    Check {
        dir: String,
    },
}

#[derive(Subcommand)]
enum PluginCmd {
    /// Check a plugin directory
    Check { dir: String },
}

#[derive(Subcommand)]
enum ConfigCmd {
    Show {
        #[arg(long)]
        layer: Option<String>,
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
    Check,
}

/// Splits a verb's raw tokens into (`--save` seen, handler args). `--save` is removed;
/// the first `--` ends option handling: it is dropped and every later token passes through.
fn verb_tokens(raw: Vec<String>) -> (bool, Vec<String>) {
    let mut save = false;
    let mut options = true;
    let mut args = Vec::new();
    for t in raw {
        if options && t == "--" {
            options = false;
        } else if options && t == "--save" {
            save = true;
        } else {
            args.push(t);
        }
    }
    (save, args)
}

/// Runs a verb: `args` are the raw tokens after the verb, split by `verb_tokens` unless the verb has `raw_args`.
fn run_verb(name: &str, raw: Vec<String>, slash: bool) -> anyhow::Result<String> {
    let verb = VERBS.iter().find(|v| v.spec.name == name).ok_or_else(|| anyhow::anyhow!("unknown verb `{name}`; try help"))?;
    // FM§6.7: a verb with `raw_args` (`decision`, D§10.1) gets its tokens as given, with no `--save` parse.
    let (save, args) = if verb.spec.raw_args { (false, raw) } else { verb_tokens(raw) };
    let ctx = VerbCtx { slash, save, session_dir: SessionDir::from_env(), paths: Paths::from_env() };
    (verb.handler)(&ctx, &args)
}

fn slash(verb: &str, args: &str) -> anyhow::Result<String> {
    run_verb(verb, args.split_whitespace().map(str::to_owned).collect(), true)
}

/// The process's terminal (`ZYGO_TEST_ASSUME_TTY=1` counts it as a terminal under `test-hooks`): the update check and
/// the approval question (PS§6.11) read its state.
pub(crate) fn terminal() -> update::Terminal {
    #[cfg(feature = "test-hooks")]
    let assume_tty = std::env::var_os("ZYGO_TEST_ASSUME_TTY").is_some_and(|v| v == "1");
    #[cfg(not(feature = "test-hooks"))]
    let assume_tty = false;
    update::Terminal::new(assume_tty)
}

/// PS§6.11: a launch of the client `spec` asks the approval question only when stdin and stderr are a terminal
/// (`tty`), `args` do not put the client in print mode ([`ClientSpec::is_print`]: Claude Code `-p`/`--print`,
/// OpenCode `run`), and neither `ZYGO_SESSION` nor `ZYGO_WORKSPACE` is set (any value, an empty one too).
pub fn interactive_launch(spec: &ClientSpec, args: &[String], env: &dyn Fn(&str) -> Option<OsString>, tty: bool) -> bool {
    tty && !spec.is_print(args) && env("ZYGO_SESSION").is_none() && env("ZYGO_WORKSPACE").is_none()
}

/// PS§6.11: the approval callback of a launch; `None` for a launch that is not interactive, and then `io` is not
/// called (no stream is made, no byte is read or written).
pub fn approval_callback(
    spec: &ClientSpec,
    args: &[String],
    env: &dyn Fn(&str) -> Option<OsString>,
    tty: bool,
    paths: Paths,
    io: impl FnOnce() -> plugins::AnswerIo,
) -> Option<zygo_launch::ApprovalCallback> {
    interactive_launch(spec, args, env, tty).then(|| client::launch_callback(paths, io()))
}

/// The update check before an agent launch (auto-update design), with the process's own environment, binary and
/// terminal. `rest` holds the arguments passed to the agent `spec`. `Some(code)`: exit with `code` and do not launch.
/// A user config that does not load gives no check: the launch reports the error.
fn start_check(spec: &ClientSpec, rest: &[String]) -> Option<i32> {
    let env = |k: &str| std::env::var_os(k);
    let mut io = terminal();
    let paths = Paths::from_env();
    // `[update]` comes from user config only: no repository and no team layer.
    let cfg = zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }).ok()?.config;
    let exe = std::env::current_exe().and_then(std::fs::canonicalize).ok()?;
    match update::start_check(&paths, &cfg, spec, rest, &env, &exe, &mut io) {
        update::StartOutcome::Continue => None,
        update::StartOutcome::Exit { code } => Some(code),
    }
}

/// `zygo <verb>` (K§6.8 flow 1): the release gate of K§6.2.7 directly after the CLI shim's parse, before the results
/// and mail sweeps, the update check and the shim's `run` (the `--name` grammar, the hand-start checks, any write).
/// `Some(2)` after the K§6.2.7 line for a refused client, as the launcher's gate does; `None` for a client that passes
/// and for every other command.
fn verb_gate(c: &Cmd) -> Option<i32> {
    let agent = match c {
        Cmd::Claude(_) => client::claude_code::this_client(),
        Cmd::Opencode(_) => client::opencode::this_client(),
        Cmd::Agy(_) => client::agy::this_client(),
        _ => return None,
    };
    let line = zygo_launch::gate::launch_gate(agent.spec(), &zygo_launch::env::Env::from_process()).err()?;
    print_err(&format!("{line}\n"));
    Some(2)
}

/// The commands that run no results sweep and no mail sweep at their start: hooks and `zygo mcp` (time-bounded; C6),
/// and `zygo ws` (AU71).
fn skips_sweep(c: &Cmd) -> bool {
    match c {
        Cmd::Hook { .. } | Cmd::Mcp { .. } | Cmd::Ws(_) | Cmd::BgMark { .. } | Cmd::Completions(_) | Cmd::Gc(_) | Cmd::Init(_) => true,
        _ => false,
    }
}

/// Whether a plugin verb runs the sweeps at its start: only `mail` (as before its move to the plugin, M§5, AU71), and not
/// its sync child `zygo mail sync --ws-id <id> --background` (mail sync design S§17 row `cmd/mod.rs`) and not the hook's
/// own-pane wake `zygo mail wake-own ...`, which runs inside the time limit of a hook (as hooks, [`skips_sweep`]). The
/// verb `mail` has no core command, so the tokens after it name these forms.
fn fallback_sweeps(name: &str, args: &[String]) -> bool {
    name == "mail" && !is_sync_child(name, args) && args.first().map(String::as_str) != Some("wake-own")
}

/// Whether the call is the hidden sync child `zygo mail sync --ws-id <id> --background`: the verb `mail` with
/// `--background` among its arguments (mail sync design S§8.1). The child prints nothing and exits 101 on a fault.
pub(crate) fn is_sync_child(name: &str, args: &[String]) -> bool {
    name == "mail" && args.iter().any(|a| a == "--background")
}

/// The steps before a plugin verb runs: the sweeps of a command start for `mail` ([`fallback_sweeps`]), and the OP5 check
/// of `mail` (native Windows has no workspace features). `Some`: the exit code that ends the command.
fn before_plugin_verb(name: &str, args: &[String]) -> Option<i32> {
    if fallback_sweeps(name, args) {
        command_sweeps();
    }
    if name == "mail" {
        op5_exit()
    } else {
        None
    }
}

/// The sweeps at the start of a command (§10.1, N71, M§5): results of ended sessions, then the mail sweep. I/O errors
/// are ignored.
fn command_sweeps() {
    let p = Paths::from_env();
    zygo_results::sweep(&p.cache_dir, &p.workspace_cache_dir(), SystemTime::now());
    // OP5: native Windows has no workspace features, so it has no mail sweep (the cfg of `op5`).
    if !cfg!(windows) {
        mail::sweep(&p, SystemTime::now());
    }
}

/// The commands that write or launch (MK§6.8): they run the one-time rewrite of 0.6.6 state before the config load.
/// Hooks, `zygo mcp`, `zygo ws`, `zygo mail` and the read-only verbs keep their time bounds and read through the alias.
fn migrates(c: &Cmd) -> bool {
    matches!(
        c,
        Cmd::Claude(_)
            | Cmd::Opencode(_)
            | Cmd::Agy(_)
            | Cmd::Up(_)
            | Cmd::Plugins { .. }
            | Cmd::Marketplace { .. }
            | Cmd::Profile { .. }
            | Cmd::Config { .. }
            | Cmd::Loadout(_)
    )
}

/// `zygo_plugins::migrate::run` for the paths of the environment; a failure is one warning line (the alias still
/// gives the correct selection, and the next command tries again). The team layer is read only when the rewrite would
/// add the user entry `act101` (MK§6.8): the session's `team.toml`, else the configured server.
fn migrate_state() {
    let team = || verbs::team(&cli_ctx(), "migrate").map_err(|e| e.to_string());
    if let Err(e) = zygo_plugins::migrate::run(&Paths::from_env(), &team) {
        eprintln!("zygo: plugin id migration: {e}; the legacy ids are still read as zygo ids");
    }
}

/// Entry point of the binary; returns the process exit code.
/// The proxy status read of the plugins of this process (`sessions.proxy-status`, PH-23): the core client of the
/// session folder `dir`, bounded by `bound`, and its reply as JSON text.
fn proxy_status(dir: &std::path::Path, bound: std::time::Duration) -> Result<String, String> {
    let c = zygo_proxy::client::SessionClient::from_session_dir(dir).map_err(|e| e.to_string())?;
    let status = c.timeout(bound).status().map_err(|e| e.to_string())?;
    serde_json::to_string(&status).map_err(|e| e.to_string())
}

pub fn run() -> i32 {
    set_slash_dispatch(slash);
    let mut args = std::env::args_os();
    let _ = args.next();
    if args.next().is_some_and(|s| s == mail::VERB) {
        let args: Option<Vec<String>> = args.map(|s| s.into_string().ok()).collect();
        if let Some(args) = args {
            if let Some(code) = mail_pair::dispatch(&args) {
                return code;
            }
        }
    }
    zygo_plugin_host::session::set_proxy_status(std::sync::Arc::new(proxy_status));
    let parsed =
        cli_command().try_get_matches().and_then(|m| Cli::from_arg_matches(&m).map(|cli| (cli, m)).map_err(|e| e.format(&mut cli_command())));
    let (cli, matches) = match parsed {
        Ok(parsed) => parsed,
        Err(e) => {
            use clap::error::ErrorKind;
            let is_hook = std::env::args_os().nth(1).is_some_and(|a| a == "hook");
            if is_hook && !matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) {
                // C6: a hook invocation never fails the agent.
                hook::error_line(e.to_string().lines().next().unwrap_or("invalid arguments"));
                return 0;
            }
            // PH§6.3 "CLI verb": a verb that no core verb has may be a plugin verb; it gets the tokens after it as
            // given. A verb that no plugin contributes keeps the CLI's error.
            if e.kind() == ErrorKind::InvalidSubcommand
                && let Some(name) = std::env::args().nth(1)
            {
                let args: Vec<String> = std::env::args().skip(2).collect();
                if let Some(code) = before_plugin_verb(&name, &args) {
                    return code;
                }
                if let Some(code) = plugin_verbs::run_code(&name, &args, std::io::IsTerminal::is_terminal(&std::io::stdout())) {
                    return code;
                }
            }
            e.exit()
        }
    };
    if matches!(cli.command, Cmd::HandoffFile) {
        return handoff_file::run();
    }
    if let Cmd::HandoffSend { dir, id, nonce } = &cli.command {
        return handoff::run_scheduled(dir, id, nonce);
    }
    // K§6.2.7: a refused `zygo <verb>` ends here, before any sweep (its file deletes) and any other step.
    if let Some(code) = verb_gate(&cli.command) {
        return code;
    }
    // §10.1 and its N71 note: results of ended sessions are swept at the next `zygo` command, except hooks,
    // `zygo mcp` (time-bounded; C6), `zygo ws`, `zygo mail sync --background` (AU71; mail sync design S§17). I/O errors are ignored; the mail sweep (M§5) runs under the same rule.
    if !skips_sweep(&cli.command) {
        command_sweeps();
    }
    if migrates(&cli.command) {
        migrate_state();
    }
    let command = match cli.command {
        Cmd::Ws(a) => return ws::dispatch(a),
        c => c,
    };
    // FM§6.7: an arm only for a command that is not a verb and for the verbs with a shell path of their own (`down`,
    // `ls`, `decision`; `mail` above). Each other verb is found by the name of the parsed subcommand. A new command that
    // is not a verb needs an arm here: the test `verb_table` names each one that has none.
    match &command {
        Cmd::Claude(l) => return start_check(client::claude_code::this_client().spec(), &l.rest).unwrap_or_else(|| client::claude_code::run(l)),
        Cmd::Opencode(a) => return start_check(client::opencode::this_client().spec(), &a.rest).unwrap_or_else(|| client::opencode::run(a)),
        Cmd::Agy(a) => return start_check(client::agy::this_client().spec(), &a.rest).unwrap_or_else(|| client::agy::run(a)),
        Cmd::Serve { .. } => return serve::run(),
        Cmd::Doctor { json, strict } => return doctor::run(*json, *strict),
        Cmd::Init(a) => return init::run(a),
        Cmd::Completions(a) => return completions::run(a),
        Cmd::Models(a) => return models::run(a),
        Cmd::Gc(a) => return gc::run(a),
        Cmd::Verify => return verify::run(),
        Cmd::Plugin { sub: PluginCmd::Check { dir } } => return plugin::run(dir),
        Cmd::Auth { .. } => return auth::run(),
        Cmd::Config { .. } => return config::run(),
        Cmd::Update { version, check } => return update::run(version.as_deref(), *check),
        Cmd::Mcp { agent } => return mcp::run(*agent),
        Cmd::Hook { name, agent, event } => return hook::run(name, agent.as_deref(), event.clone()),
        Cmd::BgMark { file } => return hook::bg_mark(file),
        Cmd::Up(a) => return up::run(a),
        Cmd::Down(a) => return down::run(a),
        Cmd::Ls { json } => {
            let ls_args = if *json { vec!["--json".to_string()] } else { vec![] };
            return finish(ls::verb(&cli_ctx(), &ls_args));
        }
        Cmd::Attach(a) => return attach::run(a),
        Cmd::Restore(a) => return restore::run(a),
        Cmd::Session(a) => return session::run(a),
        Cmd::Transport { value } => return finish(transport::run(&cli_ctx(), value)),
        Cmd::OutputStyle { value } => return finish(output_style::run(&cli_ctx(), value)),
        Cmd::RoleEffort { role, level } => return finish(role_effort::run(&cli_ctx(), role, level)),
        Cmd::Loadout(a) => return loadout::run(a),
        Cmd::Decision { args } => return decision::run(args),
        _ => {}
    }
    let verb = matches.subcommand_name().expect("clap requires a subcommand");
    let raw: Vec<String> = std::env::args().skip(2).collect();
    finish(run_verb(verb, raw, false))
}

#[cfg(test)]
mod tests {
    use super::{verb_tokens, Cli, Cmd};
    use clap::{CommandFactory, Parser};

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn verb_tokens_double_dash() {
        assert_eq!(verb_tokens(v(&["on", "--save"])), (true, v(&["on"])));
        assert_eq!(verb_tokens(v(&["--save", "on"])), (true, v(&["on"])));
        assert_eq!(verb_tokens(v(&["on"])), (false, v(&["on"])));
        assert_eq!(verb_tokens(v(&["--", "--save"])), (false, v(&["--save"])));
        assert_eq!(verb_tokens(v(&["a", "--save", "--", "b", "--save", "--"])), (true, v(&["a", "b", "--save", "--"])));
    }

    /// D§10.1: the `/zygo:decision` reply carries `<args>` as given, `--` and `--save` included.
    #[test]
    fn slash_decision_keeps_its_args() {
        let r = super::slash("decision", "show -- X").unwrap();
        assert_eq!(r, "run in your shell: zygo decision show -- X");
        let r = super::slash("decision", "ls --save -- --save").unwrap();
        assert_eq!(r, "run in your shell: zygo decision ls --save -- --save");
    }

    #[test]
    fn plugins_enable_and_approve_accept_yes() {
        assert!(Cli::try_parse_from(["zygo", "plugins", "enable", "team:demo", "--yes"]).is_ok());
        assert!(Cli::try_parse_from(["zygo", "plugins", "approve", "team:demo", "--yes"]).is_ok());
        assert_eq!(verb_tokens(v(&["enable", "team:demo", "--yes"])), (false, v(&["enable", "team:demo", "--yes"])));
        assert!(Cli::try_parse_from(["zygo", "plugins", "sync", "--yes"]).is_err());
    }

    #[test]
    fn marketplace_add_enable_takes_a_value() {
        assert!(Cli::try_parse_from(["zygo", "marketplace", "add", "/x", "--enable", "all"]).is_ok());
        assert!(Cli::try_parse_from(["zygo", "marketplace", "add", "/x", "--enable"]).is_err());
        assert!(Cli::try_parse_from(["zygo", "marketplace", "update", "team", "--accept"]).is_ok());
        assert!(Cli::try_parse_from(["zygo", "marketplace", "update", "--all"]).is_ok());
    }

    #[test]
    fn plugins_without_subcommand_is_list() {
        assert!(Cli::try_parse_from(["zygo", "plugins"]).is_ok());
        assert!(Cli::try_parse_from(["zygo", "plugins", "list"]).is_ok());
    }

    #[test]
    fn compact_takes_a_session_value_and_no_save() {
        assert!(Cli::try_parse_from(["zygo", "compact", "600k", "--session", "S1"]).is_ok());
        assert!(Cli::try_parse_from(["zygo", "compact", "600k", "--session", "S1", "--save"]).is_err());
        assert!(Cli::try_parse_from(["zygo", "compact", "600k", "--session"]).is_err());
    }

    #[test] // M§6: `--name <n>` on both launch verbs; DR-4 carried item: the help names `new`
    fn launch_name_parses_for_both_agents_and_help_lists_decision_new() {
        let Cmd::Claude(l) = Cli::try_parse_from(["zygo", "claude", "--name", "elena", "--", "-p"]).unwrap().command else { panic!() };
        assert_eq!((l.name.as_deref(), l.rest.clone()), (Some("elena"), vec!["-p".to_string()]));
        let Cmd::Opencode(a) = Cli::try_parse_from(["zygo", "opencode", "--name", "elena"]).unwrap().command else { panic!() };
        assert_eq!(a.name.as_deref(), Some("elena"));
        let Cmd::Claude(l) = Cli::try_parse_from(["zygo", "claude"]).unwrap().command else { panic!() };
        assert_eq!(l.name, None);
        assert!(Cli::command().render_help().to_string().contains("Decision records: new, ls, show, deps, check"));
    }

    #[test]
    fn agy_command_parses_flags_and_native_arguments() {
        let Cmd::Agy(a) = Cli::try_parse_from(["zygo", "agy", "--output-style", "brief", "--", "--model", "native"]).unwrap().command else {
            panic!()
        };
        assert_eq!(a.output_style.as_deref(), Some("brief"));
        assert_eq!(a.rest, ["--model", "native"]);
    }

    #[test] // AU71, S§17 row cmd/mod.rs: the sweep rule
    fn sweep_skips_hooks_mcp_ws_and_mail_sync_background() {
        // U2
        let cmd = |a: &[&str]| Cli::try_parse_from(a).unwrap().command;
        assert!(super::skips_sweep(&cmd(&["zygo", "ws", "forget", "app"])));
        assert!(super::skips_sweep(&cmd(&["zygo", "mcp"])));
        assert!(!super::skips_sweep(&cmd(&["zygo", "status"])));
        // The verb `mail` is the plugin's: its sync child is named by the fallback's tokens.
        let t = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(!super::fallback_sweeps("mail", &t(&["sync", "--ws-id", "0123456789abcdef", "--background"])));
        assert!(super::fallback_sweeps("mail", &t(&["sync"])));
        assert!(super::fallback_sweeps("mail", &t(&["ls"])));
        assert!(!super::fallback_sweeps("other", &t(&["ls"])));
    }
}
