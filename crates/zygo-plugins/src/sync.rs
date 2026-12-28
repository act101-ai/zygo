//! Marketplace sync (spec §15.1, §15.3): one hardened git builder, bounded runs, source forms, pins, and the
//! fetch → check → stage → swap → manifest sequence into the store.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context};
use zygo_config::repo_file::kill_tree;
use zygo_config::{Layer, Marketplace, Merged};
use zygo_core::file_lock::FileLock;
use zygo_core::paths::Paths;

use crate::check::{check_dir_git, check_external_at, git_modes_by, valid_name, ExternalSource, Rule, Violation};
use crate::select::{selection, PluginId};
use crate::store::{self, Manifest, Origin, PinEntry, Staged, StoredEntry, Swapped};

/// D1: `git` in `cwd` through the one hardened builder, `zygo_config::repo_file::hardened_git_command`.
pub fn git_command(cwd: &Path) -> Command {
    git_command_by(OsStr::new("git"), cwd)
}

pub(crate) fn git_command_by(program: &OsStr, cwd: &Path) -> Command {
    zygo_config::repo_file::hardened_git_command_by(program, cwd)
}

/// D2: `git <args>` in `cwd` through `git_command`, killed with its process group at `deadline`.
/// `Err("git timed out")` (without spawning when the deadline has passed) or `Err("git failed: <first stderr line>")`.
pub fn run_git(cwd: &Path, args: &[&str], deadline: Instant) -> anyhow::Result<Vec<u8>> {
    let mut c = git_command(cwd);
    c.args(args);
    run_bounded(c, deadline)
}

/// `c` with no input or output, killed with its process group at `deadline`: its exit status, or
/// `Err("git timed out")` / `Err("git failed: <spawn error>")` when no status was read.
pub(crate) fn run_status(mut c: Command, deadline: Instant) -> Result<std::process::ExitStatus, String> {
    if Instant::now() >= deadline {
        return Err("git timed out".into());
    }
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let mut child = c.spawn().map_err(|e| format!("git failed: {e}"))?;
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return Ok(s),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                kill_tree(&mut child);
                return Err("git timed out".into());
            }
        }
    }
}

pub(crate) fn run_bounded(mut c: Command, deadline: Instant) -> anyhow::Result<Vec<u8>> {
    if Instant::now() >= deadline {
        bail!("git timed out");
    }
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let mut child = c.spawn().map_err(|e| anyhow!("git failed: {e}"))?;
    let read = |r: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut b = vec![];
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut b);
            }
            let _ = tx.send(b);
        });
        rx
    };
    let out = read(child.stdout.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let err = read(child.stderr.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                kill_tree(&mut child);
                bail!("git timed out");
            }
        }
    };
    // A reader still blocked after git exited (a pipe held open elsewhere) is abandoned, not joined.
    let left = || deadline.saturating_duration_since(Instant::now());
    if !status.success() {
        let stderr = err.recv_timeout(left()).unwrap_or_default();
        let text = zygo_core::console::decode_console_bytes(&stderr);
        let first = text.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string).unwrap_or_else(|| status.to_string());
        bail!("git failed: {}", zygo_config::display::scrub_userinfo(&first));
    }
    out.recv_timeout(left()).map_err(|_| anyhow!("git timed out"))
}

/// D3: the git URL of a §15.1 source form; anything else is refused.
pub fn clone_url(source: &str) -> anyhow::Result<String> {
    let part = |p: &str| {
        !matches!(p, "" | "." | "..") && !p.starts_with('-') && p.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    let url = if source.chars().any(char::is_control) {
        None
    } else if let Some(rest) = source.strip_prefix("github:") {
        rest.split_once('/').filter(|(o, r)| part(o) && part(r)).map(|(o, r)| format!("https://github.com/{o}/{r}.git"))
    } else if let Some(rest) = source.strip_prefix("git+https://") {
        Some(format!("https://{rest}"))
    } else if let Some(rest) = source.strip_prefix("git+ssh://") {
        Some(format!("ssh://{rest}"))
    } else if Path::new(source).is_absolute() {
        // git reads `\\?\C:\…` as a host name: give it the plain form.
        zygo_core::paths::plain(Path::new(source)).to_str().map(str::to_string)
    } else {
        None
    };
    url.ok_or_else(|| anyhow!("source is not github:<owner>/<repo>, git+https://, git+ssh:// or an absolute path"))
}

/// `version_output` (`git version 2.50.1 (…)`) is at least `major.minor`.
pub fn git_at_least(version_output: &str, major: u32, minor: u32) -> bool {
    let Some(v) = version_output.trim().strip_prefix("git version ") else { return false };
    let mut parts = v.split(['.', ' ']).map(|p| p.parse::<u32>());
    match (parts.next(), parts.next()) {
        (Some(Ok(a)), Some(Ok(b))) => (a, b) >= (major, minor),
        _ => false,
    }
}

// ---- sync (D4–D11) ----

pub const PER_MARKETPLACE: Duration = Duration::from_secs(5);
pub const TOTAL: Duration = Duration::from_secs(20);

#[derive(Debug, Default)]
pub struct SyncReport {
    /// Only lines the spec defines: moved tag, skipped source, `plugins: offline` / `plugins: partial`.
    pub lines: Vec<String>,
    /// `(<m> or <m>:<p>, reason)`.
    pub failures: Vec<(String, String)>,
    /// Plugins whose store entry is current at the pin after this sync.
    pub synced: Vec<PluginId>,
}

/// Test seam: per-marketplace deadline, git program, and the global git config file.
#[derive(Debug, Clone)]
pub struct SyncOpts {
    pub per_marketplace: Duration,
    pub git_program: Option<PathBuf>,
    pub git_config_global: Option<PathBuf>,
    /// PS§6.8 update: the external pin `zygo marketplace update` showed for a plugin; the sync stores that commit.
    pub external_pins: BTreeMap<PluginId, String>,
}

impl Default for SyncOpts {
    fn default() -> Self {
        SyncOpts { per_marketplace: PER_MARKETPLACE, git_program: None, git_config_global: None, external_pins: BTreeMap::new() }
    }
}

/// `sync_all_in` with the paths of the environment.
pub fn sync_all(cfg: &Merged, budget: Duration) -> SyncReport {
    sync_all_in(cfg, &Paths::from_env(), budget)
}

pub fn sync_all_in(cfg: &Merged, paths: &Paths, budget: Duration) -> SyncReport {
    sync_with(cfg, paths, budget, &SyncOpts::default())
}

/// Every configured marketplace (a built-in entry without `ref` is skipped), each selected plugin.
pub fn sync_with(cfg: &Merged, paths: &Paths, budget: Duration, opts: &SyncOpts) -> SyncReport {
    engine(cfg, paths, budget, opts, None)
}

/// One plugin: its entry is replaced or added; every other entry and the recorded commit stay.
pub fn sync_one_in(cfg: &Merged, paths: &Paths, budget: Duration, id: &PluginId) -> SyncReport {
    sync_one_with(cfg, paths, budget, &SyncOpts::default(), id)
}

/// `sync_one_in` with explicit options (test seam).
pub fn sync_one_with(cfg: &Merged, paths: &Paths, budget: Duration, opts: &SyncOpts, id: &PluginId) -> SyncReport {
    engine(cfg, paths, budget, opts, Some(id))
}

/// Holds `<marketplaces_dir>/<name>.lock`; released on drop: unlocked, then closed (§4 C11).
#[derive(Debug)]
pub struct MarketplaceLock {
    _file: FileLock,
}

/// D7: the marketplace lock, tried until `deadline`; `None` when not obtained. N40 takes it for add/update.
pub fn lock_marketplace(paths: &Paths, name: &str, deadline: Instant) -> anyhow::Result<Option<MarketplaceLock>> {
    if !valid_name(name) {
        bail!("unsafe marketplace name");
    }
    let dir = &paths.marketplaces_dir;
    std::fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
    let p = dir.join(format!("{name}.lock"));
    let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&p).with_context(|| p.display().to_string())?;
    Ok(store::try_lock_until(f, true, deadline).map(|l| MarketplaceLock { _file: l }))
}

/// The git program and global config every sync git call uses.
pub(crate) struct Git {
    program: OsString,
    global: Option<PathBuf>,
    version: std::cell::OnceCell<Result<(), String>>,
}

impl Git {
    pub(crate) fn new(opts: &SyncOpts) -> Git {
        Git {
            program: opts.git_program.clone().map(PathBuf::into_os_string).unwrap_or_else(|| "git".into()),
            global: opts.git_config_global.clone(),
            version: Default::default(),
        }
    }

    pub(crate) fn command(&self, cwd: &Path) -> Command {
        let mut c = git_command_by(&self.program, cwd);
        if let Some(g) = &self.global {
            c.env("GIT_CONFIG_GLOBAL", g).env("GIT_CONFIG_NOSYSTEM", "1");
        }
        c
    }

    pub(crate) fn run(&self, cwd: &Path, args: &[&str], deadline: Instant) -> Result<String, String> {
        let mut c = self.command(cwd);
        c.args(args);
        run_bounded(c, deadline).map(|b| zygo_core::console::decode_console_bytes(&b).trim().to_string()).map_err(|e| e.to_string())
    }

    /// `checkout --detach --force <commit>` in `cwd`. Git 2.30–2.42 refuses `--end-of-options` in `checkout` ("does
    /// not take a path argument"), so `commit` must be a hex object id (40 or 64 hex): it never reads as an option.
    pub(crate) fn checkout_detached(&self, cwd: &Path, commit: &str, deadline: Instant) -> Result<String, String> {
        let hex = matches!(commit.len(), 40 | 64) && commit.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !hex {
            return Err("git failed: commit is not a hex object id".into());
        }
        self.run(cwd, &["checkout", "--quiet", "--detach", "--force", commit], deadline)
    }

    /// D2: once per sync, before the first git call of the first attempted marketplace.
    pub(crate) fn check_version(&self, cwd: &Path, deadline: Instant) -> Result<(), String> {
        self.version
            .get_or_init(|| {
                let out = self.run(cwd, &["--version"], deadline)?;
                if git_at_least(&out, 2, 30) {
                    Ok(())
                } else {
                    Err("git 2.30 or newer is required".into())
                }
            })
            .clone()
    }
}

/// How one marketplace ended.
#[derive(PartialEq)]
enum Status {
    Ok,
    Partial,
    Failed,
}

struct Ctx<'a> {
    paths: &'a Paths,
    git: Git,
    set: BTreeSet<PluginId>,
    one: Option<&'a PluginId>,
    /// The end of the total budget, the bound of each source (PS§6.3 item 3) and the update pins.
    end: Instant,
    per_marketplace: Duration,
    pins: &'a BTreeMap<PluginId, String>,
}

/// The marketplace's `commit` and `ref` checks that need no git (D4).
pub(crate) fn hex40(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn engine(cfg: &Merged, paths: &Paths, budget: Duration, opts: &SyncOpts, one: Option<&PluginId>) -> SyncReport {
    let start = Instant::now();
    let end = start + budget;
    let mut set = selection(cfg, None).selected;
    for p in cfg.config.profile.values() {
        set.extend(p.plugins.iter().filter(|(_, on)| **on).filter_map(|(k, _)| k.parse::<PluginId>().ok()));
    }
    if let Some(id) = one {
        set = [id.clone()].into();
    }
    let ctx = Ctx { paths, git: Git::new(opts), set, one, end, per_marketplace: opts.per_marketplace, pins: &opts.external_pins };
    let mut report = SyncReport::default();
    let mut statuses = vec![];
    for m in &cfg.config.marketplaces {
        if one.is_some_and(|id| id.marketplace != m.name) {
            continue;
        }
        let layer = cfg.source_of(&format!("marketplace.{}", key_seg(&m.name)));
        if layer == Layer::Builtin && m.git_ref.is_empty() {
            continue;
        }
        let deadline = (Instant::now() + opts.per_marketplace).min(end);
        let status = match sync_marketplace(&ctx, m, layer.name(), deadline, &mut report) {
            Ok(s) => s,
            Err(why) => {
                report.failures.push((m.name.clone(), why));
                Status::Failed
            }
        };
        statuses.push(status);
    }
    if one.is_none() {
        prune_unconfigured(cfg, paths, end);
    }
    if !statuses.is_empty() && statuses.iter().all(|s| *s == Status::Failed) {
        report.lines.push("plugins: offline".into());
    } else if statuses.iter().any(|s| *s != Status::Ok) {
        report.lines.push("plugins: partial".into());
    }
    report
}

/// Item 8 (round 2), items 2 and 6 (round 3): a full sync drops the record, the entries and the cache dir of
/// each marketplace no longer in config. A record is dropped only when the config layer it came from is loaded
/// now: `user` and `builtin` always are; `team` only when the team layer is loaded (`team_loaded`; a team layer that could
/// not be fetched keeps the store, §15.3); a record without a layer (written before round 3) is kept. Each name
/// is dropped under its marketplace lock, after the user config file is read again (an add that finished after
/// this config was loaded keeps it), then under the exclusive store lock. Best effort: a busy lock or a failed
/// write leaves it for the next sync.
fn prune_unconfigured(cfg: &Merged, paths: &Paths, deadline: Instant) {
    let root = &paths.plugin_store;
    let configured: BTreeSet<&str> = cfg.config.marketplaces.iter().map(|m| m.name.as_str()).collect();
    let team = cfg.team_loaded;
    let prunable = |k: &str, r: &PinEntry| {
        !configured.contains(k)
            && match r.layer.as_str() {
                "user" | "builtin" => true,
                "team" => team,
                _ => false,
            }
    };
    let Some(m) = store::read_manifest(root).ok().flatten() else { return };
    let mut held = vec![];
    for k in m.marketplaces.iter().filter(|(k, r)| prunable(k, r)).map(|(k, _)| k) {
        if let Ok(Some(l)) = lock_marketplace(paths, k, deadline) {
            held.push((k.clone(), l));
        }
    }
    let Some(added) = user_marketplaces(&paths.config_file) else { return };
    held.retain(|(k, _)| !added.contains(k));
    if held.is_empty() {
        return;
    }
    let Ok(Some(lock)) = store::lock_until(root, true, deadline) else { return };
    let Ok(Some(old)) = store::read_manifest(root) else { return };
    let gone: BTreeSet<&str> = held.iter().map(|(k, _)| k.as_str()).filter(|k| old.marketplaces.get(*k).is_some_and(|r| prunable(k, r))).collect();
    let mut new = old.clone();
    new.marketplaces.retain(|k, _| !gone.contains(k.as_str()));
    new.plugins.retain(|e| !gone.contains(e.marketplace.as_str()));
    if store::write_manifest(root, &new).is_err() {
        return;
    }
    store::finish(root, vec![], &old, &new);
    drop(lock);
    for k in gone {
        let _ = std::fs::remove_dir_all(paths.marketplaces_dir.join(k));
        let _ = std::fs::remove_dir_all(paths.marketplaces_dir.join(format!("{k}.src"))); // PS§6.3 item 7
        remove_old_caches(&paths.marketplaces_dir, k); // `held` still holds this name's lock
    }
}

/// N46 item 5: `<mdir>/<name>.old-<ulid>` dirs a crashed reclone left. The caller holds the lock of `name`; no
/// other name's leftover is touched (a valid name has no `.`, so `<name>.old-` cannot be another name's prefix).
pub(crate) fn remove_old_caches(mdir: &Path, name: &str) {
    let Ok(rd) = std::fs::read_dir(mdir) else { return };
    let prefix = format!("{name}.old-");
    for e in rd.flatten() {
        let n = e.file_name();
        let Some(id) = n.to_str().and_then(|n| n.strip_prefix(prefix.as_str())) else { continue };
        if id.len() == 26 && id.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// The `[[marketplace]]` names in the user config file now; `None` when it cannot be read or parsed.
fn user_marketplaces(file: &Path) -> Option<BTreeSet<String>> {
    let t: toml::Table = match std::fs::read_to_string(file) {
        Ok(s) => s.parse().ok()?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(BTreeSet::new()),
        Err(_) => return None,
    };
    let list = t.get("marketplace").and_then(toml::Value::as_array).map(Vec::as_slice).unwrap_or_default();
    Some(list.iter().filter_map(|m| m.get("name")?.as_str().map(str::to_string)).collect())
}

/// `<name>.<ulid>.tmp`: a temp file `replace_file` or `store::write_manifest` left.
fn tmp_leftover(n: &str) -> bool {
    n.strip_suffix(".tmp")
        .and_then(|s| s.rsplit_once('.'))
        .is_some_and(|(_, id)| id.len() == 26 && id.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase()))
}

/// Round 3 item 6: `.manifest.json.<ulid>.tmp` files beside the manifest.
fn manifest_tmps(root: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(root) else { return vec![] };
    rd.flatten().filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(".manifest.json.") && tmp_leftover(n))).map(|e| e.path()).collect()
}

/// Item 7 (round 2): `<root>/<m>/<p>/<version>.tmp-<ulid>` and `.old-<ulid>` dirs a crashed sync left, other
/// than a version `man` stores and other than `keep`.
fn leftovers(root: &Path, m: &str, man: &Manifest, keep: &[&Path]) -> Vec<PathBuf> {
    let ulid = |s: &str| s.len() == 26 && s.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase());
    let crashed = |n: &str| [".tmp-", ".old-"].iter().any(|k| n.rsplit_once(k).is_some_and(|(v, id)| !v.is_empty() && ulid(id)));
    let mut out = vec![];
    let Ok(plugins) = std::fs::read_dir(root.join(m)) else { return out };
    for p in plugins.flatten().filter(|p| p.file_type().is_ok_and(|t| t.is_dir())) {
        let pname = p.file_name().to_string_lossy().into_owned();
        let Ok(versions) = std::fs::read_dir(p.path()) else { continue };
        for v in versions.flatten() {
            let n = v.file_name().to_string_lossy().into_owned();
            let stored = man.plugins.iter().any(|e| e.marketplace == m && e.plugin == pname && e.version == n);
            if crashed(&n) && !stored && !keep.contains(&v.path().as_path()) {
                out.push(v.path());
            }
        }
    }
    out
}

/// A source-key segment as `zygo_config` writes it.
pub(crate) fn key_seg(s: &str) -> String {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// `check failed: <rule> <path> (<detail>)`; the detail says why (`malformed .` alone could be a deadline or an I/O error).
pub(crate) fn check_failed(v: &Violation) -> String {
    let detail = if v.detail.is_empty() { String::new() } else { format!(" ({})", v.detail) };
    format!("check failed: {} {}{detail}", v.rule.as_str(), v.path)
}

fn sync_marketplace(ctx: &Ctx, m: &Marketplace, layer: &str, deadline: Instant, report: &mut SyncReport) -> Result<Status, String> {
    if Instant::now() >= deadline {
        return Err("git timed out".into());
    }
    // D4: config values, before any git call.
    if !valid_name(&m.name) {
        return Err("unsafe marketplace name".into());
    }
    let url = clone_url(&m.source).map_err(|e| e.to_string())?;
    if m.commit.as_deref().is_some_and(|c| !hex40(c)) {
        return Err("commit is not a 40-hex id".into());
    }
    if m.git_ref.is_empty() {
        return Err("ref is not a tag or a commit".into());
    }
    if m.git_ref.starts_with('-') {
        return Err("ref is not a valid tag name".into());
    }
    let mdir = &ctx.paths.marketplaces_dir;
    let _lock = lock_marketplace(ctx.paths, &m.name, deadline).map_err(|e| e.to_string())?.ok_or("locked")?;
    remove_old_caches(mdir, &m.name);
    ctx.git.check_version(mdir, deadline)?;
    let tag_ref = format!("refs/tags/{}", m.git_ref);
    ctx.git.run(mdir, &["check-ref-format", &tag_ref], deadline).map_err(|e| timed(e, "ref is not a valid tag name"))?;

    let root = &ctx.paths.plugin_store;
    let old = store::read_manifest(root).ok().flatten().unwrap_or_default();
    let recorded = old.marketplaces.get(&m.name).filter(|r| hex40(&r.commit));
    let cache = mdir.join(&m.name);
    let mut fresh = ensure_cache(ctx, &cache, &url, recorded.map(|r| r.source.as_str()), &m.source, Scope::Whole, deadline)?;
    // The rule of 2026-12-27: the built-in marketplace stays at exactly the pin of the binary: its `commit`, else (a build
    // with no pin file) the commit of the tag `ref`. An earlier zygo never loads the tree of a later release.
    let builtin = layer == "builtin";
    rewrite_config(&cache, &url, Scope::Whole).map_err(|e| format!("cache config: {e}"))?;
    // Round 3 item 1: a fetch or checkout that fails (not a timeout) on a reused cache is cloned once more. The old
    // cache is put aside and comes back when the clone fails (an unreachable remote), so it keeps a pin only it holds.
    let reclone = || -> Result<(), String> {
        let aside = mdir.join(format!("{}.old-{}", m.name, zygo_core::ids::ulid()));
        std::fs::rename(&cache, &aside).map_err(|e| format!("cache: {e}"))?;
        let cloned = ensure_cache(ctx, &cache, &url, None, &m.source, Scope::Whole, deadline)
            .and_then(|_| rewrite_config(&cache, &url, Scope::Whole).map_err(|e| format!("cache config: {e}")));
        if cloned.is_err() {
            let _ = std::fs::remove_dir_all(&cache);
            std::fs::rename(&aside, &cache).map_err(|e| format!("cache: {e}"))?;
        } else {
            let _ = std::fs::remove_dir_all(&aside);
        }
        cloned
    };
    // A cache that holds the built-in pin needs no network: there is nothing later to take for this tree.
    let held = builtin && !fresh && {
        let pin = m.commit.clone().unwrap_or_else(|| tag_ref.clone());
        ctx.git.run(&cache, &["cat-file", "-e", "--end-of-options", &format!("{pin}^{{commit}}")], deadline).is_ok()
    };
    if !fresh && !held {
        let fetched = ctx.git.run(
            &cache,
            &[
                "fetch",
                "--quiet",
                "--force",
                "--prune",
                "--prune-tags",
                "--no-recurse-submodules",
                "--",
                "origin",
                "+refs/heads/*:refs/remotes/origin/*",
                "+refs/tags/*:refs/tags/*",
            ],
            deadline,
        );
        if let Err(e) = fetched {
            if e == "git timed out" {
                return Err(e);
            }
            reclone()?;
            fresh = true;
        }
    }

    // D4, D6, D12: resolve `ref` (compatible semver minimum policy when semver, with no commit pin and not built in).
    let compat_mp = !builtin && m.commit.is_none() && zygo_config::layers::parse_semver_tag(&m.git_ref).is_some();
    let (resolved, resolved_tag, is_tag) = if compat_mp {
        match resolve_compatible_marketplace(&ctx.git, &cache, &m.git_ref, deadline) {
            Ok((c, tag)) => (c, tag, true),
            Err(_) => {
                let (c, t) = resolve(&ctx.git, &cache, &m.git_ref, deadline)?;
                (c, m.git_ref.clone(), t)
            }
        }
    } else {
        match (resolve(&ctx.git, &cache, &m.git_ref, deadline), &m.commit) {
            (Ok((c, t)), _) => (c, m.git_ref.clone(), t),
            // The built-in commit pin needs no tag.
            (Err(_), Some(c)) if builtin => (c.clone(), m.git_ref.clone(), false),
            (Err(e), _) => return Err(e),
        }
    };
    let same_record = recorded.filter(|r| r.source == m.source && r.git_ref == m.git_ref);
    // D9, D12: `sync_one_in` (enable) syncs at the recorded pin. No record moves the built-in pin.
    // For a compatible semver minimum policy:
    // - When a strictly higher compatible tag exists (`resolved_tag != m.git_ref`), select it unless the prior
    //   recorded commit appears to have been force-moved (not an older compatible tag and not the resolved commit).
    // - When `resolved_tag == m.git_ref`, keep the recorded commit and report a moved tag if different.
    let upgraded_compat = compat_mp
        && resolved_tag != m.git_ref
        && match same_record {
            None => true,
            Some(r) if r.commit == resolved => false,
            Some(r) => {
                let prev_tags = tags_pointing_at(&ctx.git, &cache, &r.commit, deadline).unwrap_or_default();
                let resolved_ver = zygo_config::layers::parse_semver_tag(&resolved_tag);
                // Only treat as a newer compatible release if the prior commit still carries a strictly
                // lower compatible tag (e.g. v1.1.0 -> v1.2.0). A force-moved tag leaves its old commit
                // untagged and MUST be refused with the moved-tag warning even when fast-forward.
                resolved_ver.as_ref().is_some_and(|rv| {
                    prev_tags.iter().any(|t| zygo_config::layers::parse_semver_tag(t).is_some_and(|pv| pv.major == rv.major && pv < *rv))
                })
            }
        };
    let pin = match (ctx.one, same_record) {
        _ if builtin => m.commit.clone().unwrap_or_else(|| resolved.clone()),
        (Some(_), Some(r)) => r.commit.clone(),
        _ if upgraded_compat => resolved.clone(),
        _ if compat_mp && same_record.is_some() => same_record.unwrap().commit.clone(),
        _ if compat_mp && resolved_tag != m.git_ref => resolved.clone(),
        _ => m.commit.clone().or_else(|| same_record.map(|r| r.commit.clone())).unwrap_or_else(|| resolved.clone()),
    };
    let present = |d| ctx.git.run(&cache, &["cat-file", "-e", "--end-of-options", &format!("{pin}^{{commit}}")], d).is_ok();
    let ensure_pin = || -> Result<(), String> {
        if !present(deadline) {
            let fetched = ctx.git.run(&cache, &["fetch", "--quiet", "--no-recurse-submodules", "--", "origin", &pin], deadline);
            if let Err(e) = fetched
                && e == "git timed out"
            {
                return Err(e);
            }
            if !present(deadline) {
                return Err("pinned commit not found".into());
            }
        }
        Ok(())
    };
    ensure_pin()?;
    if ctx.one.is_none() && is_tag && pin != resolved {
        // No command moves the built-in pin (the rule of 2026-12-27), so its line gives none.
        let then =
            if builtin { "the commit of this zygo release stays in use".into() } else { format!("run zygo marketplace update {} --accept", m.name) };
        report.lines.push(format!("marketplace {}: tag {} moved; {then}", m.name, zygo_core::esc(&resolved_tag)));
    }

    // D9 item 25, D12: unchanged content is skipped, except when a selected external plugin uses a compatible
    // semver minimum policy (it must be checked independently of marketplace commit changes).
    let mine = |e: &&StoredEntry| e.marketplace == m.name;
    let selected: Vec<&PluginId> = ctx.set.iter().filter(|i| i.marketplace == m.name).collect();
    if ctx.one.is_none()
        && same_record.is_some_and(|r| r.commit == pin && r.layer == layer)
        && selected.iter().all(|i| old.plugins.iter().any(|e| mine(&e) && e.plugin == i.plugin && e.commit == pin && store::verify(root, e)))
        && old.plugins.iter().filter(mine).all(|e| selected.iter().any(|i| i.plugin == e.plugin))
        && ctx
            .pins
            .iter()
            .filter(|(i, _)| i.marketplace == m.name)
            .all(|(i, c)| old.plugins.iter().any(|e| mine(&e) && e.plugin == i.plugin && e.origin.as_ref().is_some_and(|o| o.commit == *c)))
        && !has_compatible_external(&cache, &selected)
        && leftovers(root, &m.name, &old, &[]).is_empty()
        && manifest_tmps(root).is_empty()
    {
        report.synced.extend(selected.into_iter().cloned());
        return Ok(Status::Ok);
    }

    let checkout = || -> Result<(), String> {
        ctx.git.checkout_detached(&cache, &pin, deadline)?;
        ctx.git.run(&cache, &["clean", "-ffdxq"], deadline).map(drop)
    };
    // N46 item 1: a pin git cannot check out is marked in the cache, so a later launch does not reclone for it.
    if let Err(e) = checkout() {
        if e == "git timed out" {
            return Err(e);
        }
        if fresh {
            mark_pin(&cache, &pin);
            return Err(e);
        }
        if pin_marked(&cache, &pin) {
            return Err(e);
        }
        reclone()?;
        ensure_pin()?;
        if let Err(e) = checkout() {
            if e != "git timed out" {
                mark_pin(&cache, &pin);
            }
            return Err(e);
        }
    }

    // D8, D10: check the checkout, stage each selected plugin.
    let modes = git_modes_by(ctx.git.command(&cache), deadline);
    let r = check_dir_git(&cache, deadline, modes.clone(), &|p: &Path| ctx.git.command(p));
    let mut status = Status::Ok;
    if r.marketplace.is_none() && r.violations.is_empty() {
        return Err("no .claude-plugin/marketplace.json".into());
    }
    if let Some(v) = r.violations.first() {
        if r.marketplace.is_none() {
            return Err(check_failed(v));
        }
        report.failures.push((m.name.clone(), check_failed(v)));
        status = Status::Partial;
    }
    for s in &r.skipped {
        if selected.iter().any(|i| i.plugin == s.plugin) {
            report.lines.push(format!("plugin {}:{}: skipped, {}", m.name, zygo_core::esc(&s.plugin), zygo_core::esc(&s.reason)));
        }
    }
    let mut staged: Vec<Staged> = vec![];
    let mut failed: BTreeSet<String> = BTreeSet::new();
    let (mut tried, mut stage_errors) = (0, 0);
    let modes = modes.unwrap_or_default();
    for p in r.plugins.iter().filter(|p| selected.iter().any(|i| i.plugin == p.name)) {
        let scope = format!("{}:{}", m.name, p.name);
        let why = if crate::embedded::is_reserved(&m.name, &p.name) {
            Some("plugin name zygo is reserved".to_string())
        } else if let Some(v) = p.violations.first() {
            Some(check_failed(v))
        } else {
            tried += 1;
            let prefix = p
                .dir
                .strip_prefix(&cache)
                .map(|x| x.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
                .unwrap_or_default();
            let pm = modes_under(&modes, &prefix);
            match store::stage(root, &m.name, &p.dir, &p.copied, &pm, deadline) {
                Ok(mut s) => {
                    s.entry.commit = pin.clone();
                    staged.push(s);
                    None
                }
                Err(v) => {
                    stage_errors += 1;
                    Some(check_failed(&v))
                }
            }
        };
        if let Some(why) = why {
            report.failures.push((scope, why));
            failed.insert(p.name.clone());
            status = Status::Partial;
        }
    }
    // PS§6.3 item 6: a selected GitHub object entry with a fault, or a ref git could not check, is a failure; its
    // earlier store copy and record stay (`failed`).
    for s in r.unchecked.iter().filter(|s| selected.iter().any(|i| i.plugin == s.plugin)) {
        report.failures.push((format!("{}:{}", m.name, s.plugin), s.reason.clone()));
        failed.insert(s.plugin.clone());
        status = Status::Partial;
    }
    // PS§6.3: each selected external plugin, with its own bound. A stage of one counts in `tried` and `stage_errors`.
    let mut kept: Vec<StoredEntry> = vec![];
    let versions = entry_versions(&cache);
    for x in r.external.iter().filter(|x| selected.iter().any(|i| i.plugin == x.plugin)) {
        let prior = old.plugins.iter().find(|e| mine(e) && e.plugin == x.plugin);
        let why = match sync_external(ctx, &m.name, x, prior, versions.get(&x.plugin).map(String::as_str), &cache, &pin) {
            Ok(Ext::Kept(e)) => {
                kept.push(e);
                continue;
            }
            Ok(Ext::Staged(s)) => {
                tried += 1;
                staged.push(*s);
                continue;
            }
            Ok(Ext::StageFailed(why)) => {
                tried += 1;
                stage_errors += 1;
                why
            }
            Err(why) => why,
        };
        report.failures.push((format!("{}:{}", m.name, x.plugin), why));
        failed.insert(x.plugin.clone());
        status = Status::Partial;
    }
    if tried > 0 && stage_errors == tried && kept.is_empty() {
        staged.iter().for_each(store::discard);
        return Err("no plugin could be staged".into());
    }

    // Swap, manifest, finish under the exclusive store lock.
    let discard_all = |v: &[Staged]| v.iter().for_each(store::discard);
    let Some(lock) = store::lock_until(root, true, deadline).map_err(|e| e.to_string())? else {
        discard_all(&staged);
        return Err("locked".into());
    };
    let old = store::read_manifest(root).ok().flatten().unwrap_or_default();
    let mine_tmp: Vec<&Path> = staged.iter().map(|s| s.tmp.as_path()).collect();
    for d in leftovers(root, &m.name, &old, &mine_tmp) {
        let _ = std::fs::remove_dir_all(d);
    }
    for f in manifest_tmps(root) {
        let _ = std::fs::remove_file(f);
    }
    let mut new = Manifest { version: 1, marketplaces: old.marketplaces.clone(), plugins: vec![] };
    let record = PinEntry { source: m.source.clone(), git_ref: m.git_ref.clone(), commit: pin.clone(), layer: layer.into() };
    let staged_names: BTreeSet<&str> = staged.iter().map(|s| s.entry.plugin.as_str()).collect();
    match ctx.one {
        Some(_) => {
            // Other entries stay with their record; a new record (none, or another source, ref or commit) drops them.
            let keep_others = same_record.is_some_and(|r| r.commit == pin);
            new.plugins = old.plugins.iter().filter(|e| !mine(e) || (keep_others && !staged_names.contains(e.plugin.as_str()))).cloned().collect();
            if !keep_others {
                new.marketplaces.insert(m.name.clone(), record);
            }
        }
        None => {
            let source_kept = old.marketplaces.get(&m.name).is_some_and(|r| r.source == m.source);
            new.plugins = old
                .plugins
                .iter()
                .filter(|e| !mine(e) || (source_kept && failed.contains(&e.plugin) && !staged_names.contains(e.plugin.as_str())))
                // A failed plugin of the built-in tree keeps no copy from another commit. An external entry keeps its earlier copy
                // (D12), also a copy from the time when the plugin was in the tree.
                .filter(|e| !(builtin && mine(e) && e.commit != pin && r.plugins.iter().any(|p| p.name == e.plugin)))
                .cloned()
                .collect();
            new.marketplaces.insert(m.name.clone(), record);
        }
    }
    new.plugins.retain(|e| !(mine(&e) && kept.iter().any(|k| k.plugin == e.plugin)));
    new.plugins.extend(staged.iter().map(|s| s.entry.clone()));
    new.plugins.extend(kept.iter().cloned());
    let mut swapped: Vec<Swapped> = vec![];
    let undo = |swapped: &[Swapped], rest: &[Staged]| {
        swapped.iter().rev().for_each(store::rollback);
        rest.iter().for_each(store::discard);
    };
    for (i, s) in staged.iter().enumerate() {
        match store::swap_in(root, s) {
            Ok(sw) => swapped.push(sw),
            Err(e) => {
                undo(&swapped, &staged[i..]);
                return Err(format!("swap failed: {e:#}"));
            }
        }
    }
    if let Err(e) = store::write_manifest(root, &new) {
        undo(&swapped, &[]);
        return Err(format!("manifest write failed: {e:#}"));
    }
    store::finish(root, swapped, &old, &new);
    drop(lock);
    let done = staged.iter().map(|s| &s.entry).chain(kept.iter());
    report.synced.extend(done.map(|e| PluginId { marketplace: m.name.clone(), plugin: e.plugin.clone() }));
    Ok(status)
}

/// How one external plugin ended.
enum Ext {
    /// The store entry is current at the pin (no git call); its `commit` is the marketplace pin now.
    Kept(StoredEntry),
    Staged(Box<Staged>),
    /// The stage of the checked tree failed (counted in `stage_errors`).
    StageFailed(String),
}

/// The `version` of each entry of the checked-out `marketplace.json` (the check read the same file).
fn entry_versions(cache: &Path) -> HashMap<String, String> {
    let v: serde_json::Value =
        std::fs::read(cache.join(".claude-plugin/marketplace.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let list = v.get("plugins").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
    list.iter().filter_map(|e| Some((e.get("name")?.as_str()?.to_string(), e.get("version")?.as_str()?.to_string()))).collect()
}

/// D12: whether the cached `marketplace.json` lists any selected external plugin with a semver minimum `ref`
/// and no `sha`, meaning it must be checked independently of marketplace commit changes.
fn has_compatible_external(cache: &Path, selected: &[&PluginId]) -> bool {
    let Some(v) =
        std::fs::read(cache.join(".claude-plugin/marketplace.json")).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
    else {
        return false;
    };
    let Some(list) = v.get("plugins").and_then(serde_json::Value::as_array) else { return false };
    list.iter().any(|e| {
        let Some(name) = e.get("name").and_then(serde_json::Value::as_str) else { return false };
        if !selected.iter().any(|i| i.plugin == name) {
            return false;
        }
        let Some(src) = e.get("source").and_then(serde_json::Value::as_object) else { return false };
        src.get("sha").is_none() && src.get("ref").and_then(serde_json::Value::as_str).and_then(zygo_config::layers::parse_semver_tag).is_some()
    })
}

/// D12: all tag names in `cache`.
pub(crate) fn list_tags(git: &Git, cache: &Path, deadline: Instant) -> Result<Vec<String>, String> {
    let out = git.run(cache, &["for-each-ref", "--format=%(refname:strip=2)", "refs/tags"], deadline)?;
    Ok(out.lines().map(str::to_string).collect())
}

/// D12: tag names pointing directly at `commit`.
fn tags_pointing_at(git: &Git, cache: &Path, commit: &str, deadline: Instant) -> Result<Vec<String>, String> {
    let out = git.run(cache, &["for-each-ref", "--points-at", commit, "--format=%(refname:strip=2)", "refs/tags"], deadline)?;
    Ok(out.lines().map(str::to_string).collect())
}

/// D12: resolves the highest semver tag compatible with minimum policy `min_ref` (same major, including major zero)
/// and returns `(peeled_commit, tag_name)`.
pub(crate) fn resolve_compatible_marketplace(git: &Git, cache: &Path, min_ref: &str, deadline: Instant) -> Result<(String, String), String> {
    let tags = list_tags(git, cache, deadline)?;
    let best = zygo_config::layers::highest_compatible_tag(&tags, min_ref).ok_or_else(|| format!("no compatible semver tag for {min_ref}"))?;
    let (commit, _) = resolve(git, cache, &best, deadline)?;
    Ok((commit, best))
}

/// D12: resolves an external source with a semver minimum `ref` to the highest compatible tag (same major,
/// including major zero) and returns `(peeled_commit, tag_name)`.
pub(crate) fn resolve_external_compatible(git: &Git, cache: &Path, min_ref: &str, deadline: Instant) -> Result<(String, String), String> {
    let tags = list_tags(git, cache, deadline)?;
    let best = zygo_config::layers::highest_compatible_tag(&tags, min_ref).ok_or_else(|| format!("no compatible semver tag for {min_ref}"))?;
    let spec = format!("refs/tags/{best}^{{commit}}");
    let commit = git.run(cache, &["rev-parse", "--verify", "--quiet", "--end-of-options", &spec], deadline)?;
    if !hex40(&commit) {
        return Err("ref is not a tag or a branch".into());
    }
    Ok((commit, best))
}

/// PS§6.2, PS§6.3, D12: the pin of `x` (sha, update pin, record, compatible semver minimum, ref, default branch),
/// then keep the store entry, or fetch into `<mdir>/<m>.src/<p>`, check the root as one plugin and stage it with its
/// `origin`. `mpin` is the marketplace pin.
fn sync_external(
    ctx: &Ctx,
    m: &str,
    x: &ExternalSource,
    prior: Option<&StoredEntry>,
    entry_version: Option<&str>,
    mcache: &Path,
    mpin: &str,
) -> Result<Ext, String> {
    // Refused before any git call: no source of the reserved name is fetched.
    if x.plugin == "zygo" {
        return Err("plugin name zygo is reserved".into());
    }
    let root = &ctx.paths.plugin_store;
    let d = (Instant::now() + ctx.per_marketplace).min(ctx.end);
    let id = PluginId { marketplace: m.to_string(), plugin: x.plugin.clone() };
    let compat_min = if x.sha.is_none() { x.git_ref.as_deref().and_then(zygo_config::layers::parse_semver_tag) } else { None };
    let compat_ext = compat_min.is_some();

    // D12: an automatic marketplace update cannot raise an external plugin's allowed major.
    if let (Some(new_min), Some(old_orig)) = (&compat_min, prior.and_then(|e| e.origin.as_ref()))
        && old_orig.repo == x.repo
        && old_orig.path == x.path
        && let Some(old_ref) = old_orig.git_ref.as_deref()
        && let Some(old_min) = zygo_config::layers::parse_semver_tag(old_ref)
        && new_min.major != old_min.major
    {
        return Err(format!("major version policy change {old_ref} -> {} requires explicit validation", x.git_ref.as_deref().unwrap_or_default()));
    }

    let same = |o: &Origin| o.repo == x.repo && o.path == x.path && o.git_ref == x.git_ref && o.sha == x.sha;
    // D12: an eligible verified copy may be retained when a compatible external fetch fails.
    let eligible_prior = || {
        let min = compat_min.as_ref()?;
        prior
            .filter(|e| {
                e.origin.as_ref().is_some_and(same)
                    && zygo_config::layers::parse_semver_tag(&e.version).is_some_and(|pv| zygo_config::layers::compatible_version(min, &pv))
                    && store::verify(root, e)
            })
            .map(|e| Ext::Kept(StoredEntry { commit: mpin.to_string(), ..e.clone() }))
    };
    // design.md §4.5: a record is good only for the marketplace commit at which it was made.
    // D12: a compatible semver-min external source checks its remote tags independently of marketplace commit changes
    // (unless an explicit update pin was supplied).
    let record = prior.filter(|e| e.commit == mpin).and_then(|e| e.origin.as_ref()).filter(|o| same(o)).map(|o| o.commit.clone());
    let known = if compat_ext {
        ctx.pins.get(&id).cloned().filter(|c| hex40(c))
    } else {
        x.sha.clone().or_else(|| ctx.pins.get(&id).cloned()).or(record).filter(|c| hex40(c))
    };
    let kept = |k: &str| {
        prior
            .filter(|e| {
                let ver_ok = match entry_version {
                    None => true,
                    Some(v) if compat_ext => {
                        matches!(
                            (zygo_config::layers::parse_semver_tag(v), zygo_config::layers::parse_semver_tag(&e.version)),
                            (Some(ev), Some(pv)) if zygo_config::layers::compatible_version(&ev, &pv)
                        )
                    }
                    Some(v) => v == e.version,
                };
                e.origin.as_ref().is_some_and(|o| same(o) && o.commit == k) && ver_ok && store::verify(root, e)
            })
            .map(|e| Ext::Kept(StoredEntry { commit: mpin.to_string(), ..e.clone() }))
    };
    if let Some(k) = &known
        && let Some(e) = kept(k)
    {
        return Ok(e);
    }
    if Instant::now() >= d {
        return eligible_prior().map(Ok).unwrap_or_else(|| Err("git timed out".into()));
    }
    if !valid_name(&x.plugin) {
        return Err("unsafe plugin name".into());
    }
    let url = clone_url(&format!("github:{}", x.repo)).map_err(|e| e.to_string())?;
    let sdir = mcache.with_file_name(format!("{m}.src"));
    std::fs::create_dir_all(&sdir).map_err(|e| format!("cache: {e}"))?;
    let cache = sdir.join(&x.plugin);
    let scope = x.path.as_deref().map_or(Scope::Whole, Scope::Path);
    let fresh = match ensure_cache(ctx, &cache, &url, None, "", scope, d) {
        Ok(f) => f,
        Err(e) => return eligible_prior().map(Ok).unwrap_or(Err(e)),
    };
    rewrite_config(&cache, &url, scope).map_err(|e| format!("cache config: {e}"))?;
    if !fresh && let Err(e) = ctx.git.run(&cache, &FETCH_ALL, d) {
        return eligible_prior().map(Ok).unwrap_or(Err(e));
    }
    let pin = match known {
        Some(p) => {
            let present = || ctx.git.run(&cache, &["cat-file", "-e", "--end-of-options", &format!("{p}^{{commit}}")], d).is_ok();
            if !present() {
                if let Err(e) = ctx.git.run(&cache, &["fetch", "--quiet", "--no-recurse-submodules", "--", "origin", &p], d)
                    && e == "git timed out"
                {
                    return Err(e);
                }
                if !present() {
                    return Err("pinned commit not found".into());
                }
            }
            p
        }
        None if compat_ext => {
            let min_ref = x.git_ref.as_deref().expect("compat_ext implies git_ref");
            let (resolved, best_tag) = match resolve_external_compatible(&ctx.git, &cache, min_ref, d) {
                Ok(pair) => pair,
                Err(_) => {
                    let c = resolve_external(&ctx.git, &cache, Some(min_ref), d)?;
                    (c, min_ref.to_string())
                }
            };
            // Moved-tag guard: if the exact minimum tag moved without a higher compatible tag, keep prior verified copy.
            if best_tag == min_ref
                && let Some(prev) = prior.and_then(|e| e.origin.as_ref()).filter(|o| same(o))
                && prev.commit != resolved
                && prior.is_some_and(|e| store::verify(root, e))
            {
                return Err(format!("marketplace {m}: tag {best_tag} moved; run zygo marketplace update {m} --accept"));
            }
            resolved
        }
        None => resolve_external(&ctx.git, &cache, x.git_ref.as_deref(), d)?,
    };
    // The source did not move: the earlier copy stays, with the marketplace commit of this sync.
    if let Some(e) = kept(&pin) {
        return Ok(e);
    }
    let modes = match &x.path {
        Some(path) => Some(checkout_folder(&ctx.git, &cache, &pin, path, d)?),
        None => {
            ctx.git.checkout_detached(&cache, &pin, d)?;
            ctx.git.run(&cache, &["clean", "-ffdxq"], d)?;
            git_modes_by(ctx.git.command(&cache), d)
        }
    };
    let rep = check_external_at(&cache, x.path.as_deref(), d, modes.clone());
    const MJ: &str = ".claude-plugin/marketplace.json";
    let v = |rule, detail: String| check_failed(&Violation { rule, path: MJ.to_string(), detail });
    // A `path` that holds no plugin.json (a link, not a folder, no manifest) is that fault, not a wrong name.
    if let (Some(_), true, Some(first)) = (&x.path, rep.name.is_empty(), rep.violations.first()) {
        return Err(check_failed(first));
    }
    if rep.name != x.plugin {
        return Err(v(Rule::BadName, format!("plugin entry name {:?} is not plugin.json name {:?}", x.plugin, rep.name)));
    }
    if let Some(ev) = entry_version.and_then(|s| semver::Version::parse(s).ok())
        && let Ok(pv) = semver::Version::parse(&rep.version)
    {
        let ok = if compat_ext { zygo_config::layers::compatible_version(&ev, &pv) } else { pv == ev };
        if !ok {
            return Err(v(
                Rule::VersionMismatch,
                format!("plugin {}: marketplace version {ev} is not plugin.json version {}", x.plugin, rep.version),
            ));
        }
    }
    if let Some(first) = rep.violations.first() {
        return Err(check_failed(first));
    }
    let under = modes_under(&modes.unwrap_or_default(), x.path.as_deref().unwrap_or_default());
    let mut s = match store::stage_by(root, m, &rep.dir, &rep.copied, &under, d, true) {
        Ok(s) => s,
        Err(v) => return Ok(Ext::StageFailed(check_failed(&v))),
    };
    s.entry.commit = mpin.to_string();
    s.entry.origin = Some(Origin { repo: x.repo.clone(), path: x.path.clone(), git_ref: x.git_ref.clone(), sha: x.sha.clone(), commit: pin });
    Ok(Ext::Staged(Box::new(s)))
}

/// `modes` (paths of a checkout) as the paths under the folder `prefix`, relative to it; all of them for an empty `prefix`.
fn modes_under(modes: &HashMap<String, String>, prefix: &str) -> HashMap<String, String> {
    modes
        .iter()
        .filter_map(|(k, v)| {
            let rel = if prefix.is_empty() { Some(k.as_str()) } else { k.strip_prefix(prefix).and_then(|x| x.strip_prefix('/')) };
            rel.map(|r| (r.to_string(), v.clone()))
        })
        .collect()
}

/// What a source cache holds (design.md §4.4): the whole tree, or the folder `Path` only. The folder form is a clone
/// with no file content (`--filter=blob:none`) and a checkout limited to that folder (`core.sparseCheckout`).
#[derive(Clone, Copy)]
pub(crate) enum Scope<'a> {
    Whole,
    Path(&'a str),
}

/// `git ls-tree -r` of `commit` as path → mode (the paths and modes that `git ls-files -s` shows after a checkout of it).
fn tree_modes(git: &Git, cache: &Path, commit: &str, d: Instant) -> Result<HashMap<String, String>, String> {
    let mut c = git.command(cache);
    c.args(["ls-tree", "-r", "-z", commit]);
    let out = run_bounded(c, d).map_err(|e| e.to_string())?;
    Ok(zygo_core::console::decode_console_bytes(&out)
        .split('\0')
        .filter_map(|rec| {
            let (meta, path) = rec.split_once('\t')?;
            Some((path.to_string(), meta.split(' ').next()?.to_string()))
        })
        .collect())
}

/// The cache of a `Scope::Path` source at `commit`: the work tree and the index emptied, then the checkout of `path`.
/// The checkout is made only when the commit holds an entry under `path` (git refuses a sparse checkout that leaves
/// no entry); the check then reports a `path` that is a link or not a folder. The modes are those of the whole commit.
pub(crate) fn checkout_folder(git: &Git, cache: &Path, commit: &str, path: &str, d: Instant) -> Result<HashMap<String, String>, String> {
    let modes = tree_modes(git, cache, commit, d)?;
    empty_tree(cache).map_err(|e| format!("cache: {e}"))?;
    if modes.keys().any(|k| k.strip_prefix(path).is_some_and(|r| r.starts_with('/'))) {
        git.checkout_detached(cache, commit, d)?;
        git.run(cache, &["clean", "-ffdxq"], d)?;
    }
    Ok(modes)
}

/// Each entry of `cache` but `.git` removed (a link is removed, not followed), and the index: no earlier checkout
/// leaves a file outside the folder of this one.
fn empty_tree(cache: &Path) -> std::io::Result<()> {
    for e in std::fs::read_dir(cache)? {
        let e = e?;
        if e.file_name() == ".git" {
            continue;
        }
        if e.file_type()?.is_dir() {
            std::fs::remove_dir_all(e.path())?;
        } else {
            std::fs::remove_file(e.path())?;
        }
    }
    match std::fs::remove_file(cache.join(".git/index")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The fetch of a reused cache: each branch and each tag.
const FETCH_ALL: [&str; 10] = [
    "fetch",
    "--quiet",
    "--force",
    "--prune",
    "--prune-tags",
    "--no-recurse-submodules",
    "--",
    "origin",
    "+refs/heads/*:refs/remotes/origin/*",
    "+refs/tags/*:refs/tags/*",
];

/// PS§6.2 items 3 and 4 in a source clone: the tag `refs/tags/<ref>`, else the branch `<ref>`; with no `ref`, the
/// head of the default branch (after `remote set-head origin --auto`).
pub(crate) fn resolve_external(git: &Git, cache: &Path, git_ref: Option<&str>, d: Instant) -> Result<String, String> {
    let found = |spec: String| match git.run(cache, &["rev-parse", "--verify", "--quiet", "--end-of-options", &spec], d) {
        Ok(c) if hex40(&c) => Ok(Some(c)),
        Err(e) if e == "git timed out" => Err(e),
        _ => Ok(None),
    };
    match git_ref {
        Some(r) => {
            for spec in [format!("refs/tags/{r}^{{commit}}"), format!("refs/remotes/origin/{r}^{{commit}}")] {
                if let Some(c) = found(spec)? {
                    return Ok(c);
                }
            }
            Err("ref is not a tag or a branch".into())
        }
        None => {
            if let Err(e) = git.run(cache, &["remote", "set-head", "origin", "--auto"], d)
                && e == "git timed out"
            {
                return Err(e);
            }
            found("refs/remotes/origin/HEAD^{commit}".into())?.ok_or_else(|| "no default branch".into())
        }
    }
}

/// A git error other than a timeout becomes `why`.
fn timed(e: String, why: &str) -> String {
    if e == "git timed out" {
        e
    } else {
        why.into()
    }
}

/// D4: `refs/tags/<ref>`, else a 7–40 hex commit id; `(commit, is_tag)`. Round 2: a 40-hex `ref` is a commit
/// id only (a tag of that name never moves the pin). N46 item 4: a 7–39 hex `ref` is accepted only as a prefix
/// of a commit's id, never as an abbreviated tag-object id.
pub(crate) fn resolve(git: &Git, cache: &Path, git_ref: &str, deadline: Instant) -> Result<(String, bool), String> {
    let rev = |spec: String| git.run(cache, &["rev-parse", "--verify", "--quiet", "--end-of-options", &spec], deadline);
    if !hex40(git_ref) {
        match rev(format!("refs/tags/{git_ref}^{{commit}}")) {
            Ok(c) if hex40(&c) => return Ok((c, true)),
            Err(e) if e == "git timed out" => return Err(e),
            _ => {}
        }
    }
    if (7..=40).contains(&git_ref.len()) && git_ref.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        match rev(format!("{git_ref}^{{commit}}")) {
            // Round 3 item 5, N46 item 4: the commit's id must start with `ref` (equal, for 40 hex), so a tag
            // object id, whole or abbreviated, that peels to a commit is refused.
            Ok(c) if hex40(&c) && c.starts_with(git_ref) => return Ok((c, false)),
            Err(e) if e == "git timed out" => return Err(e),
            _ => {}
        }
    }
    Err("ref is not a tag or a commit".into())
}

/// D5: `<cache>` is a real directory with a real `.git` directory for `url`, else it is removed and cloned
/// (`--no-checkout --no-local`). A recorded source other than the configured one also removes it. `true` = cloned now.
/// A cache of another kind (`Scope`: a clone with or without file content) is removed and cloned again.
fn ensure_cache(ctx: &Ctx, cache: &Path, url: &str, recorded: Option<&str>, source: &str, scope: Scope, deadline: Instant) -> Result<bool, String> {
    let meta = std::fs::symlink_metadata(cache).ok();
    let dotgit = std::fs::symlink_metadata(cache.join(".git")).ok();
    let usable =
        meta.as_ref().is_some_and(|m| m.is_dir()) && dotgit.as_ref().is_some_and(|m| m.is_dir()) && recorded.is_none_or(|r| r == source) && {
            let kept = parse_config(cache);
            kept.get("url").is_none_or(|u| u == url) && kept.contains_key("filter") == matches!(scope, Scope::Path(_))
        };
    if usable {
        clear_stale(&cache.join(".git"));
        // Round 2 item 5: an empty or corrupt `.git` (git sees no repository there) is cloned again.
        match ctx.git.run(cache, &["rev-parse", "--git-dir"], deadline) {
            Ok(_) => return Ok(false),
            Err(e) if e == "git timed out" => return Err(e),
            Err(_) => {}
        }
    }
    match meta {
        Some(m) if m.is_dir() => {
            if dotgit.is_some_and(|d| !d.is_dir()) {
                let _ = std::fs::remove_file(cache.join(".git"));
            }
            std::fs::remove_dir_all(cache).map_err(|e| format!("cache: {e}"))?;
        }
        Some(_) => std::fs::remove_file(cache).map_err(|e| format!("cache: {e}"))?,
        None => {}
    }
    let name = cache.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mdir = cache.parent().unwrap_or(cache);
    if let Err(e) = ctx.git.run(mdir, &clone_args(scope, url, &name), deadline) {
        let _ = std::fs::remove_dir_all(cache);
        return Err(e);
    }
    Ok(true)
}

/// `git clone` with no checkout and no hard links; for a `Scope::Path` source also with no file content.
pub(crate) fn clone_args<'a>(scope: Scope, url: &'a str, name: &'a str) -> Vec<&'a str> {
    let mut a = vec!["clone", "--no-checkout", "--no-local", "--quiet"];
    if matches!(scope, Scope::Path(_)) {
        a.push("--filter=blob:none");
    }
    a.extend(["--", url, name]);
    a
}

/// Round 3 items 1, 6; N46 item 3: `*.lock` and `*.<ulid>.tmp` files under the cache `.git` that a git killed at
/// its deadline or a crashed sync left. Only zygo writes to the cache, and only under the marketplace lock, which
/// the caller holds. A `*.lock` younger than `PER_MARKETPLACE` (5 s, the longest a git child of a live zygo runs)
/// is kept: a git orphaned by a killed zygo may still hold it. An mtime up to `PER_MARKETPLACE` in the future
/// counts as young; one further ahead is stale, so a clock set back cannot keep a lock for ever. An unreadable
/// mtime also keeps the lock. Symlinks are not followed.
fn clear_stale(dotgit: &Path) {
    let old_lock = |e: &walkdir::DirEntry| match std::fs::symlink_metadata(e.path()).and_then(|m| m.modified()) {
        Ok(t) => match t.elapsed() {
            Ok(age) => age >= PER_MARKETPLACE,
            Err(ahead) => ahead.duration() > PER_MARKETPLACE,
        },
        Err(_) => false,
    };
    for e in walkdir::WalkDir::new(dotgit).into_iter().flatten() {
        if e.file_type().is_dir() {
            continue;
        }
        let Some(n) = e.file_name().to_str() else { continue };
        if tmp_leftover(n) || (n.ends_with(".lock") && old_lock(&e)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// N46 item 1: `<cache>/.git/zygo-bad-pin` holds the pin whose checkout failed on a fresh clone. It is set only
/// for that pin; `clear_stale` leaves it (not `*.lock`, not `*.<ulid>.tmp`), and a recloned cache drops it.
const BAD_PIN: &str = "zygo-bad-pin";

fn pin_marked(cache: &Path, pin: &str) -> bool {
    std::fs::read_to_string(cache.join(".git").join(BAD_PIN)).is_ok_and(|t| t == pin)
}

/// An I/O error is ignored: the next launch just retries.
fn mark_pin(cache: &Path, pin: &str) {
    let _ = replace_file(&cache.join(".git"), BAD_PIN, pin);
}

/// The values D5 keeps from `<cache>/.git/config` (parsed here, not by git), plus the origin `url`.
fn parse_config(cache: &Path) -> HashMap<&'static str, String> {
    let p = cache.join(".git/config");
    let mut out = HashMap::new();
    if !std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) {
        return out;
    }
    let Ok(text) = std::fs::read_to_string(&p) else { return out };
    let mut section = String::new();
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            section = l.trim_matches(|c| c == '[' || c == ']').trim().to_ascii_lowercase();
            continue;
        }
        let Some((k, v)) = l.split_once('=') else { continue };
        let (k, v) = (k.trim().to_ascii_lowercase(), config_value(v));
        let slot = match (section.as_str(), k.as_str()) {
            ("core", "repositoryformatversion") if matches!(v.as_str(), "0" | "1") => "repositoryformatversion",
            ("core", "ignorecase") if matches!(v.as_str(), "true" | "false") => "ignorecase",
            ("core", "precomposeunicode") if matches!(v.as_str(), "true" | "false") => "precomposeunicode",
            ("extensions", "objectformat") if matches!(v.as_str(), "sha1" | "sha256") => "objectformat",
            ("remote \"origin\"", "url") => "url",
            ("remote \"origin\"", "partialclonefilter") if v == PARTIAL_FILTER => "filter",
            _ => continue,
        };
        out.insert(slot, v);
    }
    out
}

/// A git config value as git reads it: quotes removed, `\\`, `\"`, `\n`, `\t`, `\b` unescaped, a `#` or `;` outside
/// quotes starts a comment, unquoted trailing blanks dropped. `rewrite_config` writes a Windows path as `C:\\x`.
fn config_value(raw: &str) -> String {
    let (mut out, mut keep, mut quoted) = (String::new(), 0, false);
    let mut it = raw.trim_start().chars();
    while let Some(c) = it.next() {
        match c {
            '"' => {
                quoted = !quoted;
                keep = out.len();
                continue;
            }
            '\\' => match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('b') => out.push('\u{8}'),
                Some(e) => out.push(e),
                None => {}
            },
            '#' | ';' if !quoted => break,
            c => {
                out.push(c);
                if !quoted && c.is_whitespace() {
                    continue;
                }
            }
        }
        keep = out.len();
    }
    out.truncate(keep);
    out
}

const PARTIAL_FILTER: &str = "blob:none";

/// D5: `<cache>/.git/config` rewritten to fixed text; nothing an earlier process wrote survives. A `Scope::Path` cache
/// keeps what the clone with no file content needs (`partialClone`, `promisor`, the filter) and gets the checkout limit:
/// `core.sparseCheckout` and `info/sparse-checkout` with the one pattern `/<path>/` (no cone mode, so no file of
/// the root and no file of a parent folder is checked out).
pub(crate) fn rewrite_config(cache: &Path, url: &str, scope: Scope) -> anyhow::Result<()> {
    let kept = parse_config(cache);
    let path = matches!(scope, Scope::Path(_));
    let mut t = format!(
        "[core]\n\trepositoryformatversion = {}\n\tfilemode = true\n\tbare = false\n\tlogallrefupdates = false\n",
        if path { "1" } else { kept.get("repositoryformatversion").map_or("0", String::as_str) }
    );
    for k in ["ignorecase", "precomposeunicode"] {
        if let Some(v) = kept.get(k) {
            t.push_str(&format!("\t{k} = {v}\n"));
        }
    }
    if path {
        t.push_str("\tsparseCheckout = true\n");
    }
    if kept.contains_key("objectformat") || path {
        t.push_str("[extensions]\n");
        if let Some(v) = kept.get("objectformat") {
            t.push_str(&format!("\tobjectFormat = {v}\n"));
        }
        if path {
            t.push_str("\tpartialClone = origin\n");
        }
    }
    t.push_str(&format!(
        "[remote \"origin\"]\n\turl = \"{}\"\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n",
        url.replace('\\', "\\\\").replace('"', "\\\"")
    ));
    if path {
        t.push_str(&format!("\tpromisor = true\n\tpartialclonefilter = {PARTIAL_FILTER}\n"));
    }
    let dir = cache.join(".git");
    replace_file(&dir, "config", &t)?;
    // Round 2 item 6: `info/attributes` outranks every `.gitattributes` and `core.attributesFile`, so no path
    // selects a filter (smudge/process), diff (textconv) or merge driver, whoever defines one (global config too).
    // Round 3 item 3: `-text` (so no `eol` or `crlf` conversion), `-ident`, `-working-tree-encoding`: the
    // checkout bytes are the blob bytes.
    let info = dir.join("info");
    if std::fs::symlink_metadata(&info).is_ok_and(|m| !m.is_dir()) {
        std::fs::remove_file(&info)?;
    }
    std::fs::create_dir_all(&info)?;
    match scope {
        Scope::Path(p) => replace_file(&info, "sparse-checkout", &sparse_pattern(p))?,
        Scope::Whole => match std::fs::remove_file(info.join("sparse-checkout")) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        },
    }
    replace_file(&info, "attributes", "* -filter -diff -merge -text -ident -working-tree-encoding\n")
}

/// The sparse-checkout line of the folder `path`: `/<path>/`, with each character that a pattern reads as more than
/// itself (`*`, `?`, `[`, `\`, `!`, `#`, a blank) escaped.
fn sparse_pattern(path: &str) -> String {
    let mut s = String::from("/");
    for c in path.chars() {
        if matches!(c, '*' | '?' | '[' | '\\' | '!' | '#' | ' ') {
            s.push('\\');
        }
        s.push(c);
    }
    s.push_str("/\n");
    s
}

/// `dir/name` replaced by `text` (temp file plus rename: a symlink at `name` is replaced, not followed).
fn replace_file(dir: &Path, name: &str, text: &str) -> anyhow::Result<()> {
    let tmp = dir.join(format!("{name}.{}.tmp", zygo_core::ids::ulid()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, dir.join(name)).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::config_value;

    #[test]
    fn config_values_read_as_git_reads_them() {
        assert_eq!(config_value(r#""C:\\Users\\a b\\mk""#), r"C:\Users\a b\mk"); // what rewrite_config writes
        assert_eq!(config_value(r"C:\\Users\\mk"), r"C:\Users\mk");
        assert_eq!(config_value("https://x/y.git"), "https://x/y.git");
        assert_eq!(config_value(r#""a \"q\" \t\n\b""#), "a \"q\" \t\n\u{8}");
        assert_eq!(config_value(r#" "keep  "  ; comment"#), "keep  ");
        assert_eq!(config_value("x # comment"), "x");
        assert_eq!(config_value(r#""a # b""#), "a # b");
        assert_eq!(config_value("a   b  "), "a   b");
        assert_eq!(config_value(""), "");
    }
}
