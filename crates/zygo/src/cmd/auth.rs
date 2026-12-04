//! `zygo auth <provider> <verb>` (auth providers design A§5.7, A-G4): the credential of a configured provider, by its
//! kind. A key is read from stdin, never from argv, and never printed. `zygo keys` is removed (A-D18).

use clap::{Parser, ValueEnum};
use std::ffi::OsString;
use std::io::{self, BufRead, IsTerminal, Write};
use std::time::Duration;
use zygo_config::keys::{self, resolve_with, Secret, SecretStore};
use zygo_config::{load, Dialect, KeyRef, LoadContext, ProviderDef, ProviderKind};
use zygo_core::exit::ExitCode;
use zygo_core::paths::Paths;

#[derive(Parser)]
#[command(name = "zygo auth", no_binary_name = true)]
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

impl Verb {
    fn name(self) -> &'static str {
        match self {
            Verb::Add => "add",
            Verb::List => "list",
            Verb::Status => "status",
            Verb::Rm => "rm",
        }
    }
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
    /// The kind has no action for the verb in this build (AP-15 adds the `claude` and `codex` actions).
    NotBuilt(ProviderKind),
}

/// The one place that selects the action of `verb` from the provider's `kind` (A§5.7).
pub fn by_kind(kind: ProviderKind, verb: Verb) -> Action {
    match (kind, verb) {
        (ProviderKind::ApiKey, Verb::Add) => Action::KeyAdd,
        (ProviderKind::ApiKey, Verb::List) => Action::KeyList,
        (ProviderKind::ApiKey, Verb::Status) => Action::KeyStatus,
        (ProviderKind::ApiKey, Verb::Rm) => Action::KeyRm,
        (k @ (ProviderKind::Claude | ProviderKind::Codex), _) => Action::NotBuilt(k),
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
    let store = keys::default_store(&ctx.paths);
    let mut read = || {
        if io::stdin().is_terminal() {
            super::print_err("key: ");
            rpassword::read_password()
        } else {
            read_line_secret(&mut io::stdin().lock())
        }
    };
    run_in(&tokens, &ctx, &store, &|n| std::env::var_os(n), &mut read, &mut io::stdout(), &mut io::stderr())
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
    let args = match AuthArgs::try_parse_from(tokens) {
        Ok(a) => a,
        Err(e) => {
            let _ = e.print();
            return e.exit_code();
        }
    };
    let merged = match load(ctx) {
        Ok(m) => m,
        Err(e) => {
            let _ = writeln!(err, "zygo auth: {e}");
            return ExitCode::ConfigInvalid as i32;
        }
    };
    let providers = &merged.config.provider;
    let p = args.provider.as_str();
    let Some(def) = providers.get(p) else {
        let names: Vec<&str> = providers.keys().map(String::as_str).collect();
        let _ = writeln!(err, "zygo auth: no provider {p}; configured: {}", names.join(", "));
        return ExitCode::Usage as i32;
    };
    let action = by_kind(def.kind, args.verb);
    if let Action::NotBuilt(kind) = action {
        let _ = writeln!(err, "zygo auth: {} for a provider of kind {kind} is not built", args.verb.name());
        return ExitCode::Usage as i32;
    }
    if args.name.is_some() {
        let _ = writeln!(err, "zygo auth: provider {p} of kind {} takes no name", def.kind);
        return ExitCode::Usage as i32;
    }
    match action {
        Action::KeyAdd => key_add(p, def, s, read, out, err),
        Action::KeyList => {
            let _ = key_list(p, def, s, env, out, err);
            0
        }
        Action::KeyStatus => key_status(p, def, s, env, out, err),
        Action::KeyRm => key_rm(p, def, s, out, err),
        Action::NotBuilt(_) => unreachable!("handled above"),
    }
}

/// The name of the `keychain:` ref of `def`; else one stderr line and the exit code 2.
fn keychain_name<'a>(p: &str, def: &'a ProviderDef, err: &mut dyn Write) -> Result<&'a str, i32> {
    match &def.key {
        Some(KeyRef::Keychain(n)) => Ok(n),
        Some(KeyRef::Env(v)) => {
            let _ = writeln!(err, "zygo auth: provider {p} reads its key from the variable {v}; set or unset {v} in your shell");
            Err(ExitCode::Usage as i32)
        }
        None => {
            let _ = writeln!(err, "zygo auth: provider {p} has no key reference; set key = \"keychain:<name>\" in its entry");
            Err(ExitCode::Usage as i32)
        }
    }
}

fn key_add(
    p: &str,
    def: &ProviderDef,
    s: &dyn SecretStore,
    read: &mut dyn FnMut() -> io::Result<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let name = match keychain_name(p, def, err) {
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
            if let Some(f) = fallback {
                let _ = writeln!(err, "zygo auth: OS secret store refused ({}); stored in file {}", f.reason, f.file.display());
            }
            let _ = writeln!(out, "{p}: stored keychain:{name} in {b}");
            0
        }
        Err(e) => {
            let _ = writeln!(err, "zygo auth: cannot store keychain:{name}: {}", keys::error_kind(&e));
            1
        }
    }
}

/// The key state of `def`, after the `list` line. `Ok(None)`: no key ref; `Ok(Some(None))`: the key is missing.
type KeyState = Result<Option<Option<Secret>>, ()>;

/// Writes the `list` line of `p` and returns the key state; a store error is one stderr line.
fn key_list(
    p: &str,
    def: &ProviderDef,
    s: &dyn SecretStore,
    env: &dyn Fn(&str) -> Option<OsString>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> KeyState {
    let Some(r) = &def.key else {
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
    let key = match key_list(p, def, s, env, out, err) {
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
    let _ = rustls::crypto::ring::default_provider().install_default();
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        return (false, "not sent (runtime)".into());
    };
    // The client's timer needs the runtime.
    let _in = rt.enter();
    // No redirect: the key goes only to the base URL. A loopback or plain-HTTP upstream gets no system proxy (C3).
    let local =
        url.scheme() == "http" || url.host_str().is_some_and(|h| h == "localhost" || h.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback()));
    let mut b = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(LIVE_TIMEOUT);
    if local {
        b = b.no_proxy();
    }
    let Ok(client) = b.build() else { return (false, "not sent (http client)".into()) };
    let mut req = client.get(url);
    if dialect == Dialect::Anthropic {
        req = req.header("anthropic-version", ANTHROPIC_VERSION);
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
        req = req.header(name, value);
    }
    match rt.block_on(req.send()) {
        Ok(r) if r.status().is_success() => (true, format!("ok (HTTP {})", r.status().as_u16())),
        Ok(r) => (false, format!("failed (HTTP {})", r.status().as_u16())),
        Err(_) => (false, "unreachable".into()),
    }
}

fn key_rm(p: &str, def: &ProviderDef, s: &dyn SecretStore, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let name = match keychain_name(p, def, err) {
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
}
