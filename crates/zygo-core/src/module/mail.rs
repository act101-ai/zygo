//! The module `mail`: the mail tools and the mail verb (HC§6.2 rules 2 and 4).

use super::{Decl, Gate, ModuleSpec, Need, Toggle, ToggleKey, ViewUse, OPEN};

/// The gate of the mail tools: a session folder, a session view and a workspace member.
const TOOL: Gate = Gate { needs: &[Need::SessionDir, Need::View, Need::Member], ..OPEN };

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "mail",
    toggle: Toggle::Key(ToggleKey { key: "mail", default: true, profile: false, view: ViewUse::Both, session: false }),
    gate: OPEN,
    tools: &[Decl { name: "mail_send", gate: TOOL }, Decl { name: "mail_read", gate: TOOL }, Decl { name: "mail_list", gate: TOOL }],
    hooks: &[],
    verbs: &[Decl { name: "mail", gate: OPEN }],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[],
    metrics: &[],
};
