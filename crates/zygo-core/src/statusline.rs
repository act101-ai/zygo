//! The status line settings: the keys of the `statusline` object of user config (`[statusline]`), `view.json` and
//! `overrides.json` (status line design SL§6.5, SL-C3). This module reads one layer; it uses `serde_json` only (HC-C8).
//!
//! The reader never fails (SL-D6): a value that is not an object gives the default and one fault with an empty key; a
//! key with a bad value is left out with one fault; a key that is not known is ignored with no fault. The fault reasons
//! are fixed texts and never hold the value, except `unknown segment "<id>"` (SL§6.3), whose id is escaped.

use serde_json::{Map, Value};

use crate::esc;
use crate::module::order::{LINE_1, LINE_1_DROPS};
use crate::module::{segment, Line};

/// The reason of a `statusline` value that is not an object (fault key `""`).
pub const EXPECTED_OBJECT: &str = "expected an object";
/// The reason of a key whose value is not a boolean.
pub const EXPECTED_BOOLEAN: &str = "expected a boolean";
/// The reason of a config value that has no JSON form (a datetime, a non-finite float).
pub const NOT_JSON: &str = "not a JSON value";
/// The reason of a `line1` that is not a list.
pub const EXPECTED_GROUPS: &str = "expected a list of groups";
/// The reason of a group of `line1`, or of a `drop`, that is not a list.
pub const EXPECTED_IDS: &str = "expected a list of segment ids";
/// The reason of an element of a group or of `drop` that is not a string.
pub const EXPECTED_ID: &str = "expected a segment id";
/// The reason of a `line1` with no group.
pub const NO_GROUP: &str = "expected at least one group";
/// The reason of a group of `line1` with no id.
pub const EMPTY_GROUP: &str = "empty group";
/// The reason of an id that is in the list a second time.
pub const TWO_TIMES: &str = "two times in the list";
/// The reason of a pinned segment in `drop`.
pub const PINNED: &str = "pinned; a pinned segment is never removed";

/// The status line settings of one layer, or of the layers merged by `over`. `None` is a key that is not set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// The layout of line 1 as groups of segment ids (SL§6.3, SL-D4); not set gives `LINE_1`.
    pub line1: Option<Vec<Vec<String>>>,
    /// The drop order of line 1, first removed first (SL§6.3, SL-D5); not set gives the derived order.
    pub drop: Option<Vec<String>>,
    /// `false` gives line 1 only (SL§6.2, SL-D15); `true` or not set gives line 2 when it has content.
    pub line2: Option<bool>,
}

/// One key of a `statusline` value that was left out, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// The path below `statusline`, for example `line2` or `line1[2][0]`; empty for the whole value.
    pub key: String,
    /// One of the fixed reason texts of this module.
    pub reason: String,
}

impl Fault {
    fn new(key: &str, reason: &str) -> Fault {
        Fault { key: key.into(), reason: reason.into() }
    }
}

/// The fault of an id that is not a declared segment of line 1, else `None`.
fn unknown(key: String, id: &str) -> Option<Fault> {
    match segment(id) {
        Some(d) if d.line == Line::One => None,
        _ => Some(Fault { key, reason: format!("unknown segment \"{}\"", esc(id)) }),
    }
}

/// Checks a layout of line 1 (SL§6.3 "Valid values"): at least one group, no empty group, each id a declared segment of
/// line 1, no id two times. The first fault, with the key `line1`, `line1[<g>]` or `line1[<g>][<i>]`.
pub fn check_line1(groups: &[Vec<String>]) -> Result<(), Fault> {
    if groups.is_empty() {
        return Err(Fault::new("line1", NO_GROUP));
    }
    let mut seen: Vec<&str> = Vec::new();
    for (g, group) in groups.iter().enumerate() {
        if group.is_empty() {
            return Err(Fault::new(&format!("line1[{g}]"), EMPTY_GROUP));
        }
        for (i, id) in group.iter().enumerate() {
            let key = format!("line1[{g}][{i}]");
            if let Some(f) = unknown(key.clone(), id) {
                return Err(f);
            }
            if seen.contains(&id.as_str()) {
                return Err(Fault::new(&key, TWO_TIMES));
            }
            seen.push(id);
        }
    }
    Ok(())
}

/// Checks a drop order of line 1 (SL§6.3 "Valid values"): each id a declared segment of line 1 that is not pinned, no
/// id two times. An empty list is valid. The first fault, with the key `drop[<i>]`.
pub fn check_drop(ids: &[String]) -> Result<(), Fault> {
    for (i, id) in ids.iter().enumerate() {
        let key = format!("drop[{i}]");
        if let Some(f) = unknown(key.clone(), id) {
            return Err(f);
        }
        if segment(id).is_some_and(|d| d.pinned) {
            return Err(Fault::new(&key, PINNED));
        }
        if ids[..i].contains(id) {
            return Err(Fault::new(&key, TWO_TIMES));
        }
    }
    Ok(())
}

/// The strings of the list `v`, or the fault of `key` (not a list) or of `key[<i>]` (not a string).
fn strings(v: &Value, key: &str, not_list: &str) -> Result<Vec<String>, Fault> {
    let Some(items) = v.as_array() else {
        return Err(Fault::new(key, not_list));
    };
    let mut out = Vec::with_capacity(items.len());
    for (i, x) in items.iter().enumerate() {
        match x.as_str() {
            Some(id) => out.push(id.to_string()),
            None => return Err(Fault::new(&format!("{key}[{i}]"), EXPECTED_ID)),
        }
    }
    Ok(out)
}

/// The layout of a `line1` value, checked.
fn read_line1(v: &Value) -> Result<Vec<Vec<String>>, Fault> {
    let Some(items) = v.as_array() else {
        return Err(Fault::new("line1", EXPECTED_GROUPS));
    };
    let mut groups = Vec::with_capacity(items.len());
    for (g, x) in items.iter().enumerate() {
        groups.push(strings(x, &format!("line1[{g}]"), EXPECTED_IDS)?);
    }
    check_line1(&groups)?;
    Ok(groups)
}

/// The drop order of a `drop` value, checked.
fn read_drop(v: &Value) -> Result<Vec<String>, Fault> {
    let ids = strings(v, "drop", EXPECTED_IDS)?;
    check_drop(&ids)?;
    Ok(ids)
}

impl Settings {
    /// The settings of one `statusline` value and the faults of its keys, in key order. Never fails.
    pub fn read(v: &Value) -> (Settings, Vec<Fault>) {
        let Some(obj) = v.as_object() else {
            return (Settings::default(), vec![Fault::new("", EXPECTED_OBJECT)]);
        };
        let mut s = Settings::default();
        let mut faults = Vec::new();
        if let Some(x) = obj.get("line1") {
            match read_line1(x) {
                Ok(groups) => s.line1 = Some(groups),
                Err(f) => faults.push(f),
            }
        }
        if let Some(x) = obj.get("drop") {
            match read_drop(x) {
                Ok(ids) => s.drop = Some(ids),
                Err(f) => faults.push(f),
            }
        }
        if let Some(x) = obj.get("line2") {
            match x.as_bool() {
                Some(b) => s.line2 = Some(b),
                None => faults.push(Fault::new("line2", EXPECTED_BOOLEAN)),
            }
        }
        (s, faults)
    }

    /// Each key from `self` when it is set, else from `lower`.
    pub fn over(&self, lower: &Settings) -> Settings {
        Settings {
            line1: self.line1.clone().or(lower.line1.clone()),
            drop: self.drop.clone().or(lower.drop.clone()),
            line2: self.line2.or(lower.line2),
        }
    }

    /// An object with only the set keys.
    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        if let Some(groups) = &self.line1 {
            m.insert("line1".into(), Value::from(groups.clone()));
        }
        if let Some(ids) = &self.drop {
            m.insert("drop".into(), Value::from(ids.clone()));
        }
        if let Some(b) = self.line2 {
            m.insert("line2".into(), Value::Bool(b));
        }
        Value::Object(m)
    }

    /// The layout of line 1: the set `line1`, else `LINE_1` (SL§6.3).
    pub fn layout(&self) -> Vec<Vec<String>> {
        match &self.line1 {
            Some(groups) => groups.clone(),
            None => LINE_1.iter().map(|g| g.iter().map(|id| id.to_string()).collect()).collect(),
        }
    }

    /// The drop order of line 1: the set `drop`, else `LINE_1_DROPS` without the ids that `layout` does not hold
    /// (SL§6.3; SL§6.5: derived from the merged layout when no layer gives `drop`).
    pub fn drop_order(&self) -> Vec<String> {
        if let Some(ids) = &self.drop {
            return ids.clone();
        }
        let layout = self.layout();
        LINE_1_DROPS.iter().filter(|id| layout.iter().any(|g| g.iter().any(|x| x == *id))).map(|id| id.to_string()).collect()
    }

    /// True when no key is set.
    pub fn is_empty(&self) -> bool {
        *self == Settings::default()
    }
}
