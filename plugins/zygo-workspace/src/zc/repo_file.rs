//! The git helpers of `repo_file` (`crates/zygo-config/src/repo_file.rs`) that the moved workspace code uses (PH-23):
//! the absent-message rule, the repository-query environment of a git call, the bounded run with a stdout cap and the
//! TOML syntax error text. A git call goes through `crate::sys::run` (`git-ext` with the repository-query builder in
//! the component).

use std::path::Path;
use std::time::Instant;

use crate::sys::{self, Prog};

/// A multi-line error as one line.
pub(crate) fn one_line(e: &dyn std::fmt::Display) -> String {
    e.to_string().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A TOML syntax error of `text` as `TOML parse error at line L, column C: <message>`. The error's own text quotes the
/// source line, which can hold a secret (C3); only its message and position are kept.
pub fn syntax_error(text: &str, message: &str, span: Option<std::ops::Range<usize>>) -> String {
    let msg = one_line(&message);
    let Some(at) = span.map(|r| r.start.min(text.len())) else { return format!("TOML parse error: {msg}") };
    let before = text.get(..at).unwrap_or(text);
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    format!("TOML parse error at line {line}, column {column}: {msg}")
}

pub const REPO_FILE_MAX: usize = 65536;

/// The stderr messages (under `LC_ALL=C`) of a `git` call that exits non-zero because the thing asked for is not there:
/// no repository, no `origin/HEAD` symbolic ref, no such branch, no `.zygo.toml` in it. Any other failure is a failed read.
pub const GIT_ABSENT: [&str; 5] =
    ["not a git repository (or any", "is not a symbolic ref", "invalid object name", "does not exist in", "exists on disk, but not in"];

/// git's second line when repository discovery stops at a mount point (the first: `not a git repository (or any parent
/// up to mount point <dir>)`).
const BOUNDARY: &str = "Stopping at filesystem boundary (GIT_DISCOVERY_ACROSS_FILESYSTEM not set).";

/// True when `stderr` of a non-zero `git` exit is exactly one line holding one of [`GIT_ABSENT`], or exactly the
/// mount-point pair (that first line, then [`BOUNDARY`]). Any other line (e.g. `warning: ignoring broken ref …`) makes
/// it a failed read (fail closed).
pub fn git_absent(stderr: &str) -> bool {
    let text = stderr.trim_end_matches(['\n', '\r']);
    match text.split_once('\n') {
        None => GIT_ABSENT.iter().any(|m| text.contains(m)),
        Some((first, second)) => {
            first.contains("not a git repository (or any parent up to mount point ") && second.trim_end_matches('\r') == BOUNDARY
        }
    }
}

/// The caller's repository-selecting variables: a `git` child never gets them, so `-C <dir>` alone picks the repository.
pub const GIT_ENV_CLEARED: [&str; 7] =
    ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_NAMESPACE", "GIT_COMMON_DIR"];

/// `git` with [`GIT_ENV_CLEARED`] and every `GIT_CONFIG*` variable removed and `LC_ALL=C` (the [`GIT_ABSENT`] messages
/// are matched in English); environment on the child only.
#[cfg(not(target_arch = "wasm32"))]
pub fn git_command() -> std::process::Command {
    git_command_for(std::ffi::OsStr::new("git"))
}

/// [`git_command`] with `program` in place of `git` (a test's fake `git`).
#[cfg(not(target_arch = "wasm32"))]
pub fn git_command_for(program: &std::ffi::OsStr) -> std::process::Command {
    let mut c = std::process::Command::new(program);
    for k in GIT_ENV_CLEARED {
        c.env_remove(k);
    }
    for (k, _) in std::env::vars_os() {
        if k.to_str().is_some_and(|k| k.starts_with("GIT_CONFIG")) {
            c.env_remove(k);
        }
    }
    c.env("LC_ALL", "C");
    c
}

/// [`git_command_for`] as a [`Prog`]: `git` with [`GIT_ENV_CLEARED`] removed and `LC_ALL=C`. The `GIT_CONFIG*`
/// variables of the environment are removed too (the component's environment holds none; the host's builder clears
/// them).
pub fn git_prog() -> Prog {
    let mut p = Prog::new("git");
    for k in GIT_ENV_CLEARED {
        p = p.env_remove(k);
    }
    #[cfg(not(target_arch = "wasm32"))]
    for (k, _) in std::env::vars_os() {
        if let Some(k) = k.to_str().filter(|k| k.starts_with("GIT_CONFIG")) {
            p = p.env_remove(k);
        }
    }
    p.env("LC_ALL", "C")
}

/// A finished `git` call: exit code, stdout and up to 64 KiB of stderr.
pub struct GitOut {
    pub code: Option<i32>,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}

/// A `git` call run to its end, or one whose stdout was past its cap, with the first `cap + 1` bytes of stdout.
pub enum Ran {
    Done(GitOut),
    Larger(Vec<u8>),
}

/// The reason of a call whose stdout is above `cap` bytes.
pub fn output_larger(cap: usize) -> String {
    format!("output larger than {cap} bytes")
}

/// `<git> -C <repo> <args>` (`git`: [`git_prog`] with more environment set), run to its end: a reason when it does not
/// start (`tool not found`) or does not finish by `deadline` (`timed out`). With `cap`, at most `cap` bytes of stdout
/// are kept: past that the call gives [`output_larger`] (R§6.1 step 4).
pub fn git_out_with(git: Prog, repo: &Path, args: &[&str], deadline: Instant, cap: Option<usize>) -> Result<GitOut, String> {
    match run_capped(git, repo, args, deadline, cap)? {
        Ran::Done(o) => Ok(o),
        Ran::Larger(head) => Err(output_larger(head.len() - 1)),
    }
}

/// [`git_out_with`], with a stdout past `cap` given as [`Ran::Larger`] and its first `cap + 1` bytes.
pub fn run_capped(git: Prog, repo: &Path, args: &[&str], deadline: Instant, cap: Option<usize>) -> Result<Ran, String> {
    let p = git.arg("-C").arg(repo.to_string_lossy()).args(args);
    let mut r = sys::run(&p, deadline)?;
    if let Some(c) = cap.filter(|c| r.out.len() > *c) {
        r.out.truncate(c + 1);
        return Ok(Ran::Larger(r.out));
    }
    r.err.truncate(64 * 1024);
    Ok(Ran::Done(GitOut { code: r.code, out: r.out, err: r.err }))
}

#[cfg(not(target_arch = "wasm32"))]
/// Kills `child`'s process group (unix: `libc::kill(-(child.id() as i32), libc::SIGKILL)`; the child must have been
/// started with `process_group(0)` and not yet reaped) or its process tree (Windows: `taskkill /T /F /PID <id>`,
/// stdout and stderr null; a descendant that left the tree survives). Does not reap.
pub fn kill_group(child: &std::process::Child) {
    #[cfg(unix)]
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// [`kill_group`], then `child.kill()` and `child.wait()`, both results ignored.
#[cfg(not(target_arch = "wasm32"))]
pub fn kill_tree(child: &mut std::process::Child) {
    kill_group(child);
    let _ = child.kill();
    let _ = child.wait();
}

/// Whether `child` has exited, without reaping it: with `info` zeroed, `waitid(P_PID, child.id(), &mut info,
/// WEXITED | WNOHANG | WNOWAIT)`. A return of 0 gives `Ok(info.si_pid() != 0)`. A return of -1 gives
/// `Err(std::io::Error::last_os_error())`, e.g. `ECHILD` when SIGCHLD is ignored and the kernel reaps by itself.
#[cfg(unix)]
pub fn exited_unreaped(child: &std::process::Child) -> std::io::Result<bool> {
    // SAFETY: `siginfo_t` is plain data, valid when zeroed; `waitid` writes only into `info`.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let r = unsafe { libc::waitid(libc::P_PID, child.id() as libc::id_t, &mut info, libc::WEXITED | libc::WNOHANG | libc::WNOWAIT) };
    if r == -1 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `waitid` returned 0, so `info` is either zeroed (no state change) or filled for a child.
    Ok(unsafe { info.si_pid() } != 0)
}
