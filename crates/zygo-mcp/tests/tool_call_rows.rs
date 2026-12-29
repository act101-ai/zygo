//! The MCP server writes one `tool_calls` row for each `tools/call` of a declared tool (HC-11; HC§6.9, HC§6.12,
//! HC§6.13, HC-C3, HC-C5, HC-C6; acceptance items 20 and 26).
//!
//! No test measures elapsed time (item 26). The latency comes from an injected `mono_ms` that steps by 21 at each
//! read, so a row's `latency_ms` is 21. The busy tests hold a write lock for the whole call and assert bytes and
//! counts only (HC-C5).

use std::cell::Cell;
use std::io::Write;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::{json, Value};
use zygo_core::module::{declared, Contribution, Module};
use zygo_core::Agent;
use zygo_mcp::server::serve;
use zygo_mcp::{serve_recorded, Clock, Tool, ToolCalls, ToolDef, ToolError};
use zygo_usage::store::HOOK_DB_BOUND;

const SESSION: &str = "S-tc";
const WALL: i64 = 1_800_000_000;
const STEP: u64 = 21;

type Row = (i64, String, String, String, i64, i64); // ts, session, module, tool, ok, latency_ms

thread_local!(static TICK: Cell<u64> = const { Cell::new(1_000) });

fn wall() -> i64 {
    WALL
}

/// Gives the tick, then adds `STEP`: any two reads in sequence differ by `STEP`.
fn mono() -> u64 {
    TICK.with(|t| {
        let v = t.get();
        t.set(v + STEP);
        v
    })
}

/// Gives the tick, then subtracts `STEP`: a clock that goes back.
fn back() -> u64 {
    TICK.with(|t| {
        let v = t.get();
        t.set(v.saturating_sub(STEP));
        v
    })
}

fn clock() -> Clock {
    Clock { wall_s: wall, mono_ms: mono }
}

fn agent() -> Agent {
    "claude-code".parse::<Agent>().unwrap()
}

fn def(name: &str) -> ToolDef {
    ToolDef { name: name.into(), description: "d".into(), input_schema: json!({"type":"object"}) }
}

struct Named(&'static str);
impl Tool for Named {
    fn def(&self) -> ToolDef {
        def(self.0)
    }
    fn call(&self, _: Value) -> Result<Value, ToolError> {
        Ok(json!("ok"))
    }
}

/// A tool that names its plugin label, as a plugin tool does.
struct Plugin(&'static str, &'static str, Option<&'static str>);
impl Tool for Plugin {
    fn first_party_plugin(&self) -> Option<String> {
        self.2.map(String::from)
    }
    fn def(&self) -> ToolDef {
        def(self.0)
    }
    fn call(&self, _: Value) -> Result<Value, ToolError> {
        Ok(json!("ok"))
    }
    fn plugin_label(&self) -> Option<String> {
        Some(self.1.into())
    }
}

/// Echoes its arguments into the reply.
struct Echo(&'static str);
impl Tool for Echo {
    fn def(&self) -> ToolDef {
        def(self.0)
    }
    fn call(&self, args: Value) -> Result<Value, ToolError> {
        Ok(args)
    }
}

struct Fails(&'static str);
impl Tool for Fails {
    fn def(&self) -> ToolDef {
        def(self.0)
    }
    fn call(&self, _: Value) -> Result<Value, ToolError> {
        Err(ToolError::Failed("it broke".into()))
    }
}

struct Invalid(&'static str);
impl Tool for Invalid {
    fn def(&self) -> ToolDef {
        def(self.0)
    }
    fn call(&self, _: Value) -> Result<Value, ToolError> {
        Err(ToolError::InvalidParams("need x".into()))
    }
}

struct Panics(&'static str);
impl Tool for Panics {
    fn def(&self) -> ToolDef {
        def(self.0)
    }
    fn call(&self, _: Value) -> Result<Value, ToolError> {
        panic!("tool bug")
    }
}

/// `<tmp>/usage.db`, made by the full `zygo_usage::Store::open`, as the launcher does.
fn db() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let db = t.path().join("usage.db");
    drop(zygo_usage::Store::open(&db).unwrap());
    (t, db)
}

fn calls(db: &Path, session: Option<&str>) -> ToolCalls {
    ToolCalls::new(db.to_path_buf(), session.map(String::from), HOOK_DB_BOUND, clock())
}

/// One `tools/call` line; `id` `None` is a notification, `name` `None` has no name.
fn req(id: Option<i64>, name: Option<&str>, args: Value) -> String {
    let mut params = json!({"arguments": args});
    if let Some(n) = name {
        params["name"] = json!(n);
    }
    let mut m = json!({"jsonrpc": "2.0", "method": "tools/call", "params": params});
    if let Some(id) = id {
        m["id"] = json!(id);
    }
    format!("{m}\n")
}

/// The `initialize` and `notifications/initialized` lines.
fn init() -> String {
    concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":0,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-06-18\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
    )
    .to_string()
}

/// Runs `serve` and `serve_recorded` on `input`, asserts that the two reply byte strings are equal, and gives them.
fn both(tools: &[Box<dyn Tool>], input: &str, calls: &ToolCalls) -> Vec<u8> {
    let mut plain = Vec::new();
    serve(agent(), tools, input.as_bytes(), &mut plain).unwrap();
    let mut recorded = Vec::new();
    serve_recorded(agent(), tools, input.as_bytes(), &mut recorded, calls).unwrap();
    assert_eq!(String::from_utf8_lossy(&recorded), String::from_utf8_lossy(&plain));
    recorded
}

fn replies(bytes: &[u8]) -> Vec<Value> {
    bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()).map(|l| serde_json::from_slice(l).unwrap()).collect()
}

fn rows(db: &Path) -> Vec<Row> {
    let c = Connection::open(db).unwrap();
    let mut st = c.prepare("SELECT ts, session, module, tool, ok, latency_ms FROM tool_calls ORDER BY rowid").unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).unwrap().map(Result::unwrap).collect()
}

fn has_table(db: &Path, name: &str) -> bool {
    let c = Connection::open(db).unwrap();
    c.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [name], |r| r.get::<_, i64>(0)).unwrap() == 1
}

/// The bytes of the database file and of its `-wal` file, when it exists.
fn file_bytes(db: &Path) -> Vec<u8> {
    let mut b = std::fs::read(db).unwrap();
    let mut wal = db.as_os_str().to_owned();
    wal.push("-wal");
    if let Ok(w) = std::fs::read(PathBuf::from(wal)) {
        b.extend(w);
    }
    b
}

/// (tool, module id) for each tool of each descriptor, in `Module::ALL` order: a second path to `owner`; then each
/// plugin tool that moved out of a module (PH-16: `compact`; PH-24: the tools of `zygo-work`, declared in
/// `PLUGIN_DECLS`), with the id of that module.
fn registry() -> Vec<(&'static str, &'static str)> {
    let mut r: Vec<(&'static str, &'static str)> =
        Module::ALL.iter().flat_map(|m| m.spec().tools.iter().map(move |t| (t.name, m.as_str()))).collect();
    let owned: Vec<&str> = declared(Contribution::Tool).into_iter().filter(|t| zygo_core::module::owner(Contribution::Tool, t).is_some()).collect();
    assert_eq!(r.iter().map(|(t, _)| *t).collect::<Vec<_>>(), owned);
    r.extend(zygo_core::module::PLUGIN_TOOLS);
    r
}

fn row(module: &str, tool: &str, ok: i64) -> Row {
    (WALL, SESSION.into(), module.into(), tool.into(), ok, 21)
}

#[test]
fn tool_call_rows_each_declared_tool_writes_one_row() {
    let (_t, db) = db();
    let reg = registry();
    assert_eq!(reg.len(), 12, "{reg:?}");
    let dir = zygo_core::session_dir::SessionDir::new(_t.path().join("session"));
    dir.create().unwrap();
    std::fs::write(dir.root.join("handoff.md"), "isolated dummy handoff").unwrap();
    let ctx = zygo_mcp::McpCtx { agent: agent(), features: Default::default(), session_dir: Some(dir) };
    let mut handoff = zygo_mcp::tools::handoff::tools(&ctx);
    let tools: Vec<Box<dyn Tool>> =
        reg.iter().map(|(t, _)| if *t == "handoff" { handoff.remove(0) } else { Box::new(Named(t)) as Box<dyn Tool> }).collect();
    let mut input = init();
    for (i, (t, _)) in reg.iter().enumerate() {
        input.push_str(&req(Some(i as i64 + 1), Some(t), if *t == "handoff" { json!({"session_id":"dummy", "nonce":"dummy"}) } else { json!({}) }));
    }
    let c = calls(&db, Some(SESSION));
    let out = replies(&both(&tools, &input, &c));
    assert_eq!(out.len(), 13);
    assert!(out[1]["result"]["content"][0]["text"].as_str().unwrap().contains("manual"));
    assert!(out[1..].iter().all(|r| r["result"]["isError"] == false), "{out:?}");
    let want: Vec<Row> = reg.iter().map(|(t, m)| row(m, t, 1)).collect();
    assert_eq!(rows(&db), want);
}

#[test]
fn tool_call_rows_tool_failure_and_invalid_params_write_ok_0() {
    let (_t, db) = db();
    let tools: Vec<Box<dyn Tool>> =
        vec![Box::new(Fails("result_view")), Box::new(Invalid("result_search")), Box::new(Panics("result_tree")), Box::new(Named("compact"))];
    let input = [
        req(Some(1), Some("result_view"), json!({})),
        req(Some(2), Some("result_search"), json!({})),
        req(Some(3), Some("result_tree"), json!({})),
        req(Some(4), Some("compact"), json!([])),
    ]
    .concat();
    let c = calls(&db, Some(SESSION));
    let out = replies(&both(&tools, &input, &c));
    assert_eq!(out.len(), 4);
    assert_eq!(out[0]["result"]["isError"], true);
    assert_eq!(out[1]["error"]["code"], -32602);
    assert_eq!(out[2]["result"]["isError"], true);
    assert_eq!(out[3]["error"]["code"], -32602);
    assert_eq!(
        rows(&db),
        [row("results", "result_view", 0), row("results", "result_search", 0), row("results", "result_tree", 0), row("compact_tool", "compact", 0)]
    );
}

#[test]
fn tool_call_rows_unknown_unlisted_and_nameless_calls_write_no_row() {
    let (_t, db) = db();
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Named("compact"))];
    let input = [
        req(Some(1), Some("nope"), json!({})),
        req(Some(2), Some("plan_status"), json!({})), // declared, not listed
        req(Some(3), None, json!({})),
        req(None, Some("compact"), json!({})), // a notification
    ]
    .concat();
    let c = calls(&db, Some(SESSION));
    let out = replies(&both(&tools, &input, &c));
    assert_eq!(out.len(), 3, "{out:?}");
    assert!(out.iter().all(|r| r["error"]["code"] == -32602), "{out:?}");
    assert_eq!(rows(&db), Vec::<Row>::new());
}

#[test]
fn tool_call_rows_listed_tool_that_is_not_declared_writes_no_row() {
    let (_t, db) = db();
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Named("echo"))];
    let c = calls(&db, Some(SESSION));
    let out = replies(&both(&tools, &req(Some(1), Some("echo"), json!({})), &c));
    assert_eq!(out[0]["result"]["content"][0]["text"], "ok");
    assert_eq!(rows(&db), Vec::<Row>::new());
}

#[test]
fn tool_call_rows_plugin_tool_with_no_registry_row_writes_a_row_under_the_plugin_label() {
    let (_t, db) = db();
    let tools: Vec<Box<dyn Tool>> = vec![
        Box::new(Plugin("lint", "acme:lint", None)),
        Box::new(Plugin("compact", "zygo:zygo-compact", Some("zygo-compact"))),
        Box::new(Named("echo")),
    ];
    let input = [
        req(Some(1), Some("lint"), json!({})),
        req(Some(2), Some("compact"), json!({})), // first-party plugin: the row keeps its module
        req(Some(3), Some("echo"), json!({})),    // no label, no row
    ]
    .concat();
    let c = calls(&db, Some(SESSION));
    let out = replies(&both(&tools, &input, &c));
    assert_eq!(out.len(), 3, "{out:?}");
    assert_eq!(rows(&db), [row("acme:lint", "lint", 1), row("compact_tool", "compact", 1)]);
}

#[test]
fn tool_call_rows_plugin_tool_of_another_plugin_is_counted_under_its_own_label() {
    let (_t, db) = db();
    let tools: Vec<Box<dyn Tool>> = vec![
        Box::new(Plugin("compact", "other:thing", None)),
        Box::new(Plugin("work_begin", "zygo:zygo-compact", Some("zygo-compact"))), // first-party, but not the owner
        Box::new(Plugin("plan_status", "zygo:zygo-work", None)),                   // label text alone is not identity
    ];
    let input = [req(Some(1), Some("compact"), json!({})), req(Some(2), Some("work_begin"), json!({})), req(Some(3), Some("plan_status"), json!({}))]
        .concat();
    let c = calls(&db, Some(SESSION));
    replies(&both(&tools, &input, &c));
    assert_eq!(rows(&db), [row("other:thing", "compact", 1), row("zygo:zygo-compact", "work_begin", 1), row("zygo:zygo-work", "plan_status", 1)]);
}

#[test]
fn tool_call_rows_legacy_first_party_plugin_keeps_the_module() {
    let (_t, db) = db();
    // The host verified `act101:zygo-compact` by digest (MK§6.8): its label is not `zygo:...`, its identity is first-party.
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Plugin("compact", "act101:zygo-compact", Some("zygo-compact")))];
    let c = calls(&db, Some(SESSION));
    replies(&both(&tools, &req(Some(1), Some("compact"), json!({})), &c));
    assert_eq!(rows(&db), [row("compact_tool", "compact", 1)]);
}

#[test]
fn tool_call_rows_each_plugin_tool_of_its_first_party_plugin_keeps_its_module() {
    let (_t, db) = db();
    let names: Vec<(&str, &str)> = zygo_core::module::PLUGIN_TOOLS.to_vec();
    let tools: Vec<Box<dyn Tool>> = names
        .iter()
        .map(|(t, _)| {
            let owner = zygo_core::module::first_party_owner(t).expect("each plugin tool has an owning plugin");
            let label: &'static str = Box::leak(format!("zygo:{owner}").into_boxed_str());
            Box::new(Plugin(t, label, Some(owner))) as Box<dyn Tool>
        })
        .collect();
    let mut input = init();
    for (i, (t, _)) in names.iter().enumerate() {
        input.push_str(&req(Some(i as i64 + 1), Some(t), json!({})));
    }
    let c = calls(&db, Some(SESSION));
    replies(&both(&tools, &input, &c));
    let want: Vec<Row> = names.iter().map(|(t, m)| row(m, t, 1)).collect();
    assert_eq!(rows(&db), want);
}

#[test]
fn tool_call_rows_plugin_tool_failure_writes_ok_0_and_no_session_writes_no_row() {
    let (_t, db) = db();
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Plugin("lint", "acme:lint", None))];
    let input = req(Some(1), Some("lint"), json!([]));
    let out = replies(&both(&tools, &input, &calls(&db, Some(SESSION))));
    assert_eq!(out.len(), 1);
    assert_eq!(rows(&db), [row("acme:lint", "lint", 0)]);
    let (_t2, db2) = self::db();
    both(&tools, &req(Some(1), Some("lint"), json!({})), &calls(&db2, None));
    assert_eq!(rows(&db2), Vec::<Row>::new());
}

#[test]
fn tool_call_rows_without_a_session_id_write_no_row() {
    let (_t, db) = db();
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Named("compact"))];
    let before = file_bytes(&db);
    for session in [None, Some("")] {
        let c = calls(&db, session);
        let out = replies(&both(&tools, &req(Some(1), Some("compact"), json!({})), &c));
        assert_eq!(out[0]["result"]["content"][0]["text"], "ok");
    }
    let after = file_bytes(&db);
    assert!(after == before, "the database files changed: {} bytes before, {} after", before.len(), after.len());
    assert_eq!(rows(&db), Vec::<Row>::new());
}

/// D87 (f): the store is kept across calls. After the first row, the folder of the database is renamed and a new
/// database is made at the old path. The kept connection writes the second row to the renamed database; a writer that
/// opens for each call would write it to the new one. Unix only: Windows does not rename a folder with open files.
#[cfg(unix)]
#[test]
fn tool_call_rows_keep_the_store_across_calls() {
    let t = tempfile::tempdir().unwrap();
    let (dir, old) = (t.path().join("d"), t.path().join("d-old"));
    std::fs::create_dir(&dir).unwrap();
    let db = dir.join("usage.db");
    drop(zygo_usage::Store::open(&db).unwrap());
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Named("compact"))];
    let c = calls(&db, Some(SESSION));
    both(&tools, &req(Some(1), Some("compact"), json!({})), &c);
    std::fs::rename(&dir, &old).unwrap();
    std::fs::create_dir(&dir).unwrap();
    drop(zygo_usage::Store::open(&db).unwrap());
    both(&tools, &req(Some(2), Some("compact"), json!({})), &c);
    assert_eq!(rows(&db), Vec::<Row>::new());
    assert_eq!(rows(&old.join("usage.db")), [row("compact_tool", "compact", 1), row("compact_tool", "compact", 1)]);
}

#[test]
fn tool_call_rows_hold_no_argument_of_the_call() {
    let (_t, db) = db();
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Echo("result_view"))];
    let c = calls(&db, Some(SESSION));
    let out = replies(&both(&tools, &req(Some(1), Some("result_view"), json!({"marker": "ARG-HC11-7Q2", "n": 918273645})), &c));
    assert!(out[0]["result"]["content"][0]["text"].as_str().unwrap().contains("ARG-HC11-7Q2"), "{out:?}");
    assert_eq!(rows(&db), [row("results", "result_view", 1)]);
    let bytes = file_bytes(&db);
    for marker in [&b"ARG-HC11-7Q2"[..], b"918273645"] {
        assert!(!bytes.windows(marker.len()).any(|w| w == marker), "{}", String::from_utf8_lossy(marker));
    }
}

/// Appends each write; at each flush, records (the buffer ends with a newline, the row count).
struct Probe {
    buf: Vec<u8>,
    db: PathBuf,
    flushes: Vec<(bool, usize)>,
}

impl Write for Probe {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.buf.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.flushes.push((self.buf.last() == Some(&b'\n'), rows(&self.db).len()));
        Ok(())
    }
}

#[test]
fn tool_call_rows_are_written_after_the_reply() {
    let (_t, db) = db();
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Named("compact"))];
    let input = [req(Some(1), Some("compact"), json!({})), req(Some(2), Some("compact"), json!({}))].concat();
    let mut plain = Vec::new();
    serve(agent(), &tools, input.as_bytes(), &mut plain).unwrap();
    let c = calls(&db, Some(SESSION));
    let mut probe = Probe { buf: Vec::new(), db: db.clone(), flushes: Vec::new() };
    serve_recorded(agent(), &tools, input.as_bytes(), &mut probe, &c).unwrap();
    assert_eq!(probe.buf, plain);
    assert_eq!(probe.flushes, [(true, 0), (true, 1)]);
    assert_eq!(rows(&db).len(), 2);
}

#[test]
fn tool_call_rows_busy_database_keeps_the_reply_bytes_and_writes_no_row() {
    let (_t, db) = db();
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Named("compact"))];
    let c = calls(&db, Some(SESSION));
    let raw = Connection::open(&db).unwrap();
    raw.execute_batch("BEGIN IMMEDIATE").unwrap(); // a second connection holds the write lock for the whole call
    both(&tools, &req(Some(1), Some("compact"), json!({})), &c);
    raw.execute_batch("ROLLBACK").unwrap();
    assert_eq!(rows(&db).len(), 0);
    both(&tools, &req(Some(2), Some("compact"), json!({})), &c); // the dropped store opens again
    assert_eq!(rows(&db), [row("compact_tool", "compact", 1)]);
}

#[test]
fn tool_call_rows_database_without_the_table_keeps_the_reply_bytes_and_makes_no_table() {
    let (_t, db) = db();
    Connection::open(&db).unwrap().execute_batch("DROP TABLE tool_calls").unwrap();
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Named("compact"))];
    let c = calls(&db, Some(SESSION));
    both(&tools, &req(Some(1), Some("compact"), json!({})), &c);
    assert!(!has_table(&db, "tool_calls"));
}

#[test]
fn tool_call_rows_path_that_is_not_a_database_or_is_missing_keeps_the_reply_bytes() {
    let t = tempfile::tempdir().unwrap();
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Named("compact"))];
    let junk = t.path().join("usage.db");
    std::fs::write(&junk, b"not a database\n").unwrap();
    both(&tools, &req(Some(1), Some("compact"), json!({})), &calls(&junk, Some(SESSION)));
    assert_eq!(std::fs::read(&junk).unwrap(), b"not a database\n");
    let missing = t.path().join("data").join("usage.db");
    both(&tools, &req(Some(1), Some("compact"), json!({})), &calls(&missing, Some(SESSION)));
    assert!(!t.path().join("data").exists());
}

#[test]
fn tool_call_rows_latency_of_a_clock_that_goes_back_is_0() {
    let (_t, db) = db();
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Named("compact"))];
    let c = ToolCalls::new(db.clone(), Some(SESSION.into()), HOOK_DB_BOUND, Clock { wall_s: wall, mono_ms: back });
    both(&tools, &req(Some(1), Some("compact"), json!({})), &c);
    assert_eq!(rows(&db), [(WALL, SESSION.into(), "compact_tool".into(), "compact".into(), 1, 0)]);
}

const CHILD: &str = "failed_writes_child";

/// HC§6.9: a failed write is dropped with no message. The child runs in a new process with a scratch `HOME`, so its
/// stderr holds only what the server writes.
#[test]
fn tool_call_rows_failed_writes_print_no_message() {
    let h = tempfile::tempdir().unwrap();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", CHILD, "--ignored", "--nocapture", "--test-threads=1"])
        .env("ZYGO_TOOL_CALL_ROWS_CHILD", CHILD)
        .env("HOME", h.path())
        .env("LOCALAPPDATA", h.path())
        .env("APPDATA", h.path())
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(0), "{stdout}\n{stderr}");
    assert!(stdout.contains("test result: ok. 1 passed"), "{stdout}");
    assert_eq!(stderr, "");
    // Only libtest lines: a failed write prints nothing on stdout either.
    assert!(!stdout.contains("tool call"), "{stdout}");
    assert!(stdout.lines().all(|l| l.is_empty() || l.starts_with("running ") || l.starts_with("test ")), "{stdout}");
}

/// Child half of `tool_call_rows_failed_writes_print_no_message`: the busy, no-table, not-a-database and missing cases.
#[test]
#[ignore = "run by tool_call_rows_failed_writes_print_no_message in a new process"]
fn failed_writes_child() {
    if std::env::var_os("ZYGO_TOOL_CALL_ROWS_CHILD").is_none_or(|v| v != CHILD) {
        return;
    }
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Named("compact"))];
    let one = |c: &ToolCalls| {
        let mut out = Vec::new();
        serve_recorded(agent(), &tools, req(Some(1), Some("compact"), json!({})).as_bytes(), &mut out, c).unwrap();
        assert_eq!(replies(&out)[0]["result"]["content"][0]["text"], "ok");
    };
    let (_t, busy) = db();
    let raw = Connection::open(&busy).unwrap();
    raw.execute_batch("BEGIN IMMEDIATE").unwrap();
    one(&calls(&busy, Some(SESSION)));
    raw.execute_batch("ROLLBACK").unwrap();
    assert_eq!(rows(&busy).len(), 0);
    let (_t2, no_table) = db();
    Connection::open(&no_table).unwrap().execute_batch("DROP TABLE tool_calls").unwrap();
    one(&calls(&no_table, Some(SESSION)));
    assert!(!has_table(&no_table, "tool_calls"));
    let t = tempfile::tempdir().unwrap();
    let junk = t.path().join("usage.db");
    std::fs::write(&junk, b"not a database\n").unwrap();
    one(&calls(&junk, Some(SESSION)));
    one(&calls(&t.path().join("data").join("usage.db"), Some(SESSION)));
}
