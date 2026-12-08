#![cfg(unix)]
//! ML-1: the workspace record that the mail plugin reads (AU84) and the creation token that tells a new workspace
//! from a forgotten one (mail sync design S§8.3 step 3).
mod common;

use std::fs;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use common::{pin_file_id, Machine, Remote, ALICE, WS_ID};
use serde_json::{json, Value};
use zygo_mail::store::{Paths, Workspace};
use zygo_mail::sync::core::{MailConfig, Paths as SyncRoots};
use zygo_mail::sync::env::{self, Crash, Env, Seam, Spawner, Verdict, Wake};
use zygo_mail::sync::sync::{run, Mode, SyncError};

const FORGOTTEN: &str = "zygo: the workspace was forgotten; nothing synced";

/// Every sync test takes this lock: a child that another test starts must not hold a lock of this one.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

fn machine() -> (Remote, Machine) {
    let r = Remote::new();
    let m = Machine::new(&r);
    m.config(Some("a"), "");
    m.workspace(&[(ALICE, "alice")]);
    (r, m)
}

fn read(m: &Machine) -> Result<Option<Workspace>, String> {
    let root = m.paths.workspaces_dir();
    Paths { root: &root, id: WS_ID }.read_workspace()
}

struct Fixed;
impl env::Clock for Fixed {
    fn now(&self) -> SystemTime {
        UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)
    }
}
struct Local;
impl env::Probe for Local {
    fn probe(&self, _: &str) -> Verdict {
        Verdict::Local
    }
}
struct NoSpawn;
impl Spawner for NoSpawn {
    fn spawn_sync(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
}
struct NoWake;
impl Wake for NoWake {
    fn wake(&self, _: &SyncRoots, _: &Workspace, _: &[String], _: &MailConfig, _: SystemTime) {}
}
/// The seam that runs `f` once at `after_gate`, between S§8.3 steps 1 and 2.
struct AfterGate(Mutex<Option<Box<dyn FnOnce() + Send>>>);
impl Seam for AfterGate {
    fn at(&self, point: &'static str) -> Result<(), Crash> {
        if point == "after_gate"
            && let Some(f) = self.0.lock().unwrap().take()
        {
            f();
        }
        Ok(())
    }
}

fn env_with(m: &Machine, f: impl FnOnce() + Send + 'static) -> Env {
    m.use_config();
    Env {
        paths: m.paths.clone(),
        clock: Box::new(Fixed),
        probe: Box::new(Local),
        seam: Box::new(AfterGate(Mutex::new(Some(Box::new(f))))),
        spawner: Box::new(NoSpawn),
        wake: Box::new(NoWake),
    }
}

#[test] // AU84: a record that passes every check reads as it did
fn valid_record_reads() {
    let (_r, m) = machine();
    let ws = read(&m).unwrap().unwrap();
    assert_eq!((ws.id.as_str(), ws.name.as_str(), ws.members.len()), (WS_ID, "app", 1));
    assert_eq!(ws.created, None);
    m.edit_workspace(|v| {
        v["created"] = json!("00ff00ff00ff00ff");
        v["panes"] = json!([{"key": ALICE}]);
        v["fresh_members"] = json!([ALICE]);
    });
    assert_eq!(read(&m).unwrap().unwrap().created.as_deref(), Some("00ff00ff00ff00ff"));
}

#[test] // AU84: version, name, tmux_session and each key are checked, in the order of the core
fn bad_record_is_refused() {
    let (_r, m) = machine();
    let cases: [(&str, Box<dyn Fn(&mut Value)>); 12] = [
        ("invalid version", Box::new(|v| drop(v.as_object_mut().unwrap().remove("version")))),
        ("invalid version", Box::new(|v| v["version"] = json!(0))),
        ("invalid version", Box::new(|v| v["version"] = json!("1"))),
        ("invalid name", Box::new(|v| v["name"] = json!("App"))),
        ("invalid name", Box::new(|v| v["name"] = json!(""))),
        ("invalid name", Box::new(|v| v["name"] = json!("a".repeat(33)))),
        ("invalid tmux_session", Box::new(|v| v["tmux_session"] = json!("zygo-other"))),
        ("invalid tmux_session", Box::new(|v| drop(v.as_object_mut().unwrap().remove("tmux_session")))),
        ("invalid tmux_session", Box::new(|v| v["tmux_session"] = json!("app"))),
        ("invalid pane key", Box::new(|v| v["panes"] = json!([{"key": "../etc"}]))),
        ("invalid pane key", Box::new(|v| v["fresh_members"] = json!(["kALICE222"]))),
        ("invalid pane key", Box::new(|v| v["members"]["../x"] = json!({"name": "x"}))),
    ];
    for (reason, edit) in cases {
        m.workspace(&[(ALICE, "alice")]);
        m.edit_workspace(edit);
        let e = read(&m).unwrap_err();
        assert!(e.ends_with(&format!("workspace.json: {reason}")), "{reason}: {e}");
    }
}

#[test] // AU84: a newer record keeps its text; a bad id is refused as before
fn newer_record_and_bad_id_keep_their_texts() {
    let (_r, m) = machine();
    m.edit_workspace(|v| v["version"] = json!(2));
    assert_eq!(read(&m).unwrap_err(), "workspace state is from a newer zygo; run zygo update");
    m.workspace(&[(ALICE, "alice")]);
    m.edit_workspace(|v| v["id"] = json!("fedcba9876543210"));
    assert!(read(&m).unwrap_err().contains("is not the folder's id"));
}

#[test] // S§8.3 step 1: the gate refuses a bad record, so no sync runs on it
fn sync_stops_at_the_gate_on_a_bad_record() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    m.edit_workspace(|v| v["tmux_session"] = json!("zygo-other"));
    let e = env_with(&m, || {});
    let err = run(&e, WS_ID, Mode::Cli).unwrap_err();
    assert_eq!(err, SyncError::Stopped { line: "zygo: mail sync cannot run: the workspace record cannot be read".into(), check: "workspace" });
}

/// A forget and a new workspace of the same repository after the gate: the same id, name, folders and, here, the
/// same device and inode of the state folder. Only the creation token differs.
#[test] // S§8.3 step 3, AU78 (ML-1)
fn new_workspace_with_the_same_inode_is_forgotten() {
    let _g = one_at_a_time();
    for mode in [Mode::Cli, Mode::Child] {
        let (_r, m) = machine();
        m.edit_workspace(|v| v["created"] = json!("1111111111111111"));
        let state = m.paths.workspaces_dir().join(WS_ID);
        let id = {
            use std::os::unix::fs::MetadataExt;
            let md = fs::symlink_metadata(&state).unwrap();
            (md.dev(), md.ino())
        };
        pin_file_id(&state, id);
        let (state2, paths, main) = (state.clone(), m.paths.clone(), m.root.clone());
        let e = env_with(&m, move || {
            fs::remove_dir_all(&state2).unwrap();
            common::write_workspace(&paths, &main, &[(ALICE, "alice")], true);
            let p = state2.join("workspace.json");
            let mut v: Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
            v["created"] = json!("2222222222222222");
            fs::write(&p, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
        });
        let r = run(&e, WS_ID, mode);
        match mode {
            Mode::Cli => assert_eq!(r.unwrap_err(), SyncError::Stopped { line: FORGOTTEN.into(), check: "forgotten" }),
            Mode::Child => assert_eq!(r.unwrap().passes, 0),
        }
        assert!(fs::symlink_metadata(m.sp().identity).is_err(), "{mode:?}: a pass ran in the new workspace");
    }
}

#[test] // S§8.3 step 3: a record change that keeps the workspace (phase, snapshot count) still gives Same
fn record_change_with_the_same_token_runs() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    m.edit_workspace(|v| v["created"] = json!("1111111111111111"));
    let state = m.paths.workspaces_dir().join(WS_ID);
    let e = env_with(&m, move || {
        let p = state.join("workspace.json");
        let mut v: Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
        v["phase"] = json!("down");
        v["snapshot_seq"] = json!(3);
        fs::write(&p, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    });
    assert_eq!(run(&e, WS_ID, Mode::Cli).unwrap().passes, 1);
}

#[test] // a record with no token (made before this change) compares as before: a new folder with no token is the same workspace only when the inode is the same
fn record_with_no_token_compares_as_before() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    let e = env_with(&m, || {});
    assert_eq!(run(&e, WS_ID, Mode::Cli).unwrap().passes, 1);
}
