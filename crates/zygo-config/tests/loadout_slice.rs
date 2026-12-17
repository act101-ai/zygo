//! WS-4: the key `slice` of a loadout (workspace slice design WS§6.3 "The key"), its value rule (WS§6.5 hostile
//! input 1), the `config check` error `loadout.<name>.slice`, and the refusal of the key in a repository workspace
//! file (WS-D11, WS§3; acceptance items 7 and 8).
use zygo_config::check::{valid_slice, SLICE_RULE};
use zygo_config::repo_def::{self, Files};
use zygo_config::{Config, Loadout, Severity, Violation};

/// Acceptance item 7: the two good values.
const GOOD: [&str; 2] = ["capped.slice", "a-b.slice"];

/// Acceptance item 7: the six bad values (the last is 80 characters).
fn bad() -> Vec<String> {
    let mut v: Vec<String> = ["a b", "-x.slice", "a-.slice", "a--b.slice", "x"].iter().map(|s| s.to_string()).collect();
    v.push(format!("{}.slice", "a".repeat(74)));
    v
}

fn team(slice: Option<&str>) -> String {
    let key = slice.map(|s| format!("slice = {}\n", toml::Value::String(s.into()))).unwrap_or_default();
    format!("[loadout.team]\n{key}[[loadout.team.window]]\n[[loadout.team.window.pane]]\nkind = \"shell\"\n")
}

fn files(ws: Option<&str>) -> Files {
    Files {
        full_ref: Some("refs/remotes/origin/main".into()),
        commit: "a".repeat(40),
        workspace: ws.map(|t| t.as_bytes().to_vec()),
        profiles: Default::default(),
        filters: None,
        ignored: vec![],
    }
}

#[test]
fn slice_key_parses_from_user_config() {
    let cfg: Config = toml::from_str(&team(Some("capped.slice"))).unwrap();
    assert_eq!(cfg.loadout["team"].slice.as_deref(), Some("capped.slice"));
    let cfg: Config = toml::from_str(&team(None)).unwrap();
    assert_eq!(cfg.loadout["team"].slice, None);
    let text = "[loadout.team]\nslice = 3\n[[loadout.team.window]]\n[[loadout.team.window.pane]]\nkind = \"shell\"\n";
    assert!(toml::from_str::<Config>(text).is_err());
}

#[test]
fn slice_key_absent_is_not_serialized() {
    assert!(!toml::to_string(&Loadout::default()).unwrap().contains("slice"));
    let cfg: Config = toml::from_str(&team(None)).unwrap();
    assert!(!toml::to_string(&cfg.loadout["team"]).unwrap().contains("slice"));
    let cfg: Config = toml::from_str(&team(Some("capped.slice"))).unwrap();
    let text = toml::to_string(&cfg.loadout["team"]).unwrap();
    assert!(text.lines().any(|l| l == "slice = \"capped.slice\""), "{text}");
}

#[test] // WS-D11: the repository loadout has no slice
fn slice_key_repository_loadout_has_no_slice() {
    let def = repo_def::parse(&files(Some("version = 1\n"))).unwrap();
    assert_eq!(repo_def::repository_loadout(&def).unwrap().slice, None);
}

#[test]
fn slice_rule_text_is_the_spec_text() {
    assert_eq!(SLICE_RULE, "must be a slice unit name, for example \"capped.slice\"");
}

#[test]
fn slice_value_rule_takes_the_good_values_of_item_7() {
    for v in GOOD.iter().chain(&["a_b.slice", "A9.slice", "a-b-c.slice"]) {
        assert!(valid_slice(v), "{v:?}");
    }
}

#[test]
fn slice_value_rule_refuses_the_bad_values_of_item_7() {
    for v in bad() {
        assert!(!valid_slice(&v), "{v:?}");
    }
    for v in [".slice", "", "a.b.slice", "capped.SLICE", "c\u{e4}pped.slice", "capped.slice\n", "-.slice", "a-b.slice ", "a/b.slice"] {
        assert!(!valid_slice(v), "{v:?}");
    }
}

#[test]
fn slice_value_rule_limit_is_64_characters() {
    let of = |n: usize| format!("{}.slice", "a".repeat(n - ".slice".len()));
    assert!(valid_slice(&of(64)), "64");
    assert!(!valid_slice(&of(65)), "65");
    assert!(!valid_slice(&of(80)), "80");
}

#[test]
fn slice_config_check_error_path_is_loadout_name_slice() {
    let error = |path: &str| Violation { severity: Severity::Error, path: path.into(), message: SLICE_RULE.into() };
    for v in bad() {
        let cfg: Config = toml::from_str(&team(Some(&v))).unwrap();
        // The message is the rule text only: it does not hold the value (user text).
        assert_eq!(zygo_config::check(&cfg), [error("loadout.team.slice")], "{v:?}");
    }
    for v in GOOD {
        let cfg: Config = toml::from_str(&team(Some(v))).unwrap();
        assert_eq!(zygo_config::check(&cfg), [], "{v:?}");
    }
    let cfg: Config = toml::from_str(&team(None)).unwrap();
    assert_eq!(zygo_config::check(&cfg), []);
    let dotted = team(Some("a b")).replace("loadout.team", "loadout.\"a.b\"");
    let cfg: Config = toml::from_str(&dotted).unwrap();
    assert_eq!(zygo_config::check(&cfg), [error("loadout.\"a.b\".slice")]);
}

#[test] // acceptance item 8, WS-D11, WS§3: the R§6.2 allow-list refuses the key
fn slice_key_is_refused_in_a_repository_workspace_file() {
    assert_eq!(
        repo_def::parse(&files(Some("version = 1\nslice = \"capped.slice\"\n"))),
        Err(".zygo/workspace.toml: slice: not allowed in a repository file".to_string())
    );
    assert_eq!(
        repo_def::parse(&files(Some("version = 1\n[members.a]\nslice = \"capped.slice\"\n"))),
        Err(".zygo/workspace.toml: members.a.slice: not allowed in a repository file".to_string())
    );
}
