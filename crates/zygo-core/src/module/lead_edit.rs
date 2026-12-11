//! The declarations of the plugin `zygo-work` that moved out of the module `lead_edit` (FM§6.1, FM§6.10; plugin host
//! design PH§6.1, PH§6.13; PH-24): the verb `lead-edit` and the config check
//! `limits-lead-edit`. The module is no longer a module; it could not be turned off (FM§6.3), and its contributions
//! stay always on (D56: the manifest's `ungated` list). The gate reads no client fact: the lead quick edit of each
//! client (`lead_quick_edit`) is read from the session view, as before. The core keeps the declarations: the verb table
//! keeps the verb's command line.

use super::{Decl, ModuleSpec, Toggle, VerbDecl, OPEN};

/// The declarations of the plugin, in the form of a module descriptor (not a module of `Module::ALL`).
pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "lead_edit",
    toggle: Toggle::Always,
    gate: OPEN,
    tools: &[],
    hooks: &[],
    // Lead quick-edit design L§6.11: in no other row of HC§6.2 rule 4. A verb is graded by A-23 (FM§6.14).
    verbs: &[VerbDecl { name: "lead-edit", gate: OPEN, capability: "A-23" }],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[Decl { name: "limits-lead-edit", gate: OPEN }],
    guards: &[],
    metrics: &[],
};
