//! The extension points of PH§6.3, their calls and their replies. The Rust types mirror the records and variants of
//! `wit/host.wit`.

use std::time::Duration;

use wasmtime::component::{ComponentType, Lift, Lower};

/// An extension point: one row of the table of PH§6.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Point {
    ProxyStage,
    Hook,
    Guard,
    Segment,
    Filter,
    Tool,
    Verb,
    Sentence,
    Doctor,
    Config,
    Metric,
}

impl Point {
    /// Every point, in the order of the table of PH§6.3.
    pub const ALL: &'static [Point] = &[
        Point::ProxyStage,
        Point::Hook,
        Point::Guard,
        Point::Segment,
        Point::Filter,
        Point::Tool,
        Point::Verb,
        Point::Sentence,
        Point::Doctor,
        Point::Config,
        Point::Metric,
    ];

    /// True for the hot points (D13): proxy stages, guards, HUD segments and shaping filters.
    pub fn is_hot(self) -> bool {
        matches!(self, Point::ProxyStage | Point::Guard | Point::Segment | Point::Filter)
    }

    /// The time limit of one call (D13): 50 ms on proxy stages, guards, HUD segments and shaping filters; 2 s on the
    /// other points.
    pub fn deadline(self) -> Duration {
        match self {
            _ if self.is_hot() => Duration::from_millis(50),
            _ => Duration::from_secs(2),
        }
    }

    /// The most that a manifest `[limits]` entry may raise the limit of one contribution to (D43): hook 4500 ms (the
    /// hook bound), tool 30 s, the D14 points 10 s. `None` for a point whose limit cannot be raised: the hot points
    /// keep 50 ms, and a verb's limit comes from its form (CLI mode: none; the slash form: the time left of the hook
    /// bound).
    pub fn limit_cap(self) -> Option<Duration> {
        match self {
            Point::Hook => Some(Duration::from_millis(4500)),
            Point::Tool => Some(Duration::from_secs(30)),
            Point::Sentence | Point::Doctor | Point::Config | Point::Metric => Some(Duration::from_secs(10)),
            Point::ProxyStage | Point::Guard | Point::Segment | Point::Filter | Point::Verb => None,
        }
    }

    /// The name of the point in a line: `plugin <p>: <point> <name>: …`.
    pub fn as_str(self) -> &'static str {
        match self {
            Point::ProxyStage => "stage",
            Point::Hook => "hook",
            Point::Guard => "guard",
            Point::Segment => "segment",
            Point::Filter => "filter",
            Point::Tool => "tool",
            Point::Verb => "verb",
            Point::Sentence => "sentence",
            Point::Doctor => "doctor",
            Point::Config => "config",
            Point::Metric => "metric",
        }
    }

    /// The name of the WIT interface that the point's contributions export.
    pub fn interface(self) -> &'static str {
        match self {
            Point::ProxyStage => "proxy-stage",
            Point::Hook => "hook",
            Point::Guard => "guard",
            Point::Segment => "segment",
            Point::Filter => "filter",
            Point::Tool => "tool",
            Point::Verb => "verb",
            Point::Sentence => "sentence",
            Point::Doctor => "doctor",
            Point::Config => "config-check",
            Point::Metric => "metric",
        }
    }
}

/// `proxy-stage.request-meta`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct RequestMeta {
    pub provider: String,
    pub model: String,
    pub path: String,
}

/// `proxy-stage.response-meta`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct ResponseMeta {
    pub status: u16,
    pub model: String,
}

/// `proxy-stage.stage-result`: pass, or a changed body.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(variant)]
pub enum StageResult {
    #[component(name = "pass")]
    Pass,
    #[component(name = "changed")]
    Changed(Vec<u8>),
}

/// `guard.level`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(enum)]
#[repr(u8)]
pub enum Level {
    #[component(name = "monitor")]
    Monitor,
    #[component(name = "notify")]
    Notify,
    #[component(name = "enforce")]
    Enforce,
}

/// `guard.tool-call`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct ToolCall {
    pub tool: String,
    pub input: String,
}

/// `guard.verdict`: allow, notify with text, or deny with text.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(variant)]
pub enum Verdict {
    #[component(name = "allow")]
    Allow,
    #[component(name = "notify")]
    Notify(String),
    #[component(name = "deny")]
    Deny(String),
}

/// `segment.segment-text`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct SegmentText {
    pub text: String,
    pub drop: u32,
}

/// `tool.tool-def`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    #[component(name = "input-schema")]
    pub input_schema: String,
}

/// `tool.tool-result`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct ToolResult {
    pub text: String,
    #[component(name = "is-error")]
    pub is_error: bool,
}

/// `verb.verb-output`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct VerbOutput {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

/// `doctor.check-result`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(variant)]
pub enum CheckResult {
    #[component(name = "ok")]
    Ok(String),
    #[component(name = "warn")]
    Warn(String),
    #[component(name = "fail")]
    Fail(String),
}

/// `metric.count`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct Count {
    pub name: String,
    pub value: u64,
}

/// One call of a contribution, with its inputs. The contribution's name goes with each call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// `proxy-stage.on-request`.
    StageRequest { meta: RequestMeta, body: Vec<u8> },
    /// `proxy-stage.on-response`.
    StageResponse { meta: ResponseMeta, events: Vec<String> },
    /// `hook.on-hook`; `payload` is JSON text.
    Hook { event: String, payload: String },
    /// `guard.check`.
    Guard { call: ToolCall, level: Level },
    /// `segment.render`; `status` is the status payload as JSON text.
    Segment { status: String, width: u32 },
    /// `filter.matches`.
    FilterMatches { command: String },
    /// `filter.shape`.
    FilterShape { command: String, output: String },
    /// `tool.list`.
    ToolList,
    /// `tool.call`; `args` is JSON text.
    ToolCall { args: String },
    /// `verb.run`.
    Verb { args: Vec<String>, tty: bool },
    /// `sentence.sentence`; `facts` is JSON text.
    Sentence { facts: String },
    /// `doctor.check`.
    Doctor,
    /// `config-check.check`; `config` is TOML text.
    Config { config: String },
    /// `metric.metric`; `rows` is JSON text.
    Metric { rows: String },
}

impl Call {
    /// The extension point of the call.
    pub fn point(&self) -> Point {
        match self {
            Call::StageRequest { .. } | Call::StageResponse { .. } => Point::ProxyStage,
            Call::Hook { .. } => Point::Hook,
            Call::Guard { .. } => Point::Guard,
            Call::Segment { .. } => Point::Segment,
            Call::FilterMatches { .. } | Call::FilterShape { .. } => Point::Filter,
            Call::ToolList | Call::ToolCall { .. } => Point::Tool,
            Call::Verb { .. } => Point::Verb,
            Call::Sentence { .. } => Point::Sentence,
            Call::Doctor => Point::Doctor,
            Call::Config { .. } => Point::Config,
            Call::Metric { .. } => Point::Metric,
        }
    }

    /// The WIT function of the call, inside the point's interface.
    pub(crate) fn function(&self) -> &'static str {
        match self {
            Call::StageRequest { .. } => "on-request",
            Call::StageResponse { .. } => "on-response",
            Call::Hook { .. } => "on-hook",
            Call::Guard { .. } => "check",
            Call::Segment { .. } => "render",
            Call::FilterMatches { .. } => "matches",
            Call::FilterShape { .. } => "shape",
            Call::ToolList => "list",
            Call::ToolCall { .. } => "call",
            Call::Verb { .. } => "run",
            Call::Sentence { .. } => "sentence",
            Call::Doctor => "check",
            Call::Config { .. } => "check",
            Call::Metric { .. } => "metric",
        }
    }
}

/// The reply of a call that ended in time and within its limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Stage(StageResult),
    /// A JSON object of the hook output fields, or no output.
    Hook(Option<String>),
    Guard(Verdict),
    Segment(Option<SegmentText>),
    Matches(bool),
    /// A shorter view, or no change.
    Shape(Option<String>),
    Tools(Vec<ToolDef>),
    ToolResult(ToolResult),
    Verb(VerbOutput),
    Sentence(Option<String>),
    Doctor(CheckResult),
    ConfigErrors(Vec<String>),
    Metric(Vec<Count>),
}

/// The kind of a fault (PH§6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FaultKind {
    Trap,
    Deadline,
    Memory,
}

impl FaultKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FaultKind::Trap => "trap",
            FaultKind::Deadline => "deadline",
            FaultKind::Memory => "memory",
        }
    }
}

/// The outcome of a call: the reply, or an absent contribution (PH§6.5). A plugin that is off gives `Absent` with the
/// kind of the fault that turned it off, and is not called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Contributed(Reply),
    Absent(FaultKind),
}

/// One contribution of a loaded plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contribution {
    pub plugin: String,
    pub point: Point,
    pub name: String,
}
