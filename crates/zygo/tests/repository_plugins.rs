use zygo_config::repo_file::{from_text, RepoFile};

#[test]
fn repository_selection_default_branch_and_cli() {
    use std::process::Command;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let git = |args: &[&str]| {
        let out = Command::new("git").current_dir(root).args(args).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(root.join(".zygo.toml"), "[plugins]\nenable = ['missing:main']\n").unwrap();
    git(&["add", ".zygo.toml"]);
    git(&["-c", "user.name=test", "-c", "user.email=test@example.invalid", "commit", "-qm", "main"]);
    git(&["checkout", "-qb", "feature"]);
    std::fs::write(root.join(".zygo.toml"), "[plugins]\nenable = ['missing:feature']\n").unwrap();
    git(&["add", ".zygo.toml"]);
    git(&["-c", "user.name=test", "-c", "user.email=test@example.invalid", "commit", "-qm", "feature"]);
    std::fs::write(root.join(".zygo.toml"), "[plugins]\nenable = ['missing:dirty']\n").unwrap();

    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_zygo"))
            .current_dir(root)
            .env("HOME", root)
            .env("ZYGO_CONFIG", root.join("config.toml"))
            .args(args)
            .output()
            .unwrap()
    };
    let show = run(&["config", "show", "--layer", "repository"]);
    let text = String::from_utf8_lossy(&show.stdout);
    assert!(show.status.success(), "{}", String::from_utf8_lossy(&show.stderr));
    assert!(text.contains("missing:main"), "{text}");
    assert!(!text.contains("missing:feature") && !text.contains("missing:dirty"), "{text}");
    let list = run(&["plugins", "list"]);
    let text = String::from_utf8_lossy(&list.stdout);
    assert!(list.status.success(), "{}", String::from_utf8_lossy(&list.stderr));
    assert!(text.contains("missing:main (not synced)"), "{text}");
    let check = run(&["config", "check"]);
    let text = format!("{}{}", String::from_utf8_lossy(&check.stdout), String::from_utf8_lossy(&check.stderr));
    assert!(!check.status.success(), "{text}");
    assert!(text.contains("missing:main") && text.contains("repository"), "{text}");
}

#[test]
fn repository_selection_cli_reports_unknown_pinned_plugin() {
    use std::process::Command;
    use zygo_plugins::store::{write_manifest, Manifest, PinEntry};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let repo = root.join("repo");
    let cache = root.join(".cache/zygo/marketplaces/m");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(cache.join(".claude-plugin")).unwrap();
    let git = |dir: &std::path::Path, args: &[&str]| {
        let out = Command::new("git").current_dir(dir).args(args).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    git(&cache, &["init", "-q"]);
    std::fs::write(cache.join(".claude-plugin/marketplace.json"), r#"{"plugins":[{"name":"known"}]}"#).unwrap();
    git(&cache, &["add", "."]);
    git(&cache, &["-c", "user.name=test", "-c", "user.email=test@example.invalid", "commit", "-qm", "catalog"]);
    let commit = git(&cache, &["rev-parse", "HEAD"]);
    let mut manifest = Manifest::default();
    manifest.marketplaces.insert("m".into(), PinEntry { source: "github:a/b".into(), git_ref: "v1".into(), commit, layer: String::new() });
    let store = root.join(".local/share/zygo/plugins");
    std::fs::create_dir_all(&store).unwrap();
    write_manifest(&store, &manifest).unwrap();
    std::fs::write(root.join("config.toml"), "[[marketplace]]\nname = 'm'\nsource = 'github:a/b'\nref = 'v1'\n").unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join(".zygo.toml"), "[plugins]\nenable = ['m:unknown']\n").unwrap();
    git(&repo, &["add", ".zygo.toml"]);
    git(&repo, &["-c", "user.name=test", "-c", "user.email=test@example.invalid", "commit", "-qm", "repo"]);
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .current_dir(&repo)
        .env("HOME", root)
        .env("ZYGO_CONFIG", root.join("config.toml"))
        .args(["config", "check"])
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(!out.status.success(), "{text}");
    assert!(
        text.contains("repository plugins.enable") && text.contains("m:unknown") && text.contains("absent from the pinned marketplace"),
        "{text}"
    );
}

#[test]
fn repository_selection_resolves_each_layer() {
    use zygo_config::layers::{load_with_repo_reader, LoadContext};
    use zygo_core::paths::Paths;
    use zygo_plugins::select::selection;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let paths = Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("cache/sessions"),
        marketplaces_dir: root.join("cache/marketplaces"),
        plugin_store: root.join("data/plugins"),
        approvals_file: root.join("data/approvals.toml"),
        usage_db: root.join("data/usage.db"),
    };
    std::fs::write(&paths.config_file, "[plugins]\nenable = ['m:user']\ndisable = ['m:reenable']\n").unwrap();
    let team = toml::from_str("[plugins]\nenable = ['m:team', 'm:reenable']\n").unwrap();
    let ctx = LoadContext { paths, repo: Some(root.to_path_buf()), team: Some(team) };
    let builtin = toml::from_str(
        "[plugins]\nenable = ['m:builtin']\n[[marketplace]]\nname = 'm'\nsource = 'github:a/b'\nref = 'v1'\nrequired = ['required']\n",
    )
    .unwrap();
    let cfg =
        load_with_repo_reader(&ctx, builtin, |_| from_text("main".into(), "[plugins]\nenable = ['m:repo', 'm:reenable']\ndisable = ['m:user']\n"))
            .unwrap();
    let selected = selection(&cfg, None);
    for name in ["m:builtin", "m:team", "m:repo", "m:reenable"] {
        assert!(selected.selected.contains(&name.parse().unwrap()), "missing {name}");
    }
    assert!(!selected.selected.contains(&"m:user".parse().unwrap()));

    let profile = toml::from_str("plugins_exact = true\n[plugins]\n'm:profile' = true\n").unwrap();
    let exact = selection(&cfg, Some(&profile));
    assert!(exact.selected.contains(&"m:profile".parse().unwrap()));
    assert!(exact.selected.contains(&"m:required".parse().unwrap()));
    assert!(!exact.selected.contains(&"m:repo".parse().unwrap()));
}

#[test]
fn repository_selection_validation_distinguishes_unavailable_evidence() {
    use zygo_config::check::Severity;
    use zygo_config::layers::{load_with_repo_reader, LoadContext};
    use zygo_core::paths::Paths;
    use zygo_plugins::select::repository_plugin_violations;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let paths = Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("sessions"),
        marketplaces_dir: root.join("marketplaces"),
        plugin_store: root.join("store"),
        approvals_file: root.join("approvals"),
        usage_db: root.join("usage"),
    };
    let ctx = LoadContext { paths: paths.clone(), repo: Some(root.to_path_buf()), team: None };
    let builtin: toml::Table = toml::from_str("[[marketplace]]\nname = 'm'\nsource = 'github:a/b'\nref = 'v1'\n").unwrap();
    let cfg = load_with_repo_reader(&ctx, builtin, |_| {
        from_text(
            "main".into(),
            "[plugins]\nenable = ['bad', 'missing:plugin', 'm:unknown']\ndisable = ['m:disabled']\noutput_style = 'm:style:body'\n",
        )
    })
    .unwrap();
    let v = repository_plugin_violations(&cfg, &paths);
    for (id, severity) in [
        ("bad", Severity::Error),
        ("missing:plugin", Severity::Error),
        ("m:unknown", Severity::Warning),
        ("m:disabled", Severity::Warning),
        ("m:style:body", Severity::Warning),
    ] {
        assert!(v.iter().any(|v| v.severity == severity && v.message.contains(id) && v.path.contains("repository")), "{id}: {v:?}");
    }
}

#[test]
fn repository_selection_validation_uses_only_matching_pinned_evidence() {
    use std::process::Command;
    use zygo_config::check::Severity;
    use zygo_config::layers::{load_with_repo_reader, LoadContext};
    use zygo_core::paths::Paths;
    use zygo_plugins::select::repository_plugin_violations;
    use zygo_plugins::store::{write_manifest, Manifest, PinEntry, StoredEntry};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let paths = Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("sessions"),
        marketplaces_dir: root.join("marketplaces"),
        plugin_store: root.join("store"),
        approvals_file: root.join("approvals"),
        usage_db: root.join("usage"),
    };
    let ctx = LoadContext { paths: paths.clone(), repo: Some(root.to_path_buf()), team: None };
    let builtin: toml::Table = toml::from_str("[[marketplace]]\nname = 'm'\nsource = 'github:a/b'\nref = 'v1'\n").unwrap();
    let cfg =
        load_with_repo_reader(&ctx, builtin, |_| from_text("main".into(), "[plugins]\nenable = ['m:stored', 'm:catalog', 'm:absent']\n")).unwrap();
    let cache = paths.marketplaces_dir.join("m");
    std::fs::create_dir_all(cache.join(".claude-plugin")).unwrap();
    let git = |args: &[&str]| {
        let o = Command::new("git").arg("-C").arg(&cache).args(args).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-q"]);
    std::fs::write(cache.join(".claude-plugin/marketplace.json"), r#"{"plugins":[{"name":"catalog"}]}"#).unwrap();
    git(&["add", "."]);
    git(&["-c", "user.name=test", "-c", "user.email=test@example.invalid", "commit", "-qm", "fixture"]);
    let commit = git(&["rev-parse", "HEAD"]);
    let mut manifest = Manifest::default();
    manifest
        .marketplaces
        .insert("m".into(), PinEntry { source: "github:a/b".into(), git_ref: "v1".into(), commit: commit.clone(), layer: String::new() });
    manifest.plugins.push(StoredEntry { marketplace: "m".into(), plugin: "stored".into(), commit, ..StoredEntry::default() });
    std::fs::create_dir_all(&paths.plugin_store).unwrap();
    write_manifest(&paths.plugin_store, &manifest).unwrap();
    let v = repository_plugin_violations(&cfg, &paths);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].severity, Severity::Error);
    assert!(v[0].message.contains("m:absent"));
    manifest.marketplaces.get_mut("m").unwrap().source = "github:other/source".into();
    write_manifest(&paths.plugin_store, &manifest).unwrap();
    let v = repository_plugin_violations(&cfg, &paths);
    assert_eq!(v.len(), 3, "{v:?}");
    assert!(v.iter().all(|x| x.severity == Severity::Warning));
}

#[test]
fn repository_selection_allows_only_content_selectors() {
    let repo = from_text(
        "main".into(),
        "[plugins]\nenable = ['market:one']\ndisable = ['market:two']\noutput_style = 'market:one:style'\nsource = 'untrusted'\n",
    );
    let RepoFile::Found { table, ignored, .. } = repo else { panic!("repository file was rejected") };
    let plugins = table.get("plugins").and_then(toml::Value::as_table).expect("repository plugin selectors");
    assert!(plugins.contains_key("enable"));
    assert!(plugins.contains_key("disable"));
    assert!(plugins.contains_key("output_style"));
    assert!(!plugins.contains_key("source"));
    assert!(ignored.contains(&"plugins.source".to_owned()));
}

#[test]
fn repository_selection_checks_user_output_style_work_size_and_extra_segments() {
    use zygo_config::check::Severity;
    use zygo_config::layers::{load_with_repo_reader, LoadContext};
    use zygo_core::paths::Paths;
    use zygo_plugins::select::repository_plugin_violations;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let paths = Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("sessions"),
        marketplaces_dir: root.join("marketplaces"),
        plugin_store: root.join("store"),
        approvals_file: root.join("approvals"),
        usage_db: root.join("usage"),
    };
    let ctx = LoadContext { paths: paths.clone(), repo: Some(root.to_path_buf()), team: None };
    let builtin: toml::Table = toml::from_str("[[marketplace]]\nname = 'm'\nsource = 'github:a/b'\nref = 'v1'\n").unwrap();

    // Repository with only [user] output_style (no [plugins] table) is still checked.
    let cfg = load_with_repo_reader(&ctx, builtin.clone(), |_| from_text("main".into(), "[user]\noutput_style = 'missing:plug:style'\n")).unwrap();
    let v = repository_plugin_violations(&cfg, &paths);
    assert_eq!(v.len(), 1, "{v:?}");
    assert_eq!(v[0].path, "repository user.output_style");
    assert_eq!(v[0].severity, Severity::Error);
    assert!(v[0].message.contains("missing:plug:style"), "{v:?}");

    // Work size selectors and malformed output_style selectors.
    let cfg = load_with_repo_reader(&ctx, builtin.clone(), |_| {
        from_text("main".into(), "[plugins]\noutput_style = 'm:p:'\nwork_size = 'missing:plug:dumpling'\n")
    })
    .unwrap();
    let v = repository_plugin_violations(&cfg, &paths);
    assert!(
        v.iter().any(|x| x.path == "repository plugins.output_style" && x.severity == Severity::Error && x.message.contains("malformed")),
        "{v:?}"
    );
    assert!(
        v.iter().any(|x| x.path == "repository plugins.work_size"
            && x.severity == Severity::Error
            && x.message.contains("marketplace is not configured")),
        "{v:?}"
    );

    for bad_ws in ["m:p", "m:p:s:extra"] {
        let cfg =
            load_with_repo_reader(&ctx, builtin.clone(), |_| from_text("main".into(), &format!("[plugins]\nwork_size = '{bad_ws}'\n"))).unwrap();
        let v = repository_plugin_violations(&cfg, &paths);
        assert_eq!(v.len(), 1, "{bad_ws}: {v:?}");
        assert_eq!(v[0].path, "repository plugins.work_size");
        assert_eq!(v[0].severity, Severity::Error);
    }

    // "none" work_size skips validation.
    let cfg = load_with_repo_reader(&ctx, builtin.clone(), |_| from_text("main".into(), "[plugins]\nwork_size = 'none'\n")).unwrap();
    assert!(repository_plugin_violations(&cfg, &paths).is_empty());

    // Valid control-character output_style is rejected as malformed.
    let cfg = load_with_repo_reader(&ctx, builtin, |_| from_text("main".into(), "[plugins]\noutput_style = \"m:p:a\\nb\"\n")).unwrap();
    let v = repository_plugin_violations(&cfg, &paths);
    assert!(
        v.iter().any(|x| x.path == "repository plugins.output_style" && x.severity == Severity::Error && x.message.contains("malformed")),
        "{v:?}"
    );
}

#[test]
fn config_check_does_not_duplicate_output_style_or_work_size_errors() {
    use std::process::Command;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let cfg_path = root.join("config.toml");
    std::fs::write(
        &cfg_path,
        concat!(
            "[user]\n",
            "output_style = \"bad-user-style\"\n",
            "work_size = \"bad-user-size\"\n",
            "[plugins]\n",
            "output_style = \"bad-plugins-style\"\n",
            "work_size = \"bad-plugins-size\"\n",
            "[profile.p]\n",
            "output_style = \"bad-profile-style\"\n",
            "work_size = \"bad-profile-size\"\n",
        ),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .current_dir(root)
        .env("HOME", root)
        .env("ZYGO_CONFIG", &cfg_path)
        .args(["config", "check"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    for path in ["user.output_style", "plugins.output_style", "profile.p.output_style", "user.work_size", "plugins.work_size", "profile.p.work_size"]
    {
        let count = text.lines().filter(|l| l.starts_with(&format!("error: {path}: "))).count();
        assert_eq!(count, 1, "{path} count={count}\n{text}");
    }
}

#[test]
fn config_check_keeps_unknown_marketplace_warning_for_output_style() {
    use std::process::Command;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let cfg_path = root.join("config.toml");
    std::fs::write(&cfg_path, "[user]\noutput_style = \"unknownmk:plug:style\"\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .current_dir(root)
        .env("HOME", root)
        .env("ZYGO_CONFIG", &cfg_path)
        .args(["config", "check"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("warning: user.output_style: unknown marketplace"), "{text}");
}
