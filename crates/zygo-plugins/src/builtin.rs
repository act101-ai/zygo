//! The built-in marketplace `zygo`: the pre-approved code digests compiled into the binary (the pin file of the build,
//! MK§6.5; spec §15.7, §15.9), and the writer that `pin_digests` runs (the pin file text).
//!
//! A first-party plugin with a `zygo/` part (plugin host design PH§6.10, D8, D23) is pinned like any other plugin: its
//! digest covers `zygo/plugin.toml` and `zygo/plugin.wasm`. A pinned digest comes only from a plugin that passes the
//! check; a missing `.wasm` file is a check failure.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail};
use serde::Deserialize;

use crate::approve::PreApproval;
use crate::check::{check_dir_modes, CheckReport, PluginReport};

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    approval: Vec<Row>,
}
#[derive(Deserialize)]
struct Row {
    marketplace: String,
    plugin: String,
    digest: String,
}

/// The pre-approvals compiled into the binary: the pin file of the build (`zygo_config::marketplace_pin::builtin`, MK§6.5),
/// as marketplace `zygo` rows in file order. A build with no pin file has none.
pub fn approved() -> Vec<PreApproval> {
    zygo_config::marketplace_pin::builtin().map(approved_from_pin).unwrap_or_default()
}

/// The pre-approvals of `pin`: one marketplace `zygo` row for each block, in file order.
pub fn approved_from_pin(pin: &zygo_config::marketplace_pin::Pin) -> Vec<PreApproval> {
    pin.approvals
        .iter()
        .map(|(plugin, digest)| PreApproval {
            marketplace: zygo_config::marketplace_pin::MARKETPLACE.into(),
            plugin: plugin.clone(),
            digest: digest.clone(),
        })
        .collect()
}

/// The `[[approval]]` rows of `text` in file order; the `ref` and `commit` keys are ignored.
pub fn approved_from(text: &str) -> anyhow::Result<Vec<PreApproval>> {
    let f: File = toml::from_str(text)?;
    Ok(f.approval.into_iter().map(|r| PreApproval { marketplace: r.marketplace, plugin: r.plugin, digest: r.digest }).collect())
}

fn q(s: &str) -> String {
    toml::Value::String(s.into()).to_string()
}

/// The checked plugin `name` of `r`; an error when it is missing or has a violation.
fn checked<'a>(r: &'a CheckReport, name: &str) -> anyhow::Result<&'a PluginReport> {
    let p = found(r, name)?;
    if let Some(v) = p.violations.first() {
        bail!("{name}: {}", crate::sync::check_failed(v));
    }
    Ok(p)
}

fn found<'a>(r: &'a CheckReport, name: &str) -> anyhow::Result<&'a PluginReport> {
    r.plugins.iter().find(|p| p.name == name).ok_or_else(|| anyhow!("{name} is not in the marketplace"))
}

/// The code digest of plugin `name` of `r`, a checkout or a fixture tree: the digest of a plugin that passes the check,
/// else an error. A missing `.wasm` file is a check failure, whatever file is beside it.
fn pinned_digest(r: &CheckReport, name: &str) -> anyhow::Result<Option<String>> {
    checked(r, name).map(|p| p.digest.clone())
}

/// `check_dir` with the exec bits read from disk, so no git runs.
fn check_on_disk(root: &Path) -> CheckReport {
    check_dir_modes(root, Instant::now() + Duration::from_secs(2), Some(disk_modes(root)))
}

/// The text of an approved-digest file for the marketplace checkout at `root`: the header, then one
/// block per name of `plugins` whose digest is `Some`, in argument order, marketplace `act101` (the `pin_digests`
/// example renames it to `zygo`).
pub fn render_approved(root: &Path, git_ref: &str, commit: &str, plugins: &[String]) -> anyhow::Result<String> {
    let r = check_on_disk(root);
    let mut out = format!("# Written by pin_digests. Do not edit.\nref = {}\ncommit = {}\n", q(git_ref), q(commit));
    for name in plugins {
        let Some(d) = &pinned_digest(&r, name)? else { continue };
        out.push_str(&format!("\n[[approval]]\nmarketplace = \"act101\"\nplugin = {}\ndigest = {}\n", q(name), q(d)));
    }
    Ok(out)
}

/// `path` relative to `root`, `/`-separated.
fn rel_of(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")
}

/// D2: on unix, each regular file under `root` (links not followed, `.git` skipped) → `100755` or `100644`
/// from its exec bits; elsewhere empty.
fn disk_modes(root: &Path) -> HashMap<String, String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        walkdir::WalkDir::new(root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| e.file_name() != ".git")
            .flatten()
            .filter(|e| e.file_type().is_file())
            .filter_map(|e| {
                let mode = e.metadata().ok()?.permissions().mode();
                Some((rel_of(root, e.path()), if mode & 0o111 != 0 { "100755" } else { "100644" }.to_string()))
            })
            .collect()
    }
    #[cfg(not(unix))]
    {
        let _ = root;
        HashMap::new()
    }
}
