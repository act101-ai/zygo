//! The output styles of a stored plugin (PS§5, PS§6.5): the style files under `output-styles/`, their names and the
//! forced mark. A forced style is listed and is not written to a session.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;

use crate::check::{frontmatter, frontmatter_lines};
use crate::store::{self, StoredEntry};

const DIR: &str = "output-styles/";
const PLUGIN_JSON: &str = ".claude-plugin/plugin.json";

/// One output style of a plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Style {
    /// The style name (PS§5): the frontmatter `name`, else the file name without `.md`.
    pub name: String,
    /// The path of the style file in the plugin.
    pub file: String,
    /// The file sets `force-for-plugin` to a value that is not `false`.
    pub forced: bool,
}

/// PS§5: a frontmatter line that, in lower case with each `-`, `_`, quote and whitespace character removed, holds
/// `forceforplugin`, and whose part after the first `:` is not `false`. A line with no `:` is forced.
fn forced_line(line: &str) -> bool {
    let flat: String = line.chars().filter(|c| !matches!(c, '-' | '_' | '"' | '\'') && !c.is_whitespace()).flat_map(char::to_lowercase).collect();
    if !flat.contains("forceforplugin") {
        return false;
    }
    match flat.split_once(':') {
        Some((_, value)) => value != "false",
        None => true,
    }
}

/// The file has a frontmatter line that forces its style.
fn forced(text: &str) -> bool {
    frontmatter_lines(text).is_some_and(|lines| lines.iter().any(|l| forced_line(l)))
}

/// The style name of a file: a frontmatter `name` of one line that is not empty, else the last path segment
/// without `.md`.
fn style_name(rel: &str, text: &str) -> String {
    let fm = frontmatter(text).unwrap_or_default();
    if let Some(e) = fm.iter().find(|e| e.key == "name") {
        let v = e.value.trim();
        if !v.is_empty() && !e.value.contains('\n') {
            return v.to_string();
        }
    }
    let last = rel.rsplit('/').next().unwrap_or(rel);
    last.strip_suffix(".md").unwrap_or(last).to_string()
}

/// Each stored file under `output-styles/` (path order) whose name ends in `.md`, as a style; a file that cannot be
/// read from the store is left out. No merge of names.
pub(crate) fn style_files(store_root: &Path, entry: &StoredEntry) -> Vec<Style> {
    let mut out = vec![];
    for rel in entry.files.keys().filter(|r| r.starts_with(DIR) && r.ends_with(".md")) {
        let Ok(bytes) = store::read_verified(store_root, entry, rel) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        out.push(Style { name: style_name(rel, &text), file: rel.clone(), forced: forced(&text) });
    }
    out
}

/// PS-D13: `plugin.json` is a JSON object with the key `outputStyles`.
fn keyed(store_root: &Path, entry: &StoredEntry) -> bool {
    store::read_verified(store_root, entry, PLUGIN_JSON)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .is_some_and(|v| v.as_object().is_some_and(|o| o.contains_key("outputStyles")))
}

/// The styles of a store entry (PS§5, PS§6.5), by path order; the first file keeps a style that two files give.
/// Empty when `plugin.json` has the key `outputStyles`.
pub fn styles(store_root: &Path, entry: &StoredEntry) -> Vec<Style> {
    if keyed(store_root, entry) {
        return vec![];
    }
    let mut seen = BTreeSet::new();
    style_files(store_root, entry).into_iter().filter(|s| seen.insert(s.name.clone())).collect()
}

/// PS§6.5: each stored file under `output-styles/` (any suffix) whose frontmatter forces its style; the snapshot
/// leaves these out. Also when `plugin.json` has `outputStyles`, and also a file that `styles` merged away.
pub(crate) fn forced_files(store_root: &Path, entry: &StoredEntry) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for rel in entry.files.keys().filter(|r| r.starts_with(DIR)) {
        let Ok(bytes) = store::read_verified(store_root, entry, rel) else { continue };
        if forced(&String::from_utf8_lossy(&bytes)) {
            out.insert(rel.clone());
        }
    }
    out
}
