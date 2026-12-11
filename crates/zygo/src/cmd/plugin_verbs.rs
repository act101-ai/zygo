//! The CLI seams of the plugin host (plugin host design PH§6.3 rows "CLI verb", "Doctor check", "Config check";
//! PH§6.5): `zygo <verb>` runs a plugin verb, `zygo help` lists the plugin verbs, `zygo doctor` and `zygo config
//! check` run the plugin checks.
//!
//! The plugins of a process: in a session, the active set of its `plugins.json` (PH§6.8); outside a session, the
//! selection of the user config (PH§6.9), checked and precompiled as a launch does, loaded from a scratch session
//! directory that is removed at the end.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use zygo_config::layers::seg;
use zygo_config::{LoadContext, Merged, Severity, Violation};
use zygo_core::module::order;
use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_core::session_dir::SessionDir;
use zygo_core::{esc, esc_lines};
use zygo_plugin_host::session::{Session, SessionOpts};
use zygo_plugin_host::{Call, CheckResult, Contribution, Form, GitBuilder, Outcome, Point, Reply};

use super::verbs::{VerbCtx, VERBS};
use super::{print_err, write_out};

/// The bound of the store lock and the precompile of the selection outside a session.
const SELECT_BOUND: Duration = Duration::from_secs(5);

/// True in the hidden sync child (`zygo mail sync --ws-id <id> --background`), which prints nothing on any path (mail
/// sync design S§8.1): the host lines of the plugin set and its setup errors are not printed.
static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// One stderr line about the plugin set (a host line or a setup error); none in the sync child.
fn host_err(line: &str) {
    if !QUIET.load(std::sync::atomic::Ordering::Relaxed) {
        print_err(line);
    }
}

/// The loaded plugins of this process.
pub struct Plugins {
    session: Session,
    /// The scratch session directory outside a session; removed on drop.
    scratch: Option<Scratch>,
}

/// The scratch session directory of the plugins of a process outside a session; removed on drop.
pub struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Plugins {
    /// The session of the plugins and the scratch directory it reads, which must live as long as the session.
    pub fn into_parts(self) -> (Session, Option<Scratch>) {
        (self.session, self.scratch)
    }

    /// The contributions to `point`, without those of a plugin whose toggle was off at launch (D21).
    pub fn contributions(&self, point: Point) -> Vec<Contribution> {
        let toggles = &self.session.active().toggles;
        self.session.contributions(point, &|k| toggles.iter().any(|t| t == k))
    }

    /// Whether the plugin `name` is loaded as its first-party identity (`Session::is_first_party`).
    pub fn is_first_party(&self, name: &str) -> bool {
        self.session.is_first_party(name)
    }

    /// `<marketplace>:<name>` of the plugin of `c`.
    pub fn label(&self, c: &Contribution) -> String {
        self.session.active().plugins.iter().find(|p| p.name == c.plugin).map(|p| p.label()).unwrap_or_else(|| c.plugin.clone())
    }

    pub fn call(&mut self, c: &Contribution, call: Call) -> Outcome {
        self.session.call(c, call)
    }

    /// [`Plugins::call`] in the form `form` (a verb in CLI mode has no time limit, D43).
    pub fn call_as(&mut self, c: &Contribution, call: Call, form: Form) -> Outcome {
        self.session.call_as(c, call, form)
    }
}

fn git_builder() -> GitBuilder {
    zygo_plugin_host::hardened_git()
}

/// The plugins of this process; `None` when there is none. In the session `session_dir`, its active set; outside a
/// session, the selection of `merged` (PH-7 `plugin_host::select`). Each line of a plugin that is not loaded goes to
/// stderr.
pub fn open(paths: &Paths, session_dir: Option<&SessionDir>, merged: &dyn Fn() -> Option<Merged>) -> Option<Plugins> {
    open_with(paths, session_dir, merged, SessionOpts::default())
}

/// [`open`] with the session options `opts` (the CLI mode and the seams of D42 and D49; PH-21).
pub fn open_with(paths: &Paths, session_dir: Option<&SessionDir>, merged: &dyn Fn() -> Option<Merged>, opts: SessionOpts) -> Option<Plugins> {
    if let Some(sd) = session_dir {
        if ActiveSet::load(sd).is_none_or(|s| s.plugins.is_empty()) {
            return None;
        }
        let opts = SessionOpts { idle: opts.idle.or_else(|| Some(zygo_mcp::idle::core_idle(paths.sessions_dir.clone()))), ..opts };
        let session = Session::open_with(sd, paths, git_builder(), opts);
        print_lines(session.lines());
        return Some(Plugins { session, scratch: None });
    }
    let (m, sel) = match merged() {
        Some(m) => {
            let profile = zygo_config::profile::select(&m, None);
            let sel = zygo_plugins::select::selection(&m, profile.as_ref());
            (m, sel)
        }
        None => first_party_fallback(paths)?,
    };
    // No selected plugin with a zygo part in the store: no store lock, no engine.
    let state = zygo_plugins::store::state(&paths.plugin_store);
    let any = state.plugins.iter().any(|p| {
        sel.selected.iter().any(|id| id.marketplace == p.entry.marketplace && id.plugin == p.entry.plugin)
            && p.dir.join("zygo").join("plugin.toml").is_file()
    });
    if !any {
        return None;
    }
    // The scratch folder holds the copy of the plugin set (PH§6.2); it goes with the folder.
    let scratch = scratch_dir(paths)?;
    let sd = SessionDir::new(scratch.clone());
    let (set, lines, _) = zygo_launch::plugin_host::select(paths, &m, &sel, &[], Instant::now() + SELECT_BOUND, &sd);
    print_lines(&lines);
    if set.plugins.is_empty() {
        let _ = std::fs::remove_dir_all(&scratch);
        return None;
    }
    if let Err(e) = set.save(&sd) {
        host_err(&format!("zygo: cannot write the plugin set: {}; zygo plugins off\n", esc(&format!("{e:#}"))));
        let _ = std::fs::remove_dir_all(&scratch);
        return None;
    }
    // D5: the scratch folder goes at the end, so the host lines go to a file that stays.
    let log_file = scratch.parent().map(|p| p.join(VERBS_LOG))?;
    let session = Session::open_with(
        &sd,
        paths,
        git_builder(),
        SessionOpts { log_file: Some(log_file), idle: opts.idle.or_else(|| Some(zygo_mcp::idle::core_idle(paths.sessions_dir.clone()))), ..opts },
    );
    print_lines(session.lines());
    Some(Plugins { session, scratch: Some(Scratch(scratch)) })
}

/// PH-21: the selection outside a session when the config does not load. The config's marketplaces and toggles are
/// not known, so the built-in config stands for it, and the selection is the first-party default set in the store:
/// each store copy of a plugin of `DEFAULT_SET` whose identity is first-party (`zygo_plugin_host::first_party`: the
/// marketplace `act101` and the pre-approved digest), pre-approved by the binary. Today's core verbs of those plugins
/// (`zygo mail ls`) then still run. `None` when the built-in config does not load.
fn first_party_fallback(paths: &Paths) -> Option<(Merged, zygo_plugins::select::Selection)> {
    let builtin = Paths { config_file: paths.config_file.with_file_name(".zygo-no-user-config"), ..paths.clone() };
    let m = zygo_config::load(&LoadContext { paths: builtin, repo: None, team: None }).ok()?;
    let mut sel = zygo_plugins::select::Selection { pre_approved: zygo_plugins::builtin::approved(), ..Default::default() };
    for p in zygo_plugins::store::state(&paths.plugin_store).plugins {
        let e = &p.entry;
        let first = e.digest.as_deref().is_some_and(|d| zygo_plugin_host::first_party::is_first_party(&e.marketplace, &e.plugin, d));
        if first && zygo_plugin_host::DEFAULT_SET.contains(&e.plugin.as_str()) {
            sel.sources.insert(e.marketplace.clone(), p.source.clone());
            sel.selected.insert(zygo_plugins::select::PluginId { marketplace: e.marketplace.clone(), plugin: e.plugin.clone() });
        }
    }
    Some((m, sel))
}

fn print_lines(lines: &[String]) {
    for l in lines {
        host_err(&format!("{l}\n"));
    }
}

/// The log of the host lines of the plugins outside a session, in `<cache_dir>/plugin-calls/`.
const VERBS_LOG: &str = "verbs.log";

/// A new folder `<cache_dir>/plugin-calls/<pid>-<nanos>`, mode 0700; `None` with one stderr line when it cannot be
/// made. The folder must not exist before.
fn scratch_dir(paths: &Paths) -> Option<PathBuf> {
    let parent = paths.cache_dir.join("plugin-calls");
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = parent.join(format!("{}-{nanos}", std::process::id()));
    let made = std::fs::create_dir_all(&parent).and_then(|()| {
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(&dir)
    });
    match made {
        Ok(()) => Some(dir),
        Err(e) => {
            host_err(&format!("zygo: cannot make the plugin folder: {}; zygo plugins off\n", esc(&e.to_string())));
            None
        }
    }
}

/// The local config of a verb outside a session: built-in, user and repository layers; no team layer (no network).
pub(crate) fn local_merged(paths: &Paths) -> Option<Merged> {
    zygo_config::load(&LoadContext { paths: paths.clone(), repo: super::status::repo_top(), team: None }).ok()
}

/// `zygo <name> <args>` for a verb that no core verb has (PH§6.3 "CLI verb"): the plugin's stdout and stderr and its
/// exit code; a fault is one stderr line that names the plugin and exit code 1 (PH§6.5). The plugin runs in CLI mode
/// with zygo's stdin, stdout and stderr and no call deadline (D42, D43). `None` when no plugin of this process
/// contributes the verb and no plugin of the default set declares it; with the plugin of the default set that declares
/// it not loaded, the line that names it and exit code 1 (PH-21).
pub fn run_code(name: &str, args: &[String], tty: bool) -> Option<i32> {
    let child = super::is_sync_child(name, args);
    QUIET.store(child, std::sync::atomic::Ordering::Relaxed);
    let paths = Paths::from_env();
    let opts = SessionOpts { cli: true, ..Default::default() };
    let owner = zygo_core::module::first_party_verb_owner(name).map(str::to_string).or_else(|| default_set_owner(&paths, name));
    let found = verb_of(&paths, name, owner.as_deref(), &opts);
    let Some((mut plugins, c)) = found else {
        let owner = owner?;
        if !child {
            print_err(&format!("zygo {}: the plugin {} is not loaded; zygo plugins shows the plugins of the default set\n", esc(name), esc(&owner)));
        }
        return Some(1);
    };
    let outcome = match test_fault(name) {
        Some(o) => o,
        None => plugins.call_as(&c, Call::Verb { args: args.to_vec(), tty }, Form::Cli),
    };
    match outcome {
        Outcome::Contributed(Reply::Verb(o)) => {
            if child {
                return Some(o.code);
            }
            let wrote = write_out(&esc_lines(&o.stdout));
            print_err(&esc_lines(&o.stderr));
            if let Err(e) = wrote {
                print_err(&format!("zygo {}: cannot write: {}\n", esc(name), esc(&e.to_string())));
                return Some(1);
            }
            Some(o.code)
        }
        Outcome::Contributed(_) if child => Some(101),
        Outcome::Contributed(_) => {
            print_err(&format!("zygo {}: plugin {}: not a verb reply\n", esc(name), esc(&plugins.label(&c))));
            Some(1)
        }
        Outcome::Absent(_) if child => Some(101),
        Outcome::Absent(kind) => {
            print_err(&format!("zygo {}: plugin {}: verb fault ({}); no result\n", esc(name), esc(&plugins.label(&c)), kind.as_str()));
            Some(1)
        }
    }
}

/// The test seam (feature `test-hooks` only): with `ZYGO_TEST_FAULT_VERB` set to the verb `name`, the call is not made
/// and its outcome is a trap fault.
#[cfg(feature = "test-hooks")]
fn test_fault(name: &str) -> Option<Outcome> {
    (std::env::var("ZYGO_TEST_FAULT_VERB").as_deref() == Ok(name)).then_some(Outcome::Absent(zygo_plugin_host::FaultKind::Trap))
}

#[cfg(not(feature = "test-hooks"))]
fn test_fault(_name: &str) -> Option<Outcome> {
    None
}

/// The plugins that give the verb `name` and its contribution. With `owner` (the default-set plugin that declares the
/// verb), only that plugin as its first-party identity gives it, whatever its toggle (HC§6.3; D64), never a plugin of
/// that name from another source; the plugins of the session's set come first, then those of the user config (a
/// launch before PH-21 has no such plugin in its set). With no owner, the first plugin that contributes the verb.
fn verb_of(paths: &Paths, name: &str, owner: Option<&str>, opts: &SessionOpts) -> Option<(Plugins, Contribution)> {
    let from_env = SessionDir::from_env();
    let mut tries = vec![from_env.as_ref()];
    if owner.is_some() && from_env.is_some() {
        tries.push(None);
    }
    tries.into_iter().find_map(|sd| {
        let plugins = open_with(paths, sd, &|| local_merged(paths), opts.clone())?;
        let c = match owner {
            Some(o) => plugins.session.first_party_contribution(Point::Verb, o, name),
            None => plugins.contributions(Point::Verb).into_iter().find(|c| c.name == name),
        }?;
        Some((plugins, c))
    })
}

/// The plugin of the default set whose manifest in the plugin store declares the verb `name` (`zygo_verbs`), if any:
/// the plugin that gives the verb when it is loaded. A copy in the store whose identity is not first-party does not
/// count (D64).
fn default_set_owner(paths: &Paths, name: &str) -> Option<String> {
    zygo_plugins::store::state(&paths.plugin_store).plugins.into_iter().find_map(|p| {
        let e = &p.entry;
        let first = e.digest.as_deref().is_some_and(|d| zygo_plugin_host::first_party::is_first_party(&e.marketplace, &e.plugin, d));
        let manifest = std::fs::read_to_string(p.dir.join("zygo").join("plugin.toml")).ok()?;
        let verbs = manifest.parse::<toml::Table>().ok()?.get("contributes")?.get("verbs")?.as_array()?.iter().any(|v| v.as_str() == Some(name));
        (first && verbs && zygo_plugin_host::DEFAULT_SET.contains(&e.plugin.as_str())).then(|| e.plugin.clone())
    })
}

/// [`run_code`] as a process exit code (the code's low byte).
pub fn run(name: &str, args: &[String], tty: bool) -> Option<std::process::ExitCode> {
    run_code(name, args, tty).map(|c| std::process::ExitCode::from(c as u8))
}

/// Manifest-only lookup of plugin verbs (`(verb, plugin label)`), avoiding Wasmtime instantiation and Cranelift
/// compilation during `zygo help`.
fn manifest_verbs(ctx: &VerbCtx) -> Vec<(String, String)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    let mut collect_from = |dir: &std::path::Path, label: &str, toggle_on: &dyn Fn(&str) -> bool| {
        let Ok(text) = std::fs::read_to_string(dir.join("zygo").join("plugin.toml")) else { return };
        let Ok(tbl) = text.parse::<toml::Table>() else { return };
        if let Some(t) = tbl.get("toggle").and_then(toml::Value::as_str)
            && !toggle_on(t)
        {
            return;
        }
        let Some(verbs) = tbl.get("contributes").and_then(|c| c.get("verbs")).and_then(toml::Value::as_array) else { return };
        for v in verbs {
            let Some(name) = v.as_str() else { continue };
            if !VERBS.iter().any(|v| v.spec.name == name) && seen.insert(name.to_string()) {
                out.push((name.to_string(), label.to_string()));
            }
        }
    };
    if let Some(sd) = ctx.session_dir.as_ref() {
        let Some(active) = ActiveSet::load(sd) else { return out };
        for p in &active.plugins {
            let label = p.label();
            collect_from(&p.store_dir, &label, &|t| active.toggles.iter().any(|x| x == t));
        }
        return out;
    }
    let Some((m, sel)) = local_merged(&ctx.paths)
        .map(|m| {
            let profile = zygo_config::profile::select(&m, None);
            let sel = zygo_plugins::select::selection(&m, profile.as_ref());
            (m, sel)
        })
        .or_else(|| first_party_fallback(&ctx.paths))
    else {
        return out;
    };
    for p in zygo_plugins::store::state(&ctx.paths.plugin_store).plugins {
        let selected = sel.selected.iter().any(|id| id.marketplace == p.entry.marketplace && id.plugin == p.entry.plugin);
        if !selected {
            continue;
        }
        let approved = !matches!(zygo_plugins::snapshot::approval_of(&ctx.paths, &sel, &p.entry), zygo_plugins::snapshot::Approval::None);
        if !approved {
            continue;
        }
        let label = format!("{}:{}", p.entry.marketplace, p.entry.plugin);
        collect_from(&p.dir, &label, &|t| m.config.features.toggle(t) == Some(true));
    }
    out
}

/// The verb lines of `zygo help` (PH§6.3 order rule): `core` and `plugin` as `(verb, line)`, each verb at its place in
/// `order::VERBS`; a verb outside that list after them, core first, each group in its given order.
pub fn merge_verb_lines(core: &[(String, String)], plugin: &[(String, String)]) -> Vec<String> {
    let rank = |n: &str| order::VERBS.iter().position(|v| *v == n).unwrap_or(usize::MAX);
    let mut all: Vec<(usize, u8, &String)> = core.iter().map(|(n, l)| (rank(n), 0, l)).chain(plugin.iter().map(|(n, l)| (rank(n), 1, l))).collect();
    // A stable sort: the given order holds inside one rank and one group.
    all.sort_by_key(|(r, g, _)| (*r, *g));
    all.into_iter().map(|(_, _, l)| l.clone()).collect()
}

/// `zygo help [<verb>]` with the plugin verbs (PH§6.3 "CLI verb"): `core` gives the text of the core verbs
/// (`help::run`). The slash form lists the core verbs only: a plugin verb has no slash command.
pub fn help(ctx: &VerbCtx, args: &[String], core: &dyn Fn() -> anyhow::Result<String>) -> anyhow::Result<String> {
    if ctx.slash {
        return core();
    }
    let verbs = manifest_verbs(ctx);
    if let Some(name) = args.first()
        && let Some((_, label)) = verbs.iter().find(|(n, _)| n == name)
    {
        return Ok(format!("{}\nplugin verb of {}", esc(name), esc(label)));
    }
    let lines: Vec<(String, String)> = verbs.iter().map(|(n, label)| (n.clone(), format!("{} — plugin verb of {}", esc(n), esc(label)))).collect();
    let text = core()?;
    if !args.is_empty() || lines.is_empty() {
        return Ok(text);
    }
    // `help::run` gives a header, then one line for each row of `VERBS`, in that order.
    let mut all: Vec<&str> = text.lines().collect();
    if all.len() != VERBS.len() + 1 {
        all.extend(lines.iter().map(|(_, l)| l.as_str()));
        return Ok(all.join("\n"));
    }
    let core: Vec<(String, String)> = VERBS.iter().zip(&all[1..]).map(|(v, l)| (v.spec.name.to_string(), l.to_string())).collect();
    let mut out = vec![all[0].to_string()];
    out.extend(merge_verb_lines(&core, &lines));
    Ok(out.join("\n"))
}

/// The line of one doctor check result: `<name>: <text>`, `<name>: warn: <text>` or `<name>: fail: <text>`. A text
/// that starts with a line feed is the check's own lines (PH-23, the checks of `zygo-workspace` keep the lines of the
/// core): each line after it, escaped, with no name; `None` when there is none.
fn check_line(name: &str, r: &CheckResult) -> Option<String> {
    let text = match r {
        CheckResult::Ok(t) | CheckResult::Warn(t) | CheckResult::Fail(t) => t,
    };
    if let Some(raw) = text.strip_prefix('\n') {
        return (!raw.is_empty()).then(|| raw.split('\n').map(esc).collect::<Vec<_>>().join("\n"));
    }
    Some(match r {
        CheckResult::Ok(t) => format!("{}: {}", esc(name), esc(t)),
        CheckResult::Warn(t) => format!("{}: warn: {}", esc(name), esc(t)),
        CheckResult::Fail(t) => format!("{}: fail: {}", esc(name), esc(t)),
    })
}

/// The doctor checks of the plugins (PH§6.3 "Doctor check"), each `(name, line)` in contribution order. A check that
/// faults gives no line (PH§6.5).
pub fn doctor_lines(paths: &Paths, session_dir: Option<&SessionDir>, merged: &Merged) -> Vec<(String, String)> {
    let Some(mut plugins) = open(paths, session_dir, &|| Some(merged.clone())) else { return Vec::new() };
    let mut out = Vec::new();
    for c in plugins.contributions(Point::Doctor) {
        if let Outcome::Contributed(Reply::Doctor(r)) = plugins.call(&c, Call::Doctor)
            && let Some(line) = check_line(&c.name, &r)
        {
            out.push((c.name.clone(), line));
        }
    }
    out
}

/// One error of a plugin config check: the raw form `\n<error|warning>\t<path>\t<message>`, else an error of `path`.
fn violation(path: &str, message: String) -> Violation {
    if let Some(raw) = message.strip_prefix('\n') {
        let mut parts = raw.splitn(3, '\t');
        if let (Some(sev), Some(at), Some(text)) = (parts.next(), parts.next(), parts.next()) {
            let severity = match sev {
                "warning" => Some(Severity::Warning),
                "error" => Some(Severity::Error),
                _ => None,
            };
            if let Some(severity) = severity {
                return Violation { severity, path: at.to_string(), message: text.to_string() };
            }
        }
    }
    Violation { severity: Severity::Error, path: path.to_string(), message }
}

/// The config checks of the plugins (PH§6.3 "Config check"), each `(contribution name, violation)`: each check gets
/// its plugin's `[plugin.<name>]` table of `merged` as TOML text, and each error is an error of the path
/// `plugin.<name>`. An error text that starts with a line feed is `\n<error|warning>\t<path>\t<message>`: a violation
/// of a core config path (PH-23, the checks of `zygo-workspace` keep the paths of the core). A check that faults gives
/// no error (PH§6.5). The `core-config` sections of the call are those of `merged`, and `repository` is the
/// workspace-files read of the caller (`core-config.workspace-files`, PH-23).
pub fn config_violations(
    paths: &Paths,
    session_dir: Option<&SessionDir>,
    merged: &Merged,
    repository: Option<zygo_plugin_host::RepositoryLoadout>,
) -> Vec<(String, Violation)> {
    let value = config_value(&merged.config);
    let core_config: zygo_plugin_host::CoreConfig =
        Arc::new(move |name: &str, _| value.as_ref().map_err(Clone::clone).and_then(|v| zygo_plugin_host::session::section_of(v, name)));
    let opts =
        SessionOpts { core_config: Some(core_config), repository_loadout: repository, repo: super::status::repo_top(), ..SessionOpts::default() };
    let Some(mut plugins) = open_with(paths, session_dir, &|| Some(merged.clone()), opts) else { return Vec::new() };
    let mut out = Vec::new();
    for c in plugins.contributions(Point::Config) {
        let config = merged.config.plugin.get(&c.plugin).and_then(|t| toml::to_string(t).ok()).unwrap_or_default();
        if let Outcome::Contributed(Reply::ConfigErrors(errors)) = plugins.call(&c, Call::Config { config }) {
            let path = format!("plugin.{}", seg(&c.plugin));
            out.extend(errors.into_iter().map(|message| (c.name.clone(), violation(&path, message))));
        }
    }
    out
}

/// The merged config as the `core-config` sections of a config check give it: the config schema's value, with
/// `passthrough = true` in each loadout pane that holds the removed key (the schema keeps it only so that the check
/// refuses it, and never writes it back).
fn config_value(cfg: &zygo_config::Config) -> Result<toml::Value, String> {
    let mut value = toml::Value::try_from(cfg).map_err(|e| e.to_string())?;
    for (name, l) in &cfg.loadout {
        for (wi, w) in l.window.iter().enumerate() {
            for (pi, p) in w.pane.iter().enumerate() {
                if p.old_passthrough.is_none() {
                    continue;
                }
                let pane = value
                    .get_mut("loadout")
                    .and_then(|t| t.get_mut(name))
                    .and_then(|t| t.get_mut("window"))
                    .and_then(|t| t.get_mut(wi))
                    .and_then(|t| t.get_mut("pane"))
                    .and_then(|t| t.get_mut(pi))
                    .and_then(toml::Value::as_table_mut);
                if let Some(pane) = pane {
                    pane.insert("passthrough".into(), toml::Value::Boolean(true));
                }
            }
        }
    }
    Ok(value)
}
