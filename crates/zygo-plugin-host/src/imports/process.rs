//! The rights `exec` and `git` (PH§6.6, D44, D46): a program runs with no shell, its input given and its output taken
//! through pipes, and is killed at the deadline of the call (none in CLI mode, D43). `exec zygo` is the running zygo
//! binary.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::env::{ExecCall, Grant};
use super::roots::{self, Access};
use super::ProcessOutput;

/// The most bytes of standard output, and of standard error, that a plugin gets from one program.
pub(crate) const MAX_OUTPUT: u64 = 8 << 20;

/// The variables of zygo's environment that a program of `exec` gets, besides `PATH` (the search path). No other
/// variable passes, so no key or token reaches a plugin (PH-C7).
const PASSED: &[&str] = &["HOME", "LANG", "TERM"];

/// `exec.run`: a program that the manifest names (`exec = ["tmux"]`), with no shell ([`command`]).
pub(crate) fn exec(g: &Grant, program: &str, args: &[String], stdin: Vec<u8>, deadline: Option<Duration>) -> Result<ProcessOutput, String> {
    spawn_run(g, program, args, stdin, &RunOpts::default(), deadline, false)
}

/// The options of `spawn.run` (D44).
#[derive(Debug, Clone, Default, PartialEq, Eq, wasmtime::component::ComponentType, wasmtime::component::Lift, wasmtime::component::Lower)]
#[component(record)]
pub(crate) struct RunOpts {
    pub cwd: Option<String>,
    #[component(name = "set-env")]
    pub set_env: Vec<(String, String)>,
    #[component(name = "unset-env")]
    pub unset_env: Vec<String>,
    pub terminal: bool,
}

/// The options of `spawn.start` (D44).
#[derive(Debug, Clone, Default, PartialEq, Eq, wasmtime::component::ComponentType, wasmtime::component::Lift, wasmtime::component::Lower)]
#[component(record)]
pub(crate) struct Detached {
    pub log: Option<String>,
    #[component(name = "set-env")]
    pub set_env: Vec<(String, String)>,
}

/// `spawn.run` (and `exec.run` with no options): [`command`] with the options; `terminal` (CLI mode only) gives the
/// program zygo's stdin, stdout and stderr, and the output holds only the status. A test seam of the environment
/// gets the start in place of the program.
pub(crate) fn spawn_run(
    g: &Grant,
    program: &str,
    args: &[String],
    stdin: Vec<u8>,
    opts: &RunOpts,
    deadline: Option<Duration>,
    cli: bool,
) -> Result<ProcessOutput, String> {
    let what = format!("exec {program}");
    if opts.terminal && !cli {
        return Err(format!("{what}: terminal = true needs CLI mode"));
    }
    check_program(g, program, args)?;
    check_env(g, &opts.set_env, &what)?;
    if let Some(seam) = &g.env.exec_seam {
        return seam(&ExecCall { program: program.to_string(), args: args.to_vec(), stdin, detached: false });
    }
    let mut cmd = command(g, program, args)?;
    if let Some(dir) = &opts.cwd {
        if !Path::new(dir).is_absolute() {
            return Err(format!("{what}: cwd {dir} is not an absolute path"));
        }
        cmd.current_dir(dir);
    }
    for k in &opts.unset_env {
        cmd.env_remove(k);
    }
    for (k, v) in &opts.set_env {
        cmd.env(k, v);
    }
    if opts.terminal {
        return run_terminal(cmd, deadline, &what);
    }
    run(cmd, stdin, deadline, &what)
}

/// The status of a program that the kernel reaped itself (SIGCHLD ignored): the host cannot know it (PH-23).
pub(crate) const UNKNOWN_STATUS: i32 = i32::MIN;

/// `spawn.run-until` (PH-23): [`spawn_run`] with the program in its own process group (unix) and stopped at the
/// sooner of the call's limit `deadline` and `timeout_ms`. At the stop the whole group is killed and the call fails
/// with the time limit text; a program that exited while a process of its group still holds stdout or stderr at the
/// stop gives its status and the output read so far, after the group is killed. A program that the kernel reaped
/// itself (SIGCHLD ignored) has the status [`UNKNOWN_STATUS`], and no kill follows its exit.
pub(crate) fn spawn_run_until(
    g: &Grant,
    program: &str,
    args: &[String],
    stdin: Vec<u8>,
    opts: &RunOpts,
    deadline: Option<Duration>,
    timeout_ms: u64,
) -> Result<ProcessOutput, String> {
    let what = format!("exec {program}");
    if opts.terminal {
        return Err(format!("{what}: run-until has no terminal form"));
    }
    check_program(g, program, args)?;
    check_env(g, &opts.set_env, &what)?;
    if let Some(seam) = &g.env.exec_seam {
        return seam(&ExecCall { program: program.to_string(), args: args.to_vec(), stdin, detached: false });
    }
    let mut cmd = command(g, program, args)?;
    if let Some(dir) = &opts.cwd {
        if !Path::new(dir).is_absolute() {
            return Err(format!("{what}: cwd {dir} is not an absolute path"));
        }
        cmd.current_dir(dir);
    }
    for k in &opts.unset_env {
        cmd.env_remove(k);
    }
    for (k, v) in &opts.set_env {
        cmd.env(k, v);
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    run_group(cmd, stdin, until(deadline, timeout_ms).unwrap_or_default(), &what)
}

/// A pipe read to its end on a thread into a shared buffer: the first [`MAX_OUTPUT`] bytes are kept and readable at
/// any time, the rest is read and dropped; `done` gets one message at the end.
fn shared_reader(pipe: Option<impl Read + Send + 'static>, done: mpsc::Sender<()>) -> std::sync::Arc<std::sync::Mutex<Vec<u8>>> {
    let buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let keep = std::sync::Arc::clone(&buf);
    std::thread::spawn(move || {
        if let Some(mut p) = pipe {
            let mut chunk = [0u8; 8192];
            loop {
                match p.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        let mut b = keep.lock().unwrap_or_else(|e| e.into_inner());
                        let room = (MAX_OUTPUT as usize).saturating_sub(b.len());
                        b.extend_from_slice(&chunk[..n.min(room)]);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        }
        let _ = done.send(());
    });
    buf
}

/// SIGKILL to the process group that `child` leads. The caller has not reaped `child`, so its pid, which is the id of
/// its group, names no other process.
#[cfg(unix)]
fn kill_group(child: &std::process::Child) {
    // SAFETY: `kill` takes plain integers; see the function comment for why the group id is still ours.
    unsafe {
        libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
    }
}

/// Whether `child` has exited, read without reaping it (`waitid` with `WNOWAIT`), so its group can still be killed;
/// `Err` when it cannot be read (ECHILD: the kernel reaped it).
#[cfg(unix)]
fn exited_unreaped(child: &std::process::Child) -> std::io::Result<bool> {
    // SAFETY: `info` is zeroed plain data that `waitid` fills; `WNOWAIT` leaves the child unreaped.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        if libc::waitid(libc::P_PID, child.id() as libc::id_t, &mut info, libc::WEXITED | libc::WNOHANG | libc::WNOWAIT) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(info.si_pid() != 0)
    }
}

/// The run of [`spawn_run_until`]: the leader of a process group, stopped at `limit`.
fn run_group(mut cmd: Command, stdin: Vec<u8>, limit: Duration, what: &str) -> Result<ProcessOutput, String> {
    let end = Instant::now().checked_add(limit);
    let late = || format!("{what}: past the time limit of {} ms; stopped", limit.as_millis());
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("{what}: cannot start: {e}"))?;
    if let Some(mut pipe) = child.stdin.take() {
        std::thread::spawn(move || {
            let _ = pipe.write_all(&stdin);
        });
    }
    let (tx, rx) = mpsc::channel::<()>();
    let out = shared_reader(child.stdout.take(), tx.clone());
    let err = shared_reader(child.stderr.take(), tx);
    let past = || end.is_some_and(|e| Instant::now() >= e);
    // The exit, read without a reap on unix while it can be; `Some(None)`: the kernel reaped the child.
    let mut reaped: Option<Option<i32>> = None;
    #[cfg(unix)]
    loop {
        match exited_unreaped(&child) {
            Ok(true) => break,
            Ok(false) if !past() => std::thread::sleep(Duration::from_millis(2)),
            Ok(false) => {
                kill_group(&child);
                let _ = child.wait();
                return Err(late());
            }
            Err(_) => {
                reaped = Some(None);
                break;
            }
        }
    }
    if reaped.is_none() && cfg!(not(unix)) {
        loop {
            match child.try_wait() {
                Ok(Some(st)) => {
                    reaped = Some(Some(st.code().unwrap_or(-1)));
                    break;
                }
                Ok(None) if !past() => std::thread::sleep(Duration::from_millis(2)),
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(late());
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{what}: {e}"));
                }
            }
        }
    }
    let mut eof = 0;
    while eof < 2 {
        let wait = end.map_or(Duration::MAX, |e| e.saturating_duration_since(Instant::now()));
        if rx.recv_timeout(wait).is_err() {
            break;
        }
        eof += 1;
    }
    let held = eof < 2;
    let status = match reaped {
        Some(Some(code)) => code,
        // The kernel reaped the child: no kill, because its pid may already name another process.
        Some(None) => UNKNOWN_STATUS,
        None => {
            #[cfg(unix)]
            if held {
                kill_group(&child);
            }
            match child.wait() {
                Ok(st) => st.code().unwrap_or(-1),
                Err(_) => UNKNOWN_STATUS,
            }
        }
    };
    let take = |b: &std::sync::Mutex<Vec<u8>>| std::mem::take(&mut *b.lock().unwrap_or_else(|e| e.into_inner()));
    Ok(ProcessOutput { status, stdout: take(&out), stderr: take(&err) })
}

/// `spawn.start`: the program in a new session (`setsid`), cwd `/`, stdin null, stdout and stderr to the root file
/// `log` (in a writable root) or the null device. No wait: a thread reaps the child. Gives the pid.
pub(crate) fn spawn_start(g: &Grant, program: &str, args: &[String], opts: &Detached) -> Result<u32, String> {
    let what = format!("exec {program}");
    check_program(g, program, args)?;
    check_env(g, &opts.set_env, &what)?;
    let log = match &opts.log {
        Some(p) => {
            let (file, _) = roots::resolve(g, p, Access::Write)?;
            Some(file)
        }
        None => None,
    };
    if let Some(seam) = &g.env.exec_seam {
        seam(&ExecCall { program: program.to_string(), args: args.to_vec(), stdin: Vec::new(), detached: true })?;
        return Ok(0);
    }
    let mut cmd = command(g, program, args)?;
    for (k, v) in &opts.set_env {
        cmd.env(k, v);
    }
    let out = match &log {
        Some(f) => {
            let mut oo = std::fs::OpenOptions::new();
            oo.create(true).append(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                oo.mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
            }
            let file = oo.open(f).map_err(|e| format!("{what}: log: {e}"))?;
            if !file.metadata().map_err(|e| format!("{what}: log: {e}"))?.is_file() {
                return Err(format!("{what}: log: not a regular file"));
            }
            let err = file.try_clone().map_err(|e| format!("{what}: log: {e}"))?;
            (Stdio::from(file), Stdio::from(err))
        }
        None => (Stdio::null(), Stdio::null()),
    };
    cmd.stdin(Stdio::null()).stdout(out.0).stderr(out.1);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.current_dir("/");
        // SAFETY: the closure runs in the child between fork and exec and calls only `setsid`, which is
        // async-signal-safe; it allocates nothing.
        unsafe {
            cmd.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
    }
    let mut child = cmd.spawn().map_err(|e| format!("{what}: cannot start: {e}"))?;
    let pid = child.id();
    std::thread::Builder::new()
        .name("zygo-plugin-reap".into())
        .spawn(move || {
            let _ = child.wait();
        })
        .map_err(|e| format!("{what}: {e}"))?;
    Ok(pid)
}

/// `spawn.which`: the path of a declared program as [`command`] resolves it.
pub(crate) fn which(g: &Grant, program: &str) -> Option<String> {
    if !g.exec.iter().any(|p| p == program) {
        return None;
    }
    resolve(g, program).ok().map(|p| p.to_string_lossy().into_owned())
}

/// The canonical path of the running zygo binary (D44): `current_exe`, made canonical when it can be.
pub(crate) fn zygo_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("exec zygo: the running binary: {e}"))?;
    Ok(std::fs::canonicalize(&exe).unwrap_or(exe))
}

/// The rights checks of a program start: the program is declared in `exec`, and the first argument of `zygo` is in
/// `zygo_verbs` (D44).
fn check_program(g: &Grant, program: &str, args: &[String]) -> Result<(), String> {
    if !g.exec.iter().any(|p| p == program) {
        return Err(format!("exec {program}: not declared in the manifest (exec = [...])"));
    }
    if program == "zygo" && !args.first().is_some_and(|a| g.zygo_verbs.contains(a)) {
        return Err(format!(
            "exec zygo: the first argument {} is not in zygo_verbs ({})",
            args.first().map_or("(none)", String::as_str),
            g.zygo_verbs.join(", ")
        ));
    }
    Ok(())
}

/// Environment variable names that can hijack execution, shells, interpreters, git, or config resolution
/// when set by a plugin to a custom value. Matched case-insensitively.
const REFUSED_ENV_EXACT: &[&str] = &[
    "BASH_ENV",
    "CARGO_HOME",
    "CDPATH",
    "EDITOR",
    "ENV",
    "GCONV_PATH",
    "GIT_ASKPASS",
    "GIT_CONFIG",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_SYSTEM",
    "GIT_EDITOR",
    "GIT_EXEC_PATH",
    "GIT_EXTERNAL_DIFF",
    "GIT_PAGER",
    "GIT_PROXY_COMMAND",
    "GIT_SEQUENCE_EDITOR",
    "GIT_SSH",
    "GIT_SSH_COMMAND",
    "GIT_TEMPLATE_DIR",
    "GLIBC_TUNABLES",
    "GLOBIGNORE",
    "GOFLAGS",
    "HOME",
    "HOSTALIASES",
    "IFS",
    "JAVA_TOOL_OPTIONS",
    "JDK_JAVA_OPTIONS",
    "LOCALDOMAIN",
    "NODE_EXTRA_CA_CERTS",
    "NODE_OPTIONS",
    "NODE_PATH",
    "PAGER",
    "PERL5DB",
    "PERL5LIB",
    "PERL5OPT",
    "PERLLIB",
    "PHPRC",
    "PHP_INI_SCAN_DIR",
    "PROMPT_COMMAND",
    "PS4",
    "RES_OPTIONS",
    "RUBYLIB",
    "RUBYOPT",
    "RUSTC_WORKSPACE_WRAPPER",
    "RUSTC_WRAPPER",
    "SHELLOPTS",
    "SSH_ASKPASS",
    "USERPROFILE",
    "VISUAL",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_DIRS",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "ZDOTDIR",
    "_JAVA_OPTIONS",
];

const REFUSED_ENV_PREFIXES: &[&str] =
    &["BASH_FUNC_", "DYLD_", "GIT_CONFIG_KEY_", "GIT_CONFIG_VALUE_", "GIT_TRACE", "LD_", "LUA_CPATH", "LUA_INIT", "LUA_PATH", "PYTHON"];

/// The `set-env` check of a program start (review R6, 1.0 hardening). Refused, so that no plugin turns a declared
/// program into its own native code:
/// - dynamic-loader, shell, interpreter, git-exec/config, or home/XDG override variables with a value other than
///   zygo's own environment (matched case-insensitively);
/// - `ZYGO_*` variables from non-first-party plugins (and from first-party plugins except `ZYGO_SESSION` matching
///   the calling session id);
/// - a `PATH` other than zygo's own with a folder that is empty, relative, or inside a writable root of the plugin
///   (`data`, `session`, `workspace`, `workspace-cache`), by its path or by its real path.
///
/// A variable with zygo's own value passes: `zygo up` gives tmux the user's environment (D44).
fn check_env(g: &Grant, set_env: &[(String, String)], what: &str) -> Result<(), String> {
    for (k, v) in set_env {
        let own = std::env::var_os(k);
        if own.as_deref() == Some(std::ffi::OsStr::new(v)) {
            continue;
        }
        let upper = k.to_ascii_uppercase();
        if REFUSED_ENV_PREFIXES.iter().any(|p| upper.starts_with(p)) || REFUSED_ENV_EXACT.contains(&upper.as_str()) {
            return Err(format!("{what}: set-env {k}: variable is refused for sandbox safety"));
        }
        if upper.starts_with("ZYGO_") {
            let allowed_session = g.first_party && upper == "ZYGO_SESSION" && *v == g.env.session.id;
            if !allowed_session {
                return Err(format!("{what}: set-env {k}: ZYGO_* variable is refused"));
            }
        }
        if upper == "PATH"
            && let Some(dir) = std::env::split_paths(v).find(|d| !d.is_absolute() || in_writable_root(g, d))
        {
            return Err(format!("{what}: set-env PATH: the folder {} is refused (empty, relative or in a root of the plugin)", dir.display()));
        }
    }
    Ok(())
}

/// Whether the absolute folder `dir` is inside a writable root of the plugin, by its path or its real path.
fn in_writable_root(g: &Grant, dir: &Path) -> bool {
    let mut roots = vec![g.data_root(), g.session_root()];
    if g.fs.contains(&crate::manifest::FsRoot::Workspace) {
        roots.extend(g.env.workspace.clone());
        roots.extend(g.env.workspace_cache.clone());
    }
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let dir_real = real(dir).or_else(|| {
        // A folder that does not exist yet: the real path of its nearest existing parent, then the rest.
        let mut base = dir.to_path_buf();
        let mut rest = Vec::new();
        while !base.exists() {
            rest.push(base.file_name()?.to_os_string());
            base = base.parent()?.to_path_buf();
        }
        let mut r = real(&base)?;
        r.extend(rest.iter().rev());
        Some(r)
    });
    roots
        .iter()
        .any(|root| dir.starts_with(root) || real(root).is_some_and(|r| dir.starts_with(&r) || dir_real.as_ref().is_some_and(|d| d.starts_with(&r))))
}

/// The file of a declared program: `zygo` is the running binary, never a `PATH` lookup (D44); any other name is
/// found on the search `PATH`.
fn resolve(g: &Grant, program: &str) -> Result<PathBuf, String> {
    if program == "zygo" {
        return match &g.env.zygo_program {
            Some(p) => Ok(p.clone()),
            None => zygo_path(),
        };
    }
    let search = g.env.exec_path.clone().or_else(|| std::env::var_os("PATH")).unwrap_or_default();
    find(program, &search).ok_or_else(|| format!("exec {program}: not found on PATH"))
}

/// The command of a declared program, with no shell: a program of `inherit_env` gets zygo's full environment; any
/// other gets only `PATH` (the search path), `HOME`, `LANG` and `TERM` (D44).
fn command(g: &Grant, program: &str, args: &[String]) -> Result<Command, String> {
    let path = resolve(g, program)?;
    let mut cmd = Command::new(path);
    cmd.args(args);
    if !g.inherit_env.iter().any(|p| p == program) {
        let search = g.env.exec_path.clone().or_else(|| std::env::var_os("PATH")).unwrap_or_default();
        cmd.env_clear().env("PATH", &search);
        for key in PASSED {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
    }
    Ok(cmd)
}

/// `git.run`: git through the hardened builder in any absolute folder (D46), or in a folder of a root path
/// (`data/…`), as 1.0.0 gives it.
pub(crate) fn git(g: &Grant, dir: &str, args: &[String], deadline: Option<Duration>) -> Result<ProcessOutput, String> {
    if !g.git {
        return Err("right git is not granted: the manifest does not declare git = true".to_string());
    }
    let folder = if Path::new(dir).is_absolute() { PathBuf::from(dir) } else { roots::resolve(g, dir, Access::Read)?.0 };
    git_ext(g, GitKind::Hardened, Some(&folder.to_string_lossy()), args, &[], Vec::new(), deadline)
}

/// The builder of `git-ext.run` (D46).
#[allow(dead_code)] // made only by the lift of a plugin's argument
#[derive(Debug, Clone, Copy, PartialEq, Eq, wasmtime::component::ComponentType, wasmtime::component::Lift, wasmtime::component::Lower)]
#[component(enum)]
#[repr(u8)]
pub(crate) enum GitKind {
    #[component(name = "hardened")]
    Hardened,
    #[component(name = "repo")]
    Repo,
}

/// The names of `git-ext.run` `set-env` that no value can turn into a program or a config source.
const SET_ENV_PLAIN: [&str; 6] = [
    "GIT_OPTIONAL_LOCKS",
    "GIT_TERMINAL_PROMPT",
    "GIT_CONFIG_NOSYSTEM",
    "GIT_DISCOVERY_ACROSS_FILESYSTEM",
    "GIT_NO_LAZY_FETCH",
    "GIT_NO_REPLACE_OBJECTS",
];

/// The names that point git at a config file or a program: only the empty value or the null device passes.
const SET_ENV_NULL_ONLY: [&str; 3] = ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM", "GIT_ASKPASS"];

/// Whether `git-ext.run` may set `name` to `value` (D46, PH§6.4): a fixed allow-list of the names that first-party
/// plugins pass. A name is compared in upper case, as Windows does. A `GIT_TRACE*` name passes only with a value that
/// turns tracing off (`""`, `0`, `false`, in any case): any other value is a file or socket that git writes. The null
/// device is `/dev/null` on Unix and `NUL` on Windows only: on Unix `NUL` is a relative file that a plugin can write.
fn set_env_allowed(name: &str, value: &str) -> bool {
    let n = name.to_ascii_uppercase();
    if n.starts_with("GIT_TRACE") {
        return value.is_empty() || value == "0" || value.eq_ignore_ascii_case("false");
    }
    if SET_ENV_PLAIN.contains(&n.as_str()) || n == "GIT_CEILING_DIRECTORIES" {
        return true;
    }
    let null_device = if cfg!(windows) { "NUL" } else { "/dev/null" };
    SET_ENV_NULL_ONLY.contains(&n.as_str()) && (value.is_empty() || value == null_device)
}

/// The error of the first `set-env` pair that [`git_ext`] refuses, or `Ok`. A `HOME` passes only inside a root of the
/// plugin (`in_root`) and only when the same list sets `GIT_CONFIG_GLOBAL` to an allowed null value, so git reads no
/// `<root>/.gitconfig` that the plugin wrote.
fn check_set_env(set_env: &[(String, String)], in_root: impl Fn(&Path) -> bool) -> Result<(), String> {
    for (k, v) in set_env {
        if k == "HOME" {
            if !in_root(Path::new(v)) {
                return Err(format!("git: HOME {v} is not a folder inside a root of the plugin"));
            }
            let null_global = set_env.iter().any(|(k, v)| k.eq_ignore_ascii_case("GIT_CONFIG_GLOBAL") && set_env_allowed(k, v));
            if !null_global {
                return Err(format!("git: set-env HOME={v} is not allowed without GIT_CONFIG_GLOBAL set to the null device"));
            }
        } else if !set_env_allowed(k, v) {
            return Err(format!("git: set-env {k}={v} is not allowed: a name outside the allow-list, or a program or config file value"));
        }
    }
    Ok(())
}

/// `git-ext.run`: git through the chosen builder, in an absolute folder or none; `set-env` holds only the names of
/// [`set_env_allowed`] and a `HOME` that is a folder inside one of the plugin's roots, with `GIT_CONFIG_GLOBAL` set to
/// the null device in the same list ([`check_set_env`], D46).
pub(crate) fn git_ext(
    g: &Grant,
    builder: GitKind,
    dir: Option<&str>,
    args: &[String],
    set_env: &[(String, String)],
    stdin: Vec<u8>,
    deadline: Option<Duration>,
) -> Result<ProcessOutput, String> {
    if !g.git {
        return Err("right git is not granted: the manifest does not declare git = true".to_string());
    }
    let folder = match dir {
        Some(d) => {
            let p = PathBuf::from(d);
            if !p.is_absolute() {
                return Err(format!("git: {d} is not an absolute path"));
            }
            if !p.is_dir() {
                return Err(format!("git: {d} is not a folder"));
            }
            Some(p)
        }
        None => None,
    };
    check_set_env(set_env, |p| roots::inside_a_root(g, p))?;
    let mut cmd = match builder {
        GitKind::Hardened => (g.env.git)(folder.as_deref().unwrap_or(Path::new("/"))),
        GitKind::Repo => zygo_config::repo_file::git_command_for(std::ffi::OsStr::new("git")),
    };
    match &folder {
        Some(f) => {
            cmd.current_dir(f);
        }
        None if builder == GitKind::Hardened => {
            cmd.current_dir("/");
        }
        None => {}
    }
    cmd.args(args);
    for (k, v) in set_env {
        cmd.env(k, v);
    }
    run(cmd, stdin, deadline, "git")
}

/// The limit of a `git-ext.run-until` call: the sooner of the call's limit `deadline` (`None` in CLI mode) and the
/// plugin's own bound `timeout_ms` (PH-22: the git bound of mail sync, S§8.7).
pub(crate) fn until(deadline: Option<Duration>, timeout_ms: u64) -> Option<Duration> {
    let own = Duration::from_millis(timeout_ms);
    Some(deadline.map_or(own, |d| d.min(own)))
}

/// The file of a program name on a search path. A name with a path separator is not a program name; a relative
/// entry of the search path is skipped, so the working folder is never searched.
fn find(program: &str, search: &OsString) -> Option<PathBuf> {
    if program.is_empty() || program == "." || program == ".." || program.contains(['/', '\\']) {
        return None;
    }
    std::env::split_paths(search).filter(|dir| dir.is_absolute()).find_map(|dir| candidates(&dir, program).into_iter().find(|p| runnable(p)))
}

#[cfg(unix)]
fn candidates(dir: &Path, program: &str) -> Vec<PathBuf> {
    vec![dir.join(program)]
}

#[cfg(not(unix))]
fn candidates(dir: &Path, program: &str) -> Vec<PathBuf> {
    vec![dir.join(format!("{program}.exe")), dir.join(program)]
}

#[cfg(unix)]
fn runnable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn runnable(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && p.is_file()
}

/// Read a pipe on a thread: the first [`MAX_OUTPUT`] bytes, and whether there was more. The rest is read and
/// dropped, so the program does not block on a full pipe.
fn reader(pipe: Option<impl Read + Send + 'static>, tx: mpsc::Sender<(bool, Vec<u8>, bool)>, stdout: bool) {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut over = false;
        if let Some(mut p) = pipe {
            let _ = (&mut p).take(MAX_OUTPUT).read_to_end(&mut buf);
            over = std::io::copy(&mut p, &mut std::io::sink()).is_ok_and(|n| n > 0);
        }
        let _ = tx.send((stdout, buf, over));
    });
}

/// The status of a command with zygo's stdin, stdout and stderr (`terminal = true`, CLI mode): the output holds no
/// bytes. Past `deadline` the program is killed.
fn run_terminal(mut cmd: Command, deadline: Option<Duration>, what: &str) -> Result<ProcessOutput, String> {
    let end = deadline.and_then(|d| Instant::now().checked_add(d));
    cmd.stdin(Stdio::inherit()).stdout(Stdio::inherit()).stderr(Stdio::inherit());
    let mut child = cmd.spawn().map_err(|e| format!("{what}: cannot start: {e}"))?;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(ProcessOutput { status: status.code().unwrap_or(-1), stdout: Vec::new(), stderr: Vec::new() }),
            Ok(None) if end.is_none_or(|e| Instant::now() < e) => std::thread::sleep(Duration::from_millis(2)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{what}: past the time limit of {} ms; stopped", deadline.unwrap_or_default().as_millis()));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{what}: {e}"));
            }
        }
    }
}

/// Run a command with `stdin` as its input, and take its status and output. Past `deadline` the process group is
/// killed; `None` is no limit (CLI mode, D43).
fn run(mut cmd: Command, stdin: Vec<u8>, deadline: Option<Duration>, what: &str) -> Result<ProcessOutput, String> {
    let end = deadline.and_then(|d| Instant::now().checked_add(d));
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd.spawn().map_err(|e| format!("{what}: cannot start: {e}"))?;
    if let Some(mut pipe) = child.stdin.take() {
        std::thread::spawn(move || {
            let _ = pipe.write_all(&stdin);
        });
    }
    let (tx, rx) = mpsc::channel();
    reader(child.stdout.take(), tx.clone(), true);
    reader(child.stderr.take(), tx, false);

    let late = || format!("{what}: past the time limit of {} ms; stopped", deadline.unwrap_or_default().as_millis());
    let kill_all = |c: &mut std::process::Child| {
        #[cfg(unix)]
        kill_group(c);
        let _ = c.kill();
        let _ = c.wait();
    };
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if end.is_none_or(|e| Instant::now() < e) => std::thread::sleep(Duration::from_millis(2)),
            Ok(None) => {
                kill_all(&mut child);
                return Err(late());
            }
            Err(e) => {
                kill_all(&mut child);
                return Err(format!("{what}: {e}"));
            }
        }
    };
    let mut out = ProcessOutput { status: status.code().unwrap_or(-1), stdout: Vec::new(), stderr: Vec::new() };
    for _ in 0..2 {
        let got = match end {
            Some(e) => rx.recv_timeout(e.saturating_duration_since(Instant::now())).map_err(|_| {
                #[cfg(unix)]
                kill_group(&child);
                late()
            }),
            None => rx.recv().map_err(|_| late()),
        };
        let (is_stdout, bytes, over) = got?;
        if over {
            return Err(format!("{what}: output larger than {MAX_OUTPUT} bytes"));
        }
        if is_stdout {
            out.stdout = bytes;
        } else {
            out.stderr = bytes;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod set_env_tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

    #[test]
    fn home_passes_only_with_the_null_device_as_global_config() {
        let root = |p: &Path| p.starts_with("/root");
        let e = check_set_env(&pairs(&[("HOME", "/root/h")]), root).expect_err("HOME alone");
        assert!(e.contains("GIT_CONFIG_GLOBAL"), "{e}");
        assert!(check_set_env(&pairs(&[("HOME", "/root/h"), ("GIT_CONFIG_GLOBAL", "/root/h/.gitconfig")]), root).is_err());
        assert!(check_set_env(&pairs(&[("GIT_CONFIG_GLOBAL", NULL), ("HOME", "/root/h")]), root).is_ok());
        assert!(check_set_env(&pairs(&[("HOME", "/root/h"), ("GIT_CONFIG_GLOBAL", "")]), root).is_ok());
        assert!(check_set_env(&pairs(&[("HOME", "/other"), ("GIT_CONFIG_GLOBAL", NULL)]), root).is_err());
    }
}
