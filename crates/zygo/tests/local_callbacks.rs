#[cfg(unix)]
mod common;

use std::process::Command;
use zygo_core::{session_dir::SessionDir, session_view::SessionView, Transport};

#[cfg(unix)]
#[test]
fn local_exit_preserves_known_details_without_usage() {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::{Arc, Mutex};
    use zygo_launch::client::claude_code::ClaudeCode;
    use zygo_launch::env::Env;
    use zygo_launch::launcher::AgentSession;
    use zygo_launch::{LaunchOpts, Launcher};

    let root = tempfile::tempdir().unwrap();
    let paths = common::home_paths(root.path());
    std::fs::write(&paths.config_file, "[profile.fast]\ncompact = \"200k\"\n").unwrap();
    let child = root.path().join("child");
    let record = root.path().join("session");
    std::fs::write(
        &child,
        format!("#!/bin/sh\nif [ \"$1\" = --version ]; then printf '2.1.0\\n'; else printf %s \"$ZYGO_SESSION\" > '{}'; fi\n", record.display()),
    )
    .unwrap();
    std::fs::set_permissions(&child, std::fs::Permissions::from_mode(0o755)).unwrap();
    let adapter = ClaudeCode::new(child.to_str().unwrap(), root.path().join("settings.json"), root.path().join("zygo"));
    let mut opts = LaunchOpts::new(Env(vec![("HOME".into(), root.path().into()), ("NO_COLOR".into(), "1".into())]), root.path().into(), paths);
    let mut builtin = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    builtin.remove("marketplace");
    opts.builtin = Some(builtin);
    opts.top = Some(None);
    opts.stderr_tty = Some(true);
    opts.transport = Some(Transport::LocalOnly);
    opts.profile = Some("fast".into());
    opts.agent_session = Some(AgentSession::Preassign("12345678-1234-1234-1234-123456789abc".into()));
    let output = Arc::new(Mutex::new(Vec::new()));
    opts.stderr = Some(output.clone());
    let result = Launcher::run(&adapter, opts);
    let text = String::from_utf8(output.lock().unwrap().clone()).unwrap();
    assert_eq!(result.code, 0, "{text}");
    let session = std::fs::read_to_string(record).unwrap();
    assert!(text.contains(&format!(" · {session}")), "{text}");
    assert!(text.contains("profile fast · "), "{text}");
    assert!(text.contains("resume   zygo claude --profile fast -- --resume=12345678-1234-1234-1234-123456789abc"), "{text}");
    assert!(!text.contains("usage"), "{text}");
    assert!(!text.contains("0 requests"), "{text}");
}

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

#[cfg(unix)]
#[test]
fn local_hud_ignores_proxy_cache_and_keeps_local_fields() {
    use std::time::{Duration, Instant};
    use zygo_hooks::statusline::data::collect;
    use zygo_hooks::statusline::render::Outcome;

    let root = tempfile::tempdir().unwrap();
    let paths = common::home_paths(root.path());
    let session = root.path().join("session");
    std::fs::create_dir(&session).unwrap();
    SessionView { session: "local-test".into(), transport: Transport::LocalOnly, profile: Some("fast".into()), ..Default::default() }
        .save(&SessionDir::new(session.clone()))
        .unwrap();
    std::fs::write(session.join("statusline.json"), r#"{"v":2,"outcome":"offline","status":{"at":1,"model":"cached-model","spend_usd":42.0,"main_provider_kind":"codex","quota_used_percent":25.0}}"#).unwrap();
    let env = |key: &str| (key == "ZYGO_WORK").then(|| "local-work".into());
    let data = collect(Box::new(&b"{}"[..]), &session, &paths, &env, Instant::now() + Duration::from_secs(2), &|_, _| false);
    assert!(data.status.is_none());
    assert!(data.quota.is_none());
    assert!(!data.stale);
    assert_eq!(data.outcome, Outcome::Local);
    assert_eq!(data.profile.as_deref(), Some("fast"));
    assert_eq!(data.work.as_deref(), Some("local-work"));
    let cache: serde_json::Value = serde_json::from_slice(&std::fs::read(session.join("statusline.json")).unwrap()).unwrap();
    assert_eq!(cache["retry_at"], 0, "local transport must not fetch status");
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
