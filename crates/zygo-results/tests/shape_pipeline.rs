mod common {
    pub mod shaping_plugin;
}

use common::shaping_plugin::{self as plugin, runner::libtest};
use std::path::PathBuf;
use zygo_results::kind::sniff;
use zygo_results::shape::kind_view::kind_view;
use zygo_results::shape::{clean::clean, command::parse, ShapeInput, Shaped, Shaper, Step, SHAPE_MAX_BYTES};
use zygo_results::view::{SHAPED_MARKER_ROOM, VIEW_CAP_BYTES};
use zygo_results::Kind;
use Step::{ColorCodesRemoved as Color, ProgressLinesRemoved as Progress, RepeatedLinesCounted as Counted};

const T: u64 = 16384; // `trim_threshold_bytes` default
const DIFF: &str =
    "\x1b[1mdiff --git a/f b/f\x1b[0m\n--- a/f\n+++ b/f\n@@ -1 +1,3 @@\n-old\r\n\x1b[32m+x\x1b[0m\n\x1b[32m+x\x1b[0m\n\x1b[32m+x\x1b[0m\n";
const DIFF_PLAIN: &str = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1,3 @@\n-old\r\n+x\n+x\n+x\n";
const JSON: &str = "[\n  \x1b[0;39m1\x1b[0m,\n  1,\n  1,\n  1\n]\n";
const JSON_PLAIN: &str = "[\n  1,\n  1,\n  1,\n  1\n]\n";
const JSONL: &str = "\x1b[1m{\"a\":1}\x1b[0m\r\n{\"a\":1}\n{\"a\":1}\n";
const JSONL_PLAIN: &str = "{\"a\":1}\r\n{\"a\":1}\n{\"a\":1}\n";

fn input(cmd: Option<&str>, kind: Kind, threshold: u64) -> ShapeInput {
    ShapeInput { parsed: cmd.map(parse), kind, threshold }
}

/// The reuse decision of `shape::run` (O§7.3).
fn reuse_of(inp: &ShapeInput) -> bool {
    inp.parsed.as_ref().is_some_and(|p| p.reuse) || matches!(inp.kind, Kind::Diff | Kind::Json | Kind::Jsonl)
}

/// O-C9 line walk, in order, one cursor over the source lines. The source is
/// `clean(raw, reuse)` when it changes the text, else `raw`; `raw` when over `SHAPE_MAX_BYTES`.
/// Each output line is the source line at the cursor (advance 1), or
/// `<line> [repeated N times]` where the N source lines from the cursor equal `<line>` (advance N).
/// At the end the cursor is at the end of the source.
fn walk_ok(raw: &str, reuse: bool, out: &str) -> bool {
    let cleaned = (raw.len() <= SHAPE_MAX_BYTES).then(|| clean(raw, reuse)).flatten().map(|c| c.0);
    let src: Vec<&str> = cleaned.as_deref().unwrap_or(raw).split('\n').collect();
    let mut i = 0;
    for line in out.split('\n') {
        if src.get(i) == Some(&line) {
            i += 1;
            continue;
        }
        let counted = line.strip_suffix(" times]").and_then(|l| l.rsplit_once(" [repeated ")).and_then(|(b, d)| Some((b, d.parse::<usize>().ok()?)));
        match counted {
            Some((base, n)) if n > 0 && src.get(i..i + n).is_some_and(|run| run.iter().all(|l| *l == base)) => i += n,
            _ => return false,
        }
    }
    i == src.len()
}

/// Runs the pipeline, then asserts the O-C9 line walk on its output.
fn shape(raw: &str, inp: &ShapeInput) -> Shaped {
    let out = plugin::run(raw, inp);
    assert!(walk_ok(raw, reuse_of(inp), &out.text), "{:?}", out.text);
    out
}

#[test]
fn line_walk_rejects_wrong_outputs() {
    for wrong in [
        "diff --git a/f b/f",
        "",
        "diff --git a/f b/f\n+x [repeated 99 times]\n",
        "+x\n--- a/f\ndiff --git a/f b/f\n",
        "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1,3 @@\n-old\n+x [repeated 3 times]\n",
    ] {
        assert!(!walk_ok(DIFF, true, wrong), "{wrong:?}");
    }
    assert!(walk_ok(DIFF, true, DIFF_PLAIN));
}

#[test]
fn colored_repeated_text_is_cleaned_then_counted() {
    let raw = "\x1b[33mwarning: x\x1b[0m\n".repeat(3) + "done\n";
    let out = shape(&raw, &input(Some("cargo build"), Kind::Text, T));
    assert_eq!(out.text, "warning: x [repeated 3 times]\ndone\n");
    assert_eq!(out.steps, vec![Color, Counted]);
    assert_eq!(out.shaper, Some(Shaper::Dedup));
    assert!(!out.size_view);
}

#[test]
fn reuse_text_differs_from_raw_only_by_removed_escapes() {
    // O§16 item 9: by command, by sniffed kind with no command, json, jsonl
    for (raw, want, inp) in [
        (DIFF, DIFF_PLAIN, input(Some("git diff"), Kind::Text, T)),
        (DIFF, DIFF_PLAIN, input(None, Kind::Diff, T)),
        (JSON, JSON_PLAIN, input(None, Kind::Json, T)),
        (JSONL, JSONL_PLAIN, input(None, Kind::Jsonl, T)),
    ] {
        let out = shape(raw, &inp);
        assert_eq!(out.text, want, "{inp:?}");
        assert_eq!(out.steps, vec![Color], "{inp:?}");
        assert_eq!(out.shaper, Some(Shaper::Clean), "{inp:?}");
        assert!(!out.size_view, "{inp:?}");
    }
}

#[test]
fn same_diff_without_reuse_gets_steps_1_and_2_in_full() {
    let out = shape(DIFF, &input(Some("cargo build"), Kind::Text, T));
    assert_eq!(out.text, "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1,3 @@\n-old\n+x [repeated 3 times]\n");
    assert_eq!(out.steps, vec![Color, Progress, Counted]);
    assert_eq!(out.shaper, Some(Shaper::Dedup));
}

#[test]
fn raw_over_max_bytes_gets_only_the_size_view() {
    let unit = "\x1b[31mx\x1b[0m\n";
    let raw = unit.repeat(SHAPE_MAX_BYTES / unit.len() + 1);
    assert!(raw.len() > SHAPE_MAX_BYTES);
    let out = shape(&raw, &input(None, Kind::Text, T));
    assert_eq!(out.text, raw);
    assert!(out.steps.is_empty());
    assert!(out.size_view);
    assert_eq!(out.shaper, Some(Shaper::Size));
}

#[test]
fn raw_of_exactly_max_bytes_is_shaped() {
    let unit = "\x1b[31mx\x1b[0m\n";
    let mut raw = unit.repeat(SHAPE_MAX_BYTES / unit.len());
    raw.push_str(&"y".repeat(SHAPE_MAX_BYTES - raw.len()));
    assert_eq!(raw.len(), SHAPE_MAX_BYTES);
    let out = shape(&raw, &input(None, Kind::Text, T));
    let n = SHAPE_MAX_BYTES / unit.len();
    assert_eq!(out.text, format!("x [repeated {n} times]\n{}", "y".repeat(SHAPE_MAX_BYTES - n * unit.len())));
    assert_eq!(out.steps, vec![Color, Counted]);
    assert_eq!(out.shaper, Some(Shaper::Dedup));
    assert!(!out.size_view);
}

#[test]
fn raw_over_max_bytes_under_threshold_is_untouched() {
    let unit = "\x1b[31mx\x1b[0m\n";
    let mut raw = unit.repeat(SHAPE_MAX_BYTES / unit.len() + 1);
    raw.truncate(SHAPE_MAX_BYTES + 2);
    assert_eq!(raw.len(), SHAPE_MAX_BYTES + 2);
    let out = shape(&raw, &input(None, Kind::Text, u64::MAX));
    assert_eq!(out, Shaped { text: raw.clone(), steps: vec![], shaper: None, size_view: false });
}

#[test]
fn threshold_edges() {
    // one byte over
    let out = shape("ab", &input(None, Kind::Text, 1));
    assert_eq!(out.shaper, Some(Shaper::Size));
    assert!(out.size_view);
    // threshold 0: empty text is not over; one byte is
    let out = shape("", &input(None, Kind::Text, 0));
    assert_eq!(out.shaper, None);
    assert!(!out.size_view);
    let out = shape("x", &input(None, Kind::Text, 0));
    assert_eq!(out.shaper, Some(Shaper::Size));
    assert!(out.size_view);
}

#[test]
fn text_over_threshold_after_steps_1_2_needs_the_size_view() {
    let raw: String = (0..50).map(|i| format!("\x1b[2mline {i}\x1b[0m\n")).collect();
    let plain: String = (0..50).map(|i| format!("line {i}\n")).collect();
    let out = shape(&raw, &input(None, Kind::Text, 100));
    assert_eq!(out.text, plain);
    assert_eq!(out.steps, vec![Color]);
    assert_eq!(out.shaper, Some(Shaper::Clean));
    assert!(out.size_view);
    // at the threshold: not over
    assert!(!shape(&raw, &input(None, Kind::Text, plain.len() as u64)).size_view);
}

#[test]
fn a_step_with_no_change_lets_the_pipeline_go_on() {
    // O§7.10 "(operator)": dedup gives no change on a counted line; clean still applies
    let out = shape("\x1b[1mx [repeated 4 times]\x1b[0m\ny\ny\ny\n", &input(None, Kind::Text, T));
    assert_eq!(out.text, "x [repeated 4 times]\ny\ny\ny\n");
    assert_eq!(out.steps, vec![Color]);
    assert_eq!(out.shaper, Some(Shaper::Clean));
}

#[test]
fn unchanged_text_has_no_shaper_unless_over_threshold() {
    let out = shape("ok\n", &input(None, Kind::Text, T));
    assert_eq!(out, Shaped { text: "ok\n".into(), steps: vec![], shaper: None, size_view: false });
    let raw: String = (0..50).map(|i| format!("line {i}\n")).collect();
    let out = shape(&raw, &input(None, Kind::Text, 100));
    assert_eq!(out, Shaped { text: raw.clone(), steps: vec![], shaper: Some(Shaper::Size), size_view: true });
}

/// The `stdout` of an OS-18 case.
fn stdout(dir: &str, name: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shaping").join(dir).join(name).join("stdout");
    String::from_utf8(std::fs::read(p).unwrap()).unwrap()
}

#[test]
fn kind_view_runs_over_the_threshold() {
    // O§7.3 step 4; a kind view adds lines, so these tests call `shape::run`, not `shape()`
    for (dir, name, step, shaper) in [
        ("diff", "git-diff-repo", Step::DiffFilesListed, Shaper::Diff),
        ("json", "cargo-metadata", Step::JsonOutlined, Shaper::Json),
        ("log", "errors-in-middle", Step::LogErrorsKept, Shaper::Log),
    ] {
        let raw = stdout(dir, name);
        let k = sniff(raw.as_bytes());
        let out = plugin::run(&raw, &input(None, k, T));
        assert_eq!(out.text, kind_view(&raw, k, VIEW_CAP_BYTES - SHAPED_MARKER_ROOM).unwrap().0, "{name}");
        assert_eq!(out.steps, vec![step], "{name}");
        assert_eq!(out.shaper, Some(shaper), "{name}");
        assert!(!out.size_view, "{name}");
    }
}

#[test]
fn kind_view_not_run_at_the_threshold() {
    let raw = stdout("diff", "git-diff-repo");
    let out = plugin::run(&raw, &input(None, Kind::Diff, raw.len() as u64));
    assert_eq!(out, Shaped { text: raw.clone(), steps: vec![], shaper: None, size_view: false });
}

#[test]
fn kind_view_follows_clean() {
    let raw: String = (1..=60)
        .map(|i| {
            if i == 30 {
                "\x1b[31m2026-11-25 10:30:00 ERROR boom\x1b[0m\n".to_string()
            } else {
                format!("\x1b[2m2026-11-25 10:{i:02}:00 INFO step {i}\x1b[0m\n")
            }
        })
        .collect();
    let out = plugin::run(&raw, &input(None, Kind::Log, 100));
    assert_eq!(out.steps, vec![Color, Step::LogErrorsKept]);
    assert_eq!(out.shaper, Some(Shaper::Log));
    assert!(out.text.lines().any(|l| l == "30: 2026-11-25 10:30:00 ERROR boom"), "{:?}", out.text);
    assert!(out.size_view);
}

#[test]
fn kind_view_none_leaves_the_size_view() {
    let raw = format!("diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1,3000 @@\n{}", "+line\n".repeat(3000));
    let out = plugin::run(&raw, &input(None, Kind::Diff, T));
    assert_eq!(out, Shaped { text: raw.clone(), steps: vec![], shaper: Some(Shaper::Size), size_view: true });
}

#[test]
fn no_kind_view_for_jsonl_tree_text() {
    let raw = stdout("log", "errors-in-middle");
    for k in [Kind::Text, Kind::Tree, Kind::Jsonl] {
        let out = plugin::run(&raw, &input(None, k, T));
        assert!(!out.steps.iter().any(|s| matches!(s, Step::LogErrorsKept | Step::DiffFilesListed | Step::JsonOutlined)), "{k:?}");
        assert!(out.size_view, "{k:?}");
    }
}

#[test]
fn small_diff_over_threshold_gets_no_kind_view() {
    // R1: a 5-file diff of about 3.3 KB; the list and marker would make the view larger than the text
    let raw: String = (0..5)
        .map(|i| {
            format!(
                "diff --git a/f{i} b/f{i}\n--- a/f{i}\n+++ b/f{i}\n@@ -1,30 +1,30 @@\n{}",
                (0..30).map(|j| format!(" context line {j:02} here\n")).collect::<String>()
            )
        })
        .collect();
    assert!((3000..3700).contains(&raw.len()), "{}", raw.len());
    let out = plugin::run(&raw, &input(None, Kind::Diff, 1000));
    assert!(!out.steps.contains(&Step::DiffFilesListed), "{:?}", out.steps);
    assert!(out.size_view);
}

/// The O§7.2 raw text of an OS-19 case: stdout, then `[stderr]` and stderr when stderr is not empty.
fn raw_text(dir: &str, name: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shaping").join(dir).join(name);
    let read = |f: &str| String::from_utf8(std::fs::read(p.join(f)).unwrap()).unwrap();
    let (so, se) = (read("stdout"), read("stderr"));
    if se.is_empty() {
        return so;
    }
    let nl = if !so.is_empty() && !so.ends_with('\n') { "\n" } else { "" };
    format!("{so}{nl}[stderr]\n{se}")
}

#[test]
fn runner_view_runs_below_the_threshold() {
    // O§7.3 step 3 has no threshold; O§7.6 dispatch by the command, wrapper order
    let raw = raw_text("libtest", "passing");
    for cmd in ["cargo test", "cargo +nightly test", "cargo test || true", "make test", "just test"] {
        let out = plugin::run(&raw, &input(Some(cmd), Kind::Text, T));
        let want = Shaped {
            text: libtest(&raw).unwrap().0,
            steps: vec![Step::PassedTestsHidden, Step::BuildProgressHidden],
            shaper: Some(Shaper::Libtest),
            size_view: false,
        };
        assert_eq!(out, want, "{cmd}");
    }
}

#[test]
fn runner_view_needs_a_runner_in_the_command() {
    // O§7.6 "tried when a segment of the command names the runner"
    let raw = raw_text("libtest", "passing");
    for cmd in [None, Some("cargo build"), Some("ls")] {
        let out = plugin::run(&raw, &input(cmd, Kind::Text, T));
        assert_eq!(out, Shaped { text: raw.clone(), steps: vec![], shaper: None, size_view: false }, "{cmd:?}");
    }
}

#[test]
fn runner_view_follows_clean() {
    // O§7.3: step 3 reads the text after step 1, so a colored summary confirms
    let raw: String = (0..40).map(|i| format!("test t::case_{i:03} ... \x1b[32mok\x1b[0m\n")).collect::<String>()
        + "\ntest result: \x1b[32mok\x1b[0m. 40 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
    let out = plugin::run(&raw, &input(Some("cargo test"), Kind::Text, T));
    assert_eq!(out.text, "[zygo: 40 passed and 0 ignored test lines hidden]\n\ntest result: ok. 40 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n");
    assert_eq!(out.steps, vec![Color, Step::PassedTestsHidden]);
    assert_eq!(out.shaper, Some(Shaper::Libtest));
    assert!(!out.size_view);
}

#[test]
fn runner_view_under_the_threshold_skips_steps_4_and_5() {
    // O§7.3 item 4: the kind view runs only when the text after steps 1-3 is still over the threshold
    let raw = raw_text("libtest", "passing");
    assert!(raw.len() > 1000);
    let out = plugin::run(&raw, &input(Some("cargo test"), Kind::Log, 1000));
    assert_eq!(out.text, libtest(&raw).unwrap().0);
    assert_eq!(out.steps, vec![Step::PassedTestsHidden, Step::BuildProgressHidden]);
    assert_eq!(out.shaper, Some(Shaper::Libtest));
    assert!(!out.size_view);
}

#[test]
fn kind_view_runs_on_the_runner_view_when_still_over() {
    // O§7.3 items 3-4; O§7.7 log line numbers count lines of the text after steps 1-3
    let log = |i: usize| if i == 35 { format!("2026-11-25 10:{i:02}:00 ERROR boom\n") } else { format!("2026-11-25 10:{i:02}:00 INFO step {i}\n") };
    let raw: String = (1..=30).map(log).collect::<String>()
        + &(0..200).map(|i| format!("test t::case_{i:03} ... ok\n")).collect::<String>()
        + "test result: ok. 200 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n"
        + &(31..=60).map(log).collect::<String>();
    let runner = libtest(&raw).unwrap().0;
    let out = plugin::run(&raw, &input(Some("cargo test"), Kind::Log, 100));
    assert_eq!(out.text, kind_view(&runner, Kind::Log, VIEW_CAP_BYTES - SHAPED_MARKER_ROOM).unwrap().0);
    assert!(out.text.lines().any(|l| l == "37: 2026-11-25 10:35:00 ERROR boom"), "{:?}", out.text);
    assert_eq!(out.steps, vec![Step::PassedTestsHidden, Step::LogErrorsKept]);
    assert_eq!(out.shaper, Some(Shaper::Log));
    assert!(out.size_view);
}

#[test]
fn compile_error_gets_no_runner_view() {
    // O§8.2 last paragraph: no summary, no change
    let raw = raw_text("libtest", "compile-error");
    let out = plugin::run(&raw, &input(Some("cargo test"), Kind::Text, T));
    assert_eq!(out, Shaped { text: raw.clone(), steps: vec![], shaper: None, size_view: false });
}

#[test]
fn runner_view_keeps_the_dedup_line() {
    // O§7.5 then O§7.6: a counted line is never hidden, so `repeated lines counted` stays true (OS-30 review F3)
    let block = "    Blocking waiting for file lock on build directory";
    let raw = format!("{block}\n").repeat(5)
        + "   Compiling x v1\n"
        + &(0..20).map(|i| format!("test t::case_{i:03} ... ok\n")).collect::<String>()
        + "\ntest result: ok. 20 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
    let out = plugin::run(&raw, &input(Some("cargo test"), Kind::Text, T));
    let counted = format!("{block} [repeated 5 times]");
    assert!(out.text.lines().any(|l| l == counted), "{:?}", out.text);
    assert!(out.text.lines().any(|l| l == "[zygo: 1 build progress lines hidden]"), "{:?}", out.text);
    assert_eq!(out.steps, vec![Counted, Step::PassedTestsHidden, Step::BuildProgressHidden]);
    assert_eq!(out.shaper, Some(Shaper::Libtest));
}

#[test]
fn non_placed_filters_are_skipped_when_reuse_or_structured_is_true() {
    struct Probe {
        calls: usize,
    }
    impl zygo_results::shape::Filter for Probe {
        fn name(&self) -> &str {
            "probe"
        }
        fn matches(&mut self, _command: &str) -> bool {
            self.calls += 1;
            true
        }
        fn shape(&mut self, _command: &str, _output: &str) -> Option<String> {
            self.calls += 1;
            Some("short".into())
        }
    }

    let raw = "line one\nline two\nline three\nline four\nline five\n";
    for (cmd, kind) in [
        ("git diff", Kind::Text),
        ("make", Kind::Diff),
        ("make", Kind::Json),
        ("make", Kind::Jsonl),
        ("cargo build --message-format=json", Kind::Text),
        ("vitest --json", Kind::Text),
        ("eslint --format json src/", Kind::Text),
    ] {
        let mut p = Probe { calls: 0 };
        let (out, filtered) = zygo_results::shape::run_with(raw, &input(Some(cmd), kind, T), cmd, &mut [&mut p]);
        assert_eq!(p.calls, 0, "{cmd} {kind:?}");
        assert_eq!(out.text, raw, "{cmd} {kind:?}");
        assert!(filtered.names.is_empty(), "{cmd} {kind:?}");
    }

    let mut p = Probe { calls: 0 };
    let (out, filtered) = zygo_results::shape::run_with(raw, &input(Some("cargo build"), Kind::Text, T), "cargo build", &mut [&mut p]);
    assert_eq!(p.calls, 2);
    assert_eq!(out.text, "short");
    assert_eq!(filtered.names, vec!["probe"]);
}
