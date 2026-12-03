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

/// The second sentence of each refusal text (lead quick-edit design L§6.6).
const TAIL: &str = "Delegate this change to the zygo-code subagent with the files, the change and how to check it.";

/// L§6.6 T0: the limit is 0, or there is no readable session view.
const DENY_REASON: &str =
    "zygo: the lead does not edit files. Delegate this change to the zygo-code subagent with the files, the change and how to check it.";

/// §8.3 and the lead quick-edit design (L§6.1, L§6.4): a file edit of the lead (no `agent_id` key) passes while the
/// change that is not committed stays inside the lead edit limit, and each edit of a file in no git work tree passes;
/// a subagent and every other tool pass. Each refusal first appends a `guard` line to `main.jsonl` (§13.4 note,
/// §20 #36); a write error is a C6 error.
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
    let reason = if limit.lines == 0 || limit.files == 0 {
        // L§6.4 step 1: no git call.
        DENY_REASON.to_string()
    } else {
        let cwd = input.raw.get("cwd").and_then(Value::as_str);
        let own: Vec<PathBuf> = own.iter().cloned().chain(dir.map(|d| d.root.clone())).collect();
        match lead_edit::decide(tool, input.tool_input.as_ref(), cwd, limit, &own, dir.map(|d| d.root.as_path()), deadline) {
            Decision::Permit => return Ok(HookOutput::None),
            Decision::OverLines { lines, limit } => format!(
                "zygo: this edit is above the lead edit limit: the change that is not committed would be {lines} changed lines (limit {limit}). {TAIL}"
            ),
            Decision::OverFiles { files, limit } => {
                format!("zygo: this edit is above the lead edit limit: the change that is not committed would be in {files} files (limit {limit}). {TAIL}")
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
