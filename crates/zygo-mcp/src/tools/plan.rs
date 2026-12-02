//! `plan_status` (status line design SL§6.7, SL-D11, SL-D13): the lead's one-line report for the status line, stored
//! in the session folder. A tool of the module `work_units` until FM-26 moves it to `plan`.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_redact::cache::{CachePool, SessionCache, SESSION_CAP_BYTES};
use zygo_redact::secret::{redact, DeadlinePolicy, RedactError};
use zygo_work::hooks;
use zygo_work::plan_report::{store, Secret};

use crate::tool::{McpCtx, Tool, ToolDef, ToolError};

/// The secret check of the text (SL§6.7 "Secret pass").
pub type SecretFn = dyn Fn(&str) -> Secret + Send + Sync;
/// The clock: seconds since the Unix epoch.
pub type NowFn = dyn Fn() -> u64 + Send + Sync;

const NAME: &str = "plan_status";
const DESCRIPTION: &str = "Lead only. When you run a work graph, report one short sentence for the user's status line after each change of state: what is in work and what you wait for. zygo reads the row counts from the graph itself.";
const KEYS: [&str; 3] = ["text", "program", "round"];

/// The tool of a session; no session folder gives no tool (D64 g: a precondition of the constructor, not a gate).
pub fn tools(ctx: &McpCtx) -> Vec<Box<dyn Tool>> {
    let Some(sd) = ctx.session_dir.as_ref() else { return Vec::new() };
    vec![Box::new(PlanStatus::new(sd.clone(), session_secret(&Paths::from_env(), sd), Box::new(unix_now)))]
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

/// The secret pass of §16.1 with the patterns of the session config (SL§6.7, D64 b), loaded at each call. `Clear` with
/// no pass when the secret redaction is off; `CouldNotRun` when the config or the patterns do not load or the pass
/// does not end inside its deadline. The act-lite store values are not used (D64 b, u).
pub fn session_secret(paths: &Paths, session_dir: &SessionDir) -> Box<SecretFn> {
    let (paths, sd) = (paths.clone(), session_dir.clone());
    Box::new(move |text| secret_pass(&paths, &sd, text))
}

fn secret_pass(paths: &Paths, sd: &SessionDir, text: &str) -> Secret {
    let repo = SessionView::load(sd).ok().and_then(|v| v.repo_root).map(PathBuf::from);
    let (Some(merged), _) = hooks::session_config(paths, Some(sd), repo) else { return Secret::CouldNotRun };
    if !merged.config.features.redaction.secrets {
        return Secret::Clear;
    }
    let Ok(compiled) = zygo_redact::compile(&merged.config.redaction) else { return Secret::CouldNotRun };
    let mut body = Value::Array(vec![Value::String(text.to_string())]);
    let mut cache = SessionCache::new(CachePool::new(SESSION_CAP_BYTES, SESSION_CAP_BYTES));
    match redact(&mut body, &compiled, &mut cache, &DeadlinePolicy::default()) {
        Ok(f) if f.counts.values().any(|n| *n > 0) => Secret::Finding,
        Ok(_) => Secret::Clear,
        Err(RedactError::Blocked { .. }) => Secret::Finding,
        Err(RedactError::Timeout) => Secret::CouldNotRun,
    }
}

/// The tool: the session folder, the secret check of the text and the clock.
pub struct PlanStatus {
    session_dir: SessionDir,
    check: Box<SecretFn>,
    now: Box<NowFn>,
}

impl PlanStatus {
    pub fn new(session_dir: SessionDir, secret: Box<SecretFn>, now: Box<NowFn>) -> PlanStatus {
        PlanStatus { session_dir, check: secret, now }
    }
}

/// A refusal: a tool error with `plan_status: <reason>` (SL§6.7, D64 c).
fn refuse(reason: &str) -> ToolError {
    ToolError::Failed(format!("{NAME}: {reason}"))
}

/// The arguments of one call: their JSON types only (D64 c, e); the rules of SL§6.7 are those of `store`.
fn parse(args: &Value) -> Result<(&str, Option<&str>, Option<i64>), ToolError> {
    let Value::Object(a) = args else { return Err(refuse("the arguments are not an object")) };
    if let Some(k) = a.keys().find(|k| !KEYS.contains(&k.as_str())) {
        return Err(refuse(&format!("unknown key `{k}`")));
    }
    let text = a.get("text").and_then(Value::as_str).ok_or_else(|| refuse("the text is missing or not a string"))?;
    let program = match a.get("program") {
        None => None,
        Some(Value::String(p)) => Some(p.as_str()),
        Some(_) => return Err(refuse("the program is not a string")),
    };
    Ok((text, program, round(a)?))
}

/// `round` when present: a JSON integer (`null` is not absent).
fn round(a: &Map<String, Value>) -> Result<Option<i64>, ToolError> {
    match a.get("round") {
        None => Ok(None),
        Some(v) => v.as_i64().map(Some).ok_or_else(|| refuse("the round is not a whole number")),
    }
}

impl Tool for PlanStatus {
    fn def(&self) -> ToolDef {
        plan_def()
    }
    fn call(&self, args: Value) -> Result<Value, ToolError> {
        let (text, program, round) = parse(&args)?;
        store(&self.session_dir, text, program, round, (self.now)(), &*self.check).map_err(ToolError::Failed)?;
        Ok(Value::String("noted".into()))
    }
}
