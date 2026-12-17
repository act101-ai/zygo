//! The core's seam of the hook `work` (§13.3; PH-24). The hook itself (`begin` on `work_begin`, one line per tool call,
//! the fold on `SubagentStop`, the lead-only refusals of `work_verdict` and `plan_status`) is the hook `work` of the
//! plugin `zygo-work`. The seam keeps what the core reads in process: the toggle rule ([`units_on`]), the config of the
//! call's folder with its stderr lines ([`session_config`]), the guard levels in force and the current work item of a
//! `begin` (`crate::current`, as the launcher), which it gives the plugin as the facts of the call
//! (`work-units.facts`); then it writes the plugin's stderr lines and returns its reply.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use anyhow::{anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zygo_config::{LoadContext, Merged, RedactionConfig, RepoFile};
use zygo_core::hook::{HookInput, HookOutput};
use zygo_core::module::Toggles;
use zygo_core::overrides::Overrides;
use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_core::session_dir::{write_atomic, SessionDir};
use zygo_core::session_view::SessionView;
use zygo_plugin_host::session::{Session, SessionOpts};
use zygo_plugin_host::{Call, Outcome, Reply};
use zygo_redact::learn::{base_program, classify_cli_error, compile_for_repo, now_unix_secs, FrictionEvent, FrictionKind, LearnStore};
use zygo_redact::secret::redact;
use zygo_redact::{CachePool, Compiled, DeadlinePolicy, SessionCache};

use crate::current::{self, WorkItem};
use crate::guards;
use crate::policy::Guard;
use crate::repo;

/// Everything a `work` hook call reads besides its input; tests build it without the environment.
pub struct HookCtx<'a> {
    pub session_dir: &'a SessionDir,
    pub session: String,
    pub usage_db: PathBuf,
    /// Unix seconds.
    pub now: i64,
    /// The merged config for a cwd, repository layer included.
    pub config: &'a dyn Fn(&Path) -> Option<Merged>,
    /// The current work item for a cwd.
    pub item: &'a dyn Fn(&Path, &Merged) -> Option<WorkItem>,
    /// One stderr line (C6).
    pub warn: &'a dyn Fn(&str),
    /// Canonical temp and scratch roots the scope guard never judges (G9); production: [`guards::temp_roots`].
    pub temp_roots: Vec<PathBuf>,
}

/// Set when this process has written its config lines: one set per hook run (C6), however often the config loads.
static CONFIG_LINES_SAID: AtomicBool = AtomicBool::new(false);

/// Layers 1–4 for a hook (§6.1), the team layer from `sd`'s `team.toml` (§14 note 2026-11-19). No file: no team layer
/// (N37 limit N3). A `team.toml` that cannot be read, or with which the config does not load while it loads without
/// it, is left out as an unread `.zygo.toml` is (§13.5 note 2026-11-19, C6): the user levels apply and the second
/// value is the one stderr line.
pub fn session_config(paths: &Paths, sd: Option<&SessionDir>, repo: Option<PathBuf>) -> (Option<Merged>, Option<String>) {
    let ctx = LoadContext { paths: paths.clone(), repo, team: None };
    let local = || zygo_config::load(&ctx).ok();
    let team = match sd.map(|sd| zygo_config::read_team(&sd.root)) {
        None | Some(Ok(None)) => return (local(), None),
        Some(Err(e)) => return (local(), Some(format!("team.toml not read ({e}); user levels apply"))),
        Some(Ok(Some(t))) => t,
    };
    match zygo_config::load(&LoadContext { team: Some(team), ..ctx.clone() }) {
        Ok(mut m) => {
            drop_model_warning(&mut m.warnings);
            (Some(m), None)
        }
        // The team layer is the cause only when the config loads without it.
        Err(e) => match local() {
            Some(m) => (Some(m), Some(format!("team.toml not used ({e}); user levels apply"))),
            None => (None, None),
        },
    }
}

/// Hooks use no models: an ignored user `[[model]]` is not their error, so no line (C6).
fn drop_model_warning(warnings: &mut Vec<String>) {
    warnings.retain(|w| w != zygo_config::MODEL_IGNORED);
}

/// The merged config for `cwd`, with the session's team layer ([`session_config`]) and its repository's layer when
/// `cwd` is in a checkout. A git call for that layer that does not finish drops the layer (§13.5 note 2026-11-19); that
/// and each `Merged.warnings` entry (an invalid `.zygo.toml`, §13.5) are one `zygo hook: ` stderr line each, written
/// once per process.
fn env_config(cwd: &Path) -> Option<Merged> {
    let (top, mut unread) = match repo::find_checkout(cwd, Instant::now() + repo::bound()) {
        // git says "not a git repository" although a `.git` entry is there: a broken repository (N53 round 2).
        Ok(None) if git_marker(cwd) => (None, Some("git rev-parse: failed".to_string())),
        Ok(c) => (c.map(|c| c.top), None),
        // No `.git` entry on the way up (no git, a cwd that is gone, a slow git outside any checkout): not a repository.
        Err(_) if !git_marker(cwd) => (None, None),
        Err((call, e)) => (None, Some(format!("git {call}: {}", e.reason()))),
    };
    let (m, team) = session_config(&Paths::from_env(), SessionDir::from_env().as_ref(), top);
    if let Some(RepoFile::Unread { why }) = m.as_ref().map(|m| &m.repo_file) {
        unread = Some(why.clone());
    }
    let mut lines: Vec<String> = unread.map(|why| format!(".zygo.toml not read ({why}); user and team levels apply")).into_iter().collect();
    lines.extend(team);
    lines.extend(m.iter().flat_map(|m| m.warnings.iter().cloned()));
    if !lines.is_empty() && !CONFIG_LINES_SAID.swap(true, Ordering::Relaxed) {
        for l in &lines {
            zygo_core::hook::error_line(l);
        }
    }
    m
}

fn env_item(cwd: &Path, m: &Merged) -> Option<WorkItem> {
    current::resolve(cwd, &m.config.work)
}

fn warn_stderr(s: &str) {
    let _ = writeln!(std::io::stderr(), "{s}");
}

pub(crate) fn env_ctx(sd: &SessionDir) -> HookCtx<'_> {
    HookCtx {
        session_dir: sd,
        session: session_id(sd),
        usage_db: Paths::from_env().usage_db,
        now: time::OffsetDateTime::now_utc().unix_timestamp(),
        config: &env_config,
        item: &env_item,
        warn: &warn_stderr,
        temp_roots: guards::temp_roots(&std::env::temp_dir()),
    }
}

/// `zygo hook work`; outside a session it records nothing.
pub fn run(input: &HookInput) -> anyhow::Result<HookOutput> {
    let Some(sd) = SessionDir::from_env() else { return Ok(HookOutput::None) };
    run_with(input, &env_ctx(&sd))
}

pub(crate) fn cwd_of(input: &HookInput) -> anyhow::Result<PathBuf> {
    match input.raw.get("cwd").and_then(Value::as_str) {
        Some(c) => Ok(PathBuf::from(c)),
        None => Ok(std::env::current_dir()?),
    }
}

/// `("main", None)` for the lead; the subagent's id and type otherwise. An `agent_id` key that is not a string is an error.
pub(crate) fn agent_of(input: &HookInput) -> anyhow::Result<(String, Option<String>)> {
    if !input.has_agent_id {
        return Ok(("main".into(), None));
    }
    let id = input.agent_id.clone().ok_or_else(|| anyhow!("agent_id is not a string"))?;
    Ok((id, input.raw.get("agent_type").and_then(Value::as_str).map(String::from)))
}

pub(crate) fn is_zygo(agent_type: Option<&str>) -> bool {
    agent_type.is_some_and(|t| t.starts_with("zygo-"))
}

/// The deny reason for `work_verdict` inside a subagent (§13.3: lead only).
pub const VERDICT_LEAD_ONLY: &str = "zygo: work_verdict is for the lead only. Report your result to the lead; the lead records the verdict.";
/// The refusal of the status tool inside a subagent (status line design SL§6.7 "Lead only").
pub const STATUS_LEAD_ONLY: &str = "plan_status is for the lead; put your status in your report";

/// Chosen bound per `files` path: POSIX `PATH_MAX`, so `begin.json` stays bounded (64 × 4,096 + 1,024 bytes ≈ 265 KiB).
pub const MAX_PATH_BYTES: usize = 4096;
pub const PATH_OVER_4096: &str = "`files` has a path over 4,096 bytes";

/// The facts of a call for the hook `work` of `zygo-work`: the CLI event, the client and the session ID; for a
/// `begin` (with arguments that parse) and a `SubagentStop` of a `zygo-` subagent, the levels in force of the config of
/// the call's folder; for such a `begin` with no `check` or no `files`, the current work item. `None`: the toggle is
/// off for the call, so the plugin is not called.
fn facts(input: &HookInput, ctx: &HookCtx) -> anyhow::Result<Option<Value>> {
    let cli = input.cli_event.as_deref();
    let mut f = serde_json::json!({"cli_event": cli, "client": input.agent.as_str(), "session": ctx.session, "now": ctx.now});
    // `--event verdict|status`: the lead-only rule comes before the read of `work_units`.
    if matches!(cli, Some("verdict" | "status")) {
        return Ok(Some(f));
    }
    let cwd = cwd_of(input)?;
    if !units_on(ctx, &cwd) {
        return Ok(None);
    }
    let (_, agent_type) = agent_of(input)?;
    let zygo = is_zygo(agent_type.as_deref());
    let args = if cli == Some("begin") && (!input.has_agent_id || zygo) {
        BeginArgs::parse(input.tool_input.as_ref().unwrap_or(&Value::Null)).ok()
    } else {
        None
    };
    let stop = cli != Some("begin") && input.event.as_deref() == Some("SubagentStop") && zygo;
    if (args.is_some() || stop)
        && let Some(m) = (ctx.config)(&cwd)
    {
        f["levels"] = serde_json::to_value(levels(ctx, &m, &cwd))?;
        if let Some(a) = args
            && (a.check.is_empty() || a.files.is_empty())
            && let Some(item) = (ctx.item)(&cwd, &m)
        {
            f["item"] = serde_json::json!({"unit": item.unit(), "check_hint": item.check_hint, "files_hint": item.files_hint});
        }
    }
    Ok(Some(f))
}

pub fn run_with(input: &HookInput, ctx: &HookCtx) -> anyhow::Result<HookOutput> {
    run_in(input, ctx, &guards::env_paths(ctx))
}

/// The tool events of [`run_with`]: the plugin hook tells the events apart; the name stays for its callers.
pub fn post_tool_with(input: &HookInput, ctx: &HookCtx) -> anyhow::Result<HookOutput> {
    run_with(input, ctx)
}

/// Each `warn` line of the plugin reply goes to `warn` as one line: the text can hold payload data, so it passes the scrub of module text (PH§6.16).
pub fn relay_warns(reply: &Value, warn: &dyn Fn(&str)) {
    for w in reply["warn"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        warn(&zygo_core::esc(w));
    }
}

/// [`run_with`] with the user paths `paths` of the plugin host. A session with no plugin hook `work` gives no output.
/// The plugin's reply is `{"reply": <hook reply or null>, "warn": [<line>, ..]}`; a reply that starts with a line
/// feed is the error of the call (its one `zygo hook: ` stderr line, C6).
pub fn run_in(input: &HookInput, ctx: &HookCtx, paths: &Paths) -> anyhow::Result<HookOutput> {
    if input.cli_event.is_none() && matches!(input.event.as_deref(), Some("PostToolUse" | "PostToolUseFailure")) {
        let _ = record_cli_correction(input, ctx, paths);
        if input.event.as_deref() == Some("PostToolUse") {
            guards::resolve_pending_from_hook(input, ctx, paths);
        }
    }
    let Some(facts) = facts(input, ctx)? else {
        if input.cli_event.is_none() && matches!(input.event.as_deref(), Some("SubagentStop" | "Stop" | "SessionEnd")) {
            guards::flush_pending_from_hook(input, ctx, paths);
        }
        return Ok(HookOutput::None);
    };
    if ActiveSet::load(ctx.session_dir).is_none_or(|s| s.plugins.is_empty()) {
        if input.cli_event.is_none() && matches!(input.event.as_deref(), Some("SubagentStop" | "Stop" | "SessionEnd")) {
            guards::flush_pending_from_hook(input, ctx, paths);
        }
        return Ok(HookOutput::None);
    }
    let opts = SessionOpts { work_facts: Some(facts.to_string()), ..Default::default() };
    let mut session = Session::open_with(ctx.session_dir, paths, guards::git_builder(), opts);
    // The toggle rule is `units_on` in `facts` (the lead-only events come before it), so no key is off here.
    let (hooks, dropped) = session.first_party_hooks("zygo-work", "work");
    for line in &dropped {
        (ctx.warn)(line);
    }
    let event = input.event.clone().or_else(|| input.cli_event.clone()).unwrap_or_default();
    let mut out = HookOutput::None;
    for c in &hooks {
        let Outcome::Contributed(Reply::Hook(Some(text))) = session.call(c, Call::Hook { event: event.clone(), payload: input.raw.to_string() })
        else {
            continue;
        };
        if let Some(e) = text.strip_prefix('\n') {
            anyhow::bail!("{e}");
        }
        let v: Value = serde_json::from_str(&text).map_err(|e| anyhow!("plugin hook work: the reply is not JSON: {e}"))?;
        relay_warns(&v, ctx.warn);
        if let Some(m) = zygo_plugin_host::hook_reply::object(v["reply"].clone()) {
            out = HookOutput::Json(Value::Object(m));
        }
    }
    if input.cli_event.is_none() && matches!(input.event.as_deref(), Some("SubagentStop" | "Stop" | "SessionEnd")) && out == HookOutput::None {
        guards::flush_pending_from_hook(input, ctx, paths);
    }
    Ok(out)
}

const MAX_PENDING_PROGRAMS: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PendingFailedBash {
    command: String,
    error_text: String,
}

/// Checks whether live friction capture (`learn.capture`) is active for `sd`.
///
/// Honors team lock (`[learn] capture = false`), then `Overrides::learn_capture`, then `SessionView::learn_capture`
/// (D5, D12).
pub fn learn_capture_enabled(sd: &SessionDir) -> bool {
    match zygo_config::read_team(&sd.root) {
        Err(_) => return false,
        Ok(Some(team))
            if team.get("learn").and_then(toml::Value::as_table).and_then(|t| t.get("capture")).and_then(toml::Value::as_bool) == Some(false) =>
        {
            return false;
        }
        Ok(_) => {}
    }
    if let Some(ov) = Overrides::load(sd).learn_capture {
        return ov;
    }
    SessionView::load(sd).is_ok_and(|v| v.learn_capture)
}

/// Resolves the `learn/` store directory for `ctx` and `paths`, keeping `HookCtx` test isolates off `$HOME`.
pub(crate) fn learn_dir_for(ctx: &HookCtx, paths: &Paths) -> PathBuf {
    let env = Paths::from_env();
    if paths.cache_dir != env.cache_dir {
        paths.learn_dir()
    } else if ctx.usage_db != env.usage_db {
        ctx.usage_db.parent().map_or_else(|| paths.learn_dir(), |p| p.join("learn"))
    } else {
        paths.learn_dir()
    }
}

pub(crate) fn valid_state_key(s: &str) -> bool {
    if !(1..=128).contains(&s.len()) || s.starts_with('.') || s.ends_with('.') {
        return false;
    }
    if !s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')) {
        return false;
    }
    let stem = s.split('.').next().unwrap_or(s).to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

pub(crate) fn ensure_private_dir(dir: &Path) -> anyhow::Result<()> {
    match fs::symlink_metadata(dir) {
        Ok(m) if m.file_type().is_symlink() || !m.file_type().is_dir() => {
            bail!("{}: state directory is not a regular directory", dir.display());
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut b = DirBuilder::new();
            b.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                b.mode(0o700);
            }
            b.create(dir)?;
        }
        Err(e) => return Err(e.into()),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub(crate) fn read_private_file(path: &Path) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return None;
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    let mut f = opts.open(path).ok()?;
    if !f.metadata().ok()?.file_type().is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

pub(crate) fn write_private_json(dir: &Path, file_name: &str, value: &impl Serialize) -> anyhow::Result<()> {
    ensure_private_dir(dir)?;
    let target = dir.join(file_name);
    if let Ok(m) = fs::symlink_metadata(&target)
        && (m.file_type().is_symlink() || !m.file_type().is_file())
    {
        bail!("{}: state file is not a regular file", target.display());
    }
    write_atomic(&target, &serde_json::to_vec(value)?)
}

pub(crate) fn remove_private_file(path: &Path) {
    if let Ok(m) = fs::symlink_metadata(path)
        && !m.file_type().is_symlink()
        && m.file_type().is_file()
    {
        let _ = fs::remove_file(path);
    }
}

pub(crate) fn redact_strings_vec(strings: &mut [String], compiled: &Compiled, policy: &DeadlinePolicy) -> bool {
    if strings.is_empty() {
        return true;
    }
    let mut val = Value::Array(strings.iter().map(|s| Value::String(s.clone())).collect());
    const CAP: usize = 64 * 1024;
    let res = catch_unwind(AssertUnwindSafe(|| {
        let mut cache = SessionCache::new(CachePool::new(CAP, CAP));
        redact(&mut val, compiled, &mut cache, policy)
    }));
    let Ok(Ok(_)) = res else {
        return false;
    };
    let Value::Array(out) = val else {
        return false;
    };
    if out.len() != strings.len() {
        return false;
    }
    for (dst, src) in strings.iter_mut().zip(out) {
        let Value::String(s) = src else {
            return false;
        };
        *dst = s;
    }
    true
}

pub(crate) fn repo_root_for(sd: &SessionDir, cwd: &Path) -> Option<PathBuf> {
    if let Ok(sv) = SessionView::load(sd)
        && let Some(root) = sv.repo_root.filter(|s| !s.is_empty())
    {
        return Some(PathBuf::from(root));
    }
    if git_marker(cwd) {
        return repo::find_checkout(cwd, Instant::now() + repo::bound()).ok().flatten().map(|c| c.top);
    }
    None
}

/// Loads the `RedactionConfig` used for live learning capture, failing closed (`None`) if reading `team.toml`
/// or loading/merging config fails (never falling back to `default_redaction_config()`).
pub fn load_learn_redaction(paths: &Paths, sd: Option<&SessionDir>, repo: Option<&Path>) -> Option<RedactionConfig> {
    let team = match sd {
        Some(sd) => match zygo_config::read_team(&sd.root) {
            Ok(t) => t,
            Err(_) => return None,
        },
        None => None,
    };
    zygo_config::load(&LoadContext { paths: paths.clone(), repo: repo.map(Path::to_path_buf), team }).ok().map(|m| m.config.redaction)
}

/// Resolves the `RedactionConfig` for a hook call: verifies `team.toml` was not dropped from `merged` (`team_loaded`),
/// and loads from `paths` when `merged` is `None`, failing closed (`None`) on any error.
pub(crate) fn resolve_learn_redaction(ctx: &HookCtx, paths: &Paths, repo: Option<&Path>, merged: Option<&Merged>) -> Option<RedactionConfig> {
    if let Some(m) = merged {
        match zygo_config::read_team(&ctx.session_dir.root) {
            Err(_) => return None,
            Ok(Some(_)) if !m.team_loaded => return None,
            Ok(_) => {}
        }
        return Some(m.config.redaction.clone());
    }
    load_learn_redaction(paths, Some(ctx.session_dir), repo)
}

pub(crate) fn compile_redaction(redaction: &RedactionConfig, repo_root: Option<&Path>) -> Option<Compiled> {
    compile_for_repo(redaction, repo_root).ok()
}

/// Records a secret-redacted `cli_correction` event when `learn.capture` is active and a `Bash` command
/// succeeds after an earlier failed `Bash` command of the same base program with no intervening file edit
/// or checkout tree change (D5, D12).
///
/// Fails closed on any secret `block` rule, timeout, or error, and writes nothing when `learn.capture` is off.
pub fn record_cli_correction(input: &HookInput, ctx: &HookCtx, paths: &Paths) -> anyhow::Result<bool> {
    if !learn_capture_enabled(ctx.session_dir) || input.cli_event.is_some() {
        return Ok(false);
    }
    let event = input.event.as_deref();
    if !matches!(event, Some("PostToolUse" | "PostToolUseFailure")) {
        return Ok(false);
    }
    let (agent, _) = agent_of(input)?;
    if !valid_state_key(&agent) {
        return Ok(false);
    }
    let tool = input.tool_name.as_deref().unwrap_or_default();
    let failed = is_hook_failure(input);
    let cli_dir = ctx.session_dir.root.join("learn-state").join("cli");
    let state_file = format!("{agent}.json");
    let state_path = cli_dir.join(&state_file);

    if is_edit_tool(tool) {
        if !failed {
            remove_private_file(&state_path);
        }
        return Ok(false);
    }
    if !tool.eq_ignore_ascii_case("Bash") {
        return Ok(false);
    }
    let Some(command) = input.tool_input.as_ref().and_then(|v| v.get("command")).and_then(Value::as_str) else {
        return Ok(false);
    };
    let Some(program) = base_program(command) else {
        return Ok(false);
    };

    let mut pending: BTreeMap<String, PendingFailedBash> =
        read_private_file(&state_path).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();

    let cwd = cwd_of(input).unwrap_or_else(|_| PathBuf::from("."));
    let repo_root = repo_root_for(ctx.session_dir, &cwd);
    let merged = (ctx.config)(&cwd);
    let policy = DeadlinePolicy::default();

    if failed {
        let Some(redaction_cfg) = resolve_learn_redaction(ctx, paths, repo_root.as_deref(), merged.as_ref()) else {
            return Ok(false);
        };
        let Some(compiled) = compile_redaction(&redaction_cfg, repo_root.as_deref()) else {
            return Ok(false);
        };
        let mut fields = [program, command.to_string(), hook_error_text(input)];
        if !redact_strings_vec(&mut fields, &compiled, &policy) {
            return Ok(false);
        }
        let [prog, cmd, err] = fields;
        if pending.len() >= MAX_PENDING_PROGRAMS
            && !pending.contains_key(&prog)
            && let Some(first_key) = pending.keys().next().cloned()
        {
            pending.remove(&first_key);
        }
        pending.insert(prog, PendingFailedBash { command: cmd, error_text: err });
        write_private_json(&cli_dir, &state_file, &pending)?;
        return Ok(false);
    }

    if is_checkout_tree_change(command) {
        remove_private_file(&state_path);
        return Ok(false);
    }

    let Some(prev) = pending.remove(&program) else {
        return Ok(false);
    };
    if pending.is_empty() {
        remove_private_file(&state_path);
    } else {
        let _ = write_private_json(&cli_dir, &state_file, &pending);
    }

    if prev.command.trim() == command.trim() {
        return Ok(false);
    }
    let Some(redaction_cfg) = resolve_learn_redaction(ctx, paths, repo_root.as_deref(), merged.as_ref()) else {
        return Ok(false);
    };
    let Some(compiled) = compile_redaction(&redaction_cfg, repo_root.as_deref()) else {
        return Ok(false);
    };
    let mut check_succeeded = [command.to_string()];
    if !redact_strings_vec(&mut check_succeeded, &compiled, &policy) {
        return Ok(false);
    }
    if prev.command.trim() == check_succeeded[0].trim() {
        return Ok(false);
    }

    let ts = if ctx.now > 0 { ctx.now } else { now_unix_secs() };
    let ev = FrictionEvent {
        ts,
        session: ctx.session.clone(),
        repo: repo_root.map(|p| p.to_string_lossy().into_owned()),
        kind: FrictionKind::CliCorrection {
            program,
            failed_command: prev.command,
            succeeded_command: check_succeeded.into_iter().next().unwrap_or_default(),
            error_kind: classify_cli_error(&prev.error_text),
        },
    };
    LearnStore::new(learn_dir_for(ctx, paths)).append_redacted(&ev, &compiled, &policy)
}

fn is_edit_tool(tool: &str) -> bool {
    matches!(tool.to_ascii_lowercase().as_str(), "edit" | "write" | "notebookedit" | "multiedit" | "patch")
}

fn is_hook_failure(input: &HookInput) -> bool {
    if input.event.as_deref() == Some("PostToolUseFailure") {
        return true;
    }
    if input.raw.pointer("/tool_response/interrupted").and_then(Value::as_bool) == Some(true)
        || input.raw.get("is_interrupt").and_then(Value::as_bool) == Some(true)
        || input.raw.pointer("/tool_response/is_error").and_then(Value::as_bool) == Some(true)
        || input.raw.get("is_error").and_then(Value::as_bool) == Some(true)
    {
        return true;
    }
    let exit_code = input
        .raw
        .pointer("/tool_response/exitCode")
        .or_else(|| input.raw.pointer("/tool_response/exit_code"))
        .or_else(|| input.raw.get("exitCode"))
        .or_else(|| input.raw.get("exit_code"))
        .and_then(Value::as_i64);
    if exit_code.is_some_and(|c| c != 0) {
        return true;
    }
    input.raw.get("error").and_then(Value::as_str).is_some_and(|s| !s.is_empty())
}

fn hook_error_text(input: &HookInput) -> String {
    let mut parts = Vec::new();
    if let Some(e) = input.raw.get("error").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        parts.push(e);
    }
    if let Some(se) = input.raw.pointer("/tool_response/stderr").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        parts.push(se);
    }
    if let Some(so) = input.raw.pointer("/tool_response/stdout").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        parts.push(so);
    }
    parts.join("\n")
}

fn split_shell_segments(cmd: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut seg: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = cmd.chars().peekable();
    let flush_word = |seg: &mut Vec<String>, word: &mut String, in_word: &mut bool| {
        if *in_word {
            seg.push(std::mem::take(word));
            *in_word = false;
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                in_word = true;
                for q in chars.by_ref() {
                    if q == '\'' {
                        break;
                    }
                    word.push(q);
                }
            }
            '"' => {
                in_word = true;
                while let Some(q) = chars.next() {
                    if q == '"' {
                        break;
                    }
                    if q == '\\'
                        && let Some(&next) = chars.peek()
                        && matches!(next, '"' | '\\' | '$' | '`')
                    {
                        word.push(next);
                        chars.next();
                        continue;
                    }
                    word.push(q);
                }
            }
            '\\' => {
                if let Some(next) = chars.next()
                    && next != '\n'
                {
                    in_word = true;
                    word.push(next);
                }
            }
            ';' | '\n' => {
                flush_word(&mut seg, &mut word, &mut in_word);
                if !seg.is_empty() {
                    out.push(std::mem::take(&mut seg));
                }
            }
            '&' | '|' => {
                if matches!(chars.peek(), Some('&' | '|')) {
                    chars.next();
                }
                flush_word(&mut seg, &mut word, &mut in_word);
                if !seg.is_empty() {
                    out.push(std::mem::take(&mut seg));
                }
            }
            c if c.is_whitespace() => flush_word(&mut seg, &mut word, &mut in_word),
            c => {
                in_word = true;
                word.push(c);
            }
        }
    }
    flush_word(&mut seg, &mut word, &mut in_word);
    if !seg.is_empty() {
        out.push(seg);
    }
    out
}

fn is_env_assign(token: &str) -> bool {
    let Some((name, _)) = token.split_once('=') else {
        return false;
    };
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_file_redirect(word: &str, next: Option<&str>) -> bool {
    let trimmed = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == '&');
    let Some(after) = trimmed.strip_prefix('>') else {
        return false;
    };
    let after = after.strip_prefix('>').unwrap_or(after);
    if after.starts_with('&') || after == "/dev/null" {
        return false;
    }
    if after.is_empty() && next == Some("/dev/null") {
        return false;
    }
    true
}

fn is_checkout_tree_change(command: &str) -> bool {
    for seg in split_shell_segments(command) {
        if seg.iter().enumerate().any(|(i, w)| is_file_redirect(w, seg.get(i + 1).map(String::as_str))) {
            return true;
        }
        let mut idx = 0usize;
        while seg.get(idx).is_some_and(|w| is_env_assign(w)) {
            idx += 1;
        }
        let Some(prog) = seg.get(idx).map(|w| w.rsplit(['/', '\\']).next().unwrap_or(w).to_ascii_lowercase()) else {
            continue;
        };
        let rest = &seg[idx + 1..];
        match prog.as_str() {
            "rm" | "mv" | "cp" | "touch" | "mkdir" | "rmdir" | "truncate" | "tee" | "ln" | "patch" => return true,
            "sed" if rest.iter().any(|a| a == "-i" || a.starts_with("-i") || a == "--in-place" || a.starts_with("--in-place=")) => return true,
            "git" => {
                let sub = rest.iter().find(|a| !a.starts_with('-')).map(|s| s.as_str());
                if matches!(
                    sub,
                    Some(
                        "checkout"
                            | "switch"
                            | "reset"
                            | "restore"
                            | "pull"
                            | "rebase"
                            | "merge"
                            | "cherry-pick"
                            | "revert"
                            | "am"
                            | "apply"
                            | "clean"
                    )
                ) {
                    return true;
                }
                if sub == Some("stash") && !rest.iter().any(|a| matches!(a.as_str(), "list" | "show")) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// The levels in force for `cwd` (§13.1), session overrides included.
fn levels(ctx: &HookCtx, m: &Merged, cwd: &Path) -> BTreeMap<String, String> {
    let p = crate::guards::policy(m, ctx.session_dir, &crate::guards::top(cwd));
    Guard::CONFIGURED.iter().map(|g| (g.name().to_string(), p.level(*g).to_string())).collect()
}

/// The MCP server names of the two navigation plugins (NP§6.3): `act101` and `act-lite`, the plugins of
/// `zygo_plugins::select::NAV_PLUGINS` (`(("zygo", "act-lite"), "act101")`: `act-lite` of the marketplace `zygo`),
/// which this crate does not depend on. The session text names only these plugins (zygo-hooks).
pub const NAV_SERVERS: [&str; 2] = ["act101", "act-lite"];

/// is true (git does not look there either).
fn git_marker(cwd: &Path) -> bool {
    let ceilings: Vec<PathBuf> = std::env::var_os("GIT_CEILING_DIRECTORIES")
        .map(|v| std::env::split_paths(&v).filter_map(|p| p.canonicalize().ok()).collect())
        .unwrap_or_default();
    let across =
        std::env::var("GIT_DISCOVERY_ACROSS_FILESYSTEM").is_ok_and(|v| !matches!(v.to_ascii_lowercase().as_str(), "" | "0" | "false" | "no" | "off"));
    git_marker_in(cwd, &ceilings, across, &device)
}

/// The device id of `p` (unix `st_dev`); none elsewhere, where no boundary is checked.
fn device(p: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(p).ok().map(|m| m.dev())
    }
    #[cfg(not(unix))]
    {
        let _ = p;
        None
    }
}

/// [`git_marker`] with its inputs: the start is always searched; a parent only below every ceiling and, unless
/// `across_fs`, on the start's device (`dev` none for the start: no boundary).
fn git_marker_in(cwd: &Path, ceilings: &[PathBuf], across_fs: bool, dev: &dyn Fn(&Path) -> Option<u64>) -> bool {
    let Some(start) = cwd.ancestors().find_map(|a| a.canonicalize().ok()) else { return false };
    let home = dev(&start);
    start
        .ancestors()
        .enumerate()
        .take_while(|(i, a)| *i == 0 || (!ceilings.iter().any(|c| c == a) && (across_fs || home.is_none() || dev(a) == home)))
        .any(|(_, a)| a.join(".git").exists())
}

/// Lexical normalisation: `.` dropped, `..` pops; no file-system access.
pub(crate) fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// The toggle of the `work` hook, the `[features]` key `work_units` (a key of `PLUGIN_TOGGLES` since PH-24), through
/// `Toggles` (FM§6.1, HC§6.3): `overrides.json`, else the session view, else the config for `cwd`, else on (§17.1).
/// The override is read from `overrides.json` directly, as before (D45); the view is read only when no override gives
/// the value, and the config only when neither gives it.
/// Fast check of the `work_units` toggle from session overrides and `view.json` alone; returns `None` only when
/// neither sets the value and the caller must consult config.
pub fn units_flag(ctx: &HookCtx) -> Option<bool> {
    let ov = Overrides::load(ctx.session_dir);
    if let Some(v) = ov.work_units {
        return Some(v);
    }
    SessionView::load(ctx.session_dir).ok().and_then(|v| v.toggle("work_units"))
}

pub fn units_on(ctx: &HookCtx, cwd: &Path) -> bool {
    let ov = Overrides::load(ctx.session_dir);
    let view_cell = OnceCell::new();
    let view = || view_cell.get_or_init(|| SessionView::load(ctx.session_dir).ok()).as_ref();
    let overrides = || Some(&ov);
    let config = |k: &str| (ctx.config)(cwd).and_then(|m| m.config.features.toggle(k));
    let toggles = Toggles::new(&config, &view, &overrides);
    toggles.key_on("work_units").unwrap_or(true)
}

/// [`units_on`] with the production config lookup, for callers without a `HookCtx` (N26).
pub fn units_on_session(sd: &SessionDir, cwd: &Path) -> bool {
    units_on(&env_ctx(sd), cwd)
}

/// `SessionView.session`, else the session directory's file name (§8.2 step 2).
pub fn session_id(sd: &SessionDir) -> String {
    match SessionView::load(sd) {
        Ok(v) => v.session,
        Err(_) => sd.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

fn valid_segment(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_alphanumeric())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// §13.1: `<source>:<id>[:<part>]`, each segment 1–48 of `[A-Za-z0-9._-]` starting alphanumeric, ≤ 128 bytes.
pub fn valid_unit(s: &str) -> bool {
    let n = s.split(':').count();
    s.len() <= 128 && (2..=3).contains(&n) && s.split(':').all(valid_segment)
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeginArgs {
    pub unit: String,
    pub round: u32,
    pub check: String,
    pub files: Vec<String>,
}

impl BeginArgs {
    /// `work_begin` arguments (§13.3); `check` and `files` optional, unknown keys ignored.
    pub fn parse(v: &Value) -> Result<BeginArgs, String> {
        let unit = v.get("unit").and_then(Value::as_str).ok_or("`unit` must be a string")?;
        if !valid_unit(unit) {
            return Err(format!(
                "`unit` must be <source>:<id>[:<part>], each 1-48 of [A-Za-z0-9._-] starting alphanumeric, at most 128 bytes: `{unit}`"
            ));
        }
        let round = v
            .get("round")
            .and_then(Value::as_u64)
            .filter(|r| *r >= 1)
            .and_then(|r| u32::try_from(r).ok())
            .ok_or("`round` must be an integer from 1")?;
        let check = match v.get("check") {
            None | Some(Value::Null) => String::new(),
            Some(c) => c.as_str().ok_or("`check` must be a string")?.to_string(),
        };
        let files: Vec<String> = match v.get("files") {
            None | Some(Value::Null) => Vec::new(),
            Some(f) => f
                .as_array()
                .ok_or("`files` must be an array of strings")?
                .iter()
                .map(|x| x.as_str().map(String::from).ok_or("`files` must be an array of strings"))
                .collect::<Result<_, _>>()?,
        };
        let a = BeginArgs { unit: unit.to_string(), round, check, files };
        // The limits first: the shape error below repeats the path.
        a.validate()?;
        for f in &a.files {
            let absolute = f.starts_with(['/', '\\']) || f.as_bytes().get(1) == Some(&b':') || Path::new(f).is_absolute();
            if f.is_empty() || absolute || f.split(['/', '\\']).any(|s| s == "..") {
                return Err(format!("`files` must hold repository-relative paths without `..`: `{f}`"));
            }
        }
        Ok(a)
    }

    /// §13.3: `check` ≤ 1,024 bytes, `files` ≤ 64 paths; each path ≤ `MAX_PATH_BYTES` (chosen).
    pub fn validate(&self) -> Result<(), String> {
        if self.check.len() > 1024 {
            return Err("`check` is over 1,024 bytes".into());
        }
        if self.files.len() > 64 {
            return Err("`files` has more than 64 paths".into());
        }
        if self.files.iter().any(|f| f.len() > MAX_PATH_BYTES) {
            return Err(PATH_OVER_4096.into());
        }
        Ok(())
    }
}

/// `None`: `command` does not run `check`; `Some(dir)`: it does, with the `cd` directory if any (§13.3).
pub fn check_dir(command: &str, check: &str) -> Option<Option<String>> {
    let want = check.split_whitespace().collect::<Vec<_>>().join(" ");
    if want.is_empty() {
        return None;
    }
    if command.split_whitespace().collect::<Vec<_>>().join(" ") == want {
        return Some(None);
    }
    let mut rest = command.trim_start();
    let mut dir = None;
    if let Some(after) = rest.strip_prefix("cd")
        && after.starts_with(char::is_whitespace)
    {
        let after = after.trim_start();
        let parsed = match after.chars().next() {
            Some(q @ ('"' | '\'')) => after[1..].find(q).map(|i| (&after[1..1 + i], &after[2 + i..])),
            _ => {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                Some((&after[..end], &after[end..]))
            }
        };
        if let Some((d, tail)) = parsed
            && let Some(r) = tail.trim_start().strip_prefix("&&")
            && r.starts_with(char::is_whitespace)
        {
            // `~` and `$` expand in the shell, not here: such a directory matches no repository.
            if d.starts_with(['~', '$']) {
                return None;
            }
            dir = Some(d.to_string());
            rest = r;
        }
    }
    let mut w: Vec<&str> = rest.split_whitespace().collect();
    if w.last() == Some(&"2>&1") {
        w.pop();
    }
    loop {
        if w.join(" ") == want {
            return Some(dir);
        }
        // An environment word `NAME=value` (R18).
        let var = w.first().and_then(|x| x.split_once('=')).is_some_and(|(n, _)| {
            n.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        });
        if !var {
            return None;
        }
        w.remove(0);
    }
}

#[cfg(test)]
mod git_marker_tests {
    use super::*;

    #[test] // N53 round 3: the `.git` walk stops at a filesystem boundary, at a ceiling, as git does
    fn git_marker_stops_at_boundary_and_ceiling() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let cwd = base.join("mnt/sub");
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::create_dir(base.join(".git")).unwrap();
        let mnt = base.join("mnt");
        let one = |_: &Path| Some(1);
        let mounted = |p: &Path| Some(if p.starts_with(&mnt) { 2 } else { 1 });
        assert!(git_marker_in(&cwd, &[], false, &one));
        assert!(!git_marker_in(&cwd, &[], false, &mounted));
        assert!(git_marker_in(&cwd, &[], true, &mounted), "GIT_DISCOVERY_ACROSS_FILESYSTEM crosses it");
        assert!(git_marker_in(&cwd, &[], false, &|_: &Path| None), "no device ids (Windows): no boundary");
        assert!(!git_marker_in(&cwd, std::slice::from_ref(&mnt), false, &one));
        std::fs::create_dir(cwd.join(".git")).unwrap();
        assert!(git_marker_in(&cwd, std::slice::from_ref(&cwd), false, &mounted), "cwd itself is always searched");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test] // N66 J3: only the ignored user `[[model]]` warning is dropped, not another that starts the same way
    fn only_the_model_warning_is_dropped() {
        let other = "config: [[model]] m: some later warning".to_string();
        let mut w = vec![zygo_config::MODEL_IGNORED.to_string(), other.clone()];
        drop_model_warning(&mut w);
        assert_eq!(w, [other]);
    } // mutation: a prefix match (→ the other warning dropped too)

    #[test]
    fn learn_state_key_and_checkout_change_checks() {
        assert!(valid_state_key("main"));
        assert!(valid_state_key("a590dc80aeb0c1e6b"));
        for bad in ["", ".", "..", ".hidden", "a.", "a/b", "CON", "com1.txt"] {
            assert!(!valid_state_key(bad), "{bad:?}");
        }
        assert!(is_checkout_tree_change("rm -f foo.rs"));
        assert!(is_checkout_tree_change("git checkout -- ."));
        assert!(is_checkout_tree_change("sed -i 's/a/b/' x.txt"));
        assert!(is_checkout_tree_change("echo x > out.txt"));
        assert!(!is_checkout_tree_change("git status"));
        assert!(!is_checkout_tree_change("git stash list"));
        assert!(!is_checkout_tree_change("cargo test > /dev/null"));
    }

    #[test]
    fn learn_redaction_fails_closed_on_malformed_config_or_team_toml() {
        use serde_json::json;
        use zygo_core::hook::HookInput;
        use zygo_core::Agent;
        use zygo_redact::learn::LearnStore;

        let t = tempfile::tempdir().unwrap();
        let paths = Paths {
            config_file: t.path().join("config.toml"),
            cache_dir: t.path().join("cache"),
            data_dir: t.path().join("data"),
            sessions_dir: t.path().join("cache/sessions"),
            marketplaces_dir: t.path().join("cache/marketplaces"),
            plugin_store: t.path().join("data/plugins"),
            approvals_file: t.path().join("data/approvals.toml"),
            usage_db: t.path().join("data/usage.db"),
        };
        let sd = SessionDir::new(paths.sessions_dir.join("S-fail"));
        sd.create().unwrap();
        let agent: Agent = "claude-code".parse().unwrap();
        SessionView { session: "S-fail".into(), agent, learn_capture: true, ..Default::default() }.save(&sd).unwrap();

        let mk_bash = |ev: &str, cmd: &str, err: Option<&str>| {
            let mut v = json!({
                "hook_event_name": ev,
                "tool_name": "Bash",
                "tool_input": { "command": cmd },
                "cwd": t.path(),
            });
            if let Some(e) = err {
                v["error"] = json!(e);
            } else {
                v["tool_response"] = json!({"stdout": "ok", "stderr": ""});
            }
            HookInput::parse(agent, v.to_string().as_bytes()).unwrap()
        };
        let no_cfg = |_: &Path| None;
        let no_item = |_: &Path, _: &Merged| None;
        let warn = |_: &str| {};
        let ctx_none = HookCtx {
            session_dir: &sd,
            session: "S-fail".into(),
            usage_db: paths.usage_db.clone(),
            now: 100,
            config: &no_cfg,
            item: &no_item,
            warn: &warn,
            temp_roots: vec![],
        };

        // 1. Malformed user config.toml -> fail closed (nothing staged, nothing written to learn/).
        std::fs::write(&paths.config_file, "[redaction\n").unwrap();
        assert!(!record_cli_correction(&mk_bash("PostToolUseFailure", "cargo check --bad", Some("bad")), &ctx_none, &paths).unwrap());
        assert!(!sd.root.join("learn-state/cli/claude-code.json").exists(), "malformed config.toml must not stage pending cli state");
        // Even if pending state existed before config became unreadable, succeeding call must fail closed and write nothing.
        let cli_dir = sd.root.join("learn-state/cli");
        std::fs::create_dir_all(&cli_dir).unwrap();
        std::fs::write(cli_dir.join("claude-code.json"), r#"{"command":"cargo check --bad","error_text":"unexpected argument"}"#).unwrap();
        assert!(!record_cli_correction(&mk_bash("PostToolUse", "cargo check", None), &ctx_none, &paths).unwrap());
        assert!(LearnStore::new(paths.learn_dir()).read_all().unwrap().is_empty());

        // Restore valid config.toml.
        std::fs::write(&paths.config_file, "[learn]\ncapture = true\n").unwrap();

        // 2. Malformed team.toml -> learn_capture_enabled is false, and session_config fallback does not bypass fail-closed.
        std::fs::write(sd.root.join("team.toml"), "[learn\n").unwrap();
        assert!(!learn_capture_enabled(&sd), "malformed team.toml must fail closed for learn_capture_enabled");
        let fallback_cfg = |cwd: &Path| session_config(&paths, Some(&sd), Some(cwd.to_path_buf())).0;
        let ctx_fallback = HookCtx { config: &fallback_cfg, ..ctx_none };
        assert!(!record_cli_correction(&mk_bash("PostToolUse", "cargo check --ok", None), &ctx_fallback, &paths).unwrap());
        assert!(LearnStore::new(paths.learn_dir()).read_all().unwrap().is_empty());

        // 3. Valid-TOML team.toml rejected by schema/load (session_config returns Some(local) with team_loaded == false).
        std::fs::write(sd.root.join("team.toml"), "[features.redaction]\nsecrets = \"not-a-bool\"\n").unwrap();
        std::fs::write(cli_dir.join("claude-code.json"), r#"{"command":"cargo check --bad","error_text":"unexpected argument"}"#).unwrap();
        let (fallback_m, _) = session_config(&paths, Some(&sd), None);
        assert!(fallback_m.is_some() && !fallback_m.unwrap().team_loaded);
        assert!(!record_cli_correction(&mk_bash("PostToolUse", "cargo check --ok", None), &ctx_fallback, &paths).unwrap());
        assert!(LearnStore::new(paths.learn_dir()).read_all().unwrap().is_empty());
    }
}
