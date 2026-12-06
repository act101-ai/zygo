//! The hook `work` of the plugin (PH-24) on the build machine: the code of `crates/zygo-work/src/hooks.rs` with the
//! facts of the core's work seam.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use zygo_work::fold::WorkUnitRow;
use zygo_work::hook::{self, Ctx, Facts, Item, STATUS_LEAD_ONLY, VERDICT_LEAD_ONLY};

struct Rig {
    _t: tempfile::TempDir,
    work: PathBuf,
    rows: RefCell<Vec<WorkUnitRow>>,
}

fn rig() -> Rig {
    let t = tempfile::tempdir().unwrap();
    let work = t.path().join("work");
    Rig { _t: t, work, rows: RefCell::new(Vec::new()) }
}

fn levels(claims: &str) -> BTreeMap<String, String> {
    BTreeMap::from([("claims".to_string(), claims.to_string()), ("scope".to_string(), "notify".to_string())])
}

/// The reply of one call with `facts` at `now`.
fn call(r: &Rig, facts: Facts, now: i64, payload: Value) -> Value {
    let write_row = |row: &WorkUnitRow| {
        r.rows.borrow_mut().push(row.clone());
        Ok(())
    };
    let canonical = |p: &Path| p.canonicalize().ok();
    let exists = |p: &Path| p.exists();
    let ctx = Ctx {
        work_dir: r.work.clone(),
        facts,
        now,
        write_row: &write_row,
        canonical: &canonical,
        exists: &exists,
        warnings: RefCell::new(Vec::new()),
    };
    let text = hook::run(&payload.to_string(), &ctx);
    serde_json::from_str(&text).unwrap_or_else(|_| json!({"error": text}))
}

fn facts(cli: Option<&str>, levels: Option<BTreeMap<String, String>>) -> Facts {
    Facts { cli_event: cli.map(String::from), client: "claude-code".into(), session: "S1".into(), levels, item: None, now: None }
}

const SUB: &str = "a1";

fn begin_payload(agent: Option<&str>, args: Value) -> Value {
    let mut v = json!({"hook_event_name": "PreToolUse", "tool_name": "mcp__zygo__work_begin", "tool_input": args, "cwd": "/tmp"});
    if let Some(a) = agent {
        v["agent_id"] = json!(a);
        v["agent_type"] = json!("zygo-code");
    }
    v
}

/// §13.3, SL§6.7: `work_verdict` and `plan_status` are for the lead only; the lead's call gets no reply.
#[test]
fn verdict_and_status_refuse_a_subagent_only() {
    let r = rig();
    for (cli, text) in [("verdict", VERDICT_LEAD_ONLY), ("status", STATUS_LEAD_ONLY)] {
        let sub = call(&r, facts(Some(cli), None), 1, json!({"hook_event_name": "PreToolUse", "agent_id": SUB}));
        assert_eq!(sub["reply"]["hookSpecificOutput"]["permissionDecision"], "deny");
        assert_eq!(sub["reply"]["hookSpecificOutput"]["permissionDecisionReason"], text);
        let lead = call(&r, facts(Some(cli), None), 1, json!({"hook_event_name": "PreToolUse"}));
        assert_eq!(lead["reply"], Value::Null);
    }
}

/// §13.3: `begin` opens the unit with the item's hints and the levels line; an edit, a passing check and the stop fold
/// the row; the claims guard is quiet when the check ran after the last edit.
#[test]
fn begin_calls_and_stop_fold_the_row() {
    let r = rig();
    let mut f = facts(Some("begin"), Some(levels("enforce")));
    f.item = Some(Item { unit: "beads:bd-a1b2".into(), check_hint: Some("cargo test".into()), files_hint: vec!["src/a.rs".into()] });
    let out = call(&r, f, 100, begin_payload(Some(SUB), json!({"unit": "beads:bd-a1b2", "round": 1})));
    assert_eq!(out, json!({"reply": null, "warn": []}));
    let begin: Value = serde_json::from_slice(&std::fs::read(r.work.join(format!("{SUB}.begin.json"))).unwrap()).unwrap();
    assert_eq!(begin["check"], "cargo test");
    assert_eq!(begin["files"], json!(["src/a.rs"]));
    let edit =
        json!({"hook_event_name": "PostToolUse", "tool_name": "Edit", "tool_input": {"file_path": "/tmp/x.rs"}, "agent_id": SUB, "cwd": "/tmp"});
    call(&r, facts(None, None), 101, edit);
    let check =
        json!({"hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_input": {"command": "cargo test"}, "agent_id": SUB, "cwd": "/tmp"});
    call(&r, facts(None, None), 102, check);
    let stop = json!({"hook_event_name": "SubagentStop", "agent_id": SUB, "agent_type": "zygo-code", "cwd": "/tmp"});
    let out = call(&r, facts(None, Some(levels("enforce"))), 103, stop);
    assert_eq!(out["reply"], Value::Null);
    let rows = r.rows.borrow();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].tool_calls, rows[0].check_ran, rows[0].check_passed, rows[0].ended_at), (2, true, true, Some(103)));
    assert_eq!(rows[0].levels, levels("enforce"));
    assert_eq!(rows[0].session, "S1");
}

/// §13.4 claims: an edit with no check after it blocks the stop once at `enforce`; the guard line is in the log.
#[test]
fn claims_block_a_stop_with_no_check_after_the_last_edit() {
    let r = rig();
    call(
        &r,
        facts(Some("begin"), Some(levels("enforce"))),
        100,
        begin_payload(Some(SUB), json!({"unit": "beads:bd-a1b2", "round": 1, "check": "cargo test -p demo"})),
    );
    let edit =
        json!({"hook_event_name": "PostToolUse", "tool_name": "Write", "tool_input": {"file_path": "/tmp/y.rs"}, "agent_id": SUB, "cwd": "/tmp"});
    call(&r, facts(None, None), 101, edit);
    let stop = json!({"hook_event_name": "SubagentStop", "agent_id": SUB, "agent_type": "zygo-code", "cwd": "/tmp"});
    let out = call(&r, facts(None, Some(levels("enforce"))), 102, stop.clone());
    assert_eq!(out["reply"]["decision"], "block");
    assert!(out["reply"]["reason"].as_str().unwrap().contains("`cargo test -p demo`"));
    let again = call(&r, facts(None, Some(levels("enforce"))), 103, stop);
    assert_eq!(again["reply"], Value::Null, "G6: continue once");
    let log = std::fs::read_to_string(r.work.join(format!("{SUB}.jsonl"))).unwrap();
    assert!(log.contains(r#""t":"guard","guard":"claims","level":"enforce""#));
}

/// C6: arguments that do not parse are the error of the call, with no output.
#[test]
fn bad_begin_arguments_are_the_error_of_the_call() {
    let r = rig();
    let out = call(&r, facts(Some("begin"), None), 1, begin_payload(None, json!({"unit": "x", "round": 1})));
    assert!(out["error"].as_str().unwrap().starts_with("\nwork_begin: `unit` must be"), "{out}");
}
