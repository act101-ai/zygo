//! A plugin call waits no longer than its time left, the tmux socket folder is made only at an absolute path with an
//! existing parent, and a plugin call never changes the process umask (PH§6.2, PH§6.4, PH§6.6; D43, D47).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zygo_core::file_lock::{FileLock, Mode};
use zygo_plugin_host::testing::component;
use zygo_plugin_host::*;

/// A plugin whose tool or verb runs one host import; the first byte of the name picks it, the input is its argument
/// (the first argument of a verb):
///
/// - `l`: `lock.acquire("data/lock", exclusive, 3000 ms)`: `some`, `none` or the error.
/// - `m`: the same with 200 ms.
/// - `p`: `sessions.proxy-status("S1", 600000 ms)`: the text or the error.
/// - `x`: `exec.run(<input>, [], "")` twice: the reply of the second, `ok` or the error.
/// - `k`: `probe.private-socket(<input>, true)`: `ok` or the error.
/// - `s`: `state.set(<input>, <input>)`: `ok` or the error.
///
/// Memory: the return area at 1024, the reply at 1100, the verb reply at 1500, text from 2048, the heap from 16384.
const DRIVER: &str = r#"
(module
  (import "zygo:host/lock@1.1.0" "acquire" (func $acquire (param i32 i32 i32 i32 i32)))
  (import "zygo:host/sessions@1.1.0" "proxy-status" (func $proxy-status (param i32 i32 i64 i32)))
  (import "zygo:host/exec@1.0.0" "run" (func $exec-run (param i32 i32 i32 i32 i32 i32 i32)))
  (import "zygo:host/probe@1.1.0" "private-socket" (func $private-socket (param i32 i32 i32 i32)))
  (import "zygo:host/state@1.0.0" "set" (func $state-set (param i32 i32 i32 i32 i32)))
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (data (i32.const 2048) "none")
  (data (i32.const 2056) "some")
  (data (i32.const 2064) "ok")
  (data (i32.const 2072) "data/lock")
  (data (i32.const 2088) "S1")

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

  ;; The error text at 1028 of a result whose tag is at 1024, or `ok`.
  (func $reply-unit (result i32)
    (if (result i32) (i32.load8_u (i32.const 1024))
      (then (call $reply (i32.load (i32.const 1028)) (i32.load (i32.const 1032)) (i32.const 1)))
      (else (call $reply (i32.const 2064) (i32.const 2) (i32.const 0)))))

  (func $lock (param $wait i32) (result i32)
    (call $acquire (i32.const 2072) (i32.const 9) (i32.const 1) (local.get $wait) (i32.const 1024))
    (if (i32.load8_u (i32.const 1024))
      (then (return (call $reply (i32.load (i32.const 1028)) (i32.load (i32.const 1032)) (i32.const 1)))))
    (if (i32.load8_u (i32.const 1028))
      (then (return (call $reply (i32.const 2056) (i32.const 4) (i32.const 0)))))
    (call $reply (i32.const 2048) (i32.const 4) (i32.const 0)))

  (func $dispatch (param $tag i32) (param $ap i32) (param $al i32) (result i32)
    (if (i32.eq (local.get $tag) (i32.const 108)) (then (return (call $lock (i32.const 3000)))))
    (if (i32.eq (local.get $tag) (i32.const 109)) (then (return (call $lock (i32.const 200)))))
    (if (i32.eq (local.get $tag) (i32.const 112))
      (then
        (call $proxy-status (i32.const 2088) (i32.const 2) (i64.const 600000) (i32.const 1024))
        (return (call $reply (i32.load (i32.const 1028)) (i32.load (i32.const 1032)) (i32.load8_u (i32.const 1024))))))
    (if (i32.eq (local.get $tag) (i32.const 120))
      (then
        (call $exec-run (local.get $ap) (local.get $al) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 1024))
        (call $exec-run (local.get $ap) (local.get $al) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 1024))
        (if (i32.load8_u (i32.const 1024))
          (then (return (call $reply (i32.load (i32.const 1028)) (i32.load (i32.const 1032)) (i32.const 1)))))
        (return (call $reply (i32.const 2064) (i32.const 2) (i32.const 0)))))
    (if (i32.eq (local.get $tag) (i32.const 107))
      (then
        (call $private-socket (local.get $ap) (local.get $al) (i32.const 1) (i32.const 1024))
        (return (call $reply-unit))))
    (if (i32.eq (local.get $tag) (i32.const 115))
      (then
        (call $state-set (local.get $ap) (local.get $al) (local.get $ap) (local.get $al) (i32.const 1024))
        (return (call $reply-unit))))
    (call $reply (i32.const 2048) (i32.const 4) (i32.const 1)))

  (func (export "zygo:host/tool@1.0.0#list") (result i32)
    (i32.const 1300))

  (func (export "zygo:host/tool@1.0.0#call") (param $np i32) (param $nl i32) (param $ap i32) (param $al i32) (result i32)
    (call $dispatch (i32.load8_u (local.get $np)) (local.get $ap) (local.get $al)))

  ;; verb-output: stdout, stderr, code. The first argument of the verb is the input.
  (func (export "zygo:host/verb@1.0.0#run") (param $np i32) (param $nl i32) (param $argp i32) (param $argn i32) (param $tty i32) (result i32)
    (local $ap i32) (local $al i32)
    (if (i32.gt_u (local.get $argn) (i32.const 0))
      (then
        (local.set $ap (i32.load (local.get $argp)))
        (local.set $al (i32.load offset=4 (local.get $argp)))))
    (drop (call $dispatch (i32.load8_u (local.get $np)) (local.get $ap) (local.get $al)))
    (i32.store (i32.const 1500) (i32.load (i32.const 1100)))
    (i32.store (i32.const 1504) (i32.load (i32.const 1104)))
    (i32.store (i32.const 1508) (i32.const 0))
    (i32.store (i32.const 1512) (i32.const 0))
    (i32.store (i32.const 1516) (i32.load8_u (i32.const 1108)))
    (i32.const 1500))
)
"#;

/// The limit of a tool call in these tests.
const LIMIT_MS: u64 = 400;
const LIMIT: Duration = Duration::from_millis(LIMIT_MS);

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    asked: Arc<Mutex<Vec<Duration>>>,
}

impl Fixture {
    fn new() -> Fixture {
        let tmp = tempfile::tempdir().expect("temp dir");
        let root = tmp.path().canonicalize().expect("canonical temp dir");
        std::fs::create_dir_all(root.join("bin")).expect("bin");
        Fixture { _tmp: tmp, root, asked: Arc::new(Mutex::new(Vec::new())) }
    }

    fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    /// The `data` root of the plugin `alpha`.
    fn data_root(&self) -> PathBuf {
        self.data().join("plugin-data/alpha")
    }

    fn marker(&self) -> PathBuf {
        self.root.join("marker")
    }

    fn env(&self) -> HostEnv {
        let asked = self.asked.clone();
        let proxy_status: ProxyStatus = Arc::new(move |_: &Path, t: Duration| {
            asked.lock().unwrap().push(t);
            Ok("{}".to_string())
        });
        HostEnv {
            data_dir: self.data(),
            session_dir: self.root.join("session"),
            repo: None,
            workspace: None,
            workspace_cache: None,
            config: toml::Table::new(),
            session: SessionFacts { id: "01SESSION".into(), client: "{}".into(), toggles: vec![], guard_level: "monitor".into() },
            results_dir: self.root.join("results"),
            git: Arc::new(|dir: &Path| {
                let mut c = Command::new("git");
                c.current_dir(dir);
                c
            }),
            exec_path: Some(self.root.join("bin").into_os_string()),
            moved: BTreeMap::new(),
            clock: HostEnv::system_clock(),
            core_config: None,
            secret_policy: Default::default(),
            cli: false,
            exec_seam: None,
            zygo_program: None,
            sessions_dir: Some(self.root.join("sessions")),
            approvals_file: None,
            proxy_status: Some(proxy_status),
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

    /// An executable `/bin/sh` script in `<root>/bin`, written by a child `sh` so that no fork of another test thread
    /// holds a write descriptor of it (`ETXTBSY`).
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

    /// The program `slow`: it adds a line to the marker, then sleeps 5 s.
    fn slow(&self) {
        self.script("slow", &format!("echo x >> {}\nexec /bin/sleep 5", self.marker().display()));
    }

    fn load(&self) -> LoadedSet {
        let text = format!(
            "name = \"alpha\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\nexec = [\"slow\", \"nap\"]\nprobe = true\n\
             fs = [\"workspace\"]\n\n[contributes]\ntools = [\"l-lock\", \"p-status\", \"x-twice\", \"k-sock\", \"s-state\"]\n\
             verbs = [\"m-lock\", \"p-status\", \"x-twice\"]\n\n[limits]\n\"tool.l-lock\" = {LIMIT_MS}\n\"tool.p-status\" = {LIMIT_MS}\n\
             \"tool.x-twice\" = {LIMIT_MS}\n"
        );
        let manifest: Manifest = toml::from_str(&text).expect("manifest");
        let src = PluginSource {
            marketplace: zygo_plugin_host::first_party::TEST_MARKETPLACE.to_string(),
            manifest,
            wasm: component(DRIVER),
            digest: "digest-alpha".to_string(),
        };
        let host = Host::new(HostOpts { log: Arc::new(MemoryLog::default()), epoch: Epoch::Manual }).expect("host").with_env(self.env());
        let set = host.without_rights_check().load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())));
        assert_eq!(set.lines, Vec::<String>::new());
        set
    }

    /// Hold the lock that the tool `l-lock` asks for.
    fn hold_lock(&self) -> FileLock {
        std::fs::create_dir_all(self.data_root()).expect("data root");
        let f =
            std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(self.data_root().join("lock")).expect("lock file");
        FileLock::try_lock(f, Mode::Exclusive).expect("held")
    }
}

fn tool(set: &mut LoadedSet, name: &str, input: &str) -> Result<String, String> {
    let c = Contribution { plugin: "alpha".to_string(), point: Point::Tool, name: name.to_string() };
    match set.call(&c, Call::ToolCall { args: input.to_string() }) {
        Outcome::Contributed(Reply::ToolResult(r)) if r.is_error => Err(r.text),
        Outcome::Contributed(Reply::ToolResult(r)) => Ok(r.text),
        other => panic!("{name}: {other:?}"),
    }
}

/// A verb call in CLI mode: the text on stdout, `Err` when the code is not 0.
fn cli_verb(set: &mut LoadedSet, name: &str, input: &str) -> Result<String, String> {
    let c = Contribution { plugin: "alpha".to_string(), point: Point::Verb, name: name.to_string() };
    match set.call_as(&c, Call::Verb { args: vec![input.to_string()], tty: false }, Form::Cli) {
        Outcome::Contributed(Reply::Verb(o)) if o.code != 0 => Err(o.stdout),
        Outcome::Contributed(Reply::Verb(o)) => Ok(o.stdout),
        other => panic!("{name}: {other:?}"),
    }
}

/// (1) `lock.acquire` with a wait far above the limit, on a lock that another holder keeps, returns inside the limit.
#[cfg(unix)]
#[test]
fn a_lock_wait_ends_with_the_call() {
    let fx = Fixture::new();
    let mut set = fx.load();
    let _held = fx.hold_lock();
    let t = Instant::now();
    assert_eq!(tool(&mut set, "l-lock", ""), Ok("none".to_string()));
    let took = t.elapsed();
    assert!(took < LIMIT + Duration::from_millis(100), "waited {took:?} in a call of {LIMIT:?}");
}

/// (2) `sessions.proxy-status` with a timeout far above the limit gives the client no more than the time left.
#[test]
fn the_proxy_status_bound_is_the_time_left() {
    let fx = Fixture::new();
    let mut set = fx.load();
    assert_eq!(tool(&mut set, "p-status", ""), Ok("{}".to_string()));
    let asked = fx.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert!(asked[0] <= LIMIT, "the client got {:?} in a call of {LIMIT:?}", asked[0]);
}

/// (3) Two runs of a program that sleeps, in one call, end together inside the limit. (4) The second starts no
/// program: it finds no time left.
#[cfg(unix)]
#[test]
fn two_runs_share_the_limit_and_a_run_after_it_starts_nothing() {
    let fx = Fixture::new();
    fx.slow();
    let mut set = fx.load();
    let t = Instant::now();
    let got = tool(&mut set, "x-twice", "slow");
    let took = t.elapsed();
    assert!(took < LIMIT + Duration::from_millis(200), "two runs took {took:?} in a call of {LIMIT:?}");
    let err = got.expect_err("the second run fails");
    assert!(err.contains("time limit"), "{err}");
    let started = std::fs::read_to_string(fx.marker()).expect("marker");
    assert_eq!(started.lines().count(), 1, "one program started: {started:?}");
}

/// (5) A verb call in CLI mode has no limit: the lock waits its own `wait_ms`, the status client gets the plugin's
/// `timeout_ms`, and two runs each take their whole time.
#[cfg(unix)]
#[test]
fn a_verb_in_cli_mode_keeps_no_limit() {
    let fx = Fixture::new();
    fx.script("nap", "/bin/sleep 0.3");
    let mut set = fx.load();
    {
        let _held = fx.hold_lock();
        let t = Instant::now();
        assert_eq!(cli_verb(&mut set, "m-lock", ""), Ok("none".to_string()));
        assert!(t.elapsed() >= Duration::from_millis(190), "the plugin's wait of 200 ms applies");
    }
    assert_eq!(cli_verb(&mut set, "p-status", ""), Ok("{}".to_string()));
    assert_eq!(fx.asked.lock().unwrap().clone(), vec![Duration::from_millis(600_000)]);
    let t = Instant::now();
    assert_eq!(cli_verb(&mut set, "x-twice", "nap"), Ok("ok".to_string()));
    assert!(t.elapsed() >= Duration::from_millis(590), "both runs ran to their end");
}

/// A folder in the working folder of the test that a failing run would make; it goes at the end of the test.
struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// (6) `private-socket` with `create_parent` makes the socket's folder only at an absolute path with an existing parent.
#[cfg(unix)]
#[test]
fn private_socket_makes_only_its_own_folder_at_an_absolute_path() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fixture::new();
    let mut set = fx.load();

    let rel = format!("hh2-rel-{}", std::process::id());
    let _clean = Cleanup(PathBuf::from(&rel));
    assert!(tool(&mut set, "k-sock", &format!("{rel}/tmux-1/sock")).is_err(), "a relative path");
    assert!(tool(&mut set, "k-sock", &format!("{rel}/sock")).is_err(), "a relative path with a parent");
    assert!(!Path::new(&rel).exists(), "no folder in the working folder");

    let missing = fx.root.join("missing");
    assert!(tool(&mut set, "k-sock", &format!("{}/tmux-1/sock", missing.display())).is_err(), "the parent of the folder is missing");
    assert!(!missing.exists(), "no folder made for a missing parent");

    let tmp = fx.root.join("tmp");
    std::fs::create_dir(&tmp).expect("tmp");
    assert_eq!(tool(&mut set, "k-sock", &format!("{}/tmux-1/sock", tmp.display())), Ok("ok".to_string()));
    let mode = std::fs::metadata(tmp.join("tmux-1")).expect("the socket folder").permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
}

/// The process umask, read without a change (`Umask:` of `/proc/self/status`; Linux).
#[cfg(target_os = "linux")]
fn process_umask() -> u32 {
    let status = std::fs::read_to_string("/proc/self/status").expect("status");
    let line = status.lines().find_map(|l| l.strip_prefix("Umask:")).expect("Umask line");
    u32::from_str_radix(line.trim(), 8).expect("octal umask")
}

/// (7) The process umask on another thread, while a plugin call runs, is the umask of before the call.
#[cfg(target_os = "linux")]
#[test]
fn a_plugin_call_leaves_the_process_umask_as_it_was() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let fx = Fixture::new();
    fx.script("nap", "/bin/sleep 0.1");
    let mut set = fx.load();
    // A umask that is not `077`, so that a call that sets `077` shows. No other test of this file reads the umask.
    // SAFETY: `umask` only sets the mask of the process.
    unsafe { libc::umask(0o022) };
    let before = process_umask();
    assert_eq!(before, 0o022);
    let stop = Arc::new(AtomicBool::new(false));
    let seen = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut seen = Vec::new();
            while !stop.load(Ordering::SeqCst) {
                seen.push(process_umask());
                std::thread::sleep(Duration::from_millis(5));
            }
            seen
        })
    };
    assert_eq!(tool(&mut set, "x-twice", "nap"), Ok("ok".to_string()));
    stop.store(true, Ordering::SeqCst);
    let seen = seen.join().expect("reader");
    assert!(seen.len() >= 5, "the reader ran during the call");
    assert!(seen.iter().all(|m| *m == before), "umask seen in the call: {seen:?}, before: {before:o}");
}

/// (8) A file that a plugin makes in its `data` root is closed to the group and others by its folder, and an existing
/// root with mode 0755 has mode 0700 after a call.
#[cfg(unix)]
#[test]
fn the_data_root_is_private_by_its_mode() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fixture::new();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    std::fs::create_dir_all(fx.data_root()).expect("data root");
    std::fs::set_permissions(fx.data_root(), std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let mut set = fx.load();
    assert_eq!(tool(&mut set, "s-state", "key"), Ok("ok".to_string()));
    assert_eq!(mode(&fx.data_root()), 0o700, "an existing root gets mode 0700");
    let file = fx.data_root().join("state").join("6b6579");
    assert!(file.is_file(), "the state file");
    let mut at = file.parent().unwrap().to_path_buf();
    while at != fx.data_root().parent().unwrap() {
        assert_eq!(mode(&at) & 0o077, 0, "{} is open to the group or others", at.display());
        at.pop();
    }
}

/// The fault fixture with a start function that `body` gives. The segment `quiet` of the fixture gives no output.
/// The start function calls no import: the imports of a component are not linked yet when it runs.
fn with_start(body: &str) -> String {
    let faults = include_str!("fixtures/faults.wat");
    let module = faults.trim_end().strip_suffix(')').expect("end of module");
    format!("{module}\n  (func $boot (local $i i64) {body})\n  (start $boot)\n)\n")
}

/// A start function that runs for a few hundred ms and then ends.
const SLOW_START: &str = "(local.set $i (i64.const 600000000)) (loop $l (local.set $i (i64.sub (local.get $i) (i64.const 1))) (br_if $l (i64.ne (local.get $i) (i64.const 0))))";
const LOOP_START: &str = "(loop $spin (br $spin))";

/// How a ticker advances the epoch of a host.
#[derive(Clone, Copy)]
enum Ticks {
    /// `n` ticks, 1 ms apart, 20 ms after the call starts.
    Few(u32),
    /// As fast as it can, until the call ends.
    Flood,
}

/// One call of the hot segment `quiet` (50 ms) of a plugin with the given start function.
fn hot_call(start: &str, ticks: Ticks) -> Outcome {
    let text = "name = \"alpha\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n\n[contributes]\nsegments = [\"quiet\"]\n";
    let manifest: Manifest = toml::from_str(text).expect("manifest");
    let src = PluginSource { marketplace: "zygo".to_string(), manifest, wasm: component(&with_start(start)), digest: "digest-alpha".to_string() };
    let host = Host::new(HostOpts { log: Arc::new(MemoryLog::default()), epoch: Epoch::Manual }).expect("host").without_rights_check();
    let epoch = host.epoch();
    let mut set = host.load_set(vec![src], Box::new(Arc::new(MemoryFaults::default())));
    assert_eq!(set.lines, Vec::<String>::new());
    let c = Contribution { plugin: "alpha".to_string(), point: Point::Segment, name: "quiet".to_string() };
    let done = Arc::new(AtomicBool::new(false));
    let flag = done.clone();
    let ticker = std::thread::spawn(move || match ticks {
        Ticks::Few(n) => {
            std::thread::sleep(Duration::from_millis(20));
            for _ in 0..n {
                epoch.tick();
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        Ticks::Flood => {
            while !flag.load(Ordering::SeqCst) {
                epoch.tick();
                std::thread::yield_now();
            }
        }
    });
    let got = set.call(&c, Call::Segment { status: "{}".into(), width: 80 });
    done.store(true, Ordering::SeqCst);
    ticker.join().expect("ticker");
    got
}

/// (6) Creating the instance of a hot plugin lasts more than 50 ms (30 ticks of the epoch pass; a hot call has 10), and
/// the call still runs: the instance has its own bound of 2 s (400 ticks).
#[test]
fn instance_creation_does_not_use_the_budget_of_a_hot_call() {
    assert_eq!(hot_call(SLOW_START, Ticks::Few(30)), Outcome::Contributed(Reply::Segment(None)));
}

/// (7) A start function that loops is still stopped, by the bound of the instance.
#[test]
fn instance_creation_that_loops_still_traps() {
    assert_eq!(hot_call(LOOP_START, Ticks::Flood), Outcome::Absent(FaultKind::Deadline));
}
