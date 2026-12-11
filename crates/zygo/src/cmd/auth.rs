//! `zygo auth <provider> <verb>` (auth providers design A§5.7, A-G4): the credential of a configured provider, by its
//! kind. `zygo auth list` (no provider) prints the `list` lines of every configured provider (D69) and the `server token` line. `zygo auth server add|list|rm` is the team server token (HB-6, D4). A key is read from stdin, never from argv, and never printed. `zygo keys` is removed (A-D18). A `claude` or
//! `codex` account is a directory that the vendor program logs in to (A-D26); no output holds a token (A-G5).

use clap::{Parser, ValueEnum};
use std::ffi::OsString;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use zygo_config::keys::{self, resolve_with, Secret, SecretStore};
use zygo_config::{load, takes_pool, Dialect, KeyRef, LoadContext, ProviderDef, ProviderKind};
use zygo_core::client::ClientSpec;
use zygo_core::exit::ExitCode;
use zygo_core::paths::{valid_account_name, Paths, CLAUDE_KIND};
use zygo_core::Agent;
use zygo_proxy::kind::codex::{self, LoginState};

#[derive(Parser)]
#[command(name = "zygo auth", no_binary_name = true, override_usage = "zygo auth <PROVIDER> <VERB> [NAME]\n       zygo auth list")]
struct AuthArgs {
    /// A configured provider name
    provider: String,
    verb: Verb,
    name: Option<String>,
}

/// A verb of `zygo auth` (A§5.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Verb {
    /// Store the credential
    Add,
    /// Show the credential state
    List,
    /// The `list` line and one live request
    Status,
    /// Remove the credential
    Rm,
}

/// What a verb does for a provider of one kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Read a key from stdin into the provider's `keychain:` ref.
    KeyAdd,
    /// The provider, its key ref and `set` or `missing`.
    KeyList,
    /// The `KeyList` line and one live request.
    KeyStatus,
    /// Remove the key of the provider's `keychain:` ref.
    KeyRm,
    /// Make a Claude account directory and run `claude` there.
    ClaudeAdd,
    /// Each Claude account and the presence of its login (also `status`).
    ClaudeList,
    /// Remove a Claude account directory.
    ClaudeRm,
    /// Make the account directory of a `codex` provider and run `codex login` there.
    CodexAdd,
    /// The account of a `codex` provider and the state of its login.
    CodexList,
    /// The `CodexList` line and one live request, after one refresh when the token is due.
    CodexStatus,
    /// Remove the account directory of a `codex` provider.
    CodexRm,
}

/// The one place that selects the action of `verb` from the provider's `kind` (A§5.7).
pub fn by_kind(kind: ProviderKind, verb: Verb) -> Action {
    match (kind, verb) {
        (ProviderKind::ApiKey, Verb::Add) => Action::KeyAdd,
        (ProviderKind::ApiKey, Verb::List) => Action::KeyList,
        (ProviderKind::ApiKey, Verb::Status) => Action::KeyStatus,
        (ProviderKind::ApiKey, Verb::Rm) => Action::KeyRm,
        (ProviderKind::Claude, Verb::Add) => Action::ClaudeAdd,
        (ProviderKind::Claude, Verb::List | Verb::Status) => Action::ClaudeList,
        (ProviderKind::Claude, Verb::Rm) => Action::ClaudeRm,
        (ProviderKind::Codex, Verb::Add) => Action::CodexAdd,
        (ProviderKind::Codex, Verb::List) => Action::CodexList,
        (ProviderKind::Codex, Verb::Status) => Action::CodexStatus,
        (ProviderKind::Codex, Verb::Rm) => Action::CodexRm,
    }
}

/// The time limit of the live request of `status`.
const LIVE_TIMEOUT: Duration = Duration::from_secs(10);

/// The `anthropic-version` header of the live request to an `anthropic` provider.
const ANTHROPIC_VERSION: &str = "2023-06-01";

/// Reads one line and removes a trailing `\r\n` or `\n`.
pub fn read_line_secret(r: &mut dyn BufRead) -> io::Result<String> {
    let mut s = String::new();
    r.read_line(&mut s)?;
    if s.ends_with('\n') {
        s.pop();
        if s.ends_with('\r') {
            s.pop();
        }
    }
    Ok(s)
}

/// The entry of `zygo auth`.
pub fn run() -> i32 {
    let tokens: Vec<String> = std::env::args().skip(2).collect();
    let ctx = LoadContext { paths: Paths::from_env(), repo: std::env::current_dir().ok(), team: None };
    let mut read = || {
        if io::stdin().is_terminal() {
            super::print_err("key: ");
            rpassword::read_password()
        } else {
            read_line_secret(&mut io::stdin().lock())
        }
    };
    run_probing(&tokens, &ctx, &|| keys::default_store(&ctx.paths), &|n| std::env::var_os(n), &mut read, &mut io::stdout(), &mut io::stderr())
}

/// The arguments of `zygo auth`: `Ok(None)` for the one token `list` (D69: the list of every provider; it was an
/// exit 2 before, so no form changes meaning; a provider named `list` keeps `zygo auth list <verb>`). `Err` is the
/// exit code, after the usage or `--help` text.
fn parse_args(tokens: &[String]) -> Result<Option<AuthArgs>, i32> {
    if matches!(tokens, [t] if t == "list") {
        return Ok(None);
    }
    AuthArgs::try_parse_from(tokens).map(Some).map_err(|e| {
        let _ = e.print();
        e.exit_code()
    })
}

/// `zygo auth` with the key store made by `probe`: the arguments parse first, so a bad argument or `--help` never
/// probes the OS key store.
fn run_probing<S: SecretStore>(
    tokens: &[String],
    ctx: &LoadContext,
    probe: &dyn Fn() -> S,
    env: &dyn Fn(&str) -> Option<OsString>,
    read: &mut dyn FnMut() -> io::Result<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if let Err(code) = parse_args(tokens) {
        return code;
    }
    let store = probe();
    run_in(tokens, ctx, &store, env, read, out, err)
}

/// `zygo auth` with the arguments after `auth`, the config of `ctx`, the key store `s`, the environment `env` and the
/// key reader `read`.
pub fn run_in(
    tokens: &[String],
    ctx: &LoadContext,
    s: &dyn SecretStore,
    env: &dyn Fn(&str) -> Option<OsString>,
    read: &mut dyn FnMut() -> io::Result<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let args = match parse_args(tokens) {
        Ok(a) => a,
        Err(code) => return code,
    };
    let merged = match load(ctx) {
        Ok(m) => m,
        Err(e) => {
            let _ = writeln!(err, "zygo auth: {e}");
            return ExitCode::ConfigInvalid as i32;
        }
    };
    let providers = &merged.config.provider;
    let Some(args) = args else {
        // Each provider's `list` lines, in the order of the provider names; a provider that cannot print its line
        // gives its stderr line, the others still print, and the exit is 1.
        let mut code = 0;
        for (p, def) in providers {
            let c = one(p, def, Verb::List, None, ctx, s, env, read, out, err);
            if c != 0 {
                code = 1;
            }
        }
        // The team server token line (HB-6, D4). It starts with `server token`, so a provider named `server` (D7) keeps
        // its own `server` line. A store read error is marked on the line; the exit stays as for a provider's `list`.
        let _ = key_list("server token", merged.config.server.token.as_ref(), s, env, out, err);
        return code;
    };
    let p = args.provider.as_str();
    // HB-6, D4: `server` is the team server token unless a provider is named `server` (as `list` above).
    if p == SERVER && !providers.contains_key(p) {
        return server(args.verb, args.name.as_deref(), &merged.config.server.token, s, env, read, out, err);
    }
    let Some(def) = providers.get(p) else {
        let names: Vec<&str> = providers.keys().map(String::as_str).collect();
        let _ = writeln!(err, "zygo auth: no provider {p}; configured: {}", names.join(", "));
        return ExitCode::Usage as i32;
    };
    one(p, def, args.verb, args.name.as_deref(), ctx, s, env, read, out, err)
}

/// The label of the team server token in `zygo auth server <verb>` and in its `list` line.
const SERVER: &str = "server";

/// `zygo auth server <verb>` (A§5.7): the token of `[server] token` by the `api-key` verbs; `status` and a name are
/// usage errors.
#[allow(clippy::too_many_arguments)]
fn server(
    verb: Verb,
    name: Option<&str>,
    token: &Option<KeyRef>,
    s: &dyn SecretStore,
    env: &dyn Fn(&str) -> Option<OsString>,
    read: &mut dyn FnMut() -> io::Result<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if name.is_some() {
        let _ = writeln!(err, "zygo auth: server takes no name");
        return ExitCode::Usage as i32;
    }
    let key = token.as_ref();
    match verb {
        Verb::Add => key_add(SERVER, key, s, read, out, err),
        // As a provider's `list`: a store read error is marked on the line and in one stderr line; the exit is 0.
        Verb::List => {
            let _ = key_list(SERVER, key, s, env, out, err);
            0
        }
        Verb::Rm => key_rm(SERVER, key, s, out, err),
        Verb::Status => {
            let _ = writeln!(err, "zygo auth: server has no status; use server list");
            ExitCode::Usage as i32
        }
    }
}

/// The verb `verb` of the provider `p` with the definition `def`, by its kind (A§5.7).
#[allow(clippy::too_many_arguments)]
fn one(
    p: &str,
    def: &ProviderDef,
    verb: Verb,
    name: Option<&str>,
    ctx: &LoadContext,
    s: &dyn SecretStore,
    env: &dyn Fn(&str) -> Option<OsString>,
    read: &mut dyn FnMut() -> io::Result<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let action = by_kind(def.kind, verb);
    if def.kind == ProviderKind::ApiKey && name.is_some() {
        let _ = writeln!(err, "zygo auth: provider {p} of kind {} takes no name", def.kind);
        return ExitCode::Usage as i32;
    }
    let lx = LoginCtx { p, paths: &ctx.paths, env };
    match action {
        Action::KeyAdd => key_add(p, def.key.as_ref(), s, read, out, err),
        Action::KeyList => {
            let _ = key_list(p, def.key.as_ref(), s, env, out, err);
            0
        }
        Action::KeyStatus => key_status(p, def, s, env, out, err),
        Action::KeyRm => key_rm(p, def.key.as_ref(), s, out, err),
        Action::ClaudeAdd => claude_add(&lx, name, out, err),
        Action::ClaudeList => claude_list(&lx, name, out, err),
        Action::ClaudeRm => claude_rm(&lx, name, out, err),
        Action::CodexAdd | Action::CodexList | Action::CodexStatus | Action::CodexRm => {
            let acct = match codex_account(p, def, name) {
                Ok(a) => a,
                Err(m) => {
                    let _ = writeln!(err, "zygo auth: {m}");
                    return ExitCode::Usage as i32;
                }
            };
            match action {
                Action::CodexAdd => codex_add(&lx, &acct, out, err),
                Action::CodexList => codex_list(&lx, &acct, out, err).map_or_else(|c| c, |_| 0),
                Action::CodexStatus => codex_status(&lx, &acct, out, err),
                _ => codex_rm(&lx, &acct, out, err),
            }
        }
    }
}

/// The name of the `keychain:` ref `key` of `label` (a provider name, or `server`); else one stderr line and the exit
/// code 2.
fn keychain_name<'a>(label: &str, key: Option<&'a KeyRef>, err: &mut dyn Write) -> Result<&'a str, i32> {
    match key {
        Some(KeyRef::Keychain(n)) => Ok(n),
        Some(KeyRef::Env(v)) if label == SERVER => {
            let _ = writeln!(err, "zygo auth: [server] token reads from the variable {v}; set or unset {v} in your shell");
            Err(ExitCode::Usage as i32)
        }
        Some(KeyRef::Env(v)) => {
            let _ = writeln!(
                err,
                "zygo auth: provider {label} reads its key from the variable {v}; set or unset {v} in your shell, or set `key = \"keychain:{label}\"` under `[provider.{label}]` in config.toml"
            );
            Err(ExitCode::Usage as i32)
        }
        None if label == SERVER => {
            let _ = writeln!(err, "zygo auth: no [server] token reference; set token = \"keychain:<name>\" in the [server] table");
            Err(ExitCode::Usage as i32)
        }
        None => {
            let _ = writeln!(err, "zygo auth: provider {label} has no key reference; set key = \"keychain:<name>\" in its entry");
            Err(ExitCode::Usage as i32)
        }
    }
}

fn key_add(
    p: &str,
    key: Option<&KeyRef>,
    s: &dyn SecretStore,
    read: &mut dyn FnMut() -> io::Result<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let name = match keychain_name(p, key, err) {
        Ok(n) => n,
        Err(code) => return code,
    };
    let value = match read() {
        Ok(v) => v.trim().to_string(),
        Err(e) => {
            let _ = writeln!(err, "zygo auth: cannot read key: {e}");
            return 1;
        }
    };
    if value.is_empty() {
        let _ = writeln!(err, "zygo auth: empty key");
        return 1;
    }
    match s.set_reporting(name, &Secret::new(value)) {
        Ok((b, fallback)) => {
            let _ = writeln!(out, "{p}: stored keychain:{name} in {b}");
            match fallback {
                Some(f) if f.stale => {
                    let _ = writeln!(err, "zygo auth: stale entry for keychain:{name} stays in file {} ({}); remove it", f.file.display(), f.reason);
                    1
                }
                Some(f) => {
                    let _ = writeln!(err, "zygo auth: OS secret store refused ({}); stored in file {}", f.reason, f.file.display());
                    0
                }
                None => 0,
            }
        }
        Err(e) => {
            let _ = writeln!(err, "zygo auth: cannot store keychain:{name}: {e:#}");
            1
        }
    }
}

/// The key state of `def`, after the `list` line. `Ok(None)`: no key ref; `Ok(Some(None))`: the key is missing.
type KeyState = Result<Option<Option<Secret>>, ()>;

/// Writes the `list` line of `p` and returns the key state; a store error is one stderr line.
fn key_list(
    p: &str,
    key: Option<&KeyRef>,
    s: &dyn SecretStore,
    env: &dyn Fn(&str) -> Option<OsString>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> KeyState {
    let Some(r) = key else {
        let _ = writeln!(out, "{p} no key");
        return Ok(None);
    };
    let (state, got) = match resolve_with(r, s, env) {
        Ok(Some(k)) => ("set", Ok(Some(Some(k)))),
        Ok(None) => ("missing", Ok(Some(None))),
        Err(e) => {
            let _ = writeln!(err, "zygo auth: cannot read {r}: {}", keys::error_kind(&e));
            ("error", Err(()))
        }
    };
    let _ = writeln!(out, "{p} {r} {state}");
    got
}

fn key_status(
    p: &str,
    def: &ProviderDef,
    s: &dyn SecretStore,
    env: &dyn Fn(&str) -> Option<OsString>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let key = match key_list(p, def.key.as_ref(), s, env, out, err) {
        Ok(Some(Some(k))) => Some(k),
        Ok(None) => None,
        Ok(Some(None)) => {
            let _ = writeln!(out, "{p} live: not sent (key missing)");
            return 1;
        }
        Err(()) => {
            let _ = writeln!(out, "{p} live: not sent (key unreadable)");
            return 1;
        }
    };
    let (ok, text) = live(def, key.as_ref());
    let _ = writeln!(out, "{p} live: {text}");
    if ok {
        0
    } else {
        1
    }
}

/// One `GET <base_url>/v1/models` with the key in the scheme of the provider's first dialect. The result names the
/// HTTP status only: no body, no URL and no error text (A-G5).
fn live(def: &ProviderDef, key: Option<&Secret>) -> (bool, String) {
    let Some(dialect) = def.effective_dialects().first().copied() else {
        return (false, "not sent (no dialect)".into());
    };
    let Ok(url) = zygo_proxy::forward::upstream_url(&def.effective_base_url(), "/v1/models", None) else {
        return (false, "not sent (invalid base URL)".into());
    };
    let mut headers = Vec::new();
    if dialect == Dialect::Anthropic {
        headers.push(("anthropic-version", reqwest::header::HeaderValue::from_static(ANTHROPIC_VERSION)));
    }
    if let Some(k) = key {
        let header = match dialect {
            Dialect::Anthropic => reqwest::header::HeaderValue::from_str(k.expose()).map(|v| ("x-api-key", v)),
            Dialect::Openai | Dialect::OpenaiChat => {
                reqwest::header::HeaderValue::from_str(&format!("Bearer {}", k.expose())).map(|v| ("authorization", v))
            }
        };
        let Ok((name, mut value)) = header else { return (false, "not sent (the key is not a valid header value)".into()) };
        value.set_sensitive(true);
        headers.push((name, value));
    }
    get_status(url, headers)
}

/// One GET of `url` with `headers`, no redirect, within `LIVE_TIMEOUT`. The result names the HTTP status only: no
/// body, no URL and no error text (A-G5). A URL that stage 5 refuses (C3: neither https nor a loopback host) gets no
/// request, so no credential travels in clear text.
fn get_status(url: zygo_proxy::Url, headers: Vec<(&'static str, reqwest::header::HeaderValue)>) -> (bool, String) {
    if !zygo_proxy::provider::upstream_allowed(url.as_str()) {
        return (false, "not sent (clear-text base URL of a remote host)".into());
    }
    let _ = rustls::crypto::ring::default_provider().install_default();
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        return (false, "not sent (runtime)".into());
    };
    // The client's timer needs the runtime.
    let _in = rt.enter();
    // No redirect: the credential goes only to the base URL. A loopback or plain-HTTP upstream gets no system proxy (C3).
    let local =
        url.scheme() == "http" || url.host_str().is_some_and(|h| h == "localhost" || h.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback()));
    let mut b = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(LIVE_TIMEOUT);
    if local {
        b = b.no_proxy();
    }
    let Ok(client) = b.build() else { return (false, "not sent (http client)".into()) };
    let mut req = client.get(url);
    for (name, value) in headers {
        req = req.header(name, value);
    }
    match rt.block_on(req.send()) {
        Ok(r) if r.status().is_success() => (true, format!("ok (HTTP {})", r.status().as_u16())),
        Ok(r) => (false, format!("failed (HTTP {})", r.status().as_u16())),
        Err(_) => (false, "unreachable".into()),
    }
}

fn key_rm(p: &str, key: Option<&KeyRef>, s: &dyn SecretStore, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let name = match keychain_name(p, key, err) {
        Ok(n) => n,
        Err(code) => return code,
    };
    match s.delete(name) {
        Ok(true) => {
            let _ = writeln!(out, "{p}: removed keychain:{name}");
            0
        }
        Ok(false) => {
            let _ = writeln!(out, "{p}: no key keychain:{name}");
            0
        }
        Err(e) => {
            let _ = writeln!(err, "zygo auth: {e}");
            1
        }
    }
}

// ---- The login kinds (A§5.5, A§5.6, A§5.7 columns `claude` and `codex`; A-D20, A-D25, A-D26). zygo makes the account
// directory and runs the vendor program there; it never reads a Claude login and keeps no copy of a Codex token.

/// The file of a Claude Code login in its config directory (Linux and Windows; the claude.ai form of the pinned Claude
/// Code, `docs/live-checks.md` PR1). On macOS Claude Code keeps the login in the keychain, outside the directory.
const CLAUDE_LOGIN: &str = ".credentials.json";

/// The test seam of the Codex backend base URL (feature `test-hooks`).
#[cfg(feature = "test-hooks")]
const TEST_CODEX_BACKEND: &str = "ZYGO_TEST_CODEX_BACKEND";
/// The test seam of the token endpoint URL (feature `test-hooks`).
#[cfg(feature = "test-hooks")]
const TEST_CODEX_TOKEN_URL: &str = "ZYGO_TEST_CODEX_TOKEN_URL";

/// What a login verb reads: the provider name, zygo's paths and the environment.
struct LoginCtx<'a> {
    p: &'a str,
    paths: &'a Paths,
    env: &'a dyn Fn(&str) -> Option<OsString>,
}

impl LoginCtx<'_> {
    /// A non-empty environment value as a path.
    fn var(&self, n: &str) -> Option<PathBuf> {
        (self.env)(n).filter(|v| !v.is_empty()).map(PathBuf::from)
    }

    /// The home directory: `HOME`, else `USERPROFILE`; only an absolute one.
    fn home(&self) -> Option<PathBuf> {
        self.var("HOME").or_else(|| self.var("USERPROFILE")).filter(|h| h.is_absolute())
    }

    /// The account `default` of the Claude login client: the directory that `CLAUDE_CONFIG_DIR` names, else its own
    /// config folder in the home (`~/.claude`). A launch with no `claude_account` uses it.
    fn claude_default_dir(&self) -> Option<PathBuf> {
        self.var("CLAUDE_CONFIG_DIR").or_else(|| Some(self.home()?.join(claude_client()?.config_dir)))
    }

    /// The directories that `rm` never removes, nor a directory that holds one: the home, `~/.codex`, the own config
    /// folder of the Claude login client (`~/.claude`), and the directories that `CLAUDE_CONFIG_DIR` and `CODEX_HOME`
    /// name now.
    fn protected(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = self
            .home()
            .map(|h| {
                let mut d = vec![h.join(".codex")];
                d.extend(claude_client().map(|c| h.join(c.config_dir)));
                d.push(h);
                d
            })
            .unwrap_or_default();
        v.extend(self.var("CLAUDE_CONFIG_DIR"));
        v.extend(self.var("CODEX_HOME"));
        v
    }

    /// The vendor program `name` on the `PATH` of the environment.
    fn program(&self, name: &str) -> Option<PathBuf> {
        let path = (self.env)("PATH")?;
        let cwd = std::env::current_dir().unwrap_or_default();
        which::which_in(name, Some(path), cwd).ok()
    }

    /// `<data_dir>/auth/<kind>`.
    fn kind_dir(&self, kind: &str) -> PathBuf {
        self.paths.data_dir.join("auth").join(kind)
    }
}

/// The client that a Claude login is made with: the first client of `Agent::ALL` that sends a Claude credential and
/// has a config folder (`takes_pool`, A§5.8); its program runs `/login`, and its own config folder is protected.
fn claude_client() -> Option<&'static ClientSpec> {
    Agent::ALL.iter().map(|a| a.spec()).find(|s| takes_pool(s))
}

/// The message of an account name that `valid_account_name` refuses; it holds no user text.
fn bad_name() -> String {
    format!("the account name {}", zygo_config::profile::ACCOUNT_NAME)
}

/// A time as RFC 3339 UTC.
fn rfc3339(t: SystemTime) -> String {
    time::OffsetDateTime::from(t).format(&time::format_description::well_known::Rfc3339).unwrap_or_else(|_| "?".into())
}

/// Makes `dir` with mode 0700 when absent, else sets mode 0700 on it; a link or a file in its place is refused.
fn private_dir(dir: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(dir) {
        Ok(m) if m.file_type().is_symlink() || !m.is_dir() => Err(format!("{} is a link or not a directory", dir.display())),
        Ok(_) => set_private(dir).map_err(|e| format!("cannot set the mode of {}: {e}", dir.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let mut b = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
            b.create(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
            set_private(dir).map_err(|e| format!("cannot set the mode of {}: {e}", dir.display()))
        }
        Err(e) => Err(format!("cannot read {}: {e}", dir.display())),
    }
}

#[cfg(unix)]
fn set_private(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn set_private(_: &Path) -> io::Result<()> {
    Ok(())
}

/// Makes `<data_dir>/auth/<kind>/<name>` and each folder above it under the data dir with mode 0700.
fn make_account_dir(lx: &LoginCtx, kind: &str, name: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(&lx.paths.data_dir).map_err(|e| format!("cannot make {}: {e}", lx.paths.data_dir.display()))?;
    let auth = lx.paths.data_dir.join("auth");
    let kd = auth.join(kind);
    let dir = kd.join(name);
    for d in [&auth, &kd, &dir] {
        private_dir(d)?;
    }
    Ok(dir)
}

/// The existing account folder of `kind` that `name` equals under ASCII case folding but not exactly (D6): two such
/// folders are one folder on macOS and Windows file systems. `Err` is the exit code after one stderr line.
fn case_twin(lx: &LoginCtx, kind: &str, name: &str, err: &mut dyn Write) -> Result<(), i32> {
    let Ok(rd) = std::fs::read_dir(lx.kind_dir(kind)) else { return Ok(()) };
    let twin = rd.flatten().map(|e| e.file_name()).find(|n| n.to_str().is_some_and(|n| n != name && n.eq_ignore_ascii_case(name)));
    if let Some(t) = twin {
        let _ = writeln!(err, "zygo auth: {}: the account {} exists; a name that differs only in case is refused", lx.p, t.to_string_lossy());
        return Err(ExitCode::Usage as i32);
    }
    Ok(())
}

/// Runs the vendor program `prog` with `args` and `var` = `dir`; the terminal is the program's. 0 when it ends with
/// success; else one stderr line and exit 1. The account directory stays.
fn run_vendor(prog: &str, path: &Path, args: &[&str], var: &str, dir: &Path, rm_hint: &str, err: &mut dyn Write) -> i32 {
    match std::process::Command::new(path).args(args).env(var, dir).status() {
        Ok(st) if st.success() => 0,
        Ok(st) => {
            let _ = writeln!(err, "zygo auth: {prog} ended with {st}; the account directory {} stays ({rm_hint})", dir.display());
            1
        }
        Err(e) => {
            let _ = writeln!(err, "zygo auth: cannot run {prog}: {}; the account directory {} stays ({rm_hint})", e.kind(), dir.display());
            1
        }
    }
}

/// The vendor program `prog`, else one stderr line; the exit code is 2 (A§5.7).
fn need_program(lx: &LoginCtx, prog: &str, err: &mut dyn Write) -> Result<PathBuf, i32> {
    lx.program(prog).ok_or_else(|| {
        let _ = writeln!(err, "zygo auth: {prog} is not on PATH; install it to add an account");
        ExitCode::Usage as i32
    })
}

/// Removes the account directory `<data_dir>/auth/<kind>/<name>`: `Ok(None)` when there is none. Refused: a link or a
/// file in place of `<data_dir>/auth`, of the kind folder or of the account; an account that resolves outside the kind
/// folder; an account that is or holds a protected directory.
/// What `remove_account` removed: the account directory, or the link of a linked account (its folder is kept).
enum Removed {
    Dir(PathBuf),
    Link { link: PathBuf, kept: PathBuf },
}

fn remove_account(lx: &LoginCtx, kind: &str, name: &str) -> Result<Option<Removed>, (PathBuf, String)> {
    let auth = lx.paths.data_dir.join("auth");
    let kd = auth.join(kind);
    let target = kd.join(name);
    let refuse = |why: String| Err((target.clone(), why));
    for d in [&auth, &kd] {
        match std::fs::symlink_metadata(d) {
            Ok(m) if m.file_type().is_symlink() || !m.is_dir() => return refuse(format!("{} is a link or not a directory", d.display())),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return refuse(format!("cannot read {}: {}", d.display(), e.kind())),
        }
    }
    // A linked account (a link to a directory, which the launch follows) loses its link only, never its folder.
    let link = match std::fs::symlink_metadata(&target) {
        Ok(m) if m.file_type().is_symlink() && std::fs::metadata(&target).is_ok_and(|t| t.is_dir()) => true,
        Ok(m) if m.file_type().is_symlink() || !m.is_dir() => return refuse("it is a link or not a directory".into()),
        Ok(_) => false,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return refuse(format!("cannot read it: {}", e.kind())),
    };
    let (Ok(canon), Ok(canon_kd)) = (std::fs::canonicalize(&target), std::fs::canonicalize(&kd)) else {
        return refuse("cannot resolve it".into());
    };
    if !link && canon.parent() != Some(canon_kd.as_path()) {
        return refuse(format!("it is outside {}", kd.display()));
    }
    for p in lx.protected() {
        if let Ok(cp) = std::fs::canonicalize(&p) {
            if cp.starts_with(&canon) {
                return refuse(format!("it is or holds {}", p.display()));
            }
        }
    }
    if link {
        // A directory link is a directory entry on Windows, a file entry elsewhere; neither call follows it.
        let unlink = if cfg!(windows) { std::fs::remove_dir(&target) } else { std::fs::remove_file(&target) };
        unlink.map_err(|e| (target.clone(), format!("cannot remove the link: {}", e.kind())))?;
        return Ok(Some(Removed::Link { link: target, kept: canon }));
    }
    std::fs::remove_dir_all(&target).map_err(|e| (target.clone(), format!("cannot remove it: {}", e.kind())))?;
    Ok(Some(Removed::Dir(target)))
}

/// The `rm` of an account: the output line, or the refusal (exit 1).
fn rm_account(lx: &LoginCtx, kind: &str, name: &str, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let p = lx.p;
    match remove_account(lx, kind, name) {
        Ok(Some(Removed::Dir(dir))) => {
            let _ = writeln!(out, "{p}: removed account {name} ({})", dir.display());
            0
        }
        Ok(Some(Removed::Link { link, kept })) => {
            let _ = writeln!(out, "{p}: removed the link {} of account {name}; {} is kept", link.display(), kept.display());
            0
        }
        Ok(None) => {
            let _ = writeln!(out, "{p}: no account {name}");
            0
        }
        Err((dir, why)) => {
            let _ = writeln!(err, "zygo auth: {p}: refused to remove {}: {why}", dir.display());
            1
        }
    }
}

/// The login state of a Claude account directory, from the presence of the login file only (A-D20): never its content.
fn claude_state(dir: &Path) -> &'static str {
    if cfg!(target_os = "macos") {
        "unknown"
    } else if dir.join(CLAUDE_LOGIN).is_file() {
        "logged in"
    } else {
        "no login"
    }
}

/// A Claude account name argument: required, and valid; `Err` is the exit code after one stderr line.
fn claude_name<'a>(lx: &LoginCtx, verb: &str, name: Option<&'a str>, err: &mut dyn Write) -> Result<&'a str, i32> {
    let Some(n) = name else {
        let _ = writeln!(err, "zygo auth: provider {} of kind claude: {verb} needs an account name", lx.p);
        return Err(ExitCode::Usage as i32);
    };
    if !valid_account_name(n) {
        let _ = writeln!(err, "zygo auth: {}", bad_name());
        return Err(ExitCode::Usage as i32);
    }
    Ok(n)
}

fn claude_add(lx: &LoginCtx, name: Option<&str>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let name = match claude_name(lx, "add", name, err) {
        Ok(n) => n,
        Err(c) => return c,
    };
    if let Err(c) = case_twin(lx, CLAUDE_KIND, name, err) {
        return c;
    }
    let Some(client) = claude_client() else {
        let _ = writeln!(err, "zygo auth: {}: no client makes a Claude login", lx.p);
        return ExitCode::Usage as i32;
    };
    let prog = match need_program(lx, client.program, err) {
        Ok(p) => p,
        Err(c) => return c,
    };
    let dir = match make_account_dir(lx, CLAUDE_KIND, name) {
        Ok(d) => d,
        Err(m) => {
            let _ = writeln!(err, "zygo auth: {}: {m}", lx.p);
            return 1;
        }
    };
    let _ = writeln!(err, "zygo auth: {}: Claude Code starts with CLAUDE_CONFIG_DIR={}; run /login there, then exit", lx.p, dir.display());
    let hint = format!("zygo auth {} rm {name} removes it", lx.p);
    let code = run_vendor(client.program, &prog, &[], "CLAUDE_CONFIG_DIR", &dir, &hint, err);
    if code == 0 {
        let _ = writeln!(out, "{} {name} {} {}", lx.p, dir.display(), claude_state(&dir));
    }
    code
}

/// The folder of the Claude account entry `dir`: `dir` itself, or for a link to a directory (a linked account, which the
/// launch follows, `claude_account`) the directory it points to. `None` when the entry is not a directory and not a
/// link to one.
fn claude_folder(dir: &Path) -> Option<PathBuf> {
    let m = std::fs::symlink_metadata(dir).ok()?;
    if m.file_type().is_symlink() {
        return std::fs::metadata(dir).ok().filter(std::fs::Metadata::is_dir).and_then(|_| std::fs::canonicalize(dir).ok());
    }
    m.is_dir().then(|| dir.to_path_buf())
}

/// `list` and `status` of a Claude provider: first the account `default` (Claude Code's own login, which a launch
/// with no `claude_account` uses), then each account under `<data_dir>/auth/claude/`, or the named one. A linked
/// account shows the directory it points to.
fn claude_list(lx: &LoginCtx, name: Option<&str>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let p = lx.p;
    let default_line = |out: &mut dyn Write, dir: &Path| {
        let state = if dir.is_dir() { claude_state(dir) } else { "no login" };
        let _ = writeln!(out, "{p} default {} {state}", dir.display());
    };
    if name == Some("default") {
        let Some(dir) = lx.claude_default_dir() else {
            let _ = writeln!(err, "zygo auth: {p}: no home directory for the account default");
            return 1;
        };
        default_line(out, &dir);
        return 0;
    }
    if let Some(n) = name {
        if !valid_account_name(n) {
            let _ = writeln!(err, "zygo auth: {}", bad_name());
            return ExitCode::Usage as i32;
        }
        let dir = lx.paths.claude_account_dir(n);
        let Some(folder) = claude_folder(&dir) else {
            let _ = writeln!(out, "{p} {n} {} no account", dir.display());
            return 1;
        };
        let _ = writeln!(out, "{p} {n} {} {}", folder.display(), claude_state(&folder));
        return 0;
    }
    let mut accounts: Vec<(String, PathBuf)> = std::fs::read_dir(lx.kind_dir(CLAUDE_KIND))
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| valid_account_name(n))
                .filter_map(|n| claude_folder(&lx.paths.claude_account_dir(&n)).map(|f| (n, f)))
                .collect()
        })
        .unwrap_or_default();
    accounts.sort();
    let default = lx.claude_default_dir();
    if let Some(dir) = &default {
        default_line(out, dir);
    } else if accounts.is_empty() {
        let _ = writeln!(out, "{p} no accounts");
    }
    for (n, folder) in accounts {
        let _ = writeln!(out, "{p} {n} {} {}", folder.display(), claude_state(&folder));
    }
    0
}

fn claude_rm(lx: &LoginCtx, name: Option<&str>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    if name == Some("default") {
        let _ = writeln!(err, "zygo auth: {}: the account default is Claude Code's own directory; zygo does not remove it", lx.p);
        return ExitCode::Usage as i32;
    }
    match claude_name(lx, "rm", name, err) {
        Ok(n) => rm_account(lx, CLAUDE_KIND, n, out, err),
        Err(c) => c,
    }
}

/// The account of a `codex` provider (A§5.6): the entry's `account`, else `default`. A `<name>` argument must name
/// the same account. `Err` is the message of an exit 2.
fn codex_account(p: &str, def: &ProviderDef, name: Option<&str>) -> Result<String, String> {
    let acct = def.account.clone().unwrap_or_else(|| "default".into());
    if acct != "default" && !valid_account_name(&acct) {
        return Err(format!("provider {p}: {}", bad_name()));
    }
    match name {
        Some(n) if n != "default" && !valid_account_name(n) => Err(bad_name()),
        Some(n) if n != acct => Err(format!("provider {p} uses the account {acct}; the name {n} differs")),
        _ => Ok(acct),
    }
}

/// The directory of the `codex` account `acct`; for `default` the home must be known.
fn codex_dir(lx: &LoginCtx, acct: &str, err: &mut dyn Write) -> Result<PathBuf, i32> {
    let home = lx.home();
    if acct == "default" && home.is_none() {
        let _ = writeln!(err, "zygo auth: {}: no home directory for the account default (~/.codex)", lx.p);
        return Err(1);
    }
    Ok(codex::account_dir(lx.paths, home.as_deref().unwrap_or(Path::new("")), Some(acct)))
}

/// The Codex backend base URL and the token endpoint; with the test seam, the values of its variables.
#[cfg_attr(not(feature = "test-hooks"), allow(unused_variables))]
fn codex_urls(lx: &LoginCtx) -> (String, String) {
    #[allow(unused_mut)]
    let (mut base, mut token) = (codex::BASE_URL.to_string(), codex::REFRESH_URL.to_string());
    #[cfg(feature = "test-hooks")]
    {
        if let Some(b) = (lx.env)(TEST_CODEX_BACKEND).and_then(|v| v.into_string().ok()) {
            base = b;
        }
        if let Some(t) = (lx.env)(TEST_CODEX_TOKEN_URL).and_then(|v| v.into_string().ok()) {
            token = t;
        }
    }
    (base, token)
}

/// The words of a `codex` login state.
fn codex_words(st: LoginState) -> String {
    match st {
        LoginState::Ok(t) => format!("ok until {}", rfc3339(t)),
        LoginState::Expired(t) => format!("expired at {}", rfc3339(t)),
        LoginState::NoLogin => "no login".into(),
    }
}

fn codex_add(lx: &LoginCtx, acct: &str, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let dir = match codex_dir(lx, acct, err) {
        Ok(d) => d,
        Err(c) => return c,
    };
    if acct != "default" {
        if let Err(c) = case_twin(lx, "codex", acct, err) {
            return c;
        }
    }
    let prog = match need_program(lx, "codex", err) {
        Ok(p) => p,
        Err(c) => return c,
    };
    let made = if acct == "default" {
        // The vendor's own directory: made when absent, else used as it is.
        if dir.is_dir() {
            Ok(dir.clone())
        } else {
            private_dir(&dir).map(|_| dir.clone())
        }
    } else {
        make_account_dir(lx, "codex", acct)
    };
    if let Err(m) = made {
        let _ = writeln!(err, "zygo auth: {}: {m}", lx.p);
        return 1;
    }
    let hint = if acct == "default" { "it is the Codex program's own directory".to_string() } else { format!("zygo auth {} rm removes it", lx.p) };
    let code = run_vendor("codex", &prog, &["login"], "CODEX_HOME", &dir, &hint, err);
    if code == 0 {
        let _ = writeln!(out, "{} {acct} {} {}", lx.p, dir.display(), codex_words(codex::state(&dir, SystemTime::now())));
    }
    code
}

/// Writes the `list` line of the `codex` account `acct` and returns its directory; `Err` is an exit code.
fn codex_list(lx: &LoginCtx, acct: &str, out: &mut dyn Write, err: &mut dyn Write) -> Result<PathBuf, i32> {
    let dir = codex_dir(lx, acct, err)?;
    // As the Claude list: a linked account folder shows the directory it points to.
    let shown = claude_folder(&dir).unwrap_or_else(|| dir.clone());
    let _ = writeln!(out, "{} {acct} {} {}", lx.p, shown.display(), codex_words(codex::state(&dir, SystemTime::now())));
    Ok(dir)
}

/// The `list` line, then one refresh when the token is inside the margin (A§5.6 item 3), then one
/// `GET <base>/models?client_version=<CLIENT_VERSION>` with the account's token (the request Codex makes first, premise PA1 `paths_codex_called`).
fn codex_status(lx: &LoginCtx, acct: &str, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let p = lx.p;
    let dir = match codex_list(lx, acct, out, err) {
        Ok(d) => d,
        Err(c) => return c,
    };
    let Ok(mut login) = codex::read_login(&dir) else {
        let _ = writeln!(out, "{p} live: not sent (no login)");
        return 1;
    };
    let (base, token_url) = codex_urls(lx);
    let now = SystemTime::now();
    // A renewal whose write of `auth.json` failed: the new login is in the recovery file; the status fails.
    let mut not_written = false;
    if login.due(now) {
        let Ok(endpoint) = zygo_proxy::Url::parse(&token_url) else {
            let _ = writeln!(out, "{p} live: not sent (invalid token endpoint)");
            return 1;
        };
        match codex::refresh(&dir, &endpoint, now) {
            Ok(l) => {
                let _ = writeln!(out, "{p} {acct}: renewed, ok until {}", rfc3339(l.expires()));
                login = l;
            }
            Err(e) => match e.renewed() {
                Some(l) => {
                    let _ = writeln!(out, "{p} {acct}: renewed, ok until {}; not written ({})", rfc3339(l.expires()), e.code());
                    login = l.clone();
                    not_written = true;
                }
                None => {
                    let _ = writeln!(out, "{p} live: not sent (refresh failed: {})", e.code());
                    return 1;
                }
            },
        }
    }
    // The backend answers 400 without `client_version` (the live run of AP-17).
    let query = format!("client_version={}", codex::CLIENT_VERSION);
    let Ok(url) = zygo_proxy::forward::upstream_url(&base, "/models", Some(&query)) else {
        let _ = writeln!(out, "{p} live: not sent (invalid base URL)");
        return 1;
    };
    let mut headers = Vec::new();
    let mut sensitive = |name: &'static str, v: &str| match reqwest::header::HeaderValue::from_str(v) {
        Ok(mut v) => {
            v.set_sensitive(true);
            headers.push((name, v));
            true
        }
        Err(_) => false,
    };
    if !sensitive("authorization", &format!("Bearer {}", login.access_token().expose())) {
        let _ = writeln!(out, "{p} live: not sent (the token is not a valid header value)");
        return 1;
    }
    if let Some(a) = login.account_id() {
        sensitive("chatgpt-account-id", a.expose());
    }
    headers.push(("accept", reqwest::header::HeaderValue::from_static("application/json")));
    let (ok, text) = get_status(url, headers);
    let _ = writeln!(out, "{p} live: {text}");
    if ok && !not_written {
        0
    } else {
        1
    }
}

fn codex_rm(lx: &LoginCtx, acct: &str, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    if acct == "default" {
        let _ = writeln!(err, "zygo auth: {}: the account default is the Codex program's own directory ~/.codex; zygo does not remove it", lx.p);
        return ExitCode::Usage as i32;
    }
    rm_account(lx, "codex", acct, out, err)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::io::Cursor;
    use std::sync::Arc;
    use zygo_config::keys::{Auto, Backend, FileStore, MemStore, Secret};

    const CFG: &str = r#"
    [provider.acme]
    base_url = "https://acme.example.invalid"
    dialects = ["anthropic"]
    key = "keychain:acme"

    [provider.other]
    base_url = "https://other.example.invalid"
    dialects = ["anthropic"]
    key = "keychain:other"

    [provider.viaenv]
    base_url = "https://env.example.invalid"
    dialects = ["anthropic"]
    key = "env:ZYGO_N5_LIST"
    "#;

    fn fixture() -> (tempfile::TempDir, LoadContext) {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let config_file = root.join("config.toml");
        std::fs::write(&config_file, CFG).unwrap();
        let paths = Paths {
            config_file,
            cache_dir: root.join("cache"),
            data_dir: root.join("data"),
            sessions_dir: root.join("cache/sessions"),
            marketplaces_dir: root.join("cache/marketplaces"),
            plugin_store: root.join("data/plugins"),
            approvals_file: root.join("data/approvals.toml"),
            usage_db: root.join("data/usage.db"),
        };
        (d, LoadContext { paths, repo: None, team: None })
    }

    fn go(args: &[&str], s: &dyn SecretStore, env_val: Option<&str>, input: &str, ctx: &LoadContext) -> (i32, String, String) {
        let toks: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let env = |n: &str| if n == "ZYGO_N5_LIST" { env_val.map(OsString::from) } else { None };
        let mut stdin = Cursor::new(input.as_bytes().to_vec());
        let mut read = || read_line_secret(&mut stdin);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run_in(&toks, ctx, s, &env, &mut read, &mut out, &mut err);
        (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    /// A store whose delete fails.
    struct BadDelete;
    impl SecretStore for BadDelete {
        fn backend(&self) -> Backend {
            Backend::File
        }
        fn get(&self, _: &str) -> anyhow::Result<Option<Secret>> {
            Ok(None)
        }
        fn set(&self, _: &str, _: &Secret) -> anyhow::Result<Backend> {
            Ok(Backend::File)
        }
        fn delete(&self, _: &str) -> anyhow::Result<bool> {
            anyhow::bail!("os delete failed")
        }
    }

    /// An OS store over shared memory whose set can fail.
    struct Os(Arc<MemStore>, bool);
    impl SecretStore for Os {
        fn backend(&self) -> Backend {
            Backend::OsKeychain
        }
        fn get(&self, n: &str) -> anyhow::Result<Option<Secret>> {
            self.0.get(n)
        }
        fn set(&self, n: &str, v: &Secret) -> anyhow::Result<Backend> {
            if self.1 {
                anyhow::bail!("os set failed")
            }
            self.0.set(n, v)
        }
        fn delete(&self, n: &str) -> anyhow::Result<bool> {
            self.0.delete(n)
        }
    }

    /// The keys file under the fixture's data dir, holding invalid TOML that contains `secret`.
    fn corrupt_file(ctx: &LoadContext, secret: &str) -> std::path::PathBuf {
        std::fs::create_dir_all(&ctx.paths.data_dir).unwrap();
        let f = ctx.paths.data_dir.join(keys::FILE_NAME);
        std::fs::write(&f, format!("acme = {secret}\n")).unwrap();
        f
    }

    #[test]
    fn set_trims_whitespace_and_rejects_a_blank_key() {
        let (_d, ctx) = fixture();
        let s = MemStore::new();
        let v = format!("tv-{}", ulid::Ulid::generate());
        assert_eq!(go(&["acme", "add"], &s, None, &format!(" \t{v} \r\n"), &ctx).0, 0);
        assert_eq!(s.get("acme").unwrap().unwrap().expose(), v);
        assert_eq!(go(&["other", "add"], &s, None, " \t\r\n", &ctx), (1, String::new(), "zygo auth: empty key\n".into()));
        assert!(s.get("other").unwrap().is_none());
    }

    #[test]
    fn rm_and_list_reject_an_empty_name() {
        let (_d, ctx) = fixture();
        let s = MemStore::new();
        assert_eq!(go(&["", "rm"], &s, None, "", &ctx).0, 2);
        assert_eq!(go(&["", "list"], &s, None, "", &ctx).0, 2);
    }

    #[test]
    fn list_counts_a_whitespace_env_value_as_unset() {
        let (_d, ctx) = fixture();
        let (_, out, _) = go(&["viaenv", "list"], &MemStore::new(), Some(" \t"), "", &ctx);
        assert_eq!(out, "viaenv env:ZYGO_N5_LIST missing\n");
    }

    #[test]
    fn set_fallback_prints_one_warning_without_the_value() {
        let (_d, ctx) = fixture();
        let file = ctx.paths.data_dir.join(keys::FILE_NAME);
        let a = Auto::new(Some(Box::new(Os(Arc::new(MemStore::new()), true))), FileStore::new(file.clone()));
        let v = format!("fv-{}", ulid::Ulid::generate());
        let (code, out, err) = go(&["acme", "add"], &a, None, &format!("{v}\n"), &ctx);
        assert_eq!((code, out), (0, format!("acme: stored keychain:acme in {}\n", Backend::File)));
        assert_eq!(err.lines().count(), 1, "{err}");
        assert!(err.starts_with("zygo auth: OS secret store refused ("), "{err}");
        assert!(err.ends_with(&format!("); stored in file {}\n", file.display())), "{err}");
        assert!(!err.contains(&v));
    }

    #[test]
    fn add_on_a_corrupt_file_exits_1_names_the_file_and_leaves_the_os_store_unchanged() {
        let (_d, ctx) = fixture();
        let mem = Arc::new(MemStore::new());
        let secret = format!("c-{}", ulid::Ulid::generate());
        let file = corrupt_file(&ctx, &secret);
        let a = Auto::new(Some(Box::new(Os(mem.clone(), false))), FileStore::new(file.clone()));
        let v = format!("av-{}", ulid::Ulid::generate());
        let (code, out, err) = go(&["acme", "add"], &a, None, &format!("{v}\n"), &ctx);
        assert_eq!((code, out.as_str()), (1, ""));
        assert!(err.starts_with("zygo auth: ") && err.contains(&file.display().to_string()), "{err}");
        assert!(err.contains("not valid TOML") && !err.contains(&secret) && !err.contains(&v), "{err}");
        assert!(mem.get("acme").unwrap().is_none());
    }

    #[test]
    fn rm_clears_the_os_entry_when_the_file_is_corrupt() {
        let (_d, ctx) = fixture();
        let mem = Arc::new(MemStore::new());
        mem.set("acme", &Secret::new(format!("o-{}", ulid::Ulid::generate()))).unwrap();
        let secret = format!("c-{}", ulid::Ulid::generate());
        let a = Auto::new(Some(Box::new(Os(mem.clone(), false))), FileStore::new(corrupt_file(&ctx, &secret)));
        let (code, _, err) = go(&["acme", "rm"], &a, None, "", &ctx);
        assert_eq!(code, 1);
        assert!(err.starts_with("zygo auth: ") && err.contains("not valid TOML") && !err.contains(&secret), "{err}");
        assert!(mem.get("acme").unwrap().is_none());
    }

    #[test]
    fn list_marks_a_store_error_and_reports_it_once() {
        let (_d, ctx) = fixture();
        let secret = format!("c-{}", ulid::Ulid::generate());
        let a = Auto::new(None, FileStore::new(corrupt_file(&ctx, &secret)));
        let (code, out, err) = go(&["acme", "list"], &a, None, "", &ctx);
        assert_eq!((code, out.as_str()), (0, "acme keychain:acme error\n"));
        assert_eq!(err.lines().count(), 1, "{err}");
        assert!(err.starts_with("zygo auth: ") && !err.contains(&secret), "{err}");
    }

    #[test]
    fn set_reads_crlf_line_stores_it_and_never_prints_it() {
        let (_d, ctx) = fixture();
        let s = MemStore::new();
        let v = format!("sv-{}", ulid::Ulid::generate());
        let (code, out, err) = go(&["acme", "add"], &s, None, &format!("{v}\r\n"), &ctx);
        assert_eq!(code, 0);
        assert_eq!(out, format!("acme: stored keychain:acme in {}\n", Backend::OsKeychain));
        assert!(!out.contains(&v) && !err.contains(&v));
        assert_eq!(s.get("acme").unwrap().unwrap().expose(), v);
    }

    #[test]
    fn set_rejects_empty_secret_and_empty_name_without_storing() {
        let (_d, ctx) = fixture();
        let s = MemStore::new();
        assert_eq!(go(&["acme", "add"], &s, None, "\n", &ctx).0, 1);
        assert_eq!(go(&["", "add"], &s, None, "x\n", &ctx).0, 2);
        assert!(s.get("acme").unwrap().is_none());
    }

    #[test]
    fn rm_removes_and_is_idempotent() {
        let (_d, ctx) = fixture();
        let s = MemStore::new();
        s.set("acme", &Secret::new(format!("r-{}", ulid::Ulid::generate()))).unwrap();
        assert_eq!(go(&["acme", "rm"], &s, None, "", &ctx), (0, "acme: removed keychain:acme\n".into(), String::new()));
        assert_eq!(go(&["acme", "rm"], &s, None, "", &ctx), (0, "acme: no key keychain:acme\n".into(), String::new()));
    }

    #[test]
    fn rm_exits_1_naming_a_store_error() {
        let (_d, ctx) = fixture();
        let (code, out, err) = go(&["acme", "rm"], &BadDelete, None, "", &ctx);
        assert_eq!((code, out.as_str()), (1, ""));
        assert!(err.contains("os delete failed"), "{err}");
    }

    #[test]
    fn list_shows_refs_with_set_state_only_including_env_refs() {
        let (_d, ctx) = fixture();
        let s = MemStore::new();
        let v = format!("l-{}", ulid::Ulid::generate());
        s.set("acme", &Secret::new(v.clone())).unwrap();
        let (code, out, _) = go(&["acme", "list"], &s, None, "", &ctx);
        assert_eq!((code, out.as_str()), (0, "acme keychain:acme set\n"));
        assert!(!out.contains(&v));
        assert_eq!(go(&["other", "list"], &s, None, "", &ctx).1, "other keychain:other missing\n");
        assert_eq!(go(&["viaenv", "list"], &s, None, "", &ctx).1, "viaenv env:ZYGO_N5_LIST missing\n");
        assert_eq!(go(&["anthropic", "list"], &s, None, "", &ctx).1, "anthropic env:ANTHROPIC_API_KEY missing\n");
        let (_, out, _) = go(&["viaenv", "list"], &s, Some("present"), "", &ctx);
        assert_eq!(out, "viaenv env:ZYGO_N5_LIST set\n");
        assert!(!out.contains("present"));
    }

    /// A config with a provider named `server` (D7) and a Codex provider on the account `lnk`.
    fn write_cfg(ctx: &LoadContext, cfg: &str) {
        std::fs::write(&ctx.paths.config_file, cfg).unwrap();
    }

    #[test]
    fn list_gives_one_server_line_for_a_provider_named_server_and_one_server_token_line() {
        let (_d, ctx) = fixture();
        write_cfg(&ctx, "[provider.server]\nbase_url = \"https://s.example.invalid\"\ndialects = [\"anthropic\"]\nkey = \"keychain:srv\"\n");
        let s = MemStore::new();
        let (_, out, _) = go(&["list"], &s, None, "", &ctx);
        let lines: Vec<&str> = out.lines().filter(|l| l.starts_with("server")).collect();
        assert_eq!(lines, ["server keychain:srv missing", "server token no key"], "{out}");
        assert_eq!(out.lines().filter(|l| l.starts_with("server token")).count(), 1);
    }

    #[test]
    fn a_bad_argument_is_answered_before_any_store_probe() {
        let (_d, ctx) = fixture();
        let probed = std::cell::Cell::new(false);
        let toks: Vec<String> = vec!["acme".into(), "bogus-verb".into()];
        let mut read = || -> io::Result<String> { panic!("no key read") };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run_probing(
            &toks,
            &ctx,
            &|| {
                probed.set(true);
                MemStore::new()
            },
            &|_| None,
            &mut read,
            &mut out,
            &mut err,
        );
        assert_eq!(code, 2);
        assert!(!probed.get(), "the key store was probed");
        let toks: Vec<String> = vec!["acme".into(), "list".into()];
        let code = run_probing(
            &toks,
            &ctx,
            &|| {
                probed.set(true);
                MemStore::new()
            },
            &|_| None,
            &mut read,
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0);
        assert!(probed.get());
    }

    #[cfg(unix)]
    #[test]
    fn codex_list_prints_the_target_of_a_linked_account_folder() {
        let (d, ctx) = fixture();
        write_cfg(&ctx, "[provider.chat]\nkind = \"codex\"\naccount = \"lnk\"\n");
        let target = d.path().join("elsewhere");
        std::fs::create_dir_all(&target).unwrap();
        let kind_dir = ctx.paths.data_dir.join("auth").join("codex");
        std::fs::create_dir_all(&kind_dir).unwrap();
        let link = kind_dir.join("lnk");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let (code, out, err) = go(&["chat", "list"], &MemStore::new(), None, "", &ctx);
        let want = std::fs::canonicalize(&target).unwrap();
        assert_eq!(code, 0, "{err}");
        assert!(out.starts_with(&format!("chat lnk {} ", want.display())), "{out}");
        assert!(!out.contains(&link.display().to_string()), "{out}");
    }
}
