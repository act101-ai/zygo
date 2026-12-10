//! The data registry of the feature modules (host contract design HC§6.1, lower layer; HC§6.2): the module kind
//! `Module`, `Module::ALL` and `Module::spec()`, which gives each module's descriptor (`ModuleSpec`), the declaration
//! types (with the segment declaration `SegDecl` of status line design SL§6.1), the order lists (`order`, with the four
//! segment lists and `segment_faults`), `declared`, `owner`, `segments`, `segment` and `spec_faults`, and the gate
//! (HC§6.3): `Toggles` and `HostCtx`. `FromStr`, `as_str` and `Display` are built from the descriptors. Only this folder matches on the kind (HC§6.7 rule 4). The per-module files are private:
//! their descriptors are reached through `Module::spec()`.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use crate::client::ClientSpec;

mod base;
mod compact_tool;
mod gate;
mod lead_edit;
mod mail;
mod plan;
mod results;
mod statusline;
mod work_units;
mod workspace;
mod workspace_tool;

pub mod order;

pub use gate::{HostCtx, Toggles};

/// A feature module (HC§6.2). The field and its type `Kind` are private to this module, and `PartialEq` and `Eq` are
/// written by hand, not derived, so `Module` is not structural-match.
///
/// Among the constructs the compiler refuses outside this module, four are proved by `compile_fail` blocks below, each
/// next to a twin that compiles and differs only in that construct (HC§6.11, acceptance item 12): a variant path (pair
/// 1 proves the refusal for a variant path, `Module::Mail`), a read of the field (`m.0`), a construction (`Module(..)`)
/// and a constant of type `Module` used as a pattern. The field-read and construction blocks fail because the field or
/// its type `Kind` is private. The compiler also refuses, with no block here, the tuple-struct pattern `Module(..)`
/// (E0532), the braced field pattern `Module { 0: _ }` and the braced construction `Module { 0: any() }` (E0451) and a
/// path into the private `Kind` (E0603).
///
/// Rustdoc is the only source of truth for which blocks run: 4 `compile fail` and 5 plain doc-tests here. A doc-comment
/// edit that changes that count is caught only by the review gate and by CI, which runs the doc-tests.
///
/// The compiler does not refuse a value comparison or a read of a module's data: `m == Module::ALL[0]`, the place of a
/// module in `Module::ALL`, and a read of `as_str()`, the `Debug` text or the `spec()` fields all compile. There is no
/// public per-module constant. The node review gate is the control for these (HC§6.11). A module comes from
/// `Module::ALL`, from its id (`FromStr`) or from a value that holds one.
///
/// `Module::ALL` holds each module once, in the order of the macro call, and `Debug` prints the kind's name:
///
/// ```
/// use zygo_core::module::Module;
///
/// assert_eq!(Module::ALL.map(|m| m.as_str()), ["base", "results", "statusline"]);
/// assert_eq!(Module::ALL.map(|m| m.as_str().parse::<Module>().unwrap()), Module::ALL);
/// assert_ne!(Module::ALL[0], Module::ALL[1]);
/// assert_eq!(
///     Module::ALL.map(|m| format!("{m:?}")),
///     ["Base", "Results", "Statusline"]
/// );
/// ```
///
/// A variant path does not compile outside this module (E0599: no associated item `Mail`):
///
/// ```compile_fail,E0599
/// use zygo_core::module::Module;
///
/// let _ = Module::Mail;
/// ```
///
/// A module taken from `Module::ALL` compiles:
///
/// ```
/// use zygo_core::module::Module;
///
/// let _ = Module::ALL[2];
/// ```
///
/// A read of the field does not compile outside this module (E0616: the field or its type `Kind` is private):
///
/// ```compile_fail,E0616
/// use zygo_core::module::Module;
///
/// fn is_any(m: Module) -> bool {
///     match m.0 {
///         _ => true,
///     }
/// }
///
/// let _ = is_any(Module::ALL[0]);
/// ```
///
/// The same match on the module compiles:
///
/// ```
/// use zygo_core::module::Module;
///
/// fn is_any(m: Module) -> bool {
///     match m {
///         _ => true,
///     }
/// }
///
/// let _ = is_any(Module::ALL[0]);
/// ```
///
/// A construction does not compile outside this module (E0423: the tuple struct has a private field):
///
/// ```compile_fail,E0423
/// use zygo_core::module::Module;
///
/// fn any<T>() -> T {
///     unreachable!()
/// }
///
/// fn _make() -> Module {
///     Module(any())
/// }
/// ```
///
/// The same function without the construction compiles:
///
/// ```
/// use zygo_core::module::Module;
///
/// fn any<T>() -> T {
///     unreachable!()
/// }
///
/// fn _make() -> Module {
///     any()
/// }
/// ```
///
/// A constant of type `Module` is not a pattern (`Module` does not derive `PartialEq`, so it is not structural-match):
///
/// ```compile_fail
/// use zygo_core::module::Module;
///
/// const B: Module = Module::ALL[0];
/// const X: Module = Module::ALL[1];
///
/// fn which(m: Module) -> u8 {
///     match m {
///         B => 0,
///         X => 1,
///         _ => 2,
///     }
/// }
///
/// let _ = which(Module::ALL[0]);
/// ```
///
/// The same constants compared with `==` in guards compile:
///
/// ```
/// use zygo_core::module::Module;
///
/// const B: Module = Module::ALL[0];
/// const X: Module = Module::ALL[1];
///
/// fn which(m: Module) -> u8 {
///     match m {
///         m if m == B => 0,
///         m if m == X => 1,
///         _ => 2,
///     }
/// }
///
/// let _ = which(Module::ALL[0]);
/// ```
#[derive(Clone, Copy)]
pub struct Module(Kind);

/// Compares the private kinds. Written by hand, not derived, so a constant of type `Module` cannot be a pattern.
impl PartialEq for Module {
    fn eq(&self, other: &Module) -> bool {
        self.0 == other.0
    }
}

impl Eq for Module {}

/// Declares the private `enum Kind`, `Module::ALL` and `Module::COUNT` from one list, so `ALL` holds each kind once.
macro_rules! modules {
    ($($(#[$m:meta])* $v:ident),+ $(,)?) => {
        /// The module kinds. Private: the only matches on it are in the `module` folder (HC§6.7 rule 4).
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum Kind {
            $($(#[$m])* $v,)+
        }

        impl Module {
            /// The number of modules.
            pub const COUNT: usize = [$(stringify!($v)),+].len();
            /// Every module, in id order of the macro call.
            pub const ALL: [Module; Module::COUNT] = [$(Module(Kind::$v)),+];
        }
    };
}

modules! { Base, Results, Statusline }

/// The id of each module of `Module::ALL`, in that order, read from the descriptors when the crate compiles.
static IDS: [&str; Module::COUNT] = {
    let mut ids = [""; Module::COUNT];
    let mut i = 0;
    while i < Module::COUNT {
        ids[i] = Module::ALL[i].spec().id;
        i += 1;
    }
    ids
};

impl Module {
    /// This module's descriptor.
    pub const fn spec(self) -> &'static ModuleSpec {
        match self.0 {
            Kind::Base => &base::SPEC,
            Kind::Results => &results::SPEC,
            Kind::Statusline => &statusline::SPEC,
        }
    }

    /// The position of this module in `ALL`; the exhaustive match makes a new variant name its place.
    const fn index(self) -> usize {
        match self.0 {
            Kind::Base => 0,
            Kind::Results => 1,
            Kind::Statusline => 2,
        }
    }

    /// The module id (`ModuleSpec::id`).
    pub fn as_str(&self) -> &'static str {
        self.spec().id
    }

    /// The module of `Module::ALL` whose descriptor id is `s`.
    fn from_id(s: &str) -> Option<Module> {
        Module::ALL.into_iter().find(|m| m.spec().id == s)
    }
}

// Each variant of `ALL` sits at its own index, checked when the crate compiles.
const _: () = {
    let mut i = 0;
    while i < Module::ALL.len() {
        assert!(Module::ALL[i].index() == i);
        i += 1;
    }
};

/// The kind's name (`Base`, `Results`, `WorkUnits`, `Statusline`, `Plan`, `LeadEdit`).
impl fmt::Debug for Module {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl fmt::Display for Module {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Module {
    type Err = anyhow::Error;
    /// The module of `Module::ALL` whose id is `s`.
    fn from_str(s: &str) -> anyhow::Result<Self> {
        match Module::from_id(s) {
            Some(m) => Ok(m),
            None => {
                let (last, rest) = IDS.split_last().expect("at least one module");
                anyhow::bail!("unknown module `{s}` ({} or {last})", rest.join(", "))
            }
        }
    }
}

/// The descriptor of one module (HC§6.2): its id, its toggle, its gate and its declarations of each kind.
#[derive(Debug)]
pub struct ModuleSpec {
    /// The module id; for a module with a toggle key, the key (HC-D7).
    pub id: &'static str,
    /// How the module is turned on and off (HC§6.2 rule 2).
    pub toggle: Toggle,
    /// The gate of the whole module (HC§6.3).
    pub gate: Gate,
    /// The MCP tools.
    pub tools: &'static [ToolDecl],
    /// The hooks.
    pub hooks: &'static [HookDecl],
    /// The setting verbs.
    pub verbs: &'static [VerbDecl],
    /// The status line segments (SL§6.1).
    pub segments: &'static [SegDecl],
    /// The sentences of the session text.
    pub sentences: &'static [SentenceDecl],
    /// The `zygo doctor` checks.
    pub doctor_checks: &'static [Decl],
    /// The config checks.
    pub config_checks: &'static [Decl],
    /// The guards.
    pub guards: &'static [GuardDecl],
    /// The usage metrics.
    pub metrics: &'static [MetricDecl],
}

/// One declared contribution: its name, unique in its kind, and its gate (HC§6.2).
#[derive(Debug, Clone, Copy)]
pub struct Decl {
    pub name: &'static str,
    pub gate: Gate,
}

/// One declared hook. The gate applies at a listing only (HC§6.3); the deadline is recorded, not applied (HC§6.5).
#[derive(Debug, Clone, Copy)]
pub struct HookDecl {
    pub name: &'static str,
    pub gate: Gate,
    /// The hook reads its input from stdin (the value of `TABLE`).
    pub reads_stdin: bool,
    /// The bound of the hook's run; `None`: no bound.
    pub deadline: Option<Duration>,
    /// The id of the capability that grades the client support of the hook (FM§6.14).
    pub capability: &'static str,
}

/// One declared MCP tool (FM§6.2).
#[derive(Debug, Clone, Copy)]
pub struct ToolDecl {
    pub name: &'static str,
    pub gate: Gate,
    /// The tool-bound hook call (FM§6.6); `None`: no hook runs before the tool.
    pub before: Option<HookCall>,
    /// The criterion id that grades the listing of the tool (FM§6.14).
    pub listed: &'static str,
}

/// A hook and the event that it gets, called before a tool (FM§6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookCall {
    pub hook: &'static str,
    pub event: &'static str,
}

/// One declared setting verb (FM§6.7). The gate does not apply to a verb (HC§6.3).
#[derive(Debug, Clone, Copy)]
pub struct VerbDecl {
    pub name: &'static str,
    pub gate: Gate,
    /// The id of the capability that grades the client support of the verb (FM§6.14).
    pub capability: &'static str,
}

/// One declared sentence of the session text (FM§6.8).
#[derive(Debug, Clone, Copy)]
pub struct SentenceDecl {
    pub name: &'static str,
    pub gate: Gate,
    /// The id of the capability that grades the client support of the sentence (FM§6.14).
    pub capability: &'static str,
}

/// One declared guard (FM§6.10).
#[derive(Debug, Clone, Copy)]
pub struct GuardDecl {
    pub name: &'static str,
    pub gate: Gate,
    /// The id of the capability that grades the client support of the guard (FM§6.14).
    pub capability: &'static str,
}

/// One declared status line segment (SL§6.1). The hook applies no segment gate (SL-D2); `pinned`: never removed for
/// width.
#[derive(Debug, Clone, Copy)]
pub struct SegDecl {
    pub name: &'static str,
    pub gate: Gate,
    /// The line of the segment.
    pub line: Line,
    /// The segment is never removed for width.
    pub pinned: bool,
    /// The color slots of the segment, with their default values.
    pub slots: &'static [Slot],
    /// The id of the capability that grades the client support of the segment (FM§6.14).
    pub capability: &'static str,
}

/// A line of the status line (SL§6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    One,
    Two,
}

/// A color slot of a segment and its default: a color value of SL§6.4, as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub name: &'static str,
    pub default: &'static str,
}

/// A declaration with a name and a gate, of any kind but a metric.
trait Declared {
    fn name(&self) -> &'static str;
    fn gate(&self) -> &Gate;
}

macro_rules! declared_types {
    ($($t:ty),+ $(,)?) => {
        $(impl Declared for $t {
            fn name(&self) -> &'static str {
                self.name
            }
            fn gate(&self) -> &Gate {
                &self.gate
            }
        })+
    };
}

declared_types! { Decl, ToolDecl, HookDecl, VerbDecl, SegDecl, SentenceDecl, GuardDecl }

/// One declared usage metric (HC§6.2).
#[derive(Debug, Clone, Copy)]
pub struct MetricDecl {
    pub name: &'static str,
    pub label: &'static str,
    pub unit: Unit,
}

/// The unit of a metric.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Count,
    Tokens,
    Usd,
}

/// When a module or a declaration is active (HC§6.3).
#[derive(Debug, Clone, Copy)]
pub struct Gate {
    /// The clients for which it applies.
    pub clients: Clients,
    /// The facts of the launch that it needs.
    pub needs: &'static [Need],
    /// The ids of other modules that must be on.
    pub also: &'static [&'static str],
    /// When it is listed.
    pub listed: Listed,
}

/// The clients of a gate (HC§6.3).
#[derive(Debug, Clone, Copy)]
pub enum Clients {
    /// Each client.
    All,
    /// Each client whose descriptor gives true.
    Fact(fn(&ClientSpec) -> bool),
}

/// A fact of the launch that a gate needs (HC§6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    SessionDir,
    View,
    Member,
    PaneMember,
    Lead,
}

/// When a gated contribution is listed (HC§6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listed {
    WhenActive,
    WhenSupported,
}

/// How a module is turned on and off (HC§6.2 rule 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    /// No toggle: the module is always on.
    Always,
    /// The `[features]` key of the module.
    Key(ToggleKey),
}

/// The `[features]` key of a module and where it can be set (HC§6.2 rule 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToggleKey {
    /// The `[features]` key.
    pub key: &'static str,
    /// The built-in default.
    pub default: bool,
    /// A profile can set it.
    pub profile: bool,
    /// How the copy in the session view is used.
    pub view: ViewUse,
    /// A session override can set it.
    pub session: bool,
}

/// How the copy of a toggle in the session view is used (HC§6.2 rule 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewUse {
    /// The view holds no copy.
    No,
    /// The view value replaces the config value.
    Replaces,
    /// The config value and the view value must both be on.
    Both,
}

/// The `[features]` keys of the modules that moved out of the binary into a plugin of the default set (plugin host
/// design PH§6.13, D21). Each keeps its default and its sources; it gates the contributions of the plugin whose
/// manifest names it as `toggle`. No module of `Module::ALL` has one of these keys.
pub static PLUGIN_TOGGLES: [ToggleKey; 4] = [compact_tool::TOGGLE, mail::TOGGLE, workspace_tool::TOGGLE, work_units::TOGGLE];

/// Each `[features]` key: the key of each module of `Module::ALL` that has one, in that order, then each key of
/// [`PLUGIN_TOGGLES`] in its order.
pub fn toggle_keys() -> Vec<ToggleKey> {
    Module::ALL
        .iter()
        .filter_map(|m| match m.spec().toggle {
            Toggle::Key(k) => Some(k),
            Toggle::Always => None,
        })
        .chain(PLUGIN_TOGGLES)
        .collect()
}

/// The `[features]` key `key` of [`toggle_keys`].
pub fn toggle_key(key: &str) -> Option<ToggleKey> {
    toggle_keys().into_iter().find(|k| k.key == key)
}

/// The tools of the plugins of the default set that moved out of a module (plugin host design PH§6.13), each with
/// the id of that module. A `tool_calls` row of such a tool keeps that id (HC§6.9).
pub static PLUGIN_TOOLS: [(&str, &str); 8] = [
    (tools::COMPACT, compact_tool::TOGGLE.key),
    (tools::WORK_BEGIN, work_units::TOGGLE.key),
    (tools::WORK_VERDICT, work_units::TOGGLE.key),
    (tools::PLAN_STATUS, plan::ID),
    (mail::SEND, mail::TOGGLE.key),
    (mail::READ, mail::TOGGLE.key),
    (mail::LIST, mail::TOGGLE.key),
    (workspace_tool::DOWN, workspace_tool::TOGGLE.key),
];

/// The module id of a `tool_calls` row of the tool `name`: the id of the module that declares it, else the id of the
/// module that the plugin tool moved out of ([`PLUGIN_TOOLS`]). `None` for any other name.
pub fn tool_row_module(name: &str) -> Option<&'static str> {
    owner(Contribution::Tool, name).map(|m| m.as_str()).or_else(|| PLUGIN_TOOLS.iter().find(|(t, _)| *t == name).map(|(_, m)| *m))
}

/// The name of the first-party plugin that owns the [`PLUGIN_TOOLS`] tool `name`.
pub fn first_party_owner(name: &str) -> Option<&'static str> {
    match name {
        tools::COMPACT => Some("zygo-compact"),
        tools::WORK_BEGIN | tools::WORK_VERDICT | tools::PLAN_STATUS => Some("zygo-work"),
        mail::SEND | mail::READ | mail::LIST => Some("zygo-mail"),
        workspace_tool::DOWN => Some("zygo-workspace"),
        _ => None,
    }
}

/// The name of the first-party plugin that owns the CLI verb `name`, whichever plugins are installed: `mail` belongs to
/// `zygo-mail` (D64). `None` for any other verb.
pub fn first_party_verb_owner(name: &str) -> Option<&'static str> {
    match name {
        "mail" => Some(mail::PLUGIN),
        _ => None,
    }
}

/// The module of a `tool_calls` row of the call of tool `name` by the plugin labelled `label` (`None`: no plugin).
/// `first_party` is the name of that plugin when the host verified its first-party identity (a pinned or legacy
/// digest, not the label text), else `None`. A tool that a module declares keeps that module. A [`PLUGIN_TOOLS`] tool
/// keeps its module only for the verified first-party plugin that owns it; the tool of any other plugin is counted
/// under that plugin's label (D7). `None` when there is no module and no label.
pub fn tool_call_module(name: &str, label: Option<&str>, first_party: Option<&str>) -> Option<String> {
    if owner(Contribution::Tool, name).is_some() {
        return tool_row_module(name).map(String::from);
    }
    match label {
        None => tool_row_module(name).map(String::from),
        Some(_) if first_party.is_some() && first_party_owner(name) == first_party => tool_row_module(name).map(String::from),
        Some(l) => Some(l.to_string()),
    }
}

/// The open gate: each client, no need, no other module, listed when active.
pub const OPEN: Gate = Gate { clients: Clients::All, needs: &[], also: &[], listed: Listed::WhenActive };

/// The tool names and the server name that code outside `crates/zygo-mcp/src/tools/` must name (HC§6.11).
pub mod tools {
    /// The name of zygo's MCP server (FM§6.5).
    pub const SERVER: &str = "zygo";
    /// The tool of the plugin `zygo-compact` (plugin host design PH§6.1): the proxy sees its calls (§10.2.3 trigger 2),
    /// and zygo lists it only to a client whose descriptor has `lists_compact_tool`.
    pub const COMPACT: &str = "compact";
    /// The first tool of the `work_units` module.
    pub const WORK_BEGIN: &str = "work_begin";
    /// The second tool of the `work_units` module.
    pub const WORK_VERDICT: &str = "work_verdict";
    /// The tool of the `plan` module (SL-D11, FM-D2).
    pub const PLAN_STATUS: &str = "plan_status";
}

/// Declares `enum Contribution` and the private `KINDS` from one list, so `KINDS` holds each kind once and a kind
/// cannot exist outside `KINDS`.
macro_rules! contributions {
    ($($v:ident),+ $(,)?) => {
        /// A kind of contribution that a module declares (HC§6.2).
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Contribution {
            $($v,)+
        }

        /// Each kind of contribution, in declaration order of `Contribution`.
        const KINDS: [Contribution; [$(stringify!($v)),+].len()] = [$(Contribution::$v),+];
    };
}

contributions! { Tool, Hook, Verb, Segment, Sentence, DoctorCheck, ConfigCheck, Guard, Metric }

impl Contribution {
    /// The position of this kind in `KINDS`; the exhaustive match makes a new variant name its place.
    const fn index(self) -> usize {
        match self {
            Contribution::Tool => 0,
            Contribution::Hook => 1,
            Contribution::Verb => 2,
            Contribution::Segment => 3,
            Contribution::Sentence => 4,
            Contribution::DoctorCheck => 5,
            Contribution::ConfigCheck => 6,
            Contribution::Guard => 7,
            Contribution::Metric => 8,
        }
    }

    /// The word of this kind in a fault text.
    const fn word(self) -> &'static str {
        match self {
            Contribution::Tool => "tool",
            Contribution::Hook => "hook",
            Contribution::Verb => "verb",
            Contribution::Segment => "segment",
            Contribution::Sentence => "sentence",
            Contribution::DoctorCheck => "doctor check",
            Contribution::ConfigCheck => "config check",
            Contribution::Guard => "guard",
            Contribution::Metric => "metric",
        }
    }
}

// Each kind of `KINDS` sits at its own index, checked when the crate compiles.
const _: () = {
    let mut i = 0;
    while i < KINDS.len() {
        assert!(KINDS[i].index() == i);
        i += 1;
    }
};

/// The names that `spec` declares of `kind`, in declaration order.
fn names(spec: &ModuleSpec, kind: Contribution) -> Vec<&'static str> {
    match kind {
        Contribution::Metric => spec.metrics.iter().map(|m| m.name).collect(),
        _ => gates(spec, kind).into_iter().map(|(n, _)| n).collect(),
    }
}

/// The name and the gate of each declaration of `kind` in `spec`, in declaration order. A metric has no gate.
fn gates(spec: &ModuleSpec, kind: Contribution) -> Vec<(&'static str, &'static Gate)> {
    fn decls<D: Declared>(d: &'static [D]) -> Vec<(&'static str, &'static Gate)> {
        d.iter().map(|d| (d.name(), d.gate())).collect()
    }
    match kind {
        Contribution::Tool => decls(spec.tools),
        Contribution::Hook => decls(spec.hooks),
        Contribution::Verb => decls(spec.verbs),
        Contribution::Segment => decls(spec.segments),
        Contribution::Sentence => decls(spec.sentences),
        Contribution::DoctorCheck => decls(spec.doctor_checks),
        Contribution::ConfigCheck => decls(spec.config_checks),
        Contribution::Guard => decls(spec.guards),
        Contribution::Metric => Vec::new(),
    }
}

/// The declared names of `kind`, in `Module::ALL` order and then in declaration order; the declarations of
/// [`PLUGIN_DECLS`] follow the module named with them. For segments, the order of [`segments`]: the segments of
/// [`PLUGIN_SEGMENTS`] are declared too.
pub fn declared(kind: Contribution) -> Vec<&'static str> {
    match kind {
        Contribution::Segment => segments().into_iter().map(|(_, d)| d.name).collect(),
        _ => Module::ALL
            .iter()
            .flat_map(|m| {
                let moved = PLUGIN_DECLS.iter().filter(move |(after, _)| *after == m.as_str()).flat_map(move |(_, s)| names(s, kind));
                names(m.spec(), kind).into_iter().chain(moved)
            })
            .collect(),
    }
}

/// Each declaration of `kind` with its module and its gate, in [`declared`] order; a declaration of [`PLUGIN_DECLS`]
/// has `base`, as in [`gate_of`]. A metric has no gate: empty.
pub(crate) fn declared_gates(kind: Contribution) -> Vec<(Module, &'static str, &'static Gate)> {
    Module::ALL
        .into_iter()
        .flat_map(|m| {
            let own = gates(m.spec(), kind).into_iter().map(move |(n, g)| (m, n, g));
            let moved = PLUGIN_DECLS
                .iter()
                .filter(move |(after, _)| *after == m.as_str())
                .flat_map(move |(_, s)| gates(s, kind).into_iter().map(|(n, g)| (Module(Kind::Base), n, g)));
            own.chain(moved)
        })
        .collect()
}

/// The declarations of the plugins of the default set that moved out of a module that is no longer a module (plugin
/// host design PH§6.13; PH-23, PH-24), each descriptor with the id of the module of `Module::ALL` it follows in
/// [`declared`] order: the place of the former module. The module of `Module::ALL` declares none of them ([`owner`]
/// is `None`); [`plugin_owner`] gives the id of the descriptor, and [`gate_of`] gives the declared gate with `base`, whose
/// module gate (the open gate) is the former module's. The former modules `plan` and `lead_edit` were always on. The
/// former module `work_units` had the toggle `work_units`, which is now a key of [`PLUGIN_TOGGLES`]: each of its
/// declarations has `also: ["work_units"]` (each metric is not gated). The places keep the order of SL§6.1 and of
/// each order list: `work_units` after `results`; `plan`, the declarations of `zygo-workspace` and `lead_edit` after
/// `statusline`.
pub static PLUGIN_DECLS: [(&str, &ModuleSpec); 4] =
    [("results", &work_units::SPEC), ("statusline", &plan::SPEC), ("statusline", &workspace::SPEC), ("statusline", &lead_edit::SPEC)];

/// The plugin of [`PLUGIN_DECLS`] that declares `name` of `kind`; `None` for any other name.
pub fn plugin_owner(kind: Contribution, name: &str) -> Option<&'static str> {
    PLUGIN_DECLS.iter().find(|(_, s)| names(s, kind).contains(&name)).map(|(_, s)| s.id)
}

/// The module of `Module::ALL` that declares `name` of `kind`.
pub fn owner(kind: Contribution, name: &str) -> Option<Module> {
    Module::ALL.into_iter().find(|m| names(m.spec(), kind).contains(&name))
}

/// The module of `Module::ALL` that declares `name` of `kind`, and the gate of that declaration; for a declaration of
/// [`PLUGIN_DECLS`], `base` and its gate. `None` for a metric (it has no gate) and for a name that is not declared. The gate is the gate of the declaration only: the module gate
/// and the module toggle are not included (see `Module::spec().gate`).
pub fn gate_of(kind: Contribution, name: &str) -> Option<(Module, &'static Gate)> {
    Module::ALL
        .into_iter()
        .find_map(|m| gates(m.spec(), kind).into_iter().find(|(n, _)| *n == name).map(|(_, g)| (m, g)))
        .or_else(|| PLUGIN_DECLS.iter().find_map(|(_, s)| gates(s, kind).into_iter().find(|(n, _)| *n == name).map(|(_, g)| (Module(Kind::Base), g))))
}

/// The declaration of the tool `name` in `Module::ALL`, else in [`PLUGIN_DECLS`].
pub fn tool_decl(name: &str) -> Option<&'static ToolDecl> {
    Module::ALL.iter().map(|m| m.spec()).chain(PLUGIN_DECLS.iter().map(|(_, s)| *s)).flat_map(|s| s.tools).find(|t| t.name == name)
}

/// The declarer of a segment: a module of `Module::ALL`, or a plugin of the default set whose segments moved out of a
/// module ([`PLUGIN_SEGMENTS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegOwner {
    Module(Module),
    /// The name of the plugin.
    Plugin(&'static str),
}

/// The segments of the plugins of the default set that moved out of a module (plugin host design PH§6.13, D31):
/// each entry is the plugin, the id of the module the segments moved out of, and their declarations. The plugin gives
/// their text; the frame keeps their declarations (names, line, pinned flag, color slots), because the layout and drop
/// checks, the color settings and the drop rule read them without a plugin (SL§6.1, SL§6.3, SL§6.4).
///
/// The segments `name` and `mail` of the plugin `zygo-mail` (PH-21) moved out of the module `mail`, which is no
/// longer a module; they follow the segments of `statusline` before those of `zygo-hud`, so the order of SL§6.1 holds
/// (`trimmed`, `name`, `mail`, `phase`, ...). The nine line 2 segments of the plugin `zygo-work` (PH-24) moved out of
/// the module `plan`, which is no longer a module; they follow those of `zygo-hud`, last, as `plan` followed
/// `statusline`.
pub static PLUGIN_SEGMENTS: [(&str, &str, &[SegDecl]); 3] = [
    (mail::PLUGIN, "statusline", &mail::SEGMENTS),
    (statusline::HUD_PLUGIN, "statusline", &statusline::HUD_SEGMENTS),
    (plan::PLUGIN, "statusline", &plan::SEGMENTS),
];

/// The plugin of [`PLUGIN_SEGMENTS`] that gives the segment `name`; `None` for any other name.
pub fn segment_plugin(name: &str) -> Option<&'static str> {
    PLUGIN_SEGMENTS.iter().find(|(_, _, decls)| decls.iter().any(|d| d.name == name)).map(|(p, _, _)| *p)
}

/// Each declared segment and its declarer, in `Module::ALL` order and then in declaration order (SL§6.1). The segments
/// of [`PLUGIN_SEGMENTS`] follow the segments of the module they moved out of, so the order of SL§6.1 holds.
pub fn segments() -> Vec<(SegOwner, &'static SegDecl)> {
    Module::ALL
        .into_iter()
        .flat_map(|m| {
            let own = m.spec().segments.iter().map(move |d| (SegOwner::Module(m), d));
            let moved = PLUGIN_SEGMENTS
                .iter()
                .filter(move |(_, from, _)| *from == m.as_str())
                .flat_map(|(plugin, _, decls)| decls.iter().map(move |d| (SegOwner::Plugin(plugin), d)));
            own.chain(moved)
        })
        .collect()
}

/// The declaration of the segment `name` in [`segments`].
pub fn segment(name: &str) -> Option<&'static SegDecl> {
    segments().into_iter().map(|(_, d)| d).find(|d| d.name == name)
}

/// Each value of `items` that occurs more than one time, in first-seen order, with its count.
fn repeats<'a>(items: impl IntoIterator<Item = &'a str>) -> Vec<(&'a str, usize)> {
    let mut seen: Vec<(&str, usize)> = Vec::new();
    for item in items {
        match seen.iter_mut().find(|(s, _)| *s == item) {
            Some((_, n)) => *n += 1,
            None => seen.push((item, 1)),
        }
    }
    seen.into_iter().filter(|(_, n)| *n > 1).collect()
}

/// The breaches of HC§6.2 rule 5 in `specs`, each text with its kind and its name: a name declared more than one time
/// in one kind; a module id or a toggle key of more than one module; an `also` entry that is not an id of `specs` nor
/// a key of [`PLUGIN_TOGGLES`], or is the module itself. One name in two kinds is not a fault. Also: a tool `before` whose hook is not a hook of
/// `specs` (FM§6.2, acceptance item 3), and a doctor check or a config check with `clients` that is not `All` or with a
/// need (FM§6.9, acceptance item 23), and a check of a module whose toggle is not `Always` or whose gate is not open
/// (HC-C1: the check stops with the module).
pub fn spec_faults(specs: &[&ModuleSpec]) -> Vec<String> {
    let mut faults = Vec::new();
    for kind in KINDS {
        let pairs: Vec<(&str, &str)> = specs.iter().flat_map(|s| names(s, kind).into_iter().map(move |n| (n, s.id))).collect();
        for (name, n) in repeats(pairs.iter().map(|(name, _)| *name)) {
            let ids: Vec<&str> = pairs.iter().filter(|(x, _)| *x == name).map(|(_, id)| *id).collect();
            faults.push(format!("{} {name}: declared {n} times ({})", kind.word(), ids.join(", ")));
        }
    }
    for (id, n) in repeats(specs.iter().map(|s| s.id)) {
        faults.push(format!("module id {id}: {n} modules have this id"));
    }
    let keys = specs.iter().filter_map(|s| match s.toggle {
        Toggle::Key(k) => Some(k.key),
        Toggle::Always => None,
    });
    for (key, n) in repeats(keys) {
        faults.push(format!("toggle key {key}: {n} modules have this key"));
    }
    let ids: Vec<&str> = specs.iter().map(|s| s.id).collect();
    // A key of `PLUGIN_TOGGLES` is the toggle of a plugin, not a module: the descriptor of the former module of that
    // key (`PLUGIN_DECLS`) names it in `also` (PH-24).
    let plugin_key = |x: &str| PLUGIN_TOGGLES.iter().any(|k| k.key == x);
    let also = |faults: &mut Vec<String>, what: &str, id: &str, gate: &Gate| {
        for x in gate.also {
            if *x == id && !plugin_key(x) {
                faults.push(format!("{what}: also {x} is the module itself"));
            } else if !ids.contains(x) && !plugin_key(x) {
                faults.push(format!("{what}: also {x} is not a module id"));
            }
        }
    };
    for s in specs {
        also(&mut faults, &format!("module {}", s.id), s.id, &s.gate);
        for kind in KINDS {
            for (name, gate) in gates(s, kind) {
                also(&mut faults, &format!("{} {name} of module {}", kind.word(), s.id), s.id, gate);
            }
        }
    }
    let hooks: Vec<&str> = specs.iter().flat_map(|s| s.hooks.iter().map(|h| h.name)).collect();
    for s in specs {
        for t in s.tools {
            if let Some(c) = t.before {
                if !hooks.contains(&c.hook) {
                    faults.push(format!("tool {} of module {}: before {} is not a declared hook", t.name, s.id, c.hook));
                }
            }
        }
    }
    for s in specs {
        // HC-C1: a check of a module stops when the module's toggle is off or its gate is closed, and no fault says so.
        let always_on =
            matches!(s.toggle, Toggle::Always) && matches!(s.gate.clients, Clients::All) && s.gate.needs.is_empty() && s.gate.also.is_empty();
        for kind in [Contribution::DoctorCheck, Contribution::ConfigCheck] {
            for (name, gate) in gates(s, kind) {
                let what = format!("{} {name} of module {}", kind.word(), s.id);
                if !always_on {
                    faults.push(format!("{what}: the module has a toggle or a gate, so the check stops with it"));
                }
                if !matches!(gate.clients, Clients::All) {
                    faults.push(format!("{what}: clients is not All"));
                }
                if !gate.needs.is_empty() {
                    faults.push(format!("{what}: needs {:?} (a check has no need)", gate.needs));
                }
            }
        }
    }
    faults
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_all_holds_each_variant_at_its_index() {
        fn at(k: Kind) -> usize {
            match k {
                Kind::Base => 0,
                Kind::Results => 1,
                Kind::Statusline => 2,
            }
        }
        for (i, m) in Module::ALL.iter().enumerate() {
            assert_eq!(at(m.0), i);
            assert_eq!(m.index(), i);
        }
    }

    #[test]
    fn module_all_len_is_the_variant_count() {
        assert_eq!(Module::ALL.len(), Module::COUNT);
        assert_eq!(Module::COUNT, 3);
        let mut seen = [false; Module::COUNT];
        for m in Module::ALL {
            assert!(!seen[m.index()], "{m:?} seen twice");
            seen[m.index()] = true;
        }
        assert!(seen.iter().all(|s| *s));
    }

    #[test]
    fn module_kinds_hold_each_contribution_at_its_index() {
        fn at(c: Contribution) -> usize {
            match c {
                Contribution::Tool => 0,
                Contribution::Hook => 1,
                Contribution::Verb => 2,
                Contribution::Segment => 3,
                Contribution::Sentence => 4,
                Contribution::DoctorCheck => 5,
                Contribution::ConfigCheck => 6,
                Contribution::Guard => 7,
                Contribution::Metric => 8,
            }
        }
        assert_eq!(KINDS.len(), 9);
        let mut seen = [false; 9];
        for (i, c) in KINDS.iter().enumerate() {
            assert_eq!(at(*c), i);
            assert_eq!(c.index(), i);
            assert!(!seen[c.index()], "{c:?} seen twice");
            seen[c.index()] = true;
        }
        assert!(seen.iter().all(|s| *s));
    }
}
