//! The modules that moved out of the binary into plugins of the default set (plugin host design PH§6.13, D25): no
//! moved id is a module of `Module::ALL`, and each moved toggle key keeps its place as a `[features]` key.
//!
//! `scripts/accept/PH-no-change.sh <ids>` sets `ZYGO_MOVED_MODULES` to its arguments; each must not be a module id.

use zygo_core::module::{
    owner, plugin_owner, segment_plugin, toggle_key, toggle_keys, tool_row_module, Contribution, Line, Module, Toggle, ViewUse, PLUGIN_SEGMENTS,
    PLUGIN_TOGGLES, PLUGIN_TOOLS,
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

/// The argument of `PH-no-change.sh` that names the move of the shaping filters of `results` (PH-20).
const RESULTS_FILTERS: &str = "results-filters";

/// The filters of `zygo-shaping` (plugin host design PH§6.1 row `zygo-shaping`), in the order of its manifest.
const SHAPING_FILTERS: [&str; 4] = ["cargo-test", "pytest", "go-test", "dedup"];

/// The folder of the core shaping pipeline.
const SHAPE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../zygo-results/src/shape");

/// PH§6.13, PH-20: with `results-filters` named, no core filter of the four names remains in the shaping pipeline of
/// `zygo-results`: no dedup or runner module, and no function that gives the view of one of them. `results` stays in
/// `Module::ALL`: it keeps the store, the `trim` hook and the `trimmed` segment.
#[test]
fn moved_filters_are_not_in_the_core_pipeline() {
    let named = std::env::var("ZYGO_MOVED_MODULES").unwrap_or_default();
    if !named.split_whitespace().any(|id| id == RESULTS_FILTERS) {
        return;
    }
    let results: Module = "results".parse().expect("results stays in Module::ALL");
    assert!(results.spec().hooks.iter().any(|h| h.name == "trim"), "results keeps the trim hook");
    assert!(results.spec().segments.iter().any(|s| s.name == "trimmed"), "results keeps the trimmed segment");
    let mut found = Vec::new();
    for e in std::fs::read_dir(SHAPE_DIR).unwrap_or_else(|e| panic!("{SHAPE_DIR}: {e}")) {
        let p = e.unwrap().path();
        let file = p.file_name().unwrap().to_string_lossy().into_owned();
        if file == "dedup.rs" || file == "runner.rs" || file == "dedup" || file == "runner" {
            found.push(format!("{file}: a module of a moved filter"));
        }
        if p.extension().is_some_and(|x| x == "rs") {
            let text = std::fs::read_to_string(&p).unwrap();
            for f in ["dedup", "libtest", "pytest", "gotest", "view"] {
                for at in [format!("fn {f}("), format!("fn {f}_kept(")] {
                    if text.contains(&at) {
                        found.push(format!("{file}: {at}"));
                    }
                }
            }
        }
    }
    assert!(found.is_empty(), "core filters in {SHAPE_DIR}:\n{}", found.join("\n"));
}

/// PH§6.1 row `zygo-shaping`, D21: the manifest of `zygo-shaping` (`plugins/zygo-shaping/zygo/plugin.toml`) lists the
/// four filters and is gated by the `[features]` key `results`, the key of the module the filters moved out of.
#[test]
fn the_shaping_manifest_declares_the_filters_with_the_results_toggle() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins/zygo-shaping/zygo/plugin.toml");
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let m: toml::Table = text.parse().unwrap_or_else(|e| panic!("{path}: {e}"));
    assert_eq!(m["name"].as_str(), Some("zygo-shaping"));
    assert_eq!(m["toggle"].as_str(), Some("results"));
    let results: Module = "results".parse().expect("results stays in Module::ALL");
    assert!(matches!(results.spec().toggle, Toggle::Key(k) if k.key == "results"), "the toggle is the key of results");
    assert!(m.get("exec").is_none() && m.get("git").is_none() && m.get("fs").is_none(), "zygo-shaping needs no right");
    let listed: Vec<&str> = m["contributes"]["filters"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(listed, SHAPING_FILTERS);
    let contributes = m["contributes"].as_table().unwrap();
    assert_eq!(contributes.keys().collect::<Vec<_>>(), ["filters"], "zygo-shaping contributes only filters");
}

#[test]
fn plugin_toggles_keep_their_keys() {
    assert_eq!(PLUGIN_TOGGLES.map(|k| k.key), ["compact_tool", "mail", "workspace_tool", "work_units"]);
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
    assert_eq!(keys[modules.len()..], ["compact_tool", "mail", "workspace_tool", "work_units"]);
    let k = toggle_key("compact_tool").expect("compact_tool is a [features] key");
    assert!(k.default && k.profile && !k.session, "{k:?}");
    // PH-21: the key of the module `mail` keeps its default and its sources (D21).
    let k = toggle_key("mail").expect("mail is a [features] key");
    assert!(k.default && !k.profile && !k.session && k.view == ViewUse::Both, "{k:?}");
    // PH-23: the key of the module `workspace_tool` keeps its default (off) and its sources (D21).
    let k = toggle_key("workspace_tool").expect("workspace_tool is a [features] key");
    assert!(!k.default && !k.profile && !k.session && k.view == ViewUse::No, "{k:?}");
    // PH-24: the key of the module `work_units` keeps its default (on) and its sources (D21).
    let k = toggle_key("work_units").expect("work_units is a [features] key");
    assert!(k.default && k.profile && k.session && k.view == ViewUse::Replaces, "{k:?}");
    assert_eq!(toggle_key("nope"), None);
}

#[test]
fn a_moved_tool_keeps_the_module_id_of_its_rows() {
    assert_eq!(
        PLUGIN_TOOLS,
        [
            ("compact", "compact_tool"),
            ("work_begin", "work_units"),
            ("work_verdict", "work_units"),
            ("plan_status", "plan"),
            ("mail_send", "mail"),
            ("mail_read", "mail"),
            ("mail_list", "mail"),
            ("workspace_down", "workspace_tool")
        ]
    );
    // PH-24: the tools of the former modules `work_units` and `plan` keep the module ids of their rows (HC§6.9).
    assert_eq!(tool_row_module("work_begin"), Some("work_units"));
    assert_eq!(tool_row_module("work_verdict"), Some("work_units"));
    assert_eq!(tool_row_module("plan_status"), Some("plan"));
    assert_eq!(tool_row_module("workspace_down"), Some("workspace_tool"));
    assert_eq!(tool_row_module("compact"), Some("compact_tool"));
    for t in ["mail_send", "mail_read", "mail_list"] {
        assert_eq!(tool_row_module(t), Some("mail"), "{t}");
    }
    assert_eq!(tool_row_module("result_view"), Some("results"));
    assert_eq!(tool_row_module("nope"), None);
}

/// D31: the manifest of `zygo-hud` (`plugins/zygo-hud/zygo/plugin.toml`) lists the segments of `PLUGIN_SEGMENTS` in
/// their order, each with its pinned flag and its color slots with their defaults; the frame keeps the same table.
#[test]
fn the_hud_manifest_declares_the_segments_the_frame_keeps() {
    assert_eq!(
        PLUGIN_SEGMENTS.map(|(plugin, from, _)| (plugin, from)),
        [("zygo-mail", "statusline"), ("zygo-hud", "statusline"), ("zygo-work", "statusline")]
    );
    let (_, _, decls) = PLUGIN_SEGMENTS[1];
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

/// PH-21, PH§6.1 row `zygo-mail`, D21, D45: the manifest of `zygo-mail` gives the three mail tools, the verb `mail`
/// and the segments `name` and `mail` (the declarations the frame keeps, `PLUGIN_SEGMENTS`), is gated by the key
/// `mail`, and holds the rights of D45; no module of `Module::ALL` declares one of its contributions.
#[test]
fn the_mail_manifest_declares_the_mail_contributions_and_the_d45_rights() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins/zygo-mail/zygo/plugin.toml");
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let m: toml::Table = text.parse().unwrap_or_else(|e| panic!("{path}: {e}"));
    let strings = |v: &toml::Value| -> Vec<String> { v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect() };
    assert_eq!(m["name"].as_str(), Some("zygo-mail"));
    assert_eq!(m["toggle"].as_str(), Some("mail"));
    assert_eq!(strings(&m["fs"]), ["workspace"]);
    assert_eq!(strings(&m["exec"]), ["zygo", "tmux"]);
    assert_eq!(strings(&m["inherit_env"]), ["zygo", "tmux"]);
    assert_eq!(strings(&m["zygo_verbs"]), ["mail"]);
    assert_eq!(strings(&m["env"]), ["ZYGO_WORKSPACE", "ZYGO_PANE", "ZYGO_SESSION", "TMUX"]);
    assert_eq!(strings(&m["config"]), ["mail"]);
    assert_eq!((m["git"].as_bool(), m["probe"].as_bool()), (Some(true), Some(true)));
    let c = m["contributes"].as_table().unwrap();
    assert_eq!(strings(&c["tools"]), ["mail_send", "mail_read", "mail_list"]);
    assert_eq!(strings(&c["verbs"]), ["mail"]);
    assert_eq!(strings(&c["segments"]), ["name", "mail"]);
    let limits = m["limits"].as_table().unwrap();
    for t in ["mail_send", "mail_read", "mail_list"] {
        assert!(limits.contains_key(&format!("tool.{t}")), "[limits] tool.{t}");
    }
    let (plugin, _, decls) = PLUGIN_SEGMENTS[0];
    assert_eq!(plugin, "zygo-mail");
    let tables = m["segment"].as_table().unwrap();
    for d in decls {
        let t = tables[d.name].as_table().unwrap_or_else(|| panic!("no [segment.{}]", d.name));
        assert_eq!(t.get("pinned").and_then(toml::Value::as_bool).unwrap_or(false), d.pinned, "pinned of {}", d.name);
        let got: Vec<(&str, &str)> = t["slots"].as_table().unwrap().iter().map(|(k, v)| (k.as_str(), v.as_str().unwrap())).collect();
        let want: Vec<(&str, &str)> = d.slots.iter().map(|s| (s.name, s.default)).collect();
        assert_eq!(got, want, "slots of {}", d.name);
        assert_eq!(segment_plugin(d.name), Some("zygo-mail"));
    }
    for (kind, name) in [
        (Contribution::Tool, "mail_send"),
        (Contribution::Tool, "mail_read"),
        (Contribution::Tool, "mail_list"),
        (Contribution::Segment, "name"),
        (Contribution::Segment, "mail"),
    ] {
        assert!(owner(kind, name).is_none(), "{name}");
    }
    assert_eq!(owner(Contribution::Verb, "mail").map(|m| m.as_str()), Some("base"), "the verb mail stays a core verb");
}

/// PH-23, PH§6.1 row `zygo-workspace`, D21, D45: the manifest of `zygo-workspace` gives the tool `workspace_down`, the
/// hook `workspace` (its children `zygo ws snapshot` and `zygo mail sync` are verbs of `zygo_verbs`), the verbs `up`
/// (a top-level command of the core, not a `VerbDecl`), `down`, `ls` and `workspace`, the doctor check `mail-twin` and the config checks of the former module
/// `workspace`, and holds the rights of D45; it has no `toggle` of its own (its tool checks the key `workspace_tool`).
/// No module of `Module::ALL` declares a contribution of the former module: the declarations are of `PLUGIN_DECLS`.
#[test]
fn the_workspace_manifest_declares_its_contributions_and_the_d45_rights() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins/zygo-workspace/zygo/plugin.toml");
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let m: toml::Table = text.parse().unwrap_or_else(|e| panic!("{path}: {e}"));
    let strings = |v: &toml::Value| -> Vec<String> { v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect() };
    assert_eq!(m["name"].as_str(), Some("zygo-workspace"));
    assert!(!m.contains_key("toggle"), "no toggle: the tool checks workspace_tool");
    assert_eq!(strings(&m["fs"]), ["workspace", "repo:read"]);
    assert_eq!(strings(&m["exec"]), ["tmux", "zygo", "systemd-run"]);
    assert_eq!(strings(&m["inherit_env"]), ["tmux", "zygo", "systemd-run"]);
    assert_eq!(strings(&m["zygo_verbs"]), ["down", "ws", "mail"]);
    assert_eq!(
        strings(&m["env"]),
        [
            "ZYGO_WORKSPACE",
            "ZYGO_PANE",
            "ZYGO_SESSION",
            "ZYGO_SESSION_DIR",
            "TMUX",
            "TMUX_PANE",
            "XDG_RUNTIME_DIR",
            "GIT_CEILING_DIRECTORIES",
            "GIT_DISCOVERY_ACROSS_FILESYSTEM"
        ]
    );
    assert_eq!((m["git"].as_bool(), m["probe"].as_bool()), (Some(true), Some(true)));
    let c = m["contributes"].as_table().unwrap();
    assert_eq!(strings(&c["tools"]), ["workspace_down"]);
    assert_eq!(strings(&c["hooks"]), ["workspace"]);
    assert_eq!(strings(&c["verbs"]), ["up", "down", "ls", "workspace"]);
    assert_eq!(strings(&c["doctor"]), ["mail-twin"]);
    assert_eq!(strings(&c["config"]), ["limits-members", "mail", "loadouts"]);
    let limits = m["limits"].as_table().unwrap();
    assert!(limits.contains_key("tool.workspace_down"), "[limits] tool.workspace_down");
    assert!(limits.contains_key("doctor.mail-twin"), "[limits] doctor.mail-twin");
    assert_eq!(limits.get("hook.workspace").and_then(toml::Value::as_integer), Some(4500), "[limits] hook.workspace: the hook cap of D43");
    assert!(owner(Contribution::Tool, "workspace_down").is_none());
    for (kind, name) in [
        (Contribution::Hook, "workspace"),
        (Contribution::Verb, "down"),
        (Contribution::Verb, "ls"),
        (Contribution::Verb, "workspace"),
        (Contribution::DoctorCheck, "tmux"),
        (Contribution::DoctorCheck, "workspace-files"),
        (Contribution::DoctorCheck, "mail-twin"),
        (Contribution::ConfigCheck, "limits-members"),
        (Contribution::ConfigCheck, "mail"),
        (Contribution::ConfigCheck, "loadouts"),
    ] {
        assert!(owner(kind, name).is_none(), "{name}: no module declares it");
        assert_eq!(plugin_owner(kind, name), Some("zygo-workspace"), "{name} is of PLUGIN_DECLS");
    }
}

/// PH-24, PH§6.1 row `zygo-work`, D21, D45, D56: the manifest of `zygo-work` gives the contributions of the former
/// modules `work_units`, `plan` and `lead_edit` (the tools `work_begin` and `plan_status`; `work_verdict` stays in the
/// core, D55), is gated by the key `work_units`, holds the rights of D45, and lists the contributions of `plan` and
/// `lead_edit` (but the tool `plan_status`) as `ungated` (D56). The line 2 segments are the table the frame keeps
/// (`PLUGIN_SEGMENTS`). No module of `Module::ALL` declares a contribution of the former modules: the declarations are
/// of `PLUGIN_DECLS`; the verb `units` stays a core verb of `base`.
#[test]
fn the_work_manifest_declares_its_contributions_and_the_d45_rights() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins/zygo-work/zygo/plugin.toml");
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let m: toml::Table = text.parse().unwrap_or_else(|e| panic!("{path}: {e}"));
    let strings = |v: &toml::Value| -> Vec<String> { v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect() };
    assert_eq!(m["name"].as_str(), Some("zygo-work"));
    assert_eq!(m["toggle"].as_str(), Some("work_units"));
    assert_eq!((m["git"].as_bool(), m["probe"].as_bool(), m["work_units"].as_bool()), (Some(true), Some(true), Some(true)));
    assert!(m.get("exec").is_none() && m.get("fs").is_none(), "no exec and no fs root of its own");
    let c = m["contributes"].as_table().unwrap();
    assert_eq!(strings(&c["tools"]), ["work_begin", "plan_status"]);
    assert_eq!(strings(&c["hooks"]), ["work", "role-guard"]);
    assert_eq!(strings(&c["verbs"]), ["plan", "lead-edit"]);
    assert_eq!(strings(&c["guards"]), ["scope", "trailers", "claims", "repeat", "dispositions", "lead"]);
    assert_eq!(strings(&c["sentences"]), ["trailer"]);
    assert_eq!(strings(&c["metrics"]), ["units", "guard_events"]);
    assert_eq!(strings(&c["config"]), ["limits-lead-edit"]);
    let (plugin, _, decls) = PLUGIN_SEGMENTS[2];
    assert_eq!(plugin, "zygo-work");
    let names: Vec<&str> = decls.iter().map(|d| d.name).collect();
    assert_eq!(strings(&c["segments"]), names);
    let tables = m["segment"].as_table().unwrap();
    assert_eq!(tables.len(), decls.len());
    for d in decls {
        assert_eq!(d.line, Line::Two, "{}", d.name);
        let t = tables[d.name].as_table().unwrap_or_else(|| panic!("no [segment.{}]", d.name));
        assert_eq!(t.get("pinned").and_then(toml::Value::as_bool).unwrap_or(false), d.pinned, "pinned of {}", d.name);
        let got: Vec<(&str, &str)> = t["slots"].as_table().unwrap().iter().map(|(k, v)| (k.as_str(), v.as_str().unwrap())).collect();
        let want: Vec<(&str, &str)> = d.slots.iter().map(|s| (s.name, s.default)).collect();
        assert_eq!(got, want, "slots of {}", d.name);
        assert_eq!(segment_plugin(d.name), Some("zygo-work"));
        assert!(owner(Contribution::Segment, d.name).is_none(), "{}", d.name);
    }
    let mut ungated =
        vec!["hook.role-guard".to_string(), "verb.plan".into(), "verb.lead-edit".into(), "guard.lead".into(), "config.limits-lead-edit".into()];
    ungated.extend(names.iter().map(|n| format!("segment.{n}")));
    ungated.sort();
    let mut got = strings(&m["ungated"]);
    got.sort();
    assert_eq!(got, ungated);
    for (kind, name, from) in [
        (Contribution::Tool, "work_begin", "work_units"),
        (Contribution::Tool, "work_verdict", "work_units"),
        (Contribution::Hook, "work", "work_units"),
        (Contribution::Guard, "scope", "work_units"),
        (Contribution::Sentence, "trailer", "work_units"),
        (Contribution::Metric, "units", "work_units"),
        (Contribution::Tool, "plan_status", "plan"),
        (Contribution::Verb, "plan", "plan"),
        (Contribution::Hook, "role-guard", "lead_edit"),
        (Contribution::Verb, "lead-edit", "lead_edit"),
        (Contribution::Guard, "lead", "lead_edit"),
        (Contribution::ConfigCheck, "limits-lead-edit", "lead_edit"),
    ] {
        assert!(owner(kind, name).is_none(), "{name}: no module declares it");
        assert_eq!(plugin_owner(kind, name), Some(from), "{name} is of PLUGIN_DECLS");
    }
    assert_eq!(owner(Contribution::Verb, "units").map(|m| m.as_str()), Some("base"), "the verb units stays a core verb");
}
