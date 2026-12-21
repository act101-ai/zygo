//! UP-7: the flag `[update.clients.<id>] announce` (client model design K§6.5.4 "Flag" and "Release source", K§11
//! item 50): its default is NOT the client's `announces_own_updates` fact; only user config sets it; `announce = true`
//! for a client with no release source is a `zygo config check` error.

use std::path::PathBuf;

use zygo_config::check::Severity;
use zygo_config::layers::load_with_repo_reader;
use zygo_config::*;
use zygo_core::paths::Paths;
use zygo_core::{Agent, ClientSpec};

const TEAM_DROP: &str = "config: [update] in team config ignored; only user config may set them";
const REPO_DROP: &str =
    ".zygo.toml: [update] ignored; the repository file may set only [guards], [navigation], [limits], [work], [plugin], [plugins] selection and [statusline] program";

#[must_use = "the directory is removed when this value drops; bind it"]
struct Cx {
    _d: tempfile::TempDir,
    c: LoadContext,
}

fn ctx(user: &str, team: Option<&str>, repo: Option<PathBuf>) -> Cx {
    let d = tempfile::Builder::new().prefix("zygo-up7-").tempdir().unwrap();
    let p = d.path();
    std::fs::write(p.join("config.toml"), user).unwrap();
    let paths = Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    };
    Cx { c: LoadContext { paths, repo, team: team.map(|t| toml::from_str(t).unwrap()) }, _d: d }
}

fn announce(id: &str, on: bool) -> String {
    format!("[update.clients.{id}]\nannounce = {on}\n")
}

fn path_of(id: &str) -> String {
    format!("update.clients.{id}.announce")
}

/// The default of each client's flag is NOT its fact; a spec copy with the other fact flips the default.
#[test]
fn upclients_default_flag_is_not_the_fact_for_each_client() {
    let cfg = Config::default();
    for a in Agent::ALL {
        let s = a.spec();
        assert_eq!(announce_client_updates(&cfg, s), !s.announces_own_updates, "{}", s.id);
        let flipped = ClientSpec { announces_own_updates: !s.announces_own_updates, ..s.clone() };
        assert_eq!(announce_client_updates(&cfg, &flipped), s.announces_own_updates, "{}", s.id);
    }
}

/// Item 50: `announce = true` in user config turns the flag on; `announce = false` turns it off for a client whose
/// fact is `false`.
#[test]
fn upclients_user_config_announce_turns_the_flag_on_and_off() {
    for a in Agent::ALL {
        let s = a.spec();
        let cx = ctx(&announce(s.id, true), None, None);
        let m = load(&cx.c).unwrap();
        assert!(announce_client_updates(&m.config, s), "{}", s.id);
        assert_eq!(m.source_of(&path_of(s.id)), Layer::User, "{}", s.id);
        let off = ClientSpec { announces_own_updates: false, ..s.clone() };
        let cx = ctx(&announce(s.id, false), None, None);
        let m = load(&cx.c).unwrap();
        assert!(!announce_client_updates(&m.config, &off), "{}", s.id);
        assert!(announce_client_updates(&Config::default(), &off), "{}", s.id);
    }
}

/// Item 50: the same key in the team layer or in a repository layer has no effect, with the drop warning.
#[test]
fn upclients_team_and_repository_layers_have_no_effect() {
    for a in Agent::ALL {
        let s = a.spec();
        let default = !s.announces_own_updates;
        let cx = ctx("", Some(&announce(s.id, !default)), None);
        let m = load(&cx.c).unwrap();
        assert_eq!(announce_client_updates(&m.config, s), default, "{}", s.id);
        assert_eq!(m.warnings, [TEAM_DROP], "{}", s.id);
        let cx = ctx("", None, Some(PathBuf::from("repo")));
        let builtin = toml::Table::try_from(builtin::defaults()).unwrap();
        let text = format!("version = 1\n{}", announce(s.id, !default));
        let m = load_with_repo_reader(&cx.c, builtin, |_| repo_file::from_text("main".into(), &text)).unwrap();
        assert_eq!(announce_client_updates(&m.config, s), default, "{}", s.id);
        assert_eq!(m.warnings, [REPO_DROP], "{}", s.id);
    }
}

/// K§6.5.4 "Release source": `announce = true` for a client with no release source is one `config check` error; for
/// a client with a source it is none. The default config gives no `update.clients` violation.
#[test]
fn upclients_announce_true_with_no_release_source_is_a_config_check_error() {
    assert!(Agent::ALL.iter().any(|a| a.spec().release_source.is_none()), "no client without a release source");
    for a in Agent::ALL {
        let s = a.spec();
        let cfg = toml::from_str::<Config>(&announce(s.id, true)).unwrap();
        let found: Vec<Severity> = check(&cfg).into_iter().filter(|v| v.path == path_of(s.id)).map(|v| v.severity).collect();
        let want = if s.release_source.is_none() { vec![Severity::Error] } else { Vec::new() };
        assert_eq!(found, want, "{}", s.id);
    }
    let none: Vec<String> = check(&Config::default()).into_iter().map(|v| v.path).filter(|p| p.starts_with("update.clients")).collect();
    assert_eq!(none, Vec::<String>::new());
}

/// A key of `[update.clients]` that is not a client id is a warning `unknown client` (D81 m, plan R6 A).
#[test]
fn upclients_unknown_client_id_is_a_warning() {
    let cfg = toml::from_str::<Config>("[update.clients.nope]\nannounce = true\n").unwrap();
    let found: Vec<(Severity, String, String)> =
        check(&cfg).into_iter().filter(|v| v.path.starts_with("update.clients")).map(|v| (v.severity, v.path, v.message)).collect();
    assert_eq!(found, [(Severity::Warning, "update.clients.nope".to_string(), "unknown client".to_string())]);
}
