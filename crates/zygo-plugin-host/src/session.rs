//! The plugins of one session in one process (PH§6.2 "Instances"): the active set that the launcher wrote to
//! `plugins.json`, loaded from the store copies through the precompiled cache. Faults go to the usage store.

use std::collections::BTreeMap;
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
use crate::host::Form;
use crate::host::{Epoch, Host, HostOpts, LoadedSet, Ticket};
use crate::imports::{Clock, ConfigScope, CoreConfig, ExecFn, GitBuilder, HostEnv, ProxyStatus, SecretOutcome, SessionFacts, TeamRead, UserSets};
use crate::manifest::{Manifest, PluginSource};
use crate::point::{Call, Contribution, FaultKind, Outcome, Point, Reply};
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

/// The size at which a [`FileLog`] renames its file to `<file>.1` before it writes (D5).
const FILE_LOG_LIMIT: u64 = 1 << 20;

/// The log of the plugins of a verb outside a session: a file that stays after the run. The rules of
/// `SessionDir::append_log` (`zygo_core::session_dir::append_line`). Before a line, a file over [`FILE_LOG_LIMIT`]
/// is renamed to `<file>.1`, under an exclusive lock on `<file>.lock`; a writer that cannot take the lock at once
/// writes without the roll.
struct FileLog(PathBuf);

impl FileLog {
    /// Rolls the file when it is over the limit. A failure leaves the file.
    fn roll(&self) {
        use zygo_core::file_lock::{FileLock, Mode};
        let mut lock_path = self.0.as_os_str().to_owned();
        lock_path.push(".lock");
        let mut o = std::fs::OpenOptions::new();
        // Read and write, as every other lock site: `LockFileEx` needs a handle with GENERIC_READ or GENERIC_WRITE.
        o.read(true).write(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
        }
        let Ok(lock_file) = o.open(&lock_path) else { return };
        let Ok(_lock) = FileLock::try_lock(lock_file, Mode::Exclusive) else { return };
        if std::fs::symlink_metadata(&self.0).is_ok_and(|m| m.is_file() && m.len() > FILE_LOG_LIMIT) {
            let mut old = self.0.as_os_str().to_owned();
            old.push(".1");
            let _ = std::fs::rename(&self.0, old);
        }
    }
}

impl LogSink for FileLog {
    fn line(&self, line: &str) {
        self.roll();
        zygo_core::session_dir::append_line(&self.0, line);
    }
}

/// The options of a session's plugins beyond the session folder: the CLI mode of the process (D42) and the test seams
/// of D49. `Default` is production: the system clock, the config of the paths, no seam.
#[derive(Clone, Default)]
pub struct SessionOpts {
    /// A log file for the host lines in place of the session log: a verb outside a session, whose session folder
    /// does not stay.
    pub log_file: Option<PathBuf>,
    /// True in a `zygo <verb>` process (D42).
    pub cli: bool,
    /// The wall clock; `None` is the system clock.
    pub clock: Option<Clock>,
    /// The core config loader; `None` loads the config of the paths ([`config_loader`]).
    pub core_config: Option<CoreConfig>,
    /// The program-start seam (D49).
    #[doc(hidden)]
    pub exec_seam: Option<ExecFn>,
    /// The deadline policy of `secrets.check`; `None` is the default.
    pub secret_policy: Option<zygo_redact::DeadlinePolicy>,
    /// The `workspace` root; `None` is the workspace state folder of the paths.
    pub workspace: Option<PathBuf>,
    /// The test seam of `exec zygo` (PH-23, [`HostEnv::zygo_program`]).
    #[doc(hidden)]
    pub zygo_program: Option<PathBuf>,
    /// The proxy status read of `sessions.proxy-status` (PH-23); `None` is the process default
    /// ([`set_proxy_status`]).
    pub proxy_status: Option<ProxyStatus>,
    /// The workspace-files read of the caller (`core-config.workspace-files`, PH-23).
    pub repository_loadout: Option<crate::RepositoryLoadout>,
    /// The read of `core-config.user-sets`; `None` reads the user config of the paths ([`user_sets_loader`]).
    pub user_sets: Option<UserSets>,
    /// The team read of `core-config.team-max-members` (PH-23: `zygo up` sets it); `None` gives an error.
    pub team_limit: Option<TeamRead>,
    /// The `repo` root and the repository layer of `core-config` when the session folder has no view (a CLI verb
    /// outside a session: the checkout of the zygo process cwd, PH-23).
    pub repo: Option<PathBuf>,
    /// The facts of the core's work seam for the calls of this process (`work-units.facts`, PH-24), as JSON text.
    pub work_facts: Option<String>,
    /// The secret pass of `secrets.text-check` (PH-24); `None` is [`text_secret_loader`] of the session.
    pub text_secret: Option<crate::TextSecret>,
    /// The idle rules of `probe.idle` (host 1.3.0); `None` gives an error.
    pub idle: Option<Arc<dyn crate::IdleProbe>>,
}

pub use crate::first_party::SESSION_FILES;

/// The proxy status read of this process (`sessions.proxy-status`): the zygo binary sets the core client once at its
/// start; a later call does nothing.
static PROXY_STATUS: std::sync::OnceLock<ProxyStatus> = std::sync::OnceLock::new();

/// Set the proxy status read of this process (the core client of `zygo-proxy`, which depends on this crate).
pub fn set_proxy_status(f: ProxyStatus) {
    let _ = PROXY_STATUS.set(f);
}

/// The production loader of `core-config.section` (D47): `user` loads the built-in and user layers (no repository,
/// no team), `session` adds the repository `repo`. The section of a dotted name is its table in the merged config, as
/// TOML text.
pub fn config_loader(paths: &Paths, repo: Option<PathBuf>) -> CoreConfig {
    let paths = paths.clone();
    Arc::new(move |name: &str, scope: ConfigScope| {
        let repo = match scope {
            ConfigScope::User => None,
            ConfigScope::Session => repo.clone(),
        };
        let merged = zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo, team: None }).map_err(|e| format!("{e:#}"))?;
        let value = toml::Value::try_from(&merged.config).map_err(|e| e.to_string())?;
        section_of(&value, name)
    })
}

/// The production pass of `secrets.text-check` (PH-24; the secret pass of `plan_status`, status line design SL§6.7):
/// the config of the session is loaded at each call (layers 1 to 4 with the repository `repo` and the team layer of
/// the session folder's `team.toml`; a team layer that cannot be read or with which the config does not load is left
/// out, as the hooks do). `clear` with no pass when the secret redaction is off; `could-not-run` when the config or
/// the patterns do not load or the pass does not end inside its deadline.
pub fn text_secret_loader(paths: &Paths, dir: &SessionDir, repo: Option<PathBuf>) -> crate::TextSecret {
    text_secret_with(paths, dir, repo, Arc::new(zygo_redact::act_lite_store::Lookup::system))
}

/// [`text_secret_loader`] with the act-lite store lookup given by `lookup` (a test passes its own, so no process
/// variable is set). With `repo` set and the pattern pass clear, the act-lite store of the repository is checked too
/// (`zygo_redact::secret_pass::check_with`): a value of the store is a finding; a store file that exists and cannot be
/// read is `could-not-run`; no store file leaves the pattern result.
fn text_secret_with(
    paths: &Paths,
    dir: &SessionDir,
    repo: Option<PathBuf>,
    lookup: Arc<dyn Fn() -> zygo_redact::act_lite_store::Lookup + Send + Sync>,
) -> crate::TextSecret {
    use zygo_redact::cache::{CachePool, SessionCache, SESSION_CAP_BYTES};
    use zygo_redact::secret::{redact, DeadlinePolicy, RedactError};
    let (paths, root) = (paths.clone(), dir.root.clone());
    Arc::new(move |text: &str| {
        let could_not = |why: &str| SecretOutcome::CouldNotRun(why.to_string());
        let ctx = zygo_config::LoadContext { paths: paths.clone(), repo: repo.clone(), team: None };
        let merged = match zygo_config::read_team(&root) {
            Ok(Some(team)) => zygo_config::load(&zygo_config::LoadContext { team: Some(team), ..ctx.clone() }).or_else(|_| zygo_config::load(&ctx)),
            _ => zygo_config::load(&ctx),
        };
        let Ok(merged) = merged else { return could_not("config") };
        if !merged.config.features.redaction.secrets {
            return SecretOutcome::Clear;
        }
        let Ok(compiled) = zygo_redact::compile(&merged.config.redaction) else { return could_not("redaction_patterns") };
        let mut body = serde_json::Value::Array(vec![serde_json::Value::String(text.to_string())]);
        let mut cache = SessionCache::new(CachePool::new(SESSION_CAP_BYTES, SESSION_CAP_BYTES));
        let by_pattern = match redact(&mut body, &compiled, &mut cache, &DeadlinePolicy::default()) {
            Ok(f) if f.counts.values().any(|n| *n > 0) => SecretOutcome::Finding(f.counts.keys().cloned().collect()),
            Ok(_) => SecretOutcome::Clear,
            Err(RedactError::Blocked { .. }) => SecretOutcome::Finding(Vec::new()),
            Err(RedactError::Timeout) => could_not("deadline"),
        };
        let (SecretOutcome::Clear, Some(root)) = (&by_pattern, repo.as_deref()) else { return by_pattern };
        // `check_with` flattens every string of the value, so the one-string array is scanned as the pattern pass does.
        let msg = serde_json::Value::Array(vec![serde_json::Value::String(text.to_string())]);
        match zygo_redact::secret_pass::check_with(&msg, &merged.config.redaction, root, &DeadlinePolicy::default(), &lookup()) {
            zygo_redact::secret_pass::Outcome::Clear => SecretOutcome::Clear,
            zygo_redact::secret_pass::Outcome::Finding(ids) => SecretOutcome::Finding(ids),
            zygo_redact::secret_pass::Outcome::CouldNotRun(c) => SecretOutcome::CouldNotRun(c.to_string()),
        }
    })
}

/// The production read of `core-config.user-sets` (PH-23, R§10): the built-in and user layers of the paths; the key is
/// set when its value comes from the user layer (`Merged::source_of`), as `zygo up` and `zygo doctor` read it.
pub fn user_sets_loader(paths: &Paths) -> UserSets {
    let paths = paths.clone();
    Arc::new(move |key: &str| {
        let merged = zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }).map_err(|e| format!("{e:#}"))?;
        Ok(merged.source_of(key) == zygo_config::Layer::User)
    })
}

/// The TOML text of the section value `value` (a config table), as `core-config.section` gives it: for a test
/// seam that gives a section from a value of the config schema.
pub fn section_text<T: serde::Serialize>(value: &T) -> Result<String, String> {
    toml::to_string(value).map_err(|e| e.to_string())
}

/// The table of the dotted `name` in `value`, as TOML text; `None` when absent.
pub fn section_of(value: &toml::Value, name: &str) -> Result<Option<String>, String> {
    let mut at = value;
    for part in name.split('.') {
        match at.get(part) {
            Some(v) => at = v,
            None => return Ok(None),
        }
    }
    match at {
        toml::Value::Table(t) => toml::to_string(t).map(Some).map_err(|e| e.to_string()),
        other => Err(format!("config {name} is not a table: {}", other.type_str())),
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

/// Fast manifest-only pre-check before starting Wasmtime: returns `true` if any active plugin's manifest declares
/// `point` (matching `name` when `Some`), or if any manifest cannot be read/parsed (so `Session::open` still runs and
/// records the load fault as usual). Returns `false` only when all manifests read cleanly and none declare `point`.
pub fn active_declares_point(sd: &SessionDir, active: &ActiveSet, point: Point, name: Option<&str>) -> bool {
    if active.plugins.is_empty() {
        return false;
    }
    let copied = sd.plugin_set();
    for p in &active.plugins {
        let manifest_path = {
            let from_copy = copied.join(&p.marketplace).join(&p.name).join(&p.version).join("zygo/plugin.toml");
            if from_copy.is_file() {
                from_copy
            } else {
                p.store_dir.join("zygo/plugin.toml")
            }
        };
        let Ok(bytes) = fs::read(&manifest_path) else {
            return true;
        };
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return true;
        };
        let Ok(m) = toml::from_str::<crate::manifest::Manifest>(text) else {
            return true;
        };
        let names = m.contributes.names(point);
        if match name {
            Some(want) => names.iter().any(|n| n == want),
            None => !names.is_empty(),
        } {
            return true;
        }
    }
    false
}

impl Session {
    /// The active set of `dir`, each plugin read from its store copy and loaded through the precompiled cache of
    /// `paths`. A plugin with [`OFF_AFTER`] faults in the usage store is not loaded. Each plugin that does not load
    /// gives one line in the session log and in [`Session::lines`]. No `plugins.json` is an empty set.
    pub fn open(dir: &SessionDir, paths: &Paths, git: GitBuilder) -> Session {
        Session::open_with(dir, paths, git, SessionOpts::default())
    }

    /// [`Session::open`] with the options `opts`.
    pub fn open_with(dir: &SessionDir, paths: &Paths, git: GitBuilder, opts: SessionOpts) -> Session {
        let log: Arc<dyn LogSink> = match &opts.log_file {
            Some(f) => Arc::new(FileLog(f.clone())),
            None => Arc::new(SessionLog(dir.clone())),
        };
        let active = ActiveSet::load(dir).unwrap_or_default();
        let session = dir.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let faults = UsageFaults::new(&paths.usage_db, &session);

        let mut lines = Vec::new();
        let mut off = Vec::new();
        let mut sources = Vec::new();
        // PH§6.2: a session with a copy record reads its copy and the record, never the shared store.
        let set_root = dir.plugin_set();
        let copy = set_root.join("manifest.json").exists() || active.plugins.iter().any(|p| p.store_dir.starts_with(&set_root));
        let root = if copy { &set_root } else { &paths.plugin_store };
        let store = StoreIndex::load(root);
        let mut wasm_hashes: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut config = toml::Table::new();
        for p in &active.plugins {
            if faults.count(&p.name) >= OFF_AFTER {
                off.push(p.name.clone());
                continue;
            }
            match read_source(p, root, &store, copy) {
                Ok((src, wasm_hash)) => {
                    wasm_hashes.insert(src.label(), wasm_hash);
                    sources.push(src);
                }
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
        let repo = view.as_ref().and_then(|v| v.repo_root.clone()).map(PathBuf::from).or_else(|| opts.repo.clone());
        let env = HostEnv {
            data_dir: paths.data_dir.clone(),
            session_dir: dir.root.clone(),
            repo: repo.clone(),
            workspace: Some(opts.workspace.clone().unwrap_or_else(|| paths.workspaces_dir())),
            workspace_cache: Some(paths.workspace_cache_dir()),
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
            clock: opts.clock.clone().unwrap_or_else(HostEnv::system_clock),
            core_config: Some(opts.core_config.clone().unwrap_or_else(|| config_loader(paths, repo.clone()))),
            secret_policy: opts.secret_policy.unwrap_or_default(),
            cli: opts.cli,
            exec_seam: opts.exec_seam.clone(),
            zygo_program: opts.zygo_program.clone(),
            sessions_dir: Some(paths.sessions_dir.clone()),
            approvals_file: Some(paths.approvals_file.clone()),
            proxy_status: opts.proxy_status.clone().or_else(|| PROXY_STATUS.get().cloned()),
            session_files: SESSION_FILES.iter().map(|s| s.to_string()).collect(),
            repository_loadout: opts.repository_loadout,
            user_sets: Some(opts.user_sets.clone().unwrap_or_else(|| user_sets_loader(paths))),
            team_limit: opts.team_limit.clone(),
            usage_db: Some(paths.usage_db.clone()),
            work_facts: opts.work_facts.clone(),
            text_secret: Some(opts.text_secret.clone().unwrap_or_else(|| text_secret_loader(paths, dir, repo.clone()))),
            idle: opts.idle.clone(),
        };
        let set = match Host::new(HostOpts { log: log.clone(), epoch: Epoch::Ticker }) {
            Ok(host) => {
                let cache = Cache::new(&cache_dir(paths)).with_verify(verify_wasm(wasm_hashes));
                let set = host.with_env(env).load_set_cached(sources, &cache, Box::new(faults));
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

    /// Whether the loaded plugin named `plugin` is its first-party identity (`LoadedSet::is_first_party`, D64).
    pub fn is_first_party(&self, plugin: &str) -> bool {
        self.set.as_ref().is_some_and(|s| s.is_first_party(plugin))
    }

    /// The contribution `name` to `point` of the first-party plugin `plugin` (D64): the core's call to a plugin of the
    /// default set by name goes there, never to a plugin of that name from another source. `None` when that plugin is
    /// not loaded as its first-party identity, is off, or does not give the contribution. Toggles are not checked.
    pub fn first_party_contribution(&self, point: Point, plugin: &str, name: &str) -> Option<Contribution> {
        if !self.is_first_party(plugin) {
            return None;
        }
        self.contributions(point, &|_| true).into_iter().find(|c| c.plugin == plugin && c.name == name)
    }

    /// The hook contributions `name` of the first-party plugin `plugin` that are on (`LoadedSet::first_party_hooks`), and
    /// one line for each hook `name` of another plugin, which is dropped. Toggles are not checked.
    pub fn first_party_hooks(&self, plugin: &str, name: &str) -> (Vec<Contribution>, Vec<String>) {
        let Some(set) = &self.set else { return (Vec::new(), Vec::new()) };
        let (kept, lines) = set.first_party_hooks(plugin, name);
        (kept.into_iter().filter(|c| !self.is_off(&c.plugin)).collect(), lines)
    }

    /// The contributions to `point` in the order of PH§6.3, without those of a plugin that is off and of a plugin
    /// whose `toggle` is off (D21): `toggle_on` gives the effective value of a `[features]` key. A contribution that the
    /// manifest marks `ungated` stays when the toggle is off (D56).
    pub fn contributions(&self, point: Point, toggle_on: &dyn Fn(&str) -> bool) -> Vec<Contribution> {
        let Some(set) = &self.set else { return Vec::new() };
        set.contributions(point)
            .into_iter()
            .filter(|c| !self.is_off(&c.plugin))
            .filter(|c| {
                let toggle = self.active.plugins.iter().find(|p| p.name == c.plugin).and_then(|p| p.toggle.as_deref());
                toggle.is_none_or(toggle_on) || set.is_ungated(c)
            })
            .collect()
    }

    /// Call a contribution (`LoadedSet::call`). A plugin that is off gives `Absent` with no call.
    pub fn call(&mut self, c: &Contribution, call: Call) -> Outcome {
        self.call_as(c, call, Form::Normal)
    }

    /// [`Session::call`] in the form `form` (`LoadedSet::call_as`).
    pub fn call_as(&mut self, c: &Contribution, call: Call, form: Form) -> Outcome {
        match self.begin(c, &call, form) {
            Ok(ticket) => {
                let result = ticket.run(call);
                self.finish(c, result)
            }
            Err(outcome) => outcome,
        }
    }

    /// The first step of a call (`LoadedSet::begin`). A plugin that is off gives `Err(Absent)` with no call.
    pub fn begin(&mut self, c: &Contribution, call: &Call, form: Form) -> Result<Ticket, Outcome> {
        if self.off.iter().any(|p| *p == c.plugin) {
            return Err(Outcome::Absent(FaultKind::Trap));
        }
        match &mut self.set {
            Some(set) => set.begin(c, call, form),
            None => Err(Outcome::Absent(FaultKind::Trap)),
        }
    }

    /// The last step of a call (`LoadedSet::finish`).
    pub fn finish(&mut self, c: &Contribution, result: Result<Reply, FaultKind>) -> Outcome {
        match &mut self.set {
            Some(set) => set.finish(c, result),
            None => Outcome::Absent(FaultKind::Trap),
        }
    }

    /// The most instances of `plugin` in use at one time (`LoadedSet::pool_high_water`).
    #[cfg(any(test, feature = "test-support"))]
    pub fn pool_high_water(&self, plugin: &str) -> usize {
        self.set.as_ref().map_or(0, |s| s.pool_high_water(plugin))
    }
}

/// One plugin copy of the store manifest `<plugin_store>/manifest.json` (the part a session checks, PH-7).
#[derive(serde::Deserialize)]
struct StoreEntry {
    marketplace: String,
    plugin: String,
    version: String,
    digest: Option<String>,
    files: BTreeMap<String, StoreFile>,
}

#[derive(serde::Deserialize)]
struct StoreFile {
    sha256: String,
}

#[derive(serde::Deserialize)]
struct StoreIndex {
    plugins: Vec<StoreEntry>,
}

impl StoreIndex {
    /// The store manifest of `root`, or why it cannot be read.
    fn load(root: &Path) -> Result<StoreIndex, String> {
        let bytes = fs::read(root.join("manifest.json")).map_err(|e| format!("the store manifest: {e}"))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("the store manifest: {e}"))
    }
}

/// The check of the store copy of `p` against the store manifest (PH-7, review R10): the copy is the store folder
/// `<plugin_store>/<marketplace>/<name>/<version>/`, its entry has the digest of the set, and the manifest bytes have
/// the entry's hash. Gives the entry's hash of the component file `rel` (checked before a compile, [`verify_wasm`]).
/// With `copy` (a session with a copy record, PH§6.2) `plugin_store` is the session's `plugin-set/` folder and the check
/// always holds. A folder that is not a store copy is refused, but in a test build (feature `test-support`) it is not checked:
/// tests write `plugins.json` with plugins built in place.
fn check_store(
    p: &ActivePlugin,
    plugin_store: &Path,
    store: &Result<StoreIndex, String>,
    manifest: &[u8],
    rel: &str,
    copy: bool,
) -> anyhow::Result<Option<String>> {
    if p.store_dir != plugin_store.join(&p.marketplace).join(&p.name).join(&p.version) {
        if cfg!(feature = "test-support") && !copy {
            return Ok(None);
        }
        anyhow::bail!("not a copy of the plugin store");
    }
    let store = store.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?;
    let entry = store
        .plugins
        .iter()
        .find(|e| e.marketplace == p.marketplace && e.plugin == p.name && e.version == p.version)
        .ok_or_else(|| anyhow::anyhow!("the store manifest has no entry for the store copy"))?;
    if entry.digest.as_deref() != Some(p.digest.as_str()) {
        anyhow::bail!("the store copy's digest is not the digest of the session's set");
    }
    let hash = |rel: &str| entry.files.get(rel).map(|f| f.sha256.clone()).ok_or_else(|| anyhow::anyhow!("{rel}: not a file of the store entry"));
    if zygo_usage::sha256_hex(manifest) != hash("zygo/plugin.toml")? {
        anyhow::bail!("zygo/plugin.toml: the store copy differs from the store manifest");
    }
    Ok(Some(hash(&format!("zygo/{rel}"))?))
}

/// The check before a compile (PH-7): the component bytes have the hash of their store entry ([`check_store`]); a
/// plugin with no store check (`None`, a test build) passes.
fn verify_wasm(hashes: BTreeMap<String, Option<String>>) -> crate::cache::Verify {
    Box::new(move |src: &PluginSource| match hashes.get(&src.label()) {
        Some(None) => Ok(()),
        Some(Some(want)) if zygo_usage::sha256_hex(&src.wasm) == *want => Ok(()),
        Some(Some(_)) => anyhow::bail!("zygo/{}: the store copy differs from the store manifest", src.manifest.wasm),
        None => anyhow::bail!("no store check of the plugin"),
    })
}

/// The plugin of `p` from its store copy: `zygo/plugin.toml` and its component, each a plain file (no link) within
/// its limit, checked against the store manifest of `plugin_store` ([`check_store`]). The manifest must name the
/// plugin and version of the set and support its interface major. Gives the source and the store hash of its
/// component.
fn read_source(
    p: &ActivePlugin,
    plugin_store: &Path,
    store: &Result<StoreIndex, String>,
    copy: bool,
) -> anyhow::Result<(PluginSource, Option<String>)> {
    let zygo = p.store_dir.join("zygo");
    let raw = read_plain(&zygo.join("plugin.toml"), MANIFEST_LIMIT)?;
    let text = String::from_utf8(raw.clone()).map_err(|_| anyhow::anyhow!("zygo/plugin.toml is not UTF-8"))?;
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
    let wasm_hash = check_store(p, plugin_store, store, &raw, rel, copy)?;
    let wasm = read_plain(&rel.split('/').fold(zygo, |d, s| d.join(s)), WASM_LIMIT)?;
    Ok((PluginSource { marketplace: p.marketplace.clone(), manifest, wasm, digest: p.digest.clone() }, wasm_hash))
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

#[cfg(test)]
mod tests {
    /// D5: a `FileLog` over 1 MiB rolls to `<file>.1` before the next line; a lock held by another `FileLock` stops
    /// the roll, not the line; a link at the path is refused.
    #[test]
    fn file_log_rolls_over_the_limit_under_the_lock() {
        use crate::session::{FileLog, LogSink};
        let t = tempfile::tempdir().unwrap();
        let log = t.path().join("verbs.log");
        std::fs::write(&log, vec![b'x'; (1 << 20) + 1]).unwrap();
        FileLog(log.clone()).line("one\ntwo");
        assert_eq!(std::fs::metadata(t.path().join("verbs.log.1")).unwrap().len(), (1 << 20) + 1);
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "one two\n");
        // at the limit: no roll
        std::fs::write(&log, vec![b'y'; 1 << 20]).unwrap();
        FileLog(log.clone()).line("z");
        assert_eq!(std::fs::metadata(&log).unwrap().len(), (1 << 20) + 2);
    }

    #[test]
    fn file_log_writes_without_the_roll_when_the_lock_is_held() {
        use crate::session::{FileLog, LogSink};
        use zygo_core::file_lock::{FileLock, Mode};
        let t = tempfile::tempdir().unwrap();
        let log = t.path().join("verbs.log");
        std::fs::write(&log, vec![b'x'; (1 << 20) + 1]).unwrap();
        let held = FileLock::lock(std::fs::File::create(t.path().join("verbs.log.lock")).unwrap(), Mode::Exclusive).unwrap();
        FileLog(log.clone()).line("kept");
        assert!(!t.path().join("verbs.log.1").exists());
        assert_eq!(std::fs::metadata(&log).unwrap().len(), (1 << 20) + 1 + 5);
        drop(held);
    }

    #[cfg(unix)]
    #[test]
    fn file_log_refuses_a_link_at_the_log_path() {
        use crate::session::{FileLog, LogSink};
        let t = tempfile::tempdir().unwrap();
        let target = t.path().join("target");
        std::fs::write(&target, "").unwrap();
        let log = t.path().join("verbs.log");
        std::os::unix::fs::symlink(&target, &log).unwrap();
        FileLog(log).line("x");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "");
    }

    use zygo_core::paths::Paths;

    fn paths(t: &std::path::Path) -> Paths {
        Paths {
            config_file: t.join("config.toml"),
            cache_dir: t.join("cache"),
            data_dir: t.join("data"),
            sessions_dir: t.join("cache/sessions"),
            marketplaces_dir: t.join("cache/marketplaces"),
            plugin_store: t.join("data/plugins"),
            approvals_file: t.join("data/approvals.toml"),
            usage_db: t.join("data/usage.db"),
        }
    }

    /// PH-24: `secrets.text-check` of the session: the built-in patterns find a key; the secret redaction off gives
    /// clear; a config that does not load cannot run; the config is read at each call.
    #[test]
    fn text_secret_loader_runs_the_session_pass_at_each_call() {
        use crate::SecretOutcome;
        let t = tempfile::tempdir().unwrap();
        let paths = paths(t.path());
        let dir = zygo_core::session_dir::SessionDir::new(t.path().join("s"));
        dir.create().unwrap();
        let pass = super::text_secret_loader(&paths, &dir, None);
        let key = format!("key {}", ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat());
        assert!(matches!(pass(&key), SecretOutcome::Finding(_)));
        assert_eq!(pass("a clean status"), SecretOutcome::Clear);
        std::fs::write(&paths.config_file, "[features.redaction]\nsecrets = false\n").unwrap();
        assert_eq!(pass(&key), SecretOutcome::Clear);
        std::fs::write(&paths.config_file, "[features\n").unwrap();
        assert!(matches!(pass("x"), SecretOutcome::CouldNotRun(_)));
    }

    /// SL§6.7 (D2): with a repository the act-lite store is part of the pass. A value only the store holds is a
    /// finding; a store file that cannot be read cannot run; no store file and a clean text is clear; no repository
    /// keeps the pattern-only result.
    #[test]
    fn text_secret_loader_checks_the_act_lite_store_of_the_repository() {
        use crate::SecretOutcome;
        use zygo_redact::act_lite_store::{store_path, Lookup};
        let t = tempfile::tempdir().unwrap();
        let paths = paths(t.path());
        let dir = zygo_core::session_dir::SessionDir::new(t.path().join("s"));
        dir.create().unwrap();
        let repo = t.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let act = t.path().join("act");
        let lookup = {
            let act = act.clone();
            std::sync::Arc::new(move || {
                let act = act.clone();
                Lookup {
                    env: Box::new(move |k| (k == "ACT_CONFIG_DIR").then(|| act.clone().into_os_string())),
                    home: None,
                    known_config: None,
                    windows: false,
                }
            })
        };
        let secret = "zq9-only-the-store-knows-this-value";
        let text = format!("note {secret} end");
        let with_repo = super::text_secret_with(&paths, &dir, Some(repo.clone()), lookup.clone());
        let no_repo = super::text_secret_with(&paths, &dir, None, lookup.clone());
        // no store file: patterns only
        assert_eq!(with_repo(&text), SecretOutcome::Clear);
        let file = store_path(&repo, &lookup());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, format!("API_TOKEN={secret}\n")).unwrap();
        assert!(matches!(with_repo(&text), SecretOutcome::Finding(_)));
        assert_eq!(with_repo("a clean status"), SecretOutcome::Clear);
        assert_eq!(no_repo(&text), SecretOutcome::Clear);
        // a store file that cannot be read
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert_eq!(with_repo("a clean status"), SecretOutcome::CouldNotRun("act_lite_store".to_string()));
        assert_eq!(no_repo("a clean status"), SecretOutcome::Clear);
    }

    /// R§10 `up` row (moved with `default_loadout_set` of `crates/zygo/src/cmd/up.rs`, PH-23): `[workspace]
    /// default_loadout` chooses only when the user config file sets it. Kills: the built-in `solo` counting as the
    /// user's choice. A config that does not load is the error.
    #[test]
    fn default_loadout_set_only_when_the_user_file_sets_it() {
        let t = tempfile::tempdir().unwrap();
        let paths = paths(t.path());
        let read = super::user_sets_loader(&paths);
        assert_eq!(read("workspace.default_loadout"), Ok(false));
        std::fs::write(&paths.config_file, "[workspace]\ndefault_loadout = \"solo\"\n").unwrap();
        assert_eq!(read("workspace.default_loadout"), Ok(true));
        std::fs::write(&paths.config_file, "[workspace\n").unwrap();
        assert!(read("workspace.default_loadout").is_err());
    }
}
