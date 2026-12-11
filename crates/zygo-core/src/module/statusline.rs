//! The module `statusline`, the HUD frame: the status line hook and verb, the doctor checks `icons` and `preview`
//! (P5-5) and the config check `statusline` (FM§6.1). It cannot be turned off (FM§6.3).
//!
//! Its line 1 segments moved out of the binary into the plugin `zygo-hud` of the default set (plugin host design
//! PH§6.1, PH§6.13; D31; PH-18): the plugin gives their text. The frame keeps their declarations, [`HUD_SEGMENTS`],
//! with today's names, color slots and pinned flags, because the layout and drop checks, the color settings and the
//! drop rule of the frame read them without a plugin. `plugins/zygo-hud/zygo/plugin.toml` lists the same table.

use std::time::Duration;

use super::{Decl, Gate, HookDecl, Line, ModuleSpec, Need, SegDecl, Slot, Toggle, VerbDecl, OPEN};

/// The plugin of the default set that gives the text of [`HUD_SEGMENTS`].
pub(super) const HUD_PLUGIN: &str = "zygo-hud";

/// A line 1 segment with the open gate; it can be removed for width (SL§6.1). It is graded by A-9 (FM§6.14).
const fn seg(name: &'static str, slots: &'static [Slot]) -> SegDecl {
    SegDecl { name, gate: OPEN, line: Line::One, pinned: false, slots, capability: "A-9" }
}

/// A color slot and its default (SL§6.1, SL§6.4).
const fn slot(name: &'static str, default: &'static str) -> Slot {
    Slot { name, default }
}

/// The gate of the hook `execute-run`: a lead only.
const LEAD: Gate = Gate { needs: &[Need::Lead], ..OPEN };

pub(super) static SPEC: ModuleSpec = ModuleSpec {
    id: "statusline",
    toggle: Toggle::Always,
    gate: OPEN,
    tools: &[],
    hooks: &[
        HookDecl { name: "statusline", gate: OPEN, reads_stdin: false, deadline: Some(Duration::from_secs(3)), capability: "A-9" },
        // L§6.12, SL§6.8: a `Skill` call of the main loop that starts `execute-work` starts the execute run.
        HookDecl { name: "execute-run", gate: LEAD, reads_stdin: true, deadline: Some(Duration::from_secs(5)), capability: "A-9" },
    ],
    verbs: &[VerbDecl { name: "statusline", gate: OPEN, capability: "A-23" }],
    segments: &[],
    sentences: &[],
    doctor_checks: &[Decl { name: "icons", gate: OPEN }, Decl { name: "preview", gate: OPEN }],
    config_checks: &[Decl { name: "statusline", gate: OPEN }],
    guards: &[],
    metrics: &[],
};

/// The line 1 segments of the plugin [`HUD_PLUGIN`] (D31): the table of SL§6.1 without the segments of `results` and
/// `mail`, in its order; `git`, `effort`, `mode` and `percent` are not in the default layout.
pub(super) static HUD_SEGMENTS: [SegDecl; 21] = [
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
    seg("quota", &[slot("quota.low", "green"), slot("quota.mid", "yellow"), slot("quota.high", "red")]),
    seg("quota.reset", &[slot("quota.reset", "dim")]),
    seg("cache", &[slot("cache", "dim"), slot("cache.low", "red")]),
    seg("runtime", &[slot("runtime", "dim")]),
    seg("stale", &[slot("stale", "dim")]),
    SegDecl { pinned: true, ..seg("marker", &[slot("marker.offline", "red"), slot("marker.suspended", "yellow"), slot("marker.ended", "red")]) },
    seg("update", &[slot("update", "yellow")]),
    seg("git", &[slot("git", "cyan")]),
    seg("effort", &[slot("effort", "magenta")]),
    seg("mode", &[slot("mode", "dim"), slot("mode.serve", "green")]),
    seg("percent", &[slot("percent", "default")]),
];
