//! The module `results`: result trimming and the result tools (HC§6.2 rules 2 and 4).

use super::{
    Gate, GuardDecl, HookDecl, Line, Listed, MetricDecl, ModuleSpec, Need, SegDecl, SentenceDecl, Slot, Toggle, ToggleKey, ToolDecl, Unit, VerbDecl,
    ViewUse, OPEN,
};

/// The gate of the result tools: a session folder.
const TOOL: Gate = Gate { needs: &[Need::SessionDir], ..OPEN };

/// A result tool: no hook before it, listed by A-7.8 (FM§6.14).
const fn tool(name: &'static str) -> ToolDecl {
    ToolDecl { name, gate: TOOL, before: None, listed: "A-7.8" }
}

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "results",
    toggle: Toggle::Key(ToggleKey { key: "results", default: true, profile: true, view: ViewUse::Replaces, session: true }),
    gate: OPEN,
    tools: &[tool("result_view"), tool("result_search"), tool("result_tree")],
    hooks: &[HookDecl { name: "trim", gate: Gate { listed: Listed::WhenSupported, ..OPEN }, reads_stdin: true, deadline: None, capability: "A-7" }],
    verbs: &[VerbDecl { name: "results", gate: OPEN, capability: "A-23" }],
    segments: &[SegDecl {
        name: "trimmed",
        gate: OPEN,
        line: Line::One,
        pinned: false,
        slots: &[Slot { name: "trimmed", default: "dim" }],
        capability: "A-9",
    }],
    sentences: &[SentenceDecl { name: "store", gate: OPEN, capability: "A-8" }],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[GuardDecl { name: "output", gate: Gate { needs: &[Need::View], also: &["work_units"], ..OPEN }, capability: "A-19" }],
    metrics: &[
        MetricDecl { name: "kept_out", label: "tokens kept out of context (estimate)", unit: Unit::Tokens },
        MetricDecl { name: "spend_avoided", label: "estimated spend avoided", unit: Unit::Usd },
    ],
};
