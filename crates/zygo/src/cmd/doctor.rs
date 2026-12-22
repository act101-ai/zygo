use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use semver::Version;
use zygo_config::keys::{default_store, error_kind, resolve_with, SecretStore};
use zygo_config::repo_def::{
    policy_in_force, read_default_policy, repository_loadout, short, DefaultPolicy, GitRunner, InForce, SystemGit, Use, REPOSITORY_LOADOUT,
};
use zygo_config::style_name::StyleName;
use zygo_config::{load, KeyRef, Layer, LoadContext, LoadoutPane, Merged, BUILTIN_LOADOUT};
use zygo_core::exit::ExitCode;
use zygo_core::module::{gate_of, order, Contribution, HostCtx, Toggles};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::statusline::{Fault, Settings};
use zygo_core::Agent;
use zygo_core::ClientSpec;
use zygo_hooks::statusline::render::{glyphs, icon_set_with, ColorMode, IconSet, RenderEnv};
use zygo_hooks::statusline::{plugin_segments, preview, StatusPayload};
use zygo_launch::client::delivered_runtime;
use zygo_plugins::check::esc;
use zygo_plugins::select::{selection, PluginId, Selection, StyleRequest, DEFAULT_STYLE_PLUGIN};
use zygo_plugins::snapshot::{approval_of, missing_commands, Approval};
use zygo_plugins::store::{state, ManifestState, StoreState};
use zygo_plugins::style;
use zygo_work::policy::Policy;
use zygo_workspace::identity::workspace_id;
use zygo_workspace::loadout::builtin_solo;
use zygo_workspace::mux::{self, Multiplexer, MuxError, MIN_VERSION};
use zygo_workspace::pool;
use zygo_workspace::up::{find_checkout, GIT_BOUND};

use super::status::repo_top;
use super::verbs::VerbCtx;
use super::{print_err, print_out};

/// What running `<program> --version` gave.
#[derive(Debug, Clone, PartialEq)]
pub enum Probe {
    NotFound,
    Failed,
    Output(String),
}

pub struct Env<'a> {
    pub paths: &'a Paths,
    pub repo: Option<&'a Path>,
    pub search_path: Option<OsString>,
    pub claude_config_dir: Option<PathBuf>,
    pub secrets: &'a dyn SecretStore,
    pub env: &'a dyn Fn(&str) -> Option<OsString>,
    pub probe: &'a dyn Fn(&str) -> Probe,
    pub server: Option<String>,
    /// The version of the first `tmux` in the absolute entries of `PATH` (W§12, AU7; D2, D9); `Err(Spawn)` of kind
    /// `NotFound` when there is none.
    pub tmux: Result<(u32, u32), MuxError>,
    /// The standard output of doctor is a terminal: else the status line preview has no color (SL§6.5).
    pub tty: bool,
}

/// The `act_lite` version of the compiled language list, without the leading `v` (§10.5).
pub fn compiled_act_lite_version() -> String {
    let v: serde_json::Value =
        serde_json::from_str(include_str!("../../../../fixtures/act-lite/languages.json")).expect("the act-lite fixture is JSON");
    v["act_lite"].as_str().unwrap_or_default().trim_start_matches('v').to_string()
}

/// The first token of the first output line that is a semver version (after a leading `v`); never other probe text.
fn parsed_version(p: &Probe) -> Option<Version> {
    let Probe::Output(text) = p else { return None };
    text.lines().next()?.split_whitespace().find_map(|t| Version::parse(t.trim_start_matches('v')).ok())
}

/// The most a probe may take (§10.5 gives it for act-lite; the agents use the same bound).
const PROBE_BOUND: Duration = Duration::from_secs(2);
/// The most probe output read.
const PROBE_CAP: usize = 4096;

/// The absolute entries of `search_path`, rejoined; a relative or empty entry would resolve inside the current directory.
pub fn absolute_entries(search_path: Option<&OsStr>) -> Option<OsString> {
    let v: Vec<PathBuf> = std::env::split_paths(search_path?).filter(|p| p.is_absolute()).collect();
    if v.is_empty() {
        None
    } else {
        std::env::join_paths(v).ok()
    }
}

/// Kills the child (on unix its whole process group, so no program it started survives) and reaps it; the exit status
/// of a child that had already exited is kept.
fn kill_and_reap(child: &mut Child) -> Option<std::process::ExitStatus> {
    #[cfg(unix)]
    if let Ok(pid) = i32::try_from(child.id()) {
        // SAFETY: `kill` takes plain integers; the child leads its own group (`process_group(0)`) and is not reaped yet
        // (`has_exited` uses `WNOWAIT`), so the group id cannot name another process.
        unsafe { libc::kill(-pid, libc::SIGKILL) };
    }
    let _ = child.kill();
    child.wait().ok()
}

/// Whether the child has exited. On unix it is not reaped (`WNOWAIT`): the zombie keeps its pid, and so its process
/// group id, reserved until `kill_and_reap` has signalled the group.
#[cfg(unix)]
fn has_exited(child: &mut Child) -> std::io::Result<bool> {
    let pid = libc::id_t::from(child.id());
    loop {
        // SAFETY: `info` is a zeroed `siginfo_t` that `waitid` may fill; the other arguments are plain integers.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let r = unsafe { libc::waitid(libc::P_PID, pid, &mut info, libc::WEXITED | libc::WNOHANG | libc::WNOWAIT) };
        if r == 0 {
            // With `WNOHANG` and no state change the zeroed `info` stays zero.
            return Ok(info.si_signo == libc::SIGCHLD);
        }
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

#[cfg(not(unix))]
fn has_exited(child: &mut Child) -> std::io::Result<bool> {
    child.try_wait().map(|s| s.is_some())
}

/// The first non-blank line of `r`, trimmed, or the first `PROBE_CAP` bytes when no such line ends before them.
fn first_line(r: &mut impl Read) -> Vec<u8> {
    let mut seen = Vec::new();
    let mut buf = [0u8; 512];
    while seen.len() < PROBE_CAP {
        match r.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                seen.extend_from_slice(&buf[..n]);
                // Only lines whose end has been read count.
                let ended = seen.iter().rposition(|b| *b == b'\n').map_or(&[][..], |end| &seen[..end]);
                if let Some(line) = ended.split(|b| *b == b'\n').find(|l| !l.trim_ascii().is_empty()) {
                    return line.trim_ascii().to_vec();
                }
            }
        }
    }
    seen.truncate(PROBE_CAP);
    seen.trim_ascii().to_vec()
}

/// Runs `<program> --version` found in the absolute entries of `search_path`, for at most `bound`.
pub fn probe_version(program: &str, search_path: Option<&OsStr>, bound: Duration) -> Probe {
    let deadline = Instant::now() + bound;
    let Some(entries) = absolute_entries(search_path) else { return Probe::NotFound };
    let Ok(found) = which::which_in(program, Some(entries), std::env::current_dir().unwrap_or_default()) else {
        return Probe::NotFound;
    };
    if bound.is_zero() {
        return Probe::Failed;
    }
    let mut cmd = Command::new(found);
    cmd.arg("--version").stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let Ok(mut child) = cmd.spawn() else { return Probe::Failed };
    let Some(mut stdout) = child.stdout.take() else {
        kill_and_reap(&mut child);
        return Probe::Failed;
    };
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // The first line is sent as soon as it is read: a program it started may hold the pipe open past its own exit.
        let _ = tx.send(first_line(&mut stdout));
        // Drain the rest so the program is not killed by a closed pipe; the thread ends when the process group does.
        let _ = std::io::copy(&mut stdout, &mut std::io::sink());
    });
    let exited = loop {
        match has_exited(&mut child) {
            Ok(true) => break true,
            Ok(false) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => break false,
        }
    };
    // After every outcome nothing the probe started is left running.
    let status = kill_and_reap(&mut child);
    if !exited || !status.is_some_and(|s| s.success()) {
        return Probe::Failed;
    }
    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(line) => Probe::Output(String::from_utf8_lossy(&line).trim().to_string()),
        Err(_) => Probe::Failed,
    }
}

/// Whether a `MuxError::Spawn` message is the text of an `io::Error` of kind `NotFound` (the tmux runner keeps only
/// `e.to_string()`): the text of the plain kind, or an OS error text `<detail> (os error <code>)` whose code maps to
/// `NotFound` and whose whole text is the text of that code.
fn spawn_not_found(message: &str) -> bool {
    let kind = std::io::ErrorKind::NotFound;
    if message == std::io::Error::from(kind).to_string() {
        return true;
    }
    let code = message.strip_suffix(')').and_then(|m| m.rsplit_once(" (os error ")).and_then(|(_, c)| c.parse::<i32>().ok());
    code.map(std::io::Error::from_raw_os_error).is_some_and(|e| e.kind() == kind && e.to_string() == message)
}

/// §8.1 A-13, K§6.2.7: the version line of each client of `specs` that is `client::listed`, in order; `probe` runs
/// `<program> --version`.
pub fn agent_lines(specs: &[&ClientSpec], probe: &dyn Fn(&str) -> Probe) -> Vec<String> {
    let mut out = Vec::new();
    for spec in specs.iter().filter(|s| super::client::listed(s)) {
        let program = spec.program;
        let min = Version::parse(spec.min_version).expect("minimum version is semver");
        let name = spec.id;
        let probe = probe(program);
        out.push(match (&probe, parsed_version(&probe)) {
            (Probe::NotFound, _) => format!("agent {name}: not found"),
            (_, None) => format!("agent {name}: unknown (minimum {min})"),
            (_, Some(v)) if zygo_config::builtin::below_refusal(spec, &v) => format!("agent {name}: {v} (minimum {min}; not supported)"),
            (_, Some(v)) if v < min => format!("agent {name}: {v} (minimum {min}; below minimum)"),
            (_, Some(v)) if zygo_config::builtin::past_max_version(spec, &v) => {
                let max = zygo_config::builtin::max_client_version(spec).expect("a client past its maximum has one");
                format!("agent {name}: {v} (supported {min} up to but not including {max}; not supported)")
            }
            (_, Some(v)) => format!("agent {name}: {v} (minimum {min})"),
        });
    }
    out
}

/// What each doctor check gets (FM§6.9, FM§10): the probe environment, the merged config, the current folder of
/// `run` (`None` for `report`) and the git of the workspace-files lookup. The paths are `env.paths`.
pub struct DoctorCtx<'a> {
    pub env: &'a Env<'a>,
    pub merged: &'a Merged,
    pub cwd: Option<PathBuf>,
    pub git: &'a dyn GitRunner,
}

/// One `zygo doctor` check (FM§6.9): its declared name, its lines, and whether `report` gives them.
pub struct DoctorCheck {
    pub name: &'static str,
    pub lines: fn(&DoctorCtx) -> Vec<String>,
    pub in_report: bool,
}

/// The doctor checks, one row for each name of `order::DOCTOR`, in that order (FM§6.9; `table_faults`, HC§6.7 rule 3).
pub const DOCTOR_CHECKS: &[DoctorCheck] = &[
    DoctorCheck { name: "agents", lines: agents, in_report: true },
    DoctorCheck { name: "act-lite", lines: act_lite, in_report: true },
    DoctorCheck { name: "tmux", lines: tmux, in_report: true },
    DoctorCheck { name: "secret-store", lines: secret_store, in_report: true },
    DoctorCheck { name: "providers", lines: providers, in_report: true },
    DoctorCheck { name: "server", lines: server, in_report: true },
    DoctorCheck { name: "plugins", lines: plugins, in_report: true },
    DoctorCheck { name: "icons", lines: icons, in_report: true },
    DoctorCheck { name: "preview", lines: preview, in_report: true },
    DoctorCheck { name: "repo-policy", lines: repo_policy, in_report: true },
    DoctorCheck { name: "workspace-files", lines: workspace_files, in_report: false },
    DoctorCheck { name: "verification", lines: verification, in_report: false },
    DoctorCheck { name: "mail-twin", lines: mail_twin, in_report: false },
    DoctorCheck { name: "update", lines: update, in_report: false },
];

/// The lines of each check of [`DOCTOR_CHECKS`] that `keep` accepts and whose gate is active, in `order::DOCTOR`
/// order (FM§6.9 "The gate"). A check has `clients: All` and no need, so the client and the session folder do not
/// change the result; the toggles come from the merged config only (as `check_with`, FM-16). Each plugin check line
/// of `plugin` (`(name, line)`, PH§6.3 "Doctor check") is at its name's place in `order::DOCTOR`, before the core lines
/// that place keeps (`mail-twin`: the twin line of `zygo-workspace`, then the update line; PH-23); the lines of a name
/// outside that list come last, in the given order.
fn check_lines(ctx: &DoctorCtx, keep: fn(&DoctorCheck) -> bool, plugin: &[(String, String)]) -> Vec<String> {
    let config = |k: &str| ctx.merged.config.features.toggle(k);
    let view = || None;
    let overrides = || None;
    let host = HostCtx::new(Agent::DEFAULT, false, Toggles::new(&config, &view, &overrides));
    let mut out: Vec<String> = Vec::new();
    for name in order::DOCTOR {
        out.extend(plugin.iter().filter(|(n, _)| n == name).map(|(_, l)| l.clone()));
        if gate_of(Contribution::DoctorCheck, name).is_some_and(|(m, g)| host.active(m, g))
            && let Some(c) = DOCTOR_CHECKS.iter().find(|c| c.name == *name)
            && keep(c)
        {
            out.extend((c.lines)(ctx));
        }
    }
    out.extend(plugin.iter().filter(|(n, _)| !order::DOCTOR.contains(&n.as_str())).map(|(_, l)| l.clone()));
    out
}

/// The lines of every check with the plugin check lines `plugin` (`(name, line)`), as `zygo doctor` prints them.
pub fn lines_with(ctx: &DoctorCtx, plugin: &[(String, String)]) -> Vec<String> {
    check_lines(ctx, |_| true, plugin)
}

/// The lines of the checks with `in_report` (FM§6.9): no current folder, so no workspace-files or twin line.
pub fn report(env: &Env, merged: &Merged) -> Vec<String> {
    check_lines(&DoctorCtx { env, merged, cwd: None, git: &SystemGit }, |c| c.in_report, &[])
}

fn agents(ctx: &DoctorCtx) -> Vec<String> {
    agent_lines(&Agent::ALL.map(Agent::spec), ctx.env.probe)
}

fn act_lite(ctx: &DoctorCtx) -> Vec<String> {
    let compiled = compiled_act_lite_version();
    let probe = (ctx.env.probe)("act-lite");
    vec![match (&probe, parsed_version(&probe)) {
        (Probe::NotFound, _) => "act-lite: not found".to_string(),
        (_, None) => "act-lite: unknown".to_string(),
        (_, Some(v)) if v.to_string() != compiled => format!("act-lite: {v} (list compiled for {compiled}; version mismatch)"),
        (_, Some(v)) => format!("act-lite: {v} (list compiled for {compiled})"),
    }]
}

fn tmux(ctx: &DoctorCtx) -> Vec<String> {
    let (min_major, min_minor) = MIN_VERSION;
    vec![match &ctx.env.tmux {
        Ok(v) if *v < MIN_VERSION => format!("tmux: {}.{} (minimum {min_major}.{min_minor}; below minimum)", v.0, v.1),
        Ok(v) => format!("tmux: {}.{} (minimum {min_major}.{min_minor})", v.0, v.1),
        Err(MuxError::Spawn { message }) if spawn_not_found(message) => "tmux: not found".to_string(),
        Err(MuxError::Spawn { message }) => format!("tmux: cannot run: {}", esc(message)),
        Err(_) => format!("tmux: unknown (minimum {min_major}.{min_minor})"),
    }]
}

fn secret_store(ctx: &DoctorCtx) -> Vec<String> {
    vec![format!("secret store: {}", ctx.env.secrets.backend())]
}

fn providers(ctx: &DoctorCtx) -> Vec<String> {
    let (env, merged) = (ctx.env, ctx.merged);
    let mut out = Vec::new();
    // The value is read to learn that it is present and is never printed.
    let keys: BTreeMap<(String, String), Option<&KeyRef>> = merged
        .config
        .catalog
        .0
        .iter()
        .flat_map(|m| &m.provider)
        .filter(|p| p.enabled)
        .map(|p| ((p.name.clone(), p.key.as_ref().map(ToString::to_string).unwrap_or_default()), p.key.as_ref()))
        .collect();
    for ((name, key), r) in keys {
        let state = match r {
            None => "no key".to_string(),
            Some(r) => match resolve_with(r, env.secrets, env.env) {
                Ok(Some(_)) => format!("{} set", esc(&key)),
                Ok(None) => format!("{} unset", esc(&key)),
                Err(e) => format!("{} unreadable ({})", esc(&key), error_kind(&e)),
            },
        };
        out.push(format!("provider {}: {state}", esc(&name)));
    }
    out
}

fn server(ctx: &DoctorCtx) -> Vec<String> {
    vec![match &ctx.env.server {
        None => "server: local mode".to_string(),
        Some(url) => format!("server: {}", esc(url)),
    }]
}

fn plugins(ctx: &DoctorCtx) -> Vec<String> {
    let mut out = Vec::new();
    plugin_lines(ctx.env, ctx.merged, &mut out);
    out
}

/// The icon set of the status line: the one of the preview, from the same settings (`preview_settings`), so the two lines
/// agree (SL-D7).
fn icons(ctx: &DoctorCtx) -> Vec<String> {
    let (_, settings, _, source) = preview_settings(ctx);
    vec![format!("status line settings: {source}"), icon_line(icon_set_with(ctx.env.env, settings.icons))]
}

/// The settings of the status line in this run, the context of the session folder, their faults and their source. A
/// session (`ZYGO_SESSION_DIR`) with a readable `view.json` gives `overrides.json` over `view.json`; any other value
/// of the variable (no `view.json`, so no readable session) gives the `[statusline]` keys of user config. The faults
/// are those of user config in both cases.
fn preview_settings(ctx: &DoctorCtx) -> (VerbCtx, Settings, Vec<Fault>, &'static str) {
    let session_dir = (ctx.env.env)("ZYGO_SESSION_DIR").filter(|v| !v.is_empty()).map(|v| SessionDir::new(PathBuf::from(v)));
    // The settings read a session only when its `view.json` reads; the plugins keep the folder (`plugins.json`).
    let readable = session_dir.clone().filter(|d| SessionView::load(d).is_ok());
    let source = if readable.is_some() { "session" } else { "user config" };
    let settings_ctx = VerbCtx { slash: false, save: false, session_dir: readable, paths: ctx.env.paths.clone() };
    let (settings, faults) = super::statusline::in_effect(&settings_ctx, Some(ctx.merged));
    (VerbCtx { session_dir, ..settings_ctx }, settings, faults, source)
}

/// The icon set of the status line (SL-D7): `ZYGO_NERD_FONT` first, then the `[statusline] icons` key of the merged
/// user config, then AU2. A bad `icons` value counts as not set.
#[cfg(test)]
fn icon_set_of(env: &dyn Fn(&str) -> Option<OsString>, cfg: &zygo_config::StatuslineConfig) -> IconSet {
    icon_set_with(env, cfg.settings().0.icons)
}

/// The status line preview (SL§6.5): the sample data of `preview::sample` rendered with the settings in effect. In a
/// session (`ZYGO_SESSION_DIR` with a readable `view.json`) the settings are `overrides.json` over `view.json`; else the
/// `[statusline]` keys of the merged config. The `icons` line names the source. One line for each fault of user config comes first. Width and icon set follow the rules of the hook; the color is
/// off when the output is not a terminal. One `preview: ` line for each line that is not empty.
fn preview(ctx: &DoctorCtx) -> Vec<String> {
    let (verb, settings, faults, _) = preview_settings(ctx);
    let mut r = RenderEnv::from_env(ctx.env.env, &settings);
    if !ctx.env.tty {
        r.color = ColorMode::Off;
    }
    let mut out: Vec<String> = faults.iter().map(|f| format!("statusline: {} ignored: {}", f.key, f.reason)).collect();
    // A test-hooks build renders the default set from `target/plugins`: a set that is not built is one fault line, and
    // the other checks go on.
    #[cfg(feature = "test-hooks")]
    out.extend(zygo_hooks::statusline::plugins::test_default_set::fault());
    // PH-18, PH§6.3 row "HUD segment": the segments of the plugins (the session's active set; outside a session, the
    // selection of the merged config), called with the sample data at the width and icon set of the preview.
    let mut d = preview::sample();
    let merged = || Some(ctx.merged.clone());
    let opened = super::plugin_verbs::open(ctx.env.paths, verb.session_dir.as_ref(), &merged);
    // SL-8 L1: a panic in a plugin segment or in the render is one fail line, without the payload (C3); the other
    // checks of the run go on.
    let rendered = guard_render(|| {
        if let Some(plugins) = opened {
            let (mut session, _scratch) = plugins.into_parts();
            d.plugins = plugin_segments(&mut session, &StatusPayload::with_icons(&d, r.icons), r.width);
        }
        preview::lines_of(&d, &r, &settings)
    });
    match rendered {
        Ok(lines) => out.extend(lines.into_iter().filter(|l| !l.is_empty()).map(|l| format!("preview: {l}"))),
        Err(()) => {
            out.push("preview: fail: render panicked".to_string());
            return out;
        }
    }
    // Q§5.7: the sample shows the quota block, so `spend` is not shown in it (D13).
    if d.quota.is_some() && settings.layout().iter().any(|g| g.iter().any(|id| id == "spend")) {
        out.push("preview not shown: spend".to_string());
    }
    out
}

/// Runs `render`; a panic in it is `Err(())` (the payload can hold a secret, C3) and its panic output is silent. The
/// call swaps no hook: the process hook of `install_panic_hook` is silent while the flag of this thread is set.
fn guard_render<T>(render: impl FnOnce() -> T) -> Result<T, ()> {
    zygo_core::hook::silently(|| std::panic::catch_unwind(std::panic::AssertUnwindSafe(render))).map_err(|_| ())
}

fn repo_policy(ctx: &DoctorCtx) -> Vec<String> {
    // `describe` prints the repo path as is; every line of it is escaped (D10).
    vec![esc(&Policy::resolve(ctx.merged, ctx.env.repo.unwrap_or(Path::new(""))).describe())]
}

/// R§10: the [`definition_lines`] of the current folder; none with no current folder.
fn workspace_files(ctx: &DoctorCtx) -> Vec<String> {
    let Some(cwd) = &ctx.cwd else { return Vec::new() };
    let paths = ctx.env.paths;
    definition_lines(cwd, ctx.merged, &paths.approvals_file, &paths.workspace_cache_dir(), ctx.git)
}

/// VG§10.2: the [`verification_lines`] of the current folder; none with no current folder.
fn verification(ctx: &DoctorCtx) -> Vec<String> {
    let Some(cwd) = &ctx.cwd else { return Vec::new() };
    let paths = ctx.env.paths;
    let session = (ctx.env.env)("ZYGO_SESSION_DIR").filter(|v| !v.is_empty()).map(|v| SessionDir::new(v.into())).filter(|sd| sd.root.is_dir());
    let path = ctx.env.search_path.as_deref();
    verification_lines(cwd, &paths.approvals_file, &paths.workspace_cache_dir(), session.as_ref(), path, ctx.git)
}

/// VG§10.2: one line for the verification policy of the checkout of `cwd`, with the first state that applies; none
/// with no policy and no approval. With a policy in force, a second line names a missing runtime (only in a session:
/// outside one no plugin is loaded) or a missing Python, as `zygo verify` would. A folder with no checkout, or a failed lookup, gives none: the workspace-files line
/// names a lookup error.
pub fn verification_lines(
    cwd: &Path,
    approvals: &Path,
    cache: &Path,
    session: Option<&SessionDir>,
    path: Option<&std::ffi::OsStr>,
    git: &dyn GitRunner,
) -> Vec<String> {
    const RUN: &str = "run zygo workspace approve --verification";
    let Ok((co, ..)) = find_checkout(cwd, GIT_BOUND, cache) else { return Vec::new() };
    let default = read_default_policy(&co.top, git);
    let mut fault = None;
    let line = match policy_in_force(&co.top, &workspace_id(&co.common_dir), approvals, git) {
        InForce::None => match default {
            DefaultPolicy::Found { .. } | DefaultPolicy::Invalid { .. } => format!("policy not approved; {RUN}"),
            DefaultPolicy::Absent { .. } | DefaultPolicy::Unread { .. } => return Vec::new(),
        },
        InForce::Unreadable { .. } => format!("the approved policy cannot be read; {RUN}"),
        InForce::Approved(policy) => {
            fault = if session.is_some_and(|sd| delivered_runtime(sd).is_none()) {
                Some("no loaded plugin holds the ci-verify runtime")
            } else if super::verify::find_python(&co.top, path).is_none() {
                Some("Python 3.11 or later not found")
            } else {
                None
            };
            let approved = format!("approved ({})", short(&policy.digest));
            match default {
                DefaultPolicy::Found { policy: new, .. } if new.digest != policy.digest => format!("{approved}; a newer policy waits for approval"),
                // A changed file that zygo cannot approve: the approval command gives the reason.
                DefaultPolicy::Invalid { .. } => format!("{approved}; a newer policy waits for approval"),
                DefaultPolicy::Absent { .. } => format!("{approved}, but it is no longer on the default branch"),
                DefaultPolicy::Found { .. } | DefaultPolicy::Unread { .. } => approved,
            }
        }
    };
    std::iter::once(line).chain(fault.map(str::to_string)).map(|l| format!("verification: {l}")).collect()
}

/// The core lines of the place `mail-twin`, after the twin line of the plugin `zygo-workspace` (S§7.5; PH-23,
/// `plugins/zygo-workspace/src/doctor.rs`): the client lines of the session of `ZYGO_SESSION_DIR` (phase 5 D91): those
/// of `zygo status`.
fn mail_twin(ctx: &DoctorCtx) -> Vec<String> {
    session_client_lines(ctx.env.env, &ctx.env.paths.cache_dir)
}

/// The check `update` (K§6.5.5, phase 5 D52 (a), (b), (g)): the binary on disk against the last check, the last line.
/// It is a check of the always-on module `base`, so it prints with or without a current folder and when the check
/// `mail-twin` does not run.
fn update(ctx: &DoctorCtx) -> Vec<String> {
    super::status::update_line(&zygo_core::update_state::read_zygo(&ctx.env.paths.cache_dir), env!("CARGO_PKG_VERSION")).into_iter().collect()
}

/// The client lines (D91) of the session of `ZYGO_SESSION_DIR` (as the `preview` check reads it): those of `zygo status`.
fn session_client_lines(env: &dyn Fn(&str) -> Option<OsString>, cache_dir: &Path) -> Vec<String> {
    let Some(dir) = env("ZYGO_SESSION_DIR").filter(|v| !v.is_empty()) else { return Vec::new() };
    SessionView::load(&SessionDir::new(PathBuf::from(dir))).map(|v| super::status::client_lines(&v, cache_dir)).unwrap_or_default()
}

/// R§10 `zygo doctor`: the workspace files of the default branch (only where `zygo up` finds a checkout), the member maximum of their
/// repository loadout, the `[workspace] pool` directory, and the pool directories that the loadout `zygo up` would
/// choose shares. Never fails: each case is a line. R-C6: the pool is listed by names and types only, no file opened.
pub fn definition_lines(cwd: &Path, merged: &Merged, approvals: &Path, cache: &Path, git: &dyn GitRunner) -> Vec<String> {
    let mut out = Vec::new();
    // The checkout of `zygo up` (a bare repository's folder and `.git` give the main worktree). Only its exit 2, up's
    // "not a repository" (also a bare repository with no checkout), gives no workspace-files line; any other lookup
    // error is the unread line with its reason (WD-16 review F1, `workspace_files::found`).
    let found = super::workspace_files::found(super::workspace_files::read_here(cwd, approvals, cache, git)).into_use();
    // R§10 `up` row: `[workspace] default_loadout` chooses only when the user config file sets it.
    let user_default = (merged.source_of("workspace.default_loadout") == Layer::User).then_some(&merged.config.workspace.default_loadout);
    let c12 = |c: &str| c.get(..12).unwrap_or(c).to_string();
    let def = match &found {
        None => None,
        Some(Use::Approved { full_ref, pin, def, .. }) => {
            out.push(format!("workspace files: {} {} digest {}: approved", esc(full_ref), c12(&pin.commit), short(&pin.digest)));
            Some(def)
        }
        Some(Use::NotApproved { full_ref, files, digest, def }) => {
            out.push(format!("workspace files: {} {} digest {}: not approved", esc(full_ref), c12(&files.commit), short(digest)));
            Some(def)
        }
        Some(Use::Invalid { why, .. }) => {
            out.push(format!("workspace files: invalid ({})", esc(why)));
            None
        }
        Some(Use::Absent { .. }) => {
            out.push("workspace files: none".to_string());
            None
        }
        Some(Use::Unread { why }) => {
            out.push(format!("workspace files: unread ({})", esc(why)));
            None
        }
    };
    // R§9.4 applies to the repository loadout only: not when the user chooses another loadout, and not when a user
    // `[loadout.repository]` is used in its place (R§10 `up` row).
    let repository_chosen = user_default.is_none_or(|n| n == REPOSITORY_LOADOUT);
    let used = repository_chosen && !merged.config.loadout.contains_key(REPOSITORY_LOADOUT);
    if let Some(lo) = def.and_then(repository_loadout).filter(|_| used) {
        let n = lo.window.iter().flat_map(|w| &w.pane).filter(|p| p.kind != "shell").count();
        let m = merged.config.limits.max_members;
        if n > m as usize {
            out.push(format!("workspace files: {n} agents; [limits] max_members is {m}"));
        }
    }
    let Some(text) = &merged.config.workspace.pool else { return out };
    let dir = match pool::expand(text, pool::home().as_deref()) {
        Ok(d) => d,
        Err(why) => {
            out.push(format!("pool: {}: {}", esc(text), esc(&why)));
            return out;
        }
    };
    let shown = esc(&dir.to_string_lossy());
    let dirs = match pool::list(&dir) {
        Ok(d) => d,
        Err(why) => {
            out.push(format!("pool: {shown}: {}", esc(&why)));
            return out;
        }
    };
    out.push(format!("pool: {shown}: {} directories", dirs.len()));
    // The loadout of `zygo up` with no `--loadout` (R§10 `up` row).
    let approved = match &found {
        Some(Use::Approved { def, .. }) => Some(def),
        _ => None,
    };
    let name = if let Some(n) = user_default {
        n.clone()
    } else if approved.is_some_and(|d| d.workspace.is_some()) {
        REPOSITORY_LOADOUT.to_string()
    } else {
        BUILTIN_LOADOUT.to_string()
    };
    let with = approved.map(|d| merged.with_definition(d));
    let lo = match with.as_ref().unwrap_or(merged).config.loadout.get(&name) {
        Some(lo) => lo.clone(),
        None if name == BUILTIN_LOADOUT => builtin_solo(),
        None => return out,
    };
    // The name `zygo up` keeps (loadout.rs:212-214): an agent pane's valid member name that no earlier agent pane holds.
    let mut seen: Vec<String> = Vec::new();
    let members: Vec<(usize, &LoadoutPane, Option<String>)> = lo
        .window
        .iter()
        .flat_map(|w| &w.pane)
        .enumerate()
        .map(|(i, p)| {
            let name = p.name.clone().filter(|n| p.kind.parse::<Agent>().is_ok() && zygo_core::ids::valid_member_name(n) && !seen.contains(n));
            seen.extend(name.clone());
            (i, p, name)
        })
        .filter(|(_, p, _)| zygo_workspace::up::pool_member(p.pool, p.kind.parse::<Agent>().ok(), p.server.as_deref()))
        .collect();
    let names: Vec<Option<String>> = members.iter().map(|(_, _, n)| n.clone()).collect();
    let dir_of: Vec<(String, PathBuf)> = members
        .iter()
        .zip(pool::assign(&names, dirs.len()))
        .map(|((i, _, n), k)| (n.clone().unwrap_or_else(|| format!("pane {}", i + 1)), dirs[k].clone()))
        .collect();
    out.extend(pool::shared_lines(&dir_of));
    out
}

/// The icon test line (AU2, H§14 #32): the icon set that the status line uses in this environment (`active`), the
/// `ZYGO_NERD_FONT` value that selects the other set, and every Nerd glyph of H§6.5 in the order of its table. The
/// glyphs are the Nerd ones with each set: a user who sees them all can use the Nerd set, and a user who sees boxes
/// can select the plain set.
fn icon_line(active: IconSet) -> String {
    let test: Vec<&str> = glyphs(IconSet::Nerd).iter().map(|(_, glyph)| *glyph).collect();
    let (name, other) = match active {
        IconSet::Nerd => ("nerd", "ZYGO_NERD_FONT=0 selects the plain set"),
        IconSet::Plain => ("plain", "ZYGO_NERD_FONT=1 selects the nerd set"),
    };
    format!("icons: {name} set ({other}); test: {}", test.join(" "))
}

/// The client whose config folder holds its own installed-plugins file (`ClientSpec::installed_plugins`, K§6.1.2
/// concern 6).
fn own_plugins_client() -> Option<&'static ClientSpec> {
    Agent::ALL.iter().map(|a| a.spec()).find(|s| s.installed_plugins.is_some())
}

/// §15.3 last bullet and §17: the plugin store, the selected plugins, and the same plugins in the client's own config
/// (`ClientSpec::installed_plugins`).
fn plugin_lines(env: &Env, merged: &Merged, out: &mut Vec<String>) {
    let st = state(&env.paths.plugin_store);
    out.push(match &st.manifest {
        ManifestState::Missing => "plugin store: manifest missing".to_string(),
        ManifestState::Invalid(why) => format!("plugin store: manifest invalid ({})", esc(why.lines().next().unwrap_or_default())),
        ManifestState::Valid => format!("plugin store: manifest valid, plugins: {}", st.plugins.len()),
    });
    let own = env
        .claude_config_dir
        .as_ref()
        .zip(own_plugins_client().and_then(|s| s.installed_plugins))
        .map(|(d, parts)| parts.iter().fold(d.clone(), |p, part| p.join(part)));
    let mut own_keys = Vec::new();
    if let Some(path) = &own {
        match std::fs::read(path) {
            Ok(b) => match serde_json::from_slice::<serde_json::Value>(&b) {
                Ok(j) => own_keys = j.get("plugins").and_then(|m| m.as_object()).map(|m| m.keys().cloned().collect()).unwrap_or_default(),
                Err(e) => out.push(format!("claude config: cannot read {} ({})", esc(&path.display().to_string()), esc(&e.to_string()))),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => out.push(format!("claude config: cannot read {} ({})", esc(&path.display().to_string()), esc(&e.to_string()))),
        }
    }
    let sel = selection(merged, None);
    for id in &sel.selected {
        let name = esc(&id.to_string());
        let source = sel.sources.get(&id.marketplace).cloned().unwrap_or_default();
        match st.plugins.iter().find(|p| p.entry.marketplace == id.marketplace && p.entry.plugin == id.plugin && p.source == source) {
            None => out.push(format!("plugin {name}: not in store; run zygo plugins sync")),
            Some(sp) if !sp.intact => out.push(format!("plugin {name}: store copy changed; run zygo plugins sync")),
            Some(sp) => {
                for (server, command) in missing_commands(&sp.dir, env.search_path.as_deref()) {
                    out.push(format!("plugin {name}: {} not found (mcp server {})", esc(&command), esc(&server)));
                }
                // PS§6.8: a source approval that applies to the selected plugin.
                if let Approval::Source(url) = approval_of(env.paths, &sel, &sp.entry) {
                    out.push(format!("plugin {name}: each version from {} is approved", esc(&url)));
                }
            }
        }
        for key in own_keys.iter().filter(|k| k.split_once('@').map_or(k.as_str(), |(p, _)| p) == id.plugin) {
            out.push(format!("plugin {name}: also installed in Claude Code as {}; it would load twice", esc(key)));
        }
    }
    style_lines(env, merged, &sel, &st, out);
}

/// Plugin sources design PS§6.8 (plan R10): the output style lines. `[plugins] output_style` (or, with no key, the
/// default style plugin when it is selected), then each profile key in name order; `"none"` gives no line.
fn style_lines(env: &Env, merged: &Merged, sel: &Selection, st: &StoreState, out: &mut Vec<String>) {
    let search = env.search_path.as_deref();
    // The key path of a request is the one that the launch and `zygo config check` use (`Selection::output_style`).
    let explicit = |request: &StyleRequest, sel: &Selection, out: &mut Vec<String>| {
        let StyleRequest::Named { text, key } = request else { return };
        out.push(match StyleName::parse(text) {
            None => format!("output style: {} is not a style name", esc(key)),
            Some(n) => style::doctor_line(&esc(text), &n, sel, env.paths, st, search),
        });
    };
    let invalid_style = |raw: &toml::Value| raw.as_str().is_none_or(|t| t != "none" && StyleName::parse(t).is_none());
    let seg = |s: &str| {
        if !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            s.to_string()
        } else {
            format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
        }
    };
    if let Some(raw) = &merged.config.plugins.output_style {
        if invalid_style(raw) {
            out.push("output style: plugins.output_style is not a style name".into());
        } else {
            explicit(&sel.output_style, sel, out);
        }
    } else {
        let id = PluginId { marketplace: DEFAULT_STYLE_PLUGIN.0.into(), plugin: DEFAULT_STYLE_PLUGIN.1.into() };
        if sel.selected.contains(&id) {
            let n = StyleName { marketplace: id.marketplace.clone(), plugin: id.plugin.clone(), style: None };
            out.push(style::doctor_line(&format!("{id} (default)"), &n, sel, env.paths, st, search));
        }
    }
    for (name, p) in &merged.config.profile {
        let Some(raw) = &p.output_style else {
            continue;
        };
        if invalid_style(raw) {
            out.push(format!("output style: profile.{}.output_style is not a style name", esc(&seg(name))));
        } else {
            let psel = selection(merged, zygo_config::profile::select(merged, Some(name)).as_ref());
            explicit(&psel.output_style, &psel, out);
        }
    }
}

/// Reports and never refuses: exit 0, except an invalid config (§8.2) or `--strict` with any `fail:` check.
pub fn run(json: bool, strict: bool) -> i32 {
    let paths = Paths::from_env();
    let repo = repo_top();
    let local = LoadContext { paths: paths.clone(), repo: repo.clone(), team: None };
    let invalid = |e: zygo_config::ConfigError| {
        print_err(&format!("zygo doctor: {}\n", esc(&e.to_string())));
        ExitCode::ConfigInvalid as i32
    };
    let merged = match load(&local) {
        Ok(m) => m,
        Err(e) => return invalid(e),
    };
    // Reports and never refuses (§8.2): a team layer that cannot be read is one stderr line; the report uses the local config.
    let verb = VerbCtx { slash: false, save: false, session_dir: SessionDir::from_env(), paths: paths.clone() };
    let merged = match super::verbs::team(&verb, "doctor") {
        Ok(None) => merged,
        Ok(Some(t)) => match load(&LoadContext { team: Some(t), ..local }) {
            Ok(m) => m,
            Err(e) => return invalid(e),
        },
        Err(e) => {
            print_err(&format!("{}\n", esc(&e.to_string())));
            merged
        }
    };
    let secrets = default_store(&paths);
    let search_path = std::env::var_os("PATH");
    let claude_config_dir = own_plugins_client().and_then(|s| {
        s.config_dir_env
            .and_then(std::env::var_os)
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|h| h.join(s.config_dir)))
    });
    let probe_path = search_path.clone();
    let env = Env {
        paths: &paths,
        repo: repo.as_deref(),
        search_path,
        claude_config_dir,
        secrets: &secrets,
        env: &|n| std::env::var_os(n),
        probe: &|prog| probe_version(prog, probe_path.as_deref(), PROBE_BOUND),
        server: merged.config.server.url.as_deref().map(zygo_launch::serve_client::reachability),
        tmux: match super::find_tmux() {
            Some(p) => mux::open(p, None).version(),
            None => Err(MuxError::Spawn { message: std::io::Error::from(std::io::ErrorKind::NotFound).to_string() }),
        },
        tty: !json && std::io::IsTerminal::is_terminal(&std::io::stdout()),
    };
    let ctx = DoctorCtx { env: &env, merged: &merged, cwd: std::env::current_dir().ok(), git: &SystemGit };
    // PH§6.3 "Doctor check": the checks of the session's plugins, or of the selection outside a session.
    let plugin = super::plugin_verbs::doctor_lines(&paths, verb.session_dir.as_ref(), &merged);
    let lines = check_lines(&ctx, |_| true, &plugin);
    let has_fail = lines.iter().any(|l| l.contains(": fail:"));
    if json {
        let checks: Vec<serde_json::Value> = lines
            .iter()
            .map(|l| {
                let status = if l.contains(": fail:") {
                    "fail"
                } else if l.contains(": warn:") {
                    "warn"
                } else {
                    "ok"
                };
                serde_json::json!({ "status": status, "line": l })
            })
            .collect();
        let body = serde_json::json!({ "ok": !has_fail, "checks": checks });
        print_out(&(serde_json::to_string_pretty(&body).unwrap_or_else(|_| "{}".into()) + "\n"));
    } else {
        print_out(&(lines.join("\n") + "\n"));
    }
    if strict && has_fail {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zygo_config::StatuslineConfig;
    use zygo_hooks::statusline::render::icon_set;

    /// SL-D7, SL§13 item 12: the doctor icon line follows the rule of the hook: `ZYGO_NERD_FONT=1` or `0` first, then
    /// `[statusline] icons` when it is `nerd` or `plain`, then H AU2; a bad value counts as not set.
    #[test]
    fn slcolor_doctor_icon_line_follows_the_variable_then_the_key() {
        let key = |text: &str| StatuslineConfig { icons: Some(toml::Value::String(text.into())), ..Default::default() };
        let line = |pairs: &[(&str, &str)], cfg: &StatuslineConfig| {
            let env = |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v));
            icon_line(icon_set_of(&env, cfg))
        };
        let nerd = "icons: nerd set (ZYGO_NERD_FONT=0 selects the plain set); test: ";
        let plain = "icons: plain set (ZYGO_NERD_FONT=1 selects the nerd set); test: ";
        for (pairs, cfg, want) in [
            (&[][..], key("plain"), plain),
            (&[("ZYGO_NERD_FONT", "1")][..], key("plain"), nerd),
            (&[("ZYGO_NERD_FONT", "0")][..], key("nerd"), plain),
            (&[("TERM", "linux")][..], key("nerd"), nerd),
            (&[("TERM", "linux")][..], key("auto"), plain),
            (&[("TERM", "linux")][..], StatuslineConfig::default(), plain),
            (&[("TERM", "linux")][..], key("fancy"), plain),
        ] {
            assert!(line(pairs, &cfg).starts_with(want), "{pairs:?} {cfg:?}");
        }
        // With no `TERM`, `auto` and a bad value give the rule of this build (on Windows the plain set).
        let env = |_: &str| -> Option<OsString> { None };
        for cfg in [key("auto"), key("fancy")] {
            assert_eq!(icon_line(icon_set_of(&env, &cfg)), icon_line(icon_set(&env)), "{cfg:?}");
        }
    }

    /// K§11 item 51 in `zygo doctor`: the client lines of the session of `ZYGO_SESSION_DIR` are those of `zygo status`;
    /// with no `ZYGO_SESSION_DIR` there is none.
    #[test]
    fn ungraded_zygo_doctor_reads_the_view_of_zygo_session_dir() {
        let t = tempfile::tempdir().unwrap();
        let sd = SessionDir::new(t.path().join("s"));
        sd.create().unwrap();
        SessionView { session: "S1".into(), agent_version: Some("2.1.400".into()), ..Default::default() }.save(&sd).unwrap();
        let dir = OsString::from(t.path().join("s"));
        let env = |k: &str| (k == "ZYGO_SESSION_DIR").then(|| dir.clone());
        assert_eq!(session_client_lines(&env, t.path()), ["client: Claude Code 2.1.400 ungraded"]);
        assert_eq!(session_client_lines(&|_| None, t.path()), Vec::<String>::new());
    }

    /// SL-8 L1: a panic in the status line render gives one `preview` fail line; `preview` does not unwind, and the
    /// lines that come before the render stay.
    #[test]
    fn slfault_a_render_panic_gives_one_preview_fail_line() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let paths = Paths {
            config_file: d.join("config.toml"),
            cache_dir: d.join("cache"),
            data_dir: d.join("data"),
            sessions_dir: d.join("cache/sessions"),
            marketplaces_dir: d.join("cache/marketplaces"),
            plugin_store: d.join("data/plugins"),
            approvals_file: d.join("data/approvals.toml"),
            usage_db: d.join("data/usage.db"),
        };
        let merged = load(&LoadContext { paths: paths.clone(), repo: None, team: None }).unwrap();
        let secrets = zygo_config::keys::MemStore::default();
        let env_fn = |k: &str| (k == "ZYGO_TEST_RENDER_PANIC").then(|| OsString::from("1"));
        let probe = |_: &str| Probe::NotFound;
        let env = Env {
            paths: &paths,
            repo: None,
            search_path: None,
            claude_config_dir: None,
            secrets: &secrets,
            env: &env_fn,
            probe: &probe,
            server: None,
            tmux: Err(MuxError::Spawn { message: "none".into() }),
            tty: false,
        };
        let ctx = DoctorCtx { env: &env, merged: &merged, cwd: None, git: &SystemGit };
        let lines = preview(&ctx);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("preview: fail: "), "{lines:?}");
        assert!(!lines[0].contains("forced by ZYGO_TEST_RENDER_PANIC"), "the line holds the panic text: {lines:?}");
    }

    /// The guard swaps no process-wide hook: a hook built as production builds it stays the hook after `guard_render`,
    /// is not called for a panic inside the guard, and is called for a panic outside it. The calls are counted on this
    /// thread only, so a panic of a parallel test does not count.
    #[test]
    fn slfault_the_render_guard_leaves_the_panic_hook() {
        use std::cell::Cell;
        thread_local! { static CALLS: Cell<u32> = const { Cell::new(0) }; }
        let before = std::panic::take_hook();
        std::panic::set_hook(zygo_core::hook::silent_while_flagged(|_| CALLS.with(|c| c.set(c.get() + 1))));
        let silent = guard_render(|| panic!("secret payload"));
        let inside = CALLS.with(Cell::get);
        let _ = std::panic::catch_unwind(|| panic!("outside the guard"));
        let outside = CALLS.with(Cell::get);
        std::panic::set_hook(before);
        assert!(silent.is_err());
        assert_eq!(inside, 0, "the guard did not silence its own panic");
        assert_eq!(outside, 1, "the hook of the process was lost");
    }
}
