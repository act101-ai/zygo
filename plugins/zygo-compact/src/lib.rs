//! The plugin `zygo-compact` (plugin host design PH§6.1, D6): the MCP tool `compact`. The tool has no side effect:
//! the proxy sees the tool call in the next request and compacts the conversation (§10.2.3 trigger 2). zygo lists the
//! tool only to a client whose descriptor says that zygo lists `compact` to it (`ClientSpec::lists_compact_tool`),
//! because the proxy must see the same tool name.

/// The name of the tool.
pub const NAME: &str = "compact";

/// The description of the tool. It names no window size and no price.
pub const DESCRIPTION: &str = "Compact this conversation now. Call it at a boundary of your work, when what came before is no longer needed, for example before starting the next unit of a plan.";

/// The input schema: an object with no property.
pub const INPUT_SCHEMA: &str = r#"{"type":"object","additionalProperties":false}"#;

/// The reply of a call.
pub const REQUESTED: &str = "compaction requested";

/// The error text of a call with arguments.
pub const NO_ARGUMENTS: &str = "Invalid params: compact takes no arguments";

/// The reply to the call of `name` with the JSON text `args`: `Ok` with the reply text, or `Err` with the error text.
/// The only valid input is the empty object.
pub fn reply(name: &str, args: &str) -> Result<&'static str, String> {
    if name != NAME {
        return Err(format!("zygo-compact has no tool {name}"));
    }
    if !is_empty_object(args) {
        return Err(NO_ARGUMENTS.to_string());
    }
    Ok(REQUESTED)
}

/// `args` is the JSON text of an object with no member: `{`, then only JSON white space, then `}`.
fn is_empty_object(args: &str) -> bool {
    let json_space = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r');
    args.trim_matches(json_space).strip_prefix('{').and_then(|s| s.strip_suffix('}')).is_some_and(|inner| inner.chars().all(json_space))
}

/// The component: the bindings of the export `zygo:host/tool` and their implementation. Only a `wasm32` build has
/// it; the tests of the logic above run on the build machine.
#[cfg(target_arch = "wasm32")]
mod component {
    zygo_plugin_api::wit_bindgen::generate!({
        path: "../../crates/zygo-plugin-host/wit/deps/zygo-host-1.0.0",
        inline: "
            package zygo:compact;

            world compact {
                export zygo:host/tool@1.0.0;
            }
        ",
        world: "zygo:compact/compact",
        runtime_path: "zygo_plugin_api::wit_bindgen::rt",
    });

    use exports::zygo::host::tool::{Guest, ToolDef, ToolResult};

    struct Compact;

    impl Guest for Compact {
        fn list() -> Vec<ToolDef> {
            vec![ToolDef {
                name: super::NAME.to_string(),
                description: super::DESCRIPTION.to_string(),
                input_schema: super::INPUT_SCHEMA.to_string(),
            }]
        }

        fn call(name: String, args: String) -> ToolResult {
            match super::reply(&name, &args) {
                Ok(text) => ToolResult { text: text.to_string(), is_error: false },
                Err(text) => ToolResult { text, is_error: true },
            }
        }
    }

    export!(Compact);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_empty_object_is_valid() {
        for ok in ["{}", " { } ", "{\n}", "\t{}\r\n"] {
            assert_eq!(reply("compact", ok), Ok(REQUESTED), "{ok:?}");
        }
        for bad in ["", "{", "}", "[]", "null", "{\"x\":1}", "{\"now\":true}", "{}{}", "{ x }", "\u{a0}{}"] {
            assert_eq!(reply("compact", bad), Err(NO_ARGUMENTS.to_string()), "{bad:?}");
        }
        assert_eq!(reply("other", "{}"), Err("zygo-compact has no tool other".to_string()));
    }

    #[test]
    fn the_definition_names_no_window_size_or_price() {
        let d = DESCRIPTION.to_lowercase();
        for w in ["window", "size", "price", "cost", "token", "context", "limit", "$"] {
            assert!(!d.contains(w), "description names `{w}`");
        }
        assert_eq!(INPUT_SCHEMA, r#"{"type":"object","additionalProperties":false}"#);
    }
}
