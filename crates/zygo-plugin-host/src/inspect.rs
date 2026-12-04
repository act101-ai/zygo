//! The exports and imports of component bytes, read without a compile (PH§6.7 check, PH§6.16).

use wasmparser::{Parser, Payload, Validator};

/// The top-level exports and imports of a component.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inspected {
    /// The names the component exports, for example `zygo:host/hook@1.0.0`: the extension points it gives.
    pub exports: Vec<String>,
    /// The interfaces the component imports, for example `zygo:host/exec@1.0.0`.
    pub imports: Vec<String>,
}

/// The exports and imports of a component. Bytes that are not a valid component are an error.
pub fn inspect(wasm: &[u8]) -> anyhow::Result<Inspected> {
    anyhow::ensure!(Parser::is_component(wasm), "not a component");
    Validator::new().validate_all(wasm).map_err(|e| anyhow::anyhow!("not a valid component: {e}"))?;
    let mut out = Inspected::default();
    // The payloads of nested modules and components come between their `Version` and `End`: only depth 1 is the
    // component itself.
    let mut depth = 0usize;
    for payload in Parser::new(0).parse_all(wasm) {
        match payload? {
            Payload::Version { .. } => depth += 1,
            Payload::End(_) => depth = depth.saturating_sub(1),
            Payload::ComponentImportSection(section) if depth == 1 => {
                for import in section {
                    out.imports.push(import?.name.name.to_string());
                }
            }
            Payload::ComponentExportSection(section) if depth == 1 => {
                for export in section {
                    out.exports.push(export?.name.name.to_string());
                }
            }
            _ => {}
        }
    }
    Ok(out)
}
