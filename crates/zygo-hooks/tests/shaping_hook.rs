//! OS-28: the trim hook runs the shaping pipeline on Bash output (O§7.1-O§7.3, O§7.8-O§7.10, O§10, O§16).
mod common {
    pub mod shaping;
}
use common::shaping;
use serde_json::{json, Value};
use std::path::PathBuf;
use zygo_core::{
    hook::{guarded, HookInput},
    session_dir::SessionDir,
    session_view::SessionView,
    Agent,
};
use zygo_hooks::trim::{self, TrimOpts};

/// The masked result id.
const ZERO_ID: &str = "00000000000000000000000000";

struct Env {
    _t: tempfile::TempDir,
    dir: SessionDir,
    db: PathBuf,
}

/// A session with `results = true`, the default threshold, head and tail, and `shape`; the usage db is ready.
fn env(shape: bool) -> Env {
    env_at(shape, SessionView::default().trim_threshold_bytes, 60, 20)
}

/// As `env`, with the trim threshold, head and tail lines given.
fn env_at(shape: bool, threshold: u64, head_lines: u32, tail_lines: u32) -> Env {
    let t = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(t.path().join("s"));
    dir.create().unwrap();
    SessionView {
        session: "sess-1".into(),
        agent: "claude-code".parse::<Agent>().unwrap(),
        results: true,
        shape,
        trim_threshold_bytes: threshold,
        head_lines,
        tail_lines,
        ..Default::default()
    }
    .save(&dir)
    .unwrap();
    let db = t.path().join("usage.db");
    drop(zygo_usage::Store::open(&db).unwrap());
    Env { _t: t, dir, db }
}

/// The hook stdout of `input` through `guarded`; the exit code is 0.
fn run(e: &Env, agent: Agent, input: &Value, opts: &TrimOpts) -> String {
    let b = serde_json::to_vec(input).unwrap();
    let (out, code) = guarded(&|b| trim::trim_in_with(&HookInput::parse(agent, b)?, &e.dir, &e.db, opts), &b);
    assert_eq!(code, 0);
    out
}

/// A Claude Code `PostToolUse` Bash input with `command`, `stdout` and `stderr`.
fn bash(command: Value, stdout: &str, stderr: &str) -> Value {
    shaping::hook_input(&shaping::Case {
        dir: PathBuf::new(),
        shaper: "none".into(),
        name: "built".into(),
        meta: json!({"command": command, "exit": 0, "event": "PostToolUse", "agent": "claude-code"}),
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
        must_keep: vec![],
    })
}

/// The stored result ids.
fn ids(e: &Env) -> Vec<String> {
    std::fs::read_dir(e.dir.results())
        .map(|d| d.map(|f| f.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| zygo_results::is_id(n)).collect())
        .unwrap_or_default()
}

type Row = (i64, i64, Option<String>, Option<String>, Option<String>);

/// (stored_bytes, view_bytes, result_id, command, shaper) of each `trims` row, by rowid.
fn rows(e: &Env) -> Vec<Row> {
    let c = rusqlite::Connection::open(&e.db).unwrap();
    let mut q = c.prepare("SELECT stored_bytes, view_bytes, result_id, command, shaper FROM trims ORDER BY rowid").unwrap();
    q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).unwrap().map(Result::unwrap).collect()
}

/// Checks the envelope; returns `updatedToolOutput`.
fn resp(out: &str) -> Value {
    let v: Value = serde_json::from_str(out).unwrap();
    assert_eq!(v["hookSpecificOutput"]["hookEventName"], "PostToolUse");
    v["hookSpecificOutput"]["updatedToolOutput"].clone()
}

/// `out` with the one stored id replaced by 26 `0`.
fn masked(e: &Env, out: &str) -> String {
    let ids = ids(e);
    assert_eq!(ids.len(), 1, "{ids:?}");
    assert!(out.contains(&ids[0]));
    out.replace(&ids[0], ZERO_ID)
}

/// The same input with `shape = false`: (hook stdout with its stored id masked, stored bytes).
fn off(input: &Value) -> (String, Option<Vec<u8>>) {
    let e = env(false);
    let out = run(&e, "claude-code".parse::<Agent>().unwrap(), input, &TrimOpts::default());
    match ids(&e).first() {
        Some(id) => (masked(&e, &out), Some(std::fs::read(e.dir.results().join(id)).unwrap())),
        None => (out, None),
    }
}

/// `n` lines `"\x1b[32mline {i:05}\x1b[0m xxxxxxxx\n"`, 29 bytes each, all distinct.
fn colored(n: usize) -> String {
    (0..n).map(|i| format!("\x1b[32mline {i:05}\x1b[0m xxxxxxxx\n")).collect()
}

/// The O§7.8 shaped marker of the stored raw text `raw`.
fn shaped_marker(raw: &str, steps: &str, id: &str) -> String {
    format!(
        "[zygo shaped this output: {steps}. The full output ({} lines, {} bytes) is saved as result {id}; read it with result_view, result_search or result_tree.]",
        raw.lines().count(),
        raw.len()
    )
}

#[test]
fn trim_opts_default_branch_is_po2_constant() {
    let o = TrimOpts::default();
    assert_eq!(o.stderr_cleared, trim::PO2_STDERR_CLEARED);
    assert_eq!(o.db_bound, zygo_usage::store::HOOK_DB_BOUND);
    assert!(!o.shape_panic); // ZYGO_TEST_SHAPE_PANIC unset in CI
}

/// The PO1 capture with its `error` text `Exit code 3\n` then `out-line\nerr-line\n` repeated to at least 20 KiB.
fn po1_big() -> (Value, String) {
    let mut v = fixture("claude-code/hooks/PostToolUseFailure-Bash-output-main.json");
    let mut text = String::from("Exit code 3\n");
    while text.len() < 20 * 1024 {
        text.push_str("out-line\nerr-line\n");
    }
    v["error"] = json!(text);
    (v, text)
}

#[test]
fn po1_holds_equals_the_premise_row() {
    // O§7.13, O§17 PO1: the constant equals the PO1 row; the failing branch records its limit
    let p = std::fs::read_to_string(shaping::repo().join("docs/premises.md")).unwrap();
    let row = p.lines().find(|l| l.starts_with("| PO1 |")).unwrap();
    let status = row.split(" | ").nth(5).unwrap();
    assert_eq!(status, "failed");
    assert_eq!(trim::PO1_HOLDS, status == "verified");
    assert!(row.contains("a failed Bash call on Claude Code passes unchanged"), "{row}");
}

#[test]
fn po1_failed_bash_capture_gives_no_output_and_no_row() {
    // O§7.13 "If PO1 fails", O§10 "PO1 fails", O§16 item 18 (fail)
    let (big, text) = po1_big();
    assert!(text.len() >= 20 * 1024);
    // The capture has no `tool_response`; give it the one a passing Bash call has, so only the event filter stops it
    let mut with_response = big.clone();
    with_response["tool_response"] = bash(big["tool_input"]["command"].clone(), &text, "")["tool_response"].clone();
    assert!(with_response["tool_response"].is_object());
    assert_eq!(with_response["hook_event_name"], "PostToolUseFailure");
    for shape in [true, false] {
        let e = env(shape);
        let raw = fixture("claude-code/hooks/PostToolUseFailure-Bash-output-main.json");
        assert_eq!(raw["error"], "Exit code 3\nout-line\nerr-line");
        for input in [&raw, &big, &with_response] {
            assert_eq!(run(&e, "claude-code".parse::<Agent>().unwrap(), input, &TrimOpts::default()), "");
            assert_eq!(run(&e, "claude-code".parse::<Agent>().unwrap(), input, &TrimOpts { stderr_cleared: false, ..TrimOpts::default() }), "");
        }
        assert!(rows(&e).is_empty() && ids(&e).is_empty(), "shape = {shape}");
    }
}

#[test]
fn po1_silent_failed_bash_gives_no_output() {
    // O§16 item 18: the silent command
    let e = env(true);
    let v = fixture("claude-code/live/p-n24-1-exit.json");
    assert_eq!(v["error"], "Exit code 3");
    assert_eq!(run(&e, "claude-code".parse::<Agent>().unwrap(), &v, &TrimOpts::default()), "");
    assert!(rows(&e).is_empty() && ids(&e).is_empty());
}

#[test]
fn po1_same_text_after_a_passing_call_is_shaped() {
    // O§7.13 "A passing run is still shaped": the same text as `PostToolUse` stdout is stored and replaced
    let (big, text) = po1_big();
    let e = env(true);
    let out = run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(big["tool_input"]["command"].clone(), &text, ""), &TrimOpts::default());
    assert!(!out.is_empty());
    assert_eq!(ids(&e).len(), 1);
    assert_eq!(rows(&e).len(), 1);
    assert_eq!(stored(&e, &ids(&e)[0]), text.as_bytes());
}

fn fixture(rel: &str) -> Value {
    serde_json::from_slice(&std::fs::read(shaping::repo().join("fixtures").join(rel)).unwrap()).unwrap()
}

fn stored(e: &Env, id: &str) -> Vec<u8> {
    zygo_results::Store::get(&e.dir.results(), id).unwrap().data
}

#[test]
fn bash_fixtures_give_no_output_and_no_row() {
    // O§16 item 5
    let e = env(true);
    for n in ["PostToolUse-Bash-main", "PostToolUse-Bash-sub"] {
        assert_eq!(
            run(&e, "claude-code".parse::<Agent>().unwrap(), &fixture(&format!("claude-code/hooks/{n}.json")), &TrimOpts::default()),
            "",
            "{n}"
        );
    }
    let oc = shaping::recorded_shell_after();
    assert_eq!(run(&e, "opencode".parse::<Agent>().unwrap(), &oc, &TrimOpts::default()), "");
    assert!(rows(&e).is_empty() && ids(&e).is_empty());
}

#[test]
fn file_printers_get_the_size_view_of_stdout_only() {
    // O§7.1, O§16 item 7: a file printer or an unsure parse takes the shape-off path
    let out = colored(707);
    assert!(out.len() >= 20 * 1024);
    for cmd in [
        "cat f.txt",
        "cat f.txt && true",
        "true; head f.txt",
        "sh -c 'sed -n 1,9p f'",
        "bash -c \"cat f\"",
        "(cat f)",
        "echo $(cat f)",
        "ls | xargs cat",
        r"find . -name x -exec cat {} \;",
        "cargo test 2>&1 | tail -n 80",
        "echo \"unclosed",
    ] {
        let e = env(true);
        let input = bash(json!(cmd), &out, "warn\n");
        let got = run(&e, "claude-code".parse::<Agent>().unwrap(), &input, &TrimOpts::default());
        let id = ids(&e).first().cloned().unwrap_or_else(|| panic!("{cmd}: nothing stored"));
        assert_eq!((masked(&e, &got), Some(stored(&e, &id))), off(&input), "{cmd}");
        assert_eq!(resp(&got)["stderr"], "warn\n", "{cmd}");
        assert!(resp(&got)["stdout"].as_str().unwrap().contains('\x1b'), "{cmd}");
        assert_eq!(rows(&e)[0].4.as_deref(), Some("size"), "{cmd}");
    }
}

#[test]
fn command_names_are_recorded() {
    // O§7.2, O§16 item 8 (the shaper is OS-30's)
    let e = env(true);
    let so = (0..1000).map(|i| format!("test tests_{i:04} ... ok\n")).collect::<String>()
        + "\ntest result: ok. 1000 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n";
    assert!(!run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("cargo test || true"), &so, ""), &TrimOpts::default()).is_empty());
    assert_eq!(rows(&e)[0].3.as_deref(), Some("cargo test"));
    let e = env(true);
    let d =
        "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -0,0 +1,2000 @@\n".to_string() + &(0..2000).map(|i| format!("+line {i:05}\n")).collect::<String>();
    assert!(!run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("cd x && git diff"), &d, ""), &TrimOpts::default()).is_empty());
    assert_eq!(rows(&e)[0].3.as_deref(), Some("git diff"));
}

#[test]
fn reuse_text_loses_only_escapes() {
    // O§7.3, O§7.4, O§16 item 9
    let e = env(true);
    let mut raw =
        "\x1b[1mdiff --git a/f.txt b/f.txt\x1b[m\n\x1b[1m--- a/f.txt\x1b[m\n\x1b[1m+++ b/f.txt\x1b[m\n\x1b[36m@@ -0,0 +1,104 @@\x1b[m\n".to_string();
    for i in 0..100 {
        raw += &format!("\x1b[32m+line {i:03}\x1b[m\n");
    }
    raw += "\x1b[32m+crlf line\x1b[m\r\n";
    for _ in 0..3 {
        raw += "\x1b[32m+same line\x1b[m\n";
    }
    let clean = raw.replace("\x1b[1m", "").replace("\x1b[36m", "").replace("\x1b[32m", "").replace("\x1b[m", "");
    let got = run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("git diff --color=always"), &raw, ""), &TrimOpts::default());
    let id = ids(&e)[0].clone();
    assert_eq!(resp(&got)["stdout"], format!("{}\n{clean}", shaped_marker(&raw, "color codes removed", &id)));
    assert_eq!(stored(&e, &id), raw.as_bytes());
    // JSON is reuse text: nothing changes, so no view.
    let e = env(true);
    let line = format!("  \"{}\",\n", "x".repeat(300));
    let json = format!("[\n{line}{line}{line}  1\n]\n");
    assert_eq!(run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("curl -s localhost/x"), &json, ""), &TrimOpts::default()), "");
    assert!(rows(&e).is_empty() && ids(&e).is_empty());
    // Control: the same lines in text are counted.
    let got =
        run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("curl -s localhost/x"), &format!("note\n{json}"), ""), &TrimOpts::default());
    assert!(resp(&got)["stdout"].as_str().unwrap().contains(" [repeated 3 times]"));
}

/// 320 colored libtest lines (10240 bytes) and 192 build lines (6144 bytes).
fn streams() -> (String, String) {
    let so: String = (0..320).map(|i| format!("test tests_{i:04} ... \x1b[32mok\x1b[0m\n")).collect();
    let se: String = (0..192).map(|i| format!("   Compiling crate_{i:04} v0.10.0\n")).collect();
    assert_eq!((so.len(), se.len()), (10240, 6144));
    (so, se)
}

#[test]
fn stderr_cleared_branch_counts_both_streams() {
    // O§7.2, O§7.8, O§16 item 10
    let e = env(true);
    let (so, se) = streams();
    let raw = format!("{so}[stderr]\n{se}");
    let got = run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("cargo test"), &so, &se), &TrimOpts::default());
    let id = ids(&e)[0].clone();
    let r = resp(&got);
    assert_eq!(r["stdout"], format!("{}\n{}", shaped_marker(&raw, "color codes removed", &id), raw.replace("\x1b[32m", "").replace("\x1b[0m", "")));
    assert_eq!(r["stderr"], "");
    assert_eq!((raw.len(), raw.lines().count()), (16393, 513));
    assert_eq!(stored(&e, &id), raw.as_bytes());
    assert_eq!(rows(&e), [(16393, 13705, Some(id), Some("cargo test".to_string()), Some("clean".to_string()))]);
}

#[test]
fn stderr_kept_branch_counts_stdout_only() {
    // O§7.8 "When PO2 fails", O§16 item 10
    let e = env(true);
    let (so, se) = streams();
    let raw = format!("{so}[stderr]\n{se}");
    let opts = TrimOpts { stderr_cleared: false, ..Default::default() };
    let got = run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("cargo test"), &so, &se), &opts);
    let id = ids(&e)[0].clone();
    let r = resp(&got);
    assert_eq!(r["stdout"], format!("{}\n{}", shaped_marker(&raw, "color codes removed", &id), so.replace("\x1b[32m", "").replace("\x1b[0m", "")));
    assert_eq!(r["stderr"], se.as_str());
    assert_eq!(stored(&e, &id), raw.as_bytes());
    assert_eq!(rows(&e), [(10240, 7552, Some(id), Some("cargo test".to_string()), Some("clean".to_string()))]);
}

#[test]
fn po2_stderr_cleared_equals_the_premise_row() {
    // O§7.8 "Output, `PostToolUse`" and "When PO2 fails", O§10 "PO2 fails", O§16 item 10, O§17 PO2
    let p = std::fs::read_to_string(shaping::repo().join("docs/premises.md")).unwrap();
    let row = p.lines().find(|l| l.starts_with("| PO2 |")).unwrap();
    let status = row.split(" | ").nth(5).unwrap();
    assert!(status == "verified" || status == "failed", "{row}");
    assert_eq!(trim::PO2_STDERR_CLEARED, status == "verified");
    // the default TrimOpts takes the item 10 branch of that result
    let o = TrimOpts::default();
    assert_eq!(o.stderr_cleared, trim::PO2_STDERR_CLEARED);
    let e = env(true);
    let (so, se) = streams();
    let raw = format!("{so}[stderr]\n{se}");
    let r = resp(&run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("cargo test"), &so, &se), &o));
    let id = ids(&e)[0].clone();
    assert!(r["stdout"].as_str().unwrap().starts_with(&shaped_marker(&raw, "color codes removed", &id)));
    assert_eq!(stored(&e, &id), raw.as_bytes());
    if trim::PO2_STDERR_CLEARED {
        assert_eq!(r["stderr"], "");
        assert_eq!(rows(&e), [(16393, 13705, Some(id), Some("cargo test".to_string()), Some("clean".to_string()))]);
    } else {
        assert_eq!(r["stderr"], se.as_str());
        assert_eq!(rows(&e), [(10240, 7552, Some(id), Some("cargo test".to_string()), Some("clean".to_string()))]);
    }
}

#[test]
fn stderr_after_stdout_without_newline() {
    // O§7.2: a `\n` before `[stderr]` when stdout does not end in one
    let e = env(true);
    let mut so = colored(70);
    so.pop();
    run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("echo x"), &so, "e\n"), &TrimOpts::default());
    assert_eq!(stored(&e, &ids(&e)[0]), format!("{so}\n[stderr]\ne\n").as_bytes());
}

#[test]
fn command_missing_shapes_and_records_other() {
    // O§10 "Command missing or not a string"
    let e = env(true);
    let got = run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!(12345), &colored(70), ""), &TrimOpts::default());
    assert!(resp(&got)["stdout"].as_str().unwrap().starts_with("[zygo shaped this output: color codes removed."));
    assert_eq!(rows(&e)[0].3.as_deref(), Some("other"));
}

/// A 2000-byte, 1-line raw text whose shaped view saves `saving` bytes: one CSI that clean removes.
fn saving_input(saving: usize) -> String {
    let p = zygo_results::Stored {
        id: ZERO_ID.into(),
        tool: "Bash".into(),
        bytes: 2000,
        lines: 1,
        kind: zygo_results::Kind::Text,
        created_at: 0,
        session: None,
        data: vec![],
    };
    let e = saving + zygo_results::view::shaped_view(&[zygo_results::shape::Step::ColorCodesRemoved], "", &p).len();
    format!("\x1b[{}m{}\n", "0".repeat(e - 3), "a".repeat(2000 - e - 1))
}

#[test]
fn saving_of_255_gives_nothing_and_256_is_used() {
    // O§7.8 use rule, O§10 "View saves < 256 bytes"
    let e = env(true);
    let raw = saving_input(255);
    assert_eq!(raw.len(), 2000);
    assert_eq!(run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("echo x"), &raw, ""), &TrimOpts::default()), "");
    assert!(ids(&e).is_empty() && rows(&e).is_empty());
    assert!(std::fs::read_dir(e.dir.results()).map(|d| d.count() == 0).unwrap_or(true));
    let raw = saving_input(256);
    assert!(!run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("echo x"), &raw, ""), &TrimOpts::default()).is_empty());
    let id = ids(&e)[0].clone();
    assert_eq!(rows(&e), [(2000, 1744, Some(id), Some("other".to_string()), Some("clean".to_string()))]);
}

#[test]
fn over_4_mib_gets_only_the_size_view() {
    // O§7.3, O§10 "Raw text over 4 MiB"
    let e = env(true);
    let input = bash(json!("echo x"), &colored(5 * 1024 * 1024 / 29 + 1), "");
    let got = run(&e, "claude-code".parse::<Agent>().unwrap(), &input, &TrimOpts::default());
    assert_eq!(masked(&e, &got), off(&input).0);
    assert!(resp(&got)["stdout"].as_str().unwrap().contains('\x1b'));
    assert_eq!(rows(&e)[0].4.as_deref(), Some("size"));
}

#[test]
fn store_failure_gives_fixed_error_and_no_row() {
    // O§10 "`Store::put` fails"
    let e = env(true);
    std::fs::write(e.dir.results(), b"in the way").unwrap();
    let input = bash(json!("echo x"), &colored(70), "");
    let parsed = HookInput::parse("claude-code".parse::<Agent>().unwrap(), &serde_json::to_vec(&input).unwrap()).unwrap();
    let err = trim::trim_in_with(&parsed, &e.dir, &e.db, &TrimOpts::default()).err().expect("an error");
    assert_eq!(format!("{err:#}"), "cannot store the tool result");
    assert_eq!(run(&e, "claude-code".parse::<Agent>().unwrap(), &input, &TrimOpts::default()), "");
    assert!(rows(&e).is_empty());
}

#[test]
fn read_keeps_the_size_view() {
    // O§7.1: only Bash is shaped
    let e = env(true);
    let mut v = fixture("claude-code/hooks/PostToolUse-Read-main.json");
    v["tool_response"] =
        json!({"type": "text", "file": {"filePath": "/repo/f", "content": colored(707), "numLines": 707, "startLine": 1, "totalLines": 707}});
    let c = resp(&run(&e, "claude-code".parse::<Agent>().unwrap(), &v, &TrimOpts::default()))["file"]["content"].as_str().unwrap().to_string();
    assert!(c.contains('\x1b') && c.contains("[zygo trimmed this output: 707 lines,"));
    assert_eq!((rows(&e)[0].3.as_deref(), rows(&e)[0].4.as_deref()), (None, Some("size")));
}

#[test]
fn shaper_panic_gives_size_view_of_raw_text() {
    // O§7.10, O§10 "Shaper panics", O§16 item 12
    let panic = TrimOpts { shape_panic: true, ..Default::default() };
    let e = env(true);
    let big = colored(3532);
    assert!(big.len() >= 100 * 1024);
    let input = bash(json!("echo x"), &big, "");
    let got = run(&e, "claude-code".parse::<Agent>().unwrap(), &input, &panic);
    assert_eq!(masked(&e, &got), off(&input).0);
    assert!(resp(&got)["stdout"].as_str().unwrap().contains('\x1b'));
    assert_eq!(rows(&e)[0].4.as_deref(), Some("size"));
    let e = env(true);
    let small = bash(json!("echo x"), &colored(70), "");
    assert_eq!(run(&e, "claude-code".parse::<Agent>().unwrap(), &small, &panic), "");
    assert!(ids(&e).is_empty() && rows(&e).is_empty());
    let got = run(&e, "claude-code".parse::<Agent>().unwrap(), &small, &TrimOpts::default());
    assert!(resp(&got)["stdout"].as_str().unwrap().starts_with("[zygo shaped this output: color codes removed."));
}

// ---- Round 2 ----

/// The `kind` of each `trims` row, by rowid.
fn kinds(e: &Env) -> Vec<String> {
    let c = rusqlite::Connection::open(&e.db).unwrap();
    let mut q = c.prepare("SELECT kind FROM trims ORDER BY rowid").unwrap();
    q.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

/// The §10.1 size view of `text` with the marker of the stored raw text `raw` (id masked), default head and tail.
fn size_view_of(text: &str, raw: &str) -> String {
    size_view_with(text, raw, 60, 20)
}

/// As `size_view_of`, with `head` and `tail` lines.
fn size_view_with(text: &str, raw: &str, head_lines: u32, tail_lines: u32) -> String {
    let s = zygo_results::Stored {
        id: ZERO_ID.into(),
        tool: "Bash".into(),
        bytes: raw.len() as u64,
        lines: raw.lines().count() as u64,
        kind: zygo_results::Kind::Text,
        created_at: 0,
        session: None,
        data: vec![],
    };
    let cfg = zygo_config::ResultsConfig { trim_threshold_bytes: 0, head_lines, tail_lines, shape: true };
    zygo_results::view::size_view(text, &s, &cfg)
}

#[test]
fn json_stdout_with_stderr_keeps_reuse_protection() {
    // R2, O§7.3: the kind is sniffed on stdout, so a JSON stdout is reuse text in both branches.
    // The JSON is under SNIFF_BYTES (4 KiB), so the stderr part is inside the sniffed head; a low threshold and
    // 3 head lines make the size view apply with no step 1-4 change.
    let line = format!("  \"{}\",\n", "x".repeat(1000));
    let json = format!("[\n{}  1\n]\n", line.repeat(3));
    assert!(json.len() < 4 * 1024);
    for cleared in [true, false] {
        let e = env_at(true, 100, 3, 1);
        let opts = TrimOpts { stderr_cleared: cleared, ..Default::default() };
        let got = run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("curl localhost/x"), &json, "warn\n"), &opts);
        let raw = format!("{json}[stderr]\nwarn\n");
        let src = if cleared { raw.as_str() } else { json.as_str() };
        assert_eq!(masked(&e, &resp(&got)["stdout"].as_str().unwrap().to_string()), size_view_with(src, &raw, 3, 1), "cleared {cleared}");
        assert_eq!(kinds(&e), ["json"], "cleared {cleared}");
        assert_eq!(rows(&e)[0].4.as_deref(), Some("size"), "cleared {cleared}");
    }
}

#[test]
fn non_string_stderr_is_left_in_the_output() {
    // R3: only a string stderr is cleared
    for v in [json!(12345), json!(["warn"])] {
        let e = env(true);
        let mut input = bash(json!("echo x"), &colored(70), "");
        input["tool_response"]["stderr"] = v.clone();
        let r = resp(&run(&e, "claude-code".parse::<Agent>().unwrap(), &input, &TrimOpts::default()));
        assert!(r["stdout"].as_str().unwrap().starts_with("[zygo shaped this output: color codes removed."), "{v}");
        assert_eq!(r["stderr"], v);
    }
}

#[test]
fn po2_fail_bound_is_on_the_raw_text() {
    // R4, O§7.3 line 221 and O§7.8 "When PO2 fails": raw over 4 MiB gets step 5 only, on stdout
    let so = colored(3 * 1024 * 1024 / 29);
    let se: String = (0..2 * 1024 * 1024 / 32).map(|i| format!("   Compiling crate_{i:06} v0.1.0\n")).collect();
    let raw = format!("{so}[stderr]\n{se}");
    assert!(so.len() <= 4 * 1024 * 1024 && raw.len() > 4 * 1024 * 1024);
    let e = env(true);
    let opts = TrimOpts { stderr_cleared: false, ..Default::default() };
    let r = resp(&run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("echo x"), &so, &se), &opts));
    let view = r["stdout"].as_str().unwrap().to_string();
    assert_eq!(masked(&e, &view), size_view_of(&so, &raw));
    assert_eq!(r["stderr"], se.as_str());
    let id = ids(&e)[0].clone();
    assert_eq!(rows(&e), [(so.len() as i64, view.len() as i64, Some(id), Some("other".to_string()), Some("size".to_string()))]);
}

#[test]
fn opencode_shaped_output_gains_no_stderr_key() {
    // G1, O§7.2 OpenCode, O§7.8 output
    let e = env(true);
    let mut v = shaping::recorded_shell_after();
    v["output"]["output"] = json!(colored(707));
    let r = resp(&run(&e, "opencode".parse::<Agent>().unwrap(), &v, &TrimOpts::default()));
    assert!(r["stdout"].as_str().unwrap().starts_with("[zygo shaped this output: color codes removed."));
    assert!(r.get("stderr").is_none(), "{r}");
}

/// OC-5, O§7.2, O§7.12: the V2 plugin's `shell` payload (V§6.4.2) gets the shaped view, with no `stderr` key.
#[test]
fn oc2_plugin_shell_output_is_shaped() {
    let e = env(true);
    let v = shaping::v2_shell_after("make", &colored(707));
    let r = resp(&run(&e, "opencode".parse::<Agent>().unwrap(), &v, &TrimOpts::default()));
    assert!(r["stdout"].as_str().unwrap().starts_with("[zygo shaped this output: color codes removed."), "{r}");
    assert!(r.get("stderr").is_none(), "{r}");
}

#[test]
fn shaper_panic_with_stderr_gives_size_view_of_raw_text() {
    // G2, O§7.10
    let e = env(true);
    let panic = TrimOpts { shape_panic: true, ..Default::default() };
    let so = colored(3532);
    let raw = format!("{so}[stderr]\nwarn\n");
    let r = resp(&run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("echo x"), &so, "warn\n"), &panic));
    assert_eq!(masked(&e, &r["stdout"].as_str().unwrap().to_string()), size_view_of(&raw, &raw));
    assert_eq!(r["stderr"], "");
    assert_eq!(stored(&e, &ids(&e)[0]), raw.as_bytes());
}

#[test]
fn empty_stdout_with_stderr_has_no_leading_newline() {
    // G3, O§7.2: no newline before `[stderr]` when stdout is empty
    let e = env(true);
    let se: String = (0..1000).map(|i| format!("warning {i:04}: unused\n")).collect();
    assert!(se.len() > 16384);
    let r = resp(&run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("echo x"), "", &se), &TrimOpts::default()));
    let raw = format!("[stderr]\n{se}");
    assert_eq!(stored(&e, &ids(&e)[0]), raw.as_bytes());
    assert_eq!(masked(&e, &r["stdout"].as_str().unwrap().to_string()), size_view_of(&raw, &raw));
    assert_eq!(r["stderr"], "");
}

/// 81 distinct plain lines whose §10.1 size view saves exactly `saving` bytes (one middle line is dropped).
fn size_saving_input(saving: usize) -> String {
    let head: String = (0..60).map(|i| format!("head {i:02}\n")).collect();
    let tail: String = (0..20).map(|i| format!("tail {i:02}\n")).collect();
    (1..4000).map(|m| format!("{head}{}\n{tail}", "m".repeat(m))).find(|t| t.len() as i64 - size_view_of(t, t).len() as i64 == saving as i64).unwrap()
}

#[test]
fn size_view_use_rule_boundary() {
    // G4, O§7.8 use rule on the size-view path (no step 1-4 applies)
    let raw = size_saving_input(255);
    let e = env_at(true, 100, 60, 20);
    assert_eq!(run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("echo x"), &raw, ""), &TrimOpts::default()), "");
    assert!(ids(&e).is_empty() && rows(&e).is_empty());
    let raw = size_saving_input(256);
    let got = run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("echo x"), &raw, ""), &TrimOpts::default());
    assert!(resp(&got)["stdout"].as_str().unwrap().contains("[zygo trimmed this output: 81 lines,"));
    let id = ids(&e)[0].clone();
    assert_eq!(rows(&e), [(raw.len() as i64, raw.len() as i64 - 256, Some(id), Some("other".to_string()), Some("size".to_string()))]);
}

#[test]
fn log_view_with_its_marker_fits_8_kib() {
    // O§7.7; O§8.2 row "diff, json, log": view ≤ 8 KiB, marker included (O§8.1)
    use zygo_results::shape::kind_view::kind_view;
    use zygo_results::view::{SHAPED_MARKER_ROOM, VIEW_CAP_BYTES};
    use zygo_results::Kind;
    let raw: String = (1..=1000).map(|i| format!("2026-11-25 10:00:00 ERROR line {i:05}\n")).collect();
    let marker = shaped_marker(&raw, "log errors kept", ZERO_ID);
    let full = kind_view(&raw, Kind::Log, VIEW_CAP_BYTES).unwrap().0;
    assert!(marker.len() + 1 + full.len() > VIEW_CAP_BYTES); // the old cap's kind view is within one marker length of 8 KiB
    let e = env(true);
    let out = run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("echo x"), &raw, ""), &TrimOpts::default());
    let view = masked(&e, resp(&out)["stdout"].as_str().unwrap());
    let kv = kind_view(&raw, Kind::Log, VIEW_CAP_BYTES - SHAPED_MARKER_ROOM).unwrap().0;
    assert_eq!(view, format!("{marker}\n{kv}"));
    assert!(view.len() <= VIEW_CAP_BYTES, "{}", view.len());
    let id = ids(&e)[0].clone();
    assert_eq!(rows(&e), [(raw.len() as i64, view.len() as i64, Some(id), Some("other".to_string()), Some("log".to_string()))]);
}

#[test]
fn diff_view_with_its_marker_fits_8_kib() {
    // O§7.7; O§8.2 row "diff, json, log": view ≤ 8 KiB, marker included (O§8.1)
    use zygo_results::shape::kind_view::kind_view;
    use zygo_results::view::{SHAPED_MARKER_ROOM, VIEW_CAP_BYTES};
    use zygo_results::Kind;
    // 300 git file sections of 66 bytes each: the view lists all 300 files, then shows whole sections up to the cap.
    let raw: String = (1..=300).map(|i| format!("diff --git a/f{i:03} b/f{i:03}\n--- a/f{i:03}\n+++ b/f{i:03}\n@@ -1 +1 @@\n-a\n+b\n")).collect();
    let marker = shaped_marker(&raw, "diff files listed", ZERO_ID);
    let full = kind_view(&raw, Kind::Diff, VIEW_CAP_BYTES).unwrap().0;
    assert!(marker.len() + 1 + full.len() > VIEW_CAP_BYTES); // the old cap's kind view is within one marker length of 8 KiB
    let e = env(true);
    let out = run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("echo x"), &raw, ""), &TrimOpts::default());
    let view = masked(&e, resp(&out)["stdout"].as_str().unwrap());
    let kv = kind_view(&raw, Kind::Diff, VIEW_CAP_BYTES - SHAPED_MARKER_ROOM).unwrap().0;
    assert_eq!(view, format!("{marker}\n{kv}"));
    assert!(view.len() <= VIEW_CAP_BYTES, "{}", view.len());
    let id = ids(&e)[0].clone();
    assert_eq!(rows(&e), [(raw.len() as i64, view.len() as i64, Some(id), Some("other".to_string()), Some("diff".to_string()))]);
}

#[test]
fn json_view_with_its_marker_fits_8_kib() {
    // O§7.7; O§8.2 row "diff, json, log": view ≤ 8 KiB, marker included (O§8.1)
    use zygo_results::shape::kind_view::kind_view;
    use zygo_results::view::{SHAPED_MARKER_ROOM, VIEW_CAP_BYTES};
    use zygo_results::Kind;
    // A pretty-printed array of 600 short lines: the view shows the outline, then raw lines up to the cap.
    let items: Vec<String> = (1..=600).map(|i| format!("  {{\"id\": {i}, \"name\": \"item {i:05}\"}}")).collect();
    let raw = format!("[\n{}\n]\n", items.join(",\n"));
    let marker = shaped_marker(&raw, "json outlined", ZERO_ID);
    let full = kind_view(&raw, Kind::Json, VIEW_CAP_BYTES).unwrap().0;
    assert!(marker.len() + 1 + full.len() > VIEW_CAP_BYTES); // the old cap's kind view is within one marker length of 8 KiB
    let e = env(true);
    let out = run(&e, "claude-code".parse::<Agent>().unwrap(), &bash(json!("echo x"), &raw, ""), &TrimOpts::default());
    let view = masked(&e, resp(&out)["stdout"].as_str().unwrap());
    let kv = kind_view(&raw, Kind::Json, VIEW_CAP_BYTES - SHAPED_MARKER_ROOM).unwrap().0;
    assert_eq!(view, format!("{marker}\n{kv}"));
    assert!(view.len() <= VIEW_CAP_BYTES, "{}", view.len());
    let id = ids(&e)[0].clone();
    assert_eq!(rows(&e), [(raw.len() as i64, view.len() as i64, Some(id), Some("other".to_string()), Some("json".to_string()))]);
}

type UntrimmedDbRow = (Option<String>, String, String, Option<String>, i64);

/// `(agent_id, tool, kind, command, bytes)` of each `untrimmed` row, by rowid.
fn untrimmed_rows(e: &Env) -> Vec<UntrimmedDbRow> {
    let c = rusqlite::Connection::open(&e.db).unwrap();
    let mut q = c.prepare("SELECT agent_id, tool, kind, command, bytes FROM untrimmed ORDER BY rowid").unwrap();
    q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).unwrap().map(Result::unwrap).collect()
}

#[test]
fn untrimmed_records_closed_list_commands_and_bytes_for_unshaped_calls() {
    let claude = "claude-code".parse::<Agent>().unwrap();

    // 1. Below threshold with no shaping savings + secret path/flag/output must never appear in usage.db.
    let e = env(true);
    let secret_out = "M /secret/path/file.rs\nSECRET_OUTPUT_MARKER\n";
    let out = run(&e, claude, &bash(json!("git status --short /secret/path/file.rs"), secret_out, ""), &TrimOpts::default());
    assert_eq!(out, "");

    // 2. Unknown program maps to closed-list "other".
    let out = run(&e, claude, &bash(json!("mycustombin --token=xyz /tmp/secret"), "ok\n", ""), &TrimOpts::default());
    assert_eq!(out, "");

    // 3. File printer below threshold maps to closed-list "cat".
    let out = run(&e, claude, &bash(json!("cat /etc/passwd"), "root:x:0:0\n", ""), &TrimOpts::default());
    assert_eq!(out, "");

    // 4. Savings below MIN_SAVING_BYTES (255 < 256) with cargo test.
    let small_saving = saving_input(255);
    let out = run(&e, claude, &bash(json!("cargo test -- --nocapture"), &small_saving, ""), &TrimOpts::default());
    assert_eq!(out, "");

    // 5. Bash with stderr on shape = true counts both streams when stderr_cleared is true.
    let out = run(&e, claude, &bash(json!("cargo check"), "checking\n", "warning: unused\n"), &TrimOpts::default());
    assert_eq!(out, "");

    // 6. Non-Bash hooked tools: Read, Grep (content + files_with_matches), Glob, WebFetch.
    let read_in = json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Read",
        "tool_input": {"file_path": "/repo/secret.rs"},
        "tool_response": {"type": "text", "file": {"filePath": "/repo/secret.rs", "content": "fn main() {}\n"}}
    });
    assert_eq!(run(&e, claude, &read_in, &TrimOpts::default()), "");

    let grep_content = json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Grep",
        "tool_input": {"pattern": "secret"},
        "tool_response": {"mode": "content", "content": "a.rs:1:hello\n"}
    });
    assert_eq!(run(&e, claude, &grep_content, &TrimOpts::default()), "");

    let grep_files = json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Grep",
        "tool_input": {"pattern": "secret"},
        "tool_response": {"mode": "files_with_matches", "filenames": ["src/a.rs", "src/b.rs"]}
    });
    assert_eq!(run(&e, claude, &grep_files, &TrimOpts::default()), "");

    let glob_in = json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Glob",
        "tool_input": {"pattern": "*.rs"},
        "tool_response": {"filenames": ["src/lib.rs"]}
    });
    assert_eq!(run(&e, claude, &glob_in, &TrimOpts::default()), "");

    let webfetch_in = json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "WebFetch",
        "tool_input": {"url": "https://example.com"},
        "tool_response": {"result": "page body"}
    });
    assert_eq!(run(&e, claude, &webfetch_in, &TrimOpts::default()), "");

    // 7. Subagent PostToolUse records agent_id.
    let mut sub = fixture("claude-code/hooks/PostToolUse-Bash-sub.json");
    sub["tool_input"]["command"] = json!("cargo clippy --all-targets");
    sub["tool_response"]["stdout"] = json!("done\n");
    sub["tool_response"]["stderr"] = json!("");
    let sub_agent = sub["agent_id"].as_str().unwrap().to_string();
    assert_eq!(run(&e, claude, &sub, &TrimOpts::default()), "");

    assert!(rows(&e).is_empty() && ids(&e).is_empty());
    let composed_len = "checking\n[stderr]\nwarning: unused\n".len() as i64;
    assert_eq!(
        untrimmed_rows(&e),
        vec![
            (None, "Bash".into(), "text".into(), Some("git status".into()), secret_out.len() as i64),
            (None, "Bash".into(), "text".into(), Some("other".into()), 3),
            (None, "Bash".into(), "text".into(), Some("cat".into()), 11),
            (None, "Bash".into(), "text".into(), Some("cargo test".into()), 2000),
            (None, "Bash".into(), "text".into(), Some("cargo check".into()), composed_len),
            (None, "Read".into(), "text".into(), None, 13),
            (None, "Grep".into(), "text".into(), None, 13),
            (None, "Grep".into(), "tree".into(), None, "src/a.rs\nsrc/b.rs".len() as i64),
            (None, "Glob".into(), "tree".into(), None, "src/lib.rs".len() as i64),
            (None, "WebFetch".into(), "text".into(), None, 9),
            (Some(sub_agent), "Bash".into(), "text".into(), Some("cargo clippy".into()), 5),
        ]
    );

    let db_lossy = String::from_utf8_lossy(&std::fs::read(&e.db).unwrap()).into_owned();
    for secret in [
        "/secret/path/file.rs",
        "SECRET_OUTPUT_MARKER",
        "mycustombin",
        "--token=xyz",
        "/etc/passwd",
        "--nocapture",
        "/repo/secret.rs",
        "fn main()",
        "--all-targets",
    ] {
        assert!(!db_lossy.contains(secret), "usage.db leaked {secret}");
    }

    // 8. Shaping turned off (shape = false) below threshold also records untrimmed.
    let e_off = env(false);
    assert_eq!(run(&e_off, claude, &bash(json!("cargo build --release"), "Finished dev\n", ""), &TrimOpts::default()), "");
    assert_eq!(untrimmed_rows(&e_off), vec![(None, "Bash".into(), "text".into(), Some("cargo build".into()), 13)]);
}

#[test]
fn untrimmed_skips_ineligible_calls_and_trimmed_calls() {
    let claude = "claude-code".parse::<Agent>().unwrap();
    let e = env(true);

    // PostToolUseFailure
    let fail = fixture("claude-code/hooks/PostToolUseFailure-Bash-output-main.json");
    assert_eq!(run(&e, claude, &fail, &TrimOpts::default()), "");

    // Non-hooked tool
    let write_tool = json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Write",
        "tool_input": {"file_path": "/a"},
        "tool_response": {"stdout": "ok"}
    });
    assert_eq!(run(&e, claude, &write_tool, &TrimOpts::default()), "");

    // Bash isImage: true
    let img = json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Bash",
        "tool_input": {"command": "echo x"},
        "tool_response": {"stdout": "png", "isImage": true}
    });
    assert_eq!(run(&e, claude, &img, &TrimOpts::default()), "");

    // Read non-text
    let read_img = fixture("claude-code/hooks/PostToolUse-Read-image-sub.json");
    assert_eq!(run(&e, claude, &read_img, &TrimOpts::default()), "");

    // Trimmed call (saving_input(256)) writes trims, not untrimmed.
    let shaped_out = run(&e, claude, &bash(json!("cargo test"), &saving_input(256), ""), &TrimOpts::default());
    assert!(!shaped_out.is_empty());
    assert_eq!(rows(&e).len(), 1);
    assert!(untrimmed_rows(&e).is_empty());

    // results = false toggle off writes neither trims nor untrimmed.
    let t = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(t.path().join("s"));
    dir.create().unwrap();
    SessionView { session: "sess-1".into(), agent: claude, results: false, shape: true, ..Default::default() }.save(&dir).unwrap();
    let db = t.path().join("usage.db");
    drop(zygo_usage::Store::open(&db).unwrap());
    let off_env = Env { _t: t, dir, db };
    assert_eq!(run(&off_env, claude, &bash(json!("git status"), "clean\n", ""), &TrimOpts::default()), "");
    assert!(rows(&off_env).is_empty() && untrimmed_rows(&off_env).is_empty());
}

#[test]
fn untrimmed_fails_open_when_db_missing_old_or_locked() {
    let claude = "claude-code".parse::<Agent>().unwrap();

    // Missing usage.db: no file created, no panic.
    let t = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(t.path().join("s"));
    dir.create().unwrap();
    SessionView { session: "sess-1".into(), agent: claude, results: true, shape: true, ..Default::default() }.save(&dir).unwrap();
    let missing_db = t.path().join("missing.db");
    let e_missing = Env { _t: t, dir, db: missing_db.clone() };
    assert_eq!(run(&e_missing, claude, &bash(json!("git status"), "clean\n", ""), &TrimOpts::default()), "");
    assert!(!missing_db.exists());

    // Old database without untrimmed table: fails open, does not create table.
    let e_old = env(true);
    {
        let c = rusqlite::Connection::open(&e_old.db).unwrap();
        c.execute_batch("DROP TABLE untrimmed").unwrap();
    }
    assert_eq!(run(&e_old, claude, &bash(json!("git status"), "clean\n", ""), &TrimOpts::default()), "");
    let has_tbl: bool = rusqlite::Connection::open(&e_old.db)
        .unwrap()
        .query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'untrimmed')", [], |r| r.get(0))
        .unwrap();
    assert!(!has_tbl);

    // Locked database past bound: fails open within bound.
    let e_locked = env(true);
    let lock = rusqlite::Connection::open(&e_locked.db).unwrap();
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let opts = TrimOpts { db_bound: std::time::Duration::from_millis(20), ..TrimOpts::default() };
    assert_eq!(run(&e_locked, claude, &bash(json!("git status"), "clean\n", ""), &opts), "");
    lock.execute_batch("ROLLBACK").unwrap();
    assert!(untrimmed_rows(&e_locked).is_empty());
}

#[test]
fn shaped_bash_writes_learn_meta_only_when_capture_active() {
    let claude = "claude-code".parse::<Agent>().unwrap();
    let noisy: String =
        (0..40).map(|i| format!("warning: line {i}\n")).collect::<Vec<_>>().join("") + "same repeated diagnostic line\n".repeat(60).as_str();
    let input = bash(json!("git status"), &format!("\x1b[32m{noisy}\x1b[0m"), "");

    // Capture off (default): no learn-state/shaped written.
    let e_off = env(true);
    let out_off = run(&e_off, claude, &input, &TrimOpts::default());
    assert!(!out_off.is_empty());
    assert!(!e_off.dir.root.join("learn-state").exists());

    // Capture on via SessionView: learn-state/shaped/<id>.json written with 0600, results/ still has only <id> and <id>.json.
    let e_on = env(true);
    SessionView { session: "sess-1".into(), agent: claude, results: true, shape: true, learn_capture: true, ..Default::default() }
        .save(&e_on.dir)
        .unwrap();
    let out_on = run(&e_on, claude, &input, &TrimOpts::default());
    assert!(!out_on.is_empty());
    let stored_ids = ids(&e_on);
    assert_eq!(stored_ids.len(), 1);
    assert_eq!(std::fs::read_dir(e_on.dir.results()).unwrap().count(), 2);
    let meta_path = e_on.dir.root.join("learn-state").join("shaped").join(format!("{}.json", stored_ids[0]));
    assert!(meta_path.is_file(), "expected shaped meta at {}", meta_path.display());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(e_on.dir.root.join("learn-state/shaped")).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::metadata(&meta_path).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let meta: Value = serde_json::from_slice(&std::fs::read(&meta_path).unwrap()).unwrap();
    assert_eq!(meta["session"], "sess-1");
    assert_eq!(meta["command"], "git status");
    assert_ne!(meta["shaper"], "size");
}

#[test]
fn custom_declarative_filter_shapes_trim_in_paths_and_skips_reuse_or_structured() {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use zygo_core::paths::Paths;
    use zygo_core::plugin_set::{ActivePlugin, ActiveSet};

    let claude = "claude-code".parse::<Agent>().unwrap();
    let t = tempfile::tempdir().unwrap();
    let home = t.path().to_path_buf();
    let paths = Paths {
        config_file: home.join("config.toml"),
        cache_dir: home.join("cache"),
        data_dir: home.join("data"),
        sessions_dir: home.join("cache/sessions"),
        marketplaces_dir: home.join("cache/marketplaces"),
        plugin_store: home.join("data/plugins"),
        approvals_file: home.join("data/approvals.toml"),
        usage_db: home.join("data/usage.db"),
    };
    std::fs::create_dir_all(&paths.data_dir).unwrap();
    zygo_usage::Store::open(&paths.usage_db).unwrap();

    let store_dir = trim::test_default_set::built_dir().join("zygo-shaping");
    let wasm = std::fs::read(store_dir.join("zygo/plugin.wasm")).expect("zygo-shaping built");
    let mut h = DefaultHasher::new();
    wasm.hash(&mut h);
    let digest = format!("{:016x}", h.finish());

    let custom_cfg = r#"
schema_version = 1

[filters.widget-cli]
commands = [{ program = "widget" }, { program = "cat" }]
confirm_summary = ["^Widget summary: .*$"]
hide_lines = ["^progress: .*$"]
note_label = "progress"
"#;

    let active = ActiveSet {
        set_id: "default".into(),
        plugins: vec![ActivePlugin {
            name: "zygo-shaping".into(),
            marketplace: "zygo-default-set".into(),
            version: "1.0.0".into(),
            digest,
            interface: 1,
            toggle: Some("results".into()),
            store_dir,
            config: custom_cfg.to_string(),
        }],
        toggles: vec!["results".into()],
    };

    let dir = SessionDir::new(paths.sessions_dir.join("s-custom"));
    dir.create().unwrap();
    SessionView { session: "s-custom".into(), agent: claude, results: true, shape: true, ..Default::default() }.save(&dir).unwrap();
    active.save(&dir).unwrap();

    let raw: String = (0..40).map(|i| format!("progress: processing item {i:03}\n")).collect::<String>() + "Widget summary: ok\n";
    let opts = TrimOpts::default();

    // Normal command: non-placed custom declarative filter runs after step 3 and shapes output.
    let input = serde_json::to_vec(&bash(json!("widget run"), &raw, "")).unwrap();
    let out = trim::trim_in_paths(&HookInput::parse(claude, &input).unwrap(), &dir, &paths, &opts).unwrap().to_stdout();
    assert!(!out.is_empty(), "expected shaped output for custom declarative filter");
    let stdout = resp(&out)["stdout"].as_str().unwrap().to_string();
    assert!(stdout.contains("[zygo shaped this output: widget-cli."), "{stdout}");
    assert!(stdout.contains("[zygo: 40 progress lines hidden]"), "{stdout}");
    assert!(stdout.contains("Widget summary: ok"), "{stdout}");

    // Structured output flag (D8): non-placed custom filter is skipped.
    let dir_s = SessionDir::new(paths.sessions_dir.join("s-custom-structured"));
    dir_s.create().unwrap();
    SessionView { session: "s-custom-structured".into(), agent: claude, results: true, shape: true, ..Default::default() }.save(&dir_s).unwrap();
    active.save(&dir_s).unwrap();
    let input_s = serde_json::to_vec(&bash(json!("widget --json"), &raw, "")).unwrap();
    let out_s = trim::trim_in_paths(&HookInput::parse(claude, &input_s).unwrap(), &dir_s, &paths, &opts).unwrap().to_stdout();
    if !out_s.is_empty() {
        let stdout_s = resp(&out_s)["stdout"].as_str().unwrap().to_string();
        assert!(!stdout_s.contains("widget-cli"), "{stdout_s}");
        assert!(!stdout_s.contains("progress lines hidden"), "{stdout_s}");
    }

    // Reuse command (`cat`, D8): non-placed custom filter is skipped.
    let dir_r = SessionDir::new(paths.sessions_dir.join("s-custom-reuse"));
    dir_r.create().unwrap();
    SessionView { session: "s-custom-reuse".into(), agent: claude, results: true, shape: true, ..Default::default() }.save(&dir_r).unwrap();
    active.save(&dir_r).unwrap();
    let input_r = serde_json::to_vec(&bash(json!("cat out.log"), &raw, "")).unwrap();
    let out_r = trim::trim_in_paths(&HookInput::parse(claude, &input_r).unwrap(), &dir_r, &paths, &opts).unwrap().to_stdout();
    if !out_r.is_empty() {
        let stdout_r = resp(&out_r)["stdout"].as_str().unwrap().to_string();
        assert!(!stdout_r.contains("widget-cli"), "{stdout_r}");
        assert!(!stdout_r.contains("progress lines hidden"), "{stdout_r}");
    }
}
