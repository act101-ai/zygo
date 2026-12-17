//! PH-20: the filters of the plugin `zygo-shaping` take the places of the core steps they replace (plugin host design
//! PH§6.1 row `zygo-shaping`, PH§6.13): `dedup` at step 2 (O§7.5), the runner filters at step 3 (O§7.6). The core
//! keeps the eligibility rules (the reuse rule, the runners of the command parse), the step names of the marker and
//! the shaper names of `trims.shaper`.
mod common {
    pub mod shaping_plugin;
}

use common::shaping_plugin::{self as plugin, dedup::dedup, runner};
use zygo_results::shape::command::{parse, Runner, ALL_RUNNERS};
use zygo_results::shape::{self, Filter, Filtered, Place, ShapeInput, Shaped, Shaper, Step, PLACED, SHAPING_PLUGIN};
use zygo_results::Kind;

const T: u64 = 16384;

fn input(cmd: Option<&str>) -> ShapeInput {
    ShapeInput { parsed: cmd.map(parse), kind: Kind::Text, threshold: T }
}

/// A libtest run with `n` passed tests and `b` cargo progress lines.
fn libtest_run(n: usize, b: usize) -> String {
    let mut t = String::new();
    for i in 0..b {
        t.push_str(&format!("   Compiling crate_number_{i} v0.1.0 (/home/user/project/crate_number_{i})\n"));
    }
    t.push_str(&format!("running {n} tests\n"));
    for i in 0..n {
        t.push_str(&format!("test tests::the_case_number_{i}_holds ... ok\n"));
    }
    t.push_str(&format!("\ntest result: ok. {n} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n"));
    t
}

/// A filter with a fixed reply, of the plugin `plugin`.
struct Fixed {
    plugin: &'static str,
    name: &'static str,
    reply: Option<String>,
    calls: usize,
}

impl Filter for Fixed {
    fn name(&self) -> &str {
        self.name
    }
    fn plugin(&self) -> &str {
        self.plugin
    }
    fn matches(&mut self, _: &str) -> bool {
        true
    }
    fn shape(&mut self, _: &str, _: &str) -> Option<String> {
        self.calls += 1;
        self.reply.clone()
    }
}

fn fixed(plugin: &'static str, name: &'static str, reply: Option<&str>) -> Fixed {
    Fixed { plugin, name, reply: reply.map(String::from), calls: 0 }
}

#[test]
fn the_placed_filters_are_those_of_the_plugin_in_its_order() {
    assert_eq!(SHAPING_PLUGIN, "zygo-shaping");
    let mut last_idx: Option<usize> = None;
    for &(name, r) in plugin::filters::FILTERS.iter() {
        let Some(idx) = PLACED.iter().position(|&(n, _, _)| n == name) else {
            continue;
        };
        if let Some(prev) = last_idx {
            assert!(idx > prev, "{name} out of order in PLACED");
        }
        last_idx = Some(idx);
        let (_, place, shaper) = PLACED[idx];
        match (place, r) {
            (Place::Dedup, None) => assert_eq!(shaper, Shaper::Dedup, "{name}"),
            (Place::Runner(a), Some(b)) => {
                assert_eq!(a, b, "{name}");
                let row = runner::RUNNERS.iter().find(|row| row.id == a).expect("a row of the runner");
                assert_eq!(row.shaper, shaper, "{name}");
            }
            _ => panic!("{name}: the place differs from the plugin's runner"),
        }
    }
    for &(name, _, _) in &PLACED {
        if name != "js-test" {
            assert!(plugin::filters::FILTERS.iter().any(|&(n, _)| n == name), "missing {name}");
        }
    }
    assert!(PLACED.iter().any(|&(n, p, s)| n == "js-test" && p == Place::Runner(Runner::JsTest) && s == Shaper::JsTest));
    // O§7.6: the runners of a wrapper command are tried in the order of the runner table of the plugin.
    assert_eq!(ALL_RUNNERS, runner::RUNNERS.iter().take(ALL_RUNNERS.len()).map(|row| row.id).collect::<Vec<_>>().as_slice());
}

#[test]
fn with_no_filter_the_core_gives_no_dedup_and_no_runner_view() {
    let raw = libtest_run(40, 0) + "x\nx\nx\nx\n";
    let out = shape::run(&raw, &input(Some("cargo test")));
    assert_eq!(out, Shaped { text: raw.clone(), steps: vec![], shaper: None, size_view: false });
}

#[test]
fn dedup_takes_the_place_of_step_2_and_the_runner_filter_that_of_step_3() {
    let raw = libtest_run(40, 0) + "warning: x\nwarning: x\nwarning: x\n";
    let counted = dedup(&raw).unwrap();
    let want = runner::libtest(&counted).unwrap().0;
    let (out, filtered) = plugin::run_with(&raw, &input(Some("cargo test")), "cargo test");
    assert_eq!(
        out,
        Shaped { text: want, steps: vec![Step::RepeatedLinesCounted, Step::PassedTestsHidden], shaper: Some(Shaper::Libtest), size_view: false }
    );
    assert_eq!(filtered, Filtered::default(), "a placed filter is a core step of the marker, not a filter name");
}

#[test]
fn dedup_is_not_called_for_text_the_model_may_reuse() {
    let raw = "x\nx\nx\nx\n".repeat(3);
    let mut d = fixed(SHAPING_PLUGIN, "dedup", Some("y"));
    let out = shape::run_with(&raw, &input(Some("git diff")), "git diff", &mut [&mut d]).0;
    assert_eq!(d.calls, 0);
    assert_eq!(out.text, raw);
    let out = shape::run_with(&raw, &input(Some("make")), "make", &mut [&mut d]).0;
    assert_eq!(d.calls, 1);
    assert_eq!((out.text.as_str(), out.steps, out.shaper), ("y", vec![Step::RepeatedLinesCounted], Some(Shaper::Dedup)));
}

#[test]
fn dedup_reply_equal_to_its_input_records_no_step_2() {
    let raw = "some long output of a make run\n".repeat(4);
    let mut same = fixed(SHAPING_PLUGIN, "dedup", Some(&raw));
    let out = shape::run_with(&raw, &input(Some("make")), "make", &mut [&mut same]).0;
    assert_eq!(same.calls, 1);
    assert_eq!(out, Shaped { text: raw.clone(), steps: vec![], shaper: None, size_view: false });
    let mut diff = fixed(SHAPING_PLUGIN, "dedup", Some("y"));
    let out = shape::run_with(&raw, &input(Some("make")), "make", &mut [&mut diff]).0;
    assert_eq!((out.text.as_str(), out.steps, out.shaper), ("y", vec![Step::RepeatedLinesCounted], Some(Shaper::Dedup)));
}

#[test]
fn the_first_runner_that_confirms_decides_even_with_no_view() {
    let raw = "some long output of a test run\n".repeat(4);
    // The runners of the command parse, in their order; the order of the filters does not count.
    let cmd = "pytest; cargo test && go test ./...";
    assert_eq!(parse(cmd).runners, [Runner::Pytest, Runner::Libtest, Runner::Gotest]);
    let mut pytest = fixed(SHAPING_PLUGIN, "pytest", None);
    let mut libtest = fixed(SHAPING_PLUGIN, "cargo-test", Some(&raw));
    let mut gotest = fixed(SHAPING_PLUGIN, "go-test", Some("short"));
    let out = shape::run_with(&raw, &input(Some(cmd)), cmd, &mut [&mut gotest, &mut libtest, &mut pytest]).0;
    assert_eq!((pytest.calls, libtest.calls, gotest.calls), (1, 1, 0), "cargo-test confirms with the text unchanged");
    assert_eq!(out, Shaped { text: raw.clone(), steps: vec![], shaper: None, size_view: false });
    // A wrapper command names the runners in the order of the table (without pytest, O§7.6 live output).
    assert_eq!(parse("make test").runners, [Runner::Libtest, Runner::Gotest]);
    // Only the runners of the command are tried.
    let mut gotest = fixed(SHAPING_PLUGIN, "go-test", Some("short"));
    let out = shape::run_with(&raw, &input(Some("cargo test")), "cargo test", &mut [&mut gotest]).0;
    assert_eq!((gotest.calls, out.text), (0, raw.clone()));
    let out = shape::run_with(&raw, &input(Some("go test ./...")), "go test ./...", &mut [&mut gotest]).0;
    assert_eq!(out, Shaped { text: "short".into(), steps: vec![Step::PassedTestsHidden], shaper: Some(Shaper::Gotest), size_view: false });
}

#[test]
fn a_filter_of_the_name_from_another_plugin_is_a_filter_after_step_3() {
    let raw = "x\nx\nx\nx\n".repeat(3);
    let mut d = fixed("other", "dedup", Some("y"));
    let (out, filtered) = shape::run_with(&raw, &input(Some("make")), "make", &mut [&mut d]);
    assert_eq!((out.text.as_str(), out.steps, out.shaper), ("y", vec![], None));
    assert_eq!(filtered, Filtered { names: vec!["dedup".into()], last: true });
}

#[test]
fn the_libtest_steps_name_what_its_view_hid() {
    for (n, b, want) in [
        (40, 0, vec![Step::PassedTestsHidden]),
        (0, 40, vec![Step::BuildProgressHidden]),
        (40, 40, vec![Step::PassedTestsHidden, Step::BuildProgressHidden]),
    ] {
        let raw = libtest_run(n, b);
        let out = plugin::run(&raw, &input(Some("cargo test")));
        assert_eq!(out.text, runner::libtest(&raw).unwrap().0, "{n} {b}");
        assert_eq!(out.steps, want, "{n} {b}");
        assert_eq!(out.shaper, Some(Shaper::Libtest));
    }
    // A note line that the raw text holds already names no step.
    let raw = format!("[zygo: 3 build progress lines hidden]\n{}", libtest_run(40, 0));
    assert_eq!(plugin::run(&raw, &input(Some("cargo test"))).steps, vec![Step::PassedTestsHidden]);
}

#[test]
fn a_runner_view_that_is_not_shorter_is_no_change() {
    let raw = "a test run\n".repeat(4);
    let longer = raw.clone() + "more";
    let mut f = fixed(SHAPING_PLUGIN, "cargo-test", Some(&longer));
    let out = shape::run_with(&raw, &input(Some("cargo test")), "cargo test", &mut [&mut f]).0;
    assert_eq!(out, Shaped { text: raw.clone(), steps: vec![], shaper: None, size_view: false });
}

#[test]
fn js_test_is_a_placed_runner_filter() {
    assert!(PLACED.contains(&("js-test", Place::Runner(Runner::JsTest), Shaper::JsTest)));
    let raw = " ✓ a.test.ts (3 tests) 10ms\n".repeat(4);
    let mut f = fixed(SHAPING_PLUGIN, "js-test", Some("short view"));
    let (out, filtered) = shape::run_with(&raw, &input(Some("npx vitest run")), "npx vitest run", &mut [&mut f]);
    assert_eq!(f.calls, 1);
    assert_eq!(out, Shaped { text: "short view".into(), steps: vec![Step::PassedTestsHidden], shaper: Some(Shaper::JsTest), size_view: false });
    assert_eq!(filtered, Filtered::default());
}

#[test]
fn non_placed_filter_skips_when_reuse_or_structured_and_runs_otherwise() {
    let raw = "x\nx\nx\nx\n".repeat(3);
    for cmd in ["git diff", "cargo build --message-format json", "eslint --format=json src/", "gh pr checks --json name"] {
        let mut f = fixed("other", "custom-toml", Some("y"));
        let (out, filtered) = shape::run_with(&raw, &input(Some(cmd)), cmd, &mut [&mut f]);
        assert_eq!(f.calls, 0, "{cmd}");
        assert_eq!(out.text, raw, "{cmd}");
        assert_eq!(filtered, Filtered::default(), "{cmd}");
    }
    let mut f = fixed("other", "custom-toml", Some("y"));
    let (out, filtered) = shape::run_with(&raw, &input(Some("cargo build")), "cargo build", &mut [&mut f]);
    assert_eq!(f.calls, 1);
    assert_eq!(out.text, "y");
    assert_eq!(filtered, Filtered { names: vec!["custom-toml".into()], last: true });
}
