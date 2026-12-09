//! The MCP tools `work_begin` (§13.3) and `plan_status` (status line design SL§6.7, SL-D11, SL-D13): the code of
//! `crates/zygo-mcp/src/tools/work.rs` (`WorkBegin`) and `crates/zygo-mcp/src/tools/plan.rs` with the store of
//! `crates/zygo-work/src/plan_report.rs`, moved with the tools (PH-24). The core shim of each tool keeps its gate
//! (a session folder and the key `work_units`) and its definition with no session. `work_verdict` stays in the core
//! (D55).

use serde_json::{Map, Value};

use crate::Host;

/// The name of the tool `work_begin`.
pub const WORK_BEGIN: &str = "work_begin";
/// The name of the tool `plan_status`.
pub const PLAN_STATUS: &str = "plan_status";
/// The marker of an argument error in a reply: the core shim gives the rest of the text as invalid params.
pub const INVALID: &str = "Invalid params: ";

const BEGIN_DESCRIPTION: &str = "Record the unit of work you are starting: its id, its round, the one command that proves it done and the files it may change. Call it once, first.";
const BEGIN_SCHEMA: &str = r#"{"type":"object","properties":{"unit":{"type":"string"},"round":{"type":"integer","minimum":1},"check":{"type":"string","maxLength":1024},"files":{"type":"array","items":{"type":"string"},"maxItems":64}},"required":["unit","round"]}"#;
const PLAN_DESCRIPTION: &str = "Lead only. When you run a work graph, report one short sentence for the user's status line after each change of state: what is in work and what you wait for. zygo reads the row counts from the graph itself. Give `program` as the program name, or as the path `docs/<dir>/<program>` (or its `graph.md`) when the graph is not in `docs/work`.";
/// The schema holds types only (D64 d): the rules of SL§6.7 are zygo's, so no client refuses a call before zygo does.
const PLAN_SCHEMA: &str = r#"{"type":"object","properties":{"text":{"type":"string"},"program":{"type":"string"},"round":{"type":"integer"}},"required":["text"],"additionalProperties":false}"#;
const PLAN_KEYS: [&str; 3] = ["text", "program", "round"];

/// The definition of a tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Def {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: &'static str,
}

/// The tools of the plugin, in `order::TOOLS` order. The core shim decides which a session lists.
pub fn list() -> Vec<Def> {
    vec![
        Def { name: WORK_BEGIN, description: BEGIN_DESCRIPTION, input_schema: BEGIN_SCHEMA },
        Def { name: PLAN_STATUS, description: PLAN_DESCRIPTION, input_schema: PLAN_SCHEMA },
    ]
}

/// The call of `name` with the JSON text `args`: `Ok` is the reply text, `Err` the error text (an argument error
/// starts with [`INVALID`]).
pub fn call(host: &dyn Host, name: &str, args: &str) -> Result<String, String> {
    let args: Value = serde_json::from_str(args).map_err(|e| format!("{INVALID}{e}"))?;
    match name {
        // The reply only: the `work` hook (`--event begin`) records the unit, because only the hook sees `agent_id`.
        WORK_BEGIN => {
            let a = crate::begin::BeginArgs::parse(&args).map_err(|e| format!("{INVALID}{e}"))?;
            Ok(format!("noted {} round {}", a.unit, a.round))
        }
        PLAN_STATUS => {
            let (text, program, round) = parse_plan(&args)?;
            crate::plan_report::store(host, text, program, round, host.now_secs(), &|t| host.text_secret(t))?;
            Ok("noted".to_string())
        }
        _ => Err(format!("zygo-work has no tool {name}")),
    }
}

/// A refusal of `plan_status`: `plan_status: <reason>` (SL§6.7, D64 c).
fn refuse(reason: &str) -> String {
    format!("{PLAN_STATUS}: {reason}")
}

/// The arguments of one `plan_status` call: their JSON types only (D64 c, e); the rules of SL§6.7 are those of
/// `store`.
fn parse_plan(args: &Value) -> Result<(&str, Option<&str>, Option<i64>), String> {
    let Value::Object(a) = args else { return Err(refuse("the arguments are not an object")) };
    if let Some(k) = a.keys().find(|k| !PLAN_KEYS.contains(&k.as_str())) {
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
fn round(a: &Map<String, Value>) -> Result<Option<i64>, String> {
    match a.get("round") {
        None => Ok(None),
        Some(v) => v.as_i64().map(Some).ok_or_else(|| refuse("the round is not a whole number")),
    }
}
