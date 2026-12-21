#[cfg(unix)]
mod common;

use std::process::Command;
use zygo_core::{session_dir::SessionDir, session_view::SessionView, Transport};

#[cfg(unix)]
#[test]
fn local_member_replay() {
    use common::workspace::{Guarded, Harness, WS_ID};
    use zygo_workspace::state::{MemberRecord, Pane, PaneKind};

    let h = Harness::no_tmux();
    h.config("[user]\ntransport = \"local-only\"");
    let agent = "claude-code".parse().unwrap();
    let overrides = serde_json::json!({"learn_capture": true, "redaction_content": false});
    let mut member = MemberRecord::new(agent);
    member.overrides = Some(overrides.clone());
    let key = "kaaaaaaaa";
    h.seed(WS_ID, &mut |w| {
        w.panes = vec![Pane { key: key.into(), cwd: h.repo(), kind: PaneKind::Agent(agent), ..Default::default() }];
        w.members.insert(key.into(), member.clone());
    });
    let (out, mut env) = h.stub(agent, "replay");
    let control = h.root().join("control");
    env.push(("ZYGO_STUB_CONTROL", control.clone().into()));
    let extra: Vec<_> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let mut child = Guarded::spawn(h.zygo(&["ws", "run", "--ws-id", WS_ID, "--pane", key], &extra));
    let start = std::time::Instant::now();
    while !control.join("done").exists() && start.elapsed() < std::time::Duration::from_secs(8) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let agent_env: serde_json::Value = serde_json::from_slice(&std::fs::read(out.join("env.json")).unwrap()).unwrap();
    let session = std::path::PathBuf::from(agent_env["ZYGO_SESSION_DIR"].as_str().unwrap());
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(session.join("overrides.json")).unwrap()).unwrap();
    let view = SessionView::load(&SessionDir::new(session.clone())).unwrap();
    let log = std::fs::read_to_string(session.join("session.log")).unwrap_or_default();
    let record = h.store(WS_ID).read().unwrap().unwrap().members[key].clone();
    common::stub_control(&control, "exit 0").unwrap();
    assert!(child.wait("ws run").success());
    assert_eq!(saved, overrides);
    assert_eq!(view.transport, Transport::LocalOnly);
    assert!(view.learn_capture);
    assert!(!log.contains("session settings:"), "{log}");
    assert_eq!(record.overrides.as_ref(), Some(&overrides));
    assert_eq!(record.zygo_session.as_deref(), agent_env["ZYGO_SESSION"].as_str());
}

#[test]
fn local_controls_refuse_proxy_settings_without_writes() {
    let root = tempfile::tempdir().unwrap();
    let session = root.path().join(".cache/zygo/sessions/localtest");
    std::fs::create_dir_all(&session).unwrap();
    SessionView { session: "localtest".into(), transport: Transport::LocalOnly, ..Default::default() }
        .save(&SessionDir::new(session.clone()))
        .unwrap();
    let overrides = session.join("overrides.json");
    std::fs::write(&overrides, b"{}\n").unwrap();
    let config = root.path().join(".config/zygo/config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(&config, b"# unchanged\n").unwrap();
    for args in [vec!["compact", "off"], vec!["redaction", "content", "off", "--save"], vec!["learn", "capture", "off", "--save"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
            .args(&args)
            .env("HOME", root.path())
            .env("XDG_CONFIG_HOME", root.path().join("config"))
            .env("XDG_CACHE_HOME", root.path().join("cache"))
            .env("ZYGO_SESSION", "localtest")
            .env("ZYGO_SESSION_DIR", &session)
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && error.contains("local-only"), "{args:?}: {error}");
        assert_eq!(std::fs::read(&overrides).unwrap(), b"{}\n");
        assert_eq!(std::fs::read(&config).unwrap(), b"# unchanged\n");
    }
}

#[test]
fn local_status_reports_known_state() {
    let root = tempfile::tempdir().unwrap();
    let session = root.path().join("session");
    std::fs::create_dir(&session).unwrap();
    SessionView { session: "local-test".into(), transport: Transport::LocalOnly, ..Default::default() }
        .save(&SessionDir::new(session.clone()))
        .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["status", "--json"])
        .env("HOME", root.path())
        .env("XDG_CONFIG_HOME", root.path().join("config"))
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("ZYGO_SESSION", "local-test")
        .env("ZYGO_SESSION_DIR", &session)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["transport"], "local-only");
    assert_eq!(value["session"], "local-test");
    assert_eq!(value["client"], "claude-code");
    for field in ["spend", "context", "savings", "quota"] {
        assert!(value.get(field).is_none(), "{field}: {value}");
    }
    let text = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .arg("status")
        .env("HOME", root.path())
        .env("XDG_CONFIG_HOME", root.path().join("config"))
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("ZYGO_SESSION", "local-test")
        .env("ZYGO_SESSION_DIR", &session)
        .output()
        .unwrap();
    assert!(text.status.success());
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.contains("transport: local-only"), "{text}");
    assert!(text.contains("session: local-test"), "{text}");
    assert!(!text.contains("unreachable"), "{text}");
}

#[test]
fn local_legacy_proxy_without_endpoint_is_not_local() {
    let root = tempfile::tempdir().unwrap();
    let session = root.path().join("session");
    std::fs::create_dir(&session).unwrap();
    let mut view = serde_json::to_value(SessionView { session: "old".into(), ..Default::default() }).unwrap();
    view.as_object_mut().unwrap().remove("transport");
    std::fs::write(session.join("view.json"), serde_json::to_vec(&view).unwrap()).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["status", "--json"])
        .env("HOME", root.path())
        .env("XDG_CONFIG_HOME", root.path().join("config"))
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("ZYGO_SESSION", "old")
        .env("ZYGO_SESSION_DIR", &session)
        .output()
        .unwrap();
    assert!(out.status.success());
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["transport"], "proxy");
    assert!(value["session"].as_str().unwrap().contains("unreachable"), "{value}");
}
