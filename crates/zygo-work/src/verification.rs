//! The verification record (verification gate design VG§7.4): one file per tested tree,
//! `$ZYGO_SESSION_DIR/verify/<tree>.json`, mode 0600, written by `zygo verify` and read by the guard `verification`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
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
