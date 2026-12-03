use std::path::PathBuf;
use std::time::Instant;

use serde_json::Value;
use zygo_config::Level;
use zygo_core::hook::{HookInput, HookOutput, HookReply};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_work::lead_edit::{self, Decision, Limit};
use zygo_work::log::{self, Kind, LogLine};
use zygo_work::policy::Guard;

const EDIT_TOOLS: [&str; 3] = ["Edit", "Write", "NotebookEdit"];

/// The tool whose `execute-work` call by the main loop starts an execute run (lead quick-edit design L§6.12).
const SKILL_TOOL: &str = "Skill";

/// The last sentence of T1, T2 and T3 (lead quick-edit design L§6.6, L§6.12): the delegation and the operator's reset.
const TAIL: &str = "Delegate this change to the zygo-code subagent with the files, the change and how to check it, or ask the operator to reset the count with /zygo:lead-edit reset.";

/// The sentence of T1 and T2 before `TAIL` (L§6.12): the count is of the whole checkout, not of this edit only.
const COUNT: &str = "The count includes the change in the checkout that is not committed yet, so even a small change goes to zygo-code.";

/// The delegation sentence of T0 and of the own-data refusal outside an execute run (L§6.6, L§6.12): no reset.
const DELEGATE: &str = "Delegate this change to the zygo-code subagent with the files, the change and how to check it.";

/// L§6.6 T0: the limit is 0, or there is no readable session view.
const DENY_REASON: &str =
    "zygo: the lead does not edit files. Delegate this change to the zygo-code subagent with the files, the change and how to check it.";

/// §8.3 and the lead quick-edit design (L§6.1, L§6.4, L§6.12): during an execute run, a file edit of the lead (no
/// `agent_id` key) passes while the change that is not committed stays inside the lead edit limit, and each edit of a
/// file in no git work tree passes. Outside an execute run each lead edit passes but one of zygo's own data. A `Skill`
/// call of the lead that starts `execute-work` writes the run record and passes; a subagent and every other tool pass.
/// Each refusal first appends a `guard` line to `main.jsonl` (§13.4 note, §20 #36); a write error is a C6 error.
pub fn run(input: &HookInput) -> anyhow::Result<HookOutput> {
    guard_in(input, SessionDir::from_env().as_ref())
}

/// `run` with the session directory given, so tests do not read the environment. The deadline of the git calls and
/// the file reads is 5 s from here (L§6.5).
pub fn guard_in(input: &HookInput, dir: Option<&SessionDir>) -> anyhow::Result<HookOutput> {
    guard_at(input, dir, Instant::now() + lead_edit::BOUND)
}

/// `guard_in` with the deadline given, so no test waits on the bound. The folders of zygo's own data are those of the
/// environment (`Paths::own_data`).
pub fn guard_at(input: &HookInput, dir: Option<&SessionDir>, deadline: Instant) -> anyhow::Result<HookOutput> {
    guard_roots(input, dir, deadline, &Paths::from_env().own_data())
}

/// `guard_at` with the folders of zygo's own data given (`own`), so a test does not read them from the environment.
/// The session directory `dir` is one more such folder (lead quick-edit design L§6.4 step 3b).
pub fn guard_roots(input: &HookInput, dir: Option<&SessionDir>, deadline: Instant, own: &[PathBuf]) -> anyhow::Result<HookOutput> {
    if input.tool_name.as_deref() == Some(SKILL_TOOL) && !input.has_agent_id {
        return start_run(input, dir);
    }
    let tool = input.tool_name.as_deref().filter(|t| EDIT_TOOLS.iter().any(|e| e.eq_ignore_ascii_case(t)));
    let Some(tool) = tool.filter(|_| !input.has_agent_id) else { return Ok(HookOutput::None) };
    // No session directory or no readable view: the limit is 0 (L§6.1, L-D8).
    let view = dir.and_then(|d| SessionView::load(d).ok());
    if view.as_ref().is_some_and(|v| v.effective_role.as_deref() != Some(v.main_role.as_str())) {
        return Ok(HookOutput::None);
    }
    // A view value above its range is read as 0 (L§6.7).
    let [lines, files] = view.map_or([0, 0], |v| v.lead_edit_limit());
    let limit = Limit { lines, files };
    let cwd = input.raw.get("cwd").and_then(Value::as_str);
    let own: Vec<PathBuf> = own.iter().cloned().chain(dir.map(|d| d.root.clone())).collect();
    let reason = if !dir.is_some_and(|d| lead_edit::in_run(&d.root)) {
        // L§6.12: no execute run (no session directory, no record, or a record that cannot be read): no limit, also
        // a limit of 0; only a path that resolves into zygo's own data is refused. A reset cannot help there.
        match lead_edit::decide_outside_run(tool, input.tool_input.as_ref(), cwd, &own) {
            Decision::NoCount(why) => format!("zygo: this edit is refused: {why}. {DELEGATE}"),
            _ => return Ok(HookOutput::None),
        }
    } else if limit.lines == 0 || limit.files == 0 {
        // L§6.4 step 1: no git call.
        DENY_REASON.to_string()
    } else {
        match lead_edit::decide(tool, input.tool_input.as_ref(), cwd, limit, &own, dir.map(|d| d.root.as_path()), deadline) {
            Decision::Permit => return Ok(HookOutput::None),
            Decision::OverLines { lines, limit } => format!(
                "zygo: this edit is above the lead edit limit: the change that is not committed would be {lines} changed lines (limit {limit}). {COUNT} {TAIL}"
            ),
            Decision::OverFiles { files, limit } => {
                format!("zygo: this edit is above the lead edit limit: the change that is not committed would be in {files} files (limit {limit}). {COUNT} {TAIL}")
            }
            Decision::NoCount(why) => format!("zygo: the lead edit limit cannot be measured ({why}). {TAIL}"),
        }
    };
    if let Some(dir) = dir {
        let kind = Kind::Guard { guard: Guard::Lead.name().into(), level: Level::Enforce.name().into() };
        let ts = time::OffsetDateTime::now_utc().unix_timestamp();
        // The lead's log is `main` (`agent_of`). `Ok(None)` is a full log: the refusal stands. `Err` is a C6 error.
        log::lock(&dir.work(), "main")?.append(&LogLine { n: 0, ts, kind })?;
    }
    Ok(HookOutput::Json((input.agent.spec().hook_output)(&HookReply::Deny { reason: &reason })))
}

/// L§6.12: a `Skill` call of the main loop. The `execute-work` skill (`lead_edit::is_execute_work`) writes the run
/// record in the session directory; the call always passes. A write error is a C6 error (the call still passes).
fn start_run(input: &HookInput, dir: Option<&SessionDir>) -> anyhow::Result<HookOutput> {
    let skill = input.tool_input.as_ref().and_then(|i| i.get("skill")).and_then(Value::as_str);
    if let (Some(skill), Some(dir)) = (skill.filter(|s| lead_edit::is_execute_work(s)), dir) {
        lead_edit::start_run(&dir.root, skill)?;
    }
    Ok(HookOutput::None)
}
