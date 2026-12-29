mod common;

use common::*;
use zygo_plugins::{embedded, select::selection};

fn client_spec() -> PluginSpec {
    let version = format!("\"version\": \"{}\"", env!("CARGO_PKG_VERSION"));
    embedded::files().into_iter().fold(PluginSpec::new("zygo"), |spec, (path, bytes)| {
        let bytes = if path == ".claude-plugin/plugin.json" {
            String::from_utf8(bytes).unwrap().replace(&version, "\"version\": \"1.0.0\"").into_bytes()
        } else {
            bytes
        };
        spec.file(Box::leak(path.into_boxed_str()), bytes)
    })
}

#[test]
fn installed_plugin_has_no_handoff_skill_or_command_with_or_without_a_tool_server() {
    let fx = Fx::new();
    let server = PluginSpec::new("server").file(".mcp.json", serde_json::json!({"mcpServers": {"work": {"command": exe()}}}).to_string());
    let (paths, cfg) = stored_multi(&fx, &[("zygo", &[client_spec()]), ("team", &[server])], "");
    let sel = selection(&cfg, None);
    let without = fx.path("without-server");
    let first = snap(&paths, &without, "claude-code".parse().unwrap(), &sel, None).unwrap();
    assert!(!first.plugins.iter().any(|p| p.name == "server" && !p.mcp.is_empty()));

    approve(&paths, "team", "server");
    let with = fx.path("with-server");
    let second = snap(&paths, &with, "claude-code".parse().unwrap(), &sel, None).unwrap();
    assert!(second.plugins.iter().any(|p| p.name == "server" && p.mcp.iter().any(|name| name == "work")));

    for (session, snapshot) in [(&without, &first), (&with, &second)] {
        let plugin = snapshot.plugins.iter().find(|p| p.marketplace == "zygo" && p.name == "zygo").unwrap();
        assert!(!plugin.skills.iter().any(|name| name == "handoff"));
        let root = session.join("plugins/zygo");
        assert!(!root.join("commands/handoff-file.md").exists());
        assert!(!root.join("commands/handoff.md").exists());
        assert!(!root.join("skills/handoff/SKILL.md").exists());
        for verb in zygo_core::verbs::VERB_SPECS.iter().filter(|verb| verb.name != "handoff") {
            assert_eq!(plugin.commands.iter().filter(|name| *name == verb.name).count(), 1);
            assert!(root.join(format!("commands/{}.md", verb.name)).is_file());
        }
    }
}
