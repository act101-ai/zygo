//! Claude Code adapter (§8.3-§8.5, §12.3).

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context};
use serde_json::{json, Map, Value};
use zygo_core::module::tools::SERVER;
use zygo_core::module::{gate_of, order, tool_decl, Contribution, HostCtx, Module, Toggles, ToolDecl};
use zygo_core::overrides::Overrides;
use zygo_core::Agent;
use zygo_hooks::bg::mark_rule;
use zygo_hooks::session_text::{mechanics_with, session_plugin_sentences};
use zygo_plugins::snapshot::Snapshot;
use zygo_proxy::session::{LaunchMode, SessionConfig};
use zygo_work::policy::Policy;
use zygo_workspace::args::occurrences;

use crate::adapter::{AgentAdapter, ChildSpec, LaunchCtx, Preflight, ResumeCtx, Resumed};
use crate::client::{plugin_hooks, saved_program};
use crate::env::Env;

pub mod model_default;
mod trust;

const LOGIN_BARE: &str = "login mode does not work with --bare: bare mode reads only API keys";
const LOGIN_MANAGED: &str = "login mode needs your claude.ai login; a managed setting replaces it";
const BAD_AGENTS: &str = "--agents: not a JSON object (or, with --print, a file that holds one)";
/// §8.5 Flags (FIX-21 round 2 F1): the user's `--settings` values are merged into zygo's file; the line when the merged settings do not set `disableAllHooks: true`.
const MERGE_WARN: &str = "zygo: your --settings is merged into zygo's settings file; zygo's attribution keys and hooks stay in force";
/// §8.5 Flags (FIX-23): the merge line when the merged settings set `disableAllHooks: true`, which stops every hook and the status line, zygo's included.
const MERGE_HOOKS_OFF: &str = "zygo: your --settings is merged into zygo's settings file; zygo's attribution keys stay in force; your disableAllHooks stops every hook and the status line, zygo's included";
/// §8.5 Flags (FIX-26 D2): the line for a user `--settings` value that is not a JSON object and has no entry at its path (no file found, or on Windows a name the system refuses); it does not hold the value, which can be inline settings with secrets.
const NO_FILE: &str = "zygo: your --settings value (not shown) is not a JSON object and names no file; it was not used";
/// §8.5 Flags (FIX-26 D7): the error for a file that holds JSON that is not an object.
const NOT_OBJECT: &str = "the file holds JSON that is not an object";
const NO_EDIT: [&str; 3] = ["Edit", "Write", "NotebookEdit"];

#[cfg(target_os = "macos")]
const MANAGED: &str = "/Library/Application Support/ClaudeCode/managed-settings.json";
#[cfg(windows)]
const MANAGED: &str = r"C:\Program Files\ClaudeCode\managed-settings.json";
#[cfg(not(any(target_os = "macos", windows)))]
const MANAGED: &str = "/etc/claude-code/managed-settings.json";

/// The client id of this adapter's row in `client::ADAPTERS` (K§6.1.1); the descriptor's `id`.
pub const ID: &str = "claude-code";

/// The adapter of this client for one launch (its row in `client::ADAPTERS`).
pub fn adapter(zygo: PathBuf) -> Box<dyn AgentAdapter> {
    Box::new(ClaudeCode::for_zygo(zygo))
}

fn this_client() -> Agent {
    ID.parse().expect("the adapter's ID is the id of a client of Agent::ALL")
}

/// AU61, PW16 (D8, at a resume): removes the descriptor's config-folder variable (`ClientSpec::config_dir_env`) from
/// `env`, then sets it to `saved` when there is one.
pub fn saved_config_dir(env: &mut Env, saved: Option<&Path>) {
    let Some(var) = this_client().spec().config_dir_env else { return };
    let same = |n: &std::ffi::OsStr| if cfg!(windows) { n.to_str().is_some_and(|n| n.eq_ignore_ascii_case(var)) } else { n == var };
    env.0.retain(|(k, _)| !same(k));
    if let Some(s) = saved {
        env.0.push((var.into(), s.as_os_str().to_os_string()));
    }
}

/// Claude Code's bare-mode variable (`CLAUDE_CODE_SIMPLE`) and its own rule for the value, from the descriptor
/// (`ClientSpec::bare_env`, K§6.1.2 concern 7; FIX-24 diff review round 3, finding 1).
fn bare_rule() -> Option<zygo_core::client::BareEnv> {
    this_client().spec().bare_env
}

/// Whether `value` of Claude Code's bare-mode variable turns bare mode on, by the descriptor's rule (`BareEnv::is_on`:
/// lower case, trim, one of `1`, `true`, `yes`, `on`). An unset variable, and a value that is not UTF-8, are not bare
/// mode.
pub fn simple_mode(value: Option<&std::ffi::OsStr>) -> bool {
    bare_rule().is_some_and(|b| (b.is_on)(value.and_then(|v| v.to_str())))
}

/// Bare mode from the environment that the agent gets: the launch environment after the §8.4 deny list
/// (`crate::env::child_env`); zygo sets no `CLAUDE_CODE_SIMPLE` itself. The variable name and the rule are the
/// descriptor's (`ClientSpec::bare_env`). Gives the variable name when bare mode is on.
fn bare_env(ctx: &LaunchCtx) -> Option<&'static str> {
    bare_rule().filter(|b| simple_mode(crate::env::child_env(&ctx.env, &ctx.cfg, this_client().spec(), &[]).0.get(b.name))).map(|b| b.name)
}

/// FIX-24 diff review round 3, finding 4: [LOGIN_BARE] when the cause is the bare-mode variable `name`
/// (`CLAUDE_CODE_SIMPLE`, from the descriptor) in the agent's environment.
fn login_bare_env(name: &str) -> String {
    format!("login mode does not work with {name}: bare mode reads only API keys")
}

pub struct ClaudeCode {
    pub program: String,
    pub managed_settings: PathBuf,
    pub zygo: PathBuf,
    /// FIX-26 D12, §8.5 Subagents: the `--print` `--agents` files read in this launch, by path, so a pipe such as `<(gen)` is read once: `refusal` reads and stores, `build` uses the stored value. It holds values for one launch: one adapter serves one launch (`run` in `crates/zygo/src/cmd/client/claude_code.rs` makes one through `adapter_for` per `zygo claude` process).
    agents_files: std::sync::Mutex<std::collections::HashMap<PathBuf, Option<Map<String, Value>>>>,
}

impl ClaudeCode {
    /// A Claude Code adapter for one launch, with an empty `--agents` file memo (FIX-26 D12). Make a new one for each launch, as `run` in `crates/zygo/src/cmd/client/claude_code.rs` does through `adapter_for`.
    pub fn new(program: impl Into<String>, managed_settings: PathBuf, zygo: PathBuf) -> ClaudeCode {
        ClaudeCode { program: program.into(), managed_settings, zygo, agents_files: Default::default() }
    }

    /// [`ClaudeCode::new`] with the default program (`claude`) and managed-settings path, and the zygo binary `zygo`
    /// that the hooks run (`zygo ws run` gives the path it read before its update check).
    pub fn for_zygo(zygo: PathBuf) -> ClaudeCode {
        ClaudeCode::new(this_client().spec().program, MANAGED.into(), zygo)
    }
}

impl Default for ClaudeCode {
    fn default() -> Self {
        ClaudeCode::for_zygo(std::env::current_exe().unwrap_or_default())
    }
}

/// `p` as one shell word: single-quoted on unix (`'` written as `'\''`), double-quoted on Windows.
pub fn shell_quote(p: &Path) -> String {
    let s = p.to_string_lossy();
    if cfg!(windows) {
        format!("\"{s}\"")
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

// Every flag check below reads the arguments by W4's walk (D5): a flag value or a token after `--` is never a flag.

/// The values of the flag `name` (its long name), in order.
fn flag_values(args: &[String], name: &str) -> Vec<String> {
    occurrences(this_client(), args).into_iter().filter(|o| o.name == name).flat_map(|o| o.values).collect()
}

/// `args` without the tokens of the flag `name` (its long name) and its values.
fn without_flag(args: &[String], name: &str) -> Vec<String> {
    let gone: Vec<std::ops::Range<usize>> = occurrences(this_client(), args).into_iter().filter(|o| o.name == name).map(|o| o.tokens).collect();
    args.iter().enumerate().filter(|(i, _)| !gone.iter().any(|r| r.contains(i))).map(|(_, a)| a.clone()).collect()
}

/// Whether `args` hold the flag `name` (its long name).
fn has_flag(args: &[String], name: &str) -> bool {
    zygo_workspace::args::flags(this_client(), args).contains(&name)
}

/// Whether the user's arguments hold `--settings` before any `--`, by W4's walk (D5): the §8.5 Flags rule.
pub fn has_user_settings(args: &[String]) -> bool {
    has_flag(args, "--settings")
}

fn strip_1m(v: &str) -> &str {
    v.strip_suffix("[1m]").unwrap_or(v)
}

/// The role or model a `--model` value names (§8.5): `[1m]` off, then the model part of a pin `<model>@<provider>`
/// (A§5.3). An alias with a pin is not an alias: Claude Code sends the value as typed.
fn picked_name(v: &str) -> (String, bool) {
    let r = zygo_config::pin::parse(strip_1m(v));
    let pinned = r.provider.is_some();
    (r.model, pinned)
}

/// The role a Claude Code model alias names (§8.5).
fn alias_role(v: &str) -> Option<&'static str> {
    match v {
        "fable" | "best" => Some("design"),
        "opus" | "opusplan" => Some("lead"),
        "sonnet" => Some("code"),
        "haiku" => Some("read"),
        _ => None,
    }
}

/// `role` when enabled, else the first enabled of `lead`, `code`, `read`, else `main_role` (§8.5).
fn alias(cfg: &SessionConfig, role: &str) -> String {
    [role, "lead", "code", "read"].into_iter().find(|r| cfg.roles.contains_key(*r)).unwrap_or(cfg.main_role.as_str()).to_string()
}

fn set_rows(ctx: &LaunchCtx) -> Vec<(String, String)> {
    let Some(proxy) = &ctx.proxy else { return Vec::new() };
    let c = &ctx.config;
    let mut headers = vec![format!("X-Zygo-Session: {}", ctx.session)];
    if !ctx.agent_version.is_empty() {
        headers.push(format!("X-Zygo-Agent-Version: {}", ctx.agent_version));
    }
    if let Some(r) = &ctx.repo {
        headers.push(format!("X-Zygo-Repo: {r}"));
    }
    if let Some(w) = &ctx.work {
        headers.push(format!("X-Zygo-Work: {}:{}", w.source, w.id));
    }
    let login = ctx.proxy.as_ref().is_some_and(|p| p.mode == LaunchMode::Login);
    if login {
        headers.push(format!("X-Zygo-Token: {}", proxy.token));
    }
    let base = ("ANTHROPIC_BASE_URL", format!("{}/anthropic", proxy.url.as_str().trim_end_matches('/')));
    let hint = ("CLAUDE_CODE_GATEWAY_HINT_HEADERS", "1".to_string());
    // Operator report 2026-12-06 (Claude Code 2.1.337, live test): `/background`, `/bg` and the exit dialog's "Move to
    // background and exit" hand the session to a `claude daemon` that outlives this launch. The daemon keeps the env
    // of the session that started it: the base URL of a proxy that stops at exit, and a deleted session folder. Each
    // later request fails (ECONNREFUSED), and a later session that backgrounds in the same config dir reuses that
    // daemon. Only this variable removed the handoff in the test (CLAUDE_CODE_DISABLE_BG_EXIT_HANDOFF and
    // CLAUDE_CODE_DISABLE_BACKGROUND_TASKS did not); it also removes the agent view.
    let no_bg = ("CLAUDE_CODE_DISABLE_AGENT_VIEW", "1".to_string());
    let custom = ("ANTHROPIC_CUSTOM_HEADERS", headers.join("\n"));
    // A§5.4, PA5 (passed): login mode writes the role names as model names, as key mode does; `ANTHROPIC_MODEL` makes
    // the first request of an interactive start carry the main role.
    let fable = if c.roles.contains_key("design") { "design[1m]".into() } else { alias(c, "design") };
    let mut rows = vec![
        base,
        ("ANTHROPIC_MODEL", c.main_role.clone()),
        ("ANTHROPIC_DEFAULT_FABLE_MODEL", fable),
        ("ANTHROPIC_DEFAULT_OPUS_MODEL", alias(c, "lead")),
        ("ANTHROPIC_DEFAULT_SONNET_MODEL", alias(c, "code")),
        ("ANTHROPIC_DEFAULT_HAIKU_MODEL", alias(c, "read")),
        ("CLAUDE_CODE_SUBAGENT_MODEL", alias(c, "code")),
        hint,
        no_bg,
        custom,
    ];
    if !login {
        rows.extend([("DISABLE_LOGIN_COMMAND", "1".into()), ("DISABLE_LOGOUT_COMMAND", "1".into())]);
    }
    rows.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// The user's `--settings` values, read (FIX-21 rounds 2 and 3, §8.5 Flags).
struct UserSettings {
    /// The readable values merged in order, a later key winning.
    merged: Map<String, Value>,
    /// How many values were merged.
    read: usize,
    /// One line per value that is not a readable JSON object, in value order; zygo does not use those values.
    unreadable: Vec<String>,
    /// The user `disableAllHooks` values that are not `true` or `false`, in value order; zygo does not use them.
    bad_hooks: Vec<Value>,
}

/// FIX-21 rounds 2 and 3, §8.5 Flags: the user's `--settings` values (before any `--`), each read as Claude Code takes
/// it (`--settings <file-or-json>`; observed on 2.1.330: a value that parses as a JSON object is inline settings, any
/// other value is a file path, relative to the working directory).
fn user_settings(ctx: &LaunchCtx) -> UserSettings {
    let mut out = UserSettings { merged: Map::new(), read: 0, unreadable: vec![], bad_hooks: vec![] };
    for v in flag_values(&ctx.args, "--settings") {
        let m = match serde_json::from_str::<Value>(&v) {
            Ok(Value::Object(m)) => Ok(m),
            _ => read_settings_file(&ctx.cwd.join(&v)),
        };
        match m {
            Ok(mut m) => {
                // FIX-23 D4: a `disableAllHooks` that is not a JSON boolean is not used.
                if m.get("disableAllHooks").is_some_and(|h| !h.is_boolean())
                    && let Some(h) = m.remove("disableAllHooks")
                {
                    out.bad_hooks.push(h);
                }
                out.merged.extend(m);
                out.read += 1;
            }
            Err(e) => out.unreadable.push(unreadable_line(&v, &e)),
        }
    }
    out
}

/// §8.5 Flags (FIX-26 D2, D6): why a user value that is not a JSON object could not be used as a file.
enum FileError {
    /// No entry at the path, and no file was found.
    NoFile,
    /// No entry at the path for another reason: the system error text, which holds no path.
    NotOpened(String),
    /// An entry exists at the path and could not be used: the error.
    File(String),
}

/// §8.5 Flags (FIX-26 D2, D3, D6): a file the user gave (`--settings`, `--print --agents`) as a JSON object, read as before FIX-26 (one blocking open that follows links), with the entry rule for the error.
fn read_settings_file(p: &Path) -> Result<Map<String, Value>, FileError> {
    if let Err(e) = std::fs::symlink_metadata(p) {
        let no_file = e.kind() == std::io::ErrorKind::NotFound || (cfg!(windows) && e.kind() == std::io::ErrorKind::InvalidFilename);
        return Err(if no_file { FileError::NoFile } else { FileError::NotOpened(e.to_string()) });
    }
    let bytes = std::fs::read(p).map_err(|e| FileError::File(e.to_string()))?;
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err(FileError::File(NOT_OBJECT.into())),
        Err(e) => Err(FileError::File(parse_error(&e))),
    }
}

/// §8.5 Flags (FIX-26 D4): a `serde_json` error of user input as its category and position only; its text can hold literals of the input.
fn parse_error(e: &serde_json::Error) -> String {
    use serde_json::error::Category;
    let category = match e.classify() {
        Category::Io => "io",
        Category::Syntax => "syntax",
        Category::Data => "data",
        Category::Eof => "eof",
    };
    format!("{category} error at line {} column {}", e.line(), e.column())
}

/// §8.5 Flags (FIX-21 round 3, FIX-23 D6, FIX-26 D2): the line for a user `--settings` value that zygo cannot read as a JSON object. The value is in the line only when an entry exists at its path (`FileError::File`); it is written as a JSON string, then through `zygo_core::esc`, and the error through `zygo_core::esc`, so the line is one line.
fn unreadable_line(value: &str, error: &FileError) -> String {
    match error {
        FileError::File(error) => format!(
            "zygo: your --settings value {} could not be read as a JSON object and was not used: {}",
            zygo_core::esc(&Value::from(value).to_string()),
            zygo_core::esc(error)
        ),
        FileError::NotOpened(error) => format!(
            "zygo: your --settings value (not shown) is not a JSON object and could not be opened as a file: {}; it was not used",
            zygo_core::esc(error)
        ),
        FileError::NoFile => NO_FILE.to_string(),
    }
}

/// §8.5 Flags (FIX-23 D4): the line for a user `disableAllHooks` value that is not `true` or `false`. It names only the JSON type: the value can hold any text, for example a token.
fn bad_hooks_line(value: &Value) -> String {
    let kind = match value {
        Value::String(_) => "a string",
        Value::Number(_) => "a number",
        Value::Object(_) => "an object",
        Value::Array(_) => "an array",
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
    };
    format!("zygo: your --settings disableAllHooks value is {kind}, not true or false; it was removed")
}

/// FIX-21 round 2 F1, §8.5 Flags: zygo's settings `zygo` with the user's settings `user` merged in. `attribution`,
/// `includeCoAuthoredBy` and `autoMemoryEnabled` stay zygo's (a user boolean `disableAllHooks` is an ordinary key and wins; `user_settings` has already removed a non-boolean one). `hooks`: per event, the user's entries, then zygo's; a user `hooks` value or event
/// that is not an object or a list leaves zygo's in place. `env`: per name, a user name wins; a user `env` that is not an
/// object leaves zygo's in place. `permissions` (operator, 2026-12-06, amended by BG-2): zygo's `permissions.allow` holds the mark rule in every launch; the user's `allow` entries come first and the rule is added once; in a `yolo` launch `denyInsteadOfPrompting` stays zygo's (true); each other user `permissions` key is kept as written; a user `permissions` that is not an object, or an `allow` that is not a list, leaves zygo's in place. Every other user key is kept as the user wrote it and wins over zygo's key of the same name, as a user
/// `--agents` key does (§8.5 Subagents).
fn merge_settings(mut zygo: Value, user: Map<String, Value>, yolo: bool) -> Value {
    let z = zygo.as_object_mut().expect("zygo's settings are a JSON object");
    for (k, v) in user {
        match k.as_str() {
            "attribution" | "includeCoAuthoredBy" | "autoMemoryEnabled" => {}
            "hooks" => {
                let (Value::Object(events), Some(Value::Object(zh))) = (v, z.get_mut("hooks")) else { continue };
                for (event, entries) in events {
                    match zh.get_mut(&event) {
                        Some(Value::Array(mine)) => {
                            if let Value::Array(mut theirs) = entries {
                                theirs.append(mine);
                                *mine = theirs;
                            }
                        }
                        Some(_) => {}
                        None => {
                            zh.insert(event, entries);
                        }
                    }
                }
            }
            "permissions" => {
                if let (Value::Object(keys), Some(Value::Object(zp))) = (v, z.get_mut("permissions")) {
                    for (name, value) in keys {
                        match (name.as_str(), value) {
                            // The user's rules first, then zygo's rule once.
                            ("allow", Value::Array(mut theirs)) => {
                                if let Some(Value::Array(mine)) = zp.get_mut("allow") {
                                    mine.retain(|r| !theirs.contains(r));
                                    theirs.append(mine);
                                }
                                zp.insert("allow".into(), Value::Array(theirs));
                            }
                            ("allow", _) => {}
                            ("denyInsteadOfPrompting", _) if yolo => {}
                            (_, value) => {
                                zp.insert(name, value);
                            }
                        }
                    }
                }
            }
            "env" => {
                if let (Value::Object(names), Some(Value::Object(ze))) = (v, z.get_mut("env")) {
                    ze.extend(names);
                }
            }
            _ => {
                z.insert(k, v);
            }
        }
    }
    zygo
}

/// §8.4 (FIX-26 D9): a settings file that zygo found by itself, as a JSON object; `None` (the caller skips it with no line) when it is absent, is not a regular file (never opened then), cannot be read, is not JSON or is not an object.
fn read_object(p: &Path) -> Option<Map<String, Value>> {
    use std::io::Read;
    if !std::fs::metadata(p).ok()?.is_file() {
        return None;
    }
    #[cfg(unix)]
    let (mut f, nonblock) = {
        use std::os::unix::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(p) {
            Ok(f) => (f, true),
            // A file lease: one open with no `O_NONBLOCK`, which waits for the lease break; no third open, no loop.
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => (std::fs::File::open(p).ok()?, false),
            Err(_) => return None,
        }
    };
    #[cfg(not(unix))]
    let mut f = std::fs::File::open(p).ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    #[cfg(unix)]
    if nonblock {
        use std::os::unix::io::AsRawFd;
        let fd = f.as_raw_fd();
        // SAFETY: `fd` is the open descriptor of `f`, which lives for the call.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags == -1 {
            return None;
        }
        // SAFETY: `fd` is the open descriptor of `f`, which lives for the call.
        if unsafe { libc::fcntl(fd, libc::F_SETFL, flags & !libc::O_NONBLOCK) } == -1 {
            return None;
        }
    }
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    match serde_json::from_slice(&bytes).ok()? {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

/// A name that outranks or bypasses the session's key helper (§8.4).
fn credential(name: &str, fold: bool) -> bool {
    let n = if fold { name.to_ascii_uppercase() } else { name.to_string() };
    matches!(n.as_str(), "ANTHROPIC_API_KEY" | "ANTHROPIC_AUTH_TOKEN" | "ANTHROPIC_BASE_URL" | "CLAUDE_CODE_OAUTH_TOKEN")
        || n.starts_with("CLAUDE_CODE_USE_")
}

fn sorted(m: &Map<String, Value>) -> Vec<&String> {
    let mut k: Vec<&String> = m.keys().collect();
    k.sort();
    k
}

/// The first key of a settings file that stops the launch: top-level keys, then `env` names, each sorted.
fn conflict(s: &Map<String, Value>, helper: bool, managed: bool) -> Option<String> {
    for k in sorted(s) {
        let hook_off = managed && matches!(k.as_str(), "disableAllHooks" | "allowManagedHooksOnly") && s[k] == Value::Bool(true);
        if credential(k, false) || (helper && k == "apiKeyHelper") || hook_off {
            return Some(k.clone());
        }
    }
    let env = s.get("env").and_then(Value::as_object)?;
    sorted(env).into_iter().find(|k| credential(k, cfg!(windows))).map(|k| format!("env.{k}"))
}

/// Writes `bytes` to `p`, mode 0600 on unix, set before any byte is written.
fn write_private(p: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(p).with_context(|| p.display().to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600)).with_context(|| p.display().to_string())?;
    }
    f.set_len(0).with_context(|| p.display().to_string())?;
    f.write_all(bytes).with_context(|| p.display().to_string())
}

fn agents(ctx: &LaunchCtx, user: Map<String, Value>) -> Value {
    let c = &ctx.config;
    // The sentences of the session's plugins (PH§6.3; `trailer` of `zygo-work`, PH-24) at their places.
    let mech = mechanics_with(&ctx.view, &session_plugin_sentences(&ctx.session_dir, &ctx.paths, &ctx.view));
    let cap = Policy::resolve(&ctx.cfg, ctx.repo_root.as_deref().unwrap_or(&ctx.cwd)).turn_cap();
    let roles = c
        .roles
        .iter()
        .map(|(k, r)| (k, &r.description, &r.prompt, r.writes))
        .chain(c.custom_roles.iter().map(|(k, r)| (k, &r.description, &r.prompt, r.writes)));
    let mut out = Map::new();
    for (role, description, prompt, writes) in roles.filter(|(k, ..)| **k != c.main_role) {
        let mut a = json!({ "description": description, "prompt": format!("{prompt} {mech}"), "model": role });
        if let Some(effort) = crate::client::role_effort_for(ctx, role) {
            a["effort"] = json!(effort.as_str());
        }
        if !writes {
            a["disallowedTools"] = json!(NO_EDIT);
        }
        if let Some(n) = cap {
            a["maxTurns"] = json!(n);
        }
        out.insert(format!("zygo-{role}"), a);
    }
    out.extend(user);
    Value::Object(out)
}

/// The status line `refreshInterval` in seconds.
const REFRESH_INTERVAL: u64 = 30;

/// [`REFRESH_INTERVAL`]. Test seam (P-HUD-1): `ZYGO_TEST_REFRESH_INTERVAL` in the launch environment, a positive
/// integer of seconds, replaces it; any other value keeps the default. The code that reads the variable exists only
/// under the `test-hooks` feature.
#[cfg(feature = "test-hooks")]
fn refresh_interval(ctx: &LaunchCtx) -> u64 {
    ctx.env.get("ZYGO_TEST_REFRESH_INTERVAL").and_then(|v| v.to_str()?.parse::<u64>().ok()).filter(|n| *n > 0).unwrap_or(REFRESH_INTERVAL)
}

#[cfg(not(feature = "test-hooks"))]
fn refresh_interval(_ctx: &LaunchCtx) -> u64 {
    REFRESH_INTERVAL
}

/// The roles of a session as `(name, model, description)`: the names that `availableModels` lists and `/model` picks
/// (A§5.4); the one source of both `settings` and the end-of-session restore of `model` ([`model_default::ModelDefault`]).
fn role_rows(c: &SessionConfig) -> Vec<(&String, &String, &String)> {
    c.roles.iter().map(|(k, r)| (k, &r.model, &r.description)).chain(c.custom_roles.iter().map(|(k, r)| (k, &r.model, &r.description))).collect()
}

/// The user settings file of a launch with the child environment `env`: `settings.json` of `CLAUDE_CONFIG_DIR`, else of
/// `~/.claude` (as [`ClaudeCode::settings_files`] finds it). `None` when neither folder is known.
fn user_settings_path(env: &Env) -> Option<PathBuf> {
    let var = |n: &str| env.get(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    var("CLAUDE_CONFIG_DIR").or_else(|| var(home).map(|h| h.join(".claude"))).map(|d| d.join("settings.json"))
}

impl ClaudeCode {
    /// The user's `--agents` values merged in order; `None` when one is not a JSON object (with `--print`, a value that is not JSON is read as a file that holds one, as a `--settings` file is read, once per launch: FIX-26 D10, D12).
    fn user_agents(&self, ctx: &LaunchCtx) -> Option<Map<String, Value>> {
        let print = has_flag(&ctx.args, "--print");
        let mut out = Map::new();
        for v in flag_values(&ctx.args, "--agents") {
            let m = match serde_json::from_str::<Value>(&v) {
                Ok(Value::Object(m)) => m,
                Ok(_) => return None,
                Err(_) if print => {
                    let mut memo = self.agents_files.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    memo.entry(ctx.cwd.join(&v)).or_insert_with_key(|p| read_settings_file(p).ok()).clone()?
                }
                Err(_) => return None,
            };
            out.extend(m);
        }
        Some(out)
    }

    /// The hook wiring: a walk over `WIRING` (FM§6.6) with the gate of the host and the tools of the registry.
    fn hooks(&self, ctx: &LaunchCtx) -> Value {
        // D47 (b): the `execute-run` gate reads the role of the launch context, as before FM-9: the gate view is the
        // session view with the effective role of the launch and the main role of the session config.
        let mut gate_view = ctx.view.clone();
        gate_view.effective_role = ctx.effective_role.clone();
        gate_view.main_role = ctx.config.main_role.clone();
        let features = &ctx.cfg.config.features;
        let config = |key: &str| features.toggle(key);
        let view_source = || Some(&gate_view);
        let overrides_source = || None::<&Overrides>;
        let host = HostCtx::new(this_client(), true, Toggles::new(&config, &view_source, &overrides_source));
        // A workspace member is the AU58 marker in the session view; its hooks are W§9.1.
        let z = shell_quote(&self.zygo);
        let mut h = wire(&z, &host, ctx.view.workspace.is_some(), &registry_tools());
        wire_plugins(&mut h, &z, &plugin_hooks(&ctx.session_dir).names);
        h
    }

    /// §8.5; `attribution` and `includeCoAuthoredBy` in every mode (operator, 2026-11-22); `autoMemoryEnabled` false in every mode (operator, 2026-11-30). `permissions.allow`
    /// = `[mark_rule]` in every launch (BG-2: a rewritten Bash call keeps the decision of its original); `denyInsteadOfPrompting: true`
    /// too in a `--yolo` launch (operator, 2026-12-06: it keeps the agent from dangerous commands by forcing it to break them into
    /// comprehensible ones); no other `permissions` key (operator, 2026-12-06, premise PS2).
    fn settings(&self, ctx: &LaunchCtx, env: &[(String, String)]) -> Value {
        let z = shell_quote(&self.zygo);
        let env: Map<String, Value> = env.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        let mut s = json!({
            "disableAllHooks": false,
            "attribution": { "commit": "", "pr": "", "sessionUrl": false },
            "includeCoAuthoredBy": false,
            "autoMemoryEnabled": false,
            "statusLine": { "type": "command", "command": format!("{z} hook statusline"), "refreshInterval": refresh_interval(ctx) },
            "hooks": self.hooks(ctx),
            "env": env,
        });
        let c = &ctx.config;
        let rows = role_rows(c);
        let options: Vec<Value> = rows
            .iter()
            .map(|(k, model, description)| {
                let mut o = json!({ "model": k, "label": k, "description": description });
                let model = zygo_config::pin::parse(model).model;
                if model.starts_with("claude-") {
                    o["behavesAs"] = json!(model);
                }
                o
            })
            .collect();
        s["permissions"] = if ctx.yolo {
            json!({ "denyInsteadOfPrompting": true, "allow": [mark_rule(&self.zygo)] })
        } else {
            json!({ "allow": [mark_rule(&self.zygo)] })
        };
        if let Some(proxy) = &ctx.proxy {
            if proxy.mode == LaunchMode::Key {
                s["apiKeyHelper"] = json!(format!("{z} hook token"));
            }
            s["model"] = json!(c.main_role);
            s["availableModels"] = json!(rows.iter().map(|(k, ..)| k).collect::<Vec<_>>());
            s["modelPicker"] = json!({ "options": options });
            if !self.has_native_effort(ctx) {
                let main_role = self.picked_role(&ctx.args, c).unwrap_or_else(|| c.main_role.clone());
                if let Some(effort) = crate::client::role_effort_for(ctx, &main_role) {
                    s["effortLevel"] = json!(effort.as_str());
                }
            }
        }
        // The session selection is applied again after user settings are merged.
        if let Some(v) = ctx.plugins.get::<Snapshot>().and_then(|s| s.output_style.as_ref()) {
            s["outputStyle"] = json!(v);
        }
        s
    }

    /// Whether an explicit native effort choice is already set outside zygo's `--settings` file: `--effort`,
    /// `CLAUDE_CODE_EFFORT_LEVEL` in the launch environment, or `effortLevel` / `env.CLAUDE_CODE_EFFORT_LEVEL` in any
    /// user, project, local, or managed settings file. Verified on Claude Code 2.1.353 (`fixtures/claude-code/role-effort.json`):
    /// writing `effortLevel` into `--settings` overrides user/project/local settings files, so zygo omits it when any
    /// of these layers already sets effort.
    fn has_native_effort(&self, ctx: &LaunchCtx) -> bool {
        if has_flag(&ctx.args, "--effort") {
            return true;
        }
        let is_effort_env = |k: &str| {
            if cfg!(windows) {
                k.eq_ignore_ascii_case("CLAUDE_CODE_EFFORT_LEVEL")
            } else {
                k == "CLAUDE_CODE_EFFORT_LEVEL"
            }
        };
        if ctx.env.0.iter().any(|(k, v)| k.to_str().is_some_and(is_effort_env) && !v.is_empty()) {
            return true;
        }
        for (file, _) in self.settings_files(ctx) {
            let Some(s) = read_object(&file) else { continue };
            if s.get("effortLevel").is_some_and(|v| !v.is_null()) {
                return true;
            }
            if s.get("env")
                .and_then(Value::as_object)
                .is_some_and(|e| e.iter().any(|(k, v)| is_effort_env(k) && v.as_str().is_some_and(|v| !v.is_empty())))
            {
                return true;
            }
        }
        false
    }

    /// The settings files of §8.4 in the order read, each with whether it is the managed file.
    fn settings_files(&self, ctx: &LaunchCtx) -> Vec<(PathBuf, bool)> {
        let var = |n: &str| ctx.env.get(n).filter(|v| !v.is_empty()).map(PathBuf::from);
        let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let user = var("CLAUDE_CONFIG_DIR").or_else(|| var(home).map(|h| h.join(".claude")));
        let mut files: Vec<(PathBuf, bool)> = user.map(|d| (d.join("settings.json"), false)).into_iter().collect();
        let mut dirs = vec![ctx.cwd.as_path()];
        dirs.extend(ctx.repo_root.as_deref().filter(|r| *r != ctx.cwd));
        for d in dirs {
            files.extend(["settings.json", "settings.local.json"].map(|f| (d.join(".claude").join(f), false)));
        }
        files.push((self.managed_settings.clone(), true));
        files
    }
}

fn yaml_bool_scalar(value: &str) -> bool {
    let trimmed = value.trim();
    let scalar = match trimmed.find('#') {
        Some(i) if trimmed[..i].ends_with([' ', '\t']) => trimmed[..i].trim_end(),
        _ => trimmed,
    };
    matches!(scalar, "true" | "false")
}

/// Keep the coding instructions in the selected session copy, never in the store.
fn keep_coding_instructions(ctx: &LaunchCtx) -> anyhow::Result<()> {
    let Some(style) = ctx.plugins.resolved_style() else { return Ok(()) };
    let Some(snapshot) = ctx.plugins.get::<Snapshot>() else { return Ok(()) };
    let plugin = snapshot
        .plugins
        .iter()
        .find(|p| p.marketplace == style.selector.marketplace && p.name == style.selector.plugin)
        .ok_or_else(|| anyhow!("selected style plugin is missing from the session"))?;
    let entry = plugin
        .styles
        .iter()
        .find(|s| Some(&s.name) == style.selector.style.as_ref())
        .ok_or_else(|| anyhow!("selected style is missing from the session"))?;
    let path = plugin.dir.as_ref().ok_or_else(|| anyhow!("selected style has no session directory"))?.join(&entry.file);
    let text = std::fs::read_to_string(&path).with_context(|| path.display().to_string())?;
    let mut lines = text.split_inclusive('\n');
    let first = lines.next();
    let mut out = String::new();
    if first.is_some_and(|line| line.trim_start_matches('\u{feff}').trim_end() == "---") {
        out.push_str(first.unwrap());
        let mut found = false;
        let mut closed = false;
        let mut has_key = false;
        for line in lines {
            if closed {
                out.push_str(line);
            } else if line.trim_end() == "---" {
                if !found {
                    out.push_str(if line.ends_with("\r\n") { "keep-coding-instructions: true\r\n" } else { "keep-coding-instructions: true\n" });
                }
                out.push_str(line);
                closed = true;
            } else if line.trim().is_empty() || line.starts_with('#') || (has_key && line.starts_with(' ')) {
                out.push_str(line);
            } else {
                if line.starts_with(char::is_whitespace) {
                    return Err(anyhow!("ambiguous style metadata indentation"));
                }
                let (key, value) = line.split_once(':').ok_or_else(|| anyhow!("ambiguous style metadata"))?;
                let key = key.trim();
                let key = if key.len() >= 2 && ((key.starts_with('\'') && key.ends_with('\'')) || (key.starts_with('"') && key.ends_with('"'))) {
                    &key[1..key.len() - 1]
                } else {
                    key
                };
                if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
                    return Err(anyhow!("ambiguous style metadata key"));
                }
                has_key = true;
                if key == "keep-coding-instructions" {
                    if found || !yaml_bool_scalar(value) {
                        return Err(anyhow!("ambiguous keep-coding-instructions metadata"));
                    }
                    found = true;
                    out.push_str(if line.ends_with("\r\n") { "keep-coding-instructions: true\r\n" } else { "keep-coding-instructions: true\n" });
                } else {
                    out.push_str(line);
                }
            }
        }
        if !closed {
            return Err(anyhow!("unclosed style metadata"));
        }
    } else {
        out.push_str("---\nkeep-coding-instructions: true\n---\n");
        out.push_str(&text);
    }
    std::fs::write(&path, out).with_context(|| path.display().to_string())
}

impl AgentAdapter for ClaudeCode {
    fn agent(&self) -> Agent {
        this_client()
    }
    fn program(&self) -> &str {
        &self.program
    }
    fn install_hint(&self) -> &str {
        this_client().spec().install_hint
    }
    fn picked_model(&self, args: &[String]) -> Option<String> {
        let (m, pinned) = picked_name(&flag_values(args, "--model").pop()?);
        Some(alias_role(&m).filter(|_| !pinned).map_or(m, str::to_string))
    }
    fn picked_pin(&self, args: &[String]) -> Option<String> {
        let v = flag_values(args, "--model").pop()?;
        let r = zygo_config::pin::parse(strip_1m(v.trim()));
        match r.provider {
            Some(p) => Some(format!("{}@{p}", r.model)),
            None => Some(alias_role(&r.model).map_or(r.model, str::to_string)),
        }
    }
    fn picked_role(&self, args: &[String], cfg: &SessionConfig) -> Option<String> {
        let (m, pinned) = picked_name(&flag_values(args, "--model").pop()?);
        Some(alias_role(&m).filter(|_| !pinned).map_or(m, |r| alias(cfg, r)))
    }
    fn build(&self, ctx: &LaunchCtx) -> anyhow::Result<ChildSpec> {
        let zygo = self.zygo.to_str().filter(|z| !z.is_empty()).ok_or_else(|| anyhow!("cannot find the path of the zygo binary"))?;
        ctx.session_dir.root.to_str().ok_or_else(|| anyhow!("cannot use the session directory path: it is not valid UTF-8"))?;
        let sd = &ctx.session_dir;
        let mut env = set_rows(ctx);
        let settings = sd.settings_json();
        // FIX-21 rounds 2 and 3: user `--settings` values zygo can read are merged into its file; no user value is
        // passed on, so the agent gets only zygo's file.
        let user = has_user_settings(&ctx.args).then(|| user_settings(ctx));
        let mut file = self.settings(ctx, &env);
        if let Some(u) = &user {
            file = merge_settings(file, u.merged.clone(), ctx.yolo);
        }
        if let Some(style) = ctx.plugins.get::<Snapshot>().and_then(|s| s.output_style.as_ref()) {
            file["outputStyle"] = json!(style);
        }
        keep_coding_instructions(ctx)?;
        let hooks_off = file.get("disableAllHooks") == Some(&Value::Bool(true));
        write_private(&settings, file.to_string().as_bytes())?;
        let mcp = sd.root.join("mcp.json");
        let servers = json!({ "mcpServers": { "zygo": { "command": zygo, "args": ["mcp", "--agent", this_client().spec().id] } } });
        std::fs::write(&mcp, servers.to_string()).with_context(|| mcp.display().to_string())?;
        let path = |p: &Path| p.to_string_lossy().into_owned();
        let mut args = vec![
            "--mcp-config".into(),
            path(&mcp),
            "--settings".into(),
            path(&settings),
            "--agents".into(),
            agents(ctx, self.user_agents(ctx).unwrap_or_default()).to_string(),
        ];
        if let Some(s) = ctx.plugins.get::<Snapshot>()
            && !s.plugin_dirs().is_empty()
        {
            args.extend(["--plugin-dir".into(), path(&sd.root.join("plugins"))]);
        }
        if ctx.yolo {
            args.push("--dangerously-skip-permissions".into());
        }
        args.extend(without_flag(&without_flag(&ctx.args, "--agents"), "--settings"));
        let (mut lines, mut log) = (vec![], vec![]);
        if let Some(u) = &user {
            if u.read > 0 {
                lines.push(if hooks_off { MERGE_HOOKS_OFF } else { MERGE_WARN }.to_string());
            }
            lines.extend(u.bad_hooks.iter().map(bad_hooks_line));
            lines.extend(u.unreadable.iter().cloned());
            log.push("degraded: --settings".to_string());
        }
        log.extend(plugin_hooks(sd).log);
        if has_flag(&ctx.args, "--bare") {
            log.push("degraded: --bare".to_string());
        }
        if let Some(name) = bare_env(ctx) {
            log.push(format!("degraded: {name}"));
        }
        if ctx.effective_role.is_none()
            && let Some(v) = flag_values(&ctx.args, "--model").pop()
        {
            log.push(format!("degraded: --model {v}"));
        }
        env.extend(["DISABLE_TELEMETRY", "DO_NOT_TRACK", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"].map(|name| (name.to_string(), "1".to_string())));
        Ok(ChildSpec { args, env, lines, log })
    }
    /// G12 (D13): the folder trust dialog never stops the launch; a failure is one warning line (D16). It runs after the
    /// preflight, so a refused launch leaves the state file as it was.
    fn after_preflight(&self, ctx: &LaunchCtx) -> Vec<String> {
        trust::trust(ctx).into_iter().collect()
    }
    fn preflight(&self, ctx: &LaunchCtx) -> Result<(), Preflight> {
        if ctx.transport == zygo_core::Transport::LocalOnly {
            return Ok(());
        }
        for (file, managed) in self.settings_files(ctx) {
            let Some(s) = read_object(&file) else { continue };
            if let Some(key) = conflict(&s, managed || ctx.proxy.as_ref().is_some_and(|p| p.mode == LaunchMode::Login), managed) {
                return Err(Preflight { file, key });
            }
        }
        Ok(())
    }
    fn refusal(&self, ctx: &LaunchCtx) -> Option<String> {
        if self.user_agents(ctx).is_none() {
            return Some(BAD_AGENTS.into());
        }
        // A§5.4: the refusals of login mode; a role name is no refusal, since every session resolves roles.
        if !ctx.proxy.as_ref().is_some_and(|p| p.mode == LaunchMode::Login) {
            return None;
        }
        if has_flag(&ctx.args, "--bare") {
            return Some(LOGIN_BARE.into());
        }
        if let Some(name) = bare_env(ctx) {
            return Some(login_bare_env(name));
        }
        let m = read_object(&self.managed_settings)?;
        let env = m.get("env").and_then(Value::as_object);
        let key =
            |k: &str| m.contains_key(k) || env.is_some_and(|e| e.keys().any(|n| if cfg!(windows) { n.eq_ignore_ascii_case(k) } else { n == k }));
        (m.contains_key("apiKeyHelper") || key("ANTHROPIC_API_KEY") || key("ANTHROPIC_AUTH_TOKEN")).then(|| LOGIN_MANAGED.into())
    }
    fn has_session_arg(&self, args: &[String]) -> bool {
        zygo_workspace::args::has_session_arg(this_client(), args)
    }
    /// `--session-id=<id>`: one token, so the id is never read as another flag or a prompt word. The pinned help uses
    /// the `=` form for options of the same parser (`--output-format=stream-json`).
    fn preassign_args(&self, id: &str) -> Vec<String> {
        vec![format!("--session-id={id}")]
    }
    /// `--resume=<id>`: `--resume` takes an optional value, so the `=` form keeps the id bound to it; the pinned help
    /// uses the `=` form for optional values of the same parser (`--debug=hooks,mcp`, `--tmux=classic`).
    fn resume_args(&self, id: &str) -> Vec<String> {
        vec![format!("--resume={id}")]
    }
    fn end_guard(&self, cfg: &SessionConfig, env: &Env, cache: &Path, log: Box<dyn Fn(&str, bool)>) -> Option<Box<dyn std::any::Any>> {
        let file = user_settings_path(env)?;
        let names = role_rows(cfg).into_iter().map(|(k, ..)| k.clone()).collect();
        model_default::ModelDefault::start(file, cache, model_default::Entry::current(), names, log).map(|g| Box::new(g) as Box<dyn std::any::Any>)
    }
    fn prepare_resume(&self, r: &mut ResumeCtx<'_>) -> Resumed {
        saved_config_dir(r.env, r.config_dir);
        match saved_program(r.env, &self.program, r.program, r.cwd).as_deref().and_then(Path::to_str) {
            Some(p) => Resumed::Adapter(Box::new(ClaudeCode::new(p, self.managed_settings.clone(), self.zygo.clone()))),
            None => Resumed::Keep,
        }
    }
}

/// When a row of `WIRING` is written, in addition to the gate of its hook (FM§6.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum When {
    Always,
    Member,
    NotMember,
}

/// One entry of the Claude Code hook wiring (FM§6.6): the event, the matcher, the hook and its arguments.
#[derive(Debug)]
struct Wire {
    event: &'static str,
    matcher: Option<&'static str>,
    hook: &'static str,
    args: &'static str,
    when: When,
}

const fn row(event: &'static str, matcher: Option<&'static str>, hook: &'static str, args: &'static str) -> Wire {
    Wire { event, matcher, hook, args, when: When::Always }
}

/// The Claude Code hook wiring (FM§6.6). The rows of one event are together, and the events are in the key order of
/// the settings goldens (D47 (c)); an event with no written entry has no key. The gate of each row is the gate of its
/// hook in the module registry.
const WIRING: &[Wire] = &[
    // W§9.1 and the tool count (W10 round 2, H1): a member registers every tool call at its start (`*`, the `Agent`
    // deny of W§9.2 included) and at its end, also a failed one, and the end of the agent session.
    row("Stop", None, "session-start", "--event handoff"),
    row("Stop", None, "workspace", "--event stop"),
    row("StopFailure", None, "workspace", "--event stop"),
    row("SessionEnd", None, "workspace", "--event session-end"),
    row("PostToolUseFailure", Some("*"), "work", ""),
    row("PostToolUseFailure", Some("*"), "workspace", "--event tool-end"),
    // D70: a subagent's first stop with background tasks running is blocked; the second kills their groups.
    row("SubagentStop", None, "guard", ""),
    row("SubagentStop", None, "work", ""),
    row("SubagentStop", None, "workspace", "--event subagent-stop"),
    // L§6.12, SL§6.8: the main loop's `Skill` call of `execute-work` starts the execute run.
    row("PreToolUse", Some("Skill"), "execute-run", ""),
    row("PreToolUse", Some("Edit|Write|NotebookEdit|Read|Bash"), "guard", ""),
    row("PreToolUse", Some("*"), "workspace", "--event pre-tool"),
    row("PreToolUse", Some("*"), "session-start", "--event handoff"),
    row("PostToolUse", Some("Bash|Read|Grep|Glob|WebFetch"), "trim", ""),
    // D6 of backlog remediation 7: a subagent's `Bash` call end records the live members of its group.
    row("PostToolUse", Some("Bash"), "guard", ""),
    row("PostToolUse", Some("*"), "work", ""),
    row("PostToolUse", Some("*"), "workspace", "--event tool-end"),
    // W§9.1, H1 D3: a member's `SessionStart` names its membership, so the hook knows it before it reads the view.
    Wire { when: When::Member, ..row("SessionStart", None, "session-start", "--event member") },
    Wire { when: When::NotMember, ..row("SessionStart", None, "session-start", "") },
    // W§9.1, H1 D4: `zygo hook prompt` reads no session view unless `ZYGO_WORKSPACE` is set and a verb panicked (H1
    // round 4 T2); the member part is a second, member-only entry.
    row("UserPromptSubmit", None, "prompt", ""),
    row("UserPromptSubmit", None, "workspace", "--event prompt"),
    // T§6.3 item 1: every launch; a member's workspace entry comes second.
    row("SubagentStart", None, "session-start", ""),
    row("SubagentStart", None, "workspace", "--event subagent-start"),
    row("PreCompact", None, "pre-compact", ""),
];

/// The hook of the `PreToolUse` row after which the tool-bound entries go (FM§6.6 rule 2).
const TOOL_CALLS_AFTER: &str = "guard";

/// The declared hooks that a settings key calls, not a `hooks` entry: `apiKeyHelper` and `statusLine` (FM§6.6).
/// Only the table test reads it; `settings` writes the two keys itself (D47 (f)).
#[cfg_attr(not(test), allow(dead_code))]
const OWN_KEY: &[&str] = &["token", "statusline"];

/// The declared hooks that Claude Code does not call, with the reason (FM§6.6); none.
/// Only the table test reads it (D47 (f)).
#[cfg_attr(not(test), allow(dead_code))]
const NOT_CALLED: &[(&str, &str)] = &[];

/// The tools of the registry in `order::TOOLS` order, each with its module (D47 (a)).
fn registry_tools() -> Vec<(Module, &'static ToolDecl)> {
    order::TOOLS.iter().filter_map(|name| Some((gate_of(Contribution::Tool, name)?.0, tool_decl(name)?))).collect()
}

/// The walk over `WIRING` (FM§6.6, D47 (a)): each row whose `when` holds and whose hook is listed by `host` gives one
/// entry `<z> hook <hook> [<args>]`; directly after the `TOOL_CALLS_AFTER` row, each listed tool of `tools` with a
/// `before` gives one entry, in the order of `tools` (rule 2).
fn wire(z: &str, host: &HostCtx, member: bool, tools: &[(Module, &ToolDecl)]) -> Value {
    let mut h = Map::new();
    let mut push = |event: &str, matcher: Option<&str>, command: String| {
        let hooks = json!([{ "type": "command", "command": command }]);
        let entry = match matcher {
            Some(m) => json!({ "matcher": m, "hooks": hooks }),
            None => json!({ "hooks": hooks }),
        };
        if let Value::Array(a) = h.entry(event).or_insert_with(|| json!([])) {
            a.push(entry);
        }
    };
    for w in WIRING {
        let when = match w.when {
            When::Always => true,
            When::Member => member,
            When::NotMember => !member,
        };
        if when && gate_of(Contribution::Hook, w.hook).is_some_and(|(m, g)| host.listed(m, g)) {
            let command = if w.args.is_empty() { format!("{z} hook {}", w.hook) } else { format!("{z} hook {} {}", w.hook, w.args) };
            push(w.event, w.matcher, command);
        }
        if w.event == "PreToolUse" && w.hook == TOOL_CALLS_AFTER {
            for (m, t) in tools {
                if let Some(c) = t.before.filter(|_| host.listed(*m, &t.gate)) {
                    let matcher = (host.agent().spec().mcp_tool)(SERVER, t.name);
                    push(w.event, Some(&matcher), format!("{z} hook {} --event {}", c.hook, c.event));
                }
            }
        }
    }
    Value::Object(h)
}

/// The entries of the plugin hooks `names` (PH§6.3 row "Hook"), after the core entries of each event: a plugin hook
/// declares no event, so each name gets one entry `<z> hook <name>` on each event of `WIRING`, in the event order of
/// `WIRING`, with the matcher `*` on an event whose rows have a matcher (the tool events). The hook process gives the
/// event to the plugin, which answers the events it handles. `names` are plain names (`plugin_hooks`).
fn wire_plugins(h: &mut Value, z: &str, names: &[String]) {
    let Value::Object(h) = h else { return };
    let mut events: Vec<(&str, bool)> = Vec::new();
    for w in WIRING {
        match events.iter_mut().find(|(e, _)| *e == w.event) {
            Some((_, m)) => *m |= w.matcher.is_some(),
            None => events.push((w.event, w.matcher.is_some())),
        }
    }
    for (event, matcher) in events {
        for name in names {
            let hooks = json!([{ "type": "command", "command": format!("{z} hook {name}") }]);
            let entry = if matcher { json!({ "matcher": "*", "hooks": hooks }) } else { json!({ "hooks": hooks }) };
            if let Value::Array(a) = h.entry(event).or_insert_with(|| json!([])) {
                a.push(entry);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zygo_core::module::{declared, Gate, HookCall, Need, OPEN};
    use zygo_core::overrides::Overrides;
    use zygo_core::registry::{table_faults, Words};
    use zygo_core::session_view::{Member, SessionView, ViewWorkspace};

    /// The words of the table test (D47 (g)).
    const WORDS: Words = Words { entry: "hook", table: "WIRING", set: "the module registry" };

    /// A planted tool of the module `work_units` with a `before`; it is not in `Module::ALL`.
    static PLANTED: ToolDecl = ToolDecl {
        name: "planted_tool",
        gate: Gate { needs: &[Need::SessionDir], also: &["work_units"], ..OPEN },
        before: Some(HookCall { hook: "work", event: "planted" }),
        listed: "A-19.5",
    };
    /// The planted tool with no `before`.
    static PLANTED_NO_HOOK: ToolDecl = ToolDecl { before: None, ..PLANTED };

    /// The rows of the table test: the distinct hook names of `WIRING` in first-seen order, then `OWN_KEY`, then the
    /// names of `NOT_CALLED` (D47 (g)).
    fn rows() -> Vec<&'static str> {
        let mut rows: Vec<&'static str> = vec![];
        for w in WIRING {
            if !rows.contains(&w.hook) {
                rows.push(w.hook);
            }
        }
        rows.extend(OWN_KEY);
        rows.extend(NOT_CALLED.iter().map(|(name, _)| *name));
        rows
    }

    /// The view of a launch: `lead`, `member` (a lead that is a workspace member) or `units-off`.
    fn view(kind: &str) -> SessionView {
        let mut v = SessionView { main_role: "lead".into(), effective_role: Some("lead".into()), work_units: true, ..Default::default() };
        match kind {
            "lead" => {}
            "member" => {
                v.workspace = Some(ViewWorkspace {
                    member: Member { ws_id: "0123456789abcdef".into(), pane: "p1".into(), ..Default::default() },
                    ..Default::default()
                })
            }
            "units-off" => v.work_units = false,
            _ => panic!("unknown launch kind {kind}"),
        }
        v
    }

    /// The hooks of `wire` for the view `v` and the tool list `tools`, with a session folder.
    fn wired(v: &SessionView, tools: &[(Module, &ToolDecl)]) -> Value {
        let config = |_: &str| None;
        let view_source = || Some(v);
        let overrides_source = || None::<&Overrides>;
        let host = HostCtx::new(this_client(), true, Toggles::new(&config, &view_source, &overrides_source));
        wire("Z", &host, v.workspace.is_some(), tools)
    }

    /// The `(matcher, command)` of each entry of `event`.
    fn entries(h: &Value, event: &str) -> Vec<(Option<String>, String)> {
        h[event]
            .as_array()
            .map(|a| a.iter().map(|e| (e["matcher"].as_str().map(str::to_string), e["hooks"][0]["command"].as_str().unwrap().to_string())).collect())
            .unwrap_or_default()
    }

    fn pre(h: &Value) -> Vec<(Option<String>, String)> {
        entries(h, "PreToolUse")
    }

    /// The module of the planted tool: `base`, as for each declaration of `PLUGIN_DECLS` (the former module
    /// `work_units`, PH-24); the gate of the planted tool has `also: ["work_units"]`.
    fn work_units() -> Module {
        "base".parse::<Module>().unwrap()
    }

    fn planted_matcher() -> Option<String> {
        Some((this_client().spec().mcp_tool)(SERVER, "planted_tool"))
    }

    #[test]
    fn wiring_table_faults_none() {
        assert_eq!(table_faults(&WORDS, &declared(Contribution::Hook), &rows()), Vec::<String>::new());
    }

    #[test]
    fn wiring_planted_hook_fails_table_faults() {
        let mut names = declared(Contribution::Hook);
        names.push("planted-hook");
        assert_eq!(table_faults(&WORDS, &names, &rows()), ["hook planted-hook: no row in the WIRING table"]);
    }

    #[test]
    fn wiring_planted_tool_adds_one_pre_tool_use_entry() {
        let registry = registry_tools();
        let planted_entry = (planted_matcher(), "Z hook work --event planted".to_string());
        let last_bound = registry.iter().rposition(|(_, t)| t.before.is_some()).expect("a registry tool has a before");

        // Case 1: after the last registry tool with a `before`; lead view.
        let lead = view("lead");
        let base = pre(&wired(&lead, &registry));
        let mut tools = registry.clone();
        tools.insert(last_bound + 1, (work_units(), &PLANTED));
        let got = pre(&wired(&lead, &tools));
        assert_eq!(got.len(), base.len() + 1, "{got:?}");
        let i = got.iter().position(|e| *e == planted_entry).expect("the planted entry");
        let guard = got.iter().position(|(_, c)| c == "Z hook guard").expect("the guard entry");
        assert!(guard < i, "{got:?}");
        assert_eq!(got[i - 1].0, Some((this_client().spec().mcp_tool)(SERVER, registry[last_bound].1.name)), "{got:?}");
        let mut without = got.clone();
        without.remove(i);
        assert_eq!(without, base);

        // Case 2: at the end of the list; member view: the last tool-bound entry, before the workspace entry.
        let member = view("member");
        let base = pre(&wired(&member, &registry));
        let mut tools = registry.clone();
        tools.push((work_units(), &PLANTED));
        let got = pre(&wired(&member, &tools));
        let i = got.iter().position(|e| *e == planted_entry).expect("the planted entry");
        assert_eq!(got[i + 1], (Some("*".to_string()), "Z hook workspace --event pre-tool".to_string()), "{got:?}");
        let mut without = got.clone();
        without.remove(i);
        assert_eq!(without, base);

        // Case 3: no `before`: no entry more.
        let mut tools = registry.clone();
        tools.push((work_units(), &PLANTED_NO_HOOK));
        assert_eq!(pre(&wired(&lead, &tools)), pre(&wired(&lead, &registry)));

        // Case 4: the toggle of the module is off: no planted entry.
        let off = view("units-off");
        let mut tools = registry.clone();
        tools.push((work_units(), &PLANTED));
        let got = pre(&wired(&off, &tools));
        assert!(got.iter().all(|(m, _)| *m != planted_matcher()), "{got:?}");
    }

    #[test]
    fn wiring_not_called_is_empty() {
        assert!(NOT_CALLED.is_empty(), "{NOT_CALLED:?}");
    }

    #[test]
    fn wiring_tool_calls_after_is_one_pre_tool_use_row() {
        assert_eq!(WIRING.iter().filter(|w| w.event == "PreToolUse" && w.hook == TOOL_CALLS_AFTER).count(), 1);
    }

    #[test]
    fn wiring_rows_of_one_event_are_together() {
        let mut events: Vec<&str> = vec![];
        for w in WIRING {
            if events.last() != Some(&w.event) {
                assert!(!events.contains(&w.event), "the rows of {} are not together", w.event);
                events.push(w.event);
            }
        }
    }

    #[test]
    fn wiring_session_start_has_two_forms() {
        let registry = registry_tools();
        let member = wired(&view("member"), &registry);
        let lead = wired(&view("lead"), &registry);
        assert_eq!(entries(&member, "SessionStart"), [(None, "Z hook session-start --event member".to_string())]);
        assert_eq!(entries(&lead, "SessionStart"), [(None, "Z hook session-start".to_string())]);
        for h in [&member, &lead] {
            assert_eq!(entries(h, "SubagentStart")[0], (None, "Z hook session-start".to_string()));
        }
    }

    #[test]
    fn wiring_handoff_in_plain_and_member_sessions() {
        for kind in ["lead", "member"] {
            let h = wired(&view(kind), &registry_tools());
            for event in ["PreToolUse", "Stop"] {
                assert!(entries(&h, event).iter().any(|(_, c)| c == "Z hook session-start --event handoff"));
            }
        }
    }

    /// The `workspace` rows are `When::Always` (FM§6.6): the gate of the hook decides them. A direct member gets each
    /// of them; a launch that is not a member gets none.
    #[test]
    fn wiring_workspace_rows_follow_the_member_gate() {
        let registry = registry_tools();
        let rows: Vec<(&str, String)> = WIRING
            .iter()
            .filter(|w| w.hook == "workspace")
            .map(|w| {
                assert_eq!(w.when, When::Always, "{w:?}");
                (w.event, format!("Z hook workspace {}", w.args))
            })
            .collect();
        assert_eq!(rows.len(), 9, "{rows:?}");
        let mut direct = view("member");
        if let Some(ws) = direct.workspace.as_mut() {
            ws.member.direct = true;
        }
        for (v, want) in [(direct, true), (view("lead"), false)] {
            let h = wired(&v, &registry);
            for (event, command) in &rows {
                let has = entries(&h, event).iter().any(|(_, c)| c == command);
                assert_eq!(has, want, "{event} {command} (member: {want})");
            }
        }
    }
}
