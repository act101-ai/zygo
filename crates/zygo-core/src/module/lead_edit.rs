//! The module `lead_edit`: the `role-guard` hook, the guard `lead`, the verb `lead-edit` and the config check
//! `limits-lead-edit` (FM§6.1, FM§6.10). It cannot be turned off (FM§6.3). The gate reads no client fact: the lead
//! quick edit of each client (`lead_quick_edit`) is read from the session view, as before.

use std::time::Duration;

use super::{Decl, Gate, GuardDecl, HookDecl, ModuleSpec, Need, Toggle, VerbDecl, OPEN};

/// The gate of the hook `role-guard` and of the guard `lead`: a lead only.
const LEAD: Gate = Gate { needs: &[Need::Lead], ..OPEN };

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "lead_edit",
    toggle: Toggle::Always,
    gate: OPEN,
    tools: &[],
    hooks: &[HookDecl { name: "role-guard", gate: LEAD, reads_stdin: true, deadline: Some(Duration::from_secs(5)), capability: "A-15" }],
    // Lead quick-edit design L§6.11: in no other row of HC§6.2 rule 4. A verb is graded by A-23 (FM§6.14).
    verbs: &[VerbDecl { name: "lead-edit", gate: OPEN, capability: "A-23" }],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[Decl { name: "limits-lead-edit", gate: OPEN }],
    guards: &[GuardDecl { name: "lead", gate: LEAD, capability: "A-15" }],
    metrics: &[],
};
