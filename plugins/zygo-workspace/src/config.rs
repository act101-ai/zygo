//! The core config sections that the moved code reads (`core-config.section`, D47): `[limits]`, `[mail]`,
//! `[workspace]`, `[loadout.<name>]` and the names of `[profile.<name>]`, with the defaults of the core schema
//! (`crates/zygo-config/src/schema.rs`). Each section comes as the TOML text of the merged config.

use std::collections::BTreeMap;

use serde::Deserialize;

/// `[limits] max_members` when no layer sets it (R§9.4).
pub const MAX_MEMBERS_DEFAULT: u32 = 8;

/// The loadout that needs no config (workspaces design W§11, AU45).
pub const BUILTIN_LOADOUT: &str = "solo";

/// The name of the loadout that the workspace definition gives (R§9.1).
pub const REPOSITORY_LOADOUT: &str = "repository";

/// The client ids of the core, in its order (`zygo_core::Agent::ALL`), with the facts of the loadout rules: whether a
/// pane of the client may set `config_dir` (`config_dir_env` is set) and `pool` (a passthrough credential and a config
/// folder).
pub const CLIENTS: [Client; 2] =
    [Client { id: "claude-code", config_dir: true, pool: true }, Client { id: "opencode", config_dir: false, pool: false }];

/// One client of [`CLIENTS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Client {
    pub id: &'static str,
    pub config_dir: bool,
    pub pool: bool,
}

/// The client of `kind`, or none.
pub fn client(kind: &str) -> Option<Client> {
    CLIENTS.iter().copied().find(|c| c.id == kind)
}

/// The values of `loadout.<name>.window.pane.kind` (W§11): each client id, then `shell`.
pub const LOADOUT_KINDS: [&str; 3] = ["claude-code", "opencode", "shell"];

/// The values of `loadout.<name>.window.pane.job` (R§9.3).
pub const JOBS: [&str; 2] = ["orchestrator", "worker"];

/// `[limits]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub max_members: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_members: MAX_MEMBERS_DEFAULT }
    }
}

/// `[mail]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Mail {
    pub keep: String,
    pub wake_gap: String,
    pub host: Option<String>,
    pub sync_gap: String,
    pub workspace: BTreeMap<String, MailWorkspace>,
}

impl Default for Mail {
    fn default() -> Self {
        Mail { keep: "30d".into(), wake_gap: "30s".into(), host: None, sync_gap: "60s".into(), workspace: BTreeMap::new() }
    }
}

/// `[mail.workspace.<name>]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct MailWorkspace {
    pub sync: Option<String>,
    pub host: Option<String>,
}

/// `[workspace]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub default_loadout: String,
    pub pool: Option<String>,
}

impl Default for Workspace {
    fn default() -> Self {
        Workspace { default_loadout: BUILTIN_LOADOUT.into(), pool: None }
    }
}

/// `[loadout.<name>]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Loadout {
    pub slice: Option<String>,
    pub window: Vec<Window>,
}

/// `[[loadout.<name>.window]]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Window {
    pub pane: Vec<Pane>,
}

/// `[[loadout.<name>.window.pane]]`: the keys that the loadout rules read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Pane {
    pub kind: String,
    pub name: Option<String>,
    pub job: Option<String>,
    pub profile: Option<String>,
    /// The removed key `passthrough`, any value.
    pub passthrough: Option<Removed>,
    pub config_dir: Option<String>,
    pub pool: bool,
}

/// A removed key that the file holds (any value): read only so that the check can refuse it by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Removed;

impl<'de> Deserialize<'de> for Removed {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(d).map(|_| Removed)
    }
}

/// The sections of the merged config that the config checks read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    pub limits: Limits,
    pub mail: Mail,
    pub workspace: Workspace,
    pub loadout: BTreeMap<String, Loadout>,
    /// The names of `[profile.<name>]`.
    pub profiles: Vec<String>,
}

impl Config {
    /// The config from the section texts that `section` gives (`None` for an absent section).
    pub fn from_sections(section: &dyn Fn(&str) -> Result<Option<String>, String>) -> Result<Config, String> {
        fn parse<T: for<'de> Deserialize<'de> + Default>(name: &str, text: Option<String>) -> Result<T, String> {
            match text {
                Some(t) => toml::from_str(&t).map_err(|e| format!("config {name}: {e}")),
                None => Ok(T::default()),
            }
        }
        let profiles: BTreeMap<String, toml::Value> = parse("profile", section("profile")?)?;
        Ok(Config {
            limits: parse("limits", section("limits")?)?,
            mail: parse("mail", section("mail")?)?,
            workspace: parse("workspace", section("workspace")?)?,
            loadout: parse("loadout", section("loadout")?)?,
            profiles: profiles.into_keys().collect(),
        })
    }
}
