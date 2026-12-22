//! The verification record (verification gate design VG§7.4): one file per tested tree,
//! `$ZYGO_SESSION_DIR/verify/<tree>.json`, mode 0600, written by `zygo verify` and read by the guard `verification`
//! ([`keep_problem`], VG§8.1).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use zygo_config::repo_def::{policy_in_force, read_default_policy, DefaultPolicy, GitRunner, InForce};
use zygo_core::session_dir::{write_atomic, SessionDir};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Passed,
    Failed,
    /// Never a pass.
    Unknown,
}

impl Outcome {
    pub fn name(self) -> &'static str {
        match self {
            Outcome::Passed => "passed",
            Outcome::Failed => "failed",
            Outcome::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Selection {
    Mapped,
    Full,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub result: Outcome,
    pub tree: String,
    pub commit: String,
    /// The policy digest.
    pub policy: String,
    /// The default-branch commit.
    pub base: String,
    /// `None` while the run has not reported one.
    pub selection: Option<Selection>,
    pub reason: String,
    pub failed: Vec<String>,
    /// The IDs of the logs in the result store.
    pub logs: Vec<String>,
    /// Unix seconds.
    pub started_at: u64,
    pub ended_at: u64,
}

/// A git object id: 40 or 64 lower-case hex digits. The tree names a file, so nothing else is taken.
fn is_tree(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn record_path(sd: &SessionDir, tree: &str) -> PathBuf {
    sd.root.join("verify").join(format!("{tree}.json"))
}

/// Writes `r` with a temporary file (mode 0600) and a rename. The last write for a tree wins.
pub fn write(sd: &SessionDir, r: &Record) -> anyhow::Result<()> {
    anyhow::ensure!(is_tree(&r.tree), "not a tree id");
    let file = record_path(sd, &r.tree);
    std::fs::create_dir_all(sd.root.join("verify"))?;
    write_atomic(&file, &serde_json::to_vec(r)?)
}

/// The record of `tree`; `Ok(None)` when there is none. A file that does not parse, or that is of another tree, is an
/// error.
pub fn read(sd: &SessionDir, tree: &str) -> Result<Option<Record>, String> {
    if !is_tree(tree) {
        return Err("not a tree id".into());
    }
    let bytes = match std::fs::read(record_path(sd, tree)) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("the verification record cannot be read: {e}")),
    };
    match serde_json::from_slice::<Record>(&bytes) {
        Ok(r) if r.tree == tree => Ok(Some(r)),
        _ => Err("the verification record is corrupt".into()),
    }
}

/// VG§8.1: why the keep of `head` is not covered by a verification; `None` when it is, and when the repository has no
/// policy and no approval. With no approval, a default branch that cannot be read is a problem only at `enforce`: the
/// repository may have no policy. It reads files and git objects; it starts no test.
pub fn keep_problem(
    sd: &SessionDir,
    approvals: &Path,
    ws_id: &str,
    top: &Path,
    head: Option<&str>,
    enforce: bool,
    git: &dyn GitRunner,
) -> Option<String> {
    let policy = match policy_in_force(top, ws_id, approvals, git) {
        InForce::Approved(p) => p,
        InForce::Unreadable { .. } => return Some("the approved verification policy cannot be read".into()),
        InForce::None => {
            return match read_default_policy(top, git) {
                DefaultPolicy::Found { .. } | DefaultPolicy::Invalid { .. } => Some("the verification policy is not approved".into()),
                DefaultPolicy::Unread { .. } => enforce.then(|| "the verification policy cannot be read".into()),
                DefaultPolicy::Absent { .. } => None,
            }
        }
    };
    let rev = |rev: String| {
        let out = git.git(top, &["rev-parse", "--verify", "--quiet", &rev], Instant::now() + Duration::from_secs(2)).ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    // A ref can have the name of an abbreviated commit id: the commit must be the one that `head` names.
    let Some(commit) = head.and_then(|h| rev(format!("{h}^{{commit}}")).filter(|c| c.starts_with(h))) else {
        return Some("no head commit".into());
    };
    let short = commit.get(..12).unwrap_or(&commit);
    let Some(tree) = rev(format!("{commit}^{{tree}}")) else { return Some(format!("commit {short} is not verified; run zygo verify")) };
    match read(sd, &tree) {
        Ok(None) => Some(format!("commit {short} is not verified; run zygo verify")),
        Ok(Some(r)) if r.policy != policy.digest => Some(format!("commit {short} was verified with an older policy; run zygo verify")),
        Ok(Some(r)) if r.result == Outcome::Passed => None,
        Ok(Some(r)) => Some(format!("verification of commit {short}: {}", r.result.name())),
        Err(_) => Some(format!("verification of commit {short}: {}", Outcome::Unknown.name())),
    }
}
