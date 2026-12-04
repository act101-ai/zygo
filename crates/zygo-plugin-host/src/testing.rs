//! Test components from WAT text (feature `test-support`). No network, no file write.

use crate::WIT;

/// The WASI preview 2 packages that a test component may import, in dependency order: the WIT of the
/// `wasmtime-wasi` version that the host links.
const WASI_WIT: &[(&str, &str)] = &[
    ("io.wit", include_str!("../wit/deps/io.wit")),
    ("clocks.wit", include_str!("../wit/deps/clocks.wit")),
    ("filesystem.wit", include_str!("../wit/deps/filesystem.wit")),
];

/// The WASI interfaces in the world of a test component: the file roots are WASI preopened folders (PH§6.6).
const WASI_IMPORTS: &[&str] = &["wasi:filesystem/types@0.2.12", "wasi:filesystem/preopens@0.2.12"];

/// A component from WAT text. Component text is returned as it is. Core module text gets the `zygo:host@1` metadata
/// for a world that imports every `zygo:host` import and the WASI file system, and exports the interfaces whose functions the module exports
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
    for (file, text) in WASI_WIT {
        resolve.push_str(file, text).expect("WASI WIT");
    }
    let imports = crate::imports::IMPORTS.iter().filter(|i| **i != "process");
    let mut world = String::from("package zygo:test-plugin;\n\nworld plugin {\n");
    for i in imports {
        world.push_str(&format!("    import zygo:host/{i}@1.0.0;\n"));
    }
    for i in WASI_IMPORTS {
        world.push_str(&format!("    import {i};\n"));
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
