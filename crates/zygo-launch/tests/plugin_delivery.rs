//! K§6.1.2 concern 6, K§6.1.3 `deliver_plugins` (CC-9): each adapter delivers the session's plugins as the base
//! launcher did (`launcher.rs:617`-`:645` at `a06b96b2`): Claude Code the session snapshot, OpenCode the store
//! plugins under the shared store lock.
use std::path::Path;
use std::time::{Duration, Instant};

use zygo_core::client::PluginForm;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::{Agent, ClientSpec};
use zygo_launch::client::adapter_for;
use zygo_launch::{AgentAdapter, ChildSpec, LaunchCtx, PluginDelivery, PluginRequest, Preflight};
use zygo_plugins::select::Selection;
use zygo_plugins::snapshot::{delivered_in, missing_commands, snapshot_in, Delivered, Snapshot};

fn spec(id: &str) -> &'static ClientSpec {
    id.parse::<Agent>().unwrap().spec()
}

fn paths(p: &Path) -> Paths {
    Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    }
}

fn far() -> Instant {
    Instant::now() + Duration::from_secs(3600)
}

fn deliver(a: &dyn AgentAdapter, paths: &Paths, sd: &SessionDir, sel: &Selection) -> PluginDelivery {
    a.deliver_plugins(&PluginRequest { paths, session_dir: sd, selection: sel, search: None, deadline: far(), work_size: None })
}

fn ids(d: Option<&Delivered>) -> Vec<String> {
    d.iter().flat_map(|d| &d.plugins).map(|p| p.id.to_string()).collect()
}

/// An adapter with only the required methods: its delivery is the trait default.
struct Plain(Agent);

impl AgentAdapter for Plain {
    fn agent(&self) -> Agent {
        self.0
    }
    fn program(&self) -> &str {
        ""
    }
    fn install_hint(&self) -> &str {
        ""
    }
    fn picked_model(&self, _: &[String]) -> Option<String> {
        None
    }
    fn build(&self, _: &LaunchCtx) -> anyhow::Result<ChildSpec> {
        anyhow::bail!("not built in this test")
    }
    fn preflight(&self, _: &LaunchCtx) -> Result<(), Preflight> {
        Ok(())
    }
}

#[test] // K§6.1.2 concern 6
fn client_specs_hold_the_concern_6_values() {
    let c = spec("claude-code");
    assert_eq!(c.plugin_form, PluginForm::Snapshot);
    assert_eq!(c.installed_plugins, Some(&["plugins", "installed_plugins.json"][..]));
    let o = spec("opencode");
    assert_eq!(o.plugin_form, PluginForm::Converted);
    assert_eq!(o.installed_plugins, None);
}

#[test] // K§6.1.3, K-D3
fn each_adapter_delivers_as_the_base_launcher_did() {
    for a in Agent::ALL {
        let t = tempfile::tempdir().unwrap();
        let paths = paths(t.path());
        let sd = SessionDir::new(t.path().join("session"));
        sd.create().unwrap();
        let sel = Selection::default();
        let got = deliver(adapter_for(a, t.path().join("zygo")).as_ref(), &paths, &sd, &sel);
        match a.spec().plugin_form {
            PluginForm::Snapshot => {
                let snap = got.value.get::<Snapshot>().expect("a snapshot");
                let base = snapshot_in(&paths, &sd.root, a, &sel, None, far()).unwrap();
                assert_eq!(snap.plugins, base.plugins, "{a}");
                assert_eq!(got.lines, base.lines, "{a}");
                let nav = base.plugins.iter().any(|p| p.marketplace == "act101" && p.name == "act-lite" && !p.mcp.is_empty());
                assert_eq!(got.navigation, nav, "{a}");
            }
            PluginForm::Converted => {
                let mine = ids(got.value.get::<Delivered>());
                let none = got.value.is_none();
                let lines = got.lines.clone();
                let navigation = got.navigation;
                drop(got);
                let base = delivered_in(&paths, &sel, None, far()).ok();
                assert_eq!(mine, ids(base.as_ref()), "{a}");
                assert_eq!(none, base.is_none(), "{a}");
                assert!(lines.is_empty(), "{a}");
                let nav = base.iter().flat_map(|d| &d.plugins).any(|p| {
                    p.id.marketplace == "act101"
                        && p.id.plugin == "act-lite"
                        && p.entry.files.contains_key(".mcp.json")
                        && missing_commands(&p.dir, None).is_empty()
                });
                assert_eq!(navigation, nav, "{a}");
            }
            PluginForm::Unavailable => {
                assert!(got.value.is_none(), "{a}");
                assert!(got.lines.is_empty(), "{a}");
                assert!(!got.navigation, "{a}");
            }
        }
    }
}

#[test] // K§6.1.3: the default delivery reads the descriptor's form
fn the_default_delivery_follows_the_descriptor_form() {
    for a in Agent::ALL {
        let t = tempfile::tempdir().unwrap();
        let paths = paths(t.path());
        let sd = SessionDir::new(t.path().join("session"));
        sd.create().unwrap();
        let got = deliver(&Plain(a), &paths, &sd, &Selection::default());
        match a.spec().plugin_form {
            PluginForm::Snapshot => assert!(got.value.get::<Snapshot>().is_some(), "{a}"),
            PluginForm::Converted => assert!(got.value.get::<Snapshot>().is_none() && got.lines.is_empty(), "{a}"),
            PluginForm::Unavailable => assert!(got.value.is_none() && got.lines.is_empty() && !got.navigation, "{a}"),
        }
    }
}
