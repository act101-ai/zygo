//! The module `work_units`: work units and their tools (HC§6.2 rules 2 and 4).

use super::{Gate, GuardDecl, HookCall, HookDecl, ModuleSpec, Need, SentenceDecl, Toggle, ToggleKey, ToolDecl, VerbDecl, ViewUse, OPEN};

/// The gate of the work tools: a session folder.
const TOOL: Gate = Gate { needs: &[Need::SessionDir], ..OPEN };

/// A work tool: the hook `work` with `event` runs before it (FM§6.2); listed by A-19.5 (FM§6.14).
const fn tool(name: &'static str, event: &'static str) -> ToolDecl {
    ToolDecl { name, gate: TOOL, before: Some(HookCall { hook: "work", event }), listed: "A-19.5" }
}

/// The tool `plan_status` (SL-D11): the gate of the work tools, the hook `work` with `status` before it (FM§6.2);
/// listed by A-9.11 (FM§6.14). FM-26 moves it to the module `plan`.
const PLAN_STATUS: ToolDecl =
    ToolDecl { name: "plan_status", gate: TOOL, before: Some(HookCall { hook: "work", event: "status" }), listed: "A-9.11" };

/// A guard with the open gate, graded by A-19 (FM§6.10, FM§6.14).
const fn guard(name: &'static str) -> GuardDecl {
    GuardDecl { name, gate: OPEN, capability: "A-19" }
}

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "work_units",
    toggle: Toggle::Key(ToggleKey { key: "work_units", default: true, profile: true, view: ViewUse::Replaces, session: true }),
    gate: OPEN,
    tools: &[tool("work_begin", "begin"), tool("work_verdict", "verdict"), PLAN_STATUS],
    hooks: &[HookDecl { name: "work", gate: OPEN, reads_stdin: true, deadline: None, capability: "A-19" }],
    verbs: &[VerbDecl { name: "units", gate: OPEN, capability: "A-23" }],
    segments: &[],
    sentences: &[SentenceDecl { name: "trailer", gate: OPEN, capability: "A-8" }],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[guard("scope"), guard("trailers"), guard("claims"), guard("repeat"), guard("dispositions")],
    metrics: &[],
};
