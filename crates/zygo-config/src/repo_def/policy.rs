//! The verification policy `.zygo/verification.toml`: the default-branch read (VG§6.1), the approval rows
//! (VG§6.2) and the policy in force (VG§6.3). It is not part of the workspace digest.

use std::path::Path;
use std::time::Instant;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use toml::{Table, Value};
use zygo_core::esc;

use super::read::{default_commit, is_oid, list, ListFail, NoHead, BUDGET};
use super::store::{append_row, hex64, id16, quoted};
use super::{short, GitRunner, Stored};

pub const POLICY_PATH: &str = ".zygo/verification.toml";
/// VG§6.1: 64 KiB.
pub const POLICY_MAX: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Policy {
    pub bytes: Vec<u8>,
    /// SHA-256 of `bytes` only, 64 lower-case hex.
    pub digest: String,
    /// The commit that the bytes were read from.
    pub commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefaultPolicy {
    Absent { full_ref: Option<String> },
    Unread { why: String },
    Invalid { full_ref: Option<String>, commit: String, why: String },
    Found { full_ref: String, policy: Policy },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyRow {
    pub digest: String,
    pub commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InForce {
    None,
    Unreadable { why: String },
    Approved(Policy),
}

/// VG§6.1: the policy of the default branch, found with the ref rules of R§6.1, under one budget.
pub fn read_default_policy(top: &Path, git: &dyn GitRunner) -> DefaultPolicy {
    super::trap("read_default_policy");
    let d = Instant::now() + BUDGET;
    let (full_ref, commit) = match default_commit(top, git, d) {
        Ok(head) => head,
        Err(NoHead::Absent(full_ref)) => return DefaultPolicy::Absent { full_ref: Some(full_ref) },
        Err(NoHead::Unread(why)) => return DefaultPolicy::Unread { why },
    };
    match read_policy(top, git, &commit, d) {
        Ok(Some(policy)) => DefaultPolicy::Found { full_ref, policy },
        Ok(None) => DefaultPolicy::Absent { full_ref: Some(full_ref) },
        Err(Fault::Unread(why)) => DefaultPolicy::Unread { why },
        Err(Fault::Invalid(why)) => DefaultPolicy::Invalid { full_ref: Some(full_ref), commit, why },
    }
}

/// VG§7.2: the commit of the default branch, found with the ref rules of [`read_default_policy`].
pub fn default_branch_commit(top: &Path, git: &dyn GitRunner) -> Result<String, String> {
    match default_commit(top, git, Instant::now() + BUDGET) {
        Ok((_, commit)) => Ok(commit),
        Err(NoHead::Absent(full_ref)) => Err(format!("no default branch at {}", esc(&full_ref))),
        Err(NoHead::Unread(why)) => Err(why),
    }
}

/// Why the policy of a commit was not read.
enum Fault {
    Unread(String),
    Invalid(String),
}

impl From<ListFail> for Fault {
    fn from(f: ListFail) -> Self {
        match f {
            ListFail::Fail(f) => Fault::Unread(f.why),
            ListFail::Invalid(why) => Fault::Invalid(why),
        }
    }
}

/// The policy at `commit`, `None` when the commit has no such file. It lists `.zygo` and the one file only, so no
/// other entry of `.zygo/` has an effect.
fn read_policy(top: &Path, git: &dyn GitRunner, commit: &str, d: Instant) -> Result<Option<Policy>, Fault> {
    let invalid = |what: &str| Fault::Invalid(format!("{POLICY_PATH}{what}"));
    let Some(zygo) = list(top, git, commit, ".zygo", None, b"", d)?.pop() else { return Ok(None) };
    // VG-G7: a `.zygo` that is not a folder holds no policy.
    if !zygo.tree() {
        return Ok(None);
    }
    let Some(e) = list(top, git, commit, POLICY_PATH, Some(&zygo.oid), b".zygo/", d)?.pop() else { return Ok(None) };
    if !e.regular() {
        return Err(invalid(" is not a regular file"));
    }
    if e.size > POLICY_MAX {
        return Err(invalid(&format!(" is larger than {POLICY_MAX} bytes")));
    }
    let o = git.git(top, &["cat-file", "blob", &e.oid], d).map_err(|w| Fault::Unread(format!("git cat-file: {w}")))?;
    if !o.status.success() {
        return Err(Fault::Unread("git cat-file: failed".into()));
    }
    let bytes = o.stdout;
    if bytes.len() as u64 != e.size {
        return Err(invalid(&format!(": read {} bytes, listed {}", bytes.len(), e.size)));
    }
    let Ok(text) = std::str::from_utf8(&bytes) else { return Err(invalid(" is not UTF-8")) };
    // R-C7: the message and the position only, never the source line.
    let table = text.parse::<Table>().map_err(|e| invalid(&format!(": {}", crate::repo_file::syntax_error(text, e.message(), e.span()))))?;
    if table.get("meta").and_then(|m| m.get("schema_version")).and_then(Value::as_integer) != Some(1) {
        return Err(invalid(": [meta] schema_version must be the integer 1"));
    }
    let digest = hex::encode(Sha256::digest(&bytes));
    Ok(Some(Policy { bytes, digest, commit: commit.to_string() }))
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    verification: Vec<Value>,
}

/// The last row of `ws_id`. A later row whose owner cannot be told (no valid `id`) is malformed too: it could be the
/// last row of `ws_id`.
fn last_row(f: &File, ws_id: &str) -> Result<Option<PolicyRow>, String> {
    for row in f.verification.iter().rev() {
        let field = |k: &str| row.get(k).and_then(Value::as_str);
        match field("id") {
            Some(id) if id == ws_id => {}
            Some(id) if id16(id) => continue,
            _ => return Err("a [[verification]] row has no valid id".into()),
        }
        return match (field("digest"), field("commit")) {
            (Some(digest), Some(commit)) if hex64(digest) && is_oid(commit) => Ok(Some(PolicyRow { digest: digest.into(), commit: commit.into() })),
            _ => Err("the last [[verification]] row is malformed".into()),
        };
    }
    Ok(None)
}

/// VG§6.3: the last `[[verification]]` row of `ws_id` in `file`. A missing file has none; an unreadable or invalid
/// file, or a malformed last row, is an error.
pub fn approved_policy_in(file: &Path, ws_id: &str) -> Result<Option<PolicyRow>, String> {
    let shown = || esc(&file.display().to_string()).to_string();
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", shown())),
    };
    let f = toml::from_str::<File>(&text).map_err(|e| format!("{}: {}", shown(), crate::repo_file::syntax_error(&text, e.message(), e.span())))?;
    last_row(&f, ws_id).map_err(|why| format!("{}: {why}", shown()))
}

/// VG§6.2: appends a row to `file` with the write protocol of R§7.2. `AlreadyPresent` only when the last row of
/// `ws_id` has this digest and commit.
pub fn approve_policy_in(file: &Path, ws_id: &str, digest: &str, commit: &str) -> anyhow::Result<Stored> {
    if !id16(ws_id) {
        anyhow::bail!("workspace id is not 16 lower-case hex characters");
    }
    if !hex64(digest) {
        anyhow::bail!("digest is not 64 lower-case hex characters");
    }
    if !is_oid(commit) {
        anyhow::bail!("commit is not an object id");
    }
    let row = format!("id = {}\ndigest = {}\ncommit = {}\n", quoted(ws_id), quoted(digest), quoted(commit));
    let want = PolicyRow { digest: digest.into(), commit: commit.into() };
    append_row(file, "verification", &row, |f: &File| last_row(f, ws_id).is_ok_and(|r| r == Some(want)))
}

/// VG§6.3: the bytes of the approved row, read from its commit and compared with its digest. The default branch is
/// not used.
pub fn policy_in_force(top: &Path, ws_id: &str, file: &Path, git: &dyn GitRunner) -> InForce {
    super::trap("policy_in_force");
    let row = match approved_policy_in(file, ws_id) {
        Ok(Some(row)) => row,
        Ok(None) => return InForce::None,
        Err(why) => return InForce::Unreadable { why },
    };
    let unreadable = |why: &str| InForce::Unreadable { why: format!("commit {}: {why}", short(&row.commit)) };
    match read_policy(top, git, &row.commit, Instant::now() + BUDGET) {
        Ok(Some(policy)) if policy.digest == row.digest => InForce::Approved(policy),
        Ok(Some(_)) => unreadable("the digest of the policy is not the approved digest"),
        Ok(None) => unreadable(&format!("no {POLICY_PATH}")),
        Err(Fault::Unread(why) | Fault::Invalid(why)) => unreadable(&why),
    }
}
