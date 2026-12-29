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

fn write_handoff(home: &Path, sd: &SessionDir, input: &Value) -> std::process::Output {
    let mut child = command(home, sd).arg("handoff-file").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();
    child.wait_with_output().unwrap()
}

fn sections(graph: bool) -> Value {
    json!({
        "goal": "Complete the synthetic task", "done": "Checks pass", "constraints": "Preserve changes",
        "permissions": "No added authority", "decisions": "Use the existing branch", "assumptions": "Tests may need review",
        "repository": "scratch repository", "branch": "scratch branch", "changes": "Preserve the edit",
        "checks": "Passed: format; failed: none; not run: integration; evidence: scratch log",
        "duties": "Review the saved state", "blockers": "None", "questions": "None", "next_action": "Verify the edit",
        "graph_reentry": if graph { "Program sample, skill execute-work, reenter at task A; clear ends the run; reenter and verify saved state" } else { "No graph in use" }
    })
}

#[test]
fn installed_skill_writes_and_replaces_private_handoff() {
    let files = zygo_plugins::embedded::files();
    let skill = files.iter().find(|(path, _)| path == "skills/handoff/SKILL.md").expect("installed namespaced handoff skill");
    let instructions = std::str::from_utf8(&skill.1).unwrap();
    assert!(instructions.contains("zygo handoff-file"));
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("config.toml"), "").unwrap();
    let sd = SessionDir::new(home.path().join("session"));
    sd.create().unwrap();
    SessionView { session: "S1".into(), agent: Agent::DEFAULT, main_role: "lead".into(), ..Default::default() }.save(&sd).unwrap();
    startup(home.path(), &sd, json!({"hook_event_name": "SessionStart", "session_id": "trusted-main", "source": "startup"}));
    let mut previous_nonce = String::new();
    for graph in [true, false] {
        let input = sections(graph);
        for key in input.as_object().unwrap().keys() {
            assert!(instructions.contains(key), "skill omits {key}");
        }
        let output = write_handoff(home.path(), &sd, &input);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        let path = sd.root.join("handoff.md");
        assert_eq!(result["path"].as_str(), path.to_str());
        assert_eq!(result["session_id"], "trusted-main");
        let nonce = result["nonce"].as_str().unwrap();
        assert!(!nonce.is_empty());
        assert_ne!(nonce, previous_nonce);
        previous_nonce = nonce.to_owned();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("session_id: trusted-main"));
        assert!(text.contains(nonce));
        for (key, value) in input.as_object().unwrap() {
            assert!(text.contains(&format!("## {key}")));
            assert!(text.contains(value.as_str().unwrap()));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
        }
        assert!(!home.path().join("handoff.md").exists());
    }
    let path = sd.root.join("handoff.md");
    let before = std::fs::read(&path).unwrap();
    let mut incomplete = sections(true);
    incomplete.as_object_mut().unwrap().remove("goal");
    assert!(!write_handoff(home.path(), &sd, &incomplete).status.success());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(!std::fs::read_dir(&sd.root).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with(".handoff-")));
}

#[cfg(unix)]
#[test]
fn handoff_does_not_follow_links() {
    use std::os::unix::fs::symlink;
    let home = tempfile::tempdir().unwrap();
    let sd = SessionDir::new(home.path().join("session"));
    sd.create().unwrap();
    sd.set_handoff_main("main").unwrap();
    let target = home.path().join("outside");
    std::fs::write(&target, "preserve").unwrap();
    symlink(&target, sd.root.join("handoff.md")).unwrap();
    let output = write_handoff(home.path(), &sd, &sections(true));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "preserve");
    assert!(!std::fs::symlink_metadata(sd.root.join("handoff.md")).unwrap().file_type().is_symlink());
    let link = home.path().join("linked-session");
    symlink(&sd.root, &link).unwrap();
    let linked = SessionDir::new(link);
    assert!(!write_handoff(home.path(), &linked, &sections(true)).status.success());
    assert_eq!(std::fs::read_to_string(target).unwrap(), "preserve");
}

#[test]
fn private_handoff_command_exists() {
    let home = tempfile::tempdir().unwrap();
    let sd = SessionDir::new(home.path().join("session"));
    let output = command(home.path(), &sd).args(["handoff-file", "--help"]).output().expect("run zygo");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
