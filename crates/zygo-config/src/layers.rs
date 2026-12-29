//! Layers 1–7 (§6.1) merged table by table, with each key's source layer.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use toml::{Table, Value};
use zygo_core::overrides::Overrides;
use zygo_core::paths::Paths;

use crate::repo_def::{self, Definition};
use crate::repo_file::{read_default_branch, RepoFile};
use crate::schema::{Approval, Config, GuardsConfig, KeyRef, Level, PluginsConfig, GUARDS};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    Builtin,
    Team,
    User,
    Repository,
    Profile,
    Flags,
    Session,
}

const LAYERS: [Layer; 7] = [Layer::Builtin, Layer::Team, Layer::User, Layer::Repository, Layer::Profile, Layer::Flags, Layer::Session];

impl Layer {
    pub fn name(self) -> &'static str {
        match self {
            Layer::Builtin => "builtin",
            Layer::Team => "team",
            Layer::User => "user",
            Layer::Repository => "repository",
            Layer::Profile => "profile",
            Layer::Flags => "flags",
            Layer::Session => "session",
        }
    }
}

impl fmt::Display for Layer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Layer {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        LAYERS.into_iter().find(|l| l.name() == s).ok_or_else(|| format!("unknown layer {s}"))
    }
}

#[derive(Debug, Clone)]
pub struct LoadContext {
    pub paths: Paths,
    pub repo: Option<PathBuf>,
    pub team: Option<Table>,
}

/// The warning for a user `[[model]]` in serve mode (§6.1: the server's catalog is authoritative).
pub const MODEL_IGNORED: &str = "config: [[model]] in user config ignored; the server's catalog is authoritative";

/// The tables only user config may set (statusline HUD design §8; auto-update design "Opt-out"; workspace mail design
/// M§11, M-C6). The team layer drops them with one warning; the repository-file filter drops them as it drops every
/// table outside its kept list.
pub const USER_ONLY: [&str; 3] = ["statusline", "update", "mail"];

/// The workspace tables only user config may set (workspaces design W§11, AU22, W-C5): a loadout starts programs, so
/// a team server must not set one. The team layer drops them with [`WORKSPACE_ONLY_IGNORED`]; the repository-file
/// filter drops them as it drops every table outside its kept list.
pub const WORKSPACE_ONLY: [&str; 2] = ["loadout", "workspace"];

/// The AU22 warning for a team layer that has a [`WORKSPACE_ONLY`] table. The launcher prints it after `zygo: `.
pub const WORKSPACE_ONLY_IGNORED: &str = "[loadout] and [workspace] are read from user config only; ignored";

/// `team` without the [`USER_ONLY`] and [`WORKSPACE_ONLY`] tables (`[workspace] auto_tmux` stays), and the warnings for what it dropped: first the one
/// that names the `USER_ONLY` tables, then [`WORKSPACE_ONLY_IGNORED`] one time.
fn drop_user_only(mut team: Table) -> (Table, Vec<String>) {
    let dropped: Vec<String> = USER_ONLY.iter().filter(|k| team.remove(**k).is_some()).map(|k| format!("[{k}]")).collect();
    let mut warnings = Vec::new();
    if !dropped.is_empty() {
        warnings.push(format!("config: {} in team config ignored; only user config may set them", dropped.join(", ")));
    }
    let mut ignored = false;
    for k in WORKSPACE_ONLY {
        let Some(v) = team.remove(k) else { continue };
        match v {
            Value::Table(mut t) if k == "workspace" && t.contains_key("auto_tmux") => {
                let kept = t.remove_entry("auto_tmux").expect("checked above");
                ignored |= !t.is_empty();
                team.insert(k.into(), Value::Table(Table::from_iter([kept])));
            }
            _ => ignored = true,
        }
    }
    if ignored {
        warnings.push(WORKSPACE_ONLY_IGNORED.into());
    }
    (team, warnings)
}

/// The team layer of a serve session, in its session directory (0600 on unix; no token). Written by the launcher; read
/// by the session's verbs and hooks (§14 note 2026-11-19).
pub const TEAM_FILE: &str = "team.toml";

/// `<dir>/team.toml`; `None` when it does not exist. No parser text in the error.
pub fn read_team(dir: &Path) -> anyhow::Result<Option<Table>> {
    match std::fs::read_to_string(dir.join(TEAM_FILE)) {
        Ok(s) => Ok(Some(s.parse().map_err(|_| anyhow::anyhow!("not valid TOML"))?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

#[derive(Debug, Clone)]
pub struct Merged {
    pub config: Config,
    pub repo_file: RepoFile,
    pub warnings: Vec<String>,
    /// Every leaf key (source-key form) the team layer sets.
    pub team_keys: BTreeSet<String>,
    /// The team layer was loaded (`LoadContext.team` was `Some`), whether or not it sets any key.
    pub team_loaded: bool,
    /// The user layer as parsed; on the server, its config file.
    pub user_table: Table,
    /// The team layer as served (empty outside serve mode): `build` holds its floors after every merge (§6.1 note 2026-11-20).
    pub(crate) team_table: Table,
    builtin_table: Table,
    table: Table,
    sources: BTreeMap<String, Layer>,
    /// The keys the approved workspace files added (R§8, R§10), source-key form, each with its file. Not a layer.
    definition: BTreeMap<String, String>,
    /// Repository profile names that a user profile or a team preset shadows (R§8).
    shadowed: Vec<String>,
    /// The ref of each built-in marketplace in the built-in layer, by name (D67).
    builtin_refs: BTreeMap<String, String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{layer} config {path}: {message}")]
    Parse { layer: &'static str, path: String, message: String },
    #[error("{layer} config {path}: {what}")]
    Duplicate { layer: &'static str, path: String, what: String },
    #[error("profile {}: {message}", zygo_core::esc(.name))]
    Profile { name: String, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("refused: `{key}` is set by the team config")]
    TeamSet { key: String },
    #[error("refused: guard {guard} cannot go below min_level {min}")]
    BelowFloor { guard: String, min: Level },
    #[error("refused: {plugin} is required by the team config")]
    Required { plugin: String },
    #[error("refused: secret redaction cannot be turned off in a session")]
    SecretsOff,
    #[error("refused: unknown {what} `{value}`")]
    Unknown { what: &'static str, value: String },
}

// ---- source keys ----

/// One segment of a source key: bare, or a TOML basic string.
pub fn seg(s: &str) -> String {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

pub(crate) fn join<S: AsRef<str>>(segs: &[S]) -> String {
    segs.iter().map(|s| seg(s.as_ref())).collect::<Vec<_>>().join(".")
}

/// Inverse of `join`.
pub fn split_key(key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = key.chars();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' if quoted => cur.extend(chars.next()),
            '.' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

fn text<'a>(t: &'a Table, k: &str) -> &'a str {
    t.get(k).and_then(Value::as_str).unwrap_or("")
}

/// The value at `path` in `t`, through tables only.
fn value_at<'a>(t: &'a Table, path: &[&str]) -> Option<&'a Value> {
    let (last, parents) = path.split_last()?;
    let mut t = t;
    for s in parents {
        t = t.get(*s)?.as_table()?;
    }
    t.get(*last)
}

/// The key of an element of a keyed array of tables at `path`, or `None` when the array is not keyed.
pub(crate) fn array_key<S: AsRef<str>>(path: &[S], elem: &Table) -> Option<String> {
    let p: Vec<&str> = path.iter().map(AsRef::as_ref).collect();
    Some(match p.as_slice() {
        ["model"] => text(elem, "id").into(),
        ["marketplace"] => text(elem, "name").into(),
        ["model", _, "route"] => text(elem, "provider").into(),
        ["schema_rule"] => format!("{}:{}", text(elem, "family"), text(elem, "code")),
        ["redaction", "pattern"] => text(elem, "id").into(),
        ["serve", "tokens"] => text(elem, "label").into(),
        _ => return None,
    })
}

// ---- merge ----

struct Rec<'a> {
    sources: &'a mut BTreeMap<String, Layer>,
    team_keys: &'a mut BTreeSet<String>,
    warnings: &'a mut Vec<String>,
}

impl Rec<'_> {
    fn source(&self, key: &str) -> Option<Layer> {
        self.sources.get(key).copied()
    }

    /// `path` was replaced by `layer` with `v`: record it, drop its descendants' sources.
    fn record(&mut self, path: &[String], layer: Layer, v: &Value) {
        let key = join(path);
        let prefix = format!("{key}.");
        self.sources.retain(|k, _| !k.starts_with(&prefix));
        self.sources.insert(key, layer);
        if layer == Layer::Team {
            let mut leaves = Vec::new();
            table_leaves(path.to_vec(), v, &mut leaves);
            self.team_keys.extend(leaves);
        }
    }
}

fn table_leaves(path: Vec<String>, v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Table(t) => {
            for (k, v) in t {
                let mut p = path.clone();
                p.push(k.clone());
                table_leaves(p, v, out);
            }
        }
        _ => out.push(join(&path)),
    }
}

fn merge(base: &mut Table, top: Table, layer: Layer, path: &[String], rec: &mut Rec) {
    for (k, v) in top {
        let mut p = path.to_vec();
        p.push(k.clone());
        if path.is_empty() && (k == "profile" || k == "provider") {
            // A profile replaces a lower one of the same name whole (§11.2); so does a provider entry (A§5.2).
            if let Value::Table(profiles) = v {
                let dst = base.entry(k.as_str()).or_insert_with(|| Value::Table(Table::new()));
                if !dst.is_table() {
                    *dst = Value::Table(Table::new());
                }
                for (name, mut pv) in profiles {
                    // A provider entry with no `kind` keeps the kind of the lower entry of that name.
                    let mut pp = p.clone();
                    pp.push(name.clone());
                    let mut inherited = None;
                    if k == "provider" {
                        let lower = dst.as_table().and_then(|t| t.get(&name)).and_then(Value::as_table).and_then(|t| t.get("kind")).cloned();
                        if let (Some(kind), Value::Table(t)) = (lower, &mut pv)
                            && !t.contains_key("kind")
                        {
                            // The inherited kind keeps the origin of the layer that set it.
                            let mut kp = pp.clone();
                            kp.push("kind".into());
                            inherited = Some((join(&kp), rec.source(&join(&kp)).or_else(|| rec.source(&join(&pp))).unwrap_or(Layer::Builtin)));
                            t.insert("kind".into(), kind);
                        }
                    }
                    let kind_was_team = inherited.as_ref().is_some_and(|(key, _)| rec.team_keys.contains(key));
                    rec.record(&pp, layer, &pv);
                    if let Some((key, origin)) = inherited {
                        rec.sources.insert(key.clone(), origin);
                        if !kind_was_team {
                            rec.team_keys.remove(&key);
                        }
                    }
                    dst.as_table_mut().unwrap().insert(name, pv);
                }
                continue;
            }
        }
        if path == ["limits"] && k == "subagent_max_turns" {
            // The lower non-zero value wins (§13.5).
            let old = base.get(&k).and_then(Value::as_integer).unwrap_or(0);
            let new = v.as_integer().unwrap_or(0);
            if old != 0 && (new == 0 || old <= new) {
                continue;
            }
        }
        match (v, base.get_mut(&k)) {
            (Value::Table(t), Some(Value::Table(b))) => merge(b, t, layer, &p, rec),
            (Value::Table(t), None) => {
                let mut b = Table::new();
                merge(&mut b, t, layer, &p, rec);
                base.insert(k, Value::Table(b));
            }
            // A keyed array always merges by key: an empty one adds and removes nothing.
            (Value::Array(a), b) if keyed(&p) && a.iter().all(Value::is_table) => {
                if !matches!(b, Some(Value::Array(_))) {
                    base.insert(k.clone(), Value::Array(Vec::new()));
                }
                let Some(Value::Array(dst)) = base.get_mut(&k) else { unreachable!() };
                for (i, e) in a.into_iter().enumerate() {
                    let Value::Table(e) = e else { continue };
                    merge_elem(dst, e, i, layer, &p, rec);
                }
            }
            (v, _) => {
                rec.record(&p, layer, &v);
                base.insert(k, v);
            }
        }
    }
}

/// D67: `r` and `pin` are both semver tags (a leading `v` allowed) and `r` is below `pin`.
pub fn ref_below(r: &str, pin: &str) -> bool {
    matches!((parse_semver_tag(r), parse_semver_tag(pin)), (Some(a), Some(b)) if a < b)
}

/// D12: parses a tag name (with an optional leading `v`) as a semantic version.
/// Non-semantic refs (branch names, hex commit ids) return `None`.
pub fn parse_semver_tag(r: &str) -> Option<semver::Version> {
    semver::Version::parse(r.strip_prefix('v').unwrap_or(r)).ok()
}

/// D12: whether `candidate` satisfies the inclusive minimum `min` within the same major version
/// (including major zero: `0.x` stays strictly below `1.0.0`, preserving prerelease ordering).
pub fn compatible_version(min: &semver::Version, candidate: &semver::Version) -> bool {
    candidate.major == min.major && candidate >= min
}

/// D12: whether `candidate_ref` is a semver tag compatible with the minimum semver tag `min_ref`.
pub fn compatible_ref(min_ref: &str, candidate_ref: &str) -> bool {
    matches!((parse_semver_tag(min_ref), parse_semver_tag(candidate_ref)), (Some(m), Some(c)) if compatible_version(&m, &c))
}

/// D12: the highest semver tag in `tags` compatible with minimum policy `min_ref` (same major,
/// inclusive minimum, ties broken by tag name). Returns `None` if `min_ref` is not semver or no tag is eligible.
pub fn highest_compatible_tag(tags: &[String], min_ref: &str) -> Option<String> {
    let min = parse_semver_tag(min_ref)?;
    tags.iter().filter_map(|t| Some((parse_semver_tag(t)?, t))).filter(|(v, _)| compatible_version(&min, v)).max().map(|(_, t)| t.clone())
}

/// D12: the highest semver tag in `tags` compatible with minimum policy `min_ref` and strictly above `above`.
pub fn highest_compatible_above(tags: &[String], min_ref: &str, above: &semver::Version) -> Option<String> {
    let min = parse_semver_tag(min_ref)?;
    tags.iter()
        .filter_map(|t| Some((parse_semver_tag(t)?, t)))
        .filter(|(v, _)| compatible_version(&min, v) && v > above)
        .max()
        .map(|(_, t)| t.clone())
}

/// D12: the highest semver tag in `tags` whose major version is strictly above the major of `min_ref`,
/// for diagnostics when a major upgrade requires an explicit validated policy change.
pub fn next_major_tag(tags: &[String], min_ref: &str) -> Option<String> {
    let min = parse_semver_tag(min_ref)?;
    tags.iter().filter_map(|t| Some((parse_semver_tag(t)?, t))).filter(|(v, _)| v.major > min.major).max().map(|(_, t)| t.clone())
}

fn keyed(path: &[String]) -> bool {
    array_key(path, &Table::new()).is_some()
}

/// One element (index `i` in its layer) of a keyed array: same key replaces it whole in place, a new key appends.
fn merge_elem(dst: &mut Vec<Value>, mut e: Table, i: usize, layer: Layer, path: &[String], rec: &mut Rec) {
    let key = array_key(path, &e).unwrap_or_default();
    let mut ep = path.to_vec();
    ep.push(key.clone());
    let pos = dst.iter().position(|o| o.as_table().and_then(|o| array_key(path, o)).as_deref() == Some(&key));
    let Some(at) = pos else {
        rec.record(&ep, layer, &Value::Table(e.clone()));
        dst.push(Value::Table(e));
        return;
    };
    let old = dst[at].as_table().cloned().unwrap_or_default();
    let mut kept_team = Vec::new();
    if path == ["marketplace"] && matches!(layer, Layer::User | Layer::Team) {
        let who = if layer == Layer::User { "user" } else { "team" };
        match rec.source(&join(&ep)) {
            Some(Layer::Builtin) => {
                // A user or team entry cannot move the built-in marketplace to another source (§15.1) or pin (below).
                if e.get("source").is_some_and(|s| s.as_str() != Some(text(&old, "source"))) {
                    rec.warnings.push(format!("config: {who} marketplace[{i}]: a {who} entry cannot change the built-in source; ignored"));
                    return;
                }
                // The rule of 2026-12-27: the built-in pin applies. A user or team ref or commit that differs from it is
                // ignored (D67 (PH-C1): an old pin too). An empty ref is not a move: it turns the marketplace off.
                let pin = text(&old, "ref");
                let r = e.get("ref").and_then(Value::as_str);
                let other = if pin.is_empty() {
                    None
                } else if let Some(r) = r.filter(|r| !r.is_empty() && *r != pin) {
                    let is = if ref_below(r, pin) { "is below" } else { "is not" };
                    Some(format!("ref {} {is}", zygo_core::esc(r)))
                } else {
                    let commit = e.get("commit").and_then(Value::as_str);
                    let built = old.get("commit").and_then(Value::as_str);
                    commit.filter(|c| Some(*c) != built).map(|c| format!("commit {} is not", zygo_core::esc(c)))
                };
                if let Some(other) = other {
                    let name = text(&old, "name");
                    rec.warnings.push(format!(
                        "config: {who} marketplace[{i}]: {name} {other} the built-in pin {pin}; the built-in pin applies; delete this entry"
                    ));
                    return;
                }
                // A ref that is not the pin (an empty one) does not keep the built-in commit (§15.1).
                let clear = e.get("ref").is_some_and(|r| r.as_str() != Some(pin)) && !e.contains_key("commit");
                let t = dst[at].as_table_mut().unwrap();
                for f in ["ref", "commit"] {
                    if let Some(v) = e.remove(f) {
                        let mut fp = ep.clone();
                        fp.push(f.into());
                        rec.record(&fp, layer, &v);
                        t.insert(f.into(), v);
                    }
                }
                if clear {
                    t.remove("commit");
                }
                return;
            }
            Some(Layer::Team) if layer == Layer::User => {
                for f in ["required", "approvals"] {
                    match old.get(f) {
                        Some(v) => {
                            e.insert(f.into(), v.clone());
                            kept_team.push(f);
                        }
                        None => {
                            e.remove(f);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // A model's routes merge by (model, provider) (A§5.2): a route of a lower layer that this layer does not name stays,
    // with its own source.
    let mut kept_routes = Vec::new();
    let mut merged_routes = None;
    if path == ["model"] {
        let rp = [ep.as_slice(), &["route".to_string()]].concat();
        let mut routes: Vec<Value> = match old.get("route") {
            Some(Value::Array(a)) => a.clone(),
            _ => Vec::new(),
        };
        let new_routes = match e.get("route") {
            Some(Value::Array(a)) if a.iter().all(Value::is_table) => Some(a.clone()),
            None => Some(Vec::new()),
            // Not an array of tables: the typed build refuses it.
            Some(_) => None,
        };
        if let Some(new_routes) = new_routes {
            let named: BTreeSet<String> = new_routes.iter().filter_map(|r| r.as_table().and_then(|r| array_key(&rp, r))).collect();
            for r in &routes {
                let Some(key) = r.as_table().and_then(|r| array_key(&rp, r)) else { continue };
                if named.contains(&key) {
                    continue;
                }
                let segs = [rp.as_slice(), &[key]].concat();
                let prefix = join(&segs);
                let below = format!("{prefix}.");
                // The route's own source, else its nearest recorded ancestor's, before this layer records the model.
                if let Some(l) = (1..=segs.len()).rev().find_map(|n| rec.source(&join(&segs[..n]))) {
                    kept_routes.push((prefix.clone(), l));
                }
                kept_routes.extend(rec.sources.iter().filter(|(k, _)| **k == prefix || k.starts_with(&below)).map(|(k, l)| (k.clone(), *l)));
            }
            for r in new_routes {
                let Value::Table(r) = r else { continue };
                let key = array_key(&rp, &r);
                match routes.iter().position(|o| o.as_table().and_then(|o| array_key(&rp, o)) == key) {
                    Some(i) => routes[i] = Value::Table(r),
                    None => routes.push(Value::Table(r)),
                }
            }
            if !routes.is_empty() {
                merged_routes = Some(routes);
            }
        }
    }
    // Recorded before the lower routes join it: this layer sets only what it names.
    rec.record(&ep, layer, &Value::Table(e.clone()));
    for f in kept_team {
        rec.sources.insert(join(&[ep.as_slice(), &[f.to_string()]].concat()), Layer::Team);
    }
    rec.sources.extend(kept_routes);
    if let Some(routes) = merged_routes {
        e.insert("route".into(), Value::Array(routes));
    }
    dst[at] = Value::Table(e);
}

// ---- load ----

fn check_duplicates(t: &Table, layer: &'static str, path: &str) -> Result<(), ConfigError> {
    dup_walk(&mut Vec::new(), "", t).map_err(|what| ConfigError::Duplicate { layer, path: path.into(), what: zygo_core::esc(&what) })
}

/// The first two elements of one keyed array, at any depth, that have the same key (a provider within a model
/// included), named by index: the key is a value from the file (C3).
fn dup_walk(path: &mut Vec<String>, shown: &str, t: &Table) -> Result<(), String> {
    for (k, v) in t {
        path.push(k.clone());
        let here = if shown.is_empty() { seg(k) } else { format!("{shown}.{}", seg(k)) };
        match v {
            Value::Table(sub) => dup_walk(path, &here, sub)?,
            Value::Array(a) if keyed(path) => {
                let mut seen = BTreeMap::new();
                for (i, e) in a.iter().enumerate() {
                    let Some(e) = e.as_table() else { continue };
                    let key = array_key(path, e).unwrap_or_default();
                    if let Some(first) = seen.insert(key.clone(), i) {
                        return Err(format!("{here}[{first}] and {here}[{i}] have the same {}", key_noun(path)));
                    }
                    path.push(key);
                    dup_walk(path, &format!("{here}[{i}]"), e)?;
                    path.pop();
                }
            }
            _ => {}
        }
        path.pop();
    }
    Ok(())
}

/// The field or fields `array_key` reads for the keyed array at `path`.
fn key_noun(path: &[String]) -> &'static str {
    let p: Vec<&str> = path.iter().map(String::as_str).collect();
    match p.as_slice() {
        ["marketplace"] => "name",
        ["model", _, "route"] => "provider",
        ["schema_rule"] => "family and code",
        ["serve", "tokens"] => "label",
        _ => "id",
    }
}

fn parse_layer(t: &Table, layer: &'static str, path: &str, text: Option<&str>) -> Result<(), ConfigError> {
    check_duplicates(t, layer, path)?;
    crate::typed::from_value::<Config>(Value::Table(t.clone())).map(drop).map_err(|e| ConfigError::Parse {
        layer,
        path: path.into(),
        message: e.describe(text),
    })
}

/// The built-in layer (layer 1), from `builtin::defaults`.
fn builtin_layer() -> Table {
    Table::try_from(crate::builtin::defaults()).expect("built-in config serializes to TOML")
}

/// Layers 1–4.
pub fn load(ctx: &LoadContext) -> Result<Merged, ConfigError> {
    load_with_builtin(ctx, builtin_layer())
}

#[doc(hidden)]
pub fn load_with_builtin(ctx: &LoadContext, builtin: Table) -> Result<Merged, ConfigError> {
    load_with_repo_reader(ctx, builtin, read_default_branch)
}

// Profiles replace whole lower profiles, but an invalid handoff must fall through independently.
fn inherit_bad_profile_handoffs(base: &Table, top: &mut Table, layer: &str, faults: &[String]) {
    let Some(profiles) = top.get_mut("profile").and_then(Value::as_table_mut) else { return };
    for (name, profile) in profiles {
        let prefix = format!("{layer}.profile.{name}.handoff: ");
        if !faults.iter().any(|fault| fault.starts_with(&prefix)) {
            continue;
        }
        let lower = base.get("profile").and_then(|v| v.get(name)).and_then(|v| v.get(zygo_core::handoff::KEY)).cloned();
        if let (Some(profile), Some(value)) = (profile.as_table_mut(), lower) {
            profile.insert(zygo_core::handoff::KEY.into(), value);
        }
    }
}

/// [`load_with_builtin`] with `read` in place of the `.zygo.toml` read from the default branch. A test seam only.
#[doc(hidden)]
pub fn load_with_repo_reader(ctx: &LoadContext, mut builtin: Table, read: impl FnOnce(&Path) -> RepoFile) -> Result<Merged, ConfigError> {
    let serve = ctx.team.is_some();
    let user_path = ctx.paths.config_file.display().to_string();
    let user_text: Option<String> = match std::fs::read_to_string(&ctx.paths.config_file) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(source) => return Err(ConfigError::Io { path: ctx.paths.config_file.clone(), source }),
    };
    let mut user = match &user_text {
        Some(s) => s.parse::<Table>().map_err(|e| ConfigError::Parse {
            layer: "user",
            path: user_path.clone(),
            message: crate::repo_file::syntax_error(s, e.message(), e.span()),
        })?,
        None => Table::new(),
    };
    // The team layer never carries a user-only table: dropped before the layer is parsed, so its value is not read.
    let (mut team, mut team_dropped) = match ctx.team.clone().map(drop_user_only) {
        Some((t, w)) => (Some(t), w),
        None => (None, Vec::new()),
    };
    let mut handoff_faults = crate::handoff::sanitize(&mut builtin, "builtin");
    if let Some(team) = &mut team {
        handoff_faults.extend(crate::handoff::sanitize(team, "team"));
    }
    handoff_faults.extend(crate::handoff::sanitize(&mut user, "user"));
    team_dropped.extend(handoff_faults.iter().cloned());
    parse_layer(&builtin, "builtin", "(built-in)", None)?;
    if let Some(team) = &team {
        parse_layer(team, "team", "(team)", None)?;
    }
    parse_layer(&user, "user", &user_path, user_text.as_deref())?;
    // Each layer's pattern ids in file order: a pattern error names the pattern by its index in its own layer.
    let pattern_ids = |t: &Table| -> Vec<String> {
        let list = t.get("redaction").and_then(|r| r.get("pattern")).and_then(Value::as_array);
        list.into_iter().flatten().map(|e| e.get("id").and_then(Value::as_str).unwrap_or_default().to_string()).collect()
    };
    let layer_ids = [
        (Layer::Builtin, pattern_ids(&builtin)),
        (Layer::Team, team.as_ref().map(pattern_ids).unwrap_or_default()),
        (Layer::User, pattern_ids(&user)),
    ];

    let mut m = Merged {
        config: Config::default(),
        repo_file: RepoFile::Absent,
        warnings: team_dropped,
        team_keys: BTreeSet::new(),
        team_loaded: serve,
        user_table: user.clone(),
        team_table: team.clone().unwrap_or_default(),
        builtin_table: builtin.clone(),
        table: Table::new(),
        sources: BTreeMap::new(),
        definition: BTreeMap::new(),
        shadowed: Vec::new(),
        builtin_refs: builtin
            .get("marketplace")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| Some((e.get("name")?.as_str()?.to_string(), e.get("ref")?.as_str()?.to_string())))
            .collect(),
    };
    if serve {
        // The server's catalog is authoritative (§6.1).
        builtin.remove("model");
        if user.remove("model").is_some() {
            m.warnings.push(MODEL_IGNORED.into());
        }
    }
    m.merge(builtin, Layer::Builtin);
    if let Some(mut team) = team {
        inherit_bad_profile_handoffs(&m.table, &mut team, "team", &handoff_faults);
        m.merge(team, Layer::Team);
    }
    inherit_bad_profile_handoffs(&m.table, &mut user, "user", &handoff_faults);
    m.merge(user, Layer::User);

    if let Some(repo) = &ctx.repo {
        m.repo_file = read(repo);
        match &m.repo_file {
            RepoFile::Absent | RepoFile::Unread { .. } => {}
            RepoFile::Invalid { why, .. } => m.warnings.push(format!(".zygo.toml: invalid ({why}); ignored")),
            RepoFile::Found { table, ignored, .. } => {
                if !ignored.is_empty() {
                    let names: Vec<String> = ignored.iter().map(|n| format!("[{}]", zygo_core::esc(n))).collect();
                    m.warnings.push(format!(
                        ".zygo.toml: {} ignored; the repository file may set only [guards], [navigation], [limits], [work], [plugin], [plugins] selection and [statusline] program",
                        names.join(", ")
                    ));
                }
                let mut t = table.clone();
                let faults = crate::handoff::sanitize(&mut t, "repository");
                m.warnings.extend(faults.iter().cloned());
                handoff_faults.extend(faults);
                t.remove("version");
                if let Some(g) = t.get_mut("guards").and_then(Value::as_table_mut)
                    && g.remove("min_level").is_some()
                {
                    m.warnings.push(".zygo.toml: guards.min_level ignored; only user or team config may set it".into());
                }
                if let Some(l) = t.get_mut("limits").and_then(Value::as_table_mut)
                    && l.remove("max_members").is_some()
                {
                    m.warnings.push(".zygo.toml: limits.max_members ignored; only user or team config may set it".into());
                }
                m.merge(t, Layer::Repository);
            }
        }
    }
    m.config = m.build().map_err(|e| ConfigError::Parse { layer: "merged", path: "(merged)".into(), message: e.describe(None) })?;
    m.config.handoff_faults = handoff_faults;
    // Every pattern compiles, or the config is refused (§16.1).
    for (i, p) in m.config.redaction.pattern.iter().enumerate() {
        if let Err(e) = regex::Regex::new(&p.pattern) {
            let key = join(&["redaction", "pattern", p.id.as_str()]);
            let layer = m.source_of(&key);
            let path = match layer {
                Layer::Builtin => "(built-in)".into(),
                Layer::Team => "(team)".into(),
                Layer::User => user_path,
                _ => "(merged)".into(),
            };
            let at = layer_ids.iter().find(|(l, _)| *l == layer).and_then(|(_, ids)| ids.iter().position(|x| *x == p.id)).unwrap_or(i);
            let message = format!("redaction.pattern[{at}].pattern: does not compile: {}", crate::check::regex_error(&p.pattern, &e));
            return Err(ConfigError::Parse { layer: layer.name(), path, message });
        }
    }
    Ok(m)
}

impl Merged {
    /// Original local `(layer, table)` pairs for scoped role effort resolution and checking (team, then user).
    /// Repository tables are excluded: `.zygo.toml` cannot select role effort (D17).
    pub fn role_effort_layers(&self) -> [(Layer, &Table); 2] {
        [(Layer::Team, &self.team_table), (Layer::User, &self.user_table)]
    }

    /// Source tables in ascending precedence, before values are merged.
    pub fn output_style_layers(&self) -> Vec<(Layer, &Table)> {
        let mut tables = vec![(Layer::Builtin, &self.builtin_table), (Layer::Team, &self.team_table), (Layer::User, &self.user_table)];
        if let RepoFile::Found { table, .. } = &self.repo_file {
            tables.push((Layer::Repository, table));
        }
        tables
    }

    /// Plugin selections in ascending layer order, before generic merging replaces arrays.
    /// Each field is read independently so a malformed sibling field cannot drop valid entries in the same table.
    pub fn plugin_selection_layers(&self) -> Vec<(Layer, PluginsConfig)> {
        let string_list = |v: Option<&Value>| -> Vec<String> {
            v.and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default()
        };
        let mut tables = vec![(Layer::Builtin, &self.builtin_table), (Layer::Team, &self.team_table), (Layer::User, &self.user_table)];
        if let RepoFile::Found { table, .. } = &self.repo_file {
            tables.push((Layer::Repository, table));
        }
        tables
            .into_iter()
            .filter_map(|(layer, table)| {
                let t = table.get("plugins").and_then(Value::as_table)?;
                Some((
                    layer,
                    PluginsConfig {
                        enable: string_list(t.get("enable")),
                        disable: string_list(t.get("disable")),
                        output_style: t.get("output_style").cloned(),
                        work_size: t.get("work_size").cloned(),
                        misplaced_plugins_exact: t.get("plugins_exact").cloned().and_then(|v| v.try_into().ok()),
                    },
                ))
            })
            .collect()
    }

    /// The `[statusline] program` value of the user layer and of the repository file, each as set (SL§6.6); the merged
    /// config holds the repository value over the user value, so the launcher reads the layers here to skip a bad one.
    /// The team layer has none: `[statusline]` is user-only (`USER_ONLY`), dropped from team config before the merge.
    pub fn program_layers(&self) -> (Option<toml::Value>, Option<toml::Value>) {
        let program = |t: &Table| value_at(t, &["statusline", "program"]).cloned();
        let repo = match &self.repo_file {
            RepoFile::Found { table, .. } => program(table),
            _ => None,
        };
        (program(&self.user_table), repo)
    }

    /// The ref of the built-in marketplace `name` in the built-in layer; `None` when `name` is not built in (D67).
    pub fn builtin_ref(&self, name: &str) -> Option<&str> {
        self.builtin_refs.get(name).map(String::as_str)
    }

    fn merge(&mut self, top: Table, layer: Layer) {
        let mut rec = Rec { sources: &mut self.sources, team_keys: &mut self.team_keys, warnings: &mut self.warnings };
        merge(&mut self.table, top, layer, &[], &mut rec);
    }

    /// The team floors (§6.1 note 2026-11-20): `guards.min_level` not below the team's, `features.redaction.secrets`
    /// on when the team sets it on, and each team marketplace's `required` list kept. A floored value has the source `team`.
    fn hold_team_floors(&mut self) {
        let level = |v: Option<&Value>| v.and_then(Value::as_str).and_then(|s| s.parse::<Level>().ok());
        // A `guards` that is not a table is left for the typed build to refuse.
        let guards_table = self.table.get("guards").is_none_or(Value::is_table);
        if guards_table && let Some(min) = level(value_at(&self.team_table, &["guards", "min_level"])) {
            // A present value that is not a level is left for the typed build to refuse.
            let lower = match value_at(&self.table, &["guards", "min_level"]) {
                None => Level::default() < min,
                Some(v) => level(Some(v)).is_some_and(|l| l < min),
            };
            if lower {
                self.set("guards.min_level", Value::String(min.name().into()), Layer::Team);
            }
        }
        let secrets = ["features", "redaction", "secrets"];
        if value_at(&self.team_table, &secrets).and_then(Value::as_bool) == Some(true)
            && value_at(&self.table, &secrets).and_then(Value::as_bool) == Some(false)
        {
            self.set("features.redaction.secrets", Value::Boolean(true), Layer::Team);
        }
        let learn_capture = ["learn", "capture"];
        if value_at(&self.team_table, &learn_capture).and_then(Value::as_bool) == Some(false)
            && value_at(&self.table, &learn_capture).and_then(Value::as_bool) == Some(true)
        {
            self.set("learn.capture", Value::Boolean(false), Layer::Team);
        }
        // Each team marketplace: every entry of its name keeps the team's `required` and `approvals`, as `merge_elem`
        // does for the user layer; an entry that is gone is added back when the team `required` list is not empty.
        let team: Vec<Table> = value_at(&self.team_table, &["marketplace"])
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_table)
            .cloned()
            .collect();
        // A field whose value is not its type is left for the typed build to refuse.
        let typed = |f: &str, v: &Value| match f {
            "required" => v.clone().try_into::<Vec<String>>().is_ok(),
            _ => v.clone().try_into::<Vec<Approval>>().is_ok(),
        };
        for e in team {
            let name = text(&e, "name").to_string();
            // Not an array: the typed build refuses it, and the caller keeps its input.
            let Some(Value::Array(dst)) = self.table.get_mut("marketplace") else { return };
            let at: Vec<usize> = (0..dst.len()).filter(|&i| dst[i].as_table().is_some_and(|o| text(o, "name") == name)).collect();
            if at.is_empty() {
                if e.get("required").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
                    dst.push(Value::Table(e));
                    self.sources.insert(join(&["marketplace", name.as_str()]), Layer::Team);
                }
                continue;
            }
            let mut kept = BTreeSet::new();
            for i in at {
                let o = dst[i].as_table_mut().expect("found as a table");
                for f in ["required", "approvals"] {
                    if o.get(f).is_some_and(|v| !typed(f, v)) {
                        continue;
                    }
                    match e.get(f) {
                        Some(v) => {
                            o.insert(f.into(), v.clone());
                            kept.insert(f);
                        }
                        None => {
                            o.remove(f);
                        }
                    }
                }
            }
            for f in kept {
                self.sources.insert(join(&["marketplace", name.as_str(), f]), Layer::Team);
            }
        }
    }

    /// Each guard below `guards.min_level` is raised to it (§13.5).
    fn raise_to_floor(&mut self) {
        let level = |v: Option<&Value>| v.and_then(Value::as_str).and_then(|s| s.parse::<Level>().ok());
        let guards = self.table.get("guards").and_then(Value::as_table);
        let min = level(guards.and_then(|g| g.get("min_level"))).unwrap_or_default();
        let defaults = GuardsConfig::default();
        let low: Vec<&str> =
            GUARDS.into_iter().filter(|g| level(guards.and_then(|t| t.get(*g))).or(defaults.get(g)).unwrap_or_default() < min).collect();
        if low.is_empty() {
            return;
        }
        let src = self.source_of("guards.min_level");
        let t = self.table.entry("guards").or_insert_with(|| Value::Table(Table::new()));
        let t = t.as_table_mut().expect("guards is a table: the layer parsed");
        for g in low {
            t.insert(g.into(), Value::String(min.name().into()));
            self.sources.insert(format!("guards.{g}"), src);
        }
    }

    /// Every merged result passes here: the team floors, then each guard raised to `guards.min_level` (§13.5), then the typed config.
    fn build(&mut self) -> Result<Config, crate::typed::TypeError> {
        self.hold_team_floors();
        self.raise_to_floor();
        let mut c: Config = crate::typed::from_value(Value::Table(self.table.clone()))?;
        c.join_routes();
        for m in &mut c.catalog.0 {
            m.from_team = self.sources.get(&join(&["model", m.id.as_str()])) == Some(&Layer::Team);
        }
        Ok(c)
    }

    /// Sets the dotted source key `key` to `v` with source `layer`.
    fn set(&mut self, key: &str, v: Value, layer: Layer) {
        let segs = split_key(key);
        let (last, parents) = segs.split_last().expect("split_key gives at least one segment");
        let mut t = &mut self.table;
        for s in parents {
            let e = t.entry(s.clone()).or_insert_with(|| Value::Table(Table::new()));
            if !e.is_table() {
                *e = Value::Table(Table::new());
            }
            t = e.as_table_mut().unwrap();
        }
        t.insert(last.clone(), v.clone());
        let mut rec = Rec { sources: &mut self.sources, team_keys: &mut self.team_keys, warnings: &mut self.warnings };
        rec.record(&segs, layer, &v);
    }

    /// The layer that set `key` (source-key form): exact, else the nearest recorded ancestor, else `Builtin`.
    /// R§8 "Not a layer": for a key the workspace files added, this falls back to the base layer (the ancestor's, or
    /// `Builtin`); check [`Merged::definition_file_of`] first.
    pub fn source_of(&self, key: &str) -> Layer {
        let segs = split_key(key);
        (1..=segs.len()).rev().find_map(|n| self.sources.get(&join(&segs[..n])).copied()).unwrap_or(Layer::Builtin)
    }

    /// Layer 5: the profile's `features` table (§11.1, §15.4).
    pub fn apply_profile(&self, name: &str) -> Result<Merged, ConfigError> {
        let err = |message: String| ConfigError::Profile { name: name.into(), message };
        let p = self.config.profile.get(name).ok_or_else(|| err("not found".into()))?;
        let mut out = self.clone();
        if let Some(f) = &p.features {
            if f.get("redaction").and_then(Value::as_table).is_some_and(|r| r.contains_key("secrets")) {
                return Err(err("features: redaction.secrets cannot be set by a profile".into()));
            }
            let mut top = Table::new();
            top.insert("features".into(), Value::Table(f.clone()));
            out.merge(top, Layer::Profile);
            out.config = out.build().map_err(|e| err(e.describe(None)))?;
        }
        Ok(out)
    }

    /// R§8 "Not a layer": adds the approved repository profiles and the `repository` loadout after the merge, with the
    /// source `workspace-files`. Replaces an earlier definition: its keys, and any later key under them, go first.
    /// Trusts `def`: pass only the `def` of `Use::Approved` or `PinnedUse::Approved`.
    pub fn with_definition(&self, def: &Definition) -> Merged {
        let mut out = self.clone();
        if !out.definition.is_empty() {
            for key in std::mem::take(&mut out.definition).into_keys() {
                let segs = split_key(&key);
                let (last, parents) = segs.split_last().expect("split_key gives at least one segment");
                let parent = parents.iter().try_fold(&mut out.table, |t, s| t.get_mut(s).and_then(Value::as_table_mut));
                if let Some(t) = parent {
                    t.remove(last);
                }
                let prefix = format!("{key}.");
                out.sources.retain(|k, _| *k != key && !k.starts_with(&prefix));
            }
            out.config = out.build().expect("without the definition keys the table built before");
        }
        out.shadowed.clear();
        let applied = repo_def::apply_to_config(&mut out.config, def);
        let mut added: Vec<(&str, String, Value, String)> = Vec::new();
        for name in &applied.profiles {
            let v = Value::try_from(&out.config.profile[name]).expect("ProfileConfig serializes to TOML");
            added.push(("profile", name.clone(), v, format!(".zygo/profiles/{name}.toml")));
        }
        if applied.loadout {
            let v = Value::try_from(&out.config.loadout[repo_def::REPOSITORY_LOADOUT]).expect("Loadout serializes to TOML");
            added.push(("loadout", repo_def::REPOSITORY_LOADOUT.into(), v, ".zygo/workspace.toml".into()));
        }
        for (parent, name, v, file) in added {
            // Into `table` so a later `build` keeps them; not through `set`, so no `Layer` is recorded.
            let t = out.table.entry(parent).or_insert_with(|| Value::Table(Table::new()));
            t.as_table_mut().expect("a parsed layer's profile and loadout are tables").insert(name.clone(), v);
            out.definition.insert(join(&[parent, name.as_str()]), file);
        }
        if let Some(repo_filters) = &def.filters
            && !repo_filters.is_empty()
        {
            let plugin_tbl =
                out.table.entry("plugin").or_insert_with(|| Value::Table(Table::new())).as_table_mut().expect("a parsed layer's plugin is a table");
            let shaping_tbl = plugin_tbl
                .entry(crate::filters_file::SHAPING_PLUGIN)
                .or_insert_with(|| Value::Table(Table::new()))
                .as_table_mut()
                .expect("plugin.zygo-shaping is a table");
            if repo_filters.contains_key("schema_version") {
                shaping_tbl.insert("schema_version".into(), Value::Integer(1));
                let k = join(&["plugin", crate::filters_file::SHAPING_PLUGIN, "schema_version"]);
                out.sources.remove(&k);
                out.definition.insert(k, ".zygo/filters.toml".into());
            }
            if let Some(filters) = repo_filters.get("filters").and_then(Value::as_table) {
                let dest = shaping_tbl
                    .entry("filters")
                    .or_insert_with(|| Value::Table(Table::new()))
                    .as_table_mut()
                    .expect("plugin.zygo-shaping.filters is a table");
                for (name, val) in filters {
                    dest.insert(name.clone(), val.clone());
                    let k = join(&["plugin", crate::filters_file::SHAPING_PLUGIN, "filters", name]);
                    let prefix = format!("{k}.");
                    out.sources.retain(|sk, _| *sk != k && !sk.starts_with(&prefix));
                    out.definition.insert(k, ".zygo/filters.toml".into());
                }
            }
        }
        out.shadowed = applied.shadowed_profiles;
        out
    }

    /// The workspace file that added `key` (source-key form): exact, else the nearest recorded ancestor, else `None`.
    /// `None` too when a later layer set `key` or an ancestor nearer than the recorded one (a flag under a repository profile).
    pub fn definition_file_of(&self, key: &str) -> Option<&str> {
        let segs = split_key(key);
        let (n, file) = (1..=segs.len()).rev().find_map(|n| self.definition.get(&join(&segs[..n])).map(|f| (n, f.as_str())))?;
        if (n + 1..=segs.len()).any(|m| self.sources.contains_key(&join(&segs[..m]))) {
            None
        } else {
            Some(file)
        }
    }

    /// Repository profile names that a user profile or a team preset shadows (R§8).
    pub fn shadowed_profiles(&self) -> &[String] {
        &self.shadowed
    }

    /// Layer 6: one launch flag; a value the schema refuses leaves the input unchanged with a warning.
    /// The §6.1 exceptions hold: guards stay at or above `guards.min_level`; the turn cap is the lower non-zero.
    pub fn apply_flag(&self, key: &str, value: Value) -> Merged {
        if key == "limits.subagent_max_turns"
            && let Some(new) = value.as_integer()
        {
            let old = i64::from(self.config.limits.subagent_max_turns);
            if old != 0 && (new == 0 || old <= new) {
                return self.clone();
            }
        }
        let mut out = self.clone();
        out.set(key, value, Layer::Flags);
        match out.build() {
            Ok(c) => {
                out.config = c;
                out
            }
            Err(e) => {
                let mut same = self.clone();
                same.warnings.push(format!("flag {key}: {}; ignored", e.describe(None)));
                same
            }
        }
    }

    /// Marks keys explicitly configured in the server's loaded config (`Layer::User` / `Layer::Team`) as team-locked
    /// so authenticated `zygo serve` clients cannot override server-enforced policy (such as `features.redaction.content`
    /// or `guards.*`) via session settings overrides.
    pub fn lock_served_policy(&mut self) {
        let keys: Vec<String> = self.sources.iter().filter(|(_, l)| matches!(l, Layer::User | Layer::Team)).map(|(k, _)| k.clone()).collect();
        self.team_keys.extend(keys);
    }

    /// Layer 7 (§6.1 A2): session overrides within their limits.
    pub fn with_overrides(&self, o: &Overrides) -> Result<Merged, Refusal> {
        let mut sets: Vec<(String, Value)> = Vec::new();
        let toggles = [
            ("features.results", o.results.map(Value::Boolean)),
            ("results.trim_threshold_bytes", o.results_threshold.map(|n| Value::Integer(n.min(i64::MAX as u64) as i64))),
            ("features.redaction.content", o.redaction_content.map(Value::Boolean)),
            ("features.work_units", o.work_units.map(Value::Boolean)),
        ];
        for (key, v) in toggles {
            if let Some(v) = v {
                self.refuse_team(key)?;
                sets.push((key.into(), v));
            }
        }
        if let Some(capture) = o.learn_capture {
            if capture && is_learn_capture_team_locked(self) {
                return Err(Refusal::TeamSet { key: "learn.capture".into() });
            }
            sets.push(("learn.capture".into(), Value::Boolean(capture)));
        }
        for (g, l) in &o.guards {
            let key = format!("guards.{g}");
            self.refuse_team(&key)?;
            if !GUARDS.contains(&g.as_str()) {
                return Err(Refusal::Unknown { what: "guard", value: g.clone() });
            }
            let level: Level = l.parse().map_err(|_| Refusal::Unknown { what: "level", value: l.clone() })?;
            let min = self.config.guards.min_level;
            if level < min {
                return Err(Refusal::BelowFloor { guard: g.clone(), min });
            }
            sets.push((key, Value::String(level.name().into())));
        }
        let mut out = self.clone();
        for (k, v) in sets {
            out.set(&k, v, Layer::Session);
        }
        out.config = out.build().expect("override values are typed by the schema");
        Ok(out)
    }

    fn refuse_team(&self, key: &str) -> Result<(), Refusal> {
        if self.team_keys.contains(key) {
            Err(Refusal::TeamSet { key: key.into() })
        } else {
            Ok(())
        }
    }

    /// One line per leaf, sorted by source key: `<key> = <value>  # <layer>`, or `# workspace-files <file>` for a key the
    /// workspace files added; `Some(layer)` keeps that layer only, never those keys.
    pub fn show(&self, layer: Option<Layer>, is_set: &dyn Fn(&KeyRef) -> bool) -> String {
        self.show_lines(&|file, src| layer.is_none_or(|l| file.is_none() && l == src), is_set)
    }

    /// `zygo config show --layer workspace-files` (R§10).
    pub fn show_workspace_files(&self) -> String {
        self.show_lines(&|file, _| file.is_some(), &|_| false)
    }

    fn show_lines(&self, keep: &dyn Fn(Option<&str>, Layer) -> bool, is_set: &dyn Fn(&KeyRef) -> bool) -> String {
        let table = Table::try_from(&self.config).expect("Config serializes to TOML");
        let mut leaves = Vec::new();
        show_leaves(Vec::new(), Value::Table(table), &mut leaves);
        let mut lines: Vec<(String, String)> = leaves
            .into_iter()
            .filter_map(|(segs, v)| {
                let key = join(&segs);
                let src = self.source_of(&key);
                let file = self.definition_file_of(&key);
                if !keep(file, src) {
                    return None;
                }
                let is_key = matches!(segs.iter().map(String::as_str).collect::<Vec<_>>().as_slice(), ["provider", _, "key"] | ["server", "token"]);
                let is_source = matches!(segs.iter().map(String::as_str).collect::<Vec<_>>().as_slice(), ["marketplace", _, "source"]);
                let shown = match (is_key, v.as_str().and_then(|s| s.parse::<KeyRef>().ok())) {
                    (true, Some(r)) => format!("\"{r}\" {}", if is_set(&r) { "<set>" } else { "<unset>" }),
                    _ => match v.as_str() {
                        // C3: a marketplace source prints without its URL userinfo.
                        Some(s) if is_source => Value::String(crate::display::display_source(s)).to_string(),
                        _ => v.to_string(),
                    },
                };
                let label = match file {
                    Some(f) => format!("workspace-files {}", zygo_core::esc(f)),
                    None => src.to_string(),
                };
                Some((key.clone(), format!("{} = {}  # {label}\n", zygo_core::esc(&key), zygo_core::esc(&shown))))
            })
            .collect();
        lines.sort();
        lines.into_iter().map(|(_, l)| l).collect()
    }
}

fn show_leaves(path: Vec<String>, v: Value, out: &mut Vec<(Vec<String>, Value)>) {
    match v {
        Value::Table(t) => {
            for (k, v) in t {
                let mut p = path.clone();
                p.push(k);
                show_leaves(p, v, out);
            }
        }
        Value::Array(a) if !a.is_empty() && a.iter().all(Value::is_table) && keyed(&path) => {
            for e in a {
                let Value::Table(e) = e else { continue };
                let mut p = path.clone();
                p.push(array_key(&path, &e).unwrap_or_default());
                show_leaves(p, Value::Table(e), out);
            }
        }
        v => out.push((path, v)),
    }
}

fn transport_value(value: &Value) -> Option<zygo_core::Transport> {
    value.as_str()?.parse().ok()
}

/// Parse a pane's transport without preventing fallback on invalid input.
pub fn parse_pane_transport(pane: &crate::schema::LoadoutPane) -> (Option<zygo_core::Transport>, Option<String>) {
    match pane.transport.as_ref() {
        None => (None, None),
        Some(v) => match transport_value(v) {
            Some(t) => (Some(t), None),
            None => (None, Some("zygo: loadout pane transport ignored: must be proxy or local-only".into())),
        },
    }
}

/// Resolve transport from local team and user tables, never repository data.
pub fn resolve_transport(
    merged: &Merged,
    client_default: zygo_core::Transport,
    profile: Option<&str>,
    pane: Option<zygo_core::Transport>,
    flag: Option<zygo_core::Transport>,
    session: Option<zygo_core::Transport>,
) -> (zygo_core::Transport, Vec<String>) {
    resolve_transport_layers(merged, client_default, profile, pane, flag, session, true)
}

/// Resolve transport for a specific client from local team and user tables, never repository data.
///
/// For `agy` (AP§6.2), `[user]` and team `transport` are not read, `[profile.<name>]` `transport`
/// is read only when `explicit_profile` is set, and the built-in default is `proxy` with an
/// explicit profile or `local-only` without one. For any other client, this returns the exact
/// result of [`resolve_transport`] with the client default `proxy`.
pub fn resolve_client_transport(
    merged: &Merged,
    client: &zygo_core::ClientSpec,
    explicit_profile: Option<&str>,
    pane: Option<zygo_core::Transport>,
    flag: Option<zygo_core::Transport>,
    session: Option<zygo_core::Transport>,
) -> (zygo_core::Transport, Vec<String>) {
    if !client.explicit_profile_proxy {
        return resolve_transport(merged, zygo_core::Transport::Proxy, explicit_profile, pane, flag, session);
    }
    let default = if explicit_profile.is_some() { zygo_core::Transport::Proxy } else { zygo_core::Transport::LocalOnly };
    resolve_transport_layers(merged, default, explicit_profile, pane, flag, session, false)
}

fn resolve_transport_layers(
    merged: &Merged,
    client_default: zygo_core::Transport,
    profile: Option<&str>,
    pane: Option<zygo_core::Transport>,
    flag: Option<zygo_core::Transport>,
    session: Option<zygo_core::Transport>,
    read_user_transport: bool,
) -> (zygo_core::Transport, Vec<String>) {
    if let Some(t) = session.or(flag).or(pane) {
        return (t, Vec::new());
    }
    let mut warnings = Vec::new();
    let tables = [(&merged.user_table, "user"), (&merged.team_table, "team")];
    if let Some(name) = profile {
        for (table, layer) in tables {
            if let Some(v) = value_at(table, &["profile", name, "transport"]) {
                if let Some(t) = transport_value(v) {
                    return (t, warnings);
                }
                warnings.push(format!("zygo: {layer} profile {} transport ignored: must be proxy or local-only", zygo_core::esc(name)));
            }
        }
    }
    if read_user_transport {
        for (table, layer) in tables {
            if let Some(v) = value_at(table, &["user", "transport"]) {
                if let Some(t) = transport_value(v) {
                    return (t, warnings);
                }
                warnings.push(format!("zygo: {layer} transport ignored: must be proxy or local-only"));
            }
        }
    }
    (client_default, warnings)
}

fn is_learn_capture_team_locked(merged: &Merged) -> bool {
    value_at(&merged.team_table, &["learn", "capture"]).and_then(Value::as_bool) == Some(false)
}

/// Extracts `learn_capture` from a loadout pane, returning `(None, Some(warning))` when the value is non-boolean.
pub fn parse_pane_learn_capture(pane: &crate::schema::LoadoutPane) -> (Option<bool>, Option<String>) {
    let Some(v) = &pane.learn_capture else {
        return (None, None);
    };
    match v.as_bool() {
        Some(b) => (Some(b), None),
        None => (None, Some("zygo: loadout pane learn_capture ignored: must be true or false".into())),
    }
}

/// Resolves `learn.capture` across all eight configuration layers, returning `(value, warnings)`:
/// session override > launch flag > loadout pane > profile > repository > user > team > built-in `false`.
///
/// If team config locks `[learn] capture = false`, returns `(false, vec![])` regardless of higher layers.
/// Any invalid (non-boolean) value at a config layer is skipped with one warning line.
pub fn resolve_learn_capture_with_warnings(
    merged: &Merged,
    profile: Option<&str>,
    pane_capture: Option<bool>,
    launch_flag: Option<bool>,
    overrides: &Overrides,
) -> (bool, Vec<String>) {
    if is_learn_capture_team_locked(merged) {
        return (false, Vec::new());
    }
    let mut warnings = Vec::new();
    if let Some(b) = overrides.learn_capture {
        return (b, warnings);
    }
    if let Some(b) = launch_flag {
        return (b, warnings);
    }
    if let Some(b) = pane_capture {
        return (b, warnings);
    }
    if let Some(name) = profile
        && let Some(v) = merged.config.profile.get(name).and_then(|p| p.learn_capture.as_ref())
    {
        if let Some(b) = v.as_bool() {
            return (b, warnings);
        }
        warnings.push(format!("zygo: [profile.{}] learn_capture ignored: must be true or false", zygo_core::esc(name)));
    }
    let repo_val = match &merged.repo_file {
        RepoFile::Found { table, .. } => value_at(table, &["learn", "capture"]),
        _ => None,
    };
    if let Some(v) = repo_val {
        if let Some(b) = v.as_bool() {
            return (b, warnings);
        }
        warnings.push("zygo: [learn] capture in .zygo.toml ignored: must be true or false".into());
    }
    if let Some(v) = value_at(&merged.user_table, &["learn", "capture"]) {
        if let Some(b) = v.as_bool() {
            return (b, warnings);
        }
        warnings.push("zygo: [learn] capture ignored: must be true or false".into());
    }
    if let Some(v) = value_at(&merged.team_table, &["learn", "capture"]) {
        if let Some(b) = v.as_bool() {
            return (b, warnings);
        }
        warnings.push("zygo: [learn] capture in team config ignored: must be true or false".into());
    }
    if merged.source_of("learn.capture") == Layer::Builtin
        && let Some(v) = &merged.config.learn.capture
    {
        if let Some(b) = v.as_bool() {
            return (b, warnings);
        }
        warnings.push("zygo: [learn] capture in builtin config ignored: must be true or false".into());
    }
    (false, warnings)
}

/// Resolves `auto_tmux` (auto-tmux design §4.6, D5): flag > profile > repository > user > team > `true`. The loadout
/// pane and session layers do not apply: wrapping is decided at launch, outside any pane or session. `profile` is the
/// selected profile's name. A non-boolean value is skipped to the next lower layer with one warning line.
pub fn resolve_auto_tmux(merged: &Merged, profile: Option<&str>, flag: Option<bool>) -> (bool, Vec<String>) {
    let mut warnings = Vec::new();
    if let Some(b) = flag {
        return (b, warnings);
    }
    let of_profile = profile.and_then(|name| {
        let v = merged.config.profile.get(name)?.auto_tmux.as_ref()?;
        Some((format!("[profile.{}] auto_tmux", zygo_core::esc(name)), v))
    });
    let of = |table, what: &str| value_at(table, &["workspace", "auto_tmux"]).map(|v| (what.to_string(), v));
    let of_repository = match &merged.repo_file {
        RepoFile::Found { table, .. } => of(table, "[workspace] auto_tmux in .zygo.toml"),
        _ => None,
    };
    let of_user = of(&merged.user_table, "[workspace] auto_tmux");
    let of_team = of(&merged.team_table, "[workspace] auto_tmux in team config");
    for (what, v) in [of_profile, of_repository, of_user, of_team].into_iter().flatten() {
        match v.as_bool() {
            Some(b) => return (b, warnings),
            None => warnings.push(format!("zygo: {what} ignored: must be true or false")),
        }
    }
    (true, warnings)
}

/// Resolves `learn.capture` across all eight configuration layers (D5, D12).
pub fn resolve_learn_capture(
    merged: &Merged,
    profile: Option<&str>,
    pane_capture: Option<bool>,
    launch_flag: Option<bool>,
    overrides: &Overrides,
) -> bool {
    resolve_learn_capture_with_warnings(merged, profile, pane_capture, launch_flag, overrides).0
}
