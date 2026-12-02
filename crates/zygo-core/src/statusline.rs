//! The status line settings: the keys of the `statusline` object of user config (`[statusline]`), `view.json` and
//! `overrides.json` (status line design SL§6.5, SL-C3). This module reads one layer; it uses `serde_json` only (HC-C8).
//!
//! The reader never fails (SL-D6): a value that is not an object gives the default and one fault with an empty key; a
//! key with a bad value is left out with one fault; a key that is not known is ignored with no fault. The fault reasons
//! are fixed texts and never hold the value.

use serde_json::{Map, Value};

/// The reason of a `statusline` value that is not an object (fault key `""`).
pub const EXPECTED_OBJECT: &str = "expected an object";
/// The reason of a key whose value is not a boolean.
pub const EXPECTED_BOOLEAN: &str = "expected a boolean";
/// The reason of a config value that has no JSON form (a datetime, a non-finite float).
pub const NOT_JSON: &str = "not a JSON value";

/// The status line settings of one layer, or of the layers merged by `over`. `None` is a key that is not set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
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

impl Settings {
    /// The settings of one `statusline` value and the faults of its keys, in key order. Never fails.
    pub fn read(v: &Value) -> (Settings, Vec<Fault>) {
        let Some(obj) = v.as_object() else {
            return (Settings::default(), vec![Fault::new("", EXPECTED_OBJECT)]);
        };
        let mut s = Settings::default();
        let mut faults = Vec::new();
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
        Settings { line2: self.line2.or(lower.line2) }
    }

    /// An object with only the set keys.
    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        if let Some(b) = self.line2 {
            m.insert("line2".into(), Value::Bool(b));
        }
        Value::Object(m)
    }

    /// True when no key is set.
    pub fn is_empty(&self) -> bool {
        *self == Settings::default()
    }
}
