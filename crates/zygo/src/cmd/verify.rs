//! `zygo verify` (verification gate design VG§7): runs the runtime of the skill `ci-verify` on the commit of this
//! checkout with the policy in force, stores its logs and writes the record itself. The runtime interface is VG§12.1.

use std::fs::File;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::{json, Value};
use zygo_config::repo_def::{
    approved_policy_in, default_branch_commit, policy_in_force, read_default_policy, DefaultPolicy, GitRunner, InForce, Policy, SystemGit,
};
use zygo_core::esc;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_launch::client::{delivered_act_lite, delivered_runtime};
use zygo_redact::{CachePool, Compiled, DeadlinePolicy, SessionCache};
use zygo_work::verification::{self, Outcome, Record, Selection};
use zygo_workspace::identity::workspace_id;
use zygo_workspace::up::{find_checkout, GIT_BOUND, NOT_A_REPO};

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

/// The commit of the checkout and its tree; refused when the working tree is not clean (untracked files included,
/// ignored files excluded).
fn clean_head(top: &Path) -> Result<(String, String), Stop> {
    let status = git(top, &["status", "--porcelain", "--untracked-files=all", "--ignore-submodules=none"])?;
    if !status.is_empty() {
        return Err(stop("commit your changes first"));
    }
    let commit = git(top, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    let tree = git(top, &["rev-parse", "--verify", &format!("{commit}^{{tree}}")])?;
    Ok((commit, tree))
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

/// Python 3.11 or later: `python3`, then `python`, from the absolute `PATH` entries outside the checkout.
fn find_python(top: &Path) -> Option<PathBuf> {
    let outside = |d: &PathBuf| d.is_absolute() && !d.canonicalize().unwrap_or_else(|_| d.clone()).starts_with(top);
    let dirs = std::env::join_paths(std::env::split_paths(&std::env::var_os("PATH")?).filter(outside)).ok()?;
    ["python3", "python"].into_iter().filter_map(|n| which::which_in(n, Some(&dirs), top).ok()).find(|p| {
        let mut c = Command::new(p);
        c.args(["-I", "-c", "import sys;sys.exit(0 if sys.version_info>=(3,11) else 1)"]);
        zygo_work::repo::run_whole(c, Instant::now() + Duration::from_secs(10)).is_ok_and(|w| w.ok)
    })
}

#[derive(Deserialize)]
struct Answer {
    schema: u64,
    policy_digest: String,
    tree: String,
    result: Outcome,
    selection: Selection,
    reason: String,
    failed: Vec<String>,
    logs: Vec<AnswerLog>,
}

#[derive(Deserialize)]
struct AnswerLog {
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
    // 3. The commit and its tree.
    let (commit, tree) = clean_head(&co.top)?;
    let base = default_branch_commit(&co.top, &SystemGit).map_err(|why| stop(format!("cannot read the default branch: {}", esc(&why))))?;
    // 4. The runtime, and Python for it.
    let runtime = delivered_runtime(&sd).ok_or_else(|| stop("no loaded plugin holds the ci-verify runtime"))?;
    let act_lite = delivered_act_lite(&sd);
    let python = find_python(&co.top).ok_or_else(|| stop("Python 3.11 or later not found"))?;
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
    // 5. The run. The logs are raw, so their folder is private and is removed with `run`.
    let io = |e: std::io::Error| stop(format!("cannot prepare the run: {e}"));
    let run = tempfile::Builder::new().prefix("run-").tempdir_in(sd.root.join("verify")).map_err(io)?;
    #[cfg(unix)]
    std::fs::set_permissions(run.path(), std::os::unix::fs::PermissionsExt::from_mode(0o700)).map_err(io)?;
    let (log_dir, out) = (run.path().join("logs"), run.path().join("answer.json"));
    std::fs::create_dir(&log_dir).map_err(io)?;
    let mut c = Command::new(python);
    c.args(["-I", "-B", "-c", BOOT]).arg(&runtime).arg("verify").arg("--repo").arg(&co.top);
    c.args(["--policy-ref", &in_force.commit, "--base-ref", &base, "--candidate", &commit, "--log-dir"]).arg(&log_dir);
    if let Some(server) = &act_lite {
        c.arg("--act-lite").arg(server);
    }
    c.current_dir(&co.top).stdin(Stdio::null()).stderr(Stdio::null()).stdout(File::create(&out).map_err(io)?);
    let status = c.status().map_err(|e| stop(format!("cannot start the runtime: {e}")))?;
    // 6. The answer. A mismatch makes the result unknown.
    let parsed = answer(&out);
    let mut wrong = match &parsed {
        None => Some("the runtime gave no valid result"),
        Some(a) if a.schema != SCHEMA => Some("the runtime result has another schema"),
        Some(a) if a.policy_digest != in_force.digest => Some("the runtime result names another policy"),
        Some(a) if a.tree != tree => Some("the runtime result names another tree"),
        Some(a) if status.code().is_none() || (status.code() == Some(0)) != (a.result == Outcome::Passed) => {
            Some("the exit code of the runtime does not agree with its result")
        }
        Some(_) => None,
    };
    // 7. Nothing changed during the run.
    if clean_head(&co.top).ok() != Some((commit, tree)) {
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
