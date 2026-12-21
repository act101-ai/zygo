#[path = "stub_agent/harness.rs"]
mod harness;

use std::{collections::BTreeMap, path::PathBuf, sync::Arc};
use zygo_core::{paths::Paths, session_dir::SessionDir, session_view::SessionView, Agent, Transport};
use zygo_launch::{env::Env, LaunchCtx, PluginValue};

fn context(root: &std::path::Path, name: &str) -> LaunchCtx {
    let paths = Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("sessions"),
        marketplaces_dir: root.join("markets"),
        plugin_store: root.join("plugins"),
        approvals_file: root.join("approvals"),
        usage_db: root.join("usage"),
    };
    let mut builtin = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    builtin.remove("marketplace");
    let cfg = Arc::new(zygo_config::load_with_builtin(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }, builtin).unwrap());
    let session_dir = SessionDir::new(paths.sessions_dir.join(name));
    session_dir.create().unwrap();
    let config = zygo_proxy::session::SessionConfig {
        main_role: cfg.config.main_role.clone(),
        roles: cfg.config.role.clone(),
        custom_roles: BTreeMap::new(),
        models: vec![],
        guards: cfg.config.guards.clone(),
    };
    LaunchCtx {
        agent: "agy".parse::<Agent>().unwrap(),
        program: PathBuf::from("agy"),
        agent_version: "1.6.1".into(),
        cfg,
        profile: None,
        session: name.into(),
        session_dir,
        transport: Transport::LocalOnly,
        proxy: None,
        config,
        view: SessionView::default(),
        effective_role: None,
        repo: None,
        work: None,
        plugins: PluginValue::none(),
        args: vec!["--model".into(), "native".into()],
        yolo: false,
        compact: None,
        cwd: root.into(),
        repo_root: None,
        env: Env::default(),
        paths,
    }
}

fn recording_launch(rig: &harness::Rig, tweak: impl FnOnce(&mut zygo_launch::LaunchOpts)) -> harness::Run {
    std::fs::copy(env!("CARGO_BIN_EXE_stub-agent"), rig.bin.join(format!("agy{}", std::env::consts::EXE_SUFFIX))).unwrap();
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), rig.zygo.clone());
    harness::launch(rig, adapter.as_ref(), "1.6.1", |opts| {
        opts.env.0.push(("ZYGO_PREVIEW_CLIENT".into(), "agy".into()));
        tweak(opts);
    })
}

#[test]
fn agy_launch_recording_fresh_and_resume() {
    use zygo_launch::launcher::AgentSession;

    let rig = harness::rig();
    let fresh = recording_launch(&rig, |opts| opts.args = vec!["--model".into(), "native".into()]);
    assert_eq!(fresh.code, 0, "{}", fresh.stderr);
    assert!(fresh.outcome.spawned);
    assert_eq!(&fresh.cap.argv[2..], ["--model", "native"]);
    assert_eq!(fresh.cap.argv[0], "--settings");
    assert_eq!(fresh.cap.settings["statusLine"]["enabled"], true);
    assert!(!fresh.cap.settings.to_string().contains("token"));
    assert!(!fresh.cap.settings.to_string().contains("127.0.0.1"));
    #[cfg(unix)]
    assert_eq!(fresh.cap.settings_mode, Some(0o600));
    assert!(!fresh.cap.env.contains_key("ANTHROPIC_BASE_URL"));
    assert!(!fresh.cap.env.contains_key("ANTHROPIC_AUTH_TOKEN"));
    let first_settings = PathBuf::from(&fresh.cap.argv[1]);
    assert!(!fresh.cap.session.contains_key("agy-identity"));
    assert!(!fresh.cap.session.contains_key("token"));
    assert!(!fresh.cap.session.contains_key("url"));

    let id = "11111111-1111-4111-8111-111111111111";
    let resumed = recording_launch(&rig, |opts| {
        opts.agent_session = Some(AgentSession::Resume(id.into()));
        opts.args = vec!["--model".into(), "native".into()];
    });
    assert_eq!(resumed.code, 0, "{}", resumed.stderr);
    assert!(resumed.outcome.spawned);
    assert_eq!(&resumed.cap.argv[2..], ["--conversation", id, "--model", "native"]);
    let resumed_settings = PathBuf::from(&resumed.cap.argv[1]);
    assert_ne!(first_settings, resumed_settings);
    assert_eq!(resumed.cap.session.get("agy-identity").map(String::as_str), Some(id));
    assert_ne!(fresh.cap.settings["statusLine"]["command"], resumed.cap.settings["statusLine"]["command"]);
}

#[test]
fn agy_launch_recording_refuses_proxy_and_server() {
    for server in [false, true] {
        let rig = harness::rig();
        let run = recording_launch(&rig, |opts| {
            if server {
                opts.server = Some("http://127.0.0.1:1".into());
            } else {
                opts.transport = Some(Transport::Proxy);
            }
        });
        assert_eq!(run.code, 2, "{}", run.stderr);
        assert!(!run.outcome.spawned);
        assert!(run.cap.argv.is_empty());
    }
}

#[test]
fn agy_launch_recording_simultaneous_sessions() {
    use std::time::Duration;

    let rigs = [harness::rig(), harness::rig()];
    let controls: Vec<_> = rigs.iter().map(|rig| rig.root.join("control")).collect();
    let threads: Vec<_> = rigs
        .into_iter()
        .zip(controls.iter().cloned())
        .map(|(rig, control)| {
            std::thread::spawn(move || {
                recording_launch(&rig, |opts| {
                    opts.env.0.push(("ZYGO_STUB_CONTROL".into(), control.into_os_string()));
                })
            })
        })
        .collect();
    let started: Vec<_> = controls.iter().map(|c| harness::stub_started(c, Duration::from_secs(3))).collect();
    for control in &controls {
        harness::stub_control(control, "exit 0").unwrap();
    }
    let runs: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert!(started.iter().all(Option::is_some), "both children must be running at once");
    for run in &runs {
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert!(run.outcome.spawned);
    }
    assert_ne!(runs[0].cap.argv[1], runs[1].cap.argv[1]);
    assert_ne!(runs[0].cap.env.get("ZYGO_SESSION"), runs[1].cap.env.get("ZYGO_SESSION"));
    assert_ne!(runs[0].cap.settings["statusLine"]["command"], runs[1].cap.settings["statusLine"]["command"]);
}

#[test]
fn agy_launch_builds_private_independent_settings() {
    let root = tempfile::tempdir().unwrap();
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::from("zygo"));
    let a = context(root.path(), "a");
    let b = context(root.path(), "b");
    let one = adapter.build(&a).unwrap();
    let two = adapter.build(&b).unwrap();
    assert_ne!(one.args[1], two.args[1]);
    assert_eq!(&one.args[2..], ["--model", "native"]);
    let content = std::fs::read(&one.args[1]).unwrap();
    let settings: serde_json::Value = serde_json::from_slice(&content).unwrap();
    assert_eq!(settings["statusLine"]["type"], "command");
    assert_eq!(settings["statusLine"]["enabled"], true);
    let command = settings["statusLine"]["command"].as_str().unwrap();
    assert!(command.contains(a.session_dir.root.to_str().unwrap()));
    let other: serde_json::Value = serde_json::from_slice(&std::fs::read(&two.args[1]).unwrap()).unwrap();
    assert_ne!(settings["statusLine"]["command"], other["statusLine"]["command"]);
    assert!(!String::from_utf8(content).unwrap().contains("token"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&one.args[1]).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[cfg(unix)]
#[test]
fn agy_launch_callback_runs_with_its_private_destination() {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use std::process::{Command, Stdio};

    let root = tempfile::tempdir().unwrap();
    let recorder = root.path().join("recorder");
    std::fs::write(&recorder, "#!/bin/sh\nprintf '%s\\n%s\\n' \"$ZYGO_SESSION_DIR\" \"$ZYGO_AGENT\"\ncat\n").unwrap();
    std::fs::set_permissions(&recorder, std::fs::Permissions::from_mode(0o700)).unwrap();
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), recorder);
    for name in ["a", "b"] {
        let ctx = context(root.path(), name);
        let child = adapter.build(&ctx).unwrap();
        let settings: serde_json::Value = serde_json::from_slice(&std::fs::read(&child.args[1]).unwrap()).unwrap();
        let command = settings["statusLine"]["command"].as_str().unwrap();
        let mut process = Command::new("sh").arg("-c").arg(command).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        process.stdin.take().unwrap().write_all(b"callback payload").unwrap();
        let output = process.wait_with_output().unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), format!("{}\nagy\ncallback payload", ctx.session_dir.root.display()));
    }
}

#[cfg(unix)]
#[test]
fn agy_launch_callback_guard_with_built_cli() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    use zygo_launch::launcher::AgentSession;

    let cli = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("zygo");
    assert!(cli.is_file(), "build the CLI first: cargo build -p zygo --bin zygo");
    let rig = harness::rig();
    std::fs::copy(cli, &rig.zygo).unwrap();
    let a = "11111111-1111-4111-8111-111111111111";
    let b = "22222222-2222-4222-8222-222222222222";
    for expected in [None, Some(a)] {
        let control = rig.root.join("control");
        let _ = std::fs::remove_dir_all(&control);
        std::thread::scope(|scope| {
            let launch = scope.spawn(|| {
                recording_launch(&rig, |opts| {
                    opts.agent_session = expected.map(|id| AgentSession::Resume(id.into()));
                    opts.env.0.push(("ZYGO_STUB_CONTROL".into(), control.clone().into_os_string()));
                })
            });
            let result = std::panic::catch_unwind(|| {
                assert!(harness::stub_started(&control, std::time::Duration::from_secs(3)).is_some());
                let env: serde_json::Value = serde_json::from_slice(&std::fs::read(rig.root.join("out/env.json")).unwrap()).unwrap();
                let settings: serde_json::Value = serde_json::from_slice(&std::fs::read(rig.root.join("out/settings.json")).unwrap()).unwrap();
                let sd = SessionDir::new(PathBuf::from(env["ZYGO_SESSION_DIR"].as_str().unwrap()));
                let command = settings["statusLine"]["command"].as_str().unwrap();
                let callback = |session: Option<&str>, conversation: Option<&str>| {
                    let payload = serde_json::json!({"session_id": session, "conversation_id": conversation});
                    let mut child = Command::new("sh")
                        .arg("-c")
                        .arg(command)
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped())
                        .spawn()
                        .unwrap();
                    child.stdin.take().unwrap().write_all(payload.to_string().as_bytes()).unwrap();
                    let output = child.wait_with_output().unwrap();
                    assert!(output.status.success());
                    output
                };
                assert_eq!(sd.agy_identity().as_deref(), expected);
                let rejected = callback(None, None);
                assert!(rejected.stdout.is_empty() && rejected.stderr.is_empty());
                assert_eq!(sd.agy_identity().as_deref(), expected);
                let rejected = callback(Some(a), Some(b));
                assert!(rejected.stdout.is_empty() && rejected.stderr.is_empty());
                assert_eq!(sd.agy_identity().as_deref(), expected);
                if expected.is_some() {
                    let rejected = callback(Some(b), Some(b));
                    assert!(rejected.stdout.is_empty() && rejected.stderr.is_empty());
                    assert_eq!(sd.agy_identity().as_deref(), expected);
                }
                let accepted = callback(Some(a), Some(a));
                assert_eq!(
                    sd.agy_identity().as_deref(),
                    Some(a),
                    "command: {command}; stdout: {}; stderr: {}",
                    String::from_utf8_lossy(&accepted.stdout),
                    String::from_utf8_lossy(&accepted.stderr)
                );
                let rejected = callback(Some(b), Some(b));
                assert!(rejected.stdout.is_empty() && rejected.stderr.is_empty());
                assert_eq!(sd.agy_identity().as_deref(), Some(a));
            });
            harness::stub_control(&control, "exit 0").unwrap();
            let run = launch.join().unwrap();
            assert_eq!(run.code, 0, "{}", run.stderr);
            if let Err(error) = result {
                std::panic::resume_unwind(error);
            }
        });
    }
}

#[test]
fn agy_launch_identity_binds_once() {
    let root = tempfile::tempdir().unwrap();
    let sd = context(root.path(), "identity").session_dir;
    let a = "11111111-1111-4111-8111-111111111111";
    let b = "22222222-2222-4222-8222-222222222222";
    assert_eq!(sd.agy_identity(), None);
    assert!(!sd.bind_agy_identity("", "").unwrap());
    assert!(!sd.bind_agy_identity(a, b).unwrap());
    assert!(sd.bind_agy_identity(a, a).unwrap());
    assert!(sd.bind_agy_identity(a, a).unwrap());
    assert!(!sd.bind_agy_identity(b, b).unwrap());
    assert_eq!(sd.agy_identity().as_deref(), Some(a));
}

#[test]
fn agy_launch_identity_concurrent_binding() {
    let root = tempfile::tempdir().unwrap();
    let sd = context(root.path(), "race").session_dir;
    let ids = ["11111111-1111-4111-8111-111111111111", "22222222-2222-4222-8222-222222222222"];
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let threads: Vec<_> = ids
        .into_iter()
        .map(|id| {
            let sd = sd.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                sd.bind_agy_identity(id, id).unwrap()
            })
        })
        .collect();
    assert_eq!(threads.into_iter().map(|t| t.join().unwrap()).filter(|won| *won).count(), 1);
}

#[test]
fn agy_launch_rejects_proxy() {
    let root = tempfile::tempdir().unwrap();
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::new());
    let mut ctx = context(root.path(), "a");
    ctx.transport = Transport::Proxy;
    assert!(adapter.refusal(&ctx).is_some());
    assert!(adapter.build(&ctx).is_err());
    assert!(!ctx.session_dir.settings_json().exists());
}

#[test]
fn agy_launch_merges_explicit_settings_and_replaces_status_line() {
    let root = tempfile::tempdir().unwrap();
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::from("zygo"));
    let settings = root.path().join("native.json");
    std::fs::write(&settings, r#"{"notifications":false,"statusLine":{"command":"foreign"}}"#).unwrap();
    let mut ctx = context(root.path(), "a");
    ctx.args = vec!["--settings".into(), settings.to_string_lossy().into_owned(), "--model".into(), "native".into()];
    let child = adapter.build(&ctx).unwrap();
    assert_eq!(&child.args[2..], ["--model", "native"]);
    let merged: serde_json::Value = serde_json::from_slice(&std::fs::read(&child.args[1]).unwrap()).unwrap();
    assert_eq!(merged["notifications"], false);
    assert_eq!(merged["statusLine"]["enabled"], true);
    assert!(merged["statusLine"]["command"].as_str().unwrap().contains("hook statusline"));
    assert_eq!(std::fs::read_to_string(settings).unwrap(), r#"{"notifications":false,"statusLine":{"command":"foreign"}}"#);
}

#[test]
fn agy_launch_registers_native_client() {
    assert!("agy".parse::<zygo_core::client::Agent>().is_ok());
}

#[test]
fn agy_launch_uses_native_resume_without_preassignment() {
    let agent = "agy".parse::<zygo_core::client::Agent>().unwrap();
    let adapter = zygo_launch::client::adapter_for(agent, std::path::PathBuf::from("zygo"));
    assert_eq!(adapter.program(), "agy");
    assert!(adapter.preassign_args("fresh").is_empty());
    assert_eq!(adapter.resume_args("native-id"), vec!["--conversation", "native-id"]);
    assert!(adapter.has_session_arg(&["--conversation".into(), "native-id".into()]));
}

#[test]
fn agy_launch_resolves_transport_before_server_contact() {
    use std::sync::Mutex;
    use zygo_launch::{LaunchOpts, Launcher};

    for (config, flag, pane, session, server, expected) in [
        ("", None, None, None, None, 13),
        ("[user]\ntransport = 'proxy'\n", None, None, None, None, 2),
        ("[user]\ntransport = 'proxy'\n", Some(Transport::LocalOnly), None, None, None, 13),
        ("", None, Some(Transport::Proxy), Some(Transport::LocalOnly), None, 13),
        ("", Some(Transport::LocalOnly), None, Some(Transport::Proxy), None, 2),
        ("", None, None, None, Some("http://127.0.0.1:1"), 2),
    ] {
        let root = tempfile::tempdir().unwrap();
        let ctx = context(root.path(), "setup");
        std::fs::write(&ctx.paths.config_file, config).unwrap();
        let mut opts = LaunchOpts::new(
            Env(vec![("PATH".into(), root.path().as_os_str().into()), ("ZYGO_PREVIEW_CLIENT".into(), "agy".into())]),
            root.path().into(),
            ctx.paths.clone(),
        );
        let mut builtin = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
        builtin.remove("marketplace");
        opts.builtin = Some(builtin);
        opts.transport = flag;
        opts.pane_transport = pane;
        opts.transport_override = session;
        opts.server = server.map(str::to_owned);
        let stderr = Arc::new(Mutex::new(Vec::new()));
        opts.stderr = Some(stderr.clone());
        let agent = "agy".parse().unwrap();
        let outcome = Launcher::run(zygo_launch::client::adapter_for(agent, PathBuf::from("zygo")).as_ref(), opts);
        assert_eq!(outcome.code, expected, "{}", String::from_utf8_lossy(&stderr.lock().unwrap()));
        assert!(!outcome.spawned);
        assert_eq!(std::fs::read_dir(&ctx.paths.sessions_dir).unwrap().count(), 1);
    }
}
