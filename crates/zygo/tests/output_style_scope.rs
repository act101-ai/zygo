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
fn style_fixture(store: &std::path::Path, approvals: &std::path::Path) {
    use std::time::{Duration, Instant};
    use zygo_plugins::store::{self, PinEntry};

    let source = tempfile::tempdir().unwrap();
    let files = [
        (".claude-plugin/plugin.json", r#"{"name":"acme","version":"1.0.0"}"#),
        ("skills/hello/SKILL.md", "---\nname: hello\ndescription: d\n---\nbody\n"),
        ("output-styles/a.md", "Be short.\n"),
    ];
    for (path, content) in files {
        let path = source.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let names: Vec<String> = files.iter().map(|(path, _)| path.to_string()).collect();
    let staged = store::stage(store, "mk", source.path(), &names, &Default::default(), Instant::now() + Duration::from_secs(60)).unwrap();
    store::swap_in(store, &staged).unwrap();
    let mut manifest = store::read_manifest(store).unwrap().unwrap_or_default();
    manifest.marketplaces.insert("mk".into(), PinEntry { source: "/x/mk".into(), ..Default::default() });
    manifest.plugins.push(staged.entry.clone());
    store::write_manifest(store, &manifest).unwrap();
    zygo_plugins::approve::approve_in(approvals, "mk", "acme", staged.entry.digest.as_deref().unwrap()).unwrap();
}

#[cfg(unix)]
fn contains_style_body(dir: &std::path::Path) -> bool {
    std::fs::read_dir(dir).unwrap().flatten().any(|entry| {
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            contains_style_body(&entry.path())
        } else if kind.is_file() {
            String::from_utf8_lossy(&std::fs::read(entry.path()).unwrap()).contains("Be short.")
        } else {
            false
        }
    })
}

#[cfg(unix)]
const STYLE_CONFIG: &str = "[[marketplace]]\nname = 'zygo'\nref = ''\n[[marketplace]]\nname = 'mk'\nsource = '/x/mk'\nref = 'v1'\n[plugins]\nenable = ['mk:acme']\noutput_style = 'mk:acme:a'\n";

#[cfg(unix)]
fn recording_style_resume(client: &str, transport: &str) {
    recording_style_resume_inner(client, transport, false);
}

#[cfg(unix)]
#[test]
fn output_style_round_trip_direct_crash() {
    recording_style_resume_inner("opencode", "local-only", true);
}

#[cfg(unix)]
fn recording_style_resume_inner(client: &str, transport: &str, crash: bool) {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    std::fs::create_dir(&bin).unwrap();
    style_fixture(&root.join(".local/share/zygo/plugins"), &root.join(".local/share/zygo/approvals.toml"));
    let config = root.join("config.toml");
    std::fs::write(&config, STYLE_CONFIG).unwrap();
    let id = if client == "claude" { "12345678-1234-1234-1234-123456789abc" } else { "ses_style123" };
    let payload = if client == "claude" {
        format!(r#"{{"session_id":"{id}","source":"startup"}}"#)
    } else {
        format!(r#"{{"input":{{"sessionID":"{id}"}},"output":{{}}}}"#)
    };
    let script = format!(
        "#!/bin/sh\nset -e\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\n\
         printf '%s' '{payload}' | '{zygo}' hook session-start >/dev/null\n\
         cp \"$ZYGO_SESSION_DIR/view.json\" '{root}/view-'\"$RECORD\"\n\
         cp -R \"$ZYGO_SESSION_DIR\" '{root}/delivery-'\"$RECORD\"\n\
         if [ \"$RECORD\" = first ]; then '{zygo}' output-style none; else cp \"$ZYGO_SESSION_DIR/overrides.json\" '{root}/resumed'; fi\n\
         if [ \"$CRASH\" = yes ]; then kill -KILL \"$PPID\"; fi\n",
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
        let delivery = root.join(if resume { "delivery-resume" } else { "delivery-first" });
        if client == "claude" {
            let settings: serde_json::Value = serde_json::from_slice(&std::fs::read(delivery.join("settings.json")).unwrap()).unwrap();
            assert_eq!(settings.get("outputStyle").and_then(|v| v.as_str()), Some(if resume { "default" } else { "acme:a" }));
        } else {
            let output = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            assert!(!output.contains("OpenCode has no output styles"), "{output}");
            assert!(!output.contains("output style mk:acme:a: not applied"), "{output}");
            let plugin_js = delivery.join("opencode");
            if resume && plugin_js.exists() {
                assert!(!contains_style_body(&plugin_js));
            }
        }
    }
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("resumed")).unwrap()).unwrap();
    assert_eq!(saved["output_style"], "none");
}

#[cfg(unix)]
#[test]
fn output_style_round_trip_failed_save_keeps_restore_record() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let agent = bin.join("opencode");
    let script = format!(
        "#!/bin/sh\nset -e\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\n\
         cp \"$ZYGO_SESSION_DIR/view.json\" '{root}/view'\n\
         printf '%s' '{{\"input\":{{\"sessionID\":\"ses_failure123\"}},\"output\":{{}}}}' | '{zygo}' hook session-start >/dev/null\n\
         '{zygo}' output-style none >/dev/null\n\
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
    assert!(output.contains("cannot save session overrides"), "{output}");
    let view: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("view")).unwrap()).unwrap();
    let record = zygo_core::restore_record::RestoreStore::new(root.join(".local/state/zygo/restore"))
        .get(view["session"].as_str().unwrap())
        .expect("restore record remains");
    assert_eq!(record.style_override.as_deref(), Some("none"));
}

#[cfg(unix)]
#[test]
fn output_style_round_trip_workspace_member_resume() {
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
    std::fs::write(&config, format!("[user]\ntransport = 'proxy'\n{STYLE_CONFIG}")).unwrap();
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
    style_fixture(&paths.plugin_store, &paths.approvals_file);
    std::fs::create_dir_all(paths.data_dir.join("state")).unwrap();
    std::fs::create_dir_all(root.join(".local/state")).unwrap();
    symlink(paths.data_dir.join("state"), root.join(".local/state/zygo")).unwrap();
    let agent = bin.join("opencode");
    std::fs::write(&agent, "#!/bin/sh\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\n/bin/cp \"$ZYGO_SESSION_DIR/view.json\" \"$HOME/member-view\"\n/bin/cp \"$ZYGO_SESSION_DIR/overrides.json\" \"$HOME/member-overrides\"\n/bin/cp -R \"$ZYGO_SESSION_DIR\" \"$HOME/member-delivery\"\n[ ! -e \"$ZYGO_SESSION_DIR/token\" ] || /usr/bin/touch \"$HOME/member-token\"\n[ -z \"$ZYGO_URL\" ] || /usr/bin/touch \"$HOME/member-url\"\n").unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let kind: zygo_core::Agent = "opencode".parse().unwrap();
    let mut member = MemberRecord::new(kind);
    member.state = MemberState::Resumable;
    member.agent_session = Some("ses_member123".into());
    member.zygo_session = Some("01JAAAAAAAAAAAAAAAAAAAAAAA".into());
    member.overrides = Some(serde_json::json!({"transport":"local-only","output_style":"none"}));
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
    let lines = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(!lines.contains("output style mk:acme:a: not applied, OpenCode has no output styles"), "{lines}");
    assert!(!contains_style_body(&root.join("member-delivery")));
    let view: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("member-view")).unwrap()).unwrap();
    assert_eq!(view["transport"], "local-only");
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("member-overrides")).unwrap()).unwrap();
    assert_eq!(saved["output_style"], "none");
    assert!(!root.join("member-token").exists());
    assert!(!root.join("member-url").exists());
}
