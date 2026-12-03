//! The module `workspace_tool`: the MCP tool `workspace_down` (HC§6.2 rules 2 and 4).

use super::{Gate, ModuleSpec, Need, Toggle, ToggleKey, ToolDecl, ViewUse, OPEN};

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "workspace_tool",
    toggle: Toggle::Key(ToggleKey { key: "workspace_tool", default: false, profile: false, view: ViewUse::No, session: false }),
    gate: OPEN,
    tools: &[ToolDecl {
        name: "workspace_down",
        gate: Gate { needs: &[Need::SessionDir, Need::View, Need::PaneMember], ..OPEN },
        before: None,
        listed: "WA-4.1",
    }],
    hooks: &[],
    verbs: &[],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[],
    metrics: &[],
};
