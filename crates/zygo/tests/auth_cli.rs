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
#[path = "common/fake_cli.rs"]
mod fake_cli;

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

#[test] // A§5.7 `status`, C3: a clear-text base URL of a remote host gets no request; the key is not sent (stage 5's rule)
fn auth_key_status_sends_no_key_over_plain_http_to_a_remote_host() {
    let fake = Fake::start(200);
    let port = fake.base.rsplit(':').next().unwrap().to_string();
    // The IPv4-mapped form of 127.0.0.1 reaches the local fake endpoint, but it is not a loopback host for stage 5: a
    // remote `http://` host that a test can observe.
    let remote = format!("http://[::ffff:127.0.0.1]:{port}");
    assert!(!zygo_proxy::provider::upstream_allowed(&remote), "stage 5 refuses {remote}");
    let (_d, ctx) = fixture(&remote);
    let s = MemStore::new();
    let v = value("clear");
    s.set("acme-key", &Secret::new(v.clone())).unwrap();
    let (code, out, err) = go(&["acme", "status"], &s, None, "", &ctx);
    // The probe: the fake endpoint's first connection is this one, when no request came before it.
    // A refused probe: the endpoint already took its one connection.
    if let Ok(mut probe) = std::net::TcpStream::connect(fake.base.trim_start_matches("http://")) {
        let _ = probe.write_all(b"PROBE / HTTP/1.1\r\n\r\n");
    }
    let head = fake.head();
    assert!(head.starts_with("PROBE "), "the endpoint got a request: {head}");
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (1, "acme keychain:acme-key set\nacme live: not sent (clear-text base URL of a remote host)\n", "")
    );
    no_secret(&v, &out, &err);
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

#[test] // D69: `zygo auth list` (no provider) prints the `list` lines of every configured provider, in the order of
        // the provider names (the order of the configured names above); no output holds a key
fn auth_list_without_a_provider_lists_every_provider() {
    let (d, ctx) = fixture("https://acme.example.invalid");
    let home = d.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let s = MemStore::new();
    let (k, ev) = (value("all"), value("envv"));
    s.set("acme-key", &Secret::new(k.clone())).unwrap();
    let env = |n: &str| match n {
        ENV_VAR => Some(OsString::from(&ev)),
        "HOME" => Some(home.clone().into_os_string()),
        _ => None,
    };
    let mut read = || -> std::io::Result<String> { panic!("list reads no key") };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run_in(&["list".to_string()], &ctx, &s, &env, &mut read, &mut out, &mut err);
    let (out, err) = (String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap());
    let codex = home.join(".codex");
    let chat = ctx.paths.data_dir.join("auth").join("codex").join("default");
    let chat = if chat.exists() { chat } else { codex.clone() };
    let want = format!(
        "acme keychain:acme-key set\n\
         anthropic env:ANTHROPIC_API_KEY missing\n\
         chat default {} no login\n\
         claude default {} no login\n\
         codex default {} no login\n\
         local no key\n\
         oai keychain:oai-key missing\n\
         openai env:OPENAI_API_KEY missing\n\
         sub default {} no login\n\
         viaenv env:{ENV_VAR} set\n\
         server token no key\n",
        chat.display(),
        home.join(".claude").display(),
        codex.display(),
        home.join(".claude").display()
    );
    assert_eq!((code, out.as_str(), err.as_str()), (0, want.as_str(), ""));
    no_secret(&k, &out, &err);
    no_secret(&ev, &out, &err);
}

#[test] // D69: through the binary `zygo auth list` exits 0; `zygo auth <provider>` with no verb still exits 2; a provider
        // named `list` keeps `zygo auth list <verb>`
fn auth_list_without_a_provider_through_the_binary() {
    let d = tempfile::tempdir().unwrap();
    let cfg = config("https://acme.example.invalid")
        + "\n[provider.list]\nbase_url = \"https://list.example.invalid\"\ndialects = [\"openai\"]\nkey = \"keychain:list-key\"\n";
    let o = zygo_bin(d.path(), &cfg, &["auth", "list"]);
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let first: Vec<&str> = out.lines().map(|l| l.split(' ').next().unwrap()).collect();
    assert_eq!(first, ["acme", "anthropic", "chat", "claude", "codex", "list", "local", "oai", "openai", "sub", "viaenv", "server"], "{out}");
    assert!(out.lines().any(|l| l == "list keychain:list-key missing"), "{out}");
    let o = zygo_bin(d.path(), &cfg, &["auth", "list", "list"]);
    assert_eq!((o.status.code(), String::from_utf8_lossy(&o.stdout).as_ref()), (Some(0), "list keychain:list-key missing\n"));
    let o = zygo_bin(d.path(), &cfg, &["auth", "acme"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("<VERB>"), "{}", String::from_utf8_lossy(&o.stderr));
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

#[test] // A§5.7: `by_kind` gives each kind its own actions; a claude provider without a name exits 2 through the binary
fn auth_key_by_kind_selects_the_action_of_each_kind() {
    assert_eq!(by_kind(ProviderKind::ApiKey, Verb::Rm), Action::KeyRm);
    assert_eq!(by_kind(ProviderKind::Claude, Verb::Add), Action::ClaudeAdd);
    assert_eq!(by_kind(ProviderKind::Claude, Verb::List), Action::ClaudeList);
    assert_eq!(by_kind(ProviderKind::Claude, Verb::Status), Action::ClaudeList);
    assert_eq!(by_kind(ProviderKind::Claude, Verb::Rm), Action::ClaudeRm);
    assert_eq!(by_kind(ProviderKind::Codex, Verb::Add), Action::CodexAdd);
    assert_eq!(by_kind(ProviderKind::Codex, Verb::List), Action::CodexList);
    assert_eq!(by_kind(ProviderKind::Codex, Verb::Status), Action::CodexStatus);
    assert_eq!(by_kind(ProviderKind::Codex, Verb::Rm), Action::CodexRm);
    let d = tempfile::tempdir().unwrap();
    let o = zygo_bin(d.path(), &config("https://acme.example.invalid"), &["auth", "sub", "add"]);
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(String::from_utf8_lossy(&o.stderr), "zygo auth: provider sub of kind claude: add needs an account name\n");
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

// ---- The login kinds `claude` and `codex` (A§5.7 columns `claude` and `codex`; node AP-15). Each test runs the
// binary with an empty environment except a temporary HOME, the fake programs of `fake_cli` alone on PATH and the test
// seams of the Codex backend and token endpoint (local fakes). No test runs a real vendor program.

/// The config of the login tests: a `claude` provider and `codex` providers of the default account, of `work`, of a
/// name that is not valid and of `evil`.
const LOGIN_CFG: &str = r#"
[provider.sub]
kind = "claude"

[provider.chat]
kind = "codex"

[provider.chat-work]
kind = "codex"
account = "work"

[provider.chat-bad]
kind = "codex"
account = "../x"

[provider.chat-evil]
kind = "codex"
account = "evil"
"#;

/// The test seam of the Codex backend base URL (feature `test-hooks`).
const BACKEND_VAR: &str = "ZYGO_TEST_CODEX_BACKEND";
/// The test seam of the token endpoint URL (feature `test-hooks`).
const TOKEN_VAR: &str = "ZYGO_TEST_CODEX_TOKEN_URL";

/// A temporary home with [`LOGIN_CFG`], the fake programs and their log.
#[cfg(unix)]
struct Home {
    d: tempfile::TempDir,
    bin: std::path::PathBuf,
    log: std::path::PathBuf,
}

#[cfg(unix)]
impl Home {
    fn new() -> Home {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("config.toml"), LOGIN_CFG).unwrap();
        let bin = fake_cli::bin_dir(d.path());
        let log = d.path().join("fake.log");
        Home { d, bin, log }
    }
    fn home(&self) -> &Path {
        self.d.path()
    }
    fn auth(&self, kind: &str) -> std::path::PathBuf {
        self.home().join(".local/share/zygo/auth").join(kind)
    }
    /// The `list` line of the account `default` (`~/.claude`) of the provider `sub`, with no login.
    fn default_line(&self) -> String {
        format!("sub default {} no login\n", self.home().join(".claude").display())
    }
    fn claude_dir(&self, n: &str) -> std::path::PathBuf {
        self.auth("claude").join(n)
    }
    fn codex_dir(&self, n: &str) -> std::path::PathBuf {
        self.auth("codex").join(n)
    }
    /// `zygo auth <args>` with the fake programs on PATH and `env`.
    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
        self.run_path(self.bin.as_os_str(), args, env)
    }
    /// `zygo auth <args>` with PATH `path`.
    fn run_path(&self, path: &std::ffi::OsStr, args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
        cmd.env_clear();
        common::scratch_home(&mut cmd, self.home());
        cmd.env("PATH", path).env(fake_cli::LOG, &self.log).current_dir(self.home());
        for (k, v) in env {
            cmd.env(k, v);
        }
        let o = cmd.arg("auth").args(args).stdin(Stdio::null()).output().expect("run zygo");
        (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    }
}

#[cfg(unix)]
fn mode(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

/// The `list` state of a Claude account with a login: Claude Code keeps the login in the macOS keychain, not in the
/// directory, so the state there is `unknown`.
fn logged_in() -> &'static str {
    if cfg!(target_os = "macos") {
        "unknown"
    } else {
        "logged in"
    }
}

/// `exp` (seconds since the epoch) as RFC 3339 UTC, the form of the expiry in a `codex` line.
fn rfc(exp: u64) -> String {
    time::OffsetDateTime::from_unix_timestamp(exp as i64).unwrap().format(&time::format_description::well_known::Rfc3339).unwrap()
}

/// Asserts that no output of `runs` holds any of `secrets`.
fn no_token(secrets: &[&str], runs: &[&(i32, String, String)]) {
    for (_, out, err) in runs {
        for s in secrets {
            no_secret(s, out, err);
        }
    }
}

#[cfg(unix)]
#[test] // A§5.7 `add` (claude): makes the account directory with mode 0700 and runs `claude` with CLAUDE_CONFIG_DIR set to it
fn auth_login_claude_add_makes_the_account_and_runs_claude() {
    let h = Home::new();
    let r = h.run(&["sub", "add", "work"], &[(fake_cli::MODE, "login")]);
    let dir = h.claude_dir("work");
    assert_eq!((r.0, r.1.as_str()), (0, format!("sub work {} {}\n", dir.display(), logged_in()).as_str()), "{}", r.2);
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&h.auth("claude")), 0o700);
    let log = fake_cli::log_lines(&h.log);
    assert_eq!(log, vec![("claude".into(), String::new(), dir.display().to_string(), "dir".into())]);
}

#[cfg(unix)]
#[test] // A§5.7 `add` (codex): makes the directory of the entry's account with mode 0700 and runs `codex login` with CODEX_HOME
fn auth_login_codex_add_runs_codex_login_with_codex_home() {
    let h = Home::new();
    let exp = fake_cli::now_s() + 3600;
    let (at, rt) = (fake_cli::jwt(exp), fake_cli::random_part());
    let auth = fake_cli::auth_json(&at, &rt, "acct-1");
    let r = h.run(&["chat-work", "add"], &[(fake_cli::MODE, "login"), (fake_cli::CODEX_AUTH, &auth)]);
    let dir = h.codex_dir("work");
    assert_eq!((r.0, r.1.as_str()), (0, format!("chat-work work {} ok until {}\n", dir.display(), rfc(exp)).as_str()), "{}", r.2);
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(fake_cli::log_lines(&h.log), vec![("codex".into(), "login".into(), dir.display().to_string(), "dir".into())]);
    // The name of the entry's account is accepted as the argument.
    let r2 = h.run(&["chat-work", "add", "work"], &[(fake_cli::MODE, "nologin")]);
    assert_eq!(r2.0, 0, "{}", r2.2);
    no_token(&[&at, &rt], &[&r, &r2]);
}

#[cfg(unix)]
#[test] // A§5.7 `add` (claude): `<name>` is required
fn auth_login_claude_add_without_a_name_exits_2() {
    let h = Home::new();
    let (code, out, err) = h.run(&["sub", "add"], &[(fake_cli::MODE, "login")]);
    assert_eq!((code, out.as_str(), err.as_str()), (2, "", "zygo auth: provider sub of kind claude: add needs an account name\n"));
    assert!(fake_cli::log_lines(&h.log).is_empty());
    assert!(!h.auth("claude").exists());
}

#[cfg(unix)]
#[test] // D6: `add` refuses a name that equals an existing account folder under ASCII case folding; the same name is kept
fn auth_login_add_refuses_a_case_only_twin() {
    let h = Home::new();
    std::fs::create_dir_all(h.claude_dir("Work")).unwrap();
    std::fs::create_dir_all(h.codex_dir("Work")).unwrap();
    for args in [["sub", "add", "work"], ["chat-work", "add", "work"]] {
        let (code, out, err) = h.run(&args, &[(fake_cli::MODE, "login")]);
        let want = format!("zygo auth: {}: the account Work exists; a name that differs only in case is refused\n", args[0]);
        assert_eq!((code, out.as_str(), err.as_str()), (2, "", want.as_str()));
    }
    assert!(fake_cli::log_lines(&h.log).is_empty());
    let r = h.run(&["sub", "add", "Work"], &[(fake_cli::MODE, "login")]);
    assert_eq!(r.0, 0, "{}", r.2);
}

#[cfg(unix)]
#[test] // A§5.7 `add` (codex): without `<name>` the account is `default`, CODEX_HOME = ~/.codex
fn auth_login_codex_add_without_a_name_uses_default() {
    let h = Home::new();
    let r = h.run(&["chat", "add"], &[(fake_cli::MODE, "nologin")]);
    let dir = h.home().join(".codex");
    assert_eq!((r.0, r.1.as_str()), (0, format!("chat default {} no login\n", dir.display()).as_str()), "{}", r.2);
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(fake_cli::log_lines(&h.log), vec![("codex".into(), "login".into(), dir.display().to_string(), "dir".into())]);
    assert!(!h.auth("codex").exists(), "the default account is not under the data dir");
    assert_eq!(h.run(&["chat", "add", "default"], &[(fake_cli::MODE, "nologin")]).0, 0);
}

#[cfg(unix)]
#[test] // A§5.7: a vendor program that is not on PATH exits 2 and names it; nothing is made
fn auth_login_add_without_the_vendor_program_exits_2_naming_it() {
    let h = Home::new();
    let empty = h.home().join("emptybin");
    std::fs::create_dir_all(&empty).unwrap();
    let (code, out, err) = h.run_path(empty.as_os_str(), &["sub", "add", "work"], &[]);
    assert_eq!((code, out.as_str(), err.as_str()), (2, "", "zygo auth: claude is not on PATH; install it to add an account\n"));
    assert!(!h.claude_dir("work").exists());
    let (code, out, err) = h.run_path(empty.as_os_str(), &["chat", "add"], &[]);
    assert_eq!((code, out.as_str(), err.as_str()), (2, "", "zygo auth: codex is not on PATH; install it to add an account\n"));
    assert!(!h.home().join(".codex").exists());
}

#[cfg(unix)]
#[test] // A§5.7 `list` and `status` (claude): each account, its directory and `logged in` or `no login`, from the presence of the login file only
fn auth_login_claude_list_reads_the_presence_of_the_login_only() {
    use std::os::unix::fs::PermissionsExt;
    let h = Home::new();
    assert_eq!(h.run(&["sub", "list"], &[]), (0, h.default_line(), String::new()));
    let (a, b) = (h.claude_dir("alpha"), h.claude_dir("beta"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    // The content is not a login and cannot be read: only its presence counts.
    let secret = fake_cli::random_part();
    let cred = a.join(".credentials.json");
    std::fs::write(&cred, &secret).unwrap();
    std::fs::set_permissions(&cred, std::fs::Permissions::from_mode(0o000)).unwrap();
    std::fs::write(h.auth("claude").join("a-file"), "").unwrap();
    let want = format!("{}sub alpha {} {}\nsub beta {} no login\n", h.default_line(), a.display(), logged_in(), b.display());
    let list = h.run(&["sub", "list"], &[]);
    assert_eq!(list, (0, want.clone(), String::new()));
    let status = h.run(&["sub", "status"], &[]);
    assert_eq!(status, (0, want, String::new()), "status (claude) is the list line");
    let one = h.run(&["sub", "status", "beta"], &[]);
    assert_eq!(one, (0, format!("sub beta {} no login\n", b.display()), String::new()));
    let none = h.run(&["sub", "status", "gamma"], &[]);
    assert_eq!(none, (1, format!("sub gamma {} no account\n", h.claude_dir("gamma").display()), String::new()));
    no_token(&[&secret], &[&list, &status, &one]);
}

#[cfg(unix)]
#[test] // operator report 2026-12-06: `list` shows the account `default`, Claude Code's own login (`~/.claude`, or the
        // directory of CLAUDE_CONFIG_DIR), which a launch with no `claude_account` uses; `status default` is its line
fn auth_login_claude_list_shows_the_default_login() {
    let h = Home::new();
    let own = h.home().join(".claude");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join(".credentials.json"), "{}").unwrap();
    let line = format!("sub default {} {}\n", own.display(), logged_in());
    assert_eq!(h.run(&["sub", "list"], &[]), (0, line.clone(), String::new()));
    assert_eq!(h.run(&["sub", "status", "default"], &[]), (0, line, String::new()));
    let other = h.home().join("cfg");
    std::fs::create_dir_all(&other).unwrap();
    let env = [("CLAUDE_CONFIG_DIR", other.to_str().unwrap())];
    assert_eq!(h.run(&["sub", "list"], &env), (0, format!("sub default {} no login\n", other.display()), String::new()));
}

#[cfg(unix)]
#[test] // operator test: a linked account folder is an account, as at launch (`claude_account` follows the link); list and
        // status show the folder it points to; rm removes the link only, never that folder
fn auth_login_claude_linked_account_is_an_account() {
    let h = Home::new();
    let target = h.home().join("elsewhere").join("acct");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join(".credentials.json"), "{}").unwrap();
    std::fs::create_dir_all(h.auth("claude")).unwrap();
    std::os::unix::fs::symlink(&target, h.claude_dir("linked")).unwrap();
    let real = std::fs::canonicalize(&target).unwrap();
    let line = format!("sub linked {} {}\n", real.display(), logged_in());
    let all = format!("{}{line}", h.default_line());
    assert_eq!(h.run(&["sub", "list"], &[]), (0, all.clone(), String::new()));
    assert_eq!(h.run(&["sub", "status"], &[]), (0, all.clone(), String::new()));
    assert_eq!(h.run(&["sub", "status", "linked"], &[]), (0, line.clone(), String::new()));
    // A link to no directory is no account.
    std::os::unix::fs::symlink(h.home().join("gone"), h.claude_dir("dangling")).unwrap();
    let dangling = h.run(&["sub", "status", "dangling"], &[]);
    assert_eq!(dangling, (1, format!("sub dangling {} no account\n", h.claude_dir("dangling").display()), String::new()));
    assert_eq!(h.run(&["sub", "list"], &[]), (0, all, String::new()));
    // rm removes the link and keeps the folder it points to, with its files.
    let (code, out, err) = h.run(&["sub", "rm", "linked"], &[]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert_eq!(out, format!("sub: removed the link {} of account linked; {} is kept\n", h.claude_dir("linked").display(), real.display()));
    assert!(std::fs::symlink_metadata(h.claude_dir("linked")).is_err());
    assert!(target.join(".credentials.json").is_file());
    // A link whose folder is in use (CLAUDE_CONFIG_DIR) is refused, and the link stays.
    std::os::unix::fs::symlink(&target, h.claude_dir("busy")).unwrap();
    assert_eq!(h.run(&["sub", "rm", "busy"], &[("CLAUDE_CONFIG_DIR", target.to_str().unwrap())]).0, 1);
    assert!(std::fs::symlink_metadata(h.claude_dir("busy")).is_ok_and(|m| m.file_type().is_symlink()));
    assert!(target.join(".credentials.json").is_file());
}

#[cfg(unix)]
#[test] // A§5.7 `list` (codex): the account, its directory, `ok`, `expired` or `no login`, and the expiry time
fn auth_login_codex_list_shows_ok_expired_or_no_login_with_the_expiry() {
    let h = Home::new();
    let work = h.codex_dir("work");
    let r1 = h.run(&["chat-work", "list"], &[]);
    assert_eq!(r1, (0, format!("chat-work work {} no login\n", work.display()), String::new()));
    let old = fake_cli::now_s() - 100;
    let (at, rt) = (fake_cli::jwt(old), fake_cli::random_part());
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("auth.json"), fake_cli::auth_json(&at, &rt, "acct-2")).unwrap();
    let r2 = h.run(&["chat-work", "list"], &[]);
    assert_eq!(r2, (0, format!("chat-work work {} expired at {}\n", work.display(), rfc(old)), String::new()));
    let new = fake_cli::now_s() + 7200;
    let (at2, rt2) = (fake_cli::jwt(new), fake_cli::random_part());
    let def = h.home().join(".codex");
    std::fs::create_dir_all(&def).unwrap();
    std::fs::write(def.join("auth.json"), fake_cli::auth_json(&at2, &rt2, "acct-3")).unwrap();
    let r3 = h.run(&["chat", "list"], &[]);
    assert_eq!(r3, (0, format!("chat default {} ok until {}\n", def.display(), rfc(new)), String::new()));
    no_token(&[&at, &rt, &at2, &rt2], &[&r1, &r2, &r3]);
}

#[cfg(unix)]
#[test] // A§5.7 `status` (codex): the `list` line and one live request to the backend with the account's token
fn auth_login_codex_status_makes_one_live_request() {
    let h = Home::new();
    let backend = fake_cli::FakeHttp::start(vec![(200, "{\"models\":[]}".into())]);
    let token = fake_cli::FakeHttp::start(vec![]);
    let exp = fake_cli::now_s() + 3600;
    let (at, rt) = (fake_cli::jwt(exp), fake_cli::random_part());
    let def = h.home().join(".codex");
    std::fs::create_dir_all(&def).unwrap();
    std::fs::write(def.join("auth.json"), fake_cli::auth_json(&at, &rt, "acct-4")).unwrap();
    let tu = format!("{}/oauth/token", token.base);
    let r = h.run(&["chat", "status"], &[(BACKEND_VAR, &backend.base), (TOKEN_VAR, &tu)]);
    let want = format!("chat default {} ok until {}\nchat live: ok (HTTP 200)\n", def.display(), rfc(exp));
    assert_eq!((r.0, r.1.as_str(), r.2.as_str()), (0, want.as_str(), ""));
    let reqs = backend.requests();
    assert_eq!(reqs.len(), 1, "{reqs:?}");
    assert!(reqs[0].head.starts_with("GET /models?client_version="), "{}", reqs[0].head);
    assert_eq!(reqs[0].header("authorization"), Some(format!("Bearer {at}")));
    assert_eq!(reqs[0].header("chatgpt-account-id").as_deref(), Some("acct-4"));
    assert!(token.requests().is_empty(), "a token outside the margin is not renewed");
    // A refused token: exit 1 with the HTTP status only.
    let refused = fake_cli::FakeHttp::start(vec![(401, "{\"error\":\"x\"}".into())]);
    let r2 = h.run(&["chat", "status"], &[(BACKEND_VAR, &refused.base), (TOKEN_VAR, &tu)]);
    assert_eq!((r2.0, r2.1.lines().last()), (1, Some("chat live: failed (HTTP 401)")));
    // No login: no request.
    let r3 = h.run(&["chat-work", "status"], &[(BACKEND_VAR, &backend.base), (TOKEN_VAR, &tu)]);
    assert_eq!((r3.0, r3.1.lines().last()), (1, Some("chat-work live: not sent (no login)")));
    assert_eq!(backend.requests().len(), 1);
    no_token(&[&at, &rt], &[&r, &r2, &r3]);
}

#[cfg(unix)]
#[test] // A§5.7 `status` (codex), AP-17 live run: the backend answers `/models` 400 without `client_version`, 200 with
        // the Codex version of the PA1 record
fn auth_login_codex_status_sends_the_client_version_of_the_record() {
    let rec: serde_json::Value =
        serde_json::from_slice(&std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/codex-login/result.json")).unwrap())
            .unwrap();
    let query = format!("client_version={}", rec["codex_version"].as_str().unwrap());
    let want_line = format!("GET /models?{query} HTTP/1.1\r\n");
    let h = Home::new();
    let backend = fake_cli::FakeHttp::start_by(1, move |r| {
        if r.head.starts_with(&want_line) {
            (200, "{\"models\":[]}".into())
        } else {
            (400, "{\"detail\":\"client_version is required\"}".into())
        }
    });
    let token = fake_cli::FakeHttp::start(vec![]);
    let exp = fake_cli::now_s() + 3600;
    let (at, rt) = (fake_cli::jwt(exp), fake_cli::random_part());
    let def = h.home().join(".codex");
    std::fs::create_dir_all(&def).unwrap();
    std::fs::write(def.join("auth.json"), fake_cli::auth_json(&at, &rt, "acct-5")).unwrap();
    let tu = format!("{}/oauth/token", token.base);
    let r = h.run(&["chat", "status"], &[(BACKEND_VAR, &backend.base), (TOKEN_VAR, &tu)]);
    let reqs = backend.requests();
    assert_eq!(reqs.len(), 1, "{reqs:?}");
    assert_eq!((r.0, r.1.lines().last()), (0, Some("chat live: ok (HTTP 200)")), "{}", reqs[0].head.lines().next().unwrap());
    no_token(&[&at, &rt], &[&r]);
}

#[cfg(unix)]
#[test] // A§5.7 `status` (codex): an expired token is renewed once at the token endpoint before the live request
fn auth_login_codex_status_refreshes_once_when_expired() {
    let h = Home::new();
    let new_exp = fake_cli::now_s() + 864000;
    let (new_at, new_rt) = (fake_cli::jwt(new_exp), fake_cli::random_part());
    let answer = format!(r#"{{"access_token":"{new_at}","refresh_token":"{new_rt}","id_token":"{}"}}"#, fake_cli::jwt(new_exp));
    let token = fake_cli::FakeHttp::start(vec![(200, answer)]);
    let backend = fake_cli::FakeHttp::start(vec![(200, "{\"models\":[]}".into())]);
    let old = fake_cli::now_s() - 100;
    let (at, rt) = (fake_cli::jwt(old), fake_cli::random_part());
    let work = h.codex_dir("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("auth.json"), fake_cli::auth_json(&at, &rt, "acct-5")).unwrap();
    let tu = format!("{}/oauth/token", token.base);
    let r = h.run(&["chat-work", "status"], &[(BACKEND_VAR, &backend.base), (TOKEN_VAR, &tu)]);
    let want = format!(
        "chat-work work {} expired at {}\nchat-work work: renewed, ok until {}\nchat-work live: ok (HTTP 200)\n",
        work.display(),
        rfc(old),
        rfc(new_exp)
    );
    assert_eq!((r.0, r.1.as_str(), r.2.as_str()), (0, want.as_str(), ""));
    let t = token.requests();
    assert_eq!(t.len(), 1, "one refresh: {t:?}");
    assert!(t[0].head.starts_with("POST /oauth/token HTTP/1.1\r\n") && t[0].body.contains(&rt), "{t:?}");
    let b = backend.requests();
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].header("authorization"), Some(format!("Bearer {new_at}")));
    let file = std::fs::read_to_string(work.join("auth.json")).unwrap();
    assert!(file.contains(&new_at) && file.contains(&new_rt) && !file.contains(&at), "written back in the vendor's form");
    no_token(&[&at, &rt, &new_at, &new_rt], &[&r]);
}

#[cfg(unix)]
#[test] // A§5.6 item 3: a refused refresh sends no live request and exits 1 with the vendor's code and no token
fn auth_login_codex_status_reports_a_failed_refresh() {
    let h = Home::new();
    let token = fake_cli::FakeHttp::start(vec![(401, r#"{"error":"refresh_token_expired"}"#.into())]);
    let backend = fake_cli::FakeHttp::start(vec![(200, "{}".into())]);
    let old = fake_cli::now_s() - 100;
    let (at, rt) = (fake_cli::jwt(old), fake_cli::random_part());
    let work = h.codex_dir("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("auth.json"), fake_cli::auth_json(&at, &rt, "acct-6")).unwrap();
    let tu = format!("{}/oauth/token", token.base);
    let r = h.run(&["chat-work", "status"], &[(BACKEND_VAR, &backend.base), (TOKEN_VAR, &tu)]);
    let want =
        format!("chat-work work {} expired at {}\nchat-work live: not sent (refresh failed: refresh_token_expired)\n", work.display(), rfc(old));
    assert_eq!((r.0, r.1.as_str()), (1, want.as_str()), "{}", r.2);
    assert_eq!(token.requests().len(), 1);
    assert!(backend.requests().is_empty());
    no_token(&[&at, &rt], &[&r]);
}

#[cfg(unix)]
#[test] // A§5.7 `rm`: removes the account directory; a second `rm` finds none
fn auth_login_rm_removes_the_account_directory() {
    let h = Home::new();
    let c = h.claude_dir("work");
    std::fs::create_dir_all(c.join("sub")).unwrap();
    std::fs::write(c.join(".credentials.json"), "{}").unwrap();
    assert_eq!(h.run(&["sub", "rm", "work"], &[]), (0, format!("sub: removed account work ({})\n", c.display()), String::new()));
    assert!(!c.exists() && h.auth("claude").is_dir());
    assert_eq!(h.run(&["sub", "rm", "work"], &[]), (0, "sub: no account work\n".into(), String::new()));
    let x = h.codex_dir("work");
    std::fs::create_dir_all(&x).unwrap();
    std::fs::write(x.join("auth.json"), "{}").unwrap();
    assert_eq!(h.run(&["chat-work", "rm"], &[]), (0, format!("chat-work: removed account work ({})\n", x.display()), String::new()));
    assert!(!x.exists());
    assert_eq!(h.run(&["chat-work", "rm", "work"], &[]), (0, "chat-work: no account work\n".into(), String::new()));
}

#[cfg(unix)]
#[test] // A§5.7 `rm`: `default`, ~/.codex, Claude Code's own directory and anything outside <data_dir>/auth/<kind>/ are refused
fn auth_login_rm_refuses_default_and_the_vendor_directories() {
    let h = Home::new();
    let (codex_home, claude_home) = (h.home().join(".codex"), h.home().join(".claude"));
    for d in [&codex_home, &claude_home] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("keep"), "x").unwrap();
    }
    let (code, out, err) = h.run(&["sub", "rm", "default"], &[]);
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (2, "", "zygo auth: sub: the account default is Claude Code's own directory; zygo does not remove it\n")
    );
    for args in [&["chat", "rm"][..], &["chat", "rm", "default"]] {
        let (code, out, err) = h.run(args, &[]);
        assert_eq!((code, out.as_str()), (2, ""), "{args:?}");
        assert_eq!(err, "zygo auth: chat: the account default is the Codex program's own directory ~/.codex; zygo does not remove it\n");
    }
    // An account entry that is a link to ~/.codex or to ~/.claude.
    std::fs::create_dir_all(h.auth("codex")).unwrap();
    std::os::unix::fs::symlink(&codex_home, h.codex_dir("evil")).unwrap();
    let (code, _, err) = h.run(&["chat-evil", "rm"], &[]);
    assert_eq!(code, 1, "{err}");
    assert!(err.starts_with(&format!("zygo auth: chat-evil: refused to remove {}: ", h.codex_dir("evil").display())), "{err}");
    std::fs::create_dir_all(h.auth("claude")).unwrap();
    std::os::unix::fs::symlink(&claude_home, h.claude_dir("link")).unwrap();
    assert_eq!(h.run(&["sub", "rm", "link"], &[]).0, 1);
    // A kind directory that is a link to a directory outside the data dir.
    let outside = h.home().join("outside");
    std::fs::create_dir_all(outside.join("x")).unwrap();
    std::fs::remove_dir_all(h.auth("claude")).unwrap();
    std::os::unix::fs::symlink(&outside, h.auth("claude")).unwrap();
    assert_eq!(h.run(&["sub", "rm", "x"], &[]).0, 1);
    assert!(outside.join("x").is_dir());
    std::fs::remove_file(h.auth("claude")).unwrap();
    // The directory that CLAUDE_CONFIG_DIR names (a session's Claude Code directory).
    let inuse = h.claude_dir("inuse");
    std::fs::create_dir_all(&inuse).unwrap();
    assert_eq!(h.run(&["sub", "rm", "inuse"], &[("CLAUDE_CONFIG_DIR", inuse.to_str().unwrap())]).0, 1);
    assert!(inuse.is_dir());
    for d in [&codex_home, &claude_home] {
        assert!(d.join("keep").is_file(), "{} was touched", d.display());
    }
}

#[cfg(unix)]
#[test] // A§5.7: a name that is not valid exits 2 and makes or removes nothing; a codex name that differs from the entry's account exits 2
fn auth_login_a_name_that_is_not_valid_exits_2() {
    let h = Home::new();
    let victim = h.home().join("victim");
    std::fs::create_dir_all(&victim).unwrap();
    let long = "x".repeat(49);
    for name in ["../../../../victim", "../x", "a/b", ".hidden", "..", "a b", long.as_str()] {
        for verb in ["add", "status", "rm"] {
            let (code, out, err) = h.run(&["sub", verb, name], &[(fake_cli::MODE, "login")]);
            assert_eq!((code, out.as_str()), (2, ""), "{verb} {name:?}");
            assert_eq!(err, format!("zygo auth: the account name {}\n", zygo_config::profile::ACCOUNT_NAME), "{verb} {name:?}");
        }
        let (code, _, _) = h.run(&["chat", "add", name], &[(fake_cli::MODE, "login")]);
        assert_eq!(code, 2, "codex {name:?}");
    }
    let (code, _, err) = h.run(&["chat-work", "add", "other"], &[(fake_cli::MODE, "login")]);
    assert_eq!((code, err.as_str()), (2, "zygo auth: provider chat-work uses the account work; the name other differs\n"));
    let (code, _, err) = h.run(&["chat-bad", "list"], &[]);
    assert_eq!(
        (code, err.as_str()),
        (2, format!("zygo auth: provider chat-bad: the account name {}\n", zygo_config::profile::ACCOUNT_NAME).as_str())
    );
    assert!(fake_cli::log_lines(&h.log).is_empty(), "no vendor program ran");
    assert!(victim.is_dir() && !h.auth("claude").exists() && !h.auth("codex").exists());
}

#[cfg(unix)]
#[test] // probe: a vendor program that fails or is killed during `add`: exit 1, the account directory stays with no login
fn auth_login_add_a_failed_or_killed_vendor_program_leaves_an_empty_account() {
    let h = Home::new();
    for (m, what) in [("fail", "exit status: 3"), ("kill", "signal: 9")] {
        let name = format!("acct-{m}");
        let (code, out, err) = h.run(&["sub", "add", &name], &[(fake_cli::MODE, m)]);
        let dir = h.claude_dir(&name);
        assert_eq!((code, out.as_str()), (1, ""), "{m}");
        assert!(err.contains(&format!("\nzygo auth: claude ended with {what}")), "{m}: {err}");
        assert!(err.contains(&format!("the account directory {} stays", dir.display())), "{err}");
        assert_eq!(mode(&dir), 0o700);
        assert!(h.run(&["sub", "list"], &[]).1.contains(&format!("sub {name} {} no login\n", dir.display())));
    }
    let (code, _, err) = h.run(&["chat-work", "add"], &[(fake_cli::MODE, "fail")]);
    assert_eq!(code, 1);
    assert!(err.starts_with("zygo auth: codex ended with exit status: 3"), "{err}");
    assert_eq!(h.run(&["chat-work", "list"], &[]).1, format!("chat-work work {} no login\n", h.codex_dir("work").display()));
}

#[cfg(unix)]
#[test] // probe: an account directory with wrong permissions gets mode 0700 on `add`; a link in its place is refused
fn auth_login_add_sets_0700_on_an_existing_account_directory() {
    use std::os::unix::fs::PermissionsExt;
    let h = Home::new();
    let dir = h.claude_dir("wide");
    std::fs::create_dir_all(&dir).unwrap();
    for d in [h.home().join(".local/share/zygo/auth"), h.auth("claude"), dir.clone()] {
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o777)).unwrap();
    }
    let r = h.run(&["sub", "add", "wide"], &[(fake_cli::MODE, "nologin")]);
    assert_eq!((r.0, r.1.as_str()), (0, format!("sub wide {} no login\n", dir.display()).as_str()), "{}", r.2);
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&h.auth("claude")), 0o700);
    let target = h.home().join("elsewhere");
    std::fs::create_dir_all(&target).unwrap();
    std::os::unix::fs::symlink(&target, h.claude_dir("linked")).unwrap();
    let (code, _, err) = h.run(&["sub", "add", "linked"], &[(fake_cli::MODE, "login")]);
    assert_eq!(code, 1, "{err}");
    assert!(!target.join(".credentials.json").exists() && fake_cli::log_lines(&h.log).len() == 1);
}

#[cfg(unix)]
#[test] // A-G5: no output of any verb of either login kind holds a token or the content of a login file
fn auth_login_no_output_holds_a_token() {
    let h = Home::new();
    let backend = fake_cli::FakeHttp::start(vec![(200, "{}".into())]);
    let new_at = fake_cli::jwt(fake_cli::now_s() + 86400);
    let token = fake_cli::FakeHttp::start(vec![(200, format!(r#"{{"access_token":"{new_at}"}}"#))]);
    let tu = format!("{}/oauth/token", token.base);
    let (at, rt) = (fake_cli::jwt(fake_cli::now_s() - 10), fake_cli::random_part());
    let auth = fake_cli::auth_json(&at, &rt, "acct-7");
    let cred = fake_cli::random_part();
    let env = [(fake_cli::MODE, "login"), (fake_cli::CODEX_AUTH, auth.as_str()), (BACKEND_VAR, backend.base.as_str()), (TOKEN_VAR, tu.as_str())];
    let mut runs = vec![h.run(&["chat-work", "add"], &env), h.run(&["sub", "add", "w"], &env)];
    std::fs::write(h.claude_dir("w").join(".credentials.json"), &cred).unwrap();
    for args in
        [&["chat-work", "list"][..], &["chat-work", "status"], &["sub", "list"], &["sub", "status", "w"], &["chat-work", "rm"], &["sub", "rm", "w"]]
    {
        runs.push(h.run(args, &env));
    }
    assert_eq!(token.requests().len(), 1);
    let refs: Vec<&(i32, String, String)> = runs.iter().collect();
    no_token(&[&at, &rt, &new_at, &cred, "acct-7"], &refs);
}

// ---- `zygo auth server add|list|rm` (HB-6, D4): the team server token of `[server] token`.

/// A fixture whose config is [`config`] plus `extra`.
fn fixture_with(extra: &str) -> (tempfile::TempDir, LoadContext) {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("config.toml"), config("https://acme.example.invalid") + extra).unwrap();
    let ctx = LoadContext { paths: paths(d.path()), repo: None, team: None };
    (d, ctx)
}

const SERVER_CFG: &str = "\n[server]\nurl = \"https://team.example.invalid\"\ntoken = \"keychain:team-token\"\n";

#[test] // A§5.7 `server add`: the stdin token goes into the ref of `[server] token`; `list` shows `set`, then `missing` after `rm`
fn auth_server_add_list_rm_use_the_ref_of_the_server_token() {
    let (_d, ctx) = fixture_with(SERVER_CFG);
    let s = MemStore::new();
    let v = value("srv");
    let (code, out, err) = go(&["server", "add"], &s, None, &format!("{v}\n"), &ctx);
    assert_eq!((code, out.as_str(), err.as_str()), (0, format!("server: stored keychain:team-token in {}\n", Backend::OsKeychain).as_str(), ""));
    assert_eq!(s.get("team-token").unwrap().unwrap().expose(), v);
    assert!(s.get("server").unwrap().is_none());
    no_secret(&v, &out, &err);
    assert_eq!(go(&["server", "list"], &s, None, "", &ctx), (0, "server keychain:team-token set\n".into(), String::new()));
    assert_eq!(go(&["server", "rm"], &s, None, "", &ctx), (0, "server: removed keychain:team-token\n".into(), String::new()));
    assert!(s.get("team-token").unwrap().is_none());
    assert_eq!(go(&["server", "list"], &s, None, "", &ctx), (0, "server keychain:team-token missing\n".into(), String::new()));
    assert_eq!(go(&["server", "rm"], &s, None, "", &ctx), (0, "server: no key keychain:team-token\n".into(), String::new()));
}

#[test] // A§5.7 `server list`: no `[server] token` gives `server no key`; `add` and `rm` exit 2
fn auth_server_without_a_token_ref() {
    let (_d, ctx) = fixture_with("");
    let s = MemStore::new();
    assert_eq!(go(&["server", "list"], &s, None, "", &ctx), (0, "server no key\n".into(), String::new()));
    for verb in ["add", "rm"] {
        let (code, out, err) = go(&["server", verb], &s, None, "x\n", &ctx);
        assert_eq!((code, out.as_str()), (2, ""), "{verb}");
        assert!(err.starts_with("zygo auth: ") && err.contains("[server] token"), "{err}");
    }
}

#[test] // A§5.7 `server add`: an `env:` ref exits 2 with the variable name and stores nothing; `rm` the same
fn auth_server_env_ref_exits_2_naming_the_variable() {
    let (_d, ctx) = fixture_with("\n[server]\ntoken = \"env:ZYGO_HB6_TOKEN\"\n");
    let s = MemStore::new();
    for verb in ["add", "rm"] {
        let (code, out, err) = go(&["server", verb], &s, None, "tok\n", &ctx);
        assert_eq!((code, out.as_str()), (2, ""), "{verb}");
        assert!(err.contains("ZYGO_HB6_TOKEN") && err.starts_with("zygo auth: "), "{err}");
        assert_eq!(err.lines().count(), 1, "{err}");
    }
    assert!(s.get("ZYGO_HB6_TOKEN").unwrap().is_none() && s.get("server").unwrap().is_none());
    let (code, out, _) = go(&["server", "list"], &s, None, "", &ctx);
    assert_eq!((code, out.as_str()), (0, "server env:ZYGO_HB6_TOKEN missing\n"));
}

#[test] // A§5.7 `server status` and `server add <name>` exit 2 (usage); nothing is stored
fn auth_server_status_and_a_name_exit_2() {
    let (_d, ctx) = fixture_with(SERVER_CFG);
    let s = MemStore::new();
    let (code, out, err) = go(&["server", "status"], &s, None, "", &ctx);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(err.starts_with("zygo auth: ") && err.contains("status"), "{err}");
    let (code, out, _) = go(&["server", "add", "x"], &s, None, "tok\n", &ctx);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(s.get("team-token").unwrap().is_none());
}

#[test] // A§5.7: `zygo auth list` prints the `server token` line after the provider lines (D7)
fn auth_list_holds_a_server_line() {
    let (_d, ctx) = fixture_with(SERVER_CFG);
    let s = MemStore::new();
    s.set("team-token", &Secret::new(value("lst"))).unwrap();
    // `go` has no HOME, so the subscription providers print their own stderr lines and the exit is 1; the `server token` line
    // is not among them.
    let (_, out, err) = go(&["list"], &s, None, "", &ctx);
    assert!(!err.contains("server"), "{err}");
    assert_eq!(out.lines().last(), Some("server token keychain:team-token set"), "{out}");
    assert_eq!(out.lines().filter(|l| l.starts_with("server token ")).count(), 1, "{out}");
    let (_d, ctx) = fixture_with("");
    let (_, out, _) = go(&["list"], &s, None, "", &ctx);
    assert_eq!(out.lines().last(), Some("server token no key"), "{out}");
}

#[test] // A§5.7: a provider named `server` keeps the provider verbs, as a provider named `list` does
fn auth_a_provider_named_server_keeps_the_provider_verbs() {
    let (_d, ctx) = fixture_with(&format!(
        "{SERVER_CFG}\n[provider.server]\nbase_url = \"https://srv.example.invalid\"\ndialects = [\"openai\"]\nkey = \"keychain:prov-key\"\n"
    ));
    let s = MemStore::new();
    let v = value("prov");
    let (code, out, _) = go(&["server", "add"], &s, None, &format!("{v}\n"), &ctx);
    assert_eq!((code, out.as_str()), (0, format!("server: stored keychain:prov-key in {}\n", Backend::OsKeychain).as_str()));
    assert!(s.get("prov-key").unwrap().is_some() && s.get("team-token").unwrap().is_none());
    assert_eq!(go(&["server", "list"], &s, None, "", &ctx), (0, "server keychain:prov-key set\n".into(), String::new()));
    // `zygo auth list` still ends with the token line, after the provider's own line.
    let (_, out, _) = go(&["list"], &s, None, "", &ctx);
    let lines: Vec<&str> = out.lines().filter(|l| l.starts_with("server ")).collect();
    assert_eq!(lines, ["server keychain:prov-key set", "server token keychain:team-token missing"], "{out}");
    assert_eq!(out.lines().last(), Some("server token keychain:team-token missing"), "{out}");
}

/// A store whose read fails.
struct BadGet;
impl SecretStore for BadGet {
    fn backend(&self) -> Backend {
        Backend::OsKeychain
    }
    fn get(&self, _: &str) -> anyhow::Result<Option<Secret>> {
        anyhow::bail!("os get failed")
    }
    fn set(&self, _: &str, _: &Secret) -> anyhow::Result<Backend> {
        anyhow::bail!("os set failed")
    }
    fn delete(&self, _: &str) -> anyhow::Result<bool> {
        anyhow::bail!("os delete failed")
    }
}

#[test] // A§5.7 `server list`: a key store read error exits as a provider's `list` does (0, the line says `error`)
fn auth_server_list_with_a_store_read_error_exits_as_a_provider_list_does() {
    let (_d, ctx) = fixture_with(SERVER_CFG);
    let (pc, pout, perr) = go(&["acme", "list"], &BadGet, None, "", &ctx);
    let (sc, sout, serr) = go(&["server", "list"], &BadGet, None, "", &ctx);
    assert_eq!((pc, pout.as_str()), (0, "acme keychain:acme-key error\n"));
    assert_eq!((sc, sout.as_str()), (0, "server keychain:team-token error\n"));
    assert_eq!((perr.lines().count(), serr.lines().count()), (1, 1), "{perr} {serr}");
    // `zygo auth list` ends as its provider lines do.
    // The server line adds no exit of its own: the code is that of the same list without a `[server]` table.
    let (_d2, ctx2) = fixture_with("");
    let (ac, aout, aerr) = go(&["list"], &BadGet, None, "", &ctx);
    assert_eq!(ac, go(&["list"], &BadGet, None, "", &ctx2).0, "{aerr}");
    assert!(aout.contains("server token keychain:team-token error\n"), "{aout}");
}
