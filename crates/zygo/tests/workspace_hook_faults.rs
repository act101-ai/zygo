//! ML-2: `zygo hook workspace --event <event>` with the built default set. The hook gives its reply inside its host
//! limit when each bounded wait of one call runs long (PH§6.5, D43), and it reports each refused input as the one
//! stderr line of C6 (W§9.1, W-C1): a relative, linked or not-folder `ZYGO_SESSION_DIR`, a member session with no
//! `plugins.json`, and a mail folder that cannot be read. Unix only: the member hooks need tmux (OP5).
#![cfg(unix)]

mod common;

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
use zygo_core::Agent;
use zygo_workspace::state::{MemberRecord, MemberState, Phase, Store};

const ID: &str = "0123456789abcdef";
const KEY: &str = "kaaaaaaaa";
const SID: &str = "01JTESTSESSIONAAAAAAAAAAAA";
const S5: Duration = Duration::from_secs(5);
/// The host limit of the hook `workspace` (`plugins/zygo-workspace/zygo/plugin.toml`).
const LIMIT: Duration = Duration::from_millis(4500);

struct Rig {
    home: TempDir,
    paths: Paths,
    dir: SessionDir,
}

/// A home with the default set and a member session of `agent` with mail `mail`, whose `plugins.json` holds the default
/// set, as a launch writes it. The usage store exists with its tables, so a fault of the plugin is counted.
fn rig(agent: &str, mail: bool) -> Rig {
    let home = TempDir::new().unwrap();
    let paths = common::home_paths(home.path());
    zygo_plugins::testing::install_default_set(&paths).unwrap();
    let dir = SessionDir::new(paths.sessions_dir.join(SID));
    dir.create().unwrap();
    let ws = ViewWorkspace { member: Member { ws_id: ID.into(), pane: KEY.into(), ..Default::default() }, ..Default::default() };
    let agent: Agent = agent.parse().unwrap();
    SessionView { session: SID.into(), agent, main_role: "lead".into(), workspace: Some(ws), mail, ..Default::default() }.save(&dir).unwrap();
    zygo_plugins::testing::default_set_active(&paths, &[]).unwrap().save(&dir).unwrap();
    std::fs::create_dir_all(paths.usage_db.parent().unwrap()).unwrap();
    zygo_usage::Store::open(&paths.usage_db).unwrap();
    Rig { home, paths, dir }
}

/// `workspace.json` of the member `KEY` in phase `Up`, with the record `rec`.
fn state(r: &Rig, rec: MemberRecord) {
    let t = r.home.path().to_path_buf();
    Store::open(&r.paths, ID)
        .update(S5, &mut |w| {
            w.name = "app".into();
            w.tmux_session = "zygo-app".into();
            w.common_dir = t.join("app/.git");
            w.main_root = t.join("app");
            w.loadout = "solo".into();
            w.phase = Phase::Up;
            w.members = BTreeMap::from([(KEY.to_string(), rec.clone())]);
            Ok(())
        })
        .unwrap();
    // `Paths::state_dir` of the test process reads the test's own `HOME`: the folder moves to the state folder of the
    // zygo run.
    let to = r.home.path().join(".local/state/zygo/workspaces");
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::rename(r.paths.workspaces_dir(), &to).unwrap();
}

fn running(agent: &str) -> MemberRecord {
    let mut m = MemberRecord::new(agent.parse::<Agent>().unwrap());
    m.state = MemberState::Running;
    m.zygo_session = Some(SID.into());
    m
}

/// The mail folder of the member under the state folder of the zygo run.
fn mail_member_dir(r: &Rig) -> std::path::PathBuf {
    r.home.path().join(".local/state/zygo/workspaces").join(ID).join("mail").join(KEY)
}

fn put_new(r: &Rig, n: usize) {
    let new = mail_member_dir(r).join("new");
    std::fs::create_dir_all(&new).unwrap();
    for i in 0..n {
        std::fs::write(new.join(format!("01J{i:023}.json")), "{}").unwrap();
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// `zygo hook workspace --agent <agent> --event <event>` with `stdin`; `ZYGO_SESSION_DIR` is `session_dir`; `bin` is
/// the `PATH`. Returns the output and the time the call took.
fn hook_in(r: &Rig, session_dir: &OsStr, agent: &str, event: &str, stdin: &Value) -> (Output, Duration) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    common::scratch_home(&mut cmd, r.home.path());
    cmd.args(["hook", "workspace", "--agent", agent, "--event", event])
        .env("ZYGO_SESSION_DIR", session_dir)
        .env("PATH", r.home.path().join("bin"))
        .env_remove("ZYGO_AGENT")
        .env_remove("ZYGO_WORKSPACE")
        .env_remove("TMUX")
        .current_dir(r.home.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let t0 = Instant::now();
    let mut child = cmd.spawn().unwrap();
    common::write_stdin(child.stdin.take().unwrap(), stdin.to_string().as_bytes());
    let out = child.wait_with_output().unwrap();
    (out, t0.elapsed())
}

fn hook(r: &Rig, agent: &str, event: &str, stdin: &Value) -> Output {
    hook_in(r, r.dir.root.as_os_str(), agent, event, stdin).0
}

/// The call refused its input: exit 0, no stdout and exactly one stderr line that holds `needle`.
fn assert_one_error_line(o: &Output, needle: &str) {
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_eq!(text(&o.stdout), "");
    let err = text(&o.stderr);
    assert!(err.starts_with("zygo hook: ") && err.ends_with('\n') && err.matches('\n').count() == 1, "not one error line: {err:?}");
    assert!(err.contains(needle), "{err:?} does not hold {needle:?}");
}

fn stop_input() -> Value {
    json!({"hook_event_name": "Stop", "stop_hook_active": false})
}

#[test] // [plugin-host:100] a relative `ZYGO_SESSION_DIR` is one error line, as the old core hook gave it (W§9.1, C6)
fn a_relative_session_folder_is_one_error_line() {
    let r = rig("claude-code", false);
    let o = hook_in(&r, OsStr::new("sessions/x"), "claude-code", "stop", &stop_input()).0;
    assert_one_error_line(&o, "ZYGO_SESSION_DIR is not an absolute path: sessions/x");
}

#[test] // [plugin-host:100] a session folder that is not a folder is one error line
fn a_session_folder_that_is_a_file_is_one_error_line() {
    let r = rig("claude-code", false);
    let file = r.home.path().join("a-file");
    std::fs::write(&file, "x").unwrap();
    let o = hook_in(&r, file.as_os_str(), "claude-code", "stop", &stop_input()).0;
    assert_one_error_line(&o, "session folder is not a folder");
}

#[test] // [plugin-host:100] a session folder that is a link is one error line, also when it holds no `plugins.json`
fn a_session_folder_that_is_a_link_is_one_error_line() {
    let r = rig("claude-code", false);
    std::fs::remove_file(r.dir.plugins_json()).unwrap();
    let link = r.home.path().join("link");
    std::os::unix::fs::symlink(&r.dir.root, &link).unwrap();
    let o = hook_in(&r, link.as_os_str(), "claude-code", "stop", &stop_input()).0;
    assert_one_error_line(&o, "session folder is a link");
}

#[test] // [plugin-host:100] a member session with no `plugins.json` is one error line
fn a_member_session_with_no_plugins_json_is_one_error_line() {
    let r = rig("claude-code", false);
    state(&r, running("claude-code"));
    std::fs::remove_file(r.dir.plugins_json()).unwrap();
    let o = hook(&r, "claude-code", "stop", &stop_input());
    assert_one_error_line(&o, "plugins.json");
}

#[test] // no hook decision changes: a session that is no member, with no `plugins.json`, still gives no output
fn a_session_with_no_member_view_and_no_plugins_json_gives_nothing() {
    let r = rig("claude-code", false);
    SessionView { session: SID.into(), main_role: "lead".into(), ..Default::default() }.save(&r.dir).unwrap();
    std::fs::remove_file(r.dir.plugins_json()).unwrap();
    let o = hook(&r, "claude-code", "stop", &stop_input());
    assert_eq!((o.status.code(), text(&o.stdout), text(&o.stderr)), (Some(0), String::new(), String::new()));
}

#[test] // [plugin-host:100] a mail folder that cannot be read is one error line, M-C1 (C6)
fn a_mail_read_error_is_one_error_line() {
    let r = rig("claude-code", true);
    state(&r, running("claude-code"));
    // `new` is a file, so reading the folder fails with an error that is not "missing".
    std::fs::create_dir_all(mail_member_dir(&r)).unwrap();
    std::fs::write(mail_member_dir(&r).join("new"), "x").unwrap();
    let o = hook(&r, "claude-code", "stop", &stop_input());
    assert_one_error_line(&o, "zygo: mail: ");
}

/// A loopback server that answers each request with a proxy status after `delay`.
fn slow_status_server(delay: Duration) -> u16 {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = l.local_addr().unwrap().port();
    let body = json!({"session": SID, "profile": null, "work": null, "used_context": null, "effective_window": null, "compact": null,
        "cache_read_share": null, "expires_at": ""})
    .to_string();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let body = body.clone();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut chunk) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                std::thread::sleep(delay);
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    port
}

/// A `tmux` on the `PATH` of the hook that answers like the workspace's server and takes `pause` seconds for each call.
fn slow_tmux(r: &Rig, pause: &str) {
    let bin = r.home.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let calls = r.home.path().join("tmux-calls").display().to_string();
    // The `PATH` of the hook holds only `bin`, so the stub names `sleep` by its path.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let sleep = std::env::split_paths(&path).map(|d| d.join("sleep")).find(|p| p.is_file()).expect("sleep on PATH").display().to_string();
    let body = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{calls}'\n{sleep} {pause}\ncase \"$*\" in\n*-V*|*--version*) echo 'tmux 3.4';;\n*list-panes*) printf '%s\\n' \
         '1|w|1|l|80|24|1|0|%1|0|1|{KEY}|/tmp';;\n*'show-options -p'*) echo '{KEY}';;\n*show-options*) echo '{ID}';;\nesac\n"
    );
    let t = bin.join("tmux");
    std::fs::write(&t, body).unwrap();
    std::fs::set_permissions(&t, std::fs::Permissions::from_mode(0o755)).unwrap();
    common::workspace::ready_exe(&t);
    let _ = std::fs::remove_file(r.home.path().join("tmux-calls"));
}

#[test] // [plugin-host:99] each wait of a `mail-wake` call runs long: the hook still replies and the host counts no fault
fn a_wake_with_slow_waits_replies_inside_the_host_limit_and_counts_no_fault() {
    let r = rig("opencode", true);
    state(&r, running("opencode"));
    put_new(&r, 1);
    // A live, idle session: `token`, a held `pid` lock, `activity.json` not busy, and a proxy that answers after 0.8 s
    // (the status read of 1 s), then a tmux whose calls (checks and keys) take 1.2 s each. The wake is the child `zygo
    // mail wake-own` of the plugin `zygo-mail`: it cuts each wait to its own budget, so the later tmux calls stop early.
    let d = &r.dir.root;
    std::fs::write(d.join("token"), "t").unwrap();
    std::fs::write(d.join("activity.json"), r#"{"version":1,"busy":false}"#).unwrap();
    std::fs::write(d.join("url"), format!("http://127.0.0.1:{}/", slow_status_server(Duration::from_millis(800)))).unwrap();
    let pid = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(d.join("pid")).unwrap();
    fs4::FileExt::try_lock(&pid).unwrap();
    slow_tmux(&r, "1.2");
    let (o, took) = hook_in(&r, d.as_os_str(), "opencode", "mail-wake", &json!({"try": 1}));
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_eq!(text(&o.stderr), "");
    // The scenario reached tmux: the checks of the pane and the keys are the calls that the waits are made of.
    let calls = std::fs::read_to_string(r.home.path().join("tmux-calls")).unwrap_or_default();
    let errors = std::fs::read_to_string(r.home.path().join(".local/state/zygo/workspaces").join(ID).join("errors.log")).unwrap_or_default();
    assert!(calls.lines().count() >= 2, "tmux calls: {calls:?}; errors.log: {errors:?}; session.log: {:?}", std::fs::read_to_string(r.dir.log()));
    let faults = zygo_usage::Store::open(&r.paths.usage_db).unwrap().plugin_fault_count(SID, "zygo-workspace").unwrap();
    assert_eq!(faults, 0, "the host counted a fault after {took:?}");
    assert!(took < LIMIT, "the hook ran {took:?}, the host limit is {LIMIT:?}");
}
