//! The MCP tools of the session's plugins (plugin host design PH§6.3 row "MCP tool", PH§6.2 "Instances", PH§6.5).
//!
//! The plugins come from the active set that the launcher wrote to `plugins.json`. A plugin declares its tool names
//! in its manifest; its `list()` gives the description and the JSON schema of each. The tools of all plugins share one
//! pool: one [`Session`] behind a mutex, with one instance for each plugin. The server handles one request at a time,
//! so one instance for each plugin is enough (the pool size is the builder's, PH§10). A fault (trap, deadline,
//! memory) is an error result that names the plugin; the host drops the instance and makes a new one at the next call.

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use serde_json::Value;
use zygo_core::module::{HostCtx, Module, Toggle};
use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_plugin_host::session::Session;
use zygo_plugin_host::{Call, Contribution, GitBuilder, Outcome, Point, Reply};

use crate::tool::{McpCtx, Tool, ToolDef, ToolError};

/// The plugins of a session, shared by its plugin tools.
type Pool = Arc<Mutex<Session>>;

/// One stderr line of the MCP server. A closed or full stderr is ignored.
fn note(msg: &str) {
    let _ = writeln!(io::stderr().lock(), "zygo mcp: {msg}");
}

/// The hardened git builder of the `git` right (PH§6.4, PS-C1): `git_command` with the maintenance overrides.
pub fn git_builder() -> GitBuilder {
    Arc::new(|d: &std::path::Path| zygo_mail_sync::git::sync_git(d))
}

/// The plugins of the session of `ctx`: `None` with no session folder, no `plugins.json` or an empty set. Then the
/// engine does not start and the tools are the tools of the core.
pub fn open(ctx: &McpCtx, paths: &Paths, git: GitBuilder) -> Option<Session> {
    let dir = ctx.session_dir.as_ref()?;
    let set = ActiveSet::load(dir)?;
    if set.plugins.is_empty() {
        return None;
    }
    Some(Session::open(dir, paths, git))
}

/// The effective value of the `[features]` key `key` (D21) through the toggles of the process (HC§6.3). A key that is
/// not the toggle key of a module is off: the launcher refuses such a plugin.
fn toggle_on(h: &HostCtx<'_>, key: &str) -> bool {
    Module::ALL.iter().find(|m| matches!(m.spec().toggle, Toggle::Key(k) if k.key == key)).is_some_and(|m| h.toggles().on(*m))
}

/// The plugin tools of `session`, in the order of PH§6.3, without those of a plugin whose toggle is off (D21). The
/// definition of each tool is the entry of its name in the plugin's `list()`. A tool with no entry, or whose schema is
/// not a JSON object, is not listed, with one stderr line; so are the tools of a plugin whose `list()` faults.
pub fn tools(ctx: &McpCtx, mut session: Session) -> Vec<PluginTool> {
    let contributions = crate::tools::with_host(ctx, |h| session.contributions(Point::Tool, &|k| toggle_on(h, k)));
    let mut listed: Vec<(String, Option<Vec<zygo_plugin_host::ToolDef>>)> = Vec::new();
    for c in &contributions {
        if listed.iter().any(|(p, _)| *p == c.plugin) {
            continue;
        }
        let defs = match session.call(c, Call::ToolList) {
            Outcome::Contributed(Reply::Tools(defs)) => Some(defs),
            Outcome::Contributed(_) | Outcome::Absent(_) => {
                note(&format!("plugin {}: tool list failed; its tools are not listed", label(&session, &c.plugin)));
                None
            }
        };
        listed.push((c.plugin.clone(), defs));
    }

    let mut made = Vec::new();
    let mut parts = Vec::new();
    for c in contributions {
        let Some((_, Some(defs))) = listed.iter().find(|(p, _)| *p == c.plugin) else { continue };
        let plugin = label(&session, &c.plugin);
        let Some(d) = defs.iter().find(|d| d.name == c.name) else {
            note(&format!("plugin {plugin}: tool {} is not in its tool list; not listed", c.name));
            continue;
        };
        let schema = match serde_json::from_str::<Value>(&d.input_schema) {
            Ok(v) if v.is_object() => v,
            _ => {
                note(&format!("plugin {plugin}: tool {}: the input schema is not a JSON object; not listed", c.name));
                continue;
            }
        };
        let def = ToolDef { name: c.name.clone(), description: d.description.clone(), input_schema: schema };
        parts.push((c, plugin, def));
    }
    let pool: Pool = Arc::new(Mutex::new(session));
    for (contribution, plugin, def) in parts {
        made.push(PluginTool { pool: pool.clone(), contribution, plugin, def });
    }
    made
}

/// The tools of `plugins` that do not take a name of `core` (HC§6.8: the second of one name is refused, with one
/// line). Two plugin tools of one name do not occur: the host refuses the second at load.
pub fn without_core_names(core: &BTreeSet<String>, plugins: Vec<PluginTool>) -> Vec<PluginTool> {
    plugins
        .into_iter()
        .filter(|t| {
            let taken = core.contains(&t.def.name);
            if taken {
                note(&format!("plugin {}: tool {} is already a zygo tool; refused", t.plugin, t.def.name));
            }
            !taken
        })
        .collect()
}

/// `<marketplace>:<name>` of a plugin of the session, or its name.
fn label(session: &Session, plugin: &str) -> String {
    session.active().plugins.iter().find(|p| p.name == plugin).map(|p| p.label()).unwrap_or_else(|| plugin.to_string())
}

/// One MCP tool of one plugin contribution.
pub struct PluginTool {
    pool: Pool,
    contribution: Contribution,
    /// `<marketplace>:<name>`: the plugin in an error result.
    plugin: String,
    def: ToolDef,
}

impl PluginTool {
    /// `<marketplace>:<name>` of the tool's plugin.
    pub fn plugin(&self) -> &str {
        &self.plugin
    }
}

impl Tool for PluginTool {
    fn def(&self) -> ToolDef {
        self.def.clone()
    }

    /// The plugin's `call(name, args)`. A result with `is-error` is an error result with the plugin's text; a fault
    /// is an error result that names the plugin (PH§6.5).
    fn call(&self, args: Value) -> Result<Value, ToolError> {
        let name = &self.contribution.name;
        let mut session = self.pool.lock().unwrap_or_else(|e| e.into_inner());
        if session.is_off(&self.contribution.plugin) {
            return Err(ToolError::Failed(format!("plugin {} off: faults; tool {name} has no result", self.plugin)));
        }
        match session.call(&self.contribution, Call::ToolCall { args: args.to_string() }) {
            Outcome::Contributed(Reply::ToolResult(r)) if r.is_error => Err(ToolError::Failed(r.text)),
            Outcome::Contributed(Reply::ToolResult(r)) => Ok(Value::String(r.text)),
            Outcome::Contributed(_) => Err(ToolError::Failed(format!("plugin {}: tool {name}: not a tool result", self.plugin))),
            Outcome::Absent(kind) => Err(ToolError::Failed(format!("plugin {}: tool {name}: {}; no result", self.plugin, kind.as_str()))),
        }
    }
}
