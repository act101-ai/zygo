//! PH-13: the shaping filter seam of the plugin host (plugin host design PH§6.3 row "Shaping filter"; PH§6.1 "Stays in
//! the core": the eligibility rules, the result marker and the store call; PH§6.5, PH-C1, PH-C2).
//!
//! Each test lays out its own store copies, `plugins.json` and usage store under a temporary home: no test reads the
//! user's folders or changes the process environment.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_core::hook::{guarded, HookInput};
use zygo_core::paths::Paths;
use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_hooks::trim::{self, TrimOpts};
use zygo_plugin_host::testing::component;

/// The common part of the test components: memory and `cabi_realloc`. Return areas at 1024, static text at 2048: a
/// short view with color codes.
const HEAD: &str = r#"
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
  (data (i32.const 2048) "\1b[31mshort\1b[0m view\0a")
"#;

/// The view of the component, after the scrub of today's shaping output (the clean step's escape removal).
const SHORT: &str = "short view\n";

/// A plugin whose filters pick their behavior by the first letter of the contribution name: `T` traps in `matches`,
/// `a` matches each command, any other name matches a command that starts with `m`. `shape` gives the text at 2048.
fn filter_wat() -> String {
    format!(
        r#"(module {HEAD}
  (func (export "zygo:host/filter@1.0.0#matches") (param i32 i32 i32 i32) (result i32)
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 84)) (then unreachable))
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 97)) (then (return (i32.const 1))))
    (if (i32.eqz (local.get 3)) (then (return (i32.const 0))))
    (i32.eq (i32.load8_u (local.get 2)) (i32.const 109)))
  (func (export "zygo:host/filter@1.0.0#shape") (param i32 i32 i32 i32 i32 i32) (result i32)
    (i32.store8 (i32.const 1024) (i32.const 1))
    (i32.store (i32.const 1028) (i32.const 2048))
    (i32.store (i32.const 1032) (i32.const 20))
    (i32.const 1024)))"#
    )
}

struct Rig {
    _t: TempDir,
    home: PathBuf,
    paths: Paths,
    dir: SessionDir,
}

/// A session `S1` with results and shaping on and the default threshold; the usage store exists, as the launch makes it.
fn rig(shape: bool) -> Rig {
    let t = tempfile::tempdir().unwrap();
    let home = t.path().to_path_buf();
    let paths = Paths {
        config_file: home.join("config.toml"),
        cache_dir: home.join("cache"),
        data_dir: home.join("data"),
        sessions_dir: home.join("cache/sessions"),
        marketplaces_dir: home.join("cache/marketplaces"),
        plugin_store: home.join("data/plugins"),
        approvals_file: home.join("data/approvals.toml"),
        usage_db: home.join("data/usage.db"),
    };
    std::fs::create_dir_all(&paths.data_dir).unwrap();
    zygo_usage::Store::open(&paths.usage_db).unwrap();
    let dir = SessionDir::new(paths.sessions_dir.join("S1"));
    dir.create().unwrap();
    SessionView { session: "S1".into(), agent: "claude-code".parse::<Agent>().unwrap(), results: true, shape, ..Default::default() }
        .save(&dir)
        .unwrap();
    Rig { _t: t, home, paths, dir }
}

/// The store copy of plugin `name` with the filters `filters`.
fn plugin(r: &Rig, name: &str, filters: &[&str]) -> ActivePlugin {
    let store = r.home.join("store").join(name);
    let zygo = store.join("zygo");
    std::fs::create_dir_all(&zygo).unwrap();
    let list: Vec<String> = filters.iter().map(|f| format!("\"{f}\"")).collect();
    std::fs::write(
        zygo.join("plugin.toml"),
        format!(
            "name = \"{name}\"\nversion = \"1.0.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n\n[contributes]\nfilters = [{}]\n",
            list.join(", ")
        ),
    )
    .unwrap();
    let wasm = component(&filter_wat());
    let mut h = DefaultHasher::new();
    wasm.hash(&mut h);
    std::fs::write(zygo.join("plugin.wasm"), &wasm).unwrap();
    ActivePlugin {
        name: name.into(),
        marketplace: "mk".into(),
        version: "1.0.0".into(),
        digest: format!("{:016x}", h.finish()),
        interface: 1,
        toggle: None,
        store_dir: store,
        config: String::new(),
    }
}

fn save(r: &Rig, plugins: Vec<ActivePlugin>) {
    ActiveSet { set_id: "set".into(), plugins, toggles: Vec::new() }.save(&r.dir).unwrap();
}

/// A Claude Code `PostToolUse` input of `tool` with `command` and the Bash output `stdout`.
fn input(tool: &str, command: &str, stdout: &str) -> Value {
    let mut v: Value = serde_json::from_str(include_str!("../../../fixtures/claude-code/hooks/PostToolUse-Bash-main.json")).unwrap();
    v["tool_name"] = json!(tool);
    v["tool_input"]["command"] = json!(command);
    v["tool_response"]["stdout"] = json!(stdout);
    v
}

/// The hook stdout of `v` through `guarded` and the seam with plugins; the exit code is 0.
fn run(r: &Rig, v: &Value) -> String {
    let b = serde_json::to_vec(v).unwrap();
    let agent = "claude-code".parse::<Agent>().unwrap();
    let (out, code) = guarded(&|b| trim::trim_in_paths(&HookInput::parse(agent, b)?, &r.dir, &r.paths, &TrimOpts::default()), &b);
    assert_eq!(code, 0);
    out
}

/// The hook stdout of `v` in a fresh session with no `plugins.json`, through `trim_in`: the bytes of today.
fn today(shape: bool, v: &Value) -> String {
    let r = rig(shape);
    let b = serde_json::to_vec(v).unwrap();
    let agent = "claude-code".parse::<Agent>().unwrap();
    let (out, code) = guarded(&|b| trim::trim_in(&HookInput::parse(agent, b)?, &r.dir, &r.paths.usage_db), &b);
    assert_eq!(code, 0);
    mask(&r, &out)
}

/// The stored result ids.
fn ids(r: &Rig) -> Vec<String> {
    std::fs::read_dir(r.dir.results())
        .map(|d| d.map(|f| f.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| zygo_results::is_id(n)).collect())
        .unwrap_or_default()
}

/// `out` with each stored id replaced by 26 `0`.
fn mask(r: &Rig, out: &str) -> String {
    ids(r).iter().fold(out.to_string(), |o, id| o.replace(id, &"0".repeat(26)))
}

fn faults(r: &Rig, plugin: &str) -> u32 {
    zygo_usage::Store::open(&r.paths.usage_db).unwrap().plugin_fault_count("S1", plugin).unwrap()
}

/// (command, shaper) of each `trims` row.
fn rows(r: &Rig) -> Vec<(Option<String>, Option<String>)> {
    let c = rusqlite::Connection::open(&r.paths.usage_db).unwrap();
    let mut q = c.prepare("SELECT command, shaper FROM trims ORDER BY rowid").unwrap();
    q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
}

/// 400 distinct plain lines, 30 bytes each: no core step changes them, and the text is over the default threshold.
fn plain() -> String {
    (0..400).map(|i| format!("compiling unit {i:05} of build\n")).collect()
}

#[test] // PH§6.3 row "Shaping filter", PH§6.1: the shorter view with the result marker; the original in the store
fn a_matching_plugin_filter_gives_the_shorter_view_with_the_marker_and_stores_the_original() {
    let r = rig(true);
    save(&r, vec![plugin(&r, "p", &["make-view"])]);
    let raw = plain();

    let out = run(&r, &input("Bash", "make all", &raw));
    let v: Value = serde_json::from_str(&out).unwrap();
    let got = v["hookSpecificOutput"]["updatedToolOutput"]["stdout"].as_str().unwrap().to_string();

    let ids = ids(&r);
    assert_eq!(ids.len(), 1, "{ids:?}");
    assert_eq!(std::fs::read(r.dir.results().join(&ids[0])).unwrap(), raw.as_bytes());
    let want = format!(
        "[zygo shaped this output: make-view. The full output ({} lines, {} bytes) is saved as result {}; read it with result_view, result_search or result_tree.]\n{SHORT}",
        raw.lines().count(),
        raw.len(),
        ids[0]
    );
    assert_eq!(got, want);
    assert!(got.len() < raw.len());
    assert_eq!(rows(&r), vec![(Some("make".into()), Some("make-view".into()))]);
    assert_eq!(faults(&r, "p"), 0);
}

#[test] // PH§6.3: `matches` false is no filter: the output is that of today
fn a_filter_that_does_not_match_leaves_the_output_unchanged() {
    let r = rig(true);
    save(&r, vec![plugin(&r, "p", &["make-view"])]);
    let v = input("Bash", "cargo build", &plain());
    assert_eq!(mask(&r, &run(&r, &v)), today(true, &v));
    assert_eq!(faults(&r, "p"), 0);
}

#[test] // PH§6.5, PH-C2: a fault is an absent filter and counts one fault
fn a_filter_fault_leaves_the_output_unchanged_and_counts_one_fault() {
    let r = rig(true);
    save(&r, vec![plugin(&r, "p", &["Trap"])]);
    let v = input("Bash", "make all", &plain());
    assert_eq!(mask(&r, &run(&r, &v)), today(true, &v));
    assert_eq!(faults(&r, "p"), 1);
}

#[test] // PH§6.1: the eligibility rules of today apply before any plugin filter; an ineligible output calls no filter
fn the_eligibility_rules_of_today_apply_before_any_plugin_filter() {
    // Shaping off, a tool other than Bash, a command that prints a file: the filter `all` matches each command and
    // the filter `Trap` faults when called; neither changes the output and no fault is counted.
    for (shape, tool, command) in [(false, "Bash", "make all"), (true, "Read", "make all"), (true, "Bash", "cat build.log")] {
        let r = rig(shape);
        save(&r, vec![plugin(&r, "p", &["all", "Trap"])]);
        let mut v = input(tool, command, &plain());
        if tool == "Read" {
            v["tool_response"] = json!({"type": "text", "file": {"filePath": "/repo/x", "content": plain()}});
        }
        assert_eq!(mask(&r, &run(&r, &v)), today(shape, &v), "{tool} {command} shape={shape}");
        assert_eq!(faults(&r, "p"), 0, "{tool} {command} shape={shape}");
    }
    // Under the threshold and with no core change, a filter view that saves less than 256 bytes is not used.
    let r = rig(true);
    save(&r, vec![plugin(&r, "p", &["all"])]);
    let v = input("Bash", "make all", "a short output of a few bytes\n");
    assert_eq!(run(&r, &v), today(true, &v));
    assert!(ids(&r).is_empty());
}

#[test] // PH-C1: with no `plugins.json` the output is the bytes of today
fn with_no_plugins_json_the_output_is_the_bytes_of_today() {
    let colored: String = (0..400).map(|i| format!("\x1b[32mline {i:05}\x1b[0m xxxxxxxx\n")).collect();
    for (command, stdout) in [("make all", plain()), ("make all", colored), ("cargo test", "test a ... ok\n".repeat(500))] {
        let r = rig(true);
        let v = input("Bash", command, &stdout);
        assert_eq!(mask(&r, &run(&r, &v)), today(true, &v), "{command}");
        let b = serde_json::to_vec(&v).unwrap();
        let agent = "claude-code".parse::<Agent>().unwrap();
        // An empty set is the same as no file.
        let e = rig(true);
        save(&e, Vec::new());
        let (out, _) = guarded(&|b| trim::trim_in_paths(&HookInput::parse(agent, b)?, &e.dir, &e.paths, &TrimOpts::default()), &b);
        assert_eq!(mask(&e, &out), today(true, &v), "{command}");
    }
}

#[test] // PH§6.3: a filter runs after the core steps of today and sees their text; its view passes today's scrub
fn a_plugin_filter_sees_the_cleaned_text_and_its_view_is_scrubbed() {
    let r = rig(true);
    save(&r, vec![plugin(&r, "p", &["make-view"])]);
    let colored: String = (0..400).map(|i| format!("\x1b[32mline {i:05}\x1b[0m xxxxxxxx\n")).collect();
    let out = run(&r, &input("Bash", "make all", &colored));
    let v: Value = serde_json::from_str(&out).unwrap();
    let got = v["hookSpecificOutput"]["updatedToolOutput"]["stdout"].as_str().unwrap();
    assert!(got.starts_with("[zygo shaped this output: color codes removed, make-view. "), "{got}");
    assert!(got.ends_with(&format!("]\n{SHORT}")), "{got:?}");
    assert!(!got.contains('\x1b'), "{got:?}");
}
