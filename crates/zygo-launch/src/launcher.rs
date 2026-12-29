//! The launch sequence (§8.2): the release gate (K§6.2.7), config (with the team layer in serve mode), profile,
//! repository and work item, proxy or team server and session, plugins, the agent's config, the child, and the cleanup
//! at exit.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use zygo_config::filters_file::{merged_shaping_plugin_table, SHAPING_PLUGIN};
use zygo_config::keys::default_store;
use zygo_config::profile::{requested, select, valid_name, validate, Profile};
use zygo_config::repo_def::{check_default, check_pinned, is_workspace_approved_in, short, Definition, GitRunner, Pin, PinnedUse, SystemGit, Use};
use zygo_config::{load, LoadContext, Merged};
use zygo_core::module::ViewUse;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::{LegendEntry, Member, ResumeNote, SessionView, ViewWorkspace, WorkItemView};
use zygo_core::update_state::{read_client, read_zygo, ClientResult, Zygo};
use zygo_core::{Agent, ClientSpec};
use zygo_plugins::select::{client_own_act101, known_plugins, selection, PluginId, Selection};
use zygo_plugins::snapshot::needs_approval;
use zygo_plugins::sync::{sync_all_in, TOTAL};
use zygo_proxy::client::{ClientError, SessionClient, WindowArg};
use zygo_proxy::plugin_stage::{PluginAttach, SessionStages};
use zygo_proxy::server::StartOpts;
use zygo_proxy::session::{SessionGrant, SessionRequest};
use zygo_proxy::{Proxy, ProxyHandle};
use zygo_redact::act_lite_store::{read_with, Lookup};
use zygo_usage::Store;
use zygo_work::current::{resolve_noted, stderr_lines};
use zygo_work::repo::{checkout, repository_id};
use zygo_work::WorkItem;
use zygo_workspace::identity::workspace_id;

use crate::adapter::{AgentAdapter, LaunchCtx, PluginRequest, ProxyConnection};
use crate::env::Env;
use crate::launch_mode::{decide, KeySource, LaunchKeys};
use crate::plugin_host;
use crate::serve_client::{self, end_rows, write_team, Bounds, Heartbeat, Refused, ServeClient, HEARTBEAT_EVERY};
use crate::{session_dir, signals};

/// The bound of the repository lookup (§8.2 step 1), of `act-lite --version` (§10.5) and of the agent `--version`
/// probe (spec §7 note 2026-11-19: as act-lite, §10.5).
const BOUND: Duration = Duration::from_secs(2);

thread_local! {
    static EXIT_LINES: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

/// Capture the formatted summary for one wrapped launch instead of printing it.
pub fn capture_exit_lines<T>(run: impl FnOnce() -> T) -> (T, Vec<String>) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            EXIT_LINES.with(|lines| *lines.borrow_mut() = None);
        }
    }
    EXIT_LINES.with(|lines| *lines.borrow_mut() = Some(Vec::new()));
    let _reset = Reset;
    let result = run();
    let lines = EXIT_LINES.with(|lines| lines.borrow_mut().take().unwrap_or_default());
    (result, lines)
}

fn capture_exit_line(line: &str) -> bool {
    EXIT_LINES.with(|lines| {
        if let Some(lines) = lines.borrow_mut().as_mut() {
            lines.push(line.to_owned());
            true
        } else {
            false
        }
    })
}

pub struct Launcher;

/// How a launch ended (workspaces design AU34, AU60, AU73).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchOutcome {
    /// The process exit code: the agent's own code when it ran; `128 + n` when signal n ended it or stopped the launch.
    pub code: i32,
    /// The signal that ended the agent; `None` for an exit with a code and on every non-unix target.
    pub signal: Option<i32>,
    /// The agent process was started.
    pub spawned: bool,
    /// The launcher received SIGTERM or SIGHUP between the start of its signal handling and the end of its cleanup.
    pub received: bool,
    /// The time from the agent's spawn to the end of its wait; `None` when it was not spawned.
    pub ran: Option<Duration>,
}

/// What a launch records for its outcome besides the code.
#[derive(Default)]
struct Marks {
    signal: Cell<Option<i32>>,
    spawned: Cell<bool>,
    received: Cell<bool>,
    ran: Cell<Option<Duration>>,
    /// The open restore record of this launch (restore design §4.2), written after the spawn.
    restore: RefCell<Option<crate::restore::Open>>,
}

/// The signal handling of one launch. Its drop copies `signals::received()` into the marks; the handling ends after that.
struct Handling<'a> {
    marks: &'a Marks,
    _installed: signals::Installed,
}

impl Drop for Handling<'_> {
    fn drop(&mut self) {
        self.marks.received.set(signals::received());
    }
}

/// Called once, after the session directory exists and before the agent starts, with the session directory, the
/// session id, the resolved agent program, the member of this launch (workspaces design AU34): `LaunchOpts.member`,
/// with or without a user `--settings` (AU59), and the launch environment after the §8.4 deny list
/// (`child_env(&opts.env, &cfg, &[])`): what the agent gets apart from the names zygo sets (FIX-24 diff review round 3,
/// finding 3).
pub type SessionCallback = Box<dyn FnOnce(&SessionDir, &str, &Path, Option<&Member>, &Env) -> anyhow::Result<()> + Send>;

/// The approval question of an interactive launch (plugin sources design PS§6.11, PS-D20 (f)): called once, after the
/// plugin sync and before the delivery, with no store lock held, with the ids that the gate holds back for approval
/// (in id order) and the selection of the launch. It gives the lines that the launch prints.
pub type ApprovalCallback = Box<dyn Fn(&[PluginId], &Selection) -> Vec<String> + Send>;

/// A stop signal is recorded (§8.2 step 2 note 2026-11-19): the launch ends at its next check.
pub fn stop_recorded() -> bool {
    signals::stopped().is_some()
}

/// The error a session callback returns to make the launch a v1 launch (workspaces design AU34, W§8.4): the launcher
/// logs it as any callback error, then sets `member` and `resume_note` to none before it builds the view, the settings
/// and the agent environment.
#[derive(Debug)]
pub struct NotMember(pub String);

impl std::fmt::Display for NotMember {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NotMember {}

/// The error a session callback returns to stop the launch before the agent starts (workspaces design AU34, W-C9;
/// FIX-32 B3): the launcher logs it as any callback error, spawns no agent, and returns exit code 1 (or the code of a
/// signal that stopped it). The callback prints its own line first.
#[derive(Debug)]
pub struct StopLaunch(pub String);

impl std::fmt::Display for StopLaunch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StopLaunch {}

/// The agent session that the launcher starts or resumes (W§8.3, AU3). The launcher puts the adapter's
/// `preassign_args` or `resume_args` before the user's arguments, so before any `--`; for OpenCode, right after a
/// `run` or a `mini` subcommand (OpenCode 2 design V§6.3.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentSession {
    /// A fresh session with this id (`AgentAdapter::preassign_args`).
    Preassign(String),
    /// Resume the session with this id (`AgentAdapter::resume_args`).
    Resume(String),
}

pub struct LaunchOpts {
    /// The user's arguments after `--`.
    pub args: Vec<String>,
    pub profile: Option<String>,
    /// R§9.5, auth providers design A§5.8 (A-D29): a workspace pool member. No profile applies, and each role whose
    /// model has a `claude` route is pinned to `claude` for this launch (`zygo_workspace::up::pool_pins`).
    pub pool_member: bool,
    pub server: Option<String>,
    /// Transport chosen by the launch flag, pane, or session override.
    pub transport: Option<zygo_core::Transport>,
    pub pane_transport: Option<zygo_core::Transport>,
    pub transport_override: Option<zygo_core::Transport>,
    pub output_style: Option<String>,
    pub pane_output_style: Option<String>,
    pub session_output_style: Option<String>,
    pub pane_work_size: Option<toml::Value>,
    pub work_size: Option<String>,
    pub session_work_size: Option<String>,
    pub role_effort: BTreeMap<String, zygo_core::RoleEffort>,
    pub pane_role_effort: BTreeMap<String, zygo_core::RoleEffort>,
    pub session_role_effort: BTreeMap<String, zygo_core::RoleEffort>,
    pub compact: Option<WindowArg>,
    /// Original launch, pane and runtime handoff choices, in precedence order.
    pub handoff: Option<String>,
    pub pane_handoff: Option<String>,
    pub session_handoff: Option<String>,
    /// A stored `zygo compact on` at a resume: native compaction; no profile or `[user]` `compact` applies. `compact`
    /// (the flag) still wins when both are set.
    pub compact_cleared: bool,
    /// `--statusline-program` (a loadout pane's value arrives as the flag): the program that line 2 of the status line
    /// shows (SL§6.6). Over the profile, repository file and user config `program`; `zygo statusline program` is above it.
    pub statusline_program: Option<String>,
    /// `--learn-capture <on|off>` (D12): launch flag overriding loadout pane, profile, repository, user, and team.
    pub learn_capture: Option<bool>,
    /// `[[loadout.<name>.window.pane]] learn_capture` (or `[members.<name>] learn_capture`).
    pub pane_learn_capture: Option<bool>,
    pub yolo: bool,
    pub env: Env,
    pub cwd: PathBuf,
    /// Requested linked checkout; an empty name requests a generated name. After the checkout selection it holds the name of
    /// the checkout that the launch uses, for the resume command.
    pub worktree: Option<String>,
    /// `--tmux` is `Some(true)`, `--no-tmux` is `Some(false)`; the resume command repeats it. A launch that zygo wrapped
    /// in tmux does not get its `--tmux` (`auto_tmux::forwarded`).
    pub tmux: Option<bool>,
    pub paths: Paths,
    /// `Some`: this launch is a workspace member (workspaces design AU58, AU102).
    pub member: Option<Member>,
    /// `true`: a launch with no `member` that starts in a git
    /// repository joins the workspace of that repository as a direct member (automatic enlistment, E AU1). `zygo
    /// claude` and `zygo opencode` set it for a launch that is not a pane member; `ws run` does not.
    pub enlist: bool,
    /// The `--name` of a launch with `enlist` (E AU5): the name of the direct member, or the launch stops.
    pub enlist_name: Option<String>,
    /// The checkout of a launch with `enlist`, as the direct start found it with one git lookup (E§5.1 step 3): the
    /// launch enlists only when it is set, and makes no git call of its own for it.
    pub enlist_at: Option<zygo_workspace::enlist::Found>,
    /// The inputs of the resume note; written to the session view only with `member` (AU72).
    pub resume_note: Option<ResumeNote>,
    /// `Some`: the launcher adds the session arguments of the adapter for it (W§8.3, AU3).
    pub agent_session: Option<AgentSession>,
    /// An error is logged to the session log and the launch goes on.
    pub on_session: Option<SessionCallback>,
    /// R§7.4: the saved pin of this member. `Some`: a repository profile resolves only by the pinned read of this
    /// commit and digest, never by a default-branch read; a pin that is gone, not approved or unread stops the launch.
    pub definition: Option<Pin>,
    /// R§7.4 "The repository of a member launch" (FX-39 R1): the main worktree of the member's workspace (`main_root`
    /// of the workspace record). `Some`: every definition step (the approval check, the pinned read, the default-branch
    /// read) runs at the checkout there, with the workspace id that git gives there; a launch with a pin stops when git
    /// finds no checkout there. `None`: a launch that is not a member reads at its current folder; a launch with a pin
    /// stops.
    pub definition_root: Option<PathBuf>,
    /// R§7.4: set to the pin of this launch's own default-branch read when that read is approved and gives the
    /// requested profile, and that profile passes `validate` and is applied; cleared when the session grant refuses
    /// the profile (`profile_warning`, serve mode); never set by a pinned launch. The member callback reads it before
    /// its start write.
    pub definition_out: Option<Arc<Mutex<Option<Pin>>>>,
    /// `true`: a direct launch writes a restore record after the spawn and keeps it unless the ending is clean (restore
    /// design §4.1, §4.2, D4). `false` for a workspace pane (D10) and by default.
    pub restore: bool,
    /// PS§6.11: `Some` for an interactive launch: the launcher calls it when a selected plugin needs approval. `None`:
    /// the launcher makes no call.
    pub approve: Option<ApprovalCallback>,
    /// `Some`: the built-in layer is this table (`load_with_builtin`).
    #[cfg(feature = "test-hooks")]
    pub builtin: Option<toml::Table>,
    /// `Some`: the launch lines go here, not to stderr.
    #[cfg(feature = "test-hooks")]
    pub stderr: Option<Arc<Mutex<Vec<u8>>>>,
    /// `Some`: the serve-mode heartbeat interval in place of `HEARTBEAT_EVERY`.
    #[cfg(feature = "test-hooks")]
    pub heartbeat: Option<Duration>,
    /// `Some`: the serve client's bounds in place of the §7 values.
    #[cfg(feature = "test-hooks")]
    pub serve_bounds: Option<Bounds>,
    /// `Some`: the repository top level in place of the `checkout` call; `Some(None)`: no repository.
    #[cfg(feature = "test-hooks")]
    pub top: Option<Option<PathBuf>>,
    /// `Some`: the git runner of the workspace-files read (R§8) in place of `SystemGit`.
    #[cfg(feature = "test-hooks")]
    pub definition_git: Option<Arc<dyn GitRunner + Send + Sync>>,
    /// `Some`: the descriptor that the release gate (K§6.2.7) reads in place of the adapter's.
    #[cfg(feature = "test-hooks")]
    pub gate_spec: Option<ClientSpec>,
    /// The one version compare of the crate `zygo` (`zygo::cmd::update::newer`, K§6.5.3), for the exit line of a zygo
    /// update (K§6.5.5, D52 (e)). `None`: no exit line.
    pub newer: Option<fn(&str, &str) -> bool>,
    /// With `stderr` set: `Some(true)` makes the launch lines a terminal for the exit line (D52 (f)); `None` is `false`.
    #[cfg(feature = "test-hooks")]
    pub stderr_tty: Option<bool>,
}

impl LaunchOpts {
    pub fn new(env: Env, cwd: PathBuf, paths: Paths) -> LaunchOpts {
        LaunchOpts {
            args: Vec::new(),
            profile: None,
            pool_member: false,
            server: None,
            transport: None,
            pane_transport: None,
            transport_override: None,
            output_style: None,
            pane_output_style: None,
            session_output_style: None,
            pane_work_size: None,
            work_size: None,
            session_work_size: None,
            role_effort: BTreeMap::new(),
            pane_role_effort: BTreeMap::new(),
            session_role_effort: BTreeMap::new(),
            compact: None,
            handoff: None,
            pane_handoff: None,
            session_handoff: None,
            compact_cleared: false,
            statusline_program: None,
            learn_capture: None,
            pane_learn_capture: None,
            yolo: false,
            env,
            cwd,
            worktree: None,
            tmux: None,
            paths,
            member: None,
            enlist: false,
            enlist_name: None,
            enlist_at: None,
            resume_note: None,
            agent_session: None,
            on_session: None,
            definition: None,
            definition_root: None,
            definition_out: None,
            restore: false,
            approve: None,
            #[cfg(feature = "test-hooks")]
            builtin: None,
            #[cfg(feature = "test-hooks")]
            stderr: None,
            #[cfg(feature = "test-hooks")]
            heartbeat: None,
            #[cfg(feature = "test-hooks")]
            serve_bounds: None,
            #[cfg(feature = "test-hooks")]
            top: None,
            #[cfg(feature = "test-hooks")]
            definition_git: None,
            #[cfg(feature = "test-hooks")]
            gate_spec: None,
            newer: None,
            #[cfg(feature = "test-hooks")]
            stderr_tty: None,
        }
    }
}

/// The launch lines; a write error is ignored (a closed stderr never changes the exit code).
#[derive(Clone)]
struct Out {
    #[cfg(feature = "test-hooks")]
    buf: Option<Arc<Mutex<Vec<u8>>>>,
}

impl Out {
    fn line(&self, s: &str) {
        #[cfg(feature = "test-hooks")]
        if let Some(b) = &self.buf {
            let _ = writeln!(b.lock().unwrap_or_else(|e| e.into_inner()), "{s}");
            return;
        }
        let _ = writeln!(std::io::stderr(), "{s}");
    }
}

/// Whether the profile step already read approved workspace files, so `Session::run` avoids a second git read for
/// `.zygo/filters.toml`.
#[derive(Clone)]
enum RepoDefState {
    Unread,
    CheckedNone,
    Applied,
    CheckedApproved(Definition),
}

/// What the session part of the launch reads; the proxy and the directory are cleaned up by the caller.
struct Session<'a> {
    opts: &'a LaunchOpts,
    out: &'a Out,
    cfg: Arc<Merged>,
    profile: Option<Profile>,
    /// The proxy connection for this session, when one is present.
    connection: Option<ProxyConnection>,
    session: String,
    program: PathBuf,
    agent_version: String,
    repo: Option<String>,
    work: Option<WorkItem>,
    search: Option<OsString>,
    grant: Option<SessionGrant>,
    transport: zygo_core::Transport,
    sd: SessionDir,
    /// Local mode: the handle that gives the session its plugin set (PH§6.8, PH§6.3 row "Proxy stage"). Serve mode has
    /// none: a user's own plugins add no stage to a shared server (PH§6.12).
    plugins: Option<PluginAttach>,
    top: Option<PathBuf>,
    def_top: Option<PathBuf>,
    def_cd: Option<PathBuf>,
    repo_def: RepoDefState,
    /// The arguments for restore, before checkout creation arguments are added.
    restore_args: Vec<String>,
}

impl Launcher {
    /// §8.2 in local or serve mode. `code` of the result is the process exit code (the agent's own code when it ran).
    pub fn run(adapter: &dyn AgentAdapter, opts: LaunchOpts) -> LaunchOutcome {
        let marks = Marks::default();
        let code = Self::launch(adapter, opts, &marks);
        LaunchOutcome { code, signal: marks.signal.get(), spawned: marks.spawned.get(), received: marks.received.get(), ran: marks.ran.get() }
    }

    /// The launch; returns the process exit code and records the rest of the outcome in `marks`.
    fn launch(adapter: &dyn AgentAdapter, mut opts: LaunchOpts, marks: &Marks) -> i32 {
        let on_session = opts.on_session.take();
        let orig_args = opts.args.clone();
        // The tokens of a member pre-assign that this launch added to `opts.args`; a `NotMember` callback removes them
        // (AU34; M3 diff review round 2, finding 3). A user's own session argument is never in this range.
        let mut preassigned: Option<std::ops::Range<usize>> = None;
        if let Some(s) = &opts.agent_session
            && !(matches!(s, AgentSession::Resume(_)) && zygo_workspace::selection::effective(adapter.agent(), &opts.args).0)
        {
            let extra = match s {
                AgentSession::Preassign(id) => adapter.preassign_args(id),
                AgentSession::Resume(id) => adapter.resume_args(id),
            };
            let added = insert_session_args(adapter.agent(), &mut opts.args, extra);
            if matches!(s, AgentSession::Preassign(_)) {
                preassigned = Some(added);
            }
        }
        let out = Out {
            #[cfg(feature = "test-hooks")]
            buf: opts.stderr.clone(),
        };
        // K§6.2.7: the release gate, before the config, the serve client, the proxy and the session folder (exit 2).
        let spec = adapter.agent().spec();
        #[cfg(feature = "test-hooks")]
        let spec = opts.gate_spec.as_ref().unwrap_or(spec);
        if let Err(line) = crate::gate::launch_gate(spec, &opts.env) {
            out.line(&line);
            return 2;
        }
        let search = opts.env.get("PATH").map(OsStr::to_os_string);
        let (top, common_dir) = launch_checkout(&opts);
        let cfg = match load_cfg(&opts, LoadContext { paths: opts.paths.clone(), repo: top.clone(), team: None }) {
            Ok(c) => c,
            Err(e) => {
                out.line(&format!("zygo: {e}"));
                return 11;
            }
        };
        if let Some(old) = opts.env.get(crate::restore::RESTORE_OF_ENV).and_then(|v| v.to_str()) {
            if let Some(record) = zygo_core::restore_record::RestoreStore::at(&opts.paths).get(old) {
                opts.transport_override = record.transport_override.or(opts.transport_override);
                opts.session_output_style = record.style_override.or(opts.session_output_style);
                opts.session_work_size = record.work_size_override.or(opts.session_work_size);
                for (role, effort) in record.role_effort_override {
                    opts.session_role_effort.insert(role, effort);
                }
            }
        }
        let agy = adapter.agent() == crate::client::agy::ID.parse().expect("valid agy client id");
        let resume_store = zygo_core::resume_transport::ResumeTransportStore::at(&opts.paths);
        let generation = match resume_store.reserve_generation() {
            Ok(generation) => generation,
            Err(e) => {
                out.line(&format!("zygo: cannot access saved transport overrides: {e}"));
                return 1;
            }
        };
        if !agy && opts.member.is_none() && opts.transport_override.is_none() {
            let (resuming, id) = native_resume(adapter.agent(), &orig_args, opts.agent_session.as_ref());
            if resuming {
                let store = native_store(adapter.agent(), &opts);
                let result = (|| -> std::io::Result<Option<zygo_core::Transport>> {
                    let client = adapter.agent().spec().id;
                    // A profile supplied by a server can select a different Claude account later.
                    let account_can_change = !opts.pool_member
                        && (requested_profile(agy, &cfg, opts.profile.as_deref()).is_some()
                            || opts.server.is_some()
                            || cfg.config.server.url.is_some());
                    if client == "claude-code"
                        && !opts.env.get("CLAUDE_CONFIG_DIR").is_some_and(|v| !v.is_empty())
                        && account_can_change
                        && resume_store.has_client_override(client, id.as_deref())?
                    {
                        return Err(std::io::Error::other(
                            "saved transport may belong to another account; use --config-dir and an explicit native session ID",
                        ));
                    }
                    let Some(store) = store.as_deref() else {
                        if resume_store.has_client_override(client, id.as_deref())? {
                            return Err(std::io::Error::other("native store is unknown; use --config-dir and an explicit native session ID"));
                        }
                        return Ok(None);
                    };
                    match id.as_deref() {
                        Some(id) => resume_store.get(&zygo_core::resume_transport::Key::new(client, store, id)?),
                        None if resume_store.has_overrides(client, store)? => {
                            Err(std::io::Error::other("saved transport requires an explicit native session ID"))
                        }
                        None => Ok(None),
                    }
                })();
                match result {
                    Ok(value) => opts.transport_override = value,
                    Err(e) => {
                        out.line(&format!("zygo: {e}"));
                        return 2;
                    }
                }
            }
        }
        if opts.member.is_none() && opts.session_output_style.is_none() {
            let (resuming, id) = native_resume(adapter.agent(), &orig_args, opts.agent_session.as_ref());
            if resuming {
                let result = (|| -> std::io::Result<Option<String>> {
                    let client = adapter.agent().spec().id;
                    let account_can_change = !opts.pool_member
                        && (requested_profile(agy, &cfg, opts.profile.as_deref()).is_some()
                            || opts.server.is_some()
                            || cfg.config.server.url.is_some());
                    if client == "claude-code"
                        && !opts.env.get("CLAUDE_CONFIG_DIR").is_some_and(|v| !v.is_empty())
                        && account_can_change
                        && resume_store.has_client_style_override(client, id.as_deref())?
                    {
                        return Err(std::io::Error::other(
                            "saved output style may belong to another account; use --config-dir and an explicit native session ID",
                        ));
                    }
                    let Some(store) = native_store(adapter.agent(), &opts) else {
                        if resume_store.has_client_style_override(client, id.as_deref())? {
                            return Err(std::io::Error::other("native store is unknown; use --config-dir and an explicit native session ID"));
                        }
                        return Ok(None);
                    };
                    match id.as_deref() {
                        Some(id) => resume_store.get_style(&zygo_core::resume_transport::Key::new(client, &store, id)?),
                        None if resume_store.has_style_overrides(client, &store)? => {
                            Err(std::io::Error::other("saved output style requires an explicit native session ID"))
                        }
                        None => Ok(None),
                    }
                })();
                match result {
                    Ok(value) => opts.session_output_style = value,
                    Err(e) => {
                        out.line(&format!("zygo: {e}"));
                        return 2;
                    }
                }
            }
        }
        if opts.member.is_none() && opts.session_work_size.is_none() {
            let (resuming, id) = native_resume(adapter.agent(), &orig_args, opts.agent_session.as_ref());
            if resuming {
                let result = (|| -> std::io::Result<Option<String>> {
                    let client = adapter.agent().spec().id;
                    let account_can_change = !opts.pool_member
                        && (requested_profile(agy, &cfg, opts.profile.as_deref()).is_some()
                            || opts.server.is_some()
                            || cfg.config.server.url.is_some());
                    if client == "claude-code"
                        && !opts.env.get("CLAUDE_CONFIG_DIR").is_some_and(|v| !v.is_empty())
                        && account_can_change
                        && resume_store.has_client_work_size_override(client, id.as_deref())?
                    {
                        return Err(std::io::Error::other(
                            "saved work size may belong to another account; use --config-dir and an explicit native session ID",
                        ));
                    }
                    let Some(store) = native_store(adapter.agent(), &opts) else {
                        if resume_store.has_client_work_size_override(client, id.as_deref())? {
                            return Err(std::io::Error::other("native store is unknown; use --config-dir and an explicit native session ID"));
                        }
                        return Ok(None);
                    };
                    match id.as_deref() {
                        Some(id) => resume_store.get_work_size(&zygo_core::resume_transport::Key::new(client, &store, id)?),
                        None if resume_store.has_work_size_overrides(client, &store)? => {
                            Err(std::io::Error::other("saved work size requires an explicit native session ID"))
                        }
                        None => Ok(None),
                    }
                })();
                match result {
                    Ok(value) => opts.session_work_size = value,
                    Err(e) => {
                        out.line(&format!("zygo: {e}"));
                        return 2;
                    }
                }
            }
        }
        if opts.member.is_none() && opts.session_role_effort.is_empty() {
            let (resuming, id) = native_resume(adapter.agent(), &orig_args, opts.agent_session.as_ref());
            if resuming {
                let result = (|| -> std::io::Result<BTreeMap<String, zygo_core::RoleEffort>> {
                    let client = adapter.agent().spec().id;
                    let account_can_change = !opts.pool_member
                        && (requested_profile(agy, &cfg, opts.profile.as_deref()).is_some()
                            || opts.server.is_some()
                            || cfg.config.server.url.is_some());
                    if client == "claude-code"
                        && !opts.env.get("CLAUDE_CONFIG_DIR").is_some_and(|v| !v.is_empty())
                        && account_can_change
                        && resume_store.has_client_role_effort_override(client, id.as_deref())?
                    {
                        return Err(std::io::Error::other(
                            "saved role effort may belong to another account; use --config-dir and an explicit native session ID",
                        ));
                    }
                    let Some(store) = native_store(adapter.agent(), &opts) else {
                        if resume_store.has_client_role_effort_override(client, id.as_deref())? {
                            return Err(std::io::Error::other("native store is unknown; use --config-dir and an explicit native session ID"));
                        }
                        return Ok(BTreeMap::new());
                    };
                    match id.as_deref() {
                        Some(id) => resume_store.get_role_effort(&zygo_core::resume_transport::Key::new(client, &store, id)?),
                        None if resume_store.has_role_effort_overrides(client, &store)? => {
                            Err(std::io::Error::other("saved role effort requires an explicit native session ID"))
                        }
                        None => Ok(BTreeMap::new()),
                    }
                })();
                match result {
                    Ok(value) => opts.session_role_effort = value,
                    Err(e) => {
                        out.line(&format!("zygo: {e}"));
                        return 2;
                    }
                }
            }
        }
        // Select from local layers before a server can supply its team configuration.
        let profile_name = requested_profile(agy, &cfg, opts.profile.as_deref());
        let (transport, warnings) = zygo_config::resolve_client_transport(
            &cfg,
            adapter.agent().spec(),
            if opts.pool_member { None } else { profile_name.as_deref() },
            opts.pane_transport,
            opts.transport,
            opts.transport_override,
        );
        for warning in warnings {
            out.line(&warning);
        }
        if agy && transport == zygo_core::Transport::Proxy {
            if profile_name.is_none() {
                out.line(crate::client::agy::PROXY_NEEDS_PROFILE);
                return 2;
            }
            if opts.server.is_some() || cfg.config.server.url.is_some() {
                out.line(crate::client::agy::SERVER_FLAG_REFUSED);
                return 2;
            }
            if crate::client::agy::has_server_arg(&opts.args) {
                out.line(crate::client::agy::AGY_SERVER_ARG_REFUSED);
                return 2;
            }
        }
        if agy {
            let target = crate::client::agy::resume_target(&orig_args, opts.agent_session.as_ref());
            let store = native_store(adapter.agent(), &opts);
            if let Err(msg) = crate::client::agy::check_resume(transport, target.as_ref(), store.as_deref(), &resume_store) {
                out.line(&msg);
                return 2;
            }
        }
        if transport == zygo_core::Transport::LocalOnly && opts.server.is_some() {
            out.line("zygo: --server conflicts with local-only transport");
            return 2;
        }
        // Serve mode (§7.1): `--server` over `[server] url`; C8 before the token.
        let client = if transport == zygo_core::Transport::LocalOnly || (opts.server.is_none() && cfg.config.server.url.is_none()) {
            None
        } else {
            let env = |n: &str| opts.env.get(n).map(OsStr::to_os_string);
            match serve_client::from_config_with(opts.server.as_deref(), &cfg.config, &default_store(&opts.paths), &env, serve_bounds(&opts)) {
                Ok(c) => c,
                Err(r) => {
                    out.line(&format!("zygo: {r}"));
                    return if matches!(r, Refused::Url) { 2 } else { 1 };
                }
            }
        };
        // The team layer (§6.1 layer 2); the config is loaded again with it.
        let (cfg, team) = match &client {
            None => (cfg, None),
            Some(c) => {
                let t = match c.team_table() {
                    Ok(t) => t,
                    Err(ClientError::Unreachable(d)) => {
                        out.line(&unreachable_line(&d));
                        return 12;
                    }
                    Err(e) => {
                        out.line(&format!("zygo: team config refused: {}", zygo_plugins::check::esc(&e.to_string())));
                        return 1;
                    }
                };
                match load_cfg(&opts, LoadContext { paths: opts.paths.clone(), repo: top.clone(), team: Some(t.clone()) }) {
                    Ok(m) => (m, Some(t)),
                    Err(e) => {
                        out.line(&format!("zygo: {}", zygo_plugins::check::esc(&e.to_string())));
                        return 11;
                    }
                }
            }
        };
        for w in &cfg.warnings {
            out.line(&format!("zygo: {w}"));
        }
        if let Ok(s) = Store::open(&opts.paths.usage_db) {
            let _ = s.prune(cfg.config.usage.retain_days);
        }

        let Ok(program) = which::which_in(adapter.program(), search.as_ref(), &opts.cwd) else {
            out.line(adapter.install_hint());
            return 13;
        };
        let probe_env = adapter.env_rows(&opts.env, &cfg, &[], transport).0;
        let agent_version = agent_version(&program, &probe_env, &opts.cwd);
        // A version below the client's `refuse_below`, or at or past its first unsupported version, stops the launch
        // before any session file is written; an unknown version or one below the minimum starts as before.
        if let Some(line) = version_refusal(adapter.agent().spec(), &agent_version) {
            out.line(&line);
            return 1;
        }

        let repo = repository_id(&opts.cwd);
        let (work, notes) = resolve_noted(&opts.cwd, &cfg.config.work);
        for l in stderr_lines(work.as_ref(), &notes) {
            out.line(&l);
        }

        let mut cfg = cfg;
        let mut profile = None;
        let known = known_plugins(&selection(&cfg, None), &zygo_plugins::store::state(&opts.paths.plugin_store));
        let name = requested_profile(agy, &cfg, opts.profile.as_deref());
        // R§7.4 "The repository of a member launch" (FX-39 R1): the checkout of every definition step. A member reads at
        // its workspace's main worktree; a launch that is not a member at its current folder.
        let (def_top, def_cd) = match &opts.definition_root {
            Some(r) if *r == opts.cwd => (top.clone(), common_dir.clone()),
            Some(r) => checkout(r, Instant::now() + BOUND).map_or((None, None), |c| (Some(c.top), Some(c.common_dir))),
            None => (top.clone(), common_dir.clone()),
        };
        // R§7.4 approval bullet, R§11 (FX-31 review F1, FX-39): a withdrawn approval of the pin stops every pinned member
        // launch, whatever its profile and a pool member too, before the pool member's drop and the profile step. It
        // reads the approvals file only (no workspace file), under the workspace id that git gives at the main worktree,
        // so the pane folder does not change the check. No main worktree, or no checkout there (no work tree, a failed
        // call, a call past its bound): the check cannot be made, and the launch stops.
        if let Some(pin) = &opts.definition {
            // The profile name is in the line only for a launch that makes the pinned read; else "this member".
            let reads = name.as_deref().filter(|n| !opts.pool_member && valid_name(n) && !cfg.config.profile.contains_key(*n));
            let line = |which: &str| pin_line(reads.map(zygo_core::esc).as_deref(), pin, which);
            let (Some(_), Some(def_top), Some(cd)) = (&opts.definition_root, def_top.as_deref(), def_cd.as_deref()) else {
                out.line(&line(NO_CHECKOUT));
                return 1;
            };
            if !is_workspace_approved_in(&opts.paths.approvals_file, &workspace_id(cd), &pin.digest) {
                out.line(&line(NO_LONGER));
                return 1;
            }
            // R§7.4 "The pane folder" (FX-39 R2): a pane folder that resolves into a git dir stops the launch.
            if let Some(p) = in_git_dir(&opts.cwd, def_top, cd) {
                out.line(&format!(
                    "zygo: the folder of this member is inside a git dir ({}); the agent was not started",
                    zygo_core::esc(&p.to_string_lossy())
                ));
                return 1;
            }
        }
        // R§9.5, A§5.8 (A-D29): a pool member gets no profile from any source, and no read; a requested name is
        // reported. Each of its roles whose model has a `claude` route is pinned to `claude` for this launch.
        let name = match name {
            Some(n) if opts.pool_member => {
                out.line(&format!("zygo: profile {} does not apply to a pool member", zygo_core::esc(&n)));
                None
            }
            n => n,
        };
        if opts.pool_member {
            for (role, pin) in zygo_workspace::up::pool_pins(&cfg.config) {
                if let Some(r) = cfg.config.role.get_mut(&role) {
                    r.model = pin;
                }
            }
        }
        // R§7.4 bullet 2: the pin of a default-branch read goes to the caller only when its profile is applied.
        let mut read_pin = None;
        let mut repo_def = RepoDefState::Unread;
        let agy_proxy = agy && transport == zygo_core::Transport::Proxy;
        if let Some(n) = name {
            if !cfg.config.profile.contains_key(&n) {
                // A name that no profile can have reads nothing.
                let read = if !valid_name(&n) {
                    if agy_proxy {
                        out.line(&format!("zygo: profile {}: invalid profile name; agy was not started", zygo_core::esc(&n)));
                        return 2;
                    }
                    Err(format!("zygo: profile {} not found; launching without it", zygo_core::esc(&n)))
                } else if let Some(pin) = &opts.definition {
                    let (pinned, state) = pinned_profile(&opts, &cfg, &n, pin, def_top.as_deref(), def_cd.as_deref());
                    repo_def = state;
                    match pinned {
                        Pinned::Apply(m) => Ok(m),
                        Pinned::NotFound(line) => Err(line),
                        // R§7.4: before the proxy, the session and the callback, so the record does not change (AU92).
                        Pinned::Stop(line) => {
                            out.line(&line);
                            return 1;
                        }
                    }
                } else {
                    let (res, state) = repository_profile(&opts, &cfg, &n, def_top.as_deref(), def_cd.as_deref());
                    repo_def = state;
                    res.map(|(m, pin)| {
                        read_pin = Some(pin);
                        m
                    })
                };
                match read {
                    Ok(m) => cfg = m,
                    Err(line) => {
                        if agy_proxy {
                            out.line(&agy_profile_error_line(&n, &line));
                            return 2;
                        }
                        out.line(&line);
                    }
                }
            }
            if let Some(p) = select(&cfg, Some(&n)) {
                let c = &cfg.config;
                if let Some(dialect) = adapter.agent().spec().dialect {
                    match validate(&p, &c.role, &c.main_role, &c.catalog.view(), dialect, &known) {
                        Err(v) => {
                            if agy_proxy {
                                out.line(&format!(
                                    "zygo: profile {}: {}; agy was not started",
                                    zygo_core::esc(&p.name),
                                    zygo_core::esc(&profile_violation_reason(&p.name, &v))
                                ));
                                return 2;
                            }
                            out.line(&format!("zygo: {v}; launching without the profile"));
                        }
                        Ok(()) => match cfg.apply_profile(&p.name) {
                            Ok(m) => {
                                cfg = m;
                                profile = Some(p);
                                if let (Some(o), Some(pin)) = (&opts.definition_out, read_pin.take()) {
                                    *o.lock().unwrap_or_else(|e| e.into_inner()) = Some(pin);
                                }
                            }
                            Err(e) => {
                                if agy_proxy {
                                    out.line(&format!(
                                        "zygo: profile {}: {}; agy was not started",
                                        zygo_core::esc(&p.name),
                                        zygo_core::esc(&e.to_string())
                                    ));
                                    return 2;
                                }
                                out.line(&format!("zygo: {e}; launching without the profile"));
                            }
                        },
                    }
                } else {
                    out.line(&format!(
                        "zygo: profile {}: client cannot validate profiles; {} was not started",
                        zygo_core::esc(&p.name),
                        adapter.agent().as_str()
                    ));
                    return 2;
                }
            } else if agy_proxy {
                out.line(&format!("zygo: profile {}: not found; agy was not started", zygo_core::esc(&n)));
                return 2;
            }
        }
        // A§5.4 (A-D23, A-D24): the launch mode from the config with the profile applied (or a pool member's pins) and
        // the model flag. A role pinned to `claude` for a client that sends no Claude login stops the launch before the
        // proxy and the session.
        let initial_config_dir = crate::exit_summary::effective_config_dir(adapter.agent(), &opts.env, &opts.cwd);
        let mode = if transport == zygo_core::Transport::Proxy {
            let local = LaunchKeys { env: opts.env.clone(), paths: opts.paths.clone() };
            let keys = if client.is_some() { KeySource::Server } else { KeySource::Local(&local) };
            let mode = match decide(&cfg, profile.as_ref(), adapter.agent(), keys, adapter.picked_pin(&opts.args).as_deref()) {
                Ok(m) => m,
                Err(e) => {
                    out.line(&format!("zygo: {e}"));
                    return 2;
                }
            };
            if agy_proxy
                && let Some(p) = profile.as_ref()
                && !crate::client::agy::role_has_usable_provider(&cfg, Some(p), &cfg.config.main_role, adapter.agent(), &local)
            {
                out.line(&format!(
                    "zygo: profile {} gives agy no usable provider for {}; agy was not started",
                    zygo_core::esc(&p.name),
                    zygo_core::esc(&cfg.config.main_role)
                ));
                return 2;
            }
            if agy_proxy && crate::client::agy::shared_server_running(&program, &probe_env, &opts.cwd, Duration::from_secs(5)) {
                out.line(crate::client::agy::SHARED_SERVER_RUNNING);
                return 2;
            }
            if let Err(line) = claude_account(adapter.agent(), profile.as_ref(), &mut opts) {
                out.line(&line);
                return 2;
            }
            Some(mode)
        } else {
            None
        };
        let cfg = Arc::new(cfg);

        let req = |stored_values| SessionRequest {
            agent: adapter.agent(),
            agent_version: agent_version.clone(),
            profile: profile.clone(),
            mode: mode.expect("proxy request needs a mode"),
            repo: repo.clone(),
            work: work.as_ref().map(|w| format!("{}:{}", w.source, w.id)),
            pane_learn_capture: opts.pane_learn_capture,
            learn_capture: opts.learn_capture,
            stored_values,
            known_plugins: known,
            plugin_set: None,
        };
        // §8.2 step 2 note 2026-11-19: held until `finish` has run (declared before the `Finish` guard).
        let _signals = Handling { marks, _installed: signals::install() };
        let (grant, mut end, url, store_err) = match (transport, client) {
            (zygo_core::Transport::LocalOnly, _) => (None, End::Native, None, None),
            (_, None) => {
                let store_env = opts.env.clone();
                let lookup = Lookup { env: Box::new(move |k| store_env.get(k).map(OsStr::to_os_string)), ..Lookup::system() };
                let (stored_values, store_err) = match read_with(top.as_deref().unwrap_or(&opts.cwd), &lookup) {
                    Ok(v) => (v, None),
                    Err(e) => (Vec::new(), Some(e.to_string())),
                };
                let start = StartOpts { usage_db: Some(opts.paths.usage_db.clone()), learn_dir: Some(opts.paths.learn_dir()), ..Default::default() };
                let proxy = match Proxy::start_local_with(cfg.clone(), start) {
                    Ok(p) => p,
                    Err(e) => {
                        out.line(&format!("zygo: cannot start the proxy: {e}"));
                        return signals::or_stopped(1);
                    }
                };
                let grant = match proxy.create_session(req(stored_values)) {
                    Ok(g) => g,
                    Err(z) => {
                        out.line(&format!("zygo: session refused: {}", z.message));
                        proxy.shutdown();
                        return signals::or_stopped(1);
                    }
                };
                if agy_proxy && let Some(history_store) = native_store(adapter.agent(), &opts) {
                    proxy.set_genai_admission(&grant.session, opts.paths.state_dir().join("resume-transport"), history_store);
                }
                let url = proxy.url();
                let session = grant.session.clone();
                (Some(grant), End::Local { proxy, session }, Some(url), store_err)
            }
            // §16.1 A1: no act-lite stored value leaves the machine (§20 #29d).
            (_, Some(c)) => {
                let grant = match c.create_session(&req(Vec::new())) {
                    Ok(g) => g,
                    Err(ClientError::Unreachable(d)) => {
                        out.line(&unreachable_line(&d));
                        return signals::or_stopped(12);
                    }
                    Err(ClientError::Reply { status, message, .. }) => {
                        let why = if message.is_empty() { format!("HTTP {status}") } else { message };
                        out.line(&format!("zygo: session refused: {}", zygo_plugins::check::esc(&why)));
                        return signals::or_stopped(1);
                    }
                    Err(e) => {
                        out.line(&format!("zygo: {e}"));
                        return signals::or_stopped(1);
                    }
                };
                let url = c.url();
                let end = End::Serve { client: c, session: grant.session.clone(), heartbeat: None, out: out.clone() };
                (Some(grant), end, Some(url), None)
            }
        };
        let plugins = match &end {
            End::Local { proxy, .. } => Some(proxy.plugin_attach()),
            End::Serve { .. } | End::Native => None,
        };
        if let Some(w) = grant.as_ref().and_then(|g| g.profile_warning.as_ref()) {
            if agy_proxy {
                out.line(&format!("zygo: {}; agy was not started", zygo_plugins::check::esc(w)));
                if let End::Local { proxy, .. } = end {
                    proxy.shutdown();
                }
                return signals::or_stopped(2);
            }
            out.line(&format!("zygo: {}; launching without the profile", zygo_plugins::check::esc(w)));
            // R§7.4 bullet 2, R§12: the session refused the profile, so this start did not apply it; no pin goes to
            // the callback.
            if let Some(o) = &opts.definition_out {
                *o.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
        if let Some(n) = grant.as_ref().and_then(|g| g.usage_note.as_ref()) {
            out.line(&format!("zygo: {}", zygo_plugins::check::esc(n)));
        }
        let session = grant.as_ref().map(|g| g.session.clone()).unwrap_or_else(zygo_core::ids::ulid);
        let connection = grant.as_ref().map(|g| ProxyConnection {
            url: url.expect("proxy grant needs a URL"),
            token: g.token.clone(),
            mode: mode.expect("proxy grant needs a mode"),
        });
        let (sd, pid) = match session_dir::open(&opts.paths, &session, connection.as_ref()) {
            Ok(o) => o,
            Err(e) if e.is::<session_dir::Taken>() => {
                out.line(&format!("zygo: session refused: {e}"));
                if let End::Local { proxy, .. } = end {
                    proxy.shutdown();
                }
                return signals::or_stopped(1);
            }
            Err(e) => {
                out.line(&format!("zygo: cannot create the session directory: {e}"));
                let _ = finish(&SessionDir::new(opts.paths.sessions_dir.join(&session)), end, &opts.paths);
                return signals::or_stopped(1);
            }
        };
        if let End::Serve { client, session, heartbeat, .. } = &mut end {
            // S5: pending until its rows are local; the usage store fails open. Only for a directory this launch made
            // (B-1).
            if let Ok(s) = Store::open(&opts.paths.usage_db) {
                let _ = s.mark_sync_pending(session);
            }
            let beat_out = out.clone();
            *heartbeat =
                client.try_clone().ok().map(|hc| Heartbeat::start(hc, session.clone(), heartbeat_every(&opts), Box::new(move |m| beat_out.line(m))));
        }
        let finish_paths = opts.paths.clone();
        let guard = Finish { sd: sd.clone(), end: Some(end), paths: &finish_paths, _pid: pid };
        if transport == zygo_core::Transport::LocalOnly
            && let Err(e) = (SessionView { session: session.clone(), transport, ..Default::default() }).save(&sd)
        {
            out.line(&format!("zygo: cannot write the session view: {e}"));
            return signals::or_stopped(1);
        }
        if adapter.agent().spec().id == crate::client::claude_code::ID {
            let mut values = Vec::new();
            if let Some(value) = cfg.config.user.handoff.as_deref() {
                values.push(("user", value));
            }
            if let Some(value) =
                profile.as_ref().filter(|_| grant.as_ref().is_none_or(|g| g.profile_warning.is_none())).and_then(|p| p.handoff.as_deref())
            {
                values.push(("profile", value));
            }
            if let Some(value) = opts.pane_handoff.as_deref() {
                values.push(("pane", value));
            }
            if let Some(value) = opts.handoff.as_deref() {
                values.push(("launch", value));
            }
            if let Some(value) = opts.session_handoff.as_deref() {
                values.push(("session", value));
            }
            let (count, source, warnings) = zygo_config::handoff::resolve_handoff_with_source(&values);
            for warning in warnings {
                out.line(&format!("zygo: {warning}"));
            }
            let explicit = matches!(source, Some("pane" | "launch" | "session"));
            let consent = opts.member.as_ref().is_some_and(|member| !member.direct) && explicit && count.is_some();
            if let Err(e) = zygo_core::handoff::publish(&sd, count, consent) {
                out.line(&format!("zygo: cannot write handoff state: {e}"));
                return signals::or_stopped(1);
            }
        }
        // AU34: the session directory exists and the agent is not started; an error does not stop the launch (C6),
        // except `StopLaunch` (W-C9, FIX-32 B3).
        if let Some(call) = on_session
            && let Err(e) = call(&sd, &session, &program, opts.member.as_ref(), &probe_env)
        {
            sd.append_log(&format!("session callback: {}", zygo_plugins::check::esc(&format!("{e:#}"))));
            if adapter.agent().spec().id == crate::client::claude_code::ID {
                let revoked = zygo_core::handoff::threshold(&sd).and_then(|count| zygo_core::handoff::set_threshold(&sd, count));
                if let Err(e) = revoked {
                    out.line(&format!("zygo: cannot revoke handoff consent: {e}"));
                    return signals::or_stopped(1);
                }
            }
            if e.downcast_ref::<StopLaunch>().is_some() {
                return signals::or_stopped(1);
            }
            // AU34: a `NotMember` callback makes this launch a v1 launch.
            if e.downcast_ref::<NotMember>().is_some() {
                opts.member = None;
                opts.resume_note = None;
                if let Some(r) = preassigned.take() {
                    opts.args.drain(r);
                }
                opts.agent_session = None;
            }
        }
        if agy {
            let mut args = opts.args.iter();
            while let Some(arg) = args.next() {
                let id = if arg == "--conversation" { args.next().map(String::as_str) } else { arg.strip_prefix("--conversation=") };
                if let Some(id) = id {
                    if !sd.bind_agy_identity(id, id).unwrap_or(false) {
                        out.line("zygo: invalid agy conversation identity");
                        return signals::or_stopped(1);
                    }
                } else if arg == "--conversation" {
                    out.line("zygo: agy conversation identity is missing");
                    return signals::or_stopped(1);
                }
            }
        }
        if let Some(transport) = opts.transport_override {
            let mut overrides = zygo_core::overrides::Overrides::load(&sd);
            overrides.transport = Some(transport);
            if let Err(e) = overrides.save(&sd) {
                out.line(&format!("zygo: cannot save the transport override: {e}"));
            }
        }
        if let Some(style) = &opts.session_output_style {
            let mut overrides = zygo_core::overrides::Overrides::load(&sd);
            overrides.output_style = Some(style.clone());
            if let Err(e) = overrides.save(&sd) {
                out.line(&format!("zygo: cannot save the output style override: {e}"));
            }
        }
        if let Some(work_size) = &opts.session_work_size {
            let mut overrides = zygo_core::overrides::Overrides::load(&sd);
            overrides.work_size = Some(work_size.clone());
            if let Err(e) = overrides.save(&sd) {
                out.line(&format!("zygo: cannot save the work size override: {e}"));
            }
        }
        if !opts.session_role_effort.is_empty() {
            let mut overrides = zygo_core::overrides::Overrides::load(&sd);
            for (role, effort) in &opts.session_role_effort {
                overrides.role_effort.insert(role.clone(), effort.as_str().to_string());
            }
            if let Err(e) = overrides.save(&sd) {
                out.line(&format!("zygo: cannot save the role effort override: {e}"));
            }
        }
        // D-h: before the enlistment, so each return after the member write passes its end write.
        if let Some(t) = &team
            && let Err(e) = write_team(&sd.root, t)
        {
            out.line(&format!("zygo: cannot write the team config: {e}"));
            return signals::or_stopped(1);
        }
        // Automatic enlistment (E AU1, E§5.4): a launch that is not the member of a pane joins the workspace of the
        // checkout that its direct start found (`enlist_at`, E§5.1 step 3) as a direct member (`zygo_workspace::enlist`),
        // so it has the marker, a name and a mailbox. A launch never fails because of it (E AU11): a failure prints the
        // line of E§8 and the launch goes on with no membership. Only a `--name` asks for a named member or nothing (M§6).
        let mut enlisted = None;
        if cfg!(unix) && opts.enlist && opts.member.is_none() {
            let named = opts.enlist_name.is_some();
            // `[mail] keep`; a value that does not parse gives the built-in default.
            let mail_keep = zygo_config::parse_duration(&cfg.config.mail.keep)
                .or_else(|| zygo_config::parse_duration(&zygo_config::MailConfig::default().keep))
                .unwrap_or(Duration::from_secs(30 * 86_400));
            let joined = match &opts.enlist_at {
                Some(found) => {
                    let start = enlist_start(adapter.agent(), &opts, &probe_env, &program);
                    Some(zygo_workspace::enlist::join_at_deferred(
                        &opts.paths,
                        found,
                        &session,
                        &start,
                        opts.enlist_name.as_deref(),
                        mail_keep,
                        zygo_workspace::enlist::WAIT,
                    ))
                }
                None if named => {
                    out.line(zygo_workspace::enlist::NAME_NEEDS_REPO);
                    return signals::or_stopped(1);
                }
                // E AU15: no git repository, no workspace.
                None => None,
            };
            match joined {
                None => {}
                Some(Ok(e)) => {
                    if let Some(note) = &e.note {
                        out.line(note);
                    }
                    // E§7.2: a state that this launch made, whose name has a `sync` key in user config.
                    if e.created && cfg.config.mail.workspace.get(&e.ws_name).is_some_and(|w| w.sync.is_some()) {
                        out.line(&format!("zygo: mail sync of {} starts after you run zygo mail sync here one time", zygo_core::esc(&e.ws_name)));
                    }
                    opts.member =
                        Some(Member { ws_id: e.ws_id.clone(), pane: e.key.clone(), name: e.name.clone(), direct: true, ..Default::default() });
                    enlisted = Some(e);
                }
                Some(Err(zygo_workspace::enlist::JoinError::NameHeld(line))) => {
                    out.line(&line);
                    return signals::or_stopped(1);
                }
                Some(Err(zygo_workspace::enlist::JoinError::Failed(why))) => {
                    let line = format!("zygo: this session is not in the workspace: {}", zygo_plugins::check::esc(&why));
                    if named {
                        out.line(&format!("{line}; nothing started"));
                        return signals::or_stopped(1);
                    }
                    out.line(&line);
                }
            }
        }
        let restore_args = args_without(&opts.args, preassigned.as_ref());
        let made = match select_checkout(adapter.agent(), &mut opts, &out) {
            Ok(made) => made,
            Err(e) => {
                out.line(&format!("zygo: {e}"));
                if let Some(e) = &enlisted {
                    let _ = zygo_workspace::enlist::undo(&opts.paths, e);
                }
                return signals::or_stopped(1);
            }
        };
        let (resuming, selected, fork) = zygo_workspace::selection::effective(adapter.agent(), &opts.args);
        let events_off = enlist_start(adapter.agent(), &opts, &probe_env, &program).events_off;
        if opts.member.is_some() && resuming && !events_off && (selected.is_none() || enlisted.is_some()) {
            let expected = if fork { None } else { selected.as_deref() };
            let data = serde_json::json!({ "pending": true, "explicit": opts.enlist_name, "fork": fork, "expected": expected });
            if let Err(e) = zygo_core::session_dir::write_atomic(&sd.identity_selection_json(), data.to_string().as_bytes()) {
                out.line(&format!("zygo: cannot save pending identity selection: {e}"));
                if let Some(enlisted) = &enlisted {
                    let _ = zygo_workspace::enlist::undo(&opts.paths, enlisted);
                }
                return signals::or_stopped(1);
            }
            if selected.is_none()
                && let Some(member) = &mut opts.member
            {
                member.name = None;
            }
        }
        if let Some(e) = store_err {
            sd.append_log(&format!("act-lite store: {e}"));
        }
        if let Some(n) = grant.as_ref().and_then(|g| g.redaction_note.as_ref()) {
            sd.append_log(&zygo_plugins::check::esc(n));
        }
        let applied_profile = profile.as_ref().filter(|_| grant.as_ref().is_none_or(|g| g.profile_warning.is_none())).map(|p| p.name.clone());
        let summary_cfg = cfg.clone();
        // D91 (f): what the client exit line needs, taken before `cfg` and `agent_version` move into the session.
        let client = ClientExit {
            spec: adapter.agent().spec(),
            announce: zygo_config::announce_client_updates(&cfg.config, adapter.agent().spec()),
            running: known_version(&agent_version),
        };
        let override_sd = sd.clone();
        let s = Session {
            opts: &opts,
            out: &out,
            cfg,
            profile,
            connection,
            session: session.clone(),
            program,
            agent_version,
            repo,
            work,
            search,
            plugins,
            grant,
            transport,
            sd,
            top,
            def_top,
            def_cd,
            repo_def,
            restore_args,
        };
        let code = s.run(adapter, marks);
        let open = marks.restore.take();
        let restored_agent_session = open.as_ref().and_then(|open| open.agent_session());
        let agent_session = if agy {
            override_sd.agy_identity()
        } else {
            crate::exit_summary::resolve_agent_session(
                adapter.agent(),
                &session,
                restored_agent_session,
                opts.member.as_ref(),
                &opts.paths,
                opts.agent_session.as_ref(),
                &orig_args,
            )
        };
        let saved = zygo_core::overrides::Overrides::load(&override_sd);
        let saved_role_effort = saved.parsed_role_effort();
        let saved_override = saved.transport;
        let saved_style = saved.output_style;
        let saved_work_size = saved.work_size;
        let has_saved_overrides = saved_override.is_some() || saved_style.is_some() || saved_work_size.is_some() || !saved_role_effort.is_empty();
        let mut retain_restore = false;
        if marks.spawned.get() {
            if agy {
                if has_saved_overrides {
                    if let (Some(id), Some(store)) = (agent_session.as_deref(), native_store(adapter.agent(), &opts)) {
                        let result = zygo_core::resume_transport::Key::new(adapter.agent().spec().id, &store, id).and_then(|key| {
                            resume_store.save_choices_preserving_transport(
                                &key,
                                saved_style.clone(),
                                saved_role_effort.clone(),
                                saved_work_size.clone(),
                                generation,
                            )
                        });
                        if let Err(e) = result {
                            out.line(&format!("zygo: cannot save session overrides: {e}"));
                            retain_restore = true;
                        }
                    } else {
                        out.line("zygo: cannot save session overrides: missing agent session or native store");
                        retain_restore = true;
                    }
                }
            } else if let (Some(id), Some(store)) = (agent_session.as_deref(), native_store(adapter.agent(), &opts)) {
                let result = zygo_core::resume_transport::Key::new(adapter.agent().spec().id, &store, id).and_then(|key| {
                    resume_store.save_session_overrides(
                        &key,
                        saved_override,
                        saved_style.clone(),
                        saved_role_effort.clone(),
                        saved_work_size.clone(),
                        generation,
                    )
                });
                if let Err(e) = result {
                    out.line(&format!("zygo: cannot save session overrides: {e}"));
                    retain_restore = has_saved_overrides;
                }
            } else if has_saved_overrides {
                out.line("zygo: cannot save session overrides: missing agent session or native store");
                retain_restore = true;
            }
        }
        // Save the override before a clean ending deletes its crash restore record.
        if !retain_restore && let Some(open) = open {
            if let Err(why) = open.end(code, marks.signal.get(), signals::received_signal()) {
                out.line(&format!("zygo: could not save the restore record: {}", zygo_plugins::check::esc(&why.to_string())));
            }
        }
        // The end of a direct member (E§5.5): after a spawn, its record and its maildir go when it has no unread mail,
        // else the record stays `ended`; with no spawn, the record that the start took over comes back. A launcher that
        // is killed leaves the record; the next enlistment sweeps it (E§5.6).
        if let Some(e) = &enlisted {
            let end = if marks.spawned.get() {
                zygo_workspace::enlist::leave(&opts.paths, e, &session)
            } else {
                zygo_workspace::enlist::undo(&opts.paths, e)
            };
            if let Err(why) = end {
                out.line(&format!("zygo: could not save the exit record of session {}: {}", e.key, zygo_plugins::check::esc(&format!("{why:#}"))));
            }
        }
        let resume_config_dir = if (saved_override.is_some() || !saved_role_effort.is_empty()) && adapter.agent().spec().id == "claude-code" {
            native_store(adapter.agent(), &opts).map(PathBuf::from).or(initial_config_dir)
        } else {
            initial_config_dir
        };
        let live_status = guard.shutdown();
        // K§6.5.5, D52 (d): the exit line comes after `finish` (the caller can print its own lines after it); the state
        // is read at exit, and only when the gate is open. The signal handling is still installed here (`_signals`
        // drops at the end), so `received` is read from it directly.
        let (spawned, received) = (marks.spawned.get(), signals::received());
        let tty = stderr_is_tty(&opts);
        if crate::exit_summary::should_print(tty, spawned, received, adapter.agent().spec().is_print(&orig_args)) {
            let summary_input = crate::exit_summary::SummaryInput {
                session: &session,
                agent: adapter.agent(),
                profile: applied_profile.as_deref(),
                duration: marks.ran.get(),
            };
            let resume_input = crate::exit_summary::ResumeInput {
                profile: applied_profile.as_deref(),
                server: opts.server.as_deref(),
                transport: opts.transport,
                output_style: opts.output_style.as_deref(),
                work_size: opts.work_size.as_deref(),
                role_effort: &opts.role_effort,
                compact: opts.compact,
                handoff: opts.handoff.as_deref(),
                statusline_program: opts.statusline_program.as_deref(),
                learn_capture: opts.learn_capture,
                yolo: opts.yolo,
                config_dir: resume_config_dir.as_deref(),
                name: opts.enlist_name.as_deref(),
                worktree: opts.worktree.as_deref(),
                tmux: opts.tmux,
                orig_args: &orig_args,
                cwd: &opts.cwd,
            };
            let style = crate::exit_summary::SummaryStyle::from_env(&opts.env, summary_cfg.config.statusline.settings().0.icons);
            let lines = if transport == zygo_core::Transport::LocalOnly {
                crate::exit_summary::format_local_summary(&summary_input, &resume_input, agent_session.as_deref(), style)
            } else {
                crate::exit_summary::collect_and_format(
                    &opts.paths,
                    &summary_cfg.config.catalog,
                    &summary_input,
                    &resume_input,
                    agent_session.as_deref(),
                    live_status.as_ref(),
                    style,
                )
            };
            for l in lines {
                if !capture_exit_line(&l) {
                    out.line(&l);
                }
            }
        }
        let state = || read_zygo(&opts.paths.cache_dir);
        if let Some(l) = exit_notice(tty, spawned, received, state, env!("CARGO_PKG_VERSION"), opts.newer) {
            out.line(&l);
        }
        // D91 (f): the client exit line after the zygo line, with the same gate, the flag on and a client version.
        let client_state = || read_client(&opts.paths.cache_dir, client.spec.id);
        if let Some(l) = exit_client_notice(tty, spawned, received, client_state, &client, opts.newer) {
            out.line(&l);
        }
        if let Some(made) = made {
            discard_checkout(&made, &opts, &out);
        }
        code
    }
}

/// A checkout that this launch created.
struct Made {
    main: PathBuf,
    path: PathBuf,
    name: String,
    base: String,
}

/// Removes an unused checkout of this launch and its saved records; a failure never changes the exit code.
fn discard_checkout(made: &Made, opts: &LaunchOpts, out: &Out) {
    let shown = zygo_core::esc(&made.path.display().to_string());
    let result = zygo_workspace::checkout::discard_unused(&made.main, &made.path, &made.name, &made.base);
    match &result {
        Ok(true) => out.line(&format!("zygo: removed unused worktree {}", made.name)),
        Ok(false) => out.line(&format!("zygo: kept worktree {shown}")),
        Err(e) => out.line(&format!("zygo: cannot clean up worktree {shown}: {}", zygo_plugins::check::esc(&format!("{e:#}")))),
    }
    // A record of a removed checkout stops a later resume. The branch delete can fail after the removal.
    if !made.path.exists()
        && let Some(member) = &opts.member
    {
        let store = zygo_workspace::state::Store::open(&opts.paths, &member.ws_id);
        let forgot = store.update_existing(zygo_workspace::enlist::WAIT, &mut |ws| {
            ws.checkouts.retain(|r| r.path != made.path);
            Ok(())
        });
        if let Err(e) = forgot {
            out.line(&format!("zygo: cannot remove the saved checkout record: {}", zygo_plugins::check::esc(&e.to_string())));
        }
    }
}

/// Resolve a saved checkout or prepare a new one after the member name is known. Returns a checkout that it created.
fn select_checkout(agent: Agent, opts: &mut LaunchOpts, out: &Out) -> anyhow::Result<Option<Made>> {
    opts.env.0.retain(|(key, _)| key != "ZYGO_CHECKOUT_REQUESTED");
    let workspace = opts.member.as_ref().and_then(|member| zygo_workspace::state::Store::open(&opts.paths, &member.ws_id).read().ok().flatten());
    let main = workspace.as_ref().map(|ws| ws.main_root.clone()).or_else(|| opts.enlist_at.as_ref().map(|found| found.main_root.clone()));
    let (resuming, selected, fork) = zygo_workspace::selection::effective(agent, &opts.args);
    let selected = selected.or_else(|| match &opts.agent_session {
        Some(AgentSession::Resume(id)) => Some(id.clone()),
        _ => None,
    });
    if !fork && (resuming || selected.is_some()) {
        if let (Some(ws), Some(id), Some(main)) = (workspace.as_ref(), selected.as_deref(), main.as_ref())
            && let Some(path) = zygo_workspace::checkout::saved(ws, agent, id)
        {
            opts.cwd = zygo_workspace::checkout::verify(main, &path)
                .map_err(|e| anyhow::anyhow!("saved checkout {} is unavailable: {e}", path.display()))?;
            // A resume takes the saved checkout, not the `--worktree` name: the resume command names the one in use.
            if opts.worktree.is_some() {
                opts.worktree = opts.cwd.file_name().and_then(|n| n.to_str()).map(str::to_owned);
            }
        }
        return Ok(None);
    }
    let Some(request) = opts.worktree.clone() else { return Ok(None) };
    let main = main.ok_or_else(|| anyhow::anyhow!("--worktree requires a Git workspace"))?;
    let name = if request.is_empty() {
        let agent_name = opts
            .member
            .as_ref()
            .and_then(|member| member.name.as_deref())
            .or(opts.enlist_name.as_deref())
            .ok_or_else(|| anyhow::anyhow!("cannot generate a checkout name without an agent name"))?;
        zygo_workspace::checkout::generated(workspace.as_ref().map_or("", |ws| ws.name.as_str()), agent_name)
    } else {
        request
    };
    opts.worktree = Some(name.clone());
    let native = (agent == Agent::DEFAULT && !agent.spec().is_print(&opts.args))
        || (agent.spec().session_id_flags == ["--session"] && opts.args.first().is_some_and(|arg| arg == "run"));
    out.line(&format!("zygo: preparing worktree {name}"));
    let mut made = None;
    match zygo_workspace::checkout::prepare(&main, &name, native)? {
        Some(checkout) => {
            made = checkout.base.map(|base| Made { main, path: checkout.path.clone(), name, base });
            opts.cwd = checkout.path;
        }
        None if agent == Agent::DEFAULT => {
            let at = opts.args.iter().position(|arg| arg == "--").unwrap_or(opts.args.len());
            opts.args.splice(at..at, ["--worktree".to_string(), name]);
            opts.cwd = main;
        }
        None => {
            opts.args.insert(1, format!("--worktree={name}"));
            opts.cwd = main;
        }
    }
    opts.env.0.push(("ZYGO_CHECKOUT_REQUESTED".into(), "1".into()));
    Ok(made)
}

fn native_resume(agent: Agent, args: &[String], session: Option<&AgentSession>) -> (bool, Option<String>) {
    if !zygo_workspace::selection::effective(agent, args).0
        && let Some(AgentSession::Resume(id)) = session
    {
        return (true, Some(id.clone()));
    }
    let client = agent.spec().id;
    if client == "agy" {
        let (resume, id, _) = zygo_workspace::selection::effective(agent, args);
        return (resume, id.filter(|id| native_id(client, id)));
    }
    for occurrence in zygo_workspace::args::occurrences(agent, args) {
        if occurrence.name == "--continue" {
            return (true, None);
        }
        if (client == "claude-code" && occurrence.name == "--resume")
            || (client == "opencode" && occurrence.name == "--session")
            || (client == "agy" && occurrence.name == "--conversation")
        {
            let id = occurrence.values.first().filter(|id| native_id(client, id)).cloned();
            return (true, id);
        }
    }
    (false, None)
}

fn native_id(client: &str, id: &str) -> bool {
    if client == "claude-code" || client == "agy" {
        id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() })
    } else {
        id.starts_with("ses_") && id.len() > 4 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    }
}

fn native_store(agent: Agent, opts: &LaunchOpts) -> Option<String> {
    let value = |name: &str| opts.env.get(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let path = if agent.spec().id == "claude-code" {
        value("CLAUDE_CONFIG_DIR").or_else(|| value("HOME").map(|p| p.join(".claude")))?
    } else if agent.spec().id == "opencode" {
        value("XDG_DATA_HOME").or_else(|| value("HOME").map(|p| p.join(".local/share")))?.join("opencode")
    } else if agent.spec().id == "agy" {
        value("HOME").map(|p| p.join(".gemini/antigravity-cli"))?
    } else {
        return None;
    };
    let path = if path.is_absolute() { path } else { opts.cwd.join(path) };
    zygo_core::resume_transport::normalize_store_path(path)
}

impl Session<'_> {
    /// Restore design §4.1: the record of this direct session, after the spawn. An error is a launch line; the launch
    /// goes on with no record.
    fn write_restore(&self, adapter: &dyn AgentAdapter, marks: &Marks, agent_pid: i32) {
        let (opts, spec) = (self.opts, adapter.agent().spec());
        let account = spec.config_dir_env.and_then(|n| opts.env.get(n)).filter(|v| !v.is_empty()).map(|v| opts.cwd.join(v));
        let start = crate::restore::Start {
            session: self.session.clone(),
            agent: spec.id.to_string(),
            agent_session: match &opts.agent_session {
                Some(AgentSession::Preassign(id) | AgentSession::Resume(id)) => Some(id.clone()),
                None => None,
            },
            account,
            profile: self.applied_profile().map(|p| p.name.clone()),
            folder: opts.cwd.clone(),
            branch: zygo_work::repo::branch(&opts.cwd, Instant::now() + BOUND),
            args: self.restore_args.clone(),
            flags: launch_flags(opts),
            agent_pid: Some(agent_pid),
            name: opts.enlist_name.clone(),
            transport_override: opts.transport_override,
            style_override: opts.session_output_style.clone(),
            work_size_override: opts.session_work_size.clone(),
            role_effort_override: opts.session_role_effort.clone(),
        };
        match crate::restore::Open::write(zygo_core::restore_record::RestoreStore::at(&opts.paths), start) {
            Ok(open) => {
                // D19: this launch resumes a record that `zygo restore` named; it closes that record now that its own exists.
                if let Some(old) = opts.env.get(crate::restore::RESTORE_OF_ENV).and_then(|v| v.to_str())
                    && let Err(why) = open.close_restored(old)
                {
                    self.out.line(&format!("zygo: could not close the restored record: {}", zygo_plugins::check::esc(&why.to_string())));
                }
                *marks.restore.borrow_mut() = Some(open);
            }
            Err(why) => self.out.line(&format!("zygo: could not write the restore record: {}", zygo_plugins::check::esc(&why.to_string()))),
        }
    }

    /// The profile of this launch when the session applies it: a profile that the session refused (serve mode) is not.
    fn applied_profile(&self) -> Option<&Profile> {
        self.profile.as_ref().filter(|_| self.grant.as_ref().is_none_or(|g| g.profile_warning.is_none()))
    }

    /// §8.2 steps 2a-5.
    fn run(self, adapter: &dyn AgentAdapter, marks: &Marks) -> i32 {
        let (opts, out, sd, paths) = (self.opts, self.out, &self.sd, &self.opts.paths);
        if let Some(s) = signals::stopped() {
            return 128 + s;
        }
        // A profile that the session refused is not applied (serve mode), so its `compact` is not either.
        let profile = self.applied_profile();
        let (window, dropped) = resolve_compact(opts.compact, opts.compact_cleared, profile, self.cfg.config.user.compact.as_deref());
        for l in &dropped {
            out.line(l);
        }
        let compact = window.filter(|_| self.connection.is_some()).map(|w| SessionClient::from_session_dir(&sd.root).and_then(|c| c.set_compact(w)));
        if let Some(s) = signals::stopped() {
            return 128 + s;
        }
        if let Some(Err(e)) = compact {
            out.line(&format!("zygo: {}", zygo_plugins::check::esc(&e.to_string())));
            return if matches!(e, ClientError::Unreachable(_)) { 12 } else { 1 };
        }

        let synced = sync_all_in(&self.cfg, paths, TOTAL);
        for l in &synced.lines {
            out.line(l);
        }
        if let Some(s) = signals::stopped() {
            return 128 + s;
        }
        crate::adapter::clear_work_size(sd);
        let mut sel = selection(&self.cfg, self.profile.as_ref());
        let (work_size, work_size_warnings) = zygo_config::work_size::resolve_work_size(
            &self.cfg,
            self.applied_profile(),
            opts.pane_work_size.as_ref(),
            opts.work_size.as_deref(),
            opts.session_work_size.as_deref(),
        );
        for warning in work_size_warnings {
            out.line(&warning);
        }
        let (style, warnings) = zygo_plugins::select::resolve_output_style(
            &self.cfg,
            self.applied_profile(),
            zygo_plugins::select::StyleOverrides {
                pane: opts.pane_output_style.as_deref(),
                flag: opts.output_style.as_deref(),
                session: opts.session_output_style.as_deref(),
            },
        );
        sel.output_style = style;
        for warning in warnings {
            out.line(&warning);
        }
        let (role_effort, effort_warnings) = zygo_config::resolve_role_effort(
            &self.cfg,
            self.applied_profile(),
            zygo_config::RoleEffortOverrides {
                pane: (!opts.pane_role_effort.is_empty()).then(|| {
                    toml::Value::Table(opts.pane_role_effort.iter().map(|(k, v)| (k.clone(), toml::Value::String(v.as_str().into()))).collect())
                }),
                launch: opts.role_effort.iter().map(|(k, v)| (k.clone(), toml::Value::String(v.as_str().into()))).collect(),
                session: opts.session_role_effort.iter().map(|(k, v)| (k.clone(), toml::Value::String(v.as_str().into()))).collect(),
            },
        );
        for warning in effort_warnings {
            out.line(&warning);
        }
        // MK§6.6 case 2: a client-own act101 plugin; the config folder is the one the client gets from `opts.env`.
        sel.client_act101 = own_config_dir(adapter.agent().spec(), &opts.env).and_then(|d| client_own_act101(adapter.agent().spec(), &d));
        // PS§6.11: the question of an interactive launch, with no store lock held; a stop recorded at its return ends
        // the launch. The wait has no time limit: the delivery deadline starts after it.
        if let Some(ask) = &opts.approve {
            let ids = needs_approval(paths, &sel, Instant::now() + TOTAL);
            if !ids.is_empty() {
                for l in ask(&ids, &sel) {
                    out.line(&l);
                }
                if let Some(s) = signals::stopped() {
                    return 128 + s;
                }
            }
        }
        let deadline = Instant::now() + TOTAL;
        let search = self.search.as_deref();
        let delivery =
            adapter.deliver_plugins(&PluginRequest { paths, session_dir: &sd, selection: &sel, search, deadline, work_size: work_size.as_deref() });
        for l in &delivery.lines {
            out.line(l);
        }
        let mut plugin_cfg = self.cfg.as_ref();
        let with_repo_filters;
        if sel.selected.iter().any(|id| id.plugin == SHAPING_PLUGIN) {
            let approved_def = match &self.repo_def {
                RepoDefState::Applied | RepoDefState::CheckedNone => None,
                RepoDefState::CheckedApproved(def) => Some(def.clone()),
                RepoDefState::Unread => read_approved_filters_def(opts, self.def_top.as_deref(), self.def_cd.as_deref()),
            };
            if let Some(def) = approved_def
                && let Some(repo_filters) = &def.filters
            {
                let mut next = (*self.cfg).clone();
                let merged = merged_shaping_plugin_table(None, Some(repo_filters), next.config.plugin.get(SHAPING_PLUGIN));
                if !merged.is_empty() {
                    next.config.plugin.insert(SHAPING_PLUGIN.into(), merged);
                }
                with_repo_filters = next;
                plugin_cfg = &with_repo_filters;
            }
        }
        // PH§6.9, PH§6.2, PH§6.8: the zygo plugins of the session, checked and precompiled; the active set goes to
        // `plugins.json` and to the usage store, whose full open ran at the start of the launch.
        let (plugin_set, plugin_lines, plugins_missing) = plugin_host::select(paths, plugin_cfg, &sel, &synced.failures, Instant::now() + TOTAL, sd);
        for l in &plugin_lines {
            out.line(l);
        }
        match plugin_host::record(&plugin_set, sd, &self.session, &paths.usage_db) {
            Some(l) => out.line(&l),
            // The local proxy writes the set id on each request row and runs the set's proxy stages, before the agent
            // starts (PH§6.8, PH§6.2).
            None => {
                if let Some(a) = &self.plugins {
                    let stages = (!plugin_set.plugins.is_empty()).then(|| {
                        SessionStages::local(zygo_plugin_host::session::Session::open(sd, paths, zygo_plugin_host::hardened_git()), sd.clone())
                    });
                    a.attach(&self.session, &plugin_set.set_id, stages);
                }
            }
        }
        let navigation = delivery.navigation;
        // The act-lite version check runs only when act-lite is the navigation plugin (navigation plugin choice design NP-D9).
        if delivery.navigation_plugin == Some("act-lite")
            && let Ok(p) = which::which_in("act-lite", self.search.as_ref(), &opts.cwd)
        {
            let env = adapter.env_rows(&opts.env, &self.cfg, &[], self.transport).0;
            let compiled = compiled_act_lite();
            if let Some(v) = version_within_bound(&p, &env, &opts.cwd)
                && v != compiled
            {
                sd.append_log(&format!("act-lite: installed {v}, language list for {compiled}"));
            }
        }

        let config = self.grant.as_ref().map(|g| g.config.clone()).unwrap_or_else(|| {
            let c = &self.cfg.config;
            let profile = self.applied_profile();
            zygo_proxy::session::SessionConfig {
                main_role: c.main_role.clone(),
                roles: c
                    .role
                    .iter()
                    .filter(|(name, _)| !profile.is_some_and(|p| p.disabled.contains(name)))
                    .map(|(name, role)| {
                        let mut role = role.clone();
                        if let Some(model) = profile.and_then(|p| p.overrides.get(name)) {
                            role.model = model.clone();
                        }
                        (name.clone(), role)
                    })
                    .collect(),
                custom_roles: profile.map(|p| p.roles.clone()).unwrap_or_default(),
                models: c
                    .catalog
                    .view()
                    .models
                    .into_iter()
                    .filter(|(_, v)| adapter.agent().spec().dialect.is_some_and(|d| v.dialects.contains(&d)))
                    .map(|(id, _)| id)
                    .collect(),
                guards: c.guards.clone(),
            }
        });
        let effective_role = match adapter.picked_role(&opts.args, &config) {
            None => Some(config.main_role.clone()),
            Some(m) if config.roles.contains_key(&m) || config.custom_roles.contains_key(&m) => Some(m),
            Some(_) => None,
        };
        let role_prompt = effective_role
            .as_ref()
            .and_then(|r| config.roles.get(r).map(|x| x.prompt.clone()).or_else(|| config.custom_roles.get(r).map(|x| x.prompt.clone())));
        let legend = config
            .roles
            .iter()
            .map(|(k, r)| LegendEntry { role: k.clone(), description: r.description.clone(), custom: false })
            .chain(config.custom_roles.iter().map(|(k, r)| LegendEntry { role: k.clone(), description: r.description.clone(), custom: true }))
            .collect();
        let c = &self.cfg.config;
        // A user `--settings` does not change the member (AU59): its settings are merged into zygo's file (§8.5 Flags).
        // The member is none after a `NotMember` callback (AU34).
        let member = opts.member.clone();
        // The `statusline` object of the view holds only the valid keys of `[statusline]`; each key with a bad value
        // gives one line and the launch continues (status line design SL§6.5, SL-D6 rule 2).
        let (mut statusline, faults) = c.statusline.settings();
        for f in &faults {
            out.line(&format!("zygo: [statusline] {} ignored: {}", f.key, f.reason));
        }
        // SL§6.6: the program pick of the launch (flag or pane, profile, repository file, user config); the session verb is above it.
        let applied = self.applied_profile();
        let (user_program, repo_program) = self.cfg.program_layers();
        let (program, lines) = resolve_statusline_program(opts.statusline_program.as_deref(), applied, repo_program, user_program);
        for l in &lines {
            out.line(l);
        }
        statusline.program = program;
        // D5, D12: resolve `learn.capture` across all eight layers and persist in `SessionView`.
        let overrides = zygo_core::overrides::Overrides::load(sd);
        let (learn_capture, learn_warnings) = zygo_config::resolve_learn_capture_with_warnings(
            &self.cfg,
            applied.map(|p| p.name.as_str()),
            opts.pane_learn_capture,
            opts.learn_capture,
            &overrides,
        );
        for w in &learn_warnings {
            out.line(w);
        }
        // The base gives the module toggle copies, which the loop below sets from the registry (FM§6.3), and a later
        // field until the launcher sets it (statusline HUD design H§17 note 1).
        let mut view = SessionView {
            session: self.session.clone(),
            transport: self.transport,
            agent: adapter.agent(),
            main_role: c.main_role.clone(),
            effective_role: effective_role.clone(),
            role_prompt,
            user_prompt: c.user.prompt.clone(),
            profile: self.profile.as_ref().map(|p| p.name.clone()),
            profile_prompt: self.profile.as_ref().and_then(|p| p.prompt.clone()),
            work_item: self.work.as_ref().map(|w| WorkItemView { unit: w.unit(), title: w.title.clone() }),
            legend,
            disabled_roles: self.profile.as_ref().map(|p| p.disabled.clone()).unwrap_or_default(),
            navigation,
            navigation_plugin: delivery.navigation_plugin.map(String::from),
            trim_threshold_bytes: c.results.trim_threshold_bytes,
            head_lines: c.results.head_lines,
            tail_lines: c.results.tail_lines,
            shape: c.results.shape,
            workspace: member.clone().map(|member| ViewWorkspace { member, resume_note: opts.resume_note.clone(), ..Default::default() }),
            repo_root: self.top.as_deref().and_then(Path::to_str).map(String::from),
            zygo_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            agent_version: known_version(&self.agent_version),
            announce_client_updates: zygo_config::announce_client_updates(c, adapter.agent().spec()),
            statusline: (!statusline.is_empty()).then(|| statusline.to_value()),
            plugins_missing,
            learn_capture,
            ..Default::default()
        };
        // The view holds a copy of each toggle key whose `view` is not `No` (FM§6.3), with the plugin toggles (PH§6.13).
        for k in zygo_core::module::toggle_keys() {
            if k.view != ViewUse::No
                && let Some(on) = c.features.toggle(k.key)
            {
                view.set_toggle(k.key, on);
            }
        }
        if let Err(e) = view.save(sd) {
            out.line(&format!("zygo: cannot write the session view: {e}"));
            return signals::or_stopped(1);
        }

        let session_config = config.clone();
        let ctx = LaunchCtx {
            agent: adapter.agent(),
            program: self.program.clone(),
            agent_version: self.agent_version.clone(),
            cfg: self.cfg.clone(),
            profile: self.profile.clone(),
            session: self.session.clone(),
            session_dir: sd.clone(),
            transport: self.transport,
            proxy: self.connection.clone(),
            role_effort,
            config,
            view,
            effective_role: effective_role.clone(),
            repo: self.repo.clone(),
            work: self.work.clone(),
            plugins: delivery.value,
            args: opts.args.clone(),
            yolo: opts.yolo,
            compact: window,
            cwd: opts.cwd.clone(),
            repo_root: self.top.clone(),
            env: opts.env.clone(),
            paths: paths.clone(),
        };
        if let Some(m) = adapter.refusal(&ctx) {
            out.line(&format!("zygo: {m}"));
            return signals::or_stopped(2);
        }
        let spec = match adapter.build(&ctx) {
            Ok(s) => s,
            Err(e) => {
                out.line(&format!("zygo: {e}"));
                return signals::or_stopped(1);
            }
        };
        if let Err(p) = adapter.preflight(&ctx) {
            out.line(&format!("zygo: {}: sets {}; zygo cannot launch with it", p.file.display(), p.key));
            return signals::or_stopped(2);
        }
        if self.transport == zygo_core::Transport::Proxy && adapter.agent().spec().id == crate::client::agy::ID {
            if let Err(line) = crate::client::agy::prove_gateway(&ctx, Duration::from_secs(20)) {
                out.line(&line);
                return signals::or_stopped(1);
            }
            if let Some(p) = self.applied_profile() {
                out.line(&format!("zygo: agy uses profile {} through the zygo proxy", zygo_core::esc(&p.name)));
            }
        }
        let after = adapter.after_preflight(&ctx);
        // The OpenCode store lock (`Delivered.lock`) is not held for the session.
        drop(ctx);
        for l in after.iter().chain(&spec.lines) {
            out.line(l);
        }
        for l in &spec.log {
            sd.append_log(l);
        }

        let mut set: Vec<(String, String)> = vec![
            ("ZYGO_SESSION".into(), self.session.clone()),
            ("ZYGO_SESSION_DIR".into(), sd.root.to_string_lossy().into_owned()),
            ("ZYGO_AGENT".into(), adapter.agent().as_str().into()),
            ("ZYGO_REPO".into(), self.repo.clone().unwrap_or_default()),
            ("ZYGO_WORK".into(), self.work.as_ref().map(|w| format!("{}:{}", w.source, w.id)).unwrap_or_default()),
            ("ZYGO_MAIN_ROLE".into(), effective_role.unwrap_or_default()),
        ];
        if let Some(connection) = &self.connection {
            set.push(("ZYGO_URL".into(), connection.url.to_string()));
        }
        set.extend(spec.env);
        // §8.4 "Set" for a member (AU58); for every other launch the filter removes both names.
        if let Some(m) = &member {
            set.push(("ZYGO_WORKSPACE".into(), m.ws_id.clone()));
            set.push(("ZYGO_PANE".into(), m.pane.clone()));
        }
        let (env, removed) = adapter.env_rows(&opts.env, &self.cfg, &set, self.transport);
        if !removed.is_empty() {
            sd.append_log(&format!("env: removed {}", removed.join(", ")));
        }

        if let Some(s) = signals::stopped() {
            return 128 + s;
        }
        // Held until this function returns: its `Drop` runs after the agent ended on every path, before `finish`.
        let log_sd = sd.clone();
        let log_out = out.clone();
        let _end_guard = adapter.end_guard(
            &session_config,
            &env,
            &opts.paths.cache_dir,
            Box::new(move |line, to_stderr| {
                log_sd.append_log(line);
                if to_stderr {
                    log_out.line(line);
                }
            }),
        );
        let restore_lock = if opts.restore {
            match zygo_core::restore_record::RestoreStore::at(&opts.paths).lock_session(&self.session) {
                Ok(lock) => Some(lock),
                Err(e) => {
                    out.line(&format!("zygo: cannot lock the restore record: {e}"));
                    return signals::or_stopped(1);
                }
            }
        } else {
            None
        };
        let child = Command::new(&self.program).args(&spec.args).env_clear().envs(env.0.iter().map(|(k, v)| (k, v))).current_dir(&opts.cwd).spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                out.line(adapter.install_hint());
                return signals::or_stopped(13);
            }
            Err(e) => {
                out.line(&format!("zygo: cannot start {}: {e}", self.program.display()));
                return signals::or_stopped(1);
            }
        };
        marks.spawned.set(true);
        signals::set_child(&child);
        if opts.restore {
            self.write_restore(adapter, marks, child.id() as i32);
        }
        drop(restore_lock);
        let t = Instant::now();
        let waited = signals::wait(&mut child);
        marks.ran.set(Some(t.elapsed()));
        match waited {
            Ok(st) => {
                marks.signal.set(signal_of(st));
                exit_code(st)
            }
            Err(e) => {
                out.line(&format!("zygo: {e}"));
                1
            }
        }
    }
}

/// The launch flags of `opts` that a restore must run again (restore D12), as the arguments of the verb: `--server`,
/// `--compact`, `--statusline-program`, `--yolo`. `--profile` and `--config-dir` have their own record fields.
fn launch_flags(opts: &LaunchOpts) -> Vec<String> {
    let mut v = Vec::new();
    if let Some(s) = &opts.server {
        v.extend(["--server".to_string(), s.clone()]);
    }
    if let Some(t) = opts.transport {
        v.extend(["--transport".to_string(), t.to_string()]);
    }
    if let Some(style) = &opts.output_style {
        v.extend(["--output-style".to_string(), style.clone()]);
    }
    if let Some(ws) = &opts.work_size {
        v.extend(["--work-size".to_string(), ws.clone()]);
    }
    for (role, effort) in &opts.role_effort {
        v.extend(["--role-effort".to_string(), format!("{role}={effort}")]);
    }
    match opts.compact {
        Some(WindowArg::Tokens(n)) => v.extend(["--compact".to_string(), n.to_string()]),
        Some(WindowArg::Off) => v.extend(["--compact".to_string(), "off".to_string()]),
        None => {}
    }
    if let Some(value) = &opts.handoff {
        v.extend(["--handoff".to_string(), value.clone()]);
    }
    if let Some(p) = &opts.statusline_program {
        v.extend(["--statusline-program".to_string(), p.clone()]);
    }
    if let Some(b) = opts.learn_capture {
        v.extend(["--learn-capture".to_string(), if b { "on" } else { "off" }.to_string()]);
    }
    if opts.yolo {
        v.push("--yolo".to_string());
    }
    v
}

/// `args` without the range `skip`: the pre-assign tokens of this launch, which a record must not hold (a restore adds the
/// resume argument itself).
fn args_without(args: &[String], skip: Option<&std::ops::Range<usize>>) -> Vec<String> {
    args.iter().enumerate().filter(|(i, _)| skip.is_none_or(|r| !r.contains(i))).map(|(_, a)| a.clone()).collect()
}

/// The agent arguments of a resume of `id`, as [`Launcher::run`] builds them from `args` and
/// `AgentSession::Resume(id)`: the adapter's resume tokens inserted by [`insert_session_args`]. Gives the arguments and
/// the range of the inserted tokens. The printed resume command of a member uses it (AU61), so it cannot drift from
/// the launch.
pub fn resume_argv(adapter: &dyn AgentAdapter, args: &[String], id: &str) -> (Vec<String>, std::ops::Range<usize>) {
    let mut a = args.to_vec();
    let r = insert_session_args(adapter.agent(), &mut a, adapter.resume_args(id));
    (a, r)
}

/// Inserts the agent session arguments `extra` into `args` (W§8.3, AU3) and gives the range of the inserted tokens.
/// They go at the client's insertion point (`zygo_workspace::args::session_args_at`): right after the descriptor's
/// subcommands (`run` or `mini` for OpenCode, V§6.3.4) when one is the subcommand of `args`, by the client's subcommand
/// rule (FIX-24 diff review round 3, finding 5); else before the user's arguments, so before any `--`.
fn insert_session_args(agent: Agent, args: &mut Vec<String>, extra: Vec<String>) -> std::ops::Range<usize> {
    let at = zygo_workspace::args::session_args_at(agent, args);
    let n = extra.len();
    args.splice(at..at, extra);
    at..at + n
}

#[cfg(feature = "test-hooks")]
fn load_cfg(opts: &LaunchOpts, ctx: LoadContext) -> Result<Merged, zygo_config::ConfigError> {
    match &opts.builtin {
        Some(b) => zygo_config::load_with_builtin(&ctx, b.clone()),
        None => load(&ctx),
    }
}

#[cfg(not(feature = "test-hooks"))]
fn load_cfg(_opts: &LaunchOpts, ctx: LoadContext) -> Result<Merged, zygo_config::ConfigError> {
    load(&ctx)
}

/// Runs [`finish`] once when dropped: at the normal end of the launch, on every early return after the session
/// directory exists, and on unwind, so a panic leaves no live session directory (`sweep` skips a directory whose `pid`
/// is locked).
struct Finish<'a> {
    sd: SessionDir,
    end: Option<End>,
    paths: &'a Paths,
    /// The lock on `pid` (U3): dropped after `drop` ran `finish`, so `zygo usage --sync` skips the session until its
    /// rows are fetched.
    _pid: Option<zygo_core::file_lock::FileLock>,
}

impl Finish<'_> {
    /// Runs [`finish`] while `self._pid` is still held (preserving U3 lock ordering), returns the
    /// final local proxy `SessionStatus` if any, and then drops `self` (releasing `self._pid`).
    fn shutdown(mut self) -> Option<zygo_proxy::client::SessionStatus> {
        self.end.take().and_then(|e| finish(&self.sd, e, self.paths))
    }
}

impl Drop for Finish<'_> {
    fn drop(&mut self) {
        if let Some(e) = self.end.take() {
            let _ = finish(&self.sd, e, self.paths);
        }
    }
}

/// What ends the session: the local proxy, or the team server's session with its heartbeat.
enum End {
    Native,
    Local { proxy: ProxyHandle, session: String },
    Serve { client: ServeClient, session: String, heartbeat: Option<Heartbeat>, out: Out },
}

/// §8.2 step 6: fold the open units; local mode: stop the proxy and return its final status;
/// serve mode (§14): stop the heartbeat, fetch the session's rows into the local store (the
/// pending mark kept unless they are complete), then delete the session unless the fetch found
/// the server unreachable (S3: against a stalled server the exit costs at most one call bound
/// for the rows fetch, plus an in-flight heartbeat); remove the directory except `results/`.
fn finish(sd: &SessionDir, end: End, paths: &Paths) -> Option<zygo_proxy::client::SessionStatus> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    session_dir::fold_units(sd, &paths.usage_db, now);
    let status = match end {
        End::Native => None,
        End::Local { proxy, session } => proxy.shutdown_and_status(&session),
        End::Serve { client, session, heartbeat, out } => {
            drop(heartbeat);
            let fetched = client.requests(&session);
            let unreachable = matches!(fetched, Err(ClientError::Unreachable(_)));
            match Store::open(&paths.usage_db) {
                Ok(s) => {
                    if let Err(e) = end_rows(&s, &session, fetched) {
                        out.line(&format!("zygo: {}; zygo usage --sync retries", zygo_plugins::check::esc(&e.to_string())));
                    }
                }
                Err(e) => out.line(&format!("zygo: usage rows not fetched ({e}); zygo usage --sync retries")),
            }
            // S3: after an unreachable fetch DELETE would cost a second call bound; the server suspends the session
            // after 5 min without a heartbeat and keeps it until a server restart (§7.2: no idle expiry, FIX-18).
            if !unreachable {
                let _ = client.delete_session(&session);
            }
            None
        }
    };
    session_dir::remove_except_results(sd);
    status
}

/// `[user] default_profile` is not read for agy (AP§6.1); `--profile none` means no profile.
fn requested_profile(agy: bool, cfg: &Merged, flag: Option<&str>) -> Option<String> {
    if agy {
        flag.filter(|n| *n != "none").map(str::to_string)
    } else {
        requested(cfg, flag)
    }
}

fn profile_violation_reason(name: &str, v: &zygo_config::check::Violation) -> String {
    let base = format!("profile.{}", zygo_core::esc(name));
    match v.path.strip_prefix(&base).and_then(|rest| rest.strip_prefix('.')) {
        Some(field) if !field.is_empty() => format!("{field}: {}", v.message),
        _ => v.message.clone(),
    }
}

fn agy_profile_error_line(name: &str, line: &str) -> String {
    let n = zygo_core::esc(name);
    let prefix = format!("zygo: profile {n}");
    let body = line.strip_prefix(&prefix).unwrap_or(line).trim_start_matches([':', ' ']);
    let reason = body
        .replace("; launching without it; see zygo workspace approve", "")
        .replace("; launching without it", "")
        .replace("; launching without the profile", "");
    format!("zygo: profile {n}: {}; agy was not started", reason.trim())
}

/// The compaction window of a launch, highest layer first: `--compact` (a loadout pane's value arrives as the flag),
/// else `compact_cleared` (a stored `zygo compact on`: native compaction, no config layer applies), else the applied
/// profile's `compact`, else `[user] compact`. Each config layer is parsed alone: a value that the `--compact` parser
/// refuses is skipped for the next lower layer and gives one line in the second result (`zygo config check` reports
/// it too). No value: no window is set at launch.
fn resolve_compact(flag: Option<WindowArg>, cleared: bool, profile: Option<&Profile>, user: Option<&str>) -> (Option<WindowArg>, Vec<String>) {
    if flag.is_some() || cleared {
        return (flag, Vec::new());
    }
    let layers = [
        profile.and_then(|p| p.compact.as_deref().map(|v| (format!("[profile.{}] compact", p.name), v))),
        user.map(|v| ("[user] compact".to_string(), v)),
    ];
    let mut dropped = Vec::new();
    for (key, v) in layers.into_iter().flatten() {
        match zygo_proxy::session::parse_window_arg(v) {
            Some(w) => return (Some(w), dropped),
            None => dropped.push(format!(
                "zygo: {} ignored: bad value `{}`: use <tokens>, <n>k or <n>m from 100k to 10m, or off",
                zygo_plugins::check::esc(&key),
                zygo_plugins::check::esc(v)
            )),
        }
    }
    (None, dropped)
}

/// The `program` pick of a launch (status line design SL§6.6), highest layer first: `--statusline-program` (a loadout
/// pane's value arrives as the flag), the applied profile's `program`, the repository file's `[statusline] program`, the
/// `[statusline] program` of user config. A layer with a bad value is skipped for the next lower layer and gives one line in
/// the second result (`zygo config check` reports it too). The session verb `zygo statusline program` is above all of
/// these and is read when the line is drawn.
fn resolve_statusline_program(
    flag: Option<&str>,
    profile: Option<&Profile>,
    repo: Option<toml::Value>,
    user: Option<toml::Value>,
) -> (Option<String>, Vec<String>) {
    let layers = [
        ("--statusline-program".to_string(), flag.map(|v| toml::Value::String(v.into()))),
        (
            profile.map(|p| format!("[profile.{}] program", p.name)).unwrap_or_default(),
            profile.and_then(|p| p.program.clone()).map(toml::Value::String),
        ),
        ("[statusline] program in .zygo.toml".to_string(), repo),
        ("[statusline] program".to_string(), user),
    ];
    let mut lines = Vec::new();
    for (label, value) in layers {
        let Some(value) = value else { continue };
        let checked = match value.as_str() {
            Some(v) => zygo_core::statusline::check_program(v).map(str::to_string),
            None => Err(zygo_core::statusline::EXPECTED_PROGRAM),
        };
        match checked {
            Ok(name) => return (Some(name), lines),
            Err(reason) => lines.push(format!("zygo: {} ignored: {reason}", zygo_plugins::check::esc(&label))),
        }
    }
    (None, lines)
}

/// The Claude account of a launch (auth providers design A§5.5, A-D20, A-D31): for Claude Code with an applied profile
/// that names `claude_account`, sets `CLAUDE_CONFIG_DIR` in `opts.env` to the account directory
/// (`Paths::claude_account_dir`). zygo reads nothing in it. No change: another client; no profile (a pool member gets
/// none, A-D29); no field; or a non-empty `CLAUDE_CONFIG_DIR` in `opts.env` (`--config-dir` sets it, and wins). An
/// account directory that does not exist is the error line (exit 2, no session). The profile check refused a name
/// that is not valid, so the name is one path component.
fn claude_account(agent: Agent, profile: Option<&Profile>, opts: &mut LaunchOpts) -> Result<(), String> {
    const VAR: &str = "CLAUDE_CONFIG_DIR";
    if agent.spec().id != crate::client::claude_code::ID {
        return Ok(());
    }
    let Some(name) = profile.and_then(|p| p.claude_account.as_deref()) else { return Ok(()) };
    if !zygo_core::paths::valid_account_name(name) || opts.env.get(VAR).is_some_and(|v| !v.is_empty()) {
        return Ok(());
    }
    let dir = opts.paths.claude_account_dir(name);
    if !dir.is_dir() {
        let name = zygo_core::esc(name);
        return Err(format!(
            "zygo: Claude account {name} has no directory {}; run zygo auth claude add {name}",
            zygo_core::esc(&dir.to_string_lossy())
        ));
    }
    let same = |n: &str| if cfg!(windows) { n.eq_ignore_ascii_case(VAR) } else { n == VAR };
    opts.env.0.retain(|(k, _)| !k.to_str().is_some_and(same));
    opts.env.0.push((VAR.into(), dir.into_os_string()));
    Ok(())
}

/// The config folder of the client for this launch: the variable `spec.config_dir_env` of `env`, else the client's
/// folder under the home folder (as the settings files are found). `None` when neither is set.
fn own_config_dir(spec: &zygo_core::client::ClientSpec, env: &Env) -> Option<PathBuf> {
    let var = |n: &str| env.get(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    spec.config_dir_env.and_then(var).or_else(|| var(home).map(|h| h.join(spec.config_dir)))
}

fn heartbeat_every(#[allow(unused_variables)] opts: &LaunchOpts) -> Duration {
    #[cfg(feature = "test-hooks")]
    if let Some(d) = opts.heartbeat {
        return d;
    }
    HEARTBEAT_EVERY
}

/// What the record of a direct member holds from this start (E§5.5): the kind; `events_off` from the arguments as
/// typed (W§7.2) or from the client's bare-mode variable in `env`, the environment that the agent gets
/// (`ClientSpec::bare_env`, as the member wrapper reads it); the effective config dir (the non-empty value of the
/// client's config-folder variable, joined to `cwd` when relative); the resolved program; and the arguments, of which
/// only the own session argument is read.
fn enlist_start(kind: Agent, opts: &LaunchOpts, env: &Env, program: &Path) -> zygo_workspace::enlist::JoinStart {
    let spec = kind.spec();
    let bare_env = spec.bare_env.is_some_and(|b| (b.is_on)(env.get(b.name).and_then(|v| v.to_str())));
    let config_dir = spec.config_dir_env.and_then(|n| opts.env.get(n)).filter(|v| !v.is_empty()).map(|v| {
        let p = PathBuf::from(v);
        if p.is_absolute() {
            p
        } else {
            opts.cwd.join(p)
        }
    });
    zygo_workspace::enlist::JoinStart {
        kind,
        events_off: zygo_workspace::args::events_off(kind, &opts.args) || bare_env,
        config_dir,
        program: Some(program.to_path_buf()),
        args: opts.args.clone(),
    }
}

/// The checkout's top level and git common dir (§8.2 step 1); the test hook `top` gives no common dir.
fn launch_checkout(#[allow(unused_variables)] opts: &LaunchOpts) -> (Option<PathBuf>, Option<PathBuf>) {
    #[cfg(feature = "test-hooks")]
    if let Some(t) = &opts.top {
        return (t.clone(), None);
    }
    checkout(&opts.cwd, Instant::now() + BOUND).map_or((None, None), |c| (Some(c.top), Some(c.common_dir)))
}

/// The git runner of the workspace-files read: the test hook, else `SystemGit`.
fn definition_git(#[allow(unused_variables)] opts: &LaunchOpts) -> Arc<dyn GitRunner + Send + Sync> {
    #[cfg(feature = "test-hooks")]
    if let Some(g) = &opts.definition_git {
        return g.clone();
    }
    Arc::new(SystemGit)
}

/// R§8 "When the launcher reads": one default-branch read and check (R§7.3) for profile `name`, which neither the user
/// nor the team config has. `Ok`: `cfg` with the approved definition added (`Merged::with_definition`), and the pin of
/// that read. `Err`: the one line printed in place of the profile.
fn repository_profile(
    opts: &LaunchOpts,
    cfg: &Merged,
    name: &str,
    top: Option<&Path>,
    common_dir: Option<&Path>,
) -> (Result<(Merged, Pin), String>, RepoDefState) {
    let n = zygo_core::esc(name);
    let not_found = format!("zygo: profile {n} not found; launching without it");
    let (Some(top), Some(cd)) = (top, common_dir) else {
        return (Err(not_found), RepoDefState::CheckedNone);
    };
    match check_default(top, &workspace_id(cd), &opts.paths.approvals_file, definition_git(opts).as_ref()) {
        Use::Approved { def, pin, .. } if def.profiles.contains_key(name) => (Ok((cfg.with_definition(&def), pin)), RepoDefState::Applied),
        Use::Approved { def, .. } => (Err(not_found), RepoDefState::CheckedApproved(def)),
        Use::NotApproved { digest, def, .. } if def.profiles.contains_key(name) => (
            Err(format!(
                "zygo: profile {n} is in this repository's workspace files, which are not approved on this machine (digest {}); launching without it; see zygo workspace approve",
                short(&digest)
            )),
            RepoDefState::CheckedNone,
        ),
        Use::Invalid { why, .. } => (
            Err(format!(
                "zygo: profile {n}: this repository's workspace files are invalid ({}); launching without it",
                zygo_core::esc(&why)
            )),
            RepoDefState::CheckedNone,
        ),
        Use::Unread { why } => (
            Err(format!(
                "zygo: profile {n}: this repository's workspace files were not read ({}); launching without it",
                zygo_core::esc(&why)
            )),
            RepoDefState::CheckedNone,
        ),
        _ => (Err(not_found), RepoDefState::CheckedNone),
    }
}

fn read_approved_filters_def(opts: &LaunchOpts, top: Option<&Path>, common_dir: Option<&Path>) -> Option<Definition> {
    let (Some(top), Some(cd)) = (top, common_dir) else {
        return None;
    };
    let ws_id = workspace_id(cd);
    let git = definition_git(opts);
    if let Some(pin) = &opts.definition {
        match check_pinned(top, &ws_id, pin, &opts.paths.approvals_file, git.as_ref()) {
            PinnedUse::Approved { def } => Some(def),
            _ => None,
        }
    } else {
        match check_default(top, &ws_id, &opts.paths.approvals_file, git.as_ref()) {
            Use::Approved { def, .. } => Some(def),
            _ => None,
        }
    }
}

/// The R§7.4 stop text of a pin that is gone or no longer approved.
const NO_LONGER: &str = "this repository no longer has or no longer approves";
/// The R§7.4 stop text of a launch with a pin whose main worktree gives no checkout (FX-39 R1).
const NO_CHECKOUT: &str = "were not read (git found no checkout at the main worktree of the workspace)";

/// R§7.4 "The pane folder" (FX-39 R2): the resolved pane folder `cwd` when it is inside the common dir `common_dir` of
/// the main worktree's checkout, or has more path parts named `.git` (any ASCII letter case) than the resolved main
/// worktree `top` (a nested repository's git dir). `top` and `common_dir` come resolved from `checkout`. A folder that
/// cannot be resolved is left to the launch (none).
fn in_git_dir(cwd: &Path, top: &Path, common_dir: &Path) -> Option<PathBuf> {
    let c = cwd.canonicalize().ok()?;
    let gits = |p: &Path| p.components().filter(|c| c.as_os_str().to_str().is_some_and(|s| s.eq_ignore_ascii_case(".git"))).count();
    (c.starts_with(common_dir) || gits(&c) > gits(top)).then_some(c)
}

/// What a pinned read (R§7.4) gives the launch.
enum Pinned {
    /// The approved pinned definition is added; the profile applies.
    Apply(Merged),
    /// The approved pinned definition has no profile of the name: the R§8 not-found line; the launch goes on.
    NotFound(String),
    /// The launch stops before the session with this line (exit 1).
    Stop(String),
}

/// The R§7.4 line; `n` is the escaped name of the repository profile that the launch asks for, `None` for a launch that
/// asks for no such profile ("this member"); the commit and the digest are escaped after `short` (C6).
fn pin_line(n: Option<&str>, pin: &Pin, which: &str) -> String {
    let who = n.map_or_else(|| "this member".to_string(), |n| format!("profile {n} of this member"));
    format!(
        "zygo: {who} comes from the workspace files at commit {} (digest {}), which {which}; the agent was not started; to start from the current files: zygo down, then zygo up --reset",
        zygo_core::esc(short(&pin.commit)),
        zygo_core::esc(short(&pin.digest))
    )
}

/// R§7.4: one pinned read (`check_pinned`) for profile `name`, which neither the user nor the team config has, at the
/// checkout of the definition steps (`top`, `common_dir`: the main worktree of a member, R§7.4 "The repository of a
/// member launch"), with the workspace id that git gives there. No checkout: the `NO_LONGER` stop.
fn pinned_profile(opts: &LaunchOpts, cfg: &Merged, name: &str, pin: &Pin, top: Option<&Path>, common_dir: Option<&Path>) -> (Pinned, RepoDefState) {
    let n = zygo_core::esc(name);
    let (Some(top), Some(cd)) = (top, common_dir) else {
        return (Pinned::Stop(pin_line(Some(&n), pin, NO_LONGER)), RepoDefState::CheckedNone);
    };
    match check_pinned(top, &workspace_id(cd), pin, &opts.paths.approvals_file, definition_git(opts).as_ref()) {
        PinnedUse::Approved { def } if def.profiles.contains_key(name) => (Pinned::Apply(cfg.with_definition(&def)), RepoDefState::Applied),
        PinnedUse::Approved { def } => {
            (Pinned::NotFound(format!("zygo: profile {n} not found; launching without it")), RepoDefState::CheckedApproved(def))
        }
        PinnedUse::Gone | PinnedUse::NotApproved => (Pinned::Stop(pin_line(Some(&n), pin, NO_LONGER)), RepoDefState::CheckedNone),
        PinnedUse::Unread { why } => {
            (Pinned::Stop(pin_line(Some(&n), pin, &format!("were not read ({})", zygo_core::esc(&why)))), RepoDefState::CheckedNone)
        }
    }
}

fn serve_bounds(#[allow(unused_variables)] opts: &LaunchOpts) -> Bounds {
    #[cfg(feature = "test-hooks")]
    if let Some(b) = opts.serve_bounds {
        return b;
    }
    Bounds::default()
}

/// The launch line for a team server that cannot be reached; the transport text is escaped (S2).
fn unreachable_line(d: &str) -> String {
    format!("zygo: server unreachable: {}", zygo_plugins::check::esc(d))
}

/// The agent's code; a child ended by a signal gives 128 + the signal (not re-raised).
fn exit_code(st: ExitStatus) -> i32 {
    if let Some(c) = st.code() {
        return c;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(s) = st.signal() {
            return 128 + s;
        }
    }
    1
}

/// The signal that ended the child; `None` for an exit with a code and on every non-unix target.
fn signal_of(st: ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    {
        std::os::unix::process::ExitStatusExt::signal(&st)
    }
    #[cfg(not(unix))]
    {
        let _ = st;
        None
    }
}

/// The first token of the first line that is a semver version (after a leading `v`).
fn first_version(text: &str) -> Option<String> {
    text.lines().next()?.split_whitespace().find_map(|t| semver::Version::parse(t.trim_start_matches('v')).ok()).map(|v| v.to_string())
}

fn probe(program: &Path, env: &Env, cwd: &Path) -> Command {
    let mut c = Command::new(program);
    c.arg("--version")
        .env_clear()
        .envs(env.0.iter().map(|(k, v)| (k, v)))
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    c
}

/// The refusal line for a detected client version below `spec.refuse_below` (OpenCode 2 design V§6.5) or at or past
/// `spec.max_version`; `None` for any other version, an empty (unknown) one included.
fn version_refusal(spec: &zygo_core::ClientSpec, detected: &str) -> Option<String> {
    let v = semver::Version::parse(detected).ok()?;
    let name = spec.name;
    if zygo_config::builtin::below_refusal(spec, &v) {
        return Some(format!("zygo: {name} {v} is not supported; zygo supports {name} {} or later", spec.min_version));
    }
    if !zygo_config::builtin::past_max_version(spec, &v) {
        return None;
    }
    let max = zygo_config::builtin::max_client_version(spec)?;
    Some(format!(
        "zygo: {name} {v} is not supported; zygo supports {name} {} up to but not including {max}; {name} {} support is planned",
        spec.min_version, max.major
    ))
}

/// `<program> --version` (§7.2 `agent_version`) within `BOUND`; `""` when no version is printed.
fn agent_version(program: &Path, env: &Env, cwd: &Path) -> String {
    version_within_bound(program, env, cwd).unwrap_or_default()
}

/// The client version for `view.json` (K§6.6): `None` for the `""` of a probe that gave no version.
fn known_version(v: &str) -> Option<String> {
    (!v.is_empty()).then(|| v.to_string())
}

/// `<program> --version` within `BOUND` (§10.5): the first stdout line, read until its end, EOF or the bound. Then the
/// probe is stopped and reaped; on unix it runs in its own process group and the whole group is killed, so a
/// background child it started does not outlive it. No line within the bound: no version.
fn version_within_bound(program: &Path, env: &Env, cwd: &Path) -> Option<String> {
    let mut cmd = probe(program, env, cwd);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().ok()?;
    let stdout = child.stdout.take();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let ok = stdout.is_some_and(|o| std::io::BufReader::new(o.take(4096)).read_line(&mut line).is_ok());
        let _ = tx.send(ok.then_some(line));
    });
    let line = rx.recv_timeout(BOUND).ok().flatten();
    #[cfg(unix)]
    if let Ok(pid) = i32::try_from(child.id()) {
        // SAFETY: `kill` takes plain integers; the child leads its own group (`process_group(0)`) and is not reaped
        // yet, so the group id cannot name another process group.
        unsafe { libc::kill(-pid, libc::SIGKILL) };
    }
    // The child itself too: it may have left its group, and the wait below must not block.
    let _ = child.kill();
    let _ = child.wait();
    first_version(&line?)
}

/// The launcher exit line of a zygo update (K§6.5.5): `latest` when `newer(latest, running)` and it is not skipped;
/// each value through `esc`.
pub fn exit_update_line(state: &Zygo, running: &str, newer: &dyn Fn(&str, &str) -> bool) -> Option<String> {
    let new = state.pending(running, newer)?;
    Some(format!("zygo {} is available (you have {}); run zygo update", zygo_core::esc(new), zygo_core::esc(running)))
}

/// The gate of the exit line (D52 (d)): only after a spawn, on a terminal, with a compare, and when the launcher did not
/// receive SIGTERM or SIGHUP (no terminal is left to read it). `state` reads the update state; it is called only when
/// each other condition holds, so a launch that prints no line reads no file.
fn exit_notice(
    tty: bool,
    spawned: bool,
    received: bool,
    state: impl FnOnce() -> Zygo,
    running: &str,
    newer: Option<fn(&str, &str) -> bool>,
) -> Option<String> {
    let newer = newer?;
    if !tty || !spawned || received {
        return None;
    }
    exit_update_line(&state(), running, &newer)
}

/// The launcher exit line of a client update (K§6.5.5, D91): `<client> <new> is available (zygo graded <pinned>)`
/// when the client has a release source and `newer(latest, running)`; each value through `esc`.
pub fn exit_client_line(spec: &ClientSpec, state: &ClientResult, running: &str, newer: &dyn Fn(&str, &str) -> bool) -> Option<String> {
    spec.release_source?;
    let new = state.pending(running, newer)?;
    Some(format!("{} {} is available (zygo graded {})", zygo_core::esc(spec.name), zygo_core::esc(new), zygo_core::esc(spec.min_version)))
}

/// What the client exit line needs of the launch (D91): the descriptor, the flag and the running client version.
#[derive(Clone)]
struct ClientExit {
    spec: &'static ClientSpec,
    announce: bool,
    running: Option<String>,
}

/// The gate of the client exit line: the gate of [`exit_notice`], the flag on and a client version. `state` is
/// called only when the gate is open.
fn exit_client_notice(
    tty: bool,
    spawned: bool,
    received: bool,
    state: impl FnOnce() -> ClientResult,
    client: &ClientExit,
    newer: Option<fn(&str, &str) -> bool>,
) -> Option<String> {
    let (newer, running) = (newer?, client.running.as_deref()?);
    if !tty || !spawned || received || !client.announce {
        return None;
    }
    exit_client_line(client.spec, &state(), running, &newer)
}

/// The launch lines go to a terminal (D52 (f)): the test buffer is one only when `stderr_tty` says so.
fn stderr_is_tty(#[allow(unused_variables)] opts: &LaunchOpts) -> bool {
    #[cfg(feature = "test-hooks")]
    if opts.stderr.is_some() {
        return opts.stderr_tty.unwrap_or(false);
    }
    std::io::IsTerminal::is_terminal(&std::io::stderr())
}

/// The `act_lite` version of the compiled language list, without the leading `v` (§10.5).
fn compiled_act_lite() -> String {
    let v: serde_json::Value = serde_json::from_str(include_str!("../../../fixtures/act-lite/languages.json")).expect("the act-lite fixture is JSON");
    v["act_lite"].as_str().unwrap_or_default().trim_start_matches('v').to_string()
}

#[cfg(test)]
mod tests {
    use super::{known_version, resolve_compact, unreachable_line, version_refusal};
    use zygo_config::profile::Profile;
    use zygo_core::Agent;
    use zygo_proxy::client::WindowArg::{Off, Tokens};

    #[test]
    fn transport_native_resume_requires_an_identifiable_id() {
        let claude = Agent::ALL.iter().copied().find(|a| a.spec().id == "claude-code").unwrap();
        let opencode = Agent::ALL.iter().copied().find(|a| a.spec().id == "opencode").unwrap();
        let args = |parts: &[&str]| parts.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let id = "12345678-1234-1234-1234-123456789abc";
        assert_eq!(super::native_resume(claude, &args(&["--resume", id]), None), (true, Some(id.into())));
        assert_eq!(super::native_resume(claude, &args(&["--resume", "conversation-name"]), None), (true, None));
        assert_eq!(super::native_resume(claude, &args(&["--continue"]), None), (true, None));
        assert_eq!(super::native_resume(opencode, &args(&["--session", "ses_123"]), None), (true, Some("ses_123".into())));
        assert_eq!(super::native_resume(claude, &args(&["--session-id", id]), None), (false, None));
    }

    fn prof(name: &str, compact: &str) -> Profile {
        Profile { name: name.into(), compact: Some(compact.into()), ..Default::default() }
    }

    #[test] // the compaction window: the flag (a loadout pane arrives as the flag), else the profile, else `[user]`
    fn compact_resolves_flag_over_profile_over_user() {
        let p = prof("a", "200k");
        let r = |f, c, p: Option<&Profile>, u| resolve_compact(f, c, p, u);
        assert_eq!(r(None, false, None, None), (None, vec![]), "no layer: no window");
        assert_eq!(r(None, false, None, Some("1m")).0, Some(Tokens(1_000_000)), "user value applies");
        assert_eq!(r(None, false, Some(&p), Some("1m")).0, Some(Tokens(200_000)), "profile over user");
        assert_eq!(r(None, false, Some(&Profile::default()), Some("off")).0, Some(Off), "profile without the key");
        assert_eq!(r(Some(Tokens(300_000)), false, Some(&p), Some("1m")).0, Some(Tokens(300_000)), "flag or pane over profile");
        assert_eq!(r(Some(Off), false, Some(&p), None).0, Some(Off), "flag off over profile");
    }

    #[test] // runtime `zygo compact on` (stored Cleared) is the top layer: no config layer applies, `off` is another thing
    fn compact_cleared_ignores_the_config_layers() {
        let p = prof("a", "200k");
        assert_eq!(resolve_compact(None, true, Some(&p), Some("1m")), (None, vec![]));
        assert_eq!(resolve_compact(Some(Off), true, Some(&p), Some("1m")).0, Some(Off), "a flag still wins");
    }

    #[test] // a layer that `--compact` refuses is skipped for the next lower layer, with one line each
    fn compact_skips_an_invalid_layer_with_a_warning() {
        let (w, lines) = resolve_compact(None, false, Some(&prof("a", "on")), Some("1m"));
        assert_eq!(w, Some(Tokens(1_000_000)));
        assert_eq!(lines, ["zygo: [profile.a] compact ignored: bad value `on`: use <tokens>, <n>k or <n>m from 100k to 10m, or off"]);
        let (w, lines) = resolve_compact(None, false, Some(&prof("a", "5k")), Some("on"));
        assert_eq!((w, lines.len()), (None, 2));
        let (w, lines) = resolve_compact(None, false, Some(&prof("a", "300k")), Some("on"));
        assert_eq!((w, lines.len()), (Some(Tokens(300_000)), 0), "a lower invalid layer is not read");
    }

    fn pv(v: &str) -> Option<toml::Value> {
        Some(toml::Value::String(v.into()))
    }

    fn pprof(program: &str) -> Profile {
        Profile { name: "p".into(), program: Some(program.into()), ..Default::default() }
    }

    #[test] // SL§6.6: each layer wins over the next lower one: flag > profile > repository file > user config
    fn statusline_program_precedence_of_each_adjacent_pair() {
        use super::resolve_statusline_program as r;
        let p = pprof("profile");
        assert_eq!(r(None, None, None, None), (None, vec![]), "no layer: no pick");
        assert_eq!(r(None, None, None, pv("user")).0.as_deref(), Some("user"), "user alone");
        assert_eq!(r(None, None, pv("repo"), pv("user")).0.as_deref(), Some("repo"), "repository over user");
        assert_eq!(r(None, Some(&p), pv("repo"), pv("user")).0.as_deref(), Some("profile"), "profile over repository");
        assert_eq!(r(Some("flag"), Some(&p), pv("repo"), pv("user")), (Some("flag".into()), vec![]), "flag (or pane) over profile");
        assert_eq!(r(None, Some(&Profile::default()), pv("repo"), None).0.as_deref(), Some("repo"), "a profile without the key");
        assert_eq!(r(Some("flag"), None, None, None).0.as_deref(), Some("flag"));
    }

    #[test] // a bad layer is skipped for the next lower layer, with one line each
    fn statusline_program_skips_a_bad_layer_with_a_warning() {
        use super::resolve_statusline_program as r;
        let bad = zygo_core::statusline::BAD_PROGRAM;
        let (p, lines) = r(Some("a/b"), None, pv("repo"), None);
        assert_eq!((p.as_deref(), lines), (Some("repo"), vec![format!("zygo: --statusline-program ignored: {bad}")]));
        let (p, lines) = r(None, Some(&pprof("")), pv("repo"), pv("user"));
        assert_eq!((p.as_deref(), lines), (Some("repo"), vec![format!("zygo: [profile.p] program ignored: {bad}")]));
        let (p, lines) = r(None, None, pv(".."), pv("user"));
        assert_eq!((p.as_deref(), lines), (Some("user"), vec![format!("zygo: [statusline] program in .zygo.toml ignored: {bad}")]));
        let (p, lines) = r(Some("x/y"), Some(&pprof(".x")), pv("a/b"), pv(""));
        assert_eq!((p, lines.len()), (None, 4));
        let (p, lines) = r(None, None, None, Some(toml::Value::Integer(3)));
        assert_eq!((p, lines), (None, vec!["zygo: [statusline] program ignored: expected a program name".to_string()]));
        let (p, lines) = r(Some("flag"), Some(&pprof("a/b")), None, None);
        assert_eq!((p.as_deref(), lines.len()), (Some("flag"), 0), "a lower bad layer is not read");
    }

    #[test] // UP-4, D52 (d) to (f): the gate of the exit line
    fn exit_update_line_only_on_a_tty_after_a_spawn() {
        use super::exit_notice;
        use zygo_core::update_state::Zygo;
        let pending = Zygo { checked_at: Some(1), latest: Some("9.9.9".into()), skip: None };
        let yes: Option<fn(&str, &str) -> bool> = Some(|_, _| true);
        let line = "zygo 9.9.9 is available (you have 1.0.0); run zygo update";
        let state = || pending.clone();
        assert_eq!(exit_notice(true, true, false, state, "1.0.0", yes).as_deref(), Some(line), "tty, spawned");
        assert_eq!(exit_notice(false, true, false, state, "1.0.0", yes), None, "not a tty");
        assert_eq!(exit_notice(true, false, false, state, "1.0.0", yes), None, "no spawn");
        assert_eq!(exit_notice(true, true, true, state, "1.0.0", yes), None, "SIGTERM or SIGHUP received");
        assert_eq!(exit_notice(true, true, false, state, "1.0.0", None), None, "no compare");
        assert_eq!(exit_notice(true, true, false, Zygo::default, "1.0.0", yes), None, "nothing pending");
    }

    #[test] // UP-4 review M1: a closed gate reads no update state (a FIFO at `update.json` would block the exit)
    fn exit_update_line_state_not_read_when_the_gate_is_closed() {
        use super::exit_notice;
        use std::cell::Cell;
        use zygo_core::update_state::Zygo;
        let yes: Option<fn(&str, &str) -> bool> = Some(|_, _| true);
        let reads = Cell::new(0);
        let state = || {
            reads.set(reads.get() + 1);
            Zygo { checked_at: Some(1), latest: Some("9.9.9".into()), skip: None }
        };
        for (tty, spawned, received, newer, why) in [
            (false, true, false, yes, "not a tty"),
            (true, false, false, yes, "no spawn"),
            (true, true, true, yes, "SIGTERM or SIGHUP received"),
            (true, true, false, None, "no compare"),
        ] {
            assert_eq!(exit_notice(tty, spawned, received, state, "1.0.0", newer), None, "{why}");
            assert_eq!(reads.get(), 0, "{why}: the state was read");
        }
        assert!(exit_notice(true, true, false, state, "1.0.0", yes).is_some(), "an open gate");
        assert_eq!(reads.get(), 1, "an open gate reads the state once");
    }

    #[test] // UP-8, D91: the gate of the client exit line: a TTY, a spawn, no SIGTERM or SIGHUP, a compare, the flag on and a client version
    fn exit_client_line_only_with_the_flag_on_a_tty_after_a_spawn() {
        use super::{exit_client_notice, ClientExit};
        use std::cell::Cell;
        use zygo_core::update_state::ClientResult;
        let yes: Option<fn(&str, &str) -> bool> = Some(|_, _| true);
        let on = ClientExit { spec: Agent::DEFAULT.spec(), announce: true, running: Some("2.1.332".into()) };
        let off = ClientExit { announce: false, ..on.clone() };
        let unknown = ClientExit { running: None, ..on.clone() };
        let reads = Cell::new(0);
        let state = || {
            reads.set(reads.get() + 1);
            ClientResult { checked_at: Some(1), latest: Some("2.2.0".into()) }
        };
        let line = "Claude Code 2.2.0 is available (zygo graded 2.1.332)";
        assert_eq!(exit_client_notice(true, true, false, state, &on, yes).as_deref(), Some(line), "open");
        assert_eq!(reads.get(), 1, "an open gate reads the state once");
        for (tty, spawned, received, client, newer, why) in [
            (false, true, false, &on, yes, "not a tty"),
            (true, false, false, &on, yes, "no spawn"),
            (true, true, true, &on, yes, "SIGTERM or SIGHUP received"),
            (true, true, false, &on, None, "no compare"),
            (true, true, false, &off, yes, "flag off"),
            (true, true, false, &unknown, yes, "no client version"),
        ] {
            assert_eq!(exit_client_notice(tty, spawned, received, state, client, newer), None, "{why}");
        }
        assert_eq!(reads.get(), 1, "a closed gate reads no state");
    }

    #[test] // OC-9, V§6.5 bullets 1 and 3: 2.0.0 and later start, also below the minimum 2.4.3
    fn oc2_version_2_x_starts() {
        let spec = "opencode".parse::<Agent>().unwrap().spec();
        for v in ["2.0.0", "2.1.0", "2.4.3", "3.0.0"] {
            assert_eq!(version_refusal(spec, v), None, "{v}");
        }
    }

    #[test] // OC-9, V§6.5 bullet 2: below `refuse_below`, a prerelease of 2.0.0 included
    fn oc2_version_1_x_is_refused() {
        let spec = "opencode".parse::<Agent>().unwrap().spec();
        for v in ["1.19.6", "1.18.16", "1.0.0", "2.0.0-beta.1"] {
            let want = format!("zygo: OpenCode {v} is not supported; zygo supports OpenCode 2.4.3 or later");
            assert_eq!(version_refusal(spec, v), Some(want), "{v}");
        }
    }

    #[test]
    fn below_minimum_and_unknown_versions_are_unchanged() {
        let spec = "opencode".parse::<Agent>().unwrap().spec();
        assert_eq!(version_refusal(spec, ""), None);
        let claude = "claude-code".parse::<Agent>().unwrap().spec();
        assert_eq!(version_refusal(claude, "1.0.0"), None);
        assert_eq!(version_refusal(claude, "99.0.0"), None);
    }

    #[test] // OC-9: the `max_version` refusal stays for a client that sets one (no client does today; R3 option A)
    fn version_at_or_past_max_version_is_refused() {
        let spec = zygo_core::ClientSpec { max_version: Some("3.0.0"), ..Agent::DEFAULT.spec().clone() };
        let want = format!(
            "zygo: Claude Code 3.0.0 is not supported; zygo supports Claude Code {} up to but not including 3.0.0; Claude Code 3 support is planned",
            spec.min_version
        );
        assert_eq!(version_refusal(&spec, "3.0.0"), Some(want));
        assert_eq!(version_refusal(&spec, "2.9.9"), None);
    }

    #[test]
    fn unreachable_text_is_escaped() {
        // N70: launcher.rs:164, :267
        assert_eq!(unreachable_line("name one\ntwo\u{1b}[31m"), "zygo: server unreachable: name one\\ntwo\\u{1b}[31m");
    }

    #[test]
    fn view_versions_an_empty_probe_is_none_and_a_version_is_kept() {
        assert_eq!(known_version(""), None);
        assert_eq!(known_version("2.1.328").as_deref(), Some("2.1.328"));
    }
}
