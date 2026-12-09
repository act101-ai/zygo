//! HUD-8: the pure render of the status line HUD (H§6.2-H§6.8) and its width sources (H§6.7).
//!
//! Acceptance items of H§14 that this node owns: #1, #2, #3, #4, #8 (render part), #9, #10, #12 (render part), #20,
//! #31. The golden files in `tests/golden/` hold the bytes of the `printf` commands of H§6.3 and H§6.4. The tests
//! `twoline_*` hold the two-line output of status line design SL§6.2 (SL§13 items 1 and 4); the tests `line2_*` hold
//! the line 2 content and width of SL§6.8 (SL§13 items 29 to 34).

use std::ffi::OsString;

use serde_json::Value;
use zygo_config::ProviderKind;
use zygo_core::module::order::{LINE_1, LINE_1_DROPS};
use zygo_core::module::{declared, segments, Contribution};
use zygo_core::overrides::Overrides;
use zygo_core::paths::Paths;
use zygo_core::registry::{table_faults, Words};
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::statusline::{Icons, Settings};
use zygo_hooks::statusline::data::{collect, login_mode};
use zygo_hooks::statusline::render::run_time_text;
use zygo_hooks::statusline::render::{
    color_mode, glyphs, icon_set, icon_set_on, icon_set_with, spend_text, ClientUpdate, ColorMode, HudData, IconSet, Outcome, Quota, RenderEnv,
    SEGMENTS,
};
use zygo_hooks::statusline::settings;
use zygo_hooks::statusline::width::{cells, status_width, terminal_width, truncate, STATUS_INDENT, STATUS_RIGHT_GAP};
use zygo_proxy::client::{LaunchMode, SessionStatus, WindowArg};
use zygo_work::plan::Plan;
use zygo_work::plan_report::Report;

// ---- the reference bytes of the spec (H§6.3 OP13 as amended by OP14; H§6.4 examples 1 and 3) ----

const STRIPE: &str = "\x1b[31m▌\x1b[33m▌\x1b[36m▌\x1b[0m ";
const LOGO: &str = "\u{1d607}\u{1d606}\u{1d5f4}\u{1d5fc}";
const REFLECTION: &str = "z\u{28e}\u{183}o";
const BRANCH: &str = "\u{e0a0}";
const TREE: &str = "\u{f0645}";
const CPU: &str = "\u{f4bc}";
const PROFILE: &str = "\u{f0626}";
const DB: &str = "\u{f01bc}";
const CTX: &str = "\u{f035b}";
const TMUX: &str = "\u{ebc8}";

/// The compact `printf` of H§6.3 without its final `\n`.
fn op13_compact() -> String {
    format!(
        "{STRIPE}\x1b[1;97m{LOGO}\x1b[0m \x1b[1;34m{BRANCH} main\x1b[0m \x1b[38;5;172m{TREE} hud-work\x1b[0m  \x1b[35m{CPU} opus-4.7\x1b[0m \x1b[36m{PROFILE} fast\x1b[0m  {CTX} 196k/\x1b[2m1m\x1b[0m \x1b[32m▰\x1b[2m▱▱▱▱\x1b[0m  \x1b[2m↑1.2m ↓48k\x1b[0m  \x1b[32m$3.41\x1b[0m  \x1b[2m{DB} 92%  ✂ 23k\x1b[0m"
    )
}

/// H§6.4 example 1: compact, threshold 600k, main worktree.
fn example_1() -> String {
    format!(
        "{STRIPE}\x1b[1;97m{LOGO}\x1b[0m \x1b[1;34m{BRANCH} main\x1b[0m  \x1b[35m{CPU} opus-4.7\x1b[0m \x1b[36m{PROFILE} fast\x1b[0m  {CTX} 196k/\x1b[2m1m\x1b[0m \x1b[32m▰▰\x1b[2m▱▱▱\x1b[0m \x1b[2m600k  ↑1.2m ↓48k\x1b[0m  \x1b[32m$3.41\x1b[0m  \x1b[2m{DB} 92%  ✂ 23k\x1b[0m"
    )
}

/// H§6.4 example 3: compact, OP13 data, status data 100 s old.
fn example_3() -> String {
    format!(
        "{STRIPE}\x1b[1;97m{LOGO}\x1b[0m \x1b[1;34m{BRANCH} main\x1b[0m \x1b[38;5;172m{TREE} hud-work\x1b[0m  \x1b[2m{CPU} opus-4.7\x1b[0m \x1b[36m{PROFILE} fast\x1b[0m  \x1b[2m{CTX} 196k/1m ▰▱▱▱▱  ↑1.2m ↓48k  $3.41  {DB} 92%  ✂ 23k  stale\x1b[0m"
    )
}

// ---- fixtures ----

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden");

fn golden(name: &str) -> String {
    let path = format!("{DIR}/{name}.ansi");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn fixture_json(name: &str) -> Value {
    let path = format!("{DIR}/{name}.json");
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

/// The fixture inputs as the data of one render: the status reply, its age, the stdin `effort`, the git result, the
/// trimmed count, `ZYGO_WORK` and the profile of `view.json`.
fn data(v: &Value) -> HudData {
    let text = |x: &Value| x.as_str().map(str::to_string);
    let count = |x: &Value| x.as_u64().map(|n| n as u32);
    HudData {
        status: Some(serde_json::from_value(v["status"].clone()).unwrap()),
        stale: v["status_age_s"].as_u64().unwrap() > 90,
        outcome: Outcome::Ok,
        work: text(&v["env"]["ZYGO_WORK"]),
        worktree: text(&v["git"]["worktree"]),
        ahead: count(&v["git"]["ahead"]),
        behind: count(&v["git"]["behind"]),
        branch: text(&v["git"]["branch"]),
        profile: text(&v["view"]["profile"]),
        effort: text(&v["stdin"]["effort"]),
        trimmed_bytes: v["trimmed_bytes"].as_u64(),
        quota: None,
        quota_five_left: None,
        phase: None,
        member_name: None,
        unread: None,
        run_time: None,
        team_host: None,
        update: None,
        client_update: None,
        plan: None,
        ambiguous: None,
        report: None,
        now: 0,
        // The fixture renders run inside an execute run, so line 2 shows when it has content (SL§6.8, L§6.12).
        in_run: true,
        test_line2: None,
        plugins: Vec::new(),
        plugin_lines: Vec::new(),
        plugins_missing: false,
        view: None,
    }
}

/// The OP13 data (H§14 #3).
fn op13() -> HudData {
    data(&fixture_json("fixture"))
}

fn width_all() -> HudData {
    data(&fixture_json("width-all"))
}

/// The fixture environment with `extra` on top; an empty value in `extra` removes the key.
fn env_of(v: &Value, extra: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> + use<> {
    let mut vars: Vec<(String, String)> = v["env"].as_object().unwrap().iter().map(|(k, x)| (k.clone(), x.as_str().unwrap().to_string())).collect();
    for (k, x) in extra {
        vars.retain(|(have, _)| have != k);
        if !x.is_empty() {
            vars.push((k.to_string(), x.to_string()));
        }
    }
    move |key: &str| vars.iter().find(|(k, _)| k == key).map(|(_, x)| OsString::from(x))
}

fn vars(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
    move |key: &str| pairs.iter().find(|(k, _)| *k == key).map(|(_, x)| OsString::from(x))
}

fn no_tty() -> Option<u16> {
    None
}

/// A render environment from an `env` closure, with no terminal probe (a test run can have a real `/dev/tty`).
fn renv_from(env: &dyn Fn(&str) -> Option<OsString>) -> RenderEnv {
    RenderEnv { icons: icon_set(env), color: color_mode(env), width: status_width(env, &no_tty), force_panic: false }
}

fn renv(icons: IconSet, color: ColorMode, width: u16) -> RenderEnv {
    RenderEnv { icons, color, width, force_panic: false }
}

fn nerd() -> RenderEnv {
    renv(IconSet::Nerd, ColorMode::Ansi256, 200)
}

/// Nerd icons, no color, width 200: the text of a row.
fn text_env() -> RenderEnv {
    renv(IconSet::Nerd, ColorMode::Off, 200)
}

fn status(d: &mut HudData) -> &mut SessionStatus {
    d.status.as_mut().unwrap()
}

/// OP13 data with a change to its status.
fn with(f: impl FnOnce(&mut SessionStatus)) -> HudData {
    let mut d = op13();
    f(status(&mut d));
    d
}

fn compact_text(d: &HudData) -> String {
    render(d, &text_env())
}

// ---- a small VT parser (H§14 #3, S1) ----

/// (intensity, foreground): intensity 0 normal, 1 bold, 2 dim; foreground `None` default, a 16-color code, or
/// 1000 + n for `38;5;n`.
type Sty = (u8, Option<u16>);

/// The screen that `s` draws: (row, cell, character, style). A space has no foreground to show, so its style is the
/// empty one.
fn grid(s: &str) -> Vec<(usize, usize, char, Sty)> {
    let (mut out, mut row, mut col, mut sty): (Vec<_>, usize, usize, Sty) = (Vec::new(), 0, 0, (0, None));
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\x1b' => {
                assert_eq!(it.next(), Some('['), "only CSI sequences: {s:?}");
                let mut params = String::new();
                loop {
                    match it.next().expect("an unfinished escape") {
                        'm' => break,
                        p if p.is_ascii_digit() || p == ';' => params.push(p),
                        other => panic!("not an SGR sequence: {other:?} in {s:?}"),
                    }
                }
                let codes: Vec<u16> = params.split(';').map(|p| if p.is_empty() { 0 } else { p.parse().unwrap() }).collect();
                let mut i = 0;
                while i < codes.len() {
                    match codes[i] {
                        0 => sty = (0, None),
                        1 => sty.0 = 1,
                        2 => sty.0 = 2,
                        22 => sty.0 = 0,
                        39 => sty.1 = None,
                        n @ (30..=37 | 90..=97) => sty.1 = Some(n),
                        38 => {
                            assert_eq!(codes[i + 1], 5, "only 38;5;n: {s:?}");
                            sty.1 = Some(1000 + codes[i + 2]);
                            i += 2;
                        }
                        n => panic!("SGR code {n} in {s:?}"),
                    }
                    i += 1;
                }
            }
            '\n' => {
                row += 1;
                col = 0;
            }
            c => {
                out.push((row, col, c, if c == ' ' { (0, None) } else { sty }));
                col += cells(&c.to_string());
            }
        }
    }
    out
}

/// The text of `s` with every SGR sequence removed.
fn strip(s: &str) -> String {
    grid(s)
        .iter()
        .fold((String::new(), 0), |(mut t, row), cell| {
            if cell.0 != row {
                t.push('\n');
            }
            t.push(cell.2);
            (t, cell.0)
        })
        .0
}

#[test]
fn the_vt_parser_reads_styles_and_cells() {
    let g = grid("\x1b[1;34m\u{e0a0} a\x1b[0m \x1b[38;5;172mb\x1b[2mc\x1b[0m\nd");
    assert_eq!(
        g,
        vec![
            (0, 0, '\u{e0a0}', (1, Some(34))),
            (0, 2, ' ', (0, None)),
            (0, 3, 'a', (1, Some(34))),
            (0, 4, ' ', (0, None)),
            (0, 5, 'b', (0, Some(1172))),
            (0, 6, 'c', (2, Some(1172))),
            (1, 0, 'd', (0, None)),
        ]
    );
    assert_eq!(strip("\x1b[31ma\x1b[0m b\nc"), "a b\nc");
}

// ---- H§14 #1: golden files ----

#[test]
fn h14_01_golden_files_hold_each_render_byte_for_byte() {
    let v = fixture_json("fixture");
    let d = data(&v);
    let mut seen = 0;
    for (font, icons_name) in [("1", "nerd"), ("0", "plain")] {
        for (no_color, color_name) in [("", "color"), ("1", "nocolor")] {
            let env = env_of(&v, &[("ZYGO_NERD_FONT", font), ("NO_COLOR", no_color)]);
            let name = format!("compact-{icons_name}-{color_name}");
            assert_eq!(render(&d, &renv_from(&env)), golden(&name), "{name}");
            seen += 1;
        }
    }
    assert_eq!(seen, 4);
    // The Nerd color file is the `printf` bytes of H§6.3.
    assert_eq!(golden("compact-nerd-color"), op13_compact());
}

// ---- H§14 #2: row starts ----

#[test]
fn h14_02_rows_start_with_the_stripe_then_the_logo_or_its_reflection() {
    let d = op13();
    let logo = format!("\x1b[1;97m{LOGO}\x1b[0m");
    let column = |row: &str, mark: &str| cells(&strip(&row[..row.find(mark).unwrap_or_else(|| panic!("{mark:?} in {row:?}"))]));

    let compact = render(&d, &nerd());
    assert!(!compact.contains('\n'));
    assert!(compact.starts_with("\x1b[31m▌\x1b[33m▌\x1b[36m▌\x1b[0m "), "{compact:?}");
    assert!(compact.contains(&logo));
    assert!(!compact.contains(REFLECTION));
    assert_eq!(column(&compact, &logo), 4);

    // Plain set: plain logo.
    let plain = render(&d, &renv(IconSet::Plain, ColorMode::Ansi256, 200));
    assert!(plain.contains("\x1b[1;97mzygo\x1b[0m"), "{plain:?}");
    assert!(!plain.contains(REFLECTION) && !plain.contains(LOGO));

    // `NO_COLOR=1`: no escape byte and no stripe.
    let v = fixture_json("fixture");
    for font in ["1", "0"] {
        let env = env_of(&v, &[("NO_COLOR", "1"), ("ZYGO_NERD_FONT", font)]);
        let out = render(&d, &renv_from(&env));
        assert!(!out.contains('\x1b') && !out.contains('▌'), "{out:?}");
        let start = if font == "1" { LOGO } else { "zygo" };
        assert!(out.starts_with(start), "{out:?}");
    }
    // The reflection on line 2: `twoline_test_line2_gives_line_1_then_the_head_and_the_text`.
}

// ---- SL§6.2: two lines (SL§13 items 1 and 4) ----

/// The four cases of the golden files: (golden name, render environment), from the fixture environment.
fn four_cases() -> Vec<(String, RenderEnv)> {
    let v = fixture_json("fixture");
    let mut out = Vec::new();
    for (font, icons_name) in [("1", "nerd"), ("0", "plain")] {
        for (no_color, color_name) in [("", "color"), ("1", "nocolor")] {
            let env = env_of(&v, &[("ZYGO_NERD_FONT", font), ("NO_COLOR", no_color)]);
            out.push((format!("compact-{icons_name}-{color_name}"), renv_from(&env)));
        }
    }
    out
}

#[test] // SL§13 item 4: no line 2 content, no `\n`
fn twoline_no_line2_content_gives_one_line() {
    for (name, env) in four_cases() {
        for line2 in [None, Some(String::new())] {
            let out = render(&HudData { test_line2: line2.clone(), ..op13() }, &env);
            assert!(!out.contains('\n'), "{name} {line2:?}: {out:?}");
            assert_eq!(out, golden(&name), "{name} {line2:?}");
        }
    }
}

#[test] // SL§6.2, SL-D3, SL§13 items 1 and 4: line 1 unchanged, then `\n`, the head and the text
fn twoline_test_line2_gives_line_1_then_the_head_and_the_text() {
    let d = HudData { test_line2: Some("plan x".into()), ..op13() };
    let line2 = |name: &str| match name {
        "compact-nerd-color" => "\x1b[31m▌\x1b[33m▌\x1b[36m▌\x1b[0m \x1b[2;37mzʎƃo\x1b[0m plan x",
        "compact-plain-color" => "\x1b[31m▌\x1b[33m▌\x1b[36m▌\x1b[0m      plan x",
        "compact-nerd-nocolor" => "zʎƃo plan x",
        "compact-plain-nocolor" => "     plan x",
        other => panic!("{other}"),
    };
    let cases = four_cases();
    assert_eq!(cases.len(), 4);
    for (name, env) in cases {
        let out = render(&d, &env);
        assert_eq!(out, format!("{}\n{}", golden(&name), line2(&name)), "{name}");
        assert_eq!(out.matches('\n').count(), 1, "{name}");
    }
    // The reflection is `REFLECTION`; it starts in the column of the logo (after the stripe and one space).
    assert!(line2("compact-nerd-color").contains(&format!("\x1b[2;37m{REFLECTION}\x1b[0m")));
    let lines: Vec<String> = strip(&render(&d, &nerd())).split('\n').map(str::to_string).collect();
    assert_eq!(lines[1].find(REFLECTION).map(|i| cells(&lines[1][..i])), lines[0].find(LOGO).map(|i| cells(&lines[0][..i])));
}

#[test] // SL§6.8, L§6.12: outside an execute run the HUD is line 1 only, byte for byte the golden, with any `line2`
fn twoline_outside_a_run_gives_line_1_only() {
    let d = HudData { test_line2: Some("plan x".into()), in_run: false, ..op13() };
    for (name, env) in four_cases() {
        for line2 in [None, Some(true), Some(false)] {
            let s = Settings { line2, ..Default::default() };
            assert_eq!(zygo_hooks::statusline::render::render(&d, &env, &s), golden(&name), "{name} {line2:?}");
        }
    }
}

#[test] // H-C6: the line 2 text is escaped
fn twoline_line2_text_is_escaped() {
    let raw = "a\x1b[31mb";
    let d = HudData { test_line2: Some(raw.into()), ..op13() };
    let out = render(&d, &text_env());
    assert!(!out.contains('\x1b'), "{out:?}");
    let (_, line2) = out.split_once('\n').unwrap();
    assert_eq!(line2, format!("{REFLECTION} {}", zygo_core::esc(raw)));
}

#[test] // SL§6.1 rule 3: `model` never holds the effort; `effort` is not in `LINE_1`
fn twoline_model_holds_no_effort() {
    let d = HudData { effort: Some("high".into()), ..op13() };
    for (name, env) in four_cases() {
        let out = render(&d, &env);
        assert!(!out.contains(" · ") && !out.contains("high"), "{name}: {out:?}");
    }
}

#[test] // SL§6.1 rule 5: one text form for each segment
fn twoline_text_forms_are_the_compact_forms() {
    let d = HudData { trimmed_bytes: Some(92_160), update: Some("0.5.0".into()), ..op13() };
    let out = render(&d, &text_env());
    let cache = format!("{DB} 92%");
    for want in ["↑1.2m ↓48k", cache.as_str(), "✂ 23k", "* update 0.5.0"] {
        assert!(out.contains(want), "{want:?} in {out:?}");
    }
    assert_eq!(out.chars().filter(|c| matches!(c, '▰' | '▱')).count(), 5, "{out:?}");
    for gone in ["in  ", "cache 92%", "trimmed", " tok", "— run zygo update"] {
        assert!(!out.contains(gone), "{gone:?} in {out:?}");
    }
}

// ---- H§14 #3: the OP13 mockups ----

#[test]
fn h14_03_op13_data_draws_the_screen_of_the_two_printf_commands() {
    let d = op13();
    assert_eq!(grid(&render(&d, &nerd())), grid(&op13_compact()));
    // OP14: no dirty mark.
    assert!(!render(&d, &nerd()).contains('●'));
}

// ---- H§14 #4: emission examples 1 and 3 ----

/// Example 1 data: OP13 with a threshold of 600k, in the main worktree.
fn threshold_case() -> HudData {
    let mut d = with(|s| {
        s.threshold = Some(600_000);
        s.effective_window = Some(600_000);
    });
    d.worktree = None;
    d
}

/// Example 3 data: OP13 with status data 100 s old.
fn stale_case() -> HudData {
    HudData { stale: true, ..op13() }
}

#[test]
fn h14_04_emission_examples_1_and_3_are_golden() {
    let one = render(&threshold_case(), &nerd());
    assert_eq!(golden("example-1-threshold"), example_1());
    assert_eq!(grid(&one), grid(&example_1()));
    assert_eq!(one, golden("example-1-threshold"));

    let three = render(&stale_case(), &nerd());
    assert_eq!(golden("example-3-stale"), example_3());
    assert_eq!(grid(&three), grid(&example_3()));
    assert_eq!(three, golden("example-3-stale"));
    // The emitter's transitions and gap absorption have their unit test in `statusline::render` (`--lib`).
}

// ---- H§14 #8: ctx and threshold (render part) ----

#[test]
fn h14_08_ctx_numbers_bar_and_threshold_mark() {
    // Model window 1,000,000, used 196,000, no threshold.
    let none = compact_text(&op13());
    assert!(none.contains(&format!("{CTX} 196k/1m ▰▱▱▱▱")) && !none.contains("600k"), "{none}");
    // A threshold below the window.
    let set = with(|s| (s.threshold, s.effective_window) = (Some(600_000), Some(600_000)));
    assert!(compact_text(&set).contains(&format!("{CTX} 196k/1m ▰▰▱▱▱ 600k  ")), "{}", compact_text(&set));
    // Override `off`.
    let off = with(|s| s.compact = Some(WindowArg::Off));
    assert!(compact_text(&off).contains(&format!("{CTX} 196k/1m ▰▱▱▱▱ off  ")), "{}", compact_text(&off));
    // A threshold that is not below the window.
    let at = with(|s| (s.threshold, s.effective_window) = (Some(1_000_000), Some(1_000_000)));
    assert!(!compact_text(&at).contains("600k") && compact_text(&at).contains(&format!("{CTX} 196k/1m ▰▱▱▱▱")));
    // H§6.6, FIX-15: ctx numbers in the `b` range.
    let big = with(|s| {
        (s.context_window, s.effective_window, s.threshold, s.used_context) = (Some(2_000_000_000), Some(2_000_000_000), None, Some(1_250_000_000));
    });
    assert!(compact_text(&big).contains(&format!("{CTX} 1.2b/2b ")), "{}", compact_text(&big));

    // Safety only: window 200,000, `effective_window` 180,000, no `threshold`, used 90,000 → no mark, fraction 0.5.
    let safety = with(|s| {
        (s.context_window, s.effective_window, s.threshold, s.used_context) = (Some(200_000), Some(180_000), None, Some(90_000));
    });
    assert!(compact_text(&safety).contains(&format!("{CTX} 90k/200k ▰▰▰▱▱")), "{}", compact_text(&safety));
    assert!(!compact_text(&safety).contains("600k"));

    // Model window unknown: `󰍛 196k/-`, no bar, no percent, no numeric mark.
    let unknown = with(|s| (s.context_window, s.effective_window, s.threshold) = (None, None, Some(600_000)));
    assert!(compact_text(&unknown).contains(&format!("{CTX} 196k/-  ↑1.2m")), "{}", compact_text(&unknown));
    let out = compact_text(&unknown);
    assert!(!out.contains('▰') && !out.contains('▱') && !out.contains("20%"), "{out}");
    // Window unknown with `compact = off`.
    let unknown_off = with(|s| (s.context_window, s.effective_window, s.compact) = (None, None, Some(WindowArg::Off)));
    assert!(compact_text(&unknown_off).contains(&format!("{CTX} 196k/- off  ")), "{}", compact_text(&unknown_off));

    // `used_context` unknown: `󰍛 -/1m`, no bar, no percent.
    let unused = with(|s| s.used_context = None);
    let out = compact_text(&unused);
    assert!(out.contains(&format!("{CTX} -/1m  ")), "{out}");
    assert!(!out.contains('▰') && !out.contains('▱'), "{out}");
    // Window known: the line never holds `/-`.
    for d in [op13(), set, off, at, safety, unused] {
        assert!(!compact_text(&d).contains("/-"));
    }

    // Soft 190,000 with safety 180,000 on a 200,000 window: the status has `threshold` 180,000.
    let clamped = with(|s| (s.context_window, s.effective_window, s.threshold) = (Some(200_000), Some(180_000), Some(180_000)));
    assert!(compact_text(&clamped).contains(&format!("{CTX} 196k/200k ▰▰▰▰▰ 180k  ")), "{}", compact_text(&clamped));

    // `[1m]` on a 200k model: `context_window` 200,000, `effective_window` 180,000, used 150,000 → 150/180.
    let one_m = with(|s| {
        (s.context_window, s.effective_window, s.threshold, s.used_context) = (Some(200_000), Some(180_000), None, Some(150_000));
    });
    assert!(compact_text(&one_m).contains(&format!("{CTX} 150k/200k ▰▰▰▰▱  ")), "{}", compact_text(&one_m));
    assert!(render(&one_m, &nerd()).contains("\x1b[33m▰▰▰▰\x1b[2m▱\x1b[0m"));

    // The window number is dim; `used/` has the terminal default (H§6.4).
    assert!(render(&op13(), &nerd()).contains(&format!("\x1b[0m  {CTX} 196k/\x1b[2m1m\x1b[0m ")));
    // The plain set marks the threshold with U+25BC.
    let plain = render(&threshold_case(), &renv(IconSet::Plain, ColorMode::Off, 200));
    assert!(plain.contains("◔ 196k/1m ■■□□□ 600k  "), "{plain}");
}

// ---- H§14 #9: bar ----

#[test]
fn h14_09_bar_colors_and_fill() {
    let used = |n: u64| with(|s| s.used_context = Some(n));
    // Fractions 0.59, 0.60, 0.84, 0.85 of a 1m window.
    for (n, sgr) in [(590_000, "32"), (600_000, "33"), (840_000, "33"), (850_000, "31")] {
        let out = render(&used(n), &nerd());
        assert!(out.contains(&format!("\x1b[{sgr}m▰")), "{n} {sgr}: {out:?}");
        assert_eq!(out.matches("m▰").count(), 1, "{out:?}");
    }
    // 20 %: 1 of 5, as OP13.
    assert!(compact_text(&op13()).contains(" ▰▱▱▱▱  "));
    assert!(render(&op13(), &nerd()).contains("\x1b[32m▰\x1b[2m▱▱▱▱\x1b[0m"));
    // One token: one cell.
    assert!(compact_text(&used(1)).contains(&format!("{CTX} 1/1m ▰▱▱▱▱  ")), "{}", compact_text(&used(1)));
    // No token: no filled cell; the empty cells are dim with the default foreground.
    // The window number, the cells and the tokens are then one dim run (gap absorption).
    assert!(render(&used(0), &nerd()).contains(&format!("{CTX} 0/\x1b[2m1m ▱▱▱▱▱  ↑1.2m ↓48k\x1b[0m  ")), "{:?}", render(&used(0), &nerd()));
    // Used above the threshold: every cell, red.
    let over = with(|s| (s.threshold, s.effective_window, s.used_context) = (Some(600_000), Some(600_000), Some(700_000)));
    assert!(compact_text(&over).contains(" ▰▰▰▰▰ 600k"), "{}", compact_text(&over));
    assert!(render(&over, &nerd()).contains("\x1b[31m▰▰▰▰▰\x1b[0m \x1b[2m600k"), "{:?}", render(&over, &nerd()));
    // AU17: threshold 600k and used 300k is a fraction of 0.5, not 0.3.
    let half = with(|s| (s.threshold, s.effective_window, s.used_context) = (Some(600_000), Some(600_000), Some(300_000)));
    assert!(compact_text(&half).contains(&format!("{CTX} 300k/1m ▰▰▰▱▱ 600k")), "{}", compact_text(&half));
    // The plain set draws the bar with U+25A0 and U+25A1.
    assert!(render(&op13(), &renv(IconSet::Plain, ColorMode::Off, 200)).contains(" ■□□□□  "));
}

// ---- H§14 #10: spend format ----

#[test]
fn h14_10_spend_format() {
    let plain = |usd: f64| spend_text(Some(usd), Some(false), Some(1), Some(1)).unwrap();
    for (usd, want) in [(3.414, "$3.41"), (99.994, "$99.99"), (99.996, "$100"), (0.004, "<$0.01"), (0.005, "$0.01"), (0.0, "$0.00")] {
        assert_eq!(plain(usd), want, "{usd}");
    }
    assert_eq!(plain(123.456), "$123");
    assert_eq!(plain(100.0), "$100");
    assert_eq!(plain(3.41), "$3.41");
    // The HUD prints the same text in SGR `32`.
    assert!(render(&with(|s| s.spend_usd = Some(3.414)), &nerd()).contains("\x1b[32m$3.41\x1b[0m"));
    assert!(compact_text(&with(|s| s.spend_usd = Some(99.996))).contains("  $100  "));
}

// ---- H§14 #12: price sanity (render part) ----

#[test]
fn h14_12_spend_above_99999_has_a_fixed_form() {
    assert_eq!(spend_text(Some(123_456.0), None, Some(3), Some(3)).as_deref(), Some(">$99999"));
    assert_eq!(spend_text(Some(99_999.0), None, Some(3), Some(3)).as_deref(), Some("$99999"));
    assert_eq!(spend_text(Some(f64::INFINITY), None, Some(3), Some(3)).as_deref(), Some(">$99999"));
    let big = with(|s| s.spend_usd = Some(123_456.0));
    assert!(compact_text(&big).contains("  >$99999  "), "{}", compact_text(&big));
    assert!(render(&big, &nerd()).contains("\x1b[32m>$99999\x1b[0m"));
    // A sum that is not a number is not a price.
    assert_eq!(spend_text(Some(f64::NAN), None, Some(3), Some(3)).as_deref(), Some("$?"));
    assert_eq!(spend_text(Some(-1.0), None, Some(3), Some(3)).as_deref(), Some("$?"));
}

// ---- H§14 #20: compact width fit; width sources ----

#[test]
fn h14_20_compact_drops_segments_in_order_and_width_sources() {
    let v = fixture_json("width-all");
    let d = data(&v);
    let head = format!("▌▌▌ {LOGO}");
    let (work, tree) = (format!(" {BRANCH} main"), format!(" {TREE} hud-work"));
    let (model, profile) = (format!("{CPU} opus-4.7"), format!("{PROFILE} fast"));
    let (ctx, bar, mark, tokens, spend) = ("\u{f035b} 196k/1m", "▰▰▱▱▱", "600k", "↑1.2m ↓48k", "$3.41");
    let (cache, trimmed) = (format!("{DB} 92%"), "✂ 23k");
    // One step per segment, in the H§6.7 order.
    let steps = [
        ("all", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar} {mark}  {tokens}  {spend}  {cache}  {trimmed}  stale")),
        ("trimmed", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar} {mark}  {tokens}  {spend}  {cache}  stale")),
        ("cache", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar} {mark}  {tokens}  {spend}  stale")),
        ("tokens", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar} {mark}  {spend}  stale")),
        ("threshold", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar}  {spend}  stale")),
        ("spend", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar}  stale")),
        ("profile", format!("{head}{work}{tree}  {model}  {ctx} {bar}  stale")),
        ("model", format!("{head}{work}{tree}  {ctx} {bar}  stale")),
        ("bar cells", format!("{head}{work}{tree}  {ctx}  stale")),
        ("stale", format!("{head}{work}{tree}  {ctx}")),
        ("worktree", format!("{head}{work}  {ctx}")),
        ("ctx numbers", format!("{head}{work}")),
    ];
    // The row for `COLUMNS` = n (H§6.7: W = n - 4).
    let cols = |n: usize| {
        let columns = n.to_string();
        let env = env_of(&v, &[("COLUMNS", columns.as_str())]);
        strip(&render(&d, &renv_from(&env)))
    };
    // The row for the fit width w.
    let at = |w: usize| cols(w + usize::from(STATUS_INDENT + STATUS_RIGHT_GAP));
    assert_eq!(cells(&steps[0].1), 113);
    assert_eq!(cols(200), steps[0].1);
    // PH4: the status area is 4 cells narrower than the terminal: the 113-cell row needs `COLUMNS` 117.
    assert_eq!(cols(117), steps[0].1);
    assert_eq!(cols(116), steps[1].1);
    for pair in steps.windows(2) {
        let (before, (name, after)) = (&pair[0].1, &pair[1]);
        // The row before this step still fits at its own width; one cell less drops exactly this segment.
        assert_eq!(&at(cells(before)), before, "before {name}");
        assert_eq!(&at(cells(before) - 1), after, "{name}");
    }
    // `COLUMNS=20`: stripe, logo, work item; 16 cells.
    assert_eq!(cols(20), format!("▌▌▌ {LOGO} {BRANCH} main"));
    assert_eq!(cells(&cols(20)), 16);
    // Below that the work item goes last; the stripe and the logo stay, and the row is printed as it is.
    assert_eq!(strip(&render(&d, &renv(IconSet::Nerd, ColorMode::Ansi256, 15))), head);
    assert_eq!(strip(&render(&d, &renv(IconSet::Nerd, ColorMode::Ansi256, 1))), head);

    // The phase stays at every `COLUMNS`; so do the stripe and the logo.
    let draining = HudData { phase: Some("draining".into()), ..data(&v) };
    for columns in [200, 115, 100, 80, 60, 40, 30, 20] {
        let env = env_of(&v, &[("COLUMNS", columns.to_string().as_str())]);
        let out = strip(&render(&draining, &renv_from(&env)));
        assert!(out.starts_with(&format!("{head} {TMUX} draining")), "{columns}: {out}");
        assert!(cols(columns).starts_with(&head), "{columns}");
    }
    let env = env_of(&v, &[("COLUMNS", "20")]);
    assert_eq!(strip(&render(&draining, &renv_from(&env))), format!("{head} {TMUX} draining"));
    // `offline` is never removed.
    let offline = HudData { status: None, outcome: Outcome::Offline, ..data(&v) };
    assert_eq!(strip(&render(&offline, &renv(IconSet::Nerd, ColorMode::Ansi256, 20))), format!("{head}  offline"));

    // Width sources: `/dev/tty`, then `COLUMNS`, then 120; a value outside 20 to 1000 is skipped.
    let tty = |n: u16| move || Some(n);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "110")]), &tty(90)), 90);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "110")]), &no_tty), 110);
    assert_eq!(terminal_width(&vars(&[]), &no_tty), 120);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "110")]), &tty(5)), 110);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "110")]), &tty(5000)), 110);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "5")]), &tty(90)), 90);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "5")]), &no_tty), 120);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "5000")]), &no_tty), 120);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "abc")]), &no_tty), 120);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "")]), &no_tty), 120);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "5")]), &tty(5000)), 120);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "20")]), &tty(19)), 20);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "1001")]), &tty(1000)), 1000);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "1000")]), &tty(1001)), 1000);
}

/// H§6.7, PH4 (P-HUD-1 on Claude Code 2.1.330): the status area starts 2 cells in and ends 2 cells before the right
/// edge, so W is the terminal width less 4. With no source, W stays 120. The terminal width does not change.
#[test]
fn ph4_status_width_is_the_terminal_less_the_margins() {
    assert_eq!((STATUS_INDENT, STATUS_RIGHT_GAP), (2, 2));
    let tty = |n: u16| move || Some(n);
    assert_eq!(status_width(&vars(&[("COLUMNS", "110")]), &tty(90)), 86);
    assert_eq!(status_width(&vars(&[("COLUMNS", "110")]), &no_tty), 106);
    assert_eq!(status_width(&vars(&[]), &no_tty), 120);
    assert_eq!(status_width(&vars(&[("COLUMNS", "5")]), &tty(5000)), 120);
    assert_eq!(status_width(&vars(&[("COLUMNS", "abc")]), &no_tty), 120);
    assert_eq!(status_width(&vars(&[("COLUMNS", "20")]), &tty(19)), 16);
    assert_eq!(status_width(&vars(&[("COLUMNS", "1001")]), &tty(1000)), 996);
    assert_eq!(terminal_width(&vars(&[("COLUMNS", "110")]), &no_tty), 110);
}

// ---- H§14 #31: icon set ----

#[test]
fn h14_31_icon_set_selection() {
    assert_eq!(icon_set(&vars(&[("ZYGO_NERD_FONT", "0")])), IconSet::Plain);
    assert_eq!(icon_set(&vars(&[("ZYGO_NERD_FONT", "0"), ("TERM", "xterm-256color"), ("WT_SESSION", "x")])), IconSet::Plain);
    assert_eq!(icon_set(&vars(&[("ZYGO_NERD_FONT", "1"), ("TERM", "linux")])), IconSet::Nerd);
    assert_eq!(icon_set(&vars(&[("ZYGO_NERD_FONT", "1"), ("TERM", "dumb")])), IconSet::Nerd);
    // A Windows build with no `WT_SESSION`: `1` forces the Nerd set.
    assert_eq!(icon_set_on(&vars(&[("ZYGO_NERD_FONT", "1")]), true), IconSet::Nerd);
    // Unset: automatic.
    for windows in [false, true] {
        assert_eq!(icon_set_on(&vars(&[("TERM", "linux"), ("WT_SESSION", "x")]), windows), IconSet::Plain);
        assert_eq!(icon_set_on(&vars(&[("TERM", "dumb"), ("TERM_PROGRAM", "vscode")]), windows), IconSet::Plain);
    }
    assert_eq!(icon_set_on(&vars(&[]), true), IconSet::Plain);
    assert_eq!(icon_set_on(&vars(&[("TERM", "xterm-256color")]), true), IconSet::Plain);
    // Windows: `WT_SESSION` and `TERM_PROGRAM` select no set (the PH8 and PH10 fallback, AU2 2026-11-22).
    assert_eq!(icon_set_on(&vars(&[("WT_SESSION", "x")]), true), IconSet::Plain);
    assert_eq!(icon_set_on(&vars(&[("TERM_PROGRAM", "vscode")]), true), IconSet::Plain);
    assert_eq!(icon_set_on(&vars(&[("WT_SESSION", "x"), ("TERM_PROGRAM", "vscode")]), true), IconSet::Plain);
    assert_eq!(icon_set_on(&vars(&[("WT_SESSION", "x"), ("TERM", "xterm-256color")]), true), IconSet::Plain);
    assert_eq!(icon_set_on(&vars(&[("ZYGO_NERD_FONT", "1"), ("WT_SESSION", "x")]), true), IconSet::Nerd);
    assert_eq!(icon_set_on(&vars(&[("ZYGO_NERD_FONT", "yes"), ("TERM_PROGRAM", "vscode")]), true), IconSet::Plain);
    assert_eq!(icon_set_on(&vars(&[("ZYGO_NERD_FONT", "0"), ("WT_SESSION", "x")]), true), IconSet::Plain);
    // Not Windows: the same variables give the old results.
    assert_eq!(icon_set_on(&vars(&[("WT_SESSION", "x")]), false), IconSet::Nerd);
    assert_eq!(icon_set_on(&vars(&[("TERM_PROGRAM", "vscode")]), false), IconSet::Nerd);
    assert_eq!(icon_set_on(&vars(&[("WT_SESSION", "x"), ("TERM_PROGRAM", "vscode")]), false), IconSet::Nerd);
    assert_eq!(icon_set_on(&vars(&[("ZYGO_NERD_FONT", "yes"), ("TERM_PROGRAM", "vscode")]), false), IconSet::Nerd);
    assert_eq!(icon_set_on(&vars(&[]), false), IconSet::Nerd);
    assert_eq!(icon_set_on(&vars(&[("TERM", "xterm-256color")]), false), IconSet::Nerd);
    // Any other value: the automatic rules.
    assert_eq!(icon_set_on(&vars(&[("ZYGO_NERD_FONT", "yes"), ("TERM", "linux")]), false), IconSet::Plain);
    assert_eq!(icon_set_on(&vars(&[("ZYGO_NERD_FONT", "yes"), ("TERM", "xterm")]), false), IconSet::Nerd);
    assert_eq!(icon_set_on(&vars(&[("ZYGO_NERD_FONT", "yes")]), true), IconSet::Plain);
    assert_eq!(icon_set_on(&vars(&[("ZYGO_NERD_FONT", "")]), false), IconSet::Nerd);
    // `icon_set` is the rule for this build: on Windows the terminal variables give the plain set.
    for env in [vars(&[]), vars(&[("TERM", "linux")]), vars(&[("WT_SESSION", "x")]), vars(&[("TERM_PROGRAM", "vscode")])] {
        assert_eq!(icon_set(&env), icon_set_on(&env, cfg!(windows)));
    }
    let terminal = vars(&[("WT_SESSION", "x"), ("TERM_PROGRAM", "vscode")]);
    assert_eq!(icon_set(&terminal), if cfg!(windows) { IconSet::Plain } else { IconSet::Nerd });
    // `NO_COLOR=1` alone removes color only: Nerd icons, no escapes.
    let quiet = vars(&[("NO_COLOR", "1")]);
    assert_eq!((icon_set_on(&quiet, false), color_mode(&quiet)), (IconSet::Nerd, ColorMode::Off));
    let out = render(&op13(), &renv(icon_set_on(&quiet, false), color_mode(&quiet), 200));
    assert!(out.contains(BRANCH) && out.contains(DB) && out.contains(LOGO) && !out.contains('\x1b'), "{out:?}");
    // The render follows the set.
    let plain = render(&op13(), &renv(icon_set(&vars(&[("ZYGO_NERD_FONT", "0")])), ColorMode::Off, 200));
    assert_eq!(plain, golden("compact-plain-nocolor"));
    assert!(plain.chars().all(|c| !matches!(c as u32, 0xE000..=0xF8FF | 0xF0000..=0x10FFFF)), "{plain:?}");
}

// ---- contract: environment, colors, seams ----

#[test]
fn color_mode_follows_no_color_and_au23() {
    assert_eq!(color_mode(&vars(&[("NO_COLOR", "1"), ("COLORTERM", "truecolor")])), ColorMode::Off);
    assert_eq!(color_mode(&vars(&[("NO_COLOR", ""), ("COLORTERM", "truecolor")])), ColorMode::Ansi256);
    assert_eq!(color_mode(&vars(&[("COLORTERM", "24bit")])), ColorMode::Ansi256);
    assert_eq!(color_mode(&vars(&[("TERM", "screen-256color")])), ColorMode::Ansi256);
    assert_eq!(color_mode(&vars(&[("WT_SESSION", "x")])), ColorMode::Ansi256);
    assert_eq!(color_mode(&vars(&[("TERM", "xterm")])), ColorMode::Ansi16);
    assert_eq!(color_mode(&vars(&[("TERM", "xterm"), ("COLORTERM", "yes")])), ColorMode::Ansi16);
    assert_eq!(color_mode(&vars(&[])), ColorMode::Ansi16);
    // The worktree: 172 with 256 colors, yellow with 16.
    let v = fixture_json("fixture");
    let rich = render(&op13(), &renv_from(&env_of(&v, &[("TERM", "xterm")])));
    assert!(rich.contains(&format!("\x1b[38;5;172m{TREE} hud-work\x1b[0m")), "{rich:?}");
    let basic = render(&op13(), &renv_from(&env_of(&v, &[("TERM", "xterm"), ("COLORTERM", "")])));
    assert!(basic.contains(&format!("\x1b[33m{TREE} hud-work\x1b[0m")) && !basic.contains("38;5"), "{basic:?}");
}

#[test]
fn from_env_reads_everything_through_its_closure() {
    let env = vars(&[("ZYGO_NERD_FONT", "0"), ("NO_COLOR", "1"), ("COLUMNS", "77"), ("ZYGO_TEST_RENDER_PANIC", "0")]);
    let e = RenderEnv::from_env(&env, &Settings::default());
    assert_eq!((e.icons, e.color, e.force_panic), (IconSet::Plain, ColorMode::Off, false));
    // The width is the terminal's (when the test run has one), else COLUMNS, less 4 (H§6.7).
    assert!((16..=996).contains(&e.width));
    assert!(RenderEnv::from_env(&vars(&[("ZYGO_TEST_RENDER_PANIC", "1")]), &Settings::default()).force_panic);
    assert!(!RenderEnv::from_env(&vars(&[]), &Settings::default()).force_panic);
    assert!(!RenderEnv::from_env(&vars(&[("ZYGO_TEST_RENDER_PANIC", "true")]), &Settings::default()).force_panic);
}

#[test]
fn the_forced_panic_seam_panics_in_render() {
    let env = RenderEnv::from_env(&vars(&[("ZYGO_TEST_RENDER_PANIC", "1")]), &Settings::default());
    let d = op13();
    assert!(std::panic::catch_unwind(|| render(&d, &env)).is_err());
    // Without the seam the same data renders.
    assert_eq!(render(&d, &RenderEnv { force_panic: false, ..nerd() }), op13_compact());
}

#[test]
fn the_glyph_table_names_each_icon_of_a_set() {
    let table = |set| glyphs(set).iter().copied().collect::<std::collections::BTreeMap<_, _>>();
    let (n, p) = (table(IconSet::Nerd), table(IconSet::Plain));
    assert_eq!(n.keys().collect::<Vec<_>>(), p.keys().collect::<Vec<_>>());
    assert_eq!(n.len(), glyphs(IconSet::Nerd).len(), "no name twice");
    for (name, nerd, plain) in [
        ("stripe", "▌", "▌"),
        ("logo", LOGO, "zygo"),
        ("reflection", REFLECTION, ""),
        ("tmux", TMUX, "▣"),
        ("mail", "\u{2709}", "✉"),
        ("branch", BRANCH, ""),
        ("github", "\u{f408}", ""),
        ("work-graph", "◆", "♦"),
        ("bead", "\u{f41b}", "○"),
        ("worktree", TREE, "⌂"),
        ("ahead", "↑", "↑"),
        ("behind", "↓", "↓"),
        ("model", CPU, ""),
        ("profile", PROFILE, "≡"),
        ("ctx", CTX, "◔"),
        ("bar-filled", "▰", "■"),
        ("bar-empty", "▱", "□"),
        ("notional", "≈", "≈"),
        ("cache", DB, "↺"),
        ("trimmed", "✂", "✂"),
        ("clock", CLOCK, "◷"),
        ("truncation", "…", "…"),
    ] {
        assert_eq!((n[name], p[name]), (nerd, plain), "{name}");
    }
    assert_eq!(n.len(), 22);
}

// ---- segments ----

fn worked(work: &str, branch: Option<&str>) -> HudData {
    HudData { work: Some(work.into()), branch: branch.map(str::to_string), worktree: None, ..op13() }
}

/// The compact row up to the model group.
fn first_group(d: &HudData, env: &RenderEnv) -> String {
    let out = render(d, env);
    let cut = out.find(if env.icons == IconSet::Nerd { CPU } else { "opus" }).unwrap();
    strip(&out[..cut]).trim_end().to_string()
}

#[test]
fn work_item_markers() {
    let plain = renv(IconSet::Plain, ColorMode::Off, 200);
    let cases = [
        ("branch:main", format!("{BRANCH} main"), "main"),
        ("github:o/n#123", "\u{f408} #123".to_string(), "#123"),
        ("github:a#b#7", "\u{f408} #7".to_string(), "#7"),
        ("github:o/n", "github:o/n".to_string(), "github:o/n"),
        ("work-graph:hud/N3", "◆ hud/N3".to_string(), "♦ hud/N3"),
        ("beads:zy-a1b2", "\u{f41b} zy-a1b2".to_string(), "○ zy-a1b2"),
        ("x:y", "x:y".to_string(), "x:y"),
        ("nocolon", "nocolon".to_string(), "nocolon"),
    ];
    for (work, nerd_text, plain_text) in cases {
        let d = worked(work, None);
        assert_eq!(first_group(&d, &text_env()), format!("{LOGO} {nerd_text}"), "{work}");
        assert_eq!(first_group(&d, &plain), format!("zygo {plain_text}"), "{work}");
        assert!(render(&d, &nerd()).contains(&format!("\x1b[1;34m{nerd_text}\x1b[0m")), "{work}");
    }
    assert!(!compact_text(&worked("branch:main", None)).contains("branch:"));
    // The live branch replaces the launch-time id of the `branch` source only.
    assert_eq!(first_group(&worked("branch:main", Some("feat")), &text_env()), format!("{LOGO} {BRANCH} feat"));
    assert_eq!(first_group(&worked("github:o/n#123", Some("feat")), &text_env()), format!("{LOGO} \u{f408} #123"));
    // No `ZYGO_WORK`: the status `work`, then the live branch in plain blue, then nothing.
    let d = HudData { work: Some(String::new()), worktree: None, ..with(|s| s.work = Some("beads:zy-9".into())) };
    assert_eq!(first_group(&d, &text_env()), format!("{LOGO} \u{f41b} zy-9"));
    let live = HudData { work: Some(String::new()), branch: Some("feat".into()), worktree: None, ..with(|s| s.work = None) };
    assert!(render(&live, &nerd()).contains(&format!("\x1b[0m \x1b[34m{BRANCH} feat\x1b[0m  ")), "{:?}", render(&live, &nerd()));
    assert_eq!(first_group(&live, &plain), "zygo feat");
    let none = HudData { work: None, branch: None, worktree: None, ..with(|s| s.work = None) };
    assert_eq!(first_group(&none, &text_env()), LOGO);
    assert!(compact_text(&none).starts_with(&format!("{LOGO}  {CPU} opus-4.7 ")), "{}", compact_text(&none));
    // Escaped, then cut to 32 cells.
    let forged = worked("x\x1b[31m\ny", None);
    assert_eq!(first_group(&forged, &text_env()), format!("{LOGO} x\\u{{1b}}[31m\\ny"));
    let long = worked(&format!("work-graph:{}", "n".repeat(40)), None);
    assert_eq!(first_group(&long, &text_env()), format!("{LOGO} ◆ {}…", "n".repeat(31)));
}

#[test]
fn worktree_git_marks_model_profile() {
    // Worktree: escaped, 24 cells at most; none in the main worktree.
    let tree = |name: &str| HudData { worktree: Some(name.into()), ..op13() };
    assert!(compact_text(&tree("x\x1b[31my")).contains(&format!("main {TREE} x\\u{{1b}}[31my  ")));
    let long = compact_text(&tree(&"w".repeat(40)));
    assert!(long.contains(&format!("{TREE} {}…  ", "w".repeat(23))), "{long}");
    assert!(!compact_text(&HudData { worktree: None, ..op13() }).contains(TREE));
    let plain = render(&op13(), &renv(IconSet::Plain, ColorMode::Off, 200));
    assert!(plain.starts_with("zygo main ⌂ hud-work  opus-4.7 ≡ fast  "), "{plain}");

    // Git marks: not in line 1 (an optional segment, SL§6.1); its text is a `render.rs` unit test.
    let marks = |ahead: Option<u32>, behind: Option<u32>| HudData { ahead, behind, ..op13() };
    for (a, b) in [(Some(1), Some(0)), (Some(0), Some(2)), (Some(3), Some(2)), (Some(7), Some(9))] {
        let line = compact_text(&marks(a, b));
        assert!(!line.contains('↑') || line.contains("↑1.2m"), "{line}");
        assert!(!line.contains("↑1 ") && !line.contains("↓2 ") && !line.contains("↑7") && !line.contains("↓9"), "{line}");
        assert_eq!(line, compact_text(&marks(None, None)));
    }

    // Model: the served model without a leading `claude-`; never the effort (SL§6.1 rule 3); none without a status
    // `model`.
    assert!(compact_text(&op13()).contains(&format!("{CPU} opus-4.7 {PROFILE}")));
    assert!(!compact_text(&op13()).contains("high"));
    let other = with(|s| s.model = Some("gpt-5.5\x07".into()));
    assert!(compact_text(&other).contains(&format!("{CPU} gpt-5.5\\u{{07}} ")));
    let no_model = with(|s| s.model = None);
    assert!(!compact_text(&no_model).contains(CPU) && !compact_text(&no_model).contains("high"));
    let wide = HudData { effort: Some("e".repeat(20)), ..with(|s| s.model = Some(format!("claude-{}", "m".repeat(40)))) };
    assert!(compact_text(&wide).contains(&format!("{CPU} {}… ", "m".repeat(23))), "{}", compact_text(&wide));
    assert!(!compact_text(&wide).contains("eee"));

    // Profile: `view.json`, else the status; 16 cells at most.
    let fallback = HudData { profile: None, ..with(|s| s.profile = Some("deep".into())) };
    assert!(compact_text(&fallback).contains(&format!("{PROFILE} deep  ")));
    let none = HudData { profile: None, ..with(|s| s.profile = None) };
    assert!(!compact_text(&none).contains(PROFILE));
    let long = HudData { profile: Some("p".repeat(30)), ..op13() };
    assert!(compact_text(&long).contains(&format!("{PROFILE} {}…  ", "p".repeat(15))));
}

#[test]
fn tokens_spend_cache_trimmed() {
    // Spend forms (AU15).
    let forms = [
        (Some(1.84), Some(true), Some(2), Some(2), Some("≈$1.84")),
        (Some(1.84), Some(true), Some(2), Some(1), Some("≈$1.84+")),
        (Some(0.004), Some(true), Some(2), Some(2), Some("≈<$0.01")),
        (Some(0.0), Some(true), Some(2), Some(0), Some("≈$?")),
        (Some(0.0), Some(true), Some(0), Some(0), Some("≈$0.00")),
        (Some(123.0), Some(true), Some(1), Some(1), Some("≈$123")),
        (Some(1.84), None, Some(2), Some(2), Some("$1.84")),
        (Some(1.84), Some(false), Some(2), Some(1), Some("$1.84+")),
        (Some(0.0), Some(false), Some(1), Some(0), Some("$?")),
        (Some(0.0), Some(false), Some(0), Some(0), Some("$0.00")),
        (None, Some(true), Some(2), Some(2), None),
        (None, None, None, None, None),
    ];
    for (usd, notional, total, priced, want) in forms {
        assert_eq!(spend_text(usd, notional, total, priced).as_deref(), want, "{usd:?} {notional:?} {total:?} {priced:?}");
    }
    // The `≈` is one dim run; the rest is green.
    let notional = with(|s| (s.spend_usd, s.spend_notional) = (Some(1.84), Some(true)));
    assert!(render(&notional, &nerd()).contains("\x1b[2m↑1.2m ↓48k  ≈\x1b[0m\x1b[32m$1.84\x1b[0m  "), "{:?}", render(&notional, &nerd()));
    let plain = render(&notional, &renv(IconSet::Plain, ColorMode::Off, 200));
    assert_eq!(plain, "zygo main ⌂ hud-work  opus-4.7 ≡ fast  ◔ 196k/1m ■□□□□  ↑1.2m ↓48k  ≈$1.84  ↺ 92%  ✂ 23k");
    // A team session has no `spend_usd` yet: no spend segment.
    let team = with(|s| (s.spend_usd, s.requests_priced, s.spend_notional) = (None, None, Some(true)));
    assert!(compact_text(&team).contains(&format!("↑1.2m ↓48k  {DB} 92%")), "{}", compact_text(&team));
    // H§6.6, FIX-15: token counts in the `b` range.
    let big = with(|s| (s.tokens_in, s.tokens_out) = (Some(1_250_000_000), Some(1_000_000_000)));
    assert!(compact_text(&big).contains("↑1.2b ↓1b  "), "{}", compact_text(&big));

    // Cache: red below 50 %.
    let low = with(|s| s.cache_read_share = Some(0.49));
    assert!(render(&low, &nerd()).contains(&format!("\x1b[31m{DB} 49%\x1b[0m  ")));
    assert!(render(&with(|s| s.cache_read_share = Some(0.5)), &nerd()).contains(&format!("\x1b[2m{DB} 50%  ✂ 23k\x1b[0m")));
    assert!(!compact_text(&with(|s| s.cache_read_share = None)).contains(DB));

    // Trimmed: estimated tokens = ceil(bytes ÷ 4).
    let trimmed = |bytes: Option<u64>| HudData { trimmed_bytes: bytes, ..op13() };
    assert!(compact_text(&trimmed(Some(92_160))).ends_with("  ✂ 23k"));
    assert!(render(&trimmed(Some(92_160)), &renv(IconSet::Plain, ColorMode::Off, 200)).ends_with("  ✂ 23k"));
    assert!(compact_text(&trimmed(Some(5))).ends_with("  ✂ 2"));
    assert!(compact_text(&trimmed(Some(0))).ends_with("  ✂ 0"));
    assert!(compact_text(&trimmed(None)).ends_with(&format!("  {DB} 92%")));

    // Tokens need both sums.
    let half = with(|s| s.tokens_out = None);
    assert!(!compact_text(&half).contains("↑1.2m"));
}

/// H§14 #18 (render part), OP1: 92,160 trimmed bytes show as `✂ 23k` in both sets (HUD OP15; one text form, SL§6.1
/// rule 5). The number is `ceil(bytes ÷ BYTES_PER_TOKEN)` in the `short` form, in SGR `2`.
#[test]
fn h14_18_trimmed_bytes_show_as_estimated_tokens() {
    let trimmed = |bytes: u64| HudData { trimmed_bytes: Some(bytes), ..op13() };
    let plain = |d: &HudData| render(d, &renv(IconSet::Plain, ColorMode::Off, 200));
    let d = trimmed(92_160);
    assert!(compact_text(&d).ends_with("  ✂ 23k"), "{}", compact_text(&d));
    assert!(plain(&d).ends_with("  ✂ 23k"), "{}", plain(&d));
    assert!(render(&d, &nerd()).ends_with("  ✂ 23k\x1b[0m"));
    assert_eq!(zygo_core::tokens::BYTES_PER_TOKEN, 4);
    let cases = [
        (0, "0"),
        (1, "1"),
        (4, "1"),
        (5, "2"),
        (3_996, "999"),
        (3_997, "1k"),
        (92_157, "23k"),
        (4_000_000, "1m"),
        (4_800_001, "1.2m"),
        (3_999_999_996, "999.9m"),
        (4_000_000_000, "1b"),
        (4_800_000_001, "1.2b"),
    ];
    for (bytes, want) in cases {
        let d = trimmed(bytes);
        assert!(compact_text(&d).ends_with(&format!("  ✂ {want}")), "{bytes}: {}", compact_text(&d));
        assert!(plain(&d).ends_with(&format!("  ✂ {want}")), "{bytes}: {}", plain(&d));
    }
    let none = HudData { trimmed_bytes: None, ..op13() };
    assert!(!plain(&none).contains('✂'), "{}", plain(&none));
}

#[test]
fn failure_markers_and_stale_dimming() {
    // Stale: every proxy-derived run is dim; local segments keep their styles.
    let stale = HudData { stale: true, ..op13() };
    assert_eq!(render(&stale, &nerd()), example_3());
    // A profile that comes from the status is proxy-derived.
    let fallback = HudData { profile: None, ..stale.clone() };
    assert!(render(&fallback, &nerd()).contains(&format!("\x1b[2m{CPU} opus-4.7 {PROFILE} fast  {CTX} 196k/1m")));
    // A red cache share is dim too.
    let mut team = HudData { team_host: Some("h".into()), ..stale.clone() };
    status(&mut team).team_session = Some(true);
    status(&mut team).cache_read_share = Some(0.1);
    let out = render(&team, &nerd());
    assert!(out.contains(&format!("  {DB} 10%  ")) && !out.contains(&format!("\x1b[31m{DB}")), "{out:?}");

    // No status data: local segments and `offline` in red.
    let offline = HudData { status: None, outcome: Outcome::Offline, ..op13() };
    assert_eq!(
        render(&offline, &nerd()),
        format!("{STRIPE}\x1b[1;97m{LOGO}\x1b[0m \x1b[1;34m{BRANCH} main\x1b[0m \x1b[38;5;172m{TREE} hud-work\x1b[0m  \x1b[36m{PROFILE} fast\x1b[0m  \x1b[2m✂ 23k\x1b[0m  \x1b[31moffline\x1b[0m")
    );
    // A failed fetch with status data 90 s old or less: no marker.
    let fresh = HudData { outcome: Outcome::Offline, ..op13() };
    assert_eq!(render(&fresh, &nerd()), op13_compact());
    // Suspended: the marker is `suspended`, never `offline` or `stale`.
    for d in [
        HudData { outcome: Outcome::Suspended, ..op13() },
        HudData { outcome: Outcome::Suspended, stale: true, ..op13() },
        HudData { outcome: Outcome::Suspended, status: None, ..op13() },
    ] {
        let out = render(&d, &nerd());
        assert!(out.ends_with("  \x1b[33msuspended\x1b[0m"), "{out:?}");
        assert!(!out.contains("offline") && !out.contains("stale"), "{out:?}");
        assert_eq!(out.contains(&format!("{CTX} 196k/")), d.status.is_some());
    }
    // Ended: the cached data is ignored.
    let ended = HudData { outcome: Outcome::Ended, stale: true, profile: None, ..op13() };
    assert_eq!(
        render(&ended, &nerd()),
        format!("{STRIPE}\x1b[1;97m{LOGO}\x1b[0m \x1b[1;34m{BRANCH} main\x1b[0m \x1b[38;5;172m{TREE} hud-work\x1b[0m  \x1b[2m✂ 23k\x1b[0m  \x1b[31mended\x1b[0m")
    );
    // An old status reply: no model, mode, tokens, spend or threshold segment; ctx stays.
    let old: SessionStatus = serde_json::from_value(serde_json::json!({"session":"S1","profile":"p1","work":"ENG-42",
        "used_context":412345,"effective_window":600000,"compact":600000,"cache_read_share":0.6,"expires_at":""}))
    .unwrap();
    let d = HudData { status: Some(old), trimmed_bytes: Some(92_160), ..Default::default() };
    assert_eq!(compact_text(&d), format!("{LOGO} ENG-42  {PROFILE} p1  {CTX} 412k/-  {DB} 60%  ✂ 23k"));
    // Nothing at all.
    assert_eq!(compact_text(&HudData::default()), format!("{LOGO}  offline"));
}

#[test]
fn workspace_phase() {
    let phase = |p: &str| HudData { phase: Some(p.into()), worktree: None, ..op13() };
    for (p, sgr) in [("building", "33"), ("draining", "31"), ("stopping", "1;31"), ("down", "2")] {
        let compact = render(&phase(p), &nerd());
        assert!(compact.contains(&format!("{LOGO}\x1b[0m \x1b[{sgr}m{TMUX} {p}\x1b[0m \x1b[1;34m{BRANCH} main")), "{compact:?}");
    }
    for p in ["up", "other", "", "DRAINING", "ws\x1b"] {
        assert!(!compact_text(&phase(p)).contains(TMUX), "{p}");
        assert_eq!(compact_text(&phase(p)), compact_text(&HudData { worktree: None, ..op13() }));
    }
    // The serve mockup of H§6.3.
    let mut d = phase("draining");
    d.team_host = Some("zygo.example.org".into());
    d.status = Some(SessionStatus {
        used_context: Some(512_000),
        threshold: Some(600_000),
        effective_window: Some(600_000),
        tokens_in: Some(9_800_000),
        tokens_out: Some(210_000),
        spend_usd: Some(21.07),
        spend_notional: Some(true),
        cache_read_share: Some(0.88),
        team_session: Some(true),
        ..d.status.clone().unwrap()
    });
    d.trimmed_bytes = Some(4_400_000);
    d.ahead = None;
    assert_eq!(
        compact_text(&d),
        format!(
            "{LOGO} {TMUX} draining {BRANCH} main  {CPU} opus-4.7 {PROFILE} fast  {CTX} 512k/1m ▰▰▰▰▱ 600k  ↑9.8m ↓210k  ≈$21.07  {DB} 88%  ✂ 1.1m"
        )
    );
    assert!(
        render(&d, &nerd()).contains("\x1b[31m▰▰▰▰\x1b[2m▱\x1b[0m \x1b[2m600k  ↑9.8m ↓210k  ≈\x1b[0m\x1b[32m$21.07\x1b[0m"),
        "{:?}",
        render(&d, &nerd())
    );
}

#[test]
fn cells_and_truncation() {
    assert_eq!(cells(LOGO), 4);
    assert_eq!(cells(REFLECTION), 4);
    assert_eq!(cells("▌▌▌"), 3);
    for glyph in [BRANCH, TREE, CPU, PROFILE, DB, "\u{f408}", "\u{f41b}"] {
        assert_eq!(cells(glyph), 2, "{:x}", glyph.chars().next().unwrap() as u32);
    }
    assert_eq!(cells("▰▱■□⇣▼≈✂…↑↓◆♦○⌂≡·"), 17);
    assert_eq!(cells("日本"), 4);
    assert_eq!(cells("\x1b[31m"), 4, "the caller counts text, not escapes");
    assert_eq!(truncate("abcdef", 6), "abcdef");
    assert_eq!(truncate("abcdefg", 6), "abcde…");
    assert_eq!(truncate("日本語日本語", 6), "日本…");
    assert_eq!(truncate("日本語", 6), "日本語");
    assert_eq!(truncate("a日本語", 6), "a日本…");
    assert_eq!(truncate("", 6), "");
}

// ---- run time (session run time design T§2.3, T§7 items 1 and 3) ----

#[test]
fn run_time_format_t7_item_1() {
    for (secs, want) in [
        (0, "0m"),
        (59, "0m"),
        (60, "1m"),
        (599, "9m"),
        (600, "10m"),
        (2820, "47m"),
        (3599, "59m"),
        (3600, "1h00m"),
        (18720, "5h12m"),
        (35999, "9h59m"),
        (36000, "10h00m"),
        (86399, "23h59m"),
        (86400, "1d00h"),
        (187200, "2d04h"),
        (863999, "9d23h"),
        (864000, "10d00h"),
        (1062000, "12d07h"),
        (8639999, "99d23h"),
        (8640000, "100d00h"),
    ] {
        assert_eq!(run_time_text(secs), want, "{secs}");
    }
    // Every `u64` has a form; no cap, no panic.
    assert_eq!(run_time_text(u64::MAX), "213503982334601d07h");
}

// ---- member name and unread mail (M§9a; M§13 #10, #11) ----

fn mailed(name: Option<&str>, unread: Option<usize>) -> HudData {
    HudData { member_name: name.map(str::to_string), unread, ..op13() }
}

#[test] // M§9a, H AU9 as amended: line 1 `[logo, phase, name, mail, work item, worktree]`
fn member_mail_groups_and_colors() {
    let d = HudData { phase: Some("draining".into()), ..mailed(Some("ana"), Some(3)) };
    let compact = render(&d, &nerd());
    assert!(compact.starts_with(&format!("{STRIPE}\x1b[1;97m{LOGO}\x1b[0m \x1b[31m{TMUX} draining\x1b[0m \x1b[1mana\x1b[0m \x1b[33m✉ 3\x1b[0m \x1b[1;34m{BRANCH} main\x1b[0m \x1b[38;5;172m{TREE} hud-work\x1b[0m  \x1b[35m{CPU} opus-4.7")), "{compact:?}");
    let d = mailed(Some("ana"), Some(3));
    assert!(compact_text(&d).starts_with(&format!("{LOGO} ana ✉ 3 {BRANCH} main {TREE} hud-work  {CPU} opus-4.7")));
}

#[test] // M§13 #10: `✉ 3` in both sets, nothing at zero, `99+` above 99
fn mail_count_forms() {
    for (n, want) in [(1, "✉ 1"), (3, "✉ 3"), (99, "✉ 99"), (100, "✉ 99+"), (500, "✉ 99+")] {
        assert!(compact_text(&mailed(None, Some(n))).starts_with(&format!("{LOGO} {want} {BRANCH} main")), "{n}");
    }
    assert_eq!(render(&mailed(None, Some(0)), &nerd()), op13_compact());
    assert_eq!(render(&mailed(None, None), &nerd()), op13_compact());
    let plain = render(&mailed(Some("ana"), Some(3)), &renv(IconSet::Plain, ColorMode::Off, 200));
    assert!(plain.starts_with("zygo ana ✉ 3 main ⌂ hud-work  "), "{plain:?}");
    let plain = render(&mailed(Some("ana"), Some(100)), &renv(IconSet::Plain, ColorMode::Off, 200));
    assert!(plain.starts_with("zygo ana ✉ 99+ main ⌂ hud-work  "), "{plain:?}");
}

#[test] // M§13 #11, H AU19, H-C6
fn member_name_shows_once_escaped_and_cut() {
    assert!(compact_text(&HudData { worktree: None, ..mailed(Some("ana"), None) }).starts_with(&format!("{LOGO} ana {BRANCH} main  ")));
    // Equal to the worktree name: only the worktree segment shows it.
    assert_eq!(render(&mailed(Some("hud-work"), None), &nerd()), op13_compact());
    // Width removes the worktree segment: the name shows in its place, once.
    let narrow = render(&mailed(Some("hud-work"), None), &renv(IconSet::Nerd, ColorMode::Off, 20));
    assert_eq!((narrow.matches("hud-work").count(), narrow.contains(TREE)), (1, false), "{narrow:?}");
    assert_eq!(render(&mailed(Some(""), None), &nerd()), op13_compact());
    let long = "a".repeat(40);
    assert!(compact_text(&mailed(Some(&long), None)).starts_with(&format!("{LOGO} {}… {BRANCH} main", "a".repeat(31))));
    let hostile = compact_text(&mailed(Some("ana\x1b[31m\n"), None));
    assert!(hostile.starts_with(&format!("{LOGO} ana\\u{{1b}}[31m\\n {BRANCH} main")), "{hostile:?}");
    // Escape first, then cut (AU19): 20 newlines are 40 cells of `\n`.
    let lines = compact_text(&mailed(Some(&"\n".repeat(20)), None));
    assert!(lines.starts_with(&format!("{LOGO} {}\\… {BRANCH} main", "\\n".repeat(15))), "{lines:?}");
}

#[test] // M§9a: neither segment is dropped for width
fn member_mail_never_dropped_for_width() {
    let d = mailed(Some("ana"), Some(3));
    for width in [200, 115, 100, 80, 60, 40, 30, 20, 1] {
        let c = strip(&render(&d, &renv(IconSet::Nerd, ColorMode::Ansi256, width)));
        assert!(c.starts_with(&format!("▌▌▌ {LOGO} ana ✉ 3")), "{width}: {c}");
    }
}

// ---- run time segment (session run time design T§2.4, T§3.1, T§7 items 3, 6 and 7) ----

/// A ULID whose time is 1_800_000_000_000 ms: the own start of a session outside a workspace is `OWN` (T§2.1).
const SID: &str = "01MCC5RM000000000000000000";
const OWN: u64 = 1_800_000_000;
/// nf-md-clock_outline (T§2.4).
const CLOCK: &str = "\u{f0150}";

/// The run time that `collect` gives at `ZYGO_TEST_NOW` = `now` for the session `SID` outside a workspace
/// (T§2.2 rule 1). No proxy: the run time is local.
fn collected_run_time(now: u64) -> Option<u64> {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("sessions").join(SID);
    let sd = SessionDir::new(dir.clone());
    sd.create().unwrap();
    SessionView { session: SID.into(), ..Default::default() }.save(&sd).unwrap();
    let (cache_dir, data_dir) = (t.path().join("cache"), t.path().join("data"));
    let paths = Paths {
        config_file: t.path().join("config.toml"),
        sessions_dir: t.path().join("sessions"),
        marketplaces_dir: cache_dir.join("marketplaces"),
        plugin_store: data_dir.join("plugins"),
        approvals_file: data_dir.join("approvals.toml"),
        usage_db: data_dir.join("usage.db"),
        cache_dir,
        data_dir,
    };
    let stdin = serde_json::json!({ "cwd": t.path() }).to_string().into_bytes();
    let env = move |key: &str| (key == "ZYGO_TEST_NOW").then(|| OsString::from(now.to_string()));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    collect(Box::new(std::io::Cursor::new(stdin)), &dir, &paths, &env, deadline, &|_, _| false).run_time
}

/// The cells of the run-time run on row `row` of `s`: the clock, the space and `5h12m`.
fn clock_cells(s: &str, row: usize) -> Vec<(usize, usize, char, Sty)> {
    grid(s).into_iter().filter(|c| c.0 == row).skip_while(|c| c.2 != '\u{f0150}').take(7).collect()
}

#[test] // T§3.1 example note, T§7 item 6: OP13 compact gets `  󰅐 5h12m` after `✂ 23k`, in the same dim run
fn run_time_segment_op13_compact_bytes() {
    let run_time = collected_run_time(OWN + 18_720);
    assert_eq!(run_time, Some(18_720));
    let d = HudData { run_time, ..op13() };
    assert_eq!(
        render(&d, &nerd()),
        format!(
            "{STRIPE}\x1b[1;97m{LOGO}\x1b[0m \x1b[1;34m{BRANCH} main\x1b[0m \x1b[38;5;172m{TREE} hud-work\x1b[0m  \x1b[35m{CPU} opus-4.7\x1b[0m \x1b[36m{PROFILE} fast\x1b[0m  {CTX} 196k/\x1b[2m1m\x1b[0m \x1b[32m▰\x1b[2m▱▱▱▱\x1b[0m  \x1b[2m↑1.2m ↓48k\x1b[0m  \x1b[32m$3.41\x1b[0m  \x1b[2m{DB} 92%  ✂ 23k  {CLOCK} 5h12m\x1b[0m"
        )
    );
    // Without a run time the bytes are the reference bytes (T§3.1 last row).
    assert_eq!(render(&op13(), &nerd()), op13_compact());
}

#[test] // T§3.1 example note, T§2.4 "Kind", H AU20: example 3 gets `  󰅐 5h12m` before `  stale`; a local segment
fn run_time_segment_example_3_stale_bytes_and_a_local_run() {
    let run_time = collected_run_time(OWN + 18_720);
    let stale = HudData { run_time, ..stale_case() };
    assert_eq!(
        render(&stale, &nerd()),
        format!(
            "{STRIPE}\x1b[1;97m{LOGO}\x1b[0m \x1b[1;34m{BRANCH} main\x1b[0m \x1b[38;5;172m{TREE} hud-work\x1b[0m  \x1b[2m{CPU} opus-4.7\x1b[0m \x1b[36m{PROFILE} fast\x1b[0m  \x1b[2m{CTX} 196k/1m ▰▱▱▱▱  ↑1.2m ↓48k  $3.41  {DB} 92%  ✂ 23k  {CLOCK} 5h12m  stale\x1b[0m"
        )
    );
    // `stale` leaves the run-time run unchanged: same cells, style (dim, default).
    let fresh = HudData { run_time, ..op13() };
    let (f, s) = (clock_cells(&render(&fresh, &nerd()), 0), clock_cells(&render(&stale, &nerd()), 0));
    assert_eq!(f.len(), 7);
    assert_eq!(f, s);
    assert_eq!((f[0].2, f[0].3), ('\u{f0150}', (2, None)));
    // With no status data the run time stays; `ended` does not drop it.
    let offline = HudData { status: None, outcome: Outcome::Offline, run_time, ..op13() };
    assert_eq!(
        render(&offline, &nerd()),
        format!("{STRIPE}\x1b[1;97m{LOGO}\x1b[0m \x1b[1;34m{BRANCH} main\x1b[0m \x1b[38;5;172m{TREE} hud-work\x1b[0m  \x1b[36m{PROFILE} fast\x1b[0m  \x1b[2m✂ 23k  {CLOCK} 5h12m\x1b[0m  \x1b[31moffline\x1b[0m")
    );
    let ended = HudData { outcome: Outcome::Ended, stale: true, profile: None, run_time, ..op13() };
    assert_eq!(
        render(&ended, &nerd()),
        format!("{STRIPE}\x1b[1;97m{LOGO}\x1b[0m \x1b[1;34m{BRANCH} main\x1b[0m \x1b[38;5;172m{TREE} hud-work\x1b[0m  \x1b[2m✂ 23k  {CLOCK} 5h12m\x1b[0m  \x1b[31mended\x1b[0m")
    );
}

#[test] // T§2.4 "Text", T§7 item 6: the plain set shows `◷ 5h12m`
fn run_time_segment_plain_set_shows_run() {
    let d = HudData { run_time: collected_run_time(OWN + 18_720), ..op13() };
    let plain = |color: ColorMode| render(&d, &renv(IconSet::Plain, color, 200));
    assert_eq!(plain(ColorMode::Off), format!("{}  ◷ 5h12m", golden("compact-plain-nocolor")));
    assert!(plain(ColorMode::Ansi256).ends_with("\x1b[2m↺ 92%  ✂ 23k  ◷ 5h12m\x1b[0m"), "{:?}", plain(ColorMode::Ansi256));
}

#[test] // T§2.3, T§7 item 3: start > now gives `0m`
fn run_time_segment_clock_behind_start_shows_0m() {
    assert_eq!(collected_run_time(OWN - 1), Some(0));
    assert_eq!(collected_run_time(OWN), Some(0));
    let d = HudData { run_time: collected_run_time(OWN - 1), ..op13() };
    assert!(compact_text(&d).ends_with(&format!("✂ 23k  {CLOCK} 0m")), "{}", compact_text(&d));
}

#[test] // T§2.4 "Width", H§6.7 as amended, T§7 item 7: compact removes the run time third, after trimmed and cache
fn run_time_width_compact_goes_third_after_trimmed_and_cache() {
    let d = HudData { run_time: Some(18_720), ..width_all() };
    let at = |w: usize| strip(&render(&d, &renv(IconSet::Nerd, ColorMode::Ansi256, w as u16)));
    let head = format!("▌▌▌ {LOGO}");
    let (work, tree) = (format!(" {BRANCH} main"), format!(" {TREE} hud-work"));
    let (model, profile) = (format!("{CPU} opus-4.7"), format!("{PROFILE} fast"));
    let (ctx, bar, mark, tokens, spend) = ("\u{f035b} 196k/1m", "▰▰▱▱▱", "600k", "↑1.2m ↓48k", "$3.41");
    let (cache, trimmed, rt) = (format!("{DB} 92%"), "✂ 23k", format!("{CLOCK} 5h12m"));
    // The Nerd clock counts 2 cells (H§6.7).
    assert_eq!(cells(&rt), 8);
    let steps = [
        ("all", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar} {mark}  {tokens}  {spend}  {cache}  {trimmed}  {rt}  stale")),
        ("trimmed", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar} {mark}  {tokens}  {spend}  {cache}  {rt}  stale")),
        ("cache", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar} {mark}  {tokens}  {spend}  {rt}  stale")),
        ("run time", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar} {mark}  {tokens}  {spend}  stale")),
        ("tokens", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar} {mark}  {spend}  stale")),
    ];
    assert_eq!(at(200), steps[0].1);
    for pair in steps.windows(2) {
        let (before, (name, after)) = (&pair[0].1, &pair[1]);
        // The row before this step fits at its own width; one cell less removes exactly this segment.
        assert_eq!(&at(cells(before)), before, "before {name}");
        assert_eq!(&at(cells(before) - 1), after, "{name}");
    }
    // T§7 item 7 in its own words: at the width that fits only without trimmed, cache and run time, tokens stay;
    // one cell more keeps the run time.
    let w = cells(&steps[2].1) - 1;
    assert!(at(w).contains(tokens) && !at(w).contains(&rt), "{}", at(w));
    assert!(at(w + 1).contains(tokens) && at(w + 1).contains(&rt), "{}", at(w + 1));
}

// ---- UP-3: HUD segment 16, a zygo update (K§6.5.5; K§11 items 45, 46) ----

/// The data with a pending zygo release `0.5.0`.
fn updated(d: HudData) -> HudData {
    HudData { update: Some("0.5.0".into()), ..d }
}

#[test] // K§6.5.5: compact `update <new>`, yellow, the last group, after the marker
fn update_segment_compact_shows_update_new_last_in_yellow() {
    assert_eq!(render(&updated(op13()), &nerd()), format!("{}  \x1b[33m* update 0.5.0\x1b[0m", op13_compact()));
    let stale = render(&updated(stale_case()), &nerd());
    assert!(stale.ends_with("stale\x1b[0m  \x1b[33m* update 0.5.0\x1b[0m"), "{stale:?}");
}

#[test] // K§11 item 46: compact removes the update first, then the H§6.7 order
fn update_segment_is_removed_first_for_width_compact() {
    let d = updated(width_all());
    let at = |w: usize| strip(&render(&d, &renv(IconSet::Nerd, ColorMode::Ansi256, w as u16)));
    let head = format!("▌▌▌ {LOGO}");
    let (work, tree) = (format!(" {BRANCH} main"), format!(" {TREE} hud-work"));
    let (model, profile) = (format!("{CPU} opus-4.7"), format!("{PROFILE} fast"));
    let (ctx, bar, mark, tokens, spend) = ("\u{f035b} 196k/1m", "▰▰▱▱▱", "600k", "↑1.2m ↓48k", "$3.41");
    let (cache, trimmed) = (format!("{DB} 92%"), "✂ 23k");
    let steps = [
        ("all", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar} {mark}  {tokens}  {spend}  {cache}  {trimmed}  stale  * update 0.5.0")),
        ("update", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar} {mark}  {tokens}  {spend}  {cache}  {trimmed}  stale")),
        ("trimmed", format!("{head}{work}{tree}  {model} {profile}  {ctx} {bar} {mark}  {tokens}  {spend}  {cache}  stale")),
    ];
    assert_eq!(at(200), steps[0].1);
    for pair in steps.windows(2) {
        let (before, (name, after)) = (&pair[0].1, &pair[1]);
        assert_eq!(&at(cells(before)), before, "before {name}");
        assert_eq!(&at(cells(before) - 1), after, "{name}");
    }
}

#[test] // K§6.7, H-C6: the version text is escaped and not cut
fn update_segment_escapes_a_control_character() {
    let raw = "1.0.0\u{1b}[31m\n\u{202e}x";
    let escaped = "1.0.0\\u{1b}[31m\\n\\u{202e}x";
    let d = HudData { update: Some(raw.into()), ..op13() };
    let compact = render(&d, &text_env());
    assert!(compact.ends_with(&format!("  * update {escaped}")), "{compact:?}");
    assert!(!compact.contains('\x1b') && !compact.contains('\n') && !compact.contains('\u{202e}'), "{compact:?}");
    let colored = render(&d, &nerd());
    assert!(colored.ends_with(&format!("\x1b[33m* update {escaped}\x1b[0m")), "{colored:?}");
}

#[test] // the golden files do not change: with no update each render is the golden render
fn update_segment_none_keeps_every_golden_render() {
    let v = fixture_json("fixture");
    let d = HudData { update: None, ..data(&v) };
    let mut seen = 0;
    for (font, icons_name) in [("1", "nerd"), ("0", "plain")] {
        for (no_color, color_name) in [("", "color"), ("1", "nocolor")] {
            let env = env_of(&v, &[("ZYGO_NERD_FONT", font), ("NO_COLOR", no_color)]);
            let name = format!("compact-{icons_name}-{color_name}");
            assert_eq!(render(&d, &renv_from(&env)), golden(&name), "{name}");
            seen += 1;
        }
    }
    assert_eq!(seen, 4);
}

#[test] // a local segment: `stale` does not dim it, `ended` does not drop it; no icon, so the plain set is the same
fn update_segment_is_local_stale_does_not_dim_it_and_ended_keeps_it() {
    // The cells of the word `update`: the six cells from the first `u` that a `p` follows.
    let word = |s: &str| -> Vec<(usize, usize, char, Sty)> {
        let g = grid(s);
        let at = g.windows(2).position(|w| w[0].2 == 'u' && w[1].2 == 'p').unwrap_or_else(|| panic!("no `update` in {s:?}"));
        g[at..at + 6].to_vec()
    };
    let stale = render(&updated(stale_case()), &nerd());
    let cells_of = word(&stale);
    assert_eq!(cells_of.iter().map(|c| c.2).collect::<String>(), "update");
    assert!(cells_of.iter().all(|c| c.3 == (0, Some(33))), "{cells_of:?}");
    let ended = render(&HudData { outcome: Outcome::Ended, status: None, ..updated(op13()) }, &nerd());
    assert!(ended.ends_with("\x1b[31mended\x1b[0m  \x1b[33m* update 0.5.0\x1b[0m"), "{ended:?}");
    let plain = render(&updated(op13()), &renv(IconSet::Plain, ColorMode::Off, 200));
    let nerd_text = render(&updated(op13()), &text_env());
    let tail = |s: &str| s.rsplit("  ").next().unwrap().to_string();
    assert_eq!(tail(&plain), tail(&nerd_text));
    assert!(plain.ends_with("* update 0.5.0"), "{plain:?}");
}

// ---- UP-8: the client update notice in segment 16 (K§6.5.4 "Notice", K§6.5.5; K§11 items 48, 49) ----

/// The data with a pending Claude Code release `2.2.0` against the pin `2.1.332`.
fn client_updated(d: HudData) -> HudData {
    let c = ClientUpdate { client: "Claude Code".into(), latest: "2.2.0".into(), pinned: "2.1.332".into() };
    HudData { client_update: Some(c), ..d }
}

#[test] // K§11 item 48: with no zygo update, segment 16 is the client notice, yellow, the last group
fn client_update_segment_shows_the_notice_last_in_yellow() {
    let line = render(&client_updated(op13()), &nerd());
    assert_eq!(line, format!("{}  \x1b[33mClaude Code 2.2.0 available (zygo graded 2.1.332)\x1b[0m", op13_compact()));
}

#[test] // K§11 item 49, K§6.5.5: a zygo update and a client update both pending: the segment shows the zygo update only
fn client_update_segment_with_a_zygo_update_shows_the_zygo_update_only() {
    let both = strip(&render(&client_updated(updated(op13())), &text_env()));
    assert!(both.ends_with("  * update 0.5.0"), "{both:?}");
    assert!(!both.contains("available"), "{both:?}");
    assert_eq!(both, strip(&render(&updated(op13()), &text_env())));
}

#[test] // H-C6: each value of the notice is escaped
fn client_update_segment_escapes_each_value() {
    let c = ClientUpdate { client: "C\u{1b}[31m".into(), latest: "2.2.0\n".into(), pinned: "1\u{202e}".into() };
    let line = render(&HudData { client_update: Some(c), ..op13() }, &text_env());
    assert!(line.ends_with("  C\\u{1b}[31m 2.2.0\\n available (zygo graded 1\\u{202e})"), "{line:?}");
    assert!(!line.contains('\x1b') && !line.contains('\n') && !line.contains('\u{202e}'), "{line:?}");
}

#[test] // K§11 item 46 for the client notice: the last segment of line 1 and the first removed for width
fn client_update_segment_is_removed_first_for_width() {
    let d = client_updated(op13());
    let line = strip(&render(&d, &text_env()));
    let without = strip(&render(&op13(), &text_env()));
    assert_eq!(line, format!("{without}  Claude Code 2.2.0 available (zygo graded 2.1.332)"));
    let narrow = strip(&render(&d, &renv(IconSet::Nerd, ColorMode::Off, (cells(&line) - 1) as u16)));
    assert_eq!(narrow, without);
}

// ---- SL-1: the segment registry (status line design SL§6.1; SL§13 items 2 and 3) ----

#[test] // SL§6.1, HC§6.7 rule 3: one row of `SEGMENTS` for each declared segment; a removed row is a fault (item 2)
fn segreg_table_has_one_row_per_declared_segment() {
    let words = Words { entry: "segment", table: "SEGMENTS", set: "the segment declarations" };
    let declared = declared(Contribution::Segment);
    let rows: Vec<&str> = SEGMENTS.iter().map(|r| r.name).collect();
    assert_eq!(rows, declared, "the rows in the order of segments()");
    assert_eq!(table_faults(&words, &declared, &rows), Vec::<String>::new());
    let less: Vec<&str> = rows.iter().copied().filter(|n| *n != "update").collect();
    assert_eq!(table_faults(&words, &declared, &less), ["segment update: no row in the SEGMENTS table"]);
}

#[test] // SL§6.1 rule 2, SL§13 item 3: a pending update is the last segment of line 1 and the first removed for width
fn segreg_update_is_last_and_first_removed() {
    assert_eq!(LINE_1.last(), Some(&&["update"][..]));
    // Quota HUD D5 (Q§5.6): `quota.reset` is rank 1, before `update`.
    assert_eq!(LINE_1_DROPS[..2], ["quota.reset", "update"]);
    // The read of `update.json` is covered by the UP-3 data tests (`statusline_data`); D53 (j) as amended.
    let d = updated(op13());
    let line = strip(&render(&d, &text_env()));
    assert!(line.ends_with("  * update 0.5.0"), "{line:?}");
    let without = strip(&render(&HudData { update: None, ..d.clone() }, &text_env()));
    assert_eq!(line, format!("{without}  * update 0.5.0"));
    let narrow = strip(&render(&d, &renv(IconSet::Nerd, ColorMode::Off, (cells(&line) - 1) as u16)));
    assert_eq!(narrow, without);
}

/// SL-3: the render with the default settings, the form that the tests of SL-2 call.
fn render(d: &HudData, env: &RenderEnv) -> String {
    zygo_hooks::statusline::render::render(d, env, &Settings::default())
}

// ---- SL-3: the line2 setting of the hook (status line design SL§6.5, SL-D6 rule 4; SL§13 items 6 and 34) ----

const PLAN: &str = "plan x";
const LINE2_TRUE: &str = r#"{"statusline":{"line2":true}}"#;
const VERBOSE: &str = r#"{"statusline":"verbose","results":false}"#;
const ICONS_7: &str = r#"{"statusline":{"icons":7,"line2":false},"results":false}"#;

/// The settings of the hook for an `overrides.json` text and the `statusline` value of `view.json`.
fn hook_settings(overrides: Option<&str>, view: Option<Value>) -> Settings {
    settings(&Overrides::parse(overrides.map(str::as_bytes)), Some(&SessionView { statusline: view, ..Default::default() }))
}

/// The line 2 text `PLAN` rendered with `s`, nerd icons and color.
fn with_line2(s: &Settings) -> String {
    zygo_hooks::statusline::render::render(&HudData { test_line2: Some(PLAN.into()), ..op13() }, &nerd(), s)
}

/// SL§13 item 34: `line2` false gives line 1 only, byte for byte the golden, in each of the four cases; true or
/// unset gives two lines.
#[test]
fn slset_line2_false_gives_line_1_only() {
    let d = HudData { test_line2: Some(PLAN.into()), ..op13() };
    for (name, env) in four_cases() {
        let out = zygo_hooks::statusline::render::render(&d, &env, &Settings { line2: Some(false), ..Default::default() });
        assert_eq!(out, golden(&name), "{name}");
    }
    assert!(with_line2(&Settings { line2: Some(true), ..Default::default() }).contains('\n'));
    assert!(with_line2(&Settings::default()).contains('\n'));
}

/// SL§6.5, SL-D6 rule 4, SL§13 item 34: `overrides.json`, then `view.json`, then the default; `line2` false in the
/// view gives one line, and `line2` true in `overrides.json` over it gives two.
#[test]
fn slset_hook_settings_take_the_overrides_then_the_view() {
    let off = || Some(serde_json::json!({ "line2": false }));
    assert!(!with_line2(&hook_settings(None, off())).contains('\n'));
    assert!(with_line2(&hook_settings(Some(LINE2_TRUE), off())).contains('\n'));
    assert_eq!(hook_settings(Some(VERBOSE), off()).line2, Some(false));
    assert_eq!(hook_settings(None, Some(serde_json::json!(7))), Settings::default());
    assert_eq!(hook_settings(None, None), Settings::default());
}

/// SL§13 item 6: a string `statusline`, or an object with a key of a bad value (`ICONS_7`: `icons = 7`, not `auto`,
/// `nerd` or `plain`), is ignored alone; `line2` and `results` stay in effect.
#[test]
fn slset_overrides_json_keeps_the_other_overrides() {
    for (text, line2) in [(VERBOSE, None), (ICONS_7, Some(false))] {
        let o = Overrides::parse(Some(text.as_bytes()));
        assert_eq!((o.results, settings(&o, None).line2), (Some(false), line2), "{text}");
    }
}

// ---- SL-5: the line 1 layout (status line design SL§6.1 rule 6, SL§6.2, SL§6.3, SL§6.5; SL§13 items 8-11a) ----

/// Settings with the layout `line1` and, when given, the drop order `drop`.
fn laid(line1: &[&[&str]], drop: Option<&[&str]>) -> Settings {
    let ids = |g: &[&str]| g.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    Settings { line1: Some(line1.iter().map(|g| ids(g)).collect()), drop: drop.map(ids), ..Default::default() }
}

/// The text of line 1 for `d` with `s`: Nerd icons, no color, fit width `w`.
fn laid_text(d: &HudData, s: &Settings, w: u16) -> String {
    zygo_hooks::statusline::render::render(d, &renv(IconSet::Nerd, ColorMode::Off, w), s)
}

/// SL§13 item 8: `model` before `work`, `tokens` left out, `git` added.
const CUSTOM: &[&[&str]] = &[
    &["phase", "name", "mail", "model", "work", "worktree", "git"],
    &["profile"],
    &["ctx", "bar", "threshold"],
    &["spend"],
    &["cache"],
    &["trimmed"],
    &["runtime"],
    &["stale", "marker"],
    &["update"],
];

/// The bytes of `layout-custom.ansi`: the OP13 data with `CUSTOM`, Nerd icons, 256 colors (SL§9).
fn layout_custom() -> String {
    format!(
        "{STRIPE}\x1b[1;97m{LOGO}\x1b[0m \x1b[35m{CPU} opus-4.7\x1b[0m \x1b[1;34m{BRANCH} main\x1b[0m \x1b[38;5;172m{TREE} hud-work\x1b[0m \x1b[36m↑1  {PROFILE} fast\x1b[0m  {CTX} 196k/\x1b[2m1m\x1b[0m \x1b[32m▰\x1b[2m▱▱▱▱\x1b[0m  \x1b[32m$3.41\x1b[0m  \x1b[2m{DB} 92%  ✂ 23k\x1b[0m"
    )
}

/// SL§13 item 8: the render has that order and those groups; `tokens` is absent; `↑1` shows.
#[test]
fn layout_custom_golden_has_the_order_and_the_groups() {
    let v = fixture_json("fixture");
    let env = env_of(&v, &[]);
    let out = zygo_hooks::statusline::render::render(&data(&v), &renv_from(&env), &laid(CUSTOM, None));
    assert_eq!(golden("layout-custom"), layout_custom());
    assert_eq!(out, golden("layout-custom"));
    let text = strip(&out);
    assert!(text.contains(&format!("{LOGO} {CPU} opus-4.7 {BRANCH} main")) && text.contains(" ↑1  "), "{text}");
    assert!(!text.contains("↑1.2m"), "{text}");
}

/// SL§13 item 9: with `line1` set and no `drop`, the order is `LINE_1_DROPS` without the absent ids, so each width
/// gives the default line of the same data with no tokens; `drop = ["model"]` removes only `model`, and a line that
/// is still too wide is printed as it is.
#[test]
fn layout_drop_order_is_derived_and_a_set_drop_removes_only_its_ids() {
    let d = width_all();
    let no_tokens: Vec<&[&str]> = LINE_1.iter().copied().filter(|g| *g != ["tokens"]).collect();
    let s = laid(&no_tokens, None);
    let derived: Vec<&str> = LINE_1_DROPS.iter().copied().filter(|id| no_tokens.iter().any(|g| g.contains(id))).collect();
    assert_eq!(s.drop_order(), derived);
    let mut quiet = d.clone();
    status(&mut quiet).tokens_in = None;
    for w in 1..=200 {
        assert_eq!(laid_text(&d, &s, w), laid_text(&quiet, &Settings::default(), w), "{w}");
    }
    let full = laid_text(&d, &Settings::default(), 200);
    let one = laid_text(&d, &laid(LINE_1, Some(&["model"])), 1);
    assert_eq!(one, full.replace(&format!("  {CPU} opus-4.7 "), "  "));
}

/// SL§13 item 10, SL§6.1 rule 6: a layout with `bar` and no `ctx` shows the bar, also with `ctx` in `drop`; with
/// both, `bar` goes when `ctx` goes; `name` is hidden only while `worktree` shows the same name.
#[test]
fn layout_coupled_segments_follow_the_segments_shown() {
    let bar = "▰▱▱▱▱";
    assert_eq!(laid_text(&op13(), &laid(&[&["bar"]], None), 200), format!("{LOGO} {bar}"));
    assert_eq!(laid_text(&op13(), &laid(&[&["bar"]], Some(&["ctx"])), 1), format!("{LOGO} {bar}"));
    let both = laid(&[&["ctx", "bar"], &["work"]], Some(&["ctx"]));
    assert_eq!(laid_text(&op13(), &both, 200), format!("{LOGO} {CTX} 196k/1m {bar}  {BRANCH} main"));
    assert_eq!(laid_text(&op13(), &both, 20), format!("{LOGO}  {BRANCH} main"));
    let named = HudData { member_name: Some("hud-work".into()), ..op13() };
    assert_eq!(laid_text(&named, &laid(&[&["name", "worktree"]], None), 200), format!("{LOGO} {TREE} hud-work"));
    assert_eq!(laid_text(&named, &laid(&[&["name"]], None), 200), format!("{LOGO} hud-work"));
    assert_eq!(laid_text(&named, &laid(&[&["name", "worktree"]], Some(&["worktree"])), 1), format!("{LOGO} hud-work"));
}

/// SL-D5: a layout of pinned segments only, and one with no pinned segment, render; width removes no pinned one.
#[test]
fn layout_of_only_pinned_or_of_no_pinned_segments_renders() {
    let pinned = HudData { phase: Some("building".into()), status: None, outcome: Outcome::Offline, ..op13() };
    assert_eq!(laid_text(&pinned, &laid(&[&["phase"], &["marker"]], None), 1), format!("{LOGO} {TMUX} building  offline"));
    let none = laid(&[&["spend"], &["cache"]], None);
    assert_eq!(laid_text(&op13(), &none, 200), format!("{LOGO} $3.41  {DB} 92%"));
    assert_eq!(laid_text(&op13(), &none, 1), LOGO);
}

/// SL§13 item 11, SL-D6 rule 4: each fault, in the view or in `overrides.json`, is ignored alone and the next layer
/// gives the key. `settings` is pure and has no writer, so the hook prints no line.
#[test]
fn layout_hook_uses_the_next_layer_for_a_bad_key() {
    let good = serde_json::json!({ "line1": [["work"]], "drop": ["work"] });
    for bad in [
        serde_json::json!({ "line1": [["phase"], ["work"], ["modle"]] }),
        serde_json::json!({ "line1": [["work", "model"], ["model"]] }),
        serde_json::json!({ "line1": [["work"], []] }),
        serde_json::json!({ "line1": [] }),
        serde_json::json!({ "drop": ["update", "phase"] }),
    ] {
        assert_eq!(hook_settings(None, Some(bad.clone())), Settings::default(), "{bad}");
        let over = serde_json::json!({ "statusline": bad }).to_string();
        assert_eq!(hook_settings(Some(&over), Some(good.clone())), hook_settings(None, Some(good.clone())), "{bad}");
    }
    assert_eq!(hook_settings(None, Some(good)).layout(), [["work"]]);
}

/// SL§13 item 11a: with `line1` in the view (user config) and no `drop`, a session `line1` that adds `git` gets `git`
/// removed for width at its rank of `LINE_1_DROPS`: after `tokens`, before `threshold`.
#[test]
fn layout_session_line1_that_adds_git_drops_git_at_its_rank() {
    let user = serde_json::json!({ "line1": [["work"], ["ctx", "bar", "threshold"], ["tokens"]] });
    let session = r#"{"statusline":{"line1":[["work","git"],["ctx","bar","threshold"],["tokens"]]}}"#;
    let s = hook_settings(Some(session), Some(user));
    assert_eq!(s.drop_order(), ["tokens", "git", "threshold", "bar", "ctx", "work"]);
    let full = format!("{LOGO} {BRANCH} main ↑1  {CTX} 196k/1m ▰▰▱▱▱ 600k  ↑1.2m ↓48k");
    let no_tokens = format!("{LOGO} {BRANCH} main ↑1  {CTX} 196k/1m ▰▰▱▱▱ 600k");
    let no_git = format!("{LOGO} {BRANCH} main  {CTX} 196k/1m ▰▰▱▱▱ 600k");
    let at = |w: usize| laid_text(&width_all(), &s, w as u16);
    assert_eq!(at(cells(&full)), full);
    assert_eq!(at(cells(&full) - 1), no_tokens);
    assert_eq!(at(cells(&no_tokens) - 1), no_git);
}

/// SL-5 premise: the default `line1` and the derived `drop`, set as values (the SL§6.3 example), give today's line 1
/// at each width of `width-all.json` (`h14_20_…` holds the bytes of today).
#[test]
fn layout_default_values_give_todays_line_1_at_each_width() {
    let drop =
        ["update", "trimmed", "cache", "runtime", "tokens", "threshold", "spend", "profile", "model", "bar", "stale", "worktree", "ctx", "work"];
    let set = laid(LINE_1, Some(&drop));
    let d = width_all();
    for w in 1..=200 {
        let env = renv(IconSet::Nerd, ColorMode::Ansi256, w);
        assert_eq!(zygo_hooks::statusline::render::render(&d, &env, &set), render(&d, &env), "{w}");
    }
}

// ---- SL-6: the icon set key and the colors by slot (status line design SL§6.1 rule 8, SL§6.4; SL§13 items 12-15) ----

/// Settings with the colors of `pairs`, read by `Settings::read` (a bad pair is left out).
fn colored(pairs: &[(&str, &str)]) -> Settings {
    let colors: serde_json::Map<String, Value> = pairs.iter().map(|(k, v)| (k.to_string(), Value::from(*v))).collect();
    Settings::read(&serde_json::json!({ "colors": colors })).0
}

/// The render of `d` with `s`: Nerd icons, width 200, color mode `color`.
fn painted(d: &HudData, s: &Settings, color: ColorMode) -> String {
    zygo_hooks::statusline::render::render(d, &renv(IconSet::Nerd, color, 200), s)
}

/// The style of the first cell of the first `text` in `out` (the VT parser of H§14 #3).
fn style_of(out: &str, text: &str) -> Sty {
    let g = grid(out);
    let want: Vec<char> = text.chars().collect();
    let at = (0..g.len()).find(|&i| g[i..].iter().map(|c| c.2).take(want.len()).eq(want.iter().copied()));
    g[at.unwrap_or_else(|| panic!("{text:?} in {out:?}"))].3
}

/// SL-D7, SL§13 item 12: `ZYGO_NERD_FONT=1` or `0` first, then the key when it is `nerd` or `plain`, then the rule of
/// H AU2 (`auto` and no key); `from_env` takes the key from the settings; `icons = "plain"` gives the plain golden.
#[test]
fn slcolor_icon_set_takes_the_variable_then_the_key_then_au2() {
    let cases: [(&'static [(&'static str, &'static str)], Option<Icons>, IconSet); 9] = [
        (&[], Some(Icons::Plain), IconSet::Plain),
        (&[("ZYGO_NERD_FONT", "1")], Some(Icons::Plain), IconSet::Nerd),
        (&[("ZYGO_NERD_FONT", "0")], Some(Icons::Nerd), IconSet::Plain),
        (&[("TERM", "linux")], Some(Icons::Nerd), IconSet::Nerd),
        (&[("ZYGO_NERD_FONT", "yes"), ("TERM", "dumb")], Some(Icons::Nerd), IconSet::Nerd),
        (&[("ZYGO_NERD_FONT", "yes")], Some(Icons::Plain), IconSet::Plain),
        (&[("TERM", "linux")], Some(Icons::Auto), IconSet::Plain),
        (&[("TERM", "linux")], None, IconSet::Plain),
        (&[("ZYGO_NERD_FONT", "1"), ("TERM", "linux")], Some(Icons::Auto), IconSet::Nerd),
    ];
    for (pairs, key, want) in cases {
        let env = vars(pairs);
        assert_eq!(icon_set_with(&env, key), want, "{pairs:?} {key:?}");
        assert_eq!(RenderEnv::from_env(&env, &Settings { icons: key, ..Default::default() }).icons, want, "{pairs:?} {key:?}");
    }
    // `auto` and no key give the rule of this build (on Windows the terminal variables give the plain set).
    let xterm = vars(&[("TERM", "xterm-256color")]);
    assert_eq!((icon_set_with(&xterm, Some(Icons::Auto)), icon_set_with(&xterm, None)), (icon_set(&xterm), icon_set(&xterm)));
    let key = zygo_hooks::statusline::render::render(
        &op13(),
        &renv(icon_set_with(&vars(&[]), Some(Icons::Plain)), ColorMode::Off, 200),
        &Settings::default(),
    );
    assert_eq!(key, golden("compact-plain-nocolor"));
}

/// SL§6.4, SL§13 item 13: each example value of SL§6.4 gives its codes in 256-color mode and in 16-color mode, and no
/// escape with `NO_COLOR`; `worktree = "208"` prints the default foreground in 16-color mode.
#[test]
fn slcolor_each_example_value_gives_its_codes_in_each_color_mode() {
    let model = format!("{CPU} opus-4.7");
    let cases: [(&str, Sty, Sty); 7] = [
        ("bright-magenta", (0, Some(95)), (0, Some(95))),
        ("cyan", (0, Some(36)), (0, Some(36))),
        ("208/yellow", (0, Some(1208)), (0, Some(33))),
        ("dim", (2, None), (2, None)),
        ("bold blue", (1, Some(34)), (1, Some(34))),
        ("172/yellow", (0, Some(1172)), (0, Some(33))),
        ("bold 39", (1, Some(1039)), (1, None)),
    ];
    for (value, rich, basic) in cases {
        let s = colored(&[("model", value)]);
        assert_eq!(s.colors.len(), 1, "{value}");
        assert_eq!(style_of(&painted(&op13(), &s, ColorMode::Ansi256), &model), rich, "{value}");
        assert_eq!(style_of(&painted(&op13(), &s, ColorMode::Ansi16), &model), basic, "{value}");
        assert_eq!(painted(&op13(), &s, ColorMode::Off), golden("compact-nerd-nocolor"), "{value}");
    }
    let s = colored(&[("worktree", "208")]);
    let tree = format!("{TREE} hud-work");
    let basic = painted(&op13(), &s, ColorMode::Ansi16);
    assert_eq!(style_of(&basic, &tree), (0, None));
    assert!(!basic.contains("38;5"), "{basic:?}");
    assert_eq!(style_of(&painted(&op13(), &s, ColorMode::Ansi256), &tree), (0, Some(1208)));
}

/// SL§13 items 1 and 13: with no `colors`, and with each slot set to its default text, the render gives the four
/// `compact-*.ansi` files and the two `example-*.ansi` files byte for byte.
#[test]
fn slcolor_no_colors_gives_each_golden_file() {
    let defaults: Vec<(&str, &str)> = segments().into_iter().flat_map(|(_, d)| d.slots.iter().map(|s| (s.name, s.default))).collect();
    let same = colored(&defaults);
    assert_eq!(same.colors.len(), defaults.len());
    for s in [Settings::default(), same] {
        for (name, env) in four_cases() {
            assert_eq!(zygo_hooks::statusline::render::render(&op13(), &env, &s), golden(&name), "{name}");
        }
        assert_eq!(painted(&threshold_case(), &s, ColorMode::Ansi256), golden("example-1-threshold"));
        assert_eq!(painted(&stale_case(), &s, ColorMode::Ansi256), golden("example-3-stale"));
    }
}

/// SL§6.4, H-C6, SL§13 item 14: a value with an escape character, a `;` or three words, and a slot that does not
/// exist, are ignored in the view and in `overrides.json`; the other slots keep their values; no byte of a user value
/// reaches the output.
#[test]
fn slcolor_hook_ignores_a_bad_slot_and_keeps_the_others() {
    let view =
        serde_json::json!({ "colors": { "model": "\u{1b}[31m", "nope": "red", "profile": "bold red blue", "work": "1;31", "worktree": "cyan" } });
    let s = hook_settings(None, Some(view.clone()));
    assert_eq!(s.colors.keys().collect::<Vec<_>>(), ["worktree"]);
    let over = r#"{"statusline":{"colors":{"worktree":"bold blue bold","model":"\u001b[31m","spend":"red;1","nope":"dim","profile":"dim"}}}"#;
    let s = hook_settings(Some(over), Some(view));
    assert_eq!(s.colors.keys().collect::<Vec<_>>(), ["profile", "worktree"]);
    assert_eq!((s.colors["profile"].text(), s.colors["worktree"].text()), ("dim".to_string(), "cyan".to_string()));
    let bad = hook_settings(Some(r#"{"statusline":{"colors":{"model":"\u001b[31m","work":"1;31","nope":"red"}}}"#), None);
    assert_eq!(bad, Settings::default());
    for (name, env) in four_cases() {
        assert_eq!(zygo_hooks::statusline::render::render(&op13(), &env, &bad), golden(&name), "{name}");
    }
}

/// SL§6.1 rule 8, SL§13 item 15: stale data with `model = "bright-magenta"`: the model has the style `2` alone, as each
/// proxy-derived segment with a custom color; the bytes are those of `example-3-stale.ansi`.
#[test]
fn slcolor_stale_proxy_segment_has_style_2_alone() {
    let s = colored(&[("model", "bright-magenta"), ("spend", "bold 39"), ("tokens", "bold red")]);
    assert_eq!(s.colors.len(), 3);
    let out = painted(&stale_case(), &s, ColorMode::Ansi256);
    assert_eq!(out, golden("example-3-stale"));
    assert_eq!(style_of(&out, &format!("{CPU} opus-4.7")), (2, None));
}

/// SL§6.4 "Fixed": with each slot set, the stripe, the logo, the reflection and the empty bar cells keep their
/// colors.
#[test]
fn slcolor_fixed_colors_do_not_change_with_each_slot_set() {
    let all: Vec<(&str, &str)> = segments().into_iter().flat_map(|(_, d)| d.slots.iter().map(|s| (s.name, "bold 39"))).collect();
    let s = colored(&all);
    assert_eq!(s.colors.len(), all.len());
    let out = painted(&HudData { test_line2: Some(PLAN.into()), ..op13() }, &s, ColorMode::Ansi256);
    assert!(out.starts_with(STRIPE), "{out:?}");
    assert_eq!(style_of(&out, LOGO), (1, Some(97)));
    assert_eq!(style_of(&out, REFLECTION), (2, Some(37)));
    assert_eq!(style_of(&out, "▰"), (1, Some(1039)));
    assert_eq!(style_of(&out, "▱▱▱▱"), (2, Some(32)));
    assert_eq!(style_of(&out, &format!("{CPU} opus-4.7")), (1, Some(1039)));
}

// ---- SL-14: line 2 content and width (status line design SL§6.8; SL§13 items 29-34) ----

/// The clock of the line 2 cases (`HudData.now`).
const NOW: u64 = 1_800_000_000;

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// The plan of the SL§6.8 example: 12 of 31 done, two running, one blocked, seven ready.
fn plan5() -> Plan {
    Plan {
        program: "phase5".into(),
        total: 31,
        done: 12,
        running: ids(&["CX-3", "CX-4"]),
        blocked: ids(&["PR-2"]),
        ready: ids(&["HC-1", "HC-2", "HC-5", "HC-6", "HC-7", "HC-8", "HC-9"]),
    }
}

/// The report of the SL§6.8 example: round 2, 3 minutes old.
fn report5() -> Report {
    Report { at: NOW - 180, text: "waiting on CI for CX-3".into(), program: Some("phase5".into()), round: Some(2) }
}

/// The OP13 data with the plan and the report of the example.
fn full() -> HudData {
    HudData { plan: Some(plan5()), report: Some(report5()), now: NOW, ..op13() }
}

/// The text after the `\n` of `out`.
fn line2_of(out: &str) -> &str {
    out.split_once('\n').unwrap_or_else(|| panic!("no line 2 in {out:?}")).1
}

/// The bytes of line 2 of `full()` in the golden case `name` (a `compact-*` name).
fn line2_bytes(name: &str) -> &'static str {
    match name {
        "compact-nerd-color" => {
            "\x1b[31m▌\x1b[33m▌\x1b[36m▌\x1b[0m \x1b[2;37mzʎƃo\x1b[0m \x1b[1;34m◆ phase5\x1b[0m  \x1b[32m▰\x1b[0m\x1b[2m▱▱▱▱\x1b[0m 12/31  \x1b[36m▶ CX-3 CX-4\x1b[0m  \x1b[31m✖ PR-2\x1b[0m  \x1b[2mr2  ▷ HC-1 HC-2 HC-5 +4\x1b[0m  waiting on CI for CX-3 \x1b[2m3m\x1b[0m"
        }
        "compact-plain-color" => {
            "\x1b[31m▌\x1b[33m▌\x1b[36m▌\x1b[0m    \x1b[1;34m♦ phase5\x1b[0m  \x1b[32m■\x1b[0m\x1b[2m□□□□\x1b[0m 12/31  \x1b[36m▶ CX-3 CX-4\x1b[0m  \x1b[31m✖ PR-2\x1b[0m  \x1b[2mr2  ▷ HC-1 HC-2 HC-5 +4\x1b[0m  waiting on CI for CX-3 \x1b[2m3m\x1b[0m"
        }
        "compact-nerd-nocolor" => "zʎƃo ◆ phase5  ▰▱▱▱▱ 12/31  ▶ CX-3 CX-4  ✖ PR-2  r2  ▷ HC-1 HC-2 HC-5 +4  waiting on CI for CX-3 3m",
        "compact-plain-nocolor" => "   ♦ phase5  ■□□□□ 12/31  ▶ CX-3 CX-4  ✖ PR-2  r2  ▷ HC-1 HC-2 HC-5 +4  waiting on CI for CX-3 3m",
        other => panic!("{other}"),
    }
}

/// SL§13 item 29, SL§9: each `line2-*.ansi` file is the render of `full()`: the `compact-*.ansi` line, `\n`, and line
/// 2 with each of the nine segments.
#[test]
fn line2_golden_files_hold_each_segment_in_the_four_cases() {
    let cases = four_cases();
    assert_eq!(cases.len(), 4);
    for (name, env) in cases {
        let file = name.replace("compact-", "line2-");
        let out = render(&full(), &env);
        assert_eq!(out, golden(&file), "{file}");
        assert_eq!(golden(&file), format!("{}\n{}", golden(&name), line2_bytes(&name)), "{file}");
        let text = strip(line2_of(&out));
        let nine = if name.contains("nerd") {
            ["◆ phase5", "▰▱▱▱▱", "12/31", "▶ CX-3 CX-4", "✖ PR-2", "r2", "▷ HC-1 HC-2 HC-5 +4", "waiting on CI for CX-3", " 3m"]
        } else {
            ["♦ phase5", "■□□□□", "12/31", "▶ CX-3 CX-4", "✖ PR-2", "r2", "▷ HC-1 HC-2 HC-5 +4", "waiting on CI for CX-3", " 3m"]
        };
        for want in nine {
            assert!(text.contains(want), "{file}: {want:?} in {text:?}");
        }
    }
}

/// Line 2 of `d` after the head `zʎƃo `, with Nerd icons and no color at width `w`; `None` with no line 2.
fn line2_at(d: &HudData, w: u16) -> Option<String> {
    let out = render(d, &renv(IconSet::Nerd, ColorMode::Off, w));
    let head = format!("{REFLECTION} ");
    out.split_once('\n').map(|(_, l)| l.strip_prefix(head.as_str()).unwrap_or_else(|| panic!("{l:?}")).to_string())
}

/// The line 2 segments that `text` shows, each found by its mark.
fn shown(text: &str) -> Vec<&'static str> {
    let marks = [
        ("plan.program", "◆ "),
        ("plan.bar", "▱"),
        ("plan.count", "/31"),
        ("plan.running", "▶ "),
        ("plan.blocked", "✖ "),
        ("plan.round", "r2"),
        ("plan.ready", "▷ "),
        ("plan.report", "waiting"),
        ("plan.age", " 3m"),
    ];
    marks.iter().filter(|(_, mark)| text.contains(mark)).map(|(id, _)| *id).collect()
}

/// Checks each (W, line 2 text) of `table` for `d`: the exact text, and at most W cells (head included) when W is 20
/// or more. Then for each W from 120 down to 1: no segment comes back at a smaller W, `plan.program` and `plan.count`
/// stay, and the segments go in the order `gone`.
fn width_steps(d: &HudData, table: &[(u16, &str)], gone: &[&str]) {
    for (w, want) in table {
        assert_eq!(line2_at(d, *w).as_deref(), Some(*want), "W = {w}");
        if *w >= 20 {
            assert!(cells(REFLECTION) + 1 + cells(want) <= usize::from(*w), "W = {w}: {want:?}");
        }
    }
    let (mut before, mut order) = (shown(&line2_at(d, 120).unwrap()), Vec::new());
    for w in (1..120).rev() {
        let now = shown(&line2_at(d, w).unwrap());
        assert!(now.iter().all(|id| before.contains(id)), "W = {w}: {now:?} after {before:?}");
        assert!(now.contains(&"plan.program") && now.contains(&"plan.count"), "W = {w}: {now:?}");
        order.extend(before.iter().copied().filter(|id| !now.contains(id)));
        before = now;
    }
    assert_eq!(order, gone);
}

/// SL§13 item 30, SL§6.8 "Width": from wide to narrow the sentence is cut to 20 cells first; then `plan.ready`,
/// `plan.round`, `plan.running`, `plan.blocked` and `plan.bar` go in that order, each time with the full sentence
/// back when it fits; then the sentence is cut more, and below 8 cells `plan.report` and `plan.age` go.
#[test]
fn line2_width_steps_from_wide_to_narrow() {
    let all = "◆ phase5  ▰▱▱▱▱ 12/31  ▶ CX-3 CX-4  ✖ PR-2  r2  ▷ HC-1 HC-2 HC-5 +4";
    let no_ready = "◆ phase5  ▰▱▱▱▱ 12/31  ▶ CX-3 CX-4  ✖ PR-2  r2";
    let no_round = "◆ phase5  ▰▱▱▱▱ 12/31  ▶ CX-3 CX-4  ✖ PR-2";
    let no_running = "◆ phase5  ▰▱▱▱▱ 12/31  ✖ PR-2";
    let no_blocked = "◆ phase5  ▰▱▱▱▱ 12/31";
    let no_bar = "◆ phase5  12/31";
    let row_with = |row: &str, sentence: &str| format!("{row}  {sentence} 3m");
    let (s22, s21, s20) = ("waiting on CI for CX-3", "waiting on CI for CX…", "waiting on CI for C…");
    let table: Vec<(u16, String)> = vec![
        (120, row_with(all, s22)),
        (99, row_with(all, s22)),
        (98, row_with(all, s21)),
        (97, row_with(all, s20)),
        (96, row_with(no_ready, s22)),
        (78, row_with(no_ready, s22)),
        (77, row_with(no_ready, s21)),
        (76, row_with(no_ready, s20)),
        (75, row_with(no_round, s22)),
        (74, row_with(no_round, s22)),
        (73, row_with(no_round, s21)),
        (72, row_with(no_round, s20)),
        (71, row_with(no_running, s22)),
        (61, row_with(no_running, s22)),
        (60, row_with(no_running, s21)),
        (59, row_with(no_running, s20)),
        (58, row_with(no_blocked, s22)),
        (53, row_with(no_blocked, s22)),
        (52, row_with(no_blocked, s21)),
        (51, row_with(no_blocked, s20)),
        (50, row_with(no_bar, s22)),
        (47, row_with(no_bar, s22)),
        (46, row_with(no_bar, s21)),
        (45, row_with(no_bar, s20)),
        (44, row_with(no_bar, "waiting on CI for …")),
        (33, row_with(no_bar, "waiting…")),
        (32, no_bar.to_string()),
        (20, no_bar.to_string()),
        (1, no_bar.to_string()),
    ];
    let table: Vec<(u16, &str)> = table.iter().map(|(w, t)| (*w, t.as_str())).collect();
    let gone = ["plan.ready", "plan.round", "plan.running", "plan.blocked", "plan.bar", "plan.report", "plan.age"];
    width_steps(&full(), &table, &gone);
}

/// SL§13 item 30: a sentence of 10 cells is below the floor of 20, so it is not cut while the other segments go; it is
/// cut only after `plan.bar` is gone.
#[test]
fn line2_sentence_of_10_cells_is_not_cut_while_segments_go() {
    let mut d = full();
    d.report.as_mut().unwrap().text = "CI for X-1".into();
    for w in 35..=120 {
        let line = line2_at(&d, w).unwrap();
        assert!(line.ends_with("  CI for X-1 3m"), "W = {w}: {line:?}");
    }
    assert_eq!(line2_at(&d, 35).unwrap(), "◆ phase5  12/31  CI for X-1 3m");
    assert_eq!(line2_at(&d, 34).unwrap(), "◆ phase5  12/31  CI for X… 3m");
    assert_eq!(line2_at(&d, 33).unwrap(), "◆ phase5  12/31  CI for … 3m");
    assert_eq!(line2_at(&d, 32).unwrap(), "◆ phase5  12/31");
}

/// SL§13 item 30: with no report (so no round, no sentence and no age), the same drop order applies to the segments
/// of the plan.
#[test]
fn line2_width_steps_with_no_report() {
    let d = HudData { report: None, ..full() };
    let all = "◆ phase5  ▰▱▱▱▱ 12/31  ▶ CX-3 CX-4  ✖ PR-2  ▷ HC-1 HC-2 HC-5 +4";
    let no_ready = "◆ phase5  ▰▱▱▱▱ 12/31  ▶ CX-3 CX-4  ✖ PR-2";
    let no_running = "◆ phase5  ▰▱▱▱▱ 12/31  ✖ PR-2";
    let no_blocked = "◆ phase5  ▰▱▱▱▱ 12/31";
    let no_bar = "◆ phase5  12/31";
    let table = [
        (120, all),
        (68, all),
        (67, no_ready),
        (47, no_ready),
        (46, no_running),
        (34, no_running),
        (33, no_blocked),
        (26, no_blocked),
        (25, no_bar),
        (1, no_bar),
    ];
    width_steps(&d, &table, &["plan.ready", "plan.running", "plan.blocked", "plan.bar"]);
}

/// SL§13 item 31, SL-D14: a report with no graph gives the round, the sentence and the age only; a graph with no
/// report gives no round, no sentence and no age; the bar has floor(5 × done ÷ total) filled cells; a total of 0
/// gives no bar and no count; no plan and no report give no line 2.
#[test]
fn line2_report_with_no_graph_and_graph_with_no_report() {
    let line = |d: &HudData| line2_of(&render(d, &text_env())).to_string();
    assert_eq!(line(&HudData { plan: None, ..full() }), format!("{REFLECTION} r2  waiting on CI for CX-3 3m"));
    let no_report = line(&HudData { report: None, ..full() });
    assert_eq!(no_report, format!("{REFLECTION} ◆ phase5  ▰▱▱▱▱ 12/31  ▶ CX-3 CX-4  ✖ PR-2  ▷ HC-1 HC-2 HC-5 +4"));
    for gone in ["waiting", "r2", "3m"] {
        assert!(!no_report.contains(gone), "{gone:?} in {no_report:?}");
    }
    let bar = |done: u32, total: u32| {
        let d = HudData { plan: Some(Plan { done, total, ..plan5() }), report: None, ..full() };
        line(&d).split("  ").nth(1).unwrap().to_string()
    };
    assert_eq!(bar(12, 31), "▰▱▱▱▱ 12/31");
    assert_eq!(bar(0, 31), "▱▱▱▱▱ 0/31");
    assert_eq!(bar(30, 31), "▰▰▰▰▱ 30/31");
    assert_eq!(bar(31, 31), "▰▰▰▰▰ 31/31");
    let empty = HudData { plan: Some(Plan { program: "fx".into(), ..Default::default() }), report: None, ..full() };
    assert_eq!(line(&empty), format!("{REFLECTION} ◆ fx"));
    let none = HudData { plan: None, report: None, ..full() };
    for (name, env) in four_cases() {
        assert_eq!(render(&none, &env), golden(&name), "{name}");
    }
}

/// SL§13 item 32, SL§6.7 "Age": the age text comes from `now`; above 30 minutes it takes the slot `plan.age.old`.
#[test]
fn line2_age_text_from_now_and_old_color() {
    let aged = |back: u64| HudData { report: Some(Report { at: NOW - back, ..report5() }), ..full() };
    for (back, text) in [(20, "<1m"), (3540, "59m"), (10_800, "3h")] {
        let out = render(&aged(back), &text_env());
        assert!(line2_of(&out).ends_with(&format!("waiting on CI for CX-3 {text}")), "{back}: {out:?}");
    }
    let style = |back: u64| style_of(line2_of(&render(&aged(back), &nerd())), "30m");
    assert_eq!(style(1800), (2, None));
    assert_eq!(style(1801), (0, Some(33)));
}

/// SL§13 item 33, SL§6.7 "Read", H-C6: the sentence and the program are escaped, then cut.
#[test]
fn line2_sentence_and_program_are_escaped_then_cut() {
    let said = |text: &str| HudData { report: Some(Report { text: text.into(), ..report5() }), ..full() };
    let line = |d: &HudData, w: u16| line2_of(&render(d, &renv(IconSet::Nerd, ColorMode::Off, w))).to_string();
    let sep = line(&said("a\u{2028}b"), 200);
    assert!(sep.ends_with("  a\\u{2028}b 3m"), "{sep:?}");
    let out = render(&said("\x1b[31m"), &text_env());
    assert!(!out.contains('\x1b'), "{out:?}");
    assert!(line2_of(&out).ends_with("  \\u{1b}[31m 3m"), "{out:?}");
    let long = format!("\u{202e}{}", "w".repeat(30));
    let cut = line(&said(&long), 76);
    assert!(cut.ends_with(&format!("  \\u{{202e}}{}… 3m", "w".repeat(11))), "{cut:?}");
    assert!(!cut.contains('\u{202e}'), "{cut:?}");
    let named = |program: &str| HudData { plan: Some(Plan { program: program.into(), ..plan5() }), ..full() };
    let wide = line(&named(&"abcdefghij".repeat(3)), 200);
    assert!(wide.starts_with(&format!("{REFLECTION} ◆ abcdefghijabcdefghijabc…  ")), "{wide:?}");
    let bidi = line(&named("p\u{202e}x"), 200);
    assert!(bidi.starts_with(&format!("{REFLECTION} ◆ p\\u{{202e}}x  ")), "{bidi:?}");
}

/// SL§13 item 33, H-C4: line 2 holds no number of the status (the window and the used context) and does not change
/// with the status.
#[test]
fn line2_holds_no_status_number() {
    let line = |d: &HudData| line2_of(&render(d, &text_env())).to_string();
    let full_line = line(&full());
    assert_eq!(line(&HudData { status: None, outcome: Outcome::Offline, ..full() }), full_line);
    for number in ["1m", "196k"] {
        assert!(!full_line.contains(number), "{number:?} in {full_line:?}");
    }
}

/// SL§13 item 34: `line2 = false` gives line 1 only, also with a plan and a report.
#[test]
fn line2_false_gives_one_line_with_a_plan_and_a_report() {
    for (name, env) in four_cases() {
        let out = zygo_hooks::statusline::render::render(&full(), &env, &Settings { line2: Some(false), ..Default::default() });
        assert_eq!(out, golden(&name), "{name}");
    }
}

/// SL§6.4, SL§6.8 "local": a set color of `plan.bar` shows; stale data and the outcome `ended` do not change line 2.
#[test]
fn line2_plan_bar_color_shows_and_stale_does_not_dim() {
    let out = painted(&full(), &colored(&[("plan.bar", "bold 39")]), ColorMode::Ansi256);
    assert_eq!(style_of(line2_of(&out), "▰"), (1, Some(1039)));
    let base = render(&full(), &nerd());
    let stale = render(&HudData { stale: true, ..full() }, &nerd());
    assert_ne!(stale, base);
    assert_eq!(line2_of(&stale), line2_of(&base));
    assert_eq!(style_of(line2_of(&stale), "◆ phase5"), (1, Some(34)));
    let ended = render(&HudData { outcome: Outcome::Ended, ..full() }, &nerd());
    assert_eq!(line2_of(&ended), line2_of(&base));
}

/// SL-2 seam, D67 a: with `ZYGO_TEST_LINE2` set, its text takes the place of the plan content.
#[test]
fn line2_seam_text_takes_the_place_of_the_plan() {
    let out = render(&HudData { test_line2: Some(PLAN.into()), ..full() }, &text_env());
    assert_eq!(line2_of(&out), format!("{REFLECTION} plan x"));
}

/// SL§6.7 "Read", review round 1 L1: the cut of the escaped sentence never ends inside an escape; it backs off to the
/// start of that escape, and the `…` follows the text before it.
#[test]
fn line2_cut_never_ends_inside_an_escape() {
    let d = HudData { report: Some(Report { text: "waiting on CI\u{2028}x".into(), ..report5() }), ..full() };
    // W = 97: the sentence (22 cells) is cut to 20, which falls inside `\u{2028}`.
    let line = line2_at(&d, 97).unwrap();
    assert!(line.ends_with("  waiting on CI… 3m"), "{line:?}");
    assert!(!line.contains("\\u{"), "{line:?}");
    assert!(line2_at(&d, 99).unwrap().ends_with("  waiting on CI\\u{2028}x 3m"));
}

// ---- AP-11: the mode segment names the login that pays (auth providers design A§5.8 row "status line", A-D30;
// A§5.4 login mode) ----

/// A status of a local session in `mode` whose main role resolves first to `provider` of `kind`.
fn provider_status(mode: LaunchMode, provider: Option<(&str, ProviderKind)>) -> SessionStatus {
    SessionStatus {
        mode: Some(mode),
        team_session: Some(false),
        main_provider: provider.map(|(n, _)| n.to_string()),
        main_provider_kind: provider.map(|(_, k)| k),
        ..SessionStatus::default()
    }
}

/// The `mode` segment alone: a layout of `mode` only, Nerd icons, fit width 200; `None` when it shows nothing.
fn mode_segment(status: Option<SessionStatus>, host: Option<&str>, color: ColorMode) -> Option<String> {
    let d = HudData { status, team_host: host.map(str::to_string), ..HudData::default() };
    let s = laid(&[&["mode"]], None);
    let with = zygo_hooks::statusline::render::render(&d, &renv(IconSet::Nerd, color, 200), &s);
    let without = zygo_hooks::statusline::render::render(&HudData { status: None, ..d.clone() }, &renv(IconSet::Nerd, color, 200), &s);
    let head = without.strip_suffix("  \x1b[31moffline\x1b[0m").or_else(|| without.strip_suffix("  offline")).unwrap_or(&without).to_string();
    with.strip_prefix(&head).map(|rest| rest.trim_start_matches(' ').to_string()).filter(|rest| !rest.is_empty())
}

/// A-D30: the main role's provider of kind `claude` or `codex` shows by its name in the `mode` slot (dim, as
/// before), in login mode and in key mode, and before `serve`.
#[test]
fn provider_segment_shows_the_subscription_provider_by_name() {
    for (name, kind) in [("claude", ProviderKind::Claude), ("codex", ProviderKind::Codex), ("work-max", ProviderKind::Claude)] {
        for mode in [LaunchMode::Login, LaunchMode::Key] {
            let s = provider_status(mode, Some((name, kind)));
            assert_eq!(mode_segment(Some(s.clone()), None, ColorMode::Off).as_deref(), Some(name), "{name} {mode:?}");
            assert_eq!(mode_segment(Some(s.clone()), None, ColorMode::Ansi256), Some(format!("\x1b[2m{name}\x1b[0m")), "{name} {mode:?}");
            let team = SessionStatus { team_session: Some(true), ..s };
            assert_eq!(mode_segment(Some(team), Some("zygo.example.org"), ColorMode::Off).as_deref(), Some(name), "first match wins");
        }
    }
    assert!(!mode_segment(Some(provider_status(LaunchMode::Login, Some(("claude", ProviderKind::Claude)))), None, ColorMode::Off)
        .unwrap()
        .contains("passthrough"));
}

/// AU13 as today: an `api-key` provider (or none usable) gives `local`; a team session gives `serve` with the host of
/// `ZYGO_URL`, in the slot `mode.serve` (green).
#[test]
fn provider_segment_shows_local_and_serve_as_today() {
    let api = Some(("anthropic", ProviderKind::ApiKey));
    for mode in [LaunchMode::Key, LaunchMode::Login] {
        assert_eq!(mode_segment(Some(provider_status(mode, api)), Some("h"), ColorMode::Off).as_deref(), Some("local"), "{mode:?}");
    }
    assert_eq!(mode_segment(Some(provider_status(LaunchMode::Key, None)), None, ColorMode::Off).as_deref(), Some("local"));
    assert_eq!(mode_segment(Some(provider_status(LaunchMode::Key, api)), None, ColorMode::Ansi256), Some("\x1b[2mlocal\x1b[0m".to_string()));
    let team = SessionStatus { team_session: Some(true), ..provider_status(LaunchMode::Key, api) };
    assert_eq!(mode_segment(Some(team.clone()), Some("zygo.example.org"), ColorMode::Off).as_deref(), Some("serve zygo.example.org"));
    assert_eq!(mode_segment(Some(team.clone()), None, ColorMode::Off).as_deref(), Some("serve"));
    assert_eq!(mode_segment(Some(team), Some("zygo.example.org"), ColorMode::Ansi256), Some("\x1b[32mserve zygo.example.org\x1b[0m".to_string()));
}

/// No segment when the status lacks the fields: no status, no `mode` or no `team_session` (an older proxy), and a
/// login-mode status without the provider fields (a proxy older than AP-11, whose login cannot be named). A kind that
/// this HUD does not know parses as no kind, and the reply still parses.
#[test]
fn provider_segment_is_absent_when_the_status_lacks_the_fields() {
    let claude = Some(("claude", ProviderKind::Claude));
    assert_eq!(mode_segment(None, Some("h"), ColorMode::Off), None);
    assert_eq!(mode_segment(Some(SessionStatus::default()), Some("h"), ColorMode::Off), None);
    assert_eq!(mode_segment(Some(SessionStatus { mode: None, ..provider_status(LaunchMode::Key, claude) }), None, ColorMode::Off), None);
    assert_eq!(mode_segment(Some(SessionStatus { team_session: None, ..provider_status(LaunchMode::Key, claude) }), None, ColorMode::Off), None);
    assert_eq!(mode_segment(Some(provider_status(LaunchMode::Login, None)), None, ColorMode::Off), None);
    // A reply of a proxy of AP-7 to AP-10: `mode` and `team_session`, no provider fields.
    let ap7: SessionStatus = serde_json::from_value(serde_json::json!({"session": "S1", "profile": null, "work": null, "used_context": null,
        "effective_window": null, "compact": null, "cache_read_share": null, "mode": "login", "team_session": false}))
    .unwrap();
    assert_eq!((ap7.main_provider.as_deref(), ap7.main_provider_kind), (None, None));
    assert_eq!(mode_segment(Some(ap7), None, ColorMode::Off), None);
    // A newer proxy with a kind this HUD does not know: the reply parses, the kind is unknown, the name does not show.
    let newer: SessionStatus = serde_json::from_value(serde_json::json!({"session": "S1", "profile": null, "work": null, "used_context": null,
        "effective_window": null, "compact": null, "cache_read_share": null, "mode": "login", "team_session": false,
        "main_provider": "x", "main_provider_kind": "grok"}))
    .unwrap();
    assert_eq!((newer.main_provider.as_deref(), newer.main_provider_kind), (Some("x"), None));
    assert_eq!(mode_segment(Some(newer), None, ColorMode::Off), None);
    // The two fields go on the wire under these names.
    let v = serde_json::to_value(provider_status(LaunchMode::Login, claude)).unwrap();
    assert_eq!((v["main_provider"].as_str(), v["main_provider_kind"].as_str()), (Some("claude"), Some("claude")));
    let v = serde_json::to_value(SessionStatus::default()).unwrap();
    assert!(v.get("main_provider").is_none() && v.get("main_provider_kind").is_none(), "{v}");
}

/// H-C6, AU19: a provider name is text from the config; its control characters are escaped and it is cut to 24
/// cells as the other names are.
#[test]
fn provider_segment_escapes_and_cuts_the_provider_name() {
    let raw = format!("a\x1b[31m\n{}", "b".repeat(40));
    let s = provider_status(LaunchMode::Login, Some((&raw, ProviderKind::Claude)));
    let shown = mode_segment(Some(s), None, ColorMode::Off).unwrap();
    assert_eq!(shown, format!("a\\u{{1b}}[31m\\n{}…", "b".repeat(10)));
    assert_eq!(cells(&shown), 24);
    assert!(!shown.contains('\x1b') && !shown.contains('\n'), "{shown:?}");
    let short = provider_status(LaunchMode::Login, Some(("c\u{7}", ProviderKind::Codex)));
    assert_eq!(mode_segment(Some(short), None, ColorMode::Off).as_deref(), Some("c\\u{07}"));
}

/// A§5.4, P6§7: `login_mode` is true only for a status with `mode = login`; false for `key`, for no status and for
/// a status of an older proxy that has no `mode`.
#[test]
fn provider_segment_login_mode_holds_only_for_mode_login() {
    assert!(login_mode(&SessionStatus { mode: Some(LaunchMode::Login), ..SessionStatus::default() }));
    assert!(login_mode(&provider_status(LaunchMode::Login, None)));
    assert!(!login_mode(&SessionStatus { mode: Some(LaunchMode::Key), ..SessionStatus::default() }));
    assert!(!login_mode(&provider_status(LaunchMode::Key, Some(("claude", ProviderKind::Claude)))));
    assert!(!login_mode(&SessionStatus::default()));
    let no_status: Option<SessionStatus> = HudData::default().status;
    assert!(!no_status.as_ref().is_some_and(login_mode));
    let old: SessionStatus = serde_json::from_value(serde_json::json!({"session": "S1", "profile": "p1", "work": "ENG-42",
        "used_context": 412345, "effective_window": 600000, "compact": 600000, "cache_read_share": 0.6, "expires_at": "",
        "passthrough": true}))
    .unwrap();
    assert!(!login_mode(&old));
}

// ---- hud:line2-align: the graph name of line 2 starts in the column of the branch name of line 1 (SL§6.8, change
// of 2026-12-04) ----

/// The screen column of the first `needle` in the row `row` of SGR-free text: `cells`, but a private-use (Nerd) glyph
/// is 1 cell, as Claude Code lays it out (H§12 PH6).
fn column_of(row: &str, needle: &str) -> usize {
    let at = row.find(needle).unwrap_or_else(|| panic!("{needle:?} not in {row:?}"));
    let private = row[..at].chars().filter(|c| matches!(*c as u32, 0xE000..=0xF8FF | 0xF_0000..=0xF_FFFD | 0x10_0000..=0x10_FFFD)).count();
    cells(&row[..at]) - private
}

/// The rows of `render(d, env, s)` without escapes: line 1 and line 2.
fn two_rows(d: &HudData, env: &RenderEnv, s: &Settings) -> (String, String) {
    let text = strip(&zygo_hooks::statusline::render::render(d, env, s));
    let (one, two) = text.split_once('\n').unwrap_or_else(|| panic!("no line 2 in {text:?}"));
    (one.to_string(), two.to_string())
}

/// `full()` with the segments `phase`, `name` and `mail` before the branch on line 1.
fn full_with_lead() -> HudData {
    HudData { phase: Some("building".into()), member_name: Some("lead".into()), unread: Some(3), ..full() }
}

/// The column of the graph name of line 2 when no branch shows on line 1 (the layout before 2026-12-04): the head
/// (stripe and space with color, then 4 cells), one space, the graph glyph and one space.
fn natural_program_column(env: &RenderEnv) -> usize {
    (if env.color == ColorMode::Off { 0 } else { 4 }) + 4 + 1 + 2
}

/// The operator (2026-12-04): "the graph name in statusline line2 should align with the branch name in line1". In
/// both icon sets, with and without color, the first character of `phase5` on line 2 is in the column of the first
/// character of the branch `main` on line 1; line 1 does not change.
#[test]
fn line2_graph_name_starts_in_the_column_of_the_branch_name() {
    for (name, env) in four_cases() {
        for (case, d) in [("branch first", full()), ("phase, name and mail first", full_with_lead())] {
            let (one, two) = two_rows(&d, &env, &Settings::default());
            let (branch, program) = (column_of(&one, "main"), column_of(&two, "phase5"));
            assert_eq!(program, branch, "{name}, {case}: branch at {branch}, graph name at {program}\n{one}\n{two}");
            let alone = render(&HudData { plan: None, report: None, ..d.clone() }, &env);
            assert_eq!(one, strip(&alone), "{name}, {case}: line 1 changed");
        }
    }
}

/// The operator (2026-12-08): "you just need to move the space". On an aligned line 2 the work-graph glyph stands one
/// column left of the branch glyph of line 1 and two spaces separate it from the program, so the program stays in the
/// column of the branch name.
#[test]
fn line2_graph_glyph_stands_left_of_the_branch_glyph_with_two_spaces_after_it() {
    for (name, env) in four_cases() {
        let (one, two) = two_rows(&full_with_lead(), &env, &Settings::default());
        let (branch, program) = (column_of(&one, "main"), column_of(&two, "phase5"));
        let glyph = if two.contains('◆') { "◆" } else { "♦" };
        assert_eq!(column_of(&two, glyph) + 3, branch, "{name}: the glyph is one column left of the branch glyph\n{one}\n{two}");
        assert!(two.contains(&format!("{glyph}  phase5")), "{name}: two spaces after the glyph\n{two}");
        assert_eq!(program, branch, "{name}: the program stays in the column of the branch name");
    }
}

/// With no branch on line 1 (another work source, no `work` in the layout, or `work` dropped for width), line 2
/// keeps the layout before 2026-12-04.
#[test]
fn line2_keeps_its_layout_without_the_branch_on_line_1() {
    let graph = HudData { work: Some("work-graph:P-3".into()), ..full_with_lead() };
    let no_work = Settings { line1: Some(vec![vec!["phase".into(), "name".into(), "mail".into()], vec!["model".into()]]), ..Settings::default() };
    for (name, env) in four_cases() {
        for (case, d, s) in [("graph work", &graph, &Settings::default()), ("no work in layout", &full_with_lead(), &no_work)] {
            let (_, two) = two_rows(d, &env, s);
            assert_eq!(column_of(&two, "phase5"), natural_program_column(&env), "{name}, {case}: {two:?}");
            assert!(two.contains("◆ phase5") || two.contains("♦ phase5"), "{name}, {case}: one space after the glyph: {two:?}");
        }
        // W = 8: line 1 drops `work` (the last drop), so no branch shows.
        let narrow = RenderEnv { width: 8, ..env };
        let (one, two) = two_rows(&full_with_lead(), &narrow, &Settings::default());
        assert!(!one.contains("main"), "{name}: {one:?}");
        assert_eq!(column_of(&two, "phase5"), natural_program_column(&env), "{name}, narrow: {two:?}");
    }
}

/// SL§6.8 "Width" with the padding: from W = 40 line 2 fits W, and the graph name stays under the branch name while
/// the branch shows. Below that, a row whose padding does not fit has the layout without padding.
#[test]
fn line2_aligned_row_fits_the_width() {
    for icons in [IconSet::Nerd, IconSet::Plain] {
        for w in 10..=140u16 {
            let env = renv(icons, ColorMode::Off, w);
            let (one, two) = two_rows(&full_with_lead(), &env, &Settings::default());
            assert!(cells(&two) <= usize::from(w) || w < 40, "{icons:?} W = {w}: {two:?}");
            let (program, natural) = (column_of(&two, "phase5"), natural_program_column(&env));
            if !one.contains("main") {
                assert_eq!(program, natural, "{icons:?} W = {w}\n{one}\n{two}");
                continue;
            }
            let branch = column_of(&one, "main");
            // The padding goes only when the padded row would not fit W.
            let padded_too_wide = cells(&two) as isize + branch as isize - natural as isize > w as isize;
            assert!(program == branch || (program == natural && padded_too_wide), "{icons:?} W = {w}\n{one}\n{two}");
        }
    }
}

// ---- QH-6: the quota gauge (quota HUD design Q§5.1, Q§5.4 to Q§5.6, Q§9) ----

const TWO_DAYS_4H: u64 = 2 * 86_400 + 4 * 3600;

/// OP13 data with the gauge `left` percent, the reset 2 days and 4 hours after `now` (0), the spend cleared as `compose`
/// does (Q§5.1), and the main kind `kind`.
fn gauged(left: u8, kind: ProviderKind) -> HudData {
    let mut d = op13();
    d.quota = Some(Quota { left, resets_at: Some(TWO_DAYS_4H) });
    status(&mut d).main_provider_kind = Some(kind);
    status(&mut d).spend_usd = None;
    d
}

/// The cells of the first row with the character `c` or one of `●`: their styles, in order.
fn styles_of(out: &str, chars: &[char]) -> Vec<Sty> {
    grid(out).into_iter().filter(|c| c.0 == 0 && chars.contains(&c.2)).map(|c| c.3).collect()
}

/// D21: the stacked 5h/7d bar through the built plugin: `▀`, the foreground the 5h fill, the background the 7d fill.
#[test]
fn quota_stacked_bar_encodes_five_hour_as_foreground_and_seven_day_as_background() {
    let mut d = gauged(60, ProviderKind::Claude); // 7d: 3 cells, green
    d.quota_five_left = Some(30); // 5h: 2 cells, yellow
    let colored = render(&d, &nerd());
    // Cells 0-1: yellow fg on green bg; cell 2: gray fg, the green bg stays; cells 3-4: gray on gray (bright black).
    assert!(colored.contains("5h/7d \x1b[33;42m▀▀\x1b[90m▀\x1b[100m▀▀\x1b[0m 60% left"), "{colored:?}");
    assert!(colored.contains("resets in 2d04h"), "{colored:?}");
    assert!(!colored.contains("7d ▰") && !colored.contains("5h left"), "{colored:?}");
}

/// D21: with colors off, with plain icons or with no five-hour value the bar is today's 7d-only bar.
#[test]
fn quota_stacked_bar_falls_back_to_the_seven_day_bar() {
    let mut d = gauged(60, ProviderKind::Claude);
    d.quota_five_left = Some(30);
    let off = compact_text(&d);
    assert!(off.contains("  7d ▰▰▰▱▱ 60% left · resets in 2d04h") && !off.contains('▀'), "{off:?}");
    let plain = render(&d, &renv(IconSet::Plain, ColorMode::Ansi256, 200));
    assert!(!plain.contains('▀') && plain.contains("7d "), "{plain:?}");
    d.quota_five_left = None;
    let none = render(&d, &nerd());
    assert!(!none.contains('▀') && none.contains("7d "), "{none:?}");
}

#[test]
fn quota_examples_of_the_bar_text_cells_and_slot() {
    // (L, text, SGR of the filled cells)
    for (left, text, sgr) in [
        (100, "7d ▰▰▰▰▰ 100% left · resets in 2d04h", "32"),
        (60, "7d ▰▰▰▱▱ 60% left · resets in 2d04h", "32"),
        (30, "7d ▰▰▱▱▱ 30% left · resets in 2d04h", "33"),
        (10, "7d ▰▱▱▱▱ 10% left · resets in 2d04h", "31"),
        (0, "7d ▱▱▱▱▱ 0% left · resets in 2d04h", ""),
    ] {
        let d = gauged(left, ProviderKind::Claude);
        let line = compact_text(&d);
        assert!(line.contains(&format!("  {text}")), "{left}: {line:?}");
        let colored = render(&d, &nerd());
        let colored = colored.split("7d ").nth(1).unwrap_or_default();
        if sgr.is_empty() {
            assert!(!colored.contains("m▰"), "{left}: {colored:?}");
            assert!(colored.contains("\x1b[2m▱▱▱▱▱"), "{left}: {colored:?}");
        } else {
            let filled = "▰".repeat(text.matches('▰').count());
            assert!(colored.contains(&format!("\x1b[{sgr}m{filled}\x1b[")), "{left}: {colored:?}");
        }
    }
}

#[test]
fn quota_level_edges_are_41_40_15_14() {
    for (left, sgr) in [(41, "32"), (40, "33"), (15, "33"), (14, "31")] {
        let out = render(&gauged(left, ProviderKind::Claude), &nerd());
        let gauge = out.split("7d ").nth(1).unwrap_or_default();
        assert!(gauge.starts_with(&format!("\x1b[{sgr}m▰")), "{left}: {out:?}");
    }
}

#[test]
fn quota_small_shares_keep_one_cell_and_zero_none() {
    for (left, filled) in [(1, 1), (9, 1), (10, 1), (0, 0)] {
        let line = compact_text(&gauged(left, ProviderKind::Claude));
        assert_eq!(line.matches('▰').count() - op13_filled(), filled, "{left}: {line:?}");
    }
}

/// The filled cells of the context bar of OP13.
fn op13_filled() -> usize {
    compact_text(&op13()).matches('▰').count()
}

#[test]
fn quota_a_narrow_width_drops_the_reset_first_then_the_gauge_after_spend() {
    let d = gauged(60, ProviderKind::Claude);
    let full = strip(&render(&d, &text_env()));
    let line = full.lines().next().unwrap().to_string();
    let w = cells(&line);
    let at = |width: usize| strip(&render(&d, &renv(IconSet::Nerd, ColorMode::Off, width as u16)));
    // `update` is not set, so `quota.reset` is the first to go.
    let first = at(w - 1);
    assert!(first.contains("7d ▰▰▰▱▱ 60% left") && !first.contains("resets in"), "{first:?}");
    // Narrower: the segments that rank before `quota` go; `quota.reset` never shows without `quota`.
    for width in (20..w).rev() {
        let out = at(width);
        assert!(!out.contains("resets in") || out.contains("% left"), "{width}: {out:?}");
        if !out.contains("% left") {
            assert!(out.contains("opus") || cells(&out) <= width, "{width}: {out:?}");
            return;
        }
        assert!(!out.contains("resets in") || width >= w, "{width}: {out:?}");
    }
    panic!("the gauge never dropped");
}

#[test]
fn quota_the_gauge_drops_after_spend_with_the_default_order() {
    let drops = LINE_1_DROPS;
    let at = |id: &str| drops.iter().position(|d| *d == id).unwrap();
    assert_eq!([at("quota.reset"), at("spend") + 1], [0, at("quota")]);
}

#[test]
fn quota_override_of_quota_mid_applies_and_no_color_prints_no_escape() {
    let d = gauged(30, ProviderKind::Claude);
    let mut colors = std::collections::BTreeMap::new();
    colors.insert("quota.mid".to_string(), zygo_core::statusline::Color::parse("blue").unwrap());
    let out = zygo_hooks::statusline::render::render(&d, &nerd(), &Settings { colors, ..Default::default() });
    assert!(out.contains("\x1b[34m▰▰"), "{out:?}");
    assert!(!render(&d, &text_env()).contains('\x1b'));
}

#[test]
fn quota_replaces_spend_and_the_plain_set_uses_squares() {
    let with_gauge = compact_text(&gauged(60, ProviderKind::Claude));
    assert!(!with_gauge.contains('$'), "{with_gauge:?}");
    let without = compact_text(&op13());
    assert!(without.contains("$3.41") && !without.contains("% left"), "{without:?}");
    let plain = render(&gauged(60, ProviderKind::Claude), &renv(IconSet::Plain, ColorMode::Off, 200));
    assert!(plain.contains("7d ■■■□□ 60% left · resets in 2d04h"), "{plain:?}");
}

#[test]
fn quota_stale_dims_the_codex_gauge_and_not_the_claude_gauge() {
    let stale = |kind: ProviderKind| HudData { stale: true, ..gauged(60, kind) };
    let cells_of = |d: &HudData| styles_of(&render(d, &nerd()), &['▰', '▱']);
    let codex = cells_of(&stale(ProviderKind::Codex));
    assert!(!codex.is_empty() && codex.iter().all(|s| s.0 == 2), "{codex:?}");
    let claude = cells_of(&stale(ProviderKind::Claude));
    // The context bar is dim when stale (first five cells); the gauge cells follow: filled green, empty dim.
    let gauge = &claude[claude.len() - 5..];
    assert_eq!(gauge[0], (0, Some(32)), "{claude:?}");
    let reset = grid(&render(&stale(ProviderKind::Claude), &nerd()));
    let r = reset.iter().find(|c| c.2 == '·').unwrap();
    assert_eq!(r.3, (2, None), "quota.reset keeps the slot style: dim by default");
}

// ---- review fix M1: the alignment needs the graph glyph of `plan.program` ----

/// A plan with no `plan.program` run (the plugin is off, missing or over its call limit) does not panic and gives
/// line 2 as it is without the alignment, while the branch shows on line 1.
#[test]
fn line2_without_plan_program_is_not_aligned_and_does_not_panic() {
    use zygo_core::module::Line;
    use zygo_hooks::statusline::plugins::{test_default_set, PluginSegment};
    let seg = |name: &str, line, text: &str| PluginSegment {
        name: name.into(),
        text: String::new(),
        drop: 0,
        line,
        runs: vec![("=dim".into(), text.into())],
    };
    let env = renv(IconSet::Nerd, ColorMode::Off, 120);
    let render_in = |plugins: Vec<PluginSegment>| {
        let d = HudData { plugins, work: None, ..full_with_lead() };
        test_default_set::without(|| strip(&zygo_hooks::statusline::render::render(&d, &env, &Settings::default())))
    };
    // No plan segment at all: line 2 is the head alone.
    let text = render_in(vec![seg("work", Line::One, "main")]);
    let (one, two) = text.split_once('\n').unwrap_or_else(|| panic!("no line 2 in {text:?}"));
    assert!(one.contains("main"), "{one:?}");
    assert_eq!(two.trim_end(), REFLECTION);
    // Another plan segment: one gap after the head, as with no branch.
    let text = render_in(vec![seg("work", Line::One, "main"), seg("plan.count", Line::Two, "12/31")]);
    assert_eq!(text.split_once('\n').unwrap().1, format!("{REFLECTION} 12/31"));
}

// ---- the spend hides only when the quota gauge draws ----

/// Spend (Q§5.2, segment 12a): the gauge replaces the spend only when a plugin draws the `quota` segment. A set with no
/// `quota` segment (the legacy `zygo-hud`), or a `quota` call with no content, keeps the spend.
#[test]
fn quota_hides_the_spend_only_when_the_gauge_draws() {
    use zygo_core::module::Line;
    use zygo_hooks::statusline::plugins::{test_default_set, PluginSegment};
    let seg = |name: &str, text: &str| PluginSegment {
        name: name.into(),
        text: String::new(),
        drop: 0,
        line: Line::One,
        runs: if text.is_empty() { vec![] } else { vec![("=dim".into(), text.into())] },
    };
    let env = renv(IconSet::Nerd, ColorMode::Off, 200);
    let render_in = |plugins: Vec<PluginSegment>| {
        let mut d = op13();
        d.quota = Some(Quota { left: 60, resets_at: Some(TWO_DAYS_4H) });
        status(&mut d).main_provider_kind = Some(ProviderKind::Claude);
        let d = HudData { plugins, ..d };
        test_default_set::without(|| strip(&zygo_hooks::statusline::render::render(&d, &env, &Settings::default())))
    };
    let first = |t: String| t.lines().next().unwrap_or_default().to_string();
    let no_quota = first(render_in(vec![seg("spend", "$3.41")]));
    assert!(no_quota.contains("$3.41"), "no quota segment: {no_quota:?}");
    let empty_quota = first(render_in(vec![seg("spend", "$3.41"), seg("quota", "")]));
    assert!(empty_quota.contains("$3.41"), "quota with no content: {empty_quota:?}");
    let gauge = first(render_in(vec![seg("spend", "$3.41"), seg("quota", "7d 60% left")]));
    assert!(gauge.contains("60% left") && !gauge.contains("$3.41"), "gauge draws: {gauge:?}");
}

// ---- the ambiguous outcome (status line design SL§6.6, SL-D10 rule 6) ----

const AMBIGUOUS: &str = "⚠ 2 open programs: close one or pick with zygo statusline program <name>";

/// An execute run with two open programs and no plan.
fn ambiguous(n: usize) -> HudData {
    HudData { plan: None, report: None, ambiguous: Some(n), ..full() }
}

/// With an execute run, two open programs and no pick, line 2 is the one warning; `icons plain` has `!` for the sign.
#[test]
fn ambiguous_line_2_is_the_warning_text() {
    let out = render(&ambiguous(2), &text_env());
    assert_eq!(line2_of(&out), format!("{REFLECTION} {AMBIGUOUS}"));
    assert_eq!(line2_at(&ambiguous(7), 200).as_deref(), Some(AMBIGUOUS.replace('2', "7").as_str()));
    let plain = render(&ambiguous(2), &RenderEnv { icons: IconSet::Plain, ..text_env() });
    assert_eq!(strip(line2_of(&plain)).trim_start(), AMBIGUOUS.replace('⚠', "!"));
}

/// The warning is in the warning style of the status line (yellow), after the head.
#[test]
fn ambiguous_line_2_is_yellow() {
    let out = painted(&ambiguous(2), &Settings::default(), ColorMode::Ansi256);
    assert!(line2_of(&out).ends_with(&format!("\x1b[33m{AMBIGUOUS}\x1b[0m")), "{out:?}");
}

/// It shows only in an execute run and not with `line2 = false`; a plan is shown in its place.
#[test]
fn ambiguous_line_2_needs_the_run_and_line2_on() {
    let off = zygo_hooks::statusline::render::render(&ambiguous(2), &text_env(), &Settings { line2: Some(false), ..Default::default() });
    assert_eq!(off.lines().count(), 1, "{off}");
    let idle = render(&HudData { in_run: false, ..ambiguous(2) }, &text_env());
    assert_eq!(idle.lines().count(), 1, "{idle}");
    let none = render(&HudData { ambiguous: None, plan: None, report: None, ..full() }, &text_env());
    assert_eq!(none.lines().count(), 1, "{none}");
    let both = render(&HudData { ambiguous: Some(2), ..full() }, &text_env());
    assert!(!line2_of(&both).contains("open programs"), "{both}");
}

/// Width: the row is fitted by dropping the hint; a row that does not fit then is printed as it is.
#[test]
fn ambiguous_line_2_drops_its_hint_when_narrow() {
    let whole = cells(REFLECTION) + 1 + cells(AMBIGUOUS);
    assert_eq!(line2_at(&ambiguous(2), whole as u16).as_deref(), Some(AMBIGUOUS));
    assert_eq!(line2_at(&ambiguous(2), whole as u16 - 1).as_deref(), Some("⚠ 2 open programs"));
    assert_eq!(line2_at(&ambiguous(2), 5).as_deref(), Some("⚠ 2 open programs"));
}
