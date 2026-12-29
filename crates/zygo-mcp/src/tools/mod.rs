pub mod handoff;
pub mod plan;
pub mod plugin;
pub mod results;
pub mod work;
pub mod workspace_down;

use std::cell::OnceCell;

use zygo_core::module::{gate_of, order, owner, tools, Contribution, HostCtx, Toggles};
use zygo_core::overrides::Overrides;
use zygo_core::paths::Paths;
use zygo_core::session_view::SessionView;

use crate::tool::{McpCtx, Tool, ToolDef};

/// The tools of the session: the core tools and the tools of the plugins of the session's `plugins.json` (PH§6.3).
/// With no `plugins.json` the tools are the core tools.
pub fn build(ctx: &McpCtx) -> anyhow::Result<Vec<Box<dyn Tool>>> {
    build_with_plugins(ctx, results::tools, work::tools, plugin::open(ctx, &Paths::from_env(), plugin::git_builder()))
}

/// The tools of the session through the gate and the table `TOOLS` (FM§6.4); `results` and `work` are the tools of
/// the two closure rows.
#[doc(hidden)]
pub fn build_with(
    ctx: &McpCtx,
    results: impl FnOnce(&McpCtx) -> Vec<Box<dyn Tool>>,
    work: impl FnOnce(&McpCtx) -> Vec<Box<dyn Tool>>,
) -> anyhow::Result<Vec<Box<dyn Tool>>> {
    build_from(ctx, TOOLS, results, work)
}

/// The tool `name` of a plugin has a core shim (a row of `TOOLS` that no module owns: `workspace_down`, PH-23, and the tools of `zygo-work`, PH-24): it comes from that row only, and the generic plugin path does not list it.
pub(crate) fn shimmed(name: &str) -> bool {
    owner(Contribution::Tool, name).is_none() && TOOLS.iter().any(|row| row.names.contains(&name))
}

/// [`build_with`] and the tools of `plugins` (PH§6.3 row "MCP tool"). A plugin tool whose name is in `order::TOOLS`
/// takes its place there; the other plugin tools come after the core tools, in the order of PH§6.3. A plugin tool with
/// the name of a core tool is refused.
#[doc(hidden)]
pub fn build_with_plugins(
    ctx: &McpCtx,
    results: impl FnOnce(&McpCtx) -> Vec<Box<dyn Tool>>,
    work: impl FnOnce(&McpCtx) -> Vec<Box<dyn Tool>>,
    plugins: Option<zygo_plugin_host::session::Session>,
) -> anyhow::Result<Vec<Box<dyn Tool>>> {
    let pool = plugins.map(|s| std::sync::Arc::new(std::sync::Mutex::new(s)));
    let _guard = pool.as_ref().map(|p| plugin::with_shared_pool(std::sync::Arc::clone(p)));
    let mut v = build_with(ctx, results, work)?;
    drop(_guard);
    let Some(pool) = pool else { return Ok(v) };
    let core: std::collections::BTreeSet<String> = v.iter().map(|t| t.def().name).collect();
    v.extend(plugin::without_core_names(&core, plugin::tools_in_pool(ctx, pool)).into_iter().map(|t| Box::new(t) as Box<dyn Tool>));
    sort_by_order(&mut v);
    Ok(v)
}

/// A stable sort of `v` by the place of each name in `order::TOOLS`; a name not in the list comes after.
fn sort_by_order(v: &mut [Box<dyn Tool>]) {
    v.sort_by_key(|t| {
        let name = t.def().name;
        order::TOOLS.iter().position(|n| *n == name).unwrap_or(order::TOOLS.len())
    });
}

/// The one `HostCtx` of the MCP process (HC§6.3, D50 b): the client, the session folder fact and `Toggles` with the
/// config source `ctx.features.toggle`, the session view and the session overrides. The view and the overrides are
/// each loaded at their first use; with no session folder there is none. No warning is written.
pub fn with_host<R>(ctx: &McpCtx, f: impl FnOnce(&HostCtx<'_>) -> R) -> R {
    let config = |k: &str| ctx.features.toggle(k);
    let view_cell: OnceCell<Option<SessionView>> = OnceCell::new();
    let view = || view_cell.get_or_init(|| ctx.session_dir.as_ref().and_then(|d| SessionView::load(d).ok())).as_ref();
    let overrides_cell: OnceCell<Option<Overrides>> = OnceCell::new();
    let overrides = || overrides_cell.get_or_init(|| ctx.session_dir.as_ref().map(Overrides::load)).as_ref();
    let host = HostCtx::new(ctx.agent, ctx.session_dir.is_some(), Toggles::new(&config, &view, &overrides));
    f(&host)
}

/// The body of FM§6.4 over `table` (D50 a, c to e; D64 a). A closure row (its owner module is `results`, or it is the
/// row of `work_begin` and `work_verdict`) calls its closure when the toggle of the module in `ctx.features` is on (the
/// `[features]` key `work_units` for the row of the moved module, PH-24); the `Need` values are not applied. Each other row lists a name that `gate_of` and `listed` accept, calls `make` only
/// when it has a listed name, refuses a tool of `make` whose name is not of the row, and keeps the listed tools. The
/// tools come in `order::TOOLS` order; a name that is not in the list comes after, in the order the rows gave it. Two
/// tools of one name are refused.
#[doc(hidden)]
pub fn build_from(
    ctx: &McpCtx,
    table: &[ToolGroup],
    results: impl FnOnce(&McpCtx) -> Vec<Box<dyn Tool>>,
    work: impl FnOnce(&McpCtx) -> Vec<Box<dyn Tool>>,
) -> anyhow::Result<Vec<Box<dyn Tool>>> {
    let mut results = Some(results);
    let mut work = Some(work);
    let mut v: Vec<Box<dyn Tool>> = Vec::new();
    with_host(ctx, |h| -> anyhow::Result<()> {
        for row in table {
            let first = row.names.first().copied().unwrap_or_default();
            let module = owner(Contribution::Tool, first);
            match module.map(|m| m.as_str()) {
                _ if first == "handoff" => v.extend((row.make)(ctx)),
                _ if row.names.contains(&tools::WORK_BEGIN) => {
                    if let Some(f) = work.take() {
                        if toggle_on(ctx, first) {
                            v.extend(f(ctx));
                        }
                    }
                }
                Some("results") => {
                    if let Some(f) = results.take() {
                        if toggle_on(ctx, first) {
                            v.extend(f(ctx));
                        }
                    }
                }
                // A row of the tools of a plugin of the default set with a core shim (`PLUGIN_TOOLS`; `workspace_down`,
                // PH-23): no module declares them, so the registry gate does not apply; `make` checks the gate of the
                // moved module and gives the plugin's tools. A row whose names keep a declaration (`plan_status`,
                // PH-24, of `PLUGIN_DECLS`) takes the gated arm below.
                None if row.names.iter().all(|n| zygo_core::module::tool_row_module(n).is_some() && gate_of(Contribution::Tool, n).is_none()) => {
                    for t in (row.make)(ctx) {
                        let name = t.def().name;
                        anyhow::ensure!(
                            row.names.contains(&name.as_str()),
                            "zygo mcp: the row `{first}` made the tool `{name}`, which is not a name of the row"
                        );
                        v.push(t);
                    }
                }
                _ => {
                    let listed: Vec<&str> =
                        row.names.iter().copied().filter(|n| gate_of(Contribution::Tool, n).is_some_and(|(m, g)| h.listed(m, g))).collect();
                    if listed.is_empty() {
                        continue;
                    }
                    for t in (row.make)(ctx) {
                        let name = t.def().name;
                        anyhow::ensure!(
                            row.names.contains(&name.as_str()),
                            "zygo mcp: the row `{first}` made the tool `{name}`, which is not a name of the row"
                        );
                        if listed.contains(&name.as_str()) {
                            v.push(t);
                        }
                    }
                }
            }
        }
        Ok(())
    })?;
    sort_by_order(&mut v);
    let mut seen = std::collections::BTreeSet::new();
    for t in &v {
        let name = t.def().name;
        anyhow::ensure!(seen.insert(name.clone()), "zygo mcp: two tools are named `{name}`");
    }
    Ok(v)
}

/// The toggle of the closure row of the tool `name`: the value in `ctx.features` of the key of its module (FM-D18, D50
/// a), the module of `tool_row_module` (`results`, or the moved `work_units` of `PLUGIN_TOOLS`, PH-24). The id of a
/// module with a toggle key is the key (HC-D7); a module with no key is on.
fn toggle_on(ctx: &McpCtx, name: &str) -> bool {
    zygo_core::module::tool_row_module(name).is_none_or(|key| ctx.features.toggle(key).unwrap_or(true))
}

/// One row of the tool behavior table (FM§5, FM§6.2): the tools of one feature that share state.
pub struct ToolGroup {
    /// The tool names of the row, in `tools/list` order.
    pub names: &'static [&'static str],
    /// The tools of the session, with the own checks of the feature.
    pub make: fn(&McpCtx) -> Vec<Box<dyn Tool>>,
    /// The definitions with no session: one for each name, in the order of `names`, for the member kind `direct`.
    /// `defs` gives each name of the row for each member kind; `make` (the session gate) decides which tools a member
    /// gets. Thus `defs(true)` of the `workspace_down` row gives the tool, but `make` never gives it to a direct member.
    pub defs: fn(direct: bool) -> Vec<ToolDef>,
}

/// The tool behavior table (FM§6.2, HC§6.1), in `order::TOOLS` order. `build_with` reads it through `build_from`.
/// The `plan_status` row (SL-12) is of the module `plan` (FM§6.1, FM-26) and takes the gated arm of `build_from` (D64 a).
pub const TOOLS: &[ToolGroup] = &[
    ToolGroup { names: &["handoff"], make: handoff::tools, defs: handoff::defs },
    ToolGroup { names: &["result_view", "result_search", "result_tree"], make: results::tools, defs: results::defs },
    ToolGroup { names: &["work_begin", "work_verdict"], make: work::tools, defs: work::defs },
    ToolGroup { names: &["plan_status"], make: plan::tools, defs: plan::defs },
    ToolGroup { names: &["workspace_down"], make: workspace_down::tools, defs: workspace_down::defs },
];
