//! The module `statusline`: the status line hook and verb, the doctor checks `icons` and `preview` (P5-5), the config
//! check `statusline` and each line 1 segment of SL§6.1 that is not of `results` or `mail` (FM§6.1). It cannot be
//! turned off (FM§6.3).

use std::time::Duration;

use super::{Decl, HookDecl, Line, ModuleSpec, SegDecl, Slot, Toggle, VerbDecl, OPEN};

/// A line 1 segment with the open gate; it can be removed for width (SL§6.1). It is graded by A-9 (FM§6.14).
const fn seg(name: &'static str, slots: &'static [Slot]) -> SegDecl {
    SegDecl { name, gate: OPEN, line: Line::One, pinned: false, slots, capability: "A-9" }
}

/// A color slot and its default (SL§6.1, SL§6.4).
const fn slot(name: &'static str, default: &'static str) -> Slot {
    Slot { name, default }
}

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "statusline",
    toggle: Toggle::Always,
    gate: OPEN,
    tools: &[],
    hooks: &[HookDecl { name: "statusline", gate: OPEN, reads_stdin: false, deadline: Some(Duration::from_secs(3)), capability: "A-9" }],
    verbs: &[VerbDecl { name: "statusline", gate: OPEN, capability: "A-23" }],
    // The table of SL§6.1, in its order; `git`, `effort`, `mode` and `percent` are not in the default layout.
    segments: &[
        SegDecl {
            pinned: true,
            ..seg(
                "phase",
                &[slot("phase.building", "yellow"), slot("phase.draining", "red"), slot("phase.stopping", "bold red"), slot("phase.down", "dim")],
            )
        },
        seg("work", &[slot("work", "bold blue"), slot("work.branch", "blue")]),
        seg("worktree", &[slot("worktree", "172/yellow")]),
        seg("model", &[slot("model", "magenta")]),
        seg("profile", &[slot("profile", "cyan")]),
        seg("ctx", &[slot("ctx", "default"), slot("ctx.window", "dim")]),
        seg("bar", &[slot("bar.low", "green"), slot("bar.mid", "yellow"), slot("bar.high", "red")]),
        seg("threshold", &[slot("threshold", "dim")]),
        seg("tokens", &[slot("tokens", "dim")]),
        seg("spend", &[slot("spend", "green"), slot("spend.notional", "dim")]),
        seg("cache", &[slot("cache", "dim"), slot("cache.low", "red")]),
        seg("runtime", &[slot("runtime", "dim")]),
        seg("stale", &[slot("stale", "dim")]),
        SegDecl { pinned: true, ..seg("marker", &[slot("marker.offline", "red"), slot("marker.suspended", "yellow"), slot("marker.ended", "red")]) },
        seg("update", &[slot("update", "yellow")]),
        seg("git", &[slot("git", "cyan")]),
        seg("effort", &[slot("effort", "magenta")]),
        seg("mode", &[slot("mode", "dim"), slot("mode.serve", "green")]),
        seg("percent", &[slot("percent", "default")]),
    ],
    sentences: &[],
    doctor_checks: &[Decl { name: "icons", gate: OPEN }, Decl { name: "preview", gate: OPEN }],
    config_checks: &[Decl { name: "statusline", gate: OPEN }],
    guards: &[],
    metrics: &[],
};
