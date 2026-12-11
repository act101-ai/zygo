//! The declarations of the plugin `zygo-work` that moved out of the module `lead_edit` (FM§6.1, FM§6.10; plugin host
//! design PH§6.1, PH§6.13; PH-24): the config check `limits-lead-edit` (the verb `lead-edit` is removed).
//! The module is no longer a module; it could not be turned off (FM§6.3), and its contributions stay always on (D56:
//! the manifest's `ungated` list). The gate reads no client fact: the lead quick edit of each client
//! (`lead_quick_edit`) is read from the session view, as before.

use super::{Decl, ModuleSpec, Toggle, OPEN};

/// The declarations of the plugin, in the form of a module descriptor (not a module of `Module::ALL`).
pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "lead_edit",
    toggle: Toggle::Always,
    gate: OPEN,
    tools: &[],
    hooks: &[],
    verbs: &[],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[Decl { name: "limits-lead-edit", gate: OPEN }],
    guards: &[],
    metrics: &[],
};
