use std::process::Command;
use std::time::Duration;

use zygo_core::paths::Paths;
use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
use zygo_workspace::state::{MemberRecord, MemberState, Phase, Store};

use zygo_core::{handoff, session_dir::SessionDir};

#[test]
fn manual_skill_is_not_shadowed() {
    let files = zygo_plugins::embedded::files();
    assert!(files.iter().any(|(name, _)| name == "skills/handoff/SKILL.md"));
    assert!(!files.iter().any(|(name, _)| name == "commands/handoff.md"));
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
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    std::fs::write(root.join("config.toml"), "").unwrap();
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
    store
        .update(Duration::from_secs(5), &mut |w| {
            w.name = "app".into();
            w.tmux_session = "zygo-app".into();
            w.common_dir = root.join(".git");
            w.main_root = root.into();
            w.loadout = "solo".into();
            w.phase = Phase::Up;
            w.members.insert(PANE.into(), rec.clone());
            Ok(())
        })
        .unwrap();
    handoff::publish(&session, Some(11), false).unwrap();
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
    }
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
