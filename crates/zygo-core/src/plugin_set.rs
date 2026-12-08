//! The active plugin set of a session (plugin host design PH§6.8, PH§6.9): the launcher writes it to
//! `plugins.json` in the session directory; each hook, MCP and verb process of the session reads it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::session_dir::{write_atomic, SessionDir};

/// The plugins of a session that the launcher selected, checked and precompiled.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveSet {
    /// The id of the set in the usage store (`zygo_usage::schema::plugin_set_id`).
    pub set_id: String,
    pub plugins: Vec<ActivePlugin>,
    /// The `[features]` toggles that were on at launch: the `toggles` of the plugins' session facts (PH§6.4).
    #[serde(default)]
    pub toggles: Vec<String>,
}

/// One plugin of the active set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivePlugin {
    /// The plugin name: the manifest name, equal to the marketplace entry name.
    pub name: String,
    pub marketplace: String,
    pub version: String,
    /// The verified code digest of the store copy: the name of its precompiled file (PH§6.2).
    pub digest: String,
    /// The `zygo:host` major that the plugin is bound to.
    pub interface: u32,
    /// The `[features]` key that gates the plugin's contributions (PH§6.9, D21).
    #[serde(default)]
    pub toggle: Option<String>,
    /// The folder of the store copy: `<plugin_store>/<marketplace>/<name>/<version>/`.
    pub store_dir: PathBuf,
    /// The plugin's table `[plugin.<name>]`, merged over the config layers, as TOML text (PH§6.4 `config`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub config: String,
}

impl ActivePlugin {
    /// `<marketplace>:<name>`.
    pub fn label(&self) -> String {
        format!("{}:{}", self.marketplace, self.name)
    }
}

impl ActiveSet {
    /// The set of `plugins.json` in `dir`; `None` when the file is missing or does not parse.
    pub fn load(dir: &SessionDir) -> Option<ActiveSet> {
        let bytes = std::fs::read(dir.plugins_json()).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Writes `plugins.json` in `dir`: a unique temp file, then a rename.
    pub fn save(&self, dir: &SessionDir) -> anyhow::Result<()> {
        write_atomic(&dir.plugins_json(), &serde_json::to_vec_pretty(self)?)
    }
}

/// The record of the plugin copy of a session (`<session>/plugin-set/manifest.json`, PH§6.2): for each plugin of the
/// set, its digest and the hash of each copied file. Written by the launch; a session checks its copy against it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyRecord {
    pub plugins: Vec<CopyEntry>,
}

/// One plugin of a [`CopyRecord`]; `files` are keyed by the path under the plugin folder (`zygo/plugin.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyEntry {
    pub marketplace: String,
    pub plugin: String,
    pub version: String,
    pub digest: String,
    pub files: BTreeMap<String, CopyFile>,
}

/// The SHA-256 of a copied file, in lower-case hex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyFile {
    pub sha256: String,
}

impl CopyRecord {
    /// Writes `plugin-set/manifest.json` in `dir`: a unique temp file, then a rename.
    pub fn save(&self, dir: &SessionDir) -> anyhow::Result<()> {
        std::fs::create_dir_all(dir.plugin_set())?;
        write_atomic(&dir.plugin_set().join("manifest.json"), &serde_json::to_vec_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_set_loads_and_a_bad_file_is_none() {
        let t = tempfile::tempdir().unwrap();
        let dir = SessionDir::new(t.path().to_path_buf());
        assert_eq!(ActiveSet::load(&dir), None);
        let set = ActiveSet {
            set_id: "abc".into(),
            plugins: vec![ActivePlugin {
                name: "p".into(),
                marketplace: "m".into(),
                version: "1.0.0".into(),
                digest: "d".into(),
                interface: 1,
                toggle: Some("mail".into()),
                store_dir: t.path().join("store"),
                config: "k = 1\n".into(),
            }],
            toggles: vec!["mail".into()],
        };
        set.save(&dir).unwrap();
        assert_eq!(ActiveSet::load(&dir), Some(set));
        std::fs::write(dir.plugins_json(), b"{").unwrap();
        assert_eq!(ActiveSet::load(&dir), None);
    }
}
