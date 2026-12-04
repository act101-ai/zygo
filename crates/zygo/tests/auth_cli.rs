//! `zygo auth <provider> <verb>` for the `api-key` kind (auth providers design A§5.7, A-G4; node AP-5). Each test
//! uses a temporary config and an in-memory or temporary-file key store; no test reads or writes the operator's key
//! store or config.

use std::ffi::OsString;
use std::io::{Cursor, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use zygo::cmd::auth::{by_kind, read_line_secret, run_in, Action, Verb};
use zygo_config::keys::{Auto, Backend, FileStore, MemStore, Secret, SecretStore};
use zygo_config::{LoadContext, ProviderKind};
use zygo_core::paths::Paths;

mod common;

/// The env variable of the `viaenv` provider.
const ENV_VAR: &str = "ZYGO_AP5_KEY";

/// A user config with an `api-key` provider of each key form, one with no key, and one of each subscription kind.
/// `base` is the base URL of `acme`.
fn config(base: &str) -> String {
    format!(
        r#"
[provider.acme]
base_url = "{base}"
dialects = ["anthropic"]
key = "keychain:acme-key"

[provider.oai]
base_url = "{base}"
dialects = ["openai"]
key = "keychain:oai-key"

[provider.viaenv]
base_url = "https://env.example.invalid"
dialects = ["anthropic"]
key = "env:{ENV_VAR}"

[provider.local]
base_url = "{base}"
dialects = ["openai"]

[provider.sub]
kind = "claude"

[provider.chat]
kind = "codex"
"#
    )
}

fn paths(root: &Path) -> Paths {
    Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("cache/sessions"),
        marketplaces_dir: root.join("cache/marketplaces"),
        plugin_store: root.join("data/plugins"),
        approvals_file: root.join("data/approvals.toml"),
        usage_db: root.join("data/usage.db"),
    }
}

/// A temporary home whose config is [`config`] with the base URL `base`.
fn fixture(base: &str) -> (tempfile::TempDir, LoadContext) {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("config.toml"), config(base)).unwrap();
    let ctx = LoadContext { paths: paths(d.path()), repo: None, team: None };
    (d, ctx)
}

/// A fresh key value; no test value is a real key.
fn value(tag: &str) -> String {
    format!("{tag}-{}", ulid::Ulid::generate())
}

/// Runs `zygo auth <args>` in process with the store `s`, the env value `env_val` of [`ENV_VAR`] and `input` on stdin.
fn go(args: &[&str], s: &dyn SecretStore, env_val: Option<&str>, input: &str, ctx: &LoadContext) -> (i32, String, String) {
    let toks: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let env = |n: &str| if n == ENV_VAR { env_val.map(OsString::from) } else { None };
    let mut stdin = Cursor::new(input.as_bytes().to_vec());
    let mut read = || read_line_secret(&mut stdin);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run_in(&toks, ctx, s, &env, &mut read, &mut out, &mut err);
    (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
}

/// Asserts that neither output holds `secret`.
fn no_secret(secret: &str, out: &str, err: &str) {
    assert!(!out.contains(secret), "stdout holds the key: {out}");
    assert!(!err.contains(secret), "stderr holds the key: {err}");
}

/// A local fake endpoint that answers one request with `status` and keeps the request head.
struct Fake {
    base: String,
    head: Arc<Mutex<String>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Fake {
    fn start(status: u16) -> Fake {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let head = Arc::new(Mutex::new(String::new()));
        let keep = head.clone();
        let thread = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            c.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let mut buf = Vec::new();
            let mut b = [0u8; 1024];
            while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = c.read(&mut b).unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&b[..n]);
            }
            *keep.lock().unwrap() = String::from_utf8_lossy(&buf).into_owned();
            let body = "{\"data\":[]}";
            let _ = write!(
                c,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        });
        Fake { base, head, thread: Some(thread) }
    }

    /// The request head, after the one request.
    fn head(mut self) -> String {
        self.thread.take().unwrap().join().unwrap();
        self.head.lock().unwrap().clone()
    }
}

/// The `zygo` binary in a scratch home with `config` as the user config, the OS key store unreachable.
fn zygo_bin(home: &Path, config: &str, args: &[&str]) -> std::process::Output {
    std::fs::write(home.join("config.toml"), config).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    common::scratch_home(&mut cmd, home);
    cmd.env_remove("DBUS_SESSION_BUS_ADDRESS").env_remove("ZYGO_SESSION_DIR").current_dir(home);
    cmd.args(args).stdin(Stdio::null()).output().expect("run zygo")
}

#[test] // A§5.7 `add`: the key from stdin goes into the provider's `keychain:` ref; a trailing newline is not part of it
fn auth_key_add_reads_stdin_into_the_keychain_ref() {
    let (_d, ctx) = fixture("https://acme.example.invalid");
    let s = MemStore::new();
    let v = value("add");
    let (code, out, err) = go(&["acme", "add"], &s, None, &format!("{v}\n"), &ctx);
    assert_eq!((code, out.as_str(), err.as_str()), (0, format!("acme: stored keychain:acme-key in {}\n", Backend::OsKeychain).as_str(), ""));
    assert_eq!(s.get("acme-key").unwrap().unwrap().expose(), v);
    assert!(s.get("acme").unwrap().is_none(), "the key goes to the ref's name, not the provider's");
    no_secret(&v, &out, &err);
}

#[test] // A§5.7 `add`: an `env:` ref exits 2 with the variable name and stores nothing
fn auth_key_add_on_an_env_ref_exits_2_naming_the_variable() {
    let (_d, ctx) = fixture("https://acme.example.invalid");
    let s = MemStore::new();
    let v = value("env");
    let (code, out, err) = go(&["viaenv", "add"], &s, None, &format!("{v}\n"), &ctx);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(err.contains(ENV_VAR) && err.starts_with("zygo auth: "), "{err}");
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(s.get(ENV_VAR).unwrap().is_none() && s.get("viaenv").unwrap().is_none());
    no_secret(&v, &out, &err);
}

#[test] // A§5.7 `add`: empty stdin stores nothing; a key alone on a line keeps no `\r\n` or blank
fn auth_key_add_empty_stdin_and_a_trailing_newline() {
    let (_d, ctx) = fixture("https://acme.example.invalid");
    let s = MemStore::new();
    assert_eq!(go(&["acme", "add"], &s, None, "", &ctx), (1, String::new(), "zygo auth: empty key\n".into()));
    assert_eq!(go(&["acme", "add"], &s, None, "\n", &ctx), (1, String::new(), "zygo auth: empty key\n".into()));
    assert!(s.get("acme-key").unwrap().is_none());
    let v = value("nl");
    assert_eq!(go(&["acme", "add"], &s, None, &format!(" {v} \r\n"), &ctx).0, 0);
    assert_eq!(s.get("acme-key").unwrap().unwrap().expose(), v);
}

#[test] // A§5.7 `add`: a provider with no key ref has nothing to store into
fn auth_key_add_without_a_key_ref_exits_2() {
    let (_d, ctx) = fixture("https://acme.example.invalid");
    let (code, out, err) = go(&["local", "add"], &MemStore::new(), None, "x\n", &ctx);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(err.starts_with("zygo auth: provider local has no key reference"), "{err}");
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

#[test] // probe: both stores refuse the write; the exit is 1, nothing is stored and no output holds the key
fn auth_key_add_a_failed_write_stores_nothing() {
    let (d, ctx) = fixture("https://acme.example.invalid");
    // The key file path is a folder, so the file store cannot write it.
    let file = d.path().join("keys-dir");
    std::fs::create_dir_all(&file).unwrap();
    let mem = Arc::new(MemStore::new());
    let a = Auto::new(Some(Box::new(Os(mem.clone(), true))), FileStore::new(file));
    let v = value("fail");
    let (code, out, err) = go(&["acme", "add"], &a, None, &format!("{v}\n"), &ctx);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.starts_with("zygo auth: cannot store keychain:acme-key: "), "{err}");
    assert!(mem.get("acme-key").unwrap().is_none());
    no_secret(&v, &out, &err);
}

#[test] // A§5.7 `list`: the provider, its key ref and `set` or `missing`
fn auth_key_list_shows_provider_ref_and_state() {
    let (_d, ctx) = fixture("https://acme.example.invalid");
    let s = MemStore::new();
    assert_eq!(go(&["acme", "list"], &s, None, "", &ctx), (0, "acme keychain:acme-key missing\n".into(), String::new()));
    let v = value("list");
    s.set("acme-key", &Secret::new(v.clone())).unwrap();
    let (code, out, err) = go(&["acme", "list"], &s, None, "", &ctx);
    assert_eq!((code, out.as_str(), err.as_str()), (0, "acme keychain:acme-key set\n", ""));
    no_secret(&v, &out, &err);
    let ev = value("envv");
    let (code, out, err) = go(&["viaenv", "list"], &s, Some(&ev), "", &ctx);
    assert_eq!((code, out.as_str()), (0, format!("viaenv env:{ENV_VAR} set\n").as_str()));
    no_secret(&ev, &out, &err);
    assert_eq!(go(&["viaenv", "list"], &s, Some(" \t"), "", &ctx).1, format!("viaenv env:{ENV_VAR} missing\n"));
    assert_eq!(go(&["local", "list"], &s, None, "", &ctx).1, "local no key\n");
}

#[test] // A§5.7 `status`: the `list` line plus the result of one live request to a local fake endpoint
fn auth_key_status_adds_one_live_request() {
    let fake = Fake::start(200);
    let (_d, ctx) = fixture(&fake.base);
    let s = MemStore::new();
    let v = value("live");
    s.set("acme-key", &Secret::new(v.clone())).unwrap();
    let (code, out, err) = go(&["acme", "status"], &s, None, "", &ctx);
    let head = fake.head();
    assert_eq!((code, out.as_str(), err.as_str()), (0, "acme keychain:acme-key set\nacme live: ok (HTTP 200)\n", ""));
    assert!(head.starts_with("GET /v1/models HTTP/1.1\r\n"), "{head}");
    assert!(head.to_ascii_lowercase().contains(&format!("x-api-key: {}", v.to_ascii_lowercase())), "the anthropic dialect sends x-api-key: {head}");
    no_secret(&v, &out, &err);
}

#[test] // A§5.7 `status`: the openai dialect sends a bearer key; a refused key exits 1 with the HTTP status only
fn auth_key_status_reports_a_refused_key() {
    let fake = Fake::start(401);
    let (_d, ctx) = fixture(&fake.base);
    let s = MemStore::new();
    let v = value("bad");
    s.set("oai-key", &Secret::new(v.clone())).unwrap();
    let (code, out, err) = go(&["oai", "status"], &s, None, "", &ctx);
    let head = fake.head();
    assert_eq!((code, out.as_str(), err.as_str()), (1, "oai keychain:oai-key set\noai live: failed (HTTP 401)\n", ""));
    assert!(head.to_ascii_lowercase().contains(&format!("authorization: bearer {}", v.to_ascii_lowercase())), "{head}");
    no_secret(&v, &out, &err);
}

#[test] // A§5.7 `status`: a missing key sends no request; an endpoint that does not answer is `unreachable`
fn auth_key_status_without_a_key_or_an_endpoint() {
    let (_d, ctx) = fixture("http://127.0.0.1:9");
    let s = MemStore::new();
    assert_eq!(
        go(&["acme", "status"], &s, None, "", &ctx),
        (1, "acme keychain:acme-key missing\nacme live: not sent (key missing)\n".into(), String::new())
    );
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let (_d2, ctx2) = fixture(&base);
    let v = value("unr");
    s.set("acme-key", &Secret::new(v.clone())).unwrap();
    let (code, out, err) = go(&["acme", "status"], &s, None, "", &ctx2);
    assert_eq!((code, out.as_str(), err.as_str()), (1, "acme keychain:acme-key set\nacme live: unreachable\n", ""));
}

#[test] // A§5.7 `status`: a provider with no key (a local endpoint) sends the request without a credential
fn auth_key_status_of_a_provider_with_no_key() {
    let fake = Fake::start(200);
    let (_d, ctx) = fixture(&fake.base);
    let (code, out, _) = go(&["local", "status"], &MemStore::new(), None, "", &ctx);
    let head = fake.head().to_ascii_lowercase();
    assert_eq!((code, out.as_str()), (0, "local no key\nlocal live: ok (HTTP 200)\n"));
    assert!(!head.contains("authorization:") && !head.contains("x-api-key:"), "{head}");
}

#[test] // A§5.7 `rm`: removes the key; a second `rm` finds none; an `env:` ref exits 2 with the variable name
fn auth_key_rm_removes_the_key() {
    let (_d, ctx) = fixture("https://acme.example.invalid");
    let s = MemStore::new();
    let v = value("rm");
    s.set("acme-key", &Secret::new(v.clone())).unwrap();
    let (code, out, err) = go(&["acme", "rm"], &s, None, "", &ctx);
    assert_eq!((code, out.as_str(), err.as_str()), (0, "acme: removed keychain:acme-key\n", ""));
    assert!(s.get("acme-key").unwrap().is_none());
    assert_eq!(go(&["acme", "rm"], &s, None, "", &ctx), (0, "acme: no key keychain:acme-key\n".into(), String::new()));
    let (code, _, err) = go(&["viaenv", "rm"], &s, Some("x"), "", &ctx);
    assert_eq!(code, 2);
    assert!(err.contains(ENV_VAR), "{err}");
}

#[test] // A§5.7: a name that is not a configured provider exits 2 and lists the configured names
fn auth_key_unknown_provider_exits_2_and_lists_the_names() {
    let (_d, ctx) = fixture("https://acme.example.invalid");
    for verb in ["add", "list", "status", "rm"] {
        let (code, out, err) = go(&["nope", verb], &MemStore::new(), None, "x\n", &ctx);
        assert_eq!((code, out.as_str()), (2, ""), "{verb}");
        assert_eq!(err, "zygo auth: no provider nope; configured: acme, anthropic, chat, claude, codex, local, oai, openai, sub, viaenv\n", "{verb}");
    }
    assert_eq!(go(&["", "list"], &MemStore::new(), None, "", &ctx).0, 2);
}

#[test] // A§5.7: the binary gives the same exit 2 and the names
fn auth_key_unknown_provider_through_the_binary() {
    let d = tempfile::tempdir().unwrap();
    let o = zygo_bin(d.path(), &config("https://acme.example.invalid"), &["auth", "nope", "list"]);
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&o.stderr),
        "zygo auth: no provider nope; configured: acme, anthropic, chat, claude, codex, local, oai, openai, sub, viaenv\n"
    );
    assert!(o.stdout.is_empty());
}

#[test] // AP-5: the `claude` and `codex` kinds take the exit 2 "not built" path until AP-15
fn auth_key_claude_and_codex_kinds_are_not_built() {
    let (_d, ctx) = fixture("https://acme.example.invalid");
    for (p, kind) in [("sub", "claude"), ("chat", "codex")] {
        for verb in ["add", "list", "status", "rm"] {
            let (code, out, err) = go(&[p, verb], &MemStore::new(), None, "x\n", &ctx);
            assert_eq!((code, out.as_str()), (2, ""), "{p} {verb}");
            assert_eq!(err, format!("zygo auth: {verb} for a provider of kind {kind} is not built\n"), "{p} {verb}");
        }
    }
    assert_eq!(by_kind(ProviderKind::Claude, Verb::Add), Action::NotBuilt(ProviderKind::Claude));
    assert_eq!(by_kind(ProviderKind::Codex, Verb::Status), Action::NotBuilt(ProviderKind::Codex));
    assert_eq!(by_kind(ProviderKind::ApiKey, Verb::Rm), Action::KeyRm);
    let d = tempfile::tempdir().unwrap();
    let o = zygo_bin(d.path(), &config("https://acme.example.invalid"), &["auth", "sub", "add"]);
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(String::from_utf8_lossy(&o.stderr), "zygo auth: add for a provider of kind claude is not built\n");
}

#[test] // A-G4: `zygo keys` is not a verb; `zygo auth` is a command
fn auth_key_zygo_keys_is_not_a_verb() {
    let d = tempfile::tempdir().unwrap();
    for args in [&["keys", "list"][..], &["keys", "set", "acme"], &["keys"]] {
        let o = zygo_bin(d.path(), "", args);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&o.stderr).contains("unrecognized subcommand 'keys'"), "{args:?}");
    }
    let names: Vec<String> = zygo::cmd::cli_command().get_subcommands().map(|c| c.get_name().to_string()).collect();
    assert!(names.contains(&"auth".to_string()) && !names.contains(&"keys".to_string()), "{names:?}");
    assert!(!zygo_core::verbs::VERB_SPECS.iter().any(|v| v.name == "keys"));
}

#[test] // A§5.7 "No output holds a secret": each verb, with the key present in the store and in the env
fn auth_key_no_output_holds_the_key() {
    let fake = Fake::start(200);
    let (_d, ctx) = fixture(&fake.base);
    let s = MemStore::new();
    let v = value("sec");
    let ev = value("esec");
    let mut runs = Vec::new();
    runs.push(go(&["acme", "add"], &s, Some(&ev), &format!("{v}\n"), &ctx));
    runs.push(go(&["acme", "status"], &s, Some(&ev), "", &ctx));
    fake.head();
    for (p, verb) in [("acme", "list"), ("viaenv", "list"), ("viaenv", "add"), ("viaenv", "rm"), ("sub", "add"), ("nope", "add"), ("acme", "rm")] {
        runs.push(go(&[p, verb], &s, Some(&ev), &format!("{v}\n"), &ctx));
    }
    for (_, out, err) in &runs {
        no_secret(&v, out, err);
        no_secret(&ev, out, err);
    }
}
