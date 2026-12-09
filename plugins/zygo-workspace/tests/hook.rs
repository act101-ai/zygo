//! The hook `workspace` of the plugin (PH-23) on the build machine: the moved code of `crates/zygo-hooks/src/workspace.rs`
//! with the seams of the plugin (the spawner of the `zygo` children, the turn-end wake, the user config). The core
//! tests of the same rules stay in `crates/zygo-hooks/tests/workspace.rs`; the end-to-end tests through the binary are
//! in `crates/zygo/tests/workspace_hook_plugin.rs`.
#![cfg(unix)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_workspace::hook::{self, Clock, Env, Inputs, Spawner, TurnWake};
use zygo_workspace::mail::wake::Outcome;
use zygo_workspace::state::{MemberRecord, MemberState, Pending, Phase, Store, Workspace};
use zygo_workspace::zc::{Config, MailConfig};
use zygo_workspace::zcore::paths::Paths;
use zygo_workspace::zcore::Agent;

const ID: &str = "0123456789abcdef";
const KEY: &str = "kaaaaaaaa";
const SID: &str = "01JTESTSESSIONAAAAAAAAAAAA";
const S5: Duration = Duration::from_secs(5);

fn paths(t: &Path) -> Paths {
    Paths {
        config_file: t.join("config.toml"),
        cache_dir: t.join("cache"),
        data_dir: t.join("data"),
        sessions_dir: t.join("cache/sessions"),
        marketplaces_dir: t.join("cache/marketplaces"),
        plugin_store: t.join("data/plugins"),
        approvals_file: t.join("data/approvals.toml"),
        usage_db: t.join("data/usage.db"),
    }
}

struct Fixed;

impl Clock for Fixed {
    fn now(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000)
    }
}

/// A spawner that records each argument list; `fail` gives an error for each start.
struct Rec {
    calls: std::rc::Rc<RefCell<Vec<Vec<String>>>>,
    fail: bool,
}

impl Spawner for Rec {
    fn start(&self, args: &[&str]) -> Result<(), String> {
        self.calls.borrow_mut().push(args.iter().map(|a| a.to_string()).collect());
        if self.fail {
            Err("no such file".into())
        } else {
            Ok(())
        }
    }
}

struct NoWake;

impl TurnWake for NoWake {
    fn wake(&self, _: &Paths, _: &Workspace, _: &str, _: &MailConfig, _: SystemTime, _: u8) -> Outcome {
        Outcome::Woken
    }
    fn schedule(&self, _: &Workspace, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }
}

fn config() -> Result<Config, String> {
    Ok(Config::default())
}

struct Fx {
    t: TempDir,
    paths: Paths,
    dir: PathBuf,
    calls: std::rc::Rc<RefCell<Vec<Vec<String>>>>,
}

/// A member session of `agent` with mail `mail` and, in its view, the extra top-level field `newer`.
fn fx(agent: &str, mail: bool) -> Fx {
    let t = TempDir::new().unwrap();
    let paths = paths(t.path());
    let dir = paths.sessions_dir.join(SID);
    std::fs::create_dir_all(&dir).unwrap();
    let view = json!({
        "session": SID, "agent": agent, "main_role": "lead", "legend": [], "disabled_roles": [], "work_units": false,
        "results": false, "navigation": false, "mail": mail, "newer": 1,
        "workspace": {"member": {"ws_id": ID, "pane": KEY}, "resume_note": null}
    });
    std::fs::write(dir.join("view.json"), view.to_string()).unwrap();
    Fx { t, paths, dir, calls: Default::default() }
}

fn run(f: &Fx, event: &str, payload: Value, fail: bool) -> anyhow::Result<Option<String>> {
    let sd = Some(OsString::from(&f.dir));
    let env = move |k: &str| if k == "ZYGO_SESSION_DIR" { sd.clone() } else { None };
    let sync = Env { clock: Box::new(Fixed), spawner: Box::new(Rec { calls: f.calls.clone(), fail }) };
    let i = Inputs { paths: &f.paths, env: &env, config: &config, sync: &sync, turn_wake: &NoWake };
    hook::run(event, payload.to_string().as_bytes(), &i)
}

fn state(f: &Fx, phase: Phase, rec: MemberRecord) -> Store {
    let store = Store::open(&f.paths, ID);
    let t = f.t.path().to_path_buf();
    store
        .update(S5, &mut |w| {
            w.name = "app".into();
            w.tmux_session = "zygo-app".into();
            w.common_dir = t.join("app/.git");
            w.main_root = t.join("app");
            w.loadout = "solo".into();
            w.phase = phase;
            w.members = BTreeMap::from([(KEY.to_string(), rec.clone())]);
            Ok(())
        })
        .unwrap();
    store
}

fn pending(agent: &str) -> MemberRecord {
    let mut m = MemberRecord::new(agent.parse::<Agent>().unwrap());
    m.state = MemberState::Resumable;
    m.pending = Some(Pending { zygo_session: SID.into(), agent_session: None, started_at: 7, ..Default::default() });
    m
}

fn errors(f: &Fx) -> String {
    std::fs::read_to_string(f.paths.workspaces_dir().join(ID).join("errors.log")).unwrap_or_default()
}

#[test] // the core keeps the consume rule; the plugin keeps the event check, the folder check and the input check
fn the_checks_of_a_call_give_their_errors() {
    let f = fx("claude-code", false);
    assert_eq!(format!("{:#}", run(&f, "frob", json!({}), false).unwrap_err()), "workspace: unknown event \"frob\"");
    let sd = Some(OsString::from("s"));
    let env = move |k: &str| if k == "ZYGO_SESSION_DIR" { sd.clone() } else { None };
    let sync = Env { clock: Box::new(Fixed), spawner: Box::new(Rec { calls: f.calls.clone(), fail: false }) };
    let i = Inputs { paths: &f.paths, env: &env, config: &config, sync: &sync, turn_wake: &NoWake };
    assert_eq!(format!("{:#}", hook::run("stop", b"{}", &i).unwrap_err()), "ZYGO_SESSION_DIR is not an absolute path: s");
    assert_eq!(format!("{:#}", run(&f, "stop", json!([]), false).unwrap_err()), "hook input is not a JSON object");
    // The reply form of the core: an error is one text after a line feed.
    assert_eq!(hook::reply(Err(anyhow::anyhow!("x"))), Some("\nx".to_string()));
    assert_eq!(hook::reply(Ok(None)), None);
}

#[test] // AU60, AU92, AU104, W§7.3: the OpenCode `session` call commits the pending record and starts the snapshot child
fn the_session_call_commits_the_record_and_starts_the_snapshot() {
    let f = fx("opencode", false);
    let store = state(&f, Phase::Up, pending("opencode"));
    assert_eq!(run(&f, "session", json!({"sessionID": "ses_1"}), false).unwrap(), None);
    let m = store.read().unwrap().unwrap().members[KEY].clone();
    assert_eq!(
        (m.state, m.zygo_session.as_deref(), m.agent_session.as_deref(), m.first_started_at),
        (MemberState::Running, Some(SID), Some("ses_1"), Some(7))
    );
    assert_eq!(*f.calls.borrow(), vec![vec!["ws", "snapshot", "--ws-id", ID]]);
}

#[test] // D15: a snapshot child that cannot start queues `snapshot.pending` again and writes one `errors.log` line
fn a_snapshot_child_that_does_not_start_is_queued_again() {
    let f = fx("opencode", false);
    state(&f, Phase::Up, pending("opencode"));
    assert_eq!(run(&f, "session", json!({"sessionID": "ses_1"}), true).unwrap(), None);
    assert!(errors(&f).contains("workspace hook session: cannot start the snapshot: no such file; snapshot.pending set again"), "{}", errors(&f));
    assert_eq!(zygo_workspace::snapshot::take_pending(&f.paths, ID), Some(false));
}

#[test] // D10: the note inputs get the agent session id; the view keeps the fields that the hook does not read
fn the_note_rule_binds_the_inputs_and_keeps_the_other_fields() {
    let f = fx("opencode", false);
    let mut v: Value = serde_json::from_slice(&std::fs::read(f.dir.join("view.json")).unwrap()).unwrap();
    v["workspace"]["resume_note"] = json!({"clean_stop": true, "interrupted": [], "closed_units": ["u-1"]});
    std::fs::write(f.dir.join("view.json"), v.to_string()).unwrap();
    assert_eq!(run(&f, "session", json!({"sessionID": "ses_1"}), false).unwrap(), None);
    let v: Value = serde_json::from_slice(&std::fs::read(f.dir.join("view.json")).unwrap()).unwrap();
    assert_eq!(v["workspace"]["resume_note"]["agent_session"], "ses_1");
    assert_eq!(v["newer"], 1);
    // Inputs bound to another session are removed.
    assert_eq!(run(&f, "session", json!({"sessionID": "ses_2"}), false).unwrap(), None);
    let v: Value = serde_json::from_slice(&std::fs::read(f.dir.join("view.json")).unwrap()).unwrap();
    assert_eq!(v["workspace"]["resume_note"], Value::Null);
}

#[test] // M§7.1: a Claude Code `Stop` with mail in `new/` blocks once with the delivery line
fn a_stop_with_mail_blocks_once() {
    let f = fx("claude-code", true);
    let mut rec = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
    rec.state = MemberState::Running;
    rec.zygo_session = Some(SID.into());
    state(&f, Phase::Up, rec);
    let new = zygo_workspace::mail::mail_dir(&f.paths, ID).join(KEY).join("new");
    std::fs::create_dir_all(&new).unwrap();
    std::fs::write(new.join(format!("01J{:023}.json", 0)), "{}").unwrap();
    let out = run(&f, "stop", json!({"hook_event_name": "Stop", "stop_hook_active": false}), false).unwrap().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap(),
        json!({"decision": "block", "reason": "zygo: 1 new messages; read them with mail_read"})
    );
    assert_eq!(run(&f, "stop", json!({"hook_event_name": "Stop", "stop_hook_active": true}), false).unwrap(), None);
}

#[test] // FX-35: a `mail-wake` try out of 1 to 4 writes one session-log line and wakes nobody
fn a_mail_wake_try_out_of_range_writes_one_line() {
    let f = fx("opencode", true);
    assert_eq!(run(&f, "mail-wake", json!({"try": 9}), false).unwrap(), None);
    let log = std::fs::read_to_string(f.dir.join("session.log")).unwrap_or_default();
    assert!(log.contains("workspace hook mail-wake: try 9 is not 1 to 4; no wake"), "{log}");
}

#[test] // B7: the budget of a hook call ends with the call, so a later wait in the same instance has no stale end
fn call_end_is_cleared_when_a_call_ends() {
    let f = fx("opencode", true);
    assert_eq!(run(&f, "mail-wake", json!({"try": 9}), false).unwrap(), None);
    let wait = std::time::Duration::from_secs(60);
    assert_eq!(zygo_workspace::mail::wake::bound(wait), wait);
}

#[test] // B7: a failed call clears its budget too, and the next call gets a full one
fn call_end_is_cleared_when_a_call_fails() {
    let f = fx("opencode", true);
    assert!(run(&f, "mail-wake", json!([1]), false).is_err());
    let wait = std::time::Duration::from_secs(60);
    assert_eq!(zygo_workspace::mail::wake::bound(wait), wait);
    assert_eq!(run(&f, "mail-wake", json!({"try": 9}), false).unwrap(), None);
    assert_eq!(zygo_workspace::mail::wake::bound(wait), wait);
}
