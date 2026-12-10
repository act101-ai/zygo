//! The plugin `zygo-shaping` (plugin host design PH§6.1 row `zygo-shaping`, PH§6.13): the shaping filters
//! `cargo-test`, `pytest`, `go-test` (the runner views, O§7.6) and `dedup` (O§7.5), which moved out of the module
//! `results`. The core keeps the pipeline: the eligibility rules, the place of each filter, the clean and kind steps,
//! the result marker and the store call. The filters need no right.
//!
//! `filters.rs`, `dedup.rs` and `runner.rs` use only the types of this file, so a test of the core includes them
//! with the core types in their place (`crates/zygo-results/tests/common/`, `crates/zygo-hooks/tests/common/`).

pub mod dedup;
pub mod filters;
pub mod note;
pub mod runner;

/// A test runner whose view may apply (O§7.6); the runners of the core command parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runner {
    Libtest,
    Pytest,
    Gotest,
}

/// A name in the `<steps>` list of the shaped marker that a runner view gives (O§7.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    PassedTestsHidden,
    BuildProgressHidden,
}

/// The shaper of a runner view, as the `trims.shaper` column records it (O§7.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shaper {
    Libtest,
    Pytest,
    Gotest,
}

/// The component: the bindings of the export `zygo:host/filter` and their implementation. Only a `wasm32` build has
/// it; the tests of the logic above run on the build machine.
#[cfg(target_arch = "wasm32")]
mod component {
    zygo_plugin_api::wit_bindgen::generate!({
        path: "../../crates/zygo-plugin-host/wit/deps/zygo-host-1.0.0",
        inline: "
            package zygo:shaping;

            world shaping {
                export zygo:host/filter@1.0.0;
            }
        ",
        world: "zygo:shaping/shaping",
        runtime_path: "zygo_plugin_api::wit_bindgen::rt",
    });

    use exports::zygo::host::filter::Guest;

    struct Shaping;

    impl Guest for Shaping {
        fn matches(name: String, command: String) -> bool {
            super::filters::matches(&name, &command)
        }

        fn shape(name: String, _command: String, output: String) -> Option<String> {
            super::filters::shape(&name, &output)
        }
    }

    export!(Shaping);
}

#[cfg(test)]
mod filter_tests {
    use super::filters::{matches, shape, FILTERS};
    use regex::Regex;

    use super::{note, Runner};

    const LIBTEST: &str = "running 2 tests\ntest shape::tests::the_first_case_holds ... ok\ntest shape::tests::the_second_case_holds ... ok\n\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";

    #[test]
    fn the_filters_are_those_of_the_manifest() {
        let manifest = include_str!("../zygo/plugin.toml");
        let line = manifest.lines().find(|l| l.starts_with("filters = ")).expect("a filters line");
        let names: Vec<String> = FILTERS.iter().map(|(n, _)| format!("\"{n}\"")).collect();
        assert_eq!(line, format!("filters = [{}]", names.join(", ")));
        assert_eq!(FILTERS.map(|(_, r)| r), [Some(Runner::Libtest), Some(Runner::Pytest), Some(Runner::Gotest), None]);
    }

    #[test]
    fn each_filter_matches_each_command_and_no_other_name_does() {
        for (n, _) in FILTERS {
            assert!(matches(n, "") && matches(n, "make all"), "{n}");
        }
        assert!(!matches("libtest", "cargo test") && !matches("", "cargo test"));
    }

    #[test]
    fn a_runner_filter_confirms_with_a_view_or_the_text_unchanged() {
        let v = shape("cargo-test", LIBTEST).expect("the libtest summary confirms");
        let want = format!(
            "running 2 tests\n{}\n\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
            note::tests_note(2, 0)
        );
        assert_eq!(v, want);
        // A summary with nothing to hide: the runner confirms with no view.
        let bare = "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
        assert_eq!(shape("cargo-test", bare).as_deref(), Some(bare));
        // No summary: the runner does not confirm.
        assert_eq!(shape("cargo-test", "test a ... ok\n"), None);
        assert_eq!(shape("pytest", LIBTEST), None);
        assert_eq!(shape("go-test", LIBTEST), None);
        assert_eq!(shape("nope", LIBTEST), None);
    }

    #[test]
    fn each_note_matches_its_own_pattern_and_not_the_other() {
        let tests = Regex::new(note::TESTS_PATTERN).unwrap();
        let build = Regex::new(note::BUILD_PATTERN).unwrap();
        for (p, i) in [(0, 0), (2, 1), (1234, 5678)] {
            let n = note::tests_note(p, i);
            assert!(tests.is_match(&n) && !build.is_match(&n), "{n}");
        }
        for l in [0, 1, 99] {
            let n = note::build_note(l);
            assert!(build.is_match(&n) && !tests.is_match(&n), "{n}");
        }
    }

    #[test]
    fn dedup_gives_the_counted_text_or_no_change() {
        assert_eq!(shape("dedup", "a\na\na\nb").as_deref(), Some("a [repeated 3 times]\nb"));
        assert_eq!(shape("dedup", "a\nb"), None);
    }
}

#[cfg(test)]
mod runner_tests {
    use std::collections::HashMap;

    use regex::Regex;

    use super::runner::*;
    use super::{Runner, Shaper};

    /// Edge lines of changes A, B and D (OS-47 triage): Unicode white space in names, `\r` endings, the dedup
    /// counted form, near-miss prefixes, indented results, and package lines.
    const LINES: &[&str] = &[
        "test a ... ok",
        "test a ... ignored",
        "test a ... ignored, x ... ok",
        "test a ... ignored, ",
        "test a ... ok ",
        "test  ... ok",
        "test ... ok",
        "test a b ... ok",
        "test b\u{2003}c ... ok",
        "test d\u{a0}e ... ok",
        "test e\u{85}f ... ok",
        "test g\u{180e}h ... ok",
        "test i\u{200b}j ... ok",
        "test f ... ok\r",
        "test g ... ok [repeated 3 times]",
        "test i ... okay",
        "test ok ... ok",
        "test a ... FAILED",
        "   Compiling zygo v0.1.0",
        "test result: ok. 1 passed; 0 failed;",
        "=== RUN\tTestX",
        "=== RUN   TestX",
        "=== RUNNER TestY",
        "=== RUN",
        "=== RUN ",
        "=== RUN   a b",
        "=== RUN   a\u{2003}b",
        "=== PAUSE TestX",
        "=== CONT  TestX",
        "=== NAME  TestX",
        "=== RUN   TestZ\r",
        " === RUN   TestX",
        "--- PASS: TestX (0.00s)",
        "--- PASSX: TestX (0.00s)",
        "    --- PASS: TestX/sub (0.00s)",
        "\t--- FAIL: TestX (1.2s)",
        "--- SKIP: TestX (0.00s)",
        "--- PASS: TestX\u{2003}(0.00s)",
        "--- PASS: TestX  (0.00s)",
        "--- PASS: TestX (0.00s) tail",
        "--- FAIL: TestX (0.00s)\r",
        "--- PASS:  TestX (0.00s)",
        "--- PASS: \u{e9}t\u{e9} (0.00s)",
        "[stderr]",
        "ok",
        "okay",
        "ok  \texample.com/x\t0.1s",
        "ok example.com/x",
        "FAIL",
        "FAIL\texample.com/x\t0.1s",
        "FAILED",
        "PASS",
        "PASSED",
        "panic: boom",
        "exit status 1",
        "exit status",
        "?   \texample.com/none\t[no test files]",
        "? ",
        "",
        "=== FAILURES ===",
        "==== short test summary info ====",
        "= PASSES =",
        "failures:",
        "    boom",
        "---- boom stdout ----",
    ];

    /// The go test fixture texts (O§7.2 raw text; their `stderr` files are empty, so the raw text is `stdout`).
    const GO_FIXTURES: &[&str] = &[
        include_str!("../../../fixtures/shaping/gotest/failing-parallel/stdout"),
        include_str!("../../../fixtures/shaping/gotest/panic/stdout"),
        include_str!("../../../fixtures/shaping/gotest/passing-verbose/stdout"),
    ];

    /// The edge texts of the section guard test: each line of `LINES` alone, with `\n`, between two lines, and
    /// all of them joined by `\n` and by `\r\n`.
    fn edge_texts() -> Vec<String> {
        let mut texts: Vec<String> = LINES.iter().flat_map(|l| [l.to_string(), format!("{l}\n"), format!("x\n{l}\ny\n")]).collect();
        texts.push(LINES.join("\n"));
        texts.push(LINES.join("\r\n"));
        texts
    }

    /// `section` as it is at 442defa3: go test reads `go_lines_reference`, not the fast `go_lines`.
    fn section_reference(r: Runner, text: &str) -> Vec<bool> {
        match r {
            Runner::Gotest => go_lines_reference(text).into_iter().map(|g| g == GoLine::Kept).collect(),
            _ => section(r, text),
        }
    }

    /// `go_lines` verbatim as it is at commit 442defa3 (before the OS-47 fast path), with the regex `captures`
    /// calls: the reference that the fast `go_lines` must equal.
    fn go_lines_reference(text: &str) -> Vec<GoLine> {
        let mut pkg = 0usize;
        let mut cur: Option<GoKey> = None;
        let mut open: Vec<(GoKey, usize)> = Vec::new();
        let mut owner: Vec<Option<GoKey>> = Vec::new();
        let mut passed: HashMap<GoKey, bool> = HashMap::new();
        for line in text.split_inclusive('\n') {
            let bare = line.strip_suffix('\n').unwrap_or(line);
            let rest = bare.trim_start_matches([' ', '\t']);
            let depth = bare.len() - rest.len();
            let cr = bare.ends_with('\r');
            while open.last().is_some_and(|&(_, d)| d >= depth) {
                open.pop();
            }
            let summary = GO_SUMMARY.is_match(bare);
            let o = if bare == "[stderr]" || (summary && !bare.starts_with('?')) {
                pkg += 1;
                cur = None;
                open.clear();
                None
            } else if summary && cur.is_none() {
                None
            } else if GO_PACKAGE.is_match(bare) {
                cur = None;
                open.clear();
                None
            } else if let Some(c) = GO_MARK.captures(bare).filter(|_| !cr) {
                cur = Some((pkg, c.get(2).expect("group 2").as_str()));
                cur
            } else if let Some(c) = GO_RESULT.captures(bare).filter(|_| !cr) {
                let key = (pkg, c.get(2).expect("group 2").as_str());
                let ok = &c[1] != "FAIL";
                passed.entry(key).and_modify(|p| *p &= ok).or_insert(ok);
                open.push((key, depth));
                let within = |n: &str| n == key.1 || n.strip_prefix(key.1).is_some_and(|r| r.starts_with('/'));
                if cur.is_some_and(|(p, n)| p == key.0 && within(n)) {
                    cur = None;
                }
                Some(key)
            } else if rest.starts_with("=== ") || rest.starts_with("--- ") {
                cur = None;
                None
            } else {
                open.last().map(|&(k, _)| k).or(cur)
            };
            owner.push(o);
        }
        text.split_inclusive('\n')
            .zip(owner)
            .map(|(line, o)| {
                let bare = line.strip_suffix('\n').unwrap_or(line);
                match o {
                    None => GoLine::Free,
                    Some(k) if passed.get(&k) == Some(&true) && !bare.ends_with('\r') && !COUNTED.is_match(bare) => GoLine::Passed,
                    Some(_) => GoLine::Kept,
                }
            })
            .collect()
    }

    #[test]
    fn runner_fast_path_libtest_test_line_and_ok_match_test_hidden() {
        for line in LINES {
            if hidden_by(Runner::Libtest, line) {
                assert_eq!(line.starts_with("test "), TEST_HIDDEN.is_match(line), "{line:?}");
            }
            if let Some(c) = TEST_HIDDEN.captures(line) {
                assert_eq!(libtest_ok(line), &c[1] == "ok", "{line:?}");
            }
        }
        assert!(libtest_ok("test a ... ok") && !libtest_ok("test a ... ignored, x ... ok"));
    }

    #[test]
    fn runner_fast_path_go_guards_give_the_regex_answers() {
        for line in LINES {
            assert_eq!(go_summary_line(line), GO_SUMMARY.is_match(line), "{line:?}");
            assert_eq!(go_package_line(line), GO_PACKAGE.is_match(line), "{line:?}");
            assert_eq!(go_mark(line), GO_MARK.captures(line).map(|c| c.get(2).expect("group 2").as_str()), "{line:?}");
            let want = GO_RESULT.captures(line).map(|c| (c.get(1).expect("1").as_str(), c.get(2).expect("2").as_str()));
            assert_eq!(go_result(line), want, "{line:?}");
        }
        assert_eq!(go_mark("=== RUN\tTestX"), Some("TestX"));
        assert_eq!(go_result("    --- PASS: TestX/sub (0.00s)"), Some(("PASS", "TestX/sub")));
    }

    #[test]
    fn runner_fast_path_section_guard_keeps_every_section() {
        let all = [Runner::Libtest, Runner::Pytest, Runner::Gotest];
        for t in &edge_texts() {
            for o in all {
                if section_reference(o, t).contains(&true) {
                    assert!(may_have_section(o, t), "{o:?} {t:?}");
                }
            }
            for r in all {
                // the mask of `view` at 442defa3: both other runners, unguarded
                let mut old = vec![false; t.split_inclusive('\n').count()];
                for o in all.into_iter().filter(|&o| o != r) {
                    for (k, s) in old.iter_mut().zip(section_reference(o, t)) {
                        *k |= s;
                    }
                }
                let new = other_sections(r, t);
                assert!(new == old || (new.is_empty() && !old.contains(&true)), "{r:?} {t:?}");
            }
        }
        for o in all {
            assert!(!may_have_section(o, "test a ... ok\n"), "{o:?}");
        }
    }

    #[test]
    fn registry_each_runner_has_one_row() {
        // No wildcard arm: a new `Runner` does not compile until it has an arm here, and then the length check
        // fails until `RUNNERS` has its row.
        let at = |r: Runner| match r {
            Runner::Libtest => 0,
            Runner::Pytest => 1,
            Runner::Gotest => 2,
        };
        assert_eq!(RUNNERS.len(), 3);
        for (i, row) in RUNNERS.iter().enumerate() {
            assert_eq!(at(row.id), i, "{:?}", row.id);
        }
    }

    #[test]
    fn registry_runner_rows_give_the_shaper_of_today() {
        let want = |r: Runner| match r {
            Runner::Libtest => Shaper::Libtest,
            Runner::Pytest => Shaper::Pytest,
            Runner::Gotest => Shaper::Gotest,
        };
        for row in RUNNERS {
            assert_eq!(row.shaper, want(row.id), "{:?}", row.id);
        }
    }

    #[test]
    fn registry_runner_functions_have_no_match_on_a_variant() {
        // FM§6.11.2, item 27: the five runner functions and `other_sections` read `RUNNERS`, not a `match` on a
        // variant.
        let code = include_str!("runner.rs");
        let word = Regex::new(r"\bmatch(es!)?\b").expect("regex");
        for head in [
            "pub fn hidden_by(",
            "fn has_summary(",
            "pub fn section(",
            "pub fn view(",
            "pub fn may_have_section(",
            "pub fn other_sections(",
            "fn row(",
        ] {
            let at = code.find(&format!("\n{head}")).unwrap_or_else(|| panic!("{head}"));
            let body = &code[at + 1..];
            let body = &body[..body.find("\n}\n").unwrap_or_else(|| panic!("the end of {head}"))];
            assert!(!body.contains("Runner::") && !word.is_match(body), "{body}");
            if head == "pub fn other_sections(" {
                assert!(body.contains("RUNNERS"), "{body}");
            }
        }
    }

    #[test]
    fn registry_all_runners_are_the_ids_of_runners() {
        // The order of the runners of a wrapper command in the core (`zygo_results::shape::command`, O§7.6).
        assert_eq!(RUNNERS.iter().map(|r| r.id).collect::<Vec<_>>(), [Runner::Libtest, Runner::Pytest, Runner::Gotest]);
    }

    #[test]
    fn runner_fast_path_go_lines_equal_the_reference() {
        let mut texts = edge_texts();
        texts.extend(GO_FIXTURES.iter().map(|f| f.to_string()));
        texts.push(GO_FIXTURES.concat());
        for t in &texts {
            assert!(go_lines(t) == go_lines_reference(t), "{t:?}");
        }
    }
}
