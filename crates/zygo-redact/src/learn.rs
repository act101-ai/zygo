//! Friction learning store (`0600` JSONL in `0700` `learn/`) and transcript scanner (D4, D5, D12).

use std::collections::HashMap;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zygo_config::{builtin_patterns, RedactionConfig};
use zygo_core::Agent;

use crate::act_lite_store::{read_with, store_path, Lookup};
use crate::cache::{CachePool, SessionCache, SESSION_CAP_BYTES};
use crate::patterns::{compile_with_store, Compiled};
use crate::secret::{redact, DeadlinePolicy};

/// Maximum command length persisted in a `cli_correction` event after secret redaction.
const MAX_COMMAND_BYTES: usize = 1024;
/// Maximum text length persisted in a `guard_friction` summary or `shaper_readback` pattern after secret redaction.
const MAX_FIELD_BYTES: usize = 512;
/// Maximum length of a `content_redaction` token.
const MAX_TOKEN_BYTES: usize = 64;
/// Lookback window (seconds) for an active guard/CLI-friction episode in the same session.
pub const EPISODE_WINDOW_SECS: i64 = 600;
/// Maximum directory recursion depth when discovering transcripts.
const MAX_WALK_DEPTH: usize = 4;

/// Classified cause of a failed CLI invocation (`cli_correction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CliErrorKind {
    UnknownFlag,
    WrongSubcommand,
    MissingArg,
    WrongPath,
    CommandNotFound,
    Other,
}

/// Kind-specific payload of a captured or scanned [`FrictionEvent`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FrictionKind {
    CliCorrection {
        program: String,
        failed_command: String,
        succeeded_command: String,
        error_kind: CliErrorKind,
    },
    ContentRedaction {
        category: String,
        token: String,
        active_episode: bool,
    },
    GuardFriction {
        guard: String,
        level: String,
        tool: String,
        summary: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next_category: Option<String>,
    },
    ShaperReadback {
        command: String,
        shaper: String,
        tool: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pattern: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        range_kind: Option<String>,
    },
}

/// One secret-redacted friction event (D4, D5, D12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrictionEvent {
    pub ts: i64,
    pub session: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(flatten)]
    pub kind: FrictionKind,
}

/// Store for per-session `0600` JSONL friction events inside a `0700` `learn/` folder.
#[derive(Debug, Clone)]
pub struct LearnStore {
    dir: PathBuf,
}

impl LearnStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Validated per-session JSONL file path (`<dir>/<session>.jsonl`).
    pub fn session_file(&self, session: &str) -> anyhow::Result<PathBuf> {
        if !valid_session_id(session) {
            bail!("invalid session id for learn store");
        }
        Ok(self.dir.join(format!("{session}.jsonl")))
    }

    /// Secret-redacts `event` under `compiled` and `policy` and appends it to `<dir>/<session>.jsonl`.
    ///
    /// Fails closed on any secret `block` rule, timeout, or panic: returns `Ok(false)` and writes nothing.
    /// Creates `<dir>` with mode `0700` and the JSONL file with mode `0600` on Unix, refusing symlinks and non-regular files.
    pub fn append_redacted(&self, event: &FrictionEvent, compiled: &Compiled, policy: &DeadlinePolicy) -> anyhow::Result<bool> {
        let path = self.session_file(&event.session)?;
        let Some(redacted) = redact_event(event, compiled, policy) else {
            return Ok(false);
        };
        ensure_private_dir(&self.dir)?;
        let mut line = serde_json::to_string(&redacted).context("serialize friction event")?;
        line.push('\n');
        append_private_file(&path, line.as_bytes())?;
        Ok(true)
    }

    /// Reads all valid [`FrictionEvent`] rows from `<dir>/<session>.jsonl` (`Ok(vec![])` if absent).
    pub fn read_session(&self, session: &str) -> anyhow::Result<Vec<FrictionEvent>> {
        let path = self.session_file(session)?;
        if !path_exists_no_follow(&path)? {
            return Ok(Vec::new());
        }
        read_jsonl_file(&path)
    }

    /// Reads all valid [`FrictionEvent`] rows across every regular `.jsonl` file in `dir`, sorted by `(ts, session)`.
    pub fn read_all(&self) -> anyhow::Result<Vec<FrictionEvent>> {
        match fs::symlink_metadata(&self.dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
            Ok(m) if m.file_type().is_symlink() || !m.file_type().is_dir() => {
                bail!("{}: learn directory is not a regular directory", self.dir.display());
            }
            Ok(_) => {}
        }
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            if !is_regular_file(&path) {
                continue;
            }
            if let Ok(events) = read_jsonl_file(&path) {
                out.extend(events);
            }
        }
        out.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.session.cmp(&b.session)));
        Ok(out)
    }

    /// Returns `true` when `session` already recorded a `guard_friction` or `cli_correction` event within `window_secs` of `now_ts`.
    pub fn has_recent_episode(&self, session: &str, now_ts: i64, window_secs: i64) -> bool {
        let Ok(events) = self.read_session(session) else {
            return false;
        };
        events.iter().any(|ev| {
            matches!(ev.kind, FrictionKind::GuardFriction { .. } | FrictionKind::CliCorrection { .. })
                && ev.ts <= now_ts.saturating_add(60)
                && now_ts.saturating_sub(ev.ts) <= window_secs
        })
    }

    /// Removes all `.jsonl` capture files in `dir` and returns the count deleted.
    pub fn clear(&self) -> anyhow::Result<usize> {
        match fs::symlink_metadata(&self.dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(e.into()),
            Ok(m) if m.file_type().is_symlink() || !m.file_type().is_dir() => {
                bail!("{}: learn directory is not a regular directory", self.dir.display());
            }
            Ok(_) => {}
        }
        let mut removed = 0usize;
        for entry in fs::read_dir(&self.dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) == Some("jsonl") && is_regular_file(&path) {
                fs::remove_file(&path)?;
                removed += 1;
            }
        }
        let _ = fs::remove_dir(&self.dir);
        Ok(removed)
    }

    /// Removes capture files whose latest modification time is strictly older than `cutoff_ts` (Unix seconds).
    pub fn prune_older_than(&self, cutoff_ts: i64) -> anyhow::Result<usize> {
        match fs::symlink_metadata(&self.dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(e.into()),
            Ok(m) if m.file_type().is_symlink() || !m.file_type().is_dir() => {
                bail!("{}: learn directory is not a regular directory", self.dir.display());
            }
            Ok(_) => {}
        }
        let mut removed = 0usize;
        for entry in fs::read_dir(&self.dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                continue;
            }
            let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
            if modified < cutoff_ts && fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        let _ = fs::remove_dir(&self.dir);
        Ok(removed)
    }
}

/// Builds a [`Compiled`] secret matcher from `redaction` plus the local `act-lite` store (if present).
///
/// Fails closed if the `act-lite` store file exists and cannot be read or compiled.
pub fn compile_for_repo(redaction: &RedactionConfig, repo_root: Option<&Path>) -> anyhow::Result<Compiled> {
    compile_for_repo_with(redaction, repo_root, &Lookup::system())
}

/// Like [`compile_for_repo`], using `lookup` to locate the `act-lite` store.
pub fn compile_for_repo_with(redaction: &RedactionConfig, repo_root: Option<&Path>, lookup: &Lookup) -> anyhow::Result<Compiled> {
    let stored = match repo_root {
        None => Vec::new(),
        Some(root) => match read_with(root, lookup) {
            Ok(v) => v,
            Err(e) => match fs::symlink_metadata(store_path(root, lookup)) {
                Err(io) if io.kind() == std::io::ErrorKind::NotFound => Vec::new(),
                _ => return Err(e),
            },
        },
    };
    compile_with_store(redaction, &stored)
}

/// Builds a [`RedactionConfig`] seeded with all built-in secret patterns (`zygo_config::builtin_patterns`).
pub fn default_redaction_config() -> RedactionConfig {
    RedactionConfig { pattern: builtin_patterns(), ..Default::default() }
}

/// Validates that `s` is a single safe filename component (`1..=128` of `[A-Za-z0-9._-]`, not starting with `.`, not a Windows device name).
fn valid_session_id(s: &str) -> bool {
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

fn ensure_private_dir(dir: &Path) -> anyhow::Result<()> {
    match fs::symlink_metadata(dir) {
        Ok(m) if m.file_type().is_symlink() || !m.file_type().is_dir() => {
            bail!("{}: learn directory is not a regular directory", dir.display());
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

fn path_exists_no_follow(path: &Path) -> anyhow::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() || !m.file_type().is_file() => {
            bail!("{}: learn file is not a regular file", path.display());
        }
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_symlink() && m.file_type().is_file())
}

fn append_private_file(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Ok(m) = fs::symlink_metadata(path)
        && (m.file_type().is_symlink() || !m.file_type().is_file())
    {
        bail!("{}: learn file is not a regular file", path.display());
    }
    let mut create_opts = OpenOptions::new();
    create_opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        create_opts.mode(0o600);
    }
    let mut file = match create_opts.open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            // Re-check lstat before reopening to avoid following a symlink raced in before `AlreadyExists`.
            if !is_regular_file(path) {
                bail!("{}: learn file is not a regular file", path.display());
            }
            let mut append_opts = OpenOptions::new();
            append_opts.append(true);
            append_opts.open(path)?
        }
        Err(e) => return Err(e.into()),
    };
    if !file.metadata()?.file_type().is_file() {
        bail!("{}: learn file is not a regular file", path.display());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(bytes)?;
    Ok(())
}

fn read_jsonl_file(path: &Path) -> anyhow::Result<Vec<FrictionEvent>> {
    let f = File::open(path)?;
    if !f.metadata()?.file_type().is_file() {
        bail!("{}: learn file is not a regular file", path.display());
    }
    let reader = BufReader::new(f);
    let mut events = Vec::new();
    for line in reader.lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(ev) = serde_json::from_str::<FrictionEvent>(trimmed) {
            events.push(ev);
        }
    }
    Ok(events)
}

/// Redacts all text fields of `strings` together with `compiled` and `policy`; returns `false` (fail-closed)
/// on any `block` match, timeout, or panic.
fn redact_strings(strings: &mut [&mut String], compiled: &Compiled, policy: &DeadlinePolicy) -> bool {
    if strings.is_empty() {
        return true;
    }
    let mut val = Value::Array(strings.iter().map(|s| Value::String((*s).clone())).collect());
    let res = catch_unwind(AssertUnwindSafe(|| {
        let mut cache = SessionCache::new(CachePool::new(SESSION_CAP_BYTES, SESSION_CAP_BYTES));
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
        **dst = s;
    }
    true
}

fn truncate_bytes(s: &mut String, max_bytes: usize) {
    if s.len() > max_bytes {
        s.truncate(s.floor_char_boundary(max_bytes));
    }
}

fn redact_event(event: &FrictionEvent, compiled: &Compiled, policy: &DeadlinePolicy) -> Option<FrictionEvent> {
    let mut out = event.clone();
    let mut session = out.session.clone();
    let mut repo = out.repo.clone();
    let ok = match &mut out.kind {
        FrictionKind::CliCorrection { program, failed_command, succeeded_command, .. } => {
            let mut fields: Vec<&mut String> = vec![&mut session, program, failed_command, succeeded_command];
            if let Some(r) = repo.as_mut() {
                fields.push(r);
            }
            let ok = redact_strings(&mut fields, compiled, policy);
            if ok {
                truncate_bytes(failed_command, MAX_COMMAND_BYTES);
                truncate_bytes(succeeded_command, MAX_COMMAND_BYTES);
            }
            ok
        }
        FrictionKind::ContentRedaction { category, token, .. } => {
            let mut fields: Vec<&mut String> = vec![&mut session, category, token];
            if let Some(r) = repo.as_mut() {
                fields.push(r);
            }
            let ok = redact_strings(&mut fields, compiled, policy);
            if ok {
                // Ensure only single-word bounded token text is ever stored.
                if let Some(first_word) = token.split_whitespace().next()
                    && first_word.len() != token.len()
                {
                    *token = first_word.to_string();
                }
                truncate_bytes(token, MAX_TOKEN_BYTES);
            }
            ok
        }
        FrictionKind::GuardFriction { guard, level, tool, summary, next_category } => {
            let mut fields: Vec<&mut String> = vec![&mut session, guard, level, tool, summary];
            if let Some(r) = repo.as_mut() {
                fields.push(r);
            }
            if let Some(n) = next_category.as_mut() {
                fields.push(n);
            }
            let ok = redact_strings(&mut fields, compiled, policy);
            if ok {
                truncate_bytes(summary, MAX_FIELD_BYTES);
            }
            ok
        }
        FrictionKind::ShaperReadback { command, shaper, tool, pattern, range_kind } => {
            let mut fields: Vec<&mut String> = vec![&mut session, command, shaper, tool];
            if let Some(r) = repo.as_mut() {
                fields.push(r);
            }
            if let Some(p) = pattern.as_mut() {
                fields.push(p);
            }
            if let Some(rk) = range_kind.as_mut() {
                fields.push(rk);
            }
            let ok = redact_strings(&mut fields, compiled, policy);
            if ok && let Some(p) = pattern.as_mut() {
                truncate_bytes(p, MAX_FIELD_BYTES);
            }
            ok
        }
    };
    if !ok || out.session != session {
        return None;
    }
    out.repo = repo;
    Some(out)
}

// ---- Transcript discovery & CLI-correction extraction (D4) ----

/// Options controlling local Claude Code and OpenCode transcript scanning.
#[derive(Debug, Clone, Default)]
pub struct TranscriptScanOpts {
    /// Roots holding Claude Code transcripts (each typically `~/.claude` or `$CLAUDE_CONFIG_DIR`).
    pub claude_roots: Vec<PathBuf>,
    /// Roots holding OpenCode storage/exports (each typically `~/.local/share/opencode`).
    pub opencode_roots: Vec<PathBuf>,
    /// Filter to transcripts matching this repository root; `None` scans all projects (`--all`).
    pub repo_root: Option<PathBuf>,
    /// Optional inclusive lower bound on event Unix timestamp (seconds).
    pub since_ts: Option<i64>,
}

impl TranscriptScanOpts {
    /// Discovers standard Claude Code and OpenCode directories from the process environment.
    pub fn from_env(repo_root: Option<PathBuf>, since_ts: Option<i64>) -> Self {
        let mut claude_roots = Vec::new();
        let mut opencode_roots = Vec::new();
        for spec in Agent::ALL.into_iter().map(Agent::spec) {
            if let Some(env_var) = spec.config_dir_env {
                if let Some(dir) = std::env::var_os(env_var).filter(|v| !v.is_empty()) {
                    claude_roots.push(PathBuf::from(dir));
                } else if let Some(home) = env_home() {
                    claude_roots.push(home.join(spec.config_dir));
                }
            } else if spec.installed_plugins.is_none() {
                if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
                    opencode_roots.push(PathBuf::from(xdg).join(spec.program));
                } else {
                    #[cfg(unix)]
                    if let Some(home) = env_home() {
                        opencode_roots.push(home.join(".local").join("share").join(spec.program));
                    }
                    #[cfg(windows)]
                    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(dirs::data_local_dir) {
                        opencode_roots.push(local.join(spec.program));
                    }
                }
            }
        }

        Self { claude_roots, opencode_roots, repo_root, since_ts }
    }
}

fn env_home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(dirs::home_dir)
}

/// Scans local Claude Code and OpenCode transcripts for fail-to-succeed `cli_correction` pairs
/// without intervening file edits or checkout tree changes, passing every extracted string through
/// secret redaction (dropping any pair that hits a `block` rule, timeout, or error).
pub fn scan_transcripts(opts: &TranscriptScanOpts, compiled: &Compiled, policy: &DeadlinePolicy) -> anyhow::Result<Vec<FrictionEvent>> {
    let mut events = Vec::new();
    let norm_repo = opts.repo_root.as_deref().map(normalize_path);

    for root in &opts.claude_roots {
        scan_claude_root(root, norm_repo.as_deref(), opts.since_ts, compiled, policy, &mut events);
    }
    for root in &opts.opencode_roots {
        scan_opencode_root(root, norm_repo.as_deref(), opts.since_ts, compiled, policy, &mut events);
    }

    events.sort_by(|a, b| a.ts.cmp(&b.ts).then_with(|| a.session.cmp(&b.session)));
    Ok(events)
}

fn normalize_path(p: &Path) -> PathBuf {
    let lex = lexical_normalize(p);
    if let Ok(c) = zygo_core::paths::canonical(&lex) {
        return c;
    }
    for anc in lex.ancestors().skip(1) {
        if let Ok(c) = zygo_core::paths::canonical(anc)
            && let Ok(rel) = lex.strip_prefix(anc)
        {
            return c.join(rel);
        }
    }
    lex
}

fn lexical_normalize(p: &Path) -> PathBuf {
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

fn path_matches_repo(candidate: &Path, repo_root: &Path) -> bool {
    let cand = normalize_path(candidate);
    cand == repo_root || cand.starts_with(repo_root)
}

fn claude_project_slug(repo_root: &Path) -> String {
    repo_root.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

fn collect_files(root: &Path, ext: &str, depth: usize, skip_dir_names: &[&str], out: &mut Vec<PathBuf>) {
    if depth > MAX_WALK_DEPTH {
        return;
    }
    let Ok(meta) = fs::symlink_metadata(root) else { return };
    if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
        return;
    }
    let Ok(rd) = fs::read_dir(root) else { return };
    let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|x| x.path())).collect();
    entries.sort();
    for p in entries {
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.file_type().is_symlink() {
            continue;
        }
        if m.file_type().is_dir() {
            if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| skip_dir_names.contains(&n)) {
                continue;
            }
            collect_files(&p, ext, depth + 1, skip_dir_names, out);
        } else if m.file_type().is_file() && p.extension().and_then(|e| e.to_str()) == Some(ext) {
            out.push(p);
        }
    }
}

#[derive(Clone)]
struct PendingCall {
    tool: String,
    command: Option<String>,
}

#[derive(Clone)]
struct FailedBash {
    command: String,
    error_text: String,
}

#[derive(Default)]
struct CorrectionTracker {
    /// `(agent_id, base_program)` -> latest failed command awaiting a same-program success.
    pending: HashMap<(String, String), FailedBash>,
}

impl CorrectionTracker {
    fn clear_agent(&mut self, agent_id: &str) {
        self.pending.retain(|(aid, _), _| aid != agent_id);
    }

    #[allow(clippy::too_many_arguments)]
    fn observe_bash(
        &mut self,
        session: &str,
        agent_id: &str,
        repo: Option<&str>,
        ts: i64,
        command: &str,
        failed: bool,
        error_text: &str,
        since_ts: Option<i64>,
        compiled: &Compiled,
        policy: &DeadlinePolicy,
        out: &mut Vec<FrictionEvent>,
    ) {
        let Some(program) = base_program(command) else { return };
        if failed {
            self.pending.insert((agent_id.to_string(), program), FailedBash { command: command.to_string(), error_text: error_text.to_string() });
            return;
        }
        if is_checkout_tree_change(command) {
            self.clear_agent(agent_id);
            return;
        }
        let Some(prev) = self.pending.remove(&(agent_id.to_string(), program.clone())) else {
            return;
        };
        if prev.command.trim() == command.trim() {
            return;
        }
        if since_ts.is_some_and(|cutoff| ts < cutoff) {
            return;
        }
        let mut failed_cmd = prev.command;
        let mut succeeded_cmd = command.to_string();
        let mut err_str = prev.error_text;
        let mut prog_str = program;
        let mut repo_str = repo.map(str::to_string);
        let mut fields: Vec<&mut String> = vec![&mut prog_str, &mut failed_cmd, &mut succeeded_cmd, &mut err_str];
        if let Some(r) = repo_str.as_mut() {
            fields.push(r);
        }
        if !redact_strings(&mut fields, compiled, policy) {
            return;
        }
        if failed_cmd.trim() == succeeded_cmd.trim() {
            return;
        }
        truncate_bytes(&mut failed_cmd, MAX_COMMAND_BYTES);
        truncate_bytes(&mut succeeded_cmd, MAX_COMMAND_BYTES);
        let error_kind = classify_cli_error(&err_str);
        out.push(FrictionEvent {
            ts,
            session: session.to_string(),
            repo: repo_str,
            kind: FrictionKind::CliCorrection { program: prog_str, failed_command: failed_cmd, succeeded_command: succeeded_cmd, error_kind },
        });
    }
}

fn scan_claude_root(
    root: &Path,
    repo_root: Option<&Path>,
    since_ts: Option<i64>,
    compiled: &Compiled,
    policy: &DeadlinePolicy,
    out: &mut Vec<FrictionEvent>,
) {
    let projects = root.join("projects");
    let scan_base = if projects.is_dir() { projects } else { root.to_path_buf() };
    let mut files = Vec::new();
    collect_files(&scan_base, "jsonl", 0, &[], &mut files);
    for path in files {
        scan_claude_file(&path, repo_root, since_ts, compiled, policy, out);
    }
}

fn scan_claude_file(
    path: &Path,
    repo_root: Option<&Path>,
    since_ts: Option<i64>,
    compiled: &Compiled,
    policy: &DeadlinePolicy,
    out: &mut Vec<FrictionEvent>,
) {
    let Ok(f) = File::open(path) else { return };
    if !f.metadata().is_ok_and(|m| m.file_type().is_file()) {
        return;
    }
    let fallback_ts =
        f.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
    let is_subagent_file = path.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()) == Some("subagents");
    let fallback_session = if is_subagent_file {
        path.parent().and_then(|p| p.parent()).and_then(|p| p.file_name()).and_then(|s| s.to_str()).unwrap_or("unknown").to_string()
    } else {
        path.file_stem().and_then(|s| s.to_str()).unwrap_or("unknown").to_string()
    };
    let fallback_agent =
        if is_subagent_file { path.file_stem().and_then(|s| s.to_str()).unwrap_or("subagent").to_string() } else { "main".to_string() };

    let reader = BufReader::new(f);
    let mut entries = Vec::new();
    let mut seen_cwds = Vec::new();
    for line in reader.lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else { continue };
        if let Some(cwd) = v.get("cwd").and_then(Value::as_str) {
            seen_cwds.push(PathBuf::from(cwd));
        }
        entries.push(v);
    }
    if entries.is_empty() {
        return;
    }

    if let Some(want) = repo_root {
        let matched = if !seen_cwds.is_empty() {
            seen_cwds.iter().any(|c| path_matches_repo(c, want))
        } else {
            let want_slug = claude_project_slug(want);
            path.ancestors().any(|a| a.file_name().and_then(|n| n.to_str()) == Some(want_slug.as_str()))
        };
        if !matched {
            return;
        }
    }

    let repo_label: Option<String> =
        seen_cwds.first().map(|p| normalize_path(p).to_string_lossy().into_owned()).or_else(|| repo_root.map(|r| r.to_string_lossy().into_owned()));

    let mut tracker = CorrectionTracker::default();
    let mut calls: HashMap<String, PendingCall> = HashMap::new();
    let mut last_ts = fallback_ts;

    for v in &entries {
        if let Some(t) = v.get("timestamp").and_then(parse_json_timestamp) {
            last_ts = t;
        }
        let session = v.get("sessionId").or_else(|| v.get("session_id")).and_then(Value::as_str).unwrap_or(&fallback_session);
        let agent_id = v.get("agentId").or_else(|| v.get("agent_id")).and_then(Value::as_str).unwrap_or(&fallback_agent);
        let msg = v.get("message").unwrap_or(v);
        let Some(blocks) = msg.get("content").and_then(Value::as_array) else { continue };

        for b in blocks {
            match b.get("type").and_then(Value::as_str) {
                Some("tool_use") => {
                    let Some(name) = b.get("name").and_then(Value::as_str) else { continue };
                    if is_edit_tool(name) {
                        tracker.clear_agent(agent_id);
                        continue;
                    }
                    let Some(id) = b.get("id").and_then(Value::as_str) else { continue };
                    let cmd = if name.eq_ignore_ascii_case("Bash") {
                        b.get("input").and_then(|i| i.get("command")).and_then(Value::as_str).map(str::to_string)
                    } else {
                        None
                    };
                    calls.insert(id.to_string(), PendingCall { tool: name.to_string(), command: cmd });
                }
                Some("tool_result") => {
                    let Some(use_id) = b.get("tool_use_id").and_then(Value::as_str) else { continue };
                    let Some(call) = calls.remove(use_id) else { continue };
                    if is_edit_tool(&call.tool) {
                        tracker.clear_agent(agent_id);
                        continue;
                    }
                    if !call.tool.eq_ignore_ascii_case("Bash") {
                        continue;
                    }
                    let Some(cmd) = call.command else { continue };
                    let (failed, err_text) = claude_result_status(b, v);
                    tracker.observe_bash(session, agent_id, repo_label.as_deref(), last_ts, &cmd, failed, &err_text, since_ts, compiled, policy, out);
                }
                _ => {}
            }
        }
    }
}

fn claude_result_status(block: &Value, entry: &Value) -> (bool, String) {
    let mut texts = Vec::new();
    match block.get("content") {
        Some(Value::String(s)) => texts.push(s.clone()),
        Some(Value::Array(items)) => {
            for it in items {
                if let Some(t) = it.get("text").and_then(Value::as_str) {
                    texts.push(t.to_string());
                }
            }
        }
        _ => {}
    }
    let content = texts.join("\n");
    let tur = entry.get("toolUseResult");
    let tur_err_str = tur.and_then(Value::as_str).filter(|s| s.starts_with("Error:")).map(str::to_string);
    let tur_exit = tur.and_then(|t| t.get("exitCode").or_else(|| t.get("exit_code"))).and_then(Value::as_i64);
    let tur_stderr = tur.and_then(|t| t.get("stderr")).and_then(Value::as_str).unwrap_or("");
    let tur_stdout = tur.and_then(|t| t.get("stdout")).and_then(Value::as_str).unwrap_or("");

    let failed = block.get("is_error").and_then(Value::as_bool) == Some(true)
        || tur.and_then(|t| t.get("is_error")).and_then(Value::as_bool) == Some(true)
        || tur_exit.is_some_and(|code| code != 0)
        || tur_err_str.is_some()
        || has_nonzero_exit_prefix(&content);

    let err_text = if !content.is_empty() {
        if tur_stderr.is_empty() {
            content
        } else {
            format!("{content}\n{tur_stderr}")
        }
    } else if let Some(s) = tur_err_str {
        s
    } else if !tur_stderr.is_empty() {
        tur_stderr.to_string()
    } else {
        tur_stdout.to_string()
    };
    (failed, err_text)
}

fn has_nonzero_exit_prefix(text: &str) -> bool {
    let trimmed = text.trim_start();
    let rest = trimmed.strip_prefix("Error: ").unwrap_or(trimmed);
    let Some(after) = rest.strip_prefix("Exit code ") else { return false };
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<i64>().is_ok_and(|c| c != 0)
}

// ---- OpenCode transcript discovery & parsing ----

fn scan_opencode_root(
    root: &Path,
    repo_root: Option<&Path>,
    since_ts: Option<i64>,
    compiled: &Compiled,
    policy: &DeadlinePolicy,
    out: &mut Vec<FrictionEvent>,
) {
    let storage = root.join("storage");
    if storage.is_dir() {
        scan_opencode_storage(&storage, repo_root, since_ts, compiled, policy, out);
    }

    let mut json_files = Vec::new();
    collect_files(root, "json", 0, &["storage"], &mut json_files);
    for path in json_files {
        scan_opencode_export_json(&path, repo_root, since_ts, compiled, policy, out);
    }

    let mut jsonl_files = Vec::new();
    collect_files(root, "jsonl", 0, &["storage"], &mut jsonl_files);
    for path in jsonl_files {
        scan_opencode_jsonl(&path, repo_root, since_ts, compiled, policy, out);
    }
}

fn scan_opencode_storage(
    storage: &Path,
    repo_root: Option<&Path>,
    since_ts: Option<i64>,
    compiled: &Compiled,
    policy: &DeadlinePolicy,
    out: &mut Vec<FrictionEvent>,
) {
    let session_dir = storage.join("session");
    let mut session_files = Vec::new();
    collect_files(&session_dir, "json", 0, &[], &mut session_files);

    for sf in session_files {
        let Ok(raw) = fs::read_to_string(&sf) else { continue };
        let Ok(sv) = serde_json::from_str::<Value>(&raw) else { continue };
        let Some(session_id) =
            sv.get("id").and_then(Value::as_str).map(str::to_string).or_else(|| sf.file_stem().and_then(|s| s.to_str()).map(str::to_string))
        else {
            continue;
        };
        let directory = sv.get("directory").or_else(|| sv.get("cwd")).and_then(Value::as_str);
        if let Some(want) = repo_root {
            let Some(dir_str) = directory else { continue };
            if !path_matches_repo(Path::new(dir_str), want) {
                continue;
            }
        }
        let repo_label = directory.map(|d| normalize_path(Path::new(d)).to_string_lossy().into_owned());
        let ses_ts = sv.pointer("/time/created").or_else(|| sv.get("created")).and_then(parse_json_timestamp).unwrap_or(0);

        let msg_dir = storage.join("message").join(&session_id);
        let mut msg_files = Vec::new();
        collect_files(&msg_dir, "json", 0, &[], &mut msg_files);
        let mut messages: Vec<(i64, String, Value)> = Vec::new();
        for mf in msg_files {
            let Ok(mraw) = fs::read_to_string(&mf) else { continue };
            let Ok(mv) = serde_json::from_str::<Value>(&mraw) else { continue };
            let msg_id = mv
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| mf.file_stem().and_then(|s| s.to_str()).map(str::to_string))
                .unwrap_or_default();
            let mts = mv.pointer("/time/created").or_else(|| mv.get("created")).and_then(parse_json_timestamp).unwrap_or(ses_ts);
            messages.push((mts, msg_id, mv));
        }
        messages.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let mut tracker = CorrectionTracker::default();
        for (mts, msg_id, mv) in messages {
            let agent_id = mv.get("agent").and_then(Value::as_str).unwrap_or("main");
            let part_dir = storage.join("part").join(&msg_id);
            let mut part_files = Vec::new();
            collect_files(&part_dir, "json", 0, &[], &mut part_files);
            let mut parts: Vec<(i64, String, Value)> = Vec::new();
            for pf in part_files {
                let Ok(praw) = fs::read_to_string(&pf) else { continue };
                let Ok(pv) = serde_json::from_str::<Value>(&praw) else { continue };
                let pid = pv
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| pf.file_stem().and_then(|s| s.to_str()).map(str::to_string))
                    .unwrap_or_default();
                let pts = pv.pointer("/state/time/start").or_else(|| pv.pointer("/time/created")).and_then(parse_json_timestamp).unwrap_or(mts);
                parts.push((pts, pid, pv));
            }
            parts.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            for (pts, _, pv) in parts {
                process_opencode_part(&mut tracker, &session_id, agent_id, repo_label.as_deref(), pts, &pv, since_ts, compiled, policy, out);
            }
        }
    }
}

fn scan_opencode_export_json(
    path: &Path,
    repo_root: Option<&Path>,
    since_ts: Option<i64>,
    compiled: &Compiled,
    policy: &DeadlinePolicy,
    out: &mut Vec<FrictionEvent>,
) {
    let Ok(raw) = fs::read_to_string(path) else { return };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else { return };
    let info = v.get("info").unwrap_or(&v);
    let Some(msgs) = v.get("messages").and_then(Value::as_array) else { return };
    let directory = info.get("directory").or_else(|| info.get("cwd")).and_then(Value::as_str);
    if let Some(want) = repo_root {
        let Some(dir_str) = directory else { return };
        if !path_matches_repo(Path::new(dir_str), want) {
            return;
        }
    }
    let repo_label = directory.map(|d| normalize_path(Path::new(d)).to_string_lossy().into_owned());
    let fallback_session = path.file_stem().and_then(|s| s.to_str()).unwrap_or("session").to_string();
    let session_id = info.get("id").and_then(Value::as_str).unwrap_or(&fallback_session);
    let mut last_ts = info.pointer("/time/created").or_else(|| info.get("created")).and_then(parse_json_timestamp).unwrap_or(0);
    let mut tracker = CorrectionTracker::default();

    for m in msgs {
        let minfo = m.get("info").unwrap_or(m);
        if let Some(t) = minfo.pointer("/time/created").or_else(|| minfo.get("created")).and_then(parse_json_timestamp) {
            last_ts = t;
        }
        let agent_id = minfo.get("agent").and_then(Value::as_str).unwrap_or("main");
        let Some(parts) = m.get("parts").and_then(Value::as_array) else { continue };
        for p in parts {
            let pts = p.pointer("/state/time/start").or_else(|| p.pointer("/time/created")).and_then(parse_json_timestamp).unwrap_or(last_ts);
            process_opencode_part(&mut tracker, session_id, agent_id, repo_label.as_deref(), pts, p, since_ts, compiled, policy, out);
        }
    }
}

fn scan_opencode_jsonl(
    path: &Path,
    repo_root: Option<&Path>,
    since_ts: Option<i64>,
    compiled: &Compiled,
    policy: &DeadlinePolicy,
    out: &mut Vec<FrictionEvent>,
) {
    let Ok(f) = File::open(path) else { return };
    if !f.metadata().is_ok_and(|m| m.file_type().is_file()) {
        return;
    }
    let fallback_session = path.file_stem().and_then(|s| s.to_str()).unwrap_or("session").to_string();
    let mut tracker = CorrectionTracker::default();
    let mut lines = Vec::new();
    let mut seen_dirs = Vec::new();
    for line in BufReader::new(f).lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else { continue };
        if let Some(d) = v.get("directory").or_else(|| v.get("cwd")).and_then(Value::as_str) {
            seen_dirs.push(PathBuf::from(d));
        }
        lines.push(v);
    }
    if let Some(want) = repo_root
        && !seen_dirs.iter().any(|d| path_matches_repo(d, want))
    {
        return;
    }
    let repo_label = seen_dirs.first().map(|d| normalize_path(d).to_string_lossy().into_owned());
    let mut last_ts = 0;
    for v in &lines {
        if let Some(t) = v.get("timestamp").or_else(|| v.pointer("/state/time/start")).and_then(parse_json_timestamp) {
            last_ts = t;
        }
        let session = v.get("sessionID").or_else(|| v.get("session_id")).and_then(Value::as_str).unwrap_or(&fallback_session);
        let agent_id = v.get("agent").and_then(Value::as_str).unwrap_or("main");
        process_opencode_part(&mut tracker, session, agent_id, repo_label.as_deref(), last_ts, v, since_ts, compiled, policy, out);
    }
}

#[allow(clippy::too_many_arguments)]
fn process_opencode_part(
    tracker: &mut CorrectionTracker,
    session: &str,
    agent_id: &str,
    repo: Option<&str>,
    ts: i64,
    part: &Value,
    since_ts: Option<i64>,
    compiled: &Compiled,
    policy: &DeadlinePolicy,
    out: &mut Vec<FrictionEvent>,
) {
    let Some(tool) = part.get("tool").and_then(Value::as_str) else { return };
    if is_edit_tool(tool) {
        let status = part.pointer("/state/status").or_else(|| part.get("status")).and_then(Value::as_str);
        if status != Some("error") {
            tracker.clear_agent(agent_id);
        }
        return;
    }
    if !matches!(tool.to_ascii_lowercase().as_str(), "bash" | "shell") {
        return;
    }
    let state = part.get("state");
    let status = state.and_then(|s| s.get("status")).or_else(|| part.get("status")).and_then(Value::as_str);
    if matches!(status, Some("pending" | "running")) {
        return;
    }
    let cmd = state
        .and_then(|s| s.get("input"))
        .or_else(|| part.get("input"))
        .or_else(|| part.get("args"))
        .and_then(|i| i.get("command"))
        .and_then(Value::as_str);
    let Some(cmd) = cmd else { return };
    let exit_code = state.and_then(|s| s.pointer("/metadata/exit").or_else(|| s.pointer("/metadata/exitCode"))).and_then(Value::as_i64);
    let err_field = state.and_then(|s| s.get("error")).or_else(|| part.get("error")).and_then(Value::as_str).unwrap_or("");
    let output_field = state.and_then(|s| s.get("output")).or_else(|| part.pointer("/result/output")).and_then(Value::as_str).unwrap_or("");
    let failed = status == Some("error") || exit_code.is_some_and(|c| c != 0) || !err_field.is_empty();
    let err_text = match (err_field.is_empty(), output_field.is_empty()) {
        (false, false) => format!("{err_field}\n{output_field}"),
        (false, true) => err_field.to_string(),
        _ => output_field.to_string(),
    };
    tracker.observe_bash(session, agent_id, repo, ts, cmd, failed, &err_text, since_ts, compiled, policy, out);
}

fn is_edit_tool(tool: &str) -> bool {
    matches!(tool.to_ascii_lowercase().as_str(), "edit" | "write" | "notebookedit" | "multiedit" | "patch")
}

// ---- Command parsing & error classification ----

/// Extracts the base program name of a `Bash` command, skipping leading `cd`/`export`/env-assignments and POSIX wrappers.
pub fn base_program(command: &str) -> Option<String> {
    let words = first_command_words(command);
    let mut i = 0usize;
    while let Some(w) = words.get(i) {
        if is_env_assign(w) {
            i += 1;
            continue;
        }
        let base = program_basename(w);
        if matches!(base, "!" | "{" | "}" | "builtin" | "command" | "exec" | "nohup" | "nice" | "sudo" | "doas" | "time" | "stdbuf") {
            i += 1;
            // Skip flags belonging to the wrapper itself.
            while let Some(arg) = words.get(i) {
                if arg == "--" {
                    i += 1;
                    break;
                }
                if !arg.starts_with('-') {
                    break;
                }
                let takes_val = match base {
                    "nice" => matches!(arg.as_str(), "-n" | "--adjustment"),
                    "sudo" | "doas" => matches!(arg.as_str(), "-u" | "-g" | "-C" | "-a" | "--user" | "--group"),
                    "time" => matches!(arg.as_str(), "-f" | "-o" | "--format" | "--output"),
                    "stdbuf" => matches!(arg.as_str(), "-i" | "-o" | "-e" | "--input" | "--output" | "--error"),
                    "exec" => arg == "-a",
                    _ => false,
                };
                i += if takes_val { 2 } else { 1 };
            }
            continue;
        }
        if base == "env" {
            i += 1;
            while let Some(arg) = words.get(i) {
                if arg == "--" {
                    i += 1;
                    break;
                }
                if is_env_assign(arg) {
                    i += 1;
                    continue;
                }
                if !arg.starts_with('-') {
                    break;
                }
                let takes_val = matches!(arg.as_str(), "-u" | "-C" | "--unset" | "--chdir");
                i += if takes_val { 2 } else { 1 };
            }
            continue;
        }
        if base == "timeout" {
            i += 1;
            while let Some(arg) = words.get(i) {
                if arg == "--" {
                    i += 1;
                    break;
                }
                if !arg.starts_with('-') {
                    break;
                }
                let takes_val = matches!(arg.as_str(), "-k" | "-s" | "--kill-after" | "--signal");
                i += if takes_val { 2 } else { 1 };
            }
            // Skip the mandatory duration operand.
            if words.get(i).is_some() {
                i += 1;
            }
            continue;
        }
        if base.is_empty() || base.starts_with('$') || base.starts_with('-') {
            return None;
        }
        return Some(base.to_ascii_lowercase());
    }
    None
}

fn program_basename(token: &str) -> &str {
    token.rsplit(['/', '\\']).next().unwrap_or(token)
}

fn is_env_assign(token: &str) -> bool {
    let Some((name, _)) = token.split_once('=') else {
        return false;
    };
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Splits a shell command into segments at `&&`, `||`, `;`, `|`, `&`, `\n`, returning words of the first
/// meaningful command (skipping leading `cd ... &&`, `pushd ... &&`, `export ... &&` setup segments).
fn first_command_words(command: &str) -> Vec<String> {
    let segments = split_shell_segments(command);
    for seg in &segments {
        let Some(first) = seg.first() else { continue };
        let b = program_basename(first);
        if matches!(b, "cd" | "pushd" | "export" | "unset") && segments.len() > 1 {
            continue;
        }
        return seg.clone();
    }
    Vec::new()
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

/// Conservative detector for `Bash` commands that mutate checkout files or git working tree state.
fn is_checkout_tree_change(command: &str) -> bool {
    for seg in split_shell_segments(command) {
        if seg.iter().any(|w| is_file_redirect(w)) {
            return true;
        }
        let mut idx = 0usize;
        while seg.get(idx).is_some_and(|w| is_env_assign(w)) {
            idx += 1;
        }
        let Some(prog) = seg.get(idx).map(|w| program_basename(w).to_ascii_lowercase()) else {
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

fn is_file_redirect(word: &str) -> bool {
    let trimmed = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == '&');
    let Some(after) = trimmed.strip_prefix('>') else {
        return false;
    };
    let after = after.strip_prefix('>').unwrap_or(after);
    !after.starts_with('&') && !after.contains("/dev/null")
}

/// Classifies CLI failure output into one of the `design.md` §4.4 categories.
pub fn classify_cli_error(error_text: &str) -> CliErrorKind {
    let low = error_text.to_ascii_lowercase();
    if [
        "command not found",
        "no such command",
        "is not recognized as an internal or external command",
        "executable file not found",
        "cannot run program",
    ]
    .iter()
    .any(|pat| low.contains(pat))
    {
        return CliErrorKind::CommandNotFound;
    }
    if [
        "unknown flag",
        "unknown shorthand flag",
        "unknown option",
        "unrecognized option",
        "unrecognized arguments",
        "unexpected argument '-",
        "unexpected argument \"-",
        "invalid option",
        "no such option",
        "flag provided but not defined",
        "does not recognize option",
        "is unknown",
    ]
    .iter()
    .any(|pat| low.contains(pat))
    {
        return CliErrorKind::UnknownFlag;
    }
    if [
        "unknown subcommand",
        "unrecognized subcommand",
        "no such subcommand",
        "invalid subcommand",
        "unknown command",
        "is not a git command",
        "is not a cargo command",
        "no such command",
    ]
    .iter()
    .any(|pat| low.contains(pat))
    {
        return CliErrorKind::WrongSubcommand;
    }
    if [
        "missing argument",
        "missing required",
        "requires a value",
        "value is required for",
        "requires an argument",
        "expected an argument",
        "required arguments were not provided",
        "not enough arguments",
        "option requires an argument",
        "takes 1 argument",
    ]
    .iter()
    .any(|pat| low.contains(pat))
    {
        return CliErrorKind::MissingArg;
    }
    if [
        "no such file or directory",
        "enoent",
        "cannot find the path",
        "cannot open",
        "does not exist",
        "not a directory",
        "pathspec",
        "cannot access",
    ]
    .iter()
    .any(|pat| low.contains(pat))
    {
        return CliErrorKind::WrongPath;
    }
    CliErrorKind::Other
}

/// Parses either a numeric Unix timestamp (seconds or milliseconds) or an RFC 3339 string into Unix seconds.
fn parse_json_timestamp(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().map(|t| if t >= 1_000_000_000_000 { t / 1000 } else { t }),
        Value::String(s) => parse_rfc3339_seconds(s),
        _ => None,
    }
}

fn parse_rfc3339_seconds(s: &str) -> Option<i64> {
    // Expected prefix: YYYY-MM-DDTHH:MM:SS[...](Z|+HH:MM|-HH:MM)
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: i64 = s[5..7].parse().ok()?;
    let day: i64 = s[8..10].parse().ok()?;
    let hour: i64 = s[11..13].parse().ok()?;
    let min: i64 = s[14..16].parse().ok()?;
    let sec: i64 = s[17..19].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    let mut rest = &s[19..];
    if let Some(after_dot) = rest.strip_prefix('.') {
        let frac_end = after_dot.find(|c: char| !c.is_ascii_digit()).unwrap_or(after_dot.len());
        rest = &after_dot[frac_end..];
    }
    let offset_secs: i64 = if rest.is_empty() || rest == "Z" || rest == "z" {
        0
    } else if let Some(sign) = rest.chars().next().filter(|c| *c == '+' || *c == '-') {
        let tz = &rest[1..];
        let (hh, mm) = tz.split_once(':')?;
        let oh: i64 = hh.parse().ok()?;
        let om: i64 = mm.parse().ok()?;
        let mag = oh * 3600 + om * 60;
        if sign == '+' {
            mag
        } else {
            -mag
        }
    } else {
        return None;
    };
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3600 + min * 60 + sec - offset_secs)
}

/// Howard Hinnant's civil-from-epoch algorithm (days since 1970-01-01).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Current UTC Unix timestamp in seconds.
pub fn now_unix_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zygo_config::{Action, RedactionPattern};

    fn test_compiled() -> Compiled {
        let mut cfg = default_redaction_config();
        cfg.pattern.push(RedactionPattern {
            id: "tracer_block".into(),
            pattern: "TRACERBLOCK_[0-9]{6}".into(),
            action: Action::Block,
            description: String::new(),
        });
        crate::compile(&cfg).unwrap()
    }

    #[test]
    fn append_redacted_creates_0700_dir_and_0600_jsonl_and_redacts_or_drops() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("learn");
        let store = LearnStore::new(&dir);
        let compiled = test_compiled();
        let policy = DeadlinePolicy::default();

        // Secret block drops entry without creating dir or file.
        let blocked = FrictionEvent {
            ts: 100,
            session: "s1".into(),
            repo: None,
            kind: FrictionKind::CliCorrection {
                program: "curl".into(),
                failed_command: format!("curl TRACERBLOCK_{}", 123456),
                succeeded_command: "curl --version".into(),
                error_kind: CliErrorKind::Other,
            },
        };
        assert!(!store.append_redacted(&blocked, &compiled, &policy).unwrap());
        assert!(!dir.exists());

        // Secret timeout drops entry cleanly.
        let key = ["sk-", "ant-api03-", &"Ab1_".repeat(24)].concat();
        let timed_out_ev = FrictionEvent {
            ts: 101,
            session: "s1".into(),
            repo: None,
            kind: FrictionKind::GuardFriction {
                guard: "scope".into(),
                level: "enforce".into(),
                tool: "Edit".into(),
                summary: format!("with {key}"),
                next_category: Some("delegate".into()),
            },
        };
        let timeout_policy = DeadlinePolicy { base: std::time::Duration::ZERO, per_mib: std::time::Duration::ZERO, expire_after_scans: Some(1) };
        assert!(!store.append_redacted(&timed_out_ev, &compiled, &timeout_policy).unwrap());
        assert!(!dir.exists());

        // Redact rule replaces secret substring and writes 0700 dir + 0600 file.
        let ev = FrictionEvent {
            ts: 102,
            session: "s1".into(),
            repo: Some("/repo".into()),
            kind: FrictionKind::ShaperReadback {
                command: "cargo test".into(),
                shaper: "cargo-test".into(),
                tool: "result_search".into(),
                pattern: Some(format!("token={key}")),
                range_kind: None,
            },
        };
        assert!(store.append_redacted(&ev, &compiled, &policy).unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(fs::metadata(store.session_file("s1").unwrap()).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let raw = fs::read_to_string(store.session_file("s1").unwrap()).unwrap();
        assert!(!raw.contains(&key));
        assert!(raw.contains("[REDACTED:anthropic_api_key]"));
        let read_back = store.read_all().unwrap();
        assert_eq!(read_back.len(), 1);
    }

    #[test]
    fn append_redacted_checks_act_lite_store_via_compile_for_repo() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let act_cfg = tmp.path().join("act");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(act_cfg.join("secrets")).unwrap();
        let secret_val = ["actval", "-9z8y7x"].concat();
        let store_file = act_cfg.join("secrets").join(format!("{}.env", crate::act_lite_store::project_id(&repo)));
        fs::write(&store_file, format!("MY_SECRET={secret_val}\n")).unwrap();

        let lookup = Lookup {
            env: Box::new(move |k| (k == "ACT_CONFIG_DIR").then(|| act_cfg.as_os_str().to_os_string())),
            home: None,
            known_config: None,
            windows: false,
        };
        let compiled = compile_for_repo_with(&default_redaction_config(), Some(&repo), &lookup).unwrap();
        let store = LearnStore::new(tmp.path().join("learn"));
        let ev = FrictionEvent {
            ts: 200,
            session: "s2".into(),
            repo: None,
            kind: FrictionKind::CliCorrection {
                program: "mycli".into(),
                failed_command: format!("mycli --token {secret_val} --bad"),
                succeeded_command: format!("mycli --token {secret_val}"),
                error_kind: CliErrorKind::UnknownFlag,
            },
        };
        assert!(store.append_redacted(&ev, &compiled, &DeadlinePolicy::default()).unwrap());
        let raw = fs::read_to_string(store.session_file("s2").unwrap()).unwrap();
        assert!(!raw.contains(&secret_val));
        assert!(raw.contains("[REDACTED:act_lite_secret]"));

        // Corrupt act-lite store fails closed at compile_for_repo_with.
        fs::write(&store_file, "BAD LINE WITHOUT EQUALS\n").unwrap();
        assert!(compile_for_repo_with(&default_redaction_config(), Some(&repo), &lookup).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn append_redacted_refuses_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("learn");
        fs::create_dir_all(&dir).unwrap();
        let target = tmp.path().join("outside.jsonl");
        fs::write(&target, "").unwrap();
        std::os::unix::fs::symlink(&target, dir.join("evil.jsonl")).unwrap();

        let store = LearnStore::new(&dir);
        let ev = FrictionEvent {
            ts: 1,
            session: "evil".into(),
            repo: None,
            kind: FrictionKind::ContentRedaction { category: "content_profane".into(), token: "zorblax".into(), active_episode: false },
        };
        assert!(store.append_redacted(&ev, &test_compiled(), &DeadlinePolicy::default()).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "");
    }

    #[test]
    fn base_program_and_error_classification() {
        assert_eq!(base_program("cd /tmp/repo && VAR=1 env -u FOO /usr/bin/cargo clippy --all"), Some("cargo".into()));
        assert_eq!(base_program("timeout 10 pytest -k foo"), Some("pytest".into()));
        assert_eq!(base_program("git status"), Some("git".into()));
        assert_eq!(base_program("  "), None);

        assert_eq!(classify_cli_error("bash: foocmd: command not found"), CliErrorKind::CommandNotFound);
        assert_eq!(classify_cli_error("error: unexpected argument '--nope' found"), CliErrorKind::UnknownFlag);
        assert_eq!(classify_cli_error("git: 'stauts' is not a git command."), CliErrorKind::WrongSubcommand);
        assert_eq!(classify_cli_error("error: a value is required for '--out'"), CliErrorKind::MissingArg);
        assert_eq!(classify_cli_error("cat: missing.txt: No such file or directory"), CliErrorKind::WrongPath);
        assert_eq!(classify_cli_error("something else failed"), CliErrorKind::Other);
    }

    #[test]
    fn scan_transcripts_handles_since_repo_filter_and_secret_in_error_text() {
        let tmp = tempfile::tempdir().unwrap();
        let repo_a = tmp.path().join("repo-a");
        let repo_b = tmp.path().join("repo-b");
        fs::create_dir_all(&repo_a).unwrap();
        fs::create_dir_all(&repo_b).unwrap();
        let cc_a = tmp.path().join("claude/projects/a");
        let cc_b = tmp.path().join("claude/projects/b");
        fs::create_dir_all(&cc_a).unwrap();
        fs::create_dir_all(&cc_b).unwrap();

        let blk = format!("TRACERBLOCK_{}", 654321);
        let a_lines = [
            // Early pair before since_ts:
            json!({"type":"assistant","cwd":repo_a,"sessionId":"s-old","timestamp":"2026-12-10T00:00:00Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"1","name":"Bash","input":{"command":"rg --bad x"}}]}}),
            json!({"type":"user","cwd":repo_a,"sessionId":"s-old","timestamp":"2026-12-10T00:00:01Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"1","is_error":true,"content":"unknown flag --bad"}]}}),
            json!({"type":"assistant","cwd":repo_a,"sessionId":"s-old","timestamp":"2026-12-10T00:00:02Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"2","name":"Bash","input":{"command":"rg x"}}]}}),
            json!({"type":"user","cwd":repo_a,"sessionId":"s-old","timestamp":"2026-12-10T00:00:03Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"2","is_error":false,"content":"ok"}]}}),
            // Error text holds a block secret -> dropped!
            json!({"type":"assistant","cwd":repo_a,"sessionId":"s-old","timestamp":"2026-12-16T05:00:00Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"3","name":"Bash","input":{"command":"npm instll"}}]}}),
            json!({"type":"user","cwd":repo_a,"sessionId":"s-old","timestamp":"2026-12-16T05:00:01Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"3","is_error":true,"content":format!("unknown command {blk}")}]}}),
            json!({"type":"assistant","cwd":repo_a,"sessionId":"s-old","timestamp":"2026-12-16T05:00:02Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"4","name":"Bash","input":{"command":"npm install"}}]}}),
            json!({"type":"user","cwd":repo_a,"sessionId":"s-old","timestamp":"2026-12-16T05:00:03Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"4","is_error":false,"content":"ok"}]}}),
            // Clean pair after since_ts:
            json!({"type":"assistant","cwd":repo_a,"sessionId":"s-old","timestamp":"2026-12-16T06:00:00Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"5","name":"Bash","input":{"command":"pytest --bad-opt"}}]}}),
            json!({"type":"user","cwd":repo_a,"sessionId":"s-old","timestamp":"2026-12-16T06:00:01Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"5","is_error":true,"content":"unrecognized arguments: --bad-opt"}]}}),
            json!({"type":"assistant","cwd":repo_a,"sessionId":"s-old","timestamp":"2026-12-16T06:00:02Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"6","name":"Bash","input":{"command":"pytest -k smoke"}}]}}),
            json!({"type":"user","cwd":repo_a,"sessionId":"s-old","timestamp":"2026-12-16T06:00:03Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"6","is_error":false,"content":"1 passed"}]}}),
        ];
        fs::write(cc_a.join("s-old.jsonl"), a_lines.iter().map(|v| v.to_string()).collect::<Vec<_>>().join("\n")).unwrap();

        let b_lines = [
            json!({"type":"assistant","cwd":repo_b,"sessionId":"s-b","timestamp":"2026-12-16T07:00:00Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"1","name":"Bash","input":{"command":"ls /missing"}}]}}),
            json!({"type":"user","cwd":repo_b,"sessionId":"s-b","timestamp":"2026-12-16T07:00:01Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"1","is_error":true,"content":"No such file or directory"}]}}),
            json!({"type":"assistant","cwd":repo_b,"sessionId":"s-b","timestamp":"2026-12-16T07:00:02Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"2","name":"Bash","input":{"command":"ls ."}}]}}),
            json!({"type":"user","cwd":repo_b,"sessionId":"s-b","timestamp":"2026-12-16T07:00:03Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"2","is_error":false,"content":"ok"}]}}),
        ];
        fs::write(cc_b.join("s-b.jsonl"), b_lines.iter().map(|v| v.to_string()).collect::<Vec<_>>().join("\n")).unwrap();

        let since = parse_rfc3339_seconds("2026-12-15T00:00:00Z").unwrap();
        let filtered = scan_transcripts(
            &TranscriptScanOpts {
                claude_roots: vec![tmp.path().join("claude")],
                opencode_roots: vec![],
                repo_root: Some(repo_a),
                since_ts: Some(since),
            },
            &test_compiled(),
            &DeadlinePolicy::default(),
        )
        .unwrap();
        assert_eq!(filtered.len(), 1);
        assert!(matches!(
            &filtered[0].kind,
            FrictionKind::CliCorrection { program, error_kind: CliErrorKind::UnknownFlag, .. } if program == "pytest"
        ));

        let all = scan_transcripts(
            &TranscriptScanOpts { claude_roots: vec![tmp.path().join("claude")], opencode_roots: vec![], repo_root: None, since_ts: None },
            &test_compiled(),
            &DeadlinePolicy::default(),
        )
        .unwrap();
        assert_eq!(all.len(), 3);
    }
}
