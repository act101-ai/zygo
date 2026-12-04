//! The modules that moved out of the binary into plugins of the default set (plugin host design PH§6.13, D25): no
//! moved id is a module of `Module::ALL`, and each moved toggle key keeps its place as a `[features]` key.
//!
//! `scripts/accept/PH-no-change.sh <ids>` sets `ZYGO_MOVED_MODULES` to its arguments; each must not be a module id.

use zygo_core::module::{toggle_key, toggle_keys, tool_row_module, Module, Toggle, PLUGIN_TOGGLES, PLUGIN_TOOLS};

#[test]
fn moved_ids_are_not_modules() {
    let named = std::env::var("ZYGO_MOVED_MODULES").unwrap_or_default();
    let ids: Vec<&str> = named.split_whitespace().chain(PLUGIN_TOGGLES.iter().map(|k| k.key)).collect();
    let in_all: Vec<&str> = ids.iter().copied().filter(|id| id.parse::<Module>().is_ok()).collect();
    assert!(in_all.is_empty(), "in Module::ALL: {}", in_all.join(" "));
}

#[test]
fn plugin_toggles_keep_their_keys() {
    assert_eq!(PLUGIN_TOGGLES.map(|k| k.key), ["compact_tool"]);
    let keys: Vec<&str> = toggle_keys().iter().map(|k| k.key).collect();
    let mut seen = std::collections::BTreeSet::new();
    for k in &keys {
        assert!(seen.insert(*k), "the key {k} is twice in toggle_keys");
    }
    let modules: Vec<&str> = Module::ALL
        .iter()
        .filter_map(|m| match m.spec().toggle {
            Toggle::Key(k) => Some(k.key),
            Toggle::Always => None,
        })
        .collect();
    assert_eq!(keys[..modules.len()], modules[..], "the module keys come first, in Module::ALL order");
    assert_eq!(keys[modules.len()..], ["compact_tool"]);
    let k = toggle_key("compact_tool").expect("compact_tool is a [features] key");
    assert!(k.default && k.profile && !k.session, "{k:?}");
    assert_eq!(toggle_key("nope"), None);
}

#[test]
fn a_moved_tool_keeps_the_module_id_of_its_rows() {
    assert_eq!(PLUGIN_TOOLS, [("compact", "compact_tool")]);
    assert_eq!(tool_row_module("compact"), Some("compact_tool"));
    assert_eq!(tool_row_module("result_view"), Some("results"));
    assert_eq!(tool_row_module("nope"), None);
}
