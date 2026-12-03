//! The module `mail`: the mail tools and the mail verb (HC§6.2 rules 2 and 4).

use super::{Gate, Line, ModuleSpec, Need, SegDecl, Slot, Toggle, ToggleKey, ToolDecl, VerbDecl, ViewUse, OPEN};

/// The gate of the mail tools: a session folder, a session view and a workspace member.
const TOOL: Gate = Gate { needs: &[Need::SessionDir, Need::View, Need::Member], ..OPEN };

/// A mail tool: no hook before it, listed by WA-3.5 (FM§6.14).
const fn tool(name: &'static str) -> ToolDecl {
    ToolDecl { name, gate: TOOL, before: None, listed: "WA-3.5" }
}

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "mail",
    toggle: Toggle::Key(ToggleKey { key: "mail", default: true, profile: false, view: ViewUse::Both, session: false }),
    gate: OPEN,
    tools: &[tool("mail_send"), tool("mail_read"), tool("mail_list")],
    hooks: &[],
    verbs: &[VerbDecl { name: "mail", gate: OPEN, capability: "A-23" }],
    segments: &[
        SegDecl { name: "name", gate: OPEN, line: Line::One, pinned: true, slots: &[Slot { name: "name", default: "green" }], capability: "A-9" },
        SegDecl { name: "mail", gate: OPEN, line: Line::One, pinned: true, slots: &[Slot { name: "mail", default: "yellow" }], capability: "A-9" },
    ],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[],
    metrics: &[],
};
