//! The order lists of the host (HC§6.4): the host owns the order; a declaration has no rank.

use super::{repeats, Line, SegDecl};

/// The order of `tools/list`, read from `build_with` (`crates/zygo-mcp/src/tools/mod.rs`). HC-7 proves it against
/// the goldens.
pub const TOOLS: &[&str] = &[
    "handoff",
    "compact",
    "result_view",
    "result_search",
    "result_tree",
    "work_begin",
    "work_verdict",
    "plan_status",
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
    "handoff",
    "results",
    "redaction",
    "guards",
    "units",
    "work",
    "plan",
    "plugins",
    "marketplace",
    "profile",
    "compact-tool",
    "statusline",
    "learn",
    "down",
    "ls",
    "workspace",
    "decision",
    "mail",
    "work-size",
];

/// The order of the sentences of the mechanics text (FM§6.8; `mechanics`, `crates/zygo-hooks/src/session_text.rs`).
pub const SENTENCES: &[&str] = &["redact", "attribution", "store", "nav", "trailer"];

/// The order of the guard chain (FM§6.10; `guard_tool`, `crates/zygo-work/src/guards.rs`).
pub const GUARDS: &[&str] =
    &["redaction", "attribution", "scope", "navigation", "output", "trailers", "claims", "repeat", "dispositions", "verification"];

/// The order of the `zygo doctor` lines (FM§6.9; `report` and `run`, `crates/zygo/src/cmd/doctor.rs`). `preview` (the
/// status line preview, P5-5) is directly after `icons`. `update` (the zygo update line) is the last line.
pub const DOCTOR: &[&str] = &[
    "agents",
    "act-lite",
    "tmux",
    "secret-store",
    "providers",
    "server",
    "plugins",
    "icons",
    "preview",
    "repo-policy",
    "workspace-files",
    "verification",
    "mail-twin",
    "update",
];

/// The order of the rule blocks of the config check (FM§6.9; `check_with`, `crates/zygo-config/src/check.rs`).
pub const CONFIG: &[&str] = &[
    "catalog",
    "server-token",
    "roles",
    "statusline",
    "limits-members",
    "mail",
    "schema-rules",
    "loadouts",
    "provider-flags",
    "redaction",
    "update-clients",
    "output-style",
];

/// The default layout of status line 1, as groups (SL§6.1, SL§6.3). The optional segments `git`, `effort`, `mode` and
/// `percent` are declared and not in it.
pub const LINE_1: &[&[&str]] = &[
    &["phase", "name", "mail", "work", "worktree"],
    &["model", "profile"],
    &["ctx", "bar", "threshold"],
    &["tokens"],
    &["spend", "quota", "quota.reset"],
    &["cache"],
    &["trimmed"],
    &["runtime"],
    &["stale", "marker"],
    &["update"],
];

/// The default drop order of status line 1, first removed first: the drop ranks 1 to 20 of SL§6.1. The render uses it
/// without the ids that its layout does not hold (SL§6.3).
pub const LINE_1_DROPS: &[&str] = &[
    "quota.reset",
    "update",
    "mode",
    "trimmed",
    "cache",
    "runtime",
    "tokens",
    "effort",
    "git",
    "percent",
    "threshold",
    "spend",
    "quota",
    "profile",
    "model",
    "bar",
    "stale",
    "worktree",
    "ctx",
    "work",
];

/// The fixed layout of status line 2 (SL§6.1, SL§6.8): the groups of the plan segments.
pub const LINE_2: &[&[&str]] = &[
    &["plan.program"],
    &["plan.bar", "plan.count"],
    &["plan.running"],
    &["plan.blocked"],
    &["plan.round"],
    &["plan.ready"],
    &["plan.report", "plan.age"],
];

/// The drop order of status line 2 (SL§6.1, SL§6.8). Ranks 1 to 5 are whole-segment drops; `plan.report` and
/// `plan.age` (rank 6) go only in step 4 of SL§6.8, after the sentence is cut to below 8 cells.
pub const LINE_2_DROPS: &[&str] = &["plan.ready", "plan.round", "plan.running", "plan.blocked", "plan.bar", "plan.report", "plan.age"];

/// The faults of the order-list test of SL§6.1, in rule order, each `<list>: <id>: <reason>`: (1) a name of a list
/// that is not a declared segment of that list's line; (2) a name two times in one list (groups flattened); (3) a
/// declared segment that is not pinned and is not in the drop list of its line; (4) a pinned segment in a drop list.
/// This test takes the place of the general test of HC§6.4 for segments, because `LINE_1` does not hold the optional
/// segments.
pub fn segment_faults(decls: &[&SegDecl], line_1: &[&[&str]], line_1_drops: &[&str], line_2: &[&[&str]], line_2_drops: &[&str]) -> Vec<String> {
    let flat = |groups: &[&[&str]]| -> Vec<String> { groups.iter().flat_map(|g| g.iter().map(|n| n.to_string())).collect() };
    let names = |list: &[&str]| -> Vec<String> { list.iter().map(|n| n.to_string()).collect() };
    // (list name, line, names, is a drop list)
    let lists = [
        ("LINE_1", Line::One, flat(line_1), false),
        ("LINE_1_DROPS", Line::One, names(line_1_drops), true),
        ("LINE_2", Line::Two, flat(line_2), false),
        ("LINE_2_DROPS", Line::Two, names(line_2_drops), true),
    ];
    let number = |line: Line| match line {
        Line::One => 1,
        Line::Two => 2,
    };
    let mut faults = Vec::new();
    for (list, line, names, _) in &lists {
        for name in names {
            if !decls.iter().any(|d| d.name == name && d.line == *line) {
                faults.push(format!("{list}: {name}: not a declared segment of line {}", number(*line)));
            }
        }
    }
    for (list, _, names, _) in &lists {
        for (name, n) in repeats(names.iter().map(String::as_str)) {
            faults.push(format!("{list}: {name}: {n} times in the list"));
        }
    }
    for (list, line, names, _) in lists.iter().filter(|l| l.3) {
        for d in decls.iter().filter(|d| d.line == *line && !d.pinned) {
            if !names.iter().any(|n| n == d.name) {
                faults.push(format!("{list}: {}: not pinned and not in the list", d.name));
            }
        }
    }
    for (list, _, names, _) in lists.iter().filter(|l| l.3) {
        for name in names {
            if decls.iter().any(|d| d.name == name && d.pinned) {
                faults.push(format!("{list}: {name}: pinned, so in no drop list"));
            }
        }
    }
    faults
}
