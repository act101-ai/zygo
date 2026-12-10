//! The environment of the plugins of one session, and the grant of one plugin: its name, its rights and its roots
//! (PH§6.4, PH§6.6).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::SystemTime;

use wasmtime::component::{ComponentType, Lift, Lower};
use zygo_redact::DeadlinePolicy;

use crate::manifest::{FsRoot, Manifest};

/// The builder of a git command in a folder. The caller passes [`crate::hardened_git`] (PS-C1); a test passes its own.
pub type GitBuilder = Arc<dyn Fn(&Path) -> Command + Send + Sync>;

/// The wall clock of the `clock` import (D49): `SystemTime::now` in production, a fixed time in tests.
pub type Clock = Arc<dyn Fn() -> SystemTime + Send + Sync>;

/// The scope of a `core-config.section` read (D47).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(enum)]
#[repr(u8)]
pub enum ConfigScope {
    /// Built-in and user layers.
    #[component(name = "user")]
    User,
    /// The merged config of the session.
    #[component(name = "session")]
    Session,
}

/// The loader of the core config sections (`core-config.section`, D47): the section of a dotted name as TOML text,
/// `None` when it is absent, `Err` when the config does not load.
pub type CoreConfig = Arc<dyn Fn(&str, ConfigScope) -> Result<Option<String>, String> + Send + Sync>;

/// The read of `core-config.user-sets` (PH-23, R§10): true when the user config file sets the dotted key; `err` when
/// the config does not load.
pub type UserSets = Arc<dyn Fn(&str) -> Result<bool, String> + Send + Sync>;

/// `core-config.team-limit` (PH-23, R§9.4, R§12): the `[limits] max_members` that `zygo up` uses (the user layer over
/// the team layer, or the user config when the team layer is not read) and the stderr lines of the team read.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct TeamLimit {
    #[component(name = "max-members")]
    pub max_members: u32,
    pub lines: Vec<String>,
}

/// The team read of `core-config.team-max-members`, set by the caller (the team server and the session `team.toml`
/// are read by the `zygo` binary).
pub type TeamRead = Arc<dyn Fn() -> Result<TeamLimit, String> + Send + Sync>;

/// `core-config.repository-loadout` (PH-23): what the read of the workspace files gave for their `repository` loadout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(enum)]
#[repr(u8)]
pub enum RepositoryLoadout {
    #[component(name = "added")]
    Added,
    #[component(name = "not-added")]
    NotAdded,
    #[component(name = "not-read")]
    NotRead,
}

/// The proxy status read of a session (`sessions.proxy-status`, PH-23): the session folder and the bound of the call;
/// the reply body of the proxy's `GET …/status` as JSON text, or the error text. The caller passes the core client
/// (`zygo_proxy::client::SessionClient`), so this crate does not depend on `zygo-proxy` (it depends on this crate).
pub type ProxyStatus = Arc<dyn Fn(&Path, std::time::Duration) -> Result<String, String> + Send + Sync>;

/// The secret pass of `secrets.text-check` (PH-24): the text, then the outcome of the §16.1 pass with the redaction
/// config of the session ([`crate::session::text_secret_loader`] in production).
pub type TextSecret = Arc<dyn Fn(&str) -> super::ext::SecretOutcome + Send + Sync>;

/// The answer of `probe.idle` (host 1.3.0): the three answers of the core idle rules that `zygo down` and the mail wake use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(variant)]
pub enum IdleAnswer {
    /// The member is idle.
    #[component(name = "idle")]
    Idle,
    /// Only the quiet window is open: the value is the milliseconds left in it.
    #[component(name = "quiet")]
    Quiet(u32),
    /// The member is not idle.
    #[component(name = "busy")]
    Busy,
}

/// The idle rules of a session (`probe.idle`): the core implements them over `activity.json` and the proxy status
/// (`zygo_workspace::mail::wake::ready_at`); this crate cannot depend on `zygo-workspace`, so the caller of the host
/// supplies the implementation. `session` is a session id; `timeout` bounds the proxy status call.
pub trait IdleProbe: Send + Sync {
    fn idle(&self, session: &str, timeout: std::time::Duration) -> Result<IdleAnswer, String>;
}

/// One program start of `exec.run`, `spawn.run` or `spawn.start` as the test seam of [`HostEnv::exec_seam`] sees it.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecCall {
    /// The program name as the plugin gave it (`zygo`, `tmux`).
    pub program: String,
    pub args: Vec<String>,
    pub stdin: Vec<u8>,
    /// True for `spawn.start` (detached; the seam's output is not used).
    pub detached: bool,
}

/// The test seam of the program starts (D49): it gets each start that passed the rights checks, in place of the
/// program, and gives its output.
#[doc(hidden)]
pub type ExecFn = Arc<dyn Fn(&ExecCall) -> Result<super::ProcessOutput, String> + Send + Sync>;

/// `session.facts`: the facts of the session that every plugin may read.
#[derive(Debug, Clone, Default, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct SessionFacts {
    /// The session ID.
    pub id: String,
    /// The client descriptor facts (K§6.1.4), as JSON text.
    pub client: String,
    /// The effective toggles that are on.
    pub toggles: Vec<String>,
    /// The guard level: `monitor`, `notify` or `enforce`.
    #[component(name = "guard-level")]
    pub guard_level: String,
}

/// The environment that the host gives the plugins of one session (PH§6.4, PH§6.6). Each plugin sees only its own
/// part: its own config table and its own `data` and `session` roots.
#[derive(Clone)]
pub struct HostEnv {
    /// The zygo data folder: the `data` root of plugin `<name>` is `<data_dir>/plugin-data/<name>/` (D62).
    pub data_dir: PathBuf,
    /// The session folder (`$ZYGO_SESSION_DIR`): the `session` root of plugin `<name>` is
    /// `<session_dir>/plugins-state/<name>/`; `session-files` gives the listed files of the folder itself (D64).
    pub session_dir: PathBuf,
    /// The repository of the session: the `repo` root (read only) of a plugin that declares `fs = ["repo:read"]`.
    pub repo: Option<PathBuf>,
    /// The workspace state folder: the `workspace` root of a plugin that declares `fs = ["workspace"]`.
    pub workspace: Option<PathBuf>,
    /// The workspace cache folder (W§7.1): the `workspace-cache` root of a plugin that declares `fs = ["workspace"]`
    /// (the side-branch worktrees of mail sync, PH-22).
    pub workspace_cache: Option<PathBuf>,
    /// The table `[plugin]` merged over the config layers: one table `<name>` for each plugin. A plugin's `config`
    /// import gives its own table `[plugin.<name>]` only.
    pub config: toml::Table,
    pub session: SessionFacts,
    /// The result store folder of the `results` import.
    pub results_dir: PathBuf,
    /// The git command builder of the `git` right.
    pub git: GitBuilder,
    /// The `PATH` that the `exec` right searches; `None` is the `PATH` of this process.
    pub exec_path: Option<OsString>,
    /// The `data` root of a moved first-party plugin: its name and the path of today (PH§6.6), for example the mail
    /// store. A plugin not in the map has `<data_dir>/plugin-data/<name>/`.
    pub moved: BTreeMap<String, PathBuf>,
    /// The wall clock of `clock.wall-ms` (D49).
    pub clock: Clock,
    /// The core config sections of `core-config` (D47); `None` gives `err` (no config).
    pub core_config: Option<CoreConfig>,
    /// The deadline policy of `secrets.check` (D48); tests replace it.
    pub secret_policy: DeadlinePolicy,
    /// True in a `zygo <verb>` process: a verb call there is in CLI mode (D42).
    pub cli: bool,
    /// The test seam of the program starts (D49): when set, `exec.run`, `spawn.run` and `spawn.start` call it in place
    /// of the program, after the rights checks.
    #[doc(hidden)]
    pub exec_seam: Option<ExecFn>,
    /// The test seam of `exec zygo` (PH-23): when set, the file that `zygo` resolves to in place of the running
    /// binary; the rights checks and the program start are those of production.
    #[doc(hidden)]
    pub zygo_program: Option<PathBuf>,
    /// The folder of the session folders (`<cache>/sessions`): the `sessions` import of a plugin that declares
    /// `fs = ["workspace"]` reads the member sessions there (PH-23).
    pub sessions_dir: Option<PathBuf>,
    /// The approvals file (`approvals.toml`): the `approvals` import of a plugin that declares `fs = ["workspace"]`
    /// reads and writes its workspace entries only (PH-23).
    pub approvals_file: Option<PathBuf>,
    /// The proxy status read of `sessions.proxy-status`; `None` gives an error.
    pub proxy_status: Option<ProxyStatus>,
    /// The plugins whose first-party identity gets the files of its session folder through `session-files` (D64;
    /// [`crate::first_party::SESSION_FILES`] in production). No plugin gets the session folder as a root.
    pub session_files: Vec<String>,
    /// The workspace-files read of the caller (`core-config.workspace-files`); `None` when the call has none.
    pub repository_loadout: Option<RepositoryLoadout>,
    /// The read of `core-config.user-sets`; `None` gives an error.
    pub user_sets: Option<UserSets>,
    /// The team read of `core-config.team-max-members`; `None` gives an error.
    pub team_limit: Option<TeamRead>,
    /// The usage store of the session: the `work-units` import writes the calling session's rows there (D32).
    pub usage_db: Option<PathBuf>,
    /// The facts of the core's work seam for the calls of this process (`work-units.facts`, PH-24), as JSON text;
    /// `None` outside the seam.
    pub work_facts: Option<String>,
    /// The secret pass of `secrets.text-check` (PH-24); `None` gives `could-not-run`.
    pub text_secret: Option<TextSecret>,
    /// The idle rules of `probe.idle` (host 1.3.0); `None` gives an error.
    pub idle: Option<Arc<dyn IdleProbe>>,
}

impl HostEnv {
    /// The system wall clock.
    pub fn system_clock() -> Clock {
        Arc::new(SystemTime::now)
    }
}

/// The folder of the plugins' data roots under the zygo data folder (D62).
pub const DATA_ROOTS: &str = "plugin-data";

/// Move the old data folder `<data_dir>/plugins/<name>/` (before D62) to `root`, once: only when `root` does not exist,
/// the old folder is a real folder (not a link) and it is not a store folder. A store folder is the folder of a
/// marketplace of the store manifest `<data_dir>/plugins/manifest.json`; a manifest that does not read keeps every
/// folder where it is. A move that fails leaves both folders as they are.
fn move_old_data(data_dir: &Path, name: &str, root: &Path) {
    if root.symlink_metadata().is_ok() {
        return;
    }
    let store = data_dir.join("plugins");
    let old = store.join(name);
    if !old.symlink_metadata().is_ok_and(|m| m.is_dir()) || is_store_folder(&store, name) {
        return;
    }
    let Some(parent) = root.parent() else { return };
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    if b.create(parent).is_ok() {
        let _ = std::fs::rename(&old, root);
    }
}

/// Whether `<store>/<name>` is the folder of a marketplace in the store manifest. No manifest: no store folder. A
/// manifest that does not read or parse: every folder counts as a store folder.
fn is_store_folder(store: &Path, name: &str) -> bool {
    let bytes = match std::fs::read(store.join("manifest.json")) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return false,
        Err(_) => return true,
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return true };
    let pinned = v.get("marketplaces").and_then(|m| m.as_object()).is_some_and(|m| m.contains_key(name));
    let stored =
        v.get("plugins").and_then(|p| p.as_array()).is_some_and(|p| p.iter().any(|e| e.get("marketplace").and_then(|m| m.as_str()) == Some(name)));
    pinned || stored
}

/// What one plugin may reach: its name, its declared rights and roots, and the session's environment.
pub(crate) struct Grant {
    pub name: String,
    pub exec: Vec<String>,
    pub git: bool,
    pub fs: Vec<FsRoot>,
    pub env_names: Vec<String>,
    pub inherit_env: Vec<String>,
    pub zygo_verbs: Vec<String>,
    pub config: Vec<String>,
    pub probe: bool,
    pub work_units: bool,
    /// True only for the first-party `zygo-mail`: the one caller of `probe.idle`.
    pub idle: bool,
    /// True for the first-party identity of the plugin ([`crate::first_party::is_first_party`]): only it gets the
    /// files of `session-files` (D64) and the right `work_units` (review R4).
    pub first_party: bool,
    pub env: Arc<HostEnv>,
}

impl Grant {
    /// The grant of the plugin of manifest `m`; `first_party` is true for its first-party identity. The right
    /// `work_units` is given only to the first-party `zygo-work` (D32, review R4).
    pub fn new(m: &Manifest, first_party: bool, env: Arc<HostEnv>) -> Grant {
        Grant {
            name: m.name.clone(),
            exec: m.exec.clone(),
            git: m.git,
            fs: m.fs.clone(),
            env_names: m.env.clone(),
            inherit_env: m.inherit_env.clone(),
            zygo_verbs: m.zygo_verbs.clone(),
            config: m.config.clone(),
            probe: m.probe,
            work_units: m.work_units && first_party && m.name == crate::first_party::WORK_UNITS,
            idle: first_party && m.name == crate::first_party::IDLE,
            first_party,
            env,
        }
    }

    /// The folder of the `data` root: `<data_dir>/plugin-data/<name>/` (D62), apart from the plugin store
    /// `<data_dir>/plugins/`. An old data folder `<data_dir>/plugins/<name>/` moves there once, at the first use.
    pub fn data_root(&self) -> PathBuf {
        if let Some(old) = self.env.moved.get(&self.name) {
            return old.clone();
        }
        let root = self.env.data_dir.join(DATA_ROOTS).join(&self.name);
        move_old_data(&self.env.data_dir, &self.name, &root);
        root
    }

    /// The folder of the `session` root: `<session>/plugins-state/<name>/` for every plugin (PH§6.6, D64). A
    /// first-party plugin reaches the files it shares with the core through `session-files`, never through a root.
    pub fn session_root(&self) -> PathBuf {
        self.env.session_dir.join("plugins-state").join(&self.name)
    }

    /// The plugin's own table `[plugin.<name>]`, as TOML text; empty when the config has none.
    pub fn config_text(&self) -> String {
        match self.env.config.get(&self.name) {
            Some(toml::Value::Table(t)) => toml::to_string(t).unwrap_or_default(),
            _ => String::new(),
        }
    }
}
