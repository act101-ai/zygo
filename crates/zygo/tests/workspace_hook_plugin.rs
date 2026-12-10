//! PH-23: `zygo hook workspace --event <event>` runs the hook `workspace` of the plugin `zygo-workspace` of the default
//! set (built from `plugins/` by `sh scripts/build-plugins.sh`). The core keeps `--event`, the event list, the `/zygo:`
//! consume rule of a prompt line and the reply form: a JSON object of the client contract, the plain delivery line of
//! the `message` event (FX-33), and an error text that is the one stderr line of C6. Unix only: the member hooks need
//! tmux (OP5) and the state locks of unix.
#![cfg(unix)]

mod common;

use std::collections::BTreeMap;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
use zygo_core::Agent;
use zygo_workspace::activity;
use zygo_workspace::state::{MemberRecord, MemberState, Phase, Store};

const ID: &str = "0123456789abcdef";
const KEY: &str = "kaaaaaaaa";
const SID: &str = "01JTESTSESSIONAAAAAAAAAAAA";
const S5: Duration = Duration::from_secs(5);

struct Rig {
    home: TempDir,
    paths: Paths,
    dir: SessionDir,
}

/// A home with the default set, and a member session of `agent` with mail `mail` whose `plugins.json` holds the
/// default set, as a launch writes it.
fn rig(agent: &str, mail: bool) -> Rig {
    let home = TempDir::new().unwrap();
    let paths = common::home_paths(home.path());
    zygo_plugins::testing::install_default_set(&paths).unwrap();
    let dir = SessionDir::new(paths.sessions_dir.join(SID));
    dir.create().unwrap();
    let ws = ViewWorkspace { member: Member { ws_id: ID.into(), pane: KEY.into(), ..Default::default() }, ..Default::default() };
    let agent: Agent = agent.parse().unwrap();
    SessionView { session: SID.into(), agent, main_role: "lead".into(), workspace: Some(ws), mail, ..Default::default() }.save(&dir).unwrap();
    let set: ActiveSet = zygo_plugins::testing::default_set_active(&paths, &[]).unwrap();
    set.save(&dir).unwrap();
    Rig { home, paths, dir }
}

/// `workspace.json` of the member `KEY` in phase `phase`, with the record `rec`.
fn state(r: &Rig, phase: Phase, rec: MemberRecord) -> Store {
    let store = Store::open(&r.paths, ID);
    let t = r.home.path().to_path_buf();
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

fn running(agent: &str, agent_session: Option<&str>) -> MemberRecord {
    let mut m = MemberRecord::new(agent.parse::<Agent>().unwrap());
    m.state = MemberState::Running;
    m.zygo_session = Some(SID.into());
    m.agent_session = agent_session.map(str::to_string);
    m
}

/// Moves the state folder that the test wrote (`Paths::state_dir` of the test process reads the test's own `HOME`, so
/// it is `<data_dir>/state`) to the state folder of the zygo run (`HOME` is the rig's home: `.local/state/zygo`). The
/// files keep their inodes, so a lock that the test holds stays held.
fn move_state(r: &Rig) {
    let to = r.home.path().join(".local/state/zygo/workspaces");
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::rename(r.paths.workspaces_dir(), &to).unwrap();
}

/// `zygo hook workspace --agent <agent> --event <event>` with `stdin`, in the member session of `r`.
fn hook(r: &Rig, agent: &str, event: &str, stdin: &Value) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    common::scratch_home(&mut cmd, r.home.path());
    cmd.args(["hook", "workspace", "--agent", agent, "--event", event])
        .env("ZYGO_SESSION_DIR", &r.dir.root)
        .env("ZYGO_WORKSPACE", ID)
        .env("PATH", r.home.path().join("bin"))
        .env_remove("ZYGO_AGENT")
        .env_remove("TMUX")
        .current_dir(r.home.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    common::write_stdin(child.stdin.take().unwrap(), stdin.to_string().as_bytes());
    child.wait_with_output().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// The session log of `r`, and the `errors.log` of the workspace, for the failure text of a test.
fn log(r: &Rig) -> String {
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap_or_default();
    format!("\nsession.log:\n{}errors.log:\n{}", read(r.dir.log()), read(r.paths.workspaces_dir().join(ID).join("errors.log")))
}

fn busy(dir: &SessionDir) -> bool {
    activity::read(dir).unwrap().busy
}

fn put_new(paths: &Paths, n: usize) {
    let new = zygo_workspace::mail::mail_dir(paths, ID).join(KEY).join("new");
    std::fs::create_dir_all(&new).unwrap();
    for i in 0..n {
        std::fs::write(new.join(format!("01J{i:023}.json")), "{}").unwrap();
    }
}

#[test] // W§9.2: an `Agent` call while `down` drains and holds `op.lock` gets the deny JSON of the plugin
fn the_plugin_hook_denies_an_agent_call_while_down_drains() {
    let r = rig("claude-code", false);
    let store = state(&r, Phase::Draining, running("claude-code", None));
    let _op = store.op_lock().unwrap();
    move_state(&r);
    let o = hook(&r, "claude-code", "pre-tool", &json!({"hook_event_name": "PreToolUse", "tool_name": "Agent", "tool_input": {}}));
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let out: Value = serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {:?} {}{}", text(&o.stdout), text(&o.stderr), log(&r)));
    assert_eq!(
        out,
        json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": "zygo: workspace is draining for down; finish your turn"}})
    );
}

#[test] // FX-33: the OpenCode `message` call of the recorded main session gets the delivery line as plain text
fn the_message_event_gives_the_plain_delivery_line() {
    let r = rig("opencode", true);
    state(&r, Phase::Up, running("opencode", Some("ses_1")));
    put_new(&r.paths, 2);
    move_state(&r);
    let o = hook(&r, "opencode", "message", &json!({"sessionID": "ses_1"}));
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_eq!(text(&o.stdout), "zygo: 2 new messages; read them with mail_read", "{}{}", text(&o.stderr), log(&r));
    assert_eq!(text(&o.stderr), "");
    // The ids are offered (M§7.2, FX-35): the plugin wrote `mail-offered.json` in the session folder.
    let offered: Vec<String> = serde_json::from_slice(&std::fs::read(r.dir.root.join("mail-offered.json")).unwrap()).unwrap();
    assert_eq!(offered.len(), 2);
}

#[test] // W§9.1, D4, R1: a main-loop prompt starts a turn; a `/zygo:` line that the core dispatcher consumes does not
fn a_prompt_starts_a_turn_and_a_consumed_line_does_not() {
    let r = rig("claude-code", false);
    state(&r, Phase::Up, running("claude-code", None));
    move_state(&r);
    let o = hook(&r, "claude-code", "prompt", &json!({"hook_event_name": "UserPromptSubmit", "prompt": "/zygo:status"}));
    assert_eq!((o.status.code(), text(&o.stdout), text(&o.stderr)), (Some(0), String::new(), String::new()));
    assert!(!r.dir.activity_json().exists(), "a consumed line changed activity.json");
    let o = hook(&r, "claude-code", "prompt", &json!({"hook_event_name": "UserPromptSubmit", "prompt": "hello"}));
    assert_eq!((o.status.code(), text(&o.stdout), text(&o.stderr)), (Some(0), String::new(), String::new()));
    assert!(busy(&r.dir));
}

#[test] // the core keeps the event list: an unknown event is the one stderr line of C6, exit 0
fn an_unknown_event_is_one_error_line() {
    let r = rig("claude-code", false);
    let o = hook(&r, "claude-code", "frob", &json!({}));
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(text(&o.stdout), "");
    assert_eq!(text(&o.stderr), "zygo hook: workspace: unknown event \"frob\"\n");
}

#[test] // an error of the plugin hook (a refused session folder, D2) is the one stderr line of C6, exit 0
fn an_error_of_the_plugin_hook_is_one_error_line() {
    let r = rig("claude-code", false);
    // The session folder is a link to the real one: `plugins.json` reads through it, the plugin refuses it.
    let link = r.home.path().join("link");
    std::os::unix::fs::symlink(&r.dir.root, &link).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    common::scratch_home(&mut cmd, r.home.path());
    let o = cmd
        .args(["hook", "workspace", "--agent", "claude-code", "--event", "stop"])
        .env("ZYGO_SESSION_DIR", &link)
        .env("PATH", r.home.path().join("bin"))
        .current_dir(r.home.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .and_then(|mut c| {
            common::write_stdin(c.stdin.take().unwrap(), b"{}");
            c.wait_with_output()
        })
        .unwrap();
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(text(&o.stdout), "");
    assert_eq!(text(&o.stderr), format!("zygo hook: {}: session folder is a link\n", link.display()));
}

/// `zygo hook workspace` with the arguments `args` and the session folder variable `sd` (none: not set).
fn raw_hook(r: &Rig, args: &[&str], sd: Option<&std::ffi::OsStr>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    common::scratch_home(&mut cmd, r.home.path());
    cmd.args(["hook", "workspace"]).args(args).env_remove("ZYGO_SESSION_DIR").env_remove("ZYGO_AGENT").env_remove("TMUX");
    if let Some(sd) = sd {
        cmd.env("ZYGO_SESSION_DIR", sd);
    }
    cmd.env("PATH", r.home.path().join("bin")).current_dir(r.home.path()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    common::write_stdin(child.stdin.take().unwrap(), b"{}");
    child.wait_with_output().unwrap()
}

#[test] // the core keeps `--event`: a call with no event is the one stderr line of C6, exit 0
fn a_call_with_no_event_is_one_error_line() {
    let r = rig("claude-code", false);
    let o = raw_hook(&r, &["--agent", "claude-code"], Some(r.dir.root.as_os_str()));
    assert_eq!((o.status.code(), text(&o.stdout)), (Some(0), String::new()));
    assert_eq!(text(&o.stderr), "zygo hook: workspace: --event is required\n");
}

#[test] // the core keeps the folder variable: none or an empty one gives no output, no log and no write
fn no_or_empty_session_folder_variable_gives_nothing() {
    let r = rig("claude-code", false);
    for sd in [None, Some(std::ffi::OsStr::new(""))] {
        let o = raw_hook(&r, &["--agent", "claude-code", "--event", "prompt"], sd);
        assert_eq!((o.status.code(), text(&o.stdout), text(&o.stderr)), (Some(0), String::new(), String::new()), "{sd:?}");
    }
    assert!(!r.dir.activity_json().exists() && !r.dir.log().exists());
}

#[test] // the core refuses a member session that has no readable `plugins.json`: the member hook did not run
fn a_member_session_with_no_plugin_set_is_one_error_line() {
    let r = rig("claude-code", false);
    std::fs::remove_file(r.dir.plugins_json()).unwrap();
    let o = hook(&r, "claude-code", "prompt", &json!({"hook_event_name": "UserPromptSubmit", "prompt": "hello"}));
    assert_eq!((o.status.code(), text(&o.stdout)), (Some(0), String::new()));
    assert_eq!(text(&o.stderr), "zygo hook: workspace: this member session has no readable plugins.json; the member hook did not run\n");
    assert!(!r.dir.activity_json().exists(), "the member hook ran");
}
