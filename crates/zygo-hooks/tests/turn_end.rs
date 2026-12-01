//! K§6.1.2 concern 8 (CC-8): the main-loop `stop` of a member with unannounced mail schedules try 1 of the mail wake
//! only for a client whose turn end has no Stop block (M§7.1, M§7.3; FX-35 F4). Each expected value is the behavior of
//! the CC-8 parent (the code of `c96f9d15`). Unix only, as `workspace.rs`: workspaces need tmux (OP5).
#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
use zygo_core::Agent;
use zygo_hooks::workspace::{self, TurnWake};
use zygo_workspace::mail::mail_dir;
use zygo_workspace::mail::wake::Outcome;
use zygo_workspace::state::{MemberRecord, Phase, Store, Workspace};

const ID: &str = "0123456789abcdef";
const KEY: &str = "kaaaaaaaa";
const SID: &str = "01JTESTSESSIONAAAAAAAAAAAA";

fn paths(p: &Path) -> Paths {
    Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    }
}

/// The session folders of each wake that a hook scheduled; a wake run here fails the test (a `stop` only schedules).
#[derive(Default)]
struct Scheduled(Mutex<Vec<PathBuf>>);

impl TurnWake for Scheduled {
    fn wake(&self, _: &Paths, _: &Workspace, _: &str, _: &zygo_config::MailConfig, _: SystemTime, _: u8) -> Outcome {
        panic!("a stop ran a wake");
    }
    fn schedule(&self, _: &Workspace, session_dir: &Path) -> anyhow::Result<()> {
        self.0.lock().unwrap().push(session_dir.to_path_buf());
        Ok(())
    }
}

/// A live member of client `id` with mail on, in phase `up`, with two unannounced messages in `new/`; gives the temp
/// folder, the paths and the session folder.
fn member_with_mail(id: &str) -> (TempDir, Paths, SessionDir) {
    let agent: Agent = id.parse().unwrap();
    let t = TempDir::new().unwrap();
    let paths = paths(t.path());
    let dir = SessionDir::new(paths.sessions_dir.join(SID));
    dir.create().unwrap();
    let marker = ViewWorkspace { member: Member { ws_id: ID.into(), pane: KEY.into(), ..Default::default() }, ..Default::default() };
    SessionView { session: SID.into(), agent, main_role: "lead".into(), workspace: Some(marker), mail: true, ..Default::default() }
        .save(&dir)
        .unwrap();
    let root = t.path().to_path_buf();
    let mut m = MemberRecord::new(agent);
    m.zygo_session = Some(SID.into());
    Store::open(&paths, ID)
        .update(Duration::from_secs(5), &mut |w| {
            w.name = "app".into();
            w.tmux_session = "zygo-app".into();
            w.common_dir = root.join("app/.git");
            w.main_root = root.join("app");
            w.loadout = "solo".into();
            w.phase = Phase::Up;
            w.members = BTreeMap::from([(KEY.to_string(), m.clone())]);
            Ok(())
        })
        .unwrap();
    let new = mail_dir(&paths, ID).join(KEY).join("new");
    fs::create_dir_all(&new).unwrap();
    for i in 0..2 {
        fs::write(new.join(format!("01J{i:023}.json")), "{}").unwrap();
    }
    (t, paths, dir)
}

/// The `stop` event with `payload` through the hook, with the recording wake `w`.
fn stop(paths: &Paths, dir: &SessionDir, payload: Value, w: &Scheduled) -> Option<String> {
    let zygo = PathBuf::from("/dev/null/zygo");
    let env = zygo_mail_sync::env::Env {
        paths: paths.clone(),
        clock: Box::new(zygo_mail_sync::env::SystemClock),
        probe: Box::new(zygo_mail_sync::public::LsRemote),
        seam: Box::new(zygo_mail_sync::env::NoSeam),
        spawner: Box::new(zygo_mail_sync::spawn::ChildSpawner { zygo: zygo.clone() }),
        wake: Box::new(zygo_mail_sync::env::TmuxWake { tmux: "/dev/null/tmux".into() }),
        secret_policy: Default::default(),
    };
    let sd = dir.root.clone().into_os_string();
    let env_of = |k: &str| if k == "ZYGO_SESSION_DIR" { Some(sd.clone()) } else { None };
    workspace::run_with_wake("stop", &serde_json::to_vec(&payload).unwrap(), paths, &env_of, &zygo, None, &env, w).unwrap()
}

#[test]
fn a_stop_with_a_stop_block_schedules_no_wake() {
    let (_t, paths, dir) = member_with_mail("claude-code");
    let w = Scheduled::default();
    // A Claude Code `Stop` that is already a forced continuation: no block, the turn ends.
    let payload = json!({"session_id": "00000000-0000-4000-8000-000000000001", "hook_event_name": "Stop", "stop_hook_active": true});
    assert_eq!(stop(&paths, &dir, payload, &w), None);
    assert!(w.0.lock().unwrap().is_empty());
}

#[test]
fn a_stop_with_no_stop_block_schedules_one_wake_of_the_live_session() {
    let (_t, paths, dir) = member_with_mail("opencode");
    let w = Scheduled::default();
    assert_eq!(stop(&paths, &dir, json!({"sessionID": "ses_A", "cwd": "/repo"}), &w), None);
    assert_eq!(*w.0.lock().unwrap(), vec![dir.root.clone()]);
}

#[test] // automatic enlistment E§5.7: a direct member has no pane, so its turn end schedules no wake
fn enlist_opencode_turn_end_schedules_no_wake_for_a_direct_member() {
    let (_t, paths, dir) = member_with_mail("opencode");
    // The member of `member_with_mail` made direct: the record and the view marker (E§6).
    Store::open(&paths, ID)
        .update(Duration::from_secs(5), &mut |w| {
            w.members.get_mut(KEY).unwrap().direct = true;
            Ok(())
        })
        .unwrap();
    let sd = SessionDir::new(dir.root.clone());
    let mut view = SessionView::load(&sd).unwrap();
    view.workspace.as_mut().unwrap().member.direct = true;
    view.save(&sd).unwrap();
    let w = Scheduled::default();
    assert_eq!(stop(&paths, &dir, json!({"sessionID": "ses_A", "cwd": "/repo"}), &w), None);
    assert!(w.0.lock().unwrap().is_empty());
}
