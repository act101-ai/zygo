//! K§6.1.3 (CC-9 review round 2): the launcher prints the launch lines of the adapter's `deliver_plugins`, in their
//! order and once each, as the base launcher printed the snapshot lines (`launcher.rs:623`-`:631` at `2881a85e`). A
//! launch with the stub agent and no timing bound in the assertions (as `stub_launch.rs`).

#[path = "stub_agent/harness.rs"]
mod harness;

use harness::*;
use zygo_config::Merged;
use zygo_core::Agent;
use zygo_launch::env::Env;
use zygo_launch::{AgentAdapter, ChildSpec, LaunchCtx, PluginDelivery, PluginRequest, PluginValue, Preflight, ResumeCtx, Resumed};
use zygo_plugins::snapshot::Snapshot;
use zygo_proxy::session::SessionConfig;

/// The lines that a partial delivery gives (`plugins: partial`, and the line of a plugin whose command is not on
/// the launch `PATH`, from `plugin_delivery_store.rs`).
const LINES: [&str; 2] = ["plugin act101:act-lite: act-lite not found", "plugins: partial"];

/// The Claude Code adapter, except that its delivery is an empty snapshot with [`LINES`].
struct WithLines(Box<dyn AgentAdapter>);

impl AgentAdapter for WithLines {
    fn agent(&self) -> Agent {
        self.0.agent()
    }
    fn program(&self) -> &str {
        self.0.program()
    }
    fn install_hint(&self) -> &str {
        self.0.install_hint()
    }
    fn picked_model(&self, args: &[String]) -> Option<String> {
        self.0.picked_model(args)
    }
    fn picked_role(&self, args: &[String], cfg: &SessionConfig) -> Option<String> {
        self.0.picked_role(args, cfg)
    }
    fn build(&self, ctx: &LaunchCtx) -> anyhow::Result<ChildSpec> {
        self.0.build(ctx)
    }
    fn preflight(&self, ctx: &LaunchCtx) -> Result<(), Preflight> {
        self.0.preflight(ctx)
    }
    fn refusal(&self, ctx: &LaunchCtx) -> Option<String> {
        self.0.refusal(ctx)
    }
    fn has_session_arg(&self, args: &[String]) -> bool {
        self.0.has_session_arg(args)
    }
    fn preassign_args(&self, id: &str) -> Vec<String> {
        self.0.preassign_args(id)
    }
    fn resume_args(&self, id: &str) -> Vec<String> {
        self.0.resume_args(id)
    }
    fn deliver_plugins(&self, _req: &PluginRequest<'_>) -> PluginDelivery {
        PluginDelivery {
            lines: LINES.map(String::from).to_vec(),
            navigation: false,
            navigation_plugin: None,
            value: PluginValue::new(Snapshot::default()),
        }
    }
    fn env_rows(&self, parent: &Env, cfg: &Merged, set: &[(String, String)]) -> (Env, Vec<String>) {
        self.0.env_rows(parent, cfg, set)
    }
    fn prepare_resume(&self, r: &mut ResumeCtx<'_>) -> Resumed {
        self.0.prepare_resume(r)
    }
}

#[test] // K§6.1.3: the delivery's lines reach the launch output in order, once each
fn the_launcher_prints_the_delivery_lines_in_order_once_each() {
    let rig = rig();
    let a = WithLines(Box::new(claude(&rig)));
    let r = launch(&rig, &a, CLAUDE_VERSION, |_| {});
    assert_eq!(r.code, 0, "{}", r.stderr);
    let out: Vec<&str> = r.stderr.lines().collect();
    let at: Vec<usize> = LINES
        .iter()
        .map(|l| {
            let hits: Vec<usize> = out.iter().enumerate().filter(|(_, o)| *o == l).map(|(i, _)| i).collect();
            assert_eq!(hits.len(), 1, "{l:?} must be printed once: {}", r.stderr);
            hits[0]
        })
        .collect();
    assert!(at[0] < at[1], "the lines must keep their order: {}", r.stderr);
}

// ---- NP-1: the launcher and the delivered navigation plugin (navigation plugin choice design NP§6.3, NP-D9) ----

/// The Claude Code adapter, except that its delivery is an empty snapshot with the navigation plugin `.1`.
struct WithNav(Box<dyn AgentAdapter>, Option<&'static str>);

impl AgentAdapter for WithNav {
    fn agent(&self) -> Agent {
        self.0.agent()
    }
    fn program(&self) -> &str {
        self.0.program()
    }
    fn install_hint(&self) -> &str {
        self.0.install_hint()
    }
    fn picked_model(&self, args: &[String]) -> Option<String> {
        self.0.picked_model(args)
    }
    fn picked_role(&self, args: &[String], cfg: &SessionConfig) -> Option<String> {
        self.0.picked_role(args, cfg)
    }
    fn build(&self, ctx: &LaunchCtx) -> anyhow::Result<ChildSpec> {
        self.0.build(ctx)
    }
    fn preflight(&self, ctx: &LaunchCtx) -> Result<(), Preflight> {
        self.0.preflight(ctx)
    }
    fn refusal(&self, ctx: &LaunchCtx) -> Option<String> {
        self.0.refusal(ctx)
    }
    fn has_session_arg(&self, args: &[String]) -> bool {
        self.0.has_session_arg(args)
    }
    fn preassign_args(&self, id: &str) -> Vec<String> {
        self.0.preassign_args(id)
    }
    fn resume_args(&self, id: &str) -> Vec<String> {
        self.0.resume_args(id)
    }
    fn deliver_plugins(&self, _req: &PluginRequest<'_>) -> PluginDelivery {
        PluginDelivery { lines: vec![], navigation: self.1.is_some(), navigation_plugin: self.1, value: PluginValue::new(Snapshot::default()) }
    }
    fn env_rows(&self, parent: &Env, cfg: &Merged, set: &[(String, String)]) -> (Env, Vec<String>) {
        self.0.env_rows(parent, cfg, set)
    }
    fn prepare_resume(&self, r: &mut ResumeCtx<'_>) -> Resumed {
        self.0.prepare_resume(r)
    }
}

#[test] // NP§6.3: the view of the launch names the delivered navigation plugin; no plugin writes no key
fn np_nav_launcher_writes_the_navigation_plugin_to_the_view() {
    for (name, navigation) in [(Some("act101"), true), (None, false)] {
        let rig = rig();
        let a = WithNav(Box::new(claude(&rig)), name);
        let r = launch(&rig, &a, CLAUDE_VERSION, |_| {});
        assert_eq!(r.code, 0, "{}", r.stderr);
        let view: serde_json::Value = serde_json::from_str(&r.cap.session["view.json"]).unwrap();
        assert_eq!(view["navigation"], navigation, "{name:?}");
        match name {
            Some(n) => assert_eq!(view["navigation_plugin"], n),
            None => assert!(!view.as_object().unwrap().contains_key("navigation_plugin"), "{view}"),
        }
    }
}

/// NP-D9: the act-lite version check runs only when act-lite is the navigation plugin. An `act-lite` program on the
/// launch `PATH` writes a marker when it starts; an act101 session leaves no marker. (No timing: the act-lite case,
/// whose marker depends on the probe bound, is not asserted.)
#[cfg(unix)]
#[test]
fn np_nav_act_lite_version_probe_runs_only_for_act_lite() {
    use std::os::unix::fs::PermissionsExt;
    let rig = rig();
    let marker = rig.root.join("act-lite-started");
    let program = rig.bin.join("act-lite");
    std::fs::write(&program, format!("#!/bin/sh\n: > '{}'\necho 'act-lite 9.9.9'\n", marker.display())).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let a = WithNav(Box::new(claude(&rig)), Some("act101"));
    let r = launch(&rig, &a, CLAUDE_VERSION, |_| {});
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(!marker.exists(), "the act-lite probe ran in an act101 session");
}

#[test] // D67: a user act101 ref below the built-in pin is reported at launch, once, on stderr
fn d67_launch_warns_on_an_old_act101_user_ref() {
    let rig = rig();
    let src = rig.root.join("no-such-market");
    let market = format!(
        "[[marketplace]]\nname = \"act101\"\nsource = {}\nref = \"v2.9.11\"\ndefault_on = []\n",
        toml::Value::String(src.display().to_string())
    );
    let user = format!("[[marketplace]]\nname = \"act101\"\nsource = {}\nref = \"v2.9.7\"\n", toml::Value::String(src.display().to_string()));
    std::fs::write(&rig.paths.config_file, user).unwrap();
    let a = WithLines(Box::new(claude(&rig)));
    let r = launch(&rig, &a, CLAUDE_VERSION, |o| {
        let mut b = builtin();
        b.extend(toml::from_str::<toml::Table>(&market).unwrap());
        o.builtin = Some(b);
    });
    let want = "zygo: config: user marketplace[0]: act101 ref v2.9.7 is below the built-in pin v2.9.11; the built-in pin applies; delete this entry";
    assert_eq!(r.stderr.lines().filter(|l| *l == want).count(), 1, "{}", r.stderr);
}
