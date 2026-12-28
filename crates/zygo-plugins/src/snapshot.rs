//! The per-session plugin snapshot (spec §15.3, §15.5, §15.7): the delivery gate over the store, the Claude Code
//! snapshot under the shared store lock, and the missing-command rule. OpenCode delivery is the adapter's.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{anyhow, bail, Context};
use serde_json::{Map, Value};
use zygo_core::client::PluginForm;
use zygo_core::paths::Paths;
use zygo_core::Agent;

use crate::approve::{is_approved_in, source_approved_in, source_url};
use crate::embedded;
use crate::select::{PluginId, Selection, BUILTIN_SOURCE, NAV_PLUGINS};
use crate::store::{self, ManifestState, StoreLock, StoreState, StoredEntry};
use crate::style::{self, Style};
use crate::work_size::{self, WorkSize};

pub(crate) const BUSY: &str = "store lock busy";
const MANIFEST_INVALID: &str = "store manifest is invalid; run zygo plugins sync";
const WRITE_FAILED: &str = "cannot write the session snapshot";
const MCP: &str = ".mcp.json";
const PARTIAL: &str = "plugins: partial";
const ROOT_VAR: &str = "${CLAUDE_PLUGIN_ROOT}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotPlugin {
    pub marketplace: String,
    pub name: String,
    pub dir: Option<PathBuf>,
    pub skills: Vec<String>,
    pub agents: Vec<String>,
    pub commands: Vec<String>,
    pub mcp: Vec<String>,
    /// PS§6.5: the styles of the store entry; a forced one is listed and not written to the session.
    pub styles: Vec<Style>,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub plugins: Vec<SnapshotPlugin>,
    /// The launch lines (D2).
    pub lines: Vec<String>,
    /// Full text of the conditions counted as partial.
    pub details: Vec<String>,
    /// The client value of the output style of the session (PS§6.6, PS-D10): `outputStyle` of Claude Code.
    pub output_style: Option<String>,
    /// The active work-size definition read from a successfully copied plugin under the store lock.
    pub work_size: Option<WorkSize>,
}

impl Snapshot {
    /// The `--plugin-dir` list, in delivery order.
    pub fn plugin_dirs(&self) -> Vec<PathBuf> {
        self.plugins.iter().filter_map(|p| p.dir.clone()).collect()
    }
}

#[derive(Debug, Clone)]
pub struct DeliveredPlugin {
    pub id: PluginId,
    pub entry: StoredEntry,
    pub dir: PathBuf,
}

/// Approved, intact, selected plugins. `lock` is the shared store lock: read the files only while it is held.
#[derive(Debug)]
pub struct Delivered {
    pub plugins: Vec<DeliveredPlugin>,
    pub lines: Vec<String>,
    pub details: Vec<String>,
    /// The choice line of NP§6.2 when the navigation choice left a plugin out; also in `lines`.
    pub choice: Option<String>,
    pub lock: StoreLock,
}

/// The plugins that a launch delivers, with their lines, before a store lock is attached: the one decision of D1 and
/// the navigation choice (NP§6.1). The launch (`deliver_from`) and `zygo doctor` (`deliver_set`) both read it.
#[derive(Debug)]
pub struct DeliveredSet {
    pub plugins: Vec<DeliveredPlugin>,
    pub lines: Vec<String>,
    pub details: Vec<String>,
    /// The choice line of NP§6.2 when the navigation choice left a plugin out; also in `lines`.
    pub choice: Option<String>,
}

/// No code, or the digest is in the approvals file or pre-approved with the full `(marketplace, plugin, digest)` triple.
pub(crate) fn code_approved(paths: &Paths, sel: &Selection, id: &PluginId, digest: Option<&str>) -> bool {
    digest.is_none_or(|digest| {
        is_approved_in(&paths.approvals_file, &id.marketplace, &id.plugin, digest)
            || sel.pre_approved.iter().any(|a| a.marketplace == id.marketplace && a.plugin == id.plugin && a.digest == digest)
    })
}

/// The approval state of a stored plugin (PS§6.11): the one test of "approved".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Approval {
    /// The plugin has no code.
    None,
    /// Its digest is in the approvals file or pre-approved, or the plugin is intrinsic (each digest).
    Version,
    /// A source approval row with this source URL covers it.
    Source(String),
    /// It needs approval.
    Needed,
}

/// PS§6.11 gate rules (a) and (b): the source URL when `entry` is the default style plugin that `sel` added for the
/// built-in `zygo`, is selected by default, and has an `origin`; else `None`.
pub fn source_approvable(sel: &Selection, entry: &StoredEntry) -> Option<String> {
    let id = PluginId { marketplace: entry.marketplace.clone(), plugin: entry.plugin.clone() };
    if sel.default_style.as_ref() != Some(&id) || !sel.default_on.contains(&id) {
        return None;
    }
    source_url(&entry.origin.as_ref()?.repo)
}

/// Design.md §4.6: the source URL when `entry` is the plugin of `BUILTIN_SOURCE` from the built-in marketplace that
/// `sel` holds, and its `origin` has the repository and the path of `BUILTIN_SOURCE`; else `None`. A constant of the
/// binary: no row and no config layer changes it.
fn builtin_source_url(sel: &Selection, entry: &StoredEntry) -> Option<String> {
    let id = PluginId { marketplace: entry.marketplace.clone(), plugin: entry.plugin.clone() };
    let o = entry.origin.as_ref()?;
    let (repo, path) = BUILTIN_SOURCE.1;
    if sel.builtin_source.as_ref() != Some(&id) || o.repo != repo || o.path.as_deref() != Some(path) {
        return None;
    }
    source_url(repo)
}

/// PS§6.11 (note 2026-12-27): an intrinsic plugin of zygo: it is in the tree of the built-in marketplace `zygo` itself (no `origin`), and `sel` holds that
/// marketplace from the built-in layer (the entry that gets the pin pre-approvals; `Selection.builtin_source` names it). A user or team entry of that name
/// is not that layer.
fn intrinsic(sel: &Selection, entry: &StoredEntry) -> bool {
    entry.origin.is_none() && sel.builtin_source.as_ref().is_some_and(|b| b.marketplace == entry.marketplace)
}

/// The rule of 2026-12-27: an intrinsic plugin that is not from the commit that the pin of the build holds (a sync that
/// failed, or another zygo release wrote the shared store). It is not delivered, with code or without.
pub(crate) fn other_release(sel: &Selection, entry: &StoredEntry) -> bool {
    intrinsic(sel, entry) && sel.builtin_commit.as_ref().is_some_and(|c| *c != entry.commit)
}

/// PS§6.11: the approval state of `entry`. No digest → `None`; the built-in source approval or a source approval row for its source URL (rule (c)) →
/// `Source`; an intrinsic plugin, at each digest, or the digest approved or pre-approved → `Version`; else `Needed`.
pub fn approval_of(paths: &Paths, sel: &Selection, entry: &StoredEntry) -> Approval {
    let id = PluginId { marketplace: entry.marketplace.clone(), plugin: entry.plugin.clone() };
    let Some(digest) = entry.digest.as_deref() else { return Approval::None };
    if let Some(url) = builtin_source_url(sel, entry) {
        return Approval::Source(url);
    }
    if let Some(url) = source_approvable(sel, entry)
        && source_approved_in(&paths.approvals_file, &id.marketplace, &id.plugin, &url)
    {
        return Approval::Source(url);
    }
    if intrinsic(sel, entry) || code_approved(paths, sel, &id, Some(digest)) {
        Approval::Version
    } else {
        Approval::Needed
    }
}

/// PS§6.11 step 1: the selected plugins that the gate holds back for approval, in id order. Empty when the shared
/// store lock is not obtained before `deadline`; the lock is dropped before the return.
pub fn needs_approval(paths: &Paths, sel: &Selection, deadline: Instant) -> Vec<PluginId> {
    let Ok(Some(lock)) = store::lock_until(&paths.plugin_store, false, deadline) else { return vec![] };
    let state = store::state(&paths.plugin_store);
    let out = verdicts(paths, sel, &state)
        .into_iter()
        .filter_map(|v| match v {
            Verdict::NeedsApproval(id) => Some(id),
            _ => None,
        })
        .collect();
    drop(lock);
    out
}

/// The gate result for one selected plugin.
enum Verdict {
    Deliver(DeliveredPlugin),
    Detail(String),
    NeedsApproval(PluginId),
    OtherRelease(PluginId),
}

/// D1 over `state`, in `sel.selected` order (id order).
fn verdicts(paths: &Paths, sel: &Selection, state: &StoreState) -> Vec<Verdict> {
    let mut out = vec![];
    let mut names: Vec<(String, String)> = vec![];
    for id in &sel.selected {
        let Some(p) = state.plugins.iter().find(|p| p.entry.marketplace == id.marketplace && p.entry.plugin == id.plugin) else { continue };
        if sel.sources.get(&id.marketplace) != Some(&p.source) {
            continue;
        }
        if !p.intact {
            out.push(Verdict::Detail(format!("plugin {id}: store copy differs from its manifest; run zygo plugins sync")));
            continue;
        }
        if other_release(sel, &p.entry) {
            out.push(Verdict::OtherRelease(id.clone()));
            continue;
        }
        if embedded::is_reserved(&id.marketplace, &id.plugin) {
            out.push(Verdict::Detail(format!("plugin {id}: name {} is reserved", embedded::NAME)));
            continue;
        }
        if let Some((m, _)) = names.iter().find(|(_, n)| *n == id.plugin) {
            out.push(Verdict::Detail(format!("plugin {id}: name already delivered from {m}")));
            continue;
        }
        if approval_of(paths, sel, &p.entry) == Approval::Needed {
            out.push(Verdict::NeedsApproval(id.clone()));
            continue;
        }
        names.push((id.marketplace.clone(), id.plugin.clone()));
        out.push(Verdict::Deliver(DeliveredPlugin { id: id.clone(), entry: p.entry.clone(), dir: p.dir.clone() }));
    }
    out
}

/// The detail for a store-lock error: the I/O error kind, without paths.
pub(crate) fn lock_failed(e: &anyhow::Error) -> String {
    let kind = e.chain().find_map(|c| c.downcast_ref::<std::io::Error>()).map_or(std::io::ErrorKind::Other, std::io::Error::kind);
    format!("store lock failed: {kind}")
}

/// D1. `None` = the shared store lock was not obtained before `deadline`.
fn deliver(paths: &Paths, sel: &Selection, search_path: Option<&OsStr>, deadline: Instant) -> anyhow::Result<Option<Delivered>> {
    let Some(lock) = store::lock_until(&paths.plugin_store, false, deadline)? else { return Ok(None) };
    let state = store::state(&paths.plugin_store);
    Ok(Some(deliver_from(paths, sel, &state, lock, search_path)))
}

/// D1 over `state`, read while `lock` (kept in the result) is held. `search_path` is the launch `PATH`, for the
/// navigation choice (NP§6.1).
pub(crate) fn deliver_from(paths: &Paths, sel: &Selection, state: &StoreState, lock: StoreLock, search_path: Option<&OsStr>) -> Delivered {
    let DeliveredSet { plugins, lines, details, choice } = deliver_set(paths, sel, state, search_path);
    Delivered { plugins, lines, details, choice, lock }
}

/// D1 over `state` with no lock: what a launch with this store state and selection delivers. `zygo doctor` reads it
/// and writes nothing.
pub fn deliver_set(paths: &Paths, sel: &Selection, state: &StoreState, search_path: Option<&OsStr>) -> DeliveredSet {
    let mut d = DeliveredSet { plugins: vec![], lines: vec![], details: vec![], choice: None };
    if matches!(state.manifest, ManifestState::Invalid(_)) {
        d.details.push(MANIFEST_INVALID.into());
    }
    for v in verdicts(paths, sel, state) {
        match v {
            Verdict::Deliver(p) => d.plugins.push(p),
            Verdict::Detail(t) => d.details.push(t),
            Verdict::NeedsApproval(id) => d.lines.push(format!("plugin {id}: code needs approval; run zygo plugins approve {id}")),
            Verdict::OtherRelease(id) => d.lines.push(format!(
                "plugin {id}: not delivered; the stored copy is from another zygo release; the next launch with network access restores it"
            )),
        }
    }
    choose_navigation(paths, &mut d, sel, search_path);
    d
}

/// Why a delivered navigation plugin is not available (NP§6.1).
enum Unavailable {
    /// The command of its first MCP server whose command is not found.
    Command(String),
    /// Its `.mcp.json` cannot be read or has no server (D33).
    NoServer,
}

/// `None` when one command of the plugin's MCP servers is found (NP-D4). `.mcp.json` is read from the store as the
/// manifest lists it, and checked as `list` checks it.
fn unavailable(paths: &Paths, p: &DeliveredPlugin, search_path: Option<&OsStr>) -> Option<Unavailable> {
    let Ok(b) = store::read_verified(&paths.plugin_store, &p.entry, MCP) else { return Some(Unavailable::NoServer) };
    let f = filter_mcp(&b, &p.dir, search_path);
    if !f.kept.is_empty() {
        return None;
    }
    Some(f.missing.into_iter().next().map_or(Unavailable::NoServer, |(_, c)| Unavailable::Command(c)))
}

/// MK§6.6, NP§6.2: act101 is installed when a delivered plugin has the name `act101` (case 1, any marketplace) with a
/// usable MCP server, or when the client holds its own `act101` (case 2, `sel.client_act101`). Then `zygo:act-lite`
/// leaves `d.plugins`, and the line goes to `d.lines` (after the approval lines) and `d.choice`. A delivered `act101`
/// with no usable MCP server and no client-own one is the other way round: it leaves, act-lite stays (choice line B).
/// With no act-lite delivered, delivery does not change.
fn choose_navigation(paths: &Paths, d: &mut DeliveredSet, sel: &Selection, search_path: Option<&OsStr>) {
    let (lite_id, act101) = NAV_PLUGINS;
    let Some(lite) = d.plugins.iter().position(|p| p.id.marketplace == lite_id.0 && p.id.plugin == lite_id.1) else { return };
    let user = d.plugins.iter().position(|p| p.id.plugin == act101 && p.id.marketplace != lite_id.0);
    let b = d.plugins[lite].id.clone();
    let why = user.and_then(|u| unavailable(paths, &d.plugins[u], search_path));
    let (out, line) = match (user, why, &sel.client_act101) {
        (Some(u), None, _) => (lite, format!("plugin {b}: left out; {} is the navigation plugin", d.plugins[u].id)),
        (_, _, Some(client)) => (lite, format!("plugin {b}: left out; {act101} is installed in {}", zygo_core::esc(client))),
        (Some(u), Some(why), None) => {
            let reason = match why {
                Unavailable::Command(c) => format!("{} not found", zygo_core::esc(&c)),
                Unavailable::NoServer => "no MCP server".to_string(),
            };
            (u, format!("plugin {}: left out, {reason}; {b} is the navigation plugin", d.plugins[u].id))
        }
        (None, _, None) => return,
    };
    d.plugins.remove(out);
    d.lines.push(line.clone());
    d.choice = Some(line);
}

/// D1: the selected plugins that may be delivered, holding the shared store lock until dropped.
/// `Err("store lock busy")` when the lock is not obtained. `search_path` is the launch `PATH`, for the navigation
/// choice (NP§6.1).
pub fn delivered_in(paths: &Paths, sel: &Selection, search_path: Option<&OsStr>, deadline: Instant) -> anyhow::Result<Delivered> {
    deliver(paths, sel, search_path, deadline)?.ok_or_else(|| anyhow!(BUSY))
}

/// Skill, agent and command names of a plugin's files (default locations).
pub(crate) fn parts<'a>(files: impl Iterator<Item = &'a str>) -> (Vec<String>, Vec<String>, Vec<String>) {
    let (mut skills, mut agents, mut commands) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for f in files {
        let segs: Vec<&str> = f.split('/').collect();
        match segs.as_slice() {
            ["skills", name, "SKILL.md"] => {
                skills.insert(name.to_string());
            }
            ["agents", file] => {
                if let Some(n) = file.strip_suffix(".md") {
                    agents.insert(n.to_string());
                }
            }
            ["commands", file] => {
                if let Some(n) = file.strip_suffix(".md") {
                    commands.insert(n.to_string());
                }
            }
            _ => {}
        }
    }
    (skills.into_iter().collect(), agents.into_iter().collect(), commands.into_iter().collect())
}

fn write_file(dest: &Path, rel: &str, bytes: &[u8], exec: bool) -> anyhow::Result<()> {
    let p = rel.split('/').fold(dest.to_path_buf(), |p, s| p.join(s));
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).with_context(|| d.display().to_string())?;
    }
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, if exec { 0o755 } else { 0o644 });
    let mut f = o.open(&p).with_context(|| p.display().to_string())?;
    f.write_all(bytes).with_context(|| p.display().to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(if exec { 0o755 } else { 0o644 })).with_context(|| p.display().to_string())?;
    }
    #[cfg(not(unix))]
    let _ = exec;
    Ok(())
}

fn fresh_dir(dir: &Path) -> anyhow::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| dir.display().to_string()),
    }
    std::fs::create_dir_all(dir).with_context(|| dir.display().to_string())
}

/// §15.3 missing commands: a path with `..` is never found; an absolute path is an existing regular file (with an
/// execute bit on unix); a bare name is looked up in the absolute entries of `search_path` (a relative entry such
/// as `.` or an empty one would resolve inside the plugin); a relative path resolves against the plugin root.
pub fn command_found(command: &str, plugin_root: &Path, search_path: Option<&OsStr>) -> bool {
    // A verbatim root (`\\?\C:\…`) does not read `/` as a separator: substitute the plain form.
    let expanded = command.replace(ROOT_VAR, &zygo_core::paths::plain(plugin_root).to_string_lossy());
    if expanded.is_empty() || Path::new(&expanded).components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return false;
    }
    let path = Path::new(&expanded);
    if path.is_absolute() {
        return std::fs::metadata(path).is_ok_and(|m| m.is_file() && executable(&m));
    }
    let entries: Vec<PathBuf> = search_path.map(|s| std::env::split_paths(s).filter(|p| p.is_absolute()).collect()).unwrap_or_default();
    if path.components().count() == 1 && entries.is_empty() {
        return false;
    }
    which::which_in(&expanded, std::env::join_paths(entries).ok(), plugin_root).is_ok()
}

#[cfg(unix)]
fn executable(m: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    m.permissions().mode() & 0o111 != 0
}
#[cfg(not(unix))]
fn executable(_m: &std::fs::Metadata) -> bool {
    true
}

/// The servers object of a `.mcp.json` value: `mcpServers`, or the top-level map.
fn servers_mut(v: &mut Value) -> Option<&mut Map<String, Value>> {
    if v.get("mcpServers").is_some_and(Value::is_object) {
        v.get_mut("mcpServers")?.as_object_mut()
    } else {
        v.as_object_mut()
    }
}

/// The server names of a `.mcp.json` (empty when it is not JSON).
pub(crate) fn server_names(bytes: &[u8]) -> Vec<String> {
    let Ok(mut v) = serde_json::from_slice::<Value>(bytes) else { return vec![] };
    servers_mut(&mut v).map(|m| m.keys().cloned().collect()).unwrap_or_default()
}

pub(crate) struct Filtered {
    pub missing: Vec<(String, String)>,
    pub kept: Vec<String>,
    pub rewritten: Option<Vec<u8>>,
}

/// The `.mcp.json` `bytes` of the plugin at `plugin_root`: the servers whose command is not found are listed and
/// removed from `rewritten` (`None` when none is removed or the rewrite fails).
pub(crate) fn filter_mcp(bytes: &[u8], plugin_root: &Path, search_path: Option<&OsStr>) -> Filtered {
    let mut out = Filtered { missing: vec![], kept: vec![], rewritten: None };
    let Ok(mut v) = serde_json::from_slice::<Value>(bytes) else { return out };
    let Some(map) = servers_mut(&mut v) else { return out };
    let mut drop: Vec<String> = vec![];
    for (name, s) in map.iter() {
        match s.get("command").and_then(Value::as_str) {
            Some(c) if !command_found(c, plugin_root, search_path) => {
                out.missing.push((name.clone(), c.to_string()));
                drop.push(name.clone());
            }
            _ => out.kept.push(name.clone()),
        }
    }
    if !drop.is_empty() {
        map.retain(|k, _| !drop.contains(k));
        out.rewritten = serde_json::to_vec_pretty(&v).ok();
    }
    out
}

/// The `.mcp.json` servers of a plugin dir whose command is not found: `(server, command)`.
pub fn missing_commands(plugin_dir: &Path, search_path: Option<&OsStr>) -> Vec<(String, String)> {
    std::fs::read(plugin_dir.join(MCP)).map(|b| filter_mcp(&b, plugin_dir, search_path).missing).unwrap_or_default()
}

fn homepage(plugin_dir: &Path) -> Option<String> {
    let b = std::fs::read(plugin_dir.join(".claude-plugin/plugin.json")).ok()?;
    serde_json::from_slice::<Value>(&b).ok()?.get("homepage")?.as_str().map(str::to_string)
}

/// `snapshot_in` with the paths and `PATH` of the environment and a lock wait of `sync::TOTAL`.
pub fn snapshot(session_dir: &Path, agent: Agent, sel: &Selection) -> anyhow::Result<Snapshot> {
    let path = std::env::var_os("PATH");
    snapshot_in(&Paths::from_env(), session_dir, agent, sel, path.as_deref(), Instant::now() + crate::sync::TOTAL)
}

/// One delivered plugin into the session at `dest`: every manifest file from the store (`read_verified`) except
/// the files in `skip` (PS§6.5: the forced style files) and the zygo part (PH§6.7), the `.mcp.json` last and
/// without the servers whose command is missing. `Err(true)` = the store copy, `Err(false)` = the session write.
fn write_plugin(paths: &Paths, p: &DeliveredPlugin, dest: &Path, search_path: Option<&OsStr>, skip: &BTreeSet<String>) -> Result<Filtered, bool> {
    std::fs::create_dir(dest).map_err(|_| false)?;
    let mut mcp = None;
    for (rel, fe) in &p.entry.files {
        // PH§6.7: the zygo part is for the host, which reads it from the store (`zygo_part::read`); no client gets it.
        if skip.contains(rel) || crate::check::in_zygo(rel) {
            continue;
        }
        let bytes = store::read_verified(&paths.plugin_store, &p.entry, rel).map_err(|_| true)?;
        if rel == MCP {
            mcp = Some((bytes, fe.exec));
            continue;
        }
        write_file(dest, rel, &bytes, fe.exec).map_err(|_| false)?;
    }
    let Some((bytes, exec)) = mcp else { return Ok(Filtered { missing: vec![], kept: vec![], rewritten: None }) };
    let f = filter_mcp(&bytes, dest, search_path);
    let out = if f.missing.is_empty() { Some(&bytes) } else { f.rewritten.as_ref() };
    write_file(dest, MCP, out.ok_or(false)?, exec).map_err(|_| false)?;
    Ok(f)
}

/// D3: `<session>/plugins` cleared, then (under the shared store lock) one dir per delivered plugin. The client
/// plugin `zygo` is one of them, from the marketplace `zygo` (MK§6.7); the binary writes no plugin of its own.
pub fn snapshot_in(
    paths: &Paths,
    session_dir: &Path,
    agent: Agent,
    sel: &Selection,
    search_path: Option<&OsStr>,
    deadline: Instant,
) -> anyhow::Result<Snapshot> {
    snapshot_in_with_work_size(paths, session_dir, agent, sel, search_path, deadline, None)
}

/// [`snapshot_in`] with an optional resolved work-size definition ID, qualifying only plugins copied into the session.
pub fn snapshot_in_with_work_size(
    paths: &Paths,
    session_dir: &Path,
    agent: Agent,
    sel: &Selection,
    search_path: Option<&OsStr>,
    deadline: Instant,
    work_size: Option<&str>,
) -> anyhow::Result<Snapshot> {
    if agent.spec().plugin_form != PluginForm::Snapshot {
        let name = agent.spec().name;
        bail!("{name} delivery is made by the {name} adapter; use delivered_in");
    }
    let mut snap = Snapshot::default();
    if matches!(sel.output_style, crate::select::StyleRequest::Off) {
        snap.output_style = Some("default".into());
    }
    let root = session_dir.join("plugins");
    fresh_dir(&root)?;
    let delivered = match deliver(paths, sel, search_path, deadline) {
        Ok(Some(d)) => d,
        // A busy lock or a lock I/O error leaves the snapshot empty and partial.
        Ok(None) => {
            snap.lines.push(PARTIAL.into());
            snap.details.push(BUSY.into());
            return Ok(snap);
        }
        Err(e) => {
            snap.lines.push(PARTIAL.into());
            snap.details.push(lock_failed(&e));
            return Ok(snap);
        }
    };
    snap.details.extend(delivered.details.iter().cloned());
    snap.lines.extend(delivered.lines.iter().cloned());
    let mut missing_lines = vec![];
    let mut copied = vec![];
    for p in &delivered.plugins {
        let dest = root.join(&p.id.plugin);
        let skip = style::forced_files(&paths.plugin_store, &p.entry);
        let f = match write_plugin(paths, p, &dest, search_path, &skip) {
            Ok(f) => f,
            Err(store_side) => {
                let _ = std::fs::remove_dir_all(&dest);
                snap.details.push(if store_side {
                    format!("plugin {}: store copy differs from its manifest; run zygo plugins sync", p.id)
                } else {
                    format!("plugin {}: {WRITE_FAILED}", p.id)
                });
                continue;
            }
        };
        copied.push(p.clone());
        let home = homepage(&dest);
        let mut seen: Vec<&str> = vec![];
        for (_, c) in &f.missing {
            if seen.contains(&c.as_str()) {
                continue;
            }
            seen.push(c);
            missing_lines.push(match &home {
                Some(h) => format!("plugin {}: {} not found ({})", p.id, zygo_core::esc(c), zygo_core::esc(h)),
                None => format!("plugin {}: {} not found", p.id, zygo_core::esc(c)),
            });
        }
        let (skills, agents, commands) = parts(p.entry.files.keys().map(String::as_str));
        snap.plugins.push(SnapshotPlugin {
            marketplace: p.id.marketplace.clone(),
            name: p.id.plugin.clone(),
            dir: Some(dest),
            skills,
            agents,
            commands,
            mcp: f.kept,
            styles: style::styles(&paths.plugin_store, &p.entry),
        });
    }
    if let Some(id) = work_size {
        snap.work_size = work_size::from_delivered(paths, &copied, id);
    }
    snap.lines.extend(missing_lines);
    if !snap.details.is_empty() {
        snap.lines.push(PARTIAL.into());
    }
    Ok(snap)
}
