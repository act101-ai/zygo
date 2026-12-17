//! The MCP result tools record one read-back row per successful reply (OS-5; O§6.4, O§6.5 item 2, O§10, O§16 item 14).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::Connection;
use serde_json::json;
use zygo_mcp::tools::results::{tools_with, Readbacks};
use zygo_mcp::{Tool, ToolError};

const READ_IN: &str = "S-read";
const TRIM: &str = "S-trim";
type Row = (i64, String, String, String, String, i64); // ts, session, read_in, result_id, tool, bytes

struct Env {
    _t: tempfile::TempDir,
    dir: PathBuf,
    db: PathBuf,
}

/// `dir` = <tmp>/results; `db` = <tmp>/usage.db, created by the full `zygo_usage::Store::open`, as the launcher does.
fn env() -> Env {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("results");
    let db = t.path().join("usage.db");
    drop(zygo_usage::Store::open(&db).unwrap());
    Env { _t: t, dir, db }
}

fn tools(e: &Env, bound: Duration) -> Vec<Box<dyn Tool>> {
    tools_with(e.dir.clone(), Some(Readbacks::new(e.db.clone(), READ_IN.into(), bound)))
}

fn by_name<'a>(t: &'a [Box<dyn Tool>], n: &str) -> &'a dyn Tool {
    t.iter().find(|x| x.def().name == n).map(|b| b.as_ref()).unwrap_or_else(|| panic!("no tool {n}"))
}

fn call(t: &dyn Tool, args: serde_json::Value) -> Result<String, ToolError> {
    t.call(args).map(|v| v.as_str().expect("a string reply").to_string())
}

fn rows(db: &std::path::Path) -> Vec<Row> {
    let c = Connection::open(db).unwrap();
    let mut st = c.prepare("SELECT ts, session, read_in, result_id, tool, bytes FROM readbacks ORDER BY rowid").unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).unwrap().map(Result::unwrap).collect()
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

/// 500 lines `row {i} payload\n`, i = 1..=500.
fn text() -> String {
    (1..=500).map(|i| format!("row {i} payload\n")).collect()
}

#[test]
fn readback_view_writes_one_row_with_the_reply_bytes() {
    let e = env();
    let s = zygo_results::Store::put(&e.dir, "Bash", Some(TRIM), text().as_bytes()).unwrap();
    let t = tools(&e, zygo_usage::store::HOOK_DB_BOUND);
    let before = now();
    let reply = call(by_name(&t, "result_view"), json!({"id": s.id})).unwrap();
    let after = now();
    let first_400: Vec<String> = (1..=400).map(|i| format!("row {i} payload")).collect();
    assert_eq!(reply, first_400.join("\n"));
    let r = rows(&e.db);
    assert_eq!(r.len(), 1);
    assert!((before..=after).contains(&r[0].0), "{r:?}");
    assert_eq!((&r[0].1[..], &r[0].2[..], &r[0].3[..], &r[0].4[..], r[0].5), (TRIM, READ_IN, &s.id[..], "result_view", reply.len() as i64));
}

#[test]
fn readback_without_meta_session_takes_the_reading_session() {
    let e = env();
    let t = tools(&e, zygo_usage::store::HOOK_DB_BOUND);
    let s = zygo_results::Store::put(&e.dir, "Bash", None, text().as_bytes()).unwrap();
    let reply = call(by_name(&t, "result_view"), json!({"id": s.id, "lines": "61-120"})).unwrap();
    let want: Vec<String> = (61..=120).map(|i| format!("row {i} payload")).collect();
    assert_eq!(reply, want.join("\n"));
    let r = rows(&e.db);
    assert_eq!(r.len(), 1);
    assert_eq!((&r[0].1[..], &r[0].2[..], &r[0].3[..], &r[0].4[..], r[0].5), (READ_IN, READ_IN, &s.id[..], "result_view", reply.len() as i64));
}

#[test]
fn readback_search_and_tree_each_write_one_row() {
    let e = env();
    let t = tools(&e, zygo_usage::store::HOOK_DB_BOUND);
    let s = zygo_results::Store::put(&e.dir, "Bash", Some(TRIM), text().as_bytes()).unwrap();
    let j = zygo_results::Store::put(&e.dir, "Bash", Some(TRIM), br#"{"b":{"a":[1,2]}}"#).unwrap();
    let found = call(by_name(&t, "result_search"), json!({"id": s.id, "pattern": "row 7 "})).unwrap();
    assert_eq!(found, "6- row 6 payload\n7: row 7 payload\n8- row 8 payload");
    let tree = call(by_name(&t, "result_tree"), json!({"id": j.id})).unwrap();
    assert_eq!(tree, "b: object\n  a: array[2]");
    let r: Vec<(String, String, String, String, i64)> = rows(&e.db).into_iter().map(|r| (r.1, r.2, r.3, r.4, r.5)).collect();
    assert_eq!(
        r,
        [
            (TRIM.to_string(), READ_IN.to_string(), s.id.clone(), "result_search".to_string(), found.len() as i64),
            (TRIM.to_string(), READ_IN.to_string(), j.id.clone(), "result_tree".to_string(), 23),
        ]
    );
}

#[test]
fn readback_error_replies_write_no_row() {
    let e = env();
    let t = tools(&e, zygo_usage::store::HOOK_DB_BOUND);
    let s = zygo_results::Store::put(&e.dir, "Bash", Some(TRIM), b"a\nb\n").unwrap();
    let other = tempfile::tempdir().unwrap();
    let unknown = zygo_results::Store::put(other.path(), "Bash", None, b"x\n").unwrap().id; // a valid id, absent from e.dir
    let (v, se, tr) = (by_name(&t, "result_view"), by_name(&t, "result_search"), by_name(&t, "result_tree"));
    assert!(matches!(call(v, json!({"id": "../x"})), Err(ToolError::InvalidParams(_)))); // bad id
    assert!(matches!(call(v, json!({"id": unknown})), Err(ToolError::Failed(_)))); // unknown id
    assert!(matches!(call(tr, json!({"id": unknown})), Err(ToolError::Failed(_))));
    assert!(matches!(call(se, json!({"id": unknown, "pattern": "a"})), Err(ToolError::Failed(_))));
    for lines in ["0-5", "1-401", "abc"] {
        // bad range
        assert!(matches!(call(v, json!({"id": s.id, "lines": lines})), Err(ToolError::InvalidParams(_))), "{lines}");
    }
    assert!(matches!(call(se, json!({"id": s.id, "pattern": "("})), Err(ToolError::InvalidParams(_)))); // bad pattern
    assert!(matches!(call(se, json!({"id": s.id})), Err(ToolError::InvalidParams(_)))); // no pattern
    assert_eq!(rows(&e.db), Vec::<Row>::new());
    assert_eq!(call(v, json!({"id": s.id})).unwrap(), "a\nb"); // recording is on: a successful reply writes its row
    assert_eq!(rows(&e.db).len(), 1);
}

#[test]
fn readback_busy_store_keeps_the_reply_and_writes_no_row() {
    let e = env();
    let s = zygo_results::Store::put(&e.dir, "Bash", Some(TRIM), text().as_bytes()).unwrap();
    let t = tools(&e, Duration::ZERO);
    let raw = Connection::open(&e.db).unwrap();
    raw.execute_batch("BEGIN IMMEDIATE").unwrap(); // a second connection holds the write lock
    let locked = call(by_name(&t, "result_view"), json!({"id": s.id, "lines": "61-120"})).unwrap();
    assert!(matches!(call(by_name(&t, "result_view"), json!({"id": s.id, "lines": "0-5"})), Err(ToolError::InvalidParams(_))));
    assert_eq!(rows(&e.db).len(), 0); // WAL: a reader is not blocked by the held lock
    raw.execute_batch("ROLLBACK").unwrap();
    let free = call(by_name(&t, "result_view"), json!({"id": s.id, "lines": "61-120"})).unwrap();
    assert_eq!(locked, free); // byte-equal to the reply with no lock
    let r = rows(&e.db);
    assert_eq!(r.len(), 1); // only the reply after the lock ended
    assert_eq!(r[0].5, free.len() as i64);
}

#[test]
fn readback_missing_store_creates_nothing_and_opens_again_at_the_next_readback() {
    let t0 = tempfile::tempdir().unwrap();
    let dir = t0.path().join("results");
    let db = t0.path().join("data").join("usage.db");
    let s = zygo_results::Store::put(&dir, "Bash", Some(TRIM), b"a\nb\n").unwrap();
    let t = tools_with(dir, Some(Readbacks::new(db.clone(), READ_IN.into(), zygo_usage::store::HOOK_DB_BOUND)));
    assert_eq!(call(by_name(&t, "result_view"), json!({"id": s.id})).unwrap(), "a\nb");
    assert!(!t0.path().join("data").exists()); // no directory, no file
    drop(zygo_usage::Store::open(&db).unwrap());
    assert_eq!(call(by_name(&t, "result_view"), json!({"id": s.id})).unwrap(), "a\nb");
    let r = rows(&db);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].5, 3);
}

/// Runs the ignored test `child` of this binary in a new process with a scratch `HOME`, so `Paths::from_env` never
/// names the real usage store. `ZYGO_READBACKS_CHILD` names the child, so no other test of the new process does work.
fn run_child(child: &str) -> std::process::Output {
    let h = tempfile::tempdir().unwrap();
    std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", child, "--ignored", "--nocapture", "--test-threads=1"])
        .env("ZYGO_READBACKS_CHILD", child)
        .env("HOME", h.path())
        .env("LOCALAPPDATA", h.path())
        .env("APPDATA", h.path())
        .output()
        .unwrap()
}

/// True when the parent started this process for the child test `name`; false in every other run, `--include-ignored`
/// included.
fn is_child(name: &str) -> bool {
    std::env::var_os("ZYGO_READBACKS_CHILD").is_some_and(|v| v == name)
}

fn assert_child_passed(out: &std::process::Output) -> (String, String) {
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned());
    assert_eq!(out.status.code(), Some(0), "{stdout}\n{stderr}");
    assert!(stdout.contains("test result: ok. 1 passed"), "{stdout}");
    (stdout, stderr)
}

/// O§10 row "Usage store busy or broken (MCP read-back)": each failed read-back writes one stderr line.
#[test]
fn readback_store_busy_writes_one_stderr_line() {
    let (stdout, stderr) = assert_child_passed(&run_child("store_busy_child"));
    assert_eq!(stderr.matches("read-back not recorded").count(), 2, "{stderr}");
    assert!(!stdout.contains("read-back not recorded"), "{stdout}");
}

/// Child half of `readback_store_busy_writes_one_stderr_line`.
#[test]
#[ignore = "run by readback_store_busy_writes_one_stderr_line in a new process"]
fn store_busy_child() {
    if !is_child("store_busy_child") {
        return;
    }
    let e = env();
    let s = zygo_results::Store::put(&e.dir, "Bash", Some(TRIM), b"a\nb\n").unwrap();
    let t = tools(&e, Duration::ZERO);
    let raw = Connection::open(&e.db).unwrap();
    raw.execute_batch("BEGIN IMMEDIATE").unwrap(); // a second connection holds the write lock
    assert_eq!(call(by_name(&t, "result_view"), json!({"id": s.id})).unwrap(), "a\nb");
    assert_eq!(call(by_name(&t, "result_view"), json!({"id": s.id})).unwrap(), "a\nb");
    raw.execute_batch("ROLLBACK").unwrap();
    assert_eq!(rows(&e.db).len(), 0);
}

#[test]
fn tools_takes_the_session_view_and_the_home_usage_db() {
    assert_child_passed(&run_child("tools_child"));
}

/// Child half of `tools_takes_the_session_view_and_the_home_usage_db`.
#[test]
#[ignore = "run by tools_takes_the_session_view_and_the_home_usage_db in a new process"]
fn tools_child() {
    if !is_child("tools_child") {
        return;
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let db = zygo_core::paths::Paths::from_env().usage_db;
    assert!(db.starts_with(&home), "{}", db.display());
    drop(zygo_usage::Store::open(&db).unwrap());
    let sd = zygo_core::session_dir::SessionDir::new(home.join("s"));
    sd.create().unwrap();
    zygo_core::session_view::SessionView { session: "S-view".into(), ..Default::default() }.save(&sd).unwrap();
    let s = zygo_results::Store::put(&sd.results(), "Bash", Some(TRIM), b"a\nb\n").unwrap();
    let ctx = zygo_mcp::McpCtx {
        agent: "claude-code".parse::<zygo_core::Agent>().unwrap(),
        features: zygo_config::Features::default(),
        session_dir: Some(sd),
    };
    let t = zygo_mcp::tools::results::tools(&ctx);
    assert_eq!(call(by_name(&t, "result_view"), json!({"id": s.id})).unwrap(), "a\nb");
    let r = rows(&db);
    assert_eq!(r.len(), 1);
    assert_eq!((&r[0].1[..], &r[0].2[..], &r[0].3[..], &r[0].4[..], r[0].5), (TRIM, "S-view", &s.id[..], "result_view", 3));
}

#[test]
fn shaper_readback_capture() {
    assert_child_passed(&run_child("shaper_readback_capture_child"));
}

#[test]
#[ignore = "run by shaper_readback_capture in a new process"]
fn shaper_readback_capture_child() {
    if !is_child("shaper_readback_capture_child") {
        return;
    }
    use zygo_core::hook::{HookInput, HookOutput};
    use zygo_core::overrides::Overrides;
    use zygo_core::paths::Paths;
    use zygo_core::session_dir::SessionDir;
    use zygo_core::session_view::SessionView;
    use zygo_core::Agent;
    use zygo_redact::learn::{CliErrorKind, FrictionKind, LearnStore};
    use zygo_work::guards;
    use zygo_work::hooks::{self, HookCtx};

    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let paths = Paths::from_env();
    assert!(paths.learn_dir().starts_with(&home));
    drop(zygo_usage::Store::open(&paths.usage_db).unwrap());

    let repo = home.join("repo");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    let sd = SessionDir::new(home.join("sessions/S-cap"));
    sd.create().unwrap();

    let agent: Agent = "claude-code".parse().unwrap();
    let key = ["sk-", "ant-api03-", &"Ab1_".repeat(24)].concat();
    let store = LearnStore::new(paths.learn_dir());

    // 1. When learn.capture = false (default), nothing is written for cli_correction, guard_friction, or shaper_readback.
    SessionView {
        session: "S-cap".into(),
        agent,
        results: true,
        repo_root: Some(repo.display().to_string()),
        learn_capture: false,
        ..Default::default()
    }
    .save(&sd)
    .unwrap();

    let cfg_off = |_: &Path| None;
    let no_item = |_: &Path, _: &zygo_config::Merged| None;
    let warn = |_: &str| {};
    let ctx_hook = HookCtx {
        session_dir: &sd,
        session: "S-cap".into(),
        usage_db: paths.usage_db.clone(),
        now: 1_700_000_000,
        config: &cfg_off,
        item: &no_item,
        warn: &warn,
        temp_roots: vec![],
    };

    let fail_bash = HookInput::parse(
        agent,
        json!({
            "hook_event_name": "PostToolUseFailure",
            "tool_name": "Bash",
            "tool_input": { "command": "cargo test --bad-opt" },
            "error": "error: unexpected argument '--bad-opt' found",
            "cwd": repo,
        })
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    let ok_bash = HookInput::parse(
        agent,
        json!({
            "hook_event_name": "PostToolUse",
            "tool_name": "Bash",
            "tool_input": { "command": "cargo test --all" },
            "tool_response": { "stdout": "ok", "stderr": "" },
            "cwd": repo,
        })
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    assert_eq!(hooks::run_in(&fail_bash, &ctx_hook, &paths).unwrap(), HookOutput::None);
    assert_eq!(hooks::run_in(&ok_bash, &ctx_hook, &paths).unwrap(), HookOutput::None);

    let guard_deny = HookInput::parse(
        agent,
        json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Write",
            "tool_input": { "file_path": repo.join("a.txt"), "content": "[REDACTED:openai_key]" },
            "cwd": repo,
        })
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    let guard_ok = HookInput::parse(
        agent,
        json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": { "command": "cargo test" },
            "cwd": repo,
        })
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    let _ = guards::run_in(&guard_deny, &ctx_hook, &paths).unwrap();
    let _ = guards::run_in(&guard_ok, &ctx_hook, &paths).unwrap();

    let shaped = zygo_results::Store::put(&sd.results(), "Bash", Some("S-cap"), text().as_bytes()).unwrap();
    zygo_usage::Store::open(&paths.usage_db)
        .unwrap()
        .insert_trim(&zygo_usage::TrimRow {
            ts: 1_700_000_000,
            session: "S-cap".into(),
            agent_id: None,
            tool: "Bash".into(),
            kind: "text".into(),
            stored_bytes: 9000,
            view_bytes: 300,
            result_id: Some(shaped.id.clone()),
            command: Some("cargo".into()),
            shaper: Some("cargo-test".into()),
        })
        .unwrap();

    let mcp_ctx = zygo_mcp::McpCtx { agent, features: zygo_config::Features::default(), session_dir: Some(sd.clone()) };
    let t = zygo_mcp::tools::results::tools(&mcp_ctx);
    let _ = call(by_name(&t, "result_view"), json!({"id": shaped.id, "lines": "61-120"})).unwrap();
    assert!(store.read_all().unwrap().is_empty(), "learn.capture = false must write nothing");
    assert!(!paths.learn_dir().exists(), "learn dir must not be created when capture is false");

    // 2. Overrides::learn_capture = Some(true) enables capture over SessionView::learn_capture = false.
    Overrides { learn_capture: Some(true), ..Default::default() }.save(&sd).unwrap();

    // 2a. cli_correction without intervening edit, with secret redaction.
    let fail_secret = HookInput::parse(
        agent,
        json!({
            "hook_event_name": "PostToolUseFailure",
            "tool_name": "Bash",
            "tool_input": { "command": format!("curl -H {key} --bad-flag https://example.com") },
            "error": "unknown flag --bad-flag",
            "cwd": repo,
        })
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    let ok_secret = HookInput::parse(
        agent,
        json!({
            "hook_event_name": "PostToolUse",
            "tool_name": "Bash",
            "tool_input": { "command": format!("curl -H {key} https://example.com") },
            "tool_response": { "stdout": "ok", "stderr": "" },
            "cwd": repo,
        })
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    hooks::run_in(&fail_secret, &ctx_hook, &paths).unwrap();
    hooks::run_in(&ok_secret, &ctx_hook, &paths).unwrap();

    // 2b. Intervening Edit suppresses cli_correction.
    let edit = HookInput::parse(
        agent,
        json!({
            "hook_event_name": "PostToolUse",
            "tool_name": "Edit",
            "tool_input": { "file_path": repo.join("src/lib.rs"), "old_string": "a", "new_string": "b" },
            "tool_response": {},
            "cwd": repo,
        })
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    hooks::run_in(&fail_bash, &ctx_hook, &paths).unwrap();
    hooks::run_in(&edit, &ctx_hook, &paths).unwrap();
    hooks::run_in(&ok_bash, &ctx_hook, &paths).unwrap();

    // 2c. guard_friction at enforce followed by accepted Bash command.
    let _ = guards::run_in(&guard_deny, &ctx_hook, &paths).unwrap();
    let _ = guards::run_in(&guard_ok, &ctx_hook, &paths).unwrap();

    // 2d. immediate shaper_readback on shaped Bash result (result_view + result_search with secret in pattern).
    let _ = call(by_name(&t, "result_view"), json!({"id": shaped.id, "lines": "61-120"})).unwrap();
    let _ = call(by_name(&t, "result_search"), json!({"id": shaped.id, "pattern": format!("row 7|{key}")})).unwrap();

    let events = store.read_all().unwrap();
    assert_eq!(events.len(), 4, "expected cli_correction + guard_friction + 2 shaper_readback, got {events:?}");

    // Verify 0600 permissions on Unix.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(paths.learn_dir()).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::metadata(store.session_file("S-cap").unwrap()).unwrap().permissions().mode() & 0o777, 0o600);
    }

    let raw_jsonl = std::fs::read_to_string(store.session_file("S-cap").unwrap()).unwrap();
    assert!(!raw_jsonl.contains(&key), "raw secret must never be written: {raw_jsonl}");

    assert!(matches!(
        &events[0].kind,
        FrictionKind::CliCorrection {
            program,
            failed_command,
            succeeded_command,
            error_kind: CliErrorKind::UnknownFlag,
        } if program == "curl"
            && failed_command.contains("[REDACTED:anthropic_api_key]")
            && succeeded_command.contains("[REDACTED:anthropic_api_key]")
    ));
    assert!(matches!(
        &events[1].kind,
        FrictionKind::GuardFriction { guard, level, tool, next_category: Some(next), .. }
            if guard == "redaction" && level == "enforce" && tool == "Write" && next == "bash:cargo"
    ));
    assert!(matches!(
        &events[2].kind,
        FrictionKind::ShaperReadback { command, shaper, tool, pattern: None, range_kind: Some(rk) }
            if command == "cargo" && shaper == "cargo-test" && tool == "result_view" && rk == "middle"
    ));
    assert!(matches!(
        &events[3].kind,
        FrictionKind::ShaperReadback { command, shaper, tool, pattern: Some(pat), range_kind: None }
            if command == "cargo" && shaper == "cargo-test" && tool == "result_search" && pat.contains("[REDACTED:anthropic_api_key]")
    ));

    // 3. Overrides::learn_capture = Some(false) overrides SessionView::learn_capture = true.
    SessionView {
        session: "S-cap".into(),
        agent,
        results: true,
        repo_root: Some(repo.display().to_string()),
        learn_capture: true,
        ..Default::default()
    }
    .save(&sd)
    .unwrap();
    Overrides { learn_capture: Some(false), ..Default::default() }.save(&sd).unwrap();
    let _ = call(by_name(&t, "result_view"), json!({"id": shaped.id, "lines": "1-10"})).unwrap();
    assert_eq!(store.read_all().unwrap().len(), 4, "override false must block capture");

    // 4. Team lock [learn] capture = false prevents Overrides::learn_capture = Some(true) from enabling capture.
    Overrides { learn_capture: Some(true), ..Default::default() }.save(&sd).unwrap();
    std::fs::write(sd.root.join("team.toml"), "[learn]\ncapture = false\n").unwrap();
    let _ = call(by_name(&t, "result_view"), json!({"id": shaped.id, "lines": "1-10"})).unwrap();
    assert_eq!(store.read_all().unwrap().len(), 4, "team lock must block capture");
    std::fs::remove_file(sd.root.join("team.toml")).unwrap();

    // 5. Shaper readback exclusions: result_tree, non-Bash, size-only shaper, and cross-session readbacks write nothing.
    let _ = call(by_name(&t, "result_tree"), json!({"id": shaped.id})).unwrap();
    let read_res = zygo_results::Store::put(&sd.results(), "Read", Some("S-cap"), text().as_bytes()).unwrap();
    zygo_usage::Store::open(&paths.usage_db)
        .unwrap()
        .insert_trim(&zygo_usage::TrimRow {
            ts: 1_700_000_001,
            session: "S-cap".into(),
            agent_id: None,
            tool: "Read".into(),
            kind: "text".into(),
            stored_bytes: 9000,
            view_bytes: 300,
            result_id: Some(read_res.id.clone()),
            command: None,
            shaper: Some("size".into()),
        })
        .unwrap();
    let _ = call(by_name(&t, "result_view"), json!({"id": read_res.id, "lines": "1-10"})).unwrap();

    let size_bash = zygo_results::Store::put(&sd.results(), "Bash", Some("S-cap"), text().as_bytes()).unwrap();
    zygo_usage::Store::open(&paths.usage_db)
        .unwrap()
        .insert_trim(&zygo_usage::TrimRow {
            ts: 1_700_000_002,
            session: "S-cap".into(),
            agent_id: None,
            tool: "Bash".into(),
            kind: "text".into(),
            stored_bytes: 9000,
            view_bytes: 300,
            result_id: Some(size_bash.id.clone()),
            command: Some("cat".into()),
            shaper: Some("size".into()),
        })
        .unwrap();
    let _ = call(by_name(&t, "result_view"), json!({"id": size_bash.id, "lines": "1-10"})).unwrap();

    let other_ses = zygo_results::Store::put(&sd.results(), "Bash", Some("S-other"), text().as_bytes()).unwrap();
    zygo_usage::Store::open(&paths.usage_db)
        .unwrap()
        .insert_trim(&zygo_usage::TrimRow {
            ts: 1_700_000_003,
            session: "S-other".into(),
            agent_id: None,
            tool: "Bash".into(),
            kind: "text".into(),
            stored_bytes: 9000,
            view_bytes: 300,
            result_id: Some(other_ses.id.clone()),
            command: Some("cargo".into()),
            shaper: Some("cargo-test".into()),
        })
        .unwrap();
    let _ = call(by_name(&t, "result_view"), json!({"id": other_ses.id, "lines": "1-10"})).unwrap();
    assert_eq!(store.read_all().unwrap().len(), 4);

    // 6. Head and tail range_kind classification on shaped Bash result.
    let _ = call(by_name(&t, "result_view"), json!({"id": shaped.id, "lines": "1-10"})).unwrap();
    let _ = call(by_name(&t, "result_view"), json!({"id": shaped.id, "lines": "450-500"})).unwrap();
    let all = store.read_all().unwrap();
    assert_eq!(all.len(), 6);
    assert!(matches!(&all[4].kind, FrictionKind::ShaperReadback { range_kind: Some(rk), .. } if rk == "head"));
    assert!(matches!(&all[5].kind, FrictionKind::ShaperReadback { range_kind: Some(rk), .. } if rk == "tail"));
}

#[test]
fn shaper_readback_capture_seams_and_secret_block() {
    use zygo_config::{Action, RedactionConfig, RedactionPattern};
    use zygo_core::paths::Paths;
    use zygo_core::session_dir::SessionDir;
    use zygo_core::session_view::SessionView;
    use zygo_core::Agent;
    use zygo_mcp::tools::results::{record_shaper_readback, tools_with, Readbacks};
    use zygo_redact::learn::{FrictionKind, LearnStore};
    use zygo_work::guards::record_guard_friction;
    use zygo_work::hooks::{self, HookCtx};

    let tmp = tempfile::tempdir().unwrap();
    let sd = SessionDir::new(tmp.path().join("sessions/S-seam"));
    sd.create().unwrap();
    let learn_dir = tmp.path().join("learn");
    let db = tmp.path().join("usage.db");
    drop(zygo_usage::Store::open(&db).unwrap());

    let agent: Agent = "claude-code".parse().unwrap();
    SessionView { session: "S-seam".into(), agent, results: true, learn_capture: true, ..Default::default() }.save(&sd).unwrap();

    // Direct learn-state/shaped/<id>.json seam works without usage_db.
    let s = zygo_results::Store::put(&sd.results(), "Bash", Some("S-seam"), text().as_bytes()).unwrap();
    let shaped_dir = sd.root.join("learn-state").join("shaped");
    std::fs::create_dir_all(&shaped_dir).unwrap();
    std::fs::write(
        shaped_dir.join(format!("{}.json", s.id)),
        json!({"session": "S-seam", "command": "pytest", "shaper": "pytest", "ts": 100}).to_string(),
    )
    .unwrap();
    assert!(record_shaper_readback(&sd, &learn_dir, None, "S-seam", &s, "result_view", None, Some("head")).unwrap());

    // tools_with + Readbacks::with_learn + with_redaction drops entries on secret Block match.
    let mut cfg = RedactionConfig { pattern: zygo_config::builtin_patterns(), ..Default::default() };
    cfg.pattern.push(RedactionPattern {
        id: "tracer_block".into(),
        pattern: "TRACERBLOCK_[0-9]{6}".into(),
        action: Action::Block,
        description: String::new(),
    });
    let rb = Readbacks::new(db.clone(), "S-seam".into(), zygo_usage::store::HOOK_DB_BOUND)
        .with_learn(sd.clone(), learn_dir.clone())
        .with_redaction(cfg.clone());
    let tools = tools_with(sd.results(), Some(rb));
    let blk = format!("TRACERBLOCK_{}", 123456);
    let _ = call(by_name(&tools, "result_search"), json!({"id": s.id, "pattern": blk})).unwrap();
    let events = LearnStore::new(&learn_dir).read_all().unwrap();
    assert_eq!(events.len(), 1, "secret block match must drop shaper_readback entry");
    assert!(matches!(&events[0].kind, FrictionKind::ShaperReadback { command, shaper, .. } if command == "pytest" && shaper == "pytest"));

    // record_guard_friction ignores "monitor" and records "notify".
    assert!(!record_guard_friction(&sd, &learn_dir, "S-seam", None, 10, "output", "monitor", "Bash", "msg", None).unwrap());
    assert!(record_guard_friction(&sd, &learn_dir, "S-seam", None, 11, "output", "notify", "Bash", "msg", Some("result_search")).unwrap());
    assert_eq!(LearnStore::new(&learn_dir).read_all().unwrap().len(), 2);

    // Identical retried command or checkout tree change suppresses cli_correction; block secret in command drops it.
    let paths = Paths {
        config_file: tmp.path().join("config.toml"),
        cache_dir: tmp.path().join("cache"),
        data_dir: tmp.path().join("data"),
        sessions_dir: tmp.path().join("sessions"),
        marketplaces_dir: tmp.path().join("marketplaces"),
        plugin_store: tmp.path().join("plugins"),
        approvals_file: tmp.path().join("approvals.toml"),
        usage_db: db,
    };
    let block_cfg = |_cwd: &Path| {
        let mut m = zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }).unwrap();
        m.config.redaction = cfg.clone();
        Some(m)
    };
    let no_item = |_: &Path, _: &zygo_config::Merged| None;
    let warn = |_: &str| {};
    let ctx = HookCtx {
        session_dir: &sd,
        session: "S-seam".into(),
        usage_db: paths.usage_db.clone(),
        now: 12,
        config: &block_cfg,
        item: &no_item,
        warn: &warn,
        temp_roots: vec![],
    };

    let mk_bash = |ev: &str, cmd: String, err: Option<&str>| {
        let mut v = json!({
            "hook_event_name": ev,
            "tool_name": "Bash",
            "tool_input": { "command": cmd },
            "cwd": tmp.path(),
        });
        if let Some(e) = err {
            v["error"] = json!(e);
        } else {
            v["tool_response"] = json!({"stdout": "ok", "stderr": ""});
        }
        zygo_core::hook::HookInput::parse(agent, v.to_string().as_bytes()).unwrap()
    };

    // Identical retry -> no cli_correction.
    hooks::record_cli_correction(&mk_bash("PostToolUseFailure", "cargo check --bad".into(), Some("unknown flag")), &ctx, &paths).unwrap();
    hooks::record_cli_correction(&mk_bash("PostToolUse", "cargo check --bad".into(), None), &ctx, &paths).unwrap();

    // Checkout tree change -> clears pending, no cli_correction.
    hooks::record_cli_correction(&mk_bash("PostToolUseFailure", "cargo test --bad".into(), Some("unknown flag")), &ctx, &paths).unwrap();
    hooks::record_cli_correction(&mk_bash("PostToolUse", "rm temp.txt".into(), None), &ctx, &paths).unwrap();
    hooks::record_cli_correction(&mk_bash("PostToolUse", "cargo test".into(), None), &ctx, &paths).unwrap();

    // Block secret in failed or succeeded command -> dropped.
    hooks::record_cli_correction(&mk_bash("PostToolUseFailure", format!("curl {blk}"), Some("bad")), &ctx, &paths).unwrap();
    hooks::record_cli_correction(&mk_bash("PostToolUse", "curl --version".into(), None), &ctx, &paths).unwrap();

    assert_eq!(LearnStore::new(paths.learn_dir()).read_all().unwrap().len(), 0);
}

#[test]
fn fail_closed_and_custom_redaction_on_learn_capture() {
    assert_child_passed(&run_child("fail_closed_and_custom_redaction_on_learn_capture_child"));
}

#[test]
#[ignore = "run by fail_closed_and_custom_redaction_on_learn_capture in a new process"]
fn fail_closed_and_custom_redaction_on_learn_capture_child() {
    if !is_child("fail_closed_and_custom_redaction_on_learn_capture_child") {
        return;
    }
    use zygo_core::hook::HookInput;
    use zygo_core::paths::Paths;
    use zygo_core::session_dir::SessionDir;
    use zygo_core::session_view::SessionView;
    use zygo_core::Agent;
    use zygo_mcp::tools::results::{record_shaper_readback, tools as mcp_tools};
    use zygo_redact::learn::{FrictionKind, LearnStore};
    use zygo_work::guards::record_guard_friction;
    use zygo_work::hooks::{self, HookCtx};

    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let paths = Paths::from_env();
    assert!(paths.config_file.starts_with(&home));
    std::fs::create_dir_all(paths.config_file.parent().unwrap()).unwrap();
    drop(zygo_usage::Store::open(&paths.usage_db).unwrap());

    let sd = SessionDir::new(paths.sessions_dir.join("S-custom-red"));
    sd.create().unwrap();
    let agent: Agent = "claude-code".parse().unwrap();
    SessionView { session: "S-custom-red".into(), agent, results: true, learn_capture: true, ..Default::default() }.save(&sd).unwrap();

    let s = zygo_results::Store::put(&sd.results(), "Bash", Some("S-custom-red"), b"CORPRED_111\nline two\n").unwrap();
    let shaped_dir = sd.root.join("learn-state").join("shaped");
    std::fs::create_dir_all(&shaped_dir).unwrap();
    std::fs::write(
        shaped_dir.join(format!("{}.json", s.id)),
        json!({"session": "S-custom-red", "command": "pytest", "shaper": "pytest", "ts": 100}).to_string(),
    )
    .unwrap();

    // 1. Custom [[redaction.pattern]] rules (block + redact) apply to direct callers & tools()!
    std::fs::write(
        &paths.config_file,
        r#"
[[redaction.pattern]]
id = "corp_blk"
pattern = "CORPBLK_[0-9]+"
action = "block"

[[redaction.pattern]]
id = "corp_red"
pattern = "CORPRED_[0-9]+"
action = "redact"
"#,
    )
    .unwrap();

    let blk_tok = format!("CORPBLK_{}", 999);
    let red_tok = format!("CORPRED_{}", 111);
    assert!(!record_guard_friction(&sd, &paths.learn_dir(), "S-custom-red", None, 10, "output", "notify", "Bash", &blk_tok, None).unwrap());
    assert!(record_guard_friction(&sd, &paths.learn_dir(), "S-custom-red", None, 11, "output", "notify", "Bash", &red_tok, None).unwrap());

    assert!(!record_shaper_readback(&sd, &paths.learn_dir(), None, "S-custom-red", &s, "result_search", Some(&blk_tok), None).unwrap());
    assert!(record_shaper_readback(&sd, &paths.learn_dir(), None, "S-custom-red", &s, "result_search", Some(&red_tok), None).unwrap());

    let ctx_mcp = zygo_mcp::McpCtx { agent, features: zygo_config::Features::default(), session_dir: Some(sd.clone()) };
    let t = mcp_tools(&ctx_mcp);
    let _ = call(by_name(&t, "result_search"), json!({"id": s.id, "pattern": blk_tok})).unwrap();

    let store = LearnStore::new(paths.learn_dir());
    let events = store.read_all().unwrap();
    assert_eq!(events.len(), 2, "expected only redacted events, not blocked ones: {events:?}");
    assert!(matches!(&events[0].kind, FrictionKind::GuardFriction { summary, .. } if summary == "[REDACTED:corp_red]"));
    assert!(matches!(&events[1].kind, FrictionKind::ShaperReadback { pattern: Some(p), .. } if p == "[REDACTED:corp_red]"));

    // 2. Malformed config.toml -> all capture paths fail closed without dropping MCP read result.
    std::fs::write(&paths.config_file, "[redaction\n").unwrap();
    assert!(!record_guard_friction(&sd, &paths.learn_dir(), "S-custom-red", None, 12, "output", "notify", "Bash", "clean summary", None).unwrap());
    assert!(!record_shaper_readback(&sd, &paths.learn_dir(), None, "S-custom-red", &s, "result_view", None, Some("head")).unwrap());

    let t_broken = mcp_tools(&ctx_mcp);
    assert_eq!(call(by_name(&t_broken, "result_view"), json!({"id": s.id})).unwrap(), "CORPRED_111\nline two");

    let no_cfg = |_: &Path| None;
    let no_item = |_: &Path, _: &zygo_config::Merged| None;
    let warn = |_: &str| {};
    let ctx_hook = HookCtx {
        session_dir: &sd,
        session: "S-custom-red".into(),
        usage_db: paths.usage_db.clone(),
        now: 13,
        config: &no_cfg,
        item: &no_item,
        warn: &warn,
        temp_roots: vec![],
    };
    let cli_dir = sd.root.join("learn-state/cli");
    std::fs::create_dir_all(&cli_dir).unwrap();
    std::fs::write(cli_dir.join("claude-code.json"), r#"{"command":"cargo check --bad","error_text":"unexpected argument"}"#).unwrap();
    let ok_bash = HookInput::parse(
        agent,
        json!({"hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_input": {"command": "cargo check"}, "tool_response": {"stdout": "ok", "stderr": ""}, "cwd": home})
            .to_string()
            .as_bytes(),
    )
    .unwrap();
    assert!(!hooks::record_cli_correction(&ok_bash, &ctx_hook, &paths).unwrap());
    assert_eq!(store.read_all().unwrap().len(), 2);

    // 3. Valid config.toml + invalid-schema team.toml -> fail closed across MCP & work callers.
    std::fs::write(&paths.config_file, "[learn]\ncapture = true\n").unwrap();
    std::fs::write(sd.root.join("team.toml"), "[features.redaction]\nsecrets = \"not-a-bool\"\n").unwrap();
    assert!(!record_guard_friction(&sd, &paths.learn_dir(), "S-custom-red", None, 14, "output", "notify", "Bash", "clean summary", None).unwrap());
    assert!(!record_shaper_readback(&sd, &paths.learn_dir(), None, "S-custom-red", &s, "result_view", None, Some("head")).unwrap());
    let t_team_bad = mcp_tools(&ctx_mcp);
    assert_eq!(call(by_name(&t_team_bad, "result_view"), json!({"id": s.id})).unwrap(), "CORPRED_111\nline two");
    assert_eq!(store.read_all().unwrap().len(), 2);
}
