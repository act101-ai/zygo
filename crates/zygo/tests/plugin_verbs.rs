//! PH-10: the CLI seams of the plugin host (plugin host design PH§6.3 rows "CLI verb", "Doctor check", "Config check";
//! PH§6.5). `zygo <verb>` runs a plugin verb, `zygo doctor` and `zygo config check` run plugin checks. A session is a
//! session directory whose `plugins.json` names a store copy that holds a test component
//! (`zygo_plugin_host::testing::component`); outside a session the plugins come from the selection of PH-7, over a
//! local git marketplace. No network, no process-environment change, no timing assertion.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use common::{scratch_home, NO_MARKETPLACE};
use tempfile::TempDir;
use zygo_core::module::order;
use zygo_core::paths::Paths;
use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;
use zygo_plugin_host::testing::component;

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// A plugin with a verb, a doctor check and a config check. The first letter of a name picks the reply:
/// - verb: `b` traps; `e` gives its first argument as stdout and as stderr, code 0; any other gives stdout `out\n`, stderr `err\n`,
///   code 3.
/// - doctor check: `s` gives ok `fine`, `i` gives warn `slow`, any other gives fail `broken`.
/// - config check: an empty table gives no error; any other gives one error, the table text.
///
/// Memory: return areas from 1024, the error list at 1632, text at 2048, the heap of `cabi_realloc` from 16384.
const WAT: &str = r#"(module
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
    (local $p i32)
    global.get $heap
    local.get 2
    i32.add
    i32.const 1
    i32.sub
    i32.const 0
    local.get 2
    i32.sub
    i32.and
    local.set $p
    local.get $p
    local.get 3
    i32.add
    global.set $heap
    local.get $p)

  (data (i32.const 2048) "out\n")
  (data (i32.const 2056) "err\n")
  (data (i32.const 2064) "fine")
  (data (i32.const 2072) "slow")
  (data (i32.const 2080) "broken")

  ;; verb-output { stdout: "out\n", stderr: "err\n", code: 3 }
  (data (i32.const 1024) "\00\08\00\00\04\00\00\00\08\08\00\00\04\00\00\00\03\00\00\00")
  ;; check-result ok("fine"), warn("slow"), fail("broken")
  (data (i32.const 1088) "\00\00\00\00\10\08\00\00\04\00\00\00")
  (data (i32.const 1104) "\01\00\00\00\18\08\00\00\04\00\00\00")
  (data (i32.const 1120) "\02\00\00\00\20\08\00\00\06\00\00\00")
  ;; list<string> of none
  (data (i32.const 1152) "\00\00\00\00\00\00\00\00")

  (func (export "zygo:host/verb@1.0.0#run") (param i32 i32 i32 i32 i32) (result i32)
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 98))
      (then unreachable))
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 101))
      (then
        ;; verb-output { stdout: args[0], stderr: args[0], code: 0 } at 1056
        (i32.store (i32.const 1056) (i32.load (local.get 2)))
        (i32.store (i32.const 1060) (i32.load (i32.add (local.get 2) (i32.const 4))))
        (i32.store (i32.const 1064) (i32.load (local.get 2)))
        (i32.store (i32.const 1068) (i32.load (i32.add (local.get 2) (i32.const 4))))
        (i32.store (i32.const 1072) (i32.const 0))
        (return (i32.const 1056))))
    (i32.const 1024))

  (func (export "zygo:host/doctor@1.0.0#check") (param i32 i32) (result i32)
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 115))
      (then (return (i32.const 1088))))
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 105))
      (then (return (i32.const 1104))))
    (i32.const 1120))

  (func (export "zygo:host/config-check@1.0.0#check") (param i32 i32 i32 i32) (result i32)
    (if (i32.eqz (local.get 3))
      (then (return (i32.const 1152))))
    (i32.store (i32.const 1632) (local.get 2))
    (i32.store (i32.const 1636) (local.get 3))
    (i32.store (i32.const 1168) (i32.const 1632))
    (i32.store (i32.const 1172) (i32.const 1))
    (i32.const 1168))
)"#;

/// The contributions of the test plugin `p`.
const CONTRIBUTES: &str =
    "[contributes]\nverbs = [\"hello\", \"echo\", \"boom\"]\ndoctor = [\"server\", \"icons\", \"custom\"]\nconfig = [\"settings\"]\n";

/// The paths of `zygo` with the scratch home `home` (`Paths::from_env` with `HOME`, `LOCALAPPDATA`, `APPDATA` and
/// `ZYGO_CONFIG` of `common::scratch_home`).
fn paths_of(home: &Path) -> Paths {
    let (cache_dir, data_dir) =
        if cfg!(windows) { (home.join("zygo").join("cache"), home.join("zygo")) } else { (home.join(".cache/zygo"), home.join(".local/share/zygo")) };
    Paths {
        config_file: home.join("config.toml"),
        sessions_dir: cache_dir.join("sessions"),
        marketplaces_dir: cache_dir.join("marketplaces"),
        plugin_store: data_dir.join("plugins"),
        approvals_file: data_dir.join("approvals.toml"),
        usage_db: data_dir.join("usage.db"),
        cache_dir,
        data_dir,
    }
}

fn write(p: &Path, bytes: impl AsRef<[u8]>) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

/// The zygo part of the plugin `name` in `dir`: `zygo/plugin.toml` with `contributes`, and the test component.
fn zygo_part(dir: &Path, name: &str, contributes: &str) {
    write(&dir.join("zygo/plugin.toml"), format!("name = \"{name}\"\nversion = \"1.0.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n\n{contributes}"));
    write(&dir.join("zygo/plugin.wasm"), component(WAT));
}

/// A session of the plugin `mk:p` in `home`: its store copy, and a session directory whose `plugins.json` holds it
/// with `config` as its `[plugin.p]` table.
fn session(home: &Path, config: &str) -> SessionDir {
    let store_dir = home.join("store/mk/p/1.0.0");
    zygo_part(&store_dir, "p", CONTRIBUTES);
    let sd = SessionDir::new(home.join("session"));
    sd.create().unwrap();
    let set = ActiveSet {
        set_id: "set1".into(),
        plugins: vec![ActivePlugin {
            name: "p".into(),
            marketplace: "mk".into(),
            version: "1.0.0".into(),
            digest: "d0123456789abcdef".into(),
            interface: 1,
            toggle: None,
            store_dir,
            config: config.into(),
        }],
        toggles: Vec::new(),
    };
    set.save(&sd).unwrap();
    sd
}

/// `zygo <args>` in the scratch home `home`, in the folder `home` (no checkout), with an empty `PATH` folder; inside
/// the session `sd` when one is given.
fn zygo(home: &Path, sd: Option<&SessionDir>, args: &[&str]) -> Output {
    zygo_cmd(home, sd, args).output().unwrap()
}

/// The command of [`zygo`], not yet run.
fn zygo_cmd(home: &Path, sd: Option<&SessionDir>, args: &[&str]) -> Command {
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    scratch_home(&mut cmd, home)
        .args(args)
        .env("PATH", &bin)
        .env("CLAUDE_CONFIG_DIR", home.join("claude"))
        .env_remove("ZYGO_SESSION")
        .env_remove("ZYGO_SESSION_DIR")
        .env_remove("ZYGO_AGENT")
        .env_remove("ZYGO_WORKSPACE")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .current_dir(home)
        .stdin(Stdio::null());
    if let Some(sd) = sd {
        cmd.env("ZYGO_SESSION_DIR", &sd.root).env("ZYGO_SESSION", "01TESTSESSION");
    }
    cmd
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// A scratch home with a user config that holds `extra` and turns the built-in marketplace off.
fn home(extra: &str) -> TempDir {
    let t = TempDir::new().unwrap();
    write(&t.path().join("config.toml"), format!("{extra}{NO_MARKETPLACE}"));
    t
}

#[test] // PH§6.3 "CLI verb": the plugin's stdout and stderr, and its exit code
fn a_plugin_verb_writes_its_stdout_and_stderr_and_exits_with_its_code() {
    let h = home("");
    let sd = session(h.path(), "");
    let o = zygo(h.path(), Some(&sd), &["hello", "a"]);
    assert_eq!((text(&o.stdout), text(&o.stderr), o.status.code()), ("out\n".into(), "err\n".into(), Some(3)));
    let o = zygo(h.path(), Some(&sd), &["echo", "first", "--save", "second"]);
    assert_eq!((text(&o.stdout), text(&o.stderr), o.status.code()), ("first".into(), "first".into(), Some(0)));
}

#[test] // PH§6.16: a verb's stdout and stderr reach the terminal with each control sequence escaped, line feeds kept
fn plugin_verb_output_escapes_control_sequences_and_keeps_line_feeds() {
    let h = home("");
    let sd = session(h.path(), "");
    let o = zygo(h.path(), Some(&sd), &["echo", "a\x1b[31mred\x07\nb\u{9b}c"]);
    let want = "a\\u{1b}[31mred\\u{07}\nb\\u{9b}c";
    assert_eq!((text(&o.stdout), text(&o.stderr), o.status.code()), (want.into(), want.into(), Some(0)));
}

#[test] // PH§6.5: a verb fault exits 1 with one line that names the plugin
fn a_verb_fault_exits_1_with_a_line_that_names_the_plugin() {
    let h = home("");
    let sd = session(h.path(), "");
    let o = zygo(h.path(), Some(&sd), &["boom"]);
    let err = text(&o.stderr);
    assert_eq!(o.status.code(), Some(1), "{err}");
    assert!(o.stdout.is_empty(), "{}", text(&o.stdout));
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(err.contains("plugin mk:p"), "{err}");
    // A verb that no plugin contributes stays the usage error of the CLI.
    let o = zygo(h.path(), Some(&sd), &["nosuchverb"]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o.stderr));
    assert!(text(&o.stderr).contains("nosuchverb"), "{}", text(&o.stderr));
}

#[test] // PH§6.3 order rule: a plugin verb at its place in `order::VERBS`, any other after the core verbs
fn help_lists_a_plugin_verb_at_its_place_in_the_verb_order() {
    // The merge: `mail` as a plugin verb (the core verb removed, as a migration does) goes to its place.
    let core: Vec<(String, String)> = order::VERBS.iter().filter(|n| **n != "mail").map(|n| (n.to_string(), format!("{n} — core"))).collect();
    let plugin = vec![("zeta".to_string(), "zeta — plugin".to_string()), ("mail".to_string(), "mail — plugin".to_string())];
    let lines = zygo::cmd::plugin_verbs::merge_verb_lines(&core, &plugin);
    let want: Vec<String> = order::VERBS
        .iter()
        .map(|n| if *n == "mail" { "mail — plugin".to_string() } else { format!("{n} — core") })
        .chain(["zeta — plugin".to_string()])
        .collect();
    assert_eq!(lines, want);

    // The binary: the verbs of the session's plugin after the core verbs, each with its plugin.
    let h = home("");
    let sd = session(h.path(), "");
    let o = zygo(h.path(), Some(&sd), &["help"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let out = text(&o.stdout);
    let lines: Vec<&str> = out.lines().collect();
    let last_core = lines.iter().position(|l| l.starts_with("lead-edit")).unwrap();
    // Inside one plugin the manifest order holds (PH§6.3).
    assert_eq!(lines[last_core + 1..], ["hello — plugin verb of mk:p", "echo — plugin verb of mk:p", "boom — plugin verb of mk:p"], "{out}");
    let o = zygo(h.path(), Some(&sd), &["help", "hello"]);
    assert_eq!(text(&o.stdout), "hello\nplugin verb of mk:p\n");
}

#[test] // PH§6.3 "Doctor check": ok, warn and fail lines at their place in `order::DOCTOR`; the rest after the core
fn doctor_check_lines_appear_at_their_place_in_the_doctor_order() {
    // The plugin lines of a place come before the core lines of that place (PH-23, `check_lines` in
    // `crates/zygo/src/cmd/doctor.rs`: the twin line of `zygo-workspace`, then the update line of `mail-twin`).
    let h = home("");
    let sd = session(h.path(), "");
    let o = zygo(h.path(), Some(&sd), &["doctor"]);
    let out = text(&o.stdout);
    assert_eq!(o.status.code(), Some(0), "{out}{}", text(&o.stderr));
    let lines: Vec<&str> = out.lines().collect();
    let at = |l: &str| lines.iter().position(|x| *x == l).unwrap_or_else(|| panic!("no line {l:?}:\n{out}"));
    assert_eq!(at("server: fine") + 1, at("server: local mode"), "{out}");
    let icons = at("icons: warn: slow");
    // The core lines of the place follow: the source of the status line settings, then the icon set line.
    assert!(lines[icons + 1].starts_with("status line settings"), "{out}");
    assert!(lines[icons + 2].starts_with("icons"), "{out}");
    assert!(icons > at("server: fine"), "{out}");
    assert_eq!(lines.last(), Some(&"custom: fail: broken"), "{out}");
}

#[test] // PH§6.3 "Config check": the plugin's errors for its `[plugin.<name>]` table
fn a_plugin_config_check_reports_errors_for_its_table() {
    let h = home("[plugin.p]\nlevel = 3\n");
    let sd = session(h.path(), "");
    let o = zygo(h.path(), Some(&sd), &["config", "check"]);
    let out = text(&o.stdout);
    assert_eq!(out, "error: plugin.p: level = 3\\n\n", "{}", text(&o.stderr));
    assert_eq!(o.status.code(), Some(zygo_core::exit::ExitCode::ConfigInvalid as i32));
    // An empty table: no error from the plugin.
    let h = home("");
    let sd = session(h.path(), "");
    let o = zygo(h.path(), Some(&sd), &["config", "check"]);
    assert_eq!((text(&o.stdout), o.status.code()), ("config ok\n".into(), Some(0)), "{}", text(&o.stderr));
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .env("GIT_CONFIG_GLOBAL", NULL)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git on PATH");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// The marketplace `mk` at `<root>/mk` with the plugins `p` (the contributions of [`CONTRIBUTES`]) and `q` (verb
/// `other`), tagged `v1.0.0`. The marketplace check wants a contribution list for each exported interface.
fn market(root: &Path) -> PathBuf {
    let m = root.join("mk");
    let entries: Vec<String> =
        ["p", "q"].iter().map(|n| format!(r#"{{"name":"{n}","source":"./plugins/{n}","description":"Demo","version":"1.0.0"}}"#)).collect();
    write(&m.join(".claude-plugin/marketplace.json"), format!(r#"{{"name":"mk","owner":{{"name":"Owner"}},"plugins":[{}]}}"#, entries.join(",")));
    let q = "[contributes]\nverbs = [\"other\"]\ndoctor = [\"q-check\"]\nconfig = [\"q-settings\"]\n";
    for (n, contributes) in [("p", CONTRIBUTES), ("q", q)] {
        let dir = m.join("plugins").join(n);
        write(&dir.join(".claude-plugin/plugin.json"), format!(r#"{{"name":"{n}","version":"1.0.0","description":"Demo plugin","license":"MIT"}}"#));
        zygo_part(&dir, n, contributes);
    }
    git(&m, &["init", "-q", "-b", "main"]);
    git(&m, &["add", "-A"]);
    git(&m, &["commit", "-q", "-m", "first"]);
    git(&m, &["tag", "v1.0.0"]);
    m
}

/// A scratch home whose config selects the marketplace `mk` (`default_on = ["p"]`), synced and approved; the marketplace
/// folder lives as long as the first value.
fn selected_home() -> (TempDir, TempDir, Paths) {
    selected_home_with(true, "")
}

/// [`selected_home`]; the plugin is approved only when `approve`; `extra` is more user config.
fn selected_home_with(approve: bool, extra: &str) -> (TempDir, TempDir, Paths) {
    let t = TempDir::new().unwrap();
    let m = market(t.path());
    let src = toml::Value::String(m.display().to_string());
    let h = home(&format!("[[marketplace]]\nname = \"mk\"\nsource = {src}\nref = \"v1.0.0\"\ndefault_on = [\"p\"]\n{extra}"));
    let paths = paths_of(h.path());
    let merged = zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }).unwrap();
    let wide = std::time::Duration::from_secs(3600);
    let opts = zygo_plugins::sync::SyncOpts { per_marketplace: wide, ..Default::default() };
    let rep = zygo_plugins::sync::sync_with(&merged, &paths, wide, &opts);
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    for p in zygo_plugins::store::state(&paths.plugin_store).plugins.iter().filter(|_| approve) {
        zygo_plugins::approve::approve_in(&paths.approvals_file, "mk", &p.entry.plugin, p.entry.digest.as_deref().unwrap()).unwrap();
    }
    (t, h, paths)
}

#[test] // PH§6.9: outside a session a verb reads the plugins of the selection (`default_on`, synced, approved)
fn a_verb_outside_a_session_reads_the_plugins_of_the_selection() {
    let (_t, h, paths) = selected_home();

    let o = zygo(h.path(), None, &["hello"]);
    assert_eq!((text(&o.stdout), text(&o.stderr), o.status.code()), ("out\n".into(), "err\n".into(), Some(3)));
    // The scratch session directory of the call is removed.
    let calls = paths.cache_dir.join("plugin-calls");
    assert_eq!(std::fs::read_dir(&calls).map(|d| d.count()).unwrap_or(0), 0, "{}", calls.display());
    // `q` is in the store and approved, but not selected: its verb is unknown.
    let o = zygo(h.path(), None, &["other"]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o.stderr));
    assert!(o.stdout.is_empty(), "{}", text(&o.stdout));
}

#[test] // PH-10, D5: outside a session the host log lines go to `plugin-calls/verbs.log`, which stays; the scratch folder goes
fn verbs_log_keeps_the_host_lines_of_a_verb_outside_a_session() {
    let (_t, h, paths) = selected_home();
    let calls = paths.cache_dir.join("plugin-calls");
    let log = calls.join("verbs.log");

    let o = zygo(h.path(), None, &["boom"]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    let kept = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(kept.contains("plugin mk:p: verb boom:"), "{}: {kept:?}", log.display());
    let names: Vec<String> = std::fs::read_dir(&calls).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names.iter().filter(|n| *n != "verbs.log" && *n != "verbs.log.lock").count(), 0, "the scratch folder must be gone: {names:?}");

    // A second run appends.
    zygo(h.path(), None, &["boom"]);
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 2 * kept.lines().count());

    // A file over 1 MiB becomes `verbs.log.1` before the first line of a run.
    std::fs::write(&log, vec![b'x'; (1 << 20) + 1]).unwrap();
    zygo(h.path(), None, &["boom"]);
    assert_eq!(std::fs::metadata(calls.join("verbs.log.1")).unwrap().len(), (1 << 20) + 1);
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), kept.lines().count());
}

/// The names under `<cache_dir>/plugin-calls/` that are not `verbs.log` or its lock.
fn leftovers(paths: &Paths) -> Vec<String> {
    let calls = paths.cache_dir.join("plugin-calls");
    let Ok(dir) = std::fs::read_dir(&calls) else { return Vec::new() };
    dir.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n != "verbs.log" && n != "verbs.log.lock").collect()
}

#[test] // `open_with`: a selected plugin that gives an empty set (not approved) leaves no scratch folder and no verb
fn scratch_session_with_an_empty_set_is_removed_and_the_verb_is_unknown() {
    let (_t, h, paths) = selected_home_with(false, "");

    let o = zygo(h.path(), None, &["hello"]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o.stderr));
    assert!(o.stdout.is_empty(), "{}", text(&o.stdout));
    assert_eq!(leftovers(&paths), Vec::<String>::new());
}

#[cfg(unix)]
#[test] // `open_with`: `set.save` fails (file size limit) -> "zygo plugins off", no scratch folder, no verb run
fn scratch_session_with_a_failed_set_save_prints_plugins_off_and_leaves_no_folder() {
    use std::os::unix::process::CommandExt;
    // The plugin's config makes `plugins.json` larger than the limit; the copy record (`manifest.json`) is smaller.
    const LIMIT: u64 = 2048;
    let (_t, h, paths) = selected_home_with(true, &format!("[plugin.p]\nnote = \"{}\"\n", "x".repeat(4096)));

    // The first run compiles the component into the cache, so that the limited run writes no compiled file.
    let o = zygo(h.path(), None, &["hello"]);
    assert_eq!(o.status.code(), Some(3), "{}", text(&o.stderr));

    let mut cmd = zygo_cmd(h.path(), None, &["hello"]);
    // SAFETY: `pre_exec` runs between fork and exec; `setrlimit` and `signal` are async-signal-safe.
    unsafe {
        cmd.pre_exec(|| {
            let lim = libc::rlimit { rlim_cur: LIMIT, rlim_max: LIMIT };
            if libc::setrlimit(libc::RLIMIT_FSIZE, &lim) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
            Ok(())
        });
    }
    let o = cmd.output().unwrap();
    let err = text(&o.stderr);
    assert!(err.contains("zygo: cannot write the plugin set:") && err.contains("zygo plugins off"), "{err}");
    assert!(o.stdout.is_empty(), "{}", text(&o.stdout));
    assert_eq!(o.status.code(), Some(2), "{err}");
    assert_eq!(leftovers(&paths), Vec::<String>::new());
}
