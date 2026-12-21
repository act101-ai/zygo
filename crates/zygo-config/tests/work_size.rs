use zygo_config::{
    layers::{load_with_repo_reader, LoadContext},
    profile::Profile,
    repo_file,
    work_size::{resolve_work_size, valid_selector},
};

#[test]
fn scoped_work_size() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let paths = zygo_core::paths::Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("sessions"),
        marketplaces_dir: root.join("marketplaces"),
        plugin_store: root.join("plugins"),
        approvals_file: root.join("approvals"),
        usage_db: root.join("usage"),
    };
    std::fs::write(&paths.config_file, "[user]\nwork_size='user:unit:size'\n").unwrap();
    let ctx = LoadContext { paths, repo: Some(root.to_path_buf()), team: Some(toml::from_str("[user]\nwork_size='team:unit:size'\n").unwrap()) };
    let builtin = toml::from_str("[user]\nwork_size='base:unit:size'\n").unwrap();
    let mut cfg =
        load_with_repo_reader(&ctx, builtin, |_| repo_file::from_text("main".into(), "version=1\n[plugins]\nwork_size='repo:unit:size'\n")).unwrap();
    let profile = Profile { name: "p".into(), work_size: Some("profile:unit:size".into()), ..Default::default() };
    let pane = toml::Value::String("pane:unit:size".into());
    let get = |profile, pane, flag, session| resolve_work_size(&cfg, profile, pane, flag, session).0;
    assert_eq!(get(None, None, None, None).as_deref(), Some("repo:unit:size"));
    assert_eq!(get(Some(&profile), None, None, None).as_deref(), Some("profile:unit:size"));
    assert_eq!(get(Some(&profile), Some(&pane), None, None).as_deref(), Some("pane:unit:size"));
    assert_eq!(get(Some(&profile), Some(&pane), Some("flag:unit:size"), None).as_deref(), Some("flag:unit:size"));
    assert_eq!(get(Some(&profile), Some(&pane), Some("flag:unit:size"), Some("session:unit:size")).as_deref(), Some("session:unit:size"));
    assert_eq!(get(Some(&profile), Some(&pane), Some("none"), None), None);
    let (value, warnings) = resolve_work_size(&cfg, Some(&profile), Some(&toml::Value::Integer(3)), Some("bad"), None);
    assert_eq!(value.as_deref(), Some("profile:unit:size"));
    assert_eq!(warnings.len(), 2);
    cfg.repo_file = repo_file::from_text("main".into(), "version=1\n[plugins]\nwork_size=42\n");
    let (malformed, warnings) = resolve_work_size(&cfg, Some(&profile), Some(&pane), Some("flag:unit:size"), Some("session:unit:size"));
    assert_eq!(malformed, None);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("plugins.work_size"), "{warnings:?}");
    assert!(zygo_config::check::work_size_layer_violations(&cfg).iter().any(|v| v.path == "plugins.work_size"));
    cfg.repo_file = repo_file::from_text("main".into(), "version=1\n[plugins]\nwork_size='bad'\n");
    let (malformed, warnings) = resolve_work_size(&cfg, Some(&profile), Some(&pane), Some("flag:unit:size"), Some("session:unit:size"));
    assert_eq!(malformed, None);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("plugins.work_size"), "{warnings:?}");
    cfg.repo_file = repo_file::from_text("main".into(), "version=1\n[plugins]\nwork_size='none'\n");
    let (opted_out, warnings) = resolve_work_size(&cfg, Some(&profile), Some(&pane), Some("flag:unit:size"), Some("session:unit:size"));
    assert_eq!(opted_out, None);
    assert!(warnings.is_empty(), "{warnings:?}");
    cfg.repo_file = repo_file::RepoFile::Absent;
    assert_eq!(resolve_work_size(&cfg, Some(&profile), Some(&pane), Some("flag:unit:size"), Some("session:unit:size")).0, None);
    assert!(valid_selector("zygo:zygo:dumpling"));
    assert!(valid_selector("none"));
    for bad in ["bad", "a:b:c:d", "a:b:../c", "a:b:c--d"] {
        assert!(!valid_selector(bad));
    }

    // A malformed repository selector never opts the repository in, regardless of lower layers.
    for (user, team) in [
        ("[user]\nwork_size='u:p:s'\n", "[user]\nwork_size='t:p:s'\n"),
        ("[user]\nwork_size=4\n", "[user]\nwork_size='t:p:s'\n"),
        ("[user]\nwork_size=4\n", "[user]\nwork_size=5\n"),
    ] {
        std::fs::write(&ctx.paths.config_file, user).unwrap();
        let lower = LoadContext { paths: ctx.paths.clone(), repo: ctx.repo.clone(), team: Some(toml::from_str(team).unwrap()) };
        let m = load_with_repo_reader(&lower, toml::from_str("[user]\nwork_size='b:p:s'\n").unwrap(), |_| {
            repo_file::from_text("main".into(), "version=1\n[plugins]\nwork_size=42\n")
        })
        .unwrap();
        let (val, warnings) = resolve_work_size(&m, None, None, None, None);
        assert_eq!(val, None);
        assert_eq!(warnings.len(), 1);
        assert!(zygo_config::check::work_size_layer_violations(&m).iter().any(|v| v.path == "plugins.work_size"));
    }
    let bad: zygo_config::schema::Config = toml::from_str(
        "[user]\nwork_size=5\n[plugins]\nwork_size='bad'\n[profile.p]\nwork_size=7\n[[loadout.l.window]]\n[[loadout.l.window.pane]]\nwork_size=8\n",
    )
    .unwrap();
    let violations = zygo_config::check::check(&bad);
    for key in ["user.work_size", "plugins.work_size", "profile.p.work_size", "loadout.l.window[0].pane[0].work_size"] {
        assert!(violations.iter().any(|v| v.path == key), "{key}");
    }

    // A working-tree selector cannot opt in until it is on the default branch.
    let repo = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let result = std::process::Command::new("git")
            .args(["-c", "user.name=test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false", "-C"])
            .arg(repo.path())
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    };
    git(&["init", "-b", "main"]);
    std::fs::write(repo.path().join("tracked"), "test").unwrap();
    git(&["add", "tracked"]);
    git(&["commit", "-m", "initial"]);
    std::fs::write(repo.path().join(".zygo.toml"), "version=1\n[plugins]\nwork_size='repo:unit:size'\n").unwrap();
    let context = LoadContext { paths: ctx.paths.clone(), repo: Some(repo.path().to_path_buf()), team: None };
    let read = || zygo_config::load_with_builtin(&context, toml::Table::new()).unwrap();
    assert_eq!(resolve_work_size(&read(), None, None, Some("flag:unit:size"), None).0, None);
    git(&["add", ".zygo.toml"]);
    git(&["commit", "-m", "opt in"]);
    assert_eq!(resolve_work_size(&read(), None, None, None, None).0.as_deref(), Some("repo:unit:size"));
}
