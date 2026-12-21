use std::process::Command;

#[test]
fn output_style_round_trip() {
    for agent in ["claude-code", "opencode"] {
        let mut launch = zygo_workspace::state::Launch::new(agent.parse().unwrap());
        launch.pane_output_style = Some("pane:style".into());
        launch.output_style = Some("flag:style".into());
        let saved = serde_json::to_vec(&launch).unwrap();
        let restored: zygo_workspace::state::Launch = serde_json::from_slice(&saved).unwrap();
        assert_eq!(restored.pane_output_style.as_deref(), Some("pane:style"));
        assert_eq!(restored.output_style.as_deref(), Some("flag:style"));
    }
    for client in ["claude", "opencode"] {
        let out = Command::new(env!("CARGO_BIN_EXE_zygo")).args([client, "--output-style", "invalid"]).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains("--output-style"));
    }
    output_style_session_verb();
}

#[cfg(unix)]
#[test]
fn output_style_round_trip_claude_proxy() {
    recording_style_resume("claude", "proxy");
}
#[cfg(unix)]
#[test]
fn output_style_round_trip_claude_local() {
    recording_style_resume("claude", "local-only");
}
#[cfg(unix)]
#[test]
fn output_style_round_trip_opencode_proxy() {
    recording_style_resume("opencode", "proxy");
}
#[cfg(unix)]
#[test]
fn output_style_round_trip_opencode_local() {
    recording_style_resume("opencode", "local-only");
}

#[test]
fn output_style_session_verb() {
    let dir = tempfile::tempdir().unwrap();
    let session = dir.path().join("session");
    std::fs::create_dir(&session).unwrap();
    let path = session.join("overrides.json");
    std::fs::write(&path, r#"{"transport":"local-only","output_style":"none"}"#).unwrap();
    let run = |value: &str| {
        Command::new(env!("CARGO_BIN_EXE_zygo"))
            .args(["output-style", value])
            .env("ZYGO_SESSION_DIR", &session)
            .env("HOME", dir.path())
            .env("ZYGO_URL", "http://127.0.0.1:1")
            .output()
            .unwrap()
    };
    let before = std::fs::read(&path).unwrap();
    assert!(!run("invalid").status.success());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let out = run("market:plugin:style");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["transport"], "local-only");
    assert_eq!(saved["output_style"], "market:plugin:style");
    assert!(run("none").status.success());
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["output_style"], "none");
    assert_eq!(saved["transport"], "local-only");
}

#[cfg(unix)]
fn recording_style_resume(client: &str, transport: &str) {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let id = if client == "claude" { "12345678-1234-1234-1234-123456789abc" } else { "ses_style123" };
    let payload = if client == "claude" {
        format!(r#"{{"session_id":"{id}","source":"startup"}}"#)
    } else {
        format!(r#"{{"input":{{"sessionID":"{id}"}},"output":{{}}}}"#)
    };
    let script = format!(
        "#!/bin/sh\nset -e\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\n\
         printf '%s' '{payload}' | '{zygo}' hook session-start >/dev/null\n\
         if [ \"$RECORD\" = first ]; then '{zygo}' output-style none; else cp \"$ZYGO_SESSION_DIR/overrides.json\" '{root}/resumed'; fi\n",
        zygo = env!("CARGO_BIN_EXE_zygo"),
        root = root.display()
    );
    let agent = bin.join(client);
    std::fs::write(&agent, script).unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    for resume in [false, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
        cmd.args([client, "--transport", transport]);
        if resume {
            cmd.args(["--", if client == "claude" { "--resume" } else { "--session" }, id]);
        } else if client == "claude" {
            cmd.args(["--", "--session-id", id]);
        }
        let out = cmd
            .env_clear()
            .current_dir(root)
            .env("HOME", root)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_CACHE_HOME", root.join("cache"))
            .env("XDG_STATE_HOME", root.join("state"))
            .env("RECORD", if resume { "resume" } else { "first" })
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("resumed")).unwrap()).unwrap();
    assert_eq!(saved["output_style"], "none");
}
