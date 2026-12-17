//! Repository id (§8.2 step 1) and bounded, pinned `git` calls.

use std::ffi::OsStr;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use regex::Regex;

/// Total budget of one public operation, shared by all its child commands.
pub const BOUND: Duration = Duration::from_secs(2);

/// [`BOUND`], or the budget that `ZYGO_GIT_BOUND_MS` sets (`zygo_config::repo_file::git_bound`): one bound for the git
/// calls of the hooks, which a test of a slow call shortens.
pub fn bound() -> Duration {
    zygo_config::repo_file::git_bound()
}

/// A checkout: its top directory, the shared git directory and the main worktree (all canonical),
/// plus the deadline of the operation that found it.
pub struct Checkout {
    pub top: PathBuf,
    pub common_dir: PathBuf,
    pub main_root: PathBuf,
    pub deadline: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunError {
    NotRun,
    TimedOut,
    Failed,
    /// A `git` exit with a `zygo_config::repo_file::GIT_ABSENT` message: the thing asked for is not there.
    Absent,
}

impl RunError {
    pub(crate) fn reason(self) -> &'static str {
        match self {
            RunError::NotRun => "tool not found",
            RunError::TimedOut => "timed out",
            RunError::Failed => "failed",
            RunError::Absent => "absent",
        }
    }
}

/// Runs `cmd` with stdin null and returns its stdout; see [`run_bounded_err`].
pub(crate) fn run_bounded(cmd: Command, deadline: Instant) -> Result<Vec<u8>, RunError> {
    run_bounded_err(cmd, deadline).map_err(|(e, _)| e)
}

/// Runs `cmd` with stdin null and returns its stdout; on a non-zero exit, `Failed` with up to 64 KiB of its stderr (the
/// rest is drained); every other error has empty stderr. At the deadline the child is killed and reaped. The drain
/// threads are abandoned then (a grandchild may still hold the pipes): a bounded leak per timeout, never joined.
pub(crate) fn run_bounded_err(cmd: Command, deadline: Instant) -> Result<Vec<u8>, (RunError, Vec<u8>)> {
    match run_bounded_out(cmd, deadline, None) {
        Ok(Ran { ok: true, out, .. }) => Ok(out),
        Ok(Ran { err, .. }) => Err((RunError::Failed, err)),
        Err(e) => Err((e, Vec::new())),
    }
}

/// The end of a bounded run that exited: exit success, stdout (at most the cut), whether stdout passed the cut,
/// and up to 64 KiB of stderr (read only on a non-zero exit, else empty). In the unix cut mode, a child that the kernel
/// reaped (SIGCHLD ignored) has an unknown status, and `ok` is true.
pub(crate) struct Ran {
    pub(crate) ok: bool,
    pub(crate) out: Vec<u8>,
    pub(crate) cut: bool,
    pub(crate) err: Vec<u8>,
}

/// The end of a [`run_whole`] that exited: exit success, the whole stdout, and up to 64 KiB of stderr on a
/// non-zero exit (else empty).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Whole {
    pub ok: bool,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}

/// The cut of [`run_whole`]: no byte is ever cut; the value selects the process-group mode of `run_bounded_out`.
const WHOLE: u64 = u64::MAX;

/// Runs `cmd` (S§8.7 whole mode) with stdin null, in its own process group on unix (its tree on Windows), until it
/// exits or `deadline`: `TimedOut` before any spawn when the deadline is past, and at the deadline (group killed).
pub fn run_whole(cmd: Command, deadline: Instant) -> Result<Whole, RunError> {
    run_bounded_out(cmd, deadline, Some(WHOLE)).map(|Ran { ok, out, err, .. }| Whole { ok, out, err })
}

/// What the [`run_stream`] callback wants next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Go,
    Stop,
}

/// The end of a [`run_stream`]: the process exited (exit success; up to 64 KiB of stderr on a non-zero exit, else
/// empty), or the callback said stop and the process (unix: its process group) was killed and reaped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Streamed {
    Done { ok: bool, err: Vec<u8> },
    Stopped,
}

/// Kills `child` with its process group (unix) or tree (Windows) and reaps it. Unix: when `waitid` fails (SIGCHLD
/// ignored, the kernel reaps), only the child is killed, because its PID may be reused.
fn stop(child: &mut Child) {
    #[cfg(unix)]
    if zygo_config::repo_file::exited_unreaped(child).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return;
    }
    zygo_config::repo_file::kill_tree(child);
}

/// A spawned child that is not reaped yet. Dropping it (e.g. when the callback panics) kills it with its process
/// group (unix) or tree (Windows) and reaps it; [`Running::stop`] does that at once.
struct Running {
    child: Child,
    armed: bool,
}

impl Running {
    fn stop(&mut self) {
        if std::mem::replace(&mut self.armed, false) {
            stop(&mut self.child);
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Whether the child has exited, without reaping it on unix. Unix: a `waitid` error (SIGCHLD ignored, the kernel
/// reaped it) counts as exited.
#[cfg(unix)]
fn leader_exited(child: &mut Child) -> bool {
    zygo_config::repo_file::exited_unreaped(child).unwrap_or(true)
}

#[cfg(not(unix))]
fn leader_exited(child: &mut Child) -> bool {
    !matches!(child.try_wait(), Ok(None))
}

/// The poll step of [`run_stream`] while no entry comes, as in [`wait_bounded`].
const TICK: Duration = Duration::from_millis(10);

/// Gives `e` to `each`, unless the deadline is past. `Some(end)` ends the run, and `run` is stopped first.
fn hand(e: &[u8], deadline: Instant, each: &mut dyn FnMut(&[u8]) -> Flow, run: &mut Running) -> Option<Result<Streamed, RunError>> {
    let end = if Instant::now() >= deadline {
        Err(RunError::TimedOut)
    } else if each(e) == Flow::Stop {
        Ok(Streamed::Stopped)
    } else {
        return None;
    };
    run.stop();
    Some(end)
}

/// Runs `cmd` (S§8.7 stream mode) with stdin null, in its own process group on unix: each NUL-ended stdout entry,
/// without its NUL, goes to `each`; a last piece with no NUL is not passed. `Flow::Stop` kills the group and gives
/// `Stopped`. `TimedOut` before any spawn when the deadline is past, and at the deadline, checked before each entry
/// (group killed). When the leader exits, the group is killed (as in [`run_whole`]), the entries already written are
/// passed and the run ends `Done`. A panic in `each` kills and reaps the group. Memory holds at most two entries: the
/// one in `each` and the one being read.
pub fn run_stream(cmd: Command, deadline: Instant, each: &mut dyn FnMut(&[u8]) -> Flow) -> Result<Streamed, RunError> {
    let (child, out, err) = spawn_piped(cmd, deadline, true, Stdio::null())?;
    let mut run = Running { child, armed: true };
    let erx = drain_err(err);
    // The callback is not `Send`, so it runs on this thread; the reader hands over one entry at a time, and a
    // rendezvous channel keeps no entry in between.
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(0);
    std::thread::spawn(move || {
        let mut out = std::io::BufReader::new(out);
        loop {
            let mut entry = Vec::new();
            match out.read_until(0, &mut entry) {
                Ok(0) | Err(_) => return,
                Ok(_) if entry.last() == Some(&0) => {
                    entry.pop();
                    if tx.send(entry).is_err() {
                        return; // the receiver is gone: the run stopped
                    }
                }
                Ok(_) => return, // a last piece with no NUL is not an entry
            }
        }
    });
    let left = || deadline.saturating_duration_since(Instant::now());
    // Entries until stdout ends or the leader exits.
    loop {
        if Instant::now() >= deadline {
            run.stop();
            return Err(RunError::TimedOut);
        }
        if leader_exited(&mut run.child) {
            break;
        }
        match rx.recv_timeout(left().min(TICK)) {
            Ok(e) => {
                if let Some(end) = hand(&e, deadline, each, &mut run) {
                    return end;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    // `wait_bounded` reaps the child on every path (unix: after it kills the group), so the guard is disarmed.
    let status = wait_bounded(&mut run.child, deadline, true);
    run.armed = false;
    let status = status?;
    // The entries written before the group ended.
    loop {
        match rx.recv_timeout(left()) {
            Ok(e) => {
                if let Some(end) = hand(&e, deadline, each, &mut run) {
                    return end;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => return Err(RunError::TimedOut),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    // An unknown status counts as success, as in `run_bounded_out`.
    let ok = status.is_none_or(|s| s.success());
    let err = if ok { Vec::new() } else { erx.recv_timeout(left()).unwrap_or_default() };
    Ok(Streamed::Done { ok, err })
}

/// Runs `cmd` with stdin null until it exits or `deadline`. `cut: None` is the plain mode of [`run_bounded_err`].
/// `Some(n)`: stdout keeps `n` bytes (the rest is drained) and `Ran.cut` tells whether there were more. The child is
/// also killed with its descendants: on unix it runs in its own process group, and the group is killed at the deadline
/// and once the child has exited, before it is reaped. On Windows the process tree is killed at the deadline.
pub(crate) fn run_bounded_out(cmd: Command, deadline: Instant, cut: Option<u64>) -> Result<Ran, RunError> {
    let group = cut.is_some();
    let (mut child, mut out, err) = spawn_piped(cmd, deadline, group, Stdio::null())?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let limit = cut.map_or(u64::MAX, |n| n.saturating_add(1));
        let mut buf = Vec::new();
        let _ = (&mut out).take(limit).read_to_end(&mut buf);
        let mut over = false;
        if let Some(n) = cut
            && buf.len() as u64 > n
        {
            over = true;
            buf.truncate(n as usize);
        }
        let _ = std::io::copy(&mut out, &mut std::io::sink());
        let _ = tx.send((buf, over));
    });
    let erx = drain_err(err);
    let status = wait_bounded(&mut child, deadline, group)?;
    let left = || deadline.saturating_duration_since(Instant::now());
    let (out, over) = rx.recv_timeout(left()).map_err(|_| RunError::TimedOut)?;
    // An unknown status counts as success: the caller's checks of the output decide.
    let ok = status.is_none_or(|s| s.success());
    let err = if ok { Vec::new() } else { erx.recv_timeout(left()).unwrap_or_default() };
    Ok(Ran { ok, out, cut: over, err })
}

/// Spawns `cmd` with the given stdin and stdout and stderr piped, in its own process group on unix when `group`.
/// `TimedOut` before any spawn when `deadline` is past; `NotRun` when the spawn fails.
fn spawn_piped(mut cmd: Command, deadline: Instant, group: bool, stdin: Stdio) -> Result<(Child, ChildStdout, ChildStderr), RunError> {
    if Instant::now() >= deadline {
        return Err(RunError::TimedOut);
    }
    cmd.stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    if group {
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    }
    #[cfg(not(unix))]
    let _ = group;
    let mut child = cmd.spawn().map_err(|_| RunError::NotRun)?;
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(RunError::Failed);
    };
    Ok((child, out, err))
}

/// The size of each stdout chunk that the [`Piped`] reader hands over.
const PIPED_CHUNK: usize = 64 * 1024;

/// A running process that answers requests on stdin (a request-and-reply form of [`run_whole`]), in its own process
/// group on unix (its tree on Windows). A reader thread hands stdout over in 64 KiB chunks through a channel that holds
/// one chunk, so stdout that is not asked for stays in the pipe. Every wait ends at `deadline` (the group is killed,
/// `TimedOut`). Dropping it kills the group (unix) or the tree (Windows) and reaps the process.
pub struct Piped {
    run: Running,
    stdin: ChildStdin,
    rx: mpsc::Receiver<Vec<u8>>,
    buf: Vec<u8>,
    deadline: Instant,
}

/// Spawns `cmd` with stdin, stdout and stderr piped, as in [`run_whole`]: `TimedOut` before any spawn when the
/// deadline is past, `NotRun` when the spawn fails. Stderr is drained and not kept.
pub fn run_piped(cmd: Command, deadline: Instant) -> Result<Piped, RunError> {
    let (child, mut out, err) = spawn_piped(cmd, deadline, true, Stdio::piped())?;
    let mut run = Running { child, armed: true };
    // Without a stdin pipe the guard kills and reaps the process.
    let stdin = run.child.stdin.take().ok_or(RunError::Failed)?;
    drop(drain_err(err));
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(1);
    std::thread::spawn(move || {
        loop {
            let mut chunk = vec![0; PIPED_CHUNK];
            match out.read(&mut chunk) {
                Ok(0) => return,
                Ok(n) => {
                    chunk.truncate(n);
                    if tx.send(chunk).is_err() {
                        return; // the receiver is gone: the process was dropped
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
    });
    Ok(Piped { run, stdin, rx, buf: Vec::new(), deadline })
}

impl Piped {
    /// Writes `bytes` to stdin and flushes; `Failed` when the write fails (the process ended).
    pub fn send(&mut self, bytes: &[u8]) -> Result<(), RunError> {
        self.stdin.write_all(bytes).and_then(|()| self.stdin.flush()).map_err(|_| RunError::Failed)
    }

    /// The next stdout line, without its `\n`; `Failed` when no `\n` is in the first `max + 1` bytes or stdout ends.
    pub fn read_line(&mut self, max: usize) -> Result<Vec<u8>, RunError> {
        loop {
            let seen = self.buf.len().min(max.saturating_add(1));
            if let Some(i) = self.buf[..seen].iter().position(|&b| b == b'\n') {
                let mut line: Vec<u8> = self.buf.drain(..=i).collect();
                line.pop();
                return Ok(line);
            }
            if self.buf.len() > max {
                return Err(RunError::Failed);
            }
            self.fill()?;
        }
    }

    /// The next `n` bytes of stdout; `Failed` when stdout ends first.
    pub fn read_exact(&mut self, n: usize) -> Result<Vec<u8>, RunError> {
        while self.buf.len() < n {
            self.fill()?;
        }
        Ok(self.buf.drain(..n).collect())
    }

    /// Adds the next stdout chunk to `buf`: `TimedOut` at the deadline (the group is killed), `Failed` at the end of
    /// stdout.
    fn fill(&mut self) -> Result<(), RunError> {
        let now = Instant::now();
        if now >= self.deadline {
            self.run.stop();
            return Err(RunError::TimedOut);
        }
        match self.rx.recv_timeout(self.deadline - now) {
            Ok(chunk) => {
                self.buf.extend_from_slice(&chunk);
                Ok(())
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.run.stop();
                Err(RunError::TimedOut)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(RunError::Failed),
        }
    }
}

/// Reads up to 64 KiB of `err` on a thread, drains the rest, and sends the kept bytes.
fn drain_err(mut err: ChildStderr) -> mpsc::Receiver<Vec<u8>> {
    let (etx, erx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut err).take(64 * 1024).read_to_end(&mut buf);
        let _ = std::io::copy(&mut err, &mut std::io::sink());
        let _ = etx.send(buf);
    });
    erx
}

/// Waits for `child` until it exits or `deadline` (then it is killed and reaped, `TimedOut`). `group`: the unix
/// process-group mode of [`run_bounded_out`]. `Ok(None)`: the kernel reaped the child (unix group mode, SIGCHLD
/// ignored), so it has exited with an unknown status.
fn wait_bounded(child: &mut Child, deadline: Instant, group: bool) -> Result<Option<ExitStatus>, RunError> {
    // Unix group mode: kill the group before the leader is reaped (author's call 4). The first `waitid` error
    // (e.g. ECHILD under an ignored SIGCHLD) falls through to the plain loop, with no group kill after it.
    #[cfg(unix)]
    if group {
        loop {
            match zygo_config::repo_file::exited_unreaped(child) {
                Ok(true) => {
                    zygo_config::repo_file::kill_group(child);
                    match child.wait() {
                        Ok(s) => return Ok(Some(s)),
                        Err(_) => return Err(RunError::Failed),
                    }
                }
                Ok(false) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                Ok(false) => {
                    zygo_config::repo_file::kill_tree(child);
                    return Err(RunError::TimedOut);
                }
                Err(_) => break,
            }
        }
    }
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return Ok(Some(s)),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            // Unix group mode with SIGCHLD ignored: the kernel reaped the child, so it has exited. No kill, because
            // its PID may already be reused; stdout is read as usual.
            #[cfg(unix)]
            Err(e) if group && e.raw_os_error() == Some(libc::ECHILD) => return Ok(None),
            _ => {
                if cfg!(windows) && group {
                    zygo_config::repo_file::kill_tree(child);
                } else {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                return Err(RunError::TimedOut);
            }
        }
    }
}

/// `<program> -c core.fsmonitor=false -C <cwd> <args>` on `git_command_for`, with `GIT_OPTIONAL_LOCKS=0` and
/// `GIT_TERMINAL_PROMPT=0`.
pub(crate) fn git_cmd(program: &OsStr, cwd: &Path, args: &[&str]) -> Command {
    let mut c = zygo_config::repo_file::git_command_for(program);
    c.args(["-c", "core.fsmonitor=false", "-C"]).arg(cwd).args(args);
    c.env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT", "0");
    c
}

/// `git -c core.fsmonitor=false -C <cwd> <args>` with `LC_ALL=C`: stdout text; `Absent` for a non-zero exit with a
/// `GIT_ABSENT` message, `Failed` for other exits and for stdout that is not UTF-8. The caller's repository-selecting
/// and config-injecting `GIT_*` variables are removed first.
pub(crate) fn git_run(cwd: &Path, args: &[&str], deadline: Instant) -> Result<String, RunError> {
    let c = git_cmd(OsStr::new("git"), cwd, args);
    match run_bounded_err(c, deadline) {
        Ok(out) => String::from_utf8(out).map_err(|_| RunError::Failed),
        Err((RunError::Failed, err))
            if {
                let s = zygo_core::console::decode_console_bytes(&err);
                zygo_config::repo_file::git_absent(&s) || s.contains("must be run in a work tree")
            } =>
        {
            Err(RunError::Absent)
        }
        Err((e, _)) => Err(e),
    }
}

/// [`git_run`]: none on any failure.
pub(crate) fn git(cwd: &Path, args: &[&str], deadline: Instant) -> Option<String> {
    git_run(cwd, args, deadline).ok()
}

/// The checkout holding `cwd`: `Ok(None)` when git says it is not a repository; `Err((call, why))` when a call
/// (`rev-parse` or `worktree list`) fails or its output does not name an existing path.
pub(crate) fn find_checkout(cwd: &Path, deadline: Instant) -> Result<Option<Checkout>, (&'static str, RunError)> {
    let out = match git_run(cwd, &["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-common-dir"], deadline) {
        Ok(out) => out,
        Err(RunError::Absent) => return Ok(None),
        Err(e) => return Err(("rev-parse", e)),
    };
    let bad = |call| (call, RunError::Failed);
    let canon = |l: Option<&str>, call| l.and_then(|l| Path::new(l).canonicalize().ok()).ok_or(bad(call));
    let mut lines = out.lines();
    let top = canon(lines.next(), "rev-parse")?;
    let common_dir = canon(lines.next(), "rev-parse")?;
    // After `rev-parse` found the checkout, an "absent" answer is a failed read, not a reason of its own.
    let list = git_run(cwd, &["worktree", "list", "--porcelain"], deadline)
        .map_err(|e| ("worktree list", if e == RunError::Absent { RunError::Failed } else { e }))?;
    let main_root = canon(list.lines().find_map(|l| l.strip_prefix("worktree ")), "worktree list")?;
    Ok(Some(Checkout { top, common_dir, main_root, deadline }))
}

pub fn checkout(cwd: &Path, deadline: Instant) -> Option<Checkout> {
    find_checkout(cwd, deadline).ok().flatten()
}

pub fn branch(cwd: &Path, deadline: Instant) -> Option<String> {
    let b = git(cwd, &["symbolic-ref", "--short", "-q", "HEAD"], deadline)?;
    let b = b.trim();
    (!b.is_empty()).then(|| b.to_string())
}

/// Total budget cap of [`hud_git_with`]: no `Instant` arithmetic can overflow (C6).
const HUD_BUDGET_CAP: Duration = Duration::from_secs(24 * 60 * 60);
/// Stdout kept of each HUD git call (H§7.5).
const HUD_CUT: u64 = 4 * 1024;

/// The HUD's git facts (H§7.5): `top`, `git_dir` and `common_dir` are canonical; a linked worktree has
/// `git_dir != common_dir`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudGit {
    pub top: PathBuf,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    /// The fourth `rev-parse` line (`--symbolic-full-name HEAD`) without `refs/heads/`; `None` when detached
    /// (`HEAD`), empty, or not under `refs/heads/`.
    pub branch: Option<String>,
    /// Both `None` with no upstream, any `rev-list` error, or output past the cut.
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
}

/// [`hud_git_with`] with the program `git`.
pub fn hud_git(cwd: &Path, budget: Duration) -> Option<HudGit> {
    hud_git_with(Path::new("git"), cwd, budget)
}

/// The two HUD git calls (H§7.5) in `cwd` within `budget` (`rev-parse` gets 3/8 of it), each with
/// `GIT_NO_LAZY_FETCH=1` and at most 4 KiB of stdout. On unix each call runs in its own process group, which is
/// killed at the deadline and when the call exits. Exception (SIGCHLD ignored, so the kernel reaps git): after the
/// first `waitid` error the call is watched with `try_wait` only and no group kill runs, because the PID may be
/// reused; at the deadline only the child itself is killed, and ECHILD from `try_wait` counts as an exit with an
/// unknown status, whose output is then checked as usual. On Windows the call's process tree is killed at the deadline.
/// None when `rev-parse` fails, times out, passes the cut, or does not print four lines that start with three
/// existing paths. Exception: with SIGCHLD ignored the exit status is lost, so a failed `rev-parse` whose output still
/// passes those checks counts. An unborn HEAD then shows the worktree with no branch (as a detached HEAD does).
pub fn hud_git_with(git: &Path, cwd: &Path, budget: Duration) -> Option<HudGit> {
    let budget = budget.min(HUD_BUDGET_CAP);
    let start = Instant::now();
    let deadline = start + budget;
    let rev_parse_deadline = start + budget / 8 * 3;
    let run = |args: &[&str], deadline: Instant| {
        let mut c = git_cmd(git.as_os_str(), cwd, args);
        c.env("GIT_NO_LAZY_FETCH", "1");
        run_bounded_out(c, deadline, Some(HUD_CUT))
    };

    let args = ["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-dir", "--git-common-dir", "--symbolic-full-name", "HEAD"];
    let Ran { ok: true, out, cut: false, .. } = run(&args, rev_parse_deadline).ok()? else { return None };
    let text = out.strip_suffix(b"\n").unwrap_or(&out);
    let lines: Vec<&[u8]> = text.split(|&b| b == b'\n').collect();
    let [top, git_dir, common_dir, head] = lines[..] else { return None };
    let path = |l: &[u8]| -> Option<PathBuf> {
        #[cfg(unix)]
        let p = PathBuf::from(<OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(l));
        #[cfg(not(unix))]
        let p = PathBuf::from(zygo_core::console::decode_console_bytes(l).into_owned());
        p.canonicalize().ok()
    };
    let (top, git_dir, common_dir) = (path(top)?, path(git_dir)?, path(common_dir)?);
    // `refs/heads/<name>` on a branch, also when a tag has the same name (`--abbrev-ref` would give `heads/<name>`);
    // `HEAD` when detached.
    let branch = head.strip_prefix(b"refs/heads/").filter(|b| !b.is_empty()).map(|b| zygo_core::console::decode_console_bytes(b).into_owned());

    // `--` ends the revisions: a file named like the range cannot make the argument ambiguous.
    let marks = match run(&["rev-list", "--left-right", "--count", "HEAD...@{upstream}", "--"], deadline) {
        Ok(Ran { ok: true, out, cut: false, .. }) => std::str::from_utf8(&out).ok().and_then(|s| {
            let (a, b) = s.trim_end().split_once('\t')?;
            Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?))
        }),
        _ => None,
    };
    let (ahead, behind) = marks.map_or((None, None), |(a, b)| (Some(a), Some(b)));
    Some(HudGit { top, git_dir, common_dir, branch, ahead, behind })
}

fn drop_port(host: &str) -> &str {
    match host.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => h,
        _ => host,
    }
}

pub fn normalize_remote(url: &str) -> Option<String> {
    let u = url.trim();
    if !u.is_ascii() {
        return None;
    }
    let (host, path) = if let Some(i) = u.find("://") {
        if u[..i].eq_ignore_ascii_case("file") {
            return None;
        }
        let rest = &u[i + 3..];
        let (auth, path) = rest.split_at(rest.find('/')?);
        (drop_port(auth.rsplit('@').next()?), path)
    } else {
        let (h, p) = u.split_once(':')?;
        if h.contains('/') || h.starts_with('.') {
            return None; // a local path, not scp form
        }
        let host = h.rsplit('@').next()?;
        if host.len() == 1 && host.as_bytes()[0].is_ascii_alphabetic() {
            return None; // Windows drive path
        }
        (host, p)
    };
    let joined = format!("{host}/{}", path.trim_start_matches('/')).to_ascii_lowercase();
    let s = joined.trim_matches('/');
    let s = s.strip_suffix(".git").unwrap_or(s).trim_matches('/');
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^[a-z0-9.-]+(/[a-z0-9._-]+)+$").unwrap());
    let dots = s.split('/').any(|seg| seg == "." || seg == "..");
    (s.len() <= 128 && !dots && re.is_match(s)).then(|| s.to_string())
}

pub fn repository_id(cwd: &Path) -> Option<String> {
    repository_id_with_budget(cwd, bound())
}

/// [`repository_id`] with a different total budget. For tests only.
#[doc(hidden)]
pub fn repository_id_with_budget(cwd: &Path, budget: Duration) -> Option<String> {
    repository_id_by(cwd, Instant::now() + budget)
}

pub(crate) fn repository_id_by(cwd: &Path, deadline: Instant) -> Option<String> {
    let out = git(cwd, &["config", "--local", "--get-all", "remote.origin.url"], deadline)?;
    normalize_remote(out.lines().next()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test] // N53: a failed read is told from "not a repository"; `checkout` keeps its result
    fn find_checkout_tells_timeout_from_not_a_repository() {
        let ws = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
        // A one-hour deadline never expires here, so machine load cannot turn the two reads into timeouts.
        let far = Instant::now() + Duration::from_secs(3600);
        assert_eq!(find_checkout(&ws, far).unwrap().unwrap().top, ws);
        assert!(find_checkout(Path::new("/"), far).unwrap().is_none());
        assert_eq!(find_checkout(&ws, Instant::now()).err(), Some(("rev-parse", RunError::TimedOut)));
        assert!(checkout(&ws, Instant::now()).is_none());
    }
}
