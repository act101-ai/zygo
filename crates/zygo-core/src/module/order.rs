//! The order lists of the host (HC§6.4): the host owns the order; a declaration has no rank.

/// The order of `tools/list`, read from `build_with` (`crates/zygo-mcp/src/tools/mod.rs`). HC-7 proves it against
/// the goldens.
pub const TOOLS: &[&str] = &[
    "compact",
    "result_view",
    "result_search",
    "result_tree",
    "work_begin",
    "work_verdict",
    "workspace_down",
    "mail_send",
    "mail_read",
    "mail_list",
];

/// The order of `zygo help` and of the command files: the order of `VERB_SPECS`.
pub const VERBS: &[&str] = &[
    "help",
    "status",
    "usage",
    "compact",
    "results",
    "redaction",
    "guards",
    "units",
    "work",
    "plugins",
    "marketplace",
    "profile",
    "compact-tool",
    "statusline",
    "down",
    "ls",
    "workspace",
    "decision",
    "mail",
    "lead-edit",
];

/// The order of the sentences of the mechanics text (FM§6.8; `mechanics`, `crates/zygo-hooks/src/session_text.rs`).
pub const SENTENCES: &[&str] = &["redact", "attribution", "store", "nav", "trailer"];

/// The order of the guard chain (FM§6.10; `guard_tool`, `crates/zygo-work/src/guards.rs`).
pub const GUARDS: &[&str] = &["redaction", "attribution", "scope", "navigation", "output", "trailers", "claims", "repeat", "dispositions", "lead"];

/// The order of the `zygo doctor` lines (FM§6.9; `report` and `run`, `crates/zygo/src/cmd/doctor.rs`). `preview` comes
/// with the row that builds it (P5-5), directly after `icons`.
pub const DOCTOR: &[&str] =
    &["agents", "act-lite", "tmux", "secret-store", "providers", "server", "plugins", "icons", "repo-policy", "workspace-files", "mail-twin"];

/// The order of the rule blocks of the config check (FM§6.9; `check_with`, `crates/zygo-config/src/check.rs`).
pub const CONFIG: &[&str] = &[
    "catalog",
    "server-token",
    "roles",
    "statusline",
    "limits-members",
    "limits-lead-edit",
    "mail",
    "schema-rules",
    "loadouts",
    "provider-flags",
    "redaction",
];
