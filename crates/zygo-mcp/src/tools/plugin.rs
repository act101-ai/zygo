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
use zygo_core::module::HostCtx;
use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_plugin_host::session::{Session, SessionOpts};
use zygo_plugin_host::{Call, Contribution, GitBuilder, Outcome, Point, Reply};

use crate::tool::{McpCtx, Tool, ToolDef, ToolError};

/// The plugins of a session, shared by its plugin tools.
pub(crate) type Pool = Arc<Mutex<Session>>;

thread_local! {
    static SHARED_POOL: std::cell::RefCell<Option<Pool>> = const { std::cell::RefCell::new(None) };
}

pub(crate) struct PoolGuard;

impl Drop for PoolGuard {
    fn drop(&mut self) {
        SHARED_POOL.with(|c| *c.borrow_mut() = None);
    }
}

pub(crate) fn with_shared_pool(pool: Pool) -> PoolGuard {
    SHARED_POOL.with(|c| *c.borrow_mut() = Some(pool));
    PoolGuard
}

pub(crate) fn shared_pool() -> Option<Pool> {
    SHARED_POOL.with(|c| c.borrow().clone())
}

/// One stderr line of the MCP server. A closed or full stderr is ignored.
fn note(msg: &str) {
    let _ = writeln!(io::stderr().lock(), "zygo mcp: {msg}");
}

/// The hardened git builder of the `git` right (PH§6.4, PS-C1): `zygo_plugin_host::hardened_git`.
pub fn git_builder() -> GitBuilder {
    zygo_plugin_host::hardened_git()
}

/// The plugins of the session of `ctx`: `None` with no session folder, no `plugins.json` or an empty set. Then the
/// engine does not start and the tools are the tools of the core.
pub fn open(ctx: &McpCtx, paths: &Paths, git: GitBuilder) -> Option<Session> {
    let dir = ctx.session_dir.as_ref()?;
    let set = ActiveSet::load(dir)?;
    if set.plugins.is_empty() {
        return None;
    }
    // `probe.idle` (host 1.3.0): the core idle rules over the session folders; `zygo-mail` wakes with it.
    // `secrets.text-check`: shared with `plan_status` so all MCP plugin tools reuse one Wasmtime session pool.
    let repo = zygo_core::session_view::SessionView::load(dir).ok().and_then(|v| v.repo_root).map(std::path::PathBuf::from);
    let opts = SessionOpts {
        idle: Some(crate::idle::core_idle(paths.sessions_dir.clone())),
        text_secret: Some(zygo_plugin_host::session::text_secret_loader(paths, dir, repo)),
        ..Default::default()
    };
    Some(Session::open_with(dir, paths, git, opts))
}

/// The effective value of the `[features]` key `key` (D21) through the toggles of the process (HC§6.3). A key that is
/// not a key of `toggle_keys` is off: the launcher refuses such a plugin.
fn toggle_on(h: &HostCtx<'_>, key: &str) -> bool {
    h.toggles().key_on(key).unwrap_or(false)
}

/// The client lists the plugin tool `name`. The tool `compact` (plugin `zygo-compact`, PH-16) is listed only to a
/// client whose descriptor has `lists_compact_tool`: the proxy sees its calls by the same fact (§10.2.3 trigger 2).
fn client_lists(ctx: &McpCtx, name: &str) -> bool {
    name != zygo_core::module::tools::COMPACT || ctx.agent.spec().lists_compact_tool
}

/// D64: a tool that a first-party plugin owns (`first_party_owner`: `compact`, the work tools, the mail tools,
/// `workspace_down`) is listed only from that plugin as its first-party identity, never from a plugin of that name
/// from another source. A tool that no first-party plugin owns is listed from any plugin.
fn first_party_owns(session: &Session, c: &Contribution) -> bool {
    match zygo_core::module::first_party_owner(&c.name) {
        None => true,
        Some(owner) => c.plugin == owner && session.is_first_party(owner),
    }
}

/// The plugin tools of `session`, in the order of PH§6.3, without those of a plugin whose toggle is off (D21) and
/// without a tool that the client does not list ([`client_lists`]), that has a core shim ([`crate::tools::shimmed`]) or
/// that a first-party plugin owns and another plugin gives ([`first_party_owns`]). The
/// definition of each tool is the entry of its name in the plugin's `list()`. A plugin whose `list()` is empty lists no
/// tool, with no line (its tools depend on the session: `zygo-mail` lists none outside a workspace member, AU58). Else
/// a tool with no entry, or whose schema is not a JSON object, is not listed, with one stderr line; so are the tools of a plugin whose `list()` faults.
pub fn tools(ctx: &McpCtx, session: Session) -> Vec<PluginTool> {
    tools_in_pool(ctx, Arc::new(Mutex::new(session)))
}

pub(crate) fn tools_in_pool(ctx: &McpCtx, pool: Pool) -> Vec<PluginTool> {
    let mut session = pool.lock().unwrap_or_else(|e| e.into_inner());
    let mut contributions = crate::tools::with_host(ctx, |h| session.contributions(Point::Tool, &|k| toggle_on(h, k)));
    let local = ctx
        .session_dir
        .as_ref()
        .and_then(|d| zygo_core::session_view::SessionView::load(d).ok())
        .is_some_and(|v| v.transport == zygo_core::Transport::LocalOnly);
    contributions.retain(|c| {
        !(local && c.name == "compact") && client_lists(ctx, &c.name) && !crate::tools::shimmed(&c.name) && first_party_owns(&session, c)
    });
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
        if defs.is_empty() {
            continue; // the plugin lists no tool in this session (`zygo-mail` outside a workspace member): not a defect
        }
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
    drop(session);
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

    fn plugin_label(&self) -> Option<String> {
        Some(self.plugin.clone())
    }

    fn first_party_plugin(&self) -> Option<String> {
        let session = self.pool.lock().unwrap_or_else(|e| e.into_inner());
        session.is_first_party(&self.contribution.plugin).then(|| self.contribution.plugin.clone())
    }

    /// The plugin's `call(name, args)`. Arguments that the input schema refuses ([`invalid_params`]) are invalid
    /// params, with no call. A result with `is-error` is an error result with the plugin's text; a fault is an error
    /// result that names the plugin (PH§6.5).
    fn call(&self, args: Value) -> Result<Value, ToolError> {
        let name = &self.contribution.name;
        if let Some(msg) = invalid_params(name, &self.def.input_schema, &args) {
            return Err(ToolError::InvalidParams(msg));
        }
        let mut session = self.pool.lock().unwrap_or_else(|e| e.into_inner());
        if session.is_off(&self.contribution.plugin) {
            return Err(ToolError::Failed(format!("plugin {} off: faults; tool {name} has no result", self.plugin)));
        }
        match session.call(&self.contribution, Call::ToolCall { args: args.to_string() }) {
            Outcome::Contributed(Reply::ToolResult(r)) if r.is_error => match r.text.strip_prefix(INVALID) {
                Some(rest) => Err(ToolError::InvalidParams(rest.to_string())),
                None => Err(ToolError::Failed(r.text)),
            },
            Outcome::Contributed(Reply::ToolResult(r)) => Ok(Value::String(r.text)),
            Outcome::Contributed(_) => Err(ToolError::Failed(format!("plugin {}: tool {name}: not a tool result", self.plugin))),
            Outcome::Absent(kind) => Err(ToolError::Failed(format!("plugin {}: tool {name}: {}; no result", self.plugin, kind.as_str()))),
        }
    }
}

/// The marker of an argument error in an error result of a plugin: the rest of the text is invalid params.
const INVALID: &str = "Invalid params: ";

/// The invalid-params text of `args` for the tool `name` with the input schema `schema`, or `None` when the schema
/// takes them. The host checks the two rules of a tool schema that it can check without a schema engine: the
/// arguments are an object, and, when `additionalProperties` is `false`, each argument is a key of `properties`. The
/// plugin checks the rest.
pub fn invalid_params(name: &str, schema: &Value, args: &Value) -> Option<String> {
    let Some(args) = args.as_object() else { return Some(format!("Invalid params: {name} takes an object")) };
    if schema.get("additionalProperties") != Some(&Value::Bool(false)) {
        return None;
    }
    let properties = schema.get("properties").and_then(Value::as_object);
    if properties.is_none_or(|p| p.is_empty()) {
        return (!args.is_empty()).then(|| format!("Invalid params: {name} takes no arguments"));
    }
    let unknown = args.keys().find(|k| !properties.is_some_and(|p| p.contains_key(*k)))?;
    Some(format!("Invalid params: {name} takes no argument {unknown}"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::invalid_params;

    #[test]
    fn the_schema_refuses_a_key_it_does_not_name() {
        let none = json!({"type":"object","additionalProperties":false});
        assert_eq!(invalid_params("compact", &none, &json!({})), None);
        assert_eq!(invalid_params("compact", &none, &json!({"now":true})).as_deref(), Some("Invalid params: compact takes no arguments"));
        assert_eq!(invalid_params("compact", &none, &json!([])).as_deref(), Some("Invalid params: compact takes an object"));
        let x = json!({"type":"object","properties":{"x":{"type":"string"}},"additionalProperties":false});
        assert_eq!(invalid_params("t", &x, &json!({"x":"a"})), None);
        assert_eq!(invalid_params("t", &x, &json!({"x":"a","y":1})).as_deref(), Some("Invalid params: t takes no argument y"));
        let open = json!({"type":"object"});
        assert_eq!(invalid_params("t", &open, &json!({"y":1})), None);
        assert_eq!(invalid_params("t", &open, &json!(null)).as_deref(), Some("Invalid params: t takes an object"));
    }
}
