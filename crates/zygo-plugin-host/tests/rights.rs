//! The host imports of PH§6.4, the rights and file roots of PH§6.6, and the check of component bytes against a
//! manifest (`inspect`, `rights::check`, `rights::approval_lines`). The test components are made from the WAT text
//! here. No test changes the `PATH` of its own process: `exec` searches `HostEnv.exec_path`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use zygo_plugin_host::testing::component;
use zygo_plugin_host::*;

/// A plugin whose MCP tool `call` runs one host import. The first byte of the tool name picks the import; the tool
/// input is its argument:
///
/// - `c`: `config.table()`.
/// - `s`: `state.set(input, input)`, then `state.get(input)`.
/// - `r`: `results.save(<tool name>, input)`; the reply is the result ID.
/// - `l`: `results.read(input)`.
/// - `x`: `exec.run(input, [<tool name>], "in")`; the reply is the standard output.
/// - `g`: `git.run(input, [<tool name>])`; the reply is the standard output.
/// - `w`: write the tool name to the file `input` through WASI: `input` is `<preopened folder>/<path>`.
/// - `f`: read the file `input` through WASI.
///
/// An error of the import is a tool result with `is-error`; a WASI error is `fs error`, and an input that names no
/// preopened folder is `no root`. Memory: the return area of an import at 1024, the tool result at 1100, the argument
/// list at 1200, the preopen list at 1400, text at 2048, the heap of `cabi_realloc` from 16384.
const DRIVER: &str = r#"
(module
  (import "zygo:host/config@1.0.0" "table" (func $config-table (param i32)))
  (import "zygo:host/state@1.0.0" "get" (func $state-get (param i32 i32 i32)))
  (import "zygo:host/state@1.0.0" "set" (func $state-set (param i32 i32 i32 i32 i32)))
  (import "zygo:host/results@1.0.0" "save" (func $results-save (param i32 i32 i32 i32 i32)))
  (import "zygo:host/results@1.0.0" "read" (func $results-read (param i32 i32 i32)))
  (import "zygo:host/exec@1.0.0" "run" (func $exec-run (param i32 i32 i32 i32 i32 i32 i32)))
  (import "zygo:host/git@1.0.0" "run" (func $git-run (param i32 i32 i32 i32 i32)))
  (import "wasi:filesystem/preopens@0.2.12" "get-directories" (func $get-directories (param i32)))
  (import "wasi:filesystem/types@0.2.12" "[method]descriptor.open-at" (func $open-at (param i32 i32 i32 i32 i32 i32 i32)))
  (import "wasi:filesystem/types@0.2.12" "[method]descriptor.read" (func $fd-read (param i32 i64 i64 i32)))
  (import "wasi:filesystem/types@0.2.12" "[method]descriptor.write" (func $fd-write (param i32 i32 i32 i64 i32)))
  (import "wasi:filesystem/types@0.2.12" "[resource-drop]descriptor" (func $fd-drop (param i32)))
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (global $rel-ptr (mut i32) (i32.const 0))
  (global $rel-len (mut i32) (i32.const 0))
  (data (i32.const 2048) "in")
  (data (i32.const 2056) "none")
  (data (i32.const 2064) "no root")
  (data (i32.const 2072) "fs error")

  ;; The preopened folder whose name is the input up to its first `/`, or -1. The rest of the input goes to
  ;; $rel-ptr and $rel-len.
  (func $root (param $ap i32) (param $al i32) (result i32)
    (local $list i32) (local $n i32) (local $i i32) (local $e i32) (local $np i32) (local $nl i32) (local $j i32)
    (call $get-directories (i32.const 1400))
    (local.set $list (i32.load (i32.const 1400)))
    (local.set $n (i32.load (i32.const 1404)))
    (block $none
      (loop $next
        (br_if $none (i32.ge_u (local.get $i) (local.get $n)))
        (local.set $e (i32.add (local.get $list) (i32.mul (local.get $i) (i32.const 12))))
        (local.set $np (i32.load offset=4 (local.get $e)))
        (local.set $nl (i32.load offset=8 (local.get $e)))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br_if $next (i32.le_u (local.get $al) (local.get $nl)))
        (br_if $next (i32.ne (i32.load8_u (i32.add (local.get $ap) (local.get $nl))) (i32.const 47)))
        (local.set $j (i32.const 0))
        (block $differ
          (loop $same
            (if (i32.ge_u (local.get $j) (local.get $nl))
              (then
                (global.set $rel-ptr (i32.add (local.get $ap) (i32.add (local.get $nl) (i32.const 1))))
                (global.set $rel-len (i32.sub (local.get $al) (i32.add (local.get $nl) (i32.const 1))))
                (return (i32.load (local.get $e)))))
            (br_if $differ
              (i32.ne (i32.load8_u (i32.add (local.get $ap) (local.get $j))) (i32.load8_u (i32.add (local.get $np) (local.get $j)))))
            (local.set $j (i32.add (local.get $j) (i32.const 1)))
            (br $same)))
        (br $next)))
    (i32.const -1))

  ;; Open the file of the input with `open-flags` and `descriptor-flags`, following links: the descriptor, or -1
  ;; with the reply at 1100.
  (func $open (param $ap i32) (param $al i32) (param $open i32) (param $flags i32) (result i32)
    (local $dir i32)
    (local.set $dir (call $root (local.get $ap) (local.get $al)))
    (if (i32.lt_s (local.get $dir) (i32.const 0))
      (then (drop (call $reply (i32.const 2064) (i32.const 7) (i32.const 1))) (return (i32.const -1))))
    (call $open-at (local.get $dir) (i32.const 1) (global.get $rel-ptr) (global.get $rel-len) (local.get $open) (local.get $flags) (i32.const 1024))
    (if (i32.load8_u (i32.const 1024))
      (then (drop (call $reply (i32.const 2072) (i32.const 8) (i32.const 1))) (return (i32.const -1))))
    (i32.load (i32.const 1028)))

  ;; Write the data to the file of the input: create and truncate, for write.
  (func $fs-write (param $ap i32) (param $al i32) (param $dp i32) (param $dl i32) (result i32)
    (local $fd i32)
    (local.set $fd (call $open (local.get $ap) (local.get $al) (i32.const 9) (i32.const 2)))
    (if (i32.lt_s (local.get $fd) (i32.const 0)) (then (return (i32.const 1100))))
    (call $fd-write (local.get $fd) (local.get $dp) (local.get $dl) (i64.const 0) (i32.const 1024))
    (call $fd-drop (local.get $fd))
    (if (result i32) (i32.load8_u (i32.const 1024))
      (then (call $reply (i32.const 2072) (i32.const 8) (i32.const 1)))
      (else (call $reply (i32.const 0) (i32.const 0) (i32.const 0)))))

  ;; Read the file of the input: up to 1 MiB.
  (func $fs-read (param $ap i32) (param $al i32) (result i32)
    (local $fd i32)
    (local.set $fd (call $open (local.get $ap) (local.get $al) (i32.const 0) (i32.const 1)))
    (if (i32.lt_s (local.get $fd) (i32.const 0)) (then (return (i32.const 1100))))
    (call $fd-read (local.get $fd) (i64.const 1048576) (i64.const 0) (i32.const 1024))
    (call $fd-drop (local.get $fd))
    (if (result i32) (i32.load8_u (i32.const 1024))
      (then (call $reply (i32.const 2072) (i32.const 8) (i32.const 1)))
      (else (call $reply (i32.load (i32.const 1028)) (i32.load (i32.const 1032)) (i32.const 0)))))

  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
    (local $p i32)
    (local.set $p
      (i32.and
        (i32.sub (i32.add (global.get $heap) (local.get 2)) (i32.const 1))
        (i32.sub (i32.const 0) (local.get 2))))
    (global.set $heap (i32.add (local.get $p) (local.get 3)))
    (local.get $p))

  (func $reply (param $ptr i32) (param $len i32) (param $error i32) (result i32)
    (i32.store (i32.const 1100) (local.get $ptr))
    (i32.store (i32.const 1104) (local.get $len))
    (i32.store8 (i32.const 1108) (local.get $error))
    (i32.const 1100))

  ;; result<string, string> and result<list<u8>, string> at 1024.
  (func $reply-result (result i32)
    (call $reply (i32.load (i32.const 1028)) (i32.load (i32.const 1032)) (i32.load8_u (i32.const 1024))))
  ;; option<string> and option<list<u8>> at 1024: `none` is an error.
  (func $reply-option (result i32)
    (if (result i32) (i32.load8_u (i32.const 1024))
      (then (call $reply (i32.load (i32.const 1028)) (i32.load (i32.const 1032)) (i32.const 0)))
      (else (call $reply (i32.const 2056) (i32.const 4) (i32.const 1)))))
  ;; result<_, string> at 1024.
  (func $reply-unit (result i32)
    (if (result i32) (i32.load8_u (i32.const 1024))
      (then (call $reply (i32.load (i32.const 1028)) (i32.load (i32.const 1032)) (i32.const 1)))
      (else (call $reply (i32.const 0) (i32.const 0) (i32.const 0)))))
  ;; result<output, string> at 1024: the standard output, or the error.
  (func $reply-output (result i32)
    (if (result i32) (i32.load8_u (i32.const 1024))
      (then (call $reply (i32.load (i32.const 1028)) (i32.load (i32.const 1032)) (i32.const 1)))
      (else (call $reply (i32.load (i32.const 1032)) (i32.load (i32.const 1036)) (i32.const 0)))))

  (func (export "zygo:host/tool@1.0.0#list") (result i32)
    (i32.const 1300))

  (func (export "zygo:host/tool@1.0.0#call") (param $np i32) (param $nl i32) (param $ap i32) (param $al i32) (result i32)
    (local $tag i32)
    (local.set $tag (i32.load8_u (local.get $np)))
    (i32.store (i32.const 1200) (local.get $np))
    (i32.store (i32.const 1204) (local.get $nl))
    (if (i32.eq (local.get $tag) (i32.const 99))
      (then
        (call $config-table (i32.const 1024))
        (return (call $reply (i32.load (i32.const 1024)) (i32.load (i32.const 1028)) (i32.const 0)))))
    (if (i32.eq (local.get $tag) (i32.const 115))
      (then
        (call $state-set (local.get $ap) (local.get $al) (local.get $ap) (local.get $al) (i32.const 1024))
        (if (i32.load8_u (i32.const 1024)) (then (return (call $reply-unit))))
        (call $state-get (local.get $ap) (local.get $al) (i32.const 1024))
        (return (call $reply-option))))
    (if (i32.eq (local.get $tag) (i32.const 114))
      (then
        (call $results-save (local.get $np) (local.get $nl) (local.get $ap) (local.get $al) (i32.const 1024))
        (return (call $reply-result))))
    (if (i32.eq (local.get $tag) (i32.const 108))
      (then
        (call $results-read (local.get $ap) (local.get $al) (i32.const 1024))
        (return (call $reply-option))))
    (if (i32.eq (local.get $tag) (i32.const 120))
      (then
        (call $exec-run (local.get $ap) (local.get $al) (i32.const 1200) (i32.const 1) (i32.const 2048) (i32.const 2) (i32.const 1024))
        (return (call $reply-output))))
    (if (i32.eq (local.get $tag) (i32.const 103))
      (then
        (call $git-run (local.get $ap) (local.get $al) (i32.const 1200) (i32.const 1) (i32.const 1024))
        (return (call $reply-output))))
    (if (i32.eq (local.get $tag) (i32.const 119))
      (then
        (return (call $fs-write (local.get $ap) (local.get $al) (local.get $np) (local.get $nl)))))
    (if (i32.eq (local.get $tag) (i32.const 102))
      (then
        (return (call $fs-read (local.get $ap) (local.get $al)))))
    (call $reply (i32.const 2056) (i32.const 4) (i32.const 1)))
)
"#;

/// A plugin that exports the hook point and imports nothing.
const HOOK_ONLY: &str = r#"
(module
  (memory (export "memory") 1)
  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) i32.const 4096)
  (func (export "zygo:host/hook@1.0.0#on-hook") (param i32 i32 i32 i32 i32 i32) (result i32) i32.const 1024)
)
"#;

const OUTSIDE: &str = include_str!("fixtures/outside.wat");

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    git_calls: Arc<AtomicUsize>,
}

impl Fixture {
    fn new() -> Fixture {
        let tmp = tempfile::tempdir().expect("temp dir");
        let root = tmp.path().canonicalize().expect("canonical temp dir");
        std::fs::create_dir_all(root.join("bin")).expect("bin");
        Fixture { _tmp: tmp, root, git_calls: Arc::new(AtomicUsize::new(0)) }
    }

    fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    fn session(&self) -> PathBuf {
        self.root.join("session")
    }

    /// The environment of a session: no `repo`, no `workspace`, an empty `[plugin]` table; `exec` searches
    /// `<root>/bin`; the git builder runs `<root>/bin/fake-git` in the folder and counts its calls.
    fn env(&self) -> HostEnv {
        let calls = self.git_calls.clone();
        let fake = self.root.join("bin").join("fake-git");
        let git: GitBuilder = Arc::new(move |dir: &Path| {
            calls.fetch_add(1, Ordering::SeqCst);
            let mut c = Command::new(&fake);
            c.current_dir(dir);
            c
        });
        HostEnv {
            data_dir: self.data(),
            session_dir: self.session(),
            repo: None,
            workspace: None,
            config: toml::Table::new(),
            session: SessionFacts { id: "01SESSION".into(), client: "{}".into(), toggles: vec![], guard_level: "monitor".into() },
            results_dir: self.root.join("results"),
            git,
            exec_path: Some(self.root.join("bin").into_os_string()),
            moved: BTreeMap::new(),
        }
    }

    /// Write an executable script into `<root>/bin`.
    #[cfg(unix)]
    fn script(&self, name: &str, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = self.root.join("bin").join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("script");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    }
}

fn host(env: HostEnv) -> Host {
    Host::new(HostOpts { log: Arc::new(MemoryLog::default()), epoch: Epoch::Manual }).expect("host").with_env(env)
}

/// A driver plugin with the manifest lines `rights` and the MCP tools `tools`.
fn plugin(name: &str, rights: &str, tools: &[&str]) -> PluginSource {
    let tools = tools.iter().map(|t| format!("{t:?}")).collect::<Vec<_>>().join(", ");
    let text =
        format!("name = \"{name}\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n{rights}\n\n[contributes]\ntools = [{tools}]\n");
    let manifest: Manifest = toml::from_str(&text).expect("manifest");
    PluginSource { marketplace: "act101".to_string(), manifest, wasm: component(DRIVER), digest: format!("digest-{name}") }
}

fn load(env: HostEnv, plugins: Vec<PluginSource>) -> LoadedSet {
    let set = host(env).load_set(plugins, Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines, Vec::<String>::new());
    set
}

/// Call the MCP tool `tool` of `plugin` with `input`: `Ok(text)`, or `Err(text)` for an error result.
fn tool(set: &mut LoadedSet, plugin: &str, tool: &str, input: &str) -> Result<String, String> {
    let c = Contribution { plugin: plugin.to_string(), point: Point::Tool, name: tool.to_string() };
    match set.call(&c, Call::ToolCall { args: input.to_string() }) {
        Outcome::Contributed(Reply::ToolResult(r)) if r.is_error => Err(r.text),
        Outcome::Contributed(Reply::ToolResult(r)) => Ok(r.text),
        other => panic!("{plugin} {tool}: {other:?}"),
    }
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files_under(&p));
        } else {
            out.push(p);
        }
    }
    out.sort();
    out
}

#[test]
fn config_gives_the_plugin_its_own_table_only() {
    let fx = Fixture::new();
    let mut env = fx.env();
    env.config = toml::from_str("[alpha]\nkey = \"a\"\n\n[beta]\nsecret = \"b\"\n").expect("config");
    let plugins = vec![plugin("alpha", "", &["c-alpha"]), plugin("beta", "", &["c-beta"]), plugin("gamma", "", &["c-gamma"])];
    let mut set = load(env, plugins);

    let alpha: toml::Table = toml::from_str(&tool(&mut set, "alpha", "c-alpha", "").expect("alpha config")).expect("TOML text");
    assert_eq!(alpha, toml::from_str::<toml::Table>("key = \"a\"").unwrap());
    let beta: toml::Table = toml::from_str(&tool(&mut set, "beta", "c-beta", "").expect("beta config")).expect("TOML text");
    assert_eq!(beta, toml::from_str::<toml::Table>("secret = \"b\"").unwrap());
    assert_eq!(tool(&mut set, "gamma", "c-gamma", ""), Ok(String::new()), "a plugin with no table gets an empty one");
}

#[test]
fn state_writes_under_the_data_root_and_the_session_root_under_plugins_state() {
    let fx = Fixture::new();
    let mut set = load(fx.env(), vec![plugin("alpha", "", &["s", "write-session", "write-data"])]);

    assert_eq!(tool(&mut set, "alpha", "s", "key one"), Ok("key one".to_string()));
    let data = files_under(&fx.data());
    assert!(!data.is_empty());
    assert!(data.iter().all(|f| f.starts_with(fx.data().join("plugins").join("alpha"))), "{data:?}");
    assert!(data.iter().any(|f| std::fs::read(f).unwrap() == b"key one"), "{data:?}");

    assert_eq!(tool(&mut set, "alpha", "write-session", "session/notes.txt"), Ok(String::new()));
    let file = fx.session().join("plugins-state").join("alpha").join("notes.txt");
    assert_eq!(std::fs::read_to_string(&file).expect("session file"), "write-session");
    assert_eq!(files_under(&fx.session()), vec![file]);

    assert_eq!(tool(&mut set, "alpha", "write-data", "data/x.txt"), Ok(String::new()));
    assert_eq!(std::fs::read_to_string(fx.data().join("plugins/alpha/x.txt")).unwrap(), "write-data");
}

#[test]
fn a_moved_plugin_keeps_its_old_data_path() {
    let fx = Fixture::new();
    let mut env = fx.env();
    let old = fx.root.join("mail-store");
    env.moved.insert("alpha".to_string(), old.clone());
    let mut set = load(env, vec![plugin("alpha", "", &["s", "write-data"])]);

    assert_eq!(tool(&mut set, "alpha", "s", "k"), Ok("k".to_string()));
    assert_eq!(tool(&mut set, "alpha", "write-data", "data/x.txt"), Ok(String::new()));
    assert_eq!(std::fs::read_to_string(old.join("x.txt")).unwrap(), "write-data");
    assert!(!fx.data().exists());
}

#[test]
fn results_saves_an_output_and_reads_it_by_id() {
    let fx = Fixture::new();
    let mut set = load(fx.env(), vec![plugin("alpha", "", &["run-cargo", "load"])]);

    let id = tool(&mut set, "alpha", "run-cargo", "the original output\nline 2\n").expect("save");
    assert!(zygo_results::is_id(&id), "{id}");
    let stored = zygo_results::Store::get(&fx.root.join("results"), &id).expect("stored");
    assert_eq!(stored.text(), "the original output\nline 2\n");
    assert_eq!(stored.tool, "run-cargo");
    assert_eq!(stored.session.as_deref(), Some("01SESSION"));

    assert_eq!(tool(&mut set, "alpha", "load", &id), Ok("the original output\nline 2\n".to_string()));
    assert_eq!(tool(&mut set, "alpha", "load", "01ARZ3NDEKTSV4RRFFQ69G5FAV"), Err("none".to_string()));
    assert_eq!(tool(&mut set, "alpha", "load", "../../etc/passwd"), Err("none".to_string()));
}

#[cfg(unix)]
#[test]
fn exec_runs_a_declared_program_from_path_with_no_shell_and_refuses_an_undeclared_name() {
    let fx = Fixture::new();
    // The program's `PATH` is the test's search path only: the script uses shell builtins.
    fx.script("hello", r#"printf '%s|' "$@"; IFS= read -r line; printf '%s' "$line""#);
    fx.script("other", "echo other");
    let name = "x $(echo shell);`echo tick` *";
    let mut set = load(fx.env(), vec![plugin("alpha", "exec = [\"hello\"]", &[name]), plugin("beta", "", &["x-beta"])]);

    assert_eq!(tool(&mut set, "alpha", name, "hello"), Ok(format!("{name}|in")));
    let undeclared = tool(&mut set, "alpha", name, "other").expect_err("undeclared");
    assert!(undeclared.contains("other") && undeclared.contains("not declared"), "{undeclared}");
    let path = fx.root.join("bin").join("hello");
    assert!(tool(&mut set, "alpha", name, path.to_str().unwrap()).is_err(), "a path is not a declared name");
    let none = tool(&mut set, "beta", "x-beta", "hello").expect_err("no exec right");
    assert!(none.contains("not declared"), "{none}");
}

#[cfg(unix)]
#[test]
fn exec_gives_the_program_no_variable_of_zygo_but_path_home_lang_and_term() {
    // Cargo sets `CARGO_MANIFEST_DIR` in the environment of this test process; no test sets a variable itself.
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
    let fx = Fixture::new();
    fx.script("show-env", r#"printf '%s|%s|%s' "${CARGO_MANIFEST_DIR-absent}" "$PATH" "${HOME-absent}""#);
    let mut set = load(fx.env(), vec![plugin("alpha", "exec = [\"show-env\"]", &["x-env"])]);

    let home = std::env::var("HOME").unwrap_or_else(|_| "absent".to_string());
    assert_eq!(tool(&mut set, "alpha", "x-env", "show-env"), Ok(format!("absent|{}|{home}", fx.root.join("bin").display())));
}

#[cfg(unix)]
#[test]
fn git_runs_through_the_given_builder_only_when_declared() {
    let fx = Fixture::new();
    fx.script("fake-git", r#"printf 'git %s in %s' "$*" "$(pwd -P)""#);
    let mut set = load(fx.env(), vec![plugin("alpha", "git = true", &["g-alpha"]), plugin("beta", "", &["g-beta"])]);

    let denied = tool(&mut set, "beta", "g-beta", "data").expect_err("git = false");
    assert!(denied.contains("git"), "{denied}");
    assert_eq!(fx.git_calls.load(Ordering::SeqCst), 0);

    let out = tool(&mut set, "alpha", "g-alpha", "data").expect("git = true");
    assert_eq!(out, format!("git g-alpha in {}", fx.data().join("plugins").join("alpha").display()));
    assert_eq!(fx.git_calls.load(Ordering::SeqCst), 1);

    assert!(tool(&mut set, "alpha", "g-alpha", "/").is_err(), "git runs in a root only");
    assert_eq!(fx.git_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn the_repo_root_is_read_only_and_present_only_when_declared() {
    let fx = Fixture::new();
    let repo = fx.root.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(repo.join("README"), "hello repo").unwrap();
    let mut env = fx.env();
    env.repo = Some(repo.clone());
    let plugins = vec![plugin("alpha", "fs = [\"repo:read\"]", &["f-alpha", "w-alpha"]), plugin("beta", "", &["f-beta"])];
    let mut set = load(env, plugins);

    assert_eq!(tool(&mut set, "alpha", "f-alpha", "repo/README"), Ok("hello repo".to_string()));
    assert_eq!(tool(&mut set, "alpha", "w-alpha", "repo/new.txt"), Err("fs error".to_string()), "read only");
    assert_eq!(tool(&mut set, "alpha", "w-alpha", "repo/README"), Err("fs error".to_string()), "read only");
    assert!(!repo.join("new.txt").exists());
    assert_eq!(std::fs::read_to_string(repo.join("README")).unwrap(), "hello repo");
    assert_eq!(tool(&mut set, "beta", "f-beta", "repo/README"), Err("no root".to_string()), "not declared");

    let mut set = load(fx.env(), vec![plugin("alpha", "fs = [\"repo:read\"]", &["f-alpha"])]);
    assert!(tool(&mut set, "alpha", "f-alpha", "repo/README").is_err(), "no repository in the session");
}

#[test]
fn the_workspace_root_is_present_only_when_declared() {
    let fx = Fixture::new();
    let ws = fx.root.join("workspace-state");
    let mut env = fx.env();
    env.workspace = Some(ws.clone());
    let plugins = vec![plugin("alpha", "fs = [\"workspace\"]", &["w-alpha", "f-alpha"]), plugin("beta", "", &["w-beta"])];
    let mut set = load(env, plugins);

    assert_eq!(tool(&mut set, "alpha", "w-alpha", "workspace/state.json"), Ok(String::new()));
    assert_eq!(std::fs::read_to_string(ws.join("state.json")).unwrap(), "w-alpha");
    assert_eq!(tool(&mut set, "alpha", "f-alpha", "workspace/state.json"), Ok("w-alpha".to_string()));
    assert_eq!(tool(&mut set, "beta", "w-beta", "workspace/x"), Err("no root".to_string()), "not declared");
    assert!(!ws.join("x").exists());
}

#[test]
fn a_path_outside_the_roots_is_not_reachable() {
    let fx = Fixture::new();
    let secret = fx.root.join("secret.txt");
    std::fs::write(&secret, "secret").unwrap();
    let mut set = load(fx.env(), vec![plugin("alpha", "", &["f-alpha", "w-alpha"])]);
    assert_eq!(tool(&mut set, "alpha", "w-alpha", "data/inside.txt"), Ok(String::new()));

    for path in ["data/../../../secret.txt", "data/./../x", "/etc/passwd", "../secret.txt", "secret.txt", "", "data/a\0b", "nope/x"] {
        let read = tool(&mut set, "alpha", "f-alpha", path);
        assert!(read.is_err(), "read {path:?}: {read:?}");
        let write = tool(&mut set, "alpha", "w-alpha", path);
        assert!(write.is_err(), "write {path:?}: {write:?}");
    }
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "secret");

    #[cfg(unix)]
    {
        let alpha = fx.data().join("plugins").join("alpha");
        std::os::unix::fs::symlink(&secret, alpha.join("link")).unwrap();
        std::os::unix::fs::symlink(&fx.root, alpha.join("dir-link")).unwrap();
        assert!(tool(&mut set, "alpha", "f-alpha", "data/link").is_err(), "a link to a file outside");
        assert!(tool(&mut set, "alpha", "w-alpha", "data/link").is_err(), "a write through a link to a file outside");
        assert!(tool(&mut set, "alpha", "f-alpha", "data/dir-link/secret.txt").is_err(), "a link to a folder outside");
        assert!(tool(&mut set, "alpha", "w-alpha", "data/dir-link/new.txt").is_err(), "a write through a link to a folder");
        assert_eq!(std::fs::read_to_string(&secret).unwrap(), "secret");
        assert!(!fx.root.join("new.txt").exists());
    }
}

fn manifest(text: &str) -> Manifest {
    toml::from_str(&format!("name = \"alpha\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n{text}\n")).expect("manifest")
}

#[test]
fn inspect_lists_exports_and_imports_and_refuses_bytes_that_are_not_a_component() {
    let got = inspect(&component(DRIVER)).expect("component");
    assert_eq!(got.exports, vec!["zygo:host/tool@1.0.0".to_string()]);
    for i in ["config", "state", "results", "exec", "git"] {
        assert!(got.imports.contains(&format!("zygo:host/{i}@1.0.0")), "{i}: {:?}", got.imports);
    }
    for i in ["wasi:filesystem/types@0.2.12", "wasi:filesystem/preopens@0.2.12"] {
        assert!(got.imports.contains(&i.to_string()), "{i}: {:?}", got.imports);
    }
    assert!(inspect(b"not wasm").is_err());
    assert!(inspect(&wat::parse_str("(module)").unwrap()).is_err(), "a core module is not a component");
}

#[test]
fn rights_check_reports_each_mismatch_of_exports_imports_and_rights() {
    let driver = inspect(&component(DRIVER)).expect("driver");
    let clean = manifest("exec = [\"tmux\"]\ngit = true\n[contributes]\ntools = [\"t\"]");
    assert_eq!(rights::check(&clean, &driver), Vec::<String>::new());

    let no_rights = manifest("[contributes]\ntools = [\"t\"]");
    let errors = rights::check(&no_rights, &driver);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("zygo:host/exec") && e.contains("exec")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("zygo:host/git") && e.contains("git = true")), "{errors:?}");

    let hook = inspect(&component(HOOK_ONLY)).expect("hook");
    let wrong = manifest("[contributes]\ntools = [\"t\"]");
    let errors = rights::check(&wrong, &hook);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("exports zygo:host/hook@1.0.0")), "{errors:?}");
    assert!(errors.iter().any(|e| e.contains("does not export zygo:host/tool")), "{errors:?}");
    assert_eq!(rights::check(&manifest("[contributes]\nhooks = [\"h\"]"), &hook), Vec::<String>::new());

    let outside = inspect(&component(OUTSIDE)).expect("outside");
    let errors = rights::check(&manifest(""), &outside);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("evil:net/socket") && errors[0].contains("outside zygo:host"), "{errors:?}");

    for network in ["wasi:sockets/tcp@0.2.12", "wasi:http/outgoing-handler@0.2.12"] {
        let bytes = component(&format!("(component (import \"{network}\" (instance)))"));
        let errors = rights::check(&manifest(""), &inspect(&bytes).expect("network component"));
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains(network) && errors[0].contains("no network"), "{errors:?}");
    }

    let other = Inspected { exports: vec!["zygo:host/hook@9.0.0".into(), "acme:x/y".into()], imports: vec!["zygo:host/log@9.0.0".into()] };
    let errors = rights::check(&manifest(""), &other);
    assert_eq!(errors.len(), 3, "{errors:?}");
}

#[test]
fn a_component_that_imports_the_wasi_network_is_refused_at_load() {
    let fx = Fixture::new();
    let mut src = plugin("net", "", &[]);
    src.wasm = component("(component (import \"wasi:sockets/tcp@0.2.12\" (instance)))");
    let set = host(fx.env()).load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines, vec!["plugin act101:net: imports wasi:sockets/tcp@0.2.12, a WASI network interface: plugins get no network; plugin off"]);
}

#[test]
fn approval_lines_list_each_right_and_root() {
    let m = manifest("exec = [\"tmux\", \"open\"]\ngit = true\nfs = [\"data\", \"repo:read\", \"session\", \"workspace\"]");
    assert_eq!(rights::approval_lines(&m), vec!["right exec tmux", "right exec open", "right git", "right fs repo:read", "right fs workspace"]);
    assert_eq!(rights::approval_lines(&manifest("")), Vec::<String>::new());
}
