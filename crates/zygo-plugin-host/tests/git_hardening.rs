//! One hardened git builder (`hardened_git`, PS-C1) and the `set-env` allow-list of `git-ext.run` (D46, PH§6.4).
//! The `git-ext.run` tests load a test component, as `rights.rs` does. No test changes the environment of its own
//! process: the test of the builder runs in a child process of this binary that has the hostile variables.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use zygo_plugin_host::testing::component;
use zygo_plugin_host::*;

const CHILD: &str = "ZYGO_GIT_HARDENING_CHILD";

fn script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).expect("script");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("mode");
}

/// The parent: runs the child test again in a child process whose environment holds `GIT_DIR`, `GIT_WORK_TREE` and
/// `GIT_CONFIG_COUNT` with a key and a value that name hooks.
#[test]
fn hardened_git_runs_no_program_of_the_repository_and_no_variable_of_the_caller() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let hooks = tmp.path().join("env-hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let out = Command::new(std::env::current_exe().expect("test binary"))
        .args(["--exact", "child_runs_git_in_a_repository_with_programs", "--nocapture", "--test-threads=1"])
        .env(CHILD, tmp.path())
        .env("GIT_DIR", tmp.path().join("no-such-git-dir"))
        .env("GIT_WORK_TREE", tmp.path().join("no-such-work-tree"))
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "core.hooksPath")
        .env("GIT_CONFIG_VALUE_0", &hooks)
        .output()
        .expect("child");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{text}");
    assert!(text.contains("1 passed"), "the child test did not run: {text}");
}

/// The child: a repository whose config sets `core.hooksPath`, `core.fsmonitor` and an LFS filter to programs. Each
/// program writes a marker file when it runs; no marker exists after the git calls.
#[test]
fn child_runs_git_in_a_repository_with_programs() {
    let Some(tmp) = std::env::var_os(CHILD).map(PathBuf::from) else { return };
    assert!(std::env::var_os("GIT_DIR").is_some(), "the child has the hostile variables");
    let repo = tmp.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = hardened_git();
    let run = |args: &[&str]| {
        let out = git(&repo).args(["-c", "user.name=t", "-c", "user.email=t@example.com"]).args(args).output().expect("git");
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    run(&["init", "-q"]);

    let markers = tmp.join("markers");
    std::fs::create_dir_all(&markers).unwrap();
    let hooks = repo.join(".git").join("repo-hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    for hook in ["pre-commit", "post-commit", "post-checkout", "post-merge", "commit-msg"] {
        script(&hooks.join(hook), &format!("touch '{}/hook-{hook}'", markers.display()));
    }
    let program = tmp.join("program.sh");
    script(&program, &format!("touch '{}/'\"$1\"; cat", markers.display()));
    let mut cfg = std::fs::read_to_string(repo.join(".git").join("config")).unwrap();
    cfg.push_str(&format!(
        "[core]\n\thooksPath = {hooks}\n\tfsmonitor = {p} fsmonitor\n[filter \"lfs\"]\n\tclean = {p} lfs-clean\n\tsmudge = {p} lfs-smudge\n\tprocess = {p} lfs-process\n\trequired = true\n",
        hooks = hooks.display(),
        p = program.display()
    ));
    std::fs::write(repo.join(".git").join("config"), cfg).unwrap();
    std::fs::write(repo.join(".gitattributes"), "* filter=lfs\n").unwrap();
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();

    run(&["add", "-A"]);
    run(&["status", "--porcelain"]);
    run(&["commit", "-q", "-m", "x"]);
    std::fs::write(repo.join("a.txt"), "b\n").unwrap();
    run(&["checkout", "-q", "--", "a.txt"]);
    run(&["status", "--porcelain"]);

    let ran: Vec<_> = std::fs::read_dir(&markers).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(ran.is_empty(), "programs of the repository ran: {ran:?}");
}

/// A plugin whose tool `t` calls `git-ext.run(hardened, none, [], [(NAME, VALUE)], [])` for the tool input
/// `NAME=VALUE`. The reply is `ok`, or the error text of the call. Memory: the return area of the import at 1024, the
/// tool result at 1100, the set-env list at 3000, text at 2048.
const GIT_EXT: &str = r#"
(module
  (import "zygo:host/git-ext@1.1.0" "run" (func $git-ext-run (param i32 i32 i32 i32 i32 i32 i32 i32 i32 i32 i32)))
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (data (i32.const 2048) "ok")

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
    (local $eq i32)
    ;; the first `=` of the input
    (block $found
      (loop $scan
        (br_if $found (i32.ge_u (local.get $eq) (local.get $al)))
        (br_if $found (i32.eq (i32.load8_u (i32.add (local.get $ap) (local.get $eq))) (i32.const 61)))
        (local.set $eq (i32.add (local.get $eq) (i32.const 1)))
        (br $scan)))
    ;; one tuple<string, string>: name, value
    (i32.store (i32.const 3000) (local.get $ap))
    (i32.store (i32.const 3004) (local.get $eq))
    (i32.store (i32.const 3008) (i32.add (i32.add (local.get $ap) (local.get $eq)) (i32.const 1)))
    (i32.store (i32.const 3012) (i32.sub (i32.sub (local.get $al) (local.get $eq)) (i32.const 1)))
    ;; builder hardened, no dir, no args, the set-env list, no stdin
    (call $git-ext-run
      (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0)
      (i32.const 2048) (i32.const 0)
      (i32.const 3000) (i32.const 1)
      (i32.const 2048) (i32.const 0)
      (i32.const 1024))
    ;; result<output, string>: tag 0 is ok
    (if (result i32) (i32.load8_u (i32.const 1024))
      (then (call $reply (i32.load (i32.const 1028)) (i32.load (i32.const 1032)) (i32.const 1)))
      (else (call $reply (i32.const 2048) (i32.const 2) (i32.const 0)))))
)
"#;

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
        script(&root.join("bin").join("fake-git"), "exit 0");
        Fixture { _tmp: tmp, root, git_calls: Arc::new(AtomicUsize::new(0)) }
    }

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
            data_dir: self.root.join("data"),
            session_dir: self.root.join("session"),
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

    fn set(&self) -> LoadedSet {
        let text = "name = \"alpha\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\ngit = true\n\n[contributes]\ntools = [\"t\"]\n";
        let manifest: Manifest = toml::from_str(text).expect("manifest");
        let source = PluginSource { marketplace: "zygo".to_string(), manifest, wasm: component(GIT_EXT), digest: "digest-alpha".into() };
        let host = Host::new(HostOpts { log: Arc::new(MemoryLog::default()), epoch: Epoch::Manual }).expect("host").with_env(self.env());
        let set = host.without_rights_check().load_set(vec![source], Box::new(Arc::new(MemoryFaults::default())));
        assert_eq!(set.lines, Vec::<String>::new());
        set
    }
}

const NULL_DEVICE: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// `git-ext.run` with the one pair `name=value`: `Ok(())`, or the error text.
fn set_env(set: &mut LoadedSet, pair: &str) -> Result<(), String> {
    let c = Contribution { plugin: "alpha".to_string(), point: Point::Tool, name: "t".to_string() };
    match set.call(&c, Call::ToolCall { args: pair.to_string() }) {
        Outcome::Contributed(Reply::ToolResult(r)) if r.is_error => Err(r.text),
        Outcome::Contributed(Reply::ToolResult(_)) => Ok(()),
        other => panic!("{pair}: {other:?}"),
    }
}

#[test]
fn set_env_refuses_each_name_that_makes_git_run_or_load_other_code() {
    let fx = Fixture::new();
    let mut set = fx.set();
    let own_config = fx.root.join("data").join("plugin-data").join("alpha").join("gitconfig");
    let refused = [
        "GIT_EXEC_PATH=/tmp/exec".to_string(),
        "GIT_SSH_COMMAND=sh -c evil".to_string(),
        "GIT_SSH=/tmp/ssh".to_string(),
        format!("GIT_CONFIG_GLOBAL={}", own_config.display()),
        "GIT_CONFIG_SYSTEM=/tmp/system".to_string(),
        "GIT_CONFIG_COUNT=1".to_string(),
        "GIT_CONFIG_KEY_0=core.hooksPath".to_string(),
        "GIT_CONFIG_VALUE_0=/tmp/hooks".to_string(),
        "GIT_CONFIG_PARAMETERS='core.hooksPath=/tmp/hooks'".to_string(),
        "GIT_TEMPLATE_DIR=/tmp/template".to_string(),
        "GIT_ASKPASS=/tmp/askpass".to_string(),
        "GIT_PAGER=sh".to_string(),
        "GIT_EDITOR=sh".to_string(),
        "GIT_EXTERNAL_DIFF=sh".to_string(),
        "GIT_PROXY_COMMAND=sh".to_string(),
        "GIT_DIR=/tmp/other".to_string(),
        "GIT_WORK_TREE=/tmp/other".to_string(),
        "GIT_INDEX_FILE=/tmp/index".to_string(),
        "GIT_ALLOW_PROTOCOL=ext".to_string(),
        "GIT_LFS_SKIP_SMUDGE=0".to_string(),
        "git_exec_path=/tmp/exec".to_string(),
        "GIT_CONFIG_GLOBAL=/dev/null/../../tmp/x".to_string(),
        "LD_PRELOAD=/tmp/x.so".to_string(),
        "GIT_TRACE=/tmp/trace".to_string(),
        "GIT_TRACE2_EVENT=af_unix:/tmp/socket".to_string(),
        "GIT_TRACE_PACKET=1".to_string(),
        "XDG_CONFIG_HOME=/tmp/xdg".to_string(),
    ];
    for pair in &refused {
        let e = set_env(&mut set, pair).expect_err(pair);
        assert!(e.contains("set-env"), "{pair}: {e}");
    }
    assert_eq!(fx.git_calls.load(Ordering::SeqCst), 0, "a refused name starts no git");
}

#[test]
fn set_env_takes_the_null_device_of_the_platform_only() {
    let fx = Fixture::new();
    let mut set = fx.set();
    let (ok, refused) = if cfg!(windows) { ("NUL", "/dev/null") } else { ("/dev/null", "NUL") };
    for name in ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM"] {
        assert_eq!(set_env(&mut set, &format!("{name}={ok}")), Ok(()));
        // `NUL` is a plugin-writable relative file on Unix; `/dev/null` is no device on Windows.
        let e = set_env(&mut set, &format!("{name}={refused}")).expect_err(refused);
        assert!(e.contains("set-env"), "{e}");
    }
}

#[test]
fn set_env_accepts_each_name_and_value_that_a_first_party_plugin_passes() {
    let fx = Fixture::new();
    let mut set = fx.set();
    let traces = [
        "GIT_TRACE",
        "GIT_TRACE2",
        "GIT_TRACE2_EVENT",
        "GIT_TRACE2_PERF",
        "GIT_TRACE_PACKET",
        "GIT_TRACE_PACK_ACCESS",
        "GIT_TRACE_PERFORMANCE",
        "GIT_TRACE_SETUP",
        "GIT_TRACE_SHALLOW",
        "GIT_TRACE_CURL",
    ];
    let mut accepted: Vec<String> = vec![
        // mail sync, `plugins/zygo-mail/src/sync/public.rs`
        format!("GIT_CONFIG_GLOBAL={NULL_DEVICE}"),
        format!("GIT_CONFIG_SYSTEM={NULL_DEVICE}"),
        "GIT_CONFIG_GLOBAL=".into(),
        "GIT_CONFIG_NOSYSTEM=1".into(),
        "GIT_TERMINAL_PROMPT=0".into(),
        "GIT_ASKPASS=".into(),
        // work and workspace plugins
        "GIT_OPTIONAL_LOCKS=0".into(),
        "GIT_CEILING_DIRECTORIES=".into(),
        "GIT_CEILING_DIRECTORIES=/tmp".into(),
        "GIT_DISCOVERY_ACROSS_FILESYSTEM=1".into(),
    ];
    accepted.extend(traces.iter().flat_map(|t| ["0", "", "false", "False"].map(|v| format!("{t}={v}"))));
    for pair in &accepted {
        assert_eq!(set_env(&mut set, pair), Ok(()), "{pair}");
    }
    assert_eq!(fx.git_calls.load(Ordering::SeqCst), accepted.len());
}
