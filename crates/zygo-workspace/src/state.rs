//! `workspace.json` types, atomic write, locks, live check. Owner: node W2 (W§7.1-W§7.3).
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use zygo_core::file_lock::{FileLock, Mode, NotLocked, TryLockError};
use zygo_core::paths::Paths;
use zygo_core::session_dir::{self, write_atomic, SessionDir};
use zygo_core::Agent;

use crate::identity::{valid_name, valid_pane_key, valid_tmux_session, valid_ws_id};

/// The `version` this zygo reads and writes (AU29).
pub const VERSION: u32 = 1;
/// How long `op_lock` tries again before it reports the lock as held (AU83).
pub const OP_LOCK_RETRY: Duration = Duration::from_millis(200);
/// The largest size of `errors.log` (W§7.1).
pub const ERRORS_LOG_MAX: u64 = 64 * 1024;

/// The fields of a JSON object that this zygo does not know; a write puts them back (AU78).
type Extra = serde_json::Map<String, serde_json::Value>;

/// The content of `workspace.json` (W§7.2). It holds no secret and no content (W-C7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub common_dir: PathBuf,
    pub main_root: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmux_socket: Option<PathBuf>,
    pub tmux_session: String,
    pub loadout: String,
    /// Workspace slice design WS§6.3 "The state": the slice of the loadout that `up` applied last; absent when none
    /// (WS-C5: additive). Not checked at read: `up` checks it with `zygo_config::check::valid_slice` before use
    /// (WS§6.5 hostile input 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slice: Option<String>,
    pub phase: Phase,
    pub phase_since: u64,
    #[serde(default)]
    pub down_all: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_at: Option<u64>,
    /// The count of snapshot writes (W§7.2); absent means 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub snapshot_seq: u64,
    /// The plan of the build that is not finished (W§7.2): written by `up` step 8 with `phase = building`, cleared by
    /// the write that sets `phase = up`. Absent in a file of an older zygo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_plan: Option<BuildPlan>,
    /// The member keys that `up` step 8 created for the build that is not finished (W§7.2); cleared with `build_plan`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fresh_members: Vec<String>,
    #[serde(default)]
    pub windows: Vec<Window>,
    #[serde(default)]
    pub panes: Vec<Pane>,
    #[serde(default)]
    pub members: BTreeMap<String, MemberRecord>,
    /// The windows and panes that a wrapped launch set aside when it made the session of a `down` or crashed
    /// workspace (auto-tmux D12); `zygo up` restores them. Absent in a file of an older zygo.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aside_windows: Vec<Window>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aside_panes: Vec<Pane>,
    /// `true` in a state that a launch made (`crate::enlist`, E AU3) and that no person confirmed: `zygo up` (step 8)
    /// and `zygo mail sync` from a terminal clear it. While it is `true` the mail sync of the workspace is off
    /// (E AU13, the sync gate of the plugin `zygo-mail`). Absent means `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_enlisted: bool,
    /// The index in `enlist::name_candidates` from which the next derived member name is taken: a name is not given to
    /// a second session before the list ends. Absent means 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub name_next: u64,
    /// The name of each agent session that had one, the last used at the end, so that a resume gets the name and the
    /// mailbox back also when its record is gone. [`Workspace::remember`] writes it, at most [`IDENTITIES_MAX`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub identities: Vec<Identity>,
    /// Checkout paths saved independently of name records.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checkouts: Vec<CheckoutRecord>,
    /// A token that `Workspace::new` writes once and no update changes (ML-1): a `ws forget` and a new workspace of the
    /// same repository give the same id and name, and this token tells them apart. Absent in a file of an older zygo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// The most entries of [`Workspace::identities`]; the oldest goes first.
pub const IDENTITIES_MAX: usize = 500;

/// The longest agent session id that [`Workspace::identities`] keeps.
const SESSION_ID_MAX: usize = 200;

/// The checkout associated with an agent session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckoutRecord {
    pub kind: Agent,
    pub agent_session: String,
    pub path: PathBuf,
}

/// The name that an agent session had.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Identity {
    pub kind: Agent,
    pub agent_session: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub name_derived: bool,
    /// The member key that had the name.
    pub key: String,
    #[serde(default)]
    pub last_used: u64,
}

impl Workspace {
    /// Puts the name of each named record whose agent session is known into `identities`: the committed
    /// `agent_session`, else the one that zygo itself assigned to a `pending` start (the user's own session argument is
    /// not proof). A record that is not `ended` wins over an ended one. A derived name never replaces the name that a
    /// session had; a `--name` or `zygo name` does.
    pub fn remember(&mut self) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let mut records: Vec<_> = self.members.iter().collect();
        records.sort_by_key(|(_, m)| m.state != MemberState::Ended);
        let mut seen: std::collections::BTreeMap<(&str, &str), (&str, &MemberRecord, &str)> = Default::default();
        for (key, m) in records {
            let session = m.agent_session.as_deref().or_else(|| m.pending.as_ref().filter(|p| !p.own_session)?.agent_session.as_deref());
            let (Some(name), Some(session)) = (m.valid_name(), session) else { continue };
            if session.len() <= SESSION_ID_MAX {
                seen.insert((m.launch.kind.spec().verb, session), (name, m, key));
            }
        }
        for ((_, session), (name, m, key)) in seen {
            let kind = m.launch.kind;
            let at = self.identities.iter().position(|i| i.kind == kind && i.agent_session == session);
            let started = m.pending.as_ref().map_or(0, |p| p.started_at);
            if let Some(old) = at.map(|at| &self.identities[at]) {
                let same_name = old.name == name;
                if !same_name && m.name_derived {
                    continue;
                }
                if same_name && old.key == key && old.name_derived == m.name_derived && started <= old.last_used {
                    continue;
                }
            }
            if let Some(at) = at {
                self.identities.remove(at);
            }
            self.identities.push(Identity {
                kind,
                agent_session: session.to_string(),
                name: name.to_string(),
                name_derived: m.name_derived,
                key: key.to_string(),
                last_used: now,
            });
        }
        let over = self.identities.len().saturating_sub(IDENTITIES_MAX);
        self.identities.drain(..over);
    }

    /// Auto-tmux D12: moves `windows[]` and `panes[]` aside. A moved pane replaces the aside pane with its key.
    pub fn set_aside(&mut self) {
        let (windows, panes) = (std::mem::take(&mut self.windows), std::mem::take(&mut self.panes));
        self.aside_panes.retain(|a| !panes.iter().any(|p| p.key == a.key));
        append_layout(&mut self.aside_windows, &mut self.aside_panes, windows, panes);
    }

    /// Auto-tmux D12: puts the aside windows and panes back into `windows[]` and `panes[]`, after the windows that are
    /// there. An aside pane whose key is in `panes[]` is dropped.
    pub fn restore_aside(&mut self) {
        let windows = std::mem::take(&mut self.aside_windows);
        let mut panes = std::mem::take(&mut self.aside_panes);
        panes.retain(|a| !self.panes.iter().any(|p| p.key == a.key));
        append_layout(&mut self.windows, &mut self.panes, windows, panes);
    }

    /// The panes of the layout and the panes that are set aside.
    pub fn saved_panes(&self) -> impl Iterator<Item = &Pane> {
        self.panes.iter().chain(&self.aside_panes)
    }
}

/// Appends the windows that `more` has panes in, with indexes after those of `panes`.
fn append_layout(windows: &mut Vec<Window>, panes: &mut Vec<Pane>, more_windows: Vec<Window>, more: Vec<Pane>) {
    windows.retain(|w| panes.iter().any(|p| p.window == w.index));
    let mut next = panes.iter().map(|p| p.window + 1).max().unwrap_or(0);
    let indexes: std::collections::BTreeSet<u32> = more.iter().map(|p| p.window).collect();
    for old in indexes {
        if let Some(w) = more_windows.iter().find(|w| w.index == old) {
            windows.push(Window { index: next, ..w.clone() });
        }
        panes.extend(more.iter().filter(|p| p.window == old).map(|p| Pane { window: next, ..p.clone() }));
        next += 1;
    }
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Window {
    pub index: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub layout: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub zoomed: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Pane {
    pub key: String,
    pub window: u32,
    pub index: u32,
    #[serde(default)]
    pub active: bool,
    pub cwd: PathBuf,
    pub kind: PaneKind,
    /// The member name (M§6); checked at each read by [`Pane::valid_name`] (AU84).
    #[serde(default, deserialize_with = "lenient_name", skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// A stored `name` (M§6): a string is kept as it is (its grammar is checked at each read, AU84); any other JSON value
/// reads as none, so a bad `name` does not refuse the whole file.
fn lenient_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => Some(s),
        _ => None,
    })
}

impl Pane {
    /// The stored name only when it passes `zygo_core::ids::valid_member_name` (M§6, AU84); a name that fails reads as none.
    pub fn valid_name(&self) -> Option<&str> {
        self.name.as_deref().filter(|n| zygo_core::ids::valid_member_name(n))
    }
}

/// One member of `members`, by pane key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemberRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zygo_session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<Pending>,
    /// Unix time (seconds) of the first committed start of this record (W§7.2, W AU92 as amended by T§3.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_started_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_session: Option<String>,
    pub state: MemberState,
    pub launch: Launch,
    /// The member name (M§6); checked at each read by [`MemberRecord::valid_name`] (AU84).
    #[serde(default, deserialize_with = "lenient_name", skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<PathBuf>,
    /// The whole content of the member's `overrides.json`, so a key this zygo does not know is kept (AU78).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact: Option<CompactOverride>,
    /// The runtime handoff override, distinct from the original launch choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff: Option<String>,
    #[serde(default)]
    pub interrupted: Vec<Subagent>,
    #[serde(default)]
    pub closed_units: Vec<String>,
    #[serde(default)]
    pub dropped_flags: Vec<String>,
    #[serde(default)]
    pub clean_stop: bool,
    #[serde(default)]
    pub note_pending: bool,
    /// The zygo session whose stop by `down` wrote `closed_units`, `interrupted` and `clean_stop` (W§9.3 step 8, AU60).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_for: Option<String>,
    /// `true`: a direct member (automatic enlistment, `crate::enlist`, E AU1): a session that the operator started
    /// outside the workspace's tmux session. Its key is on no pane. `up`, `down`, the drain, the repair and the mail
    /// wake do not start, stop, wait for or type into it. Absent means `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub direct: bool,
    /// `true`: zygo derived `name` from a folder name (E AU5); the mail sync registry leaves such a name out
    /// (E AU14). Absent means `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub name_derived: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

/// A start that is not committed yet.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Pending {
    pub zygo_session: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_session: Option<String>,
    /// `agent_session` is the user's own session argument of a hand start (W§8.4), not a pre-assigned id: only a member
    /// hook commits it, the exit write never does (W§8.2 step 7). Absent (false) in a file of an older zygo.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_session: bool,
    pub started_at: u64,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Launch {
    pub kind: zygo_core::Agent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// R§9.5, auth providers design A§5.8 (A-D29): a pool member. Its launch applies no profile and pins each role whose
    /// model has a `claude` route to `claude` (`crate::up::pool_pins`). Absent means `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pool: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<zygo_core::Transport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane_transport: Option<zygo_core::Transport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane_output_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_size: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane_work_size: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub role_effort: BTreeMap<String, zygo_core::RoleEffort>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pane_role_effort: BTreeMap<String, zygo_core::RoleEffort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact: Option<String>,
    /// The original handoff choice, before resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff: Option<String>,
    /// The original loadout pane choice, before resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane_handoff: Option<String>,
    /// The `--statusline-program` of the start (status line design SL§6.6); absent when not set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statusline_program: Option<String>,
    /// The `--learn-capture` / loadout pane `learn_capture` of the start (D12); absent when not set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub learn_capture: Option<bool>,
    #[serde(default)]
    pub yolo: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    /// W§7.2 member.launch.events_off (FIX-24): the agent of this start sends no member events (Claude Code --bare;
    /// OpenCode --pure, attach <url>, run --attach), so the drain counts the member as busy (AU26). Every start write
    /// sets it from the arguments of that start; absent when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub events_off: bool,
    /// W§7.2 member.launch.job (R§9.3 effect 2): "orchestrator" or "worker"; absent for no job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    /// W§7.2 member.launch.definition = { commit, digest } (R§7.4): the pin of the approved read of the workspace files.
    /// A member launch checks it at the checkout of the workspace's main worktree (`main_root`), with the workspace id
    /// that git gives there (R§7.4 "The repository of a member launch").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<zygo_config::repo_def::Pin>,
    /// The keys this zygo does not know, kept. The `passthrough` key of an older zygo is read without error and dropped:
    /// it is not used and not written again (auth providers design A§5.8, D5).
    #[serde(flatten, deserialize_with = "extra_without_passthrough")]
    pub extra: Extra,
}

/// The `extra` keys of a saved [`Launch`] without `passthrough` (D5).
fn extra_without_passthrough<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Extra, D::Error> {
    let mut e = Extra::deserialize(d)?;
    e.remove("passthrough");
    Ok(e)
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Subagent {
    pub agent_id: String,
    pub agent_type: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Building,
    Up,
    Draining,
    Stopping,
    Down,
}

/// The plan kind of `build_plan` (W§7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BuildPlan {
    /// A loadout plan: `windows[]`, `panes[]` and the `fresh_members` records are this build's.
    Loadout,
    /// A restore plan: `windows[]` and `panes[]` are the saved layout.
    Restore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemberState {
    Running,
    Resumable,
    Ended,
}

/// What a pane runs: a client or a shell. Serialized as the client id or `shell`, the values of
/// `zygo_config::LOADOUT_KINDS` (W§7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaneKind {
    Agent(zygo_core::Agent),
    #[default]
    Shell,
}

impl PaneKind {
    /// The serialized name: the client id, or `shell`.
    pub fn name(self) -> &'static str {
        match self {
            PaneKind::Agent(a) => a.spec().id,
            PaneKind::Shell => "shell",
        }
    }

    /// The position of `name()` in `zygo_config::LOADOUT_KINDS` (the variant index of the serde enum form).
    fn index(self) -> u32 {
        let name = self.name();
        zygo_config::LOADOUT_KINDS.iter().position(|k| *k == name).expect("every pane kind is in LOADOUT_KINDS") as u32
    }

    /// The pane kind whose serialized name is `s`.
    fn from_name(s: &str) -> Option<PaneKind> {
        if s == "shell" {
            return Some(PaneKind::Shell);
        }
        zygo_core::Agent::ALL.into_iter().find(|a| a.spec().id == s).map(PaneKind::Agent)
    }
}

impl Serialize for PaneKind {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_unit_variant("PaneKind", self.index(), self.name())
    }
}

/// The serde enum form that `#[derive(Deserialize)]` gives, with `zygo_config::LOADOUT_KINDS` as the variant list.
impl<'de> Deserialize<'de> for PaneKind {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{DeserializeSeed, EnumAccess, Error, VariantAccess, Visitor};
        use std::fmt;

        struct Kind;
        impl<'de> Visitor<'de> for Kind {
            type Value = PaneKind;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("enum PaneKind")
            }
            fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<PaneKind, A::Error> {
                let (kind, variant) = data.variant_seed(Name)?;
                variant.unit_variant()?;
                Ok(kind)
            }
        }

        struct Name;
        impl<'de> DeserializeSeed<'de> for Name {
            type Value = PaneKind;
            fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<PaneKind, D::Error> {
                d.deserialize_identifier(Ident)
            }
        }

        struct Ident;
        impl<'de> Visitor<'de> for Ident {
            type Value = PaneKind;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("variant identifier")
            }
            fn visit_str<E: Error>(self, s: &str) -> Result<PaneKind, E> {
                PaneKind::from_name(s).ok_or_else(|| E::unknown_variant(s, &zygo_config::LOADOUT_KINDS))
            }
        }

        d.deserialize_enum("PaneKind", &zygo_config::LOADOUT_KINDS, Kind)
    }
}

/// The member's compaction override as the text `set <w>` or `cleared` (W§7.2); `<w>` is the `--compact` text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum CompactOverride {
    Set(String),
    Cleared,
}

impl From<CompactOverride> for String {
    fn from(c: CompactOverride) -> String {
        match c {
            CompactOverride::Set(w) => format!("set {w}"),
            CompactOverride::Cleared => "cleared".to_string(),
        }
    }
}

impl TryFrom<String> for CompactOverride {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        match s.strip_prefix("set ") {
            Some(w) if !w.is_empty() => Ok(CompactOverride::Set(w.to_string())),
            _ if s == "cleared" => Ok(CompactOverride::Cleared),
            _ => Err("invalid compact override".to_string()),
        }
    }
}

impl Workspace {
    /// A state with only its version and id: phase `down`, every other field empty, none or false.
    pub fn new(id: &str) -> Workspace {
        Workspace {
            version: VERSION,
            id: id.to_string(),
            name: String::new(),
            common_dir: PathBuf::new(),
            main_root: PathBuf::new(),
            tmux_socket: None,
            tmux_session: String::new(),
            loadout: String::new(),
            slice: None,
            phase: Phase::Down,
            phase_since: 0,
            down_all: false,
            snapshot_at: None,
            snapshot_seq: 0,
            build_plan: None,
            fresh_members: Vec::new(),
            aside_windows: Vec::new(),
            aside_panes: Vec::new(),
            windows: Vec::new(),
            panes: Vec::new(),
            members: BTreeMap::new(),
            auto_enlisted: false,
            name_next: 0,
            identities: Vec::new(),
            checkouts: Vec::new(),
            created: Some(format!("{:016x}", rand::random::<u64>())),
            extra: Extra::new(),
        }
    }
}

impl Launch {
    pub fn new(kind: zygo_core::Agent) -> Launch {
        Launch {
            kind,
            profile: None,
            pool: false,
            server: None,
            transport: None,
            pane_transport: None,
            output_style: None,
            pane_output_style: None,
            work_size: None,
            pane_work_size: None,
            role_effort: BTreeMap::new(),
            pane_role_effort: BTreeMap::new(),
            compact: None,
            handoff: None,
            pane_handoff: None,
            statusline_program: None,
            learn_capture: None,
            yolo: false,
            config_dir: None,
            args: Vec::new(),
            events_off: false,
            job: None,
            definition: None,
            extra: Extra::new(),
        }
    }
}

impl MemberRecord {
    /// A member in state `ended` with `Launch::new(kind)`; every other field is empty, none or false.
    pub fn new(kind: zygo_core::Agent) -> MemberRecord {
        MemberRecord {
            zygo_session: None,
            pending: None,
            first_started_at: None,
            agent_session: None,
            state: MemberState::Ended,
            launch: Launch::new(kind),
            name: None,
            config_dir: None,
            program: None,
            overrides: None,
            compact: None,
            handoff: None,
            interrupted: Vec::new(),
            closed_units: Vec::new(),
            dropped_flags: Vec::new(),
            clean_stop: false,
            note_pending: false,
            saved_for: None,
            direct: false,
            name_derived: false,
            extra: Extra::new(),
        }
    }

    /// The stored name only when it passes `zygo_core::ids::valid_member_name` (M§6, AU84); a name that fails reads as none.
    pub fn valid_name(&self) -> Option<&str> {
        self.name.as_deref().filter(|n| zygo_core::ids::valid_member_name(n))
    }
}

#[derive(Debug)]
pub enum StateError {
    /// `workspace.json` has a `version` this zygo does not know (AU29).
    Newer {
        path: PathBuf,
    },
    /// `workspace.json` does not parse, or a field fails its check (AU84).
    Invalid {
        path: PathBuf,
        reason: String,
    },
    /// Another writer held `lock` for the whole bound.
    Busy,
    /// Another process held `op.lock` for the whole retry time (AU83).
    OpHeld,
    Io(std::io::Error),
    /// The closure given to `update` returned an error; nothing was written.
    Refused(anyhow::Error),
    /// The state folder `path` is a symbolic link (`link`) or an entry that is not a folder; nothing in it or
    /// through it was opened, created, changed or written (FIX-17).
    NotADirectory {
        path: PathBuf,
        link: bool,
    },
    /// `workspace.json` is larger than 1 MiB (AU84). It may be from a newer zygo (AU29), so no writer changes,
    /// renames or removes it (FIX-17 Round 2 F1).
    TooLarge {
        path: PathBuf,
    },
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StateError::Newer { .. } => f.write_str("workspace state is from a newer zygo; run zygo update"),
            StateError::Invalid { path, reason } => write!(f, "{}: {reason}", path.display()),
            StateError::Busy => f.write_str("workspace state is locked"),
            StateError::OpHeld => f.write_str("up or down is in progress"),
            StateError::Io(e) => write!(f, "{e}"),
            StateError::Refused(e) => write!(f, "{e:#}"),
            StateError::NotADirectory { path, link: true } => write!(f, "{}: state folder is a link", path.display()),
            StateError::NotADirectory { path, link: false } => {
                write!(f, "{}: state folder is not a folder", path.display())
            }
            StateError::TooLarge { path } => {
                write!(f, "{}: state file too large; it may be from a newer zygo, so zygo does not change it", path.display())
            }
        }
    }
}

impl std::error::Error for StateError {}

impl From<std::io::Error> for StateError {
    fn from(e: std::io::Error) -> StateError {
        StateError::Io(e)
    }
}

/// The checks of AU84 on a state that belongs to the directory `id`; the text is the first check that fails.
fn validate(ws: &Workspace, id: &str) -> Result<(), String> {
    let reason = if ws.version != VERSION {
        "invalid version"
    } else if !valid_ws_id(&ws.id) || ws.id != id {
        "invalid id"
    } else if !valid_name(&ws.name) {
        "invalid name"
    } else if !valid_tmux_session(&ws.tmux_session, &ws.name) {
        "invalid tmux_session"
    } else if ws.panes.iter().any(|p| !valid_pane_key(&p.key))
        || ws.members.keys().any(|k| !valid_pane_key(k))
        || ws.fresh_members.iter().any(|k| !valid_pane_key(k))
    {
        "invalid pane key"
    } else {
        return Ok(());
    };
    Err(reason.to_string())
}

const STATE_FILE: &str = "workspace.json";
/// The largest `workspace.json` that reads; a larger one is `state file too large` (AU84).
const STATE_FILE_MAX: u64 = 1024 * 1024;
const LOCK_FILE: &str = "lock";
const OP_LOCK_FILE: &str = "op.lock";
const ERRORS_FILE: &str = "errors.log";
/// The time between two tries for a lock that another holder has.
const LOCK_POLL: Duration = Duration::from_millis(5);
/// A temporary file older than this belongs to no live writer (W§7.3).
const TMP_MAX_AGE: Duration = Duration::from_secs(60);
/// The largest text of one `errors.log` line, in bytes.
const ERROR_LINE_MAX: usize = 1024;

/// The state of one workspace: the files in `<workspaces_dir>/<id>`.
#[derive(Debug, Clone)]
pub struct Store {
    id: String,
    dir: PathBuf,
    sessions_dir: PathBuf,
    paths: Paths,
}

impl Store {
    /// Names the state directory of `ws_id`; it creates nothing and reads nothing. Each operation checks the id
    /// before it reads or writes a path made from it (AU84).
    pub fn open(paths: &Paths, ws_id: &str) -> Store {
        Store { id: ws_id.to_string(), dir: paths.workspaces_dir().join(ws_id), sessions_dir: paths.sessions_dir.clone(), paths: paths.clone() }
    }

    pub(crate) fn paths(&self) -> &Paths {
        &self.paths
    }

    /// The state directory: `workspace.json`, `lock`, `op.lock`, `errors.log` and the files of other modules.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn state_file(&self) -> PathBuf {
        self.dir.join(STATE_FILE)
    }

    fn invalid_id(&self) -> StateError {
        StateError::Invalid { path: self.state_file(), reason: "invalid id".to_string() }
    }

    /// Reads `workspace.json` with no lock: a write replaces the file in one rename, so a reader gets a whole
    /// file (W§7.3). `Ok(None)` when no state exists. It reads at most 1 MiB + 1 byte; a larger file is invalid
    /// (AU84) and may be from a newer zygo (AU29): `TooLarge`. A state directory that is a link or not a folder is
    /// `NotADirectory`; a `workspace.json` that is a link or not a regular file is `Invalid`; no link is followed.
    pub fn read(&self) -> Result<Option<Workspace>, StateError> {
        if !valid_ws_id(&self.id) {
            return Err(self.invalid_id());
        }
        self.check_dir()?;
        let path = self.state_file();
        let bytes = match read_state_capped(&path) {
            Ok(StateBytes::Bytes(b)) => b,
            Ok(StateBytes::TooLarge) => return Err(StateError::TooLarge { path }),
            Ok(StateBytes::Link) => return Err(StateError::Invalid { path, reason: "state file is a link".to_string() }),
            Ok(StateBytes::NotFile) => {
                return Err(StateError::Invalid { path, reason: "state file is not a regular file".to_string() });
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(StateError::Io(e)),
        };
        let value: serde_json::Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(e) => return Err(StateError::Invalid { path, reason: e.to_string() }),
        };
        // Before the typed parse: a newer form is never reported as invalid (AU29).
        if value.get("version").and_then(serde_json::Value::as_u64).is_some_and(|v| v > u64::from(VERSION)) {
            return Err(StateError::Newer { path });
        }
        let ws: Workspace = match serde_json::from_value(value) {
            Ok(ws) => ws,
            Err(e) => return Err(StateError::Invalid { path, reason: e.to_string() }),
        };
        match validate(&ws, &self.id) {
            Ok(()) => Ok(Some(ws)),
            Err(reason) => Err(StateError::Invalid { path, reason }),
        }
    }

    /// The phase as the file has it now, with no lock; `None` when the state is missing or cannot be read.
    pub fn phase_unlocked(&self) -> Option<Phase> {
        self.read().ok().flatten().map(|ws| ws.phase)
    }

    /// The state directory as `symlink_metadata` sees it, so a link is never followed: a symbolic link or an entry
    /// that is not a folder is `NotADirectory`; a folder, or no entry, is `Ok` (FIX-17). The snapshot module runs it
    /// before its own files (Round 2 F5).
    pub(crate) fn check_dir(&self) -> Result<(), StateError> {
        match fs::symlink_metadata(&self.dir) {
            Ok(m) if m.file_type().is_symlink() => Err(StateError::NotADirectory { path: self.dir.clone(), link: true }),
            Ok(m) if !m.is_dir() => Err(StateError::NotADirectory { path: self.dir.clone(), link: false }),
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(StateError::Io(e)),
        }
    }

    /// Makes the state directory (mode 0700 on unix) after the id check: no path is made from an id that is not
    /// valid. A state directory that is a link or not a folder is refused before any create or mode change.
    fn ensure_dir(&self) -> Result<(), StateError> {
        if !valid_ws_id(&self.id) {
            return Err(self.invalid_id());
        }
        self.check_dir()?;
        SessionDir::new(self.dir.clone()).create().map_err(|e| StateError::Io(std::io::Error::other(e)))
    }

    /// Read-modify-write of `workspace.json` under `lock` (W§7.3): waits for the lock at most `bound`, reads the
    /// state (`Workspace::new` when none exists), applies `f`, checks the result (AU84) and replaces the file in one
    /// rename (W-C4). A result larger than `STATE_FILE_MAX` (1 MiB, the limit of every reader) is refused, so no
    /// reader ever finds a file it cannot read (AU84, W§7.3). An error of the read, of `f` or of the checks writes
    /// nothing. It runs no other program and waits for nothing but the lock.
    pub fn update(&self, bound: Duration, f: &mut dyn FnMut(&mut Workspace) -> anyhow::Result<()>) -> Result<Workspace, StateError> {
        self.ensure_dir()?;
        let Some(_lock) = lock_file(&self.dir.join(LOCK_FILE), bound)? else {
            return Err(StateError::Busy);
        };
        let ws = match self.read()? {
            Some(ws) => ws,
            None => Workspace::new(&self.id),
        };
        self.apply_and_write(ws, f)
    }

    /// `update` for a state that must already exist: it makes no folder and no `Workspace::new`. `Ok(None)` when the
    /// state folder, its lock file's folder or `workspace.json` is gone (a `ws forget` that ran first), with no
    /// closure run and no `workspace.json` written. With no state folder it creates nothing. When the state folder
    /// exists without `workspace.json`, taking the lock creates the `lock` file in it (`lock_file`), and that file
    /// stays. A write after the folder went away fails and makes no folder again.
    pub fn update_existing(&self, bound: Duration, f: &mut dyn FnMut(&mut Workspace) -> anyhow::Result<()>) -> Result<Option<Workspace>, StateError> {
        if !valid_ws_id(&self.id) {
            return Err(self.invalid_id());
        }
        self.check_dir()?;
        match fs::symlink_metadata(&self.dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(StateError::Io(e)),
            Ok(_) => {}
        }
        let _lock = match lock_file(&self.dir.join(LOCK_FILE), bound) {
            Ok(Some(l)) => l,
            Ok(None) => return Err(StateError::Busy),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(StateError::Io(e)),
        };
        let Some(ws) = self.read()? else { return Ok(None) };
        self.apply_and_write(ws, f).map(Some)
    }

    /// The common end of `update` and `update_existing`, under `lock`: applies `f`, checks the result (AU84), refuses
    /// a result larger than `STATE_FILE_MAX` and replaces the file in one rename (W-C4).
    fn apply_and_write(&self, mut ws: Workspace, f: &mut dyn FnMut(&mut Workspace) -> anyhow::Result<()>) -> Result<Workspace, StateError> {
        let created = ws.created.clone();
        // Before `f` too: it can remove a record whose identity an older zygo did not list.
        ws.remember();
        f(&mut ws).map_err(StateError::Refused)?;
        ws.remember();
        ws.created = created;
        let path = self.state_file();
        if let Err(reason) = validate(&ws, &self.id) {
            return Err(StateError::Invalid { path, reason });
        }
        sweep_tmp(&self.dir);
        let bytes = serde_json::to_vec_pretty(&ws).map_err(|e| StateError::Io(std::io::Error::other(e)))?;
        if bytes.len() as u64 > STATE_FILE_MAX {
            return Err(StateError::Invalid {
                path,
                reason: format!(
                    "the new state is {} bytes, more than the {STATE_FILE_MAX} bytes that every reader accepts (AU84); not written",
                    bytes.len()
                ),
            });
        }
        write_atomic(&path, &bytes).map_err(|e| StateError::Io(std::io::Error::other(e)))?;
        Ok(ws)
    }

    /// Takes `op.lock`, the lock of `up` and `down`; tries again for `OP_LOCK_RETRY` before `OpHeld` (AU83).
    pub fn op_lock(&self) -> Result<OpLock, StateError> {
        self.ensure_dir()?;
        match lock_file(&self.dir.join(OP_LOCK_FILE), OP_LOCK_RETRY)? {
            Some(f) => Ok(OpLock { _file: f }),
            None => Err(StateError::OpHeld),
        }
    }

    /// `false` only while another holder has `op.lock`. It creates no file and no directory. When the lock is free,
    /// the check holds it until the return; `op_lock` tries again for that short hold (AU83). A state folder that is a
    /// link or not a folder, and an `op.lock` that is a link or not a regular file, give `true` with nothing opened
    /// through the link and no wait; `op_lock` then gives the refusal (FIX-17 Round 2 F3-F5).
    pub fn op_lock_free(&self) -> bool {
        self.op_lock_free_with(&mut || {})
    }

    /// [`Store::op_lock_free`] with a test seam: `probed` runs while the check holds the free `op.lock`.
    pub(crate) fn op_lock_free_with(&self, probed: &mut dyn FnMut()) -> bool {
        if !valid_ws_id(&self.id) || self.check_dir().is_err() {
            return true;
        }
        match open_regular(fs::OpenOptions::new().read(true), &self.dir.join(OP_LOCK_FILE)) {
            Ok(f) => match FileLock::try_lock(f, Mode::Exclusive) {
                Ok(held) => {
                    probed();
                    // Unlocks, then closes (§4 C11).
                    drop(held);
                    true
                }
                Err(NotLocked { error: TryLockError::WouldBlock, .. }) => false,
                Err(_) => true,
            },
            Err(_) => true,
        }
    }

    /// The pane key of the first member with a pane, in key order, whose launcher is live: its `zygo_session` or its
    /// `pending.zygo_session` (a start that is not committed yet) names a live session directory (AU87 (2)). An id
    /// that is empty or has a byte outside `[A-Za-z0-9]` is not looked up, so no id names a path outside the
    /// sessions directory. It takes no lock of this store and writes nothing. A member with no pane (`direct`) is
    /// skipped: its launcher runs outside the workspace's tmux session and says nothing about that session.
    pub fn live_launcher(&self, ws: &Workspace) -> Option<String> {
        self.live_key(ws, false)
    }

    /// [`Store::live_launcher`] over every member, also one with no pane.
    pub fn live_member(&self, ws: &Workspace) -> Option<String> {
        self.live_key(ws, true)
    }

    /// The keys of the direct records (members with no pane) whose launcher is live, in key order (E§11 step 1). The
    /// live rule is the one of [`Store::live_launcher`].
    pub fn live_direct(&self, ws: &Workspace) -> Vec<String> {
        ws.members.iter().filter(|(_, m)| m.direct && self.launcher_live(m)).map(|(key, _)| key.clone()).collect()
    }

    fn live_key(&self, ws: &Workspace, direct: bool) -> Option<String> {
        ws.members.iter().filter(|(_, m)| direct || !m.direct).find(|(_, m)| self.launcher_live(m)).map(|(key, _)| key.clone())
    }

    /// The live rule of one record: its `zygo_session` or its `pending.zygo_session` passes `valid_session_id` and
    /// names a live session directory. A store whose id is not valid looks up nothing.
    fn launcher_live(&self, m: &MemberRecord) -> bool {
        if !valid_ws_id(&self.id) {
            return false;
        }
        let live = |id: &str| valid_session_id(id) && session_dir::live(&self.sessions_dir.join(id));
        let committed = m.zygo_session.as_deref();
        let pending = m.pending.as_ref().map(|p| p.zygo_session.as_str());
        committed.into_iter().chain(pending).any(live)
    }

    /// The live session folder of a member (D14): `sessions/<pending.zygo_session>` when live, else
    /// `sessions/<zygo_session>` when live; an id that fails `valid_session_id` is not looked up.
    pub fn live_session(&self, m: &MemberRecord) -> Option<PathBuf> {
        let pending = m.pending.as_ref().map(|p| p.zygo_session.as_str());
        pending
            .into_iter()
            .chain(m.zygo_session.as_deref())
            .filter(|id| valid_session_id(id))
            .map(|id| self.sessions_dir.join(id))
            .find(|d| session_dir::live(d))
    }

    /// Adds the line `<unix seconds> <text>` to `errors.log`. The caller has no place to report a failure of the
    /// log, so every error is ignored. A link or an entry that is not a regular file at `errors.log` is not written
    /// or followed, and the rewrite reads at most [`ERRORS_LOG_MAX`] bytes, the newest ones (FIX-17 Round 2 F3, F4).
    pub fn log_error(&self, line: &str) {
        if self.ensure_dir().is_err() {
            return;
        }
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let text = line.replace(['\n', '\r'], " ");
        let mut end = text.len().min(ERROR_LINE_MAX);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let entry = format!("{secs} {}\n", &text[..end]);
        let path = self.dir.join(ERRORS_FILE);
        let len = match fs::symlink_metadata(&path) {
            Ok(m) if m.is_file() => m.len(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
            _ => return,
        };
        if len + entry.len() as u64 <= ERRORS_LOG_MAX {
            if let Ok(mut f) = open_regular(private().append(true).create(true), &path) {
                let _ = f.write_all(entry.as_bytes());
            }
            return;
        }
        // The file is full: keep its newest whole lines within half of the limit, so a rewrite occurs one time
        // per 32 KiB of lines and not at each line. The read takes at most the log cap, from its end.
        let Ok(mut f) = open_regular(fs::OpenOptions::new().read(true), &path) else {
            return;
        };
        let size = f.metadata().map_or(0, |m| m.len());
        if size > ERRORS_LOG_MAX && f.seek(SeekFrom::Start(size - ERRORS_LOG_MAX)).is_err() {
            return;
        }
        let mut all = Vec::new();
        if f.take(ERRORS_LOG_MAX).read_to_end(&mut all).is_err() {
            return;
        }
        all.extend_from_slice(entry.as_bytes());
        let keep = (ERRORS_LOG_MAX / 2) as usize;
        let from = (0..all.len()).find(|&o| all.len() - o <= keep && (o == 0 || all[o - 1] == b'\n')).unwrap_or(all.len());
        let _ = write_atomic(&path, &all[from..]);
    }
}

/// A zygo session id that names a folder inside the sessions folder: not empty, ASCII letters and digits only (the
/// rule of `live_launcher`, which calls this).
pub fn valid_session_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// What [`open_nofollow`] found at a path.
pub(crate) enum Opened {
    File(File),
    /// A symbolic link; it was not followed.
    Link,
    /// An entry that is not a regular file (a folder, a FIFO, a socket, a device); the handle was dropped.
    NotFile,
}

/// Opens `path` with `o` without following a symbolic link at `path` and without waiting (unix: `O_NOFOLLOW |
/// O_NONBLOCK`, so a FIFO opens at once), and checks the opened handle, not the path, so no other entry can take its
/// place after the check (as `zygo-hooks/src/statusline/phase.rs` does). On other systems `o` opens as before, with
/// no check (FIX-17 Round 2 F3, F4).
pub(crate) fn open_nofollow(o: &mut fs::OpenOptions, path: &Path) -> std::io::Result<Opened> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        let f = match o.open(path) {
            Ok(f) => f,
            // `O_NOFOLLOW` on a link gives `ELOOP` on Linux; the second look covers the systems that give another code.
            Err(e) if e.raw_os_error() == Some(libc::ELOOP) || fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) => {
                return Ok(Opened::Link);
            }
            Err(e) => return Err(e),
        };
        if !f.metadata()?.is_file() {
            return Ok(Opened::NotFile);
        }
        Ok(Opened::File(f))
    }
    #[cfg(not(unix))]
    {
        o.open(path).map(Opened::File)
    }
}

/// [`open_nofollow`] for a file the store locks or writes: a link or an entry that is not a regular file is an error
/// whose text names the path (`<path>: is a link; it is not followed`, `<path>: is not a regular file`). A folder is
/// such an entry too: an open for write fails on it (`EISDIR`) before the handle can be checked, so a failed open is
/// looked at again by the path, no link followed, as [`take_lock`] does (FX-28). A failed open of kind `NotFound` is
/// not looked at again (nothing is at the path, or its folder is missing), and every error that the second look does
/// not explain is returned as it is, with its kind.
fn open_regular(o: &mut fs::OpenOptions, path: &Path) -> std::io::Result<File> {
    let link = || std::io::Error::other(format!("{}: is a link; it is not followed", path.display()));
    let not_file = || std::io::Error::other(format!("{}: is not a regular file", path.display()));
    match open_nofollow(o, path) {
        Ok(Opened::File(f)) => Ok(f),
        Ok(Opened::Link) => Err(link()),
        Ok(Opened::NotFile) => Err(not_file()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(e),
        Err(e) => match fs::symlink_metadata(path) {
            Ok(m) if m.file_type().is_symlink() => Err(link()),
            Ok(m) if !m.is_file() => Err(not_file()),
            _ => Err(e),
        },
    }
}

/// The result of [`read_state_capped`].
pub(crate) enum StateBytes {
    /// The whole file, at most 1 MiB.
    Bytes(Vec<u8>),
    /// The file is larger than 1 MiB; only 1 MiB + 1 byte of it was read (AU84).
    TooLarge,
    /// `workspace.json` is a symbolic link; it was not followed.
    Link,
    /// `workspace.json` is not a regular file (a FIFO, a folder, ...); it was not read.
    NotFile,
}

/// The bytes of the state file `path`, read with the one cap of AU84: at most 1 MiB + 1 byte are read, so a larger
/// file allocates no more. The open does not follow a link and does not wait on a FIFO ([`open_nofollow`]). Every
/// reader of `workspace.json` in this crate uses it (FIX-17).
pub(crate) fn read_state_capped(path: &Path) -> std::io::Result<StateBytes> {
    let file = match open_nofollow(fs::OpenOptions::new().read(true), path)? {
        Opened::File(f) => f,
        Opened::Link => return Ok(StateBytes::Link),
        Opened::NotFile => return Ok(StateBytes::NotFile),
    };
    let mut bytes = Vec::new();
    file.take(STATE_FILE_MAX + 1).read_to_end(&mut bytes)?;
    Ok(if bytes.len() as u64 > STATE_FILE_MAX { StateBytes::TooLarge } else { StateBytes::Bytes(bytes) })
}

/// `op.lock` held by this process; the lock ends when the value is dropped: unlocked, then closed (§4 C11).
#[derive(Debug)]
pub struct OpLock {
    _file: FileLock,
}

/// Open options for a file that only its owner can read: mode 0600 on unix. Windows has no file mode: the file
/// inherits the access list of its directory.
fn private() -> fs::OpenOptions {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut o = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o
}

/// Removes the temporary files of `write_atomic` (`.tmp*`) in `dir` that are older than 1 min: a writer that was
/// killed before its rename left them (W§7.3). A younger file can belong to a live writer. Every error is ignored;
/// an entry with no readable time stays.
pub(crate) fn sweep_tmp(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(".tmp") {
            continue;
        }
        let age = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| now.duration_since(t).ok());
        if age.is_some_and(|a| a > TMP_MAX_AGE) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Opens (and creates) the lock file `path` and takes its lock: tries each 5 ms until `bound` ends. `Ok(None)` when
/// another holder kept the lock for the whole bound. The lock ends when the value is dropped: unlocked, then closed
/// (§4 C11). A link at `path` is not followed and an entry that is not a regular file is refused ([`open_regular`],
/// FIX-17 Round 2 F3).
pub(crate) fn lock_file(path: &Path, bound: Duration) -> std::io::Result<Option<FileLock>> {
    lock_file_as(path, bound, false)
}

/// The locked file `lock` is still the file at `path`: the same device and inode by `fstat` of the open file and by
/// `lstat` of `path`, no link followed (unix). `zygo ws forget` renames the state folder, with its lock files, while
/// another taker waits for a lock; that taker then holds the lock of a file that is no longer at `path`, and a third
/// can lock a new file there. Every taker of `mail/lock` (M§5 P1; FX-24 review R2 F3) and of `mail/sync/lock` (mail
/// sync design S§8.3 step 3, MS-21 review R2-2) checks this after it gets the lock. On other platforms it is always
/// `true` (`zygo ws forget` does not run there: every workspace verb exits 2, OP5).
pub fn lock_is_at(lock: &File, path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (lock.metadata(), fs::symlink_metadata(path)) {
            (Ok(open), Ok(at)) => (open.dev(), open.ino()) == (at.dev(), at.ino()),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (lock, path);
        true
    }
}

/// [`lock_file`] with the kind of lock chosen: shared when `shared` (holders of a shared lock do not wait for each
/// other), else exclusive (M§5 `mail/lock`, FX-13).
pub(crate) fn lock_file_as(path: &Path, bound: Duration, shared: bool) -> std::io::Result<Option<FileLock>> {
    let f = open_regular(private().read(true).write(true).create(true).truncate(false), path)?;
    lock_open(f, bound, shared)
}

/// What [`take_lock`] found at the lock file.
pub(crate) enum Taken {
    /// The lock is held; it ends when the value is dropped: unlocked, then closed (§4 C11).
    Held(FileLock),
    /// Another holder kept the lock for the whole bound.
    Busy,
    /// The lock file is a link or not a regular file (a folder, a FIFO, a socket, a device). No taker of the lock can
    /// hold it, because every taker refuses to open such a file (FX-24 review R2 F4).
    NotRegular,
}

/// [`lock_file`] (`shared`: as [`lock_file_as`]) that tells a lock file that is a link or not a regular file
/// (`NotRegular`) apart from every other error. Nothing is followed, and a folder at `path` is `NotRegular`, as a
/// link is. `zygo ws forget` takes `mail/lock` and `mail/sync/lock` with it: no delivery or sync can hold such a
/// file, so the forget goes on without that lock (S§7.6 steps 1 and 4).
pub(crate) fn take_lock(path: &Path, bound: Duration, shared: bool) -> std::io::Result<Taken> {
    let f = match open_nofollow(private().read(true).write(true).create(true).truncate(false), path) {
        Ok(Opened::File(f)) => f,
        Ok(Opened::Link | Opened::NotFile) => return Ok(Taken::NotRegular),
        // A folder at `path` fails the open for write (`EISDIR`) before the handle can be checked.
        Err(_) if fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_file()) => return Ok(Taken::NotRegular),
        Err(e) => return Err(e),
    };
    Ok(match lock_open(f, bound, shared)? {
        Some(f) => Taken::Held(f),
        None => Taken::Busy,
    })
}

/// Takes the lock of the open file `f`: tries each 5 ms until `bound` ends; `Ok(None)` when another holder kept it
/// for the whole bound.
fn lock_open(f: File, bound: Duration, shared: bool) -> std::io::Result<Option<FileLock>> {
    // `None`: the bound is past the end of the clock, so no deadline exists.
    let deadline = Instant::now().checked_add(bound);
    let mode = if shared { Mode::Shared } else { Mode::Exclusive };
    let mut f = f;
    loop {
        match FileLock::try_lock(f, mode) {
            Ok(l) => return Ok(Some(l)),
            Err(NotLocked { error: TryLockError::Error(e), .. }) => return Err(e),
            Err(NotLocked { file, error: TryLockError::WouldBlock }) => {
                if deadline.is_some_and(|d| Instant::now() >= d) {
                    return Ok(None);
                }
                std::thread::sleep(LOCK_POLL);
                f = file;
            }
        }
    }
}

/// Each workspace of the state directory with the result of its read, in id order: a state that cannot be read
/// does not hide the others. A directory whose name is not a workspace id, and one with no `workspace.json`, is
/// not a workspace.
pub fn list_all(paths: &Paths) -> Vec<(String, Result<Workspace, StateError>)> {
    let Ok(entries) = fs::read_dir(paths.workspaces_dir()) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| valid_ws_id(name))
        .collect();
    ids.sort();
    ids.into_iter().filter_map(|id| Store::open(paths, &id).read().transpose().map(|r| (id, r))).collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn handoff_state_keeps_launch_and_override_distinct_and_reads_old_state() {
        let mut member = MemberRecord::new(zygo_core::Agent::DEFAULT);
        let old = serde_json::to_value(&member).unwrap();
        let restored: MemberRecord = serde_json::from_value(old).unwrap();
        assert_eq!(restored.launch.handoff, None);
        assert_eq!(restored.launch.pane_handoff, None);
        assert_eq!(restored.handoff, None);

        member.launch.pane_handoff = Some("200k".into());
        member.launch.handoff = Some("100k".into());
        member.handoff = Some("off".into());
        let restored: MemberRecord = serde_json::from_value(serde_json::to_value(&member).unwrap()).unwrap();
        assert_eq!(restored.launch.pane_handoff.as_deref(), Some("200k"));
        assert_eq!(restored.launch.handoff.as_deref(), Some("100k"));
        assert_eq!(restored.handoff.as_deref(), Some("off"));
    }

    /// A child process held before its exec: from its fork it holds a copy of each descriptor of this process. No sleep.
    struct ExecWindow {
        go: Option<std::io::PipeWriter>,
        spawner: Option<std::thread::JoinHandle<std::process::ExitStatus>>,
        _one: OneWindow,
    }

    /// One open window at a time in this process: two children that wait at once would each hold a copy of the other's
    /// `go` write end, so neither read of `go` would end. Released after the window's child was joined.
    struct OneWindow;

    static WINDOW: (std::sync::Mutex<bool>, std::sync::Condvar) = (std::sync::Mutex::new(false), std::sync::Condvar::new());

    impl OneWindow {
        fn take() -> OneWindow {
            let mut open = WINDOW.0.lock().unwrap_or_else(|e| e.into_inner());
            while *open {
                open = WINDOW.1.wait(open).unwrap_or_else(|e| e.into_inner());
            }
            *open = true;
            OneWindow
        }
    }

    impl Drop for OneWindow {
        fn drop(&mut self) {
            *WINDOW.0.lock().unwrap_or_else(|e| e.into_inner()) = false;
            WINDOW.1.notify_all();
        }
    }

    impl ExecWindow {
        /// Spawns `/bin/sh -c 'exit 0'` from another thread, with a `pre_exec` that closes each fd of `close_in_child`
        /// and its copy of the write end of `go`, writes one byte to `ready` and reads `go`; returns when `ready` gave its
        /// byte (a failed spawn ends that read with EOF).
        fn open(close_in_child: &[std::os::fd::RawFd]) -> ExecWindow {
            use std::io::Read;
            use std::os::fd::AsRawFd;
            use std::os::unix::process::CommandExt;
            let one = OneWindow::take();
            let (mut ready_r, ready_w) = std::io::pipe().unwrap();
            let (go_r, go_w) = std::io::pipe().unwrap();
            let (ready_fd, go_fd, go_w_fd) = (ready_w.as_raw_fd(), go_r.as_raw_fd(), go_w.as_raw_fd());
            let close = close_in_child.to_vec();
            let mut c = std::process::Command::new("/bin/sh");
            c.args(["-c", "exit 0"]);
            // SAFETY: the closure calls only `close`, `write` and `read`, which are async-signal-safe, on descriptors that
            // stay open in the child until its `exec`; it allocates nothing.
            unsafe {
                c.pre_exec(move || {
                    for &fd in &close {
                        libc::close(fd);
                    }
                    // The child's copy of the write end of `go` closes, so its read ends when the test closes `go`.
                    libc::close(go_w_fd);
                    let b = [1u8];
                    libc::write(ready_fd, b.as_ptr().cast(), 1);
                    let mut g = [0u8];
                    libc::read(go_fd, g.as_mut_ptr().cast(), 1);
                    Ok(())
                });
            }
            // The spawner owns the ends the child uses and closes them when `spawn` returns, so a failed spawn ends the
            // read of `ready` with EOF.
            let spawner = std::thread::spawn(move || {
                let child = c.spawn();
                drop((ready_w, go_r));
                child.expect("spawn /bin/sh").wait().expect("wait for the child")
            });
            // From here a panic drops the window: `go` closes and the spawner is joined.
            let w = ExecWindow { go: Some(go_w), spawner: Some(spawner), _one: one };
            let mut b = [0u8];
            ready_r.read_exact(&mut b).expect("the child waits before its exec");
            w
        }

        /// Closes `go` (the child execs and exits), joins, and asserts the child's exit status is success.
        fn close(mut self) {
            drop(self.go.take());
            let status = self.spawner.take().expect("the spawner").join().expect("the spawner thread");
            assert!(status.success(), "the child exits 0: {status:?}");
        }
    }

    impl Drop for ExecWindow {
        /// On a panic: closes `go` and joins, ignoring the result, so no test leaves a child or hangs.
        fn drop(&mut self) {
            drop(self.go.take());
            if let Some(s) = self.spawner.take() {
                let _ = s.join();
            }
        }
    }

    /// True when a second handle's exclusive fs4 `try_lock` on `p` gets `WouldBlock`; a lock it gets is unlocked, and the
    /// handle closes, before the return.
    fn held(p: &std::path::Path) -> bool {
        let f = std::fs::File::open(p).unwrap_or_else(|e| panic!("open {}: {e}", p.display()));
        match fs4::FileExt::try_lock(&f) {
            Ok(()) => {
                fs4::FileExt::unlock(&f).unwrap();
                false
            }
            Err(fs4::TryLockError::WouldBlock) => true,
            Err(fs4::TryLockError::Error(e)) => panic!("try_lock {}: {e}", p.display()),
        }
    }

    #[test] // AU83, §4 C11: the check that locks a free op.lock releases it
    fn op_lock_free_frees_the_lock_it_probed_while_a_spawning_child_holds_a_copy() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        let paths = Paths {
            config_file: p.join("config.toml"),
            cache_dir: p.join("cache"),
            data_dir: p.join("data"),
            sessions_dir: p.join("cache/sessions"),
            marketplaces_dir: p.join("cache/marketplaces"),
            plugin_store: p.join("data/plugins"),
            approvals_file: p.join("data/approvals.toml"),
            usage_db: p.join("data/usage.db"),
        };
        let store = Store::open(&paths, "0123456789abcdef");
        // Makes `op.lock`; the drop frees it.
        drop(store.op_lock().unwrap());
        let op = store.dir().join(OP_LOCK_FILE);
        let mut w = None;
        let free = store.op_lock_free_with(&mut || {
            assert!(held(&op), "op_lock_free must hold op.lock while it probes");
            w = Some(ExecWindow::open(&[]));
        });
        assert!(free, "a free op.lock reads free");
        let after = !held(&op);
        w.expect("the check probed").close();
        assert!(after, "op.lock is still held through the child's copy of the check's descriptor");
    }
}
