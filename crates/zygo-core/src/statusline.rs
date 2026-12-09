//! The status line settings: the keys of the `statusline` object of user config (`[statusline]`), `view.json` and
//! `overrides.json` (status line design SL§6.5, SL-C3). This module reads one layer; it uses `serde_json` only (HC-C8).
//!
//! The reader never fails (SL-D6): a value that is not an object gives the default and one fault with an empty key; a
//! key with a bad value is left out with one fault; a key that is not known is ignored with no fault. The fault reasons
//! are fixed texts and never hold the value, except `unknown segment "<id>"` (SL§6.3), whose id is escaped. A slot of
//! `colors` (SL§6.4) is checked alone: a bad slot is left out with the fault key `colors.<slot>`, the slot escaped, and
//! the other slots stay.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::esc;
use crate::module::order::{LINE_1, LINE_1_DROPS};
use crate::module::{segment, segments, Line, Slot};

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
/// The reason of an `icons` value that is not `auto`, `nerd` or `plain`.
pub const EXPECTED_ICONS: &str = "expected auto, nerd or plain";
/// The reason of a slot value of `colors` that is not a string.
pub const EXPECTED_COLOR: &str = "expected a color value";
/// The reason of a slot of `colors` that no declared segment has.
pub const UNKNOWN_SLOT: &str = "unknown slot";
/// The reason of a `program` value that is not a string.
pub const EXPECTED_PROGRAM: &str = "expected a program name";
/// The reason of a `program` value that is neither a program name (see [`program_name`]) nor the path form (see
/// [`graph_text`]).
pub const BAD_PROGRAM: &str =
    "expected a program name (1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not .) or a path docs/<dir>/<program>[/graph.md]";
/// The reason of a color value with a control character.
pub const CONTROL: &str = "a control character";
/// The reason of a color value with three words or more.
pub const THIRD_WORD: &str = "more than two words";
/// The reason of a color value with no word.
pub const NO_WORD: &str = "expected one or two words";
/// The reason of a color value with a word that is not a weight or a color.
pub const UNKNOWN_WORD: &str = "unknown color word";
/// The reason of a color value of two known words in a wrong order.
pub const ORDER: &str = "expected bold or dim, then a color";

/// The status line settings of one layer, or of the layers merged by `over`. `None` is a key that is not set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// The layout of line 1 as groups of segment ids (SL§6.3, SL-D4); not set gives `LINE_1`.
    pub line1: Option<Vec<Vec<String>>>,
    /// The drop order of line 1, first removed first (SL§6.3, SL-D5); not set gives the derived order.
    pub drop: Option<Vec<String>>,
    /// The icon set key (SL§6.4, SL-D7); not set is `auto`.
    pub icons: Option<Icons>,
    /// `false` gives line 1 only (SL§6.2, SL-D15); `true` or not set gives line 2 when it has content, only during an
    /// execute run (SL§6.8, L§6.12).
    pub line2: Option<bool>,
    /// The color of each set slot (SL§6.4, SL-D8); a slot that is not here has its default.
    pub colors: BTreeMap<String, Color>,
    /// The program that line 2 shows (SL§6.6, SL-D10 rule 2): the name of a work graph folder. Layers, lowest first: user
    /// config `[statusline] program`, the repository file, `[profile.<name>] program`, the loadout pane, the launch flag
    /// (all resolved at launch into `view.json`), and `zygo statusline program` (`overrides.json`, read over the view).
    pub program: Option<String>,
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

/// The icon set key `icons` (SL§6.4, SL-D7): `auto` follows H AU2; `nerd` and `plain` select a set. `ZYGO_NERD_FONT`
/// wins over the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icons {
    Auto,
    Nerd,
    Plain,
}

impl Icons {
    /// The value of the key.
    pub fn as_str(self) -> &'static str {
        match self {
            Icons::Auto => "auto",
            Icons::Nerd => "nerd",
            Icons::Plain => "plain",
        }
    }

    fn parse(text: &str) -> Option<Icons> {
        match text {
            "auto" => Some(Icons::Auto),
            "nerd" => Some(Icons::Nerd),
            "plain" => Some(Icons::Plain),
            _ => None,
        }
    }
}

/// The weight of a color value (SL§6.4): `bold` and `dim` are the SGR codes `1` and `2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Normal,
    Bold,
    Dim,
}

/// The foreground of a color value (SL§6.4). `Base` and `Bright` hold 0 to 7 in the order of `NAMES`; `Index` is a
/// 256-color index with the `/<name>` color (0 to 7) of 16-color mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fg {
    Default,
    Base(u8),
    Bright(u8),
    Index { n: u8, fallback: Option<u8> },
}

/// A color value of SL§6.4: a weight and a foreground.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub weight: Weight,
    pub fg: Fg,
}

/// The eight base color names, in SGR order (`30` + index).
const NAMES: [&str; 8] = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];

/// The base color name of `k`; a value above 7 is taken modulo 8, so the call is total.
fn name(k: u8) -> &'static str {
    NAMES[usize::from(k & 7)]
}

/// The index of a base color name.
fn base(word: &str) -> Option<u8> {
    NAMES.iter().position(|n| *n == word).map(|i| i as u8)
}

/// A 256-color index: `0` or `[1-9][0-9]{0,2}`, up to 255.
fn index(word: &str) -> Option<u8> {
    let ok = word == "0" || (!word.is_empty() && word.len() <= 3 && !word.starts_with('0') && word.bytes().all(|b| b.is_ascii_digit()));
    ok.then(|| word.parse().ok()).flatten()
}

/// The weight of a weight word.
fn weight(word: &str) -> Option<Weight> {
    match word {
        "bold" => Some(Weight::Bold),
        "dim" => Some(Weight::Dim),
        _ => None,
    }
}

/// The foreground of a color word.
fn foreground(word: &str) -> Option<Fg> {
    if word == "default" {
        return Some(Fg::Default);
    }
    if let Some(k) = base(word) {
        return Some(Fg::Base(k));
    }
    if let Some(k) = word.strip_prefix("bright-").and_then(base) {
        return Some(Fg::Bright(k));
    }
    match word.split_once('/') {
        Some((n, name)) => Some(Fg::Index { n: index(n)?, fallback: Some(base(name)?) }),
        None => Some(Fg::Index { n: index(word)?, fallback: None }),
    }
}

impl Color {
    /// The color of a value in the grammar of SL§6.4: one or two words divided by spaces, an optional `bold` or `dim`
    /// first, then a color. The error is one of the fixed reason texts; it never holds the value.
    pub fn parse(text: &str) -> Result<Color, String> {
        if text.chars().any(char::is_control) {
            return Err(CONTROL.into());
        }
        let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
        match words[..] {
            [] => Err(NO_WORD.into()),
            [one] => match (weight(one), foreground(one)) {
                (Some(weight), _) => Ok(Color { weight, fg: Fg::Default }),
                (None, Some(fg)) => Ok(Color { weight: Weight::Normal, fg }),
                (None, None) => Err(UNKNOWN_WORD.into()),
            },
            [first, second] => match (weight(first), foreground(second)) {
                (Some(weight), Some(fg)) => Ok(Color { weight, fg }),
                _ if known(first) && known(second) => Err(ORDER.into()),
                _ => Err(UNKNOWN_WORD.into()),
            },
            _ => Err(THIRD_WORD.into()),
        }
    }

    /// The value in the grammar of SL§6.4, in its short form: `parse(text(c)) == c`.
    pub fn text(&self) -> String {
        let color = match self.fg {
            Fg::Default => "default".to_string(),
            Fg::Base(k) => name(k).to_string(),
            Fg::Bright(k) => format!("bright-{}", name(k)),
            Fg::Index { n, fallback: None } => n.to_string(),
            Fg::Index { n, fallback: Some(k) } => format!("{n}/{}", name(k)),
        };
        let weight = match self.weight {
            Weight::Normal => return color,
            Weight::Bold => "bold",
            Weight::Dim => "dim",
        };
        match self.fg {
            Fg::Default => weight.to_string(),
            _ => format!("{weight} {color}"),
        }
    }
}

/// True for a weight word or a color word.
fn known(word: &str) -> bool {
    weight(word).is_some() || foreground(word).is_some()
}

/// The slot `name` among the slots of each declared segment (SL§6.1, SL§6.8), the first one found.
pub fn slot(name: &str) -> Option<&'static Slot> {
    segments().into_iter().flat_map(|(_, d)| d.slots.iter()).find(|s| s.name == name)
}

/// Checks one slot value of `colors` (SL§6.4): a slot that is not declared is refused before its value. The key of the
/// fault is `colors.<slot>`, the slot escaped (H-C6).
pub fn check_color(slot_name: &str, value: &str) -> Result<Color, Fault> {
    let key = format!("colors.{}", esc(slot_name));
    if slot(slot_name).is_none() {
        return Err(Fault::new(&key, UNKNOWN_SLOT));
    }
    Color::parse(value).map_err(|reason| Fault { key, reason })
}

/// True when `s` is a program name (SL§6.7): 1 to 48 of `[A-Za-z0-9._-]`, the first not `.`. The one rule of the
/// `program` setting, the plan reader (`zygo_work::plan::program_name`) and the prompt hook.
pub fn program_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 48 && !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// The one rule of the graph path of the run record (SL-D10 rule 3) and of the `program` pick: a bare program name, or
/// `docs/<dir>/<program>` with an optional `/graph.md`, each part a [`program_name`], `.` parts dropped (no `..`, no
/// root). The normal form, else `None`. Text only: the plan reader checks the folders on disk.
pub fn graph_text(graph: &str) -> Option<String> {
    use std::path::Component;
    let mut parts: Vec<&str> = Vec::new();
    for c in std::path::Path::new(graph).components() {
        match c {
            Component::Normal(n) => parts.push(n.to_str().filter(|n| program_name(n))?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    let ok = match parts[..] {
        [name] => name != "graph.md",
        ["docs", _, _] => true,
        ["docs", _, _, "graph.md"] => true,
        _ => false,
    };
    ok.then(|| parts.join("/"))
}

/// Checks a `program` value (SL§6.6): a [`program_name`], or the path form `docs/<dir>/<program>[/graph.md]` (see
/// [`graph_text`]). The reason is a fixed text.
pub fn check_program(value: &str) -> Result<&str, &'static str> {
    if program_name(value) || graph_text(value).is_some() {
        Ok(value)
    } else {
        Err(BAD_PROGRAM)
    }
}

/// The valid slots of a `colors` value; the fault of each other slot is added to `faults`, in input order.
fn read_colors(v: &Value, faults: &mut Vec<Fault>) -> BTreeMap<String, Color> {
    let mut colors = BTreeMap::new();
    let Some(obj) = v.as_object() else {
        faults.push(Fault::new("colors", EXPECTED_OBJECT));
        return colors;
    };
    for (name, value) in obj {
        let checked = match value.as_str() {
            Some(text) => check_color(name, text),
            None if slot(name).is_none() => Err(Fault::new(&format!("colors.{}", esc(name)), UNKNOWN_SLOT)),
            None => Err(Fault::new(&format!("colors.{}", esc(name)), EXPECTED_COLOR)),
        };
        match checked {
            Ok(c) => {
                colors.insert(name.clone(), c);
            }
            Err(f) => faults.push(f),
        }
    }
    colors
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
        if let Some(x) = obj.get("icons") {
            match x.as_str().and_then(Icons::parse) {
                Some(icons) => s.icons = Some(icons),
                None => faults.push(Fault::new("icons", EXPECTED_ICONS)),
            }
        }
        if let Some(x) = obj.get("line2") {
            match x.as_bool() {
                Some(b) => s.line2 = Some(b),
                None => faults.push(Fault::new("line2", EXPECTED_BOOLEAN)),
            }
        }
        if let Some(x) = obj.get("colors") {
            s.colors = read_colors(x, &mut faults);
        }
        if let Some(x) = obj.get("program") {
            match x.as_str().map(check_program) {
                Some(Ok(name)) => s.program = Some(name.to_string()),
                Some(Err(reason)) => faults.push(Fault::new("program", reason)),
                None => faults.push(Fault::new("program", EXPECTED_PROGRAM)),
            }
        }
        (s, faults)
    }

    /// Each key from `self` when it is set, else from `lower`.
    pub fn over(&self, lower: &Settings) -> Settings {
        Settings {
            line1: self.line1.clone().or(lower.line1.clone()),
            drop: self.drop.clone().or(lower.drop.clone()),
            icons: self.icons.or(lower.icons),
            line2: self.line2.or(lower.line2),
            colors: lower.colors.iter().chain(&self.colors).map(|(k, c)| (k.clone(), *c)).collect(),
            program: self.program.clone().or(lower.program.clone()),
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
        if let Some(icons) = self.icons {
            m.insert("icons".into(), Value::from(icons.as_str()));
        }
        if let Some(b) = self.line2 {
            m.insert("line2".into(), Value::Bool(b));
        }
        if !self.colors.is_empty() {
            m.insert("colors".into(), self.colors.iter().map(|(k, c)| (k.clone(), Value::from(c.text()))).collect());
        }
        if let Some(name) = &self.program {
            m.insert("program".into(), Value::from(name.as_str()));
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

    /// The color of the slot `name` (SL§6.4): the set value, else the parsed default of the slot, else the default
    /// foreground.
    pub fn color(&self, name: &str) -> Color {
        if let Some(c) = self.colors.get(name) {
            return *c;
        }
        slot(name).and_then(|s| Color::parse(s.default).ok()).unwrap_or(Color { weight: Weight::Normal, fg: Fg::Default })
    }

    /// True when no key is set.
    pub fn is_empty(&self) -> bool {
        *self == Settings::default()
    }
}
