use std::process::Command;

#[cfg(unix)]
fn recording_resume(client: &str, id: &str, resume_flag: &str, reverse: bool, no_override: bool, crash: bool) {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let agent = bin.join(client);
    let payload = if client == "claude" {
        format!(r#"{{"session_id":"{id}","source":"startup"}}"#)
    } else {
        format!(r#"{{"input":{{"sessionID":"{id}"}},"output":{{}}}}"#)
    };
    let script = format!(
        "#!/bin/sh\nset -e\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\n\
         cp \"$ZYGO_SESSION_DIR/view.json\" '{root}/view-'\"$RECORD\"\n\
         if [ -e \"$ZYGO_SESSION_DIR/token\" ]; then touch '{root}/token-'\"$RECORD\"; fi\n\
         if [ -n \"$ZYGO_URL\" ]; then touch '{root}/url-'\"$RECORD\"; fi\n\
         printf '%s' '{payload}' | '{zygo}' hook session-start >/dev/null\n\
         if [ -n \"$CHANGE_TRANSPORT\" ]; then '{zygo}' transport \"$CHANGE_TRANSPORT\" >'{root}/command'; fi\n\
         if [ \"$CHECK_STATUS\" = yes ]; then '{zygo}' status >'{root}/status'; cp \"$ZYGO_SESSION_DIR/view.json\" '{root}/view-after-command'; fi\n\
         if [ \"$CRASH\" = yes ]; then kill -KILL \"$PPID\"; fi\n",
        root = root.display(),
        zygo = env!("CARGO_BIN_EXE_zygo"),
    );
    std::fs::write(&agent, script).unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let launch = |record: &str, change: &str, flag: &str, resume: bool, native_id: &str, data: &str| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
        cmd.arg(client);
        if !flag.is_empty() {
            cmd.args(["--transport", flag]);
        }
        if resume {
            cmd.args(["--", resume_flag, native_id]);
        } else if client == "claude" {
            cmd.args(["--", "--session-id", id]);
        }
        cmd.env_clear();
        if crash && resume {
            let view: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("view-first")).unwrap()).unwrap();
            cmd.env("ZYGO_RESTORE_OF", view["session"].as_str().unwrap());
        }
        let output = cmd
            .current_dir(root)
            .env("HOME", root)
            .env("PATH", &path)
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_DATA_HOME", root.join(data))
            .env("XDG_CACHE_HOME", root.join("cache"))
            .env("XDG_STATE_HOME", root.join("state"))
            .env("RECORD", record)
            .env("CHANGE_TRANSPORT", change)
            .env("CRASH", if crash && !resume { "yes" } else { "no" })
            .env("CHECK_STATUS", if client == "opencode" && !reverse && !no_override && !crash && !resume { "yes" } else { "no" })
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("ZYGO_SESSION_DIR")
            .env_remove("ZYGO_URL")
            .output()
            .unwrap();
        assert_eq!(
            output.status.success(),
            !(crash && !resume),
            "stdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let view: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join(format!("view-{record}"))).unwrap()).unwrap();
        view["transport"].as_str().unwrap().to_owned()
    };
    let (first, next) = if reverse { ("local-only", "proxy") } else { ("proxy", "local-only") };
    let config = root.join(".config/zygo/config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(&config, format!("[user]\ntransport = '{first}'\n")).unwrap();
    assert_eq!(launch("first", if no_override { "" } else { next }, "", false, id, "data"), first);
    assert_eq!(root.join("token-first").exists(), !reverse);
    assert_eq!(root.join("url-first").exists(), !reverse);
    assert_eq!(root.join("command").exists(), !no_override);
    if client == "opencode" && !reverse && !no_override && !crash {
        let status = std::fs::read_to_string(root.join("status")).unwrap();
        assert!(status.contains("session: ") && !status.contains("session: unreachable"), "{status}");
        let view: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("view-after-command")).unwrap()).unwrap();
        assert_eq!(view["transport"], "proxy");
    }
    std::fs::write(&config, format!("[user]\ntransport = '{next}'\n")).unwrap();
    let store = zygo_core::resume_transport::ResumeTransportStore::new(root.join(".local/state/zygo/resume-transport"));
    let native = if client == "claude" { root.join(".claude") } else { root.join("data/opencode") };
    let key =
        zygo_core::resume_transport::Key::new(if client == "claude" { "claude-code" } else { "opencode" }, native.to_str().unwrap(), id).unwrap();
    if !crash {
        assert_eq!(
            store.get(&key).unwrap(),
            if no_override { None } else { Some(if reverse { zygo_core::Transport::Proxy } else { zygo_core::Transport::LocalOnly }) }
        );
    }
    assert_eq!(launch("resume", "", if no_override { "" } else { first }, true, id, "data"), next);
    assert_eq!(root.join("token-resume").exists(), reverse);
    assert_eq!(root.join("url-resume").exists(), reverse);
    if client == "opencode" && !no_override && !crash {
        std::fs::write(&config, format!("[user]\ntransport = '{first}'\n")).unwrap();
        assert_eq!(launch("other-store", "", "", true, id, "other-data"), first);
        assert_eq!(launch("other-id", "", "", true, "ses_other123", "data"), first);
    }
}

#[cfg(unix)]
#[test]
fn transport_recording_claude_clean_resume() {
    recording_resume("claude", "12345678-1234-1234-1234-123456789abc", "--resume", false, false, false);
}

#[cfg(unix)]
#[test]
fn transport_recording_opencode_clean_resume() {
    recording_resume("opencode", "ses_transport123", "--session", false, false, false);
}

#[cfg(unix)]
#[test]
fn transport_recording_reverse_resume() {
    recording_resume("opencode", "ses_reverse123", "--session", true, false, false);
}

#[cfg(unix)]
#[test]
fn transport_recording_no_override_follows_changed_config() {
    recording_resume("opencode", "ses_config123", "--session", false, true, false);
}

#[cfg(unix)]
#[test]
fn transport_recording_direct_crash_restore() {
    recording_resume("opencode", "ses_crash123", "--session", false, false, true);
}

#[cfg(unix)]
#[test]
fn transport_failed_save_keeps_restore_record() {
    use std::os::unix::fs::PermissionsExt;
    use zygo_core::{restore_record::RestoreStore, Transport};

    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let agent = bin.join("opencode");
    let script = format!(
        "#!/bin/sh\nset -e\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\n\
         cp \"$ZYGO_SESSION_DIR/view.json\" '{root}/view'\n\
         printf '%s' '{{\"input\":{{\"sessionID\":\"ses_failure123\"}},\"output\":{{}}}}' | '{zygo}' hook session-start >/dev/null\n\
         '{zygo}' transport local-only >/dev/null\n\
         mkdir '{root}/.local/state/zygo/resume-transport/store.json'\n",
        root = root.display(),
        zygo = env!("CARGO_BIN_EXE_zygo"),
    );
    std::fs::write(&agent, script).unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .arg("opencode")
        .env_clear()
        .env("HOME", root)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .current_dir(root)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let output = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(output.contains("cannot save session overrides"), "{output}");
    let view: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("view")).unwrap()).unwrap();
    let store = RestoreStore::new(root.join(".local/state/zygo/restore"));
    let record = store.get(view["session"].as_str().unwrap()).expect("restore record remains");
    assert_eq!(record.transport_override, Some(Transport::LocalOnly));
}

#[cfg(unix)]
#[test]
fn transport_recording_workspace_member_resume() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::time::Duration;
    use zygo_core::paths::Paths;
    use zygo_workspace::state::{MemberRecord, MemberState, Pane, PaneKind, Phase, Store};

    const WS_ID: &str = "0123456789abcdef";
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    let repo = root.join("repo");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&repo).unwrap();
    let config = root.join("config.toml");
    std::fs::write(&config, "[user]\ntransport = 'proxy'\n[[marketplace]]\nname = 'zygo'\nref = ''\n").unwrap();
    let cache_dir = root.join(".cache/zygo");
    let data_dir = root.join(".local/share/zygo");
    let paths = Paths {
        config_file: config.clone(),
        sessions_dir: cache_dir.join("sessions"),
        marketplaces_dir: cache_dir.join("marketplaces"),
        plugin_store: data_dir.join("plugins"),
        approvals_file: data_dir.join("approvals.toml"),
        usage_db: data_dir.join("usage.db"),
        cache_dir,
        data_dir,
    };
    std::fs::create_dir_all(paths.data_dir.join("state")).unwrap();
    std::fs::create_dir_all(root.join(".local/state")).unwrap();
    symlink(paths.data_dir.join("state"), root.join(".local/state/zygo")).unwrap();
    let agent = bin.join("opencode");
    std::fs::write(&agent, "#!/bin/sh\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\n/bin/cp \"$ZYGO_SESSION_DIR/view.json\" \"$HOME/member-view\"\n[ ! -e \"$ZYGO_SESSION_DIR/token\" ] || /usr/bin/touch \"$HOME/member-token\"\n[ -z \"$ZYGO_URL\" ] || /usr/bin/touch \"$HOME/member-url\"\n").unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let kind: zygo_core::Agent = "opencode".parse().unwrap();
    let mut member = MemberRecord::new(kind);
    member.state = MemberState::Resumable;
    member.agent_session = Some("ses_member123".into());
    member.zygo_session = Some("01JAAAAAAAAAAAAAAAAAAAAAAA".into());
    member.overrides = Some(serde_json::json!({"transport":"local-only"}));
    Store::open(&paths, WS_ID)
        .update(Duration::from_secs(5), &mut |w| {
            w.name = "app".into();
            w.tmux_session = "zygo-app".into();
            w.common_dir = repo.join(".git");
            w.main_root = repo.clone();
            w.loadout = "solo".into();
            w.phase = Phase::Up;
            w.tmux_socket = None;
            w.panes = vec![Pane { key: "kaaaaaaaa".into(), cwd: repo.clone(), kind: PaneKind::Agent(kind), ..Default::default() }];
            w.members.insert("kaaaaaaaa".into(), member.clone());
            Ok(())
        })
        .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["ws", "run", "--ws-id", WS_ID, "--pane", "kaaaaaaaa"])
        .env_clear()
        .env("HOME", root)
        .env("ZYGO_CONFIG", config)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("SHELL", "/bin/true")
        .env("ZYGO_NO_UPDATE_CHECK", "1")
        .current_dir(root)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let view: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("member-view")).unwrap()).unwrap();
    assert_eq!(view["transport"], "local-only");
    assert!(!root.join("member-token").exists());
    assert!(!root.join("member-url").exists());
}

#[test]
fn transport_store_separates_client_store_and_id() {
    use zygo_core::{
        resume_transport::{Key, ResumeTransportStore},
        Transport,
    };
    let dir = tempfile::tempdir().unwrap();
    let store = ResumeTransportStore::new(dir.path().join("saved"));
    let key = Key::new("opencode", "/store/one", "ses_one").unwrap();
    store.save(&key, Some(Transport::LocalOnly), store.reserve_generation().unwrap()).unwrap();
    for (client, native, id) in
        [("claude-code", "/store/one", "ses_one"), ("opencode", "/store/two", "ses_one"), ("opencode", "/store/one", "ses_two")]
    {
        assert_eq!(store.get(&Key::new(client, native, id).unwrap()).unwrap(), None);
    }
    assert_eq!(store.get(&key).unwrap(), Some(Transport::LocalOnly));
}

#[test]
fn transport_ambiguous_resume_refuses_before_server_contact() {
    use zygo_core::{
        resume_transport::{Key, ResumeTransportStore},
        Transport,
    };
    let home = tempfile::tempdir().unwrap();
    let store = ResumeTransportStore::new(home.path().join(".local/state/zygo/resume-transport"));
    let native = home.path().join(".claude");
    let key = Key::new("claude-code", native.to_str().unwrap(), "12345678-1234-1234-1234-123456789abc").unwrap();
    store.save(&key, Some(Transport::LocalOnly), store.reserve_generation().unwrap()).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["claude", "--server", "http://127.0.0.1:1", "--", "--continue"])
        .env("HOME", home.path())
        .env_remove("CLAUDE_CONFIG_DIR")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(stderr.contains("--config-dir") && stderr.contains("native session ID"), "{stderr}");
}

#[test]
fn transport_saved_launch_keeps_flag_and_pane_separate() {
    use zygo_core::{Agent, Transport};
    use zygo_workspace::state::Launch;

    let mut launch = Launch::new("claude-code".parse::<Agent>().unwrap());
    launch.transport = Some(Transport::Proxy);
    launch.pane_transport = Some(Transport::LocalOnly);
    let bytes = serde_json::to_vec(&launch).unwrap();
    let restored: Launch = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(restored.transport, Some(Transport::Proxy));
    assert_eq!(restored.pane_transport, Some(Transport::LocalOnly));

    let mut legacy = serde_json::to_value(&launch).unwrap();
    legacy.as_object_mut().unwrap().remove("transport");
    legacy.as_object_mut().unwrap().remove("pane_transport");
    let restored: Launch = serde_json::from_value(legacy).unwrap();
    assert_eq!((restored.transport, restored.pane_transport), (None, None));
}

#[test]
fn transport_next_start_override() {
    let dir = tempfile::tempdir().unwrap();
    let session = dir.path().join("session");
    std::fs::create_dir(&session).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["transport", "local-only"])
        .env("ZYGO_SESSION_DIR", &session)
        .env("HOME", dir.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(session.join("overrides.json")).unwrap()).unwrap();
    assert_eq!(saved["transport"], "local-only");
    let before = std::fs::read(session.join("overrides.json")).unwrap();
    let bad = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["transport", "invalid"])
        .env("ZYGO_SESSION_DIR", &session)
        .env("HOME", dir.path())
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert_eq!(std::fs::read(session.join("overrides.json")).unwrap(), before);
}

#[test]
fn transport_restore_record_defaults_and_updates() {
    use zygo_core::{
        restore_record::{RestoreRecord, RestoreStore},
        Transport,
    };
    let dir = tempfile::tempdir().unwrap();
    let store = RestoreStore::new(dir.path().join("restore"));
    let record: RestoreRecord = serde_json::from_value(serde_json::json!({
        "zygo_session": "old", "agent": "opencode", "agent_session": null,
        "account": null, "profile": null, "folder": "/tmp", "branch": null,
        "args": [], "launcher_pid": 1, "launcher_token": null,
        "started": 1, "ending": null, "written": 1
    }))
    .unwrap();
    assert_eq!(record.transport_override, None);
    store.write(&record).unwrap();
    assert!(store.set_transport_override("old", Transport::LocalOnly).unwrap());
    let updated = store.get("old").unwrap();
    assert_eq!(updated.transport_override, Some(Transport::LocalOnly));
    assert_eq!(updated.agent, record.agent);
    assert!(!store.set_transport_override("missing", Transport::Proxy).unwrap());
}

#[test]
fn transport_pane_plan_reaches_member() {
    use zygo_config::{Config, Loadout, LoadoutPane, LoadoutWindow};
    use zygo_core::Transport;
    let pane = LoadoutPane { kind: "opencode".into(), transport: Some("local-only".into()), ..Default::default() };
    let mut cfg = Config::default();
    cfg.loadout.insert("test".into(), Loadout { slice: None, window: vec![LoadoutWindow { name: None, layout: None, pane: vec![pane] }] });
    let plan = zygo_workspace::loadout::resolve(&cfg, Some("test"), std::path::Path::new("/tmp"), &[]).unwrap();
    let pane = &plan.windows[0].panes[0];
    assert_eq!(pane.pane_transport, Some(Transport::LocalOnly));
    let member = zygo_workspace::up::testing::fresh_member("opencode".parse().unwrap(), pane);
    assert_eq!(member.launch.pane_transport, Some(Transport::LocalOnly));
    assert_eq!(member.launch.transport, None);
}

#[test]
fn transport_command_mirrors_restore_without_changing_active_view() {
    use zygo_core::{
        restore_record::{RestoreRecord, RestoreStore},
        session_dir::SessionDir,
        session_view::SessionView,
        Transport,
    };
    let home = tempfile::tempdir().unwrap();
    let session = home.path().join("session");
    std::fs::create_dir(&session).unwrap();
    let view = SessionView { session: "old".into(), transport: Transport::Proxy, ..Default::default() };
    view.save(&SessionDir::new(session.clone())).unwrap();
    let record: RestoreRecord = serde_json::from_value(serde_json::json!({
        "zygo_session": "old", "agent": "opencode", "agent_session": null,
        "account": null, "profile": null, "folder": "/tmp", "branch": null,
        "args": [], "launcher_pid": 1, "launcher_token": null,
        "started": 1, "ending": null, "written": 1
    }))
    .unwrap();
    let store = RestoreStore::new(home.path().join(".local/state/zygo/restore"));
    store.write(&record).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["transport", "local-only"])
        .env("ZYGO_SESSION_DIR", &session)
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(store.get("old").unwrap().transport_override, Some(Transport::LocalOnly));
    let before = serde_json::to_value(store.get("old").unwrap()).unwrap();
    let bad = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["transport", "invalid"])
        .env("ZYGO_SESSION_DIR", &session)
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert_eq!(serde_json::to_value(store.get("old").unwrap()).unwrap(), before);
    assert_eq!(SessionView::load(&SessionDir::new(session)).unwrap().transport, Transport::Proxy);
}

#[test]
fn transport_verb_refused_in_agy_session() {
    use zygo_core::{session_dir::SessionDir, session_view::SessionView, Agent, Transport};

    let home = tempfile::tempdir().unwrap();
    let session = home.path().join("session");
    std::fs::create_dir(&session).unwrap();
    let view = SessionView { session: "agy-s1".into(), agent: "agy".parse::<Agent>().unwrap(), transport: Transport::Proxy, ..Default::default() };
    view.save(&SessionDir::new(session.clone())).unwrap();

    for value in ["local-only", "proxy"] {
        let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
            .args(["transport", value])
            .env("ZYGO_SESSION_DIR", &session)
            .env("HOME", home.path())
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(2),
            "value={value}: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("zygo transport: an agy conversation keeps its mode"),
            "value={value}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!session.join("overrides.json").exists(), "value={value}: overrides.json must not be created");
    }
}
