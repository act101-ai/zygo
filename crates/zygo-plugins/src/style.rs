//! The output styles of a stored plugin (PS§5, PS§6.5): the style files under `output-styles/`, their names and the
//! forced mark. A forced style is listed and is not written to a session.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;
use zygo_config::style_name::{client_value, StyleName};
use zygo_core::paths::Paths;

use crate::check::{frontmatter, frontmatter_lines};
use crate::embedded;
use crate::select::{PluginId, Selection, StyleRequest, DEFAULT_STYLE_PLUGIN};
use crate::snapshot::{approval_of, Approval, SnapshotPlugin};
use crate::store::{self, StoreState, StoredEntry};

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

/// PS§5, D89 (errs toward not delivering): a frontmatter line is forced when, in lower case with each `-`, `_`,
/// quote and whitespace character removed, it holds `forceforplugin`, or when its key (the part before the first `:`)
/// is quoted and holds a `\` (an escaped key). Such a line is not forced only when its value (the part after the
/// first `:`), trimmed and with at most one pair of enclosing matching quotes removed, is `false` in any case. A line
/// with no `:` is forced.
fn forced_line(line: &str) -> bool {
    let flat: String = line.chars().filter(|c| !matches!(c, '-' | '_' | '"' | '\'') && !c.is_whitespace()).flat_map(char::to_lowercase).collect();
    let Some((key, value)) = line.split_once(':') else { return flat.contains("forceforplugin") };
    let key = key.trim();
    let escaped = key.starts_with(['"', '\'']) && key.contains('\\');
    if !flat.contains("forceforplugin") && !escaped {
        return false;
    }
    let v = value.trim();
    let b = v.as_bytes();
    let v = if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] { &v[1..v.len() - 1] } else { v };
    !v.eq_ignore_ascii_case("false")
}

/// The file has a frontmatter line that forces its style. A file whose first line is `---` with no closing `---`
/// line has each of its other lines tested (D89, M1).
fn forced(text: &str) -> bool {
    let body = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut lines = body.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return false;
    }
    match frontmatter_lines(text) {
        Some(fm) => fm.iter().any(|l| forced_line(l)),
        None => lines.any(forced_line),
    }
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

/// The choice of a launch (PS§6.6 cases).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// No style and no line.
    None,
    /// The client value of the style (`zygo_config::style_name::client_value`).
    Apply(String),
    /// The launch line of a request that is not applied.
    NotApplied(String),
}

/// The one style of `styles` that `name` selects, or the reason of PS§6.6 (each style name through `esc`). `id` is
/// the plugin id text. The short form takes the one style of the plugin; the long form the style of that name.
pub(crate) fn pick<'a>(name: &StyleName, id: &str, styles: &'a [Style]) -> Result<&'a Style, String> {
    let s = match &name.style {
        None => match styles {
            [] => return Err(format!("plugin {id} has no output style")),
            [one] => one,
            many => {
                let names: Vec<String> = many.iter().map(|s| zygo_core::esc(&s.name)).collect();
                return Err(format!("plugin {id} has {} styles ({}); write {id}:<style>", many.len(), names.join(", ")));
            }
        },
        Some(want) => styles.iter().find(|s| &s.name == want).ok_or_else(|| format!("plugin {id} has no such style"))?,
    };
    if s.forced {
        return Err("the style sets force-for-plugin".to_string());
    }
    Ok(s)
}

/// The line of an explicit key whose value is not a style name (PS§6.6); `key` is the key path.
fn bad_form(key: &str) -> String {
    format!("output style: not applied, {} is not a style name", zygo_core::esc(key))
}

/// PS§6.6 over the delivered plugins, given as `find(marketplace, plugin) -> Some((plugin name, styles))`.
/// `DefaultStyle` gives `Apply` only when the default style plugin has exactly one style and it is not forced, else
/// `None` (never `NotApplied`).
pub(crate) fn choose_by(request: &StyleRequest, find: &dyn Fn(&str, &str) -> Option<(String, Vec<Style>)>) -> Choice {
    match request {
        StyleRequest::Off => Choice::None,
        StyleRequest::DefaultStyle => match find(DEFAULT_STYLE_PLUGIN.0, DEFAULT_STYLE_PLUGIN.1) {
            Some((plugin, styles)) => match styles.as_slice() {
                [s] if !s.forced => Choice::Apply(client_value(&plugin, &s.name)),
                _ => Choice::None,
            },
            None => Choice::None,
        },
        StyleRequest::Named { text, key } => {
            let Some(name) = StyleName::parse(text) else { return Choice::NotApplied(bad_form(key)) };
            let shown = zygo_core::esc(text);
            let id = format!("{}:{}", name.marketplace, name.plugin);
            let Some((plugin, styles)) = find(&name.marketplace, &name.plugin) else {
                return Choice::NotApplied(format!("output style {shown}: not applied, plugin {id} is not delivered"));
            };
            match pick(&name, &id, &styles) {
                Ok(s) => Choice::Apply(client_value(&plugin, &s.name)),
                Err(r) => Choice::NotApplied(format!("output style {shown}: not applied, {r}")),
            }
        }
    }
}

/// `choose_by` over the plugins of a snapshot (PS§6.6).
pub fn choose(request: &StyleRequest, plugins: &[SnapshotPlugin]) -> Choice {
    choose_by(request, &|m: &str, p: &str| plugins.iter().find(|x| x.marketplace == m && x.name == p).map(|x| (x.name.clone(), x.styles.clone())))
}

/// PS§6.7: the OpenCode line, for an explicit request only (a value that is not a style name gives the line of
/// PS§6.6).
pub fn opencode_line(request: &StyleRequest) -> Option<String> {
    match request {
        StyleRequest::Named { text, key } => Some(match StyleName::parse(text) {
            None => bad_form(key),
            Some(_) => format!("output style {}: not applied, OpenCode has no output styles", zygo_core::esc(text)),
        }),
        StyleRequest::Off | StyleRequest::DefaultStyle => None,
    }
}

/// PS§6.8 `zygo doctor`: `output style <label>: ok`, or `output style <label>: <reason>` for one style name against
/// the store. The reasons: the plugin is not selected; not in the store; not delivered (a copy that is not intact, of
/// another source, or with a reserved name); needs approval; then the reasons of `pick`.
pub fn doctor_line(label: &str, name: &StyleName, sel: &Selection, paths: &Paths, state: &StoreState) -> String {
    let id = PluginId { marketplace: name.marketplace.clone(), plugin: name.plugin.clone() };
    let reason = (|| {
        if !sel.selected.contains(&id) {
            return Err(format!("plugin {id} is not selected"));
        }
        let Some(p) = state.plugins.iter().find(|p| p.entry.marketplace == id.marketplace && p.entry.plugin == id.plugin) else {
            return Err(format!("plugin {id} is not in the store; run zygo plugins sync"));
        };
        if !p.intact || sel.sources.get(&id.marketplace) != Some(&p.source) || embedded::is_reserved(&id.marketplace, &id.plugin) {
            return Err(format!("plugin {id} is not delivered"));
        }
        if approval_of(paths, sel, &p.entry) == Approval::Needed {
            return Err(format!("plugin {id} needs approval; run zygo plugins approve {id}"));
        }
        pick(name, &id.to_string(), &styles(&paths.plugin_store, &p.entry)).map(|_| ())
    })();
    match reason {
        Ok(()) => format!("output style {label}: ok"),
        Err(r) => format!("output style {label}: {r}"),
    }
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
