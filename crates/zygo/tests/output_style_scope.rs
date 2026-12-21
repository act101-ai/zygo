use std::process::Command;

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
