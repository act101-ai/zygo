//! The module `work_units`: work units and their tools (HC§6.2 rules 2 and 4).

use super::{Decl, Gate, HookDecl, ModuleSpec, Need, Toggle, ToggleKey, ViewUse, OPEN};

/// The gate of the work tools: a session folder.
const TOOL: Gate = Gate { needs: &[Need::SessionDir], ..OPEN };

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "work_units",
    toggle: Toggle::Key(ToggleKey { key: "work_units", default: true, profile: true, view: ViewUse::Replaces, session: true }),
    gate: OPEN,
    tools: &[Decl { name: "work_begin", gate: TOOL }, Decl { name: "work_verdict", gate: TOOL }],
    hooks: &[HookDecl { name: "work", gate: OPEN, reads_stdin: true, deadline: None }],
    verbs: &[Decl { name: "units", gate: OPEN }],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[],
    metrics: &[],
};
