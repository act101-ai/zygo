//! The pure render of the status line HUD (H§6; status line design SL§6.2): data in, line 1 and, when it has content,
//! line 2 out. It reads no file, no environment and no clock; `RenderEnv::from_env` is the one place that looks at the
//! environment, through a closure.
//!
//! The render is the frame: the layout, the drop rules, the styles and the emitter. The line 1 segments of the plugin
//! `zygo-hud` (plugin host design PH§6.13, D31) come as runs in `HudData::plugins`; their rows of `SEGMENTS` place
//! them. Under `test-hooks` only, a segment that no session's plugin gave comes from the default set built from
//! `plugins/` (`plugins::test_default_set`).

use std::cell::Cell;
use std::ffi::OsString;

use serde::{Deserialize, Serialize};
use zygo_core::esc;
use zygo_core::module::order::{LINE_2, LINE_2_DROPS};
use zygo_core::module::{segment, Line};
use zygo_core::statusline::{Color, Fg as ColorFg, Icons, Settings, Weight};
use zygo_core::tokens::BYTES_PER_TOKEN;
use zygo_proxy::client::SessionStatus;

use super::plugins::PluginSegment;
use super::short;
use super::width::{cells, status_width, truncate, tty_columns};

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
    Local,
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
    /// The seven-day quota of the main provider kind (quota HUD design Q§5.3); `None` shows no gauge.
    pub quota: Option<Quota>,
    /// The five-hour quota left, percent (quota HUD design D21): set for kind `claude` with a `five_hour` window and
    /// colors on. The plugin draws the stacked 5h/7d bar from it.
    pub quota_five_left: Option<u8>,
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
    /// The number of open programs when two or more are open and no rule of SL-D10 chose one (`Outcome::Ambiguous`);
    /// `None` otherwise. With no `plan`, line 2 shows the warning of [`ambiguous_text`].
    pub ambiguous: Option<usize>,
    /// The plan report of the session (SL§6.7), read in `collect`, new on each run; its `program` is the argument
    /// `reported` of the plan selection (rule 1 of SL-D10).
    pub report: Option<zygo_work::plan_report::Report>,
    /// Unix seconds of the run, from the clock of `collect`; the age of the report is `now − at`.
    pub now: u64,
    /// The session directory holds a readable execute run record (lead quick-edit design L§6.12,
    /// `zygo_work::run::in_run`). Line 2 shows only when it is true (SL§6.2, SL§6.8). `false` with no session
    /// directory.
    pub in_run: bool,
    /// Test seam: the content of line 2 after its head (SL§6.2), from `ZYGO_TEST_LINE2`; escaped at the render. `None`
    /// or empty: no line 2.
    #[cfg(feature = "test-hooks")]
    pub test_line2: Option<String>,
    /// The segments of the session's plugins, in the order of PH§6.3 (`plugins::plugin_segments`); empty with no
    /// plugin.
    pub plugins: Vec<PluginSegment>,
    /// The off lines of this render (PH§6.5, `plugins::off_lines`), each printed after the HUD lines.
    pub plugin_lines: Vec<String>,
    /// A `default_on` plugin of the session's set is missing or failed to load (D68): the view's `plugins_missing`
    /// is not empty, or a plugin of the default set did not load in this hook. Line 1 ends with [`PLUGINS_MISSING`].
    pub plugins_missing: bool,
    /// The `view.json` of the session folder, read one time by `collect`; the settings of the hook use it (SL-3 review
    /// L5). `None` when the file does not load.
    pub view: Option<zygo_core::session_view::SessionView>,
}

/// The seven-day quota left: `left` is the percent left, 0 to 100; `resets_at` is Unix seconds, kept only when it is
/// after the time of the render.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Quota {
    pub left: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
}

/// D68: the core notice that ends line 1 when a default plugin is missing, in yellow. A local segment that no plugin
/// renders: stale data does not dim it, an ended session does not drop it, and the fit of line 1 never removes it.
pub const PLUGINS_MISSING: &str = "plugins missing: zygo plugins sync";

/// The line 2 warning of an execute run with `n` open programs and no pick (SL§6.6, SL-D10 rule 6). `icon` is `⚠`, or `!`
/// with the plain icon set. `short` is the form without the hint, for a narrow terminal.
pub fn ambiguous_text(icon: &str, n: usize, short: bool) -> String {
    let head = format!("{icon} {n} open programs");
    if short {
        head
    } else {
        format!("{head}: close one or pick with zygo statusline program <name>")
    }
}

/// A pending release of the session's client (client model design K§6.5.4 "Notice", K§6.5.5): its display name,
/// the version that the check found, and the pinned version of its descriptor.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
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
    cache: &'static str,
    trimmed: &'static str,
    mail: &'static str,
    /// The run time (T§2.4).
    clock: &'static str,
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
    cache: "\u{f01bc}",
    trimmed: "✂",
    mail: "\u{2709}",
    clock: "\u{f0150}",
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
    cache: "↺",
    trimmed: "✂",
    mail: "✉",
    clock: "◷",
};

const fn table(g: &Glyphs) -> [(&'static str, &'static str); 22] {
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
        ("notional", NOTIONAL),
        ("cache", g.cache),
        ("trimmed", g.trimmed),
        ("clock", g.clock),
        ("truncation", TRUNCATION),
    ]
}

static NERD_TABLE: [(&str, &str); 22] = table(&NERD);
static PLAIN_TABLE: [(&str, &str); 22] = table(&PLAIN);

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

/// The background of a style (quota HUD design D21; only the stacked quota bar sets one).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bg {
    Default,
    /// A 16-color code: `40`-`47`, `100`-`107`.
    Basic(u8),
    /// `48;5;n`.
    Indexed(u8),
}

/// H§6.4 step 1: a style is a triple (intensity, foreground, background).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sgr {
    intensity: Intensity,
    fg: Fg,
    bg: Bg,
}

const EMPTY: Sgr = Sgr { intensity: Intensity::Normal, fg: Fg::Default, bg: Bg::Default };
/// The dim style; the tests of the transitions use it (the plan bar of line 2 is of `zygo-work` since PH-24).
#[cfg(test)]
const DIM: Sgr = Sgr { intensity: Intensity::Dim, fg: Fg::Default, bg: Bg::Default };

const fn fg(code: u8) -> Sgr {
    Sgr { intensity: Intensity::Normal, fg: Fg::Basic(code), bg: Bg::Default }
}

const fn bold(code: u8) -> Sgr {
    Sgr { intensity: Intensity::Bold, fg: Fg::Basic(code), bg: Bg::Default }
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
    Sgr { intensity, fg, bg: Bg::Default }
}

/// D21: the style `fg_style` with the foreground of `bg_style` as its background (a stacked quota cell). The
/// weight of `bg_style` is dropped: a background has none.
fn on(fg_style: Sgr, bg_style: Sgr) -> Sgr {
    let bg = match bg_style.fg {
        Fg::Default => Bg::Default,
        Fg::Basic(n) => Bg::Basic(n + 10),
        Fg::Indexed(n) => Bg::Indexed(n),
    };
    Sgr { bg, ..fg_style }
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
        if self.bg != from.bg {
            match self.bg {
                Bg::Basic(n) => parts.push(n.to_string()),
                Bg::Indexed(n) => parts.push(format!("48;5;{n}")),
                Bg::Default => {}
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
    let bg_stays_on = c.bg == Bg::Default || n.bg != Bg::Default;
    if intensity_stays_on && fg_stays_on && bg_stays_on {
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
    // The segments of the plugin `zygo-mail` (PH-21): the plugin gives their runs (`Hud::moved`); the frame keeps the
    // coupled rule of `name` (SL§6.1 rule 6).
    SegRow {
        name: "name",
        render: |h, drops| {
            if h.holds("worktree") && !drops.contains(&"worktree") && h.name_is_worktree() {
                None
            } else {
                h.moved("name")
            }
        },
    },
    SegRow { name: "mail", render: |h, _| h.moved("mail") },
    // The line 1 segments of the plugin `zygo-hud` (D31): the plugin gives their runs (`Hud::moved`).
    SegRow { name: "phase", render: |h, _| h.moved("phase") },
    SegRow { name: "work", render: |h, _| h.moved("work") },
    SegRow { name: "worktree", render: |h, _| h.moved("worktree") },
    SegRow { name: "model", render: |h, _| h.moved("model") },
    SegRow { name: "profile", render: |h, _| h.moved("profile") },
    SegRow { name: "ctx", render: |h, _| h.moved("ctx") },
    SegRow { name: "bar", render: |h, drops| if drops.contains(&"ctx") { None } else { h.moved("bar") } },
    SegRow { name: "threshold", render: |h, _| h.moved("threshold") },
    SegRow { name: "tokens", render: |h, _| h.moved("tokens") },
    // Segment 12a: the gauge replaces the spend only when it draws; else the spend shows.
    SegRow { name: "spend", render: |h, _| if h.holds("quota") && h.moved("quota").is_some() { None } else { h.moved("spend") } },
    SegRow { name: "quota", render: |h, _| h.moved("quota") },
    // `quota.reset` goes with `quota` (Q§5.1): no reset time while `quota` is dropped or has no content.
    SegRow {
        name: "quota.reset",
        render: |h, drops| if drops.contains(&"quota") || h.moved("quota").is_none() { None } else { h.moved("quota.reset") },
    },
    SegRow { name: "cache", render: |h, _| h.moved("cache") },
    SegRow { name: "runtime", render: |h, _| h.moved("runtime") },
    // `stale` and `marker` share one marker; at most one of the two has content (SL§6.1 rule 1).
    SegRow { name: "stale", render: |h, _| h.moved("stale") },
    SegRow { name: "marker", render: |h, _| h.moved("marker") },
    SegRow { name: "update", render: |h, _| h.moved("update") },
    SegRow { name: "git", render: |h, _| h.moved("git") },
    SegRow { name: "effort", render: |h, _| h.moved("effort") },
    SegRow { name: "mode", render: |h, _| h.moved("mode") },
    SegRow { name: "percent", render: |h, drops| if drops.contains(&"ctx") { None } else { h.moved("percent") } },
    // Line 2 (SL§6.8): the segments of the plugin `zygo-work` (PH-24), last in the order of `segments()`. The plugin
    // gives their runs (`Hud::moved`); the frame keeps the coupled rule of `plan.age` and the cut of `plan.report`.
    SegRow { name: "plan.program", render: |h, _| h.moved("plan.program") },
    SegRow { name: "plan.bar", render: |h, _| h.moved("plan.bar") },
    SegRow { name: "plan.count", render: |h, _| h.moved("plan.count") },
    SegRow { name: "plan.running", render: |h, _| h.moved("plan.running") },
    SegRow { name: "plan.blocked", render: |h, _| h.moved("plan.blocked") },
    SegRow { name: "plan.round", render: |h, _| h.moved("plan.round") },
    SegRow { name: "plan.ready", render: |h, _| h.moved("plan.ready") },
    SegRow { name: "plan.report", render: |h, _| h.plan_report() },
    SegRow { name: "plan.age", render: |h, drops| if drops.contains(&"plan.report") { None } else { h.moved("plan.age") } },
];

/// The color of a fixed style that does not parse: the default foreground.
const PLAIN_COLOR: Color = Color { weight: Weight::Normal, fg: ColorFg::Default };

/// The most cells of the segment `effort` (H§6.6, AU19), which the plugin `zygo-hud` cuts; the tests of the frame
/// check the cut.
#[cfg(test)]
const EFFORT_CELLS: usize = 8;

/// Line 2 (SL§6.8): the floor of the sentence cut while segments go, and the fewest cells of a sentence that stays.
/// The plan bar, the program cut and the id lists are of the plugin `zygo-work` (PH-24).
const SENTENCE_FLOOR: usize = 20;
const SENTENCE_MIN: usize = 8;

/// The most cells of the text of a plugin segment (AU19).
const PLUGIN_CELLS: usize = 32;

/// `esc(raw)` cut to `max` cells as `truncate` cuts, with each escape (`\n`, `\u{2028}`, …) as one unit: a cut that
/// would end inside an escape backs off to its start, and the `…` follows the text before it (SL-14 review round 1
/// L1). Only the line 2 sentence uses it.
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
    /// The layout of line 1 (SL§6.3).
    layout: &'a [&'a [&'a str]],
    /// The settings that give the color of each slot (SL§6.4).
    settings: &'a Settings,
    /// The cells of the line 2 sentence, set by the line 2 fitter (SL§6.8); `None`: no cut.
    cut: Cell<Option<usize>>,
    /// The screen column of the branch name on the fitted line 1; `None` when line 1 shows no branch. Line 2 starts
    /// its graph name there (SL§6.8, change of 2026-12-04).
    align: Cell<Option<usize>>,
    /// Test seam: the runs of each plugin segment of this render that the default set built from `plugins/` gave
    /// (`plugins::test_default_set`), each called once.
    #[cfg(feature = "test-hooks")]
    built: std::cell::RefCell<Vec<(String, Option<Vec<(String, String)>>)>>,
}

impl<'a> Hud<'a> {
    fn new(d: &'a HudData, env: &'a RenderEnv, layout: &'a [&'a [&'a str]], settings: &'a Settings) -> Hud<'a> {
        let g = match env.icons {
            IconSet::Nerd => &NERD,
            IconSet::Plain => &PLAIN,
        };
        Hud {
            d,
            env,
            g,
            layout,
            settings,
            cut: Cell::new(None),
            align: Cell::new(None),
            #[cfg(feature = "test-hooks")]
            built: Default::default(),
        }
    }

    /// True when the layout of line 1 holds the segment `id`.
    fn holds(&self, id: &str) -> bool {
        self.layout.iter().any(|g| g.contains(&id))
    }

    /// The style of the slot `name` (SL§6.4): the set value, else the default of the slot.
    fn slot(&self, name: &str) -> Sgr {
        sgr_of(self.settings.color(name), self.env.color)
    }

    /// The style of one plugin style word: `=` and a fixed color value, or a slot.
    fn style_of(&self, style: &str) -> Sgr {
        match style.strip_prefix('=') {
            Some(fixed) => sgr_of(Color::parse(fixed).unwrap_or(PLAIN_COLOR), self.env.color),
            None => self.slot(style),
        }
    }

    /// The runs of the segment `id` of a plugin of `PLUGIN_SEGMENTS` (PH§6.13, D31): the runs that the session's
    /// plugin gave (`HudData::plugins`), each in its style: a slot of the declaration takes its color from the
    /// settings (SL§6.4); a fixed value (`=dim`) is that color. `None` when the plugin gave nothing.
    fn moved(&self, id: &str) -> Option<Vec<Run>> {
        let runs = match self.d.plugins.iter().find(|p| p.name == id && !p.runs.is_empty()) {
            Some(p) => p.runs.clone(),
            None => self.built(id)?,
        };
        let mut runs: Vec<Run> = runs
            .into_iter()
            .map(|(style, text)| match style.split_once(" on ") {
                // D21: `<style> on <style>`: the foreground of the first, the color of the second as background.
                Some((fg_style, bg_style)) => run(on(self.style_of(fg_style), self.style_of(bg_style)), text),
                None => run(self.style_of(&style), text),
            })
            .collect();
        if id == "work" && self.work_is_branch() {
            // The plugin text is the branch icon and one space, then the name; a set with no icon has the name alone.
            if let Some(first) = runs.first_mut() {
                let icon = self.g.branch;
                first.branch = Some(if !icon.is_empty() && first.text.starts_with(icon) { screen_cells(icon) + 1 } else { 0 });
            }
        }
        Some(runs)
    }

    /// True when the segment `work` shows the branch name: no work value and a live branch, or a `branch:` value (the
    /// rule of the plugin `zygo-hud`; the status `work` is the fallback and `ended` has no status, AU11, AU20).
    fn work_is_branch(&self) -> bool {
        let live = present(&self.d.branch);
        let fallback = self.d.status.as_ref().filter(|_| self.d.outcome != Outcome::Ended).and_then(|s| present(&s.work));
        match present(&self.d.work).or(fallback) {
            None => live.is_some(),
            Some(v) => v.strip_prefix("branch:").is_some_and(|id| live.is_some() || !id.is_empty()),
        }
    }

    /// Test seam (`test-hooks`): when the session's plugins gave no segment `id`, the runs of the default set built
    /// from `plugins/`, so a test of the HUD renders the bytes of a launch with the default set
    /// (`plugins::test_default_set`). No other build has it: the segment is absent.
    #[cfg(feature = "test-hooks")]
    fn built(&self, id: &str) -> Option<Vec<(String, String)>> {
        if let Some((_, runs)) = self.built.borrow().iter().find(|(n, _)| n == id) {
            return runs.clone();
        }
        let mut payload = super::plugins::StatusPayload::with_icons(self.d, self.env.icons);
        if self.env.color == ColorMode::Off {
            payload.quota_five_left = None; // D21: the stacked bar needs colors
        }
        let runs = super::plugins::test_default_set::runs(id, &payload, self.env.width);
        self.built.borrow_mut().push((id.to_string(), runs.clone()));
        runs
    }

    #[cfg(not(feature = "test-hooks"))]
    fn built(&self, _id: &str) -> Option<Vec<(String, String)>> {
        None
    }

    /// M§9a, M§13 #11: the member name is the name of the worktree, so the `name` segment hides while the worktree
    /// segment shows.
    fn name_is_worktree(&self) -> bool {
        present(&self.d.member_name).is_some_and(|n| present(&self.d.worktree) == Some(n))
    }

    /// OP1: estimated tokens = ceil(bytes ÷ `BYTES_PER_TOKEN`). A local segment.
    fn trimmed(&self) -> Option<Vec<Run>> {
        let tokens = short(self.d.trimmed_bytes?.div_ceil(BYTES_PER_TOKEN));
        Some(vec![run(self.slot("trimmed"), format!("{} {tokens}", self.g.trimmed))])
    }

    // ---- line 2 (SL§6.8): local segments, so each run takes its slot color and stale data does not dim it ----

    /// The sentence of the report: the runs of the plugin (the sentence escaped), each text cut to the cells that the
    /// fitter set, never inside an escape (the cut of the frame, SL§6.8 "Width").
    fn plan_report(&self) -> Option<Vec<Run>> {
        let runs = self.moved("plan.report")?;
        let Some(max) = self.cut.get() else { return Some(runs) };
        let raw = &self.d.report.as_ref()?.text;
        Some(runs.into_iter().map(|r| Run { text: escaped_cut(raw, max), ..r }).collect())
    }

    /// The runs of the segment `id`; `None` when it has no data, or when it is in `drops` and its declaration is not
    /// pinned (H§6.7; SL§6.1).
    fn seg(&self, id: &str, drops: &[&str]) -> Option<Vec<Run>> {
        let Some(row) = SEGMENTS.iter().find(|r| r.name == id) else { return self.plugin_seg(id, drops) };
        if drops.contains(&id) && !segment(id).is_some_and(|d| d.pinned) {
            return None;
        }
        (row.render)(self, drops)
    }

    /// The run of the plugin segment `id` (PH§6.3), in the style of its slot; `None` when no plugin gave it or it is
    /// in `drops`. A name with a row of `SEGMENTS` is declared: its row shows it (`Hud::moved` for a segment of
    /// `PLUGIN_SEGMENTS`), never this one-run form.
    fn plugin_seg(&self, id: &str, drops: &[&str]) -> Option<Vec<Run>> {
        if drops.contains(&id) {
            return None;
        }
        let p = plugin_of(self.d, id)?;
        Some(vec![run(self.slot(id), truncate(&p.text, PLUGIN_CELLS))])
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
            (true, false) => run(Sgr { intensity: Intensity::Dim, fg: Fg::Basic(37), bg: Bg::Default }, self.g.reflection),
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
        if let (None, Some(n)) = (&self.d.plan, self.d.ambiguous) {
            return Some(self.line_2_ambiguous(n));
        }
        let plugin = self.d.plugins.iter().any(|p| p.line == Line::Two && plugin_of(self.d, &p.name).is_some());
        (self.d.plan.is_some() || self.d.report.is_some() || plugin).then(|| self.line_2_plan())
    }

    /// The line 2 warning for `n` open programs (SL§6.6): the head, one space, then [`ambiguous_text`] in the warning
    /// style of the status line (yellow, as the notice of line 1). `fit_runs` drops the hint when the row is wider than
    /// W; a row that still does not fit is printed as it is.
    fn line_2_ambiguous(&self, n: usize) -> String {
        let icon = match self.env.icons {
            IconSet::Nerd => "⚠",
            IconSet::Plain => "!",
        };
        let row = self.fit_runs(&["hint"], |drops| {
            let mut runs = self.head(true);
            runs.extend([gap(1), run(fg(33), esc(&ambiguous_text(icon, n, !drops.is_empty())))]);
            runs
        });
        emit(row, self.env.color != ColorMode::Off)
    }

    /// SL§6.8 "Width": the line 2 row fitted to W. `left(D)` is W less the row with the drops D and no sentence text
    /// (D80 t). For D = the first k whole drops of `LINE_2_DROPS` (ranks 1 to 5), k = 0 to 5: the sentence is cut
    /// to max(left, min(20, its cells)), and the first row that fits is printed. Then, below 8 cells left, `plan.report`
    /// and `plan.age` go; else the sentence is cut to what is left. A row that still does not fit is printed as it is.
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
        let left = |drops: &[&str]| w as isize - width(&build(drops, None)).saturating_sub(sentence) as isize;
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
    /// glyph change. With the reflection one space stays; the four spaces of the plain head can go. The glyph stands
    /// one column left of the program's column and two spaces follow it (change of 2026-12-08), except where the
    /// plain head shrinks. No change with no `align` or no `plan.program`.
    fn aligned(&self, mut runs: Vec<Run>) -> Vec<Run> {
        let Some(target) = self.align.get() else { return runs };
        if self.d.plan.is_none() {
            return runs;
        }
        // The head, then the lead gap and `plan.program`, the first segment of `LINE_2` and pinned. Without that glyph
        // after the head (the plugin gave no run) there is nothing to align.
        let lead = self.head(true).len();
        let at_glyph = runs.get(lead).is_some_and(|r| r.gap) && runs.get(lead + 1).is_some_and(|r| !r.gap && r.text.starts_with(self.g.graph));
        if !at_glyph {
            return runs;
        }
        let before: usize = runs[..lead].iter().map(|r| screen_cells(&r.text)).sum();
        let program = before + 1 + screen_cells(self.g.graph) + 1;
        let shift = target as isize - program as isize;
        if shift >= 1 || (shift == 0 && self.g.reflection.is_empty()) {
            // One space moves from before the glyph to after it: the program stays in its column. With the reflection
            // the gap before the glyph keeps its one space.
            runs[lead] = gap(shift as usize);
            runs[lead + 1].text = format!("{} {}", self.g.graph, &runs[lead + 1].text[self.g.graph.len()..]);
        } else if shift < 0 && self.g.reflection.is_empty() {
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
    /// is printed as it is. Test seam: `render` calls `fit_runs`, which line 2 alignment needs before the emission.
    #[cfg(test)]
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

/// The plugin segment `id` of `d` in the one-run form: `None` when no plugin gave it, or when `SEGMENTS` has a row of
/// that name.
fn plugin_of<'a>(d: &'a HudData, id: &str) -> Option<&'a PluginSegment> {
    if SEGMENTS.iter().any(|r| r.name == id) {
        return None;
    }
    d.plugins.iter().find(|p| p.name == id)
}

/// The HUD for `d` (SL§6.2): line 1, fitted to `env.width` (H§6.7); then `\n` and line 2 only during an execute run
/// (`d.in_run`, L§6.12), when line 2 has content and `settings.line2` is not `false` (SL§6.5, SL-D15); then each off
/// line of `d.plugin_lines` (PH§6.5), escaped, after a `\n`. No newline after the last line (H§6.4 step 7).
///
/// A line 1 plugin segment (PH§6.3) is at its place when the layout holds its name; else it is one group after the
/// groups of the layout, in the order of `d.plugins`. Its drop is its place in the drop order when the order holds
/// its name; else it is dropped before each id of the drop order, the highest drop priority first.
pub fn render(d: &HudData, env: &RenderEnv, settings: &Settings) -> String {
    #[cfg(feature = "test-hooks")]
    if env.force_panic {
        panic!("forced by ZYGO_TEST_RENDER_PANIC");
    }
    let layout = settings.layout();
    let mut groups: Vec<Vec<&str>> = layout.iter().map(|g| g.iter().map(String::as_str).collect()).collect();
    let line_1_plugins: Vec<&PluginSegment> = d.plugins.iter().filter(|p| p.line == Line::One && plugin_of(d, &p.name).is_some()).collect();
    for p in &line_1_plugins {
        if !groups.iter().any(|g| g.contains(&p.name.as_str())) {
            groups.push(vec![p.name.as_str()]);
        }
    }
    let refs: Vec<&[&str]> = groups.iter().map(Vec::as_slice).collect();
    // SL§6.3: the drop order (the set `drop`, else `LINE_1_DROPS`) without the ids that the layout does not hold; an id
    // of a set `drop` that the layout does not hold has no effect.
    let order = settings.drop_order();
    let mut first: Vec<&PluginSegment> = line_1_plugins.iter().copied().filter(|p| !order.contains(&p.name)).collect();
    first.sort_by_key(|p| std::cmp::Reverse(p.drop));
    let drops: Vec<&str> =
        first.iter().map(|p| p.name.as_str()).chain(order.iter().map(String::as_str).filter(|id| refs.iter().any(|g| g.contains(id)))).collect();
    let hud = Hud::new(d, env, &refs, settings);
    // D68: the notice is one group after the others, never in the drop order.
    let notice: Vec<Run> = if d.plugins_missing { vec![gap(2), run(fg(33), PLUGINS_MISSING)] } else { Vec::new() };
    let row_1 = hud.fit_runs(&drops, |drops| {
        let mut row = hud.row(false, &refs, [1, 2], 2, drops);
        row.extend(notice.iter().cloned());
        row
    });
    hud.align.set(branch_column(&row_1));
    let mut out = emit(row_1, env.color != ColorMode::Off);
    if d.in_run
        && settings.line2 != Some(false)
        && let Some(line_2) = hud.line_2()
    {
        out.push('\n');
        out.push_str(&line_2);
    }
    for line in &d.plugin_lines {
        out.push('\n');
        out.push_str(&esc(line));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use zygo_core::module::order::LINE_1;
    use zygo_proxy::client::LaunchMode;

    const RED: Sgr = fg(31);
    const GREEN: Sgr = fg(32);
    const DIM_GREEN: Sgr = Sgr { intensity: Intensity::Dim, fg: Fg::Basic(32), bg: Bg::Default };
    const AMBER: Sgr = Sgr { intensity: Intensity::Normal, fg: Fg::Indexed(172), bg: Bg::Default };

    fn between(c: Sgr, n: Sgr) -> String {
        let mut out = String::new();
        transition(c, n, &mut out);
        out
    }

    /// D21: a background is a part of the style: set, changed, kept while the foreground changes, and cleared by a reset.
    #[test]
    fn emitter_backgrounds() {
        let on_green = on(fg(33), GREEN);
        let on_gray = on(Sgr { fg: Fg::Indexed(240), ..EMPTY }, Sgr { fg: Fg::Basic(90), ..EMPTY });
        assert_eq!(on_green.bg, Bg::Basic(42));
        assert_eq!(on_gray.bg, Bg::Basic(100));
        assert_eq!(between(EMPTY, on_green), "\x1b[33;42m");
        assert_eq!(between(on_green, on(fg(90), GREEN)), "\x1b[90m"); // the background stays
        assert_eq!(between(on_green, on(fg(33), fg(31))), "\x1b[41m");
        assert_eq!(between(on_green, fg(33)), "\x1b[0m\x1b[33m"); // the background goes: a reset
        assert_eq!(between(on_green, EMPTY), "\x1b[0m");
        assert_eq!(on(fg(33), Sgr { fg: Fg::Indexed(238), ..EMPTY }).bg, Bg::Indexed(238));
        assert_eq!(between(EMPTY, on(fg(33), Sgr { fg: Fg::Indexed(238), ..EMPTY })), "\x1b[33;48;5;238m");
        assert_eq!(emit(vec![run(on_green, "▀"), run(on_green, "▀")], true), "\x1b[33;42m▀▀\x1b[0m");
        assert_eq!(emit(vec![run(on_green, "▀")], false), "▀");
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
        assert_eq!(between(EMPTY, Sgr { intensity: Intensity::Dim, fg: Fg::Basic(37), bg: Bg::Default }), "\x1b[2;37m");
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
        assert_eq!(between(bold(97), Sgr { intensity: Intensity::Dim, fg: Fg::Basic(37), bg: Bg::Default }), "\x1b[0m\x1b[2;37m");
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
            emit(vec![run(GREEN, "▰"), run(DIM_GREEN, "▱"), gap(1), run(DIM, "1k"), gap(2), run(DIM, "↑1")], true),
            "\x1b[32m▰\x1b[2m▱\x1b[0m \x1b[2m1k  ↑1\x1b[0m"
        );
        // Runs of the empty style, and a row that ends in it, need no escape.
        assert_eq!(emit(vec![run(EMPTY, "a"), gap(1), run(EMPTY, "b")], true), "a b");
        assert_eq!(emit(vec![run(RED, "a"), gap(1), run(EMPTY, "b")], true), "\x1b[31ma\x1b[0m b");
        // No color: no escape at all.
        assert_eq!(emit(vec![run(RED, "a"), gap(1), run(DIM, "b")], false), "a b");
        assert_eq!(emit(Vec::new(), true), "");
    }

    /// D68: the core notice of the missing default plugins ends line 1: yellow, local (stale does not dim it), kept
    /// when the session ended and when the row is cut; no notice when nothing is missing.
    #[test]
    fn d68_plugins_missing_notice_ends_line_1() {
        let s = Settings::default();
        let env = RenderEnv { icons: IconSet::Plain, color: ColorMode::Ansi256, width: 200, force_panic: false };
        let off = RenderEnv { color: ColorMode::Off, ..env };
        let quiet = |d: &HudData, e: &RenderEnv| super::super::plugins::test_default_set::without(|| render(d, e, &s));
        let d = HudData { plugins_missing: true, ..HudData::default() };
        assert_eq!(quiet(&d, &off), "zygo  plugins missing: zygo plugins sync");
        let bytes = quiet(&d, &env);
        assert!(bytes.ends_with("\x1b[33mplugins missing: zygo plugins sync\x1b[0m"), "{bytes:?}");
        for d in [
            HudData { plugins_missing: true, stale: true, ..HudData::default() },
            HudData { plugins_missing: true, outcome: Outcome::Ended, ..HudData::default() },
        ] {
            assert_eq!(quiet(&d, &env), bytes, "{d:?}");
        }
        // Last on line 1, after the segments; the row is cut before the notice goes.
        let full = HudData { plugins_missing: true, trimmed_bytes: Some(4096), ..HudData::default() };
        let line = quiet(&full, &off);
        assert!(line.contains("1k") && line.ends_with("  plugins missing: zygo plugins sync"), "{line:?}");
        let narrow = quiet(&full, &RenderEnv { width: 10, ..off });
        assert!(!narrow.contains("1k") && narrow.ends_with("  plugins missing: zygo plugins sync"), "{narrow:?}");
        // Nothing missing: no notice.
        assert!(!quiet(&HudData::default(), &off).contains("plugins missing"));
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
            ("name", Sgr { intensity: Intensity::Bold, fg: Fg::Default, bg: Bg::Default }),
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
