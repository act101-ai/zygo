//! §8.6: the session text as additional context at session start; for a workspace member also the resume note and
//! the member record (workspaces design W§9.1, W§9.4; H1); for `--event subagent` the mechanics text only (session text
//! design T§7.2 item 2).

use std::io::Write;
use std::path::Path;

use serde_json::Value;
use zygo_core::client::SessionText;
use zygo_core::hook::{error_line, HookInput, HookOutput, HookReply};
use zygo_core::overrides::Overrides;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;

use crate::session_text::{build, mechanics};
use crate::workspace;

pub fn run(input: &HookInput) -> anyhow::Result<HookOutput> {
    let Some(d) = SessionDir::from_env() else { return Ok(HookOutput::None) };
    run_member(input, &d, &Paths::from_env(), &std::env::current_exe().unwrap_or_default(), &mut std::io::stdout())
}

pub fn run_in(input: &HookInput, dir: &SessionDir) -> anyhow::Result<HookOutput> {
    // T§6.3 item 2: one branch for every input with `agent_id`; the member part never runs for it.
    if input.has_agent_id {
        return subagent(input, dir);
    }
    if input.cli_event.as_deref() == Some("subagent") {
        return subagent_text(dir);
    }
    let v = SessionView::load(dir)?;
    Ok(output(v.agent, text_of(dir, &v)))
}

/// T§6.3 item 2: the output for an input with `agent_id`. A `zygo-` agent type (the rule of
/// `zygo_work::hooks::is_zygo`) gets nothing: its `--agents` prompt holds the mechanics text (§8.5). Any other
/// subagent gets the mechanics text on `SubagentStart`; a missing or non-string `agent_type` is not `zygo-`. Any
/// other event (a subagent `SessionStart` with `source: "compact"`) gets nothing; T§9.2 owns that copy.
fn subagent(input: &HookInput, dir: &SessionDir) -> anyhow::Result<HookOutput> {
    let zygo = input.raw.get("agent_type").and_then(Value::as_str).is_some_and(|t| t.starts_with("zygo-"));
    if zygo || input.event.as_deref() != Some("SubagentStart") {
        return Ok(HookOutput::None);
    }
    let v = SessionView::load(dir)?;
    let m = mechanics_with_overrides(dir, &v);
    Ok(HookOutput::Json((input.agent.spec().hook_output)(&HookReply::Context { event: "SubagentStart", text: &m })))
}

/// T§7.2 item 2: `session-start --event subagent` (the OpenCode transform for a request on a `zygo/` model that is
/// not the main role): the mechanics text with the overrides applied (T-C5), as plain text for every view agent;
/// no member part, no resume note, no write. A load error is the caller's error (T§14 item 1).
fn subagent_text(dir: &SessionDir) -> anyhow::Result<HookOutput> {
    Ok(HookOutput::Text(mechanics_with_overrides(dir, &SessionView::load(dir)?)))
}

/// The session text of `v` with the overrides of the session folder applied.
fn text_of(dir: &SessionDir, v: &SessionView) -> String {
    build(&with_overrides(dir, v))
}

/// `mechanics(v)` with the `results` and `work_units` overrides of the session folder applied (T-C5).
pub fn mechanics_with_overrides(dir: &SessionDir, v: &SessionView) -> String {
    mechanics(&with_overrides(dir, v))
}

/// A copy of `v` with the `results` and `work_units` overrides of the session folder applied.
fn with_overrides(dir: &SessionDir, v: &SessionView) -> SessionView {
    let mut v = v.clone();
    let ov = Overrides::load(dir);
    v.results = ov.results.unwrap_or(v.results);
    v.work_units = ov.work_units.unwrap_or(v.work_units);
    v
}

/// The hook output of `text` for `agent`, by the client's session text delivery mode.
fn output(agent: Agent, text: String) -> HookOutput {
    match agent.spec().session_text {
        SessionText::StartHook => {
            HookOutput::Json((agent.spec().hook_output)(&HookReply::Context { event: "SessionStart", text: &text }))
        }
        SessionText::PerRequest => HookOutput::Text(text),
    }
}

/// `run_in` with the member part (H1 D3, D11). The view is loaded as `run_in` loads it. A launch that is not a member
/// gets the output or the error of `run_in` and no other effect. The Claude Code `SessionStart` entry of a member is
/// `session-start --event member` (`input.cli_event == Some("member")`): the session folder is checked first, and a
/// folder that `workspace::check_folder` refuses gives one stderr line (the D2 text), the session text of `run_in`'s
/// read with no note (nothing when that read fails) and no write (attempt-2 review round 1, F3); after the check a
/// load error writes one session-log line and prints nothing (a `view.json` that is a FIFO, a folder or not JSON is a
/// load error); a `view.json` that is a link to a regular view loads, then writes one session-log line and gives the
/// session text with no note and no other change, as does an entry that is no longer a regular file after the load.
/// `--event subagent` (`input.cli_event == Some("subagent")`, the OpenCode transform for another role, T§7.2) gives
/// `subagent_text` before any member part.
/// Without the flag (a launch that is not a member, or an OpenCode request on the main role) a load error is `run_in`'s
/// error and that check does not run. A session folder that `workspace::check_folder` refuses skips the member part.
/// Else `workspace::session_start` runs; a Claude Code member's output is printed to `out` there, so the result is
/// `HookOutput::None`. A `view.json` that is a FIFO is a load error of `SessionView::load` (`<path>: is a FIFO`), with
/// no wait, for every launch (FIX-22).
pub fn run_member(
    input: &HookInput, dir: &SessionDir, paths: &Paths, zygo: &Path, out: &mut dyn Write,
) -> anyhow::Result<HookOutput> {
    if input.has_agent_id {
        return subagent(input, dir);
    }
    if input.cli_event.as_deref() == Some("subagent") {
        return subagent_text(dir);
    }
    let member = input.cli_event.as_deref() == Some("member");
    if member && let Err(e) = workspace::check_folder(dir) {
        // D2 (attempt-2 review round 1, F3): nothing is written into a refused folder; the session text of today's
        // read is printed with no note, and the refusal is the one stderr line.
        error_line(&format!("{e:#}"));
        return Ok(match SessionView::load(dir) {
            Ok(v) => output(v.agent, text_of(dir, &v)),
            Err(_) => HookOutput::None,
        });
    }
    let v = match SessionView::load(dir) {
        Ok(v) => v,
        Err(e) if member => {
            dir.append_log(&format!("workspace hook session-start: {e:#}"));
            return Ok(HookOutput::None);
        }
        Err(e) => return Err(e),
    };
    let text = text_of(dir, &v);
    if v.workspace.is_none() || workspace::check_folder(dir).is_err() {
        return Ok(output(v.agent, text));
    }
    if member {
        let view = dir.view_json();
        let refused = match std::fs::symlink_metadata(&view) {
            Ok(m) if m.file_type().is_symlink() => Some("is a link"),
            Ok(m) if !m.is_file() => Some("is not a regular file"),
            Ok(_) => None,
            // Gone since the load: nothing to change in it.
            Err(_) => return Ok(output(v.agent, text)),
        };
        if let Some(why) = refused {
            dir.append_log(&format!("workspace hook session-start: {}: {why}; not read", view.display()));
            return Ok(output(v.agent, text));
        }
    }
    Ok(match workspace::session_start(&input.raw, dir, &v, paths, zygo, out, &text)? {
        None => HookOutput::None,
        Some(t) => output(v.agent, t),
    })
}
