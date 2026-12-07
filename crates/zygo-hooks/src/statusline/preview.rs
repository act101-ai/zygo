//! The status line preview of `zygo doctor` (status line design SL§6.5, SL§10): fixed sample data, rendered with the
//! settings in effect. Pure: no clock, no file, no environment.

use zygo_config::ProviderKind;
use zygo_core::statusline::Settings;
use zygo_proxy::client::{LaunchMode, SessionStatus};
use zygo_work::plan::Plan;
use zygo_work::plan_report::Report;

use super::render::{render, HudData, Outcome, Quota, RenderEnv};

/// The sample data of the preview (SL§10): compiled in, fixed values. Each segment of line 1 and of line 2 has
/// content, but `spend` and `stale`. The quota clears `spend` (D13), so the sample has no spend. `stale` shares one marker
/// with `marker` (SL§6.1 rule 1), and the sample shows `suspended`, so no proxy-derived run is dim and each changed
/// color shows. The member name is not the worktree name, so `name` shows.
pub fn sample() -> HudData {
    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    HudData {
        status: Some(SessionStatus {
            session: "sample".into(),
            model: Some("opus-4.7".into()),
            used_context: Some(84_000),
            context_window: Some(200_000),
            threshold: Some(160_000),
            tokens_in: Some(1_250_000),
            tokens_out: Some(48_000),
            // D13, D17: the composed data of a quota clears the spend, so the sample has none.
            spend_usd: None,
            requests_total: Some(40),
            requests_priced: Some(40),
            cache_read_share: Some(0.82),
            mode: Some(LaunchMode::Key),
            team_session: Some(true),
            main_provider_kind: Some(ProviderKind::Claude),
            ..SessionStatus::default()
        }),
        stale: false,
        outcome: Outcome::Suspended,
        work: Some("work-graph:P-3".into()),
        worktree: Some("feature-x".into()),
        branch: Some("feature-x".into()),
        ahead: Some(2),
        behind: Some(1),
        profile: Some("review".into()),
        effort: Some("high".into()),
        trimmed_bytes: Some(96_000),
        phase: Some("building".into()),
        member_name: Some("lead".into()),
        unread: Some(3),
        run_time: Some(5_400),
        team_host: Some("zygo.example".into()),
        update: Some("0.5.1".into()),
        plan: Some(Plan {
            program: "sample".into(),
            total: 12,
            done: 7,
            running: ids(&["A-3", "A-4"]),
            blocked: ids(&["B-1"]),
            ready: ids(&["C-2", "C-5", "C-6", "C-7"]),
        }),
        report: Some(Report { at: 1_000_000, text: "review round 1 passed".into(), program: Some("sample".into()), round: Some(2) }),
        now: 1_000_300,
        // D13: the quota of the main provider kind (`claude`) shows in place of the spend; it resets in 2 d 4 h.
        quota: Some(Quota { left: 60, resets_at: Some(1_000_300 + 2 * 86_400 + 4 * 3_600) }),
        // The preview shows what line 2 looks like, so the sample is in an execute run (L§6.12, SL§6.8).
        in_run: true,
        ..HudData::default()
    }
}

/// Line 1 and line 2 of `render` for `sample()`; the second item is empty when there is no line 2.
pub fn lines(env: &RenderEnv, settings: &Settings) -> [String; 2] {
    lines_of(&sample(), env, settings)
}

/// [`lines`] for the data `d`: `sample()` with the segments of the plugins (`HudData::plugins`; PH-18).
pub fn lines_of(d: &HudData, env: &RenderEnv, settings: &Settings) -> [String; 2] {
    let text = render(d, env, settings);
    match text.split_once('\n') {
        Some((one, two)) => [one.to_string(), two.to_string()],
        None => [text, String::new()],
    }
}

#[cfg(test)]
mod tests {
    use zygo_core::module::{segments, Line};
    use zygo_core::statusline::check_color;
    use zygo_work::plan_report::age;

    use super::super::render::{ColorMode, IconSet};
    use super::*;

    const PLAIN_OFF: RenderEnv = RenderEnv { icons: IconSet::Plain, color: ColorMode::Off, width: 1000, force_panic: false };

    /// Settings with line 1 = one group of `ids`, and no line 2.
    fn only(ids: &[&str]) -> Settings {
        Settings { line1: Some(vec![ids.iter().map(|s| s.to_string()).collect()]), line2: Some(false), ..Settings::default() }
    }

    /// SL§10: each segment of line 1 that a layout can hold has content in the sample, and line 2 shows each part.
    #[test]
    fn preview_sample_gives_each_segment_content() {
        let head = render(&HudData::default(), &PLAIN_OFF, &only(&["update"]));
        for (_, d) in segments() {
            // SL§6.1 rule 1: `stale` and `marker` share one marker; the sample shows `marker` (`suspended`).
            // D13: the quota clears `spend`, so the sample shows no spend.
            if d.line != Line::One || d.name == "stale" || d.name == "spend" {
                continue;
            }
            assert_ne!(lines(&PLAIN_OFF, &only(&[d.name]))[0], head, "{}", d.name);
        }
        let two = &lines(&PLAIN_OFF, &Settings::default())[1];
        let s = sample();
        let (plan, report) = (s.plan.as_ref().unwrap(), s.report.as_ref().unwrap());
        assert!(plan.done >= 1, "{plan:?}");
        let count = format!("{}/{}", plan.done, plan.total);
        let round = format!("r{}", report.round.unwrap());
        for part in [&plan.program, &count, &plan.running[0], &plan.blocked[0], &plan.ready[0], &round, &report.text, &age(report.at, s.now)] {
            assert!(two.contains(part.as_str()), "{part}: {two:?}");
        }
    }

    /// Q§5.7, D13: the sample shows the quota block in place of the spend.
    #[test]
    fn preview_sample_shows_the_quota_in_place_of_the_spend() {
        let one = &lines(&PLAIN_OFF, &Settings { line2: Some(false), ..Settings::default() })[0];
        assert!(one.contains("7d ■■■□□ 60% left · resets in 2d04h"), "{one:?}");
        assert!(!one.contains('$'), "{one:?}");
    }

    /// SL§13 item 19: the preview follows a custom `line1` and a changed color.
    #[test]
    fn preview_lines_follow_line1_and_a_color() {
        let mut s = Settings { line1: Some(vec![vec!["model".into()], vec!["ctx".into()]]), ..Settings::default() };
        s.colors.insert("model".into(), check_color("model", "208").unwrap());
        let rich = RenderEnv { color: ColorMode::Ansi256, ..PLAIN_OFF };
        let one = &lines(&rich, &s)[0];
        assert!(one.contains("38;5;208"), "{one:?}");
        let off = &lines(&PLAIN_OFF, &s)[0];
        assert_ne!(off, &lines(&PLAIN_OFF, &Settings::default())[0]);
        let model = sample().status.unwrap().model.unwrap();
        let ctx = super::super::render::glyphs(IconSet::Plain).iter().find(|(n, _)| *n == "ctx").unwrap().1;
        let (m, c) = (off.find(model.as_str()), off.find(&format!("{ctx} ")));
        assert!(m.is_some() && c.is_some() && m < c, "{off:?}");
    }

    /// SL-D15: `line2 = false` gives line 1 only.
    #[test]
    fn preview_lines_with_line2_false_give_an_empty_second_line() {
        let [one, two] = lines(&PLAIN_OFF, &Settings { line2: Some(false), ..Settings::default() });
        let full = lines(&PLAIN_OFF, &Settings::default());
        assert_eq!(two, "");
        assert_eq!(one, full[0]);
        assert!(!full[1].is_empty(), "{full:?}");
    }

    /// SL§6.5: with the color mode off neither line holds an escape character, in both icon sets.
    #[test]
    fn preview_lines_with_color_off_hold_no_escape() {
        for icons in [IconSet::Plain, IconSet::Nerd] {
            let off = lines(&RenderEnv { icons, ..PLAIN_OFF }, &Settings::default());
            assert!(off.iter().all(|l| !l.contains('\x1b')), "{off:?}");
            let on = lines(&RenderEnv { icons, color: ColorMode::Ansi16, ..PLAIN_OFF }, &Settings::default());
            assert!(on.iter().all(|l| l.contains('\x1b')), "{on:?}");
        }
    }
}
