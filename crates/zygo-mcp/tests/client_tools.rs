use zygo_config::Features;
use zygo_core::Agent;
use zygo_mcp::{tools, McpCtx};

#[test]
fn compact_listing_reads_the_descriptor() {
    for a in Agent::ALL {
        let listed = match a.as_str() {
            "agy" => false,
            "claude-code" => true,
            "opencode" => false,
            other => panic!("no expected `compact` listing for the client `{other}`"),
        };
        for on in [true, false] {
            let ctx = McpCtx { agent: a, features: Features { compact_tool: on, ..Features::default() }, session_dir: None };
            // PH-16: `compact` is the tool of the plugin `zygo-compact` of the default set, built from `plugins/`.
            let toggles: &[&str] = if on { &["compact_tool"] } else { &[] };
            let plugins = zygo_plugins::testing::default_set_session(None, toggles).unwrap();
            let names: Vec<String> =
                tools::build_with_plugins(&ctx, |_| vec![], |_| vec![], Some(plugins)).unwrap().iter().map(|t| t.def().name).collect();
            let want: Vec<String> = if on && listed { vec!["compact".to_string()] } else { vec![] };
            assert_eq!(names, want, "{a} compact_tool={on}");
        }
    }
    assert!("claude-code".parse::<Agent>().unwrap().spec().lists_compact_tool);
    assert!(!"opencode".parse::<Agent>().unwrap().spec().lists_compact_tool);
}
