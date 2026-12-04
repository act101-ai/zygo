//! Test components from WAT text (feature `test-support`). No network, no file write.

use crate::WIT;

/// A component from WAT text. Component text is returned as it is. Core module text gets the `zygo:host@1` metadata
/// for a world that imports every `zygo:host` import and exports the interfaces whose functions the module exports
/// (`zygo:host/<interface>@1.0.0#<function>`), and is then made a component.
///
/// Panics on text that is not valid: the text is a test fixture.
pub fn component(wat: &str) -> Vec<u8> {
    let mut module = wat::parse_str(wat).expect("WAT text");
    if wasmparser::Parser::is_component(&module) {
        return module;
    }

    let mut exports = Vec::new();
    for payload in wasmparser::Parser::new(0).parse_all(&module) {
        if let wasmparser::Payload::ExportSection(section) = payload.expect("module") {
            for export in section {
                let name = export.expect("export").name;
                if let Some((interface, _)) = name.strip_prefix("zygo:host/").and_then(|n| n.split_once('@'))
                    && !exports.contains(&interface.to_string())
                {
                    exports.push(interface.to_string());
                }
            }
        }
    }

    let mut resolve = wit_parser::Resolve::default();
    resolve.push_str("host.wit", WIT).expect("zygo:host WIT");
    let imports = ["log", "config", "state", "results", "session", "clock", "exec", "git"];
    let mut world = String::from("package zygo:test-plugin;\n\nworld plugin {\n");
    for i in imports {
        world.push_str(&format!("    import zygo:host/{i}@1.0.0;\n"));
    }
    for e in &exports {
        world.push_str(&format!("    export zygo:host/{e}@1.0.0;\n"));
    }
    world.push_str("}\n");
    let pkg = resolve.push_str("test-plugin.wit", &world).expect("test world");
    let world = resolve.select_world(&[pkg], Some("plugin")).expect("test world");

    wit_component::embed_component_metadata(&mut module, &resolve, world, wit_component::StringEncoding::UTF8, false).expect("metadata");
    wit_component::ComponentEncoder::default().module(&module).expect("module").validate(true).encode().expect("component")
}
