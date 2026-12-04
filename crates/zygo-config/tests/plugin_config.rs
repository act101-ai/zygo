//! The `[plugin.<name>]` tables over the config layers (plugin host design PH§6.4 `config`) and the profile key
//! `plugins_exact` (PH§6.9, D22). Node PH-6.

use std::path::Path;

use toml::{Table, Value};
use zygo_config::layers::load_with_repo_reader;
use zygo_config::profile::select;
use zygo_config::*;
use zygo_core::paths::Paths;

#[must_use = "the directory is removed when this value drops; bind it"]
struct Cx {
    _d: tempfile::TempDir,
    c: LoadContext,
}

/// A load context with `user` as the user config file, `team` as the team layer and a repository directory.
fn ctx(user: &str, team: Option<&str>) -> Cx {
    let d = tempfile::Builder::new().prefix("zygo-ph6-").tempdir().unwrap();
    let p = d.path();
    let config_file = p.join("config.toml");
    std::fs::write(&config_file, user).unwrap();
    let paths = Paths {
        config_file,
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    };
    let repo = Some(p.to_path_buf());
    Cx { c: LoadContext { paths, repo, team: team.map(|t| toml::from_str(t).unwrap()) }, _d: d }
}

/// Layers 1-4 with `repo` as the `.zygo.toml` of the default branch (`None`: no file).
fn load_all(user: &str, team: Option<&str>, repo: Option<&str>) -> Merged {
    let cx = ctx(user, team);
    let builtin = Table::try_from(zygo_config::builtin::defaults()).unwrap();
    load_with_repo_reader(&cx.c, builtin, |_: &Path| match repo {
        Some(text) => repo_file::from_text("main".into(), text),
        None => RepoFile::Absent,
    })
    .unwrap()
}

fn plugin_table(m: &Merged, name: &str) -> Table {
    m.config.plugin.get(name).cloned().unwrap_or_else(|| panic!("no [plugin.{name}] table"))
}

#[test]
fn plugin_keys_merge_key_by_key_over_the_layers() {
    let team = "[plugin.\"act101:zygo-mail\"]\nteam_only = 1\nuser_over_team = \"team\"\nrepo_over_all = \"team\"\n";
    let user = "[plugin.\"act101:zygo-mail\"]\nuser_only = 2\nuser_over_team = \"user\"\nrepo_over_all = \"user\"\n";
    let repo = "version = 1\n[plugin.\"act101:zygo-mail\"]\nrepo_over_all = \"repo\"\n";
    let m = load_all(user, Some(team), Some(repo));
    assert!(m.warnings.is_empty(), "warnings: {:?}", m.warnings);
    let t = plugin_table(&m, "act101:zygo-mail");
    assert_eq!(t.get("team_only"), Some(&Value::Integer(1)));
    assert_eq!(t.get("user_only"), Some(&Value::Integer(2)));
    assert_eq!(t.get("user_over_team"), Some(&Value::String("user".into())));
    assert_eq!(t.get("repo_over_all"), Some(&Value::String("repo".into())));
    assert_eq!(t.len(), 4);
    assert_eq!(m.source_of("plugin.\"act101:zygo-mail\".team_only"), Layer::Team);
    assert_eq!(m.source_of("plugin.\"act101:zygo-mail\".user_over_team"), Layer::User);
    assert_eq!(m.source_of("plugin.\"act101:zygo-mail\".repo_over_all"), Layer::Repository);
}

#[test]
fn a_table_for_a_plugin_that_is_not_installed_loads_and_is_kept() {
    let user = "[plugin.\"nowhere:not-installed\"]\nlevel = \"high\"\n[plugin.\"nowhere:not-installed\".nested]\nn = 3\n";
    let m = load_all(user, None, None);
    let t = plugin_table(&m, "nowhere:not-installed");
    assert_eq!(t.get("level"), Some(&Value::String("high".into())));
    assert_eq!(t.get("nested").and_then(|n| n.get("n")), Some(&Value::Integer(3)));
    assert!(check(&m.config).is_empty(), "{:?}", check(&m.config));
}

#[test]
fn plugins_exact_with_a_plugins_map_loads() {
    let user = "[profile.bench]\nplugins_exact = true\nplugins = { \"act101:zygo-loop\" = true }\n";
    let m = load_all(user, None, None);
    let p = &m.config.profile["bench"];
    assert!(p.plugins_exact);
    assert_eq!(p.plugins.get("act101:zygo-loop"), Some(&true));
    let selected = select(&m, Some("bench")).unwrap();
    assert!(selected.plugins_exact);
    assert_eq!(selected.plugins, p.plugins);
    assert!(check(&m.config).is_empty(), "{:?}", check(&m.config));
}

#[test]
fn plugins_exact_outside_a_profile_is_refused_by_config_check() {
    for (user, path) in [("plugins_exact = true\n", "plugins_exact"), ("[plugins]\nplugins_exact = true\n", "plugins.plugins_exact")] {
        let m = load_all(user, None, None);
        let v = check(&m.config);
        assert!(v.iter().any(|v| v.severity == Severity::Error && v.path == path && v.message.contains("[profile.<name>]")), "{user:?}: {v:?}");
    }
}

#[test]
fn a_config_with_neither_key_loads_as_today() {
    let user = "[profile.p]\nplugins = { \"act101:zygo-loop\" = true }\n";
    let m = load_all(user, None, None);
    assert!(m.config.plugin.is_empty());
    assert!(!m.config.profile["p"].plugins_exact);
    assert!(!select(&m, Some("p")).unwrap().plugins_exact);
    assert!(check(&m.config).is_empty(), "{:?}", check(&m.config));
    let empty = load_all("", None, None);
    assert_eq!(empty.config, load_all("", None, None).config);
    assert!(empty.config.plugin.is_empty());
    assert!(check(&empty.config).is_empty());
}
