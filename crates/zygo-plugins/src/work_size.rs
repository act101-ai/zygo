//! Work-size definitions are data from delivered plugins, not executable hooks.

use serde::{Deserialize, Serialize};
use zygo_core::paths::Paths;

use crate::{check, snapshot::DeliveredPlugin, store};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkSize {
    pub id: String,
    pub name: String,
    pub symbol: String,
    pub scale: Vec<u32>,
    pub body: String,
}

#[derive(Deserialize)]
struct Metadata {
    name: String,
    symbol: String,
    scale: Vec<u32>,
}

/// Parse a definition with TOML frontmatter and a Markdown body.
pub fn parse(id: &str, bytes: &[u8]) -> Option<WorkSize> {
    let mut parts = id.split(':');
    for _ in 0..3 {
        if !check::valid_name(parts.next()?) {
            return None;
        }
    }
    if parts.next().is_some() {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim_end_matches(['\r', '\n']) != "+++" {
        return None;
    }
    let start = first.len();
    let mut offset = start;
    let end = loop {
        let line = lines.next()?;
        let line_start = offset;
        offset += line.len();
        if line.trim_end_matches(['\r', '\n']) == "+++" {
            break line_start;
        }
    };
    let Metadata { name, symbol, scale } = toml::from_str(&text[start..end]).ok()?;
    let body = text[offset..].to_string();
    if name.trim().is_empty()
        || symbol.trim().is_empty()
        || scale.is_empty()
        || scale[0] == 0
        || !scale.windows(2).all(|w| w[0] < w[1])
        || body.trim().is_empty()
    {
        return None;
    }
    Some(WorkSize { id: id.to_string(), name, symbol, scale, body })
}

/// Read only a delivered plugin's verified file. The caller holds its delivery lock.
pub fn from_delivered(paths: &Paths, delivered: &[DeliveredPlugin], id: &str) -> Option<WorkSize> {
    let (plugin, name) = id.rsplit_once(':')?;
    if !check::valid_name(name) {
        return None;
    }
    let p = delivered.iter().find(|p| p.id.to_string() == plugin)?;
    let bytes = store::read_verified(&paths.plugin_store, &p.entry, &format!("work-sizes/{name}.md")).ok()?;
    parse(id, &bytes)
}
