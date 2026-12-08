//! The hook `work` (§13.3; PH-24): `begin` on `work_begin`, one line per tool call, the fold on `SubagentStop`, and
//! the lead-only refusals of `work_verdict` and `plan_status`. The code of `crates/zygo-work/src/hooks.rs` (`run_with`
//! and what it calls) on the copies [`crate::wlog`], [`crate::fold`] and [`crate::current`].
//!
//! The core's work seam (`zygo_work::hooks::run_with`) keeps the toggle rule of the hook (`units_on`) and gives the
//! facts of the call (`work-units.facts`): the CLI event, the client, the session ID and, for a `begin` and a
//! `SubagentStop` of a `zygo-` subagent, the guard levels in force and (for a `begin`) the current work item of the
//! config of the call's folder (team and repository layers, session overrides). The core loads that config and looks
//! the item up, as its guard seam and its launcher do, and writes their stderr lines. A row goes to the usage store
//! through `work-units.write`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use anyhow::anyhow;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::begin::BeginArgs;
use crate::fold::{self, WorkUnitRow};
use crate::wlog::{self as log, AgentLock, Begin, CheckResult, Kind, LogLine};

/// The facts of the core's work seam for one call of the hook `work`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Facts {
    /// The `--event` value of the hook command (`begin`, `verdict`, `status`).
    #[serde(default)]
    pub cli_event: Option<String>,
    /// The client of the hook command (`claude-code`, `opencode`): its MCP tool-name form.
    #[serde(default)]
    pub client: String,
    /// `SessionView.session`, else the session folder's name.
    #[serde(default)]
    pub session: String,
    /// The guard levels in force for the call's folder; none when its config does not load or was not read.
    #[serde(default)]
    pub levels: Option<BTreeMap<String, String>>,
    /// The current work item of the call's folder for a `begin` (§13.2, `zygo_work::current::resolve` on the
    /// `[work] sources` of that config); none when there is none or the config was not read.
    #[serde(default)]
    pub item: Option<Item>,
    /// The clock of the call, Unix seconds (`HookCtx::now`); none: the component's wall clock.
    #[serde(default)]
    pub now: Option<i64>,
}

/// The current work item as the hook `work` reads it: its unit id and its hints.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Item {
    pub unit: String,
    #[serde(default)]
    pub check_hint: Option<String>,
    #[serde(default)]
    pub files_hint: Vec<String>,
}

/// Everything a call reads besides its input; tests build it without the host.
pub struct Ctx<'a> {
    /// The work log folder of the session (`<session>/work`).
    pub work_dir: PathBuf,
    pub facts: Facts,
    /// Unix seconds.
    pub now: i64,
    /// The row into the usage store (`work-units.write`).
    pub write_row: &'a dyn Fn(&WorkUnitRow) -> Result<(), String>,
    /// The canonical form of a path (`probe.realpath` in the component).
    pub canonical: &'a dyn Fn(&Path) -> Option<PathBuf>,
    /// Something is at the path, links followed.
    pub exists: &'a dyn Fn(&Path) -> bool,
    /// The stderr lines that the call writes and goes on (C6: `HookCtx.warn` of the core).
    pub warnings: RefCell<Vec<String>>,
}

impl Ctx<'_> {
    fn warn(&self, line: &str) {
        self.warnings.borrow_mut().push(line.to_string());
    }
}

/// The output of a call: none, or a hook reply in the Claude Code shape (both clients read it).
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    None,
    Json(Value),
}

/// The parts of the hook input that the hook reads (`zygo_core::hook::HookInput`).
struct Input {
    event: Option<String>,
    tool_name: Option<String>,
    tool_input: Option<Value>,
    has_agent_id: bool,
    agent_id: Option<String>,
    raw: Value,
}

impl Input {
    fn parse(payload: &str) -> anyhow::Result<Input> {
        let raw: Value = serde_json::from_str(payload)?;
        let Some(obj) = raw.as_object() else { anyhow::bail!("hook input is not a JSON object") };
        let text = |k: &str| obj.get(k).and_then(Value::as_str).map(str::to_owned);
        Ok(Input {
            event: text("hook_event_name"),
            tool_name: text("tool_name"),
            tool_input: obj.get("tool_input").cloned(),
            has_agent_id: obj.contains_key("agent_id"),
            agent_id: text("agent_id"),
            raw,
        })
    }
}

/// The reply text of the export `hook` for the core's work seam: `{"reply": <hook reply or null>, "warn": [<line>,
/// ..]}`; an error of the call (the core hook's `Err`, one `zygo hook: ` stderr line, no output) is a line feed and
/// its text.
pub fn run(payload: &str, ctx: &Ctx) -> String {
    match Input::parse(payload).and_then(|i| run_with(&i, ctx)) {
        Err(e) => format!("\n{e:#}"),
        Ok(o) => {
            let reply = match o {
                Out::None => Value::Null,
                Out::Json(v) => v,
            };
            json!({"reply": reply, "warn": ctx.warnings.borrow().clone()}).to_string()
        }
    }
}

fn cwd_of(input: &Input) -> anyhow::Result<PathBuf> {
    match input.raw.get("cwd").and_then(Value::as_str) {
        Some(c) => Ok(PathBuf::from(c)),
        None => crate::sys::cwd().map_err(Into::into),
    }
}

fn agent_of(input: &Input) -> anyhow::Result<(String, Option<String>)> {
    if !input.has_agent_id {
        return Ok(("main".into(), None));
    }
    let id = input.agent_id.clone().ok_or_else(|| anyhow!("agent_id is not a string"))?;
    Ok((id, input.raw.get("agent_type").and_then(Value::as_str).map(String::from)))
}

fn is_zygo(agent_type: Option<&str>) -> bool {
    agent_type.is_some_and(|t| t.starts_with("zygo-"))
}

/// The deny reason for `work_verdict` inside a subagent (§13.3: lead only).
pub const VERDICT_LEAD_ONLY: &str = "zygo: work_verdict is for the lead only. Report your result to the lead; the lead records the verdict.";
/// The refusal of the status tool inside a subagent (status line design SL§6.7 "Lead only").
pub const STATUS_LEAD_ONLY: &str = "plan_status is for the lead; put your status in your report";

/// `HookReply::Deny` in the Claude Code shape (`zygo_core::client::claude_code::hook_output`).
fn deny(reason: &str) -> Out {
    Out::Json(json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": reason}}))
}

fn open_unit(g: &AgentLock, agent: &str, ctx: &Ctx) -> Option<Begin> {
    g.read_begin().unwrap_or_else(|_| {
        ctx.warn(&format!("zygo hook: work: {agent}.begin.json does not parse; treated as no open unit"));
        None
    })
}

fn run_with(input: &Input, ctx: &Ctx) -> anyhow::Result<Out> {
    let cli = ctx.facts.cli_event.as_deref();
    if cli == Some("verdict") {
        return Ok(if input.has_agent_id { deny(VERDICT_LEAD_ONLY) } else { Out::None });
    }
    if cli == Some("status") {
        return Ok(if input.has_agent_id { deny(STATUS_LEAD_ONLY) } else { Out::None });
    }
    // The folder is read first, as in the core hook: a payload with none and no current folder is an error.
    cwd_of(input)?;
    if cli == Some("begin") {
        begin(input, ctx)?;
        return Ok(Out::None);
    }
    match input.event.as_deref() {
        Some("PostToolUse" | "PostToolUseFailure") => post_tool(input, ctx),
        Some("SubagentStop") => subagent_stop(input, ctx),
        _ => Ok(Out::None),
    }
}

fn begin(input: &Input, ctx: &Ctx) -> anyhow::Result<()> {
    let (agent, agent_type) = agent_of(input)?;
    if input.has_agent_id && !is_zygo(agent_type.as_deref()) {
        return Ok(());
    }
    let mut args = BeginArgs::parse(input.tool_input.as_ref().unwrap_or(&Value::Null)).map_err(|e| anyhow!("work_begin: {e}"))?;
    if (args.check.is_empty() || args.files.is_empty())
        && let Some(item) = ctx.facts.item.clone()
    {
        let u = item.unit;
        if args.unit == u || args.unit.starts_with(&format!("{u}:")) {
            if args.check.is_empty()
                && let Some(h) = item.check_hint
            {
                args.check = h;
            }
            if args.files.is_empty() {
                args.files = item.files_hint;
            }
        }
    }
    args.validate().map_err(|e| anyhow!("work_begin: {e}"))?;
    let levels = ctx.facts.levels.clone();
    let wd = &ctx.work_dir;
    let g = log::lock(wd, &agent)?;
    let old = open_unit(&g, &agent, ctx);
    if let Some(o) = &old
        && o.unit == args.unit
        && o.round == args.round
    {
        if o.stopped_at.is_some() {
            g.write_begin(Some(&Begin { stopped_at: None, ..o.clone() }))?;
        }
        return Ok(());
    }
    let at = |kind| LogLine { n: 0, ts: ctx.now, kind };
    if old.is_some() {
        g.append(&at(Kind::End { reason: "superseded".into() }))?;
    }
    let result = match g.append(&at(Kind::Begin { unit: args.unit.clone(), round: args.round }))? {
        None => {
            g.write_begin(None)?;
            Err(anyhow!("work log full"))
        }
        Some(offset) => {
            if let Some(levels) = levels {
                g.append(&at(Kind::Levels { levels }))?;
            }
            g.write_begin(Some(&Begin {
                unit: args.unit,
                round: args.round,
                check: args.check,
                files: args.files,
                began_at: ctx.now,
                offset,
                session: ctx.facts.session.clone(),
                agent_type,
                stopped_at: None,
                edit_root: None,
            }))?;
            Ok(())
        }
    };
    drop(g);
    if let Some(o) = old
        && let Some(mut row) = fold::fold_begin(wd, &agent, &o)
    {
        row.ended_at = Some(o.stopped_at.unwrap_or(ctx.now));
        (ctx.write_row)(&row).map_err(|e| anyhow!(e))?;
    }
    result
}

const EDIT_TOOLS: [&str; 3] = ["Edit", "Write", "NotebookEdit"];
/// The navigation tools of the two navigation plugins, act101 and act-lite (§10.5, NP§6.3).
const NAV_TOOLS: [&str; 4] = ["skeleton", "symbols", "symbols_batch", "repo_outline"];
/// The MCP server names of the two navigation plugins (NP§6.3).
const NAV_SERVERS: [&str; 2] = ["act101", "act-lite"];
const NAV_KEYS: [&str; 5] = ["path", "file_path", "file", "paths", "files"];

fn canon(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            Value::Object(keys.into_iter().map(|k| (k.clone(), canon(&m[k]))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(canon).collect()),
        x => x.clone(),
    }
}

/// 16 hex of SHA-256 of `<tool>\n<input with sorted keys>`.
fn call_hash(tool: &str, input: &Value) -> String {
    hex::encode(Sha256::digest(format!("{tool}\n{}", canon(input)).as_bytes()))[..16].to_string()
}

/// The repository root holding `p`: the nearest ancestor with a `.git` entry, after resolving the nearest existing
/// ancestor.
fn repo_root(p: &Path, ctx: &Ctx) -> Option<String> {
    let start = p.ancestors().find_map(|a| (ctx.canonical)(a))?;
    start.ancestors().find(|a| (ctx.exists)(&a.join(".git"))).map(|a| a.to_string_lossy().into_owned())
}

fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// The server of the MCP tool name `name` for `tool` in the client's form (`ClientSpec::mcp_server`).
fn mcp_server<'a>(client: &str, name: &'a str, tool: &str) -> Option<&'a str> {
    match client {
        "opencode" => name.strip_suffix(tool)?.strip_suffix('_'),
        _ => name.strip_suffix(tool)?.strip_prefix("mcp__")?.strip_suffix("__"),
    }
}

fn nav_tool(name: &str, client: &str) -> bool {
    NAV_TOOLS.iter().any(|t| mcp_server(client, name, t).is_some_and(|s| NAV_SERVERS.iter().any(|n| s.ends_with(n))))
}

fn nav_paths(input: &Value, cwd: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for k in NAV_KEYS {
        let vals: Vec<&str> = match input.get(k) {
            Some(Value::String(s)) => vec![s.as_str()],
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
            _ => continue,
        };
        out.extend(vals.into_iter().map(|p| normalize(&cwd.join(p)).to_string_lossy().into_owned()));
    }
    out
}

fn fits(l: &LogLine) -> bool {
    serde_json::to_string(&LogLine { n: log::MAX_LINES, ..l.clone() }).is_ok_and(|s| s.len() < log::MAX_LINE_BYTES)
}

fn push_pr(cmd: &str) -> (bool, bool) {
    let (mut pushed, mut pr) = (false, false);
    for seg in cmd.split([';', '|', '&', '\n']) {
        let w: Vec<&str> = seg.split_whitespace().collect();
        pr |= w.starts_with(&["gh", "pr", "create"]);
        if w.first() == Some(&"git") {
            let mut i = 1;
            while let Some(x) = w.get(i)
                && x.starts_with('-')
            {
                i += if *x == "-C" || *x == "-c" { 2 } else { 1 };
            }
            pushed |= w.get(i) == Some(&"push");
        }
    }
    (pushed, pr)
}

fn repeated(tail: &[(u64, LogLine)], h: &str) -> bool {
    let mut calls = 0;
    for (_, l) in tail.iter().rev() {
        match &l.kind {
            Kind::Edit { .. } => return false,
            Kind::Call { h: x, .. } | Kind::Failed { h: x, .. } => {
                if x == h {
                    return true;
                }
                calls += 1;
                if calls == log::REPEAT_WINDOW {
                    return false;
                }
            }
            _ => {}
        }
    }
    false
}

/// `{"t":"guard","guard":"repeat","level":"monitor"}` (§13.4: monitor only).
fn repeat_event() -> Kind {
    Kind::Guard { guard: "repeat".into(), level: "monitor".into() }
}

fn post_tool(input: &Input, ctx: &Ctx) -> anyhow::Result<Out> {
    let cwd = cwd_of(input)?;
    let (agent, _) = agent_of(input)?;
    let tool = input.tool_name.clone().unwrap_or_default();
    let tin = input.tool_input.clone().unwrap_or(Value::Null);
    let h = call_hash(&tool, &tin);
    let background = tin.get("run_in_background") == Some(&Value::Bool(true));
    let failed = input.event.as_deref() == Some("PostToolUseFailure") || input.raw.pointer("/tool_response/interrupted") == Some(&Value::Bool(true));
    let edit = if !failed && EDIT_TOOLS.contains(&tool.as_str()) {
        ["file_path", "notebook_path"].iter().find_map(|k| tin.get(k)?.as_str()).map(|p| {
            let p = cwd.join(p);
            Kind::Edit { root: p.parent().and_then(|d| repo_root(d, ctx)) }
        })
    } else {
        None
    };
    if !failed
        && !input.has_agent_id
        && EDIT_TOOLS.contains(&tool.as_str())
        && let Some(p) = ["file_path", "notebook_path"].iter().find_map(|k| tin.get(k)?.as_str())
        && let Some(session) = ctx.work_dir.parent()
    {
        crate::lead::note_written(session, &cwd.join(p), std::time::Instant::now() + std::time::Duration::from_secs(2));
    }
    let mut nav = None;
    if !failed && nav_tool(&tool, &ctx.facts.client) {
        let mut paths = nav_paths(&tin, &cwd);
        while !paths.is_empty() && !fits(&LogLine { n: 0, ts: ctx.now, kind: Kind::Navigated { paths: paths.clone() } }) {
            paths.pop();
        }
        nav = (!paths.is_empty()).then_some(Kind::Navigated { paths });
    }
    let command = if tool == "Bash" { tin.get("command").and_then(Value::as_str) } else { None };
    let (pushed, pr) = command.filter(|_| !failed).map_or((false, false), push_pr);

    let g = log::lock(&ctx.work_dir, &agent)?;
    let tail = g.tail();
    let b = open_unit(&g, &agent, ctx);
    if let Some(b) = &b {
        let mut next = Begin { stopped_at: None, ..b.clone() };
        if let Some(Kind::Edit { root }) = &edit {
            next.edit_root = root.clone();
        }
        if next != *b {
            g.write_begin(Some(&next))?;
        }
    }
    let mut kinds = vec![if failed { Kind::Failed { tool: tool.clone(), h: h.clone() } } else { Kind::Call { tool: tool.clone(), h: h.clone() } }];
    if repeated(&tail, &h) {
        kinds.push(Kind::Repeat { tool });
        kinds.push(repeat_event());
    }
    kinds.extend(edit);
    kinds.extend(nav);
    if let (Some(b), Some(cmd)) = (&b, command)
        && !background
        && let Some(d) = check_dir(cmd, &b.check)
    {
        let dir = d.map_or_else(|| cwd.clone(), |d| cwd.join(d));
        if b.edit_root.as_deref().is_none_or(|r| repo_root(&dir, ctx).as_deref() == Some(r)) {
            kinds.push(Kind::Check { result: if failed { CheckResult::Failed } else { CheckResult::Passed } });
        }
    }
    if pushed {
        kinds.push(Kind::Pushed);
    }
    if pr {
        kinds.push(Kind::PrOpened);
    }
    for kind in kinds {
        let l = LogLine { n: 0, ts: ctx.now, kind };
        if !fits(&l) {
            let t = serde_json::to_value(&l.kind).ok().and_then(|v| v["t"].as_str().map(String::from)).unwrap_or_default();
            ctx.warn(&format!("zygo hook: work log line over 1 KiB dropped ({t})"));
            continue;
        }
        g.append(&l)?;
    }
    Ok(Out::None)
}

fn subagent_stop(input: &Input, ctx: &Ctx) -> anyhow::Result<Out> {
    let (agent, agent_type) = agent_of(input)?;
    if !is_zygo(agent_type.as_deref()) {
        return Ok(Out::None);
    }
    let claims_level = ctx.facts.levels.as_ref().map(|l| l.get("claims").cloned().unwrap_or_else(|| "monitor".into()));
    let wd = &ctx.work_dir;
    let g = log::lock(wd, &agent)?;
    let Some(b) = open_unit(&g, &agent, ctx) else { return Ok(Out::None) };
    let claims_out = match &claims_level {
        Some(level) if !b.check.is_empty() => claims(&g, &b, level, ctx),
        _ => Ok(Out::None),
    };
    match (claims_out, stop_fold(g, &b, wd, &agent, ctx)) {
        (Ok(out), Ok(())) => Ok(out),
        (Err(e), Ok(())) => {
            ctx.warn(&format!("zygo hook: claims: {e:#}"));
            Ok(Out::None)
        }
        (Ok(_), Err(e)) => Err(e),
        (Err(c), Err(e)) => Err(e.context(format!("claims: {c:#}"))),
    }
}

fn stop_fold(g: AgentLock, b: &Begin, wd: &Path, agent: &str, ctx: &Ctx) -> anyhow::Result<()> {
    g.write_begin(Some(&Begin { stopped_at: Some(ctx.now), ..b.clone() }))?;
    drop(g);
    if let Some(mut row) = fold::fold_begin(wd, agent, b) {
        row.ended_at = Some(ctx.now);
        (ctx.write_row)(&row).map_err(|e| anyhow!(e))?;
    }
    Ok(())
}

/// Claims (§13.4) under `g`, before `stopped_at` and the fold (`crates/zygo-work/src/guards.rs` `claims`).
fn claims(g: &AgentLock, b: &Begin, level: &str, ctx: &Ctx) -> anyhow::Result<Out> {
    let tail = g.tail();
    if !tail.iter().any(|(o, _)| *o == b.offset) || tail.iter().any(|(_, l)| l.kind == Kind::Overflow) {
        return Ok(Out::None);
    }
    let unit: Vec<&Kind> = tail.iter().filter(|(o, _)| *o > b.offset).map(|(_, l)| &l.kind).collect();
    let checked = unit.iter().any(|k| matches!(k, Kind::Check { .. }));
    let last_edit = unit.iter().rposition(|k| matches!(k, Kind::Edit { .. }));
    let passed_after = |i: usize| unit[i..].iter().any(|k| matches!(k, Kind::Check { result: CheckResult::Passed }));
    if checked && last_edit.is_none_or(passed_after) {
        return Ok(Out::None);
    }
    let line = Kind::Guard { guard: "claims".into(), level: level.to_string() };
    let blocked_before = unit.contains(&&line);
    if g.append(&LogLine { n: 0, ts: ctx.now, kind: line })?.is_none() {
        return Ok(Out::None);
    }
    Ok(match level {
        "notify" => {
            let t = format!("zygo: this subagent did not run its acceptance check after its last edit (`{}`).", b.unit);
            Out::Json(json!({"hookSpecificOutput": {"hookEventName": "SubagentStop", "additionalContext": t}}))
        }
        "enforce" if !blocked_before => {
            let t = format!(
                "zygo: run the acceptance check `{}` alone, in the repository you changed, after your last edit, and quote its output in your report; say so if it fails.",
                b.check
            );
            Out::Json(json!({"decision": "block", "reason": t}))
        }
        _ => Out::None,
    })
}

/// `None`: `command` does not run `check`; `Some(dir)`: it does, with the `cd` directory if any (§13.3).
pub fn check_dir(command: &str, check: &str) -> Option<Option<String>> {
    let want = check.split_whitespace().collect::<Vec<_>>().join(" ");
    if want.is_empty() {
        return None;
    }
    if command.split_whitespace().collect::<Vec<_>>().join(" ") == want {
        return Some(None);
    }
    let mut rest = command.trim_start();
    let mut dir = None;
    if let Some(after) = rest.strip_prefix("cd")
        && after.starts_with(char::is_whitespace)
    {
        let after = after.trim_start();
        let parsed = match after.chars().next() {
            Some(q @ ('"' | '\'')) => after[1..].find(q).map(|i| (&after[1..1 + i], &after[2 + i..])),
            _ => {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                Some((&after[..end], &after[end..]))
            }
        };
        if let Some((d, tail)) = parsed
            && let Some(r) = tail.trim_start().strip_prefix("&&")
            && r.starts_with(char::is_whitespace)
        {
            if d.starts_with(['~', '$']) {
                return None;
            }
            dir = Some(d.to_string());
            rest = r;
        }
    }
    let mut w: Vec<&str> = rest.split_whitespace().collect();
    if w.last() == Some(&"2>&1") {
        w.pop();
    }
    loop {
        if w.join(" ") == want {
            return Some(dir);
        }
        let var = w.first().and_then(|x| x.split_once('=')).is_some_and(|(n, _)| {
            n.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        });
        if !var {
            return None;
        }
        w.remove(0);
    }
}
