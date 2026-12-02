//! FM-2: the profile check reads the toggle keys from the registry (feature modules design FM§6.3, FM§6.16,
//! acceptance item 8).

use std::collections::{BTreeMap, BTreeSet};

use zygo_config::profile::{validate, Profile};
use zygo_config::{CatalogView, Dialect};
use zygo_core::module::{Module, Toggle, ToggleKey};

/// The toggle key of each module of `Module::ALL` that has one, in that order.
fn keys() -> Vec<ToggleKey> {
    Module::ALL
        .iter()
        .filter_map(|m| match m.spec().toggle {
            Toggle::Key(k) => Some(k),
            Toggle::Always => None,
        })
        .collect()
}

/// `validate` of the smallest valid profile `m` whose features hold only `key = value`.
fn check(key: &str, value: toml::Value) -> Result<(), zygo_config::check::Violation> {
    let mut features = toml::Table::new();
    features.insert(key.to_string(), value);
    let p = Profile { name: "m".into(), features: Some(features), ..Default::default() };
    validate(&p, &BTreeMap::new(), "lead", &CatalogView::default(), Dialect::Anthropic, &BTreeSet::new())
}

#[test]
fn togglekeys_profile_sets_a_key_exactly_when_the_flag_is_set() {
    let keys = keys();
    assert!(keys.iter().any(|k| k.profile) && keys.iter().any(|k| !k.profile), "both flag values occur: {keys:?}");
    for k in keys {
        let got = check(k.key, toml::Value::Boolean(!k.default));
        if k.profile {
            assert!(got.is_ok(), "profile key {}: {got:?}", k.key);
        } else {
            let v = got.expect_err(k.key);
            assert_eq!(v.path, format!("profile.m.features.{}", k.key));
            assert_eq!(v.message, "not a feature key");
        }
    }
}

#[test]
fn togglekeys_profile_value_of_a_profile_key_must_be_a_bool() {
    let keys = keys();
    assert!(keys.iter().any(|k| k.profile) && keys.iter().any(|k| !k.profile), "both flag values occur: {keys:?}");
    for k in keys {
        let v = check(k.key, toml::Value::Integer(1)).expect_err(k.key);
        assert_eq!(v.path, format!("profile.m.features.{}", k.key));
        let want = if k.profile { "must be true or false" } else { "not a feature key" };
        assert_eq!(v.message, want, "key {}", k.key);
    }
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
fn togglekeys_features_ok_names_no_toggle_key() {
    let keys: Vec<&str> = keys().iter().map(|k| k.key).collect();
    let b = body(include_str!("../src/profile.rs"), "fn features_ok(");
    let found = toggle_names(b, &keys);
    assert!(found.is_empty(), "features_ok names toggle keys: {found:?}");
}
