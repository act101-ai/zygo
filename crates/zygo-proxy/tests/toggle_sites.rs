//! FM-2: the two `profile_features` functions read the toggle keys from the registry (feature modules design FM§6.3,
//! FM§6.16, acceptance item 8).

use std::sync::Arc;

use tempfile::TempDir;
use zygo_config::profile::Profile;
use zygo_config::{load, LoadContext, Merged};
use zygo_core::module::{toggle_keys, ToggleKey};
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_proxy::server::StartOpts;
use zygo_proxy::session::{LaunchMode, SessionRequest};
use zygo_proxy::team::TeamConfigReply;
use zygo_proxy::Proxy;

/// Each toggle key of the registry: the key of each module of `Module::ALL` that has one, then each key of the
/// plugins of the default set that moved out of a module (`toggle_keys`, plugin host design PH§6.13).
fn keys() -> Vec<ToggleKey> {
    toggle_keys()
}

fn both_flags(keys: &[ToggleKey]) {
    assert!(keys.iter().any(|k| k.profile) && keys.iter().any(|k| !k.profile), "both flag values occur: {keys:?}");
}

/// The merged config of a temp home whose user config file is `text`.
fn loaded(d: &TempDir, text: &str) -> Merged {
    let d = d.path();
    let paths = Paths {
        config_file: d.join("config.toml"),
        cache_dir: d.join("cache"),
        data_dir: d.join("data"),
        sessions_dir: d.join("cache/sessions"),
        marketplaces_dir: d.join("cache/marketplaces"),
        plugin_store: d.join("data/plugins"),
        approvals_file: d.join("data/approvals.toml"),
        usage_db: d.join("data/usage.db"),
    };
    std::fs::write(&paths.config_file, text).unwrap();
    load(&LoadContext { paths, repo: None, team: None }).unwrap()
}

#[test]
fn togglekeys_team_reply_passes_a_profile_key_exactly_when_the_flag_is_set() {
    let keys = keys();
    both_flags(&keys);
    for k in keys {
        let d = TempDir::new().unwrap();
        let m = loaded(&d, &format!("[profile.x.features]\n{} = {}\n", k.key, !k.default));
        let team = TeamConfigReply::from_merged(&m).team;
        let x = &team["profile"]["x"];
        if k.profile {
            let want = toml::Table::from_iter([(k.key.to_string(), toml::Value::Boolean(!k.default))]);
            assert_eq!(x.get("features"), Some(&toml::Value::Table(want)), "profile key {}", k.key);
        } else {
            assert!(x.get("features").is_none(), "key {} goes out: {x:?}", k.key);
        }
    }
}

#[test]
fn togglekeys_session_takes_a_profile_key_exactly_when_the_flag_is_set() {
    let keys = keys();
    both_flags(&keys);
    let d = TempDir::new().unwrap();
    let h = Proxy::start_local_with(Arc::new(loaded(&d, "")), StartOpts::default()).unwrap();
    for k in &keys {
        let mut features = toml::Table::new();
        features.insert(k.key.to_string(), toml::Value::Boolean(!k.default));
        let req = SessionRequest {
            agent: "claude-code".parse::<Agent>().unwrap(),
            agent_version: "2.1.328".into(),
            profile: Some(Profile { name: "p".into(), features: Some(features), ..Default::default() }),
            mode: LaunchMode::Key,
            repo: None,
            work: None,
            pane_learn_capture: None,
            learn_capture: None,
            stored_values: Vec::new(),
            known_plugins: Default::default(),
            plugin_set: None,
        };
        let g = h.create_session(req).unwrap();
        let f = h.session(&g.session).unwrap().features();
        if k.profile {
            assert_eq!(g.profile_warning, None, "profile key {}", k.key);
            assert_eq!(f.toggle(k.key), Some(!k.default), "profile key {}", k.key);
        } else {
            assert_eq!(g.profile_warning.as_deref(), Some(format!("profile.p.features.{}: not a feature key", k.key).as_str()));
            assert_eq!(f.toggle(k.key), Some(k.default), "key {}", k.key);
        }
        for o in keys.iter().filter(|o| o.key != k.key) {
            assert_eq!(f.toggle(o.key), Some(o.default), "other key {} with {}", o.key, k.key);
        }
    }
    h.shutdown();
}

/// The part of `src` from `marker` (which occurs exactly once) to the first line `}` after it.
fn body<'a>(src: &'a str, marker: &str) -> &'a str {
    assert_eq!(src.matches(marker).count(), 1, "marker {marker:?} occurs once");
    let start = src.find(marker).unwrap();
    let len = src[start..].find("\n}\n").expect("the body ends");
    &src[start..start + len]
}

/// The names of toggle keys in `body` (D54 h): a string literal equal to a key, `.<key>` not followed by an identifier
/// character or `.`, and `<key>:` (not after an identifier character) not followed by `:`.
fn toggle_names(body: &str, keys: &[&str]) -> Vec<String> {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = Vec::new();
    for k in keys {
        if body.contains(&format!("\"{k}\"")) {
            out.push(format!("string literal \"{k}\""));
        }
        for (i, _) in body.match_indices(&format!(".{k}")) {
            let next = body[i + 1 + k.len()..].chars().next();
            if !next.is_some_and(|c| ident(c) || c == '.') {
                out.push(format!("field read .{k}"));
            }
        }
        for (i, _) in body.match_indices(&format!("{k}:")) {
            let prev = body[..i].chars().next_back();
            let next = body[i + k.len() + 1..].chars().next();
            if !prev.is_some_and(ident) && next != Some(':') {
                out.push(format!("field name {k}:"));
            }
        }
    }
    out
}

#[test]
fn togglekeys_profile_features_name_no_toggle_key() {
    let keys: Vec<&str> = keys().iter().map(|k| k.key).collect();
    let mut found = Vec::new();
    for (file, src) in [("team.rs", include_str!("../src/team.rs")), ("session.rs", include_str!("../src/session.rs"))] {
        found.extend(toggle_names(body(src, "fn profile_features("), &keys).into_iter().map(|n| format!("{file}: {n}")));
    }
    assert!(found.is_empty(), "profile_features names toggle keys: {found:?}");
}
