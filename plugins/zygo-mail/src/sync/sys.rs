//! The host calls of mail sync (PH-22): git through `git-ext` (D46, the hardened builder), the OS lock (`lock`, D47),
//! the secret pass (`secrets`, D48), the detached sync child (`spawn.start`, D44), the wake after an import (M§7.3,
//! in the plugin, `crate::wake`), the `[mail]` section (`core-config`, D47) and the host folder of a root
//! (`invocation.root-path`). The component installs its host at each export call ([`install`]); a test installs its
//! own. The runner gives the results of `zygo_work::repo::run_whole` and `run_stream`.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A held lock; released on drop.
pub type Held = Box<dyn std::any::Any>;

/// The output of a program.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Output {
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// The builder of a git call (`git-ext.builder`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builder {
    /// `zygo_plugins::sync::git_command`: the hardened builder.
    Hardened,
    /// `zygo_config::repo_file::git_command_for`: the repository-query builder.
    Repo,
}

/// The result of the send-time secret pass (`secrets.outcome`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Secret {
    Clear,
    Finding(Vec<String>),
    CouldNotRun(String),
}

/// The text of a host error of a program stopped at its limit (`crates/zygo-plugin-host/src/imports/process.rs`).
pub const PAST_LIMIT: &str = "past the time limit";

/// The host calls that mail sync makes.
pub trait Sys {
    /// `git-ext.run-until`: git through `builder` in `dir` (none: no folder), with `set_env` (only `GIT_*` and `HOME`)
    /// and stdin empty, stopped after `timeout`. An error is a program that did not start or ran past its limit
    /// ([`PAST_LIMIT`]).
    fn git(&self, builder: Builder, dir: Option<&Path>, args: &[&str], set_env: &[(&str, &str)], timeout: Duration) -> Result<Output, String>;
    /// The wall clock (`clock.wall-ms`).
    fn now(&self) -> std::time::SystemTime;
    /// `lock.acquire` on the root file `path`: `Ok(None)` when another holder kept it for the whole wait; an error
    /// text that starts with `not found:` (a folder of the path is missing) or `moved:` (the locked file is no longer
    /// at the path).
    fn lock(&self, path: &Path, exclusive: bool, wait_ms: u32) -> Result<Option<Held>, String>;
    /// The device and inode of `path` (`probe.stat`, no link followed); `None` when it cannot be read.
    fn file_id(&self, path: &Path) -> Option<(u64, u64)>;
    /// `secrets.check` of the message `json` with the act-lite store of the checkout `root`.
    fn secrets(&self, json: &str, root: &Path) -> Secret;
    /// `spawn.start("zygo", ["mail", "sync", "--ws-id", <id>, "--background"])` (S§8.1).
    fn spawn_sync(&self, ws_id: &str) -> Result<(), String>;
    /// The wake of `keys` of workspace `ws_id` after an import or a notice (M§7.3, S§10.1).
    fn wake(&self, ws_id: &str, keys: &[String]);
    /// `core-config.section("mail", user)`: the TOML text; `None` when absent; `Err` when the config does not load.
    fn mail_section(&self) -> Result<Option<String>, String>;
    /// The host path of a path in a root (`workspace/...`, `workspace-cache/...`), for git and its arguments; a path
    /// that is already absolute is given as it is.
    fn host_path(&self, p: &Path) -> PathBuf;
    /// The canonical form of an absolute host path (`probe.realpath`); `None` when it cannot be resolved.
    fn realpath(&self, p: &Path) -> Option<PathBuf> {
        std::fs::canonicalize(p).ok()
    }
    /// A test point between named steps (`zygo_workspace::mail::fire_point`): `Err` stops the step. Production: `Ok`.
    fn point(&self, dir: &Path, name: &'static str) -> Result<(), String> {
        let _ = (dir, name);
        Ok(())
    }
}

thread_local! {
    static SYS: RefCell<Option<Rc<dyn Sys>>> = const { RefCell::new(None) };
}

/// Installs the host calls of this thread (the component at each export call; a test at its start).
pub fn install(s: Rc<dyn Sys>) {
    SYS.with(|c| *c.borrow_mut() = Some(s));
}

/// The installed host calls. No host installed is a bug of the caller.
pub fn get() -> Rc<dyn Sys> {
    SYS.with(|c| c.borrow().clone()).expect("mail sync: no host installed (sys::install)")
}

/// Why a program run failed (`zygo_work::repo::RunError`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunError {
    NotRun,
    TimedOut,
    Failed,
    Absent,
}

/// The whole output of a run (`zygo_work::repo::Whole`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Whole {
    pub ok: bool,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}

/// The answer of a stream callback (`zygo_work::repo::Flow`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Go,
    Stop,
}

/// The end of a stream run (`zygo_work::repo::Streamed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Streamed {
    Done { ok: bool, err: Vec<u8> },
    Stopped,
}

/// The most stderr bytes a stream run keeps on a non-zero exit (`run_stream`).
const STREAM_ERR_MAX: usize = 64 * 1024;

/// git through `builder` in `cwd` (S§8.7 whole mode) until it exits or `deadline`: `TimedOut` before any start when
/// the deadline is past, and at the deadline. The folder and each argument go through [`Sys::host_path`] only where
/// the caller made them root paths.
pub fn run_whole(builder: Builder, cwd: Option<&Path>, args: &[&str], set_env: &[(&str, &str)], deadline: Instant) -> Result<Whole, RunError> {
    let now = Instant::now();
    if now >= deadline {
        return Err(RunError::TimedOut);
    }
    let s = get();
    let dir = cwd.map(|d| s.host_path(d));
    match s.git(builder, dir.as_deref(), args, set_env, deadline - now) {
        Ok(o) => Ok(Whole { ok: o.status == 0, out: o.stdout, err: o.stderr }),
        Err(e) if e.contains(PAST_LIMIT) => Err(RunError::TimedOut),
        Err(e) if e.contains("output larger than") => Err(RunError::Failed),
        Err(_) => Err(RunError::NotRun),
    }
}

/// S§8.7 stream mode over the whole output (the host gives a run's output at the end, at most 8 MiB): each NUL-ended
/// entry of stdout goes to `each`; a last piece with no NUL is not passed; `Flow::Stop` ends the run `Stopped`.
pub fn run_stream(
    builder: Builder,
    cwd: Option<&Path>,
    args: &[&str],
    deadline: Instant,
    each: &mut dyn FnMut(&[u8]) -> Flow,
) -> Result<Streamed, RunError> {
    let w = run_whole(builder, cwd, args, &[], deadline)?;
    let ended = w.out.iter().filter(|b| **b == 0).count();
    for e in w.out.split(|b| *b == 0).take(ended) {
        if Instant::now() >= deadline {
            return Err(RunError::TimedOut);
        }
        if each(e) == Flow::Stop {
            return Ok(Streamed::Stopped);
        }
    }
    let mut err = w.err;
    if w.ok {
        err.clear();
    }
    err.truncate(STREAM_ERR_MAX);
    Ok(Streamed::Done { ok: w.ok, err })
}
