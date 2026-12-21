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
