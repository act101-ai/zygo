pub mod compact;
pub mod mail;
pub mod results;
pub mod work;
pub mod workspace_down;

use crate::tool::{McpCtx, Tool, ToolDef};

pub fn build(ctx: &McpCtx) -> anyhow::Result<Vec<Box<dyn Tool>>> {
    build_with(ctx, results::tools, work::tools)
}

#[doc(hidden)]
pub fn build_with(
    ctx: &McpCtx,
    results: impl FnOnce(&McpCtx) -> Vec<Box<dyn Tool>>,
    work: impl FnOnce(&McpCtx) -> Vec<Box<dyn Tool>>,
) -> anyhow::Result<Vec<Box<dyn Tool>>> {
    let mut v: Vec<Box<dyn Tool>> = Vec::new();
    if ctx.agent.spec().lists_compact_tool && ctx.features.compact_tool {
        v.push(Box::new(compact::Compact));
    }
    if ctx.features.results {
        v.extend(results(ctx));
    }
    if ctx.features.work_units {
        v.extend(work(ctx));
    }
    v.extend(workspace_down::tools(ctx));
    v.extend(mail::tools(ctx));
    let mut seen = std::collections::BTreeSet::new();
    for t in &v {
        let name = t.def().name;
        anyhow::ensure!(seen.insert(name.clone()), "zygo mcp: two tools are named `{name}`");
    }
    Ok(v)
}

/// One row of the tool behavior table (FM§5, FM§6.2): the tools of one feature that share state.
pub struct ToolGroup {
    /// The tool names of the row, in `tools/list` order.
    pub names: &'static [&'static str],
    /// The tools of the session, with the own checks of the feature (no gate of a module toggle for `compact`).
    pub make: fn(&McpCtx) -> Vec<Box<dyn Tool>>,
    /// The definitions with no session: one for each name, in the order of `names`, for the member kind `direct`.
    /// `defs` gives each name of the row for each member kind; `make` (the session gate) decides which tools a member
    /// gets. Thus `defs(true)` of the `workspace_down` row gives the tool, but `make` never gives it to a direct member.
    pub defs: fn(direct: bool) -> Vec<ToolDef>,
}

/// The tool behavior table (FM§6.2, HC§6.1), in `order::TOOLS` order. `build_with` does not read it yet: FM-5 makes
/// it read the table. SL-12 adds the `plan_status` row after the work row.
pub const TOOLS: &[ToolGroup] = &[
    ToolGroup { names: &["compact"], make: compact::tools, defs: compact::defs },
    ToolGroup { names: &["result_view", "result_search", "result_tree"], make: results::tools, defs: results::defs },
    ToolGroup { names: &["work_begin", "work_verdict"], make: work::tools, defs: work::defs },
    ToolGroup { names: &["workspace_down"], make: workspace_down::tools, defs: workspace_down::defs },
    ToolGroup { names: &["mail_send", "mail_read", "mail_list"], make: mail::tools, defs: mail::defs },
];
