//! The default set of first-party plugins for tests (feature `test-support`; plugin host design PH§6.10, PH§6.13,
//! D29). The plugins are the folders that `sh scripts/build-plugins.sh` writes to `target/plugins/<name>/` from the
//! source in `plugins/`; no `.wasm` file is committed. No network: the marketplace is a local git repository.
//!
//! - [`default_set_marketplace`]: a local git marketplace of the built default set.
//! - [`install_default_set`]: the default set of that marketplace, synced, approved and precompiled under the paths of
//!   a test, with the user config lines that select it (`default_on` names each plugin).
//! - [`default_set_active`]: the active set of those plugins, as a launch writes it to `plugins.json`.
//! - [`default_set_session`]: the plugins of the default set loaded for a session, as `zygo mcp` and `zygo hook` load
//!   them.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{anyhow, bail, Context};
use zygo_core::paths::Paths;
use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;
use zygo_plugin_host::session::{cache_dir, Session};
use zygo_plugin_host::{Epoch, Host, HostOpts, MemoryLog, PluginSource};

use crate::{approve, store, sync, zygo_part};

/// The name of the test marketplace of the default set.
pub const MARKETPLACE: &str = "zygo-default-set";

/// The tag of the one commit of the test marketplace; the config pins it.
pub const TAG: &str = "v1.0.0";

/// The environment variable that names the folder of the built plugins; without it, `target/plugins` of this
/// repository.
pub const PLUGINS_DIR_VAR: &str = "ZYGO_PLUGINS_DIR";

/// The environment variable that names the git program of the test marketplace and of its sync; without it, `git` of
/// `PATH`. A test whose `PATH` names a stub git (a git that fails) gives the real one here, so the default set
/// installs.
pub const GIT_VAR: &str = "ZYGO_TEST_GIT";

/// The git program of the default set: `$ZYGO_TEST_GIT`, else `git` of `PATH`.
fn git_program() -> Option<PathBuf> {
    std::env::var_os(GIT_VAR).filter(|g| !g.is_empty()).map(PathBuf::from)
}

/// The folder of the built plugins: `$ZYGO_PLUGINS_DIR`, else `target/plugins` of this repository.
pub fn built_plugins_dir() -> PathBuf {
    match std::env::var_os(PLUGINS_DIR_VAR) {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => repo_root().join("target").join("plugins"),
    }
}

/// The top folder of this repository (`crates/zygo-plugins/../..`).
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// The names of the built plugins of `dir`, sorted: each folder with `.claude-plugin/plugin.json` and
/// `zygo/plugin.toml`. None built is an error that names the build command.
pub fn built_plugins(dir: &Path) -> anyhow::Result<Vec<String>> {
    let not_built = || anyhow!("the default set is not built in {}: run `sh scripts/build-plugins.sh`", dir.display());
    let mut names = Vec::new();
    for e in std::fs::read_dir(dir).map_err(|_| not_built())? {
        let e = e?;
        let p = e.path();
        if p.join(".claude-plugin/plugin.json").is_file() && p.join("zygo/plugin.toml").is_file() && p.join("zygo/plugin.wasm").is_file() {
            names.push(e.file_name().to_string_lossy().into_owned());
        }
    }
    if names.is_empty() {
        return Err(not_built());
    }
    names.sort();
    Ok(names)
}

/// The version of the plugin folder `dir`, from its `.claude-plugin/plugin.json`.
fn version_of(dir: &Path) -> anyhow::Result<String> {
    let pj = dir.join(".claude-plugin/plugin.json");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&pj).with_context(|| pj.display().to_string())?)?;
    v["version"].as_str().map(String::from).ok_or_else(|| anyhow!("{}: no version", pj.display()))
}

/// `git <args>` in `dir`, with no user or system config and no signing.
fn git(dir: &Path, args: &[&str]) -> anyhow::Result<()> {
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let out = Command::new(git_program().unwrap_or_else(|| PathBuf::from("git")))
        .env("GIT_CONFIG_GLOBAL", null)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=zygo-test", "-c", "user.email=zygo-test@example.invalid", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .context("git on PATH")?;
    if !out.status.success() {
        bail!("git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }
    Ok(())
}

/// Each file below `from`, copied to the same place below `to`.
fn copy_tree(from: &Path, to: &Path) -> anyhow::Result<()> {
    for e in walkdir::WalkDir::new(from) {
        let e = e?;
        let rel = e.path().strip_prefix(from)?;
        let dest = to.join(rel);
        if e.file_type().is_dir() {
            std::fs::create_dir_all(&dest)?;
        } else if e.file_type().is_file() {
            std::fs::copy(e.path(), &dest).with_context(|| dest.display().to_string())?;
        }
    }
    Ok(())
}

/// A local git marketplace of the built default set at `<dir>/zygo-default-set`: one entry for each plugin of
/// [`built_plugins_dir`], its folder at `plugins/<name>/`, one commit tagged [`TAG`]. Gives the marketplace folder.
/// The folder must not exist; `dir` is made when it does not exist. Its `default_on` is the config of
/// [`default_set_config`].
pub fn default_set_marketplace(dir: &Path) -> anyhow::Result<PathBuf> {
    let built = built_plugins_dir();
    let names = built_plugins(&built)?;
    let m = dir.join(MARKETPLACE);
    if m.exists() {
        bail!("{} exists", m.display());
    }
    let mut entries = Vec::new();
    for name in &names {
        let from = built.join(name);
        copy_tree(&from, &m.join("plugins").join(name))?;
        entries.push(serde_json::json!({
            "name": name,
            "source": format!("./plugins/{name}"),
            "description": format!("The zygo plugin {name}."),
            "version": version_of(&from)?,
        }));
    }
    let market = serde_json::json!({ "name": MARKETPLACE, "owner": { "name": "zygo" }, "plugins": entries });
    std::fs::create_dir_all(m.join(".claude-plugin"))?;
    std::fs::write(m.join(".claude-plugin/marketplace.json"), serde_json::to_vec_pretty(&market)?)?;
    git(&m, &["init", "-q", "-b", "main"])?;
    git(&m, &["add", "-A"])?;
    git(&m, &["commit", "-q", "-m", "the default set"])?;
    git(&m, &["tag", TAG])?;
    Ok(m)
}

/// The user config lines that select the default set of the marketplace at `source`: its `[[marketplace]]` table
/// with the ref [`TAG`] and `default_on` naming each plugin. The table header closes any open table, so the lines go
/// after the other keys of a config.
pub fn default_set_config(source: &Path, names: &[String]) -> String {
    let on: Vec<String> = names.iter().map(|n| toml::Value::String(n.clone()).to_string()).collect();
    format!(
        "[[marketplace]]\nname = \"{MARKETPLACE}\"\nsource = {}\nref = \"{TAG}\"\ndefault_on = [{}]\n",
        toml::Value::String(source.to_string_lossy().into_owned()),
        on.join(", ")
    )
}

/// The paths of the home `root`, laid out as a test home.
fn paths_at(root: &Path) -> Paths {
    Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("cache/sessions"),
        marketplaces_dir: root.join("cache/marketplaces"),
        plugin_store: root.join("data/plugins"),
        approvals_file: root.join("data/approvals.toml"),
        usage_db: root.join("data/usage.db"),
    }
}

/// The home of this process with the default set installed: built once, then copied by [`install_default_set`].
struct Template {
    paths: Paths,
    config: String,
}

/// The template home of this process, under `target/default-set/<pid>-<nanos>` of this repository.
fn template() -> anyhow::Result<&'static Template> {
    static T: OnceLock<Result<Template, String>> = OnceLock::new();
    T.get_or_init(|| make_template().map_err(|e| format!("{e:#}"))).as_ref().map_err(|e| anyhow!("{e}"))
}

fn make_template() -> anyhow::Result<Template> {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let root = repo_root().join("target").join("default-set").join(format!("{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&root)?;
    let m = default_set_marketplace(&root)?;
    let names = built_plugins(&built_plugins_dir())?;
    let config = default_set_config(&m, &names);
    let paths = paths_at(&root.join("home"));
    std::fs::create_dir_all(&paths.data_dir)?;
    std::fs::write(&paths.config_file, &config)?;
    // The config of the sync: the test marketplace only, no built-in marketplace (no network).
    let mut builtin = toml::Table::try_from(zygo_config::builtin::defaults())?;
    builtin.remove("marketplace");
    let merged = zygo_config::load_with_builtin(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }, builtin)
        .map_err(|e| anyhow!("the default-set config: {e:?}"))?;
    // A wide bound: on a loaded machine the check of a component can take seconds.
    let wide = Duration::from_secs(600);
    let rep = sync::sync_with(&merged, &paths, wide, &sync::SyncOpts { per_marketplace: wide, git_program: git_program(), ..Default::default() });
    if !rep.failures.is_empty() {
        bail!("the sync of the default set failed: {:?}", rep.failures);
    }
    let host = Host::new(HostOpts { log: std::sync::Arc::new(MemoryLog::default()), epoch: Epoch::Manual })?;
    // The precompiled files are shared by the test processes in `target/plugins-cwasm` (named by the code digest and
    // the engine, PH§6.2): a process compiles only a plugin that no process compiled before, and copies the file.
    let shared_dir = built_plugins_dir().with_file_name("plugins-cwasm");
    let shared = zygo_plugin_host::cache::Cache::new(&shared_dir);
    std::fs::create_dir_all(cache_dir(&paths))?;
    let state = store::state(&paths.plugin_store);
    for name in &names {
        let p = state
            .plugins
            .iter()
            .find(|p| p.entry.marketplace == MARKETPLACE && p.entry.plugin == *name)
            .ok_or_else(|| anyhow!("the sync stored no {MARKETPLACE}:{name}"))?;
        let digest = p.entry.digest.clone().ok_or_else(|| anyhow!("{name}: no code digest"))?;
        approve::approve_in(&paths.approvals_file, MARKETPLACE, name, &digest)?;
        let part = zygo_part::read(&paths.plugin_store, &p.entry)?.ok_or_else(|| anyhow!("{name}: no zygo part"))?;
        let src = PluginSource { marketplace: MARKETPLACE.to_string(), manifest: part.manifest, wasm: part.wasm, digest: part.digest };
        let file = zygo_plugin_host::cache::file_name(&src.digest);
        if !shared_dir.join(&file).is_file() {
            shared.precompile(&host, &src).with_context(|| format!("{name}: precompile"))?;
        }
        std::fs::copy(shared_dir.join(&file), cache_dir(&paths).join(&file)).with_context(|| format!("{name}: precompiled file"))?;
    }
    Ok(Template { paths, config })
}

/// The precompiled files of the default set in the plugin cache folder of `paths`, each one only when it is not there.
/// A test that opens a plugin session over its own home (`PlanStatus::open`, the plugin tools of `zygo mcp`) with no
/// call of [`install_default_set`] gives the cache a file; with none, the open compiles each plugin (about 8 s in a
/// debug build) instead of loading its file.
pub fn seed_plugin_cache(paths: &Paths) -> anyhow::Result<()> {
    let from = cache_dir(&template()?.paths);
    let to = cache_dir(paths);
    std::fs::create_dir_all(&to)?;
    for e in std::fs::read_dir(&from)? {
        let e = e?;
        let dest = to.join(e.file_name());
        if e.file_type()?.is_file() && !dest.exists() {
            std::fs::copy(e.path(), &dest).with_context(|| dest.display().to_string())?;
        }
    }
    Ok(())
}

/// The default set installed under `paths`, as a sync and an approval leave it: the store copy of each plugin of the
/// test marketplace, its approval (added to an approvals file that is there) and its precompiled file, and the lines of [`default_set_config`] appended to the
/// user config file (made when it does not exist; not again when it has them). The marketplace and the template are
/// made once for each process.
pub fn install_default_set(paths: &Paths) -> anyhow::Result<()> {
    let t = template()?;
    copy_tree(&t.paths.plugin_store, &paths.plugin_store)?;
    copy_tree(&cache_dir(&t.paths), &cache_dir(paths))?;
    if let Some(parent) = paths.approvals_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // An approvals file that is there keeps its entries (a test's workspace approvals, PH-23): the entries of the set
    // are appended once.
    let set = std::fs::read_to_string(&t.paths.approvals_file)?;
    match std::fs::read_to_string(&paths.approvals_file) {
        Ok(old) if old.contains(&set) => {}
        Ok(old) => std::fs::write(&paths.approvals_file, format!("{old}{}{set}", if old.is_empty() || old.ends_with('\n') { "\n" } else { "\n\n" }))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::write(&paths.approvals_file, &set)?,
        Err(e) => return Err(e.into()),
    }
    if let Some(parent) = paths.config_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut config = std::fs::read_to_string(&paths.config_file).unwrap_or_default();
    if config.contains(&format!("name = \"{MARKETPLACE}\"\n")) {
        return Ok(());
    }
    if !config.is_empty() && !config.ends_with('\n') {
        config.push('\n');
    }
    config.push_str(&t.config);
    std::fs::write(&paths.config_file, config)?;
    Ok(())
}

/// The active set of the default set installed under `paths` ([`install_default_set`]), as a launch writes it to
/// `plugins.json`: each plugin of the test marketplace in the store, with the toggles `toggles` (the `[features]`
/// keys that are on at the launch).
pub fn default_set_active(paths: &Paths, toggles: &[&str]) -> anyhow::Result<ActiveSet> {
    let state = store::state(&paths.plugin_store);
    let mut plugins = Vec::new();
    for p in state.plugins.iter().filter(|p| p.entry.marketplace == MARKETPLACE) {
        let part = zygo_part::read(&paths.plugin_store, &p.entry)?.ok_or_else(|| anyhow!("{}: no zygo part", p.entry.plugin))?;
        plugins.push(ActivePlugin {
            name: part.manifest.name,
            marketplace: MARKETPLACE.to_string(),
            version: part.manifest.version,
            digest: part.digest,
            interface: 1,
            toggle: part.manifest.toggle,
            store_dir: p.dir.clone(),
            config: String::new(),
        });
    }
    if plugins.is_empty() {
        bail!("no plugin of {MARKETPLACE} in {}: call install_default_set first", paths.plugin_store.display());
    }
    Ok(ActiveSet { set_id: "default-set".into(), plugins, toggles: toggles.iter().map(|t| t.to_string()).collect() })
}

/// The plugins of the default set loaded for the session `session_dir`, with the toggles `toggles` (the `[features]`
/// keys that are on at the launch): the active set of the template home of this process is written to the session's
/// `plugins.json`, as a launch writes it, and the session is opened over the template home. With no session folder,
/// a new scratch session folder of the template home holds it, as `zygo mcp` and a plugin verb do outside a session.
pub fn default_set_session(session_dir: Option<&SessionDir>, toggles: &[&str]) -> anyhow::Result<Session> {
    let t = template()?;
    let dir = match session_dir {
        Some(d) => d.clone(),
        None => {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let d = SessionDir::new(t.paths.sessions_dir.join(format!("scratch-{n}")));
            d.create()?;
            d
        }
    };
    default_set_active(&t.paths, toggles)?.save(&dir)?;
    Ok(Session::open(&dir, &t.paths, std::sync::Arc::new(|d: &Path| sync::git_command(d))))
}
