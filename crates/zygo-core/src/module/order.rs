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
