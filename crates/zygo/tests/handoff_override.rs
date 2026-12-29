use std::process::Command;

use zygo_core::{handoff, session_dir::SessionDir};

#[test]
fn handoff_command_is_registered() {
    let output = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["handoff", "--help"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn plain_session_override_and_invalid_values() {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("config.toml"), "").unwrap();
    let session = SessionDir::new(home.path().join("session"));
    let other = SessionDir::new(home.path().join("other"));
    session.create().unwrap();
    other.create().unwrap();
    handoff::publish(&session, Some(11), false).unwrap();
    handoff::publish(&other, Some(13), false).unwrap();
    let run = |value: &str| {
        Command::new(env!("CARGO_BIN_EXE_zygo"))
            .env_clear()
            .env("HOME", home.path())
            .env("LOCALAPPDATA", home.path())
            .env("APPDATA", home.path())
            .env("ZYGO_CONFIG", home.path().join("config.toml"))
            .env("ZYGO_SESSION_DIR", &session.root)
            .current_dir(home.path())
            .args(["handoff", value])
            .output()
            .unwrap()
    };
    let output = run("42");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(handoff::threshold(&session).unwrap(), Some(42));
    assert!(!handoff::consent(&session).unwrap());
    assert_eq!(handoff::threshold(&other).unwrap(), Some(13));
    for value in ["0", "-1", "bad"] {
        assert!(!run(value).status.success());
        assert_eq!(handoff::threshold(&session).unwrap(), Some(42));
        assert!(!handoff::consent(&session).unwrap());
    }
    assert!(run("off").status.success());
    assert_eq!(handoff::threshold(&session).unwrap(), None);
    assert!(!handoff::consent(&session).unwrap());
}
