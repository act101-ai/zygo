//! The gate of the host against the `tools/list` goldens (host contract design HC§6.3, acceptance item 6).

mod session_kinds;

use session_kinds::{golden_names, make, KINDS};
use zygo_config::Features;
use zygo_core::module::{order, Contribution, HostCtx, Module, Toggle, Toggles};
use zygo_core::overrides::Overrides;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;

/// The config value of the toggle `key`: the field of `features` that the key names. Another key is a fault of the
/// test.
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
            let view: Option<SessionView> = session.session_dir.as_ref().and_then(|d| SessionView::load(d).ok());
            let overrides: Option<Overrides> = session.session_dir.as_ref().map(Overrides::load);
            let config = |key: &str| feature(&session.features, key);
            let view_source = || view.as_ref();
            let overrides_source = || overrides.as_ref();
            let ctx = HostCtx::new(agent, session.session_dir.is_some(), Toggles::new(&config, &view_source, &overrides_source));
            let mut got = ctx.listed_names(Contribution::Tool);
            got.sort_by_key(|n| order::TOOLS.iter().position(|t| t == n).unwrap_or_else(|| panic!("{n} is not in order::TOOLS")));
            let want = golden_names(agent, kind);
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
