//! MK§6.8, MK§11 items 3 and 11: a legacy plugin id (`act101:<moved plugin>`) reads as the id of the marketplace
//! `zygo` in each config reader, and `zygo config check` prints one warning for each. No network, no process
//! environment change.

use std::collections::BTreeSet;

use zygo_config::legacy::{alias, MOVED};
use zygo_config::style_name::StyleName;
use zygo_config::{check, load_with_builtin, LoadContext, Severity};
use zygo_core::paths::Paths;
use zygo_core::Dialect;

const BUILTIN: &str = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"act-lite\"]\n";

/// The merged config of a team layer `team` and a user config `user`, in a folder that `d` owns.
fn merged(d: &tempfile::TempDir, user: &str, team: Option<&str>) -> zygo_config::Merged {
    let paths = Paths {
        config_file: d.path().join("config.toml"),
        cache_dir: d.path().join("cache"),
        data_dir: d.path().join("data"),
        sessions_dir: d.path().join("cache/sessions"),
        marketplaces_dir: d.path().join("cache/marketplaces"),
        plugin_store: d.path().join("data/plugins"),
        approvals_file: d.path().join("data/approvals.toml"),
        usage_db: d.path().join("data/usage.db"),
    };
    std::fs::write(&paths.config_file, user).unwrap();
    load_with_builtin(&LoadContext { paths, repo: None, team: team.map(|t| t.parse().unwrap()) }, BUILTIN.parse().unwrap()).unwrap()
}

fn warnings(m: &zygo_config::Merged) -> Vec<(String, String)> {
    check(&m.config).into_iter().filter(|v| v.message.starts_with("legacy plugin id")).map(|v| (v.path, v.message)).collect()
}

#[test]
fn mk_upgrade_3_check_prints_one_warning_for_each_legacy_id_with_the_new_id() {
    let d = tempfile::tempdir().unwrap();
    let team = r#"
[plugins]
enable = ["act101:zygo-loop", "act101:zygo-mail", "act101:act101"]
disable = ["act101:zygo-hud"]
output_style = "act101:structured-dialog"

[profile.bench]
plugins = { "act101:zygo-work" = true, "acme:x" = false }
output_style = "act101:structured-dialog:fancy"
"#;
    let m = merged(&d, "", Some(team));
    let w = warnings(&m);
    let got: Vec<(&str, &str)> = w.iter().map(|(p, m)| (p.as_str(), m.as_str())).collect();
    assert_eq!(
        got,
        [
            ("plugins.enable[1]", "legacy plugin id; use zygo:zygo-mail"),
            ("plugins.disable[0]", "legacy plugin id; use zygo:zygo-hud"),
            ("plugins.output_style", "legacy plugin id; use zygo:structured-dialog"),
            ("profile.bench.plugins.\"act101:zygo-work\"", "legacy plugin id; use zygo:zygo-work"),
            ("profile.bench.output_style", "legacy plugin id; use zygo:structured-dialog:fancy"),
        ]
    );
    // A legacy id is a warning, never an error; the style name is known through the alias.
    let all = check(&m.config);
    assert!(all.iter().filter(|v| v.severity == Severity::Error).all(|v| !v.message.contains("legacy")), "{all:?}");
    assert!(!all.iter().any(|v| v.message == "unknown marketplace"), "{all:?}");
}

#[test]
fn mk_upgrade_3_a_config_with_new_ids_has_no_legacy_warning() {
    let d = tempfile::tempdir().unwrap();
    let m = merged(&d, "[plugins]\nenable = [\"zygo:zygo-mail\", \"act101:act101\"]\n", None);
    assert_eq!(warnings(&m), vec![]);
}

#[test]
fn alias_reads_the_style_name_and_the_profile_key() {
    for p in MOVED {
        assert_eq!(StyleName::parse(&format!("act101:{p}")).unwrap().to_string(), format!("zygo:{p}"));
    }
    // A user marketplace named act101 keeps each other plugin.
    assert_eq!(StyleName::parse("act101:act101").unwrap().marketplace, "act101");
    assert_eq!(alias("act101:act101"), "act101:act101");
}

#[test]
fn mk_upgrade_11_a_profile_key_with_a_legacy_id_is_known_when_the_new_id_is() {
    use zygo_config::profile::{select, validate};
    let d = tempfile::tempdir().unwrap();
    let m = merged(&d, "[profile.p]\nplugins = { \"act101:zygo-hud\" = true }\n", None);
    let p = select(&m, Some("p")).unwrap();
    let known: BTreeSet<String> = ["zygo:zygo-hud".to_string()].into();
    let c = &m.config;
    let r = validate(&p, &c.role, &c.main_role, &c.catalog.view(), Dialect::Anthropic, &known);
    assert!(r.is_ok(), "{r:?}");
}
