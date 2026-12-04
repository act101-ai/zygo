//! The modules that moved out of the binary into plugins of the default set (plugin host design PH§6.13, D25): no
//! moved id is a module of `Module::ALL`, and each moved toggle key keeps its place as a `[features]` key.
//!
//! `scripts/accept/PH-no-change.sh <ids>` sets `ZYGO_MOVED_MODULES` to its arguments; each must not be a module id.

use zygo_core::module::{
    owner, segment_plugin, toggle_key, toggle_keys, tool_row_module, Contribution, Line, Module, Toggle, PLUGIN_SEGMENTS, PLUGIN_TOGGLES,
    PLUGIN_TOOLS,
};

#[test]
fn moved_ids_are_not_modules() {
    let named = std::env::var("ZYGO_MOVED_MODULES").unwrap_or_default();
    let ids: Vec<&str> = named.split_whitespace().chain(PLUGIN_TOGGLES.iter().map(|k| k.key)).collect();
    let in_all: Vec<&str> = ids.iter().copied().filter(|id| id.parse::<Module>().is_ok()).collect();
    assert!(in_all.is_empty(), "in Module::ALL: {}", in_all.join(" "));
}

/// The argument of `PH-no-change.sh` that names the move of the line 1 segments of `statusline` (PH-18, D31).
const STATUSLINE_SEGMENTS: &str = "statusline-segments";

/// PH§6.13, D31: with `statusline-segments` named, the descriptor of `statusline` (the HUD frame) declares no line 1
/// segment; the module stays in `Module::ALL`.
#[test]
fn moved_segments_are_not_in_the_statusline_descriptor() {
    let named = std::env::var("ZYGO_MOVED_MODULES").unwrap_or_default();
    if !named.split_whitespace().any(|id| id == STATUSLINE_SEGMENTS) {
        return;
    }
    let statusline: Module = "statusline".parse().expect("statusline stays in Module::ALL");
    let line_1: Vec<&str> = statusline.spec().segments.iter().filter(|d| d.line == Line::One).map(|d| d.name).collect();
    assert!(line_1.is_empty(), "line 1 segments of statusline: {}", line_1.join(" "));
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

/// D31: the manifest of `zygo-hud` (`plugins/zygo-hud/zygo/plugin.toml`) lists the segments of `PLUGIN_SEGMENTS` in
/// their order, each with its pinned flag and its color slots with their defaults; the frame keeps the same table.
#[test]
fn the_hud_manifest_declares_the_segments_the_frame_keeps() {
    assert_eq!(PLUGIN_SEGMENTS.map(|(plugin, from, _)| (plugin, from)), [("zygo-hud", "statusline")]);
    let (_, _, decls) = PLUGIN_SEGMENTS[0];
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins/zygo-hud/zygo/plugin.toml");
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let m: toml::Table = text.parse().unwrap_or_else(|e| panic!("{path}: {e}"));
    assert_eq!(m["name"].as_str(), Some("zygo-hud"));
    assert!(m.get("toggle").is_none(), "the status line cannot be turned off (FM§6.3)");
    let listed: Vec<&str> = m["contributes"]["segments"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    let names: Vec<&str> = decls.iter().map(|d| d.name).collect();
    assert_eq!(listed, names);
    let tables = m["segment"].as_table().unwrap();
    assert_eq!(tables.len(), decls.len());
    for d in decls {
        assert_eq!(d.line, Line::One, "{}", d.name);
        let t = tables[d.name].as_table().unwrap_or_else(|| panic!("no [segment.{}]", d.name));
        assert_eq!(t.get("pinned").and_then(toml::Value::as_bool).unwrap_or(false), d.pinned, "pinned of {}", d.name);
        let mut want: Vec<(&str, &str)> = d.slots.iter().map(|s| (s.name, s.default)).collect();
        let mut got: Vec<(&str, &str)> = t["slots"].as_table().unwrap().iter().map(|(k, v)| (k.as_str(), v.as_str().unwrap())).collect();
        want.sort();
        got.sort();
        assert_eq!(got, want, "slots of {}", d.name);
    }
    // Each segment of the manifest is of the plugin, and of no module.
    for name in names {
        assert_eq!(segment_plugin(name), Some("zygo-hud"), "{name}");
        assert!(owner(Contribution::Segment, name).is_none(), "{name}");
    }
}
