//! `workspace_down` (workspaces design AU65): the fallback of W§17 PW15. The tool is of the plugin `zygo-workspace`
//! of the default set (plugin host design PH§6.1, PH§6.13; PH-23): the plugin reads the workspace name and runs
//! `zygo down [--now] -- <name>` with `ZYGO_SESSION` set, in its own process group, for at most 5 s
//! (`spawn.run-until`). The zygo MCP server runs outside the agent's sandbox and lives for the whole agent session, so
//! the detached `down` (AU18) that it starts outlives the tool call.
//!
//! This row of `TOOLS` is the core shim of the tool (as the mail row, PH-21): its definition with no session, and the
//! gate of a pane member before the plugin is asked.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_core::session_view::SessionView;
use zygo_plugin_host::session::{Session, SessionOpts};
use zygo_plugin_host::{Call, Contribution, Outcome, Point, Reply};

use crate::tool::{McpCtx, Tool, ToolDef, ToolError};

pub const DESCRIPTION: &str = "Stop the workspace of this session. It runs zygo down for this workspace and returns at once. The workspace stops after your turn, so end your turn after the call. Set now to true to stop at once, without waiting for running subagents.";

/// The plugin of the tool.
const PLUGIN: &str = "zygo-workspace";
const NAME: &str = "workspace_down";
/// The marker of an argument error in a reply of the plugin.
const INVALID: &str = "Invalid params: ";

/// `workspace_down` only when `[features] workspace_tool` is on in the merged config and the session view has a
/// membership marker (AU58) of a pane member (not `direct`), from the plugin `zygo-workspace` of the session's
/// `plugins.json`. A view that cannot be read, a session without the plugin, or a tool list that fails lists no tool.
pub fn tools(ctx: &McpCtx) -> Vec<Box<dyn Tool>> {
    open(ctx, &Paths::from_env(), None).map(|t| Box::new(t) as Box<dyn Tool>).into_iter().collect()
}

/// [`tools`] with the paths of the session and, as a test seam, the file that `exec zygo` runs (`None`: the running
/// binary).
#[doc(hidden)]
pub fn open(ctx: &McpCtx, paths: &Paths, zygo: Option<PathBuf>) -> Option<WorkspaceDown> {
    if !ctx.features.workspace_tool {
        return None;
    }
    let dir = ctx.session_dir.as_ref()?;
    let ws = SessionView::load(dir).ok().and_then(|v| v.workspace)?;
    // Automatic enlistment: `down` stops the pane members and never a direct member, so the tool's text ("the launcher
    // stops this agent") is false there; a direct member gets no tool.
    if ws.member.direct {
        return None;
    }
    if !ActiveSet::load(dir).is_some_and(|s| s.plugins.iter().any(|p| p.name == PLUGIN)) {
        return None;
    }
    let pool = match zygo {
        None => super::plugin::shared_pool().unwrap_or_else(|| {
            let opts = SessionOpts::default();
            Arc::new(Mutex::new(Session::open_with(dir, paths, super::plugin::git_builder(), opts)))
        }),
        Some(zygo) => {
            let opts = SessionOpts { zygo_program: Some(zygo), ..Default::default() };
            Arc::new(Mutex::new(Session::open_with(dir, paths, super::plugin::git_builder(), opts)))
        }
    };
    let mut session = pool.lock().unwrap_or_else(|e| e.into_inner());
    // D64: the first-party plugin only, never a plugin of that name from another source.
    let c = session.first_party_contribution(Point::Tool, PLUGIN, NAME)?;
    let defs = match session.call(&c, Call::ToolList) {
        Outcome::Contributed(Reply::Tools(defs)) => defs,
        _ => {
            let _ = writeln!(std::io::stderr().lock(), "zygo mcp: plugin {PLUGIN}: tool list failed; its tools are not listed");
            return None;
        }
    };
    let d = defs.into_iter().find(|d| d.name == NAME)?;
    let input_schema = serde_json::from_str::<Value>(&d.input_schema).ok().filter(Value::is_object)?;
    let def = ToolDef { name: NAME.into(), description: d.description, input_schema };
    drop(session);
    Some(WorkspaceDown { pool, contribution: c, def })
}

/// The definitions of the row, with no session (FM§6.15). The same definition for each member kind: `tools` gates a
/// direct member, `defs` does not.
pub fn defs(_direct: bool) -> Vec<ToolDef> {
    vec![down_def()]
}

fn down_def() -> ToolDef {
    ToolDef {
        name: NAME.into(),
        description: DESCRIPTION.into(),
        input_schema: json!({"type": "object", "properties": {"now": {"type": "boolean"}}, "additionalProperties": false}),
    }
}

/// The tool `workspace_down` of the plugin.
pub struct WorkspaceDown {
    /// The session of the plugin `zygo-workspace`.
    pool: Arc<Mutex<Session>>,
    contribution: Contribution,
    def: ToolDef,
}

impl Tool for WorkspaceDown {
    fn def(&self) -> ToolDef {
        self.def.clone()
    }

    /// The plugin's call. The reply is the text as it is (`Value::String`); an error that starts with `Invalid params: `
    /// is invalid params with the rest of the text, as today; a fault names the plugin (PH§6.5).
    fn call(&self, args: Value) -> Result<Value, ToolError> {
        let mut session = self.pool.lock().unwrap_or_else(|e| e.into_inner());
        if session.is_off(PLUGIN) {
            return Err(ToolError::Failed(format!("plugin {PLUGIN} off: faults; tool {NAME} has no result")));
        }
        match session.call(&self.contribution, Call::ToolCall { args: args.to_string() }) {
            Outcome::Contributed(Reply::ToolResult(r)) if r.is_error => match r.text.strip_prefix(INVALID) {
                Some(rest) => Err(ToolError::InvalidParams(rest.to_string())),
                None => Err(ToolError::Failed(r.text)),
            },
            Outcome::Contributed(Reply::ToolResult(r)) => Ok(Value::String(r.text)),
            Outcome::Contributed(_) => Err(ToolError::Failed(format!("plugin {PLUGIN}: tool {NAME}: not a tool result"))),
            Outcome::Absent(kind) => Err(ToolError::Failed(format!("plugin {PLUGIN}: tool {NAME}: {}; no result", kind.as_str()))),
        }
    }
}
