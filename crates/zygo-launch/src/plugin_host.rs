//! The plugin step of a launch (plugin host design PH§6.9, PH§6.2, PH§6.8): the selected plugins with a zygo part
//! are checked and precompiled; the active set goes to `plugins.json` and to the usage store.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use zygo_config::filters_file::{merged_shaping_plugin_table, user_filters_path, validate_filters_toml, FILTERS_FILE, SHAPING_PLUGIN};
use zygo_config::Merged;
use zygo_core::esc;
use zygo_core::paths::Paths;
use zygo_core::plugin_set::{ActivePlugin, ActiveSet, CopyEntry, CopyFile, CopyRecord};
use zygo_core::session_dir::SessionDir;
use zygo_plugin_host::cache::Cache;
use zygo_plugin_host::session::cache_dir;
use zygo_plugin_host::{Epoch, Host, HostOpts, MemoryLog, PluginSource, HOST_INTERFACE};
use zygo_plugins::select::{PluginId, Selection};
use zygo_plugins::snapshot::{approval_of, Approval};
use zygo_plugins::store::StoredEntry;
use zygo_plugins::{store, zygo_part};
use zygo_usage::{plugin_set_id, PluginSetRow, Store};

/// The selected plugins that this launch loads: each selected plugin whose store copy is intact, whose code is
/// approved and that has a zygo part, checked and precompiled. `failures` are the sync failures of this launch
/// (`<m>` or `<m>:<p>`): a selected plugin with no store copy whose sync failed is named in the line
/// `plugins missing (offline): <names>` (PH§6.9, D8). Gives the active set and the launch lines.
///
/// A plugin left out for its store copy or its approval gets no line here: the delivery of the launch gives it.
///
/// The third value names each `default_on` plugin of the selection that is not in the active set, except a plugin
/// whose intact store copy waits for approval or has no zygo part (D68): the session view holds it.
///
/// Under the store lock, the zygo part of each plugin of the set goes to `<session>/plugin-set/` (PH§6.2): each file
/// a hard link to the store file, or a plain copy when the link fails, checked against the store entry. The record
/// `plugin-set/manifest.json` holds the digests and hashes. A plugin's `store_dir` is its copy folder, so a later sync
/// or a writer of the store does not change what the session loads. A copy that fails gives a line and no plugin.
pub fn select(
    paths: &Paths,
    cfg: &Merged,
    sel: &Selection,
    failures: &[(String, String)],
    deadline: Instant,
    sd: &SessionDir,
) -> (ActiveSet, Vec<String>, Vec<String>) {
    let toggles = zygo_core::module::toggle_keys()
        .into_iter()
        .map(|k| k.key)
        .filter(|k| cfg.config.features.toggle(k) == Some(true))
        .map(String::from)
        .collect();
    let mut set = ActiveSet { set_id: String::new(), plugins: Vec::new(), toggles };
    let mut lines = Vec::new();

    let lock = match store::lock_until(&paths.plugin_store, false, deadline) {
        Ok(Some(l)) => l,
        Ok(None) => {
            lines.push("plugins: store lock busy; zygo plugins off".to_string());
            let missing = missing_defaults(cfg, sel, &set, &[]);
            return (finish(set), lines, missing);
        }
        Err(e) => {
            lines.push(format!("plugins: {}; zygo plugins off", esc(&format!("{e:#}"))));
            let missing = missing_defaults(cfg, sel, &set, &[]);
            return (finish(set), lines, missing);
        }
    };
    let host = Host::new(HostOpts { log: Arc::new(MemoryLog::default()), epoch: Epoch::Manual });
    let cache = Cache::new(&cache_dir(paths));
    let mut missing = Vec::new();
    let mut quiet = Vec::new();
    let mut record = CopyRecord::default();
    let mut user_filters: Option<Option<toml::Table>> = None;
    for c in checked(paths, cfg, sel, failures, &mut lines, &mut missing, &mut quiet) {
        let Checked { id, src, major, entry, store_dir: from } = c;
        if let Some(first) = set.plugins.iter().find(|a| a.name == src.manifest.name) {
            lines.push(format!("plugin {id}: plugin {} has the same name; plugin off", first.label()));
            continue;
        }
        let host = match &host {
            Ok(h) => h,
            Err(e) => {
                lines.push(format!("plugin {id}: the plugin engine did not start: {}; plugin off", esc(&format!("{e:#}"))));
                continue;
            }
        };
        // PH§6.2: the first launch after a sync compiles; a later launch finds a trusted file. An untrusted or
        // missing file is compiled again.
        if !cache.is_trusted(&src)
            && let Err(e) = cache.precompile(host, &src)
        {
            lines.push(format!("plugin {id}: not compiled: {}; plugin off", esc(&format!("{e:#}"))));
            continue;
        }
        let (store_dir, copied) = match copy_part(&from, &sd.plugin_set(), &entry, &src.manifest.wasm) {
            Ok(r) => r,
            Err(e) => {
                lines.push(format!("plugin {id}: {}; plugin off", esc(&format!("{e:#}"))));
                continue;
            }
        };
        record.plugins.push(CopyEntry {
            marketplace: src.marketplace.clone(),
            plugin: src.manifest.name.clone(),
            version: src.manifest.version.clone(),
            digest: src.digest.clone(),
            files: copied,
        });
        let base = cfg.config.plugin.get(&src.manifest.name);
        let config = if src.manifest.name == SHAPING_PLUGIN {
            let user = user_filters.get_or_insert_with(|| load_user_filters(paths, &mut lines));
            let merged = merged_shaping_plugin_table(user.as_ref(), None, base);
            if merged.is_empty() {
                String::new()
            } else {
                toml::to_string(&merged).ok().unwrap_or_default()
            }
        } else {
            base.and_then(|t| toml::to_string(t).ok()).unwrap_or_default()
        };
        set.plugins.push(ActivePlugin {
            name: src.manifest.name,
            marketplace: src.marketplace,
            version: src.manifest.version,
            digest: src.digest,
            interface: major,
            toggle: src.manifest.toggle,
            store_dir,
            config,
        });
    }
    drop(lock);
    // Prune stale `.cwasm` files (old engine builds or digests no longer in the plugin store).
    let mut keep: std::collections::HashSet<String> = store::state(&paths.plugin_store).plugins.into_iter().filter_map(|p| p.entry.digest).collect();
    keep.extend(set.plugins.iter().map(|p| p.digest.clone()));
    let _ = cache.prune(&keep);
    if !record.plugins.is_empty()
        && let Err(e) = record.save(sd)
    {
        lines.push(format!("plugins: cannot write the plugin set copy: {}; zygo plugins off", esc(&format!("{e:#}"))));
        set.plugins.clear();
    }
    if !missing.is_empty() {
        lines.push(format!("plugins missing (offline): {}", missing.join(", ")));
    }
    let missing = missing_defaults(cfg, sel, &set, &quiet);
    (finish(set), lines, missing)
}

fn load_user_filters(paths: &Paths, lines: &mut Vec<String>) -> Option<toml::Table> {
    let file = user_filters_path(&paths.config_file);
    match std::fs::read_to_string(&file) {
        Ok(text) => match validate_filters_toml(FILTERS_FILE, &text) {
            Ok(t) if t.is_empty() => None,
            Ok(t) => Some(t),
            Err(msg) => {
                lines.push(format!("zygo: {msg}; user filters ignored"));
                None
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            lines.push(format!("zygo: {FILTERS_FILE}: could not read: {}; user filters ignored", esc(&e.to_string())));
            None
        }
    }
}

/// D68: each `default_on` plugin of `sel` (`<marketplace>:<plugin>`, in selection order) that is not in `set` and not
/// in `quiet` (an intact store copy that waits for approval or has no zygo part).
fn missing_defaults(cfg: &Merged, sel: &Selection, set: &ActiveSet, quiet: &[PluginId]) -> Vec<String> {
    let default_on = |id: &PluginId| cfg.config.marketplaces.iter().any(|m| m.name == id.marketplace && m.default_on.iter().any(|p| *p == id.plugin));
    let active = |id: &PluginId| set.plugins.iter().any(|a| a.marketplace == id.marketplace && a.name == id.plugin);
    sel.selected.iter().filter(|id| default_on(id) && !active(id) && !quiet.contains(id)).map(PluginId::to_string).collect()
}

/// A selected plugin that passed the checks of [`checked`].
struct Checked {
    id: PluginId,
    src: PluginSource,
    major: u32,
    entry: StoredEntry,
    store_dir: PathBuf,
}

/// The zygo part of the store copy `from`: `zygo/plugin.toml` and the component `zygo/<wasm>`, each a hard link in the
/// copy folder of `entry` under `root` (a plain copy when the link fails), then read back and checked against the
/// store entry's hash. Gives the copy folder and the hash of each copied file (the caller holds the store lock).
pub fn copy_part(from: &Path, root: &Path, entry: &StoredEntry, wasm: &str) -> anyhow::Result<(PathBuf, BTreeMap<String, CopyFile>)> {
    let wasm_rel = zygo_plugins::check::wasm_path(wasm).ok_or_else(|| anyhow::anyhow!("wasm {wasm:?} is not a file of the zygo folder"))?;
    let dir = root.join(&entry.marketplace).join(&entry.plugin).join(&entry.version);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    let mut files = BTreeMap::new();
    for rel in ["zygo/plugin.toml".to_string(), wasm_rel] {
        let want = entry.files.get(&rel).ok_or_else(|| anyhow::anyhow!("{rel}: not a file of the store entry"))?;
        let (src, dst) = (from.join(&rel), dir.join(&rel));
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if std::fs::hard_link(&src, &dst).is_err() {
            let _ = std::fs::remove_file(&dst);
            std::fs::copy(&src, &dst).map_err(|e| anyhow::anyhow!("{rel}: cannot copy: {e}"))?;
        }
        let sha256 = zygo_usage::sha256_hex(&std::fs::read(&dst)?);
        if sha256 != want.sha256 {
            let _ = std::fs::remove_dir_all(&dir);
            anyhow::bail!("{rel}: the copy differs from the store manifest");
        }
        files.insert(rel, CopyFile { sha256 });
    }
    Ok((dir, files))
}

/// The selected plugins of `sel` whose store copy is intact, whose code is approved, that have a zygo part, a host
/// interface of zygo and a known toggle, in selection order (the caller holds the store lock). A plugin with no store
/// copy whose sync failed (`failures`) goes to `missing`; a refused zygo part gets a line in `lines`. A plugin whose
/// intact store copy waits for approval or has no zygo part goes to `quiet` (D68).
fn checked(
    paths: &Paths,
    cfg: &Merged,
    sel: &Selection,
    failures: &[(String, String)],
    lines: &mut Vec<String>,
    missing: &mut Vec<String>,
    quiet: &mut Vec<PluginId>,
) -> Vec<Checked> {
    let state = store::state(&paths.plugin_store);
    let mut out = Vec::new();
    for id in &sel.selected {
        let stored = state
            .plugins
            .iter()
            .find(|p| p.entry.marketplace == id.marketplace && p.entry.plugin == id.plugin && sel.sources.get(&id.marketplace) == Some(&p.source));
        let Some(p) = stored else {
            if failures.iter().any(|(scope, _)| *scope == id.marketplace || *scope == id.to_string()) {
                missing.push(id.to_string());
            }
            continue;
        };
        if !p.intact {
            continue;
        }
        if approval_of(paths, sel, &p.entry) == Approval::Needed {
            quiet.push(id.clone());
            continue;
        }
        let part = match zygo_part::read(&paths.plugin_store, &p.entry) {
            Ok(Some(part)) => part,
            Ok(None) => {
                quiet.push(id.clone());
                continue;
            }
            Err(e) => {
                lines.push(format!("plugin {id}: {}; plugin off", esc(&format!("{e:#}"))));
                continue;
            }
        };
        let m = part.manifest;
        let Some(major) = m.interface.iter().copied().filter(|i| HOST_INTERFACE.contains(i)).max() else {
            lines.push(format!("plugin {id}: needs host interface {}, zygo has {}; plugin off", majors(&m.interface), majors(HOST_INTERFACE)));
            continue;
        };
        if let Some(key) = &m.toggle
            && cfg.config.features.toggle(key).is_none()
        {
            lines.push(format!("plugin {id}: toggle {} is not a [features] key; plugin off", esc(key)));
            continue;
        }
        let src = PluginSource { marketplace: id.marketplace.clone(), manifest: m, wasm: part.wasm, digest: part.digest };
        out.push(Checked { id: id.clone(), src, major, entry: p.entry.clone(), store_dir: p.dir.clone() });
    }
    out
}

/// The team's plugins of `zygo serve` (PH§6.12, D24, PH-15): the plugins that the served config `cfg` selects (no
/// profile), read from the server's own store with the checks of a launch ([`checked`]), that contribute a proxy
/// stage. A user's own plugins never reach this list: the server reads only its own config. No sync runs; a busy
/// store lock or a failed check leaves the plugin out (the server log carries no plugin line).
pub fn team_sources(paths: &Paths, cfg: &Merged) -> Vec<PluginSource> {
    let sel = zygo_plugins::select::selection(cfg, None);
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    let Ok(Some(lock)) = store::lock_until(&paths.plugin_store, false, deadline) else { return Vec::new() };
    let (mut lines, mut missing, mut quiet) = (Vec::new(), Vec::new(), Vec::new());
    let mut out: Vec<PluginSource> = Vec::new();
    for c in checked(paths, cfg, &sel, &[], &mut lines, &mut missing, &mut quiet) {
        if c.src.manifest.contributes.stages.is_empty() || out.iter().any(|s| s.manifest.name == c.src.manifest.name) {
            continue;
        }
        out.push(c.src);
    }
    drop(lock);
    out
}

/// The set with its id.
fn finish(mut set: ActiveSet) -> ActiveSet {
    set.set_id = plugin_set_id(&rows(&set));
    set
}

fn rows(set: &ActiveSet) -> Vec<PluginSetRow> {
    set.plugins
        .iter()
        .map(|p| PluginSetRow { plugin: p.name.clone(), version: p.version.clone(), digest: p.digest.clone(), interface: p.interface })
        .collect()
}

/// `n` or `n or m`: the majors of a mismatch line (PH§6.4).
fn majors(list: &[u32]) -> String {
    list.iter().map(u32::to_string).collect::<Vec<_>>().join(" or ")
}

/// Writes the active set to `plugins.json` of the session directory, then its rows and the session's row to the usage
/// store (PH§6.8). A usage write that fails goes to the session log; the launch goes on. Gives the line of a
/// `plugins.json` that is not written: the session then runs the core only.
pub fn record(set: &ActiveSet, sd: &SessionDir, session: &str, usage_db: &std::path::Path) -> Option<String> {
    if let Err(e) = set.save(sd) {
        return Some(format!("zygo: cannot write the plugin set: {}; zygo plugins off", esc(&format!("{e:#}"))));
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let written = Store::open(usage_db).and_then(|s| {
        let id = s.insert_plugin_set(&rows(set))?;
        s.insert_plugin_session(session, &id, now)
    });
    if let Err(e) = written {
        sd.append_log(&format!("plugin set {}: not recorded in the usage store: {}", set.set_id, esc(&format!("{e:#}"))));
    }
    None
}
