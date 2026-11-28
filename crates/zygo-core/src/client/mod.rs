//! The data registry of the clients (K§6.1.1, lower layer): the client kind `Agent`, `Agent::ALL`,
//! `Agent::DEFAULT` and `Agent::spec()`, which gives each client's descriptor (`ClientSpec`, K§6.1.2).
//! `FromStr`, `as_str` and the serde form are built from the descriptors. The only matches on the kind are in
//! this file. The per-client files are private: their functions are reached through `Agent::spec()`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::hook::HookReply;

mod claude_code;
mod opencode;

/// Declares `enum Agent`, `Agent::ALL` and `Agent::COUNT` from one list, so `ALL` holds each variant once.
macro_rules! agents {
    ($($(#[$m:meta])* $v:ident),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Agent {
            $($(#[$m])* $v,)+
        }

        impl Agent {
            /// The number of variants.
            pub const COUNT: usize = [$(stringify!($v)),+].len();
            /// Every client, in id order.
            pub const ALL: [Agent; Agent::COUNT] = [$(Agent::$v),+];
        }
    };
}

agents! {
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

/// The facts of one client that do not need a behavior (K§6.1.2): concern 1 (identity and updates),
/// concern 2 (hook input), concern 3 (hook output), concern 4 (session text delivery), concern 5 (MCP tool naming)
/// and concern 9 (proxy, redaction, usage and work-join policy).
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
    /// A supported client must meet the conformance bar (K-D9).
    pub supported: bool,
    /// The status surface: the client runs a `statusLine` command.
    pub status_line: bool,
    /// Turns the client's hook JSON into the common (Claude Code) form.
    pub hook_input: fn(Value) -> Value,
    /// The client's model API dialect.
    pub dialect: Dialect,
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
}

/// How the client gets the §8.6 session text (K§6.1.2 concern 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionText {
    /// At session start, as `HookReply::Context` of `SessionStart`.
    StartHook,
    /// On every model request, as plain text that the client's plugin adds.
    PerRequest,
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
    pub const DEFAULT: Agent = Agent::ClaudeCode;

    /// This client's descriptor.
    pub const fn spec(self) -> &'static ClientSpec {
        match self {
            Agent::ClaudeCode => &claude_code::SPEC,
            Agent::OpenCode => &opencode::SPEC,
        }
    }

    /// The position of this client in `ALL`; the exhaustive match makes a new variant name its place.
    pub(crate) const fn index(self) -> usize {
        match self {
            Agent::ClaudeCode => 0,
            Agent::OpenCode => 1,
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
