//! The module `plan`: the plan report of status line design SL§6.7 and SL§6.8 as one feature (FM§6.1, FM-D2): the tool
//! `plan_status`, the verb `plan` and the nine line 2 segments. It cannot be turned off (FM§6.3). The tool has the gate
//! `also: ["work_units"]`, so it is listed exactly when it was listed as a tool of `work_units` (SL-D11).

use super::{Gate, HookCall, Line, ModuleSpec, Need, SegDecl, Slot, Toggle, ToolDecl, VerbDecl, OPEN};

/// The gate of the tool `plan_status` (FM§6.1 note `plan`): a session folder and the module `work_units` on.
const TOOL: Gate = Gate { needs: &[Need::SessionDir], also: &["work_units"], ..OPEN };

/// A segment of status line 2 (SL§6.8) with the open gate. It is graded by A-9 (FM§6.14).
const fn seg2(name: &'static str, pinned: bool, slots: &'static [Slot]) -> SegDecl {
    SegDecl { name, gate: OPEN, line: Line::Two, pinned, slots, capability: "A-9" }
}

/// A color slot and its default text (SL§6.4).
const fn slot(name: &'static str, default: &'static str) -> Slot {
    Slot { name, default }
}

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "plan",
    toggle: Toggle::Always,
    gate: OPEN,
    // SL§6.7: the hook `work` with `status` runs before the tool (FM§6.2); listed by A-9.11 (FM§6.14).
    tools: &[ToolDecl { name: "plan_status", gate: TOOL, before: Some(HookCall { hook: "work", event: "status" }), listed: "A-9.11" }],
    hooks: &[],
    // SL§6.7 "Modules"; a verb is graded by A-23 (FM§6.14).
    verbs: &[VerbDecl { name: "plan", gate: OPEN, capability: "A-23" }],
    // Status line design SL§6.8, in the order of its table.
    segments: &[
        seg2("plan.program", true, &[slot("plan.program", "bold blue")]),
        seg2("plan.bar", false, &[slot("plan.bar", "green")]),
        seg2("plan.count", true, &[slot("plan.count", "default")]),
        seg2("plan.running", false, &[slot("plan.running", "cyan")]),
        seg2("plan.blocked", false, &[slot("plan.blocked", "red")]),
        seg2("plan.round", false, &[slot("plan.round", "dim")]),
        seg2("plan.ready", false, &[slot("plan.ready", "dim")]),
        seg2("plan.report", false, &[slot("plan.report", "default")]),
        seg2("plan.age", false, &[slot("plan.age", "dim"), slot("plan.age.old", "yellow")]),
    ],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[],
    metrics: &[],
};
