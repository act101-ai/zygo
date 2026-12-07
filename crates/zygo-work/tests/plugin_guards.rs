//! PH-14: the guard seam of the plugin host (plugin host design PH§6.3 row "Guard" and order rule, PH§6.5, PH§6.16;
//! D16, D21). The `PreToolUse` chain runs the guard contributions of the session's plugins: a guard named in
//! `order::GUARDS` at its place there, any other guard after the core guards. A fault allows. Each test uses a session
//! folder whose `plugins.json` names store copies of a test component, and explicit paths: no process-environment
//! change, no network, no timing assertion.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use zygo_config::{LoadContext, Merged};
use zygo_core::hook::{HookInput, HookOutput};
use zygo_core::paths::Paths;
use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_plugin_host::session::Session;
use zygo_plugin_host::testing::component;
use zygo_work::guards;
use zygo_work::hooks::HookCtx;
use zygo_work::log::{self, Kind, LogLine};
use zygo_work::WorkItem;

const SUB: &str = "a590dc80aeb0c1e6b";
const SESSION: &str = "S1";
const OUTPUT: &str = "zygo: do not shorten output with `| head`/`| tail`; zygo stores large results and gives you `result_search`.";
const TRAILER: &str = "Add the commit trailers `Zygo-Session: S1` and, when your brief names a unit, `Zygo-Work: <unit>`, each on its own line at the end of the message.";

/// The redaction marker, built so that this file does not hold it.
fn marker() -> String {
    format!("[{}:", "REDACTED")
}

/// The redaction guard's text (§16.1).
fn redaction() -> String {
    format!("`{}<id>]` marks a secret zygo removed; never write it into a file.", marker())
}

/// A plugin whose guards answer by the first letter of the guard name: `n` notify, `d` deny, `s` spins past the
/// deadline, `t` traps, any other allows. The text of notify and deny is the guard name, one space, the tool name.
///
/// Memory: the verdict at 1088 (tag, text pointer, text length), the text at 4096, the heap of `cabi_realloc` from
/// 16384.
const GUARD: &str = r#"
(module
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
  (func (export "zygo:host/guard@1.0.0#check")
    (param i32 i32 i32 i32 i32 i32 i32) (result i32)
    (local $c i32)
    (local $tag i32)
    (local.set $c (i32.load8_u (local.get 0)))
    (if (i32.eq (local.get $c) (i32.const 115))
      (then (loop $spin (br $spin))))
    (if (i32.eq (local.get $c) (i32.const 116))
      (then unreachable))
    (local.set $tag (i32.const 0))
    (if (i32.eq (local.get $c) (i32.const 110))
      (then (local.set $tag (i32.const 1))))
    (if (i32.eq (local.get $c) (i32.const 100))
      (then (local.set $tag (i32.const 2))))
    (memory.copy (i32.const 4096) (local.get 0) (local.get 1))
    (i32.store8 (i32.add (i32.const 4096) (local.get 1)) (i32.const 32))
    (memory.copy (i32.add (i32.const 4097) (local.get 1)) (local.get 2) (local.get 3))
    (i32.store8 (i32.const 1088) (local.get $tag))
    (i32.store (i32.const 1092) (i32.const 4096))
    (i32.store (i32.const 1096) (i32.add (i32.add (local.get 1) (local.get 3)) (i32.const 1)))
    (i32.const 1088))
)
"#;

struct Env {
    t: tempfile::TempDir,
    sd: SessionDir,
    repo: PathBuf,
    scratch: PathBuf,
    paths: Paths,
}

fn view() -> SessionView {
    SessionView {
        session: SESSION.into(),
        agent: "claude-code".parse::<Agent>().unwrap(),
        main_role: "lead".into(),
        work_units: true,
        results: true,
        compact_tool: true,
        trim_threshold_bytes: 16384,
        head_lines: 60,
        tail_lines: 20,
        ..Default::default()
    }
}

/// Under CARGO_TARGET_TMPDIR: a session `S1` (units and results on), a repository, a scratch temp root, and the user
/// paths of the plugin host (usage store, precompiled cache, data root).
fn env() -> Env {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(base).unwrap();
    let t = tempfile::tempdir_in(base).unwrap();
    let root = t.path().canonicalize().unwrap();
    let sd = SessionDir::new(root.join("sessions").join(SESSION));
    sd.create().unwrap();
    view().save(&sd).unwrap();
    let repo = root.join("repo");
    for d in [".git", "src"] {
        std::fs::create_dir_all(repo.join(d)).unwrap();
    }
    let scratch = root.join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    let paths = Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("sessions"),
        marketplaces_dir: root.join("cache/marketplaces"),
        plugin_store: root.join("data/plugins"),
        approvals_file: root.join("data/approvals.toml"),
        usage_db: root.join("data/usage.db"),
    };
    Env { t, sd, repo, scratch, paths }
}

/// A store copy of the plugin `name` with the guard contributions `guards`, as an active plugin.
fn plugin(e: &Env, name: &str, guards: &[&str], toggle: Option<&str>) -> ActivePlugin {
    let store_dir = e.t.path().join("store").join(name).join("0.1.0");
    let zygo = store_dir.join("zygo");
    std::fs::create_dir_all(&zygo).unwrap();
    let guards: Vec<String> = guards.iter().map(|g| format!("\"{g}\"")).collect();
    let toggle_line = toggle.map(|t| format!("toggle = \"{t}\"\n")).unwrap_or_default();
    let manifest = format!(
        "name = \"{name}\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n{toggle_line}\n[contributes]\nguards = [{}]\n",
        guards.join(", ")
    );
    std::fs::write(zygo.join("plugin.toml"), manifest).unwrap();
    std::fs::write(zygo.join("plugin.wasm"), component(GUARD)).unwrap();
    ActivePlugin {
        name: name.into(),
        marketplace: "act101".into(),
        version: "0.1.0".into(),
        digest: format!("digest{}", name.replace('-', "")),
        interface: 1,
        toggle: toggle.map(String::from),
        store_dir,
        config: String::new(),
    }
}

/// `plugins.json` of the session, and the usage store with its tables (the launcher's full open).
fn save_set(e: &Env, plugins: Vec<ActivePlugin>, toggles: &[&str]) {
    ActiveSet { set_id: "set".into(), plugins, toggles: toggles.iter().map(|t| t.to_string()).collect() }.save(&e.sd).unwrap();
    std::fs::create_dir_all(e.paths.usage_db.parent().unwrap()).unwrap();
    zygo_usage::Store::open(&e.paths.usage_db).unwrap();
}

/// [`save_set`] with the build of the plugin `zygo-work` after `plugins` (`scripts/build-plugins.sh`; PH-24): its
/// guard `trailers` runs in the chain, as in a launch with the default set. Its digest is the SHA-256 of its component.
fn save_with_work(e: &Env, mut plugins: Vec<ActivePlugin>, toggles: &[&str]) {
    use sha2::Digest;
    let built = std::env::var_os("ZYGO_PLUGINS_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plugins"));
    let dir = built.join("zygo-work");
    let wasm = std::fs::read(dir.join("zygo/plugin.wasm")).expect("the build of zygo-work: run scripts/build-plugins.sh");
    plugins.push(ActivePlugin {
        name: "zygo-work".into(),
        marketplace: "zygo-default-set".into(),
        version: "1.0.0".into(),
        digest: hex::encode(sha2::Sha256::digest(&wasm)),
        interface: 1,
        toggle: Some("work_units".into()),
        store_dir: dir,
        config: String::new(),
    });
    save_set(e, plugins, toggles);
}

fn merged(user: &str) -> Merged {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    std::fs::write(p.join("config.toml"), user).unwrap();
    let paths = Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    };
    zygo_config::load(&LoadContext { paths, repo: None, team: None }).unwrap()
}

fn cfg(toml: &str) -> impl Fn(&Path) -> Option<Merged> {
    let m = merged(toml);
    move |_: &Path| Some(m.clone())
}

fn no_item(_: &Path, _: &Merged) -> Option<WorkItem> {
    None
}

fn quiet(_: &str) {}

fn ctx<'a>(e: &'a Env, config: &'a dyn Fn(&Path) -> Option<Merged>) -> HookCtx<'a> {
    HookCtx {
        session_dir: &e.sd,
        session: SESSION.into(),
        usage_db: e.paths.usage_db.clone(),
        now: 1000,
        config,
        item: &no_item,
        warn: &quiet,
        temp_roots: vec![e.scratch.clone()],
    }
}

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/claude-code/hooks").join(name);
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

/// A subagent's `PreToolUse` call of `tool` with `tin` in `cwd`.
fn pre(tool: &str, tin: Value, cwd: &Path) -> Value {
    let mut v = fixture("PreToolUse-Bash-sub.json");
    v["agent_id"] = json!(SUB);
    v["agent_type"] = json!("zygo-code");
    v["tool_name"] = json!(tool);
    v["tool_input"] = tin;
    v["cwd"] = json!(cwd);
    v
}

fn bash(cmd: &str, e: &Env) -> Value {
    pre("Bash", json!({"command": cmd}), &e.repo)
}

fn read(e: &Env) -> Value {
    pre("Read", json!({"file_path": "x"}), &e.repo)
}

/// A `Write` whose content holds the redaction marker.
fn write_secret(e: &Env) -> Value {
    pre("Write", json!({"file_path": e.repo.join("src/a.rs"), "content": format!("{}k1]", marker())}), &e.repo)
}

/// The `guard` hook with the explicit user paths of the plugin host.
fn out(e: &Env, c: &HookCtx, v: &Value) -> Option<Value> {
    let input = HookInput::parse("claude-code".parse::<Agent>().unwrap(), v.to_string().as_bytes()).unwrap();
    match guards::run_in(&input, c, &e.paths).unwrap() {
        HookOutput::None => None,
        HookOutput::Json(j) => Some(j),
        HookOutput::Text(t) => panic!("text output: {t}"),
    }
}

fn deny(r: &str) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": r}})
}

fn context(t: &str) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "additionalContext": t}})
}

fn guard_lines(e: &Env) -> Vec<(String, String)> {
    std::fs::read_to_string(log::log_path(&e.sd.work(), SUB))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| match serde_json::from_str::<LogLine>(l).unwrap().kind {
            Kind::Guard { guard, level } => Some((guard, level)),
            _ => None,
        })
        .collect()
}

fn g(guard: &str, level: &str) -> (String, String) {
    (guard.into(), level.into())
}

fn session_log(e: &Env) -> Vec<String> {
    std::fs::read_to_string(e.sd.log()).unwrap_or_default().lines().map(String::from).collect()
}

fn fault_count(e: &Env, plugin: &str) -> u32 {
    zygo_usage::Store::open(&e.paths.usage_db).unwrap().plugin_fault_count(SESSION, plugin).unwrap()
}

const NOTIFY_LEVELS: &str = "[guards]\nnavigation = \"notify\"\noutput = \"notify\"\n";
const COMMIT: &str = "git commit -m x | head";

#[test] // PH§6.3 order rule: a plugin guard named in `order::GUARDS` runs at its place there; its notify text joins the core texts in chain order
fn a_listed_plugin_guard_notifies_at_its_place_in_the_order_list() {
    let e = env();
    let config = cfg(NOTIFY_LEVELS);
    let c = ctx(&e, &config);
    save_with_work(&e, vec![], &[]);
    assert_eq!(out(&e, &c, &bash(COMMIT, &e)), Some(context(&format!("{OUTPUT}\n{TRAILER}"))));
    save_with_work(&e, vec![plugin(&e, "p", &["navigation"], None)], &[]);
    // `navigation` is between `scope` and `output`: before the core output and trailers texts.
    assert_eq!(out(&e, &c, &bash(COMMIT, &e)), Some(context(&format!("navigation Bash\n{OUTPUT}\n{TRAILER}"))));
    assert_eq!(
        guard_lines(&e)[2..],
        [g("navigation", "notify"), g("output", "notify"), g("trailers", "notify")],
        "the guard lines of the second call, in chain order"
    );
}

#[test] // PH§6.3 row "Guard": a plugin deny at `enforce` refuses the call; enforce texts first, then notify texts
fn a_listed_plugin_guard_denies_at_its_policy_level() {
    let e = env();
    let config = cfg(NOTIFY_LEVELS);
    let c = ctx(&e, &config);
    // `dispositions` is `enforce` by default.
    // PH-24: with no `zygo-work` (which owns the name `dispositions` in the default set), so no `trailers` text.
    save_set(&e, vec![plugin(&e, "p", &["dispositions"], None)], &[]);
    assert_eq!(out(&e, &c, &bash(COMMIT, &e)), Some(deny(&format!("dispositions Bash\n{OUTPUT}"))));
    assert_eq!(guard_lines(&e), [g("output", "notify"), g("dispositions", "enforce")]);
}

#[test] // the level in force caps a plugin verdict: a deny at `notify` is notify text
fn a_plugin_deny_at_a_notify_level_is_notify_text() {
    let e = env();
    let config = cfg("[guards]\ndispositions = \"notify\"\n");
    let c = ctx(&e, &config);
    save_set(&e, vec![plugin(&e, "p", &["dispositions"], None)], &[]);
    assert_eq!(out(&e, &c, &read(&e)), Some(context("dispositions Read")));
}

#[test] // PH§6.3 row "Guard": an allow adds nothing; the chain gives what the core gives
fn a_plugin_allow_changes_nothing() {
    let e = env();
    let config = cfg(NOTIFY_LEVELS);
    let c = ctx(&e, &config);
    save_with_work(&e, vec![plugin(&e, "p", &["attribution", "allow-all"], None)], &[]);
    assert_eq!(out(&e, &c, &bash(COMMIT, &e)), Some(context(&format!("{OUTPUT}\n{TRAILER}"))));
    assert_eq!(out(&e, &c, &read(&e)), None);
    assert_eq!(session_log(&e), Vec::<String>::new());
}

#[test] // PH§6.3 order rule: a guard outside `order::GUARDS` runs after the core guards
fn an_unlisted_plugin_guard_runs_after_the_core_guards() {
    let e = env();
    let config = cfg(NOTIFY_LEVELS);
    let c = ctx(&e, &config);
    save_with_work(&e, vec![plugin(&e, "p", &["notice"], None)], &[]);
    assert_eq!(out(&e, &c, &bash(COMMIT, &e)), Some(context(&format!("{OUTPUT}\n{TRAILER}\nnotice Bash"))));
    assert_eq!(guard_lines(&e), [g("output", "notify"), g("trailers", "notify"), g("notice", "notify")]);
}

#[test] // an unlisted deny refuses the call, after the core enforce text; with no config the plugin guard still runs
fn an_unlisted_plugin_deny_follows_the_core_enforce_text() {
    let e = env();
    let none = |_: &Path| None;
    let c = ctx(&e, &none);
    save_set(&e, vec![plugin(&e, "p", &["deny-writes"], None)], &[]);
    assert_eq!(out(&e, &c, &write_secret(&e)), Some(deny(&format!("{}\ndeny-writes Write", redaction()))));
    assert_eq!(out(&e, &c, &read(&e)), Some(deny("deny-writes Read")));
}

#[test] // PH§6.5, D16: a guard at `enforce` that traps allows the call, with one log line and one fault for each call
fn a_plugin_guard_that_traps_allows_and_counts_one_fault() {
    let e = env();
    let config = cfg(NOTIFY_LEVELS);
    let c = ctx(&e, &config);
    save_set(&e, vec![plugin(&e, "f", &["trap-all"], None)], &[]);
    assert_eq!(out(&e, &c, &read(&e)), None);
    assert_eq!(session_log(&e), ["plugin act101:f: guard trap-all: trap; contribution absent"]);
    assert_eq!(fault_count(&e, "f"), 1);
    // A fault next to a core deny leaves the core deny as it is.
    assert_eq!(out(&e, &c, &write_secret(&e)), Some(deny(&redaction())));
    assert_eq!(fault_count(&e, "f"), 2);
}

#[test] // PH§6.5, D13: a guard at `enforce` past its 50 ms deadline allows the call, with one log line and no fault (a hot point: load, not a defect)
fn a_plugin_guard_past_its_deadline_allows_and_counts_no_fault() {
    let e = env();
    let config = cfg(NOTIFY_LEVELS);
    let c = ctx(&e, &config);
    save_set(&e, vec![plugin(&e, "f", &["spin-all"], None)], &[]);
    assert_eq!(out(&e, &c, &read(&e)), None);
    assert_eq!(session_log(&e), ["plugin act101:f: guard spin-all: deadline; contribution absent"]);
    assert_eq!(fault_count(&e, "f"), 0);
}

#[test] // PH§6.16: the guard text passes the scrub of module text (`zygo_core::esc`)
fn the_guard_text_passes_the_scrub() {
    let e = env();
    let config = cfg(NOTIFY_LEVELS);
    let c = ctx(&e, &config);
    save_set(&e, vec![plugin(&e, "p", &["notice"], None)], &[]);
    let tool = "Odd\u{1b}[31m\nline\u{202e}";
    assert_eq!(out(&e, &c, &pre(tool, json!({}), &e.repo)), Some(context("notice Odd\\u{1b}[31m\\nline\\u{202e}")));
}

#[test] // D21: a guard of a plugin whose toggle is off does not run
fn a_guard_of_a_plugin_whose_toggle_is_off_does_not_run() {
    let e = env();
    let config = cfg(NOTIFY_LEVELS);
    let c = ctx(&e, &config);
    // A key that names no module: the launch value of `plugins.json`.
    save_set(&e, vec![plugin(&e, "p", &["deny-all"], Some("loop_detection"))], &[]);
    assert_eq!(out(&e, &c, &read(&e)), None);
    save_set(&e, vec![plugin(&e, "p", &["deny-all"], Some("loop_detection"))], &["loop_detection"]);
    assert_eq!(out(&e, &c, &read(&e)), Some(deny("deny-all Read")));
    // A module key: the rule of the module toggles (config, session view, session overrides); `workspace_tool` is
    // off by default and read from the config only.
    save_set(&e, vec![plugin(&e, "m", &["deny-all"], Some("workspace_tool"))], &["workspace_tool"]);
    assert_eq!(out(&e, &c, &read(&e)), None);
    let on = cfg("[features]\nworkspace_tool = true\n");
    let c_on = ctx(&e, &on);
    assert_eq!(out(&e, &c_on, &read(&e)), Some(deny("deny-all Read")));
}

#[test] // PH-C1: with no `plugins.json` the chain is the chain of today, and no engine starts (no precompiled cache)
fn with_no_plugins_json_the_chain_is_the_chain_of_today() {
    let e = env();
    let config = cfg(NOTIFY_LEVELS);
    let c = ctx(&e, &config);
    // PH-24: `trailers` is a guard of the plugin `zygo-work`; with no plugin it does not run.
    assert_eq!(out(&e, &c, &bash(COMMIT, &e)), Some(context(OUTPUT)));
    assert_eq!(out(&e, &c, &write_secret(&e)), Some(deny(&redaction())));
    assert_eq!(out(&e, &c, &read(&e)), None);
    assert_eq!(guard_lines(&e), [g("output", "notify"), g("redaction", "enforce")]);
    assert!(!e.paths.cache_dir.exists(), "no engine started");
    assert!(!e.paths.usage_db.exists(), "no usage store opened");
    // An empty set is no plugin either.
    ActiveSet { set_id: "set".into(), plugins: vec![], toggles: vec![] }.save(&e.sd).unwrap();
    assert_eq!(out(&e, &c, &bash(COMMIT, &e)), Some(context(OUTPUT)));
    assert!(!e.paths.cache_dir.exists(), "no engine started");
}

#[test] // the produced seam: `plugin_guard_rows` gives the plugin guards in chain order, listed names first
fn plugin_guard_rows_are_in_chain_order() {
    let e = env();
    save_set(&e, vec![plugin(&e, "a", &["zeta", "lead", "navigation"], Some("loop_detection")), plugin(&e, "b", &["alpha"], None)], &[]);
    let git: zygo_plugin_host::GitBuilder = std::sync::Arc::new(|d: &Path| {
        let mut c = std::process::Command::new("git");
        c.current_dir(d);
        c
    });
    let mut s = Session::open(&e.sd, &e.paths, git);
    let rows = guards::plugin_guard_rows(&mut s);
    let names: Vec<(&str, &str, Option<&str>)> =
        rows.iter().map(|r| (r.contribution.plugin.as_str(), r.contribution.name.as_str(), r.toggle.as_deref())).collect();
    assert_eq!(
        names,
        [
            ("a", "navigation", Some("loop_detection")),
            ("a", "lead", Some("loop_detection")),
            ("a", "zeta", Some("loop_detection")),
            ("b", "alpha", None)
        ]
    );
}
