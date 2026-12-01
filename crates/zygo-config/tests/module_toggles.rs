//! The module toggle keys against `Features` and the profile check (host contract design HC§6.2 rule 2, acceptance
//! item 8).

use std::collections::{BTreeMap, BTreeSet};

use zygo_config::profile::{validate, Profile};
use zygo_config::{CatalogView, Dialect, Features};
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

/// The bool fields of `Features` and their default values (`redaction` is an object, not a module toggle, HC-D11).
fn bool_fields() -> BTreeMap<String, bool> {
    let v = serde_json::to_value(Features::default()).unwrap();
    v.as_object().unwrap().iter().filter_map(|(k, v)| v.as_bool().map(|b| (k.clone(), b))).collect()
}

#[test]
fn module_toggle_keys_are_the_bool_fields_of_features() {
    let keys: Vec<&str> = keys().iter().map(|k| k.key).collect();
    let set: BTreeSet<&str> = keys.iter().copied().collect();
    assert_eq!(set.len(), keys.len(), "each key one time: {keys:?}");
    let fields = bool_fields();
    assert_eq!(set, fields.keys().map(String::as_str).collect::<BTreeSet<_>>());
}

#[test]
fn module_toggle_defaults_equal_features_default() {
    let fields = bool_fields();
    for k in keys() {
        assert_eq!(Some(&k.default), fields.get(k.key), "default of {}", k.key);
    }
}

#[test]
fn module_profile_accepts_a_key_exactly_when_the_flag_is_set() {
    for k in keys() {
        let mut features = toml::Table::new();
        features.insert(k.key.to_string(), toml::Value::Boolean(true));
        let p = Profile { name: "m".into(), features: Some(features), ..Default::default() };
        let got = validate(&p, &BTreeMap::new(), "lead", &CatalogView::default(), Dialect::Anthropic, &BTreeSet::new());
        if k.profile {
            assert!(got.is_ok(), "profile key {}: {got:?}", k.key);
        } else {
            let v = got.expect_err(k.key);
            assert_eq!(v.path, format!("profile.m.features.{}", k.key));
            assert_eq!(v.message, "not a feature key");
        }
    }
}
