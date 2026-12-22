//! The data registry of the clients (K§6.1.1, lower layer): the client kind `Agent`, `Agent::ALL`,
//! `Agent::DEFAULT` and `Agent::spec()`, which gives each client's descriptor (`ClientSpec`, K§6.1.2).
//! `FromStr`, `as_str` and the serde form are built from the descriptors. The only matches on the kind are in the
//! `client` module tree; today, this file (not enforced by a check; the review gate covers it). The per-client files
//! are private, but `opencode`: it is `pub mod` because its parser functions (`subcommand`, `command_path`, the
//! `SUBCOMMANDS` and `STANDALONE` tables) are read from outside this crate by `zygo-launch` and `zygo` (D55 a). The rest of their
//! functions are reached through `Agent::spec()`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::hook::HookReply;

mod antigravity;
mod claude_code;
pub mod opencode;

/// A client (K§6.1.1). The field and its type `Kind` are private to this module, and `PartialEq` and `Eq` are
/// written by hand, not derived, so `Agent` is not structural-match.
///
/// Among the constructs the compiler refuses outside this module, four are proved by `compile_fail` blocks below, each
/// next to a twin that compiles and differs only in that construct (K§11 item 25): a variant path (pair 1 proves the
/// refusal for a variant path, `Agent::OpenCode`), a read of the field (`a.0`), a construction (`Agent(..)`) and a
/// constant of type `Agent` used as a pattern. The field-read and construction blocks fail because the field or its
/// type `Kind` is private. The `agent_doc_pairs` test is the lasting check: it pins each block and its twin in full,
/// and the `pub struct Agent(Kind);` line below; the grep for that line in CC-14's Acceptance is the same check at the
/// node. The compiler also refuses, with no block here, the tuple-struct pattern `Agent(..)` (E0532), the braced field
/// pattern `Agent { 0: _ }` and the braced construction `Agent { 0: any() }` (E0451) and a path into the private `Kind`
/// (E0603).
///
/// `agent_doc_pairs` reads this text, and rustdoc is the only source of truth for which blocks run. A doc-comment edit
/// that rustdoc reads differently from that text check is caught by the rustdoc count in CC-14's Acceptance at the node
/// (4 `compile fail` and 5 plain doc-tests here), and after that only by the review gate and by CI at delivery, which
/// runs the doc-tests.
///
/// The compiler does not refuse a value comparison or a read of a client's data: `a == Agent::DEFAULT`, the place of a
/// client in `Agent::ALL`, and a read of `as_str()`, the `Debug` text or the `spec()` fields all compile.
/// `Agent::DEFAULT` is the one public per-client constant today; it is a value, not a pattern. No check enforces that
/// it stays the only one. The node review gate is the control for these (K§6.1.4). A client comes from `Agent::ALL`,
/// from its id (`FromStr`, serde), from `Agent::DEFAULT` or from a value that holds one.
///
/// `Agent::ALL` holds each client once, in id order, and `Debug` prints the kind's name (K-D3):
///
/// ```
/// use zygo_core::Agent;
///
/// assert_eq!(Agent::ALL.map(|a| a.as_str()), ["agy", "claude-code", "opencode"]);
/// assert_eq!(Agent::ALL.map(|a| a.as_str().parse::<Agent>().unwrap()), Agent::ALL);
/// assert_ne!(Agent::ALL[0], Agent::ALL[1]);
/// assert_eq!(Agent::ALL.map(|a| format!("{a:?}")), ["Antigravity", "ClaudeCode", "OpenCode"]);
/// assert_eq!(format!("{:?}", Some(Agent::DEFAULT)), "Some(ClaudeCode)");
/// ```
///
/// A variant path does not compile outside this module:
///
/// ```compile_fail,E0599
/// use zygo_core::Agent;
///
/// let _ = Agent::OpenCode;
/// ```
///
/// A client taken from `Agent::ALL` compiles:
///
/// ```
/// use zygo_core::Agent;
///
/// let _ = Agent::ALL[1];
/// ```
///
/// A read of the field does not compile outside this module (the field or its type `Kind` is private):
///
/// ```compile_fail,E0616
/// use zygo_core::Agent;
///
/// fn is_any(a: Agent) -> bool {
///     match a.0 {
///         _ => true,
///     }
/// }
///
/// let _ = is_any(Agent::DEFAULT);
/// ```
///
/// The same match on the client compiles:
///
/// ```
/// use zygo_core::Agent;
///
/// fn is_any(a: Agent) -> bool {
///     match a {
///         _ => true,
///     }
/// }
///
/// let _ = is_any(Agent::DEFAULT);
/// ```
///
/// A construction does not compile outside this module (the field is private):
///
/// ```compile_fail,E0423
/// use zygo_core::Agent;
///
/// fn any<T>() -> T {
///     unreachable!()
/// }
///
/// fn _make() -> Agent {
///     Agent(any())
/// }
/// ```
///
/// The same function without the construction compiles:
///
/// ```
/// use zygo_core::Agent;
///
/// fn any<T>() -> T {
///     unreachable!()
/// }
///
/// fn _make() -> Agent {
///     any()
/// }
/// ```
///
/// A constant of type `Agent` is not a pattern (`Agent` is not structural-match):
///
/// ```compile_fail
/// use zygo_core::Agent;
///
/// const X: Agent = Agent::ALL[1];
///
/// fn which(c: Agent) -> u8 {
///     match c {
///         Agent::DEFAULT => 0,
///         X => 1,
///         _ => 2,
///     }
/// }
///
/// let _ = which(Agent::DEFAULT);
/// ```
///
/// The same constants compared with `==` in guards compile:
///
/// ```
/// use zygo_core::Agent;
///
/// const X: Agent = Agent::ALL[1];
///
/// fn which(c: Agent) -> u8 {
///     match c {
///         c if c == Agent::DEFAULT => 0,
///         c if c == X => 1,
///         _ => 2,
///     }
/// }
///
/// let _ = which(Agent::DEFAULT);
/// ```
#[derive(Clone, Copy)]
pub struct Agent(Kind);

/// Compares the private kinds. Written by hand, not derived, so a constant of type `Agent` cannot be a pattern.
impl PartialEq for Agent {
    fn eq(&self, other: &Agent) -> bool {
        self.0 == other.0
    }
}

impl Eq for Agent {}

/// Declares the private `enum Kind`, `Agent::ALL` and `Agent::COUNT` from one list, so `ALL` holds each kind once.
macro_rules! agents {
    ($($(#[$m:meta])* $v:ident),+ $(,)?) => {
        /// The client kinds. Private: the only matches on it are in the `client` module tree; today, this file
        /// (K§6.1.1; not enforced by a check).
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum Kind {
            $($(#[$m])* $v,)+
        }

        impl Agent {
            /// The number of clients.
            pub const COUNT: usize = [$(stringify!($v)),+].len();
            /// Every client, in id order.
            pub const ALL: [Agent; Agent::COUNT] = [$(Agent(Kind::$v)),+];
        }
    };
}

agents! {
    Antigravity,
    ClaudeCode,
    OpenCode,
}

/// The id of each client of `Agent::ALL`, in that order, read from the descriptors when the crate compiles.
static IDS: [&str; Agent::COUNT] = {
    let mut ids = [""; Agent::COUNT];
    let mut i = 0;
    while i < Agent::COUNT {
        ids[i] = Agent::ALL[i].spec().id;
        i += 1;
    }
    ids
};

/// A client's release source (K§6.5.4 "Release source", K§6.7): one GET of `url` gives a JSON document whose string
/// field `field` is the latest version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReleaseSource {
    /// The URL of the JSON document.
    pub url: &'static str,
    /// The top-level field that holds the version.
    pub field: &'static str,
}

/// The facts of one client that do not need a behavior (K§6.1.2): concern 1 (identity and updates),
/// concern 2 (hook input), concern 3 (hook output), concern 4 (session text delivery), concern 5 (MCP tool naming),
/// concern 6 (plugin delivery form), concern 7 (argument grammar and session flags), concern 8 (workspace resume and
/// turn events), concern 9 (proxy, redaction, usage and work-join policy), concern 10 (compaction) and concern 11
/// (environment rows).
/// Each client's value is in its own file of this module.
#[derive(Debug, Clone)]
pub struct ClientSpec {
    /// The client id: the serde name, the `ZYGO_AGENT` value and the grade file name.
    pub id: &'static str,
    /// The display name, as in the `docs/premises.md` and `docs/live-checks.md` headers.
    pub name: &'static str,
    /// The program that zygo runs.
    pub program: &'static str,
    /// The zygo CLI verb that launches the client.
    pub verb: &'static str,
    /// The client's config folder name (K§6.1.4).
    pub config_dir: &'static str,
    /// The text printed when the program is not on `PATH`.
    pub install_hint: &'static str,
    /// The minimum supported version (= the pinned version of the grade file and of `docs/premises.md`).
    pub min_version: &'static str,
    /// The first unsupported version, an exclusive upper bound; `None` for no upper bound. A prerelease of it (such as
    /// 2.0.0-beta) is also unsupported.
    pub max_version: Option<&'static str>,
    /// The refusal floor (OpenCode 2 design V§6.5): a detected version below it (a prerelease of it included) is
    /// refused before any session file, and `zygo doctor` reports it as not supported; the versions from it up to the
    /// minimum start. `None` for no floor.
    pub refuse_below: Option<&'static str>,
    /// A supported client must meet the conformance bar (K-D9).
    pub supported: bool,
    /// The client tells its user of its own new releases (K§6.5.4 "Fact"; premise PU<n>). The default of the flag
    /// `[update.clients.<id>] announce` is NOT this fact.
    pub announces_own_updates: bool,
    /// Where zygo reads the client's latest release (K§6.5.4 "Release source"; premise PU<n>); `None`: the client has
    /// no verified source, and a flag that is on for it is a `zygo config check` error.
    pub release_source: Option<ReleaseSource>,
    /// The status surface: the client runs a `statusLine` command.
    pub status_line: bool,
    /// Turns the client's hook JSON into the common (Claude Code) form.
    pub hook_input: fn(Value) -> Value,
    /// The client's model API dialect.
    pub dialect: Option<Dialect>,
    /// The request-class header (`main` marks a main-loop request).
    pub request_class_header: Option<&'static str>,
    /// The header whose presence marks a compaction request.
    pub compaction_header: Option<&'static str>,
    /// The per-agent request id header; `None`: requests carry no per-agent id (the whole session is one agent).
    pub agent_id_header: Option<&'static str>,
    /// The agent type header.
    pub agent_type_header: Option<&'static str>,
    /// The window rewrite (§10.2) is armed for the client.
    pub window_rewrite: bool,
    /// The `name` of the client's §12.2 passthrough credential type.
    pub passthrough_credential: Option<&'static str>,
    /// The default of `[cache] insert_markers.<id>`.
    pub cache_markers: bool,
    /// The element names whose spans the content pass skips in user text (the harness span rule).
    pub redact_skip_tags: &'static [&'static str],
    /// The prefixes of harness text: a user text that starts with one is skipped by the content pass (§16.2).
    pub redact_harness_prefixes: &'static [&'static str],
    /// The element names whose spans the content pass skips inside a `<command-message>` block (§16.2).
    pub redact_harness_spans: &'static [&'static str],
    /// The MCP server of a model-visible tool name (first argument) when it names the MCP tool (second argument) in
    /// the client's form; `None` when it does not.
    pub mcp_server: for<'a> fn(&'a str, &str) -> Option<&'a str>,
    /// The model-visible name of the MCP tool (second argument) of the server (first argument), in the client's form
    /// (concern 5).
    pub mcp_tool: fn(&str, &str) -> String,
    /// zygo's MCP server lists its `compact` tool to the client (when `features.compact_tool` is on, §10.2.3).
    pub lists_compact_tool: bool,
    /// Renders a common hook reply as the client's hook output (concern 3).
    pub hook_output: fn(&HookReply<'_>) -> Value,
    /// How the client gets the §8.6 session text (concern 4).
    pub session_text: SessionText,
    /// The rows of the alias sentence (§8.6 item 5), in sentence order; empty: no alias sentence (concern 4).
    pub model_aliases: &'static [ModelAlias],
    /// A prompt sent while the workspace is stopping is blocked (AU86, concern 4).
    pub blocks_prompt_while_stopping: bool,
    /// The argument table: each flag that takes a value or that AU30 removes, from the pinned `--help` (concern 7).
    pub arg_flags: &'static [ArgFlag],
    /// The value that a letter (2nd argument) of a short-flag cluster takes from the text after it in the same token
    /// (3rd argument), with the separator that a kept token writes before the saved value; `None`: no value from the
    /// token, and always `None` for an empty 3rd argument. The 1st argument is the arity of the letter's table flag,
    /// `None` when the table does not hold it (concern 7).
    #[allow(clippy::type_complexity)]
    pub cluster_value: for<'a> fn(Option<Arity>, char, &'a str) -> Option<(&'static str, &'a str)>,
    /// Whether a flag token that the table does not hold (1st argument; `-<letter>` for the last letter of a short
    /// cluster) takes the next token (2nd argument) as its value (concern 7).
    pub unlisted_takes_value: fn(&str, Option<&str>) -> bool,
    /// The subcommand in the arguments and its index; `None` when there is none or zygo reads no subcommand of the
    /// client (concern 7).
    pub subcommand: for<'a> fn(&'a [String]) -> Option<(usize, &'a str)>,
    /// The subcommands right after which the session arguments go when one of them is the subcommand of the arguments;
    /// else, and when the slice is empty, they go first (W§8.3, AU3, concern 7; OpenCode 2 design V§6.3.4).
    pub session_args_after: &'static [&'static str],
    /// The long names of the flags whose one value is the session id of the launch (AU94, concern 7).
    pub session_id_flags: &'static [&'static str],
    /// The client's print mode (a run with no interactive session): a launch in print mode asks no approval question
    /// (PS§6.11 item 2) and makes no update start check; read through [`ClientSpec::is_print`] (concern 7).
    pub print_mode: PrintMode,
    /// Whether the client started with the arguments (1st argument) sends no member events (W§7.2
    /// `member.launch.events_off`, AU26); the 2nd argument runs AU30's walk and gives the long name of each table flag
    /// in the arguments, in order. A rule calls it only when it reads it (the "bare" rule, concern 7).
    pub events_off: fn(&[String], &dyn Fn() -> Vec<&'static str>) -> bool,
    /// The environment variable that can turn on the client's bare mode (no member events) and the client's rule for its
    /// value; `None`: none (concern 7).
    pub bare_env: Option<BareEnv>,
    /// How zygo learns the session id of a member start (W§8.2, concern 8).
    pub resume: ResumeKind,
    /// The environment variable that names the client's config folder: zygo saves the folder of each member start and
    /// gives it again at a resume (AU61, PW16); `None`: no config folder is saved (concern 8).
    pub config_dir_env: Option<&'static str>,
    /// What the client gives at the end of a main-loop turn, which decides how a member hears of new mail (M§7.1,
    /// M§7.3, concern 8).
    pub turn_end: TurnEnd,
    /// How the launcher delivers the session's plugins to the client; the delivery itself is the adapter's
    /// `deliver_plugins` (K§6.1.3, concern 6).
    pub plugin_form: PluginForm,
    /// The client's own installed-plugins file, as path parts under its config folder, which `zygo doctor` compares
    /// with the plugin store (§15.3, §17); `None`: the client has none (concern 6).
    pub installed_plugins: Option<&'static [&'static str]>,
    /// The client's own denylist rows: removed from its own child, after the common rows of §8.4 (concern 11).
    pub env_deny: &'static [&'static str],
    /// The client's session markers: removed from every child (§8.4) and always from the environment of tmux and
    /// `ws run` (AU64, concern 11).
    pub env_markers: &'static [&'static str],
    /// The names of the rows that the launcher sets for the client's child: removed from the environment of tmux and
    /// `ws run` inside an agent (AU64, concern 11).
    pub env_set: &'static [&'static str],
    /// Whether `zygo compact` changes the window of a live session of the client (§10.2.4), or the text it refuses with
    /// instead (a usage error, exit 2; concern 10).
    pub live_window: LiveWindow,
    /// Native by default; proxy mode requires an explicit profile, uses only the local proxy,
    /// and conversations keep the mode that made them (agy proxy design AP§6.2, AP§8.5, AP§9.1).
    pub explicit_profile_proxy: bool,
}

/// How zygo learns the session id of a member start (K§6.1.2 concern 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeKind {
    /// zygo gives a new session id at the start when the arguments hold no session argument (W§8.2).
    Preassign,
    /// The client reports its session id after the start, through its member hook (the `session` event).
    Capture,
}

/// How the arguments of a launch put the client in print mode (K§6.1.2 concern 7; PS§6.11 item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintMode {
    /// Any argument is one of these flags (Claude Code: `-p`, `--print`).
    Flags(&'static [&'static str]),
    /// The subcommand of the arguments ([`ClientSpec::subcommand`]) is this name (OpenCode: `run`).
    Subcommand(&'static str),
}

impl ClientSpec {
    /// Whether the client started with `args` (the arguments as the client receives them) runs in print mode.
    pub fn is_print(&self, args: &[String]) -> bool {
        match self.print_mode {
            PrintMode::Flags(flags) => args.iter().any(|a| flags.contains(&a.as_str())),
            PrintMode::Subcommand(name) => (self.subcommand)(args).is_some_and(|(_, sub)| sub == name),
        }
    }
}

/// What a client gives at the end of a main-loop turn (K§6.1.2 concern 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEnd {
    /// A Stop hook that can block the stop: the stop blocks once while `new/` holds mail (M§7.1), and a `mail-wake`
    /// job wakes the member only while `new/` holds mail (M§7.3).
    StopBlock,
    /// A turn end with no block (ML-10 D1): the turn end schedules try 1 of the mail wake, which wakes the member
    /// while `new/` holds an id that this launch has not announced (M§7.3).
    Wake,
    /// The client does not provide a turn-end event.
    Unavailable,
}

/// How the launcher delivers the session's plugins to a client (K§6.1.2 concern 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginForm {
    /// The session snapshot (§15.3, D3): `<session>/plugins`, the embedded plugin first, given as a plugin folder.
    Snapshot,
    /// The approved store plugins, read under the shared store lock and converted by the adapter to the client's
    /// own forms (§15.3).
    Converted,
    /// No plugin delivery mechanism is available.
    Unavailable,
}

/// Whether the compaction window of a live session can change (K§6.1.2 concern 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveWindow {
    /// `zygo compact` changes it through the session API (§10.2.4).
    Changes,
    /// The client reads its window at start; `zygo compact` refuses with this text.
    Refused(&'static str),
}

/// The environment variable that turns on a client's bare mode, and the client's own rule for its value (K§6.1.2
/// concern 7).
#[derive(Debug, Clone, Copy)]
pub struct BareEnv {
    /// The variable name.
    pub name: &'static str,
    /// Whether the value (`None`: unset, or not UTF-8) turns bare mode on.
    pub is_on: fn(Option<&str>) -> bool,
}

/// How many value tokens a flag takes, from the pinned `--help` of the client (K§6.1.2 concern 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arity {
    /// No value.
    None,
    /// The next token, whatever it is.
    Required,
    /// The next token when it does not start with `-`.
    Optional,
    /// The next tokens up to the first one that starts with `-`.
    Variadic,
}

/// What AU30 does with a flag and its values (K§6.1.2 concern 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgClass {
    /// Kept as typed.
    Keep,
    /// Removed with its values.
    Remove,
    /// Removed with its values; a session argument (W§8.3, AU30).
    Session,
    /// Kept; each value is a path and is stored absolute.
    Path,
    /// A value is kept (absolute) only when it names an existing file.
    Content,
    /// The class depends on the value (FIX-32 B2, W-C7): a value whose first non-space character is `{` is inline JSON
    /// and is removed with the flag, as an inline content value is (the flag name goes to `dropped_flags`); any other
    /// value is a file path and is kept as typed (no absolute form, no existence check). The flag with no value is kept.
    PathOrInline,
}

/// One flag of a client's argument table (K§6.1.2 concern 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArgFlag {
    /// All names of the flag; the long name is last.
    pub names: &'static [&'static str],
    pub arity: Arity,
    pub class: ArgClass,
}

/// One row of an argument table, for the client files of this module.
const fn flag(names: &'static [&'static str], arity: Arity, class: ArgClass) -> ArgFlag {
    ArgFlag { names, arity, class }
}

/// How the client gets the §8.6 session text (K§6.1.2 concern 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionText {
    /// At session start, as `HookReply::Context` of `SessionStart`.
    StartHook,
    /// On every model request, as plain text that the client's plugin adds.
    PerRequest,
    /// The client has no session-text delivery surface.
    Unavailable,
}

/// One row of the alias sentence (§8.6 item 5): a model alias and the subagent it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelAlias {
    pub alias: &'static str,
    pub role: AliasRole,
}

/// The subagent of a model alias.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AliasRole {
    /// The `zygo-<role>` subagent.
    Role(&'static str),
    /// The premium subagent that fits the task: the enabled text roles.
    Premium,
}

impl Agent {
    /// The client that a value with no client names (a session view, a hook, a loadout).
    pub const DEFAULT: Agent = Agent(Kind::ClaudeCode);

    /// This client's descriptor.
    pub const fn spec(self) -> &'static ClientSpec {
        match self.0 {
            Kind::Antigravity => &antigravity::SPEC,
            Kind::ClaudeCode => &claude_code::SPEC,
            Kind::OpenCode => &opencode::SPEC,
        }
    }

    /// The position of this client in `ALL`; the exhaustive match makes a new variant name its place.
    pub(crate) const fn index(self) -> usize {
        match self.0 {
            Kind::Antigravity => 0,
            Kind::ClaudeCode => 1,
            Kind::OpenCode => 2,
        }
    }

    /// The client id (`ClientSpec::id`).
    pub fn as_str(&self) -> &'static str {
        self.spec().id
    }

    /// The client of `Agent::ALL` whose descriptor id is `s`.
    fn from_id(s: &str) -> Option<Agent> {
        Agent::ALL.into_iter().find(|a| a.spec().id == s)
    }
}

// Each variant of `ALL` sits at its own index, checked when the crate compiles.
const _: () = {
    let mut i = 0;
    while i < Agent::ALL.len() {
        assert!(Agent::ALL[i].index() == i);
        i += 1;
    }
};

/// The kind's name (`ClaudeCode`, `OpenCode`), as the derive of the public enum printed it (K-D3).
impl fmt::Debug for Agent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl fmt::Display for Agent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Agent {
    type Err = anyhow::Error;
    /// The client of `Agent::ALL` whose id is `s`.
    fn from_str(s: &str) -> anyhow::Result<Self> {
        match Agent::from_id(s) {
            Some(a) => Ok(a),
            None => anyhow::bail!("unknown agent `{s}` ({})", IDS.join(" or ")),
        }
    }
}

/// A client is written as its id (`ClientSpec::id`).
impl Serialize for Agent {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

/// A client is read from its id; any other string is refused as an unknown variant that names the known ids.
impl<'de> Deserialize<'de> for Agent {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Id;
        impl serde::de::Visitor<'_> for Id {
            type Value = Agent;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a client id")
            }
            fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<Agent, E> {
                Agent::from_id(s).ok_or_else(|| E::unknown_variant(s, &IDS))
            }
        }
        d.deserialize_str(Id)
    }
}

/// The wire format of a model API: the proxy routes and translates by dialect, not by client (K-D17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Dialect {
    Anthropic,
    Openai,
    OpenaiChat,
}
