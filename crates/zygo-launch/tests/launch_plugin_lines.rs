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
