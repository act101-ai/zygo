use zygo_config::{check::transport_layer_violations, load_with_builtin, parse_pane_transport, resolve_transport, LoadContext, RepoFile};
use zygo_core::{paths::Paths, Transport};

#[test]
fn transport_layers() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let config_file = p.join("config.toml");
    let paths = Paths {
        config_file: config_file.clone(),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("sessions"),
        marketplaces_dir: p.join("marketplaces"),
        plugin_store: p.join("plugins"),
        approvals_file: p.join("approvals"),
        usage_db: p.join("usage"),
    };
    let load = |user: &str, team: &str, repo: Option<std::path::PathBuf>| {
        std::fs::write(&config_file, user).unwrap();
        load_with_builtin(&LoadContext { paths: paths.clone(), repo, team: Some(team.parse().unwrap()) }, toml::Table::new()).unwrap()
    };
    use Transport::{LocalOnly as L, Proxy as P};
    let m = load(
        "[user]\ntransport='local-only'\n[profile.dev]\ntransport='local-only'",
        "[user]\ntransport='proxy'\n[profile.dev]\ntransport='proxy'",
        None,
    );
    let r = |profile, pane, flag, session| resolve_transport(&m, P, profile, pane, flag, session).0;
    assert_eq!(r(None, None, None, None), L);
    assert_eq!(r(Some("dev"), None, None, None), L);
    assert_eq!(r(Some("dev"), Some(P), None, None), P);
    assert_eq!(r(Some("dev"), Some(P), Some(L), None), L);
    assert_eq!(r(Some("dev"), Some(P), Some(L), Some(P)), P);
    let m = load("[user]\ntransport='local-only'", "[user]\ntransport='proxy'\n[profile.dev]\ntransport='proxy'", None);
    assert_eq!(resolve_transport(&m, L, Some("dev"), None, None, None).0, P);
    let m = load("", "[user]\ntransport='proxy'", None);
    assert_eq!(resolve_transport(&m, L, None, None, None, None).0, P);
    let mut m = load("", "", None);
    m.repo_file = RepoFile::Found {
        branch: "main".into(),
        table: "[user]\ntransport='local-only'\n[profile.dev]\ntransport='local-only'".parse().unwrap(),
        ignored: vec![],
    };
    m.config.user.transport = Some(toml::Value::String("local-only".into()));
    assert_eq!(resolve_transport(&m, P, Some("dev"), None, None, None).0, P);
    assert_eq!(resolve_transport(&m, L, None, None, None, None).0, L);
    let m = load("[user]\ntransport=42\n[profile.dev]\ntransport='bad'", "[user]\ntransport='bad'\n[profile.dev]\ntransport=false", None);
    let (value, warnings) = resolve_transport(&m, L, Some("dev"), None, None, None);
    assert_eq!(value, L);
    assert_eq!(warnings.len(), 4);
    assert_eq!(transport_layer_violations(&m).len(), 4);
    let m = load("[user]\ntransport='proxy'\n[profile.dev]\ntransport='proxy'", "[user]\ntransport=42\n[profile.dev]\ntransport=false", None);
    assert_eq!(transport_layer_violations(&m).len(), 2);
    for (user, team, profile, expected) in [
        ("[profile.dev]\ntransport=1", "[profile.dev]\ntransport='proxy'", Some("dev"), P),
        ("[user]\ntransport='local-only'", "[profile.dev]\ntransport=1", Some("dev"), L),
        ("[user]\ntransport=1", "[user]\ntransport='proxy'", None, P),
        ("", "[user]\ntransport=1", None, L),
    ] {
        let m = load(user, team, None);
        let (value, warnings) = resolve_transport(&m, L, profile, None, None, None);
        assert_eq!(value, expected);
        assert_eq!(warnings.len(), 1);
        assert_eq!(transport_layer_violations(&m).len(), 1);
    }
    let m = load("[[loadout.dev.window]]\n[[loadout.dev.window.pane]]\nkind='shell'\ntransport=42", "", None);
    assert_eq!(transport_layer_violations(&m).len(), 1);
    assert!(zygo_config::check(&m.config).iter().any(|v| v.path.ends_with(".transport")));
    let pane: zygo_config::schema::LoadoutPane = toml::from_str("kind='shell'\ntransport=42").unwrap();
    assert!(parse_pane_transport(&pane).0.is_none());
    assert!(parse_pane_transport(&pane).1.is_some());
    assert_eq!(P.to_string(), "proxy");
    assert_eq!("local-only".parse::<Transport>().unwrap(), L);
    assert_eq!(Transport::default(), P);
}
