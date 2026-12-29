//! The client plugin `zygo` (spec §15.5, MK§6.7): commands generated from `VERB_SPECS` plus the `zygo-cli` skill.
//! It holds no code, so it needs no approval (§15.7). The binary does not write it into a session: the build script
//! of the marketplace (`scripts/build-marketplace.sh`) writes it into the tree of the marketplace `zygo` with
//! `cargo run -p zygo-plugins --example client_plugin`, and the marketplace delivers it as `zygo:zygo`.

use zygo_core::verbs::VERB_SPECS;

pub const NAME: &str = "zygo";

/// True for a plugin with the reserved name `zygo` of any marketplace but the built-in one (MK§6.7): the built-in
/// marketplace `zygo` delivers the client plugin; no other source may.
pub fn is_reserved(marketplace: &str, plugin: &str) -> bool {
    plugin == NAME && marketplace != zygo_config::marketplace_pin::MARKETPLACE
}

const SKILL: &str = include_str!("../embedded/skills/zygo-cli/SKILL.md");
const HANDOFF_SKILL: &str = include_str!("../embedded/skills/handoff/SKILL.md");

/// A double-quoted YAML scalar.
fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The plugin files, plugin-relative paths, sorted.
pub fn files() -> Vec<(String, Vec<u8>)> {
    let manifest = serde_json::json!({
        "name": NAME,
        "version": env!("CARGO_PKG_VERSION"),
        "description": "zygo commands and the zygo-cli skill",
    });
    let mut out = vec![
        (".claude-plugin/plugin.json".to_string(), serde_json::to_vec_pretty(&manifest).unwrap_or_default()),
        ("skills/zygo-cli/SKILL.md".to_string(), SKILL.as_bytes().to_vec()),
        ("skills/handoff/SKILL.md".to_string(), HANDOFF_SKILL.as_bytes().to_vec()),
        (
            "work-sizes/dumpling.md".to_string(),
            format!("+++\nname = \"Dumpling\"\nsymbol = \"🥟\"\nscale = [1, 2, 3, 5, 8, 13, 20]\n+++\n{}", include_str!("../../../docs/sizing.md"))
                .into_bytes(),
        ),
    ];
    for v in VERB_SPECS {
        if v.name == "handoff" {
            continue;
        }
        let mut t = format!("---\ndescription: {}\n", quoted(v.summary));
        // The hint shows the slash arguments when they differ from the shell form's (FM§6.7: `slash_args`).
        let hint = v.slash_args.unwrap_or(v.args);
        if !hint.is_empty() {
            t.push_str(&format!("argument-hint: {}\n", quoted(hint)));
        }
        t.push_str("disable-model-invocation: true\n---\n");
        match v.slash_body {
            Some(body) => t.push_str(body),
            None => {
                t.push_str(&format!("zygo handles /zygo:{0} before the model sees it. If this text reaches you, run: zygo {0} $ARGUMENTS\n", v.name))
            }
        }
        out.push((format!("commands/{}.md", v.name), t.into_bytes()));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}
