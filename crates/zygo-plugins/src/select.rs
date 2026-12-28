//! Plugin selection (spec §15.2) and the `[plugins] enable|disable` writer.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt;
use std::io::Write;
use std::path::Path;
use std::str::FromStr;

use anyhow::{anyhow, bail, Context};
use zygo_config::profile::Profile;
use zygo_config::style_name::StyleName;
use zygo_config::{Layer, Merged, Refusal};
use zygo_core::file_lock::{FileLock, Mode};
use zygo_core::paths::Paths;

use crate::approve::PreApproval;
use crate::check::valid_name;
use crate::snapshot::{approval_of, deliver_from, filter_mcp, lock_failed, other_release, parts, server_names, Approval, BUSY};
use crate::store::{self, StoreState};
use crate::style;

/// The navigation plugins (marketplace design MK§6.6): the act-lite id (marketplace, plugin) and the plugin name
/// `act101`. zygo delivers no act101 plugin; a plugin of this name from any user marketplace, or a client-own one,
/// is act101 (matched by plugin name, not by marketplace name). When act101 is installed, act-lite is left out.
pub const NAV_PLUGINS: ((&str, &str), &str) = (("zygo", "act-lite"), "act101");

/// The default style plugin (plugin sources design PS§6.6, PS-D14), as (marketplace, plugin): a plugin id, not a
/// style name text. It is on by default only for a marketplace `zygo` of the built-in layer.
pub const DEFAULT_STYLE_PLUGIN: (&str, &str) = ("zygo", "structured-dialog");

/// The built-in source approval (design.md §4.6): `((marketplace, plugin), (repository, path))`. A store entry of that
/// plugin in the built-in `zygo`, with an `origin` of that repository and path, is delivered at each digest.
pub const BUILTIN_SOURCE: ((&str, &str), (&str, &str)) = (("zygo", "act-lite"), ("act101-ai/act-lite", "plugin"));

/// The style request of one launch (PS§6.6 table): the profile value, else `[plugins] output_style`, else the default.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum StyleRequest {
    /// `"none"`, and the value of `Selection::default()`.
    #[default]
    Off,
    /// No key in any layer: the one style of `DEFAULT_STYLE_PLUGIN`.
    DefaultStyle,
    /// An explicit key: its text as configured, and its key path (`plugins.output_style`,
    /// `profile.<name>.output_style`) for the line of a value that is not a style name.
    Named { text: String, key: String },
}

/// `<marketplace>:<plugin>`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PluginId {
    pub marketplace: String,
    pub plugin: String,
}

impl fmt::Display for PluginId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.marketplace, self.plugin)
    }
}

impl FromStr for PluginId {
    type Err = anyhow::Error;
    /// A legacy id (`act101:<moved plugin>`, MK§6.8) reads as the id of the marketplace `zygo`.
    fn from_str(s: &str) -> anyhow::Result<PluginId> {
        match zygo_config::legacy::alias(s).split_once(':') {
            Some((m, p)) if valid_name(m) && valid_name(p) => Ok(PluginId { marketplace: m.into(), plugin: p.into() }),
            _ => bail!("plugin id must be <marketplace>:<plugin>"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Required,
    Default,
    Optional,
    Disabled,
}

impl Status {
    pub fn as_str(&self) -> &'static str {
        match self {
            Status::Required => "required",
            Status::Default => "default",
            Status::Optional => "optional",
            Status::Disabled => "disabled",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Selection {
    pub selected: BTreeSet<PluginId>,
    pub required: BTreeSet<PluginId>,
    pub default_on: BTreeSet<PluginId>,
    /// User `disable` and profile `false`.
    pub disabled: BTreeSet<PluginId>,
    pub pre_approved: Vec<PreApproval>,
    /// The configured `source` per marketplace.
    pub sources: BTreeMap<String, String>,
    /// The output style request of the launch (PS§6.6).
    pub output_style: StyleRequest,
    /// The default style plugin that this selection added for the built-in `zygo` (PS§6.6); gate rule (a) of
    /// PS§6.11.
    pub default_style: Option<PluginId>,
    /// The plugin of `BUILTIN_SOURCE` when this selection holds the built-in marketplace that gets the pin
    /// pre-approvals; the gate approves it by its source (design.md §4.6). Its marketplace is also the one whose intrinsic
    /// plugins need no approval (PS§6.11, note 2026-12-27).
    pub builtin_source: Option<PluginId>,
    /// The marketplace commit that the pin of the build holds, when this selection holds the built-in marketplace; `None` for
    /// a build with no pin file. An intrinsic plugin of another commit is not delivered (the rule of 2026-12-27).
    pub builtin_commit: Option<String>,
    /// MK§6.6 case 2: the display name of the client whose own installed-plugins file holds a plugin `act101`; set by
    /// the launcher with [`client_own_act101`]. `None`: the client holds none, or has no such file.
    pub client_act101: Option<String>,
}

/// MK§6.6 case 2: `Some(spec.name)` when the client's installed-plugins file under `config_dir` has a key
/// `act101@<marketplace>`. No such file, an unreadable file, a file that is not JSON and a client with no such file
/// (OpenCode) give `None`.
pub fn client_own_act101(spec: &zygo_core::client::ClientSpec, config_dir: &Path) -> Option<String> {
    let path = spec.installed_plugins?.iter().fold(config_dir.to_path_buf(), |p, part| p.join(part));
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let hit = json.get("plugins")?.as_object()?.keys().any(|k| k.split_once('@').map_or(k.as_str(), |(p, _)| p) == NAV_PLUGINS.1);
    hit.then(|| spec.name.to_string())
}

impl Selection {
    /// D13: `Required`; selected → `Default` or `Optional`; unselected → `Disabled` when default or switched off.
    pub fn status(&self, id: &PluginId) -> Status {
        if self.required.contains(id) {
            Status::Required
        } else if self.selected.contains(id) {
            if self.default_on.contains(id) {
                Status::Default
            } else {
                Status::Optional
            }
        } else if self.default_on.contains(id) || self.disabled.contains(id) {
            Status::Disabled
        } else {
            Status::Optional
        }
    }
}

fn ids<'a>(list: impl IntoIterator<Item = &'a String>) -> BTreeSet<PluginId> {
    list.into_iter().filter_map(|s| s.parse().ok()).collect()
}

/// A source-key segment as `zygo_config` writes it: bare, or a quoted string.
fn seg(s: &str) -> String {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// §15.2: `((default_on ∪ user enable) − user disable)`, then the profile map, then `∪ required`. A profile with
/// `plugins_exact = true` replaces the first part with nothing (PH§6.9, D22).
pub fn selection(cfg: &Merged, p: Option<&Profile>) -> Selection {
    let mut s = Selection::default();
    for m in &cfg.config.marketplaces {
        s.sources.insert(m.name.clone(), m.source.clone());
        // Built from the parts, not parsed: a plugin of the user's marketplace `act101` is not aliased (MK§6.8).
        let of = |list: &[String]| {
            list.iter()
                .filter(|n| valid_name(&m.name) && valid_name(n))
                .map(|n| PluginId { marketplace: m.name.clone(), plugin: n.clone() })
                .collect::<Vec<_>>()
        };
        s.default_on.extend(of(&m.default_on));
        s.required.extend(of(&m.required));
        // PH§6.11, D10: only the pin file of the build pre-approves code; a team `approvals` row pre-approves nothing.
        if cfg.source_of(&format!("marketplace.{}", seg(&m.name))) == Layer::Builtin {
            s.pre_approved.extend(crate::builtin::approved().into_iter().filter(|a| a.marketplace == m.name));
            if m.name == BUILTIN_SOURCE.0 .0 {
                s.builtin_source = Some(PluginId { marketplace: BUILTIN_SOURCE.0 .0.into(), plugin: BUILTIN_SOURCE.0 .1.into() });
                s.builtin_commit = zygo_config::marketplace_pin::builtin().map(|p| p.commit.clone());
            }
            // PS§6.6, PS-D14: the default style plugin is on by default from the built-in `zygo` only.
            if m.name == DEFAULT_STYLE_PLUGIN.0 {
                let id = PluginId { marketplace: DEFAULT_STYLE_PLUGIN.0.into(), plugin: DEFAULT_STYLE_PLUGIN.1.into() };
                s.default_on.insert(id.clone());
                s.default_style = Some(id);
            }
        }
    }
    s.selected = s.default_on.clone();
    for (_, plugins) in cfg.plugin_selection_layers() {
        for id in ids(&plugins.enable) {
            s.disabled.remove(&id);
            s.selected.insert(id);
        }
        for id in ids(&plugins.disable) {
            s.selected.remove(&id);
            s.disabled.insert(id);
        }
    }
    if let Some(p) = p {
        // PH§6.9, D22: `plugins_exact` makes the profile's map the whole selection; `required` still joins it below.
        if p.plugins_exact {
            let named: BTreeSet<PluginId> = p.plugins.keys().filter_map(|k| k.parse().ok()).collect();
            s.disabled.extend(s.selected.iter().filter(|i| !named.contains(i)).cloned());
            s.selected.clear();
        }
        for (k, on) in &p.plugins {
            let Ok(id) = k.parse::<PluginId>() else { continue };
            if *on {
                s.disabled.remove(&id);
                s.selected.insert(id);
            } else {
                s.selected.remove(&id);
                s.disabled.insert(id);
            }
        }
    }
    s.selected.extend(s.required.iter().cloned());
    s.output_style = request(cfg, p);
    s
}

/// Higher-priority style values supplied by the launcher and the session.
#[derive(Default)]
pub struct StyleOverrides<'a> {
    pub pane: Option<&'a str>,
    pub flag: Option<&'a str>,
    pub session: Option<&'a str>,
}

fn request(cfg: &Merged, p: Option<&Profile>) -> StyleRequest {
    resolve_output_style(cfg, p, StyleOverrides::default()).0
}

/// Resolve valid values in precedence order, skipping invalid values with a warning.
pub fn resolve_output_style(cfg: &Merged, profile: Option<&Profile>, overrides: StyleOverrides<'_>) -> (StyleRequest, Vec<String>) {
    let mut values: Vec<(String, toml::Value)> = Vec::new();
    for (_, table) in cfg.output_style_layers() {
        let user = table.get("user").and_then(|v| v.get("output_style"));
        let legacy = table.get("plugins").and_then(|v| v.get("output_style"));
        if let Some(v) = user.or(legacy) {
            values.push((if user.is_some() { "user.output_style" } else { "plugins.output_style" }.into(), v.clone()));
        }
    }
    if let Some(p) = profile
        && let Some(v) = &p.output_style
    {
        values.push((format!("profile.{}.output_style", seg(&p.name)), v.clone()));
    }
    for (key, value) in [("pane.output_style", overrides.pane), ("flag.output_style", overrides.flag), ("session.output_style", overrides.session)] {
        if let Some(value) = value {
            values.push((key.into(), toml::Value::String(value.into())));
        }
    }
    let mut warnings = Vec::new();
    for (key, value) in values.into_iter().rev() {
        if let Some(text) = value.as_str() {
            if text == "none" {
                return (StyleRequest::Off, warnings);
            }
            if StyleName::parse(text).is_some() {
                return (StyleRequest::Named { text: text.into(), key }, warnings);
            }
        }
        warnings.push(format!("zygo: {key} ignored: must be a style name"));
    }
    (StyleRequest::DefaultStyle, warnings)
}

/// `<m>:<p>` ids of `default_on ∪ required ∪ selected ∪ disabled` plus the store's entries (profile validation).
pub fn known_plugins(sel: &Selection, state: &StoreState) -> BTreeSet<String> {
    let config = sel.default_on.iter().chain(&sel.required).chain(&sel.selected).chain(&sel.disabled).map(PluginId::to_string);
    let stored = state.plugins.iter().map(|p| format!("{}:{}", p.entry.marketplace, p.entry.plugin));
    config.chain(stored).collect()
}

/// Check repository selectors against independent, locally available marketplace evidence.
pub fn repository_plugin_violations(cfg: &Merged, paths: &Paths) -> Vec<zygo_config::check::Violation> {
    use zygo_config::check::{Severity, Violation};

    enum RepoSelectorKind {
        Plugin,
        OutputStyle,
        WorkSize,
    }

    let Some((_, table)) = cfg.output_style_layers().into_iter().find(|(layer, _)| *layer == Layer::Repository) else {
        return Vec::new();
    };
    let manifest = store::read_manifest(&paths.plugin_store).ok().flatten();
    let mut values: Vec<(&str, &str, RepoSelectorKind)> = Vec::new();
    if let Some(plugins) = table.get("plugins").and_then(toml::Value::as_table) {
        for key in ["enable", "disable"] {
            if let Some(arr) = plugins.get(key).and_then(toml::Value::as_array) {
                let full_key = if key == "enable" { "plugins.enable" } else { "plugins.disable" };
                for text in arr.iter().filter_map(toml::Value::as_str) {
                    values.push((full_key, text, RepoSelectorKind::Plugin));
                }
            }
        }
        if let Some(style) = plugins.get("output_style").and_then(toml::Value::as_str) {
            if style != "none" {
                values.push(("plugins.output_style", style, RepoSelectorKind::OutputStyle));
            }
        }
        if let Some(size) = plugins.get("work_size").and_then(toml::Value::as_str) {
            if size != "none" {
                values.push(("plugins.work_size", size, RepoSelectorKind::WorkSize));
            }
        }
    }
    if let Some(style) = table.get("user").and_then(|v| v.get("output_style")).and_then(toml::Value::as_str) {
        if style != "none" {
            values.push(("user.output_style", style, RepoSelectorKind::OutputStyle));
        }
    }
    let mut violations = Vec::new();
    for (key, text, kind) in values {
        let id = match kind {
            RepoSelectorKind::Plugin => text.parse::<PluginId>().ok(),
            RepoSelectorKind::OutputStyle => StyleName::parse(text).map(|n| PluginId { marketplace: n.marketplace, plugin: n.plugin }),
            RepoSelectorKind::WorkSize => {
                if zygo_config::work_size::valid_selector(text) {
                    let mut parts = text.split(':');
                    match (parts.next(), parts.next(), parts.next()) {
                        (Some(m), Some(p), Some(_)) => Some(PluginId { marketplace: m.into(), plugin: p.into() }),
                        _ => None,
                    }
                } else {
                    None
                }
            }
        };
        let result = match id {
            None => Some((Severity::Error, "malformed plugin id")),
            Some(id) => match cfg.config.marketplaces.iter().find(|m| m.name == id.marketplace) {
                None => Some((Severity::Error, "marketplace is not configured")),
                Some(m) => {
                    let pin = manifest
                        .as_ref()
                        .and_then(|v| v.marketplaces.get(&m.name))
                        .filter(|p| p.source == m.source && p.git_ref == m.git_ref && m.commit.as_ref().is_none_or(|c| c == &p.commit));
                    let present = pin.is_some_and(|p| {
                        manifest.as_ref().is_some_and(|v| {
                            v.plugins.iter().any(|e| e.marketplace == id.marketplace && e.plugin == id.plugin && e.commit == p.commit)
                        })
                    });
                    if present {
                        None
                    } else {
                        let names = pin.and_then(|p| {
                            if p.commit.len() != 40 || !p.commit.bytes().all(|b| b.is_ascii_hexdigit()) {
                                return None;
                            }
                            let output = std::process::Command::new("git")
                                .arg("-C")
                                .arg(paths.marketplaces_dir.join(&m.name))
                                .args(["show", &format!("{}:.claude-plugin/marketplace.json", p.commit)])
                                .output()
                                .ok()?;
                            if !output.status.success() {
                                return None;
                            }
                            let json: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
                            json.get("plugins")?.as_array()?.iter().map(|e| e.get("name")?.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>()
                        });
                        match names {
                            Some(names) if names.contains(&id.plugin) => None,
                            Some(_) => Some((Severity::Error, "plugin is absent from the pinned marketplace")),
                            None => Some((Severity::Warning, "marketplace evidence is unavailable")),
                        }
                    }
                }
            },
        };
        if let Some((severity, reason)) = result {
            violations.push(Violation { severity, path: format!("repository {key}"), message: format!("{text}: {reason}") });
        }
    }
    violations
}

/// Writes `id` into `[plugins] enable` (`on`) or `disable` of the user config at `config_file` and drops it from
/// the other list, keeping every other byte; exclusive lock on `<file>.lock`, temp file plus rename.
pub fn set_enabled(config_file: &Path, cfg: &Merged, id: &PluginId, on: bool) -> anyhow::Result<()> {
    if !cfg.config.marketplaces.iter().any(|m| m.name == id.marketplace) {
        bail!("marketplace {} is not configured", id.marketplace);
    }
    if !on && selection(cfg, None).required.contains(id) {
        return Err(Refusal::Required { plugin: id.to_string() }.into());
    }
    edit_user_config(config_file, |doc| {
        if doc.get("plugins").is_none() {
            doc["plugins"] = toml_edit::table();
        }
        let plugins = doc["plugins"].as_table_like_mut().ok_or_else(|| anyhow!("user config: plugins is not a table"))?;
        let s = id.to_string();
        let (add, drop_from) = if on { ("enable", "disable") } else { ("disable", "enable") };
        if let Some(item) = plugins.get_mut(drop_from) {
            let a = item.as_array_mut().ok_or_else(|| anyhow!("user config: plugins.{drop_from} is not an array"))?;
            a.retain(|v| v.as_str() != Some(s.as_str()));
        }
        if plugins.get(add).is_none() {
            plugins.insert(add, toml_edit::value(toml_edit::Array::new()));
        }
        let a = plugins.get_mut(add).and_then(toml_edit::Item::as_array_mut).ok_or_else(|| anyhow!("user config: plugins.{add} is not an array"))?;
        if !a.iter().any(|v| v.as_str() == Some(s.as_str())) {
            a.push(s.as_str());
        }
        Ok(())
    })
}

/// D7 (N49): sets the key at `path` in the user config; absent parents are created as tables.
pub fn set_user_key(config_file: &Path, path: &[&str], v: impl Into<toml_edit::Value>) -> anyhow::Result<()> {
    let (last, parents) = path.split_last().ok_or_else(|| anyhow!("user config: empty key"))?;
    let v = v.into();
    edit_user_config(config_file, |doc| {
        if let Some(top) = parents.first()
            && doc.get(top).is_none()
        {
            // A new table goes at the end; the text after the last item (a closing comment) stays ahead of it.
            let mut t = toml_edit::Table::new();
            t.decor_mut().set_prefix(doc.trailing().clone());
            doc.set_trailing("");
            doc.insert(top, toml_edit::Item::Table(t));
        }
        let mut t: &mut dyn toml_edit::TableLike = doc.as_table_mut();
        for (i, seg) in parents.iter().enumerate() {
            if t.get(seg).is_none() {
                t.insert(seg, toml_edit::table());
            }
            t = t
                .get_mut(seg)
                .and_then(toml_edit::Item::as_table_like_mut)
                .ok_or_else(|| anyhow!("user config: {} is not a table", parents[..=i].join(".")))?;
        }
        // F2: a replaced value keeps its decor (the comment after it).
        match t.get_mut(last).and_then(toml_edit::Item::as_value_mut) {
            Some(old) => {
                let decor = old.decor().clone();
                *old = v;
                *old.decor_mut() = decor;
            }
            None => {
                t.insert(last, toml_edit::value(v));
            }
        }
        Ok(())
    })
}

/// Removes the key at `path` from the user config by the file rules of [`set_user_key`]; each parent table on the path
/// that the removal leaves empty is removed too, deepest first. A missing parent or a missing key changes nothing.
/// A comment attached to the removed key (the lines above it and the text after it on its line) goes with it, and a
/// comment above the header of a removed table goes with that table; no comment is moved.
pub fn remove_user_key(config_file: &Path, path: &[&str]) -> anyhow::Result<()> {
    let (last, parents) = path.split_last().ok_or_else(|| anyhow!("user config: empty key"))?;
    edit_user_config(config_file, |doc| {
        remove_in(doc.as_table_mut(), parents, last, 0)?;
        Ok(())
    })
}

/// Removes `last` below the tables `parents[depth..]` of `t`; true when `t` is then empty. `parents` names the whole
/// path, for the error text.
fn remove_in(t: &mut dyn toml_edit::TableLike, parents: &[&str], last: &str, depth: usize) -> anyhow::Result<bool> {
    let Some(seg) = parents.get(depth) else {
        return Ok(t.remove(last).is_some() && t.is_empty());
    };
    let Some(item) = t.get_mut(seg) else { return Ok(false) };
    let child = item.as_table_like_mut().ok_or_else(|| anyhow!("user config: {} is not a table", parents[..=depth].join(".")))?;
    if remove_in(child, parents, last, depth + 1)? {
        t.remove(seg);
    }
    Ok(t.is_empty())
}

/// A TOML array of the strings `items` (the value of `[statusline] drop`).
pub fn str_array(items: &[String]) -> toml_edit::Value {
    toml_edit::Value::Array(items.iter().map(String::as_str).collect())
}

/// A TOML array of string arrays (the value of `[statusline] line1`).
pub fn str_arrays(groups: &[Vec<String>]) -> toml_edit::Value {
    toml_edit::Value::Array(groups.iter().map(|g| str_array(g)).collect())
}

/// `f` applied to the parsed user config at `config_file` (every other byte kept); exclusive lock on
/// `<file>.lock`, temp file plus rename. Nothing is written when `f` fails.
pub(crate) fn edit_user_config<T>(config_file: &Path, f: impl FnOnce(&mut toml_edit::DocumentMut) -> anyhow::Result<T>) -> anyhow::Result<T> {
    edit_user_config_if(config_file, |doc| f(doc).map(|out| (out, true)))
}

/// [`edit_user_config`] where `f` also says whether it changed the document: with `false` nothing is written (the file
/// keeps its bytes and its time). The lock is held in each case.
pub(crate) fn edit_user_config_if<T>(
    config_file: &Path,
    f: impl FnOnce(&mut toml_edit::DocumentMut) -> anyhow::Result<(T, bool)>,
) -> anyhow::Result<T> {
    let target = std::fs::canonicalize(config_file).unwrap_or_else(|_| config_file.to_path_buf());
    let dir = target.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lock_path = dir.join(format!("{name}.lock"));
    let lock_file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .with_context(|| lock_path.display().to_string())?;
    let lock = FileLock::lock(lock_file, Mode::Exclusive).with_context(|| lock_path.display().to_string())?;

    let text = match std::fs::read_to_string(&target) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| target.display().to_string()),
    };
    let mut doc = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| anyhow!("user config {}: {}", target.display(), zygo_config::repo_file::syntax_error(&text, e.message(), e.span())))?;
    let (out, changed) = f(&mut doc)?;
    if !changed {
        return Ok(out);
    }
    // F3 (N49): a file with CRLF line ends keeps them.
    let mut body = doc.to_string();
    if text.contains("\r\n") {
        body = body.replace("\r\n", "\n").replace('\n', "\r\n");
    }

    let tmp = dir.join(format!(".{name}.{}.tmp", zygo_core::ids::ulid()));
    let res = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(body.as_bytes())?;
        f.sync_all()?;
        if let Ok(m) = std::fs::metadata(&target) {
            std::fs::set_permissions(&tmp, m.permissions())?;
        }
        std::fs::rename(&tmp, &target)
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e).with_context(|| target.display().to_string());
    }
    drop(lock);
    Ok(out)
}

/// D6: one line per store entry of a configured source and per selected plugin absent from the store, sorted by
/// id, then the choice line of the navigation plugins (NP§6.2), if any, and the delivery `details`, each indented by
/// two spaces.
pub fn list(cfg: &Merged, p: Option<&Profile>, paths: &Paths, search_path: Option<&OsStr>) -> Vec<String> {
    let sel = selection(cfg, p);
    let deadline = std::time::Instant::now() + crate::sync::TOTAL;
    // The shared lock keeps the store files steady while they are read; the delivery details use the same lock.
    let lock = match store::lock_until(&paths.plugin_store, false, deadline) {
        Ok(Some(l)) => l,
        Ok(None) => return vec![format!("  {BUSY}")],
        Err(e) => return vec![format!("  {}", lock_failed(&e))],
    };
    let state = store::state(&paths.plugin_store);
    let mut rows: BTreeMap<PluginId, String> = BTreeMap::new();
    for sp in &state.plugins {
        let e = &sp.entry;
        let id = PluginId { marketplace: e.marketplace.clone(), plugin: e.plugin.clone() };
        if sel.sources.get(&id.marketplace) != Some(&sp.source) {
            continue;
        }
        let (skills, _, _) = parts(e.files.keys().map(String::as_str));
        let mut mcp: Vec<String> = vec![];
        let mut missing: Vec<String> = vec![];
        // `.mcp.json` only as the manifest lists it, read and checked like the snapshot reads it.
        if sp.intact
            && let Ok(b) = store::read_verified(&paths.plugin_store, e, ".mcp.json")
        {
            mcp = server_names(&b);
            for (_, c) in filter_mcp(&b, &sp.dir, search_path).missing {
                if !missing.contains(&c) {
                    missing.push(c);
                }
            }
        }
        // PS§6.8: the value of the one test of "approved" (PS§6.11).
        let code = if !sp.intact {
            "changed"
        } else if other_release(&sel, e) {
            "other zygo release"
        } else {
            match approval_of(paths, &sel, e) {
                Approval::None => "none",
                Approval::Version => "approved",
                Approval::Source(_) => "approved (source)",
                Approval::Needed => "needs approval",
            }
        };
        let dash = |v: Vec<String>| if v.is_empty() { "-".to_string() } else { v.iter().map(|s| zygo_core::esc(s)).collect::<Vec<_>>().join(", ") };
        // PS§6.8: the styles of an intact copy; a forced one is marked, as it is not delivered.
        let all = if sp.intact { style::styles(&paths.plugin_store, e) } else { vec![] };
        // PS§6.8: the style that the request selects is marked.
        let chosen: Option<&str> = match &sel.output_style {
            StyleRequest::Named { text, .. } => StyleName::parse(text)
                .filter(|n| n.marketplace == id.marketplace && n.plugin == id.plugin)
                .and_then(|n| style::pick(&n, &id.to_string(), &all).ok())
                .map(|s| s.name.as_str()),
            StyleRequest::DefaultStyle if (id.marketplace.as_str(), id.plugin.as_str()) == DEFAULT_STYLE_PLUGIN => match all.as_slice() {
                [s] if !s.forced => Some(s.name.as_str()),
                _ => None,
            },
            _ => None,
        };
        let st: Vec<String> = all
            .iter()
            .map(|s| {
                if s.forced {
                    format!("{} (forced, not delivered)", zygo_core::esc(&s.name))
                } else if chosen == Some(s.name.as_str()) {
                    format!("{} (selected)", zygo_core::esc(&s.name))
                } else {
                    zygo_core::esc(&s.name)
                }
            })
            .collect();
        let styles = if st.is_empty() { "-".to_string() } else { st.join(", ") };
        let mut row = format!(
            "{id} {} ({}) skills: {} · styles: {styles} · mcp: {} · code: {code} · missing: {}",
            e.version,
            sel.status(&id).as_str(),
            dash(skills),
            dash(mcp),
            dash(missing)
        );
        // PS§6.8, PS§13 item 2: an external plugin ends with its source and the first 7 characters of its pin.
        if let Some(o) = &e.origin {
            let pin: String = o.commit.chars().take(7).collect();
            row.push_str(&format!(
                " · source: github:{}@{}",
                zygo_core::esc(&crate::check::repo_path(&o.repo, o.path.as_deref())),
                zygo_core::esc(&pin)
            ));
        }
        rows.insert(id.clone(), row);
    }
    for id in &sel.selected {
        rows.entry(id.clone()).or_insert_with(|| format!("{id} (not synced)"));
    }
    let mut out: Vec<String> = rows.into_values().collect();
    let d = deliver_from(paths, &sel, &state, lock, search_path);
    out.extend(d.choice.iter().map(|c| format!("  {c}")));
    out.extend(d.details.iter().map(|x| format!("  {x}")));
    // PS§6.8: the not-applied line of the style request, last (plan R11).
    let find = |m: &str, p: &str| {
        d.plugins
            .iter()
            .find(|x| x.id.marketplace == m && x.id.plugin == p)
            .map(|x| (x.id.plugin.clone(), style::styles(&paths.plugin_store, &x.entry)))
    };
    if let style::Choice::NotApplied(l) = style::choose_by(&sel.output_style, &find) {
        out.push(format!("  {l}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_output_style_malformed_types_do_not_prevent_loading() {
        let config: Result<zygo_config::schema::Config, _> = toml::from_str("[plugins]\noutput_style = 42\n");
        assert!(config.is_ok(), "malformed style must not prevent loading: {config:?}");
    }

    fn scoped_output_style_config(user: &str, team: &str, builtin: &str) -> (tempfile::TempDir, Merged) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let paths = zygo_core::paths::Paths {
            config_file: root.join("config.toml"),
            cache_dir: root.join("cache"),
            data_dir: root.join("data"),
            sessions_dir: root.join("sessions"),
            marketplaces_dir: root.join("marketplaces"),
            plugin_store: root.join("plugins"),
            approvals_file: root.join("approvals"),
            usage_db: root.join("usage"),
        };
        std::fs::write(&paths.config_file, user).unwrap();
        let ctx = zygo_config::LoadContext { paths, repo: None, team: Some(toml::from_str(team).unwrap()) };
        let merged = zygo_config::load_with_builtin(&ctx, toml::from_str(builtin).unwrap()).unwrap();
        (dir, merged)
    }

    fn scoped_output_style_text(request: &StyleRequest) -> &str {
        match request {
            StyleRequest::Named { text, .. } => text,
            StyleRequest::Off => "none",
            StyleRequest::DefaultStyle => "default",
        }
    }

    #[test]
    fn scoped_output_style_precedence_and_fallback() {
        let (_dir, mut cfg) = scoped_output_style_config(
            "[plugins]\noutput_style='user:old'\n[user]\noutput_style='user:new'\n",
            "[plugins]\noutput_style='team:old'\n[user]\noutput_style='team:new'\n",
            "[plugins]\noutput_style='builtin:style'\n",
        );
        let resolve = resolve_output_style;
        let empty = || StyleOverrides::default();
        assert_eq!(scoped_output_style_text(&resolve(&cfg, None, empty()).0), "user:new");
        cfg.repo_file = zygo_config::repo_file::from_text("main".into(), "version=1\n[user]\noutput_style='repo:style'\n");
        assert_eq!(scoped_output_style_text(&resolve(&cfg, None, empty()).0), "repo:style");
        let mut profile = Profile { name: "p".into(), output_style: Some("profile:style".into()), ..Default::default() };
        assert_eq!(scoped_output_style_text(&resolve(&cfg, Some(&profile), empty()).0), "profile:style");
        assert_eq!(scoped_output_style_text(&resolve(&cfg, Some(&profile), StyleOverrides { pane: Some("pane:style"), ..empty() }).0), "pane:style");
        assert_eq!(
            scoped_output_style_text(
                &resolve(&cfg, Some(&profile), StyleOverrides { pane: Some("pane:style"), flag: Some("flag:style"), session: None }).0
            ),
            "flag:style"
        );
        assert_eq!(
            scoped_output_style_text(
                &resolve(&cfg, Some(&profile), StyleOverrides { pane: Some("pane:style"), flag: Some("flag:style"), session: Some("none") }).0
            ),
            "none"
        );
        profile.output_style = Some(toml::Value::Integer(42));
        let (chosen, warnings) = resolve(&cfg, Some(&profile), StyleOverrides { flag: Some("bad"), ..empty() });
        assert_eq!(scoped_output_style_text(&chosen), "repo:style");
        assert_eq!(warnings.len(), 2);
        let (_d, cfg) = scoped_output_style_config("[user]\noutput_style=42\n", "[plugins]\noutput_style='team:style'\n", "");
        let (chosen, warnings) = resolve(&cfg, None, empty());
        assert_eq!(scoped_output_style_text(&chosen), "team:style");
        assert_eq!(warnings.len(), 1);
        let (_d, cfg) = scoped_output_style_config("[plugins]\noutput_style='user:legacy'\n", "", "");
        assert_eq!(scoped_output_style_text(&resolve(&cfg, None, empty()).0), "user:legacy");
        let (_d, cfg) = scoped_output_style_config("[user]\noutput_style='bad'\n", "[user]\noutput_style='team:style'\n", "");
        let (chosen, warnings) = resolve(&cfg, None, empty());
        assert_eq!(scoped_output_style_text(&chosen), "team:style");
        assert_eq!(warnings.len(), 1);
        let (_d, cfg) = scoped_output_style_config("", "", "[plugins]\noutput_style='builtin:style'\n");
        assert_eq!(scoped_output_style_text(&resolve(&cfg, None, empty()).0), "builtin:style");
        let (_d, cfg) = scoped_output_style_config("", "", "");
        assert_eq!(scoped_output_style_text(&resolve(&cfg, None, empty()).0), "default");
    }

    #[test]
    fn scoped_output_style_checks_shadowed_values() {
        let (_dir, cfg) = scoped_output_style_config(
            "[user]\noutput_style='user:style'\n[profile.p]\noutput_style='user:style'\n",
            "[plugins]\noutput_style=42\n[profile.p]\noutput_style='bad'\n",
            "",
        );
        let errors = zygo_config::check::output_style_layer_violations(&cfg);
        assert!(errors.iter().any(|e| e.path == "plugins.output_style"));
        assert!(errors.iter().any(|e| e.path == "profile.p.output_style"));
    }

    #[test]
    fn edit_user_config_syntax_error_does_not_echo_the_source() {
        let value = format!("sk-ant-{}", zygo_core::ids::ulid());
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("config.toml");
        std::fs::write(&f, format!("[user]\nkey = {value}\n")).unwrap();
        let r = edit_user_config(&f, |_| Ok(()));
        let e = r.unwrap_err().to_string();
        assert!(e.starts_with("user config ") && e.contains(": TOML parse error at line 2, column "), "{e}");
        assert!(!e.contains(&value) && !e.contains("sk-ant"), "{e}");
    }

    /// The user config lock is free when `edit_user_config` returns, also while a child forked during the edit
    /// holds a copy of the lock descriptor (to its exit here; to its exec for a spawned program). A close frees a
    /// `flock` lock only with the last descriptor of the open file; an unlock frees it.
    #[cfg(unix)]
    #[test]
    fn edit_user_config_frees_its_lock_while_a_forked_child_holds_the_descriptor() {
        /// The forked child and its pipe. On drop (also in a panic) it closes the write end, which lets the child
        /// exit, reaps the child only if the fork made one, and closes the read end.
        struct Reap {
            w: Option<std::io::PipeWriter>,
            r: Option<std::io::PipeReader>,
            child: libc::pid_t,
        }
        impl Drop for Reap {
            fn drop(&mut self) {
                drop(self.w.take());
                if self.child > 0 {
                    unsafe { libc::waitpid(self.child, std::ptr::null_mut(), 0) };
                }
                drop(self.r.take());
            }
        }
        use std::os::fd::AsRawFd;
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("config.toml");
        std::fs::write(&f, "[user]\n").unwrap();
        let lock_path = std::fs::canonicalize(&f).unwrap().with_file_name("config.toml.lock");
        let (r, w) = std::io::pipe().unwrap();
        let mut g = Reap { w: Some(w), r: Some(r), child: 0 };
        let (r_fd, w_fd) = (g.r.as_ref().unwrap().as_raw_fd(), g.w.as_ref().unwrap().as_raw_fd());
        let res = edit_user_config(&f, |_| {
            // The lock is held here, before the fork; the probe's descriptor closes before the fork.
            let held = std::fs::File::open(&lock_path).map_err(fs4::TryLockError::from).and_then(|l| fs4::FileExt::try_lock(&l));
            assert!(matches!(held, Err(fs4::TryLockError::WouldBlock)), "edit_user_config must hold the lock in its closure: {held:?}");
            g.child = unsafe { libc::fork() };
            if g.child == 0 {
                // The child: only async-signal-safe calls; it waits until the parent closes the write end.
                let mut b = 0u8;
                unsafe {
                    libc::close(w_fd);
                    libc::read(r_fd, (&mut b as *mut u8).cast(), 1);
                    libc::_exit(0);
                }
            }
            Ok(())
        });
        // A panic here releases and reaps the child through `g`.
        assert!(res.is_ok(), "{res:?}");
        let lock = std::fs::File::open(&lock_path).unwrap();
        let free = fs4::FileExt::try_lock(&lock).is_ok();
        drop(lock);
        let child = g.child;
        drop(g);
        assert!(child > 0);
        assert!(free, "the user config lock is still held through the child's copy of the descriptor");
    }
}
