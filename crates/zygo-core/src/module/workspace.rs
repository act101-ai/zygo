//! The hook `workspace` and the verbs `down`, `ls` and `workspace` of the plugin `zygo-workspace` (PH-23; plugin host
//! design PH§6.1, PH§6.13). They moved out of the module `workspace` (FM§6.1), which is no longer a module. The plugin
//! gives them; the core keeps their declarations, because the launch writes the hook rows of the client by the hook's
//! gate (a workspace member only) and the verb table keeps each verb's command line, help text and slash command. They
//! have the toggle and the module gate of the former module: always on, the open gate. The doctor checks `tmux`,
//! `workspace-files`, `verification`, `mail-twin` and the config checks `limits-members`, `mail`, `loadouts` are declared here too: the
//! core runs a plugin check at its place in `order::DOCTOR` and `order::CONFIG`. The check `mail` and the check
//! `mail-twin` are of the mail store and the sync of a workspace, not of the toggle `mail` (FM-D16).

use super::{Decl, Gate, HookDecl, ModuleSpec, Need, Toggle, VerbDecl, OPEN};

/// The plugin of the default set that gives these contributions.
pub(super) const PLUGIN: &str = "zygo-workspace";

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

/// The declarations of the plugin, in the form of a module descriptor (not a module of `Module::ALL`).
pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: PLUGIN,
    toggle: Toggle::Always,
    gate: OPEN,
    tools: &[],
    hooks: &[HookDecl { name: "workspace", gate: MEMBER, reads_stdin: true, deadline: None, capability: "WA-2" }],
    verbs: &[verb("down"), verb("ls"), verb("workspace")],
    segments: &[],
    sentences: &[],
    doctor_checks: &[check("tmux"), check("workspace-files"), check("verification"), check("mail-twin")],
    config_checks: &[check("limits-members"), check("mail"), check("loadouts")],
    guards: &[],
    metrics: &[],
};
