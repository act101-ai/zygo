//! The manifest `zygo/plugin.toml` of a plugin (PH§6.7) and the plugin a set is loaded from.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::point::Point;

/// The serde form of `zygo/plugin.toml` (PH§6.7).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Manifest {
    /// Equals the marketplace entry name.
    pub name: String,
    /// Equals the `plugin.json` version.
    pub version: String,
    /// The majors of the host interface that the plugin supports (PH§6.4).
    pub interface: Vec<u32>,
    /// The component file, relative to `zygo/`.
    pub wasm: String,
    /// The `[features]` key that gates the plugin (PH§6.9).
    #[serde(default)]
    pub toggle: Option<String>,
    /// Right `exec`: the programs the plugin may run (PH§6.6).
    #[serde(default)]
    pub exec: Vec<String>,
    /// Right `git` (PH§6.6).
    #[serde(default)]
    pub git: bool,
    /// The file roots other than `data` and `session` (PH§6.6).
    #[serde(default)]
    pub fs: Vec<FsRoot>,
    /// The environment names the plugin reads (D42), from the fixed list [`ENV_NAMES`].
    #[serde(default)]
    pub env: Vec<String>,
    /// The programs of `exec` that get zygo's full environment (D44).
    #[serde(default)]
    pub inherit_env: Vec<String>,
    /// The allowed first arguments of `exec zygo` (D44). Required when `exec` holds `zygo`.
    #[serde(default)]
    pub zygo_verbs: Vec<String>,
    /// The core config sections the plugin reads (D47).
    #[serde(default)]
    pub config: Vec<String>,
    /// Right `probe` (D48): path metadata, the uid, the socket check.
    #[serde(default)]
    pub probe: bool,
    /// Right `work_units` (D32): the `work_units` rows and verdicts of the calling session, the facts of the core's
    /// work seam and the tail of a message file that a guarded command names (PH-24).
    #[serde(default)]
    pub work_units: bool,
    /// A stage plugin that two requests of one session may run at the same time, on at most [`crate::host::POOL_MAX`]
    /// instances (D4). Without it the session has one instance and the calls take it in turn.
    #[serde(default)]
    pub concurrent: bool,
    /// The raised time limits of named contributions (D43): `"<point>.<name>" = <ms>`.
    #[serde(default)]
    pub limits: BTreeMap<String, u64>,
    /// The contributions that the plugin's `toggle` does not gate (D56), each `"<point>.<name>"` of a declared
    /// contribution: they stay on when the `[features]` key is off, as the always-on modules they moved out of did.
    #[serde(default)]
    pub ungated: Vec<String>,
    /// The names of the contributions, for each extension point.
    #[serde(default)]
    pub contributes: Contributes,
}

/// The environment names a plugin may declare in `env = [..]` (D42). Another name turns the plugin off.
/// `ZYGO_SESSION_DIR` (the session test of `zygo workspace approve`) and `XDG_RUNTIME_DIR` (the folder of a slice
/// wrapper of `zygo up`) are of the moved workspace verbs (PH-23).
pub const ENV_NAMES: &[&str] = &[
    "ZYGO_WORKSPACE",
    "ZYGO_PANE",
    "ZYGO_SESSION",
    "ZYGO_SESSION_DIR",
    "TMUX",
    "TMUX_PANE",
    "XDG_RUNTIME_DIR",
    "GIT_CEILING_DIRECTORIES",
    "GIT_DISCOVERY_ACROSS_FILESYSTEM",
];

/// The core config sections that no plugin may read (D47): they hold credentials.
/// These are the config names of D3: `provider`, `serve` and `marketplace` hold credentials. `server` is declarable
/// but a plugin reads it through [`without_token`]. Each name is a TOML key: `marketplace` is the key of the list
/// `Config.marketplaces` (`[[marketplace]]`), not `marketplaces`.
pub const CREDENTIAL_SECTIONS: &[&str] = &["provider", "serve", "marketplace"];

/// The TOML text of the core config section `name` as a plugin may read it: the key `token` of `server` is removed
/// (D3). Another section is unchanged. A `server` text that does not parse is an error: no text goes out unchecked.
pub fn without_token(name: &str, text: &str) -> Result<String, String> {
    if name != "server" {
        return Ok(text.to_string());
    }
    let mut table: toml::Table = toml::from_str(text).map_err(|e| format!("config section {name} does not parse: {e}"))?;
    table.remove("token");
    toml::to_string(&table).map_err(|e| format!("config section {name} does not serialize: {e}"))
}

impl Manifest {
    /// One line for each declared right that this host refuses (D42 to D47): an `env` name outside [`ENV_NAMES`], a
    /// `config` section that holds credentials or is another plugin's table, `exec` with `zygo` and no `zygo_verbs`,
    /// an `inherit_env` program that `exec` does not declare, and a `[limits]` key that is not `<point>.<name>` of a
    /// declared contribution of a point whose limit can be raised.
    pub fn refusals(&self) -> Vec<String> {
        let mut out = Vec::new();
        for n in &self.env {
            if !ENV_NAMES.contains(&n.as_str()) {
                out.push(format!("env {n:?} is not one of {}", ENV_NAMES.join(", ")));
            }
        }
        for c in &self.config {
            let top = c.split('.').next().unwrap_or_default();
            if CREDENTIAL_SECTIONS.contains(&top) {
                out.push(format!("config section {c:?} holds credentials"));
            } else if top == "plugin" && c != &format!("plugin.{}", self.name) {
                out.push(format!("config section {c:?} is the table of another plugin"));
            }
        }
        if self.exec.iter().any(|p| p == "zygo") && self.zygo_verbs.is_empty() {
            out.push("exec holds zygo and zygo_verbs is empty".to_string());
        }
        for p in &self.inherit_env {
            if !self.exec.contains(p) {
                out.push(format!("inherit_env {p:?} is not a program of exec"));
            }
        }
        for key in self.limits.keys() {
            let point = key.split_once('.').and_then(|(p, n)| Point::ALL.iter().find(|x| x.as_str() == p).map(|x| (*x, n)));
            match point {
                None => out.push(format!("limits key {key:?} is not <point>.<name>")),
                Some((p, _)) if p.limit_cap().is_none() => out.push(format!("limits key {key:?}: the {} limit cannot be raised", p.as_str())),
                Some((p, n)) if !self.contributes.names(p).iter().any(|c| c == n) => {
                    out.push(format!("limits key {key:?}: the manifest declares no {} {n}", p.as_str()))
                }
                Some(_) => {}
            }
        }
        for key in &self.ungated {
            let declared = key
                .split_once('.')
                .and_then(|(p, n)| Point::ALL.iter().find(|x| x.as_str() == p).map(|x| (*x, n)))
                .is_some_and(|(p, n)| self.contributes.names(p).iter().any(|c| c == n));
            if !declared {
                out.push(format!("ungated {key:?} is not <point>.<name> of a declared contribution"));
            }
        }
        out
    }

    /// The contribution `<point>.<name>` is not gated by the plugin's `toggle` (D56).
    pub fn is_ungated(&self, point: Point, name: &str) -> bool {
        self.ungated.iter().any(|k| k.split_once('.').is_some_and(|(p, n)| p == point.as_str() && n == name))
    }
}

/// A file root of PH§6.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum FsRoot {
    #[serde(rename = "data")]
    Data,
    #[serde(rename = "session")]
    Session,
    #[serde(rename = "repo:read")]
    RepoRead,
    #[serde(rename = "workspace")]
    Workspace,
}

impl FsRoot {
    /// The text of the root in a manifest.
    pub fn as_str(self) -> &'static str {
        match self {
            FsRoot::Data => "data",
            FsRoot::Session => "session",
            FsRoot::RepoRead => "repo:read",
            FsRoot::Workspace => "workspace",
        }
    }
}

/// The names of the contributions of a plugin, one list for each extension point of PH§6.3.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Contributes {
    #[serde(default)]
    pub stages: Vec<String>,
    #[serde(default)]
    pub hooks: Vec<String>,
    #[serde(default)]
    pub guards: Vec<String>,
    #[serde(default)]
    pub segments: Vec<String>,
    #[serde(default)]
    pub filters: Vec<String>,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub verbs: Vec<String>,
    #[serde(default)]
    pub sentences: Vec<String>,
    #[serde(default)]
    pub doctor: Vec<String>,
    #[serde(default)]
    pub config: Vec<String>,
    #[serde(default)]
    pub metrics: Vec<String>,
}

impl Contributes {
    /// The names for one extension point, in manifest order.
    pub fn names(&self, point: Point) -> &[String] {
        match point {
            Point::ProxyStage => &self.stages,
            Point::Hook => &self.hooks,
            Point::Guard => &self.guards,
            Point::Segment => &self.segments,
            Point::Filter => &self.filters,
            Point::Tool => &self.tools,
            Point::Verb => &self.verbs,
            Point::Sentence => &self.sentences,
            Point::Doctor => &self.doctor,
            Point::Config => &self.config,
            Point::Metric => &self.metrics,
        }
    }
}

/// A plugin to load: its manifest, its component bytes and its verified digest.
#[derive(Debug, Clone)]
pub struct PluginSource {
    /// The marketplace the plugin comes from: the `<m>` of the lines `plugin <m>:<p>: …` (PH§6.4).
    pub marketplace: String,
    pub manifest: Manifest,
    pub wasm: Vec<u8>,
    pub digest: String,
}

impl PluginSource {
    /// `<marketplace>:<name>`, the form of a plugin in the load lines.
    pub fn label(&self) -> String {
        format!("{}:{}", self.marketplace, self.manifest.name)
    }
}

#[cfg(test)]
mod credential_sections_tests {
    use super::CREDENTIAL_SECTIONS;

    /// Each name of `CREDENTIAL_SECTIONS` is a top-level key of the serialized core config, so a rename of a key in
    /// `zygo-config` fails here.
    #[test]
    fn credential_sections_are_top_level_config_keys() {
        let config: zygo_config::Config =
            toml::from_str("[provider.p]\nkind = \"api-key\"\n\n[[marketplace]]\nname = \"m\"\nsource = \"https://example.com/m.git\"\n")
                .expect("config parses");
        let text = toml::to_string(&config).expect("config serializes");
        let table: toml::Table = text.parse().expect("serialized config is TOML");
        for name in CREDENTIAL_SECTIONS {
            assert!(table.contains_key(*name), "`{name}` is not a top-level key of the core config:\n{text}");
        }
    }
}
