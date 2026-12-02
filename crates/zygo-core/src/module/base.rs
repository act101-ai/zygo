//! The module `base`: each contribution that no toggle turns off (HC§6.2 rules 2 and 4). A contribution that FM§6.1
//! gives to `statusline`, `workspace` or `lead_edit` is here until those modules exist, with the gate of its table row.

use std::time::Duration;

use super::{Decl, Gate, GuardDecl, HookDecl, ModuleSpec, Need, SentenceDecl, Toggle, VerbDecl, OPEN};

/// The gate of the hook `role-guard` and of the guard `lead`: a lead only.
const LEAD: Gate = Gate { needs: &[Need::Lead], ..OPEN };
/// The gate of the hook `workspace`: a workspace member only.
const MEMBER: Gate = Gate { needs: &[Need::Member], ..OPEN };

/// A hook that reads stdin and has no deadline.
const fn hook(name: &'static str, gate: Gate, capability: &'static str) -> HookDecl {
    HookDecl { name, gate, reads_stdin: true, deadline: None, capability }
}

/// A verb; the gate does not apply to a verb (HC§6.3). Each verb is graded by A-23 (FM§6.14).
const fn verb(name: &'static str) -> VerbDecl {
    VerbDecl { name, gate: OPEN, capability: "A-23" }
}

/// A sentence with the open gate; each sentence is graded by A-8 (FM§6.14).
const fn sentence(name: &'static str) -> SentenceDecl {
    SentenceDecl { name, gate: OPEN, capability: "A-8" }
}

/// A doctor check or a config check: the open gate (FM§6.9).
const fn check(name: &'static str) -> Decl {
    Decl { name, gate: OPEN }
}

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "base",
    toggle: Toggle::Always,
    gate: OPEN,
    tools: &[],
    hooks: &[
        HookDecl { name: "token", gate: OPEN, reads_stdin: false, deadline: None, capability: "A-1" },
        HookDecl { name: "statusline", gate: OPEN, reads_stdin: false, deadline: Some(Duration::from_secs(3)), capability: "A-9" },
        hook("session-start", OPEN, "A-8"),
        HookDecl { deadline: Some(Duration::from_secs(5)), ..hook("role-guard", LEAD, "A-15") },
        HookDecl { deadline: Some(Duration::from_secs(5)), ..hook("prompt", OPEN, "A-23") },
        hook("pre-compact", OPEN, "A-18"),
        hook("guard", OPEN, "A-19"),
        hook("workspace", MEMBER, "WA-2"),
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
    sentences: &[sentence("redact"), sentence("attribution"), sentence("nav")],
    doctor_checks: &[
        check("agents"),
        check("act-lite"),
        check("tmux"),
        check("secret-store"),
        check("providers"),
        check("server"),
        check("plugins"),
        check("icons"),
        check("repo-policy"),
        check("workspace-files"),
        check("mail-twin"),
    ],
    config_checks: &[
        check("catalog"),
        check("server-token"),
        check("roles"),
        check("statusline"),
        check("limits-members"),
        check("limits-lead-edit"),
        check("mail"),
        check("schema-rules"),
        check("loadouts"),
        check("provider-flags"),
        check("redaction"),
    ],
    guards: &[
        GuardDecl { name: "redaction", gate: OPEN, capability: "A-19" },
        GuardDecl { name: "attribution", gate: OPEN, capability: "A-19" },
        GuardDecl { name: "navigation", gate: Gate { also: &["work_units"], ..OPEN }, capability: "A-19" },
        GuardDecl { name: "lead", gate: LEAD, capability: "A-15" },
    ],
    metrics: &[],
};
