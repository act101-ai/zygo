//! The pure render of the status line HUD (H§6; status line design SL§6.2): data in, line 1 and, when it has content,
//! line 2 out. It reads no file, no environment and no clock; `RenderEnv::from_env` is the one place that looks at the
//! environment, through a closure.

use std::cell::Cell;
use std::ffi::OsString;

use serde::{Deserialize, Serialize};
use zygo_core::esc;
use zygo_core::module::order::{LINE_2, LINE_2_DROPS};
use zygo_core::module::segment;
use zygo_core::statusline::{Color, Fg as ColorFg, Icons, Settings, Weight};
use zygo_core::tokens::BYTES_PER_TOKEN;
use zygo_proxy::client::{SessionStatus, WindowArg};
use zygo_work::plan::Plan;
use zygo_work::plan_report::{age, old};

use super::data::login_mode;
use super::width::{cells, status_width, truncate, tty_columns};
use super::{pct, short};

// ---- inputs ----

/// The icon set (OP6, H§6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconSet {
    Nerd,
    Plain,
}

/// `Off`: no escape byte and no stripe (`NO_COLOR`). `Ansi16`: the 16-color fallback of AU23. `Ansi256`: `38;5;n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    Off,
    Ansi16,
    Ansi256,
}

/// The result of the last status fetch (AU20); the cache of the hook stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    #[default]
    Ok,
    Offline,
    Suspended,
    Ended,
}

/// Everything one render shows. Each `Option` that is `None` drops only the segment that needs it (H§6.8).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HudData {
    /// The status data, fresh or cached; `None` with no data at all.
    pub status: Option<SessionStatus>,
    /// The status data is older than 90 s (AU20).
    pub stale: bool,
    pub outcome: Outcome,
    /// `ZYGO_WORK` (`source:id`); empty counts as absent, and the status `work` is the fallback (AU11).
    pub work: Option<String>,
    /// The final directory name of a linked worktree; `None` in the main worktree (OP9).
    pub worktree: Option<String>,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    /// The live branch of the git worker (AU11).
    pub branch: Option<String>,
    /// The profile of `view.json`; the status `profile` is the fallback (AU12).
    pub profile: Option<String>,
    /// The stdin `effort`: the optional segment `effort` (SL§6.1).
    pub effort: Option<String>,
    pub trimmed_bytes: Option<u64>,
    /// The workspace phase; only `building`, `draining`, `stopping` and `down` show (AU25).
    pub phase: Option<String>,
    /// The member name of `view.json`, checked at the read (M§6, M§9a).
    pub member_name: Option<String>,
    /// The store's unread count: regular `<ULID>.json` files in `mail/<pane key>/new/` (M§9a).
    pub unread: Option<usize>,
    /// Seconds since the start of session run time design T§2.2 (`now.saturating_sub(start)`); `None` with no start.
    pub run_time: Option<u64>,
    /// The host of `ZYGO_URL`, for the mode `serve <host>` (AU13).
    pub team_host: Option<String>,
    /// The pending zygo release (K§6.5.5): `update.json` `latest` when the caller's compare finds it newer than the
    /// view's `zygo_version` and it is not `skip`; never cached.
    pub update: Option<String>,
    /// The pending release of the session's client (K§6.5.5, D91): only with the view's flag on; never cached.
    pub client_update: Option<ClientUpdate>,
    /// The derived part of the plan (status line design SL§6.6); `None` with no git part, a `common_dir` whose final
    /// name is not `.git`, no plan, or when the budget ends. Line 2 shows it (SL§6.8).
    pub plan: Option<zygo_work::plan::Plan>,
    /// The plan report of the session (SL§6.7), read in `collect`, new on each run; its `program` is the argument
    /// `reported` of the plan selection (rule 1 of SL-D10).
    pub report: Option<zygo_work::plan_report::Report>,
    /// Unix seconds of the run, from the clock of `collect`; the age of the report is `now − at`.
    pub now: u64,
    /// The session directory holds a readable execute run record (lead quick-edit design L§6.12,
    /// `zygo_work::lead_edit::in_run`). Line 2 shows only when it is true (SL§6.2, SL§6.8). `false` with no session
    /// directory.
    pub in_run: bool,
    /// Test seam: the content of line 2 after its head (SL§6.2), from `ZYGO_TEST_LINE2`; escaped at the render. `None`
    /// or empty: no line 2.
    #[cfg(feature = "test-hooks")]
    pub test_line2: Option<String>,
}

/// A pending release of the session's client (client model design K§6.5.4 "Notice", K§6.5.5): its display name,
/// the version that the check found, and the pinned version of its descriptor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientUpdate {
    pub client: String,
    pub latest: String,
    pub pinned: String,
}

/// How to draw: the icon set, the color mode and the assumed width W (H§6.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderEnv {
    pub icons: IconSet,
    pub color: ColorMode,
    pub width: u16,
    /// Test seam: `render` panics when it is set.
    #[cfg(feature = "test-hooks")]
    pub force_panic: bool,
}

impl RenderEnv {
    /// The icon set (`icon_set_with` and the `icons` key of `settings`), the color mode (`color_mode`) and the width
    /// (`status_width` with the terminal probe `tty_columns`), each read through `env`. Under `test-hooks`,
    /// `ZYGO_TEST_RENDER_PANIC=1` sets the forced-panic seam.
    pub fn from_env(env: &dyn Fn(&str) -> Option<OsString>, settings: &Settings) -> RenderEnv {
        RenderEnv {
            icons: icon_set_with(env, settings.icons),
            color: color_mode(env),
            width: status_width(env, &tty_columns),
            #[cfg(feature = "test-hooks")]
            force_panic: var(env, "ZYGO_TEST_RENDER_PANIC").as_deref() == Some("1"),
        }
    }
}

/// A variable that is set and not empty.
fn var(env: &dyn Fn(&str) -> Option<OsString>, key: &str) -> Option<String> {
    env(key).filter(|v| !v.is_empty()).map(|v| v.to_string_lossy().into_owned())
}

/// SL-D7: `ZYGO_NERD_FONT=1` or `0` first, then the key `icons` when it is `nerd` or `plain`, then AU2 (`icon_set`)
/// for `auto` and no key.
pub fn icon_set_with(env: &dyn Fn(&str) -> Option<OsString>, key: Option<Icons>) -> IconSet {
    match (var(env, "ZYGO_NERD_FONT").as_deref(), key) {
        (Some("1"), _) => IconSet::Nerd,
        (Some("0"), _) => IconSet::Plain,
        (_, Some(Icons::Nerd)) => IconSet::Nerd,
        (_, Some(Icons::Plain)) => IconSet::Plain,
        _ => icon_set(env),
    }
}

/// AU2 for this build: `icon_set_on(env, cfg!(windows))`.
pub fn icon_set(env: &dyn Fn(&str) -> Option<OsString>) -> IconSet {
    icon_set_on(env, cfg!(windows))
}

/// AU2. `ZYGO_NERD_FONT=1` forces the Nerd set and `0` the plain set. Any other value, or none: plain when `TERM`
/// is `linux` or `dumb`, or on Windows (`windows`) whatever `WT_SESSION` and `TERM_PROGRAM` hold (the PH8 and PH10
/// fallback, 2026-11-22: no Windows run showed that they reach the hook through Git Bash); else Nerd. `NO_COLOR`
/// has no part in it.
pub fn icon_set_on(env: &dyn Fn(&str) -> Option<OsString>, windows: bool) -> IconSet {
    match var(env, "ZYGO_NERD_FONT").as_deref() {
        Some("1") => return IconSet::Nerd,
        Some("0") => return IconSet::Plain,
        _ => {}
    }
    let console = matches!(var(env, "TERM").as_deref(), Some("linux" | "dumb"));
    if console || windows {
        IconSet::Plain
    } else {
        IconSet::Nerd
    }
}

/// `Off` when `NO_COLOR` is set and not empty (https://no-color.org). Else AU23: 256 colors when `COLORTERM` is
/// `truecolor` or `24bit`, or `TERM` contains `256color`, or `WT_SESSION` is set; else 16 colors.
pub fn color_mode(env: &dyn Fn(&str) -> Option<OsString>) -> ColorMode {
    if var(env, "NO_COLOR").is_some() {
        return ColorMode::Off;
    }
    let rich = matches!(var(env, "COLORTERM").as_deref(), Some("truecolor" | "24bit"))
        || var(env, "TERM").is_some_and(|t| t.contains("256color"))
        || var(env, "WT_SESSION").is_some();
    if rich {
        ColorMode::Ansi256
    } else {
        ColorMode::Ansi16
    }
}

// ---- icons (H§6.5) ----

struct Glyphs {
    logo: &'static str,
    /// Empty in the plain set: four spaces take its place (AU8).
    reflection: &'static str,
    /// The tmux state segment `phase` (H AU25, HUD OP15).
    tmux: &'static str,
    branch: &'static str,
    github: &'static str,
    graph: &'static str,
    bead: &'static str,
    worktree: &'static str,
    model: &'static str,
    profile: &'static str,
    /// The ctx segment (HUD OP15).
    ctx: &'static str,
    filled: &'static str,
    empty: &'static str,
    threshold: &'static str,
    cache: &'static str,
    trimmed: &'static str,
    mail: &'static str,
    /// The run time (T§2.4).
    clock: &'static str,
    /// The running, blocked and ready ids of line 2 (SL§6.8); the same glyphs in both sets (HUD OP15); not in the
    /// `glyphs()` table.
    running: &'static str,
    blocked: &'static str,
    ready: &'static str,
}

const STRIPE: &str = "▌";
const AHEAD: &str = "↑";
const BEHIND: &str = "↓";
const NOTIONAL: &str = "≈";
const TRUNCATION: &str = "…";

const NERD: Glyphs = Glyphs {
    logo: "\u{1d607}\u{1d606}\u{1d5f4}\u{1d5fc}",
    reflection: "z\u{28e}\u{183}o",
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
    threshold: "⇣",
    cache: "\u{f01bc}",
    trimmed: "✂",
    mail: "\u{2709}",
    clock: "\u{f0150}",
    running: "▶",
    blocked: "✖",
    ready: "▷",
};

const PLAIN: Glyphs = Glyphs {
    logo: "zygo",
    reflection: "",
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
    threshold: "▼",
    cache: "↺",
    trimmed: "✂",
    mail: "✉",
    clock: "◷",
    running: "▶",
    blocked: "✖",
    ready: "▷",
};

const fn table(g: &Glyphs) -> [(&'static str, &'static str); 23] {
    [
        ("stripe", STRIPE),
        ("logo", g.logo),
        ("reflection", g.reflection),
        ("tmux", g.tmux),
        ("mail", g.mail),
        ("branch", g.branch),
        ("github", g.github),
        ("work-graph", g.graph),
        ("bead", g.bead),
        ("worktree", g.worktree),
        ("ahead", AHEAD),
        ("behind", BEHIND),
        ("model", g.model),
        ("profile", g.profile),
        ("ctx", g.ctx),
        ("bar-filled", g.filled),
        ("bar-empty", g.empty),
        ("threshold", g.threshold),
        ("notional", NOTIONAL),
        ("cache", g.cache),
        ("trimmed", g.trimmed),
        ("clock", g.clock),
        ("truncation", TRUNCATION),
    ]
}

static NERD_TABLE: [(&str, &str); 23] = table(&NERD);
static PLAIN_TABLE: [(&str, &str); 23] = table(&PLAIN);

/// The (name, glyph) table of a set, in the order of H§6.5, for the `zygo doctor` icon test line (AU2). A use that
/// has no glyph in the plain set has an empty glyph there.
pub fn glyphs(set: IconSet) -> &'static [(&'static str, &'static str)] {
    match set {
        IconSet::Nerd => &NERD_TABLE,
        IconSet::Plain => &PLAIN_TABLE,
    }
}

// ---- spend (AU15, H§6.6) ----

/// The spend text of the HUD and of `zygo status`. `None` without `spend_usd` (an old server). Forms:
/// `requests_total = 0` → `$0.00`; `requests_priced = 0` → `$?`; `requests_priced < requests_total` → `$X+`; else
/// `$X`. A notional spend has `≈` in front. A sum that is negative or not a number counts as not priced (`$?`).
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

// ---- run time (T§2.3) ----

/// The run-time form of the HUD and of `zygo status` (session run time design T§2.3), `secs` = now − start (the
/// caller gives 0 when start > now): `<m>m` below 1 hour, `<h>h<mm>m` below 1 day, else `<D>d<hh>h`. Floor at each
/// unit; the second unit has two digits; no cap.
pub fn run_time_text(secs: u64) -> String {
    match secs {
        0..3600 => format!("{}m", secs / 60),
        3600..86400 => format!("{}h{:02}m", secs / 3600, secs % 3600 / 60),
        _ => format!("{}d{:02}h", secs / 86400, secs % 86400 / 3600),
    }
}

/// Whole cents first (half up), then the form: `<$0.01`, two decimals below $100.00, whole dollars (half up) from
/// there, `>$99999` above $99999 (AU32).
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

// ---- styles and emission (H§6.4) ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Intensity {
    Normal,
    Bold,
    Dim,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fg {
    Default,
    /// A 16-color code: `31`-`37`, `97`.
    Basic(u8),
    /// `38;5;n`.
    Indexed(u8),
}

/// H§6.4 step 1: a style is a pair (intensity, foreground).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sgr {
    intensity: Intensity,
    fg: Fg,
}

const EMPTY: Sgr = Sgr { intensity: Intensity::Normal, fg: Fg::Default };
const DIM: Sgr = Sgr { intensity: Intensity::Dim, fg: Fg::Default };

const fn fg(code: u8) -> Sgr {
    Sgr { intensity: Intensity::Normal, fg: Fg::Basic(code) }
}

const fn bold(code: u8) -> Sgr {
    Sgr { intensity: Intensity::Bold, fg: Fg::Basic(code) }
}

/// SL§6.4: the style of a color value (a color number above 7 is taken modulo 8, so no code overflows). A base color is `30`-`37`, a `bright-` color `90`-`97`; an index is `38;5;n`
/// in 256-color mode, else its `/<name>` color, else the default foreground. With `NO_COLOR` the emitter prints no
/// escape.
fn sgr_of(c: Color, mode: ColorMode) -> Sgr {
    let intensity = match c.weight {
        Weight::Normal => Intensity::Normal,
        Weight::Bold => Intensity::Bold,
        Weight::Dim => Intensity::Dim,
    };
    let fg = match c.fg {
        ColorFg::Default => Fg::Default,
        ColorFg::Base(k) => Fg::Basic(30 + (k & 7)),
        ColorFg::Bright(k) => Fg::Basic(90 + (k & 7)),
        ColorFg::Index { n, .. } if mode == ColorMode::Ansi256 => Fg::Indexed(n),
        ColorFg::Index { fallback: Some(k), .. } => Fg::Basic(30 + (k & 7)),
        ColorFg::Index { fallback: None, .. } => Fg::Default,
    };
    Sgr { intensity, fg }
}

impl Sgr {
    /// The codes of the parts that differ from `from`, intensity first.
    fn codes(self, from: Sgr) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.intensity != from.intensity {
            match self.intensity {
                Intensity::Bold => parts.push("1".into()),
                Intensity::Dim => parts.push("2".into()),
                Intensity::Normal => {}
            }
        }
        if self.fg != from.fg {
            match self.fg {
                Fg::Basic(n) => parts.push(n.to_string()),
                Fg::Indexed(n) => parts.push(format!("38;5;{n}")),
                Fg::Default => {}
            }
        }
        parts.join(";")
    }
}

/// H§6.4 step 2: a run of text in one style. A gap is spaces with no style of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Run {
    sgr: Sgr,
    text: String,
    gap: bool,
    /// The run shows the branch name of line 1: the screen cells (`screen_cells`) in the run before the name. Line 2
    /// starts its graph name in that column (SL§6.8, change of 2026-12-04).
    branch: Option<usize>,
}

fn run(sgr: Sgr, text: impl Into<String>) -> Run {
    Run { sgr, text: text.into(), gap: false, branch: None }
}

fn gap(n: usize) -> Run {
    Run { sgr: EMPTY, text: " ".repeat(n), gap: true, branch: None }
}

/// The cells that a row takes on the screen, for the column of a run: as `cells`, but a private-use (Nerd) glyph is
/// 1 cell, as Claude Code lays it out (H§12 PH6, verified 2026-11-22). `cells` counts it as 2 so that a fitted row is
/// never wider than computed (H§6.7); a column computed with it would be one cell to the right for each glyph.
fn screen_cells(s: &str) -> usize {
    let private = |c: &char| matches!(*c as u32, 0xE000..=0xF8FF | 0xF_0000..=0xF_FFFD | 0x10_0000..=0x10_FFFD);
    cells(s) - s.chars().filter(private).count()
}

/// The screen column of the branch name in `runs`, when a run shows it.
fn branch_column(runs: &[Run]) -> Option<usize> {
    let mut column = 0;
    for r in runs {
        if let Some(offset) = r.branch {
            return Some(column + offset);
        }
        column += screen_cells(&r.text);
    }
    None
}

/// H§6.4 step 6: the escapes from the current style `c` to the next style `n`.
fn transition(c: Sgr, n: Sgr, out: &mut String) {
    if n == c {
        return;
    }
    let intensity_stays_on = c.intensity == Intensity::Normal || c.intensity == n.intensity;
    let fg_stays_on = c.fg == Fg::Default || n.fg != Fg::Default;
    if intensity_stays_on && fg_stays_on {
        out.push_str(&format!("\x1b[{}m", n.codes(c)));
    } else {
        out.push_str("\x1b[0m");
        if n != EMPTY {
            out.push_str(&format!("\x1b[{}m", n.codes(EMPTY)));
        }
    }
}

/// H§6.4 steps 3, 4, 6, 7 and 8: one row of runs as bytes. With `color` false: the text alone.
fn emit(mut runs: Vec<Run>, color: bool) -> String {
    if !color {
        return runs.iter().map(|r| r.text.as_str()).collect();
    }
    // Step 3: a gap between two runs of one style takes that style.
    let own: Vec<Option<Sgr>> = runs.iter().map(|r| (!r.gap).then_some(r.sgr)).collect();
    for (i, r) in runs.iter_mut().enumerate() {
        if r.gap {
            let before = own[..i].iter().rev().flatten().next();
            let after = own[i + 1..].iter().flatten().next();
            r.sgr = match (before, after) {
                (Some(a), Some(b)) if a == b => *a,
                _ => EMPTY,
            };
        }
    }
    // Steps 4 and 6: runs of one style need no escape between them.
    let (mut out, mut current) = (String::new(), EMPTY);
    for r in runs.iter().filter(|r| !r.text.is_empty()) {
        transition(current, r.sgr, &mut out);
        current = r.sgr;
        out.push_str(&r.text);
    }
    // Step 7.
    if current != EMPTY {
        out.push_str("\x1b[0m");
    }
    out
}

// ---- segments (H§6.2) ----

/// The render function of a segment row: the runs of the segment, given the ids removed so far (`drops`).
type Render = fn(&Hud<'_>, &[&str]) -> Option<Vec<Run>>;

/// One row of the behavior table of the declared segments (SL§6.1, SL§10): the declared name and its render.
pub struct SegRow {
    /// The id of the declared segment (`zygo_core::module::segment`).
    pub name: &'static str,
    render: Render,
}

/// The behavior table of the segments: one row for each declared segment, in the order of
/// `zygo_core::module::segments()` (SL§6.1). The coupled rules belong to the rows (SL§6.1 rule 6): `name` is hidden
/// while `worktree` shows the same name; `bar` and `percent` go with `ctx`; `plan.age` goes with `plan.report`. Each
/// segment has one text form (rule 5).
pub const SEGMENTS: &[SegRow] = &[
    SegRow { name: "trimmed", render: |h, _| h.trimmed() },
    SegRow { name: "name", render: |h, drops| h.member_name(h.holds("worktree") && !drops.contains(&"worktree")) },
    SegRow { name: "mail", render: |h, _| h.mail() },
    SegRow { name: "phase", render: |h, _| h.phase() },
    SegRow { name: "work", render: |h, _| h.work() },
    SegRow { name: "worktree", render: |h, _| h.worktree() },
    SegRow { name: "model", render: |h, _| h.model() },
    SegRow { name: "profile", render: |h, _| h.profile() },
    SegRow { name: "ctx", render: |h, _| h.ctx() },
    SegRow { name: "bar", render: |h, drops| if drops.contains(&"ctx") { None } else { h.bar(BAR_CELLS) } },
    SegRow { name: "threshold", render: |h, _| h.threshold() },
    SegRow { name: "tokens", render: |h, _| h.tokens() },
    SegRow { name: "spend", render: |h, _| h.spend() },
    SegRow { name: "cache", render: |h, _| h.cache() },
    SegRow { name: "runtime", render: |h, _| h.run_time() },
    // `stale` and `marker` share one `marker()`; at most one of the two has content (SL§6.1 rule 1).
    SegRow { name: "stale", render: |h, _| h.marker().filter(|(_, stale)| *stale).map(|(r, _)| vec![r]) },
    SegRow { name: "marker", render: |h, _| h.marker().filter(|(_, stale)| !*stale).map(|(r, _)| vec![r]) },
    SegRow { name: "update", render: |h, _| h.update() },
    SegRow { name: "git", render: |h, _| h.git() },
    SegRow { name: "effort", render: |h, _| h.effort() },
    SegRow { name: "mode", render: |h, _| h.mode() },
    SegRow { name: "percent", render: |h, drops| if drops.contains(&"ctx") { None } else { h.percent() } },
    // Line 2 (SL§6.8): of the module `plan`, after `statusline` in `Module::ALL`, so last in the order of `segments()`.
    SegRow { name: "plan.program", render: |h, _| h.plan_program() },
    SegRow { name: "plan.bar", render: |h, _| h.plan_bar() },
    SegRow { name: "plan.count", render: |h, _| h.plan_count() },
    SegRow { name: "plan.running", render: |h, _| h.plan_ids(h.g.running, |p| &p.running, "plan.running") },
    SegRow { name: "plan.blocked", render: |h, _| h.plan_ids(h.g.blocked, |p| &p.blocked, "plan.blocked") },
    SegRow { name: "plan.round", render: |h, _| h.plan_round() },
    SegRow { name: "plan.ready", render: |h, _| h.plan_ids(h.g.ready, |p| &p.ready, "plan.ready") },
    SegRow { name: "plan.report", render: |h, _| h.plan_report() },
    SegRow { name: "plan.age", render: |h, drops| if drops.contains(&"plan.report") { None } else { h.plan_age() } },
];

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
const MEMBER_CELLS: usize = 32;

/// Line 2 (SL§6.8): the cells of the plan bar, the most cells of the program, the ids shown of each list, the floor
/// of the sentence cut while segments go, and the fewest cells of a sentence that stays.
const PLAN_BAR_CELLS: u64 = 5;
const PROGRAM_CELLS: usize = 24;
const IDS_SHOWN: usize = 3;
const SENTENCE_FLOOR: usize = 20;
const SENTENCE_MIN: usize = 8;

/// Text from outside zygo: escaped (H-C6), then cut (AU19).
fn name(text: &str, max: usize) -> String {
    truncate(&esc(text), max)
}

/// `esc(raw)` cut to `max` cells as `truncate` cuts, with each escape (`\n`, `\u{2028}`, …) as one unit: a cut that
/// would end inside an escape backs off to its start, and the `…` follows the text before it (SL-14 review round 1
/// L1). Only the line 2 sentence uses it; `name()` of line 1 keeps `truncate`.
fn escaped_cut(raw: &str, max: usize) -> String {
    let escaped = esc(raw);
    if cells(&escaped) <= max {
        return escaped;
    }
    let (mut out, mut used) = (String::new(), 0);
    for c in raw.chars() {
        let unit = esc(c.encode_utf8(&mut [0; 4]));
        let w = cells(&unit);
        if used + w + 1 > max {
            break;
        }
        out.push_str(&unit);
        used += w;
    }
    out.push_str(TRUNCATION);
    out
}

/// An icon and the space after it are in the run of their text (H§6.4 step 2); a set with no icon has the text alone.
fn iconed(icon: &str, text: &str) -> String {
    if icon.is_empty() {
        text.to_string()
    } else {
        format!("{icon} {text}")
    }
}

fn present(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|s| !s.is_empty())
}

/// AU10: the display name, `id` without one leading `claude-`.
pub(crate) fn display_model(id: &str) -> &str {
    id.strip_prefix("claude-").unwrap_or(id)
}

struct Hud<'a> {
    d: &'a HudData,
    env: &'a RenderEnv,
    g: &'static Glyphs,
    /// The status data that the proxy-derived segments use: none with the outcome `ended` (AU20).
    status: Option<&'a SessionStatus>,
    /// Stale: every run of a proxy-derived segment is dim, default foreground (AU20).
    dim: bool,
    /// The layout of line 1 (SL§6.3).
    layout: &'a [&'a [&'a str]],
    /// The settings that give the color of each slot (SL§6.4).
    settings: &'a Settings,
    /// The cells of the line 2 sentence, set by the line 2 fitter (SL§6.8); `None`: no cut.
    cut: Cell<Option<usize>>,
    /// The screen column of the branch name on the fitted line 1; `None` when line 1 shows no branch. Line 2 starts
    /// its graph name there (SL§6.8, change of 2026-12-04).
    align: Cell<Option<usize>>,
}

impl<'a> Hud<'a> {
    fn new(d: &'a HudData, env: &'a RenderEnv, layout: &'a [&'a [&'a str]], settings: &'a Settings) -> Hud<'a> {
        let status = if d.outcome == Outcome::Ended { None } else { d.status.as_ref() };
        let g = match env.icons {
            IconSet::Nerd => &NERD,
            IconSet::Plain => &PLAIN,
        };
        Hud { d, env, g, status, dim: d.stale && status.is_some(), layout, settings, cut: Cell::new(None), align: Cell::new(None) }
    }

    /// True when the layout of line 1 holds the segment `id`.
    fn holds(&self, id: &str) -> bool {
        self.layout.iter().any(|g| g.contains(&id))
    }

    /// The style of the slot `name` (SL§6.4): the set value, else the default of the slot.
    fn slot(&self, name: &str) -> Sgr {
        sgr_of(self.settings.color(name), self.env.color)
    }

    /// The style of a run of a proxy-derived segment: `2` alone when the data is stale, whatever the slot (SL§6.1
    /// rule 8).
    fn proxy(&self, sgr: Sgr) -> Sgr {
        if self.dim {
            DIM
        } else {
            sgr
        }
    }

    /// H AU25, HUD OP15: the tmux icon and the state of the tmux session; no label.
    fn phase(&self) -> Option<Vec<Run>> {
        let phase = self.d.phase.as_deref()?;
        let slot = match phase {
            "building" => "phase.building",
            "draining" => "phase.draining",
            "stopping" => "phase.stopping",
            "down" => "phase.down",
            _ => return None,
        };
        Some(vec![run(self.slot(slot), format!("{} {phase}", self.g.tmux))])
    }

    /// M§9a: the slot `name` (bold, default foreground); hidden while the worktree segment shows the same name (M§13 #11).
    fn member_name(&self, worktree_shown: bool) -> Option<Vec<Run>> {
        let n = present(&self.d.member_name)?;
        if worktree_shown && present(&self.d.worktree) == Some(n) {
            return None;
        }
        Some(vec![run(self.slot("name"), name(n, MEMBER_CELLS))])
    }

    /// M§9a, M§13 #10: the slot `mail` (yellow); nothing at zero; `99+` above 99.
    fn mail(&self) -> Option<Vec<Run>> {
        let n = self.d.unread.filter(|&n| n >= 1)?;
        let count = if n > 99 { "99+".to_string() } else { n.to_string() };
        Some(vec![run(self.slot("mail"), iconed(self.g.mail, &count))])
    }

    /// OP3, AU11 and the marker table of H§6.2.
    fn work(&self) -> Option<Vec<Run>> {
        let live = present(&self.d.branch);
        let value = present(&self.d.work).or_else(|| self.status.and_then(|s| present(&s.work)));
        let Some(value) = value else {
            return live.map(|b| vec![self.branch_run(self.slot("work.branch"), b)]);
        };
        let (icon, text) = match value.split_once(':') {
            Some(("branch", id)) if live.is_some() || !id.is_empty() => return Some(vec![self.branch_run(self.slot("work"), live.unwrap_or(id))]),
            Some(("github", id)) if id.contains('#') => (self.g.github, &id[id.rfind('#').unwrap_or(0)..]),
            Some(("work-graph", id)) if !id.is_empty() => (self.g.graph, id),
            Some(("beads", id)) if !id.is_empty() => (self.g.bead, id),
            _ => ("", value),
        };
        Some(vec![run(self.slot("work"), iconed(icon, &name(text, WORK_CELLS)))])
    }

    /// The branch icon and the branch name, marked with the column of the name in the run (`Run::branch`).
    fn branch_run(&self, sgr: Sgr, branch: &str) -> Run {
        let prefix = if self.g.branch.is_empty() { 0 } else { screen_cells(self.g.branch) + 1 };
        Run { branch: Some(prefix), ..run(sgr, iconed(self.g.branch, &name(branch, WORK_CELLS))) }
    }

    fn worktree(&self) -> Option<Vec<Run>> {
        let tree = present(&self.d.worktree)?;
        // H§6.4 step 9: the default `172/yellow` of the slot.
        Some(vec![run(self.slot("worktree"), format!("{} {}", self.g.worktree, name(tree, WORKTREE_CELLS)))])
    }

    fn git(&self) -> Option<Vec<Run>> {
        let mark = |n: Option<u32>, arrow: &str| n.filter(|n| *n > 0).map(|n| format!("{arrow}{n}"));
        let marks: Vec<String> = [mark(self.d.ahead, AHEAD), mark(self.d.behind, BEHIND)].into_iter().flatten().collect();
        (!marks.is_empty()).then(|| vec![run(self.slot("git"), marks.join(" "))])
    }

    /// AU10: the served model without a leading `claude-`; never the effort (SL§6.1 rule 3).
    fn model(&self) -> Option<Vec<Run>> {
        let id = present(&self.status?.model)?;
        let short_id = Some(display_model(id)).filter(|s| !s.is_empty())?;
        Some(vec![run(self.proxy(self.slot("model")), iconed(self.g.model, &name(short_id, MODEL_CELLS)))])
    }

    /// SL§6.1 rule 3: the stdin effort level, escaped and cut to 8 cells, the slot `effort` (magenta). A local segment: its data is the
    /// stdin of this run, so `stale` does not dim it.
    fn effort(&self) -> Option<Vec<Run>> {
        Some(vec![run(self.slot("effort"), name(present(&self.d.effort)?, EFFORT_CELLS))])
    }

    /// AU12: `view.json` (local), else the status (proxy-derived).
    fn profile(&self) -> Option<Vec<Run>> {
        let (profile, sgr) = match present(&self.d.profile) {
            Some(p) => (p, self.slot("profile")),
            None => (present(&self.status?.profile)?, self.proxy(self.slot("profile"))),
        };
        Some(vec![run(sgr, iconed(self.g.profile, &name(profile, PROFILE_CELLS)))])
    }

    /// AU13 with A§5.8 (A-D30): which login pays. First match wins: the main role's provider by name when its kind
    /// is a subscription kind (slot `mode`); `serve <host>` for a team session (slot `mode.serve`); else `local`. No
    /// segment when the status lacks `mode` or `team_session`, or in login mode without the provider fields (a proxy
    /// older than them, whose login cannot be named).
    fn mode(&self) -> Option<Vec<Run>> {
        let s = self.status?;
        let (_, team) = (s.mode?, s.team_session?);
        if login_mode(s) && s.main_provider_kind.is_none() {
            return None;
        }
        let paid_by = s.main_provider_kind.filter(|k| k.is_subscription()).and(present(&s.main_provider));
        Some(vec![if let Some(p) = paid_by {
            run(self.proxy(self.slot("mode")), name(p, PROVIDER_CELLS))
        } else if team {
            let host = present(&self.d.team_host).map(|h| format!(" {}", name(h, HOST_CELLS))).unwrap_or_default();
            run(self.proxy(self.slot("mode.serve")), format!("serve{host}"))
        } else {
            run(self.proxy(self.slot("mode")), "local")
        }])
    }

    /// OP2, AU7, HUD OP15: `<ctx icon> used/window`; an unknown number is `-`.
    fn ctx(&self) -> Option<Vec<Run>> {
        let s = self.status?;
        let number = |n: Option<u64>| n.map_or_else(|| "-".to_string(), short);
        Some(vec![
            run(self.proxy(self.slot("ctx")), format!("{} {}/", self.g.ctx, number(s.used_context))),
            run(self.proxy(self.slot("ctx.window")), number(s.context_window)),
        ])
    }

    /// AU7, AU17: (used, D), where D is `effective_window` when it is below the model window, else the model
    /// window. `None` when `used` or the model window is unknown.
    fn pressure(&self) -> Option<(u128, u128)> {
        let s = self.status?;
        let (used, window) = (s.used_context?, s.context_window.filter(|w| *w > 0)?);
        let d = s.effective_window.filter(|e| *e > 0 && *e < window).unwrap_or(window);
        Some((u128::from(used), u128::from(d)))
    }

    /// AU18 and the bar colors of H§6.4: the filled cells take the slot of the level (`bar.low`, `bar.mid`,
    /// `bar.high`); the empty cells are fixed (SL§6.4).
    fn bar(&self, cells: u128) -> Option<Vec<Run>> {
        let (used, d) = self.pressure()?;
        // round_half_up(used ÷ D × cells), at least 1 when used > 0, at most `cells`.
        let filled = ((2 * used * cells + d) / (2 * d)).max(u128::from(used > 0)).min(cells);
        let (color, slot) = if used * 100 < d * 60 {
            (32, "bar.low")
        } else if used * 100 < d * 85 {
            (33, "bar.mid")
        } else {
            (31, "bar.high")
        };
        let mut runs = Vec::new();
        if filled > 0 {
            runs.push(run(self.proxy(self.slot(slot)), self.g.filled.repeat(filled as usize)));
        }
        if filled < cells {
            // Step 5: dim with the level color (fixed, SL§6.4).
            let rest = if filled > 0 { Sgr { intensity: Intensity::Dim, fg: Fg::Basic(color) } } else { DIM };
            runs.push(run(self.proxy(rest), self.g.empty.repeat((cells - filled) as usize)));
        }
        Some(runs)
    }

    fn percent(&self) -> Option<Vec<Run>> {
        let (used, d) = self.pressure()?;
        Some(vec![run(self.proxy(self.slot("percent")), format!("{}%", (200 * used + d) / (2 * d)))])
    }

    /// AU28: `⇣off` for the override `off`; `⇣<n>` for a threshold below a known model window.
    fn threshold(&self) -> Option<Vec<Run>> {
        let s = self.status?;
        let text = if s.compact == Some(WindowArg::Off) {
            "off".to_string()
        } else {
            let (threshold, window) = (s.threshold?, s.context_window?);
            (threshold < window).then(|| short(threshold))?
        };
        Some(vec![run(self.proxy(self.slot("threshold")), format!("{}{text}", self.g.threshold))])
    }

    fn tokens(&self) -> Option<Vec<Run>> {
        let s = self.status?;
        let (tin, tout) = (short(s.tokens_in?), short(s.tokens_out?));
        Some(vec![run(self.proxy(self.slot("tokens")), format!("{AHEAD}{tin} {BEHIND}{tout}"))])
    }

    /// AU15: the `≈` is one run of the slot `spend.notional` (dim); the rest of the form is the slot `spend` (green).
    fn spend(&self) -> Option<Vec<Run>> {
        let s = self.status?;
        let text = spend_text(s.spend_usd, s.spend_notional, s.requests_total, s.requests_priced)?;
        Some(match text.strip_prefix(NOTIONAL) {
            Some(rest) => vec![run(self.proxy(self.slot("spend.notional")), NOTIONAL), run(self.proxy(self.slot("spend")), rest)],
            None => vec![run(self.proxy(self.slot("spend")), text)],
        })
    }

    fn cache(&self) -> Option<Vec<Run>> {
        let share = self.status?.cache_read_share.filter(|s| s.is_finite())?;
        let slot = if share < 0.5 { "cache.low" } else { "cache" };
        Some(vec![run(self.proxy(self.slot(slot)), format!("{} {}", self.g.cache, pct(Some(share))))])
    }

    /// OP1: estimated tokens = ceil(bytes ÷ `BYTES_PER_TOKEN`). A local segment.
    fn trimmed(&self) -> Option<Vec<Run>> {
        let tokens = short(self.d.trimmed_bytes?.div_ceil(BYTES_PER_TOKEN));
        Some(vec![run(self.slot("trimmed"), format!("{} {tokens}", self.g.trimmed))])
    }

    /// T§2.4: `󰅐 <form>` / `◷ <form>`, dim. A local segment (H AU20): `stale` does
    /// not dim it and `ended` does not drop it.
    fn run_time(&self) -> Option<Vec<Run>> {
        Some(vec![run(self.slot("runtime"), iconed(self.g.clock, &run_time_text(self.d.run_time?)))])
    }

    /// K§6.5.5 (one text form, SL§6.1 rule 5): `update <new>` for a zygo update; else, with a client update,
    /// `<client> <new> available (zygo graded <pinned>)`; a zygo update wins (K§11 item 49). Yellow, the same text in
    /// both icon sets, each value escaped (H-C6) and not cut: a wide segment is the first one removed for width. A local
    /// segment: `stale` does not dim it and `ended` does not drop it.
    fn update(&self) -> Option<Vec<Run>> {
        let text = match (present(&self.d.update), &self.d.client_update) {
            (Some(new), _) => format!("update {}", esc(new)),
            (None, Some(c)) => format!("{} {} available (zygo graded {})", esc(&c.client), esc(&c.latest), esc(&c.pinned)),
            (None, None) => return None,
        };
        Some(vec![run(self.slot("update"), text)])
    }

    // ---- line 2 (SL§6.8): local segments, so each run takes its slot color and stale data does not dim it ----

    /// `◆ <program>`: the program escaped, then cut to 24 cells (SL§6.7 "Read").
    fn plan_program(&self) -> Option<Vec<Run>> {
        let p = self.d.plan.as_ref()?;
        Some(vec![run(self.slot("plan.program"), iconed(self.g.graph, &name(&p.program, PROGRAM_CELLS)))])
    }

    /// The plan with at least one row (SL§6.8: a total of 0 gives no bar and no count).
    fn counted(&self) -> Option<&Plan> {
        self.d.plan.as_ref().filter(|p| p.total >= 1)
    }

    /// floor(5 × done ÷ total) filled cells in the slot `plan.bar`; the empty cells have the fixed style `2` (SL§6.4).
    fn plan_bar(&self) -> Option<Vec<Run>> {
        let p = self.counted()?;
        let filled = (PLAN_BAR_CELLS * u64::from(p.done) / u64::from(p.total)).min(PLAN_BAR_CELLS) as usize;
        let cells = PLAN_BAR_CELLS as usize;
        let mut runs = Vec::new();
        if filled > 0 {
            runs.push(run(self.slot("plan.bar"), self.g.filled.repeat(filled)));
        }
        if filled < cells {
            runs.push(run(DIM, self.g.empty.repeat(cells - filled)));
        }
        Some(runs)
    }

    /// `<done>/<total>`.
    fn plan_count(&self) -> Option<Vec<Run>> {
        let p = self.counted()?;
        Some(vec![run(self.slot("plan.count"), format!("{}/{}", p.done, p.total))])
    }

    /// The icon, the first 3 ids of `list`, each escaped, then `+<n>` for the rest; nothing for an empty list.
    fn plan_ids(&self, icon: &str, list: fn(&Plan) -> &Vec<String>, slot: &str) -> Option<Vec<Run>> {
        let ids = list(self.d.plan.as_ref()?);
        if ids.is_empty() {
            return None;
        }
        let mut text = ids.iter().take(IDS_SHOWN).map(|id| esc(id)).collect::<Vec<_>>().join(" ");
        if ids.len() > IDS_SHOWN {
            text.push_str(&format!(" +{}", ids.len() - IDS_SHOWN));
        }
        Some(vec![run(self.slot(slot), iconed(icon, &text))])
    }

    /// `r<n>`, the round of the report.
    fn plan_round(&self) -> Option<Vec<Run>> {
        let round = self.d.report.as_ref()?.round?;
        Some(vec![run(self.slot("plan.round"), format!("r{round}"))])
    }

    /// The sentence of the report: escaped, then cut to the cells that the fitter set, never inside an escape.
    fn plan_report(&self) -> Option<Vec<Run>> {
        let raw = &self.d.report.as_ref()?.text;
        let text = match self.cut.get() {
            Some(max) => escaped_cut(raw, max),
            None => esc(raw),
        };
        Some(vec![run(self.slot("plan.report"), text)])
    }

    /// The age of the report from `now` (SL§6.7 "Age"); above 30 minutes the slot `plan.age.old`.
    fn plan_age(&self) -> Option<Vec<Run>> {
        let r = self.d.report.as_ref()?;
        let slot = if old(r.at, self.d.now) { "plan.age.old" } else { "plan.age" };
        Some(vec![run(self.slot(slot), age(r.at, self.d.now))])
    }

    /// AU20: the marker and whether it is `stale`, the one marker that width can remove.
    fn marker(&self) -> Option<(Run, bool)> {
        match self.d.outcome {
            Outcome::Ended => Some((run(self.slot("marker.ended"), "ended"), false)),
            Outcome::Suspended => Some((run(self.slot("marker.suspended"), "suspended"), false)),
            _ if self.status.is_none() => Some((run(self.slot("marker.offline"), "offline"), false)),
            _ if self.d.stale => Some((run(self.slot("stale"), "stale"), true)),
            _ => None,
        }
    }

    /// The runs of the segment `id`; `None` when it has no data, or when it is in `drops` and its declaration is not
    /// pinned (H§6.7; SL§6.1).
    fn seg(&self, id: &str, drops: &[&str]) -> Option<Vec<Run>> {
        let row = SEGMENTS.iter().find(|r| r.name == id)?;
        if drops.contains(&id) && !segment(id).is_some_and(|d| d.pinned) {
            return None;
        }
        (row.render)(self, drops)
    }

    /// AU8, SL-D3: the stripe and one space (not with `NO_COLOR`), then the logo, or on line 2 its reflection or four
    /// spaces.
    fn head(&self, second_row: bool) -> Vec<Run> {
        let mut runs = Vec::new();
        if self.env.color != ColorMode::Off {
            runs.extend([run(fg(31), STRIPE), run(fg(33), STRIPE), run(fg(36), STRIPE), gap(1)]);
        }
        runs.push(match (second_row, self.g.reflection.is_empty()) {
            (false, _) => run(bold(97), self.g.logo),
            (true, false) => run(Sgr { intensity: Intensity::Dim, fg: Fg::Basic(37) }, self.g.reflection),
            (true, true) => gap(4),
        });
        runs
    }

    /// SL§6.2: line 2, or `None` when it has no content. Under `test-hooks` a `ZYGO_TEST_LINE2` text takes the place
    /// of the plan content: the head, one space, then the text, escaped (H-C6) and not fitted to W. Else the plan
    /// line of SL§6.8 when there is a plan or a report.
    fn line_2(&self) -> Option<String> {
        #[cfg(feature = "test-hooks")]
        if let Some(text) = present(&self.d.test_line2) {
            let mut runs = self.head(true);
            runs.extend([gap(1), run(EMPTY, esc(text))]);
            return Some(emit(runs, self.env.color != ColorMode::Off));
        }
        (self.d.plan.is_some() || self.d.report.is_some()).then(|| self.line_2_plan())
    }

    /// SL§6.8 "Width": the line 2 row fitted to W. `left(D)` is W less the row with the drops D and no sentence text
    /// (D80 t). For D = the first k whole drops of `LINE_2_DROPS` (ranks 1 to 5), k = 0 to 5: the sentence is cut
    /// to max(left, min(20, its cells)), and the first row that fits is printed. Then, below 8 cells left, `plan.report`
    /// and `plan.age` go; else the sentence is cut to what is left. A row that still does not fit is printed as it is.
    ///
    /// When line 1 shows the branch name (`align`), the graph name starts in its column (change of 2026-12-04): the
    /// rows above hold that padding. When even the last of them does not fit W, line 2 is fitted again without it.
    fn line_2_plan(&self) -> String {
        let width = |runs: &[Run]| runs.iter().map(|r| cells(&r.text)).sum::<usize>();
        let mut row = self.line_2_fit();
        if self.align.get().is_some() && width(&row) > usize::from(self.env.width) {
            self.align.set(None);
            row = self.line_2_fit();
        }
        emit(row, self.env.color != ColorMode::Off)
    }

    /// The fitting of `line_2_plan`, with the padding of `align` in each row.
    fn line_2_fit(&self) -> Vec<Run> {
        let w = usize::from(self.env.width);
        let width = |runs: &[Run]| runs.iter().map(|r| cells(&r.text)).sum::<usize>();
        let build = |drops: &[&str], cut: Option<usize>| {
            self.cut.set(cut);
            self.aligned(self.row(true, LINE_2, [1, 1], 2, drops))
        };
        let sentence = self.d.report.as_ref().map_or(0, |r| cells(&esc(&r.text)));
        let left = |drops: &[&str]| w as isize - (width(&build(drops, None)) - sentence) as isize;
        let whole = &LINE_2_DROPS[..LINE_2_DROPS.iter().position(|id| *id == "plan.report").unwrap_or(LINE_2_DROPS.len())];
        for k in 0..=whole.len() {
            let cut = left(&whole[..k]).max(sentence.min(SENTENCE_FLOOR) as isize) as usize;
            let row = build(&whole[..k], Some(cut));
            if width(&row) <= w {
                return row;
            }
        }
        let rest = left(whole);
        if rest < SENTENCE_MIN as isize {
            build(LINE_2_DROPS, None)
        } else {
            build(whole, Some(rest as usize))
        }
    }

    /// The line 2 row `runs` with the graph name in the column `align`: the spaces between the head and the graph
    /// glyph change. With the reflection one space stays; the four spaces of the plain head can go. No change with
    /// no `align` or no `plan.program`.
    fn aligned(&self, mut runs: Vec<Run>) -> Vec<Run> {
        let Some(target) = self.align.get() else { return runs };
        if self.d.plan.is_none() {
            return runs;
        }
        // The head, then the lead gap and `plan.program`, the first segment of `LINE_2` and pinned.
        let lead = self.head(true).len();
        let before: usize = runs[..lead].iter().map(|r| screen_cells(&r.text)).sum();
        let program = before + 1 + screen_cells(self.g.graph) + 1;
        let shift = target as isize - program as isize;
        if shift >= 0 {
            runs[lead] = gap(1 + shift as usize);
        } else if self.g.reflection.is_empty() {
            // The plain head ends in a gap of 4: the 5 spaces before the glyph can go down to none.
            let spaces = (4 + 1 + shift).max(0) as usize;
            runs[lead - 1] = gap(0);
            runs[lead] = gap(spaces);
        }
        runs
    }

    /// One row: the head, then each group that has a segment. `lead` is the gap after the head when the first
    /// group shown is `groups[0]`, and when it is a later group; `between` is the gap between groups.
    fn row(&self, second_row: bool, groups: &[&[&str]], lead: [usize; 2], between: usize, drops: &[&str]) -> Vec<Run> {
        let mut runs = self.head(second_row);
        let mut first = true;
        for (i, group) in groups.iter().enumerate() {
            let segs: Vec<Vec<Run>> = group.iter().filter_map(|s| self.seg(*s, drops)).collect();
            for (j, seg) in segs.into_iter().enumerate() {
                runs.push(gap(match (j, first) {
                    (0, true) => lead[usize::from(i > 0)],
                    (0, false) => between,
                    _ => 1,
                }));
                first = false;
                runs.extend(seg);
            }
        }
        runs
    }

    /// H§6.7: removes whole segments in the order of `drops` until the row fits W; a row that still does not fit
    /// is printed as it is.
    fn fit(&self, drops: &[&str], build: impl Fn(&[&str]) -> Vec<Run>) -> String {
        emit(self.fit_runs(drops, build), self.env.color != ColorMode::Off)
    }

    /// The runs of `fit`, before the emission.
    fn fit_runs(&self, drops: &[&str], build: impl Fn(&[&str]) -> Vec<Run>) -> Vec<Run> {
        let width = |runs: &[Run]| runs.iter().map(|r| cells(&r.text)).sum::<usize>();
        let mut row = build(&[]);
        for n in 1..=drops.len() {
            if width(&row) <= usize::from(self.env.width) {
                break;
            }
            row = build(&drops[..n]);
        }
        row
    }
}

/// The HUD for `d` (SL§6.2): line 1, fitted to `env.width` (H§6.7); then `\n` and line 2 only during an execute run
/// (`d.in_run`, L§6.12), when line 2 has content and `settings.line2` is not `false` (SL§6.5, SL-D15). No newline
/// after the last line (H§6.4 step 7).
pub fn render(d: &HudData, env: &RenderEnv, settings: &Settings) -> String {
    #[cfg(feature = "test-hooks")]
    if env.force_panic {
        panic!("forced by ZYGO_TEST_RENDER_PANIC");
    }
    let layout = settings.layout();
    let groups: Vec<Vec<&str>> = layout.iter().map(|g| g.iter().map(String::as_str).collect()).collect();
    let refs: Vec<&[&str]> = groups.iter().map(Vec::as_slice).collect();
    // SL§6.3: the drop order (the set `drop`, else `LINE_1_DROPS`) without the ids that the layout does not hold; an id
    // of a set `drop` that the layout does not hold has no effect.
    let order = settings.drop_order();
    let drops: Vec<&str> = order.iter().map(String::as_str).filter(|id| refs.iter().any(|g| g.contains(id))).collect();
    let hud = Hud::new(d, env, &refs, settings);
    let row_1 = hud.fit_runs(&drops, |drops| hud.row(false, &refs, [1, 2], 2, drops));
    hud.align.set(branch_column(&row_1));
    let line_1 = emit(row_1, env.color != ColorMode::Off);
    if !d.in_run || settings.line2 == Some(false) {
        return line_1;
    }
    match hud.line_2() {
        Some(line_2) => format!("{line_1}\n{line_2}"),
        None => line_1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zygo_core::module::order::LINE_1;
    use zygo_proxy::client::LaunchMode;

    const RED: Sgr = fg(31);
    const GREEN: Sgr = fg(32);
    const DIM_GREEN: Sgr = Sgr { intensity: Intensity::Dim, fg: Fg::Basic(32) };
    const AMBER: Sgr = Sgr { intensity: Intensity::Normal, fg: Fg::Indexed(172) };

    fn between(c: Sgr, n: Sgr) -> String {
        let mut out = String::new();
        transition(c, n, &mut out);
        out
    }

    /// H§14 #4: each transition kind of H§6.4 step 6.
    #[test]
    fn emitter_transitions() {
        // No change: nothing.
        for s in [EMPTY, DIM, RED, bold(97), DIM_GREEN, AMBER] {
            assert_eq!(between(s, s), "");
        }
        // Add a part: one escape with the parts that change, intensity first.
        assert_eq!(between(EMPTY, bold(97)), "\x1b[1;97m");
        assert_eq!(between(EMPTY, RED), "\x1b[31m");
        assert_eq!(between(EMPTY, DIM), "\x1b[2m");
        assert_eq!(between(EMPTY, AMBER), "\x1b[38;5;172m");
        assert_eq!(between(EMPTY, Sgr { intensity: Intensity::Dim, fg: Fg::Basic(37) }), "\x1b[2;37m");
        assert_eq!(between(RED, fg(33)), "\x1b[33m"); // the stripe: one color to the next
        assert_eq!(between(GREEN, DIM_GREEN), "\x1b[2m"); // the bar: dim added to the green
        assert_eq!(between(DIM, DIM_GREEN), "\x1b[32m");
        assert_eq!(between(GREEN, bold(34)), "\x1b[1;34m");
        // Reset, then set: an intensity or a foreground must be turned off.
        assert_eq!(between(DIM_GREEN, EMPTY), "\x1b[0m");
        assert_eq!(between(RED, EMPTY), "\x1b[0m");
        assert_eq!(between(DIM, GREEN), "\x1b[0m\x1b[32m"); // intensity back to normal
        assert_eq!(between(bold(34), DIM), "\x1b[0m\x1b[2m"); // to another intensity
        assert_eq!(between(DIM_GREEN, DIM), "\x1b[0m\x1b[2m"); // foreground back to default
        assert_eq!(between(bold(97), Sgr { intensity: Intensity::Dim, fg: Fg::Basic(37) }), "\x1b[0m\x1b[2;37m");
        assert_eq!(between(DIM_GREEN, AMBER), "\x1b[0m\x1b[38;5;172m");
    }

    /// H§14 #4: gap absorption on both sides (H§6.4 step 3), merge (step 4) and the row end (step 7).
    #[test]
    fn emitter_gap_absorption_and_merge() {
        // The same style before and after: the gap takes it, and the three runs are one.
        assert_eq!(emit(vec![run(DIM, "a"), gap(2), run(DIM, "b")], true), "\x1b[2ma  b\x1b[0m");
        // A different style on the left, then on the right: the gap keeps the empty style.
        assert_eq!(emit(vec![run(GREEN, "a"), gap(2), run(DIM, "b")], true), "\x1b[32ma\x1b[0m  \x1b[2mb\x1b[0m");
        assert_eq!(emit(vec![run(DIM, "a"), gap(2), run(GREEN, "b")], true), "\x1b[2ma\x1b[0m  \x1b[32mb\x1b[0m");
        // The neighbors are the next runs that are not gaps.
        assert_eq!(emit(vec![run(DIM, "a"), gap(1), gap(4), gap(2), run(DIM, "b")], true), "\x1b[2ma       b\x1b[0m");
        // No neighbor on one side: the empty style.
        assert_eq!(emit(vec![gap(1), run(DIM, "a"), gap(1)], true), " \x1b[2ma\x1b[0m ");
        // Dim green and dim default are not one style (the bar, then the threshold).
        assert_eq!(
            emit(vec![run(GREEN, "▰"), run(DIM_GREEN, "▱"), gap(1), run(DIM, "⇣1k"), gap(2), run(DIM, "↑1")], true),
            "\x1b[32m▰\x1b[2m▱\x1b[0m \x1b[2m⇣1k  ↑1\x1b[0m"
        );
        // Runs of the empty style, and a row that ends in it, need no escape.
        assert_eq!(emit(vec![run(EMPTY, "a"), gap(1), run(EMPTY, "b")], true), "a b");
        assert_eq!(emit(vec![run(RED, "a"), gap(1), run(EMPTY, "b")], true), "\x1b[31ma\x1b[0m b");
        // No color: no escape at all.
        assert_eq!(emit(vec![run(RED, "a"), gap(1), run(DIM, "b")], false), "a b");
        assert_eq!(emit(Vec::new(), true), "");
    }

    /// SL§6.1, D53 (c): a pinned segment in a drop list stays at any width; a segment that is not pinned goes.
    #[test]
    fn pinned_segment_in_a_drop_list_is_never_removed() {
        let d = HudData { phase: Some("building".into()), work: Some("main".into()), ..HudData::default() };
        let env = RenderEnv { icons: IconSet::Plain, color: ColorMode::Off, width: 1, force_panic: false };
        let s = Settings::default();
        let hud = Hud::new(&d, &env, LINE_1, &s);
        let all = hud.fit(&[], |drops| hud.row(false, LINE_1, [1, 2], 2, drops));
        assert!(all.contains("▣ building") && all.contains("main") && all.contains("offline"), "{all:?}");
        let fitted = hud.fit(&["phase", "work", "marker"], |drops| hud.row(false, LINE_1, [1, 2], 2, drops));
        assert!(fitted.contains("▣ building"), "{fitted:?}");
        assert!(fitted.contains("offline"), "{fitted:?}");
        assert!(!fitted.contains("main"), "{fitted:?}");
    }

    const NERD_TEXT: RenderEnv = RenderEnv { icons: IconSet::Nerd, color: ColorMode::Off, width: 200, force_panic: false };

    /// The runs of the segment `id` for `d`, as (style, text) pairs.
    fn seg_of(d: &HudData, id: &str, drops: &[&str]) -> Option<Vec<(Sgr, String)>> {
        Hud::new(d, &NERD_TEXT, LINE_1, &Settings::default()).seg(id, drops).map(|runs| runs.into_iter().map(|r| (r.sgr, r.text)).collect())
    }

    fn with_status(s: SessionStatus) -> HudData {
        HudData { status: Some(s), ..HudData::default() }
    }

    /// SL§6.1 rule 3, D59 (d): `effort` is its own segment, cut to 8 cells, magenta, local; `model` has no effort.
    #[test]
    fn twoline_effort_is_its_own_segment_of_at_most_8_cells() {
        let effort = |e: Option<&str>, stale: bool| {
            let d = HudData { effort: e.map(str::to_string), stale, ..with_status(SessionStatus::default()) };
            seg_of(&d, "effort", &[])
        };
        assert_eq!(effort(Some("high"), false), Some(vec![(fg(35), "high".to_string())]));
        let long = effort(Some("extra-high-plus"), false).unwrap();
        assert_eq!(long, vec![(fg(35), truncate(&esc("extra-high-plus"), EFFORT_CELLS))]);
        assert_eq!((cells(&long[0].1), long[0].1.ends_with(TRUNCATION)), (8, true), "{long:?}");
        assert_eq!(effort(None, false), None);
        assert_eq!(effort(Some(""), false), None);
        // Local: stale status data does not dim it.
        assert_eq!(effort(Some("high"), true), Some(vec![(fg(35), "high".to_string())]));
        // `model` holds no ` · effort`.
        let s = SessionStatus { model: Some("claude-opus-4.7".into()), ..SessionStatus::default() };
        let d = HudData { effort: Some("high".into()), ..with_status(s) };
        let model = seg_of(&d, "model", &[]).unwrap();
        assert_eq!(model, vec![(fg(35), format!("{} opus-4.7", NERD.model))]);
    }

    /// SL§6.1 rule 5, D59 (f): `git`, `mode` and `percent` have one text form; they are not in `LINE_1`.
    #[test]
    fn twoline_optional_segments_have_one_text_form() {
        let git = HudData { ahead: Some(1), behind: Some(2), ..HudData::default() };
        assert_eq!(seg_of(&git, "git", &[]), Some(vec![(fg(36), "↑1 ↓2".to_string())]));
        assert_eq!(seg_of(&HudData { behind: Some(0), ..git.clone() }, "git", &[]), Some(vec![(fg(36), "↑1".to_string())]));
        assert_eq!(seg_of(&HudData::default(), "git", &[]), None);

        // `login`: login mode with the main role on the `claude` provider (A§5.8).
        let mode = |login: Option<bool>, team: Option<bool>, host: Option<&str>| {
            let mode = login.map(|p| if p { LaunchMode::Login } else { LaunchMode::Key });
            let claude = login == Some(true);
            let s = SessionStatus {
                mode,
                team_session: team,
                main_provider: claude.then(|| "claude".to_string()),
                main_provider_kind: claude.then_some(zygo_config::ProviderKind::Claude),
                ..SessionStatus::default()
            };
            seg_of(&HudData { team_host: host.map(str::to_string), ..with_status(s) }, "mode", &[])
        };
        assert_eq!(mode(Some(false), Some(false), Some("h")), Some(vec![(DIM, "local".to_string())]));
        assert_eq!(mode(Some(true), Some(false), None), Some(vec![(DIM, "claude".to_string())]));
        assert_eq!(mode(Some(true), Some(true), Some("h")), Some(vec![(DIM, "claude".to_string())]), "first match wins");
        assert_eq!(mode(Some(false), Some(true), Some("zygo.example.org")), Some(vec![(fg(32), "serve zygo.example.org".to_string())]));
        assert_eq!(mode(Some(false), Some(true), None), Some(vec![(fg(32), "serve".to_string())]));
        let long = mode(Some(false), Some(true), Some(&format!("a\x1b{}", "b".repeat(40)))).unwrap();
        assert_eq!(long[0].1, format!("serve a\\u{{1b}}{}…", "b".repeat(24)));
        for (p, t) in [(None, Some(true)), (Some(true), None), (None, None)] {
            assert_eq!(mode(p, t, Some("h")), None, "{p:?} {t:?}");
        }
        assert_eq!(seg_of(&HudData::default(), "mode", &[]), None);

        let s = SessionStatus { used_context: Some(200_000), context_window: Some(1_000_000), ..SessionStatus::default() };
        assert_eq!(seg_of(&with_status(s.clone()), "percent", &[]), Some(vec![(EMPTY, "20%".to_string())]));
        assert_eq!(seg_of(&with_status(s), "percent", &["ctx"]), None, "percent goes with ctx");
        for id in ["git", "effort", "mode", "percent"] {
            assert!(!LINE_1.iter().any(|g| g.contains(&id)), "{id} is not in LINE_1");
        }
    }

    /// SL§6.2, SL-D3: line 2 is the head with the reflection, one space and the escaped text; no line 2 without text.
    #[test]
    fn twoline_render_adds_line_2_only_with_content() {
        let run = HudData { in_run: true, ..HudData::default() };
        let d = HudData { test_line2: Some("x\ny".into()), ..run.clone() };
        let out = render(&d, &NERD_TEXT, &Settings::default());
        assert_eq!(out.split_once('\n').map(|(_, l2)| l2.to_string()), Some(format!("{} x\\ny", NERD.reflection)));
        assert!(!render(&run, &NERD_TEXT, &Settings::default()).contains('\n'));
        assert!(!render(&HudData { test_line2: Some(String::new()), ..run }, &NERD_TEXT, &Settings::default()).contains('\n'));
    }

    /// SL§6.8, L§6.12: outside an execute run the HUD is line 1 only, with line 2 content and whatever `line2` setting.
    #[test]
    fn twoline_render_shows_no_line_2_outside_a_run() {
        let d = HudData { test_line2: Some("plan x".into()), in_run: false, ..HudData::default() };
        for line2 in [None, Some(true), Some(false)] {
            let settings = Settings { line2, ..Settings::default() };
            assert!(!render(&d, &NERD_TEXT, &settings).contains('\n'), "{line2:?}");
        }
        let run = HudData { in_run: true, ..d };
        assert!(render(&run, &NERD_TEXT, &Settings { line2: Some(true), ..Settings::default() }).contains('\n'));
        assert!(!render(&run, &NERD_TEXT, &Settings { line2: Some(false), ..Settings::default() }).contains('\n'));
    }

    /// SL-6 premise P1: the default of each slot gives today's style of its run in 256-color mode, and the one index
    /// gives yellow in 16-color mode (H§6.4 step 9).
    #[test]
    fn slcolor_each_slot_default_gives_todays_style() {
        let s = Settings::default();
        for (slot, want) in [
            ("phase.building", fg(33)),
            ("phase.draining", RED),
            ("phase.stopping", bold(31)),
            ("phase.down", DIM),
            ("name", Sgr { intensity: Intensity::Bold, fg: Fg::Default }),
            ("mail", fg(33)),
            ("work", bold(34)),
            ("work.branch", fg(34)),
            ("worktree", AMBER),
            ("model", fg(35)),
            ("profile", fg(36)),
            ("ctx", EMPTY),
            ("ctx.window", DIM),
            ("bar.low", GREEN),
            ("bar.mid", fg(33)),
            ("bar.high", RED),
            ("threshold", DIM),
            ("tokens", DIM),
            ("spend", GREEN),
            ("spend.notional", DIM),
            ("cache", DIM),
            ("cache.low", RED),
            ("trimmed", DIM),
            ("runtime", DIM),
            ("stale", DIM),
            ("marker.offline", RED),
            ("marker.suspended", fg(33)),
            ("marker.ended", RED),
            ("update", fg(33)),
            ("git", fg(36)),
            ("effort", fg(35)),
            ("mode", DIM),
            ("mode.serve", GREEN),
            ("percent", EMPTY),
        ] {
            assert_eq!(sgr_of(s.color(slot), ColorMode::Ansi256), want, "{slot}");
        }
        assert_eq!(sgr_of(s.color("worktree"), ColorMode::Ansi16), fg(33));
    }
}
