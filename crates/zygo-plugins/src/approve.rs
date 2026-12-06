//! Code approvals (spec §15.7): `(marketplace, plugin, code digest)` in `approvals.toml`; a source approval row
//! (plugin sources design PS§6.11) also has `source`, the source URL of the plugin.

use std::io::Write;
use std::path::Path;

use anyhow::{bail, Context};
use serde::Deserialize;
use zygo_core::file_lock::{FileLock, Mode};
use zygo_core::paths::Paths;

use crate::check::{valid_name, CheckReport};

/// An approval that config or the release carries (team approvals, built-in digests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreApproval {
    pub marketplace: String,
    pub plugin: String,
    pub digest: String,
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    approval: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    marketplace: String,
    plugin: String,
    digest: String,
    /// PS§6.11: the source URL of a source approval; absent in a version approval.
    #[serde(default)]
    source: Option<String>,
}

fn hex64(d: &str) -> bool {
    d.len() == 64 && d.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The text of the approval step (§15.7, PH§6.11): the check report of the stored copy, which lists each plugin's
/// code items and, for a plugin with a zygo part, one line for each right and file root (`rights::approval_lines`).
pub fn approval_text(report: &CheckReport) -> String {
    report.render().trim_end().to_string()
}

/// `is_approved_in` the approvals file of the environment.
pub fn is_approved(m: &str, p: &str, digest: &str) -> bool {
    is_approved_in(&Paths::from_env().approvals_file, m, p, digest)
}

/// `approve_in` the approvals file of the environment.
pub fn approve(m: &str, p: &str, digest: &str) -> anyhow::Result<()> {
    approve_in(&Paths::from_env().approvals_file, m, p, digest)
}

/// The triple is in `file`; an unreadable or invalid file approves nothing.
pub fn is_approved_in(file: &Path, m: &str, p: &str, digest: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(file) else { return false };
    let Ok(f) = toml::from_str::<File>(&text) else { return false };
    hex64(digest) && f.approval.iter().any(|e| e.marketplace == m && e.plugin == p && e.digest == digest)
}

/// Adds the triple to `file` (once) under an exclusive lock on `<file>.lock`; temp file plus rename.
/// An invalid file is an error and is left as it is.
pub fn approve_in(file: &Path, m: &str, p: &str, digest: &str) -> anyhow::Result<()> {
    append_row(file, m, p, digest, None)
}

/// PS§5: the source URL of `origin.repo` (`https://github.com/<owner>/<repo>.git`), by the rule of `clone_url`;
/// `None` for a `repo` that the rule refuses.
pub fn source_url(repo: &str) -> Option<String> {
    crate::sync::clone_url(&format!("github:{repo}")).ok()
}

/// PS§6.11: the row of `approve_in` with the field `source` (once for the four values); each byte that is in the
/// file stays. A `source` that is not the source URL of a GitHub repository is an error.
pub fn approve_source_in(file: &Path, m: &str, p: &str, digest: &str, source: &str) -> anyhow::Result<()> {
    let repo = source.strip_prefix("https://github.com/").and_then(|r| r.strip_suffix(".git"));
    if repo.and_then(source_url).as_deref() != Some(source) {
        bail!("source is not a GitHub repository URL");
    }
    append_row(file, m, p, digest, Some(source))
}

/// PS§6.11: a row with marketplace `m`, plugin `p` and `source` (byte for byte); an unreadable or invalid file gives
/// `false`.
pub fn source_approved_in(file: &Path, m: &str, p: &str, source: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(file) else { return false };
    let Ok(f) = toml::from_str::<File>(&text) else { return false };
    f.approval.iter().any(|e| e.marketplace == m && e.plugin == p && e.source.as_deref() == Some(source))
}

fn row_in(f: &File, m: &str, p: &str, digest: &str, source: Option<&str>) -> bool {
    f.approval.iter().any(|e| e.marketplace == m && e.plugin == p && e.digest == digest && (source.is_none() || e.source.as_deref() == source))
}

/// The writer of `approve_in` and `approve_source_in`: the row, with `source` when given, appended once.
fn append_row(file: &Path, m: &str, p: &str, digest: &str, source: Option<&str>) -> anyhow::Result<()> {
    if !hex64(digest) {
        bail!("digest is not 64 lower-case hex characters");
    }
    if !valid_name(m) || !valid_name(p) {
        bail!("unsafe marketplace or plugin name");
    }
    let dir = file.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lock_path = dir.join(format!("{name}.lock"));
    let lock_file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .with_context(|| lock_path.display().to_string())?;
    let lock = FileLock::lock(lock_file, Mode::Exclusive).with_context(|| lock_path.display().to_string())?;

    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| file.display().to_string()),
    };
    let f = toml::from_str::<File>(&text).with_context(|| format!("{}: invalid approvals file", file.display()))?;
    if row_in(&f, m, p, digest, source) {
        return Ok(());
    }
    // Appended as text: every byte already in the file stays.
    let q = |v: &str| toml::Value::String(v.to_string()).to_string();
    let mut out = text;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(&format!("[[approval]]\nmarketplace = {}\nplugin = {}\ndigest = {}\n", q(m), q(p), q(digest)));
    if let Some(s) = source {
        out.push_str(&format!("source = {}\n", q(s)));
    }
    toml::from_str::<File>(&out).with_context(|| format!("{}: approval is not an array of tables", file.display()))?;

    let tmp = dir.join(format!(".{name}.{}.tmp", zygo_core::ids::ulid()));
    let res = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(out.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, file)
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e).with_context(|| file.display().to_string());
    }
    drop(lock);
    Ok(())
}
