//! The module `base`: each contribution that no toggle turns off and that FM§6.1 gives to no other module (HC§6.2 rules 2 and 4).

use std::time::Duration;

use super::{Clients, Decl, Gate, GuardDecl, HookDecl, ModuleSpec, Need, SentenceDecl, Toggle, ToolDecl, VerbDecl, OPEN};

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
    tools: &[ToolDecl {
        name: super::tools::HANDOFF,
        gate: Gate { clients: Clients::Fact(|c| c.id == crate::Agent::DEFAULT.spec().id), needs: &[Need::SessionDir], ..OPEN },
        before: None,
        listed: "A-24.1",
    }],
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
        verb("handoff"),
        verb("redaction"),
        verb("guards"),
        // The toggle verb of the plugin `zygo-work` (PH-24): it writes the `[features]` key `work_units` (user config)
        // or the session override, which are core state (D21), as `compact-tool` does.
        verb("units"),
        verb("work"),
        verb("plugins"),
        verb("marketplace"),
        verb("profile"),
        // The toggle verb of the plugin `zygo-compact` (PH-16): it writes the `[features]` key `compact_tool` of the
        // user config, which is core state (D21).
        verb("compact-tool"),
        verb("learn"),
        verb("decision"),
        // The verb of the plugin `zygo-mail` (PH-21): the plugin owns its command line, the workspace lookup, `watch`, the
        // local forms, `sync` and the sends to `<name>@<host>` (PH-22, PH-23; `plugins/zygo-mail/src/`).
        verb("mail"),
        verb("work-size"),
    ],
    segments: &[],
    sentences: &[sentence("redact"), sentence("attribution"), sentence("nav")],
    doctor_checks: &[
        check("agents"),
        check("act-lite"),
        check("secret-store"),
        check("providers"),
        check("server"),
        check("plugins"),
        check("repo-policy"),
        check("update"),
    ],
    config_checks: &[
        check("catalog"),
        check("server-token"),
        check("roles"),
        check("schema-rules"),
        check("provider-flags"),
        check("redaction"),
        check("update-clients"),
        check("output-style"),
    ],
    guards: &[
        GuardDecl { name: "redaction", gate: OPEN, capability: "A-19" },
        GuardDecl { name: "attribution", gate: OPEN, capability: "A-19" },
        GuardDecl { name: "navigation", gate: Gate { also: &["work_units"], ..OPEN }, capability: "A-19" },
    ],
    metrics: &[],
};
