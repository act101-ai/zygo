//! The module `results`: result trimming and the result tools (HC§6.2 rules 2 and 4).

use super::{Decl, Gate, HookDecl, Listed, ModuleSpec, Need, Toggle, ToggleKey, ViewUse, OPEN};

/// The gate of the result tools: a session folder.
const TOOL: Gate = Gate { needs: &[Need::SessionDir], ..OPEN };

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "results",
    toggle: Toggle::Key(ToggleKey { key: "results", default: true, profile: true, view: ViewUse::Replaces, session: true }),
    gate: OPEN,
    tools: &[Decl { name: "result_view", gate: TOOL }, Decl { name: "result_search", gate: TOOL }, Decl { name: "result_tree", gate: TOOL }],
    hooks: &[HookDecl { name: "trim", gate: Gate { listed: Listed::WhenSupported, ..OPEN }, reads_stdin: true, deadline: None }],
    verbs: &[Decl { name: "results", gate: OPEN }],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[],
    metrics: &[],
};
