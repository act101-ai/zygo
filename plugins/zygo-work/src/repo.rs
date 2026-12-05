//! The checkout lookup of the moved work code (PH-24): the parts of `crates/zygo-work/src/repo.rs` and of
//! `zygo_config::repo_file` that the hook `work`, the hook `role-guard` and the verbs use. git runs through
//! [`crate::sys::run`] (`git-ext` in the component).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::sys::{self, Prog};

/// The budget of the git and source calls of one lookup (§13.2): 2 s.
pub const BOUND: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// A `git` exit with a [`GIT_ABSENT`] message: the thing asked for is not there.
    Absent,
}

impl RunError {
    pub fn reason(self) -> &'static str {
        match self {
            RunError::NotRun => "tool not found",
            RunError::TimedOut => "timed out",
            RunError::Failed => "failed",
            RunError::Absent => "absent",
        }
    }
}

/// git's messages for a thing that is not there (`zygo_config::repo_file::GIT_ABSENT`).
pub const GIT_ABSENT: [&str; 5] =
    ["not a git repository (or any", "is not a symbolic ref", "invalid object name", "does not exist in", "exists on disk, but not in"];

const BOUNDARY: &str = "Stopping at filesystem boundary (GIT_DISCOVERY_ACROSS_FILESYSTEM not set).";

/// `zygo_config::repo_file::git_absent`.
pub fn git_absent(stderr: &str) -> bool {
    let text = stderr.trim_end_matches(['\n', '\r']);
    match text.split_once('\n') {
        None => GIT_ABSENT.iter().any(|m| text.contains(m)),
        Some((first, second)) => {
            first.contains("not a git repository (or any parent up to mount point ") && second.trim_end_matches('\r') == BOUNDARY
        }
    }
}

const GIT_ENV_CLEARED: [&str; 7] =
    ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_NAMESPACE", "GIT_COMMON_DIR"];

/// `zygo_config::repo_file::git_command_for` as a [`Prog`]: the repository-selecting and `GIT_CONFIG*` variables
/// removed, `LC_ALL=C`.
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

/// `git -c core.fsmonitor=false -C <cwd> <args>` with `GIT_OPTIONAL_LOCKS=0` and `GIT_TERMINAL_PROMPT=0`: the run.
pub fn git_ran(cwd: &Path, args: &[&str], deadline: Instant) -> Result<sys::Ran, RunError> {
    let p = git_prog().args(["-c", "core.fsmonitor=false", "-C"]).arg(cwd.to_string_lossy()).args(args);
    let p = p.env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT", "0");
    sys::run(&p, deadline).map_err(|e| if e == "timed out" { RunError::TimedOut } else { RunError::NotRun })
}

/// [`git_ran`]: stdout text; `Absent` for a non-zero exit with a [`GIT_ABSENT`] message, `Failed` for other exits and
/// for stdout that is not UTF-8.
pub fn git_run(cwd: &Path, args: &[&str], deadline: Instant) -> Result<String, RunError> {
    match git_ran(cwd, args, deadline)? {
        r if r.success() => String::from_utf8(r.out).map_err(|_| RunError::Failed),
        r if git_absent(&String::from_utf8_lossy(&r.err)) => Err(RunError::Absent),
        _ => Err(RunError::Failed),
    }
}

/// [`git_run`]: none on any failure.
pub fn git(cwd: &Path, args: &[&str], deadline: Instant) -> Option<String> {
    git_run(cwd, args, deadline).ok()
}

/// The checkout holding `cwd`: `Ok(None)` when git says it is not a repository; `Err((call, why))` when a call
/// (`rev-parse` or `worktree list`) fails or its output does not name an existing path.
pub fn find_checkout(cwd: &Path, deadline: Instant) -> Result<Option<Checkout>, (&'static str, RunError)> {
    let out = match git_run(cwd, &["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-common-dir"], deadline) {
        Ok(out) => out,
        Err(RunError::Absent) => return Ok(None),
        Err(e) => return Err(("rev-parse", e)),
    };
    let bad = |call| (call, RunError::Failed);
    let canon = |l: Option<&str>, call| l.and_then(|l| sys::canonical(Path::new(l)).ok()).ok_or(bad(call));
    let mut lines = out.lines();
    let top = canon(lines.next(), "rev-parse")?;
    let common_dir = canon(lines.next(), "rev-parse")?;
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
