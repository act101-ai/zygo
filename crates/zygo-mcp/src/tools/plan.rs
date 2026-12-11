//! `plan_status` (status line design SL§6.7, SL-D11, SL-D13): the lead's one-line report for the status line, stored
//! in the session folder. A tool of the plugin `zygo-work` (PH-24; formerly of the module `plan`, FM§6.1, FM-26):
//! this row of `TOOLS` is the core shim of the tool (as the mail row, PH-21): its definition with no session and the
//! gate of the row; the plugin checks the arguments, runs the secret pass of the host (`secrets.text-check`) and
//! writes the report.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_plugin_host::session::{Session, SessionOpts};
use zygo_plugin_host::{Call, Contribution, Outcome, Point, Reply, SecretOutcome};
use zygo_work::plan_report::Secret;

use crate::tool::{McpCtx, Tool, ToolDef, ToolError};

/// The secret check of the text (SL§6.7 "Secret pass").
pub type SecretFn = dyn Fn(&str) -> Secret + Send + Sync;
/// The clock: seconds since the Unix epoch.
pub type NowFn = dyn Fn() -> u64 + Send + Sync;

/// The plugin of the tools `work_begin` and `plan_status` (PH-24).
pub(crate) const PLUGIN: &str = "zygo-work";
const NAME: &str = "plan_status";
const DESCRIPTION: &str = "Lead only. When you run a work graph, report one short sentence for the user's status line after each change of state: what is in work and what you wait for. zygo reads the row counts from the graph itself. Give `program` as the program name, or as the path `docs/<dir>/<program>` (or its `graph.md`) when the graph is not in `docs/work`.";
/// The marker of an argument error in a reply of the plugin.
const INVALID: &str = "Invalid params: ";

/// The tool of a session, from the plugin `zygo-work` of the session's `plugins.json` (PH-24); no session folder gives
/// no tool (D64 g: a precondition of the constructor, not a gate), and neither does a session without the plugin.
pub fn tools(ctx: &McpCtx) -> Vec<Box<dyn Tool>> {
    let Some(sd) = ctx.session_dir.as_ref() else { return Vec::new() };
    if let Some(pool) = super::plugin::shared_pool() {
        return PluginTool::open_in_pool(pool, NAME).map(|t| Box::new(t) as Box<dyn Tool>).into_iter().collect();
    }
    let paths = Paths::from_env();
    let secret = session_secret(&paths, sd);
    PlanStatus::open(sd, &paths, secret, Box::new(unix_now)).map(|t| Box::new(t) as Box<dyn Tool>).into_iter().collect()
}

/// The definitions of the row, with no session (FM§6.15). The member kind does not change them.
pub fn defs(_direct: bool) -> Vec<ToolDef> {
    vec![plan_def()]
}

/// The schema holds types only (D64 d): the rules of SL§6.7 are zygo's, so no client refuses a call before zygo does.
fn plan_def() -> ToolDef {
    ToolDef {
        name: NAME.into(),
        description: DESCRIPTION.into(),
        input_schema: json!({"type": "object", "properties": {
            "text": {"type": "string"},
            "program": {"type": "string"},
            "round": {"type": "integer"}
        }, "required": ["text"], "additionalProperties": false}),
    }
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The secret pass of §16.1 with the patterns of the session config (SL§6.7, D64 b), loaded at each call: the pass of
/// `secrets.text-check` (`zygo_plugin_host::session::text_secret_loader`). `Clear` with no pass when the secret
/// redaction is off; `CouldNotRun` when the config or the patterns do not load or the pass does not end inside its
/// deadline. When the session has a repository and the pattern pass is clear, the act-lite store of the repository is
/// checked too (D2): a value of the store is a finding, and a store that cannot be read is `CouldNotRun`.
pub fn session_secret(paths: &Paths, session_dir: &SessionDir) -> Box<SecretFn> {
    let repo = SessionView::load(session_dir).ok().and_then(|v| v.repo_root).map(PathBuf::from);
    let pass = zygo_plugin_host::session::text_secret_loader(paths, session_dir, repo);
    Box::new(move |text| match pass(text) {
        SecretOutcome::Clear => Secret::Clear,
        SecretOutcome::Finding(_) => Secret::Finding,
        SecretOutcome::CouldNotRun(_) => Secret::CouldNotRun,
    })
}

/// A tool of the plugin `zygo-work` (PH-24): the plugin's session, its contribution and its definition. A reply text
/// that starts with `Invalid params: ` is invalid params with the rest of the text; any other error text is a tool
/// error; a fault names the plugin (PH§6.5).
pub struct PluginTool {
    pool: Arc<Mutex<Session>>,
    contribution: Contribution,
    def: ToolDef,
}

impl PluginTool {
    pub(crate) fn open_in_pool(pool: Arc<Mutex<Session>>, name: &str) -> Option<PluginTool> {
        let mut session = pool.lock().unwrap_or_else(|e| e.into_inner());
        let c = session.first_party_contribution(Point::Tool, PLUGIN, name)?;
        let defs = match session.call(&c, Call::ToolList) {
            Outcome::Contributed(Reply::Tools(defs)) => defs,
            _ => {
                let _ = writeln!(std::io::stderr().lock(), "zygo mcp: plugin {PLUGIN}: tool list failed; its tools are not listed");
                return None;
            }
        };
        let d = defs.into_iter().find(|d| d.name == name)?;
        let input_schema = serde_json::from_str::<Value>(&d.input_schema).ok().filter(Value::is_object)?;
        let def = ToolDef { name: name.into(), description: d.description, input_schema };
        drop(session);
        Some(PluginTool { pool, contribution: c, def })
    }

    /// The tool `name` of the plugin `zygo-work` of the session `sd` with the options `opts`; `None` when the session
    /// has no such plugin tool or its tool list fails.
    pub(crate) fn open(sd: &SessionDir, paths: &Paths, name: &str, opts: SessionOpts) -> Option<PluginTool> {
        if !ActiveSet::load(sd).is_some_and(|s| s.plugins.iter().any(|p| p.name == PLUGIN)) {
            return None;
        }
        let session = Session::open_with(sd, paths, super::plugin::git_builder(), opts);
        Self::open_in_pool(Arc::new(Mutex::new(session)), name)
    }
}

impl Tool for PluginTool {
    fn def(&self) -> ToolDef {
        self.def.clone()
    }

    fn call(&self, args: Value) -> Result<Value, ToolError> {
        let name = &self.def.name;
        let mut session = self.pool.lock().unwrap_or_else(|e| e.into_inner());
        if session.is_off(PLUGIN) {
            return Err(ToolError::Failed(format!("plugin {PLUGIN} off: faults; tool {name} has no result")));
        }
        match session.call(&self.contribution, Call::ToolCall { args: args.to_string() }) {
            Outcome::Contributed(Reply::ToolResult(r)) if r.is_error => match r.text.strip_prefix(INVALID) {
                Some(rest) => Err(ToolError::InvalidParams(rest.to_string())),
                None => Err(ToolError::Failed(r.text)),
            },
            Outcome::Contributed(Reply::ToolResult(r)) => Ok(Value::String(r.text)),
            Outcome::Contributed(_) => Err(ToolError::Failed(format!("plugin {PLUGIN}: tool {name}: not a tool result"))),
            Outcome::Absent(kind) => Err(ToolError::Failed(format!("plugin {PLUGIN}: tool {name}: {}; no result", kind.as_str()))),
        }
    }
}

/// The tool `plan_status` of the plugin `zygo-work` (PH-24): the plugin writes the report to the session folder; the
/// secret pass and the clock are those given.
pub struct PlanStatus(PluginTool);

impl PlanStatus {
    /// The tool of the session `sd`, with the secret pass `secret` and the clock `now`; `None` when the session has no
    /// plugin `zygo-work`.
    pub fn open(sd: &SessionDir, paths: &Paths, secret: Box<SecretFn>, now: Box<NowFn>) -> Option<PlanStatus> {
        let clock: zygo_plugin_host::Clock = Arc::new(move || UNIX_EPOCH + Duration::from_secs(now()));
        let text_secret: zygo_plugin_host::TextSecret = Arc::new(move |t: &str| match secret(t) {
            Secret::Clear => SecretOutcome::Clear,
            Secret::Finding => SecretOutcome::Finding(Vec::new()),
            Secret::CouldNotRun => SecretOutcome::CouldNotRun(String::new()),
        });
        let opts = SessionOpts { clock: Some(clock), text_secret: Some(text_secret), ..Default::default() };
        PluginTool::open(sd, paths, NAME, opts).map(PlanStatus)
    }
}

impl Tool for PlanStatus {
    fn def(&self) -> ToolDef {
        self.0.def()
    }
    fn call(&self, args: Value) -> Result<Value, ToolError> {
        self.0.call(args)
    }
}
