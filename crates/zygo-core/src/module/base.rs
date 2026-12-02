//! The module `base`: each contribution that no toggle turns off (HC§6.2 rules 2 and 4).
//! A contribution that FM§6.1 gives to `plan` is here until that module exists (FM-26), with the gate of its table row:
//! the verb `plan` and the nine line 2 segments of status line design SL§6.8 (D5).

use std::time::Duration;

use super::{Decl, Gate, GuardDecl, HookDecl, Line, ModuleSpec, SegDecl, SentenceDecl, Slot, Toggle, VerbDecl, OPEN};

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

/// A segment of status line 2 (SL§6.8) with the open gate.
const fn seg2(name: &'static str, pinned: bool, slots: &'static [Slot]) -> SegDecl {
    SegDecl { name, gate: OPEN, line: Line::Two, pinned, slots }
}

/// A color slot and its default text (SL§6.4).
const fn slot(name: &'static str, default: &'static str) -> Slot {
    Slot { name, default }
}

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "base",
    toggle: Toggle::Always,
    gate: OPEN,
    tools: &[],
    hooks: &[
        HookDecl { name: "token", gate: OPEN, reads_stdin: false, deadline: None, capability: "A-1" },
        hook("session-start", OPEN, "A-8"),
        HookDecl { deadline: Some(Duration::from_secs(5)), ..hook("prompt", OPEN, "A-23") },
        hook("pre-compact", OPEN, "A-18"),
        hook("guard", OPEN, "A-19"),
    ],
    verbs: &[
        verb("help"),
        verb("status"),
        verb("usage"),
        verb("compact"),
        verb("redaction"),
        verb("guards"),
        verb("work"),
        // Status line design SL§6.7 "Modules": of `base` until FM-26 moves it to the module `plan` (D5).
        verb("plan"),
        verb("plugins"),
        verb("marketplace"),
        verb("profile"),
        verb("decision"),
    ],
    // Status line design SL§6.8, in the order of its table: of `base` until FM-26 moves them to the module `plan` (D5).
    segments: &[
        seg2("plan.program", true, &[slot("plan.program", "bold blue")]),
        seg2("plan.bar", false, &[slot("plan.bar", "green")]),
        seg2("plan.count", true, &[slot("plan.count", "default")]),
        seg2("plan.running", false, &[slot("plan.running", "cyan")]),
        seg2("plan.blocked", false, &[slot("plan.blocked", "red")]),
        seg2("plan.round", false, &[slot("plan.round", "dim")]),
        seg2("plan.ready", false, &[slot("plan.ready", "dim")]),
        seg2("plan.report", false, &[slot("plan.report", "default")]),
        seg2("plan.age", false, &[slot("plan.age", "dim"), slot("plan.age.old", "yellow")]),
    ],
    sentences: &[sentence("redact"), sentence("attribution"), sentence("nav")],
    doctor_checks: &[
        check("agents"),
        check("act-lite"),
        check("secret-store"),
        check("providers"),
        check("server"),
        check("plugins"),
        check("repo-policy"),
    ],
    config_checks: &[
        check("catalog"),
        check("server-token"),
        check("roles"),
        check("schema-rules"),
        check("provider-flags"),
        check("redaction"),
        check("update-clients"),
    ],
    guards: &[
        GuardDecl { name: "redaction", gate: OPEN, capability: "A-19" },
        GuardDecl { name: "attribution", gate: OPEN, capability: "A-19" },
        GuardDecl { name: "navigation", gate: Gate { also: &["work_units"], ..OPEN }, capability: "A-19" },
    ],
    metrics: &[],
};
