//! Test components from WAT text (feature `test-support`). No network, no file write.

use crate::{WIT, WIT_1_0, WIT_1_1};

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
/// (`zygo:host/<interface>@<version>#<function>`), and is then made a component. An interface of 1.0.0 is imported at
/// 1.0.0 unless the module names it at 1.1.0; an interface that 1.1.0 adds is imported at 1.1.0 when the module names
/// it (D41).
///
/// Panics on text that is not valid: the text is a test fixture.
pub fn component(wat: &str) -> Vec<u8> {
    let mut module = wat::parse_str(wat).expect("WAT text");
    if wasmparser::Parser::is_component(&module) {
        return module;
    }

    let mut exports: Vec<(String, String)> = Vec::new();
    let mut named: Vec<(String, String)> = Vec::new();
    let split = |name: &str| -> Option<(String, String)> {
        let (interface, rest) = name.strip_prefix("zygo:host/")?.split_once('@')?;
        let version = rest.split('#').next().unwrap_or(rest);
        Some((interface.to_string(), version.to_string()))
    };
    for payload in wasmparser::Parser::new(0).parse_all(&module) {
        match payload.expect("module") {
            wasmparser::Payload::ExportSection(section) => {
                for export in section {
                    if let Some(iv) = split(export.expect("export").name)
                        && !exports.contains(&iv)
                    {
                        exports.push(iv);
                    }
                }
            }
            wasmparser::Payload::ImportSection(section) => {
                for import in section.into_imports() {
                    if let Some(iv) = split(import.expect("import").module)
                        && !named.contains(&iv)
                    {
                        named.push(iv);
                    }
                }
            }
            _ => {}
        }
    }

    let mut resolve = wit_parser::Resolve::default();
    resolve.push_str("host-1.0.0.wit", WIT_1_0).expect("zygo:host@1.0.0 WIT");
    resolve.push_str("host-1.1.0.wit", WIT_1_1).expect("zygo:host@1.1.0 WIT");
    resolve.push_str("host.wit", WIT).expect("zygo:host WIT");
    for (file, text) in WASI_WIT {
        resolve.push_str(file, text).expect("WASI WIT");
    }
    let mut world = String::from("package zygo:test-plugin;\n\nworld plugin {\n");
    for i in crate::imports::IMPORTS_1_0.iter().filter(|i| **i != "process") {
        let v = named.iter().find(|(n, v)| n == i && v != "1.0.0").map_or("1.0.0", |(_, v)| v.as_str());
        world.push_str(&format!("    import zygo:host/{i}@{v};\n"));
    }
    for i in crate::imports::IMPORTS_1_1 {
        if named.iter().any(|(n, _)| n == i) {
            let v = named.iter().find(|(n, _)| n == i).map_or("1.1.0", |(_, v)| v.as_str());
            world.push_str(&format!("    import zygo:host/{i}@{v};\n"));
        }
    }
    for i in WASI_IMPORTS {
        world.push_str(&format!("    import {i};\n"));
    }
    for (e, v) in &exports {
        world.push_str(&format!("    export zygo:host/{e}@{v};\n"));
    }
    world.push_str("}\n");
    let pkg = resolve.push_str("test-plugin.wit", &world).expect("test world");
    let world = resolve.select_world(&[pkg], Some("plugin")).expect("test world");

    wit_component::embed_component_metadata(&mut module, &resolve, world, wit_component::StringEncoding::UTF8, false).expect("metadata");
    wit_component::ComponentEncoder::default().module(&module).expect("module").validate(true).encode().expect("component")
}

/// The umask of zygo outside the plugin calls, read under the lock of the umask count (PH-22): a test that reads the
/// process umask itself can see the `077` of a plugin call in another test thread.
#[cfg(unix)]
pub fn outer_umask() -> u32 {
    crate::umask::outer() as u32
}
