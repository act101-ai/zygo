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
