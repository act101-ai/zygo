//! The module `base`: each contribution that no toggle turns off (HC§6.2 rules 2 and 4).

use std::time::Duration;

use super::{Decl, Gate, HookDecl, ModuleSpec, Need, Toggle, OPEN};

/// The gate of the hook `role-guard`: a lead only.
const LEAD: Gate = Gate { needs: &[Need::Lead], ..OPEN };
/// The gate of the hook `workspace`: a workspace member only.
const MEMBER: Gate = Gate { needs: &[Need::Member], ..OPEN };

/// A hook that reads stdin and has no deadline.
const fn hook(name: &'static str, gate: Gate) -> HookDecl {
    HookDecl { name, gate, reads_stdin: true, deadline: None }
}

/// A verb; the gate does not apply to a verb (HC§6.3).
const fn verb(name: &'static str) -> Decl {
    Decl { name, gate: OPEN }
}

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "base",
    toggle: Toggle::Always,
    gate: OPEN,
    tools: &[],
    hooks: &[
        HookDecl { name: "token", gate: OPEN, reads_stdin: false, deadline: None },
        HookDecl { name: "statusline", gate: OPEN, reads_stdin: false, deadline: Some(Duration::from_secs(3)) },
        hook("session-start", OPEN),
        HookDecl { deadline: Some(Duration::from_secs(5)), ..hook("role-guard", LEAD) },
        HookDecl { deadline: Some(Duration::from_secs(5)), ..hook("prompt", OPEN) },
        hook("pre-compact", OPEN),
        hook("guard", OPEN),
        hook("workspace", MEMBER),
    ],
    verbs: &[
        verb("help"),
        verb("status"),
        verb("usage"),
        verb("compact"),
        verb("redaction"),
        verb("guards"),
        verb("work"),
        verb("plugins"),
        verb("marketplace"),
        verb("profile"),
        verb("statusline"),
        verb("down"),
        verb("ls"),
        verb("workspace"),
        verb("decision"),
        // Lead quick-edit design L§6.11: in no other row of HC§6.2 rule 4.
        verb("lead-edit"),
    ],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[],
    guards: &[],
    metrics: &[],
};
