//! The parts of `zygo-config` that the moved workspace code uses, ported for the component build (PH-23): the config
//! sections of `core-config.section` as the schema types of the core (`crates/zygo-config/src/schema.rs`), the
//! config-check rules of `limits-members`, `mail` and `loadouts`, the workspace definition `.zygo/` (`repo_def`) and
//! the git helpers of `repo_file`. The binary's crate does not build for `wasm32-wasip2` (its key stores), and a
//! plugin does not link the binary's crates (PH-C8).

pub mod check;
pub mod pin;
pub mod repo_def;
pub mod repo_file;

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::zcore::{Agent, ClientSpec};

pub use check::{Severity, Violation};

/// `[limits] max_members` when no layer sets it (R§9.4).
pub const MAX_MEMBERS_DEFAULT: u32 = 8;

/// The sections of the merged config that the moved code reads; the other sections of the core schema are not read.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub profile: BTreeMap<String, ProfileConfig>,
    pub server: ServerConfig,
    pub limits: LimitsConfig,
    pub mail: MailConfig,
    pub workspace: WorkspaceConfig,
    pub loadout: BTreeMap<String, Loadout>,
}

/// The config sections that the component reads (`config = [...]` of the manifest).
pub const SECTIONS: [&str; 6] = ["profile", "server", "limits", "mail", "workspace", "loadout"];

impl Config {
    /// The config from the section texts that `section` gives (`None` for an absent section, which takes its
    /// default).
    pub fn from_sections(section: &dyn Fn(&str) -> Result<Option<String>, String>) -> Result<Config, String> {
        let mut t = toml::Table::new();
        for name in SECTIONS {
            if let Some(text) = section(name)? {
                let v: toml::Table = toml::from_str(&text).map_err(|e| format!("config {name}: {e}"))?;
                t.insert(name.to_string(), toml::Value::Table(v));
            }
        }
        toml::Value::Table(t).try_into().map_err(|e: toml::de::Error| format!("config: {e}"))
    }
}

/// `[profile.<name>]`: the keys that a repository profile sets (R§8).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileConfig {
    pub overrides: BTreeMap<String, String>,
    pub disabled: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learn_capture: Option<toml::Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LimitsConfig {
    pub max_members: u32,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        LimitsConfig { max_members: MAX_MEMBERS_DEFAULT }
    }
}

/// `[mail.workspace.<name>]` (mail sync design S§11).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MailSyncWorkspace {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sync: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
}

/// `[mail]` (workspace mail design M§11; mail sync design S§11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MailConfig {
    pub keep: String,
    pub max_unread: u32,
    pub wake_gap: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    pub sync_gap: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub workspace: BTreeMap<String, MailSyncWorkspace>,
}

impl Default for MailConfig {
    fn default() -> Self {
        MailConfig { keep: "30d".into(), max_unread: 500, wake_gap: "30s".into(), host: None, sync_gap: "60s".into(), workspace: BTreeMap::new() }
    }
}

/// A duration written as `<n>s`, `<n>m`, `<n>h` or `<n>d`: ASCII digits and one unit letter. `None` for any other
/// text and for a value that does not fit in `u64` seconds.
pub fn parse_duration(s: &str) -> Option<Duration> {
    check::parse_duration(s).map(Duration::from_secs)
}

/// `[mail] sync_gap`: [`parse_duration`] without the `d` unit.
pub fn parse_sync_gap(s: &str) -> Option<Duration> {
    if s.ends_with('d') {
        return None;
    }
    parse_duration(s)
}

pub use check::{valid_mail_host, valid_sync_branch};

/// The mail sync settings of one workspace, resolved by [`sync_for`] (S§11, S§7.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncSettings {
    pub branch: String,
    pub remote: String,
    pub host: String,
    pub sync_gap: Duration,
}

/// Why [`sync_for`] gives no mail sync for a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncOff {
    NotOn,
    NoHost,
    BadHost,
    BadBranch,
    BadGap,
    Unconfirmed,
}

/// The mail sync settings of workspace `ws_name` (S§11, S§7.1).
pub fn sync_for(cfg: &Config, ws_name: &str) -> Result<SyncSettings, SyncOff> {
    let ws = cfg.mail.workspace.get(ws_name).ok_or(SyncOff::NotOn)?;
    let branch = ws.sync.as_ref().ok_or(SyncOff::NotOn)?;
    if !valid_sync_branch(branch) {
        return Err(SyncOff::BadBranch);
    }
    let host = ws.host.as_ref().or(cfg.mail.host.as_ref()).ok_or(SyncOff::NoHost)?;
    if !valid_mail_host(host) {
        return Err(SyncOff::BadHost);
    }
    let sync_gap = parse_sync_gap(&cfg.mail.sync_gap).ok_or(SyncOff::BadGap)?;
    Ok(SyncSettings { branch: branch.clone(), remote: ws.remote.clone().unwrap_or_else(|| "origin".into()), host: host.clone(), sync_gap })
}

/// The loadout that needs no config (W§11, AU45).
pub const BUILTIN_LOADOUT: &str = "solo";

/// The name of the loadout that the workspace definition gives (R§9.1).
pub const REPOSITORY_LOADOUT: &str = "repository";

/// The values of `loadout.<name>.window.pane.kind` (W§11): the id of each client of `Agent::ALL`, then `shell`.
pub const LOADOUT_KINDS: [&str; Agent::COUNT + 1] = {
    let mut kinds = ["shell"; Agent::COUNT + 1];
    let mut i = 0;
    while i < Agent::COUNT {
        kinds[i] = Agent::ALL[i].spec().id;
        i += 1;
    }
    kinds
};

/// The values of `loadout.<name>.window.pane.job` (R§9.3).
pub const JOBS: [&str; 2] = ["orchestrator", "worker"];

pub use check::or_list;

/// The id of each client of `Agent::ALL` whose descriptor passes `f`, in that order.
pub fn kinds_where(f: fn(&ClientSpec) -> bool) -> Vec<&'static str> {
    Agent::ALL.iter().map(|a| a.spec()).filter(|s| f(s)).map(|s| s.id).collect()
}

/// A pane of the client may set `config_dir` (AU61).
pub fn takes_config_dir(spec: &ClientSpec) -> bool {
    spec.config_dir_env.is_some()
}

/// A pane of the client may set `pool` (R§9.5, A§5.8).
pub fn takes_pool(spec: &ClientSpec) -> bool {
    spec.passthrough_credential.is_some() && takes_config_dir(spec)
}

/// `[workspace]` (W§11, AU10).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceConfig {
    pub default_loadout: String,
    pub drain_block_dispatch: bool,
    pub drain_timeout: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_tmux: Option<toml::Value>,
}

impl Default for WorkspaceConfig {
    fn default() -> Self {
        WorkspaceConfig {
            default_loadout: BUILTIN_LOADOUT.into(),
            drain_block_dispatch: true,
            drain_timeout: "10m".into(),
            pool: None,
            auto_tmux: None,
        }
    }
}

/// `[loadout.<name>]` (W§11, AU10).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Loadout {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slice: Option<String>,
    pub window: Vec<LoadoutWindow>,
}

/// `[[loadout.<name>.window]]` (W§11).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoadoutWindow {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    pub pane: Vec<LoadoutPane>,
}

/// `[[loadout.<name>.window.pane]]` (W§11).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoadoutPane {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    pub args: Vec<String>,
    pub yolo: bool,
    /// The removed key `passthrough` as the file gave it, kept only so that the check refuses it (A§5.8, D5).
    #[serde(rename = "passthrough", skip_serializing)]
    pub old_passthrough: Option<Removed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub statusline_program: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learn_capture: Option<toml::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<String>,
    pub pool: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

/// A removed key that the file holds (any value): read only so that the check can refuse it by name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Removed;

impl<'de> Deserialize<'de> for Removed {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(d).map(|_| Removed)
    }
}

/// The config check of the rules of `limits-members`, `mail` and `loadouts` (the rules the moved code checks), with no
/// read of the workspace files.
pub fn check(cfg: &Config) -> Vec<Violation> {
    check::NAMES.iter().flat_map(|n| check::check(n, cfg, check::RepositoryLoadout::NotAdded)).collect()
}
