//! The plugin `zygo-hud` (plugin host design PH§6.1, D31): the line 1 segments of the status line HUD that moved out
//! of the module `statusline`. The module stays as the frame (`crates/zygo-hooks/src/statusline/render.rs`): it places
//! the segments of the layout, removes them for width, colors their runs and keeps the coupled rules of SL§6.1 rule 6
//! (`bar` and `percent` go with `ctx`).
//!
//! A segment call gets the status payload of the frame (`zygo_hooks::statusline::plugins::StatusPayload`, as JSON
//! text) and gives the runs of the segment as a JSON array of `[style, text]` pairs. A style is a color slot of the
//! segment's declaration (`zygo/plugin.toml`), whose color the frame takes from the settings (SL§6.4), or `=` and a
//! fixed color value of SL§6.4 (`=dim`, `=dim green`). Each text is the text of today's render (H§6.2-H§6.6): the
//! frame adds no icon, no cut and no escape that changes it.

use serde_json::Value;
use unicode_width::UnicodeWidthChar;

// ---- the payload ----

/// The status payload of one render, as the frame sends it.
pub struct Payload<'a>(&'a Value);

impl<'a> Payload<'a> {
    fn text(&self, key: &str) -> Option<&'a str> {
        self.0.get(key).and_then(Value::as_str)
    }

    /// A text that is set and not empty.
    fn present(&self, key: &str) -> Option<&'a str> {
        self.text(key).filter(|s| !s.is_empty())
    }

    fn number(&self, key: &str) -> Option<u64> {
        self.0.get(key).and_then(Value::as_u64)
    }

    fn flag(&self, key: &str) -> bool {
        self.0.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    fn outcome(&self) -> &'a str {
        self.text("outcome").unwrap_or("ok")
    }

    /// The status data that the proxy-derived segments use: none with the outcome `ended` (AU20).
    fn status(&self) -> Option<Status<'a>> {
        if self.outcome() == "ended" {
            return None;
        }
        self.0.get("status").filter(|s| s.is_object()).map(Status)
    }

    fn icons(&self) -> &'static Glyphs {
        match self.text("icons") {
            Some("plain") => &PLAIN,
            _ => &NERD,
        }
    }
}

/// The status reply of the proxy (`zygo_proxy::client::SessionStatus`) in the payload.
#[derive(Clone, Copy)]
struct Status<'a>(&'a Value);

impl<'a> Status<'a> {
    fn text(&self, key: &str) -> Option<&'a str> {
        self.0.get(key).and_then(Value::as_str)
    }

    fn present(&self, key: &str) -> Option<&'a str> {
        self.text(key).filter(|s| !s.is_empty())
    }

    fn number(&self, key: &str) -> Option<u64> {
        self.0.get(key).and_then(Value::as_u64)
    }

    fn flag(&self, key: &str) -> Option<bool> {
        self.0.get(key).and_then(Value::as_bool)
    }

    /// A float: a JSON number, or the text `NaN`, `inf` or `-inf` that the frame sends for a value that JSON cannot
    /// hold.
    fn float(&self, key: &str) -> Option<f64> {
        match self.0.get(key)? {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => match s.as_str() {
                "NaN" => Some(f64::NAN),
                "inf" => Some(f64::INFINITY),
                "-inf" => Some(f64::NEG_INFINITY),
                _ => None,
            },
            _ => None,
        }
    }
}

// ---- icons (H§6.5) ----

/// The glyphs of an icon set that the segments use.
pub struct Glyphs {
    tmux: &'static str,
    branch: &'static str,
    github: &'static str,
    graph: &'static str,
    bead: &'static str,
    worktree: &'static str,
    model: &'static str,
    profile: &'static str,
    ctx: &'static str,
    filled: &'static str,
    empty: &'static str,
    cache: &'static str,
    clock: &'static str,
}

const AHEAD: &str = "↑";
const BEHIND: &str = "↓";
const NOTIONAL: &str = "≈";
const TRUNCATION: &str = "…";

pub const NERD: Glyphs = Glyphs {
    tmux: "\u{ebc8}",
    branch: "\u{e0a0}",
    github: "\u{f408}",
    graph: "◆",
    bead: "\u{f41b}",
    worktree: "\u{f0645}",
    model: "\u{f4bc}",
    profile: "\u{f0626}",
    ctx: "\u{f035b}",
    filled: "▰",
    empty: "▱",
    cache: "\u{f01bc}",
    clock: "\u{f0150}",
};

pub const PLAIN: Glyphs = Glyphs {
    tmux: "▣",
    branch: "",
    github: "",
    graph: "♦",
    bead: "○",
    worktree: "⌂",
    model: "",
    profile: "≡",
    ctx: "◔",
    filled: "■",
    empty: "□",
    cache: "↺",
    clock: "◷",
};

// ---- text forms ----

/// Displayed text with each control, bidi or line-separator character escaped (`zygo_core::esc`, H-C6).
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if c.is_control()
                || matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') =>
            {
                o.push_str(&format!("\\u{{{:02x}}}", c as u32));
            }
            c => o.push(c),
        }
    }
    o
}

/// The terminal cells of a character: Unicode East Asian width, and 2 for a private-use character (a Nerd Font
/// glyph), as the frame counts them (H§6.7).
fn char_cells(c: char) -> usize {
    match c as u32 {
        0xE000..=0xF8FF | 0xF_0000..=0xF_FFFD | 0x10_0000..=0x10_FFFD => 2,
        _ => c.width().unwrap_or(0),
    }
}

pub fn cells(s: &str) -> usize {
    s.chars().map(char_cells).sum()
}

/// `s` when it has at most `max` cells; else its first cells and `…`, `max` cells at most (AU19).
pub fn truncate(s: &str, max: usize) -> String {
    if cells(s) <= max {
        return s.to_string();
    }
    let (mut out, mut used) = (String::new(), 0);
    for c in s.chars() {
        let w = char_cells(c);
        if used + w + 1 > max {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push_str(TRUNCATION);
    out
}

/// Text from outside zygo: escaped (H-C6), then cut (AU19).
fn name(text: &str, max: usize) -> String {
    truncate(&esc(text), max)
}

/// An icon and the space after it; a set with no icon has the text alone.
fn iconed(icon: &str, text: &str) -> String {
    if icon.is_empty() {
        text.to_string()
    } else {
        format!("{icon} {text}")
    }
}

/// `999`, `412k` (floor), `1m`, `1.2m`, `1b`, `1.2b` (tenths, floor; H§6.6).
pub fn short(n: u64) -> String {
    let (unit, suffix) = match n {
        0..1000 => return n.to_string(),
        1000..1_000_000 => return format!("{}k", n / 1000),
        1_000_000..1_000_000_000 => (1_000_000, 'm'),
        _ => (1_000_000_000, 'b'),
    };
    if n.is_multiple_of(unit) {
        format!("{}{suffix}", n / unit)
    } else {
        format!("{}.{}{suffix}", n / unit, n % unit / (unit / 10))
    }
}

/// The spend text (AU15, H§6.6): `$0.00` with no request, `$?` with none priced or a sum that is negative or not a
/// number, `$X+` with some priced, else `$X`; `≈` in front of a notional spend.
pub fn spend_text(spend_usd: Option<f64>, notional: Option<bool>, total: Option<u64>, priced: Option<u64>) -> Option<String> {
    let usd = spend_usd?;
    let form = if total == Some(0) {
        "$0.00".to_string()
    } else if priced == Some(0) || usd.is_nan() || usd < 0.0 {
        "$?".to_string()
    } else {
        let part = matches!((total, priced), (Some(t), Some(p)) if p < t);
        format!("{}{}", amount(usd), if part { "+" } else { "" })
    };
    Some(if notional == Some(true) { format!("{NOTIONAL}{form}") } else { form })
}

/// Whole cents first (half up): `<$0.01`, two decimals below $100.00, whole dollars from there, `>$99999` above
/// $99999 (AU32).
fn amount(usd: f64) -> String {
    if usd > 99_999.0 {
        return ">$99999".to_string();
    }
    let cents = (usd * 100.0).round() as u64;
    match cents {
        0 if usd > 0.0 => "<$0.01".to_string(),
        0..10_000 => format!("${}.{:02}", cents / 100, cents % 100),
        _ => format!("${}", (cents + 50) / 100),
    }
}

/// The run-time form (T§2.3): `<m>m` below 1 hour, `<h>h<mm>m` below 1 day, else `<D>d<hh>h`.
pub fn run_time_text(secs: u64) -> String {
    match secs {
        0..3600 => format!("{}m", secs / 60),
        3600..86400 => format!("{}h{:02}m", secs / 3600, secs % 3600 / 60),
        _ => format!("{}d{:02}h", secs / 86400, secs % 86400 / 3600),
    }
}

/// The cells of the context bar (SL§6.1 rule 5).
const BAR_CELLS: u128 = 5;

/// Maximum widths in cells (H§6.6, AU19).
const WORK_CELLS: usize = 32;
const WORKTREE_CELLS: usize = 24;
const MODEL_CELLS: usize = 24;
const PROFILE_CELLS: usize = 16;
const EFFORT_CELLS: usize = 8;
const HOST_CELLS: usize = 32;
const PROVIDER_CELLS: usize = 24;

// ---- segments ----

/// One run of a segment: its style (a slot of the segment, or `=` and a fixed color value) and its text.
pub type Run = (String, String);

fn run(style: &str, text: impl Into<String>) -> Run {
    (style.to_string(), text.into())
}

/// The fixed style of a stale run (SL§6.1 rule 8) and of the empty cells of a bar with no filled cell (SL§6.4).
const DIM: &str = "=dim";

/// The fixed style of the label and the text of the quota gauge: the default foreground (Q§5.4).
const PLAIN_STYLE: &str = "=default";

/// The levels of the quota gauge (Q§5.4): more than `QUOTA_LOW` percent left is low use, `QUOTA_MID` to `QUOTA_LOW`
/// is mid use, less is high use. Constants, not slots.
const QUOTA_LOW: u128 = 40;
const QUOTA_MID: u128 = 15;

/// D21: the cell of the stacked quota bar, the empty half of a cell (a fixed dim gray) and the label style.
const STACK_GLYPH: &str = "\u{2580}";
const STACK_EMPTY: &str = "=bright-black";

struct Hud<'a> {
    p: Payload<'a>,
    g: &'static Glyphs,
    status: Option<Status<'a>>,
    /// Stale: each run of a proxy-derived segment is dim, default foreground (AU20).
    dim: bool,
}

impl<'a> Hud<'a> {
    fn new(v: &'a Value) -> Hud<'a> {
        let p = Payload(v);
        let status = p.status();
        Hud { g: p.icons(), dim: p.flag("stale") && status.is_some(), status, p }
    }

    /// The style of a run of a proxy-derived segment: `=dim` when the data is stale, else the slot.
    fn proxy<'s>(&self, slot: &'s str) -> &'s str {
        if self.dim {
            DIM
        } else {
            slot
        }
    }

    fn phase(&self) -> Option<Vec<Run>> {
        let phase = self.p.text("phase")?;
        let slot = match phase {
            "building" => "phase.building",
            "draining" => "phase.draining",
            "stopping" => "phase.stopping",
            "down" => "phase.down",
            _ => return None,
        };
        Some(vec![run(slot, format!("{} {phase}", self.g.tmux))])
    }

    fn work(&self) -> Option<Vec<Run>> {
        let live = self.p.present("branch");
        let value = self.p.present("work").or_else(|| self.status.and_then(|s| s.present("work")));
        let Some(value) = value else {
            return live.map(|b| vec![run("work.branch", iconed(self.g.branch, &name(b, WORK_CELLS)))]);
        };
        let (icon, text) = match value.split_once(':') {
            Some(("branch", id)) if live.is_some() || !id.is_empty() => (self.g.branch, live.unwrap_or(id)),
            Some(("github", id)) if id.contains('#') => (self.g.github, &id[id.rfind('#').unwrap_or(0)..]),
            Some(("work-graph", id)) if !id.is_empty() => (self.g.graph, id),
            Some(("beads", id)) if !id.is_empty() => (self.g.bead, id),
            _ => ("", value),
        };
        Some(vec![run("work", iconed(icon, &name(text, WORK_CELLS)))])
    }

    fn worktree(&self) -> Option<Vec<Run>> {
        let tree = self.p.present("worktree")?;
        Some(vec![run("worktree", format!("{} {}", self.g.worktree, name(tree, WORKTREE_CELLS)))])
    }

    fn git(&self) -> Option<Vec<Run>> {
        let mark = |key: &str, arrow: &str| self.p.number(key).filter(|n| *n > 0).map(|n| format!("{arrow}{n}"));
        let marks: Vec<String> = [mark("ahead", AHEAD), mark("behind", BEHIND)].into_iter().flatten().collect();
        (!marks.is_empty()).then(|| vec![run("git", marks.join(" "))])
    }

    /// AU10: the served model without one leading `claude-`.
    fn model(&self) -> Option<Vec<Run>> {
        let id = self.status?.present("model")?;
        let short_id = Some(id.strip_prefix("claude-").unwrap_or(id)).filter(|s| !s.is_empty())?;
        Some(vec![run(self.proxy("model"), iconed(self.g.model, &name(short_id, MODEL_CELLS)))])
    }

    /// SL§6.1 rule 3: a local segment, so `stale` does not dim it.
    fn effort(&self) -> Option<Vec<Run>> {
        Some(vec![run("effort", name(self.p.present("effort")?, EFFORT_CELLS))])
    }

    /// AU12: `view.json` (local), else the status (proxy-derived).
    fn profile(&self) -> Option<Vec<Run>> {
        let (profile, style) = match self.p.present("profile") {
            Some(p) => (p, "profile"),
            None => (self.status?.present("profile")?, self.proxy("profile")),
        };
        Some(vec![run(style, iconed(self.g.profile, &name(profile, PROFILE_CELLS)))])
    }

    /// AU13 with A§5.8: which login pays: a subscription provider by name, `serve <host>` for a team session, else
    /// `local`. No segment without `mode` or `team_session`, or in login mode without the provider fields.
    fn mode(&self) -> Option<Vec<Run>> {
        let s = self.status?;
        let (mode, team) = (s.text("mode")?, s.flag("team_session")?);
        let kind = s.text("main_provider_kind");
        if mode == "login" && kind.is_none() {
            return None;
        }
        let paid_by = kind.filter(|k| matches!(*k, "claude" | "codex")).and(s.present("main_provider"));
        Some(vec![if let Some(p) = paid_by {
            run(self.proxy("mode"), name(p, PROVIDER_CELLS))
        } else if team {
            let host = self.p.present("team_host").map(|h| format!(" {}", name(h, HOST_CELLS))).unwrap_or_default();
            run(self.proxy("mode.serve"), format!("serve{host}"))
        } else {
            run(self.proxy("mode"), "local")
        }])
    }

    /// OP2, AU7: `<ctx icon> used/window`; an unknown number is `-`.
    fn ctx(&self) -> Option<Vec<Run>> {
        let s = self.status?;
        let number = |key: &str| s.number(key).map_or_else(|| "-".to_string(), short);
        Some(vec![
            run(self.proxy("ctx"), format!("{} {}/", self.g.ctx, number("used_context"))),
            run(self.proxy("ctx.window"), number("context_window")),
        ])
    }

    /// AU7, AU17: (used, D), where D is `effective_window` when it is below the model window, else the model window.
    fn pressure(&self) -> Option<(u128, u128)> {
        let s = self.status?;
        let (used, window) = (s.number("used_context")?, s.number("context_window").filter(|w| *w > 0)?);
        let d = s.number("effective_window").filter(|e| *e > 0 && *e < window).unwrap_or(window);
        Some((u128::from(used), u128::from(d)))
    }

    /// AU18: the filled cells take the slot of the level; the empty cells are dim with the level color (fixed).
    fn bar(&self) -> Option<Vec<Run>> {
        let (used, d) = self.pressure()?;
        let cells = BAR_CELLS;
        let filled = ((2 * used * cells + d) / (2 * d)).max(u128::from(used > 0)).min(cells);
        let (color, slot) = if used * 100 < d * 60 {
            ("=dim green", "bar.low")
        } else if used * 100 < d * 85 {
            ("=dim yellow", "bar.mid")
        } else {
            ("=dim red", "bar.high")
        };
        let mut runs = Vec::new();
        if filled > 0 {
            runs.push(run(self.proxy(slot), self.g.filled.repeat(filled as usize)));
        }
        if filled < cells {
            let rest = if filled > 0 { color } else { DIM };
            runs.push(run(self.proxy(rest), self.g.empty.repeat((cells - filled) as usize)));
        }
        Some(runs)
    }

    fn percent(&self) -> Option<Vec<Run>> {
        let (used, d) = self.pressure()?;
        Some(vec![run(self.proxy("percent"), format!("{}%", (200 * used + d) / (2 * d)))])
    }

    /// AU28: `off` for the override `off`; `<n>` for a threshold below a known model window.
    fn threshold(&self) -> Option<Vec<Run>> {
        let s = self.status?;
        let text = if s.text("compact") == Some("off") {
            "off".to_string()
        } else {
            let (threshold, window) = (s.number("threshold")?, s.number("context_window")?);
            (threshold < window).then(|| short(threshold))?
        };
        Some(vec![run(self.proxy("threshold"), text)])
    }

    fn tokens(&self) -> Option<Vec<Run>> {
        let s = self.status?;
        let (tin, tout) = (short(s.number("tokens_in")?), short(s.number("tokens_out")?));
        Some(vec![run(self.proxy("tokens"), format!("{AHEAD}{tin} {BEHIND}{tout}"))])
    }

    /// AU15: the `≈` is one run of the slot `spend.notional`; the rest is the slot `spend`.
    fn spend(&self) -> Option<Vec<Run>> {
        let s = self.status?;
        let text = spend_text(s.float("spend_usd"), s.flag("spend_notional"), s.number("requests_total"), s.number("requests_priced"))?;
        Some(match text.strip_prefix(NOTIONAL) {
            Some(rest) => vec![run(self.proxy("spend.notional"), NOTIONAL), run(self.proxy("spend"), rest)],
            None => vec![run(self.proxy("spend"), text)],
        })
    }

    /// Q§5.3: the style of a run of the gauge: `=dim` when the status data is stale and the main kind is `codex`
    /// (proxy data), else `style`. The `claude` gauge comes from the payload of this run and is never dimmed.
    fn gauge<'s>(&self, style: &'s str) -> &'s str {
        if self.dim && self.status.and_then(|s| s.text("main_provider_kind")) == Some("codex") {
            DIM
        } else {
            style
        }
    }

    /// Q§5.1, Q§5.4: the percent left, 0 to 100; no gauge for another value.
    fn quota_left(&self) -> Option<u64> {
        self.p.0.get("quota")?.get("left")?.as_u64().filter(|l| *l <= 100)
    }

    /// Q§5.4: the cells filled for `left` percent: round half up, at least 1 when `left > 0`, at most `BAR_CELLS`.
    fn filled_cells(left: u128) -> u128 {
        ((2 * left * BAR_CELLS + 100) / 200).max(u128::from(left > 0)).min(BAR_CELLS)
    }

    /// Q§5.4: the level of `left`: the slot of the filled cells and the dim color of the empty cells.
    fn level(left: u128) -> (&'static str, &'static str) {
        if left > QUOTA_LOW {
            ("quota.low", "=dim green")
        } else if left >= QUOTA_MID {
            ("quota.mid", "=dim yellow")
        } else {
            ("quota.high", "=dim red")
        }
    }

    /// D21: the five-hour percent left, 0 to 100. The host sets it only for kind `claude` with a `five_hour` window and
    /// colors on; the plain icon set never has the stacked bar.
    fn quota_five_left(&self) -> Option<u64> {
        if self.p.text("icons") == Some("plain") {
            return None;
        }
        self.p.0.get("quota_five_left")?.as_u64().filter(|l| *l <= 100)
    }

    /// D21: the stacked bar. Each cell is `▀`: the foreground is the 5-hour fill of the cell, the background the
    /// 7-day fill. A filled half has the slot of its own window's level; an empty half is `STACK_EMPTY`.
    fn quota_stacked(&self, five: u128, seven: u128) -> Vec<Run> {
        let (five_filled, seven_filled) = (Self::filled_cells(five), Self::filled_cells(seven));
        let half = |filled: u128, i: u128, left: u128| if i < filled { Self::level(left).0 } else { STACK_EMPTY };
        let mut runs = vec![run(self.gauge(PLAIN_STYLE), "5h/7d ")];
        for i in 0..BAR_CELLS {
            let style = format!("{} on {}", half(five_filled, i, five), half(seven_filled, i, seven));
            match runs.last_mut() {
                Some(last) if i > 0 && last.0 == style => last.1.push_str(STACK_GLYPH),
                _ => runs.push(run(&style, STACK_GLYPH)),
            }
        }
        runs
    }

    /// Q§5.4: `7d <bar> <L>% left`; the filled cells take the slot of the level, the empty cells are dim with the
    /// color of the level (dim alone with no filled cell); the label and the text are the default foreground. With
    /// the five-hour data (D21) the label is `5h/7d` and the bar is stacked; the text is the 7-day text.
    fn quota(&self) -> Option<Vec<Run>> {
        let left = u128::from(self.quota_left()?);
        let text = run(self.gauge(PLAIN_STYLE), format!(" {left}% left"));
        if let Some(five) = self.quota_five_left() {
            let mut runs = self.quota_stacked(u128::from(five), left);
            runs.push(text);
            return Some(runs);
        }
        let cells = BAR_CELLS;
        let filled = Self::filled_cells(left);
        let (slot, empty) = Self::level(left);
        let color = empty;
        let mut runs = vec![run(self.gauge(PLAIN_STYLE), "7d ")];
        if filled > 0 {
            runs.push(run(self.gauge(slot), self.g.filled.repeat(filled as usize)));
        }
        if filled < cells {
            let rest = if filled > 0 { color } else { DIM };
            runs.push(run(self.gauge(rest), self.g.empty.repeat((cells - filled) as usize)));
        }
        runs.push(text);
        Some(runs)
    }

    /// Q§5.5: `· resets in <time>` while the gauge shows and the reset is after `now`.
    fn quota_reset(&self) -> Option<Vec<Run>> {
        self.quota_left()?;
        let at = self.p.0.get("quota")?.get("resets_at")?.as_u64()?;
        let left = at.checked_sub(self.p.number("now").unwrap_or(0)).filter(|s| *s > 0)?;
        Some(vec![run(self.gauge("quota.reset"), format!("· resets in {}", run_time_text(left)))])
    }

    fn cache(&self) -> Option<Vec<Run>> {
        let share = self.status?.float("cache_read_share").filter(|s| s.is_finite())?;
        let slot = if share < 0.5 { "cache.low" } else { "cache" };
        Some(vec![run(self.proxy(slot), format!("{} {}%", self.g.cache, (share * 100.0).round()))])
    }

    /// T§2.4: a local segment; `stale` does not dim it and `ended` does not drop it.
    fn run_time(&self) -> Option<Vec<Run>> {
        Some(vec![run("runtime", iconed(self.g.clock, &run_time_text(self.p.number("run_time")?)))])
    }

    /// K§6.5.5: `* update <new>` for a zygo update; else `<client> <new> available (zygo graded <pinned>)`. Not cut.
    /// The marker `*` is plain ASCII, so each terminal shows it.
    fn update(&self) -> Option<Vec<Run>> {
        let client = self.p.0.get("client_update").filter(|c| c.is_object());
        let field = |c: &Value, key: &str| esc(c.get(key).and_then(Value::as_str).unwrap_or(""));
        let text = match (self.p.present("update"), client) {
            (Some(new), _) => format!("* update {}", esc(new)),
            (None, Some(c)) => format!("{} {} available (zygo graded {})", field(c, "client"), field(c, "latest"), field(c, "pinned")),
            (None, None) => return None,
        };
        Some(vec![run("update", text)])
    }

    /// AU20: the marker and whether it is `stale`.
    fn marker(&self) -> Option<(Run, bool)> {
        match self.p.outcome() {
            "local" => None,
            "ended" => Some((run("marker.ended", "ended"), false)),
            "suspended" => Some((run("marker.suspended", "suspended"), false)),
            _ if self.status.is_none() => Some((run("marker.offline", "offline"), false)),
            _ if self.p.flag("stale") => Some((run("stale", "stale"), true)),
            _ => None,
        }
    }

    /// The runs of the segment `id`; `None` when it has no data or is not a segment of this plugin.
    fn segment(&self, id: &str) -> Option<Vec<Run>> {
        match id {
            "phase" => self.phase(),
            "work" => self.work(),
            "worktree" => self.worktree(),
            "model" => self.model(),
            "profile" => self.profile(),
            "ctx" => self.ctx(),
            "bar" => self.bar(),
            "threshold" => self.threshold(),
            "tokens" => self.tokens(),
            "spend" => self.spend(),
            "quota" => self.quota(),
            "quota.reset" => self.quota_reset(),
            "cache" => self.cache(),
            "runtime" => self.run_time(),
            // `stale` and `marker` share one marker; at most one of the two has content (SL§6.1 rule 1).
            "stale" => self.marker().filter(|(_, stale)| *stale).map(|(r, _)| vec![r]),
            "marker" => self.marker().filter(|(_, stale)| !*stale).map(|(r, _)| vec![r]),
            "update" => self.update(),
            "git" => self.git(),
            "effort" => self.effort(),
            "mode" => self.mode(),
            "percent" => self.percent(),
            _ => None,
        }
    }
}

/// The reply of the segment `name` for the status payload `status` (JSON text): the JSON array of its runs, or
/// `None` when the segment has no content or the payload is not a JSON object.
pub fn render(name: &str, status: &str) -> Option<String> {
    let v: Value = serde_json::from_str(status).ok()?;
    if !v.is_object() {
        return None;
    }
    let runs = Hud::new(&v).segment(name)?;
    serde_json::to_string(&runs).ok()
}

/// The component: the bindings of the export `zygo:host/segment` and their implementation. Only a `wasm32` build has
/// it; the tests of the logic above run on the build machine.
#[cfg(target_arch = "wasm32")]
mod component {
    zygo_plugin_api::wit_bindgen::generate!({
        path: "../../crates/zygo-plugin-host/wit/deps/zygo-host-1.0.0",
        inline: "
            package zygo:hud;

            world hud {
                export zygo:host/segment@1.0.0;
            }
        ",
        world: "zygo:hud/hud",
        runtime_path: "zygo_plugin_api::wit_bindgen::rt",
    });

    use exports::zygo::host::segment::{Guest, SegmentText};

    struct Hud;

    impl Guest for Hud {
        /// The width does not change a segment of this plugin: the frame removes whole segments for width (H§6.7).
        /// The drop priority is unused: each segment of this plugin is in the drop order of the frame.
        fn render(name: String, status: String, _width: u32) -> Option<SegmentText> {
            super::render(&name, &status).map(|text| SegmentText { text, drop: 0 })
        }
    }

    export!(Hud);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(name: &str, payload: &str) -> Option<Vec<Run>> {
        render(name, payload).map(|t| serde_json::from_str(&t).unwrap())
    }

    fn pair(style: &str, text: &str) -> Run {
        (style.to_string(), text.to_string())
    }

    #[test]
    fn a_payload_that_is_not_an_object_gives_nothing() {
        for bad in ["", "null", "[]", "{", "3"] {
            assert_eq!(render("marker", bad), None, "{bad:?}");
        }
        assert_eq!(render("nothing", "{}"), None);
    }

    #[test]
    fn the_marker_follows_the_outcome_and_the_status() {
        assert_eq!(runs("marker", "{}"), Some(vec![pair("marker.offline", "offline")]));
        assert_eq!(runs("marker", r#"{"outcome":"local"}"#), None);
        assert_eq!(runs("marker", r#"{"outcome":"ended","status":{"model":"m"}}"#), Some(vec![pair("marker.ended", "ended")]));
        assert_eq!(runs("marker", r#"{"outcome":"suspended","status":{}}"#), Some(vec![pair("marker.suspended", "suspended")]));
        assert_eq!(runs("stale", r#"{"stale":true,"status":{}}"#), Some(vec![pair("stale", "stale")]));
        assert_eq!(runs("marker", r#"{"stale":true,"status":{}}"#), None);
        assert_eq!(runs("stale", "{}"), None);
    }

    #[test]
    fn proxy_derived_runs_are_dim_when_stale_and_local_runs_are_not() {
        let fresh = r#"{"status":{"model":"claude-opus-4.7"},"effort":"high"}"#;
        let stale = r#"{"stale":true,"status":{"model":"claude-opus-4.7"},"effort":"high"}"#;
        assert_eq!(runs("model", fresh), Some(vec![pair("model", "\u{f4bc} opus-4.7")]));
        assert_eq!(runs("model", stale), Some(vec![pair("=dim", "\u{f4bc} opus-4.7")]));
        assert_eq!(runs("effort", stale), Some(vec![pair("effort", "high")]));
        let plain = r#"{"icons":"plain","status":{"model":"claude-opus-4.7"}}"#;
        assert_eq!(runs("model", plain), Some(vec![pair("model", "opus-4.7")]));
    }

    #[test]
    fn the_bar_takes_the_slot_of_its_level_and_fixed_empty_cells() {
        let p = |used: u64| format!(r#"{{"status":{{"used_context":{used},"context_window":1000}}}}"#);
        assert_eq!(runs("bar", &p(0)), Some(vec![pair("=dim", "▱▱▱▱▱")]));
        assert_eq!(runs("bar", &p(200)), Some(vec![pair("bar.low", "▰"), pair("=dim green", "▱▱▱▱")]));
        assert_eq!(runs("bar", &p(700)), Some(vec![pair("bar.mid", "▰▰▰▰"), pair("=dim yellow", "▱")]));
        assert_eq!(runs("bar", &p(1000)), Some(vec![pair("bar.high", "▰▰▰▰▰")]));
        assert_eq!(runs("percent", &p(700)), Some(vec![pair("percent", "70%")]));
    }

    #[test]
    fn spend_and_cache_read_the_texts_of_a_value_json_cannot_hold() {
        let p = |usd: &str| format!(r#"{{"status":{{"spend_usd":{usd},"requests_total":3,"requests_priced":3}}}}"#);
        assert_eq!(runs("spend", &p("3.41")), Some(vec![pair("spend", "$3.41")]));
        assert_eq!(runs("spend", &p("\"NaN\"")), Some(vec![pair("spend", "$?")]));
        assert_eq!(runs("spend", &p("\"inf\"")), Some(vec![pair("spend", ">$99999")]));
        assert_eq!(runs("cache", r#"{"status":{"cache_read_share":"NaN"}}"#), None);
        assert_eq!(runs("cache", r#"{"status":{"cache_read_share":0.4}}"#), Some(vec![pair("cache.low", "\u{f01bc} 40%")]));
    }

    #[test]
    fn outside_text_is_escaped_and_cut() {
        let p = r#"{"worktree":"a\nb","work":"branch:","branch":"0123456789012345678901234567890123456789"}"#;
        assert_eq!(runs("worktree", p), Some(vec![pair("worktree", "\u{f0645} a\\nb")]));
        assert_eq!(runs("work", p), Some(vec![pair("work", "\u{e0a0} 0123456789012345678901234567890…")]));
    }

    fn quota_payload(left: u64, extra: &str) -> String {
        format!(r#"{{"quota":{{"left":{left},"resets_at":187200}},"now":0,"status":{{"main_provider_kind":"claude"}}{extra}}}"#)
    }

    #[test]
    fn quota_text_filled_cells_and_slot_follow_the_share_left() {
        for (left, filled, slot) in [(100, 5, "quota.low"), (60, 3, "quota.low"), (30, 2, "quota.mid"), (10, 1, "quota.high"), (0, 0, "quota.high")] {
            let rest = 5 - filled;
            let mut want = vec![pair("=default", "7d ")];
            if filled > 0 {
                want.push(pair(slot, &"▰".repeat(filled)));
            }
            if rest > 0 {
                let color = if filled > 0 {
                    format!("=dim {}", ["green", "yellow", "red"][["quota.low", "quota.mid", "quota.high"].iter().position(|s| *s == slot).unwrap()])
                } else {
                    "=dim".to_string()
                };
                want.push(pair(&color, &"▱".repeat(rest)));
            }
            want.push(pair("=default", &format!(" {left}% left")));
            assert_eq!(runs("quota", &quota_payload(left, "")), Some(want), "{left}");
        }
    }

    fn stacked(five: u64, left: u64, extra: &str) -> Option<Vec<Run>> {
        runs("quota", &quota_payload(left, &format!(r#","quota_five_left":{five}{extra}"#)))
    }

    #[test] // D21: all four fill combinations; each half takes its own window's slot
    fn quota_stacked_cell_encoding_covers_the_four_fills() {
        let want = |cells: &[(&str, usize)]| {
            let mut v = vec![pair("=default", "5h/7d ")];
            v.extend(cells.iter().map(|(s, n)| pair(s, &"\u{2580}".repeat(*n))));
            v.push(pair("=default", " 30% left"));
            v
        };
        // 5h 60% (3 cells, low), 7d 30% (2 cells, mid): both, both, 5h only, neither, neither.
        assert_eq!(
            stacked(60, 30, ""),
            Some(want(&[("quota.low on quota.mid", 2), ("quota.low on =bright-black", 1), ("=bright-black on =bright-black", 2)]))
        );
        // 5h 30% (2 cells, mid), 7d 60% (3 cells, low): both, both, 7d only, neither, neither.
        let r = stacked(30, 60, "").unwrap();
        assert_eq!(r[1], pair("quota.mid on quota.low", "\u{2580}\u{2580}"));
        assert_eq!(r[2], pair("=bright-black on quota.low", "\u{2580}"));
        assert_eq!(r[3], pair("=bright-black on =bright-black", "\u{2580}\u{2580}"));
        // Each half has its own level: 5h 10% is red, 7d 100% is green.
        assert_eq!(stacked(10, 100, "").unwrap()[1], pair("quota.high on quota.low", "\u{2580}"));
        // Same cell count as the 7d-only bar.
        let cells = |r: &Vec<Run>| r.iter().map(|x| x.1.matches('\u{2580}').count()).sum::<usize>();
        assert_eq!(cells(&stacked(60, 60, "").unwrap()), 5);
    }

    #[test] // D21: percent and reset text show the 7d window only
    fn quota_stacked_text_is_the_seven_day_text() {
        let r = stacked(5, 82, "").unwrap();
        assert_eq!(r.last().unwrap(), &pair("=default", " 82% left"));
        assert_eq!(runs("quota.reset", &quota_payload(82, r#","quota_five_left":5"#)), Some(vec![pair("quota.reset", "\u{b7} resets in 2d04h")]));
    }

    #[test] // D21: plain icons, no five-hour value or an invalid one give today's 7d-only bar
    fn quota_stacked_falls_back_to_the_seven_day_bar() {
        let today = runs("quota", &quota_payload(60, "")).unwrap();
        assert_eq!(today[0], pair("=default", "7d "));
        assert_eq!(stacked(40, 60, r#","icons":"plain""#).unwrap()[0], pair("=default", "7d "));
        assert_eq!(stacked(40, 60, r#","icons":"plain""#).unwrap()[1], pair("quota.low", "\u{25a0}\u{25a0}\u{25a0}"));
        for bad in ["101", "\"5\"", "-1", "null"] {
            let r = runs("quota", &quota_payload(60, &format!(r#","quota_five_left":{bad}"#))).unwrap();
            assert_eq!(r, today, "{bad}");
        }
    }

    #[test]
    fn quota_level_edges_and_small_shares() {
        let slot = |left: u64| runs("quota", &quota_payload(left, "")).unwrap()[1].0.clone();
        assert_eq!([slot(41), slot(40), slot(15), slot(14)], ["quota.low", "quota.mid", "quota.mid", "quota.high"]);
        let filled = |left: u64| runs("quota", &quota_payload(left, "")).unwrap().iter().map(|r| r.1.matches('▰').count()).sum::<usize>();
        assert_eq!([filled(1), filled(9), filled(10), filled(0), filled(100)], [1, 1, 1, 0, 5]);
        assert_eq!(runs("quota", &quota_payload(0, "")).unwrap()[1], pair("=dim", "▱▱▱▱▱"));
        assert_eq!(runs("quota", &quota_payload(5, "")).unwrap()[1], pair("quota.high", "▰"));
    }

    #[test]
    fn quota_plain_set_uses_squares() {
        let r = runs("quota", &quota_payload(60, r#","icons":"plain""#)).unwrap();
        assert_eq!((r[1].1.as_str(), r[2].1.as_str()), ("■■■", "□□"));
    }

    #[test]
    fn quota_without_a_valid_share_gives_nothing() {
        for bad in
            [r#"{}"#, r#"{"quota":3}"#, r#"{"quota":{}}"#, r#"{"quota":{"left":101}}"#, r#"{"quota":{"left":"5"}}"#, r#"{"quota":{"left":-1}}"#]
        {
            assert_eq!(runs("quota", bad), None, "{bad}");
            assert_eq!(runs("quota.reset", bad), None, "{bad}");
        }
    }

    #[test]
    fn quota_reset_counts_down_in_the_run_time_form() {
        let at = |resets: &str, now: u64| runs("quota.reset", &format!(r#"{{"quota":{{"left":50{resets}}},"now":{now}}}"#));
        assert_eq!(at(r#","resets_at":187200"#, 0), Some(vec![pair("quota.reset", "· resets in 2d04h")]));
        assert_eq!(at(r#","resets_at":3000"#, 0), Some(vec![pair("quota.reset", "· resets in 50m")]));
        assert_eq!(at(r#","resets_at":18420"#, 0), Some(vec![pair("quota.reset", "· resets in 5h07m")]));
        assert_eq!(at(r#","resets_at":1100"#, 1000), Some(vec![pair("quota.reset", "· resets in 1m")]));
        assert_eq!(at(r#","resets_at":1000"#, 1000), None);
        assert_eq!(at(r#","resets_at":900"#, 1000), None);
        assert_eq!(at("", 1000), None);
        assert_eq!(at(r#","resets_at":"5""#, 0), None);
    }

    #[test]
    fn quota_stale_dims_the_codex_gauge_only() {
        let p = |kind: &str| format!(r#"{{"stale":true,"quota":{{"left":60}},"status":{{"main_provider_kind":"{kind}"}}}}"#);
        let styles = |kind: &str| runs("quota", &p(kind)).unwrap().into_iter().map(|r| r.0).collect::<Vec<_>>();
        assert_eq!(styles("codex"), ["=dim", "=dim", "=dim", "=dim"]);
        assert_eq!(styles("claude"), ["=default", "quota.low", "=dim green", "=default"]);
        let reset = |kind: &str| runs("quota.reset", &p(kind).replace(r#""left":60"#, r#""left":60,"resets_at":99"#)).unwrap();
        assert_eq!(reset("codex")[0].0, "=dim");
        assert_eq!(reset("claude")[0].0, "quota.reset");
    }
}
