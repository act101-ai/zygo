//! The `[features]` key `work_units` and the declarations of the plugin `zygo-work` that moved out of the module
//! `work_units` (HC§6.2 rules 2 and 4; plugin host design PH§6.1, PH§6.13; PH-24). The module is no longer a module:
//! the plugin gives the hook `work`, the tools `work_begin` and `plan_status`, the guards, the sentence `trailer` and
//! the metrics `units` and `guard_events`; its manifest names this key as its `toggle` (D21). The key keeps its
//! default and its sources ([`TOGGLE`], a key of `PLUGIN_TOGGLES`). The core keeps the declarations
//! ([`SPEC`], a descriptor of `PLUGIN_DECLS`), because the launch writes the hook rows and the tool rows of the client
//! by their gates, the MCP server keeps the shims of the tools (`work_verdict` stays in the core, D55) and the order
//! lists place the guards and the sentence. Each gated declaration has `also: ["work_units"]`, so it is active exactly
//! when the module was on. The verb `units`, which writes the key, stays a core verb of `base`.

use super::{Gate, GuardDecl, HookCall, HookDecl, MetricDecl, ModuleSpec, Need, SentenceDecl, Toggle, ToggleKey, ToolDecl, Unit, ViewUse, OPEN};

pub(super) const TOGGLE: ToggleKey = ToggleKey { key: "work_units", default: true, profile: true, view: ViewUse::Replaces, session: true };

/// The gate of the former module: on with the key `work_units`.
const ON: Gate = Gate { also: &["work_units"], ..OPEN };

/// The gate of the work tools: a session folder.
const TOOL: Gate = Gate { needs: &[Need::SessionDir], ..ON };

/// A work tool: the hook `work` with `event` runs before it (FM§6.2); listed by A-19.5 (FM§6.14).
const fn tool(name: &'static str, event: &'static str) -> ToolDecl {
    ToolDecl { name, gate: TOOL, before: Some(HookCall { hook: "work", event }), listed: "A-19.5" }
}

/// A guard of the former module, graded by A-19 (FM§6.10, FM§6.14).
const fn guard(name: &'static str) -> GuardDecl {
    GuardDecl { name, gate: ON, capability: "A-19" }
}

/// The declarations of the plugin, in the form of a module descriptor (not a module of `Module::ALL`).
pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "work_units",
    toggle: Toggle::Always,
    gate: OPEN,
    tools: &[tool("work_begin", "begin"), tool("work_verdict", "verdict")],
    hooks: &[HookDecl { name: "work", gate: ON, reads_stdin: true, deadline: None, capability: "A-19" }],
    verbs: &[],
    segments: &[],
    sentences: &[SentenceDecl { name: "trailer", gate: ON, capability: "A-8" }],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[guard("scope"), guard("trailers"), guard("claims"), guard("repeat"), guard("dispositions"), guard("verification")],
    metrics: &[
        MetricDecl { name: "units", label: "work units", unit: Unit::Count },
        MetricDecl { name: "guard_events", label: "guard events", unit: Unit::Count },
    ],
};
