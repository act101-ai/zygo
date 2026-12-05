//! The module `base`: each contribution that no toggle turns off and that FM§6.1 gives to no other module (HC§6.2 rules 2 and 4).

use std::time::Duration;

use super::{Decl, Gate, GuardDecl, HookDecl, ModuleSpec, Need, SentenceDecl, Toggle, VerbDecl, OPEN};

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

/// The gate of the hook `workspace`: a workspace member only (HC§6.2 rule 4).
const MEMBER: Gate = Gate { needs: &[Need::Member], ..OPEN };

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
        // The hook of the former module `workspace` (FM§6.1; PH-23): it stays in the core with the verbs, the checks
        // and `zygo up` below, because the host of zygo:host 1.1.0 gives no call for what they reach outside the
        // plugin roots (the session locks, the proxy status, the approvals file, `/proc`) nor `zygo ws`.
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
        // The toggle verb of the plugin `zygo-compact` (PH-16): it writes the `[features]` key `compact_tool` of the
        // user config, which is core state (D21).
        verb("compact-tool"),
        verb("decision"),
        // The verb of the plugin `zygo-mail` (PH-21): the core keeps its command line, the workspace lookup, `watch`,
        // `sync` and the sends to `<name>@<host>` (PH-22, PH-23), and calls the plugin's verb for the local forms.
        verb("mail"),
        // The verbs of the former module `workspace` (PH-23): see the hook `workspace` above.
        verb("down"),
        verb("ls"),
        verb("workspace"),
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
        // The doctor checks of the former module `workspace` (PH-23). `mail-twin` and `mail` are of the mail store and
        // the sync of a workspace, not of the toggle `mail` (FM-D16).
        check("tmux"),
        check("workspace-files"),
        check("mail-twin"),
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
        // The config checks of the former module `workspace` (PH-23): rows of `zygo_config::check::CONFIG_CHECKS`, which
        // every `check` call runs (the launch, `zygo up`), not only `zygo config check`.
        check("limits-members"),
        check("mail"),
        check("loadouts"),
    ],
    guards: &[
        GuardDecl { name: "redaction", gate: OPEN, capability: "A-19" },
        GuardDecl { name: "attribution", gate: OPEN, capability: "A-19" },
        GuardDecl { name: "navigation", gate: Gate { also: &["work_units"], ..OPEN }, capability: "A-19" },
    ],
    metrics: &[],
};
