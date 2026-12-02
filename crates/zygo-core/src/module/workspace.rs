//! The module `workspace`: the workspace hook, the verbs `down`, `ls` and `workspace`, the doctor checks `tmux`,
//! `workspace-files` and `mail-twin`, and the config checks `limits-members`, `mail` and `loadouts` (FM§6.1). It cannot
//! be turned off (FM§6.3). The check `mail` and the check `mail-twin` are of the mail store and the sync of a workspace,
//! not of the toggle `mail` (FM-D16).

use super::{Decl, Gate, HookDecl, ModuleSpec, Need, Toggle, VerbDecl, OPEN};

/// The gate of the hook `workspace`: a workspace member only (HC§6.2 rule 4).
const MEMBER: Gate = Gate { needs: &[Need::Member], ..OPEN };

/// A verb; the gate does not apply to a verb (HC§6.3). Each verb is graded by A-23 (FM§6.14).
const fn verb(name: &'static str) -> VerbDecl {
    VerbDecl { name, gate: OPEN, capability: "A-23" }
}

/// A doctor check or a config check: the open gate (FM§6.9).
const fn check(name: &'static str) -> Decl {
    Decl { name, gate: OPEN }
}

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "workspace",
    toggle: Toggle::Always,
    gate: OPEN,
    tools: &[],
    hooks: &[HookDecl { name: "workspace", gate: MEMBER, reads_stdin: true, deadline: None, capability: "WA-2" }],
    verbs: &[verb("down"), verb("ls"), verb("workspace")],
    segments: &[],
    sentences: &[],
    doctor_checks: &[check("tmux"), check("workspace-files"), check("mail-twin")],
    config_checks: &[check("limits-members"), check("mail"), check("loadouts")],
    guards: &[],
    metrics: &[],
};
