use std::collections::BTreeMap;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

use zygo_core::paths::Paths;
use zygo_core::role_effort::{RoleEffort, BUILTIN_ROLES};
use zygo_core::{Agent, Transport};
use zygo_launch::adapter::{AgentAdapter, ChildSpec, LaunchCtx, Preflight};
use zygo_launch::env::Env;
use zygo_launch::{LaunchOpts, Launcher};

struct RecordingAdapter {
    agent: Agent,
    program: String,
    captured: Arc<Mutex<Option<BTreeMap<String, RoleEffort>>>>,
}

impl AgentAdapter for RecordingAdapter {
    fn agent(&self) -> Agent {
        self.agent
    }
    fn program(&self) -> &str {
        &self.program
    }
    fn install_hint(&self) -> &str {
        "stub"
    }
    fn picked_model(&self, _args: &[String]) -> Option<String> {
        None
    }
    fn build(&self, ctx: &LaunchCtx) -> anyhow::Result<ChildSpec> {
        *self.captured.lock().unwrap() = Some(ctx.role_effort.clone());
        Ok(ChildSpec { args: vec![], env: vec![], lines: vec![], log: vec![] })
    }
    fn preflight(&self, _ctx: &LaunchCtx) -> Result<(), Preflight> {
        Ok(())
    }
}

fn paths_under(root: &std::path::Path, config_file: PathBuf) -> Paths {
    let cache_dir = root.join(".cache/zygo");
    let data_dir = root.join(".local/share/zygo");
    Paths {
        config_file,
        sessions_dir: cache_dir.join("sessions"),
        marketplaces_dir: cache_dir.join("marketplaces"),
        plugin_store: data_dir.join("plugins"),
        approvals_file: data_dir.join("approvals.toml"),
        usage_db: data_dir.join("usage.db"),
        cache_dir,
        data_dir,
    }
}

fn expected_map(pairs: &[(&str, RoleEffort)]) -> BTreeMap<String, RoleEffort> {
    let mut m: BTreeMap<String, RoleEffort> = BUILTIN_ROLES.iter().map(|r| ((*r).to_string(), RoleEffort::default_for(r))).collect();
    for (k, v) in pairs {
        m.insert((*k).to_string(), *v);
    }
    m
}

#[test]
fn role_effort_round_trip_and_flag_validation() {
    for agent in ["claude-code", "opencode"] {
        let mut launch = zygo_workspace::state::Launch::new(agent.parse().unwrap());
        launch.pane_role_effort.insert("code".into(), RoleEffort::Low);
        launch.role_effort.insert("code".into(), RoleEffort::High);
        launch.role_effort.insert("design".into(), RoleEffort::Low);
        let saved = serde_json::to_vec(&launch).unwrap();
        let restored: zygo_workspace::state::Launch = serde_json::from_slice(&saved).unwrap();
        assert_eq!(restored.pane_role_effort.get("code"), Some(&RoleEffort::Low));
        assert_eq!(restored.role_effort.get("code"), Some(&RoleEffort::High));
        assert_eq!(restored.role_effort.get("design"), Some(&RoleEffort::Low));
    }

    // Legacy JSON without role_effort parses with empty maps.
    let legacy: zygo_workspace::state::Launch = serde_json::from_str(r#"{"kind":"claude-code"}"#).unwrap();
    assert!(legacy.pane_role_effort.is_empty());
    assert!(legacy.role_effort.is_empty());

    // Invalid flags rejected with exit 2.
    for client in ["claude", "opencode"] {
        for bad in ["code", "unknown=low", "code=ultra", "=high", "code="] {
            let out = Command::new(env!("CARGO_BIN_EXE_zygo")).args([client, "--role-effort", bad]).output().unwrap();
            assert_eq!(out.status.code(), Some(2), "{client} {bad}: {}", String::from_utf8_lossy(&out.stderr));
            assert!(String::from_utf8_lossy(&out.stderr).contains("--role-effort"), "{client} {bad}: {}", String::from_utf8_lossy(&out.stderr));
        }
    }

    // Invalid role-effort in overrides.json does not wipe unrelated overrides.
    let raw = br#"{"transport":"local-only","output_style":"none","role_effort":{"code":"ultra","design":"low"}}"#;
    let parsed = zygo_core::overrides::Overrides::parse(Some(raw));
    assert_eq!(parsed.transport, Some(Transport::LocalOnly));
    assert_eq!(parsed.output_style.as_deref(), Some("none"));
    assert_eq!(parsed.parsed_role_effort().get("design"), Some(&RoleEffort::Low));
    assert!(!parsed.parsed_role_effort().contains_key("code"));
}

#[test]
fn role_effort_session_verb_validation_and_retention() {
    let dir = tempfile::tempdir().unwrap();
    let session = dir.path().join("session");
    std::fs::create_dir(&session).unwrap();
    let path = session.join("overrides.json");
    std::fs::write(&path, r#"{"transport":"local-only","output_style":"none"}"#).unwrap();
    let view = zygo_core::session_view::SessionView { session: "S_ROLE_1".into(), ..Default::default() };
    view.save(&zygo_core::session_dir::SessionDir::new(session.clone())).unwrap();
    let restore_store = zygo_core::restore_record::RestoreStore::new(dir.path().join(".local/state/zygo/restore"));
    restore_store
        .write(&zygo_core::restore_record::RestoreRecord {
            zygo_session: "S_ROLE_1".into(),
            agent: "claude-code".into(),
            agent_session: Some("12345678-1234-1234-1234-123456789abc".into()),
            account: None,
            profile: None,
            folder: dir.path().to_path_buf(),
            branch: None,
            args: vec![],
            flags: vec![],
            launcher_pid: 1,
            launcher_token: None,
            started: 1,
            ending: None,
            written: 1,
            resuming: None,
            agent_pid: None,
            agent_token: None,
            name: None,
            transport_override: Some(Transport::LocalOnly),
            style_override: Some("none".into()),
            work_size_override: None,
            role_effort_override: BTreeMap::new(),
        })
        .unwrap();

    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_zygo"))
            .args(args)
            .env_clear()
            .env("ZYGO_SESSION_DIR", &session)
            .env("HOME", dir.path())
            .env("ZYGO_URL", "http://127.0.0.1:1")
            .output()
            .unwrap()
    };

    let before_ov = std::fs::read(&path).unwrap();
    let before_rec = restore_store.get("S_ROLE_1").unwrap();
    for bad in [["role-effort", "bogus", "high"], ["role-effort", "code", "ultra"], ["role-effort", "code", ""]] {
        let out = run(&bad);
        assert_eq!(out.status.code(), Some(2), "{bad:?}: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(std::fs::read(&path).unwrap(), before_ov);
        assert_eq!(restore_store.get("S_ROLE_1").unwrap(), before_rec);
    }

    let out = run(&["role-effort", "code", "low"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = run(&["role-effort", "design", "high"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["transport"], "local-only");
    assert_eq!(saved["output_style"], "none");
    assert_eq!(saved["role_effort"]["code"], "low");
    assert_eq!(saved["role_effort"]["design"], "high");
    assert!(saved["role_effort"].get("plan").is_none());

    let rec = restore_store.get("S_ROLE_1").unwrap();
    assert_eq!(rec.transport_override, Some(Transport::LocalOnly));
    assert_eq!(rec.style_override.as_deref(), Some("none"));
    assert_eq!(rec.role_effort_override.get("code"), Some(&RoleEffort::Low));
    assert_eq!(rec.role_effort_override.get("design"), Some(&RoleEffort::High));
}

#[cfg(unix)]
#[test]
fn role_effort_recording_resume_claude_proxy() {
    recording_effort_resume("claude", "proxy", false);
}
#[cfg(unix)]
#[test]
fn role_effort_recording_resume_claude_local() {
    recording_effort_resume("claude", "local-only", false);
}
#[cfg(unix)]
#[test]
fn role_effort_recording_resume_opencode_proxy() {
    recording_effort_resume("opencode", "proxy", false);
}
#[cfg(unix)]
#[test]
fn role_effort_recording_resume_opencode_local() {
    recording_effort_resume("opencode", "local-only", false);
}
#[cfg(unix)]
#[test]
fn role_effort_direct_crash_restore() {
    recording_effort_resume("opencode", "local-only", true);
}

#[cfg(unix)]
fn recording_effort_resume(client: &str, transport: &str, crash: bool) {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let config = root.join("config.toml");
    std::fs::write(&config, "[user.role_effort]\ncode = 'high'\nreview = 'low'\n[profile.p1.role_effort]\ncode = 'medium'\n").unwrap();
    let id = if client == "claude" { "12345678-1234-1234-1234-123456789abc" } else { "ses_effort123" };
    let payload = if client == "claude" {
        format!(r#"{{"session_id":"{id}","source":"startup"}}"#)
    } else {
        format!(r#"{{"input":{{"sessionID":"{id}"}},"output":{{}}}}"#)
    };
    let script = format!(
        "#!/bin/sh\nset -e\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\n\
         printf '%s' '{payload}' | '{zygo}' hook session-start >/dev/null\n\
         cp \"$ZYGO_SESSION_DIR/view.json\" '{root}/view-'\"$RECORD\"\n\
         if [ \"$RECORD\" = first ]; then\n\
           '{zygo}' role-effort code low >/dev/null\n\
         else\n\
           cp \"$ZYGO_SESSION_DIR/overrides.json\" '{root}/resumed'\n\
         fi\n\
         if [ \"$CRASH\" = yes ]; then kill -KILL \"$PPID\"; fi\n",
        zygo = env!("CARGO_BIN_EXE_zygo"),
        root = root.display()
    );
    let agent = bin.join(client);
    std::fs::write(&agent, script).unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let claude_dir = root.join("claude-acct");
    if client == "claude" {
        std::fs::create_dir(&claude_dir).unwrap();
    }

    for resume in [false, true] {
        if resume {
            // Change config and profile before resume; session override for code=low must still win.
            std::fs::write(&config, "[user.role_effort]\ncode = 'high'\ndesign = 'high'\n[profile.p2.role_effort]\ncode = 'high'\n").unwrap();
        }
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
        cmd.args([client, "--transport", transport, "--profile", if resume { "p2" } else { "p1" }]);
        if client == "claude" {
            cmd.args(["--config-dir", claude_dir.to_str().unwrap()]);
        }
        if resume {
            cmd.args(["--role-effort", "code=medium", "--role-effort", "design=low"]);
            cmd.args(["--", if client == "claude" { "--resume" } else { "--session" }, id]);
        } else {
            cmd.args(["--role-effort", "code=high"]);
            if client == "claude" {
                cmd.args(["--", "--session-id", id]);
            }
        }
        cmd.env_clear();
        if crash && resume {
            let view: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("view-first")).unwrap()).unwrap();
            cmd.env("ZYGO_RESTORE_OF", view["session"].as_str().unwrap());
        }
        let out = cmd
            .current_dir(root)
            .env("HOME", root)
            .env("ZYGO_CONFIG", &config)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_CACHE_HOME", root.join("cache"))
            .env("XDG_STATE_HOME", root.join("state"))
            .env("RECORD", if resume { "resume" } else { "first" })
            .env("CRASH", if crash && !resume { "yes" } else { "no" })
            .output()
            .unwrap();
        assert_eq!(
            out.status.success(),
            !(crash && !resume),
            "stdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("resumed")).unwrap()).unwrap();
    assert_eq!(saved["role_effort"]["code"], "low");
    // Only explicit session overrides are persisted; launch flag design=low was not saved as a session override.
    assert!(saved["role_effort"].get("design").is_none());
}

#[cfg(unix)]
#[test]
fn role_effort_failed_save_keeps_restore_record() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let agent = bin.join("opencode");
    let script = format!(
        "#!/bin/sh\nset -e\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\n\
         cp \"$ZYGO_SESSION_DIR/view.json\" '{root}/view'\n\
         printf '%s' '{{\"input\":{{\"sessionID\":\"ses_effort_fail\"}},\"output\":{{}}}}' | '{zygo}' hook session-start >/dev/null\n\
         '{zygo}' role-effort code low >/dev/null\n\
         mkdir '{root}/.local/state/zygo/resume-transport/store.json'\n",
        root = root.display(),
        zygo = env!("CARGO_BIN_EXE_zygo"),
    );
    std::fs::write(&agent, script).unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["opencode", "--transport", "local-only"])
        .env_clear()
        .env("HOME", root)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .current_dir(root)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let output = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(output.contains("cannot save"), "{output}");
    let view: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("view")).unwrap()).unwrap();
    let record = zygo_core::restore_record::RestoreStore::new(root.join(".local/state/zygo/restore"))
        .get(view["session"].as_str().unwrap())
        .expect("restore record remains");
    assert_eq!(record.role_effort_override.get("code"), Some(&RoleEffort::Low));
}

#[cfg(unix)]
#[test]
fn role_effort_ambiguous_native_resume_refused() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let agent = bin.join("opencode");
    std::fs::write(&agent, "#!/bin/sh\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\ntouch \"$HOME/spawned\"\n").unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let store = zygo_core::resume_transport::ResumeTransportStore::new(root.join(".local/state/zygo/resume-transport"));
    let oc_store = root.join(".local/share/opencode").display().to_string();
    let key = zygo_core::resume_transport::Key::new("opencode", &oc_store, "ses_saved").unwrap();
    let generation = store.reserve_generation().unwrap();
    store.save_session_overrides(&key, None, None, BTreeMap::from([("code".to_string(), RoleEffort::Low)]), None, generation).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["opencode", "--transport", "local-only", "--", "--continue"])
        .env_clear()
        .env("HOME", root)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .current_dir(root)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stderr).contains("explicit native session ID"), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!root.join("spawned").exists());
}

#[cfg(unix)]
#[test]
fn role_effort_claude_profile_resume_without_config_dir_refused() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let config = root.join("config.toml");
    std::fs::write(&config, "[profile.p2.role_effort]\ncode = 'high'\n").unwrap();
    let agent = bin.join("claude");
    std::fs::write(&agent, "#!/bin/sh\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\ntouch \"$HOME/spawned\"\n").unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let store = zygo_core::resume_transport::ResumeTransportStore::new(root.join(".local/state/zygo/resume-transport"));
    let id = "12345678-1234-1234-1234-123456789abc";
    let key = zygo_core::resume_transport::Key::new("claude-code", &root.join(".claude").display().to_string(), id).unwrap();
    let generation = store.reserve_generation().unwrap();
    store.save_session_overrides(&key, None, None, BTreeMap::from([("code".to_string(), RoleEffort::Low)]), None, generation).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["claude", "--transport", "local-only", "--profile", "p2", "--", "--resume", id])
        .env_clear()
        .env("HOME", root)
        .env("ZYGO_CONFIG", config)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .current_dir(root)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stderr).contains("another account"), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!root.join("spawned").exists());
}

#[cfg(unix)]
#[test]
fn role_effort_workspace_member_resume() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::time::Duration;
    use zygo_workspace::state::{MemberRecord, MemberState, Pane, PaneKind, Phase, Store};

    const WS_ID: &str = "0123456789abcdef";
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    let repo = root.join("repo");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&repo).unwrap();
    let config = root.join("config.toml");
    std::fs::write(&config, "[user]\ntransport = 'proxy'\n[user.role_effort]\ncode = 'high'\nplan = 'low'\n").unwrap();
    let paths = paths_under(root, config.clone());
    std::fs::create_dir_all(paths.data_dir.join("state")).unwrap();
    std::fs::create_dir_all(root.join(".local/state")).unwrap();
    symlink(paths.data_dir.join("state"), root.join(".local/state/zygo")).unwrap();
    let agent = bin.join("opencode");
    std::fs::write(
        &agent,
        "#!/bin/sh\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\n\
         /bin/cp \"$ZYGO_SESSION_DIR/view.json\" \"$HOME/member-view\"\n\
         /bin/cp \"$ZYGO_SESSION_DIR/overrides.json\" \"$HOME/member-overrides\"\n\
         [ ! -e \"$ZYGO_SESSION_DIR/token\" ] || /usr/bin/touch \"$HOME/member-token\"\n\
         [ -z \"$ZYGO_URL\" ] || /usr/bin/touch \"$HOME/member-url\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let kind: Agent = "opencode".parse().unwrap();
    let mut member = MemberRecord::new(kind);
    member.state = MemberState::Resumable;
    member.agent_session = Some("ses_member123".into());
    member.zygo_session = Some("01JAAAAAAAAAAAAAAAAAAAAAAA".into());
    member.launch.pane_role_effort.insert("code".into(), RoleEffort::High);
    member.launch.pane_role_effort.insert("design".into(), RoleEffort::Low);
    member.launch.role_effort.insert("review".into(), RoleEffort::High);
    member.overrides = Some(serde_json::json!({"transport":"local-only","output_style":"none","role_effort":{"code":"low"}}));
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
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("member-overrides")).unwrap()).unwrap();
    assert_eq!(saved["output_style"], "none");
    assert_eq!(saved["role_effort"]["code"], "low");
    assert!(saved["role_effort"].get("design").is_none());
    assert!(saved["role_effort"].get("review").is_none());
    assert!(!root.join("member-token").exists());
    assert!(!root.join("member-url").exists());
}

#[cfg(unix)]
#[test]
fn role_effort_resolved_map_reaches_adapter_without_provider_calls() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let stub = bin.join("stub-effort");
    std::fs::write(&stub, "#!/bin/sh\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; fi\nexit 0\n").unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();

    // Fake provider listener must receive zero connections.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let provider_url = format!("http://{}", listener.local_addr().unwrap());

    let config = root.join("config.toml");
    std::fs::write(
        &config,
        format!(
            "[user.role_effort]\nlead = 'low'\nplan = 'low'\nreview = 'high'\ncode = 'high'\n\
             [profile.dev.role_effort]\nplan = 'high'\nreview = 'low'\ncode = 'low'\n\
             [provider.fake]\nprotocol = 'openai'\nbase_url = '{provider_url}'\n"
        ),
    )
    .unwrap();
    let paths = paths_under(root, config);
    let captured = Arc::new(Mutex::new(None));
    let adapter = RecordingAdapter { agent: "opencode".parse().unwrap(), program: "stub-effort".into(), captured: captured.clone() };
    let env = Env(vec![
        ("HOME".into(), root.as_os_str().to_owned()),
        ("PATH".into(), format!("{}:/usr/bin:/bin", bin.display()).into()),
        ("ZYGO_NO_UPDATE_CHECK".into(), "1".into()),
    ]);
    let mut opts = LaunchOpts::new(env, root.to_path_buf(), paths);
    opts.transport = Some(Transport::LocalOnly);
    opts.profile = Some("dev".into());
    opts.pane_role_effort.insert("review".into(), RoleEffort::High);
    opts.pane_role_effort.insert("code".into(), RoleEffort::Low);
    opts.role_effort.insert("code".into(), RoleEffort::High);
    opts.role_effort.insert("design".into(), RoleEffort::Low);
    opts.session_role_effort.insert("code".into(), RoleEffort::Low);
    let outcome = Launcher::run(&adapter, opts);
    assert_eq!(outcome.code, 0);
    let got = captured.lock().unwrap().clone().expect("adapter received LaunchCtx.role_effort");
    // Precedence: session(code=low) > flag(design=low, code=high) > pane(review=high, code=low) > profile(plan=high) > user(lead=low) > default(triage=high, read=medium).
    assert_eq!(
        got,
        expected_map(&[
            ("lead", RoleEffort::Low),
            ("design", RoleEffort::Low),
            ("plan", RoleEffort::High),
            ("review", RoleEffort::High),
            ("code", RoleEffort::Low),
            ("triage", RoleEffort::High),
            ("read", RoleEffort::Medium),
        ])
    );
    assert!(matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock), "unexpected provider call");
}
