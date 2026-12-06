//! The gate of the host against the `tools/list` goldens (host contract design HC§6.3, acceptance item 6).

mod session_kinds;

use session_kinds::{golden_names, make, KINDS};
use zygo_config::Features;
use zygo_core::module::{gate_of, order, Contribution, Module, Toggle};
use zygo_core::Agent;
use zygo_mcp::McpCtx;

/// The config value of the toggle `key`: the field of `features` that the key names. Another key is a fault of the
/// test. It stays after FM-5: `hostgate_feature_covers_each_toggle_key` uses it to prove each toggle key has a field.
fn feature(features: &Features, key: &str) -> Option<bool> {
    Some(match key {
        "results" => features.results,
        "work_units" => features.work_units,
        "compact_tool" => features.compact_tool,
        "workspace_tool" => features.workspace_tool,
        "mail" => features.mail,
        other => panic!("no `[features]` field for the toggle key {other}"),
    })
}

#[test]
fn hostgate_feature_covers_each_toggle_key() {
    let mut keys = 0;
    for module in Module::ALL {
        if let Toggle::Key(k) = module.spec().toggle {
            keys += 1;
            assert_eq!(feature(&Features::default(), k.key), Some(k.default), "{module}");
        }
    }
    // PH-16: the key `compact_tool` stays a `[features]` key of the plugin `zygo-compact`.
    for k in zygo_core::module::PLUGIN_TOGGLES {
        keys += 1;
        assert_eq!(feature(&Features::default(), k.key), Some(k.default), "{}", k.key);
    }
    assert_eq!(keys, 5);
}

#[test]
fn hostgate_tools_equal_the_goldens() {
    let mut runs = 0;
    let mut diffs = Vec::new();
    for agent in Agent::ALL {
        for kind in KINDS {
            let root = tempfile::tempdir().unwrap();
            let session = make(kind, agent, root.path());
            let ctx = McpCtx { agent, features: session.features.clone(), session_dir: session.session_dir.clone() };
            let mut got = zygo_mcp::tools::with_host(&ctx, |h| h.listed_names(Contribution::Tool));
            got.sort_by_key(|n| order::TOOLS.iter().position(|t| t == n).unwrap_or_else(|| panic!("{n} is not in order::TOOLS")));
            // PH-16: the golden lists the plugin tool `compact` too (PH-21, PH-23: and the tools of `PLUGIN_TOOLS`); the
            // gate of the host lists the declared tools: of a module, or of `PLUGIN_DECLS` (PH-24).
            let want: Vec<String> = golden_names(agent, kind).into_iter().filter(|n| gate_of(Contribution::Tool, n).is_some()).collect();
            if got != want {
                diffs.push(format!("{agent} {kind}: gate {got:?}, golden {want:?}"));
            }
            runs += 1;
        }
    }
    assert_eq!(runs, Agent::ALL.len() * KINDS.len());
    assert_eq!(runs, 18);
    assert!(diffs.is_empty(), "the gate differs from the goldens:\n{}", diffs.join("\n"));
}
