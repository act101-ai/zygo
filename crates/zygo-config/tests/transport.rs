use zygo_config::{
    check::transport_layer_violations, load_with_builtin, parse_pane_transport, resolve_client_transport, resolve_transport, LoadContext, RepoFile,
};
use zygo_core::{paths::Paths, Agent, Transport};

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

#[test]
fn agy_transport_layers_match_ap_6_2() {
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
    let load = |user: &str, team: &str, repo: Option<&str>| {
        std::fs::write(&config_file, user).unwrap();
        let mut m =
            load_with_builtin(&LoadContext { paths: paths.clone(), repo: None, team: Some(team.parse().unwrap()) }, toml::Table::new()).unwrap();
        if let Some(table) = repo {
            m.repo_file = RepoFile::Found { branch: "main".into(), table: table.parse().unwrap(), ignored: vec![] };
        }
        m
    };
    let agy = "agy".parse::<Agent>().unwrap().spec();
    let claude = "claude-code".parse::<Agent>().unwrap().spec();
    let opencode = "opencode".parse::<Agent>().unwrap().spec();
    use Transport::{LocalOnly as L, Proxy as P};

    // Built-in default: local-only without explicit profile, proxy with explicit profile.
    let m = load("", "", None);
    assert_eq!(resolve_client_transport(&m, agy, None, None, None, None), (L, vec![]));
    assert_eq!(resolve_client_transport(&m, agy, Some("dev"), None, None, None), (P, vec![]));

    // [user] and team transport are not read for agy (neither value nor warning).
    let m = load("[user]\ntransport='proxy'", "[user]\ntransport='proxy'", None);
    assert_eq!(resolve_client_transport(&m, agy, None, None, None, None), (L, vec![]));
    let m = load("[user]\ntransport='local-only'", "[user]\ntransport='local-only'", None);
    assert_eq!(resolve_client_transport(&m, agy, Some("dev"), None, None, None), (P, vec![]));
    let m = load("[user]\ntransport=42", "[user]\ntransport='bad'", None);
    assert_eq!(resolve_client_transport(&m, agy, None, None, None, None), (L, vec![]));
    assert_eq!(resolve_client_transport(&m, agy, Some("dev"), None, None, None), (P, vec![]));

    // Repository file transport is never read.
    let m = load("", "", Some("[user]\ntransport='proxy'\n[profile.dev]\ntransport='local-only'"));
    assert_eq!(resolve_client_transport(&m, agy, None, None, None, None), (L, vec![]));
    assert_eq!(resolve_client_transport(&m, agy, Some("dev"), None, None, None), (P, vec![]));

    // [profile.<name>] transport: ignored without explicit profile; wins over built-in default when explicit.
    let m = load("[profile.dev]\ntransport='proxy'", "", None);
    assert_eq!(resolve_client_transport(&m, agy, None, None, None, None), (L, vec![]));
    let m = load("[profile.dev]\ntransport='local-only'", "", None);
    assert_eq!(resolve_client_transport(&m, agy, Some("dev"), None, None, None), (L, vec![]));
    assert_eq!(resolve_client_transport(&m, agy, Some("other"), None, None, None), (P, vec![]));

    // Team [profile.<name>] transport applies when user profile does not set it; user wins over team.
    let m = load("", "[profile.dev]\ntransport='local-only'", None);
    assert_eq!(resolve_client_transport(&m, agy, Some("dev"), None, None, None), (L, vec![]));
    let m = load("[profile.dev]\ntransport='proxy'", "[profile.dev]\ntransport='local-only'", None);
    assert_eq!(resolve_client_transport(&m, agy, Some("dev"), None, None, None), (P, vec![]));

    // Invalid [profile.<name>] transport warns and falls back to built-in default without reading [user]/team transport.
    let m = load("[user]\ntransport='local-only'\n[profile.dev]\ntransport='bad'", "[user]\ntransport='local-only'", None);
    let (value, warnings) = resolve_client_transport(&m, agy, Some("dev"), None, None, None);
    assert_eq!(value, P);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0], "zygo: user profile dev transport ignored: must be proxy or local-only");

    // Precedence: session > flag > pane > profile > built-in default.
    let m = load("[profile.dev]\ntransport='local-only'", "", None);
    assert_eq!(resolve_client_transport(&m, agy, Some("dev"), Some(P), None, None), (P, vec![]));
    assert_eq!(resolve_client_transport(&m, agy, Some("dev"), Some(P), Some(L), None), (L, vec![]));
    assert_eq!(resolve_client_transport(&m, agy, Some("dev"), Some(P), Some(L), Some(P)), (P, vec![]));
    assert_eq!(resolve_client_transport(&m, agy, None, Some(P), None, None), (P, vec![]));
    assert_eq!(resolve_client_transport(&m, agy, None, Some(L), Some(P), None), (P, vec![]));
    assert_eq!(resolve_client_transport(&m, agy, None, Some(P), Some(L), Some(P)), (P, vec![]));

    // Non-agy clients return the exact result of resolve_transport with default proxy.
    let m = load("[user]\ntransport='local-only'\n[profile.dev]\ntransport='bad'", "[user]\ntransport='proxy'", None);
    for client in [claude, opencode] {
        for profile in [None, Some("dev")] {
            for (pane, flag, session) in [(None, None, None), (Some(P), None, None), (Some(P), Some(L), None), (Some(P), Some(L), Some(P))] {
                assert_eq!(
                    resolve_client_transport(&m, client, profile, pane, flag, session),
                    resolve_transport(&m, P, profile, pane, flag, session)
                );
            }
        }
    }
    let empty = load("", "", None);
    assert_eq!(resolve_client_transport(&empty, claude, None, None, None, None), (P, vec![]));
    assert_eq!(resolve_client_transport(&empty, opencode, None, None, None, None), (P, vec![]));
}
