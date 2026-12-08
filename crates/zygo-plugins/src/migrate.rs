//! The one-time rewrite of zygo 0.6.6 state (marketplace design MK§6.8): the legacy plugin ids of the user config
//! become ids of the marketplace `zygo`, each approval row of a legacy id gets a twin row, and a user who kept the
//! act101 plugin keeps its marketplace as an entry of the user config.
//!
//! The entry `act101` is added only when the team layer defines no marketplace `act101` (the team read is the caller's:
//! [`run`] takes it as a function and calls it only when the entry would be added).
//!
//! Each zygo command that writes or launches calls [`run`] before the config load. A run with nothing to change
//! writes nothing. The alias (`zygo_config::legacy`) gives the correct selection when a step fails, and the next run
//! tries again: each step finds its own work from the files, not from a record of an earlier run.

use std::fmt;

use serde::Deserialize;
use toml_edit::{value, Array, ArrayOfTables, DocumentMut, Item, Table};
use zygo_config::legacy::{self, is_legacy, ENTRY_COMMIT, ENTRY_REF, ENTRY_SOURCE, LEGACY_MARKETPLACE, MARKETPLACE, MOVED};
use zygo_core::paths::Paths;

use crate::approve::{approve_in, approve_source_in};
use crate::select::edit_user_config_if;

/// What one run changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Migrated {
    /// The user config was written.
    pub config: bool,
    /// The legacy ids of the user config that were rewritten.
    pub ids: usize,
    /// The marketplace entry `act101` was added (a selected `act101:act101` with no entry).
    pub entry_added: bool,
    /// The `source` of an `act101` entry with no source was added.
    pub source_added: bool,
    /// The twin approval rows that were added.
    pub approvals: usize,
}

/// A step that failed: its message holds no text of a file.
#[derive(Debug)]
pub enum MigrateError {
    Approvals(String),
    Config(String),
}

impl fmt::Display for MigrateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MigrateError::Approvals(m) => write!(f, "approvals file: {m}"),
            MigrateError::Config(m) => write!(f, "user config: {m}"),
        }
    }
}

impl std::error::Error for MigrateError {}

/// The team layer for the step that adds the entry `act101` (MK§6.8): `Ok(None)` without a team, `Err` when the read
/// fails.
pub type TeamRead<'a> = &'a dyn Fn() -> Result<Option<toml::Table>, String>;

/// The team layer, read at most once in a run: only when the rewrite would add the entry `act101`.
struct Team<'a> {
    read: TeamRead<'a>,
    cached: std::cell::OnceCell<Result<bool, String>>,
}

impl Team<'_> {
    /// Whether the team layer defines a marketplace `act101`; `Err` when the team read failed.
    fn defines_act101(&self) -> Result<bool, String> {
        self.cached
            .get_or_init(|| {
                let team = (self.read)()?;
                let entries = team.as_ref().and_then(|t| t.get("marketplace")).and_then(toml::Value::as_array);
                Ok(entries.is_some_and(|a| a.iter().any(|e| e.get("name").and_then(toml::Value::as_str) == Some(LEGACY_MARKETPLACE))))
            })
            .clone()
    }
}

/// The rewrite of the approvals file, then of the user config (a twin row is harmless when the config step fails).
/// Both steps run; the first failure is returned. `team` is called only when the rewrite would add the user entry
/// `act101`; when it fails, the config step changes nothing in this run and the next command tries again (MK§6.8).
pub fn run(paths: &Paths, team: TeamRead) -> Result<Migrated, MigrateError> {
    let mut out = Migrated::default();
    let team = Team { read: team, cached: std::cell::OnceCell::new() };
    let approvals = twin_rows(paths).map(|n| out.approvals = n).map_err(|e| MigrateError::Approvals(format!("{e:#}")));
    let config = rewrite_config(paths, &team, &mut out).map_err(|e| MigrateError::Config(format!("{e:#}")));
    approvals.and(config).map(|()| out)
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    approval: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    marketplace: String,
    plugin: String,
    digest: String,
    #[serde(default)]
    source: Option<String>,
}

/// For each row of `act101:<moved plugin>` the twin row of `zygo:<moved plugin>`, with the same digest and source.
/// The old row stays. A missing file has no row; an invalid file is an error and stays as it is.
fn twin_rows(paths: &Paths) -> anyhow::Result<usize> {
    let text = match std::fs::read_to_string(&paths.approvals_file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e.into()),
    };
    let file: File = toml::from_str(&text).map_err(|_| anyhow::anyhow!("invalid file"))?;
    let mut added = 0;
    let mut failure = None;
    for r in file.approval.iter().filter(|r| r.marketplace == LEGACY_MARKETPLACE && MOVED.contains(&r.plugin.as_str())) {
        let has = |m: &str| file.approval.iter().any(|e| e.marketplace == m && e.plugin == r.plugin && e.digest == r.digest && e.source == r.source);
        if has(MARKETPLACE) {
            continue;
        }
        let done = match &r.source {
            Some(s) => approve_source_in(&paths.approvals_file, MARKETPLACE, &r.plugin, &r.digest, s),
            None => approve_in(&paths.approvals_file, MARKETPLACE, &r.plugin, &r.digest),
        };
        match done {
            Ok(()) => added += 1,
            Err(e) => failure = failure.or(Some(e)),
        }
    }
    match failure {
        Some(e) => Err(e),
        None => Ok(added),
    }
}

/// The rewrite of the user config under its lock. A file with nothing to change is not locked and not written.
fn rewrite_config(paths: &Paths, team: &Team, out: &mut Migrated) -> anyhow::Result<()> {
    let text = match std::fs::read_to_string(&paths.config_file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    // A first look with no lock: the usual run (nothing to do) takes no lock and writes no file. A file that does not
    // parse is not this step's failure: it stays as it is, and the config load of the command reports it once (a
    // second line here would break the one-line form of `zygo up` and of the closed-stderr exit 11).
    match text.parse::<DocumentMut>() {
        Ok(mut doc) => match rewrite(&mut doc, team)? {
            Some(c) if c.any() => {}
            _ => return Ok(()),
        },
        Err(_) => return Ok(()),
    }
    let changes = edit_user_config_if(&paths.config_file, |doc| {
        let c = rewrite(doc, team)?.unwrap_or_default();
        let any = c.any();
        Ok((c, any))
    })?;
    out.config = changes.any();
    out.ids = changes.ids;
    out.entry_added = changes.entry_added;
    out.source_added = changes.source_added;
    Ok(())
}

#[derive(Default)]
struct Changes {
    ids: usize,
    entry_added: bool,
    source_added: bool,
}

impl Changes {
    fn any(&self) -> bool {
        self.ids > 0 || self.entry_added || self.source_added
    }
}

/// The legacy ids of the document as ids of the marketplace `zygo` and the entry rules of MK§6.8. `None` when the
/// team read failed where the entry would be added: the document is then not to be written (a partial rewrite).
fn rewrite(doc: &mut DocumentMut, team: &Team) -> anyhow::Result<Option<Changes>> {
    let mut c = Changes::default();
    let mut act101_selected = false;
    if let Some(plugins) = doc.get_mut("plugins").and_then(Item::as_table_like_mut) {
        // The 0.6.6 installer wrote `enable act101:act101` with `disable act101:act-lite`; with the first, the second
        // is not the user's choice and goes (MK§6.6).
        let installer_pair = plugins.get("enable").and_then(Item::as_array).is_some_and(|a| a.iter().any(|v| v.as_str() == Some(ACT101)));
        for key in ["enable", "disable"] {
            if let Some(a) = plugins.get_mut(key).and_then(Item::as_array_mut) {
                if key == "disable" && installer_pair {
                    c.ids += drop_item(a, ACT_LITE);
                }
                c.ids += rewrite_list(a);
                act101_selected |= key == "enable" && a.iter().any(|v| v.as_str() == Some("act101:act101"));
            }
        }
        c.ids += rewrite_style(plugins);
    }
    if let Some(profiles) = doc.get_mut("profile").and_then(Item::as_table_like_mut) {
        for (_, p) in profiles.iter_mut() {
            let Some(p) = p.as_table_like_mut() else { continue };
            c.ids += rewrite_style(p);
            if let Some(map) = p.get_mut("plugins") {
                c.ids += rename_keys(map);
                act101_selected |= map.as_table_like().and_then(|m| m.get("act101:act101")).and_then(Item::as_bool) == Some(true);
            }
        }
    }
    Ok(marketplace_entry(doc, act101_selected, team, &mut c)?.then_some(c))
}

const ACT101: &str = "act101:act101";
const ACT_LITE: &str = "act101:act-lite";

/// Removes each value `id` of `list`; the number removed.
fn drop_item(list: &mut Array, id: &str) -> usize {
    let before = list.len();
    list.retain(|v| v.as_str() != Some(id));
    before - list.len()
}

/// Each legacy id of `list` as its new id, keeping the comment of the value; a new id that the list already holds
/// is dropped.
fn rewrite_list(list: &mut Array) -> usize {
    let mut n = 0;
    for i in 0..list.len() {
        let Some(old) = list.get(i).and_then(|v| v.as_str()).filter(|s| is_legacy(s)).map(str::to_string) else { continue };
        let Some(v) = list.get_mut(i) else { continue };
        let decor = v.decor().clone();
        *v = legacy::alias(&old).into_owned().into();
        *v.decor_mut() = decor;
        n += 1;
    }
    if n > 0 {
        let mut seen = std::collections::BTreeSet::new();
        let dup: Vec<usize> = (0..list.len()).filter(|i| !list.get(*i).and_then(|v| v.as_str()).is_none_or(|s| seen.insert(s.to_string()))).collect();
        for i in dup.into_iter().rev() {
            list.remove(i);
        }
    }
    n
}

/// `output_style` of `t` when it holds a legacy id.
fn rewrite_style(t: &mut dyn toml_edit::TableLike) -> usize {
    let Some(v) = t.get_mut("output_style").and_then(Item::as_value_mut) else { return 0 };
    let Some(old) = v.as_str().filter(|s| is_legacy(s)).map(str::to_string) else { return 0 };
    let decor = v.decor().clone();
    *v = legacy::alias(&old).into_owned().into();
    *v.decor_mut() = decor;
    1
}

/// The new key of `key` for a rewritten map: the alias, with the decor of the old key.
fn renamed(key: &toml_edit::Key, new: &str) -> toml_edit::Key {
    let mut nk = toml_edit::Key::new(new);
    *nk.leaf_decor_mut() = key.leaf_decor().clone();
    *nk.dotted_decor_mut() = key.dotted_decor().clone();
    nk
}

/// Each key of the plugin map `item` that is a legacy id, as its new id, at its place and with its comments. When
/// the map has the new id already, the legacy key goes and the new key keeps its value.
fn rename_keys(item: &mut Item) -> usize {
    // The map in order: every key out, then back in with the alias applied; the first of two equal keys stays.
    macro_rules! redo {
        ($t:expr, $wrap:expr) => {{
            let names: Vec<String> = $t.iter().map(|(k, _)| k.to_string()).collect();
            let n = names.iter().filter(|k| is_legacy(k)).count();
            if n > 0 {
                let entries: Vec<_> = names.iter().filter_map(|k| $t.remove_entry(k)).collect();
                // A key that is a new id already keeps its value; the legacy key of the same plugin goes.
                let mut seen: std::collections::BTreeSet<String> = names.iter().filter(|k| !is_legacy(k)).cloned().collect();
                for (key, v) in entries {
                    let new = legacy::alias(key.get()).into_owned();
                    if new == key.get() || seen.insert(new.clone()) {
                        $t.insert_formatted(&renamed(&key, &new), $wrap(v));
                    }
                }
            }
            n
        }};
    }
    match item {
        Item::Table(t) => redo!(t, |v| v),
        Item::Value(toml_edit::Value::InlineTable(t)) => redo!(t, |v: toml_edit::Value| v),
        _ => 0,
    }
}

/// 0.6.6 ignored a `ref` below the built-in pin in an entry with no `source` (the pin applied). The entry gets the
/// pin as its ref (and commit), so the plugin syncs at the same ref as before the upgrade.
fn below_floor(r: &str) -> bool {
    zygo_config::layers::ref_below(r, ENTRY_REF)
}

/// MK§6.8, the user's marketplace `act101`: an entry with no `source` gets the legacy source; a selected
/// `act101:act101` with no entry gets the legacy entry with the last built-in pin, unless the team layer defines a
/// marketplace `act101`. False when the team read failed and the entry was due: nothing is to be written.
fn marketplace_entry(doc: &mut DocumentMut, selected: bool, team: &Team, c: &mut Changes) -> anyhow::Result<bool> {
    let is_act101 = |name: Option<&str>| name == Some(LEGACY_MARKETPLACE);
    let mut found = false;
    match doc.get_mut("marketplace") {
        None => {}
        Some(Item::ArrayOfTables(a)) => {
            for t in a.iter_mut().filter(|t| is_act101(t.get("name").and_then(Item::as_str))) {
                found = true;
                if !t.contains_key("source") {
                    t.insert("source", value(ENTRY_SOURCE));
                    if t.get("ref").and_then(Item::as_str).is_some_and(below_floor) {
                        t.insert("ref", value(ENTRY_REF));
                        t.insert("commit", value(ENTRY_COMMIT));
                    }
                    c.source_added = true;
                }
            }
        }
        Some(Item::Value(toml_edit::Value::Array(a))) => {
            for v in a.iter_mut() {
                let Some(t) = v.as_inline_table_mut() else { continue };
                if is_act101(t.get("name").and_then(toml_edit::Value::as_str)) {
                    found = true;
                    if !t.contains_key("source") {
                        t.insert("source", ENTRY_SOURCE.into());
                        if t.get("ref").and_then(toml_edit::Value::as_str).is_some_and(below_floor) {
                            t.insert("ref", ENTRY_REF.into());
                            t.insert("commit", ENTRY_COMMIT.into());
                        }
                        c.source_added = true;
                    }
                }
            }
        }
        Some(_) => anyhow::bail!("marketplace is not an array of tables"),
    }
    if found || !selected {
        return Ok(true);
    }
    match team.defines_act101() {
        Ok(false) => {}
        Ok(true) => return Ok(true),
        Err(_) => return Ok(false),
    }
    let mut t = Table::new();
    t.insert("name", value(LEGACY_MARKETPLACE));
    t.insert("source", value(ENTRY_SOURCE));
    t.insert("ref", value(ENTRY_REF));
    t.insert("commit", value(ENTRY_COMMIT));
    match doc.get_mut("marketplace") {
        Some(Item::ArrayOfTables(a)) => a.push(t),
        Some(Item::Value(toml_edit::Value::Array(a))) => a.push(t.into_inline_table()),
        _ => {
            // A new table goes at the end; the text after the last item (a closing comment) stays ahead of it.
            t.decor_mut().set_prefix(doc.trailing().clone());
            doc.set_trailing("");
            let mut a = ArrayOfTables::new();
            a.push(t);
            doc.insert("marketplace", Item::ArrayOfTables(a));
        }
    }
    c.entry_added = true;
    Ok(true)
}
