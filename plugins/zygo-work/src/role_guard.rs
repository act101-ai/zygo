//! The hook `role-guard` (§8.3, lead quick-edit design L§6.1, L§6.4, L§6.12; PH-24): the code of
//! `crates/zygo-hooks/src/role_guard.rs` on [`crate::lead`]. During an execute run a file edit of the lead passes while
//! the change that is not committed stays inside the lead edit limit, and each edit of a file in no git work tree
//! passes; outside an execute run each lead edit passes but one of zygo's own data. A `Skill` call of the lead that
//! starts `execute-work` writes the run record and passes. Each refusal first appends a `guard` line to `main.jsonl`.
//!
//! The core's seam (`zygo_hooks::role_guard::guard_roots`) reads the session view and gives the facts of the call
//! (`work-units.facts`): whether the session is in its main role, the lead edit limit, the folders of zygo's own data
//! (with the session folder) and the time left of the guard's deadline.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::lead::{self, Decision, Limit};
use crate::wlog::{self as log, Kind, LogLine};

const EDIT_TOOLS: [&str; 3] = ["Edit", "Write", "NotebookEdit"];

/// The tool whose `execute-work` call by the main loop starts an execute run (L§6.12).
const SKILL_TOOL: &str = "Skill";

const TAIL: &str = "Delegate this change to the zygo-code subagent with the files, the change and how to check it, or ask the operator to reset the count with /zygo:lead-edit reset.";
const COUNT: &str = "The count includes the change in the checkout that is not committed yet, so even a small change goes to zygo-code.";
const DELEGATE: &str = "Delegate this change to the zygo-code subagent with the files, the change and how to check it.";
const DENY_REASON: &str =
    "zygo: the lead does not edit files. Delegate this change to the zygo-code subagent with the files, the change and how to check it.";

/// The facts of the core's seam for one call.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Facts {
    /// The session is in its main role, or it has no readable view (L-D8).
    #[serde(default)]
    pub main_role: bool,
    /// `[lines, files]` of the lead edit limit; `[0, 0]` with no readable view (L§6.1, L§6.7).
    #[serde(default)]
    pub limit: [u32; 2],
    /// The folders and files of zygo's own data, the session folder last (L§6.4 step 3b).
    #[serde(default)]
    pub own: Vec<PathBuf>,
    /// The time left of the guard's deadline, in ms (L§6.5).
    #[serde(default)]
    pub deadline_ms: u64,
}

/// The longest wait of a component call: under the hook limit `hook.role-guard` (4500 ms, the cap of D43).
pub const MAX_WAIT: Duration = Duration::from_millis(4000);

/// The call: the deny reply in the Claude Code shape, or none. `session` is the session folder as the component opens
/// it; `now` is Unix seconds.
pub fn run(payload: &str, facts: &Facts, session: &Path, now: i64) -> anyhow::Result<Option<Value>> {
    let input: Value = serde_json::from_str(payload)?;
    let Some(obj) = input.as_object() else { anyhow::bail!("hook input is not a JSON object") };
    let tool_name = obj.get("tool_name").and_then(Value::as_str);
    let has_agent_id = obj.contains_key("agent_id");
    let tool_input = obj.get("tool_input");
    if tool_name == Some(SKILL_TOOL) && !has_agent_id {
        let skill = tool_input.and_then(|i| i.get("skill")).and_then(Value::as_str);
        if let Some(skill) = skill.filter(|s| lead::is_execute_work(s)) {
            lead::start_run(session, skill, now).map_err(|e| anyhow::anyhow!(e))?;
        }
        return Ok(None);
    }
    let tool = tool_name.filter(|t| EDIT_TOOLS.iter().any(|e| e.eq_ignore_ascii_case(t)));
    let Some(tool) = tool.filter(|_| !has_agent_id) else { return Ok(None) };
    if !facts.main_role {
        return Ok(None);
    }
    let limit = Limit { lines: facts.limit[0], files: facts.limit[1] };
    let cwd = obj.get("cwd").and_then(Value::as_str);
    let deadline = Instant::now() + Duration::from_millis(facts.deadline_ms).min(MAX_WAIT);
    let reason = if !lead::in_run(session) {
        match lead::decide_outside_run(tool, tool_input, cwd, &facts.own) {
            Decision::NoCount(why) => format!("zygo: this edit is refused: {why}. {DELEGATE}"),
            _ => return Ok(None),
        }
    } else if limit.lines == 0 || limit.files == 0 {
        DENY_REASON.to_string()
    } else {
        match lead::decide(tool, tool_input, cwd, limit, &facts.own, Some(session), deadline) {
            Decision::Permit => return Ok(None),
            Decision::OverLines { lines, limit } => format!(
                "zygo: this edit is above the lead edit limit: the change that is not committed would be {lines} changed lines (limit {limit}). {COUNT} {TAIL}"
            ),
            Decision::OverFiles { files, limit } => {
                format!("zygo: this edit is above the lead edit limit: the change that is not committed would be in {files} files (limit {limit}). {COUNT} {TAIL}")
            }
            Decision::NoCount(why) => format!("zygo: the lead edit limit cannot be measured ({why}). {TAIL}"),
        }
    };
    let kind = Kind::Guard { guard: "lead".into(), level: "enforce".into() };
    // The lead's log is `main`. `Ok(None)` is a full log: the refusal stands. `Err` is a C6 error.
    log::lock(&session.join("work"), "main")?.append(&LogLine { n: 0, ts: now, kind })?;
    Ok(Some(json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": reason}})))
}
