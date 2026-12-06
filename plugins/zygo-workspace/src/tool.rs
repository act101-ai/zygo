//! `workspace_down` (workspaces design AU65): the fallback of W§17 PW15. The zygo MCP server runs outside the agent's
//! sandbox and lives for the whole agent session, so the detached `down` (AU18) that it starts outlives the tool call.
//! This is the tool of `crates/zygo-mcp/src/tools/workspace_down.rs` before PH-23, on the host calls of [`Host`].

use std::path::Path;

use serde_json::Value;

use crate::{tool_state as state, Host, PAST_LIMIT, UNKNOWN_STATUS};

/// The `[features]` key of the tool (D21; default off). The plugin has no toggle of its own: the hook, the verbs and
/// the checks of the module `workspace` cannot be turned off (FM§6.3), so the tool's list checks the key.
pub const TOGGLE: &str = "workspace_tool";

/// The name of the tool.
pub const NAME: &str = "workspace_down";

/// The description of the tool.
pub const DESCRIPTION: &str = "Stop the workspace of this session. It runs zygo down for this workspace and returns at once. The workspace stops after your turn, so end your turn after the call. Set now to true to stop at once, without waiting for running subagents.";

/// The input schema: one optional boolean `now`.
pub const INPUT_SCHEMA: &str = r#"{"type":"object","properties":{"now":{"type":"boolean"}},"additionalProperties":false}"#;

/// The longest wait for the exit of `down` and for EOF on its stdout and stderr (AU65), in ms.
pub const LIMIT_MS: u64 = 5000;
const TIMED_OUT: &str = "zygo: down did not return within 5 s";
/// The note line when `down` exited but a process of its group still held stdout or stderr at the limit, and the
/// group was killed.
const HELD_STOPPED: &str = "zygo: a process of down still held its output after 5 s and was stopped";
/// The note line for the same case when the kernel had already reaped `down` (SIGCHLD ignored): no kill is sent.
const HELD_LEFT: &str = "zygo: a process of down still held its output after 5 s and was left running";
/// The most bytes kept of each of stdout and stderr (as `zygo_work::repo`).
const CAP: usize = 64 * 1024;
/// The marker of an argument error in a reply: the core shim gives the rest of the text as invalid params.
pub const INVALID: &str = "Invalid params: ";

/// The definition of the tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Def {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: &'static str,
}

/// The tool, only when [`TOGGLE`] is on and only for a pane member: `down` stops the pane members and never a direct member (automatic
/// enlistment), so a direct member and a session outside a workspace get no tool.
pub fn list(host: &dyn Host) -> Vec<Def> {
    if !host.toggle_on(TOGGLE) {
        return Vec::new();
    }
    match host.member() {
        Some(m) if !m.direct => vec![Def { name: NAME, description: DESCRIPTION, input_schema: INPUT_SCHEMA }],
        _ => Vec::new(),
    }
}

/// `now` (optional boolean) is the only key.
fn parse_now(args: &Value) -> Result<bool, String> {
    let Some(obj) = args.as_object() else {
        return Err(format!("{INVALID}arguments must be an object"));
    };
    if let Some(k) = obj.keys().find(|k| k.as_str() != "now") {
        return Err(format!("{INVALID}unknown key `{k}`; the only key is `now`"));
    }
    match obj.get("now") {
        None => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("{INVALID}now must be true or false")),
    }
}

/// The call of `name` with the JSON text `args`, for the member of the session: `Ok` is the reply text, `Err` the
/// error text (an argument error starts with [`INVALID`]). `root` is the root `workspace`.
pub fn call(host: &dyn Host, root: &Path, name: &str, args: &str) -> Result<String, String> {
    if name != NAME {
        return Err(format!("zygo-workspace has no tool {name}"));
    }
    let args: Value = serde_json::from_str(args).map_err(|e| format!("{INVALID}{e}"))?;
    let now = parse_now(&args)?;
    let Some(m) = host.member().filter(|m| !m.direct) else {
        return Err("zygo: this session is not in a workspace".to_string());
    };
    let ws_name = match state::read_name(root, &host.workspace_path(), &m.workspace) {
        Ok(Some(n)) => n,
        Ok(None) => return Err(format!("zygo: workspace {} has no state", m.workspace)),
        Err(e) => return Err(format!("zygo: workspace {}: {e}", m.workspace)),
    };
    // `--` ends the options of `zygo down` (W§12, M1), so a name that starts with `-` (AU84) is read as the name.
    let mut argv = vec!["down".to_string()];
    if now {
        argv.push("--now".to_string());
    }
    argv.push("--".to_string());
    argv.push(ws_name);
    let start = host.monotonic_ms();
    let ran = host.run_zygo(&argv, &[("ZYGO_SESSION".to_string(), host.session_id())], LIMIT_MS);
    let o = match ran {
        Ok(o) => o,
        Err(e) if e.contains(PAST_LIMIT) => return Err(TIMED_OUT.to_string()),
        Err(e) => {
            return Err(match e.split_once("cannot start: ") {
                Some((_, why)) => format!("zygo: down cannot start: {why}"),
                None => format!("zygo: down: {e}"),
            });
        }
    };
    // The host gives a result at the limit only when `down` exited and a process of its group still held a pipe.
    let held = host.monotonic_ms().saturating_sub(start) >= LIMIT_MS;
    let text = joined(&o.stdout, &o.stderr, held.then_some(if o.status == UNKNOWN_STATUS { HELD_LEFT } else { HELD_STOPPED }));
    match o.status {
        // An unknown status (the kernel reaped `down`, SIGCHLD ignored) counts as success, as in `zygo_work::repo`.
        UNKNOWN_STATUS | 0 => Ok(text),
        s if text.is_empty() => Err(format!("zygo: down exited with {}", status_text(s))),
        _ => Err(text),
    }
}

/// The text of a non-zero status, as `std::process::ExitStatus` shows a code; the host gives -1 for a stop by a
/// signal, whose number it does not pass.
fn status_text(s: i32) -> String {
    if s < 0 {
        "a signal".to_string()
    } else {
        format!("exit status: {s}")
    }
}

/// Stdout, then stderr, each cut at [`CAP`]; a newline between them when stdout does not end in one; trailing white
/// space removed; then the note line.
fn joined(out: &[u8], err: &[u8], note: Option<&str>) -> String {
    let mut text = String::from_utf8_lossy(&out[..out.len().min(CAP)]).into_owned();
    let err = String::from_utf8_lossy(&err[..err.len().min(CAP)]);
    if !text.is_empty() && !text.ends_with('\n') && !err.is_empty() {
        text.push('\n');
    }
    text.push_str(&err);
    let mut text = text.trim_end().to_string();
    if let Some(note) = note {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(note);
    }
    text
}
