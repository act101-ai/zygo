//! The parts of `zygo-work` that the moved workspace code uses (PH-23): the checkout lookup of `repo` and the open
//! unit of `log` (`crates/zygo-work/src/repo.rs`, `log.rs`).

pub mod repo {
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    use crate::sys::{self, Prog};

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
        /// A `git` exit with a `repo_file::GIT_ABSENT` message: the thing asked for is not there.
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

    /// `git -c core.fsmonitor=false -C <cwd> <args>` with `GIT_OPTIONAL_LOCKS=0`, `GIT_TERMINAL_PROMPT=0` and the
    /// repository-query environment of `repo_file::git_command_for`: stdout text; `Absent` for a non-zero exit with a
    /// `GIT_ABSENT` message, `Failed` for other exits and for stdout that is not UTF-8.
    pub fn git_run(cwd: &Path, args: &[&str], deadline: Instant) -> Result<String, RunError> {
        let mut p = crate::zc::repo_file::git_prog().args(["-c", "core.fsmonitor=false", "-C"]).arg(cwd.to_string_lossy()).args(args);
        p = p.env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT", "0");
        match sys::run(&p, deadline) {
            Ok(r) if r.success() => String::from_utf8(r.out).map_err(|_| RunError::Failed),
            Ok(r) if crate::zc::repo_file::git_absent(&String::from_utf8_lossy(&r.err)) => Err(RunError::Absent),
            Ok(_) => Err(RunError::Failed),
            Err(e) if e == "timed out" => Err(RunError::TimedOut),
            Err(_) => Err(RunError::NotRun),
        }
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

    /// The prog that `Prog` callers use for git (no `-C`).
    pub fn git(cwd: &Path, args: &[&str], deadline: Instant) -> Option<String> {
        git_run(cwd, args, deadline).ok()
    }

    #[allow(dead_code)]
    fn unused(_: Prog) {}
}

pub mod log {
    use serde::Deserialize;

    /// The open unit of one agent (`<agent>.begin.json`): the fields the moved code reads.
    #[derive(Debug, Clone, PartialEq, Deserialize)]
    pub struct Begin {
        pub unit: String,
        #[serde(default)]
        pub stopped_at: Option<i64>,
    }

    /// The most bytes of a `begin.json` that are read.
    const BEGIN_MAX: u64 = 1 << 20;

    /// The open unit of `agent` in the folder `work` of the session `sid`; `None` when there is no `begin.json` or it
    /// does not parse (`zygo_work::log::open_unit`).
    pub fn open_unit(sessions_dir: &std::path::Path, sid: &str, agent: &str) -> Option<Begin> {
        let bytes = crate::zcore::session_dir::read_session_file(sessions_dir, sid, &format!("work/{agent}.begin.json"), BEGIN_MAX).ok()??;
        serde_json::from_slice(&bytes).ok()
    }
}
