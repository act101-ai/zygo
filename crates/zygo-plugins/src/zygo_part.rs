//! The zygo part of a stored plugin (plugin host design PH§6.7): the manifest `zygo/plugin.toml` and its `.wasm`
//! component, read for the host from the verified store copy. The client snapshot never holds them.

use std::path::Path;

use anyhow::{anyhow, bail, Context};
use zygo_plugin_host::Manifest;

use crate::check::{in_zygo, wasm_path, ZYGO_MANIFEST};
use crate::store::{read_verified, StoredEntry};

/// The zygo part of a stored plugin.
#[derive(Debug, Clone)]
pub struct ZygoPart {
    pub manifest: Manifest,
    pub wasm: Vec<u8>,
    /// The code digest of the stored plugin; the manifest and the `.wasm` file are code items of it.
    pub digest: String,
}

/// The zygo part of the stored plugin `e` under the store `root`, each file read with `read_verified` (listed in the
/// entry, no symlink, within its limit, hash equal to the store manifest). `None` for a plugin with no `zygo/` file.
/// A changed file, a manifest that does not parse or names another plugin, or a plugin with no digest is an error.
/// The caller holds the store lock.
pub fn read(root: &Path, e: &StoredEntry) -> anyhow::Result<Option<ZygoPart>> {
    if !e.files.keys().any(|rel| in_zygo(rel)) {
        return Ok(None);
    }
    let label = format!("{}:{}", e.marketplace, e.plugin);
    let text = read_verified(root, e, ZYGO_MANIFEST).with_context(|| label.clone())?;
    let text = String::from_utf8(text).map_err(|_| anyhow!("{label}: {ZYGO_MANIFEST} is not UTF-8"))?;
    let manifest: Manifest = toml::from_str(&text).with_context(|| format!("{label}: {ZYGO_MANIFEST}"))?;
    if manifest.name != e.plugin || manifest.version != e.version {
        bail!("{label}: {ZYGO_MANIFEST} names {} {}, not the stored {} {}", manifest.name, manifest.version, e.plugin, e.version);
    }
    let rel = wasm_path(&manifest.wasm).ok_or_else(|| anyhow!("{label}: wasm {:?} is not a file of the zygo folder", manifest.wasm))?;
    let wasm = read_verified(root, e, &rel).with_context(|| label.clone())?;
    let digest = e.digest.clone().ok_or_else(|| anyhow!("{label}: a plugin with a zygo part has no code digest"))?;
    Ok(Some(ZygoPart { manifest, wasm, digest }))
}
