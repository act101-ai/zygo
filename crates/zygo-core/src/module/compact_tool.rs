//! The module `compact_tool`: the MCP tool `compact` (HC§6.2 rules 2 and 4).

use super::{Clients, Gate, ModuleSpec, Toggle, ToggleKey, ToolDecl, VerbDecl, ViewUse, OPEN};
use crate::client::ClientSpec;

/// zygo lists its `compact` tool to the client.
fn lists_compact_tool(c: &ClientSpec) -> bool {
    c.lists_compact_tool
}

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "compact_tool",
    toggle: Toggle::Key(ToggleKey { key: "compact_tool", default: true, profile: true, view: ViewUse::Replaces, session: false }),
    gate: OPEN,
    tools: &[ToolDecl { name: "compact", gate: Gate { clients: Clients::Fact(lists_compact_tool), ..OPEN }, before: None, listed: "A-17.1" }],
    hooks: &[],
    verbs: &[VerbDecl { name: "compact-tool", gate: OPEN, capability: "A-23" }],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[],
    metrics: &[],
};
