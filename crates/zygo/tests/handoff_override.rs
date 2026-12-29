use std::process::Command;
use std::time::Duration;

use zygo_core::paths::Paths;
use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
use zygo_workspace::state::{MemberRecord, MemberState, Phase, Store};

use zygo_core::{handoff, session_dir::SessionDir};

#[test]
fn manual_skill_is_not_shadowed() {
    let files = zygo_plugins::embedded::files();
    assert!(!files.iter().any(|(name, _)| name == "skills/handoff/SKILL.md"));
    assert!(!files.iter().any(|(name, _)| name == "commands/handoff.md"));
}

#[test]
fn manual_skill_passes_through_prompt_hook() {
    use std::io::Write;
    use std::process::Stdio;

    for prompt in ["/act101-skills:handoff", "/act101-skills:handoff now", "/act101-skills:handoff\nmore"] {
        let mut child =
            Command::new(env!("CARGO_BIN_EXE_zygo")).args(["hook", "prompt"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        write!(child.stdin.take().unwrap(), "{}", serde_json::json!({"hook_event_name":"UserPromptSubmit", "prompt":prompt})).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert!(output.stdout.is_empty(), "{prompt}: {}", String::from_utf8_lossy(&output.stdout));
    }
}

#[test]
fn handoff_command_is_registered() {
    let output = Command::new(env!("CARGO_BIN_EXE_zygo")).args(["handoff", "--help"]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[cfg(unix)]
#[test]
fn managed_member_stores_override_and_consent() {
    const WS: &str = "0123456789abcdef";
    const PANE: &str = "kaaaaaaaa";
    const SID: &str = "01JTESTSESSIONAAAAAAAAAAAA";
    use std::os::unix::fs::PermissionsExt;
    use zygo_workspace::state::{Pane, PaneKind};

    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    std::fs::write(root.join("config.toml"), "[profile.chosen]\nhandoff = '23'\n[[marketplace]]\nname = 'zygo'\nref = ''\n").unwrap();
    std::fs::create_dir(root.join("bin")).unwrap();
    std::fs::create_dir(root.join("claude-account")).unwrap();
    let agent = root.join("bin/claude");
    std::fs::write(&agent, "#!/bin/sh\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\nmkdir -m 700 -p \"$HOME/captured\"\ncp \"$ZYGO_SESSION_DIR/handoff-state.json\" \"$HOME/captured/\"\n").unwrap();
    std::fs::set_permissions(agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let cache_dir = root.join(".cache/zygo");
    let data_dir = root.join(".local/share/zygo");
    std::fs::create_dir_all(data_dir.join("state")).unwrap();
    std::fs::create_dir_all(root.join(".local/state")).unwrap();
    std::os::unix::fs::symlink(data_dir.join("state"), root.join(".local/state/zygo")).unwrap();
    let paths = Paths {
        config_file: root.join("config.toml"),
        sessions_dir: cache_dir.join("sessions"),
        marketplaces_dir: cache_dir.join("marketplaces"),
        plugin_store: data_dir.join("plugins"),
        approvals_file: data_dir.join("approvals.toml"),
        usage_db: data_dir.join("usage.db"),
        cache_dir,
        data_dir,
    };
    let session = SessionDir::new(root.join("session"));
    session.create().unwrap();
    SessionView {
        session: SID.into(),
        workspace: Some(ViewWorkspace { member: Member { ws_id: WS.into(), pane: PANE.into(), ..Default::default() }, ..Default::default() }),
        ..Default::default()
    }
    .save(&session)
    .unwrap();
    let store = Store::open(&paths, WS);
    let mut rec = MemberRecord::new("claude-code".parse().unwrap());
    rec.zygo_session = Some(SID.into());
    rec.state = MemberState::Running;
    rec.launch.handoff = Some("11".into());
    rec.launch.profile = Some("chosen".into());
    rec.config_dir = Some(root.join("claude-account"));
    rec.agent_session = Some("12345678-1234-1234-1234-123456789abc".into());
    rec.overrides = Some(serde_json::json!({"transport":"local-only"}));
    store
        .update(Duration::from_secs(5), &mut |w| {
            w.name = "app".into();
            w.tmux_session = "zygo-app".into();
            w.common_dir = root.join(".git");
            w.main_root = root.into();
            w.loadout = "solo".into();
            w.phase = Phase::Up;
            w.panes = vec![Pane { key: PANE.into(), cwd: root.into(), kind: PaneKind::Agent("claude-code".parse().unwrap()), ..Default::default() }];
            w.members.insert(PANE.into(), rec.clone());
            Ok(())
        })
        .unwrap();
    handoff::publish(&session, Some(11), false).unwrap();
    session.set_handoff_main("transfer-in-progress").unwrap();
    let run = |value: &str| {
        Command::new(env!("CARGO_BIN_EXE_zygo"))
            .env_clear()
            .env("HOME", root)
            .env("LOCALAPPDATA", root)
            .env("APPDATA", root)
            .env("XDG_DATA_HOME", root.join("data"))
            .env("ZYGO_CONFIG", root.join("config.toml"))
            .env("ZYGO_SESSION_DIR", &session.root)
            .current_dir(root)
            .args(["handoff", value])
            .output()
            .unwrap()
    };
    for (value, expected, consent) in [("42", Some(42), true), ("off", None, false)] {
        let out = run(value);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(handoff::threshold(&session).unwrap(), expected);
        assert_eq!(handoff::consent(&session).unwrap(), consent);
        let state = store.read().unwrap().unwrap();
        assert_eq!(state.members[PANE].handoff.as_deref(), Some(value));
        assert_eq!(state.members[PANE].launch.handoff.as_deref(), Some("11"));
        assert!(!run("bad").status.success());
        assert_eq!(handoff::threshold(&session).unwrap(), expected);
        assert_eq!(store.read().unwrap().unwrap().members[PANE].handoff.as_deref(), Some(value));
        assert_eq!(handoff::consent(&session).unwrap(), consent);
        store
            .update(Duration::from_secs(5), &mut |w| {
                w.members.get_mut(PANE).unwrap().state = MemberState::Resumable;
                Ok(())
            })
            .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
            .env_clear()
            .env("HOME", root)
            .env("XDG_DATA_HOME", root.join("data"))
            .env("ZYGO_CONFIG", root.join("config.toml"))
            .env("ZYGO_NO_UPDATE_CHECK", "1")
            .env("SHELL", "/bin/true")
            .env("PATH", format!("{}:/usr/bin:/bin", root.join("bin").display()))
            .current_dir(root)
            .args(["ws", "run", "--ws-id", WS, "--pane", PANE])
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let captured = SessionDir::new(root.join("captured"));
        assert_eq!(handoff::threshold(&captured).unwrap(), expected);
        assert_eq!(handoff::consent(&captured).unwrap(), consent);
        store
            .update(Duration::from_secs(5), &mut |w| {
                let member = w.members.get_mut(PANE).unwrap();
                member.state = MemberState::Running;
                member.zygo_session = Some(SID.into());
                Ok(())
            })
            .unwrap();
    }
    std::fs::remove_file(session.root.join("handoff-state.json")).unwrap();
    std::fs::create_dir(session.root.join("handoff-state.json")).unwrap();
    assert!(!run("42").status.success());
    assert_eq!(store.read().unwrap().unwrap().members[PANE].handoff.as_deref(), Some("off"));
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
    {
        use std::io::Write;
        use std::process::Stdio;
        let mut child = Command::new(env!("CARGO_BIN_EXE_zygo"))
            .env_clear()
            .env("HOME", home.path())
            .env("LOCALAPPDATA", home.path())
            .env("APPDATA", home.path())
            .env("ZYGO_CONFIG", home.path().join("config.toml"))
            .env("ZYGO_SESSION_DIR", &session.root)
            .current_dir(home.path())
            .args(["hook", "prompt"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        write!(child.stdin.take().unwrap(), "{}", serde_json::json!({"hook_event_name":"UserPromptSubmit", "prompt":"/zygo:handoff 27"})).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert!(!output.stdout.is_empty());
        assert_eq!(handoff::threshold(&session).unwrap(), Some(27));
    }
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
