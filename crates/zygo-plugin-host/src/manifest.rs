//! The manifest `zygo/plugin.toml` of a plugin (PH§6.7) and the plugin a set is loaded from.

use serde::Deserialize;

use crate::point::Point;

/// The serde form of `zygo/plugin.toml` (PH§6.7).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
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
    /// The names of the contributions, for each extension point.
    #[serde(default)]
    pub contributes: Contributes,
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
