//! FM-27 (FM§6.1 item 2, FM§11 PF3, acceptance item 33): the trim hook reads the toggle `results` through
//! `zygo_core::module::Toggles`, with the sources overrides and view only. For each of the six cases of (override of
//! `results`: none, true, false) and (view value: true, false), the hook trims exactly when the read of before the
//! change (`ov.results.unwrap_or(sv.results)`) is true. No test reads a clock or spawns a process.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use zygo_core::{
    hook::{guarded, HookInput},
    module::{owner, Contribution, Module},
    overrides::Overrides,
    session_dir::SessionDir,
    session_view::SessionView,
    Agent,
};
use zygo_hooks::{
    pre_compact,
    session_text::mechanics,
    trim::{self, TrimOpts},
};

const TRIM_RS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/trim.rs");

fn claude() -> Agent {
    "claude-code".parse::<Agent>().unwrap()
}

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../fixtures/claude-code/hooks/{name}.json"));
    serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// Shape off, threshold 16384; `results` is `results`.
fn view(results: bool) -> SessionView {
    SessionView { session: "S1".into(), agent: claude(), results, shape: false, trim_threshold_bytes: 16384, ..Default::default() }
}

/// A session folder with `view(results)` and, when `ov` is some, `overrides.json` with `results` = `ov`.
fn env(ov: Option<bool>, results: bool) -> (tempfile::TempDir, SessionDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let d = SessionDir::new(t.path().join("s"));
    d.create().unwrap();
    view(results).save(&d).unwrap();
    if let Some(v) = ov {
        Overrides { results: Some(v), ..Default::default() }.save(&d).unwrap();
    }
    let db = t.path().join("usage.db");
    drop(zygo_usage::Store::open(&db).unwrap());
    (t, d, db)
}

/// `name` with `stdout` = "line 0\n" .. "line 2999\n" (over 16384 bytes, asserted).
fn big(name: &str) -> Value {
    let stdout: String = (0..3000).map(|i| format!("line {i}\n")).collect();
    assert!(stdout.len() > 16384);
    let mut v = fixture(name);
    v["tool_response"]["stdout"] = json!(stdout);
    v
}

/// The stdout and exit code of the trim hook for `v`.
fn trim_run(d: &SessionDir, db: &Path, v: &Value) -> (String, i32) {
    let stdin = serde_json::to_vec(v).unwrap();
    guarded(&|b| trim::trim_in_with(&HookInput::parse(claude(), b)?, d, db, &TrimOpts::default()), &stdin)
}

/// The number of stored results in `d`.
fn stored(d: &SessionDir) -> usize {
    std::fs::read_dir(d.results()).map(|r| r.filter(|e| zygo_results::is_id(&e.as_ref().unwrap().file_name().to_string_lossy())).count()).unwrap_or(0)
}

/// The hook trims (an updated tool output and one stored result) exactly when `ov.unwrap_or(results)` is true.
fn case(ov: Option<bool>, results: bool) {
    let want = ov.unwrap_or(results);
    let (_t, d, db) = env(ov, results);
    let (out, code) = trim_run(&d, &db, &big("PostToolUse-Bash-main"));
    assert_eq!(code, 0, "{ov:?} {results}");
    if want {
        let v: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{ov:?} {results}: {e}: {out}"));
        assert!(v["hookSpecificOutput"]["updatedToolOutput"].is_object(), "{ov:?} {results}: {out}");
        assert_eq!(stored(&d), 1, "{ov:?} {results}");
    } else {
        assert_eq!(out, "", "{ov:?} {results}");
        assert_eq!(stored(&d), 0, "{ov:?} {results}");
    }
}

#[test]
fn trimtoggle_no_override_view_true_trims() {
    case(None, true);
}

#[test]
fn trimtoggle_no_override_view_false_does_not_trim() {
    case(None, false);
}

#[test]
fn trimtoggle_override_true_view_true_trims() {
    case(Some(true), true);
}

#[test]
fn trimtoggle_override_true_view_false_trims() {
    case(Some(true), false);
}

#[test]
fn trimtoggle_override_false_view_true_does_not_trim() {
    case(Some(false), true);
}

#[test]
fn trimtoggle_override_false_view_false_does_not_trim() {
    case(Some(false), false);
}

/// FM-D7: the toggle is read after the mechanics text is given. With the flag of a subagent and `results` off in
/// the view only, the hook gives the mechanics text and does not trim.
#[test]
fn trimtoggle_read_after_mechanics_text() {
    let (_t, d, db) = env(None, false);
    pre_compact::run_with(&HookInput::parse(claude(), &serde_json::to_vec(&fixture("PreCompact-sub")).unwrap()).unwrap(), Some(&d)).unwrap();
    let sub = big("PostToolUse-Bash-sub");
    assert!(d.reinject().join(sub["agent_id"].as_str().unwrap()).is_file());
    let (out, code) = trim_run(&d, &db, &sub);
    assert_eq!(code, 0);
    let m = mechanics(&view(false));
    assert_eq!(out, format!(r#"{{"hookSpecificOutput":{{"hookEventName":"PostToolUse","additionalContext":{}}}}}"#, json!(m)));
    assert_eq!(stored(&d), 0);
}

/// A session folder with no view gives an error, also when the override of `results` is true. This does not prove
/// the order of the read; the borrow of the loaded view by the view source of `Toggles` does.
#[test]
fn trimtoggle_missing_view_is_an_error_also_with_override_true() {
    let t = tempfile::tempdir().unwrap();
    let d = SessionDir::new(t.path().join("s"));
    d.create().unwrap();
    Overrides { results: Some(true), ..Default::default() }.save(&d).unwrap();
    let input = HookInput::parse(claude(), &serde_json::to_vec(&big("PostToolUse-Bash-main")).unwrap()).unwrap();
    assert!(trim::trim_in_with(&input, &d, &t.path().join("usage.db"), &TrimOpts::default()).is_err());
    assert_eq!(stored(&d), 0);
}

/// The trim hook belongs to the module `results`, so the site reads the toggle of `results`.
#[test]
fn trimtoggle_trim_hook_owner_is_results() {
    assert_eq!(owner(Contribution::Hook, "trim"), Some("results".parse::<Module>().unwrap()));
}

/// The text of `trim.rs` before its `#[cfg(test)]` module (all of it when it has none).
fn source_outside_tests() -> String {
    let src = std::fs::read_to_string(TRIM_RS).unwrap();
    match src.find("#[cfg(test)]\nmod ") {
        Some(i) => src[..i].to_string(),
        None => src,
    }
}

/// Each `.results` field read in `src`: `.results` not followed by an identifier character or `(`.
fn field_reads(src: &str) -> Vec<usize> {
    src.match_indices(".results")
        .filter(|(i, m)| src[i + m.len()..].chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '(')))
        .map(|(i, _)| i)
        .collect()
}

/// Item 33: `trim.rs`, outside its `#[cfg(test)]` module, reads `results` by no field of `SessionView` or
/// `Overrides`; it reads the toggle through `Toggles`, and it loads no config for it.
#[test]
fn trimtoggle_source_reads_results_through_toggles_only() {
    assert_eq!(field_reads("a.results\nb.results)\nc.results_threshold\nd.results()"), [1, 11]);
    let src = source_outside_tests();
    let reads: Vec<&str> =
        field_reads(&src).into_iter().map(|i| src[..i].lines().count()).map(|n| src.lines().nth(n.saturating_sub(1)).unwrap_or("").trim()).collect();
    assert!(reads.is_empty(), "field reads of `results` in {TRIM_RS}: {reads:?}");
    assert!(src.contains("Toggles::new("), "{TRIM_RS} does not read `Toggles`");
    for loader in ["zygo_config::load", "layers::load", "LoadContext"] {
        assert!(!src.contains(loader), "{TRIM_RS} loads config: {loader}");
    }
}
