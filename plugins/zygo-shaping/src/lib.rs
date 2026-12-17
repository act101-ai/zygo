//! The plugin `zygo-shaping` (plugin host design PH§6.1 row `zygo-shaping`, PH§6.13): the shaping filters
//! `cargo-test`, `pytest`, `go-test` (the runner views, O§7.6) and `dedup` (O§7.5), which moved out of the module
//! `results`. The core keeps the pipeline: the eligibility rules, the place of each filter, the clean and kind steps,
//! the result marker and the store call. The filters need no right.
//!
//! `filters.rs`, `dedup.rs` and `runner.rs` use only the types of this file, so a test of the core includes them
//! with the core types in their place (`crates/zygo-results/tests/common/`, `crates/zygo-hooks/tests/common/`).

use std::sync::LazyLock;

use regex::Regex;

pub mod dedup;
pub mod filters;
pub mod note;
pub mod runner;
pub mod toml_filter;

/// Embedded built-in declarative TOML filters assembled by `build.rs`.
pub const BUILTIN_FILTERS_TOML: &str = include_str!(concat!(env!("OUT_DIR"), "/builtin_filters.toml"));

static LIBTEST_BUILD_NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(note::BUILD_PATTERN).unwrap());
static LIBTEST_TESTS_NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(note::TESTS_PATTERN).unwrap());

/// A test runner whose view may apply (O§7.6); the runners of the core command parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runner {
    Libtest,
    Pytest,
    Gotest,
    JsTest,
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
    JsTest,
}

/// Builds the active declarative `FilterSet` by loading `builtin_toml` and merging `override_toml`.
pub fn load_filter_set(builtin_toml: &str, override_toml: &str) -> Result<toml_filter::FilterSet, String> {
    let mut set = toml_filter::FilterSet::parse_toml(builtin_toml)?;
    if !override_toml.trim().is_empty() {
        let higher = toml_filter::FilterSet::parse_toml(override_toml)?;
        set.merge(higher);
    }
    Ok(set)
}

/// Matches either a placed filter of `filters::FILTERS` (without allowing declarative shadowing) or an active
/// declarative filter in `set`.
pub fn matches_with(set: &toml_filter::FilterSet, name: &str, command: &str) -> bool {
    if filters::matches(name, command) {
        return true;
    }
    set.matches(name, command)
}

/// Shapes using either a placed filter of `filters::FILTERS` (never shadowed) or an active declarative filter in `set`.
/// When `cargo-test` already shaped the output (leaving a libtest note line), `cargo-build` skips shaping so compound
/// commands like `cargo build && cargo test` do not double-count build progress.
pub fn shape_with(set: &toml_filter::FilterSet, name: &str, command: &str, output: &str) -> Option<String> {
    if filters::FILTERS.iter().any(|(n, _)| *n == name) {
        return filters::shape(name, output);
    }
    if name == "cargo-build" && (LIBTEST_BUILD_NOTE.is_match(output) || LIBTEST_TESTS_NOTE.is_match(output)) {
        return None;
    }
    set.shape(name, command, output)
}

/// The component: the bindings of the export `zygo:host/filter` and their implementation. Only a `wasm32` build has
/// it; the tests of the logic above run on the build machine.
#[cfg(target_arch = "wasm32")]
mod component {
    use std::sync::OnceLock;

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

    static FILTER_SET: OnceLock<super::toml_filter::FilterSet> = OnceLock::new();

    fn filter_set() -> &'static super::toml_filter::FilterSet {
        FILTER_SET.get_or_init(|| {
            let mut set = match super::toml_filter::FilterSet::parse_toml(super::BUILTIN_FILTERS_TOML) {
                Ok(s) => s,
                Err(e) => {
                    zygo_plugin_api::log::write(&format!("built-in filters failed to parse: {e}"));
                    super::toml_filter::FilterSet::default()
                }
            };
            let cfg = zygo_plugin_api::config::table();
            if !cfg.trim().is_empty() {
                match super::toml_filter::FilterSet::parse_toml(&cfg) {
                    Ok(higher) => set.merge(higher),
                    Err(e) => zygo_plugin_api::log::write(&format!("plugin config filters ignored: {e}")),
                }
            }
            set
        })
    }

    struct Shaping;

    impl Guest for Shaping {
        fn matches(name: String, command: String) -> bool {
            super::matches_with(filter_set(), &name, &command)
        }

        fn shape(name: String, command: String, output: String) -> Option<String> {
            super::shape_with(filter_set(), &name, &command, &output)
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
        let builtin = super::toml_filter::FilterSet::parse_toml(super::BUILTIN_FILTERS_TOML).expect("BUILTIN_FILTERS_TOML");
        let names: Vec<String> = FILTERS.iter().map(|(n, _)| *n).chain(builtin.names()).map(|n| format!("\"{n}\"")).collect();
        assert_eq!(line, format!("filters = [{}]", names.join(", ")));
        assert_eq!(FILTERS.map(|(_, r)| r), [Some(Runner::Libtest), Some(Runner::Pytest), Some(Runner::Gotest), Some(Runner::JsTest), None]);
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
        let all = [Runner::Libtest, Runner::Pytest, Runner::Gotest, Runner::JsTest];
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
            Runner::JsTest => 3,
        };
        assert_eq!(RUNNERS.len(), 4);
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
            Runner::JsTest => Shaper::JsTest,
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
        assert_eq!(RUNNERS.iter().map(|r| r.id).collect::<Vec<_>>(), [Runner::Libtest, Runner::Pytest, Runner::Gotest, Runner::JsTest]);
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

#[cfg(test)]
mod th4_tests {
    use super::runner::{hidden_by, jstest, may_have_section, section, view};
    use super::toml_filter::FilterSet;
    use super::{filters, matches_with, shape_with, Runner, Shaper, Step};

    const VITEST_PASSING: &str = concat!(
        "\n",
        " RUN  v2.1.8 /repo\n",
        "\n",
        " ✓ src/math.test.ts (3 tests) 12ms\n",
        " ✓ src/auth.test.ts (5 tests) 8ms\n",
        " ✓ src/util.test.ts (4 tests) 6ms\n",
        "\n",
        " Test Files  3 passed (3)\n",
        "      Tests  12 passed (12)\n",
        "   Start at  10:00:00\n",
        "   Duration  245ms\n",
    );

    const VITEST_FAILING: &str = concat!(
        "\n",
        " RUN  v2.1.8 /repo\n",
        "\n",
        " ✓ src/math.test.ts (3 tests) 12ms\n",
        " ❯ src/auth.test.ts (2 tests | 1 failed) 18ms\n",
        "   ✓ allows valid token 2ms\n",
        "   × rejects expired token 10ms\n",
        "     → expected 200 to be 401\n",
        " ✓ src/util.test.ts (4 tests) 6ms\n",
        "\n",
        "⎯⎯⎯⎯⎯⎯⎯ Failed Tests 1 ⎯⎯⎯⎯⎯⎯⎯\n",
        "\n",
        " FAIL  src/auth.test.ts > rejects expired token\n",
        "AssertionError: expected 200 to be 401\n",
        "- Expected\n",
        "+ Received\n",
        "  ✓ diff line inside failure block\n",
        " ❯ src/auth.test.ts:14:22\n",
        "    12|   it('rejects expired token', () => {\n",
        "    13|     const res = check();\n",
        "    14|     expect(res.status).toBe(401);\n",
        "      |                        ^\n",
        "    15|   });\n",
        "\n",
        "⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯[1/1]⎯\n",
        "\n",
        " Test Files  1 failed | 2 passed (3)\n",
        "      Tests  1 failed | 8 passed (9)\n",
        "   Start at  10:00:00\n",
        "   Duration  312ms\n",
    );

    const JEST_FAILING: &str = concat!(
        "PASS src/alpha.test.ts\n",
        "PASS src/beta.test.ts (1.021 s)\n",
        "FAIL src/auth.test.ts\n",
        "  Auth\n",
        "    ✓ allows valid token (3 ms)\n",
        "    ✕ rejects expired token (5 ms)\n",
        "\n",
        "  ● Auth › rejects expired token\n",
        "\n",
        "    expect(received).toBe(expected) // Object.is equality\n",
        "\n",
        "    Expected: 401\n",
        "    Received: 200\n",
        "    ✓ diff line inside jest failure\n",
        "\n",
        "      12 |   it('rejects expired token', () => {\n",
        "    > 14 |     expect(res.status).toBe(401);\n",
        "         |                        ^\n",
        "      15 |   });\n",
        "\n",
        "      at Object.<anonymous> (src/auth.test.ts:14:24)\n",
        "\n",
        "  console.log\n",
        "    auth debug status=200\n",
        "\n",
        "      at Object.<anonymous> (src/auth.test.ts:11:13)\n",
        "\n",
        "PASS src/gamma.test.ts\n",
        "Test Suites: 1 failed, 3 passed, 4 total\n",
        "Tests:       1 failed, 14 passed, 15 total\n",
        "Snapshots:   0 total\n",
        "Time:        1.842 s\n",
        "Ran all test suites.\n",
    );

    #[test]
    fn jstest_hides_passing_vitest_and_jest_suites_and_retains_failures() {
        let (v, steps) = jstest(VITEST_PASSING).expect("vitest passing confirms");
        assert_eq!(steps, vec![Step::PassedTestsHidden]);
        assert!(!v.contains("src/math.test.ts"));
        assert!(!v.contains("src/auth.test.ts"));
        assert!(!v.contains("src/util.test.ts"));
        assert!(v.contains("Test Files  3 passed (3)"));
        assert!(v.contains("[zygo: 3 "));

        let (v, _) = jstest(VITEST_FAILING).expect("vitest failing confirms");
        assert!(!v.contains("src/math.test.ts"));
        assert!(!v.contains("src/util.test.ts"));
        assert!(!v.contains("allows valid token"));
        assert!(v.contains("❯ src/auth.test.ts (2 tests | 1 failed)"));
        assert!(v.contains("× rejects expired token"));
        assert!(v.contains("AssertionError: expected 200 to be 401"));
        assert!(v.contains("  ✓ diff line inside failure block"));
        assert!(v.contains("❯ src/auth.test.ts:14:22"));
        assert!(v.contains("Test Files  1 failed | 2 passed (3)"));

        let (j, _) = jstest(JEST_FAILING).expect("jest failing confirms");
        assert!(!j.contains("PASS src/alpha.test.ts"));
        assert!(!j.contains("PASS src/beta.test.ts"));
        assert!(!j.contains("PASS src/gamma.test.ts"));
        assert!(!j.contains("allows valid token"));
        assert!(j.contains("FAIL src/auth.test.ts"));
        assert!(j.contains("● Auth › rejects expired token"));
        assert!(j.contains("Expected: 401"));
        assert!(j.contains("    ✓ diff line inside jest failure"));
        assert!(j.contains("at Object.<anonymous> (src/auth.test.ts:14:24)"));
        assert!(j.contains("auth debug status=200"));
        assert!(j.contains("Test Suites: 1 failed, 3 passed, 4 total"));
    }

    #[test]
    fn jstest_guards_summary_no_growth_cr_and_repeated_lines() {
        assert_eq!(jstest(" ✓ src/a.test.ts (3 tests) 10ms\n"), None);
        assert_eq!(jstest("PASS src/a.test.ts\n"), None);
        // Summary with nothing hidden -> None from jstest
        assert_eq!(jstest(" Test Files  0 passed (0)\n      Tests  0 passed (0)\n"), None);
        // No-growth: one short line is shorter than the note line
        let short = "PASS a.ts\nTest Suites: 1 passed, 1 total\nTests:       1 passed, 1 total\n";
        assert_eq!(jstest(short), None);
        // CR and [repeated N times] guards
        assert!(!hidden_by(Runner::JsTest, "PASS src/a.test.ts\r"));
        assert!(!hidden_by(Runner::JsTest, "PASS src/a.test.ts [repeated 3 times]"));
        assert!(!hidden_by(Runner::JsTest, " ✓ src/a.test.ts (1 test)\r"));
        assert!(!hidden_by(Runner::JsTest, " ✓ src/a.test.ts (1 test) [repeated 2 times]"));
        // view() dispatch for Runner::JsTest
        let (out, _, shaper) = view(VITEST_PASSING, &[Runner::JsTest]).expect("view dispatches JsTest");
        assert_eq!(shaper, Shaper::JsTest);
        assert!(out.contains("Test Files  3 passed (3)"));
        assert_eq!(may_have_section(Runner::JsTest, VITEST_PASSING), section(Runner::JsTest, VITEST_PASSING).contains(&true));
        assert!(may_have_section(Runner::JsTest, JEST_FAILING));
        assert!(filters::matches("js-test", "vitest"));
    }

    const BUILD_TOML: &str = r#"
schema_version = 1

[filters.my-build]
description = "Hide routine build lines"
commands = [{ program = "mytool", subcommands = ["build", "check"] }]
exclude_flags = ["--watch", "-w"]
confirm_summary = ["^[ \\t]*Finished .*$"]
keep_sections = [
  { start = "^error:", end = "blank_line" },
  { start = "^fatal:", end = "eof" },
  { start = "^BEGIN_KEEP$", end = { pattern = "^END_KEEP$" } },
]
hide_lines = ["^[ \\t]*Compiling \\S.*$"]
note_label = "build progress"
"#;

    #[test]
    fn filter_set_enforces_confirm_summary_keep_sections_no_growth_and_guards() {
        let set = FilterSet::parse_toml(BUILD_TOML).expect("valid TOML");
        // Missing confirm_summary -> None
        let no_sum = "  Compiling crate_one v0.1.0\n  Compiling crate_two v0.1.0\n";
        assert_eq!(set.shape("my-build", "mytool build", no_sum), None);
        // Wrong subcommand or excluded flag or structured flag -> None
        let ok_out = "  Compiling crate_one_long_name v0.1.0\n  Compiling crate_two_long_name v0.1.0\n  Finished in 1s\n";
        assert_eq!(set.shape("my-build", "mytool run", ok_out), None);
        assert_eq!(set.shape("my-build", "mytool build --watch", ok_out), None);
        assert_eq!(set.shape("my-build", "mytool build --json", ok_out), None);
        // Wrapper & env stripping matches
        let shaped = set.shape("my-build", "FOO=1 env time /usr/bin/mytool build --release", ok_out).expect("shaped");
        assert_eq!(shaped, "[zygo: 2 build progress lines hidden]\n  Finished in 1s\n");
        // keep_sections precedence over hide_lines (blank_line, eof, pattern)
        let with_kept = concat!(
            "  Compiling alpha_unit_01 v0.1.0\n",
            "  Compiling alpha_unit_02 v0.1.0\n",
            "error: broken\n",
            "  Compiling inside_error_must_stay\n",
            "\n",
            "  Compiling after_blank_hidden_01\n",
            "BEGIN_KEEP\n",
            "  Compiling inside_pattern_must_stay\n",
            "END_KEEP\n",
            "  Compiling after_pattern_hidden_02\n",
            "fatal: aborting\n",
            "  Compiling inside_eof_must_stay\n",
            "  Finished with errors\n",
        );
        let out = set.shape("my-build", "mytool check", with_kept).expect("shaped with kept sections");
        assert!(out.contains("[zygo: 4 build progress lines hidden]"));
        assert!(out.contains("  Compiling inside_error_must_stay"));
        assert!(out.contains("  Compiling inside_pattern_must_stay"));
        assert!(out.contains("  Compiling inside_eof_must_stay"));
        assert!(!out.contains("alpha_unit_01"));
        assert!(!out.contains("after_blank_hidden_01"));
        assert!(!out.contains("after_pattern_hidden_02"));
        // CR and [repeated N times] guards
        let guarded_lines =
            concat!("  Compiling cr_line_must_stay\r\n", "  Compiling repeated_must_stay [repeated 3 times]\n", "  Finished in 1s\n",);
        assert_eq!(set.shape("my-build", "mytool build", guarded_lines), None);
        // No-growth guard: 1 short line <= note line bytes
        let tiny = "  Compiling a\n  Finished\n";
        assert_eq!(set.shape("my-build", "mytool build", tiny), None);
    }

    #[test]
    fn filter_set_merges_higher_layers_and_never_shadows_placed_runners() {
        let mut base = FilterSet::parse_toml(BUILD_TOML).unwrap();
        let repo = FilterSet::parse_toml(
            r#"
schema_version = 1
[filters.my-build]
description = "Repo override"
commands = [{ program = "mytool", subcommands = ["build"] }]
confirm_summary = ["^Done$"]
hide_lines = ["^Step .*$"]
note_label = "repo step"
"#,
        )
        .unwrap();
        base.merge(repo);
        let out = "Step one_very_long_progress_line_here\nStep two_very_long_progress_line_here\nDone\n";
        assert_eq!(base.shape("my-build", "mytool build", out).as_deref(), Some("[zygo: 2 repo step lines hidden]\nDone\n"));

        let user_disable = FilterSet::parse_toml(
            r#"
schema_version = 1
[filters.my-build]
disabled = true
"#,
        )
        .unwrap();
        base.merge(user_disable);
        assert_eq!(base.shape("my-build", "mytool build", out), None);

        // Placed runners cannot be shadowed in TOML or via merge/shape_with
        for placed in ["cargo-test", "pytest", "go-test", "js-test", "dedup"] {
            let err = FilterSet::parse_toml(&format!(
                    "schema_version = 1\n[filters.{placed}]\ncommands = [{{ program = \"echo\" }}]\nconfirm_summary = [\".*\"]\nhide_lines = [\".*\"]\nnote_label = \"bad\"\n"
                ));
            assert!(err.is_err(), "{placed} must not be shadowable");
            assert!(!matches_with(&base, placed, "echo") || filters::matches(placed, "echo"));
        }
        assert_eq!(shape_with(&base, "js-test", "vitest", VITEST_PASSING), filters::shape("js-test", VITEST_PASSING));
    }

    #[test]
    fn filter_set_rejects_invalid_schemas_and_regexes() {
        for bad in [
                "schema_version = 2\n",
                "unknown_top = true\n",
                "[filters.BadName]\ncommands = [{ program = \"x\" }]\nconfirm_summary = [\"ok\"]\nhide_lines = [\"n\"]\nnote_label = \"x\"\n",
                "[filters.ok]\ncommands = []\nconfirm_summary = [\"ok\"]\nhide_lines = [\"n\"]\nnote_label = \"x\"\n",
                "[filters.ok]\ncommands = [{ program = \"x\" }]\nconfirm_summary = [\"[\"]\nhide_lines = [\"n\"]\nnote_label = \"x\"\n",
                "[filters.ok]\ncommands = [{ program = \"x\" }]\nconfirm_summary = [\"ok\"]\nhide_lines = [\"n\"]\nnote_label = \"Bad Label!\"\n",
                "[filters.ok]\ncommands = [{ program = \"x\" }]\nconfirm_summary = [\"ok\"]\nhide_lines = [\"n\"]\nnote_label = \"ok\"\nextra_key = 1\n",
                "[filters.ok]\ncommands = [{ program = \"x\" }]\nconfirm_summary = [\"ok\"]\nkeep_sections = [{ start = \"a\", end = \"never\" }]\nhide_lines = [\"n\"]\nnote_label = \"ok\"\n",
            ] {
                assert!(FilterSet::parse_toml(bad).is_err(), "expected error for:\n{bad}");
            }
    }

    #[test]
    fn filter_set_handles_edge_commands_sections_and_equality_no_growth() {
        assert!(FilterSet::parse_toml("   \n").unwrap().is_empty());
        let set = FilterSet::parse_toml(
            r#"
schema_version = 1

[filters.multi]
commands = [
  { program = "gh", subcommands = ["pr checks", "run list"] },
  { program = "cargo", subcommands = ["build"] },
]
confirm_summary = ["^Done$"]
keep_sections = [
  { start = "^---$", end = { pattern = "^---$" } },
  { start = "^WARN:", end = "blank_line" },
]
hide_lines = ["^progress .*$"]
note_label = "noise"
"#,
        )
        .unwrap();
        assert_eq!(set.names(), vec!["multi"]);
        assert_eq!(set.len(), 1);
        assert_eq!(set.get("multi").unwrap().note_label(), "noise");

        let out = concat!(
            "progress line_one_that_is_very_long_for_savings\n",
            "---\n",
            "progress inside_fenced_keep_block\n",
            "WARN: overlap starts before fence ends\n",
            "---\n",
            "progress still_kept_by_overlapping_warn_block\n",
            "\n",
            "progress line_two_that_is_very_long_for_savings\n",
            "Done\n",
        );

        // Multi-word subcommand & wrapper & option-before-subcommand matching
        for cmd in [
            "gh pr checks",
            "gh -R org/repo pr checks",
            "gh run list --limit 5",
            "cargo --quiet build",
            "cargo -Z unstable-options build",
            "env -S 'cargo build'",
            "sudo -u root timeout 10 cargo build",
            "cargo build -m '--json'",
        ] {
            let got = set.shape("multi", cmd, out).unwrap_or_else(|| panic!("expected match for {cmd}"));
            assert!(got.contains("[zygo: 2 noise lines hidden]"), "{cmd}");
            assert!(got.contains("progress inside_fenced_keep_block"), "{cmd}");
            assert!(got.contains("progress still_kept_by_overlapping_warn_block"), "{cmd}");
        }

        // Non-matching subcommands, structured flags, dynamic words, unsure parse
        for cmd in [
            "gh pr view",
            "gh run view",
            "cargo --flag=val run build",
            "cargo build --message-format json",
            "cargo build -o json",
            "cargo build $FLAGS",
            "cargo build $(echo x)",
            "cargo build \"unclosed",
        ] {
            assert_eq!(set.shape("multi", cmd, out), None, "expected None for {cmd}");
        }

        // Exact equality no-growth boundary: note `[zygo: 1 noise lines hidden]\n` is 29 bytes
        let note = "[zygo: 1 noise lines hidden]\n";
        assert_eq!(note.len(), 29);
        let eq_line = format!("progress {}\nDone\n", "x".repeat(29 - "progress \n".len()));
        assert_eq!(set.shape("multi", "cargo build", &eq_line), None);
        let gt_line = format!("progress {}\nDone\n", "x".repeat(30 - "progress \n".len()));
        assert_eq!(set.shape("multi", "cargo build", &gt_line).as_deref(), Some("[zygo: 1 noise lines hidden]\nDone\n"));

        // load_filter_set helper
        assert!(super::load_filter_set(BUILD_TOML, "bad [ toml").is_err());
        let loaded = super::load_filter_set(BUILD_TOML, "").unwrap();
        assert_eq!(loaded.names(), vec!["my-build"]);
    }

    #[test]
    fn jstest_preserves_mixed_runner_sections_and_jest_summary_fail() {
        // Jest Summary of all failing tests & Vitest Unhandled Errors
        let jest_sum_fail = concat!(
            "PASS src/packages/core/first_passing_suite.test.ts\n",
            "PASS src/packages/core/second_passing_suite.test.ts\n",
            "FAIL src/bad.test.ts\n",
            "Summary of all failing tests\n",
            "FAIL src/bad.test.ts\n",
            "  ● bad > fails\n",
            "    ✓ diff inside summary of failing tests\n",
            "Test Suites: 1 failed, 2 passed, 3 total\n",
            "Tests:       1 failed, 2 passed, 3 total\n",
        );
        let (out, _) = jstest(jest_sum_fail).unwrap();
        assert!(!out.contains("first_passing_suite.test.ts"));
        assert!(!out.contains("second_passing_suite.test.ts"));
        assert!(out.contains("    ✓ diff inside summary of failing tests"));

        // Cross-runner protection via `other_sections`: libtest failure block containing a passing Vitest line
        let mixed = concat!(
            "running 1 test\n",
            "test boom ... FAILED\n",
            "---- boom stdout ----\n",
            " ✓ inner/captured.test.ts (2 tests) 4ms\n",
            "failures:\n",
            "    boom\n",
            "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
            " ✓ outer/passing_suite_alpha.test.ts (3 tests) 5ms\n",
            " ✓ outer/passing_suite_beta.test.ts (4 tests) 6ms\n",
            " Test Files  2 passed (2)\n",
            "      Tests  7 passed (7)\n",
        );
        let (out, _, shaper) = view(mixed, &[Runner::JsTest, Runner::Libtest]).unwrap();
        assert_eq!(shaper, Shaper::JsTest);
        assert!(out.contains(" ✓ inner/captured.test.ts (2 tests) 4ms"));
        assert!(!out.contains("outer/passing_suite_alpha.test.ts"));
        assert!(!out.contains("outer/passing_suite_beta.test.ts"));
        assert_eq!(super::runner::decide(Runner::JsTest, " ✓ a.ts\n"), None);
        let bare = " Test Files  0 passed (0)\n      Tests  0 passed (0)\n";
        assert_eq!(super::runner::decide(Runner::JsTest, bare).as_deref(), Some(bare));
    }
}

#[cfg(test)]
mod th5_tests {
    use super::toml_filter::FilterSet;
    use super::BUILTIN_FILTERS_TOML;
    use super::{matches_with, shape_with};

    const BUILTIN_NAMES: &[&str] = &[
        "cargo-build",
        "js-install",
        "py-install",
        "tsc",
        "eslint",
        "biome",
        "ruff",
        "mypy",
        "golangci-lint",
        "docker-build",
        "terraform-plan",
        "gh-checks",
    ];

    #[test]
    fn builtin_filters_toml_parses_all_12_filters_and_matches_manifest() {
        assert!(!BUILTIN_FILTERS_TOML.trim().is_empty(), "BUILTIN_FILTERS_TOML must not be empty");
        let set = FilterSet::parse_toml(BUILTIN_FILTERS_TOML).expect("BUILTIN_FILTERS_TOML must parse");
        let manifest = include_str!("../zygo/plugin.toml");
        for name in BUILTIN_NAMES {
            assert!(set.get(name).is_some(), "missing built-in filter {name}");
            assert!(manifest.contains(&format!("\"{name}\"")), "manifest missing {name}");
        }
        assert_eq!(set.len(), BUILTIN_NAMES.len());
    }

    #[test]
    fn cargo_build_skips_cargo_run_and_does_not_double_count_after_cargo_test() {
        let set = FilterSet::parse_toml(BUILTIN_FILTERS_TOML).expect("BUILTIN_FILTERS_TOML must parse");
        let build_out = concat!(
            "   Compiling serde v1.0.228\n",
            "   Compiling toml v1.2.1\n",
            "   Compiling regex v1.13.2\n",
            "    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1.20s\n",
        );
        assert!(!matches_with(&set, "cargo-build", "cargo run"));
        assert!(!matches_with(&set, "cargo-build", "cargo run -- --help"));
        assert_eq!(shape_with(&set, "cargo-build", "cargo run", build_out), None);
        assert!(matches_with(&set, "cargo-build", "cargo build"));
        assert!(matches_with(&set, "cargo-build", "cargo check"));
        assert!(matches_with(&set, "cargo-build", "cargo clippy"));
        assert!(shape_with(&set, "cargo-build", "cargo build", build_out).is_some());

        // Compound command: cargo-test runs first and produces build progress + test notes.
        let compound_after_libtest = concat!(
            "[zygo: 3 build progress lines hidden]\n",
            "    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.80s\n",
            "running 2 tests\n",
            "[zygo: 2 passed and 0 ignored test lines hidden]\n",
            "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
        );
        assert_eq!(shape_with(&set, "cargo-build", "cargo build && cargo test", compound_after_libtest), None);
    }
}
