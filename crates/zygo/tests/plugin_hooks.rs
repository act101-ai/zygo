//! The hook seam of the plugin host (PH§6.3 row "Hook", PH§6.5, PH§6.16, PH-C2): `zygo hook <name>` runs the hook
//! contributions of the session's plugins after the core hook of that name. Each test runs the binary with a scratch
//! home and a session folder whose `plugins.json` names plugins built from the WAT text below.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_plugin_host::testing::component;

/// A plugin whose hook gives back its payload as its reply (`on-hook(name, event, payload)`).
const ECHO: &str = r#"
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
  (func (export "zygo:host/hook@1.0.0#on-hook")
    (param i32 i32 i32 i32 i32 i32) (result i32)
    i32.const 1088
    i32.const 1
    i32.store8
    i32.const 1092
    local.get 4
    i32.store
    i32.const 1096
    local.get 5
    i32.store
    i32.const 1088)
)
"#;

/// A plugin whose hook gives back the event it was called with as the text of `systemMessage`: the reply is the
/// static prefix `{"systemMessage":"`, the event, then `"}`, copied to one place.
const EVENT: &str = r#"
(module
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (data (i32.const 2048) "{\"systemMessage\":\"")
  (data (i32.const 2080) "\"}")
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
  (func (export "zygo:host/hook@1.0.0#on-hook")
    (param i32 i32 i32 i32 i32 i32) (result i32)
    ;; 4096: 18 bytes of prefix, the event, 2 bytes of suffix.
    (memory.copy (i32.const 4096) (i32.const 2048) (i32.const 18))
    (memory.copy (i32.const 4114) (local.get 2) (local.get 3))
    (memory.copy (i32.add (i32.const 4114) (local.get 3)) (i32.const 2080) (i32.const 2))
    i32.const 1088
    i32.const 1
    i32.store8
    i32.const 1092
    i32.const 4096
    i32.store
    i32.const 1096
    (i32.add (local.get 3) (i32.const 20))
    i32.store
    i32.const 1088)
)
"#;

/// A plugin whose hook faults. The first letter of the contribution name picks the fault: `s` spins until the
/// deadline, `g` grows the memory past 64 MiB, `t` traps.
const FAULTS: &str = r#"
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
  (func (export "zygo:host/hook@1.0.0#on-hook")
    (param i32 i32 i32 i32 i32 i32) (result i32)
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 115))
      (then (loop $spin (br $spin))))
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 103))
      (then (drop (memory.grow (i32.const 1100)))))
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 116))
      (then unreachable))
    (i32.store8 (i32.const 1024) (i32.const 0))
    (i32.const 1024))
)
"#;

/// A plugin whose hook gives back the text "\nstop": a reply that starts with a line feed is the error of the call.
const LINE_FEED: &str = r#"
(module
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (data (i32.const 2048) "\0astop")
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
  (func (export "zygo:host/hook@1.0.0#on-hook")
    (param i32 i32 i32 i32 i32 i32) (result i32)
    i32.const 1088
    i32.const 1
    i32.store8
    i32.const 1092
    i32.const 2048
    i32.store
    i32.const 1096
    i32.const 5
    i32.store
    i32.const 1088)
)
"#;

/// A plugin whose hook gives back the plain text "2 new", a line feed, "from lead": a reply of two lines.
const TWO_LINES: &str = r#"
(module
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (data (i32.const 2048) "2 new\0afrom lead")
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
  (func (export "zygo:host/hook@1.0.0#on-hook")
    (param i32 i32 i32 i32 i32 i32) (result i32)
    i32.const 1088
    i32.const 1
    i32.store8
    i32.const 1092
    i32.const 2048
    i32.store
    i32.const 1096
    i32.const 15
    i32.store
    i32.const 1088)
)
"#;

struct Rig {
    _t: tempfile::TempDir,
    home: PathBuf,
    sd: SessionDir,
}

/// The session name: the name of the session folder.
const SESSION: &str = "s";

/// The usage database of `Paths::from_env` with the scratch home `home`.
fn usage_db(home: &Path) -> PathBuf {
    if cfg!(windows) {
        home.join("zygo").join("usage.db")
    } else {
        home.join(".local/share/zygo/usage.db")
    }
}

/// The precompiled cache of `Paths::from_env` with the scratch home `home`.
fn plugin_cache(home: &Path) -> PathBuf {
    if cfg!(windows) {
        home.join("zygo").join("cache").join("plugins")
    } else {
        home.join(".cache/zygo/plugins")
    }
}

/// A scratch home with a session folder and its view, and a usage store with its tables (the launcher's full open).
fn rig() -> Rig {
    let t = tempfile::tempdir().unwrap();
    let home = t.path().canonicalize().unwrap();
    std::fs::write(home.join("config.toml"), common::NO_MARKETPLACE).unwrap();
    let sd = SessionDir::new(home.join(SESSION));
    sd.create().unwrap();
    SessionView {
        session: SESSION.into(),
        agent: "claude-code".parse::<Agent>().unwrap(),
        main_role: "lead".into(),
        role_prompt: Some("ROLE".into()),
        work_units: true,
        results: true,
        compact_tool: true,
        trim_threshold_bytes: 16384,
        head_lines: 60,
        tail_lines: 20,
        ..Default::default()
    }
    .save(&sd)
    .unwrap();
    Rig { _t: t, home, sd }
}

/// A store copy of the plugin `name` with the hook contributions `hooks`, built from `wat`, as an active plugin.
fn plugin(rig: &Rig, name: &str, hooks: &[&str], toggle: Option<&str>, wat: &str) -> ActivePlugin {
    let store_dir = rig.home.join("store").join(name).join("0.1.0");
    let zygo = store_dir.join("zygo");
    std::fs::create_dir_all(&zygo).unwrap();
    let hooks: Vec<String> = hooks.iter().map(|h| format!("\"{h}\"")).collect();
    let toggle_line = toggle.map(|t| format!("toggle = \"{t}\"\n")).unwrap_or_default();
    let manifest = format!(
        "name = \"{name}\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n{toggle_line}\n[contributes]\nhooks = [{}]\n",
        hooks.join(", ")
    );
    std::fs::write(zygo.join("plugin.toml"), manifest).unwrap();
    std::fs::write(zygo.join("plugin.wasm"), component(wat)).unwrap();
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

fn save_set(rig: &Rig, plugins: Vec<ActivePlugin>, toggles: &[&str]) {
    ActiveSet { set_id: "set".into(), plugins, toggles: toggles.iter().map(|t| t.to_string()).collect() }.save(&rig.sd).unwrap();
    // The launcher's full open makes the tables of the usage store; a hook process opens it bounded.
    let db = usage_db(&rig.home);
    std::fs::create_dir_all(db.parent().unwrap()).unwrap();
    zygo_usage::Store::open(&db).unwrap();
}

/// `zygo hook <args…>` with `stdin`, the scratch home and the session folder: exit code, stdout, stderr.
fn hook(rig: &Rig, args: &[&str], stdin: &[u8]) -> (Option<i32>, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    cmd.arg("hook").args(args);
    common::scratch_home(&mut cmd, &rig.home).env("ZYGO_SESSION_DIR", &rig.sd.root).env_remove("ZYGO_AGENT").current_dir(&rig.home);
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    common::write_stdin(child.stdin.take().unwrap(), stdin);
    let out = child.wait_with_output().unwrap();
    (out.status.code(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

fn log_lines(rig: &Rig) -> Vec<String> {
    std::fs::read_to_string(rig.sd.log()).unwrap_or_default().lines().map(String::from).collect()
}

fn fault_count(rig: &Rig, plugin: &str) -> u32 {
    zygo_usage::Store::open(&usage_db(&rig.home)).unwrap().plugin_fault_count(SESSION, plugin).unwrap()
}

fn json_of(out: &str) -> Value {
    serde_json::from_str(out).unwrap_or_else(|e| panic!("{e}: {out:?}"))
}

/// The SessionStart input of the pinned Claude Code fixture, with `extra` keys added.
fn session_start(extra: Value) -> Vec<u8> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/claude-code/hooks/SessionStart-main.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v.to_string().into_bytes()
}

#[test] // PH§6.3 row "Hook": the reply of a plugin hook is the hook output fields of the client contract, nothing else
fn a_plugin_hook_on_an_event_returns_the_hook_output_fields_of_the_client_contract() {
    let rig = rig();
    save_set(&rig, vec![plugin(&rig, "echo", &["stop-rule"], None, ECHO)], &[]);
    let input = json!({
        "hook_event_name": "Stop",
        "session_id": "abc",
        "decision": "block",
        "reason": "the rule holds",
        "hookSpecificOutput": {"hookEventName": "Stop", "additionalContext": "ctx"},
        "not_a_field": "dropped",
    });
    let (code, out, err) = hook(&rig, &["stop-rule"], input.to_string().as_bytes());
    assert_eq!((code, err.as_str()), (Some(0), ""));
    let want = json!({
        "decision": "block",
        "reason": "the rule holds",
        "hookSpecificOutput": {"hookEventName": "Stop", "additionalContext": "ctx"},
    });
    assert_eq!(json_of(&out), want);
    assert_eq!(log_lines(&rig), Vec::<String>::new());
}

#[test] // PH§6.3: the event of the call is the client's `hook_event_name`; with none (OpenCode), the `--event` value
fn the_event_of_the_call_is_the_hook_event_name_or_the_event_flag() {
    let rig = rig();
    save_set(&rig, vec![plugin(&rig, "ev", &["event-rule"], None, EVENT)], &[]);
    let (code, out, _) = hook(&rig, &["event-rule"], br#"{"hook_event_name":"PostToolUse"}"#);
    assert_eq!((code, json_of(&out)), (Some(0), json!({"systemMessage": "PostToolUse"})));
    let (code, out, _) = hook(&rig, &["event-rule", "--agent", "opencode", "--event", "PreToolUse"], br#"{"input":{},"output":{}}"#);
    assert_eq!((code, json_of(&out)), (Some(0), json!({"systemMessage": "PreToolUse"})));
}

#[test] // PH§6.3 order rule: core contributions first; one output with the core text first
fn a_core_hook_and_a_plugin_hook_of_one_name_both_run_core_first() {
    let rig = rig();
    let extra = json!({
        "hookSpecificOutput": {"hookEventName": "SessionStart", "additionalContext": "PLUGIN TEXT"},
        "systemMessage": "from the plugin",
    });
    let stdin = session_start(extra);

    // The core hook alone, with no plugins.json.
    let (code, core, err) = hook(&rig, &["session-start"], &stdin);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    let core = json_of(&core);
    let core_text = core["hookSpecificOutput"]["additionalContext"].as_str().unwrap().to_string();
    assert!(!core_text.is_empty());

    save_set(&rig, vec![plugin(&rig, "echo", &["session-start"], None, ECHO)], &[]);
    let (code, out, err) = hook(&rig, &["session-start"], &stdin);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    let out = json_of(&out);
    assert_eq!(out["hookSpecificOutput"]["hookEventName"], "SessionStart");
    assert_eq!(out["hookSpecificOutput"]["additionalContext"], json!(format!("{core_text}\nPLUGIN TEXT")));
    assert_eq!(out["systemMessage"], "from the plugin");
}

/// One plugin `f` whose one hook `name` faults; one call; the result, the log and the fault count.
fn one_fault(name: &str) -> (Option<i32>, String, String, Vec<String>, u32) {
    let rig = rig();
    save_set(&rig, vec![plugin(&rig, "f", &[name], None, FAULTS)], &[]);
    let (code, out, err) = hook(&rig, &[name], br#"{"hook_event_name":"Stop"}"#);
    (code, out, err, log_lines(&rig), fault_count(&rig, "f"))
}

#[test] // PH§6.5, PH-C2: a trap is an absent contribution: no output, exit 0, one log line, one fault
fn a_trap_gives_no_output_and_exit_0_with_one_log_line_and_one_fault() {
    let (code, out, err, log, faults) = one_fault("trap");
    assert_eq!((code, out.as_str(), err.as_str()), (Some(0), "", ""));
    assert_eq!(log, ["plugin act101:f: hook trap: trap; contribution absent"]);
    assert_eq!(faults, 1);
}

#[test] // PH§6.5, D13: a hook past its 2 s deadline is an absent contribution
fn a_deadline_miss_gives_no_output_and_exit_0_with_one_log_line_and_one_fault() {
    let (code, out, err, log, faults) = one_fault("spin");
    assert_eq!((code, out.as_str(), err.as_str()), (Some(0), "", ""));
    assert_eq!(log, ["plugin act101:f: hook spin: deadline; contribution absent"]);
    assert_eq!(faults, 1);
}

#[test] // PH§6.5, D13: a hook past 64 MiB is an absent contribution
fn a_memory_fault_gives_no_output_and_exit_0_with_one_log_line_and_one_fault() {
    let (code, out, err, log, faults) = one_fault("grow");
    assert_eq!((code, out.as_str(), err.as_str()), (Some(0), "", ""));
    assert_eq!(log, ["plugin act101:f: hook grow: memory; contribution absent"]);
    assert_eq!(faults, 1);
}

#[test] // PH§6.5: a faulting plugin hook does not take the core output of its name away
fn a_faulting_plugin_hook_keeps_the_core_output() {
    let rig = rig();
    let stdin = session_start(json!({}));
    let (_, core, _) = hook(&rig, &["session-start"], &stdin);
    save_set(&rig, vec![plugin(&rig, "f", &["session-start"], None, FAULTS)], &[]);
    // `s` of `session-start` picks the spin: the call misses its deadline.
    let (code, out, err) = hook(&rig, &["session-start"], &stdin);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert_eq!(json_of(&out), json_of(&core));
    assert_eq!(fault_count(&rig, "f"), 1);
}

#[test] // PH§6.16, D6: plugin hook text passes the scrub of module text with lines (`zygo_core::esc_lines`)
fn the_hook_text_passes_the_same_scrub_as_module_text() {
    let rig = rig();
    save_set(&rig, vec![plugin(&rig, "echo", &["stop-rule"], None, ECHO)], &[]);
    let forged = "ok\u{1b}[2K\nzygo: forged\u{202e}";
    let input = json!({
        "hook_event_name": "Stop",
        "reason": forged,
        "hookSpecificOutput": {"hookEventName": "Stop", "additionalContext": forged},
    });
    let (code, out, _) = hook(&rig, &["stop-rule"], input.to_string().as_bytes());
    assert_eq!(code, Some(0));
    let out = json_of(&out);
    let want = zygo_core::esc_lines(forged);
    assert_eq!(want, "ok\\u{1b}[2K\nzygo: forged\\u{202e}");
    assert_eq!(out["reason"], json!(want));
    assert_eq!(out["hookSpecificOutput"]["additionalContext"], json!(want));
}

#[test] // D6: a two-line text keeps its two lines and an ESC in it stays escaped
fn multi_line_hook_text_keeps_its_lines_and_escapes_other_controls() {
    let rig = rig();
    save_set(&rig, vec![plugin(&rig, "echo", &["stop-rule"], None, ECHO)], &[]);
    let input = json!({
        "hook_event_name": "Stop",
        "hookSpecificOutput": {"hookEventName": "Stop", "additionalContext": "one\u{1b}[2K\ntwo\tx\r"},
    });
    let (code, out, _) = hook(&rig, &["stop-rule"], input.to_string().as_bytes());
    assert_eq!(code, Some(0));
    let text = json_of(&out)["hookSpecificOutput"]["additionalContext"].as_str().unwrap().to_string();
    assert_eq!(text, "one\\u{1b}[2K\ntwo\tx\\r");
    assert_eq!(text.lines().count(), 2);
}

#[test] // D21: a plugin whose toggle is off gives no contribution; with the toggle on it runs
fn a_hook_of_a_plugin_whose_toggle_is_off_does_not_run() {
    let rig = rig();
    let input = br#"{"hook_event_name":"Stop","systemMessage":"ran"}"#;
    save_set(&rig, vec![plugin(&rig, "echo", &["stop-rule"], Some("workspace_tool"), ECHO)], &[]);
    let (code, out, err) = hook(&rig, &["stop-rule"], input);
    assert_eq!((code, out.as_str()), (Some(0), ""));
    assert_eq!(err, "zygo hook: unknown hook `stop-rule`\n");
    save_set(&rig, vec![plugin(&rig, "echo", &["stop-rule"], Some("workspace_tool"), ECHO)], &["workspace_tool"]);
    let (code, out, _) = hook(&rig, &["stop-rule"], input);
    assert_eq!((code, json_of(&out)), (Some(0), json!({"systemMessage": "ran"})));
}

#[test] // PH-C1: a session with no plugins.json runs only the core hooks, as before, and starts no plugin engine
fn a_session_with_no_plugins_json_behaves_as_today() {
    let rig = rig();
    let (code, out, err) = hook(&rig, &["stop-rule"], br#"{"hook_event_name":"Stop"}"#);
    assert_eq!((code, out.as_str(), err.as_str()), (Some(0), "", "zygo hook: unknown hook `stop-rule`\n"));
    let stdin = session_start(json!({"systemMessage": "not a plugin"}));
    let (code, out, err) = hook(&rig, &["session-start"], &stdin);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    let out = json_of(&out);
    assert!(out.get("systemMessage").is_none(), "{out}");
    assert!(!out["hookSpecificOutput"]["additionalContext"].as_str().unwrap().is_empty());
    assert!(!plugin_cache(&rig.home).exists(), "a plugin engine ran");
    assert_eq!(log_lines(&rig), Vec::<String>::new());
}

const REFUSED: &str = "plugin act101:echo: hook workspace is only for the first-party plugin zygo-workspace; refused";

#[test] // D64: only the first-party zygo-workspace supplies the hook `workspace`; another plugin's reply adds no key
fn workspace_hook_of_a_plugin_that_is_not_zygo_workspace_gives_no_key_and_one_refusal_line() {
    let rig = rig();
    save_set(&rig, vec![plugin(&rig, "echo", &["workspace"], None, ECHO)], &[]);
    let (code, out, err) = hook(&rig, &["workspace", "--event", "stop"], br#"{"systemMessage":"leak","decision":"block"}"#);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert!(!out.contains("leak") && !out.contains("block"), "{out:?}");
    assert_eq!(log_lines(&rig).iter().filter(|l| l.as_str() == REFUSED).count(), 1, "{:?}", log_lines(&rig));
}

#[test] // D64: a reply that starts with a line feed, from a plugin that is not zygo-workspace, does not stop the call
fn workspace_hook_reply_with_a_line_feed_of_another_plugin_does_not_stop_the_call() {
    let rig = rig();
    save_set(&rig, vec![plugin(&rig, "echo", &["workspace"], None, LINE_FEED)], &[]);
    let (code, out, err) = hook(&rig, &["workspace", "--event", "stop"], b"{}");
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert!(!out.contains("stop"), "{out:?}");
    assert_eq!(log_lines(&rig).iter().filter(|l| l.as_str() == REFUSED).count(), 1, "{:?}", log_lines(&rig));
}

#[test] // E2 review M1: the plain text of the `message` event is one line (the OpenCode plugin reads the first line only)
fn workspace_hook_message_plain_text_is_one_line_with_the_line_feed_escaped() {
    let rig = rig();
    let mut ws = plugin(&rig, "zygo-workspace", &["workspace"], None, TWO_LINES);
    ws.marketplace = zygo_plugin_host::first_party::TEST_MARKETPLACE.into();
    save_set(&rig, vec![ws], &[]);
    let (code, out, err) = hook(&rig, &["workspace", "--event", "message"], b"{}");
    assert_eq!((code, err.as_str()), (Some(0), ""), "{:?}", log_lines(&rig));
    assert_eq!(out.trim_end_matches('\n').lines().count(), 1, "{out:?}");
    assert!(out.contains("2 new") && out.contains("from lead"), "{out:?}");
}
