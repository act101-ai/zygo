//! The plugins of one session in one process (PH§6.2 "Instances"): the active set that the launcher wrote to
//! `plugins.json`, loaded from the store copies through the precompiled cache. Faults go to the usage store.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zygo_core::paths::Paths;
use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;

use crate::cache::Cache;
use crate::faults::{LogSink, OFF_AFTER};
use crate::host::{Epoch, Host, HostOpts, LoadedSet};
use crate::imports::{GitBuilder, HostEnv, SessionFacts};
use crate::manifest::{Manifest, PluginSource};
use crate::point::{Call, Contribution, FaultKind, Outcome, Point};
use crate::usage_faults::UsageFaults;

/// The size limit of `zygo/plugin.toml` (§15.6: every file other than the component).
const MANIFEST_LIMIT: u64 = 1 << 20;
/// The size limit of the component (D19).
const WASM_LIMIT: u64 = 16 << 20;

/// The precompiled cache folder of a user: `<cache_dir>/plugins/` (PH§6.2).
pub fn cache_dir(paths: &Paths) -> PathBuf {
    paths.cache_dir.join("plugins")
}

/// The log of a session's plugins: the session log (§8.4).
struct SessionLog(SessionDir);

impl LogSink for SessionLog {
    fn line(&self, line: &str) {
        self.0.append_log(line);
    }
}

/// The loaded plugins of a session.
pub struct Session {
    active: ActiveSet,
    /// `None` when the engine did not start: the session then has no contribution.
    set: Option<LoadedSet>,
    /// The plugins that three faults of the session turned off before this open (PH§6.5).
    off: Vec<String>,
    lines: Vec<String>,
}

impl Session {
    /// The active set of `dir`, each plugin read from its store copy and loaded through the precompiled cache of
    /// `paths`. A plugin with [`OFF_AFTER`] faults in the usage store is not loaded. Each plugin that does not load
    /// gives one line in the session log and in [`Session::lines`]. No `plugins.json` is an empty set.
    pub fn open(dir: &SessionDir, paths: &Paths, git: GitBuilder) -> Session {
        let log: Arc<dyn LogSink> = Arc::new(SessionLog(dir.clone()));
        let active = ActiveSet::load(dir).unwrap_or_default();
        let session = dir.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let faults = UsageFaults::new(&paths.usage_db, &session);

        let mut lines = Vec::new();
        let mut off = Vec::new();
        let mut sources = Vec::new();
        let mut config = toml::Table::new();
        for p in &active.plugins {
            if faults.count(&p.name) >= OFF_AFTER {
                off.push(p.name.clone());
                continue;
            }
            match read_source(p) {
                Ok(src) => sources.push(src),
                Err(e) => {
                    lines.push(format!("plugin {}: {e:#}; plugin off", p.label()));
                    continue;
                }
            }
            match p.config.parse::<toml::Table>() {
                Ok(t) => {
                    config.insert(p.name.clone(), toml::Value::Table(t));
                }
                Err(e) => lines.push(format!("plugin {}: config: {e}; config empty", p.label())),
            }
        }

        let view = SessionView::load(dir).ok();
        let env = HostEnv {
            data_dir: paths.data_dir.clone(),
            session_dir: dir.root.clone(),
            repo: view.as_ref().and_then(|v| v.repo_root.clone()).map(PathBuf::from),
            workspace: Some(paths.workspaces_dir()),
            config,
            session: SessionFacts {
                id: session,
                client: view.as_ref().map(|v| format!("{{\"agent\":\"{}\"}}", v.agent.as_str())).unwrap_or_else(|| "{}".into()),
                toggles: active.toggles.clone(),
                guard_level: String::new(),
            },
            results_dir: dir.results(),
            git,
            exec_path: None,
            moved: Default::default(),
        };
        let set = match Host::new(HostOpts { log: log.clone(), epoch: Epoch::Ticker }) {
            Ok(host) => {
                let set = host.with_env(env).load_set_cached(sources, &Cache::new(&cache_dir(paths)), Box::new(faults));
                lines.extend(set.lines.iter().cloned());
                Some(set)
            }
            Err(e) => {
                lines.push(format!("plugins: the engine did not start: {e:#}; plugins off"));
                None
            }
        };
        for l in &lines {
            log.line(l);
        }
        Session { active, set, off, lines }
    }

    /// The active set the session was opened with.
    pub fn active(&self) -> &ActiveSet {
        &self.active
    }

    /// The lines of the plugins that did not load at open.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Whether the faults of the session turned `plugin` off, before or after this open.
    pub fn is_off(&self, plugin: &str) -> bool {
        self.off.iter().any(|p| p == plugin) || self.set.as_ref().is_some_and(|s| s.is_off(plugin))
    }

    /// The contributions to `point` in the order of PH§6.3, without those of a plugin that is off and of a plugin
    /// whose `toggle` is off (D21): `toggle_on` gives the effective value of a `[features]` key.
    pub fn contributions(&self, point: Point, toggle_on: &dyn Fn(&str) -> bool) -> Vec<Contribution> {
        let Some(set) = &self.set else { return Vec::new() };
        set.contributions(point)
            .into_iter()
            .filter(|c| !self.is_off(&c.plugin))
            .filter(|c| {
                let toggle = self.active.plugins.iter().find(|p| p.name == c.plugin).and_then(|p| p.toggle.as_deref());
                toggle.is_none_or(toggle_on)
            })
            .collect()
    }

    /// Call a contribution (`LoadedSet::call`). A plugin that is off gives `Absent` with no call.
    pub fn call(&mut self, c: &Contribution, call: Call) -> Outcome {
        if self.off.iter().any(|p| *p == c.plugin) {
            return Outcome::Absent(FaultKind::Trap);
        }
        match &mut self.set {
            Some(set) => set.call(c, call),
            None => Outcome::Absent(FaultKind::Trap),
        }
    }
}

/// The plugin of `p` from its store copy: `zygo/plugin.toml` and its component, each a plain file (no link) within
/// its limit. The manifest must name the plugin and version of the set and support its interface major.
fn read_source(p: &ActivePlugin) -> anyhow::Result<PluginSource> {
    let zygo = p.store_dir.join("zygo");
    let text =
        String::from_utf8(read_plain(&zygo.join("plugin.toml"), MANIFEST_LIMIT)?).map_err(|_| anyhow::anyhow!("zygo/plugin.toml is not UTF-8"))?;
    let manifest: Manifest = toml::from_str(&text).map_err(|e| anyhow::anyhow!("zygo/plugin.toml: {e}"))?;
    if manifest.name != p.name || manifest.version != p.version {
        anyhow::bail!("zygo/plugin.toml names {} {}, not {} {}", manifest.name, manifest.version, p.name, p.version);
    }
    if !manifest.interface.contains(&p.interface) {
        anyhow::bail!("zygo/plugin.toml does not list host interface {}", p.interface);
    }
    let rel = &manifest.wasm;
    let plain = !rel.is_empty() && !rel.contains('\\') && !rel.starts_with('/') && rel.split('/').all(|s| !s.is_empty() && s != "." && s != "..");
    if !plain {
        anyhow::bail!("wasm {rel:?} is not a file of the zygo folder");
    }
    let wasm = read_plain(&rel.split('/').fold(zygo, |d, s| d.join(s)), WASM_LIMIT)?;
    Ok(PluginSource { marketplace: p.marketplace.clone(), manifest, wasm, digest: p.digest.clone() })
}

/// The bytes of a regular file that is not a link, at most `limit` bytes.
fn read_plain(path: &Path, limit: u64) -> anyhow::Result<Vec<u8>> {
    let name = || path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let meta = fs::symlink_metadata(path).map_err(|e| anyhow::anyhow!("{}: {e}", name()))?;
    if !meta.file_type().is_file() {
        anyhow::bail!("{}: not a regular file in the store", name());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        anyhow::bail!("{}: larger than {limit} bytes", name());
    }
    Ok(bytes)
}
