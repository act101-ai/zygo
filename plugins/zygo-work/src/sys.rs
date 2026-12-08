//! The system calls of the moved work code (PH-24), in one place; the copy of `plugins/zygo-workspace/src/sys.rs`
//! (PH-23). On the build machine (the tests of the moved code) each one is the call of the core: `std::process`,
//! `std::fs`. In the component each one is the host import that gives the same fact: git through `git-ext` with the
//! repository-query builder (the one program of the moved code), canonical paths, folder lists and file kinds through
//! `probe`, and a file outside the roots through `work-units.read-tail` (at most 256 KiB, its last bytes).

use std::path::{Path, PathBuf};
use std::time::Instant;

/// The text of a host error of a program stopped at its limit (`crates/zygo-plugin-host/src/imports/process.rs`).
pub const PAST_LIMIT: &str = "past the time limit";

/// The status of a program that the kernel reaped itself: the host cannot know it (`git-ext.run-until`).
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

    pub fn canonical(p: &Path) -> std::io::Result<PathBuf> {
        p.canonicalize()
    }

    pub fn cwd() -> std::io::Result<PathBuf> {
        std::env::current_dir()
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    use super::{ms_until, Prog, Ran, PAST_LIMIT, UNKNOWN_STATUS};
    use crate::bindings::zygo::host1_1_0::{git_ext, invocation, probe};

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

    /// `git` through `git-ext.run-until` with the repository-query builder of the core. The component runs no other
    /// program (the manifest declares no `exec`): any other is not found.
    pub fn run(p: &Prog, deadline: Instant) -> Result<Ran, String> {
        let ms = ms_until(deadline);
        if ms == 0 {
            return Err("timed out".into());
        }
        if p.program != "git" {
            return Err("tool not found".into());
        }
        let dir = p.cwd.as_ref().map(|d| d.to_string_lossy().into_owned());
        let env: Vec<(String, String)> = p.set_env.iter().filter(|(k, _)| k.starts_with("GIT_")).cloned().collect();
        git_ext::run_until(git_ext::Builder::Repo, dir.as_deref(), &p.args, &env, &p.stdin, ms)
            .map(|o| ran(o.status, o.stdout, o.stderr))
            .map_err(reason)
    }

    /// `probe.realpath`.
    pub fn canonical(p: &Path) -> std::io::Result<PathBuf> {
        probe::realpath(&p.to_string_lossy()).map(PathBuf::from).ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
    }

    /// `invocation.cwd`: the folder of the zygo process of the call.
    pub fn cwd() -> std::io::Result<PathBuf> {
        Ok(PathBuf::from(invocation::cwd()))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{canonical, cwd, run};
#[cfg(target_arch = "wasm32")]
pub use wasm::{canonical, cwd, run};

/// The text of the file at the absolute path `p`. In the component: through the roots (the session folder and the
/// repository are preopened under their host paths), else `work-units.read-tail` (at most its last 256 KiB).
pub fn read_to_string(p: &Path) -> std::io::Result<String> {
    match std::fs::read_to_string(p) {
        #[cfg(target_arch = "wasm32")]
        Err(e) if e.kind() != std::io::ErrorKind::InvalidData => {
            crate::bindings::zygo::host1_1_0::work_units::read_tail(&p.to_string_lossy(), 256 * 1024).ok_or(e)
        }
        r => r,
    }
}

/// The entries of the folder at the absolute path `p`, each a full path (`probe.list-dir` in the component).
pub fn read_dir(p: &Path) -> Vec<PathBuf> {
    #[cfg(target_arch = "wasm32")]
    {
        crate::bindings::zygo::host1_1_0::probe::list_dir(&p.to_string_lossy())
            .map(|v| v.into_iter().map(|(n, _)| p.join(n)).collect())
            .unwrap_or_default()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect()
    }
}

/// The kind of the thing at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    Link,
    Other,
}

/// The kind of the thing at the absolute path `p`, the last link followed when `follow`; none when nothing is there
/// or the path cannot be examined (`Err` with the error kind). In the component: `probe.stat`.
pub fn kind(p: &Path, follow: bool) -> Result<Kind, std::io::ErrorKind> {
    #[cfg(target_arch = "wasm32")]
    {
        use crate::bindings::zygo::host1_1_0::probe;
        match probe::stat(&p.to_string_lossy(), follow) {
            Some(m) => Ok(match m.kind {
                probe::Kind::File => Kind::File,
                probe::Kind::Dir => Kind::Dir,
                probe::Kind::Link => Kind::Link,
                _ => Kind::Other,
            }),
            None => Err(std::io::ErrorKind::NotFound),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let m = if follow { std::fs::metadata(p) } else { std::fs::symlink_metadata(p) }.map_err(|e| e.kind())?;
        Ok(if m.file_type().is_symlink() {
            Kind::Link
        } else if m.is_file() {
            Kind::File
        } else if m.is_dir() {
            Kind::Dir
        } else {
            Kind::Other
        })
    }
}

/// The number of hard links of the existing path `p`, no link followed at `p` (`probe.link-count` in the component);
/// none for a path that is not there or a system with no link count.
pub fn link_count(p: &Path) -> Option<u32> {
    #[cfg(target_arch = "wasm32")]
    return crate::bindings::zygo::host1_2_0::probe::link_count(&p.to_string_lossy(), false);
    #[cfg(all(unix, not(target_arch = "wasm32")))]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::symlink_metadata(p).ok().and_then(|m| u32::try_from(m.nlink()).ok())
    }
    #[cfg(all(not(unix), not(target_arch = "wasm32")))]
    {
        let _ = p;
        None
    }
}

/// The link text at the absolute path `p` (`probe.read-link` in the component).
pub fn read_link(p: &Path) -> Option<PathBuf> {
    #[cfg(target_arch = "wasm32")]
    return crate::bindings::zygo::host1_1_0::probe::read_link(&p.to_string_lossy()).map(PathBuf::from);
    #[cfg(not(target_arch = "wasm32"))]
    std::fs::read_link(p).ok()
}

/// At most `max` + 1 first bytes of the regular file at the absolute path `p`, with no link followed at `p`
/// (`work-units.read-file` in the component). `Err(NotFound)` when nothing is there; `Err(InvalidInput)` for a thing
/// that is not a regular file; any other error kind for a file that cannot be read.
pub fn read_file(p: &Path, max: u64) -> Result<Vec<u8>, std::io::ErrorKind> {
    #[cfg(target_arch = "wasm32")]
    {
        use crate::bindings::zygo::host1_1_0::work_units::{self, ReadError};
        work_units::read_file(&p.to_string_lossy(), max).map_err(|e| match e {
            ReadError::NotFound => std::io::ErrorKind::NotFound,
            ReadError::NotAFile => std::io::ErrorKind::InvalidInput,
            ReadError::Unreadable => std::io::ErrorKind::Other,
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::io::Read;
        let m = std::fs::symlink_metadata(p).map_err(|e| e.kind())?;
        if !m.is_file() {
            return Err(std::io::ErrorKind::InvalidInput);
        }
        let mut bytes = Vec::new();
        std::fs::File::open(p).map_err(|e| e.kind())?.take(max.saturating_add(1)).read_to_end(&mut bytes).map_err(|e| e.kind())?;
        Ok(bytes)
    }
}
