//! The scoped `auto_tmux` setting (auto-tmux design §4.6, D5): layer precedence, bad values, and `config check`.

use std::path::{Path, PathBuf};
use std::process::Command;

use toml::Value;
use zygo_config::check::{auto_tmux_layer_violations, is_auto_tmux_violation};
use zygo_config::layers::WORKSPACE_ONLY_IGNORED;
use zygo_config::*;
use zygo_core::paths::Paths;

const BOOL: &str = "must be true or false";
const REPO_IGNORED_TAIL: &str =
    "ignored; the repository file may set only [guards], [navigation], [limits], [work], [plugin], [plugins] selection and [statusline] program";

fn auto(v: &str) -> String {
    format!("[workspace]\nauto_tmux = {v}\n")
}

fn prof(v: &str) -> String {
    format!("[profile.p]\nprompt = \"x\"\nauto_tmux = {v}\n")
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// The config loaded from a user file, a team table and a `.zygo.toml` committed to a real repository, so the
/// repository-file filter runs.
fn load_all(team: Option<&str>, user: &str, repo: Option<&str>) -> Merged {
    let d = tempfile::Builder::new().prefix("zygo-auto-tmux-").tempdir().unwrap();
    let config_file = d.path().join("config.toml");
    std::fs::write(&config_file, user).unwrap();
    let paths = Paths {
        config_file,
        cache_dir: d.path().join("cache"),
        data_dir: d.path().join("data"),
        sessions_dir: d.path().join("cache/sessions"),
        marketplaces_dir: d.path().join("cache/marketplaces"),
        plugin_store: d.path().join("data/plugins"),
        approvals_file: d.path().join("data/approvals.toml"),
        usage_db: d.path().join("data/usage.db"),
    };
    let repo: Option<PathBuf> = repo.map(|text| {
        let r = d.path().join("repo");
        std::fs::create_dir(&r).unwrap();
        git(&r, &["init", "-b", "main"]);
        std::fs::write(r.join(".zygo.toml"), format!("version = 1\n{text}")).unwrap();
        git(&r, &["add", "."]);
        git(&r, &["commit", "-m", "x"]);
        r
    });
    let ctx = LoadContext { paths, repo, team: team.map(|t| toml::from_str(t).unwrap()) };
    // A git call past its 2 s bound on a loaded machine gives `Unread`: read again.
    let mut m = load(&ctx).unwrap();
    for _ in 0..3 {
        if !matches!(m.repo_file, RepoFile::Unread { .. }) {
            break;
        }
        m = load(&ctx).unwrap();
    }
    m
}

fn resolved(m: &Merged, profile: Option<&str>, flag: Option<bool>) -> (bool, Vec<String>) {
    resolve_auto_tmux(m, profile, flag)
}

fn violations(m: &Merged) -> Vec<String> {
    auto_tmux_layer_violations(m).iter().map(ToString::to_string).collect()
}

#[test]
fn default_is_on_and_silent() {
    let m = load_all(None, "", None);
    assert_eq!(resolved(&m, None, None), (true, vec![]));
    assert_eq!(resolved(&m, Some("absent"), None), (true, vec![]));
    assert_eq!(violations(&m), Vec::<String>::new());
}

#[test]
fn each_layer_wins_over_the_layers_below_it() {
    for on in [false, true] {
        let (v, other) = (on.to_string(), (!on).to_string());
        let (v, other) = (v.as_str(), other.as_str());
        // team over built-in
        assert_eq!(resolved(&load_all(Some(&auto(v)), "", None), None, None), (on, vec![]));
        // user over team
        assert_eq!(resolved(&load_all(Some(&auto(other)), &auto(v), None), None, None), (on, vec![]));
        // repository over user
        assert_eq!(resolved(&load_all(Some(&auto(other)), &auto(other), Some(&auto(v))), None, None), (on, vec![]));
        // profile over repository
        let m = load_all(Some(&auto(other)), &(auto(other) + &prof(v)), Some(&auto(other)));
        assert_eq!(resolved(&m, Some("p"), None), (on, vec![]));
        // a profile that is not selected does not apply
        assert_eq!(resolved(&m, None, None), (!on, vec![]));
        // the flag over profile
        assert_eq!(resolved(&m, Some("p"), Some(!on)), (!on, vec![]));
    }
}

#[test]
fn a_team_preset_profile_applies() {
    let m = load_all(Some(&prof("false")), "", None);
    assert_eq!(resolved(&m, Some("p"), None), (false, vec![]));
}

#[test]
fn the_merged_config_carries_the_value_and_its_source() {
    let m = load_all(Some(&auto("true")), "", Some(&auto("false")));
    assert_eq!(m.config.workspace.auto_tmux, Some(Value::Boolean(false)));
    assert_eq!(m.source_of("workspace.auto_tmux"), Layer::Repository);
    let shown = m.show(None, &|_| true);
    assert!(shown.contains("workspace.auto_tmux = false  # repository\n"), "{shown}");
}

#[test]
fn a_bad_value_warns_once_and_falls_through_one_layer() {
    let bad = "\"no\"";
    let user_w = "zygo: [workspace] auto_tmux ignored: must be true or false";
    let team_w = "zygo: [workspace] auto_tmux in team config ignored: must be true or false";
    let repo_w = "zygo: [workspace] auto_tmux in .zygo.toml ignored: must be true or false";
    let prof_w = "zygo: [profile.p] auto_tmux ignored: must be true or false";

    let m = load_all(Some(&auto(bad)), "", None);
    assert_eq!(resolved(&m, None, None), (true, vec![team_w.into()]));
    let m = load_all(Some(&auto("false")), &auto("1"), None);
    assert_eq!(resolved(&m, None, None), (false, vec![user_w.into()]));
    let m = load_all(None, &auto("false"), Some(&auto("{ a = 1 }")));
    assert_eq!(resolved(&m, None, None), (false, vec![repo_w.into()]));
    let m = load_all(None, &prof("[true]"), Some(&auto("false")));
    assert_eq!(resolved(&m, Some("p"), None), (false, vec![prof_w.into()]));
    // every layer bad: one line each, highest first, then the default
    let m = load_all(Some(&auto("1979-05-27")), &(auto(bad) + &prof("0.5")), Some(&auto(bad)));
    assert_eq!(resolved(&m, Some("p"), None), (true, vec![prof_w.into(), repo_w.into(), user_w.into(), team_w.into()]));
    // the flag hides the lower layers, bad or not
    assert_eq!(resolved(&m, Some("p"), Some(false)), (false, vec![]));
}

#[test]
fn team_workspace_keeps_only_auto_tmux() {
    // alone: no warning
    let m = load_all(Some(&auto("false")), "", None);
    assert_eq!(m.warnings, Vec::<String>::new());
    assert!(m.team_keys.contains("workspace.auto_tmux"));
    // with other keys: they are dropped before the parse, with the AU22 line
    let team = "[workspace]\nauto_tmux = false\ndrain_timeout = 3\ndefault_loadout = \"evil\"\n";
    let m = load_all(Some(team), "", None);
    assert_eq!(m.warnings, [WORKSPACE_ONLY_IGNORED]);
    assert_eq!((m.config.workspace.drain_timeout.as_str(), m.config.workspace.default_loadout.as_str()), ("10m", "solo"));
    assert_eq!(resolved(&m, None, None), (false, vec![]));
    // no auto_tmux, or not a table: as before
    for team in ["[workspace]\n", "workspace = 3\n", "[workspace]\ndrain_timeout = \"1s\"\n"] {
        let m = load_all(Some(team), "", None);
        assert_eq!(m.warnings, [WORKSPACE_ONLY_IGNORED], "{team}");
        assert_eq!(m.config.workspace, WorkspaceConfig::default(), "{team}");
    }
    // [loadout] is still dropped beside an accepted auto_tmux
    let m = load_all(Some("[workspace]\nauto_tmux = false\n[loadout.x]\n"), "", None);
    assert_eq!(m.warnings, [WORKSPACE_ONLY_IGNORED]);
    assert!(m.config.loadout.is_empty());
}

#[test]
fn repository_workspace_keeps_only_auto_tmux() {
    let ignored = |m: &Merged| match &m.repo_file {
        RepoFile::Found { ignored, .. } => ignored.clone(),
        other => panic!("{other:?}"),
    };
    let m = load_all(None, "", Some(&auto("false")));
    assert_eq!((ignored(&m), m.warnings.clone()), (vec![], vec![]));
    // beside auto_tmux, each other key is named and dropped, a wrongly typed one too
    let m = load_all(None, "", Some("[workspace]\nauto_tmux = false\ndrain_timeout = 3\npool = \"/x\"\n"));
    assert_eq!(ignored(&m), ["workspace.drain_timeout", "workspace.pool"]);
    assert_eq!((m.config.workspace.drain_timeout.as_str(), &m.config.workspace.pool), ("10m", &None));
    assert_eq!(m.warnings, [format!(".zygo.toml: [workspace.drain_timeout], [workspace.pool] {REPO_IGNORED_TAIL}")]);
    assert_eq!(resolved(&m, None, None), (false, vec![]));
    // no auto_tmux, or not a table: as before
    for repo in ["[workspace]\n", "workspace = 3\n", "[workspace]\ndrain_timeout = \"1s\"\n", "[[workspace]]\nauto_tmux = false\n"] {
        let m = load_all(None, "", Some(repo));
        assert_eq!(ignored(&m), ["workspace"], "{repo}");
        assert_eq!(m.warnings, [format!(".zygo.toml: [workspace] {REPO_IGNORED_TAIL}")], "{repo}");
        assert_eq!(m.config.workspace, WorkspaceConfig::default(), "{repo}");
    }
    // a repository sets no profile
    let m = load_all(None, "", Some(&prof("false")));
    assert_eq!((ignored(&m), resolved(&m, Some("p"), None)), (vec!["profile".to_string()], (true, vec![])));
}

#[test]
fn check_refuses_a_bad_value_at_every_layer_even_when_hidden() {
    let m = load_all(Some(&(auto("\"t\"") + &prof("1"))), &(auto("2") + "[profile.q]\nauto_tmux = []\n"), Some(&auto("\"r\"")));
    assert_eq!(
        violations(&m),
        [
            format!("workspace.auto_tmux: {BOOL} (team config)"),
            format!("profile.p.auto_tmux: {BOOL} (team config)"),
            format!("workspace.auto_tmux: {BOOL} (user config)"),
            format!("profile.q.auto_tmux: {BOOL} (user config)"),
            format!("workspace.auto_tmux: {BOOL} (repository config)"),
        ]
    );
    assert!(auto_tmux_layer_violations(&m).iter().all(|v| v.severity == Severity::Error && !is_auto_tmux_violation(v)));
    // a higher good value does not hide a lower bad one
    let m = load_all(Some(&auto("\"t\"")), &auto("true"), None);
    assert_eq!(violations(&m), [format!("workspace.auto_tmux: {BOOL} (team config)")]);
}

#[test]
fn check_of_the_merged_config_refuses_a_bad_value() {
    let m = load_all(None, &(auto("\"no\"") + &prof("\"no\"")), None);
    let found: Vec<_> = check(&m.config).into_iter().filter(is_auto_tmux_violation).map(|v| v.to_string()).collect();
    assert_eq!(found, [format!("profile.p.auto_tmux: {BOOL}"), format!("workspace.auto_tmux: {BOOL}")]);
    let m = load_all(None, &(auto("false") + &prof("true")), None);
    assert!(!check(&m.config).iter().any(is_auto_tmux_violation));
}

#[test]
fn a_profile_that_sets_only_auto_tmux_sets_a_part() {
    let m = load_all(None, "[profile.p]\nauto_tmux = false\n", None);
    let p = zygo_config::profile::select(&m, Some("p")).unwrap();
    assert_eq!(p.auto_tmux, Some(Value::Boolean(false)));
    let v = zygo_config::profile::validate(&p, &Default::default(), "lead", &m.config.catalog.view(), Dialect::Anthropic, &Default::default());
    assert_eq!(v, Ok(()));
}
