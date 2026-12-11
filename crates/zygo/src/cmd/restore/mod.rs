//! `zygo restore [--all | <session>... | --discard <session>...] [--terminal <program>]` (zygo-restore design §4.3,
//! §4.4, §5): list the restorable sessions, delete records, or resume sessions as windows of the tmux session
//! `zygo-<name>` (D3, D9, D15).
//!
//! The state is owned as follows: the record store (`zygo_core::restore_record`) holds the records; the tmux server
//! holds the windows; the resumed launch writes its own record (R2, R3) and then closes the old one, which the window
//! command names in `ZYGO_RESTORE_OF` (D19). This verb closes no record of a resume, so a window whose launch fails
//! before its own write leaves the old record. It deletes only a record whose agent session is gone (D6).

pub mod plan;
pub mod terminal;

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use zygo_config::layers::Layer;
use zygo_core::esc;
use zygo_core::paths::Paths;
use zygo_core::restore_record::{Ending, RestoreRecord, RestoreStore, RESUMING_SECS};
use zygo_workspace::identity::{slug, unique_name, workspace_id};
use zygo_workspace::mux::{self, Multiplexer, NewSession, NewWindow, SessionAnswer};
use zygo_workspace::state::{list_all, Phase, Store};
use zygo_workspace::up;

use self::plan::{plan, Group, Target, World};
use self::terminal::{open_commands, resolve_terminal};

#[derive(clap::Args, Clone, Debug, Default)]
pub struct RestoreArgs {
    /// Resume every listed session
    #[arg(long, conflicts_with = "sessions")]
    pub all: bool,
    /// Delete the records of the named sessions
    #[arg(long)]
    pub discard: bool,
    /// The terminal that opens one window or tab for each tmux session: konsole, gnome-terminal, kitty, wezterm, iterm2 or none
    #[arg(long, value_name = "PROGRAM")]
    pub terminal: Option<String>,
    /// Output restorable session list as JSON
    #[arg(long)]
    pub json: bool,
    /// Sessions to resume, or with --discard to delete; none: list the restorable sessions
    pub sessions: Vec<String>,
}

/// What a run reads from outside: the seam of the tests.
pub struct Ctx<'a> {
    pub paths: Paths,
    /// The folder of the run: the repository layer of the configuration is read here.
    pub cwd: PathBuf,
    /// The zygo program that each resumed window runs.
    pub zygo: PathBuf,
    /// The tmux program; `None` where tmux is missing (D14).
    pub tmux: Option<PathBuf>,
    /// `XDG_RUNTIME_DIR`: the folder of the own sockets (D15). `None`: tmux's own server.
    pub runtime_dir: Option<PathBuf>,
    /// The home folder: the default Claude Code account is `<home>/.claude`.
    pub home: PathBuf,
    /// One tmux socket for every session, in place of the sockets of D15 (a test seam).
    pub socket: Option<PathBuf>,
    /// The team layer (§6.1 layer 2) as served; `None` without a team server.
    pub team: Option<toml::Table>,
    /// Seconds since the Unix epoch.
    pub now: u64,
    /// Starts one process of a terminal open command.
    pub spawn: &'a dyn Fn(&[String]) -> std::io::Result<()>,
}

/// `zygo restore` on the process: its text on stdout and stderr, and the exit code.
pub fn run(a: &RestoreArgs) -> i32 {
    let paths = Paths::from_env();
    let Ok(cwd) = std::env::current_dir() else {
        super::print_err("zygo restore: cannot read the current directory\n");
        return 1;
    };
    let zygo = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("zygo"));
    // A team layer that cannot be read is one line; the run goes on with the layers it has.
    let mut err = String::new();
    let team = match super::verbs::team(&super::cli_ctx(), "restore") {
        Ok(t) => t,
        Err(e) => {
            let _ = writeln!(err, "{}", esc(&e.to_string()));
            None
        }
    };
    let spawn = |argv: &[String]| -> std::io::Result<()> { spawn_detached(argv) };
    let ctx = Ctx {
        paths,
        cwd,
        zygo,
        tmux: if cfg!(unix) { super::find_tmux() } else { None },
        runtime_dir: std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()),
        home: std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default(),
        socket: None,
        team,
        now: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        spawn: &spawn,
    };
    let mut out = String::new();
    let code = run_with(&ctx, a, &mut out, &mut err);
    super::print_out(&out);
    super::print_err(&err);
    code
}

/// The verb with its inputs given. Lines for stdout go to `out`, lines for stderr to `err`. Exit 0; 1 when a named
/// session is not restorable or a window could not be made; 2 for a usage error.
pub fn run_with(ctx: &Ctx<'_>, a: &RestoreArgs, out: &mut String, err: &mut String) -> i32 {
    if a.discard && a.sessions.is_empty() {
        let _ = writeln!(err, "zygo restore: --discard needs one or more session ids");
        return 2;
    }
    let store = RestoreStore::at(&ctx.paths);
    let expired = store.expire(ctx.now);
    if !expired.is_empty() {
        let _ = writeln!(out, "zygo restore: deleted {} record(s) older than 30 days", expired.len());
    }
    let records = store.list();
    if a.discard {
        return discard(&store, &records, &a.sessions, ctx.now, out, err);
    }
    if !a.all && a.sessions.is_empty() {
        if a.json {
            let items: Vec<serde_json::Value> = records
                .iter()
                .filter(|r| busy(r, ctx.now).is_none())
                .map(|r| {
                    serde_json::json!({
                        "session": r.zygo_session,
                        "agent": r.agent,
                        "account": r.account.as_ref().map(|a| a.display().to_string()),
                        "folder": r.folder.display().to_string(),
                        "branch": r.branch,
                        "age_secs": ctx.now.saturating_sub(r.written),
                        "ending": match r.ending {
                            Some(Ending::Signal(s)) => format!("signal {s}"),
                            Some(Ending::Code(c)) => format!("exit {c}"),
                            None => "unknown".into(),
                        },
                    })
                })
                .collect();
            let _ = writeln!(out, "{}", serde_json::to_string_pretty(&serde_json::json!({ "sessions": items })).unwrap_or_else(|_| "{}".into()));
        } else {
            list(&records, ctx.now, out);
        }
        return 0;
    }
    let mut code = 0;
    let selected = if a.all {
        records.iter().filter(|r| busy(r, ctx.now).is_none()).cloned().collect()
    } else {
        select(&records, &a.sessions, ctx.now, false, "resumed", err, &mut code)
    };
    resume(ctx, a, &store, &selected, out, err, &mut code);
    code
}

/// The records named by `names`: a name with no record, or whose launcher is alive (D13), is refused by name.
fn select(
    records: &[RestoreRecord],
    names: &[String],
    now: u64,
    allow_resuming: bool,
    verb: &str,
    err: &mut String,
    code: &mut i32,
) -> Vec<RestoreRecord> {
    let mut v: Vec<RestoreRecord> = Vec::new();
    for n in names {
        match records.iter().find(|r| &r.zygo_session == n) {
            None => {
                let _ = writeln!(err, "zygo restore: no restorable session `{}`", esc(n));
                *code = 1;
            }
            Some(r) if matches!(busy(r, now), Some(why) if !(allow_resuming && why == "being resumed")) => {
                let _ = writeln!(err, "zygo restore: {} is {}; not {verb}", esc(n), busy(r, now).unwrap_or("running"));
                *code = 1;
            }
            Some(r) if v.iter().all(|x| x.zygo_session != r.zygo_session) => v.push(r.clone()),
            Some(_) => {}
        }
    }
    v
}

fn discard(store: &RestoreStore, records: &[RestoreRecord], names: &[String], now: u64, out: &mut String, err: &mut String) -> i32 {
    let mut code = 0;
    for r in select(records, names, now, true, "deleted", err, &mut code) {
        match store.close(&r.zygo_session) {
            Ok(()) => {
                let _ = writeln!(out, "zygo restore: deleted {}", esc(&r.zygo_session));
            }
            Err(e) => {
                let _ = writeln!(err, "zygo restore: cannot delete {}: {}", esc(&r.zygo_session), esc(&e.to_string()));
                code = 1;
            }
        }
    }
    code
}

/// The restorable records, one line each: a record with a live launcher is not listed (D13).
fn list(records: &[RestoreRecord], now: u64, out: &mut String) {
    let rows: Vec<[String; 7]> = records
        .iter()
        .filter(|r| busy(r, now).is_none())
        .map(|r| {
            [
                esc(&r.zygo_session),
                esc(&r.agent),
                r.account.as_ref().map_or("-".into(), |a| esc(&a.display().to_string())),
                esc(&r.folder.display().to_string()),
                r.branch.as_deref().map_or("-".into(), esc),
                age(now.saturating_sub(r.written)),
                match r.ending {
                    Some(Ending::Signal(s)) => format!("signal {s}"),
                    Some(Ending::Code(c)) => format!("exit {c}"),
                    None => "unknown".into(),
                },
            ]
        })
        .collect();
    if rows.is_empty() {
        let _ = writeln!(out, "zygo restore: no restorable session");
        return;
    }
    let head = ["SESSION", "AGENT", "ACCOUNT", "FOLDER", "BRANCH", "AGE", "ENDING"].map(String::from);
    let width: Vec<usize> = (0..7).map(|i| std::iter::once(&head).chain(rows.iter()).map(|r| r[i].chars().count()).max().unwrap_or(0)).collect();
    for r in std::iter::once(&head).chain(rows.iter()) {
        let line: Vec<String> = r.iter().zip(&width).map(|(c, w)| format!("{c:<w$}")).collect();
        let _ = writeln!(out, "{}", line.join("  ").trim_end());
    }
    let _ = writeln!(
        out,
        "zygo restore: resume with `zygo restore <session>...` or `zygo restore --all`; delete with `zygo restore --discard <session>...`"
    );
}

fn age(secs: u64) -> String {
    match secs {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

/// The terminal of this run (D11): `--terminal`, then the repository layer, the user layer and the team layer. A value
/// that is not a terminal gives one line on `err` and the next lower layer applies. The repository and user values come
/// from a load with no team layer, so a team server does not change how those two read; the team value is read from
/// the served table.
fn terminal_of(ctx: &Ctx<'_>, flag: Option<&str>, err: &mut String) -> Option<terminal::Terminal> {
    let ldc = zygo_config::LoadContext { paths: ctx.paths.clone(), repo: Some(ctx.cwd.clone()), team: None };
    let (repo, user) = match zygo_config::load(&ldc) {
        Ok(m) => {
            let repo = (m.source_of("restore.terminal") == Layer::Repository).then(|| m.config.restore.terminal.clone()).flatten();
            let user = m.user_table.get("restore").and_then(|t| t.get("terminal")).and_then(|v| v.as_str()).map(str::to_string);
            (repo, user)
        }
        Err(e) => {
            let _ = writeln!(err, "zygo restore: configuration ignored: {}", esc(&e.to_string()));
            (None, None)
        }
    };
    let team = ctx.team.as_ref().and_then(|t| t.get("restore")).and_then(|t| t.get("terminal")).and_then(|v| v.as_str());
    let (t, dropped) = resolve_terminal(
        flag,
        &[("repository restore.terminal", repo.as_deref()), ("user restore.terminal", user.as_deref()), ("team restore.terminal", team)],
    );
    for d in dropped {
        let _ = writeln!(err, "{d}");
    }
    t
}

fn resume(ctx: &Ctx<'_>, a: &RestoreArgs, store: &RestoreStore, selected: &[RestoreRecord], out: &mut String, err: &mut String, code: &mut i32) {
    let terminal = terminal_of(ctx, a.terminal.as_deref(), err);
    let world = Real { ctx };
    let alive = |r: &RestoreRecord| busy(r, ctx.now).is_some();
    let p = plan(selected, &alive, ctx.tmux.is_some(), &world);
    for n in &p.notes {
        let _ = writeln!(out, "{n}");
    }
    for id in &p.gone {
        if let Err(e) = store.close(id) {
            let _ = writeln!(err, "zygo restore: cannot delete {}: {}", esc(id), esc(&e.to_string()));
            *code = 1;
        }
    }
    if ctx.tmux.is_none() {
        if !p.commands.is_empty() {
            let _ = writeln!(out, "zygo restore: tmux is not available; run each command in its own terminal:");
        }
        for (_, line) in &p.commands {
            let _ = writeln!(out, "{line}");
        }
        return;
    }
    let Some(tmux) = ctx.tmux.as_deref() else { return };
    let mut attach: Vec<Vec<String>> = Vec::new();
    for (g, cmd) in p.groups.iter().zip(&p.attach) {
        if apply(ctx, store, tmux, g, out, err, code) > 0 {
            attach.push(cmd.clone());
        }
    }
    open_or_print(ctx, terminal, &attach, out, err, code);
}

/// Makes the windows of one tmux session; gives how many it made. A window that tmux refuses keeps its record.
fn apply(ctx: &Ctx<'_>, store: &RestoreStore, tmux: &Path, g: &Group, out: &mut String, err: &mut String, code: &mut i32) -> usize {
    let session = &g.target.session;
    if ctx.socket.is_none()
        && let Some(s) = &g.target.socket
        && let Err(why) = prepare_socket(s)
    {
        let _ = writeln!(err, "zygo restore: {session}: {}", esc(&why));
        *code = 1;
        return 0;
    }
    let mux = mux::open(tmux.to_path_buf(), g.target.socket.clone());
    let env = zygo_workspace::env::cleaned(std::env::vars_os().collect());
    let mut made = 0;
    for w in &g.windows {
        let argv: Vec<OsString> = w.argv.iter().map(OsString::from).collect();
        let made_one = match mux.session_exists(session) {
            SessionAnswer::Exists => {
                if let Some(id) = &g.target.owner
                    && let Ok(Some(existing)) = mux.show_session_option(session, "@zygo-ws")
                    && !existing.is_empty()
                    && existing != *id
                {
                    let _ = writeln!(err, "zygo restore: {}: tmux session {session} belongs to another workspace; the record stays", esc(&w.record));
                    *code = 1;
                    continue;
                }
                mux.new_window(&NewWindow { session, name: Some(&w.name), start_dir: &w.folder, argv: &argv, hold: false })
            }
            SessionAnswer::Gone => mux
                .new_session(&NewSession { name: session, start_dir: &w.folder, width: 200, height: 50, env: &env, argv: &argv, owner: None })
                .inspect(|&i| {
                    let _ = mux.rename_window(session, i, &w.name);
                    if let Some(id) = &g.target.owner {
                        let _ = mux.set_session_option(session, "@zygo-ws", id);
                    }
                }),
            SessionAnswer::Error { message } => {
                let _ = writeln!(err, "zygo restore: {}: tmux: {}", esc(&w.record), esc(&message));
                *code = 1;
                continue;
            }
        };
        match made_one {
            Ok(i) => {
                made += 1;
                // The resumed launch closes this record after it writes its own; until then no second restore resumes it.
                let _ = store.set_resuming(&w.record, ctx.now);
                let _ = writeln!(out, "zygo restore: {} resumed in {session}, window {i}", esc(&w.record));
            }
            Err(e) => {
                let _ = writeln!(err, "zygo restore: {}: tmux: {}; the record stays", esc(&w.record), esc(&e.to_string()));
                *code = 1;
            }
        }
    }
    made
}

/// The folder of an own socket must be private (AU62) and the path must pass the tmux path check (AU54).
fn prepare_socket(socket: &Path) -> Result<(), String> {
    if socket.as_os_str().len() > 100 {
        return Err(format!("tmux socket path {} is longer than 100 bytes", socket.display()));
    }
    zygo_workspace::mux::check_path(socket).map_err(|e| e.to_string())?;
    up::socket_is_private(socket, true)
}

/// One terminal for each tmux session (D3): the open commands of `terminal`, or with none, or when a start fails, one
/// attach line for each tmux session.
fn open_or_print(ctx: &Ctx<'_>, terminal: Option<terminal::Terminal>, attach: &[Vec<String>], out: &mut String, err: &mut String, code: &mut i32) {
    if attach.is_empty() {
        return;
    }
    let commands = terminal.map(|t| open_commands(t, attach)).unwrap_or_default();
    let mut failed = commands.is_empty();
    for c in &commands {
        if let Err(e) = (ctx.spawn)(c) {
            let _ = writeln!(err, "zygo restore: cannot start {}: {}", esc(c.first().map_or("", String::as_str)), esc(&e.to_string()));
            failed = true;
            *code = 1;
            break;
        }
    }
    if failed {
        for a in attach {
            let _ =
                writeln!(out, "zygo restore: attach with: {}", a.iter().map(|w| plan::word(w, plan::Quote::native())).collect::<Vec<_>>().join(" "));
        }
    }
}

fn spawn_detached(argv: &[String]) -> std::io::Result<()> {
    let Some((prog, rest)) = argv.split_first() else { return Ok(()) };
    let mut c = std::process::Command::new(prog);
    c.args(rest).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    c.spawn().map(|_| ())
}

/// Why `rec` is not restorable now: its session runs (D13), or a restore started a resume of it less than
/// `RESUMING_SECS` ago and the resumed launch has not closed it yet.
fn busy(rec: &RestoreRecord, now: u64) -> Option<&'static str> {
    if launcher_alive(rec) || agent_alive(rec) {
        Some("running")
    } else if rec.resuming.is_some_and(|t| now.saturating_sub(t) < RESUMING_SECS) {
        Some("being resumed")
    } else {
        None
    }
}

/// D13: the launcher of `rec` is alive when its pid and start token match. A pid whose start cannot be told counts as
/// alive: two agents on one transcript are worse than a record that waits. On Windows no start token exists, so a
/// live pid counts.
fn launcher_alive(rec: &RestoreRecord) -> bool {
    if rec.launcher_pid <= 0 {
        return false;
    }
    pid_alive(rec.launcher_pid, rec.launcher_token.as_deref())
}

/// D13: the agent child of `rec` is alive, by the same pid and start token rule as the launcher. A launcher that was
/// killed can leave its agent running; a second agent on one transcript is worse than a record that waits.
fn agent_alive(rec: &RestoreRecord) -> bool {
    rec.agent_pid.is_some_and(|p| p > 0 && pid_alive(p, rec.agent_token.as_deref()))
}

#[cfg(unix)]
fn pid_alive(pid: i32, token: Option<&str>) -> bool {
    match token {
        Some(t) => zygo_hooks::bg::start_matches_or_unknown(pid, t).unwrap_or(true),
        // SAFETY: plain integers; signal 0 sends nothing.
        None => unsafe { libc::kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) },
    }
}

#[cfg(not(unix))]
fn pid_alive(pid: i32, _token: Option<&str>) -> bool {
    std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")))
}

/// The world of a real run.
struct Real<'a, 'b> {
    ctx: &'a Ctx<'b>,
}

impl World for Real<'_, '_> {
    fn zygo(&self) -> &Path {
        &self.ctx.zygo
    }

    fn tmux(&self) -> &Path {
        self.ctx.tmux.as_deref().unwrap_or(Path::new("tmux"))
    }

    /// Claude Code keeps a session in `<account>/projects/<folder slug>/<id>.jsonl`. The slug is not rebuilt here: any
    /// project folder with that file means the session exists. A `projects` folder that cannot be read says nothing,
    /// so the session is not called gone.
    fn transcript_gone(&self, rec: &RestoreRecord) -> bool {
        let Some(id) = rec.agent_session.as_deref() else { return false };
        if rec.agent != zygo_launch::client::claude_code::ID
            || id.is_empty()
            || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return false;
        }
        let Some(client) = zygo_core::client::Agent::ALL.into_iter().find(|a| a.spec().id == rec.agent) else { return false };
        let account = rec.account.clone().unwrap_or_else(|| self.ctx.home.join(client.spec().config_dir));
        let Ok(projects) = std::fs::read_dir(account.join("projects")) else { return false };
        let file = format!("{id}.jsonl");
        !projects.flatten().any(|p| p.path().join(&file).is_file())
    }

    fn folder_exists(&self, folder: &Path) -> bool {
        folder.is_dir()
    }

    fn branch(&self, folder: &Path) -> Option<String> {
        zygo_work::repo::branch(folder, Instant::now() + up::GIT_BOUND)
    }

    /// D15: a session in a git repository goes to the server of that repository's workspace: its saved server while it
    /// is up, else its own socket; the name is the workspace name that the state holds, else a new unique name. A
    /// session outside a git repository goes to the shared server, in `zygo-<folder name>`.
    fn target(&self, rec: &RestoreRecord) -> Target {
        let ctx = self.ctx;
        let shared = || ctx.runtime_dir.as_ref().map(|rt| rt.join("zygo").join("tmux-restore.sock"));
        let folder_name = |p: &Path| slug(&p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default());
        let cache = ctx.paths.workspace_cache_dir();
        let (name, socket, owner) = match up::find_checkout_with(&rec.folder, Duration::from_secs(5), std::ffi::OsStr::new("git"), &cache) {
            Ok((co, _, first)) => {
                let id = workspace_id(&co.common_dir);
                let own = || ctx.runtime_dir.as_ref().map(|rt| up::own_socket(rt, &id));
                match Store::open(&ctx.paths, &id).read() {
                    Ok(Some(ws)) if ws.phase == Phase::Up => (ws.name, ws.tmux_socket, None),
                    Ok(Some(ws)) => (ws.name, own(), Some(id)),
                    _ => {
                        let taken: Vec<String> =
                            list_all(&ctx.paths).into_iter().filter(|(i, _)| *i != id).filter_map(|(_, r)| r.ok().map(|w| w.name)).collect();
                        (unique_name(&folder_name(&first), &|n| taken.iter().any(|t| t == n)), own(), Some(id))
                    }
                }
            }
            Err(_) => (folder_name(&rec.folder), shared(), None),
        };
        Target { socket: ctx.socket.clone().or(socket), session: format!("zygo-{name}"), owner }
    }
}
