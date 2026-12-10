//! The hook `workspace` of the plugin (PH-23) on the build machine, with the seams of the plugin (the spawner of the
//! `zygo` children, the turn-end wake, the user config). Each test proves one dispatch rule. The core tests that
//! proved these rules through the core dispatch (`crates/zygo-hooks/tests/workspace.rs`, `mail_sync_trigger.rs`,
//! `hook_render_sites.rs` and `turn_end.rs`) are deleted (node H7); the end-to-end tests through the binary are in
//! `crates/zygo/tests/workspace_hook_plugin.rs`.
#![cfg(unix)]

mod common;

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use common::*;
use serde_json::{json, Value};
use zygo_workspace::hook::{self, DRAINING, STOPPING};
use zygo_workspace::mail::wake::Outcome;
use zygo_workspace::state::{MemberRecord, MemberState, Phase};
use zygo_workspace::zcore::Agent;

const CC: &str = "claude-code";
const OC: &str = "opencode";
const ON: &str = "[mail]\nhost = \"studio\"\n\n[mail.workspace.app]\nsync = \"zygo/mail\"\n";
const OFF: &str = "[mail]\nhost = \"studio\"\n";

fn stop_payload() -> Value {
    json!({"hook_event_name": "Stop", "stop_hook_active": false})
}

fn ups() -> Value {
    json!({"hook_event_name": "UserPromptSubmit", "prompt": "hello"})
}

fn oc() -> Value {
    oc_id("ses_A")
}

fn oc_id(id: &str) -> Value {
    json!({"sessionID": id, "cwd": "/repo"})
}

fn sub(v: Value) -> Value {
    let mut v = v;
    v["agent_id"] = json!("a1");
    v
}

fn deny(reason: &str) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": reason}})
}

fn agent_call() -> Value {
    json!({"hook_event_name": "PreToolUse", "tool_name": "Agent"})
}

fn block(reason: &str) -> Value {
    json!({"decision": "block", "reason": reason})
}

fn context(text: &str) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": text}})
}

fn edit_view(f: &Fx, edit: impl FnOnce(&mut Value)) {
    let mut v: Value = serde_json::from_slice(&std::fs::read(f.dir.join("view.json")).unwrap()).unwrap();
    edit(&mut v);
    std::fs::write(f.dir.join("view.json"), v.to_string()).unwrap();
}

fn mkfifo(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: `c` is a valid NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
}

// ---- the checks of a call, the view, the marker ----

#[test] // the core keeps the consume rule; the plugin keeps the event check, the folder check and the input check
fn the_checks_of_a_call_give_their_errors() {
    let f = fx(CC, false);
    assert_eq!(format!("{:#}", run(&f, "frob", json!({}), false).unwrap_err()), "workspace: unknown event \"frob\"");
    let e = run_bytes(&f, "stop", b"{}", Some(OsString::from("s")), false).unwrap_err();
    assert_eq!(format!("{e:#}"), "ZYGO_SESSION_DIR is not an absolute path: s");
    assert_eq!(format!("{:#}", run(&f, "stop", json!([]), false).unwrap_err()), "hook input is not a JSON object");
    assert!(run_bytes(&f, "stop", b"{", Some(OsString::from(&f.dir)), false).is_err());
    // No or an empty session folder variable: nothing.
    assert_eq!(run_bytes(&f, "stop", b"{}", None, false).unwrap(), None);
    assert_eq!(run_bytes(&f, "stop", b"{}", Some(OsString::new()), false).unwrap(), None);
    assert!(!f.sd().activity_json().exists() && !f.sd().log().exists());
    // The reply form of the core: an error is one text after a line feed.
    assert_eq!(hook::reply(Err(anyhow::anyhow!("x"))), Some("\nx".to_string()));
    assert_eq!(hook::reply(Ok(None)), None);
}

#[test] // D2: a session folder that is a link or not a folder is refused, and nothing is written
fn a_session_folder_that_is_a_link_or_a_file_is_refused() {
    let f = fx(CC, false);
    let t = f.t.path();
    std::os::unix::fs::symlink(&f.dir, t.join("link")).unwrap();
    std::fs::write(t.join("file"), "").unwrap();
    let e = run_bytes(&f, "stop", b"{}", Some(t.join("link").into_os_string()), false).unwrap_err();
    assert_eq!(format!("{e:#}"), format!("{}: session folder is a link", t.join("link").display()));
    let e = run_bytes(&f, "stop", b"{}", Some(t.join("file").into_os_string()), false).unwrap_err();
    assert_eq!(format!("{e:#}"), format!("{}: session folder is not a folder", t.join("file").display()));
    assert!(!f.sd().activity_json().exists() && slog(&f).is_empty());
}

#[test] // AU84, D6: a view or marker that fails its check writes one line for `prompt`, `session` and `session-end` only
fn view_and_marker_lines_come_once_per_loud_event() {
    let quiet = [
        ("pre-tool", json!({"tool_name": "Bash"})),
        ("tool-end", json!({})),
        ("stop", stop_payload()),
        ("subagent-start", json!({"agent_id": "a1", "agent_type": "x"})),
        ("subagent-stop", json!({"agent_id": "a1"})),
    ];
    let loud = [("prompt", ups()), ("session", oc()), ("session-end", json!({"hook_event_name": "SessionEnd"}))];
    for bad in ["not json", "empty", "pane int", "ws id null", "fifo", "link", "ws id", "pane key"] {
        let f = fx(CC, false);
        let view = f.dir.join("view.json");
        let shown = view.display().to_string();
        match bad {
            "not json" => std::fs::write(&view, "{").unwrap(),
            "empty" => std::fs::write(&view, "").unwrap(),
            "pane int" => edit_view(&f, |v| v["workspace"]["member"]["pane"] = json!(5)),
            "ws id null" => edit_view(&f, |v| v["workspace"]["member"]["ws_id"] = Value::Null),
            "ws id" => edit_view(&f, |v| v["workspace"]["member"]["ws_id"] = json!("../x")),
            "pane key" => edit_view(&f, |v| v["workspace"]["member"]["pane"] = json!("k$(x)")),
            "fifo" => {
                std::fs::remove_file(&view).unwrap();
                mkfifo(&view);
            }
            _ => {
                std::fs::rename(&view, f.t.path().join("v.json")).unwrap();
                std::os::unix::fs::symlink(f.t.path().join("v.json"), &view).unwrap();
            }
        }
        // The pane key goes to `errors.log`, every other line to the session log.
        let lines = |f: &Fx| if bad == "pane key" { error_lines(f) } else { slog(f) };
        for (ev, v) in &quiet {
            assert_eq!(run_ok(&f, ev, v.clone()), None, "{bad} {ev}");
        }
        assert!(lines(&f).is_empty(), "{bad}: {:?}", lines(&f));
        for (n, (ev, v)) in loud.iter().enumerate() {
            assert_eq!(run_ok(&f, ev, v.clone()), None, "{bad} {ev}");
            let got = lines(&f);
            assert_eq!(got.len(), n + 1, "{bad} {ev}: {got:?}");
            let head = format!("workspace hook {ev}: ");
            let l = &got[n];
            let ok = match bad {
                "not json" => *l == format!("{head}{shown}: EOF while parsing an object at line 1 column 1"),
                "empty" => *l == format!("{head}{shown}: EOF while parsing a value at line 1 column 0"),
                "pane int" => l.starts_with(&format!("{head}{shown}: invalid type: integer `5`, expected a string at line 1 column ")),
                "ws id null" => l.starts_with(&format!("{head}{shown}: invalid type: null, expected a string at line 1 column ")),
                "fifo" => *l == format!("{head}{shown}: is not a regular file; not read"),
                "link" => *l == format!("{head}{shown}: is a link; not read"),
                "ws id" => *l == format!("{head}invalid workspace id \"../x\" in the session view"),
                _ => *l == format!("{head}invalid pane key \"k$(x)\" in the session view"),
            };
            assert!(ok, "{bad} {ev}: {l}");
        }
        assert!(!f.sd().activity_json().exists(), "{bad}");
    }
}

#[test] // AU56, D14: a missed `activity.lock` loses the change, writes one session-log line and changes no decision
fn a_missed_activity_lock_writes_one_line_and_changes_nothing() {
    let f = fx(CC, false);
    set_act(&f, true, 2);
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let sd = f.sd();
    let holder = std::thread::spawn(move || {
        zygo_workspace::activity::update(&sd, S5, &mut |_| {
            let _ = ready_tx.send(());
            let _ = wait.recv();
        })
        .unwrap();
    });
    ready_rx.recv_timeout(S5).expect("activity.lock not taken");
    let mut lines = Vec::new();
    for (ev, payload) in [("stop", stop_payload()), ("pre-tool", json!({"tool_name": "Bash"})), ("prompt", ups())] {
        assert_eq!(run_ok(&f, ev, payload), None, "{ev}");
        lines.push(format!("workspace hook {ev}: {}: lock not taken within 1000 ms", f.sd().activity_lock().display()));
        assert_eq!(slog(&f), lines, "{ev}");
    }
    drop(release);
    holder.join().unwrap();
    assert_eq!(bt(&f), (true, 2));
}

// ---- busy state and tool count ----

#[test] // W§9.1 table, AU43, AU57, D4, D5
fn claude_code_events_change_busy_and_the_tool_count() {
    let f = fx(CC, false);
    for (ev, v, n) in [
        ("pre-tool", json!({"tool_name": "Bash"}), 1),
        ("pre-tool", json!({"tool_name": "Read"}), 2),
        ("tool-end", json!({"tool_name": "Bash"}), 1),
        ("tool-end", json!({"tool_name": "Read"}), 0),
        ("tool-end", json!({"tool_name": "Read"}), 0), // never below 0
    ] {
        assert_eq!(run_ok(&f, ev, v), None);
        assert_eq!(bt(&f), (false, n), "{ev}");
    }
    set_act(&f, true, 2);
    assert_eq!(run_ok(&f, "stop", stop_payload()), None);
    assert_eq!(bt(&f), (false, 0));
    set_act(&f, true, 2);
    run_ok(&f, "stop", json!({"hook_event_name": "StopFailure"}));
    assert_eq!(bt(&f), (false, 0));
    set_act(&f, true, 3);
    assert_eq!(run_ok(&f, "session-end", json!({"hook_event_name": "SessionEnd", "reason": "other"})), None);
    assert_eq!(bt(&f), (true, 0)); // SessionEnd leaves busy
    set_act(&f, true, 1);
    for (ev, v) in [
        ("pre-tool", sub(json!({"tool_name": "Bash"}))),
        ("tool-end", sub(json!({}))),
        ("stop", sub(stop_payload())),
        ("session-end", sub(json!({"hook_event_name": "SessionEnd"}))),
    ] {
        assert_eq!(run_ok(&f, ev, v), None, "{ev}");
        assert_eq!(bt(&f), (true, 1), "{ev}"); // not the main loop
    }
    run_ok(&f, "subagent-start", json!({"agent_id": "a1", "agent_type": "claude"}));
    assert_eq!(act(&f).running.keys().collect::<Vec<_>>(), ["a1"]);
    run_ok(&f, "subagent-stop", json!({"agent_id": "never-started"}));
    assert_eq!(act(&f).running.len(), 1);
    run_ok(&f, "subagent-stop", json!({"agent_id": "a1"}));
    assert!(act(&f).running.is_empty());
    assert_eq!(bt(&f), (true, 1));
}

#[test] // W§18 #86, AU27, AU104, D5
fn opencode_turn_signals() {
    let f = fx(OC, false);
    assert_eq!(run_ok(&f, "prompt", oc()), None);
    assert_eq!(bt(&f), (true, 0));
    set_act(&f, true, 2);
    run_ok(&f, "prompt", oc());
    assert_eq!(bt(&f), (true, 0));
    assert_eq!(run_ok(&f, "stop", oc()), None);
    assert_eq!(bt(&f), (false, 0));
    set_act(&f, true, 2);
    assert_eq!(run_ok(&f, "session", oc()), None);
    assert_eq!(bt(&f), (true, 2)); // an open turn stays busy until its stop
    assert_eq!(run_ok(&f, "session", json!({"cwd": "/repo"})), None);
    assert_eq!(bt(&f), (true, 2));
    assert!(!f.paths.workspaces_dir().join(ID).exists()); // no state: no record write, no folder made
    set_act(&f, false, 0);
    assert_eq!(run_ok(&f, "pre-tool", json!({"sessionID": "ses_A", "tool_name": "Agent", "cwd": "/repo"})), None);
    assert_eq!(bt(&f), (false, 1));
    run_ok(&f, "tool-end", oc());
    assert_eq!(bt(&f), (false, 0));
}

#[test] // W§9.1 `UserPromptSubmit`, W§9.2, AU83, AU86, D4
fn claude_code_prompt_sets_busy_and_blocks_while_stopping() {
    let f = fx(CC, false);
    assert_eq!(run_ok(&f, "prompt", ups()), None);
    assert_eq!(bt(&f), (true, 0));
    let store = state(&f, Phase::Stopping, MemberRecord::new(CC.parse::<Agent>().unwrap()));
    set_act(&f, false, 0);
    let op = store.op_lock().unwrap();
    assert_eq!(json_of(run_ok(&f, "prompt", ups())), block(STOPPING));
    assert_eq!(bt(&f), (false, 0)); // a blocked prompt starts no turn
    drop(op);
    assert_eq!(run_ok(&f, "prompt", ups()), None);
    assert_eq!(bt(&f), (true, 0));
    set_phase(&store, Phase::Draining);
    set_act(&f, false, 0);
    let _op = store.op_lock().unwrap();
    assert_eq!(run_ok(&f, "prompt", ups()), None);
    assert_eq!(bt(&f), (true, 0)); // draining blocks no prompt
    let o = fx(OC, false);
    let st = state(&o, Phase::Stopping, MemberRecord::new(OC.parse::<Agent>().unwrap()));
    let _op2 = st.op_lock().unwrap();
    assert_eq!(run_ok(&o, "prompt", oc()), None); // AU86: an OpenCode prompt is never blocked
    assert_eq!(bt(&o), (true, 0));
}

// ---- the `pre-tool` deny ----

#[test] // W§9.2, AU83, W§18 #44: an `Agent` call is denied only while `down` holds the lock in `draining` or `stopping`
fn agent_dispatch_is_denied_only_while_down_holds_the_lock() {
    let f = fx(CC, false);
    let store = state(&f, Phase::Draining, MemberRecord::new(CC.parse::<Agent>().unwrap()));
    let op = store.op_lock().unwrap();
    assert_eq!(json_of(run_ok(&f, "pre-tool", agent_call())), deny(DRAINING));
    assert_eq!(bt(&f), (false, 0));
    assert_eq!(json_of(run_ok(&f, "pre-tool", sub(agent_call()))), deny(DRAINING));
    assert_eq!(bt(&f), (false, 0));
    // `drain_block_dispatch = false` lets the call pass and count; a config that does not load keeps the deny.
    *f.config.borrow_mut() = config_of("[workspace]\ndrain_block_dispatch = false\n");
    assert_eq!(run_ok(&f, "pre-tool", agent_call()), None);
    assert_eq!(bt(&f), (false, 1));
    *f.config.borrow_mut() = Default::default();
    set_phase(&store, Phase::Stopping);
    assert_eq!(json_of(run_ok(&f, "pre-tool", agent_call())), deny(STOPPING));
    drop(op);
    assert_eq!(run_ok(&f, "pre-tool", agent_call()), None); // no lock held: no deny
    assert_eq!(bt(&f), (false, 2));
    set_phase(&store, Phase::Up);
    let op = store.op_lock().unwrap();
    assert_eq!(run_ok(&f, "pre-tool", agent_call()), None); // held, phase up: no deny
    assert_eq!(bt(&f), (false, 3));
    set_phase(&store, Phase::Draining);
    assert_eq!(run_ok(&f, "pre-tool", json!({"tool_name": "Bash"})), None); // only `Agent` is denied
    assert_eq!(bt(&f), (false, 4));
    drop(op);
}

#[test] // E§5.8 row `down`, W§9.2, AU86: a direct member gets no dispatch block and no prompt block
fn a_direct_member_gets_no_dispatch_or_prompt_block() {
    for (phase, reason) in [(Phase::Draining, DRAINING), (Phase::Stopping, STOPPING)] {
        let f = fx(CC, true);
        let store = state(&f, phase, direct_rec(CC));
        let _op = store.op_lock().unwrap();
        assert_eq!(run_ok(&f, "pre-tool", agent_call()), None, "{phase:?}");
        // Control: a pane member in the same phase is denied.
        let g = fx(CC, false);
        let pane = state(&g, phase, MemberRecord::new(CC.parse::<Agent>().unwrap()));
        let _pane_op = pane.op_lock().unwrap();
        assert_eq!(json_of(run_ok(&g, "pre-tool", agent_call())), deny(reason), "{phase:?}");
    }
    let f = fx(CC, true);
    let store = state(&f, Phase::Stopping, direct_rec(CC));
    let _op = store.op_lock().unwrap();
    assert_eq!(run_ok(&f, "prompt", ups()), None);
    assert_eq!(bt(&f), (true, 0));
    let g = fx(CC, false);
    let pane = state(&g, Phase::Stopping, MemberRecord::new(CC.parse::<Agent>().unwrap()));
    let _pane_op = pane.op_lock().unwrap();
    assert_eq!(json_of(run_ok(&g, "prompt", ups())), block(STOPPING));
    assert_eq!(bt(&g), (false, 0));
}

// ---- mail on `stop` and `prompt` ----

#[test] // M§7.1, AU43: a Claude Code `Stop` with mail blocks once and keeps busy; the forced continuation clears it
fn a_stop_with_mail_blocks_once_and_keeps_busy() {
    let f = fx(CC, true);
    put_new(&f, 2);
    set_act(&f, true, 2);
    assert_eq!(json_of(run_ok(&f, "stop", stop_payload())), block(L2));
    assert_eq!(bt(&f), (true, 2)); // blocking: activity.json not changed
    assert_eq!(run_ok(&f, "stop", json!({"hook_event_name": "Stop", "stop_hook_active": true})), None);
    assert_eq!(bt(&f), (false, 0));
}

#[test] // M§7.1, M§13 #4: a stop with no block clears busy
fn a_stop_with_no_block_clears_busy() {
    let f = fx(CC, true);
    set_act(&f, true, 1);
    assert_eq!(run_ok(&f, "stop", stop_payload()), None); // no mail/ at all
    assert_eq!(bt(&f), (false, 0));
    let new = put_new(&f, 0);
    set_act(&f, true, 1);
    assert_eq!(run_ok(&f, "stop", stop_payload()), None); // empty new/
    assert_eq!(bt(&f), (false, 0));
    put_new(&f, 2);
    set_act(&f, true, 1);
    assert_eq!(run_ok(&f, "stop", json!({"hook_event_name": "StopFailure"})), None);
    assert_eq!(bt(&f), (false, 0));
    set_act(&f, true, 1);
    assert_eq!(run_ok(&f, "stop", json!({"hook_event_name": "Stop"})), None); // no `stop_hook_active` key
    assert_eq!(bt(&f), (false, 0));
    set_act(&f, true, 1);
    assert_eq!(run_ok(&f, "stop", sub(stop_payload())), None);
    assert_eq!(bt(&f), (true, 1)); // not the main loop
    let o = fx(OC, true);
    put_new(&o, 2);
    set_act(&o, true, 0);
    assert_eq!(run_ok(&o, "stop", oc()), None);
    assert_eq!(bt(&o), (false, 0));
    assert_eq!(std::fs::read_dir(new).unwrap().count(), 2); // no message moved
}

#[test] // M§7.1, M§9: a pane member's stop in `draining` or `stopping` is no block; a direct member's is, in each phase
fn a_stop_blocks_a_direct_member_in_each_phase_and_a_pane_member_in_none() {
    for phase in [Phase::Draining, Phase::Stopping] {
        let f = fx(CC, true);
        state(&f, phase, MemberRecord::new(CC.parse::<Agent>().unwrap()));
        put_new(&f, 2);
        set_act(&f, true, 1);
        assert_eq!(run_ok(&f, "stop", stop_payload()), None, "{phase:?}");
        assert_eq!(bt(&f), (false, 0), "{phase:?}");
    }
    for phase in [Phase::Draining, Phase::Stopping, Phase::Down] {
        let f = fx(CC, true);
        state(&f, phase, direct_rec(CC));
        put_new(&f, 2);
        set_act(&f, true, 1);
        assert_eq!(json_of(run_ok(&f, "stop", stop_payload())), block(L2), "{phase:?}"); // no tmux session needed
        assert_eq!(bt(&f), (true, 1), "{phase:?}");
        assert_eq!(run_ok(&f, "stop", json!({"hook_event_name": "Stop", "stop_hook_active": true})), None);
        assert_eq!(bt(&f), (false, 0), "{phase:?}");
        assert!(errors(&f).is_empty(), "{:?}", errors(&f));
    }
}

#[test] // M§7.2, AU86: the prompt line carries the count; the stopping block wins; OpenCode gets no prompt line
fn a_prompt_adds_the_mail_line_and_the_stopping_block_wins() {
    let f = fx(CC, true);
    assert_eq!(run_ok(&f, "prompt", ups()), None); // no mail
    put_new(&f, 2);
    set_act(&f, false, 0);
    assert_eq!(json_of(run_ok(&f, "prompt", ups())), context(L2));
    assert_eq!(bt(&f), (true, 0));
    let store = state(&f, Phase::Stopping, MemberRecord::new(CC.parse::<Agent>().unwrap()));
    set_act(&f, false, 0);
    let _op = store.op_lock().unwrap();
    assert_eq!(json_of(run_ok(&f, "prompt", ups())), block(STOPPING));
    assert_eq!(bt(&f), (false, 0));
    let o = fx(OC, true);
    put_new(&o, 2);
    assert_eq!(run_ok(&o, "prompt", oc()), None);
    assert_eq!(bt(&o), (true, 0));
    // A direct member of a down state gets the same line.
    let d = fx(CC, true);
    state(&d, Phase::Down, direct_rec(CC));
    put_new(&d, 2);
    assert_eq!(json_of(run_ok(&d, "prompt", ups())), context(L2));
}

#[test] // M§8, M§8a item 1: mail off reads no mail: no block, no line, and no read error
fn mail_off_reads_no_mail() {
    let f = fx(CC, false);
    put_new(&f, 2);
    set_act(&f, true, 1);
    assert_eq!(run_ok(&f, "stop", stop_payload()), None);
    assert_eq!(bt(&f), (false, 0));
    assert_eq!(run_ok(&f, "prompt", ups()), None);
    assert_eq!(bt(&f), (true, 0));
    let o = fx(OC, false);
    state(&o, Phase::Up, rec_live(OC));
    put_new(&o, 2);
    assert_eq!(run_ok(&o, "message", oc()), None);
    // `new/` that is a file would be a read error with mail on; with mail off it is not read.
    let g = fx(CC, false);
    let key = zygo_workspace::mail::mail_dir(&g.paths, ID).join(KEY);
    std::fs::create_dir_all(&key).unwrap();
    std::fs::write(key.join("new"), "x").unwrap();
    assert_eq!(run(&g, "stop", stop_payload(), false).unwrap(), None);
    assert!(slog(&g).is_empty());
}

#[test] // D4, M-C1, C6: a mail read error is the error of the call, adds one session-log line, changes no busy state or decision
fn a_mail_read_error_is_the_error_of_the_call_and_changes_nothing_else() {
    let broken = |agent: &str| {
        let f = fx(agent, true);
        let key = zygo_workspace::mail::mail_dir(&f.paths, ID).join(KEY);
        std::fs::create_dir_all(&key).unwrap();
        std::fs::write(key.join("new"), "x").unwrap(); // `new/` is a file
        f
    };
    // The error text is the one that the session-log line holds.
    let same = |f: &Fx, ev: &str, e: anyhow::Error| {
        let lines = slog(f);
        assert_eq!(lines.len(), 1, "{ev}: {lines:?}");
        assert_eq!(lines[0], format!("workspace hook {ev}: {e:#}"), "{ev}");
        assert!(!format!("{e:#}").is_empty());
    };
    // Claude Code `Stop`: no block; the busy state clears as with no mail.
    let f = broken(CC);
    set_act(&f, true, 1);
    let e = run(&f, "stop", stop_payload(), false).unwrap_err();
    assert_eq!(bt(&f), (false, 0));
    same(&f, "stop", e);
    // `prompt`: the turn starts, no line, no block.
    let f = broken(CC);
    set_act(&f, false, 0);
    let e = run(&f, "prompt", ups(), false).unwrap_err();
    assert_eq!(bt(&f), (true, 0));
    same(&f, "prompt", e);
    // OpenCode `message`: no delivery line, no offered ids.
    let f = broken(OC);
    state(&f, Phase::Up, rec_live(OC));
    let e = run(&f, "message", oc(), false).unwrap_err();
    assert!(!f.dir.join("mail-offered.json").exists());
    same(&f, "message", e);
}

// ---- `message`, `message-seen` ----

#[test] // M§7.2, M§8: the `message` call of the recorded main session gives the delivery line and changes no turn state
fn the_message_event_gives_the_line_of_the_main_session() {
    let o = fx(OC, true);
    state(&o, Phase::Up, rec_live(OC));
    assert_eq!(run_ok(&o, "message", oc()), None); // no mail
    put_new(&o, 2);
    set_act(&o, false, 0);
    assert_eq!(run_ok(&o, "message", oc_id("ses_CHILD")), None); // another session id: no line
    assert_eq!(run_ok(&o, "message", oc()), Some(L2.to_string()));
    assert_eq!(bt(&o), (false, 0));
    assert_eq!(run_ok(&o, "message", sub(oc())), None); // not the main loop
                                                        // No recorded main session, no `workspace.json`: no line.
    let n = fx(OC, true);
    put_new(&n, 2);
    assert_eq!(run_ok(&n, "message", oc()), None);
    state(&n, Phase::Up, MemberRecord::new(OC.parse::<Agent>().unwrap()));
    assert_eq!(run_ok(&n, "message", oc()), None);
}

#[test] // OC-6, M§7.2: the call sequence of the V2 plugin
fn the_v2_call_sequence_of_the_opencode_plugin() {
    let o = fx(OC, true);
    state(&o, Phase::Up, rec_live(OC));
    put_new(&o, 2);
    set_act(&o, false, 0);
    assert_eq!(run_ok(&o, "session", json!({"cwd": "/repo"})), None);
    assert_eq!(run_ok(&o, "session", oc()), None);
    assert_eq!(bt(&o), (false, 0));
    assert_eq!(run_ok(&o, "prompt", oc()), None);
    assert_eq!(bt(&o), (true, 0));
    assert_eq!(run_ok(&o, "pre-tool", json!({"sessionID": "ses_A", "tool_name": "shell", "cwd": "/repo"})), None);
    assert_eq!(bt(&o), (true, 1));
    assert_eq!(run_ok(&o, "tool-end", oc()), None);
    assert_eq!(bt(&o), (true, 0));
    assert_eq!(run_ok(&o, "message", oc()), Some(L2.to_string()));
    assert_eq!(run_ok(&o, "message-seen", oc()), None);
    assert_eq!(mail_seen(&o), Some(new_ids(&o)));
    assert_eq!(run_ok(&o, "message", oc_id("ses_CHILD")), None);
    assert_eq!(run_ok(&o, "stop", oc()), None);
    assert_eq!(bt(&o), (false, 0));
}

#[test] // M§7.2, FX-35 M-F2: the line counts as announced only after `message-seen` of the main session
fn a_message_line_counts_as_announced_only_after_message_seen() {
    use std::os::unix::fs::PermissionsExt;
    let o = fx(OC, true);
    let _pid = live(&o);
    state(&o, Phase::Up, rec_live(OC));
    put_new(&o, 2);
    let offered = o.dir.join("mail-offered.json");
    assert_eq!(run_ok(&o, "message", oc()), Some(L2.to_string()));
    assert_eq!(mail_seen(&o), None);
    assert_eq!(std::fs::metadata(&offered).unwrap().permissions().mode() & 0o777, 0o600);
    // The turn end still finds the ids unannounced.
    turn_end(&o);
    assert_eq!(o.wakes.taken(), vec![(KEY.to_string(), 1)]);
    std::fs::remove_file(o.dir.join("mail-seen.json")).unwrap(); // the recording wake said `Woken`
    assert_eq!(run_ok(&o, "message", oc()), Some(L2.to_string())); // the next message gets the line again
    assert_eq!(run_ok(&o, "message-seen", oc_id("ses_CHILD")), None); // another session: nothing
    assert_eq!(mail_seen(&o), None);
    assert!(offered.exists());
    assert_eq!(run_ok(&o, "message-seen", oc()), None);
    assert_eq!(mail_seen(&o), Some(new_ids(&o)));
    assert!(!offered.exists());
    turn_end(&o);
    assert!(o.wakes.taken().is_empty());
    assert_eq!(run_ok(&o, "message-seen", oc()), None); // no offered file: nothing changes
    assert_eq!(mail_seen(&o), Some(new_ids(&o)));
    // An offered id that was read before `message-seen` is not recorded.
    let new = put_new(&o, 3);
    assert_eq!(run_ok(&o, "message", oc()), Some("zygo: 3 new messages; read them with mail_read".into()));
    let first = std::fs::read_dir(&new).unwrap().map(|e| e.unwrap().path()).min().unwrap();
    std::fs::remove_file(first).unwrap();
    assert_eq!(run_ok(&o, "message-seen", oc()), None);
    assert_eq!(mail_seen(&o), Some(new_ids(&o)));
    assert_eq!(new_ids(&o).len(), 2);
}

// ---- the turn-end wake and the `mail-wake` event ----

/// The end of an OpenCode turn (FX-35 F4): the `stop` call, which only schedules the wake with tmux, then the `mail-wake`
/// job of try 1 that tmux runs when one was scheduled.
fn turn_end(f: &Fx) {
    assert_eq!(run_ok(f, "stop", oc()), None);
    let s = f.wakes.scheduled();
    assert!(s.len() <= 1, "{s:?}");
    if !s.is_empty() {
        assert_eq!(s[0], f.dir);
        assert_eq!(run_ok(f, "mail-wake", json!({"try": 1})), None);
    }
}

fn live_opencode() -> (Fx, std::fs::File) {
    let o = fx(OC, true);
    let pid = live(&o);
    state(&o, Phase::Up, rec_live(OC));
    (o, pid)
}

#[test] // M§7.3, FX-33 F1: an OpenCode turn end schedules one wake of the live session for mail that came during the turn
fn a_turn_end_schedules_one_wake_for_mail_that_came_during_the_turn() {
    let (o, _pid) = live_opencode();
    assert_eq!(run_ok(&o, "message", oc()), None);
    run_ok(&o, "prompt", oc());
    put_new(&o, 2); // mail comes while the member is busy
    assert_eq!(run_ok(&o, "stop", oc()), None);
    assert_eq!(bt(&o), (false, 0)); // the stop clears first, so the wake sees an idle member
    assert_eq!(o.wakes.scheduled(), vec![o.dir.clone()]); // scheduled once, of the live session
    assert!(o.wakes.taken().is_empty()); // the stop itself wakes nobody
    assert_eq!(run_ok(&o, "mail-wake", json!({"try": 1})), None);
    assert_eq!(o.wakes.taken(), vec![(KEY.to_string(), 1)]);
    // Once woken, the same mail schedules no more wake.
    run_ok(&o, "prompt", oc());
    turn_end(&o);
    assert!(o.wakes.taken().is_empty() && o.wakes.scheduled().is_empty());
    // One more message during a later turn: one more wake.
    run_ok(&o, "prompt", oc());
    let new = put_new(&o, 3);
    turn_end(&o);
    assert_eq!(o.wakes.taken(), vec![(KEY.to_string(), 1)]);
    // All mail read during the turn: no schedule.
    for e in std::fs::read_dir(&new).unwrap() {
        std::fs::remove_file(e.unwrap().path()).unwrap();
    }
    assert_eq!(run_ok(&o, "stop", oc()), None);
    assert!(o.wakes.scheduled().is_empty());
}

#[test] // M§7.3, M§9: a turn end schedules no wake without new mail, in `draining` or `stopping`, with mail off or for a direct member
fn a_turn_end_schedules_no_wake_where_none_is_due() {
    // No mail at all.
    let (o, _pid) = live_opencode();
    assert_eq!(run_ok(&o, "stop", oc()), None);
    assert!(o.wakes.scheduled().is_empty());
    // Mail that the message line already announced.
    put_new(&o, 2);
    assert_eq!(run_ok(&o, "message", oc()), Some(L2.to_string()));
    assert_eq!(run_ok(&o, "message-seen", oc()), None);
    assert_eq!(run_ok(&o, "stop", oc()), None);
    assert!(o.wakes.scheduled().is_empty());
    for phase in [Phase::Draining, Phase::Stopping] {
        let d = fx(OC, true);
        state(&d, phase, rec_live(OC));
        put_new(&d, 2);
        set_act(&d, true, 0);
        assert_eq!(run_ok(&d, "stop", oc()), None);
        assert!(d.wakes.scheduled().is_empty(), "{phase:?}");
        assert_eq!(bt(&d), (false, 0), "{phase:?}");
    }
    // `[features] mail` off.
    let g = fx(OC, false);
    state(&g, Phase::Up, rec_live(OC));
    put_new(&g, 2);
    assert_eq!(run_ok(&g, "stop", oc()), None);
    assert!(g.wakes.scheduled().is_empty());
    // E§5.7: a direct member has no pane, so its turn end schedules no wake.
    let d = fx(OC, true);
    state(&d, Phase::Up, direct_rec(OC));
    put_new(&d, 2);
    assert_eq!(run_ok(&d, "stop", oc()), None);
    assert!(d.wakes.scheduled().is_empty());
}

#[test] // M§7.1: a Claude Code stop with a Stop block, or a forced continuation, schedules no wake
fn a_claude_code_stop_schedules_no_wake() {
    let f = fx(CC, true);
    state(&f, Phase::Up, rec_live(CC));
    put_new(&f, 2);
    assert_eq!(json_of(run_ok(&f, "stop", stop_payload())), block(L2));
    assert!(f.wakes.scheduled().is_empty() && f.wakes.taken().is_empty());
    assert_eq!(run_ok(&f, "stop", json!({"hook_event_name": "Stop", "stop_hook_active": true})), None);
    assert!(f.wakes.scheduled().is_empty() && f.wakes.taken().is_empty());
}

#[test] // M§7.3, M§7.2, FX-33 review F1: a wake that is not sent keeps the mail unannounced for the next turn end
fn a_wake_that_is_not_sent_keeps_the_mail_unannounced() {
    for (case, first) in [("gap", Outcome::Gap), ("busy", Outcome::Busy), ("no pane", Outcome::NoPane), ("failed", Outcome::Failed("x".into()))] {
        let (o, _pid) = live_opencode();
        run_ok(&o, "prompt", oc());
        put_new(&o, 2);
        o.wakes.answer(first);
        turn_end(&o);
        assert_eq!(o.wakes.taken(), vec![(KEY.to_string(), 1)], "{case}");
        assert_eq!(mail_seen(&o), None, "{case}");
        // The ids stay unannounced: the next turn end asks again, and this one wakes.
        o.wakes.answer(Outcome::Woken);
        run_ok(&o, "prompt", oc());
        turn_end(&o);
        assert_eq!(o.wakes.taken(), vec![(KEY.to_string(), 1)], "{case}");
        assert_eq!(mail_seen(&o), Some(new_ids(&o)), "{case}");
        turn_end(&o);
        assert!(o.wakes.taken().is_empty(), "{case}");
    }
}

#[test] // FX-35 M§7.3: `mail-wake` of a Claude Code member wakes only with unread mail, in phase `up`, in the try range
fn a_mail_wake_wakes_a_claude_code_member_only_with_unread_mail() {
    let c = fx(CC, true);
    let _pid = live(&c);
    let store = state(&c, Phase::Up, rec_live(CC));
    let new = put_new(&c, 0);
    assert_eq!(run_ok(&c, "mail-wake", json!({"try": 2})), None);
    assert!(c.wakes.taken().is_empty()); // an empty `new/`: no wake
    put_new(&c, 1);
    assert_eq!(run_ok(&c, "mail-wake", json!({"try": 2})), None);
    assert_eq!(c.wakes.taken(), vec![(KEY.to_string(), 2)]);
    assert_eq!(bt(&c), (false, 0)); // no change in `activity.json`
    for phase in [Phase::Draining, Phase::Stopping, Phase::Down] {
        set_phase(&store, phase);
        assert_eq!(run_ok(&c, "mail-wake", json!({"try": 3})), None);
        assert!(c.wakes.taken().is_empty(), "{phase:?}");
    }
    set_phase(&store, Phase::Up);
    let before = slog(&c).len();
    for bad in [json!({"try": 7}), json!({"try": 0}), json!({})] {
        assert_eq!(run_ok(&c, "mail-wake", bad), None);
    }
    assert!(c.wakes.taken().is_empty());
    assert_eq!(slog(&c).len(), before + 3);
    assert_eq!(run_ok(&c, "mail-wake", sub(json!({"try": 1}))), None); // not the main loop
    assert!(c.wakes.taken().is_empty());
    for e in std::fs::read_dir(new).unwrap() {
        std::fs::remove_file(e.unwrap().path()).unwrap();
    }
    assert_eq!(run_ok(&c, "mail-wake", json!({"try": 1})), None);
    assert!(c.wakes.taken().is_empty());
    assert!(errors(&c).is_empty(), "{:?}", errors(&c));
}

#[test] // FX-35 F3: a queued retry wakes only the launch it was queued for, and never after the workspace is gone
fn a_mail_wake_for_a_launch_that_is_not_live_does_nothing() {
    let o = fx(OC, true);
    let pid = live(&o);
    let store = state(&o, Phase::Up, rec_live(OC));
    put_new(&o, 2);
    // The member was started again in the window: its record names another session folder.
    let other = o.paths.sessions_dir.join("01JOTHERSESSIONAAAAAAAAAAA");
    std::fs::create_dir_all(&other).unwrap();
    drop(pid); // the old launcher ended
    store
        .update(S5, &mut |ws| {
            ws.members.get_mut(KEY).unwrap().zygo_session = Some("01JOTHERSESSIONAAAAAAAAAAA".into());
            Ok(())
        })
        .unwrap();
    assert_eq!(run_ok(&o, "mail-wake", json!({"try": 2})), None);
    assert!(o.wakes.taken().is_empty());
    // The record names this launch again, and it is live; then the workspace state is removed: nothing.
    let _pid = live(&o);
    store
        .update(S5, &mut |ws| {
            ws.members.get_mut(KEY).unwrap().zygo_session = Some(SID.into());
            Ok(())
        })
        .unwrap();
    assert_eq!(run_ok(&o, "mail-wake", json!({"try": 2})), None);
    assert_eq!(o.wakes.taken(), vec![(KEY.to_string(), 2)]); // control: the live launch is woken
    std::fs::remove_file(o.paths.workspaces_dir().join(ID).join("workspace.json")).unwrap();
    assert_eq!(run_ok(&o, "mail-wake", json!({"try": 2})), None);
    assert!(o.wakes.taken().is_empty());
}

#[test] // E§5.7, E§9 row 25: the `mail-wake` event does nothing for a direct member of each client
fn a_mail_wake_does_nothing_for_a_direct_member() {
    for agent in Agent::ALL {
        let name = agent.to_string();
        let f = fx(&name, true);
        let _pid = live(&f);
        state(&f, Phase::Up, direct_rec(&name));
        put_new(&f, 2);
        assert_eq!(run_ok(&f, "mail-wake", json!({"try": 1})), None, "{name}");
        assert!(f.wakes.taken().is_empty(), "{name}");
        assert_eq!(mail_seen(&f), None, "{name}");
        // Control: a pane member of the same client is woken.
        let g = fx(&name, true);
        let _pane_pid = live(&g);
        state(&g, Phase::Up, rec_live(&name));
        put_new(&g, 2);
        assert_eq!(run_ok(&g, "mail-wake", json!({"try": 1})), None, "{name}");
        assert_eq!(g.wakes.taken(), vec![(KEY.to_string(), 1)], "{name}");
    }
}

// ---- the session call, the snapshot child, the note ----

#[test] // AU60, AU92, AU104, W§7.4: the OpenCode `session` call commits the pending record and starts the snapshot child
fn the_session_call_commits_the_record_and_starts_the_snapshot() {
    let f = fx(OC, false);
    let store = state(&f, Phase::Up, pending(OC));
    assert_eq!(run_ok(&f, "session", json!({"sessionID": "ses_1"})), None);
    let m = store.read().unwrap().unwrap().members[KEY].clone();
    assert_eq!(
        (m.state, m.zygo_session.as_deref(), m.agent_session.as_deref(), m.first_started_at),
        (MemberState::Running, Some(SID), Some("ses_1"), Some(7))
    );
    assert_eq!(*f.calls.borrow(), vec![vec!["ws", "snapshot", "--ws-id", ID]]);
}

#[test] // D15: a snapshot child that cannot start queues `snapshot.pending` again and writes one `errors.log` line
fn a_snapshot_child_that_does_not_start_is_queued_again() {
    let f = fx(OC, false);
    state(&f, Phase::Up, pending(OC));
    assert_eq!(run(&f, "session", json!({"sessionID": "ses_1"}), true).unwrap(), None);
    assert!(errors(&f).contains("workspace hook session: cannot start the snapshot: refused; snapshot.pending set again"), "{}", errors(&f));
    assert_eq!(zygo_workspace::snapshot::take_pending(&f.paths, ID), Some(false));
}

#[test] // E§5.4, E§5.8 row "Snapshot": the session commit of a direct member starts no snapshot child
fn the_session_commit_of_a_direct_member_starts_no_snapshot() {
    let f = fx(OC, false);
    let store = state(&f, Phase::Up, MemberRecord { direct: true, ..pending(OC) });
    zygo_workspace::snapshot::queue_pending(&f.paths, ID, true).unwrap();
    assert_eq!(run_ok(&f, "session", json!({"sessionID": "ses_A"})), None);
    assert_eq!(store.read().unwrap().unwrap().members[KEY].agent_session.as_deref(), Some("ses_A"));
    assert_eq!(std::fs::read(store.dir().join("snapshot.pending")).unwrap(), b"force");
    assert!(f.calls.borrow().is_empty());
    assert!(errors(&f).is_empty(), "{:?}", errors(&f));
    // Control: a pane member takes the mark and starts the child with `--force`.
    let g = fx(OC, false);
    state(&g, Phase::Up, pending(OC));
    zygo_workspace::snapshot::queue_pending(&g.paths, ID, true).unwrap();
    assert_eq!(run_ok(&g, "session", json!({"sessionID": "ses_A"})), None);
    assert_eq!(*g.calls.borrow(), vec![vec!["ws", "snapshot", "--ws-id", ID, "--force"]]);
}

#[test] // D10: the note inputs get the agent session id; the view keeps the fields that the hook does not read
fn the_note_rule_binds_the_inputs_and_keeps_the_other_fields() {
    let f = fx(OC, false);
    edit_view(&f, |v| v["workspace"]["resume_note"] = json!({"clean_stop": true, "interrupted": [], "closed_units": ["u-1"]}));
    assert_eq!(run_ok(&f, "session", json!({"sessionID": "ses_1"})), None);
    let v: Value = serde_json::from_slice(&std::fs::read(f.dir.join("view.json")).unwrap()).unwrap();
    assert_eq!(v["workspace"]["resume_note"]["agent_session"], "ses_1");
    assert_eq!(v["newer"], 1);
    // Inputs bound to another session are removed.
    assert_eq!(run_ok(&f, "session", json!({"sessionID": "ses_2"})), None);
    let v: Value = serde_json::from_slice(&std::fs::read(f.dir.join("view.json")).unwrap()).unwrap();
    assert_eq!(v["workspace"]["resume_note"], Value::Null);
}

// ---- the mail sync child ----

const SYNC: [&str; 5] = ["mail", "sync", "--ws-id", ID, "--background"];

fn synced(agent: &str, config: &str) -> Fx {
    let f = fx(agent, false);
    state(&f, Phase::Up, rec_live(agent));
    *f.config.borrow_mut() = config_of(config);
    f
}

fn at(f: &Fx, secs: u64, event: &str, payload: Value) -> Option<String> {
    f.now.set(NOW + secs);
    run_ok(f, event, payload)
}

fn children(f: &Fx) -> usize {
    f.calls.borrow().len()
}

#[test] // S§19 #22, S§8.1: ten `tool-end` events start one child; the gap is 60 s
fn ten_tool_end_events_start_one_child() {
    let f = synced(CC, ON);
    for _ in 0..10 {
        assert_eq!(at(&f, 0, "tool-end", json!({})), None);
    }
    assert_eq!(children(&f), 1);
    assert_eq!(*f.calls.borrow(), vec![SYNC.iter().map(|s| s.to_string()).collect::<Vec<_>>()]);
    assert_eq!(std::fs::read_to_string(f.last_start()).unwrap(), NOW.to_string());
    at(&f, 59, "tool-end", json!({}));
    assert_eq!(children(&f), 1);
    at(&f, 60, "tool-end", json!({}));
    assert_eq!(children(&f), 2);
    assert_eq!(std::fs::read_to_string(f.last_start()).unwrap(), (NOW + 60).to_string());
    assert!(errors(&f).is_empty());
}

#[test] // S§8.1 rows 1 and 2, S§8.4: `session`, `prompt` and `stop` start a child by the same gap
fn session_prompt_and_stop_start_a_child_by_the_same_gap() {
    for (event, payload, agent) in [("session", json!({}), OC), ("prompt", json!({"prompt": "hi"}), CC), ("stop", stop_payload(), CC)] {
        let f = synced(agent, ON);
        at(&f, 0, event, payload.clone());
        assert_eq!(children(&f), 1, "{event}");
        at(&f, 59, event, payload.clone());
        assert_eq!(children(&f), 1, "{event}");
        at(&f, 60, event, payload);
        assert_eq!(children(&f), 2, "{event}");
        assert!(errors(&f).is_empty(), "{event}");
    }
}

#[test] // S§8.1 row 1: `session` (main loop) only; S§8.1 lead decision 5: a subagent `tool-end` starts a child by the gap
fn a_subagent_session_starts_no_child_and_a_subagent_tool_end_does() {
    let f = synced(OC, ON);
    at(&f, 0, "session", json!({"agent_id": "a1"}));
    assert_eq!(children(&f), 0);
    assert!(!f.last_start().exists());
    let g = synced(CC, ON);
    for (secs, n) in [(0, 1), (59, 1), (60, 2)] {
        assert_eq!(at(&g, secs, "tool-end", json!({"agent_id": "a1"})), None);
        assert_eq!(children(&g), n, "at {secs}");
    }
}

#[test] // S§8.4: a `last_start` later than now does not stop the start; the gap comes from `sync_gap`; the file is written first
fn the_gap_rule_of_the_sync_child() {
    let f = synced(CC, ON);
    std::fs::create_dir_all(f.last_start().parent().unwrap()).unwrap();
    std::fs::write(f.last_start(), "99999999999").unwrap();
    at(&f, 0, "tool-end", json!({}));
    assert_eq!(children(&f), 1);
    assert_eq!(*f.seen.borrow(), vec![Some(NOW)]); // `last_start` is written before the spawn
    assert_eq!(std::fs::read_to_string(f.last_start()).unwrap(), NOW.to_string());
    let g = synced(CC, &ON.replacen("[mail]\n", "[mail]\nsync_gap = \"5m\"\n", 1));
    for (secs, n) in [(0, 1), (60, 1), (299, 1), (300, 2)] {
        at(&g, secs, "tool-end", json!({}));
        assert_eq!(children(&g), n, "at {secs}");
    }
}

#[test] // S-G6, S§11: no sync key, another workspace's key, a bad branch or an unloadable config: no child
fn sync_off_starts_no_child() {
    let other = ON.replace("[mail.workspace.app]", "[mail.workspace.other]");
    let bad = ON.replace("zygo/mail", "main");
    for config in [OFF, "", other.as_str(), bad.as_str()] {
        for (event, payload, agent) in
            [("tool-end", json!({}), CC), ("prompt", json!({"prompt": "hi"}), CC), ("stop", stop_payload(), CC), ("session", json!({}), OC)]
        {
            let f = synced(agent, config);
            at(&f, 0, event, payload);
            assert_eq!(children(&f), 0, "{event} {config:?}");
            assert!(!f.last_start().exists(), "{event} {config:?}");
            assert!(errors(&f).is_empty(), "{event} {config:?}");
        }
    }
}

#[test] // E AU13, E§7.2, E§13 item 10: a state that a launch made starts no child until it is confirmed; then a direct member does
fn an_enlisted_state_starts_a_child_only_when_confirmed() {
    for (event, payload, agent) in
        [("tool-end", json!({}), CC), ("prompt", json!({"prompt": "hi"}), CC), ("stop", stop_payload(), CC), ("session", json!({}), OC)]
    {
        let f = fx(agent, false);
        let store = state_with(&f, Phase::Down, direct_rec(agent), |w| w.auto_enlisted = true);
        *f.config.borrow_mut() = config_of(ON);
        at(&f, 0, event, payload.clone());
        assert_eq!(children(&f), 0, "{event}");
        assert!(!f.last_start().exists(), "{event}");
        assert!(errors(&f).is_empty(), "{event}");
        store
            .update(S5, &mut |w| {
                w.auto_enlisted = false;
                Ok(())
            })
            .unwrap();
        at(&f, 0, event, payload);
        assert_eq!(children(&f), 1, "{event}");
        assert_eq!(*f.seen.borrow(), vec![Some(NOW)], "{event}"); // the hook path writes `last_start` before the spawn
    }
}

#[test] // S-C1, S§14: a spawn that fails changes no output and no result; it adds one `errors.log` line
fn a_failed_spawn_changes_nothing_but_one_error_line() {
    for (event, payload, agent, mail) in
        [("tool-end", json!({}), CC, 0), ("prompt", json!({"prompt": "hi"}), CC, 2), ("stop", stop_payload(), CC, 2), ("session", json!({}), OC, 0)]
    {
        let a = synced(agent, OFF);
        let b = synced(agent, ON);
        for f in [&a, &b] {
            if mail > 0 {
                edit_view(f, |v| v["mail"] = json!(true));
                put_new(f, mail);
            }
        }
        let off = format!("{:?}", run(&a, event, payload.clone(), false).map_err(|e| format!("{e:#}")));
        let on = format!("{:?}", run(&b, event, payload, true).map_err(|e| format!("{e:#}")));
        assert_eq!(off, on, "{event}");
        match event {
            "prompt" => assert!(on.contains(L2), "{on}"),
            "stop" => assert!(on.contains("block") && on.contains(L2), "{on}"),
            _ => assert_eq!(on, "Ok(None)", "{event}"),
        }
        assert_eq!(children(&a), 0, "{event}");
        assert_eq!(children(&b), 1, "{event}");
        assert!(errors(&a).is_empty(), "{event}");
        assert_eq!(error_lines(&b), vec![format!("workspace hook {event}: cannot start the mail sync child: refused")]);
    }
}

#[test] // S-C1, S§8.4: a failed `last_start` write starts no child, gives one line and changes no mail output
fn an_unwritable_last_start_gives_one_line_and_no_child_and_no_output_change() {
    for (event, payload) in [("tool-end", json!({})), ("prompt", json!({"prompt": "hi"})), ("stop", stop_payload())] {
        let f = synced(CC, ON);
        edit_view(&f, |v| v["mail"] = json!(true));
        put_new(&f, 2);
        let mail = zygo_workspace::mail::mail_dir(&f.paths, ID);
        std::fs::write(mail.join("sync"), "").unwrap(); // `mail/sync` is a file
        let out = run_ok(&f, event, payload);
        match event {
            "prompt" => assert_eq!(json_of(out), context(L2)),
            "stop" => assert_eq!(json_of(out), block(L2)),
            _ => assert_eq!(out, None),
        }
        assert_eq!(children(&f), 0, "{event}");
        let e = error_lines(&f);
        assert_eq!(e.len(), 1, "{event}: {e:?}");
        assert!(e[0].starts_with(&format!("workspace hook {event}: cannot write mail/sync/last_start: ")), "{e:?}");
    }
}

// ---- the OpenCode commit and `first_started_at`, mail without opening a file, the activity line rule ----

fn pending_at(started_at: u64) -> MemberRecord {
    let mut m = pending(OC);
    m.pending.as_mut().unwrap().started_at = started_at;
    m
}

fn first_started(f: &Fx) -> Option<u64> {
    let raw: Value =
        serde_json::from_slice(&std::fs::read(zygo_workspace::state::Store::open(&f.paths, ID).dir().join("workspace.json")).unwrap()).unwrap();
    raw["members"][KEY].get("first_started_at").and_then(Value::as_u64)
}

#[test] // T§3.2, T§5, T§7 item 4: the OpenCode commit sets `first_started_at`, never changes it and takes 0 as absent
fn the_opencode_commit_sets_keeps_and_zero_checks_first_started_at() {
    // Kept: a later commit does not change a stored value.
    let f = fx(OC, false);
    let store = state(&f, Phase::Up, MemberRecord { first_started_at: Some(3), ..pending(OC) }); // pending started_at 7
    assert_eq!(run_ok(&f, "session", oc()), None);
    let m = store.read().unwrap().unwrap().members[KEY].clone();
    assert_eq!((m.pending.clone(), m.zygo_session.as_deref(), m.first_started_at), (None, Some(SID), Some(3)));
    assert_eq!(first_started(&f), Some(3));
    // A zero start stays absent, and its field is not written; a later non-zero commit sets it.
    let g = fx(OC, false);
    let store = state(&g, Phase::Up, pending_at(0));
    assert_eq!(run_ok(&g, "session", oc()), None);
    let m = store.read().unwrap().unwrap().members[KEY].clone();
    assert_eq!((m.pending.clone(), m.zygo_session.as_deref(), m.first_started_at), (None, Some(SID), None));
    assert_eq!(first_started(&g), None);
    store
        .update(S5, &mut |w| {
            w.members.get_mut(KEY).unwrap().pending = pending_at(9).pending;
            Ok(())
        })
        .unwrap();
    assert_eq!(run_ok(&g, "session", oc()), None);
    assert_eq!(store.read().unwrap().unwrap().members[KEY].first_started_at, Some(9));
    assert_eq!(first_started(&g), Some(9));
    // A stored 0 counts as absent: the commit sets the non-zero start.
    let h = fx(OC, false);
    let store = state(&h, Phase::Up, MemberRecord { first_started_at: Some(0), ..pending(OC) });
    assert_eq!(run_ok(&h, "session", oc()), None);
    assert_eq!(store.read().unwrap().unwrap().members[KEY].first_started_at, Some(7));
    assert_eq!(first_started(&h), Some(7));
    assert!(errors(&f).is_empty() && errors(&g).is_empty() && errors(&h).is_empty());
}

#[test] // M§7.2 last sentence, M-C2: no hook opens a message file; `stop` and `prompt` count the names only
fn stop_and_prompt_open_no_message_file() {
    let f = fx(CC, true);
    let new = put_new(&f, 2);
    for e in std::fs::read_dir(&new).unwrap() {
        std::fs::set_permissions(e.unwrap().path(), std::fs::Permissions::from_mode(0o000)).unwrap();
    }
    assert_eq!(json_of(run_ok(&f, "stop", stop_payload())), block(L2));
    assert_eq!(json_of(run_ok(&f, "prompt", ups())), context(L2));
    assert!(errors(&f).is_empty() && slog(&f).is_empty(), "{:?} {:?}", errors(&f), slog(&f));
}

/// Gives the folder its mode back when it drops, so that the temporary folder can be removed.
struct Restore(std::path::PathBuf, u32);

impl Drop for Restore {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(self.1));
    }
}

#[test] // AU56, W§7.3, D7: a missed state lock of `session` writes one `errors.log` line and changes nothing
#[ignore = "timing: waits at most 5 s for a helper thread to take the contended lock"]
fn a_missed_state_lock_of_the_session_call_writes_one_line_and_changes_nothing() {
    let f = fx(OC, false);
    let store = state(&f, Phase::Up, pending(OC));
    set_act(&f, true, 0);
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let held = store.clone();
    let holder = std::thread::spawn(move || {
        held.update(S5, &mut |_| {
            let _ = ready_tx.send(());
            let _ = wait.recv();
            Ok(())
        })
        .unwrap();
    });
    ready_rx.recv_timeout(S5).expect("workspace state lock not taken");
    assert_eq!(run_ok(&f, "session", oc()), None);
    drop(release);
    holder.join().unwrap();
    assert_eq!(bt(&f), (true, 0)); // `session` changes no activity
    let m = store.read().unwrap().unwrap().members[KEY].clone();
    assert!(m.pending.is_some() && m.agent_session.is_none(), "{m:?}");
    assert_eq!(error_lines(&f), ["workspace hook session: workspace state is locked"]);
    assert!(f.calls.borrow().is_empty() && !store.dir().join("snapshot.pending").exists());
}

/// Runs `pre-tool`, `tool-end` and `stop`, which write no line for a persistent condition of `activity.json`, then
/// `prompt` and `session-end`, which write one line each. `session` changes no activity, so it writes none.
fn persistent_condition_lines(f: &Fx, what: impl Fn(&str) -> bool) {
    let act = f.sd().activity_json().display().to_string();
    for (ev, v) in [("pre-tool", json!({"tool_name": "Bash"})), ("tool-end", json!({})), ("stop", stop_payload())] {
        assert_eq!(run_ok(f, ev, v), None, "{ev}");
    }
    assert!(slog(f).is_empty(), "{:?}", slog(f));
    for (n, (ev, v)) in [("prompt", ups()), ("session-end", json!({"hook_event_name": "SessionEnd"}))].into_iter().enumerate() {
        assert_eq!(run_ok(f, ev, v), None, "{ev}");
        let got = slog(f);
        assert_eq!(got.len(), n + 1, "{ev}: {got:?}");
        let head = format!("workspace hook {ev}: {act}: ");
        assert!(got[n].starts_with(&head) && what(&got[n][head.len()..]), "{ev}: {}", got[n]);
    }
    assert_eq!(run_ok(f, "session", oc()), None);
    assert_eq!(slog(f).len(), 2, "{:?}", slog(f));
}

#[test] // AU56, round 3 S2, S4, round 4 T3: a persistent `activity.json` condition writes a line for `prompt` and `session-end` only
#[ignore = "timing: reads files of 2 MiB and runs about 40 hook calls"]
fn a_persistent_activity_condition_writes_a_line_for_the_loud_events_only() {
    // A link: the target is not changed.
    let f = fx(CC, false);
    std::fs::write(f.t.path().join("outside.json"), "{}").unwrap();
    std::os::unix::fs::symlink(f.t.path().join("outside.json"), f.sd().activity_json()).unwrap();
    persistent_condition_lines(&f, |w| w == "is a link");
    assert_eq!(std::fs::read_to_string(f.t.path().join("outside.json")).unwrap(), "{}");
    // A file of a newer zygo is kept.
    let f = fx(CC, false);
    std::fs::write(f.sd().activity_json(), r#"{"version": 2, "busy": true}"#).unwrap();
    persistent_condition_lines(&f, |w| w == "written by a newer zygo (version 2)");
    assert_eq!(std::fs::read_to_string(f.sd().activity_json()).unwrap(), r#"{"version": 2, "busy": true}"#);
    // A file over the read limit is kept.
    let f = fx(CC, false);
    let mut big = br#"{"version":1,"busy":true,"running":{},"updated_at":1}"#.to_vec();
    big.resize(2 << 20, b' ');
    std::fs::write(f.sd().activity_json(), &big).unwrap();
    persistent_condition_lines(&f, |_| true);
    assert!(std::fs::read(f.sd().activity_json()).unwrap() == big, "activity.json changed");
    // A session folder that is read-only: the write fails. Root writes there, so the case is skipped for root.
    // SAFETY: `geteuid` takes no argument and cannot fail.
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("skipped the read-only session folder case: the test runs as root");
        return;
    }
    let f = fx(CC, false);
    set_act(&f, true, 1);
    let before = std::fs::read(f.sd().activity_json()).unwrap();
    std::fs::write(f.sd().log(), "").unwrap();
    let _restore = Restore(f.dir.clone(), 0o700);
    std::fs::set_permissions(&f.dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    persistent_condition_lines(&f, |_| true);
    assert!(std::fs::read(f.sd().activity_json()).unwrap() == before, "activity.json changed");
}

#[test] // round 3 S2, S4, round 4 T3: a refused result over 1 MiB is a one-off failure; every call writes its line
#[ignore = "timing: builds results of 2 MiB"]
fn a_refused_activity_result_writes_a_line_on_every_call() {
    let f = fx(CC, false);
    set_act(&f, true, 0);
    let before = std::fs::read(f.sd().activity_json()).unwrap();
    let big = json!({"hook_event_name": "SubagentStart", "agent_id": "x".repeat(2 << 20), "agent_type": "x"});
    let head = format!("workspace hook subagent-start: {}: the new activity is ", f.sd().activity_json().display());
    for n in 1..=2 {
        assert_eq!(run_ok(&f, "subagent-start", big.clone()), None);
        assert!(std::fs::read(f.sd().activity_json()).unwrap() == before, "activity.json changed");
        let got = slog(&f);
        assert_eq!(got.len(), n, "{:?}", got.iter().map(|l| l.chars().take(200).collect::<String>()).collect::<Vec<_>>());
        assert!(got[n - 1].starts_with(&head), "{}", got[n - 1].chars().take(300).collect::<String>());
        assert!(got[n - 1].ends_with(" bytes, more than the 1048576 bytes that every reader accepts; not written"));
    }
    // The turn stays busy through the next tool events, which write no line.
    assert_eq!(bt(&f), (true, 0));
    run_ok(&f, "pre-tool", json!({"tool_name": "Bash"}));
    assert_eq!(bt(&f), (true, 1));
    run_ok(&f, "tool-end", json!({}));
    assert_eq!(bt(&f), (true, 0));
    assert_eq!(slog(&f).len(), 2);
}
