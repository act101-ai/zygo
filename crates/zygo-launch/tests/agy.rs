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
    assert_eq!(settings, serde_json::json!({"statusLine":{"type":"command","command":"true","enabled":false}}));
    assert!(!String::from_utf8(content).unwrap().contains("token"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&one.args[1]).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn agy_launch_rejects_proxy_and_competing_settings() {
    let root = tempfile::tempdir().unwrap();
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::new());
    let mut ctx = context(root.path(), "a");
    ctx.transport = Transport::Proxy;
    assert!(adapter.refusal(&ctx).is_some());
    assert!(adapter.build(&ctx).is_err());
    assert!(!ctx.session_dir.settings_json().exists());
    ctx.transport = Transport::LocalOnly;
    ctx.args = vec!["--settings=other.json".into()];
    assert!(adapter.build(&ctx).is_err());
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
