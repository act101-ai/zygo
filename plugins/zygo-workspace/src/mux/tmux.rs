//! tmux implementation of the multiplexer trait. Owner: node W3 (W§13).

use std::ffi::{OsStr, OsString};
#[cfg(not(target_arch = "wasm32"))]
use std::io::Read;
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::process::{Child, Command, ExitStatus, Stdio};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

#[cfg(target_arch = "wasm32")]
use crate::sys::{Command, ExitStatus};
#[cfg(unix)]
use crate::zc::repo_file::exited_unreaped;
#[cfg(not(target_arch = "wasm32"))]
use crate::zc::repo_file::kill_group;

use crate::env::{REMOVE_ALWAYS, REMOVE_INSIDE_AGENT};
use crate::identity::{valid_pane_key, valid_ws_id};

use super::{
    check_keys_text, check_name, check_pane, check_session, check_window_name, format_escape, is_gone_message, is_no_target_message, parse_version,
    session_target, window_target, HookScope, Multiplexer, MuxError, NewSession, NewWindow, SessionAnswer, Split, BOUND, PANE_FORMAT,
};

/// How often the runner checks for the exit.
#[cfg(not(target_arch = "wasm32"))]
const POLL: Duration = Duration::from_millis(5);

/// How long the runner waits for EOF after it killed the group of a call whose pipe was still held.
#[cfg(not(target_arch = "wasm32"))]
const HELD_GRACE: Duration = Duration::from_millis(200);

/// The refusal of an argument list that tmux would run through `sh -c` (W3 D7).
const SHORT_ARGV: &str = "tmux needs an argument list of 2 or more items";

/// The error of a call whose output a process outside its group still held after the group was killed.
#[cfg(not(target_arch = "wasm32"))]
const HELD_PIPE: &str = "tmux exited, but a process outside its process group holds its output";

/// The result of [`run_bounded`]. `status` is `None` when the kernel reaped the child (SIGCHLD ignored).
#[derive(Debug)]
pub(crate) struct Ran {
    pub status: Option<ExitStatus>,
    pub stdout: String,
    pub stderr: String,
}

/// How the child ended, as [`wait_exit`] saw it.
#[cfg(not(target_arch = "wasm32"))]
enum Exit {
    /// The child has exited and is not reaped yet.
    #[cfg(unix)]
    Unreaped,
    /// The child is reaped (status known), or the kernel reaped it (`None`).
    Reaped(Option<ExitStatus>),
}

/// Runs `cmd` in its own process group (unix), with stdin from `/dev/null` and stdout and stderr piped (W3 D9). It
/// waits at most `limit` for the exit and then for EOF on both pipes.
///
/// No exit within the limit: the group is killed and the call gives [`MuxError::TimedOut`]. An exit, but a pipe still
/// held at the limit: the group is killed, also when the kernel already reaped the child (W3 round 2 M5: the process
/// that holds the pipe keeps the group id in use, so `killpg` cannot reach another group), and the runner waits
/// [`HELD_GRACE`] more for EOF. A pipe still held after that is held by a process outside the group: its reader thread
/// is abandoned, never joined, and the call fails with [`HELD_PIPE`]. No signal is ever sent to the single pid of a
/// child that may be reaped. The output is what was read, made into text with `from_utf8_lossy`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn run_bounded(mut cmd: Command, limit: Duration) -> Result<Ran, MuxError> {
    let limit = crate::budget::bound(limit);
    if limit.is_zero() {
        return Err(MuxError::TimedOut(limit));
    }
    let deadline = Instant::now() + limit;
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd.spawn().map_err(|e| MuxError::Spawn { message: e.to_string() })?;
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        stop(&mut child);
        return Err(MuxError::Spawn { message: "no pipes".into() });
    };
    let (tx, rx) = mpsc::channel::<()>();
    let out_buf = read_all(out, tx.clone());
    let err_buf = read_all(err, tx);
    let exit = wait_exit(&mut child, deadline, limit)?;
    let mut eof = 0;
    while eof < 2 && rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).is_ok() {
        eof += 1;
    }
    if eof < 2 {
        kill_group(&child);
        while eof < 2 && rx.recv_timeout(HELD_GRACE).is_ok() {
            eof += 1;
        }
    }
    let status = match exit {
        #[cfg(unix)]
        Exit::Unreaped => child.wait().ok(),
        Exit::Reaped(s) => s,
    };
    if eof < 2 {
        return Err(MuxError::Failed { message: HELD_PIPE.into() });
    }
    let text = |b: &Mutex<Vec<u8>>| String::from_utf8_lossy(&b.lock().unwrap_or_else(|e| e.into_inner())).into_owned();
    Ok(Ran { status, stdout: text(&out_buf), stderr: text(&err_buf) })
}

/// In the component: `spawn.run-until` with `limit`, the host's runner of the same rules (the program in its own
/// process group, stdin empty; at the limit the host kills the group). A stop at the limit is
/// [`MuxError::TimedOut`]; a pipe that the group still held after an exit gives the status and the output read up
/// to the stop, as the native runner gives them after its kill of the group; a status the host cannot know is `None`.
#[cfg(target_arch = "wasm32")]
pub(crate) fn run_bounded(cmd: Command, limit: Duration) -> Result<Ran, MuxError> {
    let limit = crate::budget::bound(limit);
    if limit.is_zero() {
        return Err(MuxError::TimedOut(limit));
    }
    use crate::bindings::zygo::host1_1_0::spawn;
    let ms = limit.as_millis().min(u128::from(u64::MAX)) as u64;
    match spawn::run_until(&cmd.prog.program, &cmd.prog.args, &[], &cmd.options(false), ms) {
        Ok(o) => Ok(Ran {
            status: (o.status != crate::sys::UNKNOWN_STATUS).then_some(ExitStatus(o.status)),
            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
        }),
        Err(e) if e.contains(crate::sys::PAST_LIMIT) => Err(MuxError::TimedOut(limit)),
        Err(message) => Err(MuxError::Spawn { message }),
    }
}

/// Kills the group of a child that has not exited, then waits for it (the wait reaps it, or ends with ECHILD when the
/// kernel reaps it).
#[cfg(not(target_arch = "wasm32"))]
fn stop(child: &mut Child) {
    kill_group(child);
    let _ = child.wait();
}

/// Waits until `deadline` for the exit of `child`. On unix it first polls `exited_unreaped` (WNOWAIT), so the child
/// stays unreaped. The first `waitid` error (ECHILD when the kernel reaps by itself) falls through to the `try_wait`
/// loop. At the deadline the group of the running child is killed and the call gives [`MuxError::TimedOut`].
#[cfg(not(target_arch = "wasm32"))]
fn wait_exit(child: &mut Child, deadline: Instant, limit: Duration) -> Result<Exit, MuxError> {
    #[cfg(unix)]
    loop {
        match exited_unreaped(child) {
            Ok(true) => return Ok(Exit::Unreaped),
            Ok(false) if Instant::now() < deadline => std::thread::sleep(POLL),
            Ok(false) => {
                stop(child);
                return Err(MuxError::TimedOut(limit));
            }
            Err(_) => break,
        }
    }
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return Ok(Exit::Reaped(Some(s))),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL),
            Ok(None) => {
                stop(child);
                return Err(MuxError::TimedOut(limit));
            }
            // The kernel reaped the child: it has exited with an unknown status.
            #[cfg(unix)]
            Err(e) if e.raw_os_error() == Some(libc::ECHILD) => return Ok(Exit::Reaped(None)),
            Err(e) => {
                stop(child);
                return Err(MuxError::Failed { message: format!("tmux: {e}") });
            }
        }
    }
}

/// Reads `pipe` to EOF on a new thread into the returned buffer, which the caller can read at any time. At EOF or on
/// a read error the thread sends one message on `done` and ends.
#[cfg(not(target_arch = "wasm32"))]
fn read_all(mut pipe: impl Read + Send + 'static, done: mpsc::Sender<()>) -> Arc<Mutex<Vec<u8>>> {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let keep = Arc::clone(&buf);
    std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => keep.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        let _ = done.send(());
    });
    buf
}

/// The error of a failed call, from its stderr (W3 D1): gone, no target, or failed.
pub(crate) fn classify(ran: &Ran) -> MuxError {
    let message = ran.stderr.trim().to_string();
    if is_gone_message(&message) {
        MuxError::Gone { message }
    } else if is_no_target_message(&message) {
        MuxError::NoTarget { message }
    } else if message.is_empty() {
        let status = ran.status.map_or_else(|| "an unknown status".to_string(), |s| s.to_string());
        MuxError::Failed { message: format!("tmux failed with {status} and printed no error") }
    } else {
        MuxError::Failed { message }
    }
}

/// The stdout of a call that succeeded: exit 0, or a status that the kernel took (`None`) with empty stderr.
pub(crate) fn finish(ran: Ran) -> Result<String, MuxError> {
    let ok = match ran.status {
        Some(s) => s.success(),
        None => ran.stderr.trim().is_empty(),
    };
    if ok {
        Ok(ran.stdout)
    } else {
        Err(classify(&ran))
    }
}

/// The output without its last `\n`; a `\r` before it stays (W3 round 2 M1).
fn line(out: String) -> String {
    match out.strip_suffix('\n') {
        Some(s) => s.to_string(),
        None => out,
    }
}

/// The session of a window target `=<s>:<w>`, or `None` for a pane id.
fn target_session(target: &str) -> Option<&str> {
    target.strip_prefix('=')?.rsplit_once(':').map(|(s, _)| s)
}

/// The tmux implementation of [`Multiplexer`]. Every call passes `-S <socket>` when a socket is set (AU62).
#[derive(Debug, Clone)]
pub struct Tmux {
    program: PathBuf,
    socket: Option<PathBuf>,
    /// WS§6.3 item 6: the argument list that goes before the tmux program in [`Multiplexer::new_session`], the only
    /// call that can start a server; empty: none.
    start_wrapper: Vec<OsString>,
}

impl Tmux {
    /// `program` is the tmux program. `socket` is passed as `-S` to every call; `None` passes no `-S`, so tmux (or a
    /// wrapper's own `-S`) chooses the server. Only `mux::open` calls it (FM§6.11.5).
    pub(super) fn new(program: PathBuf, socket: Option<PathBuf>) -> Tmux {
        Tmux { program, socket, start_wrapper: Vec::new() }
    }

    /// WS§6.3 item 6: `new_session` starts `wrapper[0]` with the rest of `wrapper`, then the tmux program and its
    /// arguments, with no `TMUX` and no `TMUX_PANE` in its environment. Every other call starts the tmux program
    /// directly. An empty list: no wrapper.
    pub fn with_start_wrapper(self, wrapper: Vec<OsString>) -> Tmux {
        Tmux { start_wrapper: wrapper, ..self }
    }

    pub fn socket(&self) -> Option<&Path> {
        self.socket.as_deref()
    }

    /// The pid of the server (round 2 item 7): the first line of `list-sessions -F '#{pid}'` (one line per session,
    /// each the server pid, on tmux 3.2a and 3.7c), so no one target session decides it (empty when there is no
    /// line). `Err` holds the tmux error: the server cannot be reached (round 3, M2). `up` (WS§6.3 items 7 and 8) and
    /// `down` read it.
    pub fn server_pid(&self) -> Result<String, MuxError> {
        let out = self.call(&["list-sessions", "-F", "#{pid}"])?;
        Ok(out.lines().next().unwrap_or_default().to_string())
    }

    /// The program, then `-S <socket>` when set, then `-u` when `utf8`, with `LC_ALL=C` when `c_locale`.
    fn command(&self, c_locale: bool, utf8: bool) -> Command {
        let mut c = Command::new(&self.program);
        if let Some(s) = &self.socket {
            c.arg("-S").arg(s);
        }
        if utf8 {
            c.arg("-u");
        }
        if c_locale {
            c.env("LC_ALL", "C");
        }
        c
    }

    /// The command of `new_session` (WS§6.3 item 6): with a start wrapper, `wrapper[0]` with the rest of the wrapper,
    /// then the tmux program, `-S <socket>` when set and `-u`; with none, [`Tmux::command`] with `-u`.
    fn start_command(&self) -> Command {
        let Some((first, rest)) = self.start_wrapper.split_first() else {
            return self.command(false, true);
        };
        let mut c = Command::new(first);
        c.args(rest).arg(&self.program);
        if let Some(s) = &self.socket {
            c.arg("-S").arg(s);
        }
        c.arg("-u");
        c
    }

    /// One bounded call with `LC_ALL=C` and `-u`; its stdout, or the classified error.
    fn call<S: AsRef<OsStr>>(&self, args: &[S]) -> Result<String, MuxError> {
        let mut c = self.command(true, true);
        c.args(args);
        finish(run_bounded(c, BOUND)?)
    }

    /// [`Tmux::call`] on a target of `session`: a `NoTarget` answer is `Gone` when `has-session` says the session is
    /// gone (W3 round 2 M4).
    fn call_in<S: AsRef<OsStr>>(&self, session: Option<&str>, args: &[S]) -> Result<String, MuxError> {
        match self.call(args) {
            Err(MuxError::NoTarget { message }) => match session {
                Some(s) => match self.call(&["has-session", "-t", &session_target(s)]) {
                    Err(gone @ MuxError::Gone { .. }) => Err(gone),
                    _ => Err(MuxError::NoTarget { message }),
                },
                None => Err(MuxError::NoTarget { message }),
            },
            r => r,
        }
    }

    /// [`Tmux::call_in`] for a command whose output is not used.
    fn run_in(&self, session: Option<&str>, args: &[&str]) -> Result<(), MuxError> {
        self.call_in(session, args).map(|_| ())
    }

    /// [`Tmux::call`] for a command whose output is not used.
    fn run(&self, args: &[&str]) -> Result<(), MuxError> {
        self.call(args).map(|_| ())
    }

    /// [`Tmux::call`] for `show-options`: empty output gives `None`.
    fn show(&self, args: &[&str]) -> Result<Option<String>, MuxError> {
        let v = line(self.call(args)?);
        Ok(if v.is_empty() { None } else { Some(v) })
    }
}

/// The `-c` value of a start directory: `#` doubled (AU55, W3 D6). A directory that is not UTF-8 is refused.
fn start_dir_arg(dir: &Path) -> Result<String, MuxError> {
    let s = dir.to_str().ok_or_else(|| MuxError::Failed { message: format!("start directory is not UTF-8: {}", dir.to_string_lossy()) })?;
    Ok(format_escape(s))
}

/// Refuses an argument list of fewer than 2 items, which tmux would run through `sh -c` (W3 D7).
fn check_argv(argv: &[OsString]) -> Result<(), MuxError> {
    if argv.len() < 2 {
        return Err(MuxError::Failed { message: SHORT_ARGV.into() });
    }
    Ok(())
}

/// One line of `list-sessions`: the id `$N`, the group (empty: none) and the name.
struct SessionRow {
    id: String,
    group: String,
    name: String,
}

/// The `list-sessions -F` format of [`SessionRow`]: the group through `q:`, so a `|` in it arrives as `\|`; the name is
/// last and takes the rest of the line.
const SESSION_FORMAT: &str = "#{session_id}|#{q:session_group}|#{session_name}";

fn session_row(line: &str) -> Option<SessionRow> {
    let (id, rest) = line.split_once('|')?;
    let mut escaped = false;
    let end = rest.bytes().position(|b| {
        let end = b == b'|' && !escaped;
        escaped = b == b'\\' && !escaped;
        end
    })?;
    Some(SessionRow { id: id.to_string(), group: super::q_unescape(&rest[..end]), name: rest[end + 1..].to_string() })
}

/// The rows of the group of `session`, without `session` itself: the sessions in its group, and the sessions in a group
/// with its name (the group that stays when `session` is gone).
fn group_of<'a>(rows: &'a [SessionRow], session: &str) -> Vec<&'a SessionRow> {
    let own = rows.iter().find(|r| r.name == session).map_or("", |r| r.group.as_str());
    rows.iter().filter(|r| r.name != session && !r.group.is_empty() && (r.group == session || r.group == own)).collect()
}

fn window_index(out: String) -> Result<u32, MuxError> {
    let v = line(out);
    v.parse().map_err(|_| MuxError::Failed { message: format!("tmux printed no window index: {v}") })
}

impl Tmux {
    fn session_rows(&self) -> Result<Vec<SessionRow>, MuxError> {
        let out = self.call(&["list-sessions", "-F", SESSION_FORMAT])?;
        Ok(out.lines().filter_map(session_row).collect())
    }

    /// Kills the other sessions of the group of `session` by id; `true` when at least one was killed. A session that
    /// is gone already is no error.
    fn kill_views(&self, session: &str, first_error: &mut Option<MuxError>) -> bool {
        let rows = match self.session_rows() {
            Ok(rows) => rows,
            Err(e) => {
                if !e.is_gone() {
                    first_error.get_or_insert(e);
                }
                return false;
            }
        };
        let mut killed = false;
        for row in group_of(&rows, session) {
            match self.run(&["kill-session", "-t", &row.id]) {
                Ok(()) => killed = true,
                Err(e) if e.is_gone() => {}
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
        }
        killed
    }
}

impl Multiplexer for Tmux {
    fn socket(&self) -> Option<&Path> {
        self.socket.as_deref()
    }

    fn version(&self) -> Result<(u32, u32), MuxError> {
        let out = self.call(&["-V"])?;
        parse_version(&out).ok_or_else(|| MuxError::Failed { message: format!("unknown tmux version: {}", out.lines().next().unwrap_or("")) })
    }

    fn socket_path(&self, session: &str) -> Result<PathBuf, MuxError> {
        check_session(session)?;
        let target = session_target(session);
        self.run(&["has-session", "-t", &target])?;
        let v = line(self.call(&["display-message", "-p", "-t", &target, "--", "#{socket_path}"])?);
        if v.is_empty() {
            return Err(MuxError::Failed { message: format!("tmux printed no socket path for {session}") });
        }
        Ok(PathBuf::from(v))
    }

    fn session_exists(&self, session: &str) -> SessionAnswer {
        if let Err(e) = check_session(session) {
            return SessionAnswer::Error { message: e.to_string() };
        }
        match self.run(&["has-session", "-t", &session_target(session)]) {
            Ok(()) => SessionAnswer::Exists,
            Err(MuxError::Gone { .. }) => SessionAnswer::Gone,
            Err(e) => SessionAnswer::Error { message: e.to_string() },
        }
    }

    fn new_session(&self, spec: &NewSession<'_>) -> Result<u32, MuxError> {
        check_session(spec.name)?;
        check_argv(spec.argv)?;
        let dir = start_dir_arg(spec.start_dir)?;
        if let Some((id, key)) = spec.owner
            && (!valid_ws_id(id) || !valid_pane_key(key))
        {
            return Err(MuxError::Failed { message: format!("invalid owner of tmux session {}: {id:?} {key:?}", spec.name) });
        }
        let mut c = self.start_command();
        // WS§6.3 item 6: a server started through the wrapper gets no `TMUX` and no `TMUX_PANE`.
        let wrapped = !self.start_wrapper.is_empty();
        c.env_clear().envs(spec.env.iter().filter(|(k, _)| !(wrapped && (k == "TMUX" || k == "TMUX_PANE"))).map(|(k, v)| (k, v)));
        c.args(["new-session", "-d", "-P", "-F", "#{window_index}", "-s", spec.name, "-c", &dir]);
        if let Some((id, _)) = spec.owner {
            // W§8.1 step 9: the first pane starts before step 10 sets the session environment. `-e` sets the id in
            // this session only; it never goes into `spec.env`, because a server that this call starts copies the
            // client environment into its global environment.
            c.args(["-e", &format!("ZYGO_WORKSPACE={id}")]);
        }
        c.args(["-x", &spec.width.to_string(), "-y", &spec.height.to_string(), "--"]);
        c.args(spec.argv);
        if let Some((id, key)) = spec.owner {
            let target = session_target(spec.name);
            c.args([";", "set-option", "-t", &target, "--", "@zygo-ws", id]);
            c.args([";", "set-option", "-p", "-t", &target, "--", "@zygo-pane", key]);
            // A global `destroy-unattached on` destroys a detached session when the command list ends (probe, tmux
            // 3.2a and 3.7c, 2026-11-22), so the session's own `off` (AU68) is set in the same invocation (W7 I2).
            c.args([";", "set-option", "-t", &target, "--", "destroy-unattached", "off"]);
            // FIX-29, W§8.1 step 9: the build hold. tmux runs this item in the same command-queue pass as
            // `new-session`, before it handles the exit of the new pane (3.2a cmd-queue.c:704-745; live on 3.2a and
            // 3.8), so a first pane that exits at once stays as a dead pane and the session stays. `up` releases it
            // before its `phase = up` write.
            c.args([";", "set-option", "-w", "-t", &target, "--", "remain-on-exit", "on"]);
        }
        window_index(finish(run_bounded(c, BOUND)?)?)
    }

    fn resize_window(&self, session: &str, window: u32, width: u32, height: u32) -> Result<(), MuxError> {
        check_session(session)?;
        let (w, h) = (width.to_string(), height.to_string());
        self.run_in(Some(session), &["resize-window", "-t", &window_target(session, window), "-x", &w, "-y", &h])
    }

    fn unset_window_option(&self, session: &str, window: u32, name: &str) -> Result<(), MuxError> {
        check_session(session)?;
        check_name(name)?;
        self.run_in(Some(session), &["set-option", "-w", "-u", "-t", &window_target(session, window), "--", name])
    }

    fn set_window_option(&self, window: &str, name: &str, value: &str) -> Result<(), MuxError> {
        check_name(name)?;
        self.run_in(target_session(window), &["set-option", "-w", "-t", window, "--", name, value])
    }

    fn set_env(&self, session: &str, name: &str, value: &str) -> Result<(), MuxError> {
        check_session(session)?;
        check_name(name)?;
        self.run(&["set-environment", "-t", &session_target(session), "--", name, value])
    }

    fn hide_env(&self, session: &str, name: &str) -> Result<(), MuxError> {
        check_session(session)?;
        check_name(name)?;
        self.run(&["set-environment", "-r", "-t", &session_target(session), "--", name])
    }

    fn set_session_option(&self, session: &str, name: &str, value: &str) -> Result<(), MuxError> {
        check_session(session)?;
        check_name(name)?;
        self.run(&["set-option", "-t", &session_target(session), "--", name, value])
    }

    fn show_session_option(&self, session: &str, name: &str) -> Result<Option<String>, MuxError> {
        check_session(session)?;
        check_name(name)?;
        self.show(&["show-options", "-qv", "-t", &session_target(session), "--", name])
    }

    fn set_hook(&self, session: &str, scope: HookScope, event: &str, command: &str) -> Result<(), MuxError> {
        check_session(session)?;
        check_name(event)?;
        match scope {
            HookScope::Session => self.run(&["set-hook", "-t", &session_target(session), "--", event, command]),
            HookScope::Window(w) => self.run_in(Some(session), &["set-hook", "-w", "-t", &window_target(session, w), "--", event, command]),
        }
    }

    fn new_window(&self, spec: &NewWindow<'_>) -> Result<u32, MuxError> {
        check_session(spec.session)?;
        check_argv(spec.argv)?;
        if let Some(n) = spec.name {
            check_window_name(n)?;
        }
        let dir = start_dir_arg(spec.start_dir)?;
        let end = format!("={}:{{end}}", spec.session);
        let mut args: Vec<OsString> = ["new-window", "-d", "-P", "-F", "#{window_index}"].iter().map(OsString::from).collect();
        if spec.hold {
            // FIX-29: `-a` after `{end}` makes the new window the highest index, so `{end}` names it in the chained
            // item (3.2a cmd-find.c:419-425, cmd-new-window.c:99-100).
            args.extend(["-a".into(), "-t".into(), end.clone().into()]);
        } else {
            args.extend(["-t".into(), session_target(spec.session).into()]);
        }
        args.extend(["-c".into(), dir.into(), "--".into()]);
        args.extend(spec.argv.iter().cloned());
        if spec.hold {
            args.extend([";", "set-option", "-w", "-t", end.as_str(), "--", "remain-on-exit", "on"].iter().map(OsString::from));
        }
        let index = window_index(self.call(&args)?)?;
        if let Some(n) = spec.name {
            self.rename_window(spec.session, index, n)?;
        }
        Ok(index)
    }

    fn rename_window(&self, session: &str, window: u32, name: &str) -> Result<(), MuxError> {
        check_session(session)?;
        check_window_name(name)?;
        self.run_in(Some(session), &["rename-window", "-t", &window_target(session, window), "--", &format_escape(name)])
    }

    fn split_window(&self, spec: &Split<'_>) -> Result<String, MuxError> {
        check_argv(spec.argv)?;
        let mut args: Vec<OsString> = ["split-window", "-d", "-P", "-F", "#{pane_id}", "-t", spec.target].iter().map(OsString::from).collect();
        if let Some(d) = spec.start_dir {
            args.push("-c".into());
            args.push(start_dir_arg(d)?.into());
        }
        args.push("--".into());
        args.extend(spec.argv.iter().cloned());
        let v = line(self.call_in(target_session(spec.target), &args)?);
        if !v.starts_with('%') {
            return Err(MuxError::Failed { message: format!("tmux printed no pane id: {v}") });
        }
        Ok(v)
    }

    fn select_layout(&self, session: &str, window: u32, layout: &str) -> Result<(), MuxError> {
        check_session(session)?;
        self.run_in(Some(session), &["select-layout", "-t", &window_target(session, window), "--", layout])
    }

    fn select_window(&self, session: &str, window: u32) -> Result<(), MuxError> {
        check_session(session)?;
        self.run_in(Some(session), &["select-window", "-t", &window_target(session, window)])
    }

    fn select_pane(&self, pane: &str) -> Result<(), MuxError> {
        self.run_in(target_session(pane), &["select-pane", "-t", pane])
    }

    fn zoom(&self, pane: &str) -> Result<(), MuxError> {
        self.run_in(target_session(pane), &["resize-pane", "-Z", "-t", pane])
    }

    fn list_panes(&self, session: &str) -> Result<Vec<String>, MuxError> {
        check_session(session)?;
        let out = self.call(&["list-panes", "-s", "-t", &session_target(session), "-F", PANE_FORMAT])?;
        let body = out.strip_suffix('\n').unwrap_or(&out);
        if body.is_empty() {
            return Ok(Vec::new());
        }
        Ok(body.split('\n').map(str::to_string).collect())
    }

    fn show_pane_option(&self, pane: &str, name: &str) -> Result<Option<String>, MuxError> {
        check_name(name)?;
        self.show(&["show-options", "-p", "-qv", "-t", pane, "--", name])
    }

    fn set_pane_option(&self, pane: &str, name: &str, value: &str) -> Result<(), MuxError> {
        check_name(name)?;
        self.run_in(target_session(pane), &["set-option", "-p", "-t", pane, "--", name, value])
    }

    fn display(&self, target: &str, format: &str) -> Result<String, MuxError> {
        Ok(line(self.call(&["display-message", "-p", "-t", target, "--", format])?))
    }

    fn kill_session(&self, session: &str) -> Result<(), MuxError> {
        check_session(session)?;
        self.run(&["kill-session", "-t", &session_target(session)])
    }

    fn kill_session_group(&self, session: &str) -> Result<(), MuxError> {
        check_session(session)?;
        let mut error = None;
        let mut killed = self.kill_views(session, &mut error);
        let base = self.kill_session(session);
        // A view that attached between the list and the last kill holds the windows now.
        killed |= self.kill_views(session, &mut error);
        match (error, base) {
            (Some(e), _) => Err(e),
            (None, Err(e)) if !(e.is_gone() && killed) => Err(e),
            _ => Ok(()),
        }
    }

    fn group_views(&self, session: &str) -> Result<Vec<String>, MuxError> {
        check_session(session)?;
        match self.session_rows() {
            Ok(rows) => Ok(group_of(&rows, session).into_iter().map(|r| r.name.clone()).collect()),
            Err(e) if e.is_gone() => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    fn attach_grouped(&self, base: &str, view: &str, window: u32) -> Result<i32, MuxError> {
        check_session(base)?;
        check_session(view)?;
        let rows = self.session_rows()?;
        let Some(row) = rows.iter().find(|r| r.name == base) else {
            return Err(MuxError::Gone { message: format!("can't find session: {base}") });
        };
        if row.group.is_empty() && rows.iter().any(|r| r.group == base) {
            return Err(MuxError::Failed { message: format!("grouped views of an earlier {base} still run; close them first") });
        }
        let owner = self.show_session_option(base, "@zygo-ws")?.filter(|id| valid_ws_id(id));
        // A window or a split that the user makes in the view takes its environment and hooks from the view.
        let env = self.call(&["show-environment", "-t", &session_target(base)])?;
        let hooks = self.call(&["show-hooks", "-t", &session_target(base)])?;
        let (exact_base, exact_view) = (format!("={base}"), session_target(view));
        let mut c = self.command(false, false);
        c.args(["has-session", "-t", &session_target(base), ";", "new-session", "-t", &exact_base, "-s", view]);
        // Never `on`: with it, tmux before 3.8 frees the view while its detached client still points at it, when any other
        // client leaves before that client answers, and the server ends with SIGSEGV and each agent with it (3.2a, 3.5a,
        // 3.6a, 3.7c: `server_check_unattached`, then `server_client_check_redraw`).
        c.args([";", "set-option", "-t", &exact_view, "--", "destroy-unattached", "off"]);
        // A global `off` would move the terminal to another session when the last window ends.
        c.args([";", "set-option", "-t", &exact_view, "--", "detach-on-destroy", "on"]);
        if let Some(id) = &owner {
            c.args([";", "set-option", "-t", &exact_view, "--", "@zygo-ws", id]);
        }
        for line in env.lines() {
            if let Some(name) = line.strip_prefix('-') {
                if REMOVE_ALWAYS.contains(&name) || REMOVE_INSIDE_AGENT.contains(&name) {
                    c.args([";", "set-environment", "-r", "-t", &exact_view, "--", name]);
                }
            } else if let Some(id) = line.strip_prefix("ZYGO_WORKSPACE=").filter(|id| valid_ws_id(id)) {
                c.args([";", "set-environment", "-t", &exact_view, "--", "ZYGO_WORKSPACE", id]);
            }
        }
        // `show-hooks` prints each command in the form that tmux reads again.
        for (event, command) in hooks.lines().filter_map(|l| l.split_once(' ')).filter(|(e, c)| e.ends_with(']') && !c.is_empty()) {
            let command = match command.strip_suffix(';') {
                Some(head) => format!("{head}\\;"),
                None => command.to_string(),
            };
            c.args([";", "set-hook", "-t", &exact_view, "--", event, &command]);
        }
        c.args([";", "select-window", "-t", &window_target(view, window)]);
        let status = c.status().map_err(|e| MuxError::Spawn { message: e.to_string() })?;
        // The client is gone, so the view is not in use. A view that ended with its last window is no error.
        let _ = self.run(&["kill-session", "-t", &exact_view]);
        Ok(status.code().unwrap_or(1))
    }

    fn attach(&self, session: &str) -> Result<i32, MuxError> {
        check_session(session)?;
        let mut c = self.command(false, false);
        c.args(["attach-session", "-t", &session_target(session)]);
        let status = c.status().map_err(|e| MuxError::Spawn { message: e.to_string() })?;
        Ok(status.code().unwrap_or(1))
    }

    fn switch_client(&self, session: &str) -> Result<(), MuxError> {
        check_session(session)?;
        self.run(&["switch-client", "-t", &session_target(session)])
    }

    fn send_keys_literal(&self, pane: &str, text: &str) -> Result<(), MuxError> {
        check_pane(pane)?;
        check_keys_text(text)?;
        // tmux reads an argument that ends in `;` as a command separator and removes one `\` before a final `;`, so
        // one `\` before the final `;` gives the pane the exact text, `\` before it included; a `;` inside stays
        let arg = match text.strip_suffix(';') {
            Some(head) => format!("{head}\\;"),
            None => text.to_string(),
        };
        self.run(&["send-keys", "-t", pane, "-l", "--", &arg])
    }

    fn send_enter(&self, pane: &str) -> Result<(), MuxError> {
        check_pane(pane)?;
        self.run(&["send-keys", "-t", pane, "Enter"])
    }
}
