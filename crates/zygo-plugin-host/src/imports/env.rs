//! The environment of the plugins of one session, and the grant of one plugin: its name, its rights and its roots
//! (PH§6.4, PH§6.6).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use wasmtime::component::{ComponentType, Lift, Lower};

use crate::manifest::{FsRoot, Manifest};

/// The builder of a git command in a folder. The caller passes the hardened builder of the plugin store
/// (`zygo_plugins::sync::git_command`, PS-C1), so this crate does not depend on `zygo-plugins` (PH-C8).
pub type GitBuilder = Arc<dyn Fn(&Path) -> Command + Send + Sync>;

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
    /// The zygo data folder: the `data` root of plugin `<name>` is `<data_dir>/plugins/<name>/`.
    pub data_dir: PathBuf,
    /// The session folder (`$ZYGO_SESSION_DIR`): the `session` root of plugin `<name>` is
    /// `<session_dir>/plugins-state/<name>/`.
    pub session_dir: PathBuf,
    /// The repository of the session: the `repo` root (read only) of a plugin that declares `fs = ["repo:read"]`.
    pub repo: Option<PathBuf>,
    /// The workspace state folder: the `workspace` root of a plugin that declares `fs = ["workspace"]`.
    pub workspace: Option<PathBuf>,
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
    /// store. A plugin not in the map has `<data_dir>/plugins/<name>/`.
    pub moved: BTreeMap<String, PathBuf>,
}

/// What one plugin may reach: its name, its declared rights and roots, and the session's environment.
pub(crate) struct Grant {
    pub name: String,
    pub exec: Vec<String>,
    pub git: bool,
    pub fs: Vec<FsRoot>,
    pub env: Arc<HostEnv>,
}

impl Grant {
    pub fn new(m: &Manifest, env: Arc<HostEnv>) -> Grant {
        Grant { name: m.name.clone(), exec: m.exec.clone(), git: m.git, fs: m.fs.clone(), env }
    }

    /// The folder of the `data` root.
    pub fn data_root(&self) -> PathBuf {
        match self.env.moved.get(&self.name) {
            Some(old) => old.clone(),
            None => self.env.data_dir.join("plugins").join(&self.name),
        }
    }

    /// The folder of the `session` root.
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
