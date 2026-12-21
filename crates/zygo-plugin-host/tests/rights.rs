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

/// A plugin that reads the core config: the tool `u` calls `core-config.user-sets` with its input as the key and gives
/// `true` or `false`; the tool `s` calls `core-config.section` for the session scope with its input as the name and
/// gives the text, or `none`. An error of the import is a tool error.
const CORE_CONFIG_READER: &str = r#"
(module
  (import "zygo:host/core-config@1.1.0" "user-sets" (func $user-sets (param i32 i32 i32)))
  (import "zygo:host/core-config@1.1.0" "section" (func $section (param i32 i32 i32 i32)))
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (data (i32.const 2048) "none")
  (data (i32.const 2056) "true")
  (data (i32.const 2064) "false")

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

  (func (export "zygo:host/tool@1.0.0#list") (result i32)
    (i32.const 1300))

  (func (export "zygo:host/tool@1.0.0#call") (param $np i32) (param $nl i32) (param $ap i32) (param $al i32) (result i32)
    (if (i32.eq (i32.load8_u (local.get $np)) (i32.const 117))
      (then
        ;; result<bool, string> at 1024
        (call $user-sets (local.get $ap) (local.get $al) (i32.const 1024))
        (if (i32.load8_u (i32.const 1024))
          (then (return (call $reply (i32.load (i32.const 1028)) (i32.load (i32.const 1032)) (i32.const 1)))))
        (if (i32.load8_u (i32.const 1028))
          (then (return (call $reply (i32.const 2056) (i32.const 4) (i32.const 0)))))
        (return (call $reply (i32.const 2064) (i32.const 5) (i32.const 0)))))
    ;; result<option<string>, string> at 1024
    (call $section (local.get $ap) (local.get $al) (i32.const 1) (i32.const 1024))
    (if (i32.load8_u (i32.const 1024))
      (then (return (call $reply (i32.load (i32.const 1028)) (i32.load (i32.const 1032)) (i32.const 1)))))
    (if (i32.load8_u (i32.const 1028))
      (then (return (call $reply (i32.load (i32.const 1032)) (i32.load (i32.const 1036)) (i32.const 0)))))
    (call $reply (i32.const 2048) (i32.const 4) (i32.const 0)))
)
"#;

/// A plugin whose tool `t` calls `probe.link-count("/", false)` and answers `some` or `none`. `@V@` is the version.
const LINK_COUNT: &str = r#"
(module
  (import "zygo:host/probe@@V@" "link-count" (func $link-count (param i32 i32 i32 i32)))
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (data (i32.const 2048) "none")
  (data (i32.const 2056) "some")
  (data (i32.const 2064) "/")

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

  (func (export "zygo:host/tool@1.0.0#list") (result i32)
    (i32.const 1300))

  (func (export "zygo:host/tool@1.0.0#call") (param $np i32) (param $nl i32) (param $ap i32) (param $al i32) (result i32)
    ;; option<u32> at 1024: tag byte, then the value
    (call $link-count (i32.const 2064) (i32.const 1) (i32.const 0) (i32.const 1024))
    (if (i32.load8_u (i32.const 1024))
      (then (return (call $reply (i32.const 2056) (i32.const 4) (i32.const 0)))))
    (call $reply (i32.const 2048) (i32.const 4) (i32.const 0)))
)
"#;

/// A plugin whose tool `t` calls `probe.idle(<input>, 100)` and answers `idle`, `busy`, `q1500` (`quiet` with 1500 ms
/// left), `qX` (`quiet` with another value) or the error text. `@V@` is the version.
const IDLE: &str = r#"
(module
  (import "zygo:host/probe@@V@" "idle" (func $idle (param i32 i32 i32 i32)))
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (data (i32.const 2048) "idle")
  (data (i32.const 2056) "busy")
  (data (i32.const 2064) "q1500")
  (data (i32.const 2072) "qX")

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

  (func (export "zygo:host/tool@1.0.0#list") (result i32)
    (i32.const 1300))

  (func (export "zygo:host/tool@1.0.0#call") (param $np i32) (param $nl i32) (param $ap i32) (param $al i32) (result i32)
    ;; result<idle-answer, string> at 1024: tag byte, then the variant tag at 1028 (value at 1032) or the string
    (call $idle (local.get $ap) (local.get $al) (i32.const 100) (i32.const 1024))
    (if (i32.load8_u (i32.const 1024))
      (then (return (call $reply (i32.load (i32.const 1028)) (i32.load (i32.const 1032)) (i32.const 0)))))
    (if (i32.eqz (i32.load8_u (i32.const 1028)))
      (then (return (call $reply (i32.const 2048) (i32.const 4) (i32.const 0)))))
    (if (i32.eq (i32.load8_u (i32.const 1028)) (i32.const 2))
      (then (return (call $reply (i32.const 2056) (i32.const 4) (i32.const 0)))))
    (if (i32.eq (i32.load (i32.const 1032)) (i32.const 1500))
      (then (return (call $reply (i32.const 2064) (i32.const 5) (i32.const 0)))))
    (call $reply (i32.const 2072) (i32.const 2) (i32.const 0)))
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

/// A plugin with a proxy stage and a tool `t` that spins, for the tests of `concurrent`.
const SPIN_TOOL: &str = include_str!("fixtures/spin_tool.wat");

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
            workspace_cache: None,
            config: toml::Table::new(),
            session: SessionFacts { id: "01SESSION".into(), client: "{}".into(), toggles: vec![], guard_level: "monitor".into() },
            results_dir: self.root.join("results"),
            git,
            exec_path: Some(self.root.join("bin").into_os_string()),
            moved: BTreeMap::new(),
            clock: HostEnv::system_clock(),
            core_config: None,
            secret_policy: Default::default(),
            cli: false,
            exec_seam: None,
            zygo_program: None,
            sessions_dir: None,
            approvals_file: None,
            proxy_status: None,
            session_files: Vec::new(),
            repository_loadout: None,
            user_sets: None,
            team_limit: None,
            usage_db: None,
            work_facts: None,
            text_secret: None,
            idle: None,
        }
    }

    /// Write an executable `/bin/sh` script into `<root>/bin`. A child `sh` writes the file, so the test
    /// process never holds a write descriptor of it: a fork of another test thread cannot copy one into a child
    /// that then fails to execute the script with `ETXTBSY`.
    #[cfg(unix)]
    fn script(&self, name: &str, body: &str) {
        use std::io::Write;
        let path = self.root.join("bin").join(name);
        let mut child = Command::new("/bin/sh")
            .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
            .arg(&path)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .expect("spawn sh");
        child.stdin.take().expect("stdin").write_all(format!("#!/bin/sh\n{body}\n").as_bytes()).expect("script");
        assert!(child.wait().expect("wait").success());
    }
}

/// While four threads fork in a loop, the fixture writes 20 scripts and runs each: none fails with `ETXTBSY`.
#[cfg(unix)]
#[test]
fn fixture_script_survives_parallel_forks() {
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let forks: Vec<_> = (0..4)
        .map(|_| {
            let stop = stop.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let _ = Command::new("/bin/true").status();
                }
            })
        })
        .collect();
    let fx = Fixture::new();
    for i in 0..20 {
        let name = format!("s{i}");
        fx.script(&name, &format!("echo out{i}"));
        let out = Command::new(fx.root.join("bin").join(&name)).output().expect("run the script");
        assert!(out.status.success(), "script {i}: {:?}", out.status);
        assert_eq!(String::from_utf8_lossy(&out.stdout), format!("out{i}\n"));
    }
    stop.store(true, Ordering::SeqCst);
    for f in forks {
        f.join().expect("fork thread");
    }
}

fn host(env: HostEnv) -> Host {
    strict_host(env).without_rights_check()
}

/// The host as the launcher builds it: it checks each component against its manifest at load (PH§6.7). `host` skips
/// the check, so the tests of the guard of each host function can load a driver that imports more than it declares.
fn strict_host(env: HostEnv) -> Host {
    Host::new(HostOpts { log: Arc::new(MemoryLog::default()), epoch: Epoch::Manual }).expect("host").with_env(env)
}

/// A driver plugin with the manifest lines `rights` and the MCP tools `tools`.
fn plugin(name: &str, rights: &str, tools: &[&str]) -> PluginSource {
    let tools = tools.iter().map(|t| format!("{t:?}")).collect::<Vec<_>>().join(", ");
    let text =
        format!("name = \"{name}\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n{rights}\n\n[contributes]\ntools = [{tools}]\n");
    let manifest: Manifest = toml::from_str(&text).expect("manifest");
    PluginSource { marketplace: "zygo".to_string(), manifest, wasm: component(DRIVER), digest: format!("digest-{name}") }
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
    assert!(data.iter().all(|f| f.starts_with(fx.data().join("plugin-data").join("alpha"))), "{data:?}");
    assert!(data.iter().any(|f| std::fs::read(f).unwrap() == b"key one"), "{data:?}");

    assert_eq!(tool(&mut set, "alpha", "write-session", "session/notes.txt"), Ok(String::new()));
    let file = fx.session().join("plugins-state").join("alpha").join("notes.txt");
    assert_eq!(std::fs::read_to_string(&file).expect("session file"), "write-session");
    assert_eq!(files_under(&fx.session()), vec![file]);

    assert_eq!(tool(&mut set, "alpha", "write-data", "data/x.txt"), Ok(String::new()));
    assert_eq!(std::fs::read_to_string(fx.data().join("plugin-data/alpha/x.txt")).unwrap(), "write-data");
}

/// D62 (review R1): the data root is `<data>/plugin-data/<name>`, apart from the plugin store `<data>/plugins/`. An old
/// data folder `<data>/plugins/<name>` moves once on first use; a store folder of a marketplace of that name stays.
#[test]
fn the_data_root_is_apart_from_the_store_and_an_old_data_folder_moves_once() {
    let fx = Fixture::new();
    let old = fx.data().join("plugins").join("alpha");
    std::fs::create_dir_all(old.join("state")).unwrap();
    std::fs::write(old.join("x.txt"), "old data").unwrap();
    let store = fx.data().join("plugins").join("beta");
    std::fs::create_dir_all(store.join("p").join("1.0.0")).unwrap();
    std::fs::write(store.join("p").join("1.0.0").join("f.txt"), "store copy").unwrap();
    std::fs::write(
        fx.data().join("plugins").join("manifest.json"),
        r#"{"version":1,"marketplaces":{"beta":{"source":"s","ref":"v1","commit":"c"}},"plugins":[{"marketplace":"beta","plugin":"p","version":"1.0.0","digest":"d","files":{}}]}"#,
    )
    .unwrap();
    let mut set = load(fx.env(), vec![plugin("alpha", "", &["f-alpha"]), plugin("beta", "", &["f-beta", "w-beta"])]);

    assert_eq!(tool(&mut set, "alpha", "f-alpha", "data/x.txt"), Ok("old data".to_string()));
    assert_eq!(std::fs::read_to_string(fx.data().join("plugin-data/alpha/x.txt")).unwrap(), "old data");
    assert!(!old.exists(), "the old data folder moved");

    assert!(tool(&mut set, "beta", "f-beta", "data/p/1.0.0/f.txt").is_err(), "the store copy is not in the data root");
    assert_eq!(tool(&mut set, "beta", "w-beta", "data/new.txt"), Ok(String::new()));
    assert_eq!(std::fs::read_to_string(fx.data().join("plugin-data/beta/new.txt")).unwrap(), "w-beta");
    assert_eq!(std::fs::read_to_string(store.join("p/1.0.0/f.txt")).unwrap(), "store copy", "the store folder stays");
    assert!(!store.join("new.txt").exists());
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
    assert_eq!(out, format!("git g-alpha in {}", fx.data().join("plugin-data").join("alpha").display()));
    assert_eq!(fx.git_calls.load(Ordering::SeqCst), 1);

    // D46: git runs in any absolute folder; a path that is not absolute is refused.
    assert!(tool(&mut set, "alpha", "g-alpha", "data/../x").is_err(), "git needs an absolute folder");
    assert_eq!(fx.git_calls.load(Ordering::SeqCst), 1);
    assert_eq!(tool(&mut set, "alpha", "g-alpha", "/"), Ok("git g-alpha in /".to_string()));
    assert_eq!(fx.git_calls.load(Ordering::SeqCst), 2);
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
        let alpha = fx.data().join("plugin-data").join("alpha");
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
    assert_eq!(set.lines, vec!["plugin zygo:net: imports wasi:sockets/tcp@0.2.12, a WASI network interface: plugins get no network; plugin off"]);
}

#[test]
fn approval_lines_list_each_right_and_root() {
    let m = manifest("exec = [\"tmux\", \"open\"]\ngit = true\nfs = [\"data\", \"repo:read\", \"session\", \"workspace\"]");
    assert_eq!(
        rights::approval_lines(&m),
        vec!["right exec tmux", "right exec open", "right git (any folder)", "right fs repo:read", "right fs workspace"]
    );
    assert_eq!(rights::approval_lines(&manifest("")), Vec::<String>::new());
}

// ---- zygo:host@1.1.0 (D41 to D49) ----

/// D41: a component that imports the interfaces of 1.0.0 under the name `@1.1.0` links and runs as one built on 1.0.0.
#[test]
fn a_component_built_on_1_1_0_gets_the_interfaces_of_1_0_0() {
    let fx = Fixture::new();
    let mut src = plugin("alpha", "", &["s"]);
    src.wasm = component(&DRIVER.replace("@1.0.0\" \"", "@1.1.0\" \""));
    let imports = inspect(&src.wasm).expect("component").imports;
    assert!(imports.iter().any(|i| i == "zygo:host/state@1.1.0"), "{imports:?}");
    let mut set = load(fx.env(), vec![src]);
    assert_eq!(tool(&mut set, "alpha", "s", "key"), Ok("key".to_string()));
}

/// The folder of the plugins that `sh scripts/build-plugins.sh` built: `$ZYGO_PLUGINS_DIR`, else `target/plugins`.
fn built_plugins() -> PathBuf {
    std::env::var_os("ZYGO_PLUGINS_DIR").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plugins"))
}

/// D41: the three plugins built on 1.0.0 load unchanged on the 1.1.0 host, with no rebuild: their components import
/// only names `@1.0.0`, and each loads with no line.
#[test]
fn the_plugins_built_on_1_0_0_load_unchanged() {
    let dir = built_plugins();
    let fx = Fixture::new();
    let mut sources = Vec::new();
    for name in ["zygo-compact", "zygo-hud", "zygo-shaping"] {
        let zygo = dir.join(name).join("zygo");
        let text =
            std::fs::read_to_string(zygo.join("plugin.toml")).unwrap_or_else(|e| panic!("{}: {e}; run sh scripts/build-plugins.sh", zygo.display()));
        let manifest: Manifest = toml::from_str(&text).expect("manifest");
        let wasm = std::fs::read(zygo.join("plugin.wasm")).expect("plugin.wasm");
        let i = inspect(&wasm).expect("component");
        for name in i.imports.iter().chain(&i.exports).filter(|n| n.starts_with("zygo:host/")) {
            assert!(name.ends_with("@1.0.0"), "{name}");
        }
        sources.push(PluginSource { marketplace: "zygo".into(), manifest, wasm, digest: String::new() });
    }
    let set = strict_host(fx.env()).load_set(sources, Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines, Vec::<String>::new());
    assert_eq!(set.contributions(Point::Tool).len(), 1);
    assert!(set.contributions(Point::Segment).len() > 10);
}

/// D44: `exec zygo` is the running binary, never a `PATH` lookup, and its first argument must be in `zygo_verbs`.
#[cfg(unix)]
#[test]
fn exec_zygo_is_the_running_binary_with_a_verb_of_zygo_verbs() {
    let fx = Fixture::new();
    // A program `zygo` on the search path that must not run.
    fx.script("zygo", "echo from-path");
    let rights = "exec = [\"zygo\"]\nzygo_verbs = [\"x-verb\"]";
    let mut set = load(fx.env(), vec![plugin("alpha", rights, &["x-verb", "x-other"])]);
    // The running binary is this test binary: with the filter `x-verb` it runs no test.
    let out = tool(&mut set, "alpha", "x-verb", "zygo").expect("zygo x-verb");
    assert!(out.contains("0 passed") && !out.contains("from-path"), "{out}");
    let refused = tool(&mut set, "alpha", "x-other", "zygo").expect_err("not in zygo_verbs");
    assert!(refused.contains("zygo_verbs"), "{refused}");
}

/// D49: the exec seam gets each start that passed the rights checks, in place of the program.
#[test]
fn the_exec_seam_records_the_starts_in_place_of_the_programs() {
    let fx = Fixture::new();
    let seen = Arc::new(std::sync::Mutex::new(Vec::<ExecCall>::new()));
    let mut env = fx.env();
    let s2 = seen.clone();
    env.exec_seam = Some(Arc::new(move |c: &ExecCall| {
        s2.lock().unwrap().push(c.clone());
        Ok(ProcessOutput { status: 0, stdout: b"seam".to_vec(), stderr: Vec::new() })
    }));
    let mut set = load(env, vec![plugin("alpha", "exec = [\"tmux\"]", &["x-a"])]);
    assert_eq!(tool(&mut set, "alpha", "x-a", "tmux"), Ok("seam".to_string()));
    assert!(tool(&mut set, "alpha", "x-a", "bd").is_err(), "an undeclared program does not reach the seam");
    let got = seen.lock().unwrap().clone();
    assert_eq!(got, vec![ExecCall { program: "tmux".into(), args: vec!["x-a".into()], stdin: b"in".to_vec(), detached: false }]);
}

/// D44: a program of `inherit_env` gets zygo's full environment; any other keeps `PATH`, `HOME`, `LANG`, `TERM`.
#[cfg(unix)]
#[test]
fn a_program_of_inherit_env_gets_the_full_environment() {
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
    let fx = Fixture::new();
    fx.script("show-env", r#"printf '%s' "${CARGO_MANIFEST_DIR-absent}""#);
    fx.script("show-two", r#"printf '%s' "${CARGO_MANIFEST_DIR-absent}""#);
    let rights = "exec = [\"show-env\", \"show-two\"]\ninherit_env = [\"show-env\"]";
    let mut set = load(fx.env(), vec![plugin("alpha", rights, &["x-env"])]);
    assert_eq!(tool(&mut set, "alpha", "x-env", "show-env"), Ok(env!("CARGO_MANIFEST_DIR").to_string()));
    assert_eq!(tool(&mut set, "alpha", "x-env", "show-two"), Ok("absent".to_string()));
}

/// D64, PH§6.6: the `session` root of every plugin is `plugins-state/<name>`, the first-party `zygo-work` and
/// `zygo-workspace` included: no plugin opens `token`, `settings.json`, `url` or `pid` of its session through WASI,
/// by the root name or by the session folder's host path, and a write lands in its own folder.
#[test]
fn no_plugin_opens_the_session_token_through_its_session_root() {
    for name in ["zygo-work", "zygo-workspace"] {
        for marketplace in [zygo_plugin_host::first_party::TEST_MARKETPLACE, "aaa"] {
            let fx = Fixture::new();
            std::fs::create_dir_all(fx.session()).expect("session folder");
            for f in ["token", "settings.json", "url", "pid"] {
                std::fs::write(fx.session().join(f), format!("secret {f}")).expect("session file");
            }
            let mut env = fx.env();
            env.session_files = vec!["zygo-workspace".to_string(), "zygo-work".to_string()];
            let w = format!("w-{name}");
            let r = format!("f-{name}");
            let mut src = plugin(name, "", &[w.as_str(), r.as_str()]);
            src.marketplace = marketplace.to_string();
            // A test build has no pin file: the first-party identity is the test marketplace (`first_party`).
            src.digest = format!("digest-{name}");
            let mut set = load(env, vec![src]);
            let abs = fx.session().display().to_string();
            for f in ["token", "settings.json", "url", "pid"] {
                for path in [format!("session/{f}"), format!("{abs}/{f}")] {
                    let got = tool(&mut set, name, &r, &path);
                    assert!(got.is_err(), "{marketplace}:{name} read {path}: {got:?}");
                }
            }
            assert_eq!(tool(&mut set, name, &w, "session/view.json"), Ok(String::new()));
            assert!(!fx.session().join("view.json").exists(), "{marketplace}:{name} reached the session folder");
            let file = fx.session().join("plugins-state").join(name).join("view.json");
            assert_eq!(std::fs::read_to_string(file).expect("plugins-state file"), w, "{marketplace}:{name}");
        }
    }
}

/// D64: the core routes a call to the first-party identity of a plugin, never to its bare name: `zygo-mail` of another
/// marketplace, or of `zygo` with another digest (a build with no pin has no digest), is not first-party in a set; the
/// test marketplace is.
#[test]
fn a_same_named_plugin_of_another_source_is_not_first_party() {
    for (marketplace, digest) in [("aaa", "digest-zygo-mail"), ("zygo", "digest-zygo-mail")] {
        let fx = Fixture::new();
        let mut src = plugin("zygo-mail", "", &["t-mail"]);
        src.marketplace = marketplace.to_string();
        src.digest = digest.to_string();
        let set = load(fx.env(), vec![src]);
        assert!(!set.is_first_party("zygo-mail"), "{marketplace}:zygo-mail");
    }
    let fx = Fixture::new();
    let mut src = plugin("zygo-mail", "", &["t-mail"]);
    src.marketplace = zygo_plugin_host::first_party::TEST_MARKETPLACE.to_string();
    let set = load(fx.env(), vec![src]);
    assert!(set.is_first_party("zygo-mail"));
    assert!(!set.is_first_party("zygo-work"), "a plugin that is not loaded");
}

/// Review R4 (D32): the right `work_units` is for the first-party `zygo-work` only: another plugin that declares it,
/// or a `zygo-work` that is not the first-party identity, is off at load with one line.
#[test]
fn work_units_is_refused_to_a_plugin_that_is_not_the_first_party_zygo_work() {
    for (name, marketplace) in [("zygo-work", "aaa"), ("zygo-work", "zygo"), ("alpha", "zygo")] {
        let fx = Fixture::new();
        let mut src = plugin(name, "work_units = true", &["t"]);
        src.marketplace = marketplace.to_string();
        let set = host(fx.env()).load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())));
        assert_eq!(set.lines.len(), 1, "{marketplace}:{name}: {:?}", set.lines);
        assert!(
            set.lines[0].starts_with(&format!("plugin {marketplace}:{name}: "))
                && set.lines[0].contains("work_units")
                && set.lines[0].ends_with("; plugin off"),
            "{:?}",
            set.lines
        );
    }
}

/// D42, D45, D47: the host refuses at load a right it does not give, with one line, and the plugin is off.
#[test]
fn a_refused_right_turns_the_plugin_off_with_one_line() {
    let cases = [
        ("env = [\"HOME\"]", "env \"HOME\" is not one of"),
        ("config = [\"provider\"]", "config section \"provider\" holds credentials"),
        ("config = [\"plugin.other\"]", "config section \"plugin.other\" is the table of another plugin"),
        ("exec = [\"zygo\"]", "exec holds zygo and zygo_verbs is empty"),
        ("exec = [\"tmux\"]\ninherit_env = [\"bd\"]", "inherit_env \"bd\" is not a program of exec"),
        ("[limits]\n\"segment.t\" = 100", "the segment limit cannot be raised"),
        ("[limits]\n\"tool.other\" = 100", "the manifest declares no tool other"),
    ];
    for (rights, want) in cases {
        let fx = Fixture::new();
        let mut src = plugin("alpha", "", &["t"]);
        let text =
            format!("name = \"alpha\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n{rights}\n\n[contributes]\ntools = [\"t\"]\n");
        src.manifest = toml::from_str(&text).expect("manifest");
        let set = host(fx.env()).load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())));
        assert_eq!(set.lines.len(), 1, "{rights}: {:?}", set.lines);
        assert!(
            set.lines[0].starts_with("plugin zygo:alpha: ") && set.lines[0].contains(want) && set.lines[0].ends_with("; plugin off"),
            "{:?}",
            set.lines
        );
    }
}

/// PH-23: `ZYGO_SESSION_DIR` and `XDG_RUNTIME_DIR` are names a plugin may declare in `env` (the names the moved
/// workspace verbs read); `HOME` stays refused.
#[test]
fn the_workspace_env_names_load() {
    let fx = Fixture::new();
    let mut src = plugin("alpha", "", &["t"]);
    let text = "name = \"alpha\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\nenv = [\"ZYGO_SESSION_DIR\", \"XDG_RUNTIME_DIR\"]\n\n[contributes]\ntools = [\"t\"]\n";
    src.manifest = toml::from_str(text).expect("manifest");
    let set = host(fx.env()).load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines, Vec::<String>::new());
}

/// D42 to D48: the approval step shows each right of 1.1.0.
#[test]
fn approval_lines_list_the_rights_of_1_1_0() {
    let m = manifest(
        "exec = [\"zygo\", \"tmux\"]\ninherit_env = [\"tmux\"]\nzygo_verbs = [\"mail\"]\ngit = true\nenv = [\"TMUX\"]\nconfig = [\"mail\"]\nprobe = true\nfs = [\"workspace\"]\n[limits]\n\"tool.t\" = 2500\n[contributes]\ntools = [\"t\"]",
    );
    assert_eq!(
        rights::approval_lines(&m),
        vec![
            "right exec zygo",
            "right exec tmux (full environment)",
            "right exec zygo mail",
            "right git (any folder)",
            "right fs workspace",
            "right env TMUX",
            "right config mail",
            "right probe",
            "limit tool t 2500 ms",
        ]
    );
}

/// D32, PH-24: the approval step shows the right `work_units`, and a component that imports `work-units` with no
/// `work_units = true` is refused.
#[test]
fn the_work_units_right_is_declared_and_shown() {
    let m = manifest("work_units = true\n[contributes]\ntools = [\"t\"]");
    assert_eq!(
        rights::approval_lines(&m),
        vec!["right work_units (work unit rows of the session; reads any file by its absolute path; zygo:zygo-work only)"]
    );
    let inspected = |imports: &[&str]| zygo_plugin_host::Inspected {
        imports: imports.iter().map(|s| s.to_string()).collect(),
        exports: vec!["zygo:host/tool@1.1.0".to_string()],
    };
    let none = manifest("[contributes]\ntools = [\"t\"]");
    assert_eq!(
        rights::check(&none, &inspected(&["zygo:host/work-units@1.1.0"])),
        vec!["imports zygo:host/work-units@1.1.0 and does not declare work_units = true"]
    );
    assert_eq!(rights::check(&m, &inspected(&["zygo:host/work-units@1.1.0"])), Vec::<String>::new());
    assert_eq!(rights::check(&m, &inspected(&["zygo:host/work-units@1.0.0"])), vec!["imports zygo:host/work-units@1.0.0, outside zygo:host"]);
}

/// D43: the time limit of a call: hot points 50 ms with no raise; a `[limits]` value up to the cap; a CLI verb none;
/// a slash verb the time left.
#[test]
fn the_limit_of_a_call_follows_its_point_its_form_and_the_manifest() {
    use std::time::Duration;
    let m = manifest("[limits]\n\"hook.h\" = 4000\n\"tool.t\" = 99000\n[contributes]\nhooks = [\"h\", \"g\"]\ntools = [\"t\"]\nsegments = [\"s\"]\nverbs = [\"v\"]");
    let c = |point, name: &str| Contribution { plugin: "alpha".into(), point, name: name.into() };
    assert_eq!(call_limit(&m, &c(Point::Hook, "h"), Form::Normal), Some(Duration::from_millis(4000)));
    assert_eq!(call_limit(&m, &c(Point::Hook, "g"), Form::Normal), Some(Duration::from_secs(2)));
    assert_eq!(call_limit(&m, &c(Point::Tool, "t"), Form::Normal), Some(Duration::from_secs(30)));
    assert_eq!(call_limit(&m, &c(Point::Segment, "s"), Form::Normal), Some(Duration::from_millis(50)));
    assert_eq!(call_limit(&m, &c(Point::Verb, "v"), Form::Cli), None);
    let left = Duration::from_millis(1700);
    assert_eq!(call_limit(&m, &c(Point::Verb, "v"), Form::Slash { left }), Some(left));
    assert_eq!(call_limit(&m, &c(Point::Verb, "v"), Form::Normal), Some(Duration::from_secs(2)));
}

/// D56: each `ungated` entry must be `<point>.<name>` of a declared contribution; a declared one is ungated.
#[test]
fn ungated_names_a_declared_contribution() {
    let m: zygo_plugin_host::Manifest = toml::from_str(
        "name = \"p\"\nversion = \"1.0.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\ntoggle = \"k\"\nungated = [\"verb.plan\", \"verb.nope\", \"plan\"]\n[contributes]\nverbs = [\"plan\"]\n",
    )
    .unwrap();
    assert_eq!(
        m.refusals(),
        [
            "ungated \"verb.nope\" is not <point>.<name> of a declared contribution",
            "ungated \"plan\" is not <point>.<name> of a declared contribution"
        ]
    );
    assert!(m.is_ungated(zygo_plugin_host::Point::Verb, "plan"));
    assert!(!m.is_ungated(zygo_plugin_host::Point::Tool, "plan"));
}

/// Review R7 (PH§6.11: the approval shows every right): each `ungated` contribution is one approval line, after the
/// rights, with the toggle that it stays on past; the names keep their `.` parts (`segment.plan.bar`).
#[test]
fn approval_lines_list_each_ungated_contribution() {
    let m: zygo_plugin_host::Manifest = toml::from_str(
        "name = \"p\"\nversion = \"1.0.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\ntoggle = \"k\"\nprobe = true\nungated = [\"verb.plan\", \"segment.plan.bar\"]\n[contributes]\nverbs = [\"plan\"]\nsegments = [\"plan.bar\"]\n",
    )
    .unwrap();
    assert_eq!(
        rights::approval_lines(&m),
        ["right probe", "ungated verb plan (on when the toggle k is off)", "ungated segment plan.bar (on when the toggle k is off)"]
    );
}

/// PH-22: WASI cannot set a file mode, so a file that a plugin makes stays private by its folder: the `data` root has
/// mode 0700 whatever its mode was. A plugin call does not change the process umask, so a program that the plugin
/// starts has the umask that zygo has.
#[cfg(unix)]
#[test]
fn a_file_that_a_plugin_makes_is_private_by_its_folder_and_its_programs_keep_zygo_s_umask() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fixture::new();
    fx.script("show-umask", "umask");
    let root = fx.data().join("plugin-data/alpha");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut set = load(fx.env(), vec![plugin("alpha", "exec = [\"show-umask\"]", &["s", "w-alpha", "x-umask"])]);
    assert_eq!(tool(&mut set, "alpha", "s", "key"), Ok("key".to_string()));
    assert_eq!(tool(&mut set, "alpha", "w-alpha", "data/new.txt"), Ok(String::new()));
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&root), 0o700, "the root of the plugin's files");
    assert!(root.join("new.txt").is_file(), "a file made through WASI");
    // SAFETY: `umask` sets the mask and gives the old one; the second call puts the old one back. No plugin call of
    // this file changes the umask, so no other thread sees a value but its own.
    let own = unsafe {
        let m = libc::umask(0o022);
        libc::umask(m);
        m
    };
    let shown = tool(&mut set, "alpha", "x-umask", "show-umask").expect("umask");
    assert_eq!(u32::from_str_radix(shown.trim(), 8).unwrap(), own as u32, "the program's umask");
}

/// MK§6.8: a legacy `act101:<moved plugin>` whose digest is in the table of the last built-in act101 pin (v2.9.13) is
/// first-party as `zygo:<moved plugin>`: `zygo-work` keeps `work_units` and stays on. An unknown digest is off (D29: unpinned
/// code has no first-party rights), and a name that did not move gets nothing, whatever its digest.
#[test]
fn the_legacy_act101_set_keeps_its_first_party_rights_by_digest() {
    let known = zygo_plugin_host::first_party::legacy_digest("zygo-work").expect("a legacy digest of zygo-work");
    let fx = Fixture::new();
    let mut src = plugin("zygo-work", "work_units = true", &["t"]);
    src.marketplace = "act101".to_string();
    src.digest = known.to_string();
    let set = host(fx.env()).load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines, Vec::<String>::new());
    assert!(set.is_first_party("zygo-work"));

    let mut src = plugin("zygo-work", "work_units = true", &["t"]);
    src.marketplace = "act101".to_string();
    src.digest = "digest-zygo-work".to_string();
    let set = host(fx.env()).load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines.len(), 1, "{:?}", set.lines);
    assert!(set.lines[0].starts_with("plugin act101:zygo-work: ") && set.lines[0].ends_with("; plugin off"), "{:?}", set.lines);

    let mut src = plugin("other", "work_units = true", &["t"]);
    src.marketplace = "act101".to_string();
    src.digest = known.to_string();
    let set = host(fx.env()).load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines.len(), 1, "{:?}", set.lines);
    let mut src = plugin("other", "", &["t"]);
    src.marketplace = "act101".to_string();
    src.digest = known.to_string();
    let set = host(fx.env()).load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())));
    assert!(!set.is_first_party("other"));

    // The digest of another plugin of the table is not the digest of this one.
    let mut src = plugin("zygo-work", "work_units = true", &["t"]);
    src.marketplace = "act101".to_string();
    src.digest = zygo_plugin_host::first_party::legacy_digest("zygo-hud").expect("zygo-hud").to_string();
    let set = host(fx.env()).load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines.len(), 1, "{:?}", set.lines);
}

/// D3, R11: a manifest that declares a credential section is refused; `server` is accepted.
#[test]
fn credential_sections_are_refused_and_server_is_accepted() {
    for name in ["provider", "serve", "marketplace", "provider.x"] {
        let m = manifest(&format!("config = [{name:?}]"));
        assert_eq!(m.refusals(), vec![format!("config section {name:?} holds credentials")], "{name}");
    }
    let m = manifest("config = [\"server\"]");
    assert_eq!(m.refusals(), Vec::<String>::new());
}

/// D3: the `server` section that a plugin reads holds no `token`; another section is unchanged.
#[test]
fn credential_server_section_loses_its_token() {
    let got = without_token("server", "url = \"https://x\"\ntoken = \"secret\"\n").expect("server");
    assert_eq!(toml::from_str::<toml::Table>(&got).unwrap(), toml::from_str::<toml::Table>("url = \"https://x\"").unwrap());
    assert!(!got.contains("secret"));
    let same = "token = \"kept\"\n";
    assert_eq!(without_token("mail", same), Ok(same.to_string()));
    assert!(without_token("server", "not toml [").is_err(), "a section that does not parse is refused");
}

/// A plugin that reads the core config through the production loaders of `paths`.
fn config_reader(name: &str, rights: &str) -> PluginSource {
    let (u, s) = (format!("u-{name}"), format!("s-{name}"));
    let mut src = plugin(name, rights, &[&u, &s]);
    src.wasm = component(CORE_CONFIG_READER);
    src
}

fn config_paths(root: &Path) -> zygo_core::paths::Paths {
    zygo_core::paths::Paths {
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

const PROVIDER_CONFIG: &str = "main_role = \"lead\"\n[role.lead]\nmodel = \"m\"\n\
    [provider.p]\nkind = \"codex\"\naccount = \"acct-secret\"\nkey = \"env:KEY_SECRET\"\nbase_url = \"https://p.example.invalid\"\n\
    [[model]]\nid = \"m\"\n[[model.route]]\nprovider = \"p\"\nupstream_model = \"u\"\n";

/// Review L5, D5: a plugin that declares `catalog` or `model` reads no provider `key` and no `account` of a route's
/// provider entry. A regression test: `catalog` names no section and `model` is an array, which `section` refuses.
#[test]
fn credential_catalog_and_model_give_no_provider_key_or_account() {
    let fx = Fixture::new();
    let paths = config_paths(&fx.root);
    std::fs::write(&paths.config_file, PROVIDER_CONFIG).expect("config");
    let mut env = fx.env();
    env.core_config = Some(zygo_plugin_host::session::config_loader(&paths, None));
    let mut set = load(env, vec![config_reader("cat", "config = [\"catalog\"]"), config_reader("mod", "config = [\"model\"]")]);
    for (plugin, name) in [("cat", "catalog"), ("mod", "model")] {
        let got = tool(&mut set, plugin, &format!("s-{plugin}"), name);
        let text = match &got {
            Ok(t) | Err(t) => t,
        };
        assert!(
            !text.contains("acct-secret") && !text.contains("KEY_SECRET") && !text.contains("key") && !text.contains("account"),
            "{name}: {got:?}"
        );
    }
    assert_eq!(
        tool(&mut set, "cat", "s-cat", "model"),
        Err("config section model is not declared: the manifest needs config = [\"model\"]".to_string())
    );
}

/// D3, D5: `user_sets("server.token")` gives "not set" when the user config sets the token; another `server` key still
/// answers from the user layer.
#[test]
fn credential_user_sets_hides_the_server_token() {
    let fx = Fixture::new();
    let paths = config_paths(&fx.root);
    std::fs::write(&paths.config_file, "[server]\nurl = \"https://x.example.invalid\"\ntoken = \"env:SERVER_TOKEN\"\n").expect("config");
    let mut env = fx.env();
    env.user_sets = Some(zygo_plugin_host::session::user_sets_loader(&paths));
    let mut set = load(env, vec![config_reader("srv", "config = [\"server\"]")]);
    assert_eq!(tool(&mut set, "srv", "u-srv", "server.url"), Ok("true".to_string()));
    assert_eq!(tool(&mut set, "srv", "u-srv", "server.token"), Ok("false".to_string()));
}

/// D3, D5: `user_sets` gives "not set" for a key under each name of `CREDENTIAL_SECTIONS`, though the user config
/// sets it. No manifest declares such a section (`refusals`), so the read needs no declaration to be refused.
#[test]
fn credential_user_sets_hides_each_credential_section() {
    let fx = Fixture::new();
    let paths = config_paths(&fx.root);
    std::fs::write(
        &paths.config_file,
        "[provider.p]\nbase_url = \"https://p.example.invalid\"\ndialects = [\"anthropic\"]\n[[serve.tokens]]\nlabel = \"l\"\nsha256 = \"00\"\n",
    )
    .expect("config");
    let mut env = fx.env();
    env.user_sets = Some(zygo_plugin_host::session::user_sets_loader(&paths));
    let mut set = load(env, vec![config_reader("any", "config = [\"server\"]")]);
    for section in CREDENTIAL_SECTIONS {
        let key = if *section == "serve" { "serve.tokens".to_string() } else { format!("{section}.p.base_url") };
        assert_eq!(tool(&mut set, "any", "u-any", &key), Ok("false".to_string()), "{key}");
    }
}

/// D3, D5: the guard decides on the parsed key, as the reader does. A quoted token, a key below the token and a
/// quoted credential section name give "not set", though the reader would answer true for each.
#[test]
fn credential_user_sets_decides_on_the_parsed_key() {
    let fx = Fixture::new();
    let paths = config_paths(&fx.root);
    std::fs::write(&paths.config_file, "[server]\ntoken = \"env:ZYGO_TEST_TOKEN\"\n[provider.p]\nbase_url = \"https://p.example.invalid\"\n")
        .expect("config");
    let mut env = fx.env();
    env.user_sets = Some(zygo_plugin_host::session::user_sets_loader(&paths));
    let mut set = load(env, vec![config_reader("srv", "config = [\"server\"]")]);
    for key in ["server.\"token\"", "server.token.x", "\"server\".token", "\"provider\".p.base_url", "server.\"tok\\en\""] {
        assert_eq!(tool(&mut set, "srv", "u-srv", key), Ok("false".to_string()), "{key}");
    }
}

fn link_count_plugin(rights: &str, version: &str) -> PluginSource {
    let mut src = plugin("alpha", rights, &["t"]);
    src.wasm = component(&LINK_COUNT.replace("@V@", version));
    src
}

/// PH 1.2.0: `probe.link-count` gives a number to a plugin with `probe = true` and `none` to one without the right.
#[test]
#[cfg(unix)]
fn link_count_needs_the_probe_right() {
    let fx = Fixture::new();
    let mut set = load(fx.env(), vec![link_count_plugin("probe = true", "1.2.0")]);
    assert_eq!(tool(&mut set, "alpha", "t", ""), Ok("some".to_string()));
    // The guard of the host function, with the load check off; the check at load is in
    // `load_refuses_an_import_that_the_manifest_does_not_grant`.
    let mut set = load(fx.env(), vec![link_count_plugin("", "1.2.0")]);
    assert_eq!(tool(&mut set, "alpha", "t", ""), Ok("none".to_string()));
}

/// PH 1.2.0: `link-count` is defined under `probe@1.2.0` only. No core module can import it from `probe@1.1.0`, because the
/// WIT of 1.1.0 lacks it, so the component is written by hand. Under 1.2.0 it links; under 1.1.0 it does not, and the
/// plugin is off with one line.
#[test]
fn link_count_is_not_in_probe_1_1_0() {
    let fx = Fixture::new();
    let hand = |version: &str| {
        let text = format!(
            "(component (import \"zygo:host/probe@{version}\" (instance (export \"link-count\" \
             (func (param \"path\" string) (param \"follow\" bool) (result (option u32)))))))"
        );
        let mut src = plugin("alpha", "probe = true", &[]);
        src.manifest =
            toml::from_str("name = \"alpha\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\nprobe = true\n").expect("manifest");
        src.wasm = wat::parse_str(text).expect("component");
        host(fx.env()).load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())))
    };
    assert_eq!(hand("1.2.0").lines, Vec::<String>::new());
    let set = hand("1.1.0");
    assert_eq!(set.lines.len(), 1, "{:?}", set.lines);
    assert!(set.lines[0].contains("does not link") && set.lines[0].ends_with("; plugin off"), "{:?}", set.lines);
}

/// PH§6.7: `Host::load` runs the check of a component against its manifest. A component that imports `probe` with no
/// `probe = true` gives one line and the plugin is off; the same component with the right loads.
#[test]
fn load_refuses_an_import_that_the_manifest_does_not_grant() {
    let fx = Fixture::new();
    let set = strict_host(fx.env()).load_set(vec![link_count_plugin("", "1.2.0")], Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines.len(), 1, "{:?}", set.lines);
    assert_eq!(set.lines[0], "plugin zygo:alpha: imports zygo:host/probe@1.2.0 and does not declare probe = true; plugin off");
    assert!(set.contributions(Point::Tool).is_empty());
    let set = strict_host(fx.env()).load_set(vec![link_count_plugin("probe = true", "1.2.0")], Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines, Vec::<String>::new());
    assert_eq!(set.contributions(Point::Tool).len(), 1);
}

/// The first-party `zygo-mail` (the test marketplace is first-party in a test build) that calls `probe.idle`.
fn idle_plugin(rights: &str, version: &str) -> PluginSource {
    let mut src = plugin("zygo-mail", rights, &["t"]);
    src.marketplace = zygo_plugin_host::first_party::TEST_MARKETPLACE.to_string();
    src.wasm = component(&IDLE.replace("@V@", version));
    src
}

/// The test prober: `s-idle` is idle, `s-quiet` has 1500 ms of the quiet window left, `s-busy` has an open turn; any
/// other id is an error. It records the timeouts it got.
#[derive(Default)]
struct TestIdle {
    timeouts: std::sync::Mutex<Vec<std::time::Duration>>,
}

impl IdleProbe for TestIdle {
    fn idle(&self, session: &str, timeout: std::time::Duration) -> Result<IdleAnswer, String> {
        self.timeouts.lock().unwrap().push(timeout);
        match session {
            "s-idle" => Ok(IdleAnswer::Idle),
            "s-quiet" => Ok(IdleAnswer::Quiet(1500)),
            "s-busy" => Ok(IdleAnswer::Busy),
            _ => Err("no such session".to_string()),
        }
    }
}

/// PH 1.3.0: `probe.idle` gives the three answers of the core idle rules, passes the timeout, and an error of the prober
/// is the error text.
#[test]
fn idle_answers_idle_quiet_and_busy() {
    let fx = Fixture::new();
    let prober = Arc::new(TestIdle::default());
    let mut env = fx.env();
    env.idle = Some(prober.clone());
    let mut set = load(env, vec![idle_plugin("probe = true", "1.3.0")]);
    assert_eq!(tool(&mut set, "zygo-mail", "t", "s-idle"), Ok("idle".to_string()));
    assert_eq!(tool(&mut set, "zygo-mail", "t", "s-quiet"), Ok("q1500".to_string()));
    assert_eq!(tool(&mut set, "zygo-mail", "t", "s-busy"), Ok("busy".to_string()));
    assert_eq!(tool(&mut set, "zygo-mail", "t", "s-none"), Ok("no such session".to_string()));
    assert_eq!(*prober.timeouts.lock().unwrap(), vec![std::time::Duration::from_millis(100); 4]);
}

/// PH 1.3.0: `probe.idle` needs the right `probe`, and a host with no prober gives an error.
#[test]
fn idle_needs_the_probe_right_and_a_prober() {
    let fx = Fixture::new();
    let mut env = fx.env();
    env.idle = Some(Arc::new(TestIdle::default()));
    let mut set = load(env, vec![idle_plugin("", "1.3.0")]);
    let got = tool(&mut set, "zygo-mail", "t", "s-idle").expect("the error text is the reply");
    assert!(got.contains("right probe is not granted"), "{got}");
    let mut set = load(fx.env(), vec![idle_plugin("probe = true", "1.3.0")]);
    let got = tool(&mut set, "zygo-mail", "t", "s-idle").expect("the error text is the reply");
    assert!(got.contains("no idle probe"), "{got}");
}

/// PH 1.3.0: only the first-party `zygo-mail` gets `probe.idle`: a plugin of another name, and a `zygo-mail` of another
/// marketplace, each get an error and the prober records no call.
#[test]
fn idle_is_for_the_first_party_zygo_mail_only() {
    let fx = Fixture::new();
    for (name, marketplace) in [("alpha", zygo_plugin_host::first_party::TEST_MARKETPLACE), ("zygo-mail", "aaa"), ("zygo-mail", "zygo")] {
        let prober = Arc::new(TestIdle::default());
        let mut env = fx.env();
        env.idle = Some(prober.clone());
        let mut src = idle_plugin("probe = true", "1.3.0");
        src.manifest.name = name.to_string();
        src.marketplace = marketplace.to_string();
        let mut set = load(env, vec![src]);
        let got = tool(&mut set, name, "t", "s-idle").expect("the error text is the reply");
        assert!(got.contains("first-party"), "{marketplace}:{name}: {got}");
        assert!(prober.timeouts.lock().unwrap().is_empty(), "{marketplace}:{name} reached the prober");
    }
}

/// PH 1.3.0: `idle` is defined under `probe@1.3.0` only. Under 1.2.0 the component does not link and the plugin is off
/// with one line.
#[test]
fn idle_is_not_in_probe_1_2_0() {
    let fx = Fixture::new();
    let hand = |version: &str| {
        let text = format!(
            "(component (import \"zygo:host/probe@{version}\" (instance \
             (type $a (variant (case \"idle\") (case \"quiet\" u32) (case \"busy\"))) \
             (export \"idle-answer\" (type $a2 (eq $a))) \
             (type $r (result $a2 (error string))) \
             (export \"idle\" (func (param \"session\" string) (param \"timeout-ms\" u32) (result $r))))))"
        );
        let mut src = plugin("alpha", "probe = true", &[]);
        src.manifest =
            toml::from_str("name = \"alpha\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\nprobe = true\n").expect("manifest");
        src.wasm = wat::parse_str(text).expect("component");
        host(fx.env()).load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())))
    };
    assert_eq!(hand("1.3.0").lines, Vec::<String>::new());
    let set = hand("1.2.0");
    assert_eq!(set.lines.len(), 1, "{:?}", set.lines);
    assert!(set.lines[0].contains("does not link") && set.lines[0].ends_with("; plugin off"), "{:?}", set.lines);
}

/// A plugin that exports the tool point and imports nothing.
const TOOL_ONLY: &str = r#"
(module
  (memory (export "memory") 1)
  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) i32.const 4096)
  (func (export "zygo:host/tool@1.0.0#list") (result i32) i32.const 1024)
  (func (export "zygo:host/tool@1.0.0#call") (param i32 i32 i32 i32) (result i32) i32.const 1024)
)
"#;

/// A plugin of `SPIN_TOOL` (a stage and the tool `t`) or of `TOOL_ONLY` (a tool only) with `concurrent = true`.
fn concurrent_plugin(name: &str, with_stage: bool) -> PluginSource {
    let stages = if with_stage { "stages = [\"s\"]\n" } else { "" };
    let text = format!(
        "name = \"{name}\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\nconcurrent = true\n\n[contributes]\n{stages}tools = [\"t\"]\n"
    );
    let manifest: Manifest = toml::from_str(&text).expect("manifest");
    let wasm = component(if with_stage { SPIN_TOOL } else { TOOL_ONLY });
    PluginSource { marketplace: "zygo".to_string(), manifest, wasm, digest: format!("digest-{name}") }
}

#[test] // D4, D18: `concurrent` needs a proxy-stage contribution
fn concurrent_without_a_stage_is_refused_by_the_check_and_off_at_load() {
    let src = concurrent_plugin("alpha", false);
    let inspected = inspect(&src.wasm).expect("component");
    let errors = rights::check(&src.manifest, &inspected);
    assert_eq!(errors, vec!["declares concurrent = true and no proxy-stage contribution".to_string()]);
    let set = strict_host(Fixture::new().env()).load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines.len(), 1, "{:?}", set.lines);
    assert!(set.lines[0].starts_with("plugin zygo:alpha: declares concurrent = true") && set.lines[0].ends_with("; plugin off"), "{:?}", set.lines);
}

#[test]
fn concurrent_with_a_stage_loads_and_passes_the_check() {
    let src = concurrent_plugin("alpha", true);
    assert_eq!(rights::check(&src.manifest, &inspect(&src.wasm).expect("component")), Vec::<String>::new());
    let mut set = strict_host(Fixture::new().env()).load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines, Vec::<String>::new());
    assert_eq!(tool(&mut set, "alpha", "t", ""), Ok("done".to_string()));
}

#[test] // D4: a stage call takes up to POOL_MAX instances; any other call of the plugin runs one at a time
fn concurrent_plugin_runs_parallel_tool_calls_one_at_a_time() {
    let set = strict_host(Fixture::new().env()).load_set(vec![concurrent_plugin("alpha", true)], Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines, Vec::<String>::new());
    let set = std::sync::Mutex::new(set);
    let c = Contribution { plugin: "alpha".to_string(), point: Point::Tool, name: "t".to_string() };
    let barrier = std::sync::Barrier::new(4);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                let call = Call::ToolCall { args: String::new() };
                barrier.wait();
                let ticket = set.lock().unwrap().begin(&c, &call, Form::Normal).expect("ticket");
                let result = ticket.run(call);
                let out = set.lock().unwrap().finish(&c, result);
                assert!(matches!(out, Outcome::Contributed(_)), "{out:?}");
            });
        }
    });
    assert_eq!(set.lock().unwrap().pool_high_water("alpha"), 1);
}

#[test] // D40: compatible privileged first-party plugins with changed digests do not acquire host rights without a zygo release
fn d40_changed_digest_for_privileged_first_party_plugin_does_not_acquire_host_rights() {
    let changed_digest = "ff".repeat(32);
    for privileged in ["zygo-workspace", "zygo-work", "zygo-mail"] {
        assert_ne!(first_party::pinned_digest(privileged), Some(changed_digest.as_str()));
        assert_ne!(first_party::legacy_digest(privileged), Some(changed_digest.as_str()));
        assert!(!first_party::is_first_party("zygo", privileged, &changed_digest), "D40: {privileged} with unpinned digest must NOT be first-party");
    }
    assert_eq!(first_party::SESSION_FILES, ["zygo-workspace", "zygo-work"]);
    assert_eq!(first_party::WORK_UNITS, "zygo-work");
    assert_eq!(first_party::IDLE, "zygo-mail");
    assert_eq!(first_party::hook_owner("work"), Some("zygo-work"));
    assert_eq!(first_party::hook_owner("workspace"), Some("zygo-workspace"));
}
