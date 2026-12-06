//! The runner filters of `zygo-shaping` in the core pipeline (O§7.3 step 3, O§7.6; PH-20): the pipeline tests of the
//! pytest and go test views, which run the command parse of the core with the filters of the plugin.
mod common {
    pub mod shaping_plugin;
}

use common::shaping_plugin::{
    self as plugin,
    runner::{gotest, pytest},
};
use std::path::PathBuf;
use zygo_results::shape::command::parse;
use zygo_results::shape::command::Runner::Pytest;
use zygo_results::shape::{ShapeInput, Shaped, Shaper, Step};
use zygo_results::Kind;
use Step::PassedTestsHidden as Passed;

/// The O§7.2 raw text and the `must_keep` lines of a case under `fixtures/shaping/<dir>/<name>/`.
fn case_in(dir: &str, name: &str) -> (String, Vec<String>) {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shaping").join(dir).join(name);
    let read = |f: &str| String::from_utf8(std::fs::read(p.join(f)).unwrap()).unwrap();
    let (so, se) = (read("stdout"), read("stderr"));
    let mut raw = so.clone();
    if !se.is_empty() {
        if !so.is_empty() && !so.ends_with('\n') {
            raw.push('\n');
        }
        raw.push_str("[stderr]\n");
        raw.push_str(&se);
    }
    let keep: Vec<String> = read("must_keep").lines().map(String::from).collect();
    assert!(keep.iter().all(|l| !l.is_empty()), "{dir}/{name}: an empty must_keep line is invalid");
    (raw, keep)
}

mod pytest_cases {
    use super::*;

    fn case(name: &str) -> (String, Vec<String>) {
        case_in("pytest", name)
    }

    #[test]
    fn pipeline_uses_the_pytest_view() {
        for (name, cmd) in [
            ("passing", "pytest"),
            ("failing-verbose", "pytest -v"),
            ("collection-error", "pytest -v --continue-on-collection-errors"),
            ("failing-verbose", "python3 -m pytest -v"),
        ] {
            let (raw, _) = case(name);
            let out = plugin::run(&raw, &ShapeInput { parsed: Some(parse(cmd)), kind: Kind::Text, threshold: 16384 });
            let want = Shaped { text: pytest(&raw).unwrap().0, steps: vec![Passed], shaper: Some(Shaper::Pytest), size_view: false };
            assert_eq!(out, want, "{name}: {cmd}");
        }
    }

    /// Review R2 F1 (O-C9): with live output (`-s`, `--capture=no`, `--capture=tee-sys`) a failing test's prints sit
    /// among the progress lines, so the pytest view does not apply; the stored name stays.
    #[test]
    fn live_output_flags_turn_the_pytest_view_off() {
        let (raw, _) = case("failing-verbose");
        let printed = raw.replacen("tests/test_calc.py::test_total FAILED", "inner/test_db.py ss\ntests/test_calc.py::test_total FAILED", 1);
        assert_ne!(printed, raw);
        for t in [&raw, &printed] {
            for cmd in [
                "pytest -v -s",
                "pytest -sv",
                "pytest -vs",
                "pytest -v --capture=no",
                "pytest -v --capture no",
                "pytest -v --capture=tee-sys",
                "python3 -m pytest -v -s",
                "uv run pytest -s -v",
                "cd py && pytest -s",
                "pytest -v; pytest -s",
                "pytest -v $FLAGS",
            ] {
                let p = parse(cmd);
                assert!(!p.runners.contains(&Pytest), "{cmd}");
                let out = plugin::run(t, &ShapeInput { parsed: Some(p), kind: Kind::Text, threshold: 16384 });
                assert_eq!(out, Shaped { text: t.to_string(), steps: vec![], shaper: None, size_view: false }, "{cmd}");
            }
            for cmd in ["pytest -v", "pytest -v --capture=fd", "pytest -v -rs", "pytest -v -k test_s", "python3 -m pytest -v"] {
                let p = parse(cmd);
                assert_eq!(p.runners, vec![Pytest], "{cmd}");
                let out = plugin::run(t, &ShapeInput { parsed: Some(p), kind: Kind::Text, threshold: 16384 });
                assert_eq!(out.shaper, Some(Shaper::Pytest), "{cmd}");
            }
        }
        assert_eq!(parse("pytest -s").name, "pytest");
        assert_eq!(parse("python3 -m pytest --capture=no").name, parse("python3 -m pytest").name);
    }
}

mod gotest_cases {
    use super::*;

    fn case(name: &str) -> (String, Vec<String>) {
        case_in("gotest", name)
    }

    #[test]
    fn pipeline_uses_the_gotest_view() {
        // O§7.3 step 3 with the `go test` command form and the wrapper `make test`
        for (name, cmd) in [
            ("failing-parallel", "go test -v ./..."),
            ("panic", "go test -v ./..."),
            ("passing-verbose", "go test -v ./..."),
            ("failing-parallel", "make test"),
        ] {
            let (raw, _) = case(name);
            let out = plugin::run(&raw, &ShapeInput { parsed: Some(parse(cmd)), kind: Kind::Text, threshold: 16384 });
            let want = Shaped { text: gotest(&raw).unwrap().0, steps: vec![Passed], shaper: Some(Shaper::Gotest), size_view: false };
            assert_eq!(out, want, "{name}: {cmd}");
        }
    }
}
