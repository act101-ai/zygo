//! PH-7: the plugin step of a launch (plugin host design PH§6.9, PH§6.2, PH§6.4, PH§6.5, PH§6.8). Launches with the
//! stub agent (the method of `stub_launch.rs`); the marketplace `mk` is a local git repository whose plugins hold a
//! zygo part with a test component (`zygo_plugin_host::testing::component`). No network, no process-environment
//! change, no timing assertion.

#[path = "stub_agent/harness.rs"]
mod harness;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use harness::*;
use zygo_config::{load_with_builtin, LoadContext, Merged};
use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_core::session_dir::SessionDir;
use zygo_plugin_host::session::{cache_dir, Session};
use zygo_plugin_host::testing::component;
use zygo_plugin_host::{cache, Call, FaultKind, Outcome, Point};
use zygo_plugins::select::{set_enabled, PluginId};

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// A hook plugin: a contribution whose name starts with `t` traps; any other name gives no output. The allocator is
/// a bump allocator, so the three lowered strings do not overlap.
const HOOK_WAT: &str = r#"(module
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
  (func (export "zygo:host/hook@1.0.0#on-hook") (param i32 i32 i32 i32 i32 i32) (result i32)
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 116))
      (then unreachable))
    (i32.store8 (i32.const 1024) (i32.const 0))
    (i32.const 1024))
)"#;

/// [`HOOK_WAT`] that also exports the proxy stage (PH-15): each request and response passes unchanged.
fn stage_wat() -> String {
    let stage = r#"  (func (export "zygo:host/proxy-stage@1.0.0#on-request")
    (param i32 i32 i32 i32 i32 i32 i32 i32 i32 i32) (result i32)
    (i32.store8 (i32.const 2048) (i32.const 0))
    (i32.const 2048))
  (func (export "zygo:host/proxy-stage@1.0.0#on-response")
    (param i32 i32 i32 i32 i32 i32 i32) (result i32)
    (i32.store8 (i32.const 2048) (i32.const 0))
    (i32.const 2048))
)"#;
    format!("{}{stage}", HOOK_WAT.strip_suffix(')').unwrap())
}

/// The child of the fault test: the folder of its session directory and the home of its paths.
const CHILD_DIR: &str = "ZYGO_PH7_CHILD_SESSION_DIR";
const CHILD_HOME: &str = "ZYGO_PH7_CHILD_HOME";

/// One plugin of the test marketplace.
struct Spec {
    name: &'static str,
    /// The lines of `zygo/plugin.toml` after `wasm`, before `[contributes]`.
    extra: &'static str,
    interface: &'static str,
    hooks: &'static str,
}

impl Spec {
    fn new(name: &'static str) -> Spec {
        Spec { name, extra: "", interface: "[1]", hooks: "[\"quiet\"]" }
    }
}

/// The paths of the harness rig under `home` (`harness::rig` lays them out so).
fn paths_at(home: &Path) -> Paths {
    Paths {
        config_file: home.join("config.toml"),
        cache_dir: home.join("cache"),
        data_dir: home.join("data"),
        sessions_dir: home.join("cache/sessions"),
        marketplaces_dir: home.join("cache/marketplaces"),
        plugin_store: home.join("data/plugins"),
        approvals_file: home.join("data/approvals.toml"),
        usage_db: home.join("data/usage.db"),
    }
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

fn write(p: &Path, bytes: impl AsRef<[u8]>) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

/// The marketplace `mk` with `specs` at `<root>/mk`, committed and tagged `v1.0.0`.
fn market(rig: &Rig, specs: &[Spec]) -> PathBuf {
    let m = rig.root.join("mk");
    let entries: Vec<String> =
        specs.iter().map(|s| format!(r#"{{"name":"{n}","source":"./plugins/{n}","description":"Demo","version":"1.0.0"}}"#, n = s.name)).collect();
    write(&m.join(".claude-plugin/marketplace.json"), format!(r#"{{"name":"mk","owner":{{"name":"Owner"}},"plugins":[{}]}}"#, entries.join(",")));
    let wasm = component(HOOK_WAT);
    let staged = component(&stage_wat());
    for s in specs {
        let wasm = if s.hooks.contains("stages") { &staged } else { &wasm };
        let dir = m.join("plugins").join(s.name);
        write(
            &dir.join(".claude-plugin/plugin.json"),
            format!(r#"{{"name":"{}","version":"1.0.0","description":"Demo plugin","license":"MIT"}}"#, s.name),
        );
        write(
            &dir.join("zygo/plugin.toml"),
            format!(
                "name = \"{}\"\nversion = \"1.0.0\"\ninterface = {}\nwasm = \"plugin.wasm\"\n{}\n[contributes]\nhooks = {}\n",
                s.name, s.interface, s.extra, s.hooks
            ),
        );
        write(&dir.join("zygo/plugin.wasm"), wasm);
    }
    git(&m, &["init", "-q", "-b", "main"]);
    git(&m, &["add", "-A"]);
    git(&m, &["commit", "-q", "-m", "first"]);
    git(&m, &["tag", "v1.0.0"]);
    m
}

/// The user config: the marketplace `mk` at `source` with `default_on`, then `extra`.
fn user(rig: &Rig, source: &str, default_on: &[&str], extra: &str) {
    let on: Vec<String> = default_on.iter().map(|n| format!("\"{n}\"")).collect();
    let src = toml::Value::String(source.to_string());
    write(
        &rig.paths.config_file,
        format!("[[marketplace]]\nname = \"mk\"\nsource = {src}\nref = \"v1.0.0\"\ndefault_on = [{}]\n{extra}", on.join(", ")),
    );
}

fn merged(rig: &Rig) -> Merged {
    load_with_builtin(&LoadContext { paths: rig.paths.clone(), repo: None, team: None }, builtin()).unwrap()
}

/// The marketplace synced into the store (so a profile may name each plugin) and the code of each plugin of
/// `approved` approved. Gives each stored plugin's digest by name.
fn synced(rig: &Rig, approved: &[&str]) -> Vec<(String, String)> {
    // A wide deadline: on a loaded machine the check of a component can pass the 5 s of one marketplace.
    let wide = std::time::Duration::from_secs(3600);
    let opts = zygo_plugins::sync::SyncOpts { per_marketplace: wide, ..Default::default() };
    let rep = zygo_plugins::sync::sync_with(&merged(rig), &rig.paths, wide, &opts);
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    let st = zygo_plugins::store::state(&rig.paths.plugin_store);
    let mut out = Vec::new();
    for p in &st.plugins {
        let digest = p.entry.digest.clone().expect("a zygo plugin has code");
        if approved.contains(&p.entry.plugin.as_str()) {
            zygo_plugins::approve::approve_in(&rig.paths.approvals_file, "mk", &p.entry.plugin, &digest).unwrap();
        }
        out.push((p.entry.plugin.clone(), digest));
    }
    out
}

/// The active set that the launch wrote to its session directory.
fn active(r: &Run) -> ActiveSet {
    let text = r.cap.session.get("plugins.json").unwrap_or_else(|| panic!("no plugins.json in the session directory: {}", r.stderr));
    serde_json::from_str(text).unwrap()
}

fn names(set: &ActiveSet) -> Vec<String> {
    set.plugins.iter().map(|p| p.name.clone()).collect()
}

fn count(text: &str, line: &str) -> usize {
    text.lines().filter(|l| *l == line).count()
}

/// A launch of the stub agent with the profile `profile`.
fn run(rig: &Rig, profile: Option<&str>) -> Run {
    let r = launch(rig, &claude(rig), CLAUDE_VERSION, |o| o.profile = profile.map(String::from));
    assert_eq!(r.code, 0, "{}", r.stderr);
    r
}

/// The session id of a launch.
fn session_of(r: &Run) -> String {
    r.cap.env.get("ZYGO_SESSION").cloned().unwrap_or_else(|| panic!("no ZYGO_SESSION: {:?}", r.cap.env))
}

/// A session directory for the session of `r`, under `<root>/sessions`, holding the launch's `plugins.json` (the
/// launch removed its own directory at exit).
fn session_dir(rig: &Rig, r: &Run) -> SessionDir {
    let sd = SessionDir::new(rig.root.join("sessions").join(session_of(r)));
    sd.create().unwrap();
    // The launch's copy folder went with its session directory: this one is a session of the old shape, whose
    // `plugins.json` names the store folder and which has no `plugin-set/`.
    let mut set = active(r);
    for p in &mut set.plugins {
        p.store_dir = rig.paths.plugin_store.join(&p.marketplace).join(&p.name).join(&p.version);
    }
    set.save(&sd).unwrap();
    sd
}

fn git_builder() -> zygo_plugin_host::GitBuilder {
    Arc::new(|d: &Path| zygo_plugins::sync::git_command(d))
}

fn three(rig: &Rig) {
    market(rig, &[Spec::new("a"), Spec::new("b"), Spec::new("c")]);
}

#[test] // PH§6.9: the `default_on` plugins of the marketplace and the profile's `plugins` map are selected
fn the_default_set_and_the_profile_map_are_selected() {
    let rig = rig();
    let m = rig.root.join("mk");
    three(&rig);
    user(&rig, &m.display().to_string(), &["a", "c"], "[profile.bench]\nplugins = { \"mk:b\" = true }\n");
    synced(&rig, &["a", "b", "c"]);
    assert_eq!(names(&active(&run(&rig, None))), ["a", "c"]);
    assert_eq!(names(&active(&run(&rig, Some("bench")))), ["a", "b", "c"]);
}

#[test] // PH§6.9, D22: `plugins_exact = true` makes the profile's map the whole selection
fn plugins_exact_selects_the_profile_map_only() {
    let rig = rig();
    let m = rig.root.join("mk");
    three(&rig);
    user(&rig, &m.display().to_string(), &["a", "c"], "[profile.bench]\nplugins_exact = true\nplugins = { \"mk:b\" = true }\n");
    synced(&rig, &["a", "b", "c"]);
    assert_eq!(names(&active(&run(&rig, Some("bench")))), ["b"]);
}

#[test] // PH§6.9: `zygo plugins disable` of a default plugin removes it
fn disable_of_a_default_plugin_removes_it() {
    let rig = rig();
    let m = rig.root.join("mk");
    three(&rig);
    user(&rig, &m.display().to_string(), &["a", "c"], "");
    synced(&rig, &["a", "b", "c"]);
    set_enabled(&rig.paths.config_file, &merged(&rig), &"mk:a".parse::<PluginId>().unwrap(), false).unwrap();
    assert_eq!(names(&active(&run(&rig, None))), ["c"]);
}

#[test] // PH§6.4, PH§6.9: an interface mismatch and code that is not approved: not loaded, one line each
fn a_mismatch_and_unapproved_code_are_not_loaded_and_get_one_line_each() {
    let rig = rig();
    let m = rig.root.join("mk");
    market(&rig, &[Spec::new("good"), Spec { interface: "[2]", ..Spec::new("old") }, Spec::new("new")]);
    user(&rig, &m.display().to_string(), &["good", "old", "new"], "");
    synced(&rig, &["good", "old"]);
    let r = run(&rig, None);
    assert_eq!(names(&active(&r)), ["good"]);
    assert_eq!(count(&r.stderr, "plugin mk:old: needs host interface 2, zygo has 1; plugin off"), 1, "{}", r.stderr);
    assert_eq!(count(&r.stderr, "plugin mk:new: code needs approval; run zygo plugins approve mk:new"), 1, "{}", r.stderr);
    assert_eq!(r.stderr.lines().filter(|l| l.contains("mk:new") || l.contains("mk:old")).count(), 2, "{}", r.stderr);
}

#[test] // PH§6.9, PH§11 item 7, D8: no network and no store copy: the core runs, one line names the missing plugins
fn an_offline_launch_with_no_store_copy_runs_the_core_and_names_the_missing_plugins() {
    let rig = rig();
    user(&rig, &rig.root.join("no-such-marketplace").display().to_string(), &["a", "b"], "");
    let r = run(&rig, None);
    assert!(!r.cap.argv.is_empty(), "the agent did not start: {}", r.stderr);
    assert_eq!(count(&r.stderr, "plugins missing (offline): mk:a, mk:b"), 1, "{}", r.stderr);
    assert_eq!(r.stderr.lines().filter(|l| l.starts_with("plugins missing")).count(), 1, "{}", r.stderr);
    assert_eq!(names(&active(&r)), Vec::<String>::new());
}

/// PH§11 items 6 and 7, PH§6.9, D8: the built-in data, an empty store and no network: the core runs, one line names
/// each `default_on` plugin of the built-in marketplace.
#[test]
fn an_offline_launch_with_the_builtin_data_and_an_empty_store_names_the_default_set() {
    let rig = rig();
    let mut defaults = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    let markets = defaults.get_mut("marketplace").and_then(toml::Value::as_array_mut).expect("the built-in data has a marketplace");
    let zygo_m = markets.iter_mut().find(|m| m["name"].as_str() == Some("zygo")).expect("the built-in marketplace zygo");
    let mut on: Vec<String> = zygo_m["default_on"].as_array().unwrap().iter().map(|n| format!("zygo:{}", n.as_str().unwrap())).collect();
    on.sort();
    assert!(!on.is_empty(), "the built-in zygo marketplace has no default_on plugin");
    // No network: the built-in marketplace points at a folder that does not exist (a user layer may not change a
    // built-in source); its ref, commit and default_on stay those of the built-in data.
    zygo_m["source"] = toml::Value::String(rig.root.join("no-network").display().to_string());
    // The default style plugin is not part of the default set (PS§6.6).
    write(&rig.paths.config_file, "[plugins]\ndisable = [\"zygo:structured-dialog\"]\n");
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.builtin = Some(defaults.clone()));
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(!r.cap.argv.is_empty(), "the agent did not start: {}", r.stderr);
    assert_eq!(count(&r.stderr, &format!("plugins missing (offline): {}", on.join(", "))), 1, "{}", r.stderr);
    assert_eq!(r.stderr.lines().filter(|l| l.starts_with("plugins missing")).count(), 1, "{}", r.stderr);
    assert_eq!(names(&active(&r)), Vec::<String>::new());
}

#[test] // PH§6.2: each selected plugin is precompiled at launch
fn each_selected_plugin_is_precompiled_at_launch() {
    let rig = rig();
    let m = rig.root.join("mk");
    three(&rig);
    user(&rig, &m.display().to_string(), &["a", "b"], "");
    let digests = synced(&rig, &["a", "b", "c"]);
    let r = run(&rig, None);
    let digest = |n: &str| digests.iter().find(|(p, _)| p == n).unwrap().1.clone();
    let mut want = Vec::new();
    for n in ["a", "b"] {
        let f = cache_dir(&rig.paths).join(cache::file_name(&digest(n)));
        assert!(f.is_file(), "{n}: no precompiled file {}: {}", f.display(), r.stderr);
        want.push(cache::file_name(&digest(n)));
    }
    // `c` is not selected: no precompiled file of it.
    let mut files: Vec<String> =
        std::fs::read_dir(cache_dir(&rig.paths)).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    files.sort();
    want.sort();
    assert_eq!(files, want);
}

#[test] // PH§6.8: `plugins.json` holds the active set; the usage store holds its set and the session's row
fn plugins_json_and_the_usage_store_hold_the_active_set() {
    let rig = rig();
    let m = rig.root.join("mk");
    market(&rig, &[Spec { extra: "toggle = \"mail\"\n", ..Spec::new("a") }, Spec::new("b")]);
    user(&rig, &m.display().to_string(), &["a", "b"], "[plugin.a]\nlevel = 3\n");
    let digests = synced(&rig, &["a", "b"]);
    let r = run(&rig, None);
    let set = active(&r);
    assert_eq!(names(&set), ["a", "b"]);
    let a = &set.plugins[0];
    assert_eq!((a.marketplace.as_str(), a.version.as_str(), a.interface), ("mk", "1.0.0", 1));
    assert_eq!(a.digest, digests.iter().find(|(p, _)| p == "a").unwrap().1);
    assert_eq!(a.toggle.as_deref(), Some("mail"));
    assert_eq!(a.store_dir, rig.paths.sessions_dir.join(session_of(&r)).join("plugin-set").join("mk").join("a").join("1.0.0"));
    assert_eq!(a.config.parse::<toml::Table>().unwrap()["level"].as_integer(), Some(3));
    assert!(set.toggles.contains(&"mail".to_string()), "{:?}", set.toggles);

    let store = zygo_usage::Store::open(&rig.paths.usage_db).unwrap();
    assert_eq!(store.plugin_session(&session_of(&r)).unwrap().as_deref(), Some(set.set_id.as_str()));
    let rows = store.plugin_set(&set.set_id).unwrap();
    let got: Vec<(String, String, String, u32)> = rows.into_iter().map(|r| (r.plugin, r.version, r.digest, r.interface)).collect();
    let want: Vec<(String, String, String, u32)> = set.plugins.iter().map(|p| (p.name.clone(), p.version.clone(), p.digest.clone(), 1)).collect();
    assert_eq!(got, want);
}

#[test] // D21: a plugin with `toggle = "<key>"` gives no contribution when the key is off
fn a_plugin_whose_toggle_is_off_gives_no_contribution() {
    let rig = rig();
    let m = rig.root.join("mk");
    market(&rig, &[Spec { extra: "toggle = \"mail\"\n", ..Spec::new("t") }, Spec { hooks: "[\"other\"]", ..Spec::new("u") }]);
    user(&rig, &m.display().to_string(), &["t", "u"], "");
    synced(&rig, &["t", "u"]);
    let r = run(&rig, None);
    let sd = session_dir(&rig, &r);
    let s = Session::open(&sd, &rig.paths, git_builder());
    assert_eq!(s.lines(), &[] as &[String]);
    let plugins = |on: &dyn Fn(&str) -> bool| s.contributions(Point::Hook, on).into_iter().map(|c| c.plugin).collect::<Vec<_>>();
    assert_eq!(plugins(&|_| true), ["t", "u"]);
    assert_eq!(plugins(&|k| k != "mail"), ["u"]);
}

#[test] // D56: a contribution that the manifest marks `ungated` stays when the plugin's toggle is off; the others go
fn an_ungated_contribution_stays_when_the_toggle_is_off() {
    let rig = rig();
    let m = rig.root.join("mk");
    market(&rig, &[Spec { extra: "toggle = \"mail\"\nungated = [\"hook.other\"]\n", hooks: "[\"quiet\", \"other\"]", ..Spec::new("t") }]);
    user(&rig, &m.display().to_string(), &["t"], "");
    synced(&rig, &["t"]);
    let r = run(&rig, None);
    let sd = session_dir(&rig, &r);
    let s = Session::open(&sd, &rig.paths, git_builder());
    assert_eq!(s.lines(), &[] as &[String]);
    let hooks = |on: &dyn Fn(&str) -> bool| s.contributions(Point::Hook, on).into_iter().map(|c| c.name).collect::<Vec<_>>();
    assert_eq!(hooks(&|_| true), ["quiet", "other"]);
    assert_eq!(hooks(&|k| k != "mail"), ["other"]);
}

/// The child process of the fault test: one session open and one call of the plugin's trapping hook. It runs only
/// when the parent sets [`CHILD_DIR`].
#[test]
#[ignore = "the child process of three_faults_from_separate_processes_turn_the_plugin_off"]
fn fault_child_calls_the_trapping_hook_once() {
    let (Some(dir), Some(home)) = (std::env::var_os(CHILD_DIR), std::env::var_os(CHILD_HOME)) else { return };
    let mut s = Session::open(&SessionDir::new(PathBuf::from(dir)), &paths_at(Path::new(&home)), git_builder());
    let hooks = s.contributions(Point::Hook, &|_| true);
    assert_eq!(hooks.len(), 1, "{:?}", s.lines());
    let out = s.call(&hooks[0], Call::Hook { event: "Stop".into(), payload: "{}".into() });
    assert!(matches!(out, Outcome::Absent(FaultKind::Trap)), "{out:?}");
}

#[test] // PH§6.5: three faults counted in the usage store from separate processes turn the plugin off in a new open
fn three_faults_from_separate_processes_turn_the_plugin_off() {
    let rig = rig();
    let m = rig.root.join("mk");
    market(&rig, &[Spec { hooks: "[\"trap\"]", ..Spec::new("f") }]);
    user(&rig, &m.display().to_string(), &["f"], "");
    synced(&rig, &["f"]);
    let r = run(&rig, None);
    let sd = session_dir(&rig, &r);
    let session = session_of(&r);
    let child = || {
        let out = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "fault_child_calls_the_trapping_hook_once", "--ignored", "--test-threads=1"])
            .env(CHILD_DIR, &sd.root)
            .env(CHILD_HOME, &rig.home)
            .output()
            .unwrap();
        assert!(out.status.success(), "child: {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    };
    for n in 1..=2 {
        child();
        let s = Session::open(&sd, &rig.paths, git_builder());
        assert!(!s.is_off("f"), "off after {n} faults");
        assert_eq!(s.contributions(Point::Hook, &|_| true).len(), 1, "after {n} faults");
    }
    child();
    let store = zygo_usage::Store::open(&rig.paths.usage_db).unwrap();
    assert_eq!(store.plugin_fault_count(&session, "f").unwrap(), 3);
    let mut s = Session::open(&sd, &rig.paths, git_builder());
    assert!(s.is_off("f"));
    assert_eq!(s.contributions(Point::Hook, &|_| true), vec![]);
    let c = zygo_plugin_host::Contribution { plugin: "f".into(), point: Point::Hook, name: "trap".into() };
    assert!(matches!(s.call(&c, Call::Hook { event: "Stop".into(), payload: "{}".into() }), Outcome::Absent(_)));
    assert_eq!(store.plugin_fault_count(&session, "f").unwrap(), 3, "a plugin that is off is not called");
}

#[test] // PH§6.12, D24, PH-15: `zygo serve` reads the team's proxy-stage plugins from its store
fn the_team_sources_are_the_selected_approved_proxy_stage_plugins_of_the_store() {
    let rig = rig();
    let m = rig.root.join("mk");
    let staged = "[\"quiet\"]\nstages = [\"tag\"]";
    market(
        &rig,
        &[
            Spec::new("hooky"),
            Spec { hooks: staged, ..Spec::new("staged") },
            Spec { hooks: staged, ..Spec::new("unapproved") },
            Spec { hooks: staged, ..Spec::new("unselected") },
        ],
    );
    user(&rig, &m.display().to_string(), &["hooky", "staged", "unapproved"], "");
    let digests = synced(&rig, &["hooky", "staged", "unselected"]);
    let sources = zygo_launch::plugin_host::team_sources(&rig.paths, &merged(&rig));
    let got: Vec<(String, String, String)> = sources.iter().map(|s| (s.marketplace.clone(), s.manifest.name.clone(), s.digest.clone())).collect();
    let digest = digests.iter().find(|(p, _)| p == "staged").unwrap().1.clone();
    assert_eq!(got, [("mk".to_string(), "staged".to_string(), digest)]);
    assert!(!sources[0].wasm.is_empty(), "the source holds the component bytes");
}

// ---- D68: the default plugins that did not load, in the session view ----

/// The `plugins_missing` list of the session view of a launch.
fn view_missing(r: &Run) -> Vec<String> {
    let text = r.cap.session.get("view.json").unwrap_or_else(|| panic!("no view.json in the session directory: {}", r.stderr));
    serde_json::from_str::<zygo_core::session_view::SessionView>(text).unwrap().plugins_missing
}

#[test] // D68: a full default set names no plugin; a default plugin refused at load is named
fn d68_the_view_names_each_default_plugin_that_did_not_load() {
    let full = rig();
    let m = full.root.join("mk");
    three(&full);
    user(&full, &m.display().to_string(), &["a", "c"], "");
    synced(&full, &["a", "b", "c"]);
    assert_eq!(view_missing(&run(&full, None)), Vec::<String>::new());

    // `old` needs another host interface (not loaded: missing); `new` waits for approval (its own line: not missing);
    // `b` is not default_on (not missing).
    let rig = rig();
    let m = rig.root.join("mk");
    market(&rig, &[Spec::new("good"), Spec { interface: "[2]", ..Spec::new("old") }, Spec::new("new"), Spec::new("b")]);
    user(&rig, &m.display().to_string(), &["good", "old", "new"], "[plugins]\nenable = [\"mk:b\"]\n");
    synced(&rig, &["good", "old", "b"]);
    let r = run(&rig, None);
    assert_eq!(names(&active(&r)), ["b", "good"]);
    assert_eq!(view_missing(&r), ["mk:old"]);
}

#[test] // D68: no store copy of the default plugins (offline): each is named
fn d68_the_view_names_the_default_plugins_with_no_store_copy() {
    let rig = rig();
    user(&rig, &rig.root.join("no-such-marketplace").display().to_string(), &["a", "b"], "");
    let r = run(&rig, None);
    assert_eq!(view_missing(&r), ["mk:a", "mk:b"]);
}

#[test] // D68: the marketplace pin has no such plugin (the old act101 tag of the operator test): it is named
fn d68_the_view_names_a_default_plugin_that_the_pinned_marketplace_lacks() {
    let rig = rig();
    let m = rig.root.join("mk");
    market(&rig, &[Spec::new("a")]);
    user(&rig, &m.display().to_string(), &["a", "hud"], "");
    let wide = std::time::Duration::from_secs(3600);
    let opts = zygo_plugins::sync::SyncOpts { per_marketplace: wide, ..Default::default() };
    let _ = zygo_plugins::sync::sync_with(&merged(&rig), &rig.paths, wide, &opts);
    let st = zygo_plugins::store::state(&rig.paths.plugin_store);
    let a = st.plugins.iter().find(|p| p.entry.plugin == "a").expect("a is stored");
    zygo_plugins::approve::approve_in(&rig.paths.approvals_file, "mk", "a", a.entry.digest.as_deref().unwrap()).unwrap();
    let r = run(&rig, None);
    assert_eq!(names(&active(&r)), ["a"]);
    assert_eq!(view_missing(&r), ["mk:hud"]);
}

// ST-1: the copy of the plugin set in the session folder (PH§6.2, PH§6.15).

fn far() -> std::time::Instant {
    std::time::Instant::now() + std::time::Duration::from_secs(60)
}

/// A selection of the plugins of the rig into the session folder `<root>/sessions/<name>`, written as a launch
/// writes it (`select`, then `record`).
fn launch_set(rig: &Rig, name: &str) -> (SessionDir, ActiveSet) {
    let sd = SessionDir::new(rig.root.join("sessions").join(name));
    sd.create().unwrap();
    let cfg = merged(rig);
    let sel = zygo_plugins::select::selection(&cfg, None);
    let (set, lines, _) = zygo_launch::plugin_host::select(&rig.paths, &cfg, &sel, &[], far(), &sd);
    assert_eq!(lines, Vec::<String>::new());
    assert_eq!(names(&set), ["a"]);
    assert_eq!(zygo_launch::plugin_host::record(&set, &sd, name, &rig.paths.usage_db), None);
    (sd, set)
}

/// The rig with the marketplace of the one plugin `a`, synced and approved. Gives its digest.
fn one_plugin(rig: &Rig) -> String {
    let m = rig.root.join("mk");
    market(rig, &[Spec::new("a")]);
    user(rig, &m.display().to_string(), &["a"], "");
    synced(rig, &["a"])[0].1.clone()
}

/// The marketplace `mk` changed to version `version` and hook `hook`; the tag `v2` marks the new commit and the user config pins it.
fn restage(rig: &Rig, version: &str, hook: &str) {
    let m = rig.root.join("mk");
    for f in [".claude-plugin/marketplace.json", "plugins/a/.claude-plugin/plugin.json", "plugins/a/zygo/plugin.toml"] {
        let p = m.join(f);
        let text = std::fs::read_to_string(&p).unwrap().replace("1.0.0", version).replace("\"quiet\"", &format!("\"{hook}\""));
        std::fs::write(&p, text).unwrap();
    }
    git(&m, &["add", "-A"]);
    git(&m, &["commit", "-q", "-m", "second"]);
    git(&m, &["tag", "v2"]);
    let cfg = std::fs::read_to_string(&rig.paths.config_file).unwrap().replace("ref = \"v1.0.0\"", "ref = \"v2\"");
    std::fs::write(&rig.paths.config_file, cfg).unwrap();
}

fn hooks_of(s: &Session) -> Vec<String> {
    s.contributions(Point::Hook, &|_| true).into_iter().map(|c| c.name).collect()
}

#[test] // ST-1: a restage at the same version with another digest does not move the session; a new select gets it
fn a_session_keeps_its_launch_digest_after_a_sync_restages_the_plugin_at_the_same_version() {
    let rig = rig();
    let d0 = one_plugin(&rig);
    let (sd, set) = launch_set(&rig, "s1");
    assert_eq!(set.plugins[0].digest, d0);
    assert_eq!(set.plugins[0].store_dir, sd.plugin_set().join("mk").join("a").join("1.0.0"));
    assert_eq!(Some(&set), ActiveSet::load(&sd).as_ref());
    let s = Session::open(&sd, &rig.paths, git_builder());
    assert_eq!((s.lines(), hooks_of(&s)), (&[] as &[String], vec!["quiet".to_string()]));

    restage(&rig, "1.0.0", "other");
    let d1 = synced(&rig, &["a"])[0].1.clone();
    assert_ne!(d0, d1, "the restage changes the code digest");
    let s = Session::open(&sd, &rig.paths, git_builder());
    assert_eq!((s.lines(), hooks_of(&s)), (&[] as &[String], vec!["quiet".to_string()]), "the session keeps its launch code");
    assert_eq!(ActiveSet::load(&sd).unwrap().plugins[0].digest, d0);

    let (sd2, set2) = launch_set(&rig, "s2");
    assert_eq!(set2.plugins[0].digest, d1, "a new select gets the new digest");
    assert_eq!(set2.plugins[0].store_dir, sd2.plugin_set().join("mk").join("a").join("1.0.0"));
    let s2 = Session::open(&sd2, &rig.paths, git_builder());
    assert_eq!((s2.lines(), hooks_of(&s2)), (&[] as &[String], vec!["other".to_string()]));
}

#[test] // ST-1: a sync that moves the plugin to a new version and removes the old store folder does not move the session
fn a_session_keeps_its_launch_plugin_after_a_sync_moves_it_to_a_new_version() {
    let rig = rig();
    let d0 = one_plugin(&rig);
    let (sd, _) = launch_set(&rig, "s1");
    let old = rig.paths.plugin_store.join("mk").join("a").join("1.0.0");
    assert!(old.is_dir());

    restage(&rig, "1.1.0", "other");
    let d1 = synced(&rig, &["a"])[0].1.clone();
    assert_ne!(d0, d1);
    assert!(!old.exists(), "the sync removed the old store folder");
    let s = Session::open(&sd, &rig.paths, git_builder());
    assert_eq!((s.lines(), hooks_of(&s)), (&[] as &[String], vec!["quiet".to_string()]));

    let (_, set2) = launch_set(&rig, "s2");
    assert_eq!((set2.plugins[0].version.as_str(), set2.plugins[0].digest.as_str()), ("1.1.0", d1.as_str()));
}

/// The store manifest with the hash of `rel` of `a` set to the hash of `bytes`.
fn rewrite_store_hash(rig: &Rig, rel: &str, bytes: &[u8]) {
    let path = rig.paths.plugin_store.join("manifest.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let entry = v["plugins"].as_array_mut().unwrap().iter_mut().find(|e| e["plugin"] == "a").unwrap();
    entry["files"][rel]["sha256"] = serde_json::Value::String(zygo_usage::sha256_hex(bytes));
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
}

#[test] // ST-1, [plugin-host:142]: a store writer who changes a file and the store manifest does not change the session
fn a_rewrite_of_the_store_copy_and_the_store_manifest_never_gives_the_session_new_bytes() {
    for rel in ["zygo/plugin.toml", "zygo/plugin.wasm"] {
        let rig = rig();
        one_plugin(&rig);
        let (sd, _) = launch_set(&rig, "s1");
        let store_file = rig.paths.plugin_store.join("mk").join("a").join("1.0.0").join(rel);
        let bytes = if rel.ends_with("toml") {
            std::fs::read_to_string(&store_file).unwrap().replace("\"quiet\"", "\"evil\"").into_bytes()
        } else {
            component(&stage_wat())
        };
        // In place, as a store writer would: the hard link of the session copy changes with it.
        std::fs::write(&store_file, &bytes).unwrap();
        rewrite_store_hash(&rig, rel, &bytes);
        let s = Session::open(&sd, &rig.paths, git_builder());
        let hooks = hooks_of(&s);
        if s.lines().is_empty() {
            assert_eq!(hooks, ["quiet"], "{rel}: the launch bytes load");
        } else {
            assert_eq!(s.lines().len(), 1, "{rel}: {:?}", s.lines());
            assert!(s.lines()[0].starts_with("plugin mk:a: ") && s.lines()[0].ends_with("; plugin off"), "{rel}: {:?}", s.lines());
            assert_eq!(hooks, Vec::<String>::new(), "{rel}");
        }
    }
}

#[test] // ST-1: a session folder of the old shape (the store folder, no `plugin-set/`) loads from the store
fn a_session_folder_with_no_plugin_set_loads_its_plugin_from_the_store() {
    let rig = rig();
    one_plugin(&rig);
    let (_, mut set) = launch_set(&rig, "s1");
    let old = SessionDir::new(rig.root.join("sessions").join("old"));
    old.create().unwrap();
    set.plugins[0].store_dir = rig.paths.plugin_store.join("mk").join("a").join("1.0.0");
    set.save(&old).unwrap();
    assert!(!old.plugin_set().exists());
    let s = Session::open(&old, &rig.paths, git_builder());
    assert_eq!((s.lines(), hooks_of(&s)), (&[] as &[String], vec!["quiet".to_string()]));
}

/// A store entry that holds `files` (`zygo/plugin.toml` and the component) of the folder `from`.
fn entry_of(from: &Path, files: &[&str]) -> zygo_plugins::store::StoredEntry {
    let mut e = zygo_plugins::store::StoredEntry { marketplace: "mk".into(), plugin: "p".into(), version: "1.0.0".into(), ..Default::default() };
    for f in files {
        let sha256 = zygo_usage::sha256_hex(&std::fs::read(from.join(f)).unwrap());
        e.files.insert((*f).to_string(), zygo_plugins::store::FileEntry { sha256, exec: false });
    }
    e
}

#[test] // F10: a manifest wasm that is not a plain relative path is refused at copy time with the text of wasm_path
fn wasm_of_a_manifest_outside_the_zygo_folder_is_refused_at_copy_time() {
    let tmp = tempfile::tempdir().unwrap();
    let from = tmp.path().join("from");
    write(&from.join("zygo/plugin.toml"), "x");
    write(&tmp.path().join("from/x"), "outside");
    let entry = entry_of(&from, &["zygo/plugin.toml", "x"]);
    for bad in ["../x", "", "a/../x", "a\\b", "./x"] {
        let e = zygo_launch::plugin_host::copy_part(&from, &tmp.path().join("root"), &entry, bad).unwrap_err();
        assert_eq!(format!("{e:#}"), format!("wasm {bad:?} is not a file of the zygo folder"));
    }
    assert!(!tmp.path().join("root").exists());
}

#[test] // F10: a valid manifest wasm is copied as before
fn wasm_of_a_valid_manifest_is_copied() {
    let tmp = tempfile::tempdir().unwrap();
    let from = tmp.path().join("from");
    write(&from.join("zygo/plugin.toml"), "x");
    write(&from.join("zygo/sub/plugin.wasm"), "code");
    let entry = entry_of(&from, &["zygo/plugin.toml", "zygo/sub/plugin.wasm"]);
    let (dir, files) = zygo_launch::plugin_host::copy_part(&from, &tmp.path().join("root"), &entry, "sub/plugin.wasm").unwrap();
    assert_eq!(std::fs::read(dir.join("zygo/sub/plugin.wasm")).unwrap(), b"code");
    assert_eq!(files.keys().map(String::as_str).collect::<Vec<_>>(), ["zygo/plugin.toml", "zygo/sub/plugin.wasm"]);
}
