//! HC-10: the usage store table `tool_calls` (HC§6.9). No test reads the clock or measures elapsed time (item 26).

use rusqlite::Connection;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use zygo_usage::{
    store::{HOOK_DB_BOUND, SCHEMA_VERSION},
    *,
};

struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Tmp {
        let d = std::env::temp_dir().join(format!("zygo-usage-tc-{}", zygo_core::ids::ulid()));
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }
    fn db(&self) -> PathBuf {
        self.0.join("usage.db")
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn has_table(db: &Path, name: &str) -> bool {
    Connection::open(db)
        .unwrap()
        .query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)", [name], |r| r.get(0))
        .unwrap()
}

fn count(db: &Path, table: &str) -> i64 {
    Connection::open(db).unwrap().query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap()
}

fn user_version(db: &Path) -> i64 {
    Connection::open(db).unwrap().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap()
}

/// The row counts of each table of `db`, by name.
fn counts(db: &Path) -> Vec<(String, i64)> {
    let c = Connection::open(db).unwrap();
    let mut names: Vec<String> = c
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    names.sort();
    names.into_iter().map(|n| (n.clone(), count(db, &n))).collect()
}

fn req(session: &str, ts: i64) -> RequestRow {
    RequestRow {
        ts,
        session: session.into(),
        agent: "claude-code".into(),
        route: "anthropic".into(),
        model: "m".into(),
        provider: "anthropic".into(),
        status: 200,
        ..Default::default()
    }
}

fn trim(session: &str, ts: i64) -> TrimRow {
    TrimRow { ts, session: session.into(), tool: "Bash".into(), kind: "head".into(), stored_bytes: 10, view_bytes: 5, ..Default::default() }
}

/// A version-1 database made without the table `tool_calls`: one `requests` row and one `trims` row, both at `ts = 1`.
fn old_db(db: &Path) {
    let s = Store::open(db).unwrap();
    s.insert_request(&req("S0", 1)).unwrap();
    s.insert_trim(&trim("S0", 1)).unwrap();
    drop(s);
    Connection::open(db).unwrap().execute_batch("DROP TABLE IF EXISTS tool_calls").unwrap();
}

#[test] // item 19: a full open of a database made without the table adds it and its two indexes; no version change
fn tool_calls_full_open_adds_the_table_and_two_indexes() {
    let t = Tmp::new();
    old_db(&t.db());
    assert!(!has_table(&t.db(), "tool_calls"));
    drop(Store::open(&t.db()).unwrap());
    let c = Connection::open(t.db()).unwrap();
    let info: Vec<(String, String, bool)> = c
        .prepare("PRAGMA table_info(tool_calls)")
        .unwrap()
        .query_map([], |r| Ok((r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(
        info,
        [
            ("ts".to_string(), "INTEGER".to_string(), true),
            ("session".into(), "TEXT".into(), true),
            ("module".into(), "TEXT".into(), true),
            ("tool".into(), "TEXT".into(), true),
            ("ok".into(), "INTEGER".into(), true),
            ("latency_ms".into(), "INTEGER".into(), true),
        ]
    );
    let indexes: Vec<String> = c
        .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'tool_calls' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(indexes, ["tool_calls_session", "tool_calls_ts"]);
    for (index, column) in [("tool_calls_session", "session"), ("tool_calls_ts", "ts")] {
        let cols: Vec<String> =
            c.prepare(&format!("PRAGMA index_info({index})")).unwrap().query_map([], |r| r.get(2)).unwrap().map(|r| r.unwrap()).collect();
        assert_eq!(cols, [column], "{index}");
    }
    assert_eq!(user_version(&t.db()), 1);
    assert_eq!(SCHEMA_VERSION, 1);
    // the migration loses no row
    assert_eq!(count(&t.db(), "requests"), 1);
    assert_eq!(count(&t.db(), "trims"), 1);
} // mutation: the `tool_calls` statements removed from `SCHEMA`

#[test]
fn tool_calls_full_open_of_version_0_sets_version_1_and_adds_the_table() {
    let t = Tmp::new();
    Connection::open(t.db()).unwrap().execute_batch("CREATE TABLE requests (ts INTEGER NOT NULL, session TEXT NOT NULL)").unwrap();
    assert_eq!(user_version(&t.db()), 0);
    drop(Store::open(&t.db()).unwrap());
    assert!(has_table(&t.db(), "tool_calls"));
    assert_eq!(user_version(&t.db()), 1);
}

#[test]
fn tool_calls_newer_version_is_refused_and_not_changed() {
    let t = Tmp::new();
    Connection::open(t.db()).unwrap().execute_batch("CREATE TABLE requests (ts INTEGER NOT NULL); PRAGMA user_version = 2;").unwrap();
    assert!(Store::open(&t.db()).is_err());
    assert!(Store::open_bounded(&t.db(), HOOK_DB_BOUND).is_err());
    assert!(Store::open_read_only(&t.db()).is_err());
    assert!(!has_table(&t.db(), "tool_calls"));
    assert_eq!(user_version(&t.db()), 2);
}

#[test] // HC§6.9: `open_bounded` makes no table
fn tool_calls_bounded_open_makes_no_table() {
    let t = Tmp::new();
    old_db(&t.db());
    drop(Store::open_bounded(&t.db(), HOOK_DB_BOUND).unwrap());
    assert!(!has_table(&t.db(), "tool_calls"));
}

fn call(session: &str, module: &str, tool: &str, ok: bool, latency_ms: i64, ts: i64) -> ToolCallRow {
    ToolCallRow { ts, session: session.into(), module: module.into(), tool: tool.into(), ok, latency_ms }
}

type RawRow = (i64, String, String, String, i64, i64);

fn raw_rows(db: &Path) -> Vec<RawRow> {
    Connection::open(db)
        .unwrap()
        .prepare("SELECT ts, session, module, tool, ok, latency_ms FROM tool_calls ORDER BY rowid")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

#[test]
fn tool_calls_insert_round_trip() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    s.insert_tool_call(&call("S1", "results", "result_view", true, 12, 100)).unwrap();
    s.insert_tool_call(&call("S1", "work_units", "work_begin", false, 7, 101)).unwrap();
    assert_eq!(
        raw_rows(&t.db()),
        [
            (100, "S1".to_string(), "results".to_string(), "result_view".to_string(), 1, 12),
            (101, "S1".into(), "work_units".into(), "work_begin".into(), 0, 7),
        ]
    );
    for (table, n) in counts(&t.db()) {
        assert_eq!(n, if table == "tool_calls" { 2 } else { 0 }, "{table}");
    }
}

#[test] // HC§6.9: before the launcher's full open, a write fails and is dropped
fn tool_calls_insert_through_bounded_open_on_an_old_database_fails_and_writes_nothing() {
    let t = Tmp::new();
    old_db(&t.db());
    let before = counts(&t.db());
    let s = Store::open_bounded(&t.db(), HOOK_DB_BOUND).unwrap();
    assert!(s.insert_tool_call(&call("S1", "results", "result_view", true, 1, 2)).is_err());
    drop(s);
    assert!(!has_table(&t.db(), "tool_calls"));
    assert_eq!(counts(&t.db()), before);
}

#[test] // HC-C5, item 26: the bounded write gives an error on a held lock; the test asserts no time
fn tool_calls_insert_on_a_busy_database_fails_and_writes_nothing() {
    let t = Tmp::new();
    drop(Store::open(&t.db()).unwrap());
    let holder = Connection::open(t.db()).unwrap();
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    let s = Store::open_bounded(&t.db(), Duration::ZERO).unwrap();
    assert!(s.insert_tool_call(&call("S1", "results", "result_view", true, 1, 2)).is_err());
    holder.execute_batch("ROLLBACK").unwrap();
    assert_eq!(count(&t.db(), "tool_calls"), 0);
}

#[test]
fn tool_calls_two_writers_interleave_with_no_lost_row() {
    let t = Tmp::new();
    let a = Store::open(&t.db()).unwrap();
    let b = Store::open_bounded(&t.db(), HOOK_DB_BOUND).unwrap();
    for i in 0..50 {
        a.insert_tool_call(&call("A", "results", "result_view", true, i, i)).unwrap();
        b.insert_tool_call(&call("B", "results", "result_view", true, i, i)).unwrap();
    }
    assert_eq!(count(&t.db(), "tool_calls"), 100);
    let c = Connection::open(t.db()).unwrap();
    let pairs: i64 = c.query_row("SELECT count(*) FROM (SELECT DISTINCT session, ts FROM tool_calls)", [], |r| r.get(0)).unwrap();
    assert_eq!(pairs, 100);
    for session in ["A", "B"] {
        for i in 0..50i64 {
            let n: i64 =
                c.query_row("SELECT count(*) FROM tool_calls WHERE session = ?1 AND ts = ?2", rusqlite::params![session, i], |r| r.get(0)).unwrap();
            assert_eq!(n, 1, "{session} {i}");
        }
    }
}

#[test] // HC-C4: a newer additive shape (an added column) does not break the insert, which names its columns
fn tool_calls_insert_into_a_table_with_an_added_column() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    Connection::open(t.db()).unwrap().execute_batch("ALTER TABLE tool_calls ADD COLUMN extra TEXT").unwrap();
    s.insert_tool_call(&call("S1", "results", "result_view", true, 3, 4)).unwrap();
    assert_eq!(raw_rows(&t.db()), [(4, "S1".to_string(), "results".to_string(), "result_view".to_string(), 1, 3)]);
}

fn tool_call_ts(db: &Path) -> Vec<i64> {
    Connection::open(db)
        .unwrap()
        .prepare("SELECT ts FROM tool_calls ORDER BY ts")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

#[test] // item 25: fixed timestamps far from each cutoff, so no clock margin
fn tool_calls_prune_deletes_old_rows_and_keeps_new() {
    const OLD_TS: i64 = 1;
    const NEW_TS: i64 = 4_102_444_800;
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    s.insert_tool_call(&call("S1", "results", "result_view", true, 5, OLD_TS)).unwrap();
    s.insert_tool_call(&call("S1", "results", "result_view", true, 5, NEW_TS)).unwrap();
    s.prune(90).unwrap();
    assert_eq!(tool_call_ts(&t.db()), [NEW_TS]);
    s.prune(0).unwrap();
    assert_eq!(tool_call_ts(&t.db()), [NEW_TS]);
} // mutation: the `DELETE FROM tool_calls` line removed

#[test] // the cutoff is kept, cutoff - 1 is deleted (`ts < cutoff`, the rule of the other tables)
fn tool_calls_prune_boundary_with_an_injected_clock() {
    const NOW: i64 = 1_800_000_000;
    let cutoff = NOW - 90 * 86_400;
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    for ts in [cutoff - 1, cutoff, NOW] {
        s.insert_tool_call(&call("S1", "results", "result_view", true, 5, ts)).unwrap();
        s.insert_request(&req("S1", ts)).unwrap();
    }
    s.prune_at(90, NOW).unwrap();
    assert_eq!(tool_call_ts(&t.db()), [cutoff, NOW]);
    let req_ts: Vec<i64> = s.requests_for_session("S1").unwrap().into_iter().map(|r| r.ts).collect();
    assert_eq!(req_ts, [cutoff, NOW]);
} // mutation: `ts <= ?1` for `tool_calls`

#[test] // decision D3: `prune` deletes from `tool_calls` as from `readbacks`; with no table it fails and deletes nothing
fn tool_calls_prune_is_all_or_nothing() {
    let t = Tmp::new();
    old_db(&t.db());
    let s = Store::open_bounded(&t.db(), HOOK_DB_BOUND).unwrap();
    assert!(s.prune(90).is_err());
    drop(s);
    assert_eq!(count(&t.db(), "requests"), 1);
    assert_eq!(count(&t.db(), "trims"), 1);
}
