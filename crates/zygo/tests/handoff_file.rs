use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use zygo_core::{session_dir::SessionDir, session_view::SessionView, Agent};

fn command(home: &Path, sd: &SessionDir) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    cmd.env_clear()
        .env("HOME", home)
        .env("LOCALAPPDATA", home)
        .env("APPDATA", home)
        .env("ZYGO_CONFIG", home.join("config.toml"))
        .env("ZYGO_SESSION_DIR", &sd.root)
        .current_dir(home);
    cmd
}

fn startup(home: &Path, sd: &SessionDir, input: Value) {
    let mut child = command(home, sd)
        .args(["hook", "session-start", "--agent", "claude-code"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn startup_tracks_only_the_main_conversation_including_clear() {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("config.toml"), "").unwrap();
    let sd = SessionDir::new(home.path().join("session"));
    sd.create().unwrap();
    SessionView { session: "S1".into(), agent: Agent::DEFAULT, main_role: "lead".into(), ..Default::default() }.save(&sd).unwrap();
    let event = |id: &str| json!({"hook_event_name": "SessionStart", "session_id": id, "source": "startup"});
    let mut worker = event("worker");
    worker["agent_id"] = json!("worker-agent");
    startup(home.path(), &sd, worker.clone());
    assert_eq!(sd.handoff_main().unwrap(), None);
    startup(home.path(), &sd, event("main-one"));
    assert_eq!(sd.handoff_main().unwrap().as_deref(), Some("main-one"));
    startup(home.path(), &sd, worker);
    assert_eq!(sd.handoff_main().unwrap().as_deref(), Some("main-one"));
    let mut clear = event("main-two");
    clear["source"] = json!("clear");
    startup(home.path(), &sd, clear);
    assert_eq!(sd.handoff_main().unwrap().as_deref(), Some("main-two"));
    assert!(!sd.root.join("handoff.md").exists());
}

#[test]
fn private_handoff_command_exists() {
    let home = tempfile::tempdir().unwrap();
    let sd = SessionDir::new(home.path().join("session"));
    let output = command(home.path(), &sd).args(["handoff-file", "--help"]).output().expect("run zygo");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
