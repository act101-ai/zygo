//! `zygo ws forget [--yes] <name>`, `zygo ws forget-pane <key> [--name <name>]`, `zygo ws name <key> <name> [--workspace <w>]`
//! (M§6) and the hidden `zygo ws snapshot` (W§12, AU44). `zygo ws` does not sweep (AU71).

use std::cell::Cell;
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use clap::FromArgMatches;

use zygo_core::esc;
use zygo_core::paths::Paths;
use zygo_core::session_view::{ResumeNote, SubagentRef};
use zygo_core::Agent;
use zygo_hooks::mail_sync::{self as outbox, SyncPaths};
use zygo_hooks::workspace::snapshot_child;
use zygo_launch::client::adapter_for;
use zygo_launch::env::Env;
use zygo_launch::gate::launch_gate;
use zygo_launch::launcher::{AgentSession, LaunchOutcome};
use zygo_launch::{LaunchOpts, ResumeCtx, Resumed};
use zygo_workspace::admin;
use zygo_workspace::identity::{valid_pane_key, valid_ws_id};
use zygo_workspace::mux::{self, Multiplexer};
use zygo_workspace::snapshot::{self, SkipReason, SnapshotOutcome, HOOK_WAIT, OP_WAIT};
use zygo_workspace::state::{CompactOverride, MemberRecord, Phase, StateError, Store, Workspace};
use zygo_workspace::up;

use super::auto_tmux::{self, Adopted};
use super::client::{agy, claude_code, opencode, shim_for};
use super::member::{self, MemberCtx};
use super::{cwd_or_exit, op5_exit, print_err, tmux_program, Cmd};

#[derive(clap::Args)]
pub struct WsArgs {
    #[command(subcommand)]
    pub sub: WsCmd,
}

#[derive(clap::Subcommand)]
pub enum WsCmd {
    /// Internal: the snapshot child started by the tmux hooks
    #[command(hide = true)]
    Snapshot {
        #[arg(long = "ws-id")]
        ws_id: String,
        #[arg(long)]
        event: Option<String>,
        #[arg(long)]
        force: bool,
    },
    /// Internal: one pane of a workspace
    #[command(hide = true)]
    Run {
        #[arg(long = "ws-id")]
        ws_id: String,
        #[arg(long)]
        pane: String,
        #[arg(long)]
        shell: bool,
    },
    /// Internal: the pane of an auto-wrapped tmux window: one agent launch, then the window closes or a shell starts
    #[command(hide = true)]
    Wrap {
        #[arg(long = "ws-id")]
        ws_id: Option<String>,
        /// The caller's environment, written by the launch that made the window
        #[arg(long = "env-file")]
        env_file: Option<PathBuf>,
        #[arg(last = true)]
        argv: Vec<String>,
    },
    /// Delete a workspace that is not up: its state, its results and its mail sync worktree
    Forget {
        name: String,
        /// Answer yes to the question about unsent mail
        #[arg(long)]
        yes: bool,
    },
    /// Delete one pane of a workspace: its record and its results
    ForgetPane {
        key: String,
        /// Workspace name; default: the workspace of this folder
        #[arg(long)]
        name: Option<String>,
    },
    /// Name one member of a workspace; mail stays in its pane-key folder
    Name {
        key: String,
        name: String,
        /// Workspace name; default: the workspace of this folder
        #[arg(long)]
        workspace: Option<String>,
    },
}

/// The OP5 check first, for every subcommand, then the subcommand.
pub fn dispatch(args: WsArgs) -> i32 {
    if let Some(code) = op5_exit() {
        return code;
    }
    // Before `Paths::from_env`: the paths are those of the caller, not of the tmux server.
    if let WsCmd::Wrap { env_file: Some(file), ws_id, .. } = &args.sub {
        match auto_tmux::adopt_env(file) {
            Adopted::Ready => {}
            // The launch that made this window gave up.
            Adopted::Cancelled => {
                close_window(&Paths::from_env(), None, None);
                return 0;
            }
            // Its launcher is gone (auto-tmux M7): the window ends and the workspace is set right. The paths are those
            // of the tmux server, which the launcher gave its environment.
            Adopted::Missing => {
                print_err("zygo: the launch of this window was not completed\n");
                auto_tmux::discard_env(file);
                close_window(&Paths::from_env(), ws_id.as_deref().filter(|id| valid_ws_id(id)), None);
                return 0;
            }
        }
    }
    let paths = Paths::from_env();
    match args.sub {
        // S§7.6: the question goes to stderr through its own handle (the std stderr lock is reentrant).
        WsCmd::Forget { name, yes } => forget_cmd(
            &paths,
            &tmux_program(),
            std::env::var_os("TMUX").as_deref(),
            &name,
            yes,
            &mut std::io::stdin().lock(),
            &mut std::io::stderr(),
            &mut std::io::stdout().lock(),
            &mut std::io::stderr().lock(),
        ),
        WsCmd::ForgetPane { key, name } => {
            // D10: the folder names the workspace only when there is no `--name`; `forget_pane` does not read `cwd`
            // when it has a name, so a folder that cannot be read does not fail that form.
            let cwd = if name.is_some() {
                std::path::PathBuf::new()
            } else {
                match cwd_or_exit() {
                    Ok(d) => d,
                    Err(code) => return code,
                }
            };
            admin::forget_pane(&paths, &tmux_program(), name.as_deref(), &cwd, &key, &mut std::io::stdout().lock(), &mut std::io::stderr().lock())
        }
        WsCmd::Name { key, name, workspace } => {
            let cwd = if workspace.is_some() {
                std::path::PathBuf::new()
            } else {
                match cwd_or_exit() {
                    Ok(d) => d,
                    Err(code) => return code,
                }
            };
            admin::rename_member(
                &paths,
                &tmux_program(),
                workspace.as_deref(),
                &cwd,
                &key,
                &name,
                &mut std::io::stdout().lock(),
                &mut std::io::stderr().lock(),
            )
        }
        WsCmd::Snapshot { ws_id, event, force } => {
            snapshot_cmd(&paths, &ws_id, event.as_deref(), force);
            0
        }
        WsCmd::Run { ws_id, pane, shell } => run_cmd(&paths, &ws_id, &pane, shell),
        WsCmd::Wrap { ws_id, env_file, argv } => wrap_cmd(&paths, ws_id.as_deref(), env_file.as_deref(), &argv),
    }
}

/// S§7.6 (MS-21): `zygo ws forget` with its inputs and writers given (a test seam; `dispatch` calls it). `input` gives
/// the answer to the step 2 question, which goes to `ask`; `out` and `err` are the writers of `admin::forget`.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn forget_cmd(
    paths: &Paths,
    tmux: &Path,
    tmux_env: Option<&OsStr>,
    name: &str,
    yes: bool,
    input: &mut dyn BufRead,
    ask: &mut dyn Write,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    // S§7.6 steps 2 and 4 (FX-28): the count that the operator saw, checked again under `mail/lock`.
    let counted = Cell::new((0, 0));
    let mut before = |ws: &Workspace| forget_mail(paths, ws, yes, input, ask, &counted);
    let mut before_rename = |ws: &Workspace| forget_recount(paths, ws, counted.get());
    admin::forget(paths, tmux, tmux_env, name, &mut before, &mut before_rename, out, err)
}

/// S§6.3 Remove (MS-21): the deadline of `git worktree remove`. The worktree has no checkout (S§6.3 Make), so the
/// removal deletes its `.git` file, its index and git's entry; the same 10 s as the S§8.2 probe.
const WORKTREE_REMOVE_BOUND: Duration = Duration::from_secs(10);

/// S§7.6 step 2: the question of `zygo ws forget`: `n` messages in `mail/outbox/` and `r` in `mail/outbox/refused/`
/// (review F5).
pub(crate) fn forget_prompt(n: usize, r: usize) -> String {
    format!("zygo: {n} unsent messages and {r} refused messages will be deleted. Forget the workspace? [y/N]")
}

/// S§7.6 steps 2 and 4: the count of `mail/outbox/` and `mail/outbox/refused/` of `sp`. A `mail/` that is a link or
/// not a folder is no mail, `(0, 0)`, and it is not followed; a folder that cannot be read is an `Err` with the reason.
fn outbox_counts(sp: &SyncPaths) -> Result<(usize, usize), String> {
    // S§7.6 step 1 (review F3): a `mail/` that is a link or not a folder is no mail, and it is not followed.
    let no_mail = std::fs::symlink_metadata(&sp.mail).is_ok_and(|m| !m.is_dir());
    let unreadable = |e: std::io::Error| format!("the outbox cannot be read: {}", esc(&e.to_string()));
    if no_mail {
        return Ok((0, 0));
    }
    Ok((outbox::count(sp).map_err(unreadable)?, outbox::refused_count(sp).map_err(unreadable)?))
}

/// S§7.6 steps 2-3, S§6.3 Remove (MS-21): the `before_remove` step of `zygo ws forget`, which `admin::forget` runs
/// after its checks with `op.lock` and the sync lock held. It counts the outbox and its refused messages (a folder
/// that cannot be read is an `Err`) and records the count in `counted`, which [`forget_recount`] checks at step 4
/// (FX-28); when either count is not 0 it asks [`forget_prompt`] on `err` (`yes`: the question and ` y (--yes)`), and
/// an answer that is not `y` or `yes`, or the end of input, is `Ok(false)`. Then [`remove_sync_worktree`]; a failed
/// removal is an `Err`. An `Err` is the reason that `admin::forget` prints after `zygo: cannot forget <name>: `.
pub(crate) fn forget_mail(
    paths: &Paths,
    ws: &Workspace,
    yes: bool,
    input: &mut dyn BufRead,
    err: &mut dyn Write,
    counted: &Cell<(usize, usize)>,
) -> Result<bool, String> {
    let sp = SyncPaths::new(paths, &ws.id).map_err(|e| e.to_string())?;
    let (n, r) = outbox_counts(&sp)?;
    counted.set((n, r));
    if n > 0 || r > 0 {
        let prompt = forget_prompt(n, r);
        if yes {
            let _ = writeln!(err, "{prompt} y (--yes)");
        } else {
            let _ = write!(err, "{prompt} ");
            let _ = err.flush();
            if !super::plugins::confirm(input) {
                return Ok(false);
            }
        }
    }
    remove_sync_worktree(&sp, &ws.main_root)?;
    Ok(true)
}

/// S§7.6 step 4 (FX-28): the `before_rename` step of `zygo ws forget`, which `admin::forget` runs with `mail/lock`
/// held exclusive, right before the state rename. It counts `mail/outbox/` and `mail/outbox/refused/` again as
/// [`forget_mail`] does. When either count is higher than `counted` (the count of step 2, which the operator saw),
/// mail came in after that count, and the forget refuses with the new counts; a lower count goes on. Every writer that
/// can raise a count here holds `mail/lock` shared (the remote send), or `mail/sync/lock`, which the forget holds.
pub(crate) fn forget_recount(paths: &Paths, ws: &Workspace, counted: (usize, usize)) -> Result<(), String> {
    let sp = SyncPaths::new(paths, &ws.id).map_err(|e| e.to_string())?;
    let (n, r) = outbox_counts(&sp)?;
    if n > counted.0 || r > counted.1 {
        return Err(format!("the outbox changed after the count: {n} unsent messages and {r} refused messages now; try again"));
    }
    Ok(())
}

/// S§6.3 Remove (MS-21): removes the sync worktree `<cache>/<id>/mail-sync`. No link is followed (review F2): a link
/// at `<cache>/<id>` or at `mail-sync` is removed as a link (`remove_file`) and no git runs, so git never acts on a
/// worktree that the link names. A real `mail-sync` folder gets `git worktree remove --force` when `main_root` is a
/// folder. What git does not remove (no `main_root` folder, git fails or times out, a regular file at `mail-sync`) goes
/// by the filesystem, as the sync's own recovery (`ensure_worktree`, review F4): `remove_dir_all` (it follows no link)
/// or `remove_file`, on that path inside `<cache>/<id>/` only. `<cache>/<id>` and `mail-sync` are read again with
/// `symlink_metadata` right before that removal (review R2-4): git ran for up to 10 s, and a link put at either
/// meanwhile is removed as a link. Only a failed filesystem removal is an `Err`, which names the folder.
fn remove_sync_worktree(sp: &SyncPaths, main_root: &Path) -> Result<(), String> {
    remove_sync_worktree_with(sp, &mut || main_root.is_dir() && remove_worktree(main_root, &sp.worktree, Instant::now() + WORKTREE_REMOVE_BOUND))
}

/// S§6.3 remove: `git worktree remove --force -- <wt>` in `main_root` through the hardened builder and the
/// maintenance overrides of mail sync (S-C4), ended at `deadline`; only that path. `true` when git exited 0.
fn remove_worktree(main_root: &Path, wt: &Path, deadline: Instant) -> bool {
    let Some(wt) = wt.to_str() else { return false };
    let mut c = zygo_plugins::sync::git_command(main_root);
    c.args(["-c", "gc.auto=0", "-c", "maintenance.auto=false", "-c", "fetch.writeCommitGraph=false"]);
    c.args(["worktree", "remove", "--force", "--", wt]);
    zygo_work::repo::run_whole(c, deadline).is_ok_and(|w| w.ok)
}

/// [`remove_sync_worktree`] with the git step `git` (a test seam): `true` when `git worktree remove` ran and exited 0.
fn remove_sync_worktree_with(sp: &SyncPaths, git: &mut dyn FnMut() -> bool) -> Result<(), String> {
    let not_removed = |reason: &str| format!("the mail sync worktree {} was not removed: {}", shown(&sp.worktree), esc(reason));
    let id_dir = sp.worktree.parent().unwrap_or(&sp.worktree);
    let look = || worktree_at(id_dir, &sp.worktree).map_err(|e| not_removed(&e.to_string()));
    if matches!(look()?, At::Folder) && git() && std::fs::symlink_metadata(&sp.worktree).is_err() {
        return Ok(());
    }
    // Review R2-4: look again right before the removal; a link made while git ran is removed as a link.
    let gone = match look()? {
        At::Nothing => Ok(()),
        At::Link(p) => std::fs::remove_file(p),
        At::Folder => std::fs::remove_dir_all(&sp.worktree),
        At::File => std::fs::remove_file(&sp.worktree),
    };
    match gone {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(not_removed(&e.to_string())),
        _ => Ok(()),
    }
}

/// What is at the sync worktree path, read with `symlink_metadata` (no link followed).
enum At<'a> {
    /// No `<cache>/<id>` folder (W§12 removes a file there with the cache), or no `mail-sync`.
    Nothing,
    /// A link at `<cache>/<id>` or at `mail-sync`: this path.
    Link(&'a Path),
    /// A real `mail-sync` folder.
    Folder,
    /// Anything else at `mail-sync` (a regular file).
    File,
}

/// [`At`] for `<cache>/<id>` = `id_dir` and its `mail-sync` = `wt`; an error other than `NotFound` on `wt` is `Err`.
fn worktree_at<'a>(id_dir: &'a Path, wt: &'a Path) -> std::io::Result<At<'a>> {
    match std::fs::symlink_metadata(id_dir) {
        Ok(m) if m.file_type().is_symlink() => return Ok(At::Link(id_dir)),
        Ok(m) if m.is_dir() => {}
        _ => return Ok(At::Nothing),
    }
    match std::fs::symlink_metadata(wt) {
        Ok(m) if m.file_type().is_symlink() => Ok(At::Link(wt)),
        Ok(m) if m.is_dir() => Ok(At::Folder),
        Ok(_) => Ok(At::File),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(At::Nothing),
        Err(e) => Err(e),
    }
}

/// A path for a stderr line, escaped (C6).
fn shown(p: &Path) -> String {
    zygo_core::esc(&p.display().to_string())
}

/// `zygo ws run` (W§8.2): one pane of a workspace. The ids are checked first (AU84, exit 1). A first read of the state
/// then decides only whether the update check runs: a pane whose saved client fails the release gate runs none
/// (K§6.2.7, W§8.2 step 1a). Then the update check (on an installed update `ws run` relaunches itself, D4), the
/// environment cleaning, and the read of step 1, whose record the release gate checks before step 2. Every other path
/// ends in the shell of step 8. For an agent that was spawned, the pane line (WS§6.1) is printed directly before that
/// shell; no other path to the shell prints it.
fn run_cmd(paths: &Paths, ws_id: &str, pane: &str, shell: bool) -> i32 {
    if !valid_ws_id(ws_id) {
        print_err(&format!("zygo: invalid workspace id {}\n", zygo_core::esc(ws_id)));
        return 1;
    }
    if !valid_pane_key(pane) {
        print_err(&format!("zygo: invalid pane key {}\n", zygo_core::esc(pane)));
        return 1;
    }
    // K§6.2.7, W§8.2 step 1a: a pane whose saved client fails the release gate runs no update check. This read refuses
    // nothing; the gate on the record that step 1 reads below refuses.
    let skip_update =
        !shell && below_bar_at_start(&Store::open(paths, ws_id), pane, &Env(zygo_workspace::env::cleaned(std::env::vars_os().collect())));
    // The update check (auto-update design; W§8.2 step 1a), before the environment cleaning (AU64), so it sees
    // `ZYGO_WORKSPACE`. A relaunched `ws run` (`ZYGO_RELAUNCHED` set) does not check again, also when the cache was
    // not written. The binary path is read first: after an install, `/proc/self/exe` names a deleted file. When the
    // relaunch fails, `ws run` continues as a normal `ws run`, so the member starts and its record is not left
    // `running` without a launcher.
    let exe = std::env::current_exe().and_then(std::fs::canonicalize);
    // The zygo binary of every launch in this `ws run` (M5 round 3): the path read before the check, so hook commands
    // never name the deleted file after an install. Only when that read failed, the path of `current_exe`.
    let zygo = member::zygo_binary(&exe);
    // D9 (feature `test-hooks` only): the hold point after the first read and before the update check.
    member::gate("update");
    // No agent arguments, so no client is in print mode: the default client stands for all.
    if !skip_update
        && std::env::var_os(zygo_workspace::env::RELAUNCHED).is_none()
        && super::start_check(zygo_core::Agent::DEFAULT.spec(), &[]) == Some(0)
    {
        let args: Vec<OsString> = std::env::args_os().skip(1).collect();
        let e = match &exe {
            Ok(p) => relaunch(p, &args),
            Err(e) => std::io::Error::new(e.kind(), e.to_string()),
        };
        print_err(&format!("zygo: cannot relaunch zygo ws run: {}\n", zygo_core::esc(&e.to_string())));
    }
    // AU64: the environment of the pane; the process environment itself is not changed.
    let env = zygo_workspace::env::cleaned(std::env::vars_os().collect());
    let here = || std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let store = Store::open(paths, ws_id);
    let ws = match store.read() {
        Ok(Some(ws)) => ws,
        Ok(None) => {
            print_err(&format!("zygo: no workspace with id {ws_id}\n"));
            return exec_shell(env, Some(ws_id), &here());
        }
        Err(e) => {
            print_err(&format!("zygo: {}\n", zygo_core::esc(&e.to_string())));
            return exec_shell(env, Some(ws_id), &here());
        }
    };
    let main_root = ws.main_root.clone();
    let Some(entry) = ws.panes.iter().find(|p| p.key == pane) else {
        print_err(&format!("zygo: pane {pane} is not in the workspace layout\n"));
        let _ = std::env::set_current_dir(&main_root);
        return exec_shell(env, Some(ws_id), &main_root);
    };
    let cwd = entry.cwd.clone();
    let rec = ws.members.get(pane).cloned();
    if cwd.is_dir() {
        // AU55: the process cwd is the pane folder.
        let _ = std::env::set_current_dir(&cwd);
    } else {
        let _ = std::env::set_current_dir(&main_root);
        let resumable = if shell { None } else { rec.as_ref().and_then(|r| r.agent_session.as_deref().map(|id| (r, id))) };
        match resumable {
            // AU61: zygo does not resume the conversation in another folder. The command names each path and the id
            // as one shell word; the text before it escapes them (C6).
            Some((r, id)) => {
                let cmd = member::resume_command(r, id, r.config_dir.as_deref());
                print_err(&format!(
                    "zygo: {} is gone; agent session {} not resumed; to resume it: cd {} && {cmd}\n",
                    shown(&cwd),
                    zygo_core::esc(id),
                    member::quoted(&cwd),
                ));
            }
            None => print_err(&format!("zygo: {} is gone\n", shown(&cwd))),
        }
        return exec_shell(env, Some(ws_id), &main_root);
    }
    if shell {
        return exec_shell(env, Some(ws_id), &cwd);
    }
    let Some(rec) = rec else {
        print_err(&format!("zygo: pane {pane} has no member record; started a shell\n"));
        return exec_shell(env, Some(ws_id), &cwd);
    };
    // K§6.2.7, K§6.8 flow 1: the release gate of the record that this `ws run` launches (the read of step 1, after step
    // 1a), before step 2: the launch options, the program folder of a resume and every write. A refusal takes the `ws
    // run` failure path: the K§6.2.7 line, the step 7 line (exit 2), then the shell of step 8.
    if let Err(line) = launch_gate(rec.launch.kind.spec(), &Env(env.clone())) {
        print_err(&refused_text(&rec, &line));
        return exec_shell(env, Some(ws_id), &cwd);
    }
    // WS§6.1, W§8.2 step 8: the pane line, after the exit lines of step 7 and directly before the shell.
    if let Some(line) = launch_member(paths, store, ws_id, pane, &rec, &env, &cwd, &zygo, &ws) {
        print_err(&format!("{line}\n"));
    }
    exec_shell(env, Some(ws_id), &cwd)
}

/// The pane option of an auto-wrapped window whose agent ended cleanly: the pane closes and holds no workspace up.
const CLOSING_OPTION: &str = "@zygo-closing";

/// A clean exit (auto-tmux design §4.4): the agent ran and ended with code 0, no signal ended it, and the launcher got
/// no hangup or term signal.
pub fn is_clean_exit(outcome: &LaunchOutcome) -> bool {
    outcome.spawned && outcome.code == 0 && !outcome.received && outcome.signal.is_none()
}

/// `zygo ws wrap [--ws-id <id>] -- <verb> [args...]` (auto-tmux design §4.4, §4.5): runs `zygo <verb> [args...]` in
/// this process. After a clean exit the process ends, so the tmux window closes. After each other end it becomes
/// `$SHELL` in the caller's folder, so the lines of the launch stay on the screen. `ws_id` is the workspace of the
/// launch and of the shell; a launch outside a repository has none.
fn wrap_cmd(paths: &Paths, ws_id: Option<&str>, env_file: Option<&Path>, argv: &[String]) -> i32 {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let shell = |ws_id: Option<&str>| exec_shell(zygo_workspace::env::cleaned(std::env::vars_os().collect()), ws_id, &cwd);
    let valid = ws_id.filter(|id| valid_ws_id(id));
    // SAFETY: `ws` runs before any thread starts, so no other thread reads the environment.
    unsafe {
        match valid {
            Some(id) => std::env::set_var("ZYGO_WORKSPACE", id),
            None => std::env::remove_var("ZYGO_WORKSPACE"),
        }
    }
    if let Some(bad) = ws_id.filter(|_| valid.is_none()) {
        print_err(&format!("zygo: invalid workspace id {}\n", zygo_core::esc(bad)));
        return shell(None);
    }
    let (outcome, lines) =
        if env_file.is_some() { zygo_launch::launcher::capture_exit_lines(|| inner_launch(argv)) } else { (inner_launch(argv), Vec::new()) };
    match outcome {
        Some(o) if is_clean_exit(&o) => {
            close_window(paths, valid, env_file.map(|file| (file, lines.as_slice())));
            0
        }
        _ => {
            for line in lines {
                print_err(&format!("{line}\n"));
            }
            shell(valid)
        }
    }
}

/// `zygo <argv>` for a client verb, with the steps that `cmd::run` takes for it. `None` when no agent launch ran: the
/// arguments, the gate, the update check or a check of the verb ended it, after its own lines.
fn inner_launch(argv: &[String]) -> Option<LaunchOutcome> {
    let verb = argv.first().map_or("", String::as_str);
    if !Agent::ALL.iter().any(|a| a.spec().verb == verb) {
        print_err(&format!("zygo: ws wrap runs claude, agy or opencode, not {}\n", zygo_core::esc(verb)));
        return None;
    }
    let words = std::iter::once("zygo").chain(argv.iter().map(String::as_str));
    let command = match super::cli_command().try_get_matches_from(words).and_then(|m| super::Cli::from_arg_matches(&m)) {
        Ok(cli) => cli.command,
        Err(e) => {
            let _ = e.print();
            return None;
        }
    };
    if super::verb_gate(&command).is_some() {
        return None;
    }
    super::command_sweeps();
    super::migrate_state();
    match &command {
        Cmd::Claude(l) if super::start_check(claude_code::this_client().spec(), &l.rest).is_none() => claude_code::run(l),
        Cmd::Opencode(a) if super::start_check(opencode::this_client().spec(), &a.rest).is_none() => opencode::run(a),
        Cmd::Agy(a) if super::start_check(agy::this_client().spec(), &a.rest).is_none() => agy::run(a),
        _ => return None,
    };
    member::take_launch_outcome()
}

/// The end of an auto-wrapped pane after a clean exit: the workspace goes `down` when this was its last pane, the
/// window closes with this process whatever `remain-on-exit` says, and each grouped view that shows the window ends, so
/// its terminal returns to its shell instead of another window. Outside tmux there is nothing to do.
fn close_window(paths: &Paths, ws_id: Option<&str>, summary: Option<(&Path, &[String])>) {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    let (Some(tmux_env), Some(pane_var)) = (var("TMUX"), var("TMUX_PANE")) else { return };
    let Some(pane) = member::pane_id(&pane_var) else { return };
    let tmux = tmux_program();
    let Some(sock) = up::server(&tmux, None, Some(&tmux_env)).socket().map(Path::to_path_buf) else { return };
    // AU54, AU62: the socket of `$TMUX` before its first use.
    if mux::check_path(&sock).is_err() || up::socket_is_private(&sock, false).is_err() {
        return;
    }
    let mux = mux::open(tmux, Some(sock.clone()));
    if let Some(id) = ws_id {
        down_when_last(&Store::open(paths, id), &mux, &sock, id, pane);
    }
    if let Err(e) = mux.set_window_option(pane, "remain-on-exit", "off") {
        print_err(&format!("zygo: tmux: {}\n", zygo_core::esc(&e.to_string())));
    }
    if let Some((file, lines)) = summary {
        if mux.display(pane, "#{window_panes}").ok().as_deref() == Some("1") {
            if let Ok(window) = mux.display(pane, "#{window_id}") {
                auto_tmux::publish_exit(file, &window, lines);
            }
        }
    }
    close_views(&mux, pane);
}

/// Sets the workspace `down` when it is `up` and no other pane is left in its session. The pane is marked as closing
/// before the panes are listed, so of two panes that close at one time the later one sees the mark of the other. The
/// list is read under the state lock.
pub(crate) fn down_when_last(store: &Store, mux: &dyn Multiplexer, sock: &Path, id: &str, pane: &str) {
    if mux.set_pane_option(pane, CLOSING_OPTION, "1").is_err() {
        return;
    }
    let result = store.update_existing(OP_WAIT, &mut |ws| {
        let stays = ws.phase != Phase::Up
            || ws.tmux_socket.as_deref() != Some(sock)
            || mux.show_session_option(&ws.tmux_session, "@zygo-ws")?.as_deref() != Some(id);
        anyhow::ensure!(!stays, "unchanged");
        let mut own = false;
        for line in mux.list_panes(&ws.tmux_session)? {
            let other = mux::parse_pane_line(&line)?.1.id;
            if other == pane {
                own = true;
                continue;
            }
            // A pane that is gone since the list holds nothing up.
            match mux.show_pane_option(&other, CLOSING_OPTION) {
                Ok(Some(_)) => {}
                Err(e) if e.is_gone() => {}
                Ok(None) => anyhow::bail!("unchanged"),
                Err(e) => return Err(e.into()),
            }
        }
        anyhow::ensure!(own, "unchanged");
        ws.phase = Phase::Down;
        ws.phase_since = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        // No saved pane is left open, so `up` must not make empty shells of them: it restores the aside set, and with
        // none it builds the loadout.
        ws.windows.clear();
        ws.panes.clear();
        ws.snapshot_seq += 1;
        Ok(())
    });
    match result {
        Ok(_) | Err(StateError::Refused(_)) => {}
        Err(e) => print_err(&format!("zygo: could not set the workspace down: {}\n", zygo_core::esc(&e.to_string()))),
    }
}

/// Ends each grouped view (`zygo-view-*`) of the session of `pane` whose current window is the window of `pane`, when
/// that window has no other pane.
fn close_views(mux: &dyn Multiplexer, pane: &str) {
    let show = |target: &str, format: &str| mux.display(target, format).ok();
    if show(pane, "#{window_panes}").as_deref() != Some("1") {
        return;
    }
    let (Some(window), Some(answer)) = (show(pane, "#{window_id}"), show(pane, member::SESSION_FORMAT)) else { return };
    let Some(base) = member::base_session(&answer) else { return };
    for view in mux.group_views(base).unwrap_or_default() {
        if view.starts_with("zygo-view-") && show(&format!("={view}:"), "#{window_id}").as_deref() == Some(window.as_str()) {
            // A view that is gone needs no kill; a failed kill leaves its terminal on another window.
            let _ = mux.kill_session(&view);
        }
    }
}

/// K§6.2.7, W§8.2 step 1a: true when the member record of `pane` in `store` is a client that fails the release gate
/// (`zygo_launch::gate::launch_gate` with `env`). `ws run` then runs no update check. It refuses nothing; a state that
/// cannot be read, a missing state and a pane with no record are `false`.
fn below_bar_at_start(store: &Store, pane: &str, env: &Env) -> bool {
    match store.read() {
        Ok(Some(ws)) => ws.members.get(pane).is_some_and(|rec| launch_gate(rec.launch.kind.spec(), env).is_err()),
        Ok(None) | Err(_) => false,
    }
}

/// K§6.2.7, W§8.2 step 7: the stderr text of a `ws run` launch of `rec` that the release gate refused with `line`:
/// `line`, then `member::not_started_line(rec.launch.kind, 2)`, each with its newline.
fn refused_text(rec: &MemberRecord, line: &str) -> String {
    format!("{line}\n{}\n", member::not_started_line(rec.launch.kind, 2))
}

/// W§8.2 steps 2-7: the saved launch of `rec` (AU45, AU32), the resume of its agent session (W§8.3, AU3, AU61, D8),
/// the resume note inputs (W§9.4), then the member wrapper. `zygo` is the binary that the hooks and the plugin run.
/// `ws` is the state that `run_cmd` read. The result is the pane line of WS§6.1, or `None` when there is none.
#[allow(clippy::too_many_arguments)]
fn launch_member(
    paths: &Paths,
    store: Store,
    ws_id: &str,
    pane: &str,
    rec: &MemberRecord,
    env: &[(OsString, OsString)],
    cwd: &Path,
    zygo: &Path,
    ws: &Workspace,
) -> Option<String> {
    let kind = rec.launch.kind;
    let resumed = if zygo_workspace::args::has_session_arg(kind, &rec.launch.args) { None } else { rec.agent_session.clone() };
    let built = member_launch_opts(rec, resumed.is_some(), Env(env.to_vec()), cwd.to_path_buf(), paths.clone());
    let mut opts = match built {
        Ok(o) => o,
        Err(text) => {
            print_err(&format!("{text}\n"));
            return None;
        }
    };
    let mut adapter = adapter_for(kind, zygo.to_path_buf());
    if resumed.is_some() {
        let mut r = ResumeCtx { env: &mut opts.env, cwd, config_dir: rec.config_dir.as_deref(), program: rec.program.as_deref() };
        match adapter.prepare_resume(&mut r) {
            Resumed::Keep => {}
            Resumed::Adapter(a) => adapter = a,
            Resumed::ProgramFolder(saved) => {
                member::gate("program");
                match program_folder_on_path(&mut opts.env, paths, ws_id, pane, kind.spec().program, &saved) {
                    Ok(()) => {
                        // W§12 (M2 review round 3 finding 4): a `ws forget` or `ws forget-pane` that ran after the
                        // read of step 1 may have removed the cache before the folder was made. The state is read
                        // again; when the state or the record is gone, the folder made here goes, and `ws run` ends
                        // as at step 1, with the shell and no launch.
                        if let Some((line, state_gone)) = forgotten(&store, ws_id, pane) {
                            remove_program_folder(paths, ws_id, pane, kind.spec().program, state_gone);
                            print_err(&line);
                            return None;
                        }
                    }
                    Err(e) => print_err(&format!("zygo: {}\n", zygo_core::esc(&e.to_string()))),
                }
            }
        }
    }
    opts.agent_session = resumed.clone().map(AgentSession::Resume);
    if resumed.is_some() {
        opts.transport_override =
            rec.overrides.as_ref().and_then(|v| serde_json::from_value::<zygo_core::overrides::Overrides>(v.clone()).ok()).and_then(|o| o.transport);
    }
    opts.resume_note = resume_note(rec, resumed.as_deref());
    // D1: `ws run` writes only a record that exists (no hand join).
    // M§9a, AU84: the record's member name when it passes the grammar.
    let name = rec.valid_name().map(String::from);
    let ctx = MemberCtx { ws_id: ws_id.to_string(), pane: pane.to_string(), store, launch: rec.launch.clone(), hand: None, name };
    let (_, exit) = member::run_classified(adapter.as_ref(), opts, &ctx);
    member::pane_line(kind, ctx.hand.as_ref(), exit, &ws.name, &ws.tmux_session)
}

/// W§12: the line of step 1 when the state of `ws_id` is gone (with `true`) or has no record for `pane`; `None` when
/// both are there or the state cannot be read (that is no forget; the callback reports it, W§8.2 step 4).
fn forgotten(store: &Store, ws_id: &str, pane: &str) -> Option<(String, bool)> {
    match store.read() {
        Ok(None) => Some((format!("zygo: no workspace with id {ws_id}\n"), true)),
        Ok(Some(ws)) if !ws.members.contains_key(pane) => Some((format!("zygo: pane {pane} has no member record; started a shell\n"), false)),
        Ok(Some(_)) | Err(_) => None,
    }
}

/// W§12: removes the program folder of `pane` that this `ws run` made: the link named for the client's program
/// (`program`), then the folder; when the state is gone, also `program` and `<ws_id>` when they are empty (they were
/// made for it). A link is removed as a link and never followed; an error other than a missing entry is one line.
fn remove_program_folder(paths: &Paths, ws_id: &str, pane: &str, program: &str, state_gone: bool) {
    let top = paths.workspace_cache_dir().join(ws_id);
    let dir = top.join("program").join(pane);
    let report = |p: &Path, r: std::io::Result<()>| match r {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => print_err(&format!("zygo: {}: {}\n", shown(p), zygo_core::esc(&e.to_string()))),
        _ => {}
    };
    report(&dir.join(program), std::fs::remove_file(dir.join(program)));
    report(&dir, std::fs::remove_dir(&dir));
    if state_gone {
        let _ = std::fs::remove_dir(top.join("program"));
        let _ = std::fs::remove_dir(&top);
    }
}

/// D8 (OpenCode): the program folder of `saved`, its link named for the client's program, at the end of the launch
/// `PATH`.
#[cfg(unix)]
fn program_folder_on_path(env: &mut Env, paths: &Paths, ws_id: &str, pane: &str, program: &str, saved: &Path) -> std::io::Result<()> {
    let dir = program_folder(paths, ws_id, pane, program, saved)?;
    let old = env.get("PATH").map(OsStr::to_os_string).unwrap_or_default();
    let joined = std::env::join_paths(std::env::split_paths(&old).chain([dir])).map_err(std::io::Error::other)?;
    env.0.retain(|(k, _)| k != OsStr::new("PATH"));
    env.0.push(("PATH".into(), joined));
    Ok(())
}

/// D11: the program folder is unix only.
#[cfg(not(unix))]
fn program_folder_on_path(_env: &mut Env, _paths: &Paths, _ws_id: &str, _pane: &str, _program: &str, _saved: &Path) -> std::io::Result<()> {
    Err(std::io::Error::other("needs unix"))
}

/// W§8.2 step 8: the default handling of SIGHUP, SIGTERM, SIGINT and SIGQUIT (AU88, D13), then `exec` of `$SHELL`
/// from `env` (else `/bin/sh`) in `cwd` with `env` and, with a workspace, `ZYGO_WORKSPACE` (AU15, AU93; no `ZYGO_PANE`). Returns only
/// when the `exec` fails: one line and exit 1.
#[cfg(unix)]
fn exec_shell(env: Vec<(OsString, OsString)>, ws_id: Option<&str>, cwd: &Path) -> i32 {
    use std::os::unix::process::CommandExt;
    for s in [libc::SIGHUP, libc::SIGTERM, libc::SIGINT, libc::SIGQUIT] {
        // SAFETY: `signal` with `SIG_DFL` changes only this process's disposition of `s`.
        unsafe {
            libc::signal(s, libc::SIG_DFL);
        }
    }
    let shell = env
        .iter()
        .find(|(k, _)| k == OsStr::new("SHELL"))
        .map(|(_, v)| v.clone())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| OsString::from("/bin/sh"));
    let mut command = std::process::Command::new(&shell);
    command.env_clear().envs(env).current_dir(cwd);
    if let Some(id) = ws_id {
        command.env("ZYGO_WORKSPACE", id);
    }
    let e = command.exec();
    print_err(&format!("zygo: cannot start the shell {}: {}\n", shown(Path::new(&shell)), zygo_core::esc(&e.to_string())));
    1
}

/// Not reached: OP5 ends every workspace verb on Windows first.
#[cfg(not(unix))]
fn exec_shell(_env: Vec<(OsString, OsString)>, _ws_id: Option<&str>, _cwd: &Path) -> i32 {
    2
}

/// D4: `exec` of the updated binary `exe` with the `ws run` arguments `args`, the uncleaned environment and
/// `ZYGO_RELAUNCHED=1` (W§8.2 step 1a). Returns only when the `exec` fails.
#[cfg(unix)]
fn relaunch(exe: &Path, args: &[OsString]) -> std::io::Error {
    use std::os::unix::process::CommandExt;
    std::process::Command::new(relaunch_target(exe)).args(args).env(zygo_workspace::env::RELAUNCHED, "1").exec()
}

/// The test seam (feature `test-hooks` only, as the member gate of D9): with `ZYGO_TEST_RELAUNCH_FAIL` set, the
/// relaunch executes a path that does not exist, so a test sees the `exec` failure.
#[cfg(all(unix, feature = "test-hooks"))]
fn relaunch_target(exe: &Path) -> PathBuf {
    if std::env::var_os("ZYGO_TEST_RELAUNCH_FAIL").is_some() {
        return PathBuf::from("/nonexistent/zygo-test-relaunch");
    }
    exe.to_path_buf()
}

/// A build without `test-hooks` has no seam.
#[cfg(all(unix, not(feature = "test-hooks")))]
fn relaunch_target(exe: &Path) -> PathBuf {
    exe.to_path_buf()
}

/// Not reached: OP5 ends every workspace verb on Windows first.
#[cfg(not(unix))]
fn relaunch(_exe: &Path, _args: &[OsString]) -> std::io::Error {
    std::io::ErrorKind::Unsupported.into()
}

/// The whole snapshot body runs through `snapshot_child` (H1 D15), so a body that fails queues `snapshot.pending`
/// again. An invalid id (AU84) and an error are one stderr line each; the exit code is always 0.
fn snapshot_cmd(paths: &Paths, ws_id: &str, event: Option<&str>, force: bool) {
    let mut outcome = None;
    let r = snapshot_child(paths, ws_id, force, &mut || {
        let socket = match Store::open(paths, ws_id).read() {
            Ok(Some(ws)) => ws.tmux_socket,
            _ => None,
        };
        let wait = if force { OP_WAIT } else { HOOK_WAIT };
        outcome = Some(snapshot::run(paths, &mux::open(tmux_program(), socket), ws_id, event, force, wait)?);
        Ok(())
    });
    match r {
        Ok(()) => {
            if matches!(outcome, Some(SnapshotOutcome::Skipped(SkipReason::InvalidId))) {
                print_err(&format!("zygo: invalid workspace id {}\n", zygo_core::esc(ws_id)));
            }
        }
        Err(e) => print_err(&format!("zygo: {}\n", zygo_core::esc(&e.to_string()))),
    }
}

/// The compaction window of a member launch (AU32): the override `set <w>` gives `w`, `cleared` gives none, no
/// override gives the saved `--compact`.
pub(crate) fn effective_compact(rec: &MemberRecord) -> Option<String> {
    match &rec.compact {
        Some(CompactOverride::Set(w)) => Some(w.clone()),
        Some(CompactOverride::Cleared) => None,
        None => rec.launch.compact.clone(),
    }
}

/// A stored `zygo compact on` (`CompactOverride::Cleared`): the launch uses native compaction and no config layer
/// (profile or `[user] compact`) sets a window. This is not `off`, which disables compaction.
pub(crate) fn compact_cleared(rec: &MemberRecord) -> bool {
    matches!(rec.compact, Some(CompactOverride::Cleared))
}

/// The resume note inputs of a member launch (W§8.2 step 4, W§9.4, AU72): none unless `note_pending`; bound to the
/// agent session that the launch resumes, none for a fresh start.
pub(crate) fn resume_note(rec: &MemberRecord, resumed: Option<&str>) -> Option<ResumeNote> {
    if !rec.note_pending {
        return None;
    }
    Some(ResumeNote {
        clean_stop: rec.clean_stop,
        interrupted: rec
            .interrupted
            .iter()
            .map(|s| SubagentRef { agent_id: s.agent_id.clone(), agent_type: s.agent_type.clone(), ..Default::default() })
            .collect(),
        closed_units: rec.closed_units.clone(),
        agent_session: resumed.map(String::from),
        ..Default::default()
    })
}

/// W§8.2 step 2: the launch options of the saved launch of `rec`, as `ws run` and a restore build them: the
/// `member_launch_opts` of the client's row of the shim table (`client::shim_for`, K§6.1.1). `resumed`: the launch
/// resumes the member's agent session.
pub fn member_launch_opts(rec: &MemberRecord, resumed: bool, env: Env, cwd: PathBuf, paths: Paths) -> Result<LaunchOpts, String> {
    (shim_for(rec.launch.kind).member_launch_opts)(rec, resumed, env, cwd, paths)
}

/// AU61 (D8, OpenCode): the folder `<workspace cache>/<ws_id>/program/<pane>` that holds only the link named for the
/// client's program (`program`) to `saved`; an old entry of that name is replaced. `admin::pane_cache_create` makes or
/// opens each part with mode 0700 and follows no link (the rule of `ws forget-pane`); a refusal makes and deletes
/// nothing.
#[cfg(unix)]
pub(crate) fn program_folder(paths: &Paths, ws_id: &str, pane: &str, program: &str, saved: &Path) -> std::io::Result<PathBuf> {
    let dir = admin::pane_cache_create(paths, ws_id, "program", pane).map_err(std::io::Error::other)?;
    let link = dir.join(program);
    match std::fs::remove_file(&link) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    std::os::unix::fs::symlink(saved, &link)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::super::client::claude_code::launch_of;
    use super::super::client::opencode::launch_open_code_of;
    use super::*;
    use std::ffi::{OsStr, OsString};
    use std::path::{Path, PathBuf};
    use zygo_core::Agent;
    use zygo_launch::client::{claude_code::saved_config_dir, saved_program};
    use zygo_launch::env::Env;
    use zygo_workspace::state::{CompactOverride, MemberRecord, Subagent};

    fn paths() -> Paths {
        let p = |s: &str| PathBuf::from(s);
        Paths {
            config_file: p("c"),
            cache_dir: p("k"),
            data_dir: p("d"),
            sessions_dir: p("s"),
            marketplaces_dir: p("m"),
            plugin_store: p("ps"),
            approvals_file: p("a"),
            usage_db: p("u"),
        }
    }

    #[test]
    fn effective_compact_has_three_states() {
        // AU32
        let mut r = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
        r.launch.compact = Some("600000".into());
        assert_eq!(effective_compact(&r).as_deref(), Some("600000"));
        r.compact = Some(CompactOverride::Set("300000".into()));
        assert_eq!(effective_compact(&r).as_deref(), Some("300000"));
        r.compact = Some(CompactOverride::Cleared);
        assert_eq!(effective_compact(&r), None);
    }

    #[test]
    fn the_compact_argument_of_the_m4_values() {
        // AU32, AU105: the values M4 stores (M4.md:1129-1131)
        use zygo_proxy::client::WindowArg;
        for (o, want) in [
            (Some(CompactOverride::Set("off".into())), Some(WindowArg::Off)),
            (Some(CompactOverride::Set("600000".into())), Some(WindowArg::Tokens(600_000))),
            (Some(CompactOverride::Cleared), None),
        ] {
            let mut r = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
            r.launch.compact = Some("300000".into());
            r.compact = o.clone();
            let c = super::super::client::claude_code::launch_opts(&launch_of(&r, false), Env::default(), PathBuf::from("w"), paths()).unwrap();
            assert_eq!(c.compact, want, "{o:?}");
            let c = super::super::client::opencode::launch_opts(&launch_open_code_of(&r), Env::default(), PathBuf::from("w"), paths()).unwrap();
            assert_eq!(c.compact, want, "{o:?}");
        }
    }

    #[test]
    fn resume_note_only_with_note_pending_and_bound_to_the_resume_id() {
        // W§9.4, AU72, H1 seam a
        let mut r = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
        assert_eq!(resume_note(&r, Some("abc")), None);
        r.note_pending = true;
        r.clean_stop = true;
        r.closed_units = vec!["u1".into()];
        r.interrupted = vec![Subagent { agent_id: "a1".into(), agent_type: "t1".into(), ..Default::default() }];
        let n = resume_note(&r, Some("abc")).unwrap();
        assert_eq!((n.clean_stop, n.closed_units.clone(), n.agent_session.as_deref()), (true, vec!["u1".to_string()], Some("abc")));
        assert_eq!((n.interrupted[0].agent_id.as_str(), n.interrupted[0].agent_type.as_str()), ("a1", "t1"));
        assert_eq!(resume_note(&r, None).unwrap().agent_session, None);
    }

    #[test]
    fn launch_of_maps_the_saved_fields() {
        // AU45, D8
        let mut r = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
        r.launch.profile = Some("p".into());
        r.launch.pool = true;
        r.launch.server = Some("https://s.invalid".into());
        r.launch.compact = Some("600000".into());
        r.launch.yolo = true;
        r.launch.config_dir = Some("/c".into());
        r.launch.args = vec!["--model".into(), "lead".into()];
        let l = launch_of(&r, false);
        assert_eq!(
            (l.profile.as_deref(), l.pool_member, l.server.as_deref(), l.compact.as_deref(), l.yolo, l.config_dir.as_deref()),
            (Some("p"), true, Some("https://s.invalid"), Some("600000"), true, Some("/c"))
        );
        assert_eq!(l.rest, ["--model", "lead"]);
        assert_eq!(launch_of(&r, true).config_dir, None);
        let o = launch_open_code_of(&r);
        assert_eq!(
            (o.profile.as_deref(), o.server.as_deref(), o.compact.as_deref(), o.yolo, o.rest.clone()),
            (Some("p"), Some("https://s.invalid"), Some("600000"), true, vec!["--model".to_string(), "lead".to_string()])
        );
    }

    #[cfg(unix)]
    #[test]
    fn saved_config_dir_replaces_or_removes_the_variable() {
        // AU61, PW16 (Claude Code members only, D8)
        let mut e = Env(vec![("CLAUDE_CONFIG_DIR".into(), "/other".into()), ("PATH".into(), "/bin".into())]);
        saved_config_dir(&mut e, None);
        assert_eq!((e.get("CLAUDE_CONFIG_DIR"), e.get("PATH")), (None, Some(OsStr::new("/bin"))));
        saved_config_dir(&mut e, Some(Path::new("/saved")));
        assert_eq!(e.get("CLAUDE_CONFIG_DIR"), Some(OsStr::new("/saved")));
        assert_eq!(e.0.iter().filter(|(k, _)| k == "CLAUDE_CONFIG_DIR").count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn saved_program_only_when_path_has_none() {
        // AU61, D8
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let exe = |d: &str| -> PathBuf {
            let dir = t.path().join(d);
            std::fs::create_dir_all(&dir).unwrap();
            let p = dir.join("claude");
            std::fs::write(&p, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let (on_path, saved) = (exe("bin"), exe("saved"));
        let empty = t.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        let e = Env(vec![("PATH".into(), on_path.parent().unwrap().into())]);
        assert_eq!(saved_program(&e, "claude", Some(&saved), t.path()), None);
        let e = Env(vec![("PATH".into(), empty.clone().into())]);
        assert_eq!(saved_program(&e, "claude", Some(&saved), t.path()), Some(saved.clone()));
        assert_eq!(saved_program(&e, "claude", Some(&t.path().join("gone/claude")), t.path()), None);
        assert_eq!(saved_program(&e, "claude", None, t.path()), None);
    }

    #[cfg(unix)]
    #[test]
    fn program_folder_holds_only_the_link() {
        // AU61, D8 (OpenCode)
        let t = tempfile::tempdir().unwrap();
        let saved = t.path().join("saved/opencode");
        std::fs::create_dir_all(saved.parent().unwrap()).unwrap();
        std::fs::write(&saved, "").unwrap();
        let mut p = paths();
        p.cache_dir = t.path().join("cache");
        let dir = program_folder(&p, "0123456789abcdef", "kaaaaaaaa", "opencode".parse::<Agent>().unwrap().spec().program, &saved).unwrap();
        assert_eq!(dir, p.workspace_cache_dir().join("0123456789abcdef/program/kaaaaaaaa"));
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, [OsString::from("opencode")]);
        assert_eq!(std::fs::read_link(dir.join("opencode")).unwrap(), saved);
        assert_eq!(program_folder(&p, "0123456789abcdef", "kaaaaaaaa", "opencode".parse::<Agent>().unwrap().spec().program, &saved).unwrap(), dir);
        // again: the link is replaced
    }

    /// D4: the exec failure path. `relaunch` sets `ZYGO_RELAUNCHED`, so std points the process-wide `environ` at a
    /// temporary copy during the `exec` and frees it after the failure; a parallel test that spawns `git` by `PATH`
    /// then reads a freed `PATH` (FX-7). The child test runs the `exec` in its own process, with one test thread.
    #[cfg(unix)]
    #[test]
    fn relaunch_returns_the_exec_error() {
        let o = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "cmd::ws::tests::relaunch_exec_error_in_child", "--ignored", "--nocapture", "--test-threads=1"])
            .env("ZYGO_TEST_CHILD", "cmd::ws::tests::relaunch_exec_error_in_child")
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        assert!(o.status.success(), "{text}");
        assert!(text.contains("test result: ok. 1 passed"), "{text}");
        assert!(text.contains("child ran: relaunch_exec_error_in_child"), "{text}");
    }

    /// The child of `relaunch_returns_the_exec_error`: the failed `exec` swaps `environ`, so it runs alone. Outside
    /// its parent (`--include-ignored`) it does nothing.
    #[cfg(unix)]
    #[test]
    #[ignore = "child process of relaunch_returns_the_exec_error"]
    fn relaunch_exec_error_in_child() {
        if std::env::var("ZYGO_TEST_CHILD").as_deref() != Ok("cmd::ws::tests::relaunch_exec_error_in_child") {
            return;
        }
        let e = super::relaunch(Path::new("/nonexistent/zygo-m5"), &[OsString::from("ws")]);
        assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
        println!("child ran: relaunch_exec_error_in_child");
    }

    #[test] // M§6: `zygo ws name <key> <name> [--workspace <w>]`
    fn ws_name_parses_key_name_and_workspace() {
        use super::super::{Cli, Cmd};
        use clap::Parser;
        let Cmd::Ws(WsArgs { sub: WsCmd::Name { key, name, workspace } }) =
            Cli::try_parse_from(["zygo", "ws", "name", "kaaaaaaaa", "elena", "--workspace", "app"]).unwrap().command
        else {
            panic!()
        };
        assert_eq!((key.as_str(), name.as_str(), workspace.as_deref()), ("kaaaaaaaa", "elena", Some("app")));
        let Cmd::Ws(WsArgs { sub: WsCmd::Name { workspace, .. } }) =
            Cli::try_parse_from(["zygo", "ws", "name", "kaaaaaaaa", "elena"]).unwrap().command
        else {
            panic!()
        };
        assert_eq!(workspace, None);
        assert!(Cli::try_parse_from(["zygo", "ws", "name", "kaaaaaaaa"]).is_err());
    }

    #[test]
    fn launch_of_passes_the_saved_pin() {
        // R§7.4 bullet 3, R§10 `ws run`
        use zygo_config::repo_def::Pin;
        let mut r = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
        assert_eq!(launch_of(&r, false).definition, None);
        let pin = Pin::new("a".repeat(40), "b".repeat(64));
        r.launch.definition = Some(pin.clone());
        assert_eq!(launch_of(&r, false).definition.as_ref(), Some(&pin));
        assert_eq!(launch_of(&r, true).definition.as_ref(), Some(&pin));
        assert_eq!(launch_open_code_of(&r).definition.as_ref(), Some(&pin));
        let c = super::super::client::claude_code::launch_opts(&launch_of(&r, true), Env::default(), PathBuf::from("w"), paths()).unwrap();
        let o = super::super::client::opencode::launch_opts(&launch_open_code_of(&r), Env::default(), PathBuf::from("w"), paths()).unwrap();
        assert_eq!((c.definition.as_ref(), o.definition.as_ref()), (Some(&pin), Some(&pin)));
        assert!(c.definition_out.is_none() && o.definition_out.is_none());
    }

    #[test] // S§7.6 step 2 (MS-21, review F5): the question text, with both counts
    fn forget_prompt_is_the_spec_text() {
        assert_eq!(forget_prompt(2, 3), "zygo: 2 unsent messages and 3 refused messages will be deleted. Forget the workspace? [y/N]");
    }

    #[cfg(unix)]
    const WS: &str = "0123456789abcdef";

    /// The `Paths` of the scratch folder `t` (state under `t/d/state`, cache under `t/k`).
    #[cfg(unix)]
    fn temp_paths(t: &Path) -> Paths {
        Paths {
            config_file: t.join("c.toml"),
            cache_dir: t.join("k"),
            data_dir: t.join("d"),
            sessions_dir: t.join("k/s"),
            marketplaces_dir: t.join("k/m"),
            plugin_store: t.join("d/p"),
            approvals_file: t.join("d/a.toml"),
            usage_db: t.join("d/u.db"),
        }
    }

    /// `forget_mail` with `input`: its result, what it wrote on `err`, and how many input bytes it read.
    #[cfg(unix)]
    fn ask(p: &Paths, ws: &Workspace, yes: bool, input: &str) -> (Result<bool, String>, String, u64) {
        let mut cur = std::io::Cursor::new(input.as_bytes().to_vec());
        let mut err = Vec::new();
        let r = forget_mail(p, ws, yes, &mut cur, &mut err, &Cell::new((0, 0)));
        (r, String::from_utf8(err).unwrap(), cur.position())
    }

    #[cfg(unix)]
    #[test] // S§7.6 step 2 (MS-21): an empty outbox asks nothing; 2 files ask; n, end of input, y, --yes
    fn forget_mail_asks_only_for_a_non_empty_outbox() {
        let td = tempfile::tempdir().unwrap();
        let p = temp_paths(td.path());
        let ws = Workspace::new(WS); // main_root empty: no git
        assert_eq!(ask(&p, &ws, false, "n\n"), (Ok(true), String::new(), 0));
        let outbox = SyncPaths::new(&p, WS).unwrap().outbox;
        std::fs::create_dir_all(&outbox).unwrap();
        for f in ["01ARZ3NDEKTSV4RRFFQ69G5FAV.json", "01ARZ3NDEKTSV4RRFFQ69G5FAW.json"] {
            std::fs::write(outbox.join(f), b"{}").unwrap();
        }
        let q = "zygo: 2 unsent messages and 0 refused messages will be deleted. Forget the workspace? [y/N]";
        assert_eq!(ask(&p, &ws, false, "n\n"), (Ok(false), format!("{q} "), 2));
        assert_eq!(ask(&p, &ws, false, ""), (Ok(false), format!("{q} "), 0));
        assert_eq!(ask(&p, &ws, false, "y\n"), (Ok(true), format!("{q} "), 2));
        assert_eq!(ask(&p, &ws, true, "n\n"), (Ok(true), format!("{q} y (--yes)\n"), 0));
    }

    #[cfg(unix)]
    #[test] // S§7.6 step 2 (MS-21 review F5): an empty outbox with refused messages asks too, with both counts
    fn forget_mail_asks_for_refused_messages() {
        let td = tempfile::tempdir().unwrap();
        let p = temp_paths(td.path());
        let ws = Workspace::new(WS);
        let refused = SyncPaths::new(&p, WS).unwrap().refused;
        std::fs::create_dir_all(&refused).unwrap();
        for f in ["01ARZ3NDEKTSV4RRFFQ69G5FAV.json", "01ARZ3NDEKTSV4RRFFQ69G5FAW.json", "01ARZ3NDEKTSV4RRFFQ69G5FAX.json"] {
            std::fs::write(refused.join(f), b"{}").unwrap();
        }
        let q = "zygo: 0 unsent messages and 3 refused messages will be deleted. Forget the workspace? [y/N]";
        assert_eq!(ask(&p, &ws, false, "n\n"), (Ok(false), format!("{q} "), 2));
        assert_eq!(ask(&p, &ws, true, ""), (Ok(true), format!("{q} y (--yes)\n"), 0));
    }

    #[cfg(unix)]
    #[test] // S§7.6 step 4 (FX-28): the count again under mail/lock: the same or lower goes on; higher refuses with the new counts
    fn forget_recount_refuses_only_a_higher_count() {
        let td = tempfile::tempdir().unwrap();
        let p = temp_paths(td.path());
        let ws = Workspace::new(WS);
        assert_eq!(forget_recount(&p, &ws, (0, 0)), Ok(()));
        let sp = SyncPaths::new(&p, WS).unwrap();
        std::fs::create_dir_all(&sp.outbox).unwrap();
        std::fs::write(sp.outbox.join("01ARZ3NDEKTSV4RRFFQ69G5FAV.json"), b"{}").unwrap();
        assert_eq!(forget_recount(&p, &ws, (1, 0)), Ok(()));
        assert_eq!(forget_recount(&p, &ws, (2, 0)), Ok(()));
        assert_eq!(
            forget_recount(&p, &ws, (0, 0)),
            Err("the outbox changed after the count: 1 unsent messages and 0 refused messages now; try again".to_string())
        );
        std::fs::create_dir_all(&sp.refused).unwrap();
        std::fs::write(sp.refused.join("01ARZ3NDEKTSV4RRFFQ69G5FAW.json"), b"{}").unwrap();
        assert_eq!(
            forget_recount(&p, &ws, (1, 0)),
            Err("the outbox changed after the count: 1 unsent messages and 1 refused messages now; try again".to_string())
        );
        std::fs::remove_dir_all(&sp.outbox).unwrap();
        std::fs::write(&sp.outbox, b"").unwrap();
        assert_eq!(forget_recount(&p, &ws, (1, 1)), Err(format!("the outbox cannot be read: {} is not a folder", sp.outbox.display())));
    }

    #[cfg(unix)]
    #[test] // S§6.3 Remove, S§7.6 steps 2-3 (MS-21, review F4): a folder git cannot remove goes by the filesystem; only a
            // failed filesystem removal refuses, with the folder named; an unreadable outbox refuses
    fn forget_mail_removes_what_git_cannot_and_refuses_an_unreadable_outbox() {
        use std::os::unix::fs::PermissionsExt;
        let td = tempfile::tempdir().unwrap();
        let p = temp_paths(td.path());
        let sp = SyncPaths::new(&p, WS).unwrap();
        let mut ws = Workspace::new(WS);
        ws.main_root = td.path().join("plain"); // a folder that is no repository: git fails there
        std::fs::create_dir_all(&ws.main_root).unwrap();
        assert_eq!(ask(&p, &ws, false, ""), (Ok(true), String::new(), 0)); // no worktree folder: nothing to do
        for root in ["moved", "plain"] {
            ws.main_root = td.path().join(root); // no such folder (no git), then no repository (git fails)
            std::fs::create_dir_all(sp.worktree.join("sub")).unwrap();
            assert_eq!(ask(&p, &ws, false, ""), (Ok(true), String::new(), 0), "{root}");
            assert!(std::fs::symlink_metadata(&sp.worktree).is_err(), "{root}");
        }
        std::fs::create_dir_all(sp.worktree.join("sub")).unwrap();
        std::fs::set_permissions(&sp.worktree, std::fs::Permissions::from_mode(0o500)).unwrap();
        let r = ask(&p, &ws, false, "").0;
        std::fs::set_permissions(&sp.worktree, std::fs::Permissions::from_mode(0o700)).unwrap();
        let prefix = format!("the mail sync worktree {} was not removed: ", sp.worktree.display());
        assert!(r.as_ref().is_err_and(|e| e.starts_with(&prefix) && e.contains("ermission denied")), "{r:?}");
        std::fs::create_dir_all(&sp.mail).unwrap();
        std::fs::write(&sp.outbox, b"").unwrap();
        let unreadable = format!("the outbox cannot be read: {} is not a folder", sp.outbox.display());
        assert_eq!(ask(&p, &ws, true, "").0, Err(unreadable));
    }

    #[cfg(unix)]
    #[test] // S§6.3 Remove (MS-21 review R2-4): `<cache>/<id>` or `mail-sync` made a link while git ran: the filesystem
            // removal removes the link only, never what it names
    fn remove_after_git_removes_a_link_made_during_git_and_not_its_target() {
        let td = tempfile::tempdir().unwrap();
        let p = temp_paths(td.path());
        let sp = SyncPaths::new(&p, WS).unwrap();
        let id_dir = sp.worktree.parent().unwrap().to_path_buf();
        let other = td.path().join("other");
        for swap_id_dir in [true, false] {
            std::fs::create_dir_all(sp.worktree.join("sub")).unwrap();
            std::fs::create_dir_all(other.join("mail-sync/keep")).unwrap();
            let (at, to) = if swap_id_dir { (id_dir.clone(), other.clone()) } else { (sp.worktree.clone(), other.join("mail-sync")) };
            // The git step fails, and while it runs a same-user process puts a link at `at`.
            let mut git = || {
                std::fs::remove_dir_all(&at).unwrap();
                std::os::unix::fs::symlink(&to, &at).unwrap();
                false
            };
            assert_eq!(remove_sync_worktree_with(&sp, &mut git), Ok(()), "swap <cache>/<id>: {swap_id_dir}");
            assert!(std::fs::symlink_metadata(&at).is_err(), "swap <cache>/<id>: {swap_id_dir}: the link stays");
            assert!(other.join("mail-sync/keep").is_dir(), "swap <cache>/<id>: {swap_id_dir}: the target was removed");
            std::fs::create_dir_all(&id_dir).unwrap();
        }
    }
}
