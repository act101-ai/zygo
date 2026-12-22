//! `zygo verify` (verification gate design VG§7): runs the runtime of the skill `ci-verify` on the commit of this
//! checkout with the policy in force, stores its logs and writes the record itself. The runtime interface is VG§12.1.
//!
//! One run holds a lock for its tree. The runtime runs in its own process group on unix, which SIGINT, SIGTERM and
//! SIGHUP stop. On Windows no signal is trapped: Ctrl+C reaches each program of the console. The raw logs of a run
//! that was killed are removed by the next run (VG§7.4).

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::File;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::{json, Value};
use zygo_config::repo_def::{
    approved_policy_in, default_branch_commit, policy_in_force, read_default_policy, DefaultPolicy, GitRunner, InForce, Policy, SystemGit,
};
use zygo_core::esc;
use zygo_core::file_lock::{FileLock, Mode, TryLockError};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_launch::client::{delivered_act_lite, delivered_runtime};
use zygo_redact::{CachePool, Compiled, DeadlinePolicy, SessionCache};
use zygo_work::repo::{run_stream, Flow, Streamed};
use zygo_work::verification::{self, Outcome, Record, Selection};
use zygo_workspace::identity::workspace_id;
use zygo_workspace::up::{find_checkout, GIT_BOUND, NOT_A_REPO};

const STOPPED: &str = "stopped by a signal";
/// The most repositories (the checkout and its submodules) that the clean check reads.
const REPOS_MAX: usize = 1000;
/// The git settings under which an index or the config can hide a change of the working tree.
const CLEAN_CONFIG: [&str; 6] = [
    "core.fsmonitor=false",
    "core.ignoreStat=false",
    "core.untrackedCache=false",
    "core.sparseCheckout=false",
    "core.splitIndex=false",
    "index.sparse=false",
];
const NO_BASE: &str = "the commit has no merge base with the default branch";
const NO_COMPARE: &str = "cannot compare the commit with the default branch";
const APPROVE: &str = "run zygo workspace approve --verification";
/// The deadline of one git call.
const GIT: Duration = Duration::from_secs(30);
/// The runtime interface version (VG§12.1).
const SCHEMA: u64 = 1;
const ANSWER_MAX: u64 = 1 << 20;
const LOG_MAX: u64 = 16 << 20;
const LOGS_MAX: usize = 64;
const FAILED_MAX: usize = 50;
const NAME_MAX: usize = 200;
const REASON_MAX: usize = 1000;
/// Runs the script of `argv[1]` with its own folder first on the import path. `-I` (3.11+) keeps the current folder,
/// the folder of the script and every `PYTHON*` variable out of the path, so the script's folder is added here.
const BOOT: &str =
    "import os,runpy,sys;sys.argv=sys.argv[1:];sys.path.insert(0,os.path.dirname(sys.argv[0]));runpy.run_path(sys.argv[0],run_name='__main__')";

/// A run that did not verify: the exit code and the stderr line.
struct Stop {
    code: i32,
    line: String,
}

/// Exit 3: not verified (VG§7.5).
fn stop(line: impl Into<String>) -> Stop {
    Stop { code: 3, line: line.into() }
}

fn wrong_use(line: &str) -> Stop {
    Stop { code: 2, line: line.into() }
}

/// The process exit of `zygo verify`.
pub fn run() -> i32 {
    match verify() {
        Ok((code, out)) => {
            super::print_out(&format!("{out}\n"));
            code
        }
        Err(s) => {
            super::print_err(&format!("zygo verify: {}\n", s.line));
            s.code
        }
    }
}

fn git(top: &Path, args: &[&str]) -> Result<String, Stop> {
    let what = args.first().copied().unwrap_or_default();
    match SystemGit.git(top, args, Instant::now() + GIT) {
        Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).trim().to_string()),
        Ok(_) => Err(stop(format!("git {what} failed"))),
        Err(why) => Err(stop(format!("git {what}: {}", esc(&why)))),
    }
}

/// The commit of the checkout and its tree.
fn head(top: &Path) -> Result<(String, String), Stop> {
    let commit = git(top, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    let tree = git(top, &["rev-parse", "--verify", &format!("{commit}^{{tree}}")])?;
    Ok((commit, tree))
}

/// `git` in `repo` on the index `index`, never that of the user, under [`CLEAN_CONFIG`].
fn on_index(repo: &Path, index: &Path, args: &[&str]) -> Command {
    let mut c = SystemGit::command();
    c.arg("-C").arg(repo);
    for kv in CLEAN_CONFIG {
        c.args(["-c", kv]);
    }
    c.args(args).env("GIT_INDEX_FILE", index);
    c
}

/// Gives each NUL-ended entry of `c` to `each`, one at a time, within [`GIT`].
fn entries(c: Command, what: &str, each: &mut dyn FnMut(&[u8]) -> Flow) -> Result<Streamed, Stop> {
    match run_stream(c, Instant::now() + GIT, each) {
        Ok(Streamed::Done { ok: false, .. }) | Err(_) => Err(stop(format!("git {what} failed"))),
        Ok(end) => Ok(end),
    }
}

/// The folder of the gitlink entry `e` of `ls-files --stage`, `None` for each other entry.
fn gitlink(e: &[u8]) -> Option<PathBuf> {
    let tab = e.iter().position(|b| *b == b'\t')?;
    let path = e.starts_with(b"160000 ").then(|| &e[tab + 1..])?;
    #[cfg(unix)]
    let path = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(path);
    #[cfg(not(unix))]
    let path = std::str::from_utf8(path).ok()?;
    Some(PathBuf::from(path))
}

/// Refused when the working tree of `top` or of a checked-out submodule is not clean (untracked files included, ignored
/// files excluded). The comparison is with a fresh index of `HEAD` in `scratch`, so no bit of the index of the user and
/// no config hides a change.
fn clean(top: &Path, scratch: &Path) -> Result<(), Stop> {
    let index = scratch.join("index");
    let mut repos = vec![top.to_path_buf()];
    let mut read = 0;
    while let Some(repo) = repos.pop() {
        read += 1;
        if read > REPOS_MAX {
            return Err(stop("too many submodules to check"));
        }
        let _ = std::fs::remove_file(&index);
        entries(on_index(&repo, &index, &["read-tree", "HEAD"]), "read-tree", &mut |_| Flow::Go)?;
        let status = on_index(&repo, &index, &["status", "--porcelain", "-z", "--untracked-files=all", "--ignore-submodules=none"]);
        // One entry is enough: the run stops there.
        if entries(status, "status", &mut |_| Flow::Stop)? == Streamed::Stopped {
            return Err(stop("commit your changes first"));
        }
        entries(on_index(&repo, &index, &["ls-files", "--stage", "-z"]), "ls-files", &mut |e| {
            // A submodule that is not checked out has no `.git`.
            repos.extend(gitlink(e).map(|p| repo.join(p)).filter(|p| p.join(".git").exists()));
            Flow::Go
        })?;
    }
    Ok(())
}

/// The merge base of the default-branch commit `default` and `commit`: the runtime needs an ancestor of the commit
/// (VG§7.2). With several merge bases, the first that git gives.
fn merge_base(top: &Path, default: &str, commit: &str) -> Result<String, Stop> {
    let out = SystemGit.git(top, &["merge-base", default, commit], Instant::now() + GIT);
    let out = out.ok().ok_or_else(|| stop(NO_COMPARE))?;
    match out.status.code() {
        Some(0) => Ok(String::from_utf8_lossy(&out.stdout).trim().to_string()),
        Some(1) if git(top, &["rev-parse", "--is-shallow-repository"])? == "true" => {
            Err(stop(format!("{NO_BASE}; this clone is shallow; run git fetch --unshallow")))
        }
        Some(1) => Err(stop(NO_BASE)),
        _ => Err(stop(NO_COMPARE)),
    }
}

/// Whether the list of changed files of the runtime misses one (VG§7.2), which narrows its test selection. The first
/// command is the one of the runtime, in its folder and environment; the config of the user can hide a path from it,
/// for example the change of a submodule. No config hides a path from the second.
fn hides_changes(top: &Path, base: &str, commit: &str) -> Result<bool, Stop> {
    let list = |c: Command| {
        let mut paths = BTreeSet::new();
        entries(c, "diff", &mut |p| {
            paths.insert(p.to_vec());
            Flow::Go
        })?;
        Ok::<_, Stop>(paths)
    };
    let mut runtime = Command::new("git");
    runtime.arg("-C").arg(top).args(["diff", "--no-renames", "--name-only", "-z", base, commit, "--"]);
    runtime.current_dir(top).env("GIT_NO_REPLACE_OBJECTS", "1");
    let mut all = SystemGit::command();
    all.arg("-C").arg(top).args(["diff-tree", "-r", "--no-renames", "--ignore-submodules=none", "--name-only", "-z"]);
    all.args([base, commit, "--"]);
    Ok(!list(all)?.is_subset(&list(runtime)?))
}

/// The signals that stop a run. They are only recorded; the run then stops the runtime and ends.
#[cfg(unix)]
mod signals {
    use std::sync::atomic::{AtomicBool, Ordering};

    static SEEN: AtomicBool = AtomicBool::new(false);

    extern "C" fn record(_: libc::c_int) {
        SEEN.store(true, Ordering::SeqCst);
    }

    /// Records SIGINT, SIGHUP and SIGTERM. A signal that the caller ignores (`nohup`) stays ignored.
    pub(super) fn trap() {
        for sig in [libc::SIGINT, libc::SIGHUP, libc::SIGTERM] {
            // SAFETY: `record` only stores into an atomic, which is async-signal-safe; the structs are zeroed and set.
            unsafe {
                let mut old: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(sig, std::ptr::null(), &mut old) != 0 || old.sa_sigaction == libc::SIG_IGN {
                    continue;
                }
                let mut act: libc::sigaction = std::mem::zeroed();
                act.sa_sigaction = record as extern "C" fn(libc::c_int) as libc::sighandler_t;
                act.sa_flags = libc::SA_RESTART;
                libc::sigemptyset(&mut act.sa_mask);
                libc::sigaction(sig, &act, std::ptr::null_mut());
            }
        }
    }

    pub(super) fn seen() -> bool {
        SEEN.load(Ordering::SeqCst)
    }
}

#[cfg(not(unix))]
mod signals {
    pub(super) fn trap() {}

    pub(super) fn seen() -> bool {
        false
    }
}

/// Runs `c` to its end; on unix in its own process group, which a recorded signal stops, as does the end of its leader.
#[cfg(unix)]
fn run_runtime(mut c: Command) -> Result<ExitStatus, Stop> {
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let mut child = c.spawn().map_err(|e| stop(format!("cannot start the runtime: {e}")))?;
    // A `waitid` error means that the kernel reaped the child.
    while !zygo_config::repo_file::exited_unreaped(&child).unwrap_or(true) {
        if signals::seen() {
            zygo_config::repo_file::kill_tree(&mut child);
            return Err(stop(STOPPED));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    zygo_config::repo_file::kill_group(&child);
    child.wait().map_err(|e| stop(format!("cannot wait for the runtime: {e}")))
}

#[cfg(not(unix))]
fn run_runtime(mut c: Command) -> Result<ExitStatus, Stop> {
    c.status().map_err(|e| stop(format!("cannot start the runtime: {e}")))
}

fn lock_file(path: &Path) -> std::io::Result<File> {
    std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(path)
}

/// The lock of `tree` for the whole run.
fn lock_tree(verify: &Path, tree: &str) -> Result<FileLock, Stop> {
    let io = |e: std::io::Error| stop(format!("cannot prepare the run: {e}"));
    let file = lock_file(&verify.join(format!("{tree}.lock"))).map_err(io)?;
    FileLock::try_lock(file, Mode::Exclusive).map_err(|e| match e.error {
        TryLockError::WouldBlock => stop("another zygo verify runs for this commit"),
        TryLockError::Error(e) => io(e),
    })
}

/// The private folder of one run, removed at its drop. The lock in it says that the run lives.
struct RunDir {
    // Dropped first: Windows does not remove an open file.
    _lock: FileLock,
    dir: tempfile::TempDir,
}

/// A new [`RunDir`] in `verify`, after the folders that no live run holds are removed (a killed run leaves its raw
/// logs).
fn run_dir(verify: &Path) -> std::io::Result<RunDir> {
    // One run at a time makes or removes folders, so a folder is not removed before its lock is taken.
    let _all = FileLock::lock(lock_file(&verify.join("runs.lock"))?, Mode::Exclusive)?;
    for e in std::fs::read_dir(verify)?.flatten() {
        if !e.file_name().to_string_lossy().starts_with("run-") || !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(file) = lock_file(&e.path().join("lock")) else { continue };
        if let Ok(free) = FileLock::try_lock(file, Mode::Exclusive) {
            drop(free);
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    let dir = tempfile::Builder::new().prefix("run-").tempdir_in(verify)?;
    #[cfg(unix)]
    std::fs::set_permissions(dir.path(), std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    let lock = FileLock::lock(lock_file(&dir.path().join("lock"))?, Mode::Exclusive)?;
    Ok(RunDir { _lock: lock, dir })
}

/// The policy in force (VG§6.3); `Ok(None)` when the repository has no policy and no approval.
fn policy(top: &Path, ws_id: &str, approvals: &Path) -> Result<Option<Policy>, Stop> {
    match policy_in_force(top, ws_id, approvals, &SystemGit) {
        InForce::Approved(p) => Ok(Some(p)),
        InForce::Unreadable { why } => Err(stop(format!("the approved verification policy cannot be read ({}); {APPROVE}", esc(&why)))),
        InForce::None => match read_default_policy(top, &SystemGit) {
            DefaultPolicy::Absent { .. } => Ok(None),
            DefaultPolicy::Found { .. } => Err(stop(format!("the verification policy is not approved; {APPROVE}"))),
            DefaultPolicy::Unread { why } | DefaultPolicy::Invalid { why, .. } => {
                Err(stop(format!("the verification policy cannot be read ({}); {APPROVE}", esc(&why))))
            }
        },
    }
}

/// Python 3.11 or later: `python3`, then `python`, from the absolute entries of `path` outside the checkout.
pub(super) fn find_python(top: &Path, path: Option<&OsStr>) -> Option<PathBuf> {
    let outside = |d: &PathBuf| d.is_absolute() && !d.canonicalize().unwrap_or_else(|_| d.clone()).starts_with(top);
    let dirs = std::env::join_paths(std::env::split_paths(path?).filter(outside)).ok()?;
    ["python3", "python"].into_iter().filter_map(|n| which::which_in(n, Some(&dirs), top).ok()).find(|p| {
        let mut c = Command::new(p);
        c.args(["-I", "-c", "import sys;sys.exit(0 if sys.version_info>=(3,11) else 1)"]);
        zygo_work::repo::run_whole(c, Instant::now() + Duration::from_secs(10)).is_ok_and(|w| w.ok)
    })
}

#[derive(Deserialize)]
struct Answer {
    schema: u64,
    /// `None` in an `unknown` answer of a run that stopped before the runtime read them, as `tree`.
    policy_digest: Option<String>,
    tree: Option<String>,
    result: Outcome,
    selection: Selection,
    reason: String,
    failed: Vec<String>,
    logs: Vec<AnswerLog>,
}

#[derive(Deserialize)]
struct AnswerLog {
    #[serde(rename = "runner")]
    _runner: String,
    file: String,
}

/// The answer in `file`, `None` when it is too large or not the JSON of VG§12.1.
fn answer(file: &Path) -> Option<Answer> {
    let mut bytes = Vec::new();
    File::open(file).ok()?.take(ANSWER_MAX + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > ANSWER_MAX {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

/// The text of the log `name`: only a regular file directly in `dir`, with no other link to it.
fn read_log(dir: &Path, name: &str) -> Option<String> {
    let mut parts = Path::new(name).components();
    if !matches!((parts.next(), parts.next()), (Some(Component::Normal(c)), None) if c == name) {
        return None;
    }
    // The runtime can have replaced the folder itself.
    if !std::fs::symlink_metadata(dir).ok()?.is_dir() {
        return None;
    }
    let path = dir.join(name);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > LOG_MAX {
        return None;
    }
    let mut open = std::fs::OpenOptions::new();
    open.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        if meta.nlink() != 1 {
            return None;
        }
        open.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut bytes = Vec::new();
    open.open(&path).ok()?.take(LOG_MAX).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The secret pass of §16.1 with the patterns of the session config; `None` when it cannot run.
fn redaction(paths: &Paths, sd: &SessionDir, repo: &Path) -> Option<Compiled> {
    let cfg = zygo_work::hooks::load_learn_redaction(paths, Some(sd), Some(repo))?;
    zygo_redact::learn::compile_for_repo(&cfg, Some(repo)).ok()
}

/// `texts` with each secret replaced; `None` on a `block` match or a pass that does not end.
fn redact(compiled: &Compiled, texts: Vec<String>) -> Option<Vec<String>> {
    let mut body = Value::Array(texts.into_iter().map(Value::String).collect());
    let mut cache = SessionCache::new(CachePool::new(1 << 20, 1 << 20));
    let policy = DeadlinePolicy { base: Duration::from_secs(5), per_mib: Duration::from_millis(500), expire_after_scans: None };
    zygo_redact::secret::redact(&mut body, compiled, &mut cache, &policy).ok()?;
    serde_json::from_value(body).ok()
}

/// `s` with no control character and at most `max` bytes.
fn cut(s: &str, max: usize) -> String {
    let mut s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    s.truncate(s.floor_char_boundary(max));
    s
}

/// The reason and the failed names of the runtime, redacted and cut, and the IDs of the stored logs. With no
/// redaction no text of the runtime is kept.
fn keep(sd: &SessionDir, compiled: Option<&Compiled>, log_dir: &Path, a: Answer) -> (String, Vec<String>, Vec<String>) {
    let no_redaction = || ("redaction did not run; logs, the reason and the test names are not kept".to_string(), Vec::new(), Vec::new());
    let Some(compiled) = compiled else { return no_redaction() };
    let mut names = a.failed;
    names.truncate(FAILED_MAX);
    names.push(a.reason);
    let Some(mut names) = redact(compiled, names) else { return no_redaction() };
    let mut reason = cut(&names.pop().unwrap_or_default(), REASON_MAX);
    let failed = names.iter().map(|n| cut(n, NAME_MAX)).collect();
    let session = zygo_work::hooks::session_id(sd);
    let total = a.logs.len();
    let logs: Vec<String> = a
        .logs
        .into_iter()
        .take(LOGS_MAX)
        .filter_map(|l| {
            let text = redact(compiled, vec![read_log(log_dir, &l.file)?])?.pop()?;
            Some(zygo_results::Store::put(&sd.results(), "verify", Some(&session), text.as_bytes()).ok()?.id)
        })
        .collect();
    if logs.len() < total {
        let lost = format!("; {} logs not stored", total - logs.len());
        reason = cut(&reason, REASON_MAX - lost.len()) + &lost;
    }
    (reason, failed, logs)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// VG§7.2: the nine steps. `Ok`: the exit code and the stdout text.
fn verify() -> Result<(i32, String), Stop> {
    // 1. The session.
    let sd = SessionDir::from_env().filter(|sd| sd.root.is_dir()).ok_or_else(|| wrong_use("run it inside a zygo session"))?;
    // 2. The checkout and the policy in force.
    let paths = Paths::from_env();
    let cwd = std::env::current_dir().map_err(|_| stop("cannot read the current folder"))?;
    let (co, ..) = find_checkout(&cwd, GIT_BOUND, &paths.workspace_cache_dir()).map_err(|e| {
        if e.message == NOT_A_REPO {
            wrong_use("needs a git repository")
        } else {
            stop(esc(&e.message).to_string())
        }
    })?;
    let ws_id = workspace_id(&co.common_dir);
    // An approvals file that is not valid is no usable policy, also before the default branch is read.
    approved_policy_in(&paths.approvals_file, &ws_id)
        .map_err(|why| stop(format!("the approved verification policy cannot be read ({}); {APPROVE}", esc(&why))))?;
    let Some(in_force) = policy(&co.top, &ws_id, &paths.approvals_file)? else {
        return Ok((0, "no verification policy".into()));
    };
    // 3. The commit and its tree, the lock of the tree, and a clean working tree.
    let (commit, tree) = head(&co.top)?;
    let io = |e: std::io::Error| stop(format!("cannot prepare the run: {e}"));
    let verify_dir = sd.root.join("verify");
    std::fs::create_dir_all(&verify_dir).map_err(io)?;
    let _lock = lock_tree(&verify_dir, &tree)?;
    signals::trap();
    // The logs are raw, so the folder is private and is removed with `run`.
    let run = run_dir(&verify_dir).map_err(io)?;
    clean(&co.top, run.dir.path())?;
    let default = default_branch_commit(&co.top, &SystemGit).map_err(|why| stop(format!("cannot read the default branch: {}", esc(&why))))?;
    let base = merge_base(&co.top, &default, &commit)?;
    // With the commit in the default branch no file is changed.
    let unchanged = base == commit;
    // 4. The runtime, and Python for it.
    let runtime = delivered_runtime(&sd).ok_or_else(|| stop("no loaded plugin holds the ci-verify runtime"))?;
    let act_lite = delivered_act_lite(&sd);
    let python = find_python(&co.top, std::env::var_os("PATH").as_deref()).ok_or_else(|| stop("Python 3.11 or later not found"))?;
    // A run that is killed must not leave an older pass of this tree.
    let mut record = Record {
        result: Outcome::Unknown,
        tree: tree.clone(),
        commit: commit.clone(),
        policy: in_force.digest.clone(),
        base: base.clone(),
        selection: None,
        reason: "the run did not end".into(),
        failed: Vec::new(),
        logs: Vec::new(),
        started_at: now(),
        ended_at: 0,
    };
    let write = |r: &Record| verification::write(&sd, r).map_err(|e| stop(format!("cannot write the record: {}", esc(&e.to_string()))));
    write(&record)?;
    // 5. The run.
    let (log_dir, out) = (run.dir.path().join("logs"), run.dir.path().join("answer.json"));
    std::fs::create_dir(&log_dir).map_err(io)?;
    let hidden = hides_changes(&co.top, &base, &commit)?;
    let mut c = Command::new(python);
    c.args(["-I", "-B", "-c", BOOT]).arg(&runtime).arg("verify").arg("--repo").arg(&co.top);
    c.args(["--policy-ref", &in_force.commit, "--base-ref", &base, "--candidate", &commit, "--log-dir"]).arg(&log_dir);
    // The approval of the policy showed its full commands, so it is the approval that the runtime asks for (VG§9).
    c.arg("--approve-full");
    // With no delivered server, a path where no file is: else the runtime starts an `act-lite` from `PATH` (VG§7.2).
    let absent = log_dir.join("act-lite-not-delivered");
    c.arg("--act-lite").arg(act_lite.as_ref().unwrap_or(&absent));
    if act_lite.is_some() {
        // The launcher keeps its binary in this folder and deletes the other versions there, so the caller's value,
        // which can name the data folder of another plugin, does not reach it.
        c.env("CLAUDE_PLUGIN_DATA", paths.cache_dir.join("act-lite"));
    }
    // The runtime reads the commits as they are, as zygo does.
    c.env("GIT_NO_REPLACE_OBJECTS", "1");
    c.current_dir(&co.top).stdin(Stdio::null()).stderr(Stdio::null()).stdout(File::create(&out).map_err(io)?);
    if signals::seen() {
        return Err(stop(STOPPED));
    }
    let status = run_runtime(c)?;
    // 6. The answer. A mismatch makes the result unknown.
    let parsed = answer(&out);
    let mut wrong = match &parsed {
        None => Some("the runtime gave no valid result"),
        Some(a) if a.schema != SCHEMA => Some("the runtime result has another schema"),
        Some(a) if a.result == Outcome::Unknown && a.policy_digest.is_none() && a.tree.is_none() && status.code() != Some(0) => None,
        Some(a) if a.policy_digest.as_ref() != Some(&in_force.digest) => Some("the runtime result names another policy"),
        Some(a) if a.tree.as_ref() != Some(&tree) => Some("the runtime result names another tree"),
        Some(a) if status.code().is_none() || (status.code() == Some(0)) != (a.result == Outcome::Passed) => {
            Some("the exit code of the runtime does not agree with its result")
        }
        Some(a) if a.result == Outcome::Passed && !a.failed.is_empty() => Some("the runtime result passed with failed tests"),
        Some(a) if hidden && a.result == Outcome::Passed => Some("the git configuration hides changed files"),
        Some(a) if unchanged && a.result == Outcome::Passed && a.selection != Selection::Full => {
            Some("the commit is in the default branch, so no file is changed; only a full selection can pass")
        }
        Some(_) => None,
    };
    // 7. Nothing changed during the run.
    if clean(&co.top, run.dir.path()).is_err() || head(&co.top).ok() != Some((commit, tree)) {
        wrong = Some("the checkout changed during the run");
    } else if policy(&co.top, &ws_id, &paths.approvals_file).ok().flatten().is_none_or(|p| p.digest != in_force.digest) {
        wrong = Some("the policy in force changed during the run");
    }
    // 8. The logs.
    if let Some(a) = parsed {
        record.result = a.result;
        record.selection = Some(a.selection);
        let root = SessionView::load(&sd).ok().and_then(|v| v.repo_root).map_or_else(|| co.top.clone(), PathBuf::from);
        (record.reason, record.failed, record.logs) = keep(&sd, redaction(&paths, &sd, &root).as_ref(), &log_dir, a);
    }
    // 9. The record, the reply and the exit.
    if let Some(why) = wrong {
        record.result = Outcome::Unknown;
        record.reason = why.into();
        record.failed = Vec::new();
    }
    record.ended_at = now();
    if signals::seen() {
        return Err(stop(STOPPED));
    }
    write(&record)?;
    let reply = json!({"result": record.result, "selection": record.selection, "reason": record.reason,
        "failed": record.failed, "logs": record.logs});
    let code = match record.result {
        Outcome::Passed => 0,
        Outcome::Failed => 1,
        Outcome::Unknown => 3,
    };
    Ok((code, reply.to_string()))
}
