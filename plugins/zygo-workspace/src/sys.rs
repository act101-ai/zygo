//! The system calls of the moved workspace code (PH-23), in one place. On the build machine (the tests of the moved
//! code) each one is the call of the core: `std::process`, `std::fs`, the core's file lock. In the component each one
//! is the host import that gives the same fact (`crates/zygo-plugin-host/wit/host.wit`): git through `git-ext` with
//! the repository-query builder, programs through `spawn`, the OS lock through `lock`, the member sessions through
//! `sessions`, the approvals through `approvals`, process facts and canonical paths through `probe`.

use std::path::{Path, PathBuf};
use std::time::Instant;

/// The text of a host error of a program stopped at its limit (`crates/zygo-plugin-host/src/imports/process.rs`).
pub const PAST_LIMIT: &str = "past the time limit";

/// The status of a program that the kernel reaped itself: the host cannot know it (`spawn.run-until`).
pub const UNKNOWN_STATUS: i32 = i32::MIN;

/// The end of a program that ran: its exit code (`None`: unknown, or ended by a signal), stdout and stderr.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ran {
    pub code: Option<i32>,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}

impl Ran {
    /// Exit code 0.
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// A program start: the program name (a name that the manifest declares: `git` is run through `git-ext`), its
/// arguments, the variables set and removed on top of the environment, its folder and its stdin.
#[derive(Debug, Clone, Default)]
pub struct Prog {
    pub program: String,
    pub args: Vec<String>,
    pub set_env: Vec<(String, String)>,
    pub unset_env: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub stdin: Vec<u8>,
}

impl Prog {
    pub fn new(program: &str) -> Prog {
        Prog { program: program.to_string(), ..Prog::default() }
    }

    pub fn arg(mut self, a: impl AsRef<str>) -> Prog {
        self.args.push(a.as_ref().to_string());
        self
    }

    pub fn args<I: IntoIterator<Item = S>, S: AsRef<str>>(mut self, args: I) -> Prog {
        self.args.extend(args.into_iter().map(|a| a.as_ref().to_string()));
        self
    }

    pub fn env(mut self, k: &str, v: impl AsRef<str>) -> Prog {
        self.set_env.push((k.to_string(), v.as_ref().to_string()));
        self
    }

    pub fn env_remove(mut self, k: &str) -> Prog {
        self.unset_env.push(k.to_string());
        self
    }

    pub fn current_dir(mut self, d: &Path) -> Prog {
        self.cwd = Some(d.to_path_buf());
        self
    }
}

/// The path of the program `name` (a program of the manifest's `exec`): the first in the absolute entries of `PATH`
/// on the build machine (`which`); in the component the path that the host resolves (`spawn.which`). `None` when it is
/// not found.
pub fn program(name: &str) -> Option<PathBuf> {
    #[cfg(target_arch = "wasm32")]
    return crate::bindings::zygo::host1_1_0::spawn::which(name).map(PathBuf::from);
    #[cfg(not(target_arch = "wasm32"))]
    program_in(name, std::env::var_os("PATH").as_deref())
}

/// The first `name` in the absolute entries of the search path `path` (a relative or empty entry is not searched);
/// `None` with no path or no absolute entry. The build-machine form of [`program`].
#[cfg(not(target_arch = "wasm32"))]
pub fn program_in(name: &str, path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let entries: Vec<PathBuf> = std::env::split_paths(path?).filter(|p| p.is_absolute()).collect();
    if entries.is_empty() {
        return None;
    }
    let joined = std::env::join_paths(entries).ok()?;
    which_in(name, &joined)
}

/// The first file `name` with an execute bit (unix) in the folders of the search path `path`.
#[cfg(not(target_arch = "wasm32"))]
fn which_in(name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    std::env::split_paths(path).map(|d| d.join(name)).find(|p| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        }
        #[cfg(not(unix))]
        {
            p.is_file()
        }
    })
}

/// A folder is at `p`, links followed. In the component: `probe.stat` of `p` (a path outside the roots too).
pub fn is_dir(p: &Path) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        use crate::bindings::zygo::host1_1_0::probe;
        return probe::stat(&p.to_string_lossy(), true).is_some_and(|m| m.kind == probe::Kind::Dir);
    }
    #[cfg(not(target_arch = "wasm32"))]
    std::fs::metadata(p).is_ok_and(|m| m.is_dir())
}

/// The text of `<proc_dir>/<pid>/cgroup`, at most 64 KiB, UTF-8; `None` when it cannot be read, is longer or is not
/// UTF-8. In the component: `probe.cgroup` (a WASI guest cannot open `/proc`).
pub fn cgroup_text(proc_dir: &Path, pid: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = proc_dir;
        return crate::bindings::zygo::host1_1_0::probe::cgroup(pid);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::io::Read;
        const CGROUP_MAX: u64 = 64 * 1024;
        let mut bytes = Vec::new();
        std::fs::File::open(proc_dir.join(pid).join("cgroup")).ok()?.take(CGROUP_MAX + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > CGROUP_MAX {
            return None;
        }
        String::from_utf8(bytes).ok()
    }
}

/// Nothing is at `p`, no link followed (`lstat` gives `NotFound`). In the component: `probe.stat` of `p` gives none.
pub fn missing(p: &Path) -> bool {
    #[cfg(target_arch = "wasm32")]
    return crate::bindings::zygo::host1_1_0::probe::stat(&p.to_string_lossy(), false).is_none();
    #[cfg(not(target_arch = "wasm32"))]
    matches!(std::fs::symlink_metadata(p), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// The time left until `deadline`, in ms; 0 when it is past.
pub fn ms_until(deadline: Instant) -> u64 {
    deadline.saturating_duration_since(Instant::now()).as_millis().min(u128::from(u64::MAX)) as u64
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::io::Read;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use super::{Prog, Ran};

    /// `p` until `deadline`, in its own process group (unix): `Err("timed out")` past it (the group is killed),
    /// `Err("tool not found")` when it does not start.
    pub fn run(p: &Prog, deadline: Instant) -> Result<Ran, String> {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("timed out".into());
        }
        let mut c = Command::new(&p.program);
        c.args(&p.args);
        for k in &p.unset_env {
            c.env_remove(k);
        }
        for (k, v) in &p.set_env {
            c.env(k, v);
        }
        if let Some(d) = &p.cwd {
            c.current_dir(d);
        }
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut c, 0);
        c.stdin(if p.stdin.is_empty() { Stdio::null() } else { Stdio::piped() }).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|_| "tool not found".to_string())?;
        if let Some(mut i) = child.stdin.take() {
            let input = p.stdin.clone();
            std::thread::spawn(move || {
                let _ = std::io::Write::write_all(&mut i, &input);
            });
        }
        let (Some(mut stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("failed".into());
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = stdout.read_to_end(&mut b);
            let _ = tx.send(b);
        });
        let (etx, erx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = (&mut stderr).take(64 * 1024).read_to_end(&mut b);
            let _ = std::io::copy(&mut stderr, &mut std::io::sink());
            let _ = etx.send(b);
        });
        let kill = |child: &mut std::process::Child| {
            #[cfg(unix)]
            // SAFETY: a plain `kill` of the child's own process group (`process_group(0)` above).
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.kill();
            let _ = child.wait();
        };
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break Some(st),
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
                #[cfg(unix)]
                Err(e) if e.raw_os_error() == Some(libc::ECHILD) => break None,
                _ => {
                    kill(&mut child);
                    return Err("timed out".into());
                }
            }
        };
        let left = deadline.saturating_duration_since(Instant::now());
        let Ok(out) = rx.recv_timeout(left) else {
            kill(&mut child);
            return Err("timed out".into());
        };
        let err = erx.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap_or_default();
        Ok(Ran { code: status.and_then(|s| s.code()), out, err })
    }

    /// `p` started in a new session with stdin null, cwd `/` and its output to `log` (none: the null device); not
    /// waited for. The pid.
    pub fn start(p: &Prog, log: Option<&Path>) -> Result<u32, String> {
        let mut c = Command::new(&p.program);
        c.args(&p.args).current_dir("/").stdin(Stdio::null());
        for k in &p.unset_env {
            c.env_remove(k);
        }
        for (k, v) in &p.set_env {
            c.env(k, v);
        }
        match log {
            Some(l) => {
                let f = std::fs::OpenOptions::new().create(true).append(true).open(l).map_err(|e| e.to_string())?;
                let g = f.try_clone().map_err(|e| e.to_string())?;
                c.stdout(f).stderr(g);
            }
            None => {
                c.stdout(Stdio::null()).stderr(Stdio::null());
            }
        }
        #[cfg(unix)]
        // SAFETY: `setsid` in the child before exec; it touches no memory of the parent.
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut c, || {
                libc::setsid();
                Ok(())
            });
        }
        let child = c.spawn().map_err(|e| e.to_string())?;
        let id = child.id();
        std::thread::spawn(move || {
            let mut child = child;
            let _ = child.wait();
        });
        Ok(id)
    }

    pub fn canonical(p: &Path) -> std::io::Result<PathBuf> {
        p.canonicalize()
    }

    pub fn cwd() -> std::io::Result<PathBuf> {
        std::env::current_dir()
    }

    pub fn current_exe() -> std::io::Result<PathBuf> {
        std::env::current_exe()
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    use super::{ms_until, Prog, Ran, PAST_LIMIT, UNKNOWN_STATUS};
    use crate::bindings::zygo::host1_1_0::{git_ext, invocation, probe, spawn};

    fn ran(status: i32, out: Vec<u8>, err: Vec<u8>) -> Ran {
        Ran { code: (status != UNKNOWN_STATUS).then_some(status), out, err }
    }

    fn reason(e: String) -> String {
        if e.contains(PAST_LIMIT) {
            "timed out".into()
        } else {
            "tool not found".into()
        }
    }

    /// `git` through `git-ext.run-until` with the repository-query builder of the core; every other program through
    /// `spawn.run-until`, in its own process group (the host kills the group at the stop).
    pub fn run(p: &Prog, deadline: Instant) -> Result<Ran, String> {
        let ms = ms_until(deadline);
        if ms == 0 {
            return Err("timed out".into());
        }
        if p.program == "git" {
            let dir = p.cwd.as_ref().map(|d| d.to_string_lossy().into_owned());
            let env: Vec<(String, String)> = p.set_env.iter().filter(|(k, _)| k.starts_with("GIT_")).cloned().collect();
            return git_ext::run_until(git_ext::Builder::Repo, dir.as_deref(), &p.args, &env, &p.stdin, ms)
                .map(|o| ran(o.status, o.stdout, o.stderr))
                .map_err(reason);
        }
        let opts = spawn::Options {
            cwd: p.cwd.as_ref().map(|d| d.to_string_lossy().into_owned()),
            set_env: p.set_env.clone(),
            unset_env: p.unset_env.clone(),
            terminal: false,
        };
        spawn::run_until(&p.program, &p.args, &p.stdin, &opts, ms).map(|o| ran(o.status, o.stdout, o.stderr)).map_err(reason)
    }

    /// `spawn.start`: a new session, cwd `/`, stdin null; `log` is a path in a root.
    pub fn start(p: &Prog, log: Option<&Path>) -> Result<u32, String> {
        let d = spawn::Detached { log: log.map(|l| l.to_string_lossy().into_owned()), set_env: p.set_env.clone() };
        spawn::start(&p.program, &p.args, &d)
    }

    /// `probe.realpath`.
    pub fn canonical(p: &Path) -> std::io::Result<PathBuf> {
        probe::realpath(&p.to_string_lossy()).map(PathBuf::from).ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
    }

    /// `invocation.cwd`: the folder of the zygo process of the call.
    pub fn cwd() -> std::io::Result<PathBuf> {
        Ok(PathBuf::from(invocation::cwd()))
    }

    /// `spawn.zygo-path`: the running zygo binary.
    pub fn current_exe() -> std::io::Result<PathBuf> {
        Ok(PathBuf::from(spawn::zygo_path()))
    }
}

/// The exit status of a program that the component ran: its exit code.
#[cfg(target_arch = "wasm32")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitStatus(pub i32);

#[cfg(target_arch = "wasm32")]
impl ExitStatus {
    pub fn success(&self) -> bool {
        self.0 == 0
    }

    pub fn code(&self) -> Option<i32> {
        Some(self.0)
    }
}

#[cfg(target_arch = "wasm32")]
impl std::fmt::Display for ExitStatus {
    /// The text of std's `ExitStatus` on unix for an exit code.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "exit status: {}", self.0)
    }
}

/// The part of `std::process::Command` that the moved code uses, for the component: the program is run through
/// `spawn` (a declared program of `exec`). `env_clear` cannot clear the host's base environment of a program of
/// `inherit_env` (zygo's own); it removes the names that [`crate::env::cleaned`] takes out of zygo's environment (the
/// one caller of `env_clear`, `new_session`, passes that cleaned environment), and the caller's `envs` are set on top.
#[cfg(target_arch = "wasm32")]
#[derive(Debug, Clone)]
pub struct Command {
    pub prog: Prog,
    clear: bool,
}

#[cfg(target_arch = "wasm32")]
impl Command {
    /// The host runs a program of `exec` by its declared name and finds it itself; the component names a program by
    /// the path that `spawn.which` gave ([`program`]), so the last part of the path is the name that is run.
    pub fn new(program: impl AsRef<std::ffi::OsStr>) -> Command {
        let p = Path::new(program.as_ref());
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned());
        Command { prog: Prog::new(&name), clear: false }
    }

    pub fn arg(&mut self, a: impl AsRef<std::ffi::OsStr>) -> &mut Command {
        self.prog.args.push(a.as_ref().to_string_lossy().into_owned());
        self
    }

    pub fn args<I: IntoIterator<Item = S>, S: AsRef<std::ffi::OsStr>>(&mut self, args: I) -> &mut Command {
        for a in args {
            self.arg(a);
        }
        self
    }

    pub fn env(&mut self, k: impl AsRef<std::ffi::OsStr>, v: impl AsRef<std::ffi::OsStr>) -> &mut Command {
        let k = k.as_ref().to_string_lossy().into_owned();
        self.prog.unset_env.retain(|u| *u != k);
        self.prog.set_env.push((k, v.as_ref().to_string_lossy().into_owned()));
        self
    }

    pub fn envs<I, K, V>(&mut self, vars: I) -> &mut Command
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<std::ffi::OsStr>,
        V: AsRef<std::ffi::OsStr>,
    {
        for (k, v) in vars {
            self.env(k, v);
        }
        self
    }

    pub fn env_remove(&mut self, k: impl AsRef<std::ffi::OsStr>) -> &mut Command {
        let k = k.as_ref().to_string_lossy().into_owned();
        self.prog.set_env.retain(|(s, _)| *s != k);
        self.prog.unset_env.push(k);
        self
    }

    pub fn env_clear(&mut self) -> &mut Command {
        self.clear = true;
        self.prog.set_env.clear();
        self.prog.unset_env.clear();
        self
    }

    pub fn current_dir(&mut self, d: impl AsRef<Path>) -> &mut Command {
        self.prog.cwd = Some(d.as_ref().to_path_buf());
        self
    }

    /// The options of `spawn` for this command.
    pub fn options(&self, terminal: bool) -> crate::bindings::zygo::host1_1_0::spawn::Options {
        let mut unset = self.prog.unset_env.clone();
        if self.clear {
            // The rule of `env::cleaned` on the host's base environment (zygo's own, `inherit_env`): its names always,
            // and the names of an agent's launch when `ZYGO_SESSION` is set (inside an agent).
            let inside = std::env::var_os("ZYGO_SESSION").is_some();
            let set = |n: &&str| self.prog.set_env.iter().any(|(k, _)| k == n);
            let agent: &[&str] = if inside { crate::env::REMOVE_INSIDE_AGENT } else { &[] };
            unset.extend(crate::env::REMOVE_ALWAYS.iter().chain(agent).filter(|n| !set(n)).map(|n| n.to_string()));
        }
        crate::bindings::zygo::host1_1_0::spawn::Options {
            cwd: self.prog.cwd.as_ref().map(|d| d.to_string_lossy().into_owned()),
            set_env: self.prog.set_env.clone(),
            unset_env: unset,
            terminal,
        }
    }

    /// Runs the program with zygo's stdin, stdout and stderr (CLI mode) and waits for it.
    pub fn status(&mut self) -> std::io::Result<ExitStatus> {
        crate::bindings::zygo::host1_1_0::spawn::run(&self.prog.program, &self.prog.args, &[], &self.options(true))
            .map(|o| ExitStatus(o.status))
            .map_err(std::io::Error::other)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{canonical, current_exe, cwd, run, start};
#[cfg(target_arch = "wasm32")]
pub use wasm::{canonical, current_exe, cwd, run, start};
