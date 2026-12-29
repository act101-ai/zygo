use zygo_config::handoff::resolve_handoff;

#[test]
fn precedence_and_invalid_values() {
    assert_eq!(resolve_handoff(&[]).0, None);
    assert_eq!(resolve_handoff(&[("user", "10"), ("profile", "off")]).0, None);
    assert_eq!(resolve_handoff(&[("user", "10"), ("profile", "bad")]).0, Some(10));
    for value in ["0", "-1", "18446744073709551616", "", "1k"] {
        let (result, warnings) = resolve_handoff(&[("user", "10"), ("profile", value)]);
        assert_eq!(result, Some(10));
        assert_eq!(warnings.len(), 1);
    }
}

fn load(user: &str, team: &str, repo: &str) -> zygo_config::Merged {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let config_file = root.join("config.toml");
    std::fs::write(&config_file, user).unwrap();
    let paths = zygo_core::paths::Paths {
        config_file,
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("sessions"),
        marketplaces_dir: root.join("marketplaces"),
        plugin_store: root.join("plugins"),
        approvals_file: root.join("approvals"),
        usage_db: root.join("usage"),
    };
    let ctx = zygo_config::LoadContext { paths, repo: Some(root.to_path_buf()), team: Some(toml::from_str(team).unwrap()) };
    zygo_config::layers::load_with_repo_reader(&ctx, toml::Table::new(), |_| zygo_config::repo_file::from_text("main".into(), repo)).unwrap()
}

#[test]
fn loads_repository_profile_and_pane_with_precedence() {
    let cfg = load(
        r#"
[user]
handoff = "20"
[profile.chosen]
handoff = "40"
[[loadout.demo.window]]
[[loadout.demo.window.pane]]
kind = "claude"
handoff = "50"
"#,
        "[user]\nhandoff = \"10\"",
        "version = 1\n[user]\nhandoff = \"30\"",
    );
    assert_eq!(cfg.config.user.handoff.as_deref(), Some("30"));
    let profile = zygo_config::profile::select(&cfg, Some("chosen")).unwrap();
    let pane = &cfg.config.loadout["demo"].window[0].pane[0];
    assert_eq!(profile.handoff.as_deref(), Some("40"));
    assert_eq!(pane.handoff.as_deref(), Some("50"));
    let values = [
        ("repository", cfg.config.user.handoff.as_deref().unwrap()),
        ("profile", profile.handoff.as_deref().unwrap()),
        ("pane", pane.handoff.as_deref().unwrap()),
        ("launch", "60"),
        ("session", "off"),
    ];
    for i in 1..=values.len() {
        assert_eq!(resolve_handoff(&values[..i]).0, [Some(30), Some(40), Some(50), Some(60), None][i - 1]);
    }
}

#[test]
fn bad_values_fall_through_and_strict_check_reports_every_layer() {
    let cfg = load(
        r#"
[user]
handoff = "0"
[profile.chosen]
handoff = false
[[loadout.demo.window]]
[[loadout.demo.window.pane]]
kind = "claude"
handoff = "-1"
"#,
        "[user]\nhandoff = \"10\"",
        "version = 1\n[user]\nhandoff = 99",
    );
    assert_eq!(cfg.config.user.handoff.as_deref(), Some("10"));
    assert_eq!(cfg.config.profile["chosen"].handoff, None);
    assert_eq!(cfg.config.loadout["demo"].window[0].pane[0].handoff, None);
    assert_eq!(cfg.warnings.iter().filter(|w| w.contains("invalid handoff")).count(), 4);
    let violations = zygo_config::check(&cfg.config);
    assert_eq!(violations.iter().filter(|v| v.message == "must be off or a positive integer").count(), 4);
}

#[test]
fn bad_profile_falls_back_and_off_remains_explicit() {
    let cfg = load("[profile.chosen]\nhandoff = \"garbage\"", "[profile.chosen]\nhandoff = \"25\"", "version = 1");
    assert_eq!(zygo_config::profile::select(&cfg, Some("chosen")).unwrap().handoff.as_deref(), Some("25"));
    assert_eq!(cfg.warnings.iter().filter(|w| w.contains("invalid handoff")).count(), 1);
    let off = load("[profile.chosen]\nhandoff = \"off\"", "[profile.chosen]\nhandoff = \"25\"", "version = 1");
    assert_eq!(zygo_config::profile::select(&off, Some("chosen")).unwrap().handoff.as_deref(), Some("off"));
}

#[test]
fn loadout_pane_has_no_lower_live_layer_to_inherit() {
    assert!(zygo_config::builtin::defaults().loadout.is_empty());
    let pane = |value: &str| format!("[[loadout.demo.window]]\n[[loadout.demo.window.pane]]\nkind = 'claude'\nhandoff = '{value}'\n");
    let cfg = load(&pane("bad"), &pane("25"), &format!("version = 1\n{}", pane("30")));
    assert_eq!(cfg.config.loadout["demo"].window[0].pane[0].handoff, None);
    assert_eq!(cfg.warnings.iter().filter(|w| w.contains("invalid handoff")).count(), 1);
}

#[test]
fn strict_check_keeps_shadowed_faults() {
    for bad in ["\"0\"", "\"-1\"", "\"18446744073709551616\"", "\"bad\"", "true", "[]"] {
        let team = format!("[user]\nhandoff = {bad}");
        let cfg = load("[user]\nhandoff = \"20\"", &team, "version = 1\n[user]\nhandoff = \"30\"");
        assert_eq!(cfg.config.user.handoff.as_deref(), Some("30"));
        assert_eq!(cfg.warnings.iter().filter(|w| w.contains("invalid handoff")).count(), 1, "{bad}");
        assert_eq!(zygo_config::check(&cfg.config).iter().filter(|v| v.path == "team.user.handoff").count(), 1, "{bad}");
    }
}
