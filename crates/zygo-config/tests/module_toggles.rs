//! The module toggle keys against `Features` and the profile check (host contract design HC§6.2 rule 2, acceptance
//! item 8).

use std::collections::{BTreeMap, BTreeSet};

use zygo_config::profile::{validate, Profile};
use zygo_config::{CatalogView, Dialect, Features};
use zygo_core::module::{ToggleKey, ViewUse};
use zygo_core::overrides::Overrides;
use zygo_core::session_view::SessionView;

/// Each `[features]` key: the toggle key of each module of `Module::ALL` that has one, in that order, then the keys of
/// the modules that moved into plugins of the default set (PH-16: `compact_tool`).
fn keys() -> Vec<ToggleKey> {
    zygo_core::module::toggle_keys()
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

/// The faults of `keys` against the by-key functions (FM§6.3, the widened test): for each key, one text that names the
/// key for each rule that fails.
fn by_key_faults(keys: &[ToggleKey]) -> Vec<String> {
    let mut faults = Vec::new();
    for k in keys {
        let got = Features::default().toggle(k.key);
        if got != Some(k.default) {
            faults.push(format!("{}: Features::toggle gives {got:?}, want Some({})", k.key, k.default));
        }
        let got = SessionView::default().toggle(k.key);
        if got.is_some() != (k.view != ViewUse::No) {
            faults.push(format!("{}: SessionView::toggle gives {got:?}, but view is {:?}", k.key, k.view));
        }
        let got = Overrides::default().set_toggle(k.key, true);
        if got != k.session {
            faults.push(format!("{}: Overrides::set_toggle gives {got}, but session is {}", k.key, k.session));
        }
    }
    faults
}

/// The toggle key `name` of the registry.
fn key_of(name: &str) -> ToggleKey {
    keys().into_iter().find(|k| k.key == name).unwrap_or_else(|| panic!("no toggle key {name}"))
}

#[test]
fn module_toggle_by_key_follows_the_registry() {
    let keys = keys();
    assert!(!keys.is_empty());
    assert_eq!(by_key_faults(&keys), Vec::<String>::new());
}

#[test]
fn module_toggle_by_key_reports_a_planted_key_with_no_field() {
    let planted = ToggleKey { key: "planted_key", default: true, profile: false, view: ViewUse::Replaces, session: true };
    let faults = by_key_faults(&[planted]);
    assert_eq!(faults.len(), 3, "{faults:?}");
    for owner in ["Features", "SessionView", "Overrides"] {
        assert!(faults.iter().any(|f| f.starts_with("planted_key: ") && f.contains(owner)), "{owner}: {faults:?}");
    }
    let mut all = keys();
    all.push(planted);
    let faults = by_key_faults(&all);
    assert!(!faults.is_empty());
    assert!(faults.iter().all(|f| f.starts_with("planted_key: ")), "{faults:?}");
}

#[test]
fn module_toggle_by_key_reports_a_planted_flag_that_differs_from_the_fields() {
    let mail = ToggleKey { view: ViewUse::No, ..key_of("mail") };
    let compact_tool = ToggleKey { session: true, ..key_of("compact_tool") };
    let results = ToggleKey { default: !key_of("results").default, ..key_of("results") };
    for (planted, owner) in [(mail, "SessionView"), (compact_tool, "Overrides"), (results, "Features")] {
        let faults = by_key_faults(&[planted]);
        assert_eq!(faults.len(), 1, "{faults:?}");
        assert!(faults[0].starts_with(&format!("{}: {owner}::", planted.key)), "{faults:?}");
    }
}

#[test]
fn module_toggle_by_key_unknown_key_gives_none_and_false() {
    let long = "a".repeat(10_000);
    let unknown = [
        "",
        "RESULTS",
        "results ",
        " results",
        "redaction",
        "redaction.secrets",
        "secrets",
        "results_threshold",
        "redaction_content",
        "guards",
        "statusline",
        "statusline_style",
        "navigation",
        "shape",
        "session",
        "no_such_key",
        "r\u{e9}sultats",
        "results\0",
        long.as_str(),
    ];
    for key in unknown {
        let mut features = Features::default();
        assert_eq!(features.toggle(key), None, "Features {key:?}");
        assert!(!features.set_toggle(key, true), "Features {key:?}");
        assert!(!features.set_toggle(key, false), "Features {key:?}");
        assert_eq!(features, Features::default(), "Features {key:?}");

        let mut view = SessionView::default();
        assert_eq!(view.toggle(key), None, "SessionView {key:?}");
        assert!(!view.set_toggle(key, true), "SessionView {key:?}");
        assert!(!view.set_toggle(key, false), "SessionView {key:?}");
        assert_eq!(view, SessionView::default(), "SessionView {key:?}");

        let mut overrides = Overrides::default();
        assert_eq!(overrides.toggle(key), None, "Overrides {key:?}");
        assert!(!overrides.set_toggle(key, true), "Overrides {key:?}");
        assert!(!overrides.set_toggle(key, false), "Overrides {key:?}");
        assert_eq!(overrides, Overrides::default(), "Overrides {key:?}");
    }
}

#[test]
fn module_toggle_by_key_overrides_unset_field_gives_none() {
    let session: Vec<ToggleKey> = keys().into_iter().filter(|k| k.session).collect();
    assert!(!session.is_empty());
    for k in session {
        let mut overrides = Overrides::default();
        assert_eq!(overrides.toggle(k.key), None, "{}", k.key);
        assert!(overrides.set_toggle(k.key, false), "{}", k.key);
        assert_eq!(overrides.toggle(k.key), Some(false), "{}", k.key);
    }
}

#[test]
fn module_toggle_by_key_write_then_read_each_key() {
    let keys = keys();
    for k in &keys {
        for on in [false, true] {
            let mut features = Features::default();
            assert!(features.set_toggle(k.key, on), "Features {}", k.key);
            assert_eq!(features.toggle(k.key), Some(on), "Features {}", k.key);
            assert_eq!(serde_json::to_value(&features).unwrap()[k.key], serde_json::Value::Bool(on), "Features {}", k.key);
            for other in keys.iter().filter(|o| o.key != k.key) {
                assert_eq!(features.toggle(other.key), Some(other.default), "Features {} after {}", other.key, k.key);
            }

            if k.view != ViewUse::No {
                let start = SessionView::default();
                let mut view = start.clone();
                assert!(view.set_toggle(k.key, on), "SessionView {}", k.key);
                assert_eq!(view.toggle(k.key), Some(on), "SessionView {}", k.key);
                assert_eq!(serde_json::to_value(&view).unwrap()[k.key], serde_json::Value::Bool(on), "SessionView {}", k.key);
                for other in keys.iter().filter(|o| o.key != k.key && o.view != ViewUse::No) {
                    assert_eq!(view.toggle(other.key), start.toggle(other.key), "SessionView {} after {}", other.key, k.key);
                }
            }

            if k.session {
                let mut overrides = Overrides::default();
                assert!(overrides.set_toggle(k.key, on), "Overrides {}", k.key);
                assert_eq!(overrides.toggle(k.key), Some(on), "Overrides {}", k.key);
                assert_eq!(serde_json::to_value(&overrides).unwrap()[k.key], serde_json::Value::Bool(on), "Overrides {}", k.key);
                for other in keys.iter().filter(|o| o.key != k.key && o.session) {
                    assert_eq!(overrides.toggle(other.key), None, "Overrides {} after {}", other.key, k.key);
                }
            }
        }
    }
}

/// The names of the fields of `value` (a JSON object) whose value is a bool.
fn bool_field_names(value: serde_json::Value) -> BTreeSet<String> {
    value.as_object().unwrap().iter().filter(|(_, v)| v.is_boolean()).map(|(k, _)| k.clone()).collect()
}

#[test]
fn module_toggle_by_key_no_stray_arm_for_a_field() {
    let keys = keys();
    let view_keys: BTreeSet<String> = keys.iter().filter(|k| k.view != ViewUse::No).map(|k| k.key.to_string()).collect();
    let session_keys: BTreeSet<String> = keys.iter().filter(|k| k.session).map(|k| k.key.to_string()).collect();

    let view = SessionView::default();
    let view_fields = bool_field_names(serde_json::to_value(&view).unwrap());
    assert!(view_keys.is_subset(&view_fields), "view keys {view_keys:?}, bool fields {view_fields:?}");
    for name in &view_fields {
        assert_eq!(view.toggle(name).is_some(), view_keys.contains(name), "SessionView field {name}");
    }

    // Each field set, so that each `Option<bool>` field is a bool in the JSON form.
    let overrides = Overrides {
        output_style: None,
        work_size: None,
        transport: None,
        role_effort: BTreeMap::new(),
        results: Some(true),
        results_threshold: Some(1),
        redaction_content: Some(true),
        guards: BTreeMap::from([("claims".to_string(), "enforce".to_string())]),
        work_units: Some(true),
        learn_capture: Some(true),
        statusline: Some("compact".into()),
    };
    let override_fields = bool_field_names(serde_json::to_value(&overrides).unwrap());
    assert!(session_keys.is_subset(&override_fields), "session keys {session_keys:?}, bool fields {override_fields:?}");
    for name in &override_fields {
        assert_eq!(overrides.toggle(name).is_some(), session_keys.contains(name), "Overrides field {name}");
    }
}

#[test]
fn module_toggle_by_key_set_of_a_key_not_held_changes_nothing() {
    for k in keys() {
        if k.view == ViewUse::No {
            let mut view = SessionView::default();
            assert!(!view.set_toggle(k.key, true), "SessionView {}", k.key);
            assert_eq!(view, SessionView::default(), "SessionView {}", k.key);
        }
        if !k.session {
            let mut overrides = Overrides::default();
            assert!(!overrides.set_toggle(k.key, true), "Overrides {}", k.key);
            assert_eq!(overrides, Overrides::default(), "Overrides {}", k.key);
        }
    }
}
