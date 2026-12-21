use std::collections::{BTreeMap, BTreeSet};

use zygo_config::check::{check, role_effort_layer_violations, Severity};
use zygo_config::layers::{load_with_builtin, load_with_repo_reader, LoadContext};
use zygo_config::profile::{self, Profile};
use zygo_config::repo_file;
use zygo_config::role_effort::{resolve_role_effort, RoleEffortOverrides};
use zygo_config::schema::{CatalogView, Dialect, LoadoutPane};
use zygo_core::paths::Paths;
use zygo_core::role_effort::{RoleEffort, BUILTIN_ROLES};

fn test_paths(dir: &std::path::Path) -> Paths {
    Paths {
        config_file: dir.join("config.toml"),
        cache_dir: dir.join("cache"),
        data_dir: dir.join("data"),
        sessions_dir: dir.join("sessions"),
        marketplaces_dir: dir.join("marketplaces"),
        plugin_store: dir.join("plugins"),
        approvals_file: dir.join("approvals"),
        usage_db: dir.join("usage"),
    }
}

fn load_cfg(user: &str, team: &str) -> (tempfile::TempDir, zygo_config::Merged) {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    std::fs::write(&paths.config_file, user).unwrap();
    let ctx = LoadContext { paths, repo: None, team: Some(team.parse().unwrap()) };
    let cfg = load_with_builtin(&ctx, toml::Table::new()).unwrap();
    (dir, cfg)
}

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, toml::Value> {
    pairs.iter().map(|(k, v)| ((*k).to_string(), toml::Value::String((*v).to_string()))).collect()
}

fn table(pairs: &[(&str, toml::Value)]) -> toml::Value {
    let t: toml::Table = pairs.iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect();
    toml::Value::Table(t)
}

fn expected_defaults() -> BTreeMap<String, RoleEffort> {
    BTreeMap::from([
        ("lead".into(), RoleEffort::Medium),
        ("design".into(), RoleEffort::Medium),
        ("plan".into(), RoleEffort::Medium),
        ("triage".into(), RoleEffort::High),
        ("review".into(), RoleEffort::Medium),
        ("code".into(), RoleEffort::Medium),
        ("read".into(), RoleEffort::Medium),
    ])
}

#[test]
fn role_effort_type_and_builtin_roles() {
    assert_eq!(RoleEffort::default(), RoleEffort::Medium);
    assert_eq!(RoleEffort::default_for("triage"), RoleEffort::High);
    for role in ["lead", "design", "plan", "review", "code", "read"] {
        assert_eq!(RoleEffort::default_for(role), RoleEffort::Medium, "{role}");
    }
    assert_eq!("low".parse::<RoleEffort>(), Ok(RoleEffort::Low));
    assert_eq!("medium".parse::<RoleEffort>(), Ok(RoleEffort::Medium));
    assert_eq!("high".parse::<RoleEffort>(), Ok(RoleEffort::High));
    assert_eq!(RoleEffort::Low.to_string(), "low");
    assert_eq!(RoleEffort::Medium.to_string(), "medium");
    assert_eq!(RoleEffort::High.to_string(), "high");
    for bad in ["", "LOW", "High", " medium ", "ultra", "none", "auto"] {
        assert!(bad.parse::<RoleEffort>().is_err(), "{bad:?}");
    }
    let builtin_keys: BTreeSet<String> = zygo_config::builtin::defaults().role.into_keys().collect();
    let const_keys: BTreeSet<String> = BUILTIN_ROLES.iter().map(|s| (*s).to_string()).collect();
    assert_eq!(const_keys, builtin_keys);
}

#[test]
fn defaults_apply_with_no_layers_set() {
    let (_d, cfg) = load_cfg("", "");
    let (resolved, warnings) = resolve_role_effort(&cfg, None, RoleEffortOverrides::default());
    assert_eq!(resolved, expected_defaults());
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn each_adjacent_precedence_pair() {
    // default < team
    let (_d, cfg) = load_cfg("", "[user.role_effort]\ncode = 'low'\ntriage = 'low'\n");
    let (r, w) = resolve_role_effort(&cfg, None, RoleEffortOverrides::default());
    assert!(w.is_empty());
    assert_eq!(r["code"], RoleEffort::Low);
    assert_eq!(r["triage"], RoleEffort::Low);
    assert_eq!(r["review"], RoleEffort::Medium);

    // team < user
    let (_d, cfg) = load_cfg("[user.role_effort]\ncode = 'high'\n", "[user.role_effort]\ncode = 'low'\nreview = 'high'\n");
    let (r, w) = resolve_role_effort(&cfg, None, RoleEffortOverrides::default());
    assert!(w.is_empty());
    assert_eq!(r["code"], RoleEffort::High);
    assert_eq!(r["review"], RoleEffort::High);

    // user < profile
    let (_d, cfg) = load_cfg(
        "[user.role_effort]\ncode = 'low'\nplan = 'high'\n[profile.dev.role_effort]\ncode = 'high'\n",
        "[user.role_effort]\nreview = 'low'\n",
    );
    let prof = profile::select(&cfg, Some("dev")).unwrap();
    let (r, w) = resolve_role_effort(&cfg, Some(&prof), RoleEffortOverrides::default());
    assert!(w.is_empty());
    assert_eq!(r["code"], RoleEffort::High);
    assert_eq!(r["plan"], RoleEffort::High);
    assert_eq!(r["review"], RoleEffort::Low);

    // profile < pane
    let pane = table(&[("code", toml::Value::String("low".into()))]);
    let (r, w) = resolve_role_effort(&cfg, Some(&prof), RoleEffortOverrides { pane: Some(pane.clone()), ..Default::default() });
    assert!(w.is_empty());
    assert_eq!(r["code"], RoleEffort::Low);
    assert_eq!(r["plan"], RoleEffort::High);

    // pane < launch
    let (r, w) = resolve_role_effort(
        &cfg,
        Some(&prof),
        RoleEffortOverrides { pane: Some(pane.clone()), launch: map(&[("code", "high")]), ..Default::default() },
    );
    assert!(w.is_empty());
    assert_eq!(r["code"], RoleEffort::High);

    // launch < session
    let (r, w) = resolve_role_effort(
        &cfg,
        Some(&prof),
        RoleEffortOverrides { pane: Some(pane), launch: map(&[("code", "high"), ("design", "low")]), session: map(&[("code", "low")]) },
    );
    assert!(w.is_empty());
    assert_eq!(r["code"], RoleEffort::Low);
    assert_eq!(r["design"], RoleEffort::Low);
    assert_eq!(r["plan"], RoleEffort::High);
    assert_eq!(r["review"], RoleEffort::Low);
    assert_eq!(r["triage"], RoleEffort::High);
    assert_eq!(r["lead"], RoleEffort::Medium);
    assert_eq!(r["read"], RoleEffort::Medium);
}

#[test]
fn partial_maps_resolve_independently_across_all_layers() {
    let (_d, cfg) = load_cfg("[user.role_effort]\nplan = 'high'\n[profile.dev.role_effort]\nreview = 'low'\n", "[user.role_effort]\nlead = 'low'\n");
    let prof = profile::select(&cfg, Some("dev")).unwrap();
    let (r, w) = resolve_role_effort(
        &cfg,
        Some(&prof),
        RoleEffortOverrides {
            pane: Some(table(&[("design", toml::Value::String("high".into()))])),
            launch: map(&[("code", "high")]),
            session: map(&[("read", "low")]),
        },
    );
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(
        r,
        BTreeMap::from([
            ("lead".into(), RoleEffort::Low),
            ("design".into(), RoleEffort::High),
            ("plan".into(), RoleEffort::High),
            ("triage".into(), RoleEffort::High),
            ("review".into(), RoleEffort::Low),
            ("code".into(), RoleEffort::High),
            ("read".into(), RoleEffort::Low),
        ])
    );
}

#[test]
fn effort_only_profile_is_valid_and_refused_profile_supplies_no_overrides() {
    let (_d, cfg) = load_cfg("[user]\ndefault_profile = 'dev'\n[profile.dev.role_effort]\ncode = 'high'\n", "");
    let prof = profile::select(&cfg, None).unwrap();
    assert!(prof.role_effort.is_some());
    let roles = zygo_config::builtin::defaults().role;
    assert_eq!(profile::validate(&prof, &roles, "lead", &CatalogView::default(), Dialect::Anthropic, &BTreeSet::new()), Ok(()));

    // Empty role_effort table sets no part.
    let empty = Profile { name: "dev".into(), role_effort: Some(toml::Value::Table(toml::Table::new())), ..Default::default() };
    assert_eq!(
        profile::validate(&empty, &roles, "lead", &CatalogView::default(), Dialect::Anthropic, &BTreeSet::new()).unwrap_err().message,
        "sets no part"
    );

    // Refused profile: caller passes applied_profile = None, so no profile overrides apply even if default_profile is set.
    let (r, w) = resolve_role_effort(&cfg, None, RoleEffortOverrides::default());
    assert!(w.is_empty());
    assert_eq!(r["code"], RoleEffort::Medium);

    // Malformed role_effort does not drop the profile in validate; launch skips it with a warning.
    let bad = Profile { name: "dev".into(), role_effort: Some(toml::Value::String("bad".into())), ..Default::default() };
    assert_eq!(profile::validate(&bad, &roles, "lead", &CatalogView::default(), Dialect::Anthropic, &BTreeSet::new()), Ok(()));
    let (r, w) = resolve_role_effort(&cfg, Some(&bad), RoleEffortOverrides::default());
    assert_eq!(r["code"], RoleEffort::Medium);
    assert_eq!(w.len(), 1, "{w:?}");
}

#[test]
fn repository_cannot_select_effort() {
    let dir = tempfile::tempdir().unwrap();
    let paths = test_paths(dir.path());
    std::fs::write(&paths.config_file, "[user.role_effort]\ncode = 'low'\n").unwrap();
    let ctx = LoadContext { paths, repo: Some(dir.path().to_path_buf()), team: None };
    let mut cfg = load_with_repo_reader(&ctx, toml::Table::new(), |_| {
        repo_file::from_text("main".into(), "version = 1\n[user.role_effort]\ncode = 'high'\nreview = 'high'\n")
    })
    .unwrap();
    let (r, w) = resolve_role_effort(&cfg, None, RoleEffortOverrides::default());
    assert!(w.is_empty());
    assert_eq!(r["code"], RoleEffort::Low);
    assert_eq!(r["review"], RoleEffort::Medium);

    // Even if a synthetic RepoFile::Found carries [user.role_effort] directly, resolution ignores it.
    cfg.repo_file = repo_file::RepoFile::Found {
        branch: "main".into(),
        table: "[user.role_effort]\ncode = 'high'\ntriage = 'low'\n".parse().unwrap(),
        ignored: vec![],
    };
    let (r, w) = resolve_role_effort(&cfg, None, RoleEffortOverrides::default());
    assert!(w.is_empty());
    assert_eq!(r["code"], RoleEffort::Low);
    assert_eq!(r["triage"], RoleEffort::High);
}

#[test]
fn malformed_types_and_values_warn_and_fall_back() {
    // Non-table user.role_effort falls back to team.user.role_effort with one warning.
    let (_d, cfg) = load_cfg("[user]\nrole_effort = 42\n", "[user.role_effort]\ncode = 'low'\n");
    let (r, w) = resolve_role_effort(&cfg, None, RoleEffortOverrides::default());
    assert_eq!(r["code"], RoleEffort::Low);
    assert_eq!(w.len(), 1, "{w:?}");

    // Bad entry in user falls back to team for that role only; valid sibling in user still applies.
    let (_d, cfg) = load_cfg(
        "[user.role_effort]\ncode = 'ultra'\nreview = 'high'\nplan = 7\nlead = true\ndesign = ['low']\n",
        "[user.role_effort]\ncode = 'low'\nplan = 'low'\nlead = 'high'\n",
    );
    let (r, w) = resolve_role_effort(&cfg, None, RoleEffortOverrides::default());
    assert_eq!(r["code"], RoleEffort::Low);
    assert_eq!(r["review"], RoleEffort::High);
    assert_eq!(r["plan"], RoleEffort::Low);
    assert_eq!(r["lead"], RoleEffort::High);
    assert_eq!(r["design"], RoleEffort::Medium);
    assert_eq!(w.len(), 4, "{w:?}");

    // Malformed pane, launch, and session values fall back independently with warnings.
    let (r, w) = resolve_role_effort(
        &cfg,
        None,
        RoleEffortOverrides {
            pane: Some(toml::Value::String("high".into())),
            launch: BTreeMap::from([("review".into(), toml::Value::Integer(1))]),
            session: BTreeMap::from([("triage".into(), toml::Value::String("High".into()))]),
        },
    );
    assert_eq!(r["review"], RoleEffort::High);
    assert_eq!(r["triage"], RoleEffort::High);
    assert!(w.len() >= 3, "{w:?}");
}

#[test]
fn unknown_and_custom_roles_are_distinct_from_overrides_and_rejected() {
    let user = r#"
[profile.dev.overrides]
code = "m1"

[profile.dev.roles.bench]
model = "m1"
description = "Runs benchmarks."
prompt = "You run benchmarks."

[profile.dev.role_effort]
code = "high"
bench = "low"
mystery = "high"
"#;
    let (_d, cfg) = load_cfg(user, "");
    let prof = profile::select(&cfg, Some("dev")).unwrap();
    assert_eq!(prof.overrides.get("code").map(String::as_str), Some("m1"));
    assert!(prof.roles.contains_key("bench"));

    let (r, w) = resolve_role_effort(&cfg, Some(&prof), RoleEffortOverrides::default());
    assert_eq!(r["code"], RoleEffort::High);
    assert!(!r.contains_key("bench"));
    assert!(!r.contains_key("mystery"));
    assert_eq!(w.len(), 2, "{w:?}");
    assert!(w.iter().any(|line| line.contains("bench")), "{w:?}");
    assert!(w.iter().any(|line| line.contains("mystery")), "{w:?}");

    // Launch and session custom/unknown roles also warn and are excluded.
    let (r, w) = resolve_role_effort(
        &cfg,
        None,
        RoleEffortOverrides { launch: map(&[("bench", "low")]), session: map(&[("nope", "high")]), ..Default::default() },
    );
    assert!(!r.contains_key("bench"));
    assert!(!r.contains_key("nope"));
    assert_eq!(w.len(), 2, "{w:?}");

    // Config check rejects both bench and mystery at profile.dev.role_effort.*
    let layer_v = role_effort_layer_violations(&cfg);
    assert!(layer_v.iter().any(|v| v.severity == Severity::Error && v.path == "profile.dev.role_effort.bench"), "{layer_v:?}");
    assert!(layer_v.iter().any(|v| v.severity == Severity::Error && v.path == "profile.dev.role_effort.mystery"), "{layer_v:?}");
    let cfg_v = check(&cfg.config);
    assert!(cfg_v.iter().any(|v| v.severity == Severity::Error && v.path == "profile.dev.role_effort.bench"), "{cfg_v:?}");
    assert!(cfg_v.iter().any(|v| v.severity == Severity::Error && v.path == "profile.dev.role_effort.mystery"), "{cfg_v:?}");
}

#[test]
fn shadowed_invalid_values_are_rejected_at_check_without_launch_warning() {
    let team = r#"
[user.role_effort]
code = "ultra"
review = 42

[profile.dev.role_effort]
plan = "bad"
unknown = "low"
"#;
    let user = r#"
[user.role_effort]
code = "high"
review = "low"

[profile.dev.role_effort]
plan = "high"

[[loadout.main.window]]
[[loadout.main.window.pane]]
kind = "claude-code"
role_effort = "bad"

[[loadout.main.window.pane]]
kind = "opencode"
[loadout.main.window.pane.role_effort]
code = "medium"
nope = "high"
lead = 9
"#;
    let (_d, cfg) = load_cfg(user, team);
    let prof = profile::select(&cfg, Some("dev")).unwrap();
    let (r, w) = resolve_role_effort(&cfg, Some(&prof), RoleEffortOverrides::default());
    assert_eq!(r["code"], RoleEffort::High);
    assert_eq!(r["review"], RoleEffort::Low);
    assert_eq!(r["plan"], RoleEffort::High);
    assert!(w.is_empty(), "shadowed bad values should not warn at launch: {w:?}");

    let v = role_effort_layer_violations(&cfg);
    for path in [
        "user.role_effort.code",
        "user.role_effort.review",
        "profile.dev.role_effort.plan",
        "profile.dev.role_effort.unknown",
        "loadout.main.window[0].pane[0].role_effort",
        "loadout.main.window[0].pane[1].role_effort.nope",
        "loadout.main.window[0].pane[1].role_effort.lead",
    ] {
        assert!(v.iter().any(|x| x.severity == Severity::Error && x.path == path), "missing {path} in {v:?}");
    }
    assert!(v.iter().any(|x| x.path == "user.role_effort.code" && x.message.contains("team config")), "{v:?}");

    let pane: LoadoutPane = toml::from_str("kind = 'claude-code'\n[role_effort]\ncode = 'high'\n").unwrap();
    assert_eq!(pane.role_effort, Some(table(&[("code", toml::Value::String("high".into()))])));
}

#[test]
fn non_table_shadowed_by_valid_table_is_rejected_at_check() {
    let (_d, cfg) = load_cfg("[user.role_effort]\ncode = 'high'\n", "[user]\nrole_effort = 'high'\n");
    let v = role_effort_layer_violations(&cfg);
    assert!(v.iter().any(|x| x.severity == Severity::Error && x.path == "user.role_effort" && x.message.contains("team config")), "{v:?}");

    let (_d, cfg) = load_cfg("[user.role_effort]\ncode = 'high'\n", "[profile.dev]\nrole_effort = 123\n");
    let v = role_effort_layer_violations(&cfg);
    assert!(v.iter().any(|x| x.severity == Severity::Error && x.path == "profile.dev.role_effort" && x.message.contains("team config")), "{v:?}");
}
