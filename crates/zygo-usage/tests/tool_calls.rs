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

/// The fixed `now` of the prune tests: no test reads the wall clock.
const NOW: i64 = 1_800_000_000;

#[test] // item 25
fn tool_calls_prune_deletes_old_rows_and_keeps_new() {
    const OLD_TS: i64 = 1;
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    s.insert_tool_call(&call("S1", "results", "result_view", true, 5, OLD_TS)).unwrap();
    s.insert_tool_call(&call("S1", "results", "result_view", true, 5, NOW)).unwrap();
    s.prune_at(90, NOW).unwrap();
    assert_eq!(tool_call_ts(&t.db()), [NOW]);
    s.prune_at(0, NOW).unwrap();
    assert_eq!(tool_call_ts(&t.db()), [NOW]);
} // mutation: the `DELETE FROM tool_calls` line removed

#[test] // the cutoff is kept, cutoff - 1 is deleted (`ts < cutoff`, the rule of the other tables)
fn tool_calls_prune_boundary_with_an_injected_clock() {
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
    assert!(s.prune_at(90, NOW).is_err());
    drop(s);
    assert_eq!(count(&t.db(), "requests"), 1);
    assert_eq!(count(&t.db(), "trims"), 1);
}

const T1: i64 = 100;
const T2: i64 = 200;

/// Rows in two sessions and two `ts` ranges, for three `(module, tool)` pairs.
fn fixture(s: &Store) {
    for r in [
        call("S1", "results", "result_view", true, 10, T1),
        call("S1", "results", "result_view", true, 30, T2),
        call("S2", "results", "result_view", false, 20, T1),
        call("S2", "results", "result_view", true, 50, T2),
        call("S1", "results", "result_search", false, 5, T1),
        call("S2", "work_units", "work_begin", true, 8, T2),
        call("S2", "work_units", "work_begin", false, 4, T2),
    ] {
        s.insert_tool_call(&r).unwrap();
    }
}

fn stats(module: &str, tool: &str, calls: u64, failed: u64, median_ms: u64, max_ms: u64) -> ToolCallStats {
    ToolCallStats { module: module.into(), tool: tool.into(), calls, failed, median_ms, max_ms }
}

fn all_stats() -> Vec<ToolCallStats> {
    vec![stats("results", "result_search", 1, 1, 5, 5), stats("results", "result_view", 4, 1, 20, 50), stats("work_units", "work_begin", 2, 1, 4, 8)]
}

#[test]
fn tool_calls_stats_with_no_filter() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    fixture(&s);
    assert_eq!(s.tool_call_stats(&Filter::default()).unwrap(), all_stats());
}

#[test]
fn tool_calls_stats_with_a_session_filter() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    fixture(&s);
    let f = Filter { session: Some("S1".into()), since: None };
    assert_eq!(s.tool_call_stats(&f).unwrap(), [stats("results", "result_search", 1, 1, 5, 5), stats("results", "result_view", 2, 0, 10, 30)]);
    let f = Filter { session: Some("S9".into()), since: None };
    assert_eq!(s.tool_call_stats(&f).unwrap(), []);
}

#[test] // `ts >= since`, the rule of `summary_in`
fn tool_calls_stats_with_a_since_filter() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    fixture(&s);
    let f = Filter { session: None, since: Some(T2) };
    assert_eq!(s.tool_call_stats(&f).unwrap(), [stats("results", "result_view", 2, 0, 30, 50), stats("work_units", "work_begin", 2, 1, 4, 8)]);
    let f = Filter { session: Some("S2".into()), since: Some(T2) };
    assert_eq!(s.tool_call_stats(&f).unwrap(), [stats("results", "result_view", 1, 0, 50, 50), stats("work_units", "work_begin", 2, 1, 4, 8)]);
    let f = Filter { session: None, since: Some(T2 + 1) };
    assert_eq!(s.tool_call_stats(&f).unwrap(), []);
}

#[test] // Premise P1: the median of an even count is the lower middle value
fn tool_calls_median_of_an_even_count_is_the_lower_middle() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    for ms in [10, 40, 20, 30] {
        s.insert_tool_call(&call("S1", "a", "even", true, ms, T1)).unwrap();
    }
    for ms in [5, 1, 9] {
        s.insert_tool_call(&call("S1", "a", "odd", true, ms, T1)).unwrap();
    }
    s.insert_tool_call(&call("S1", "a", "one", true, 17, T1)).unwrap();
    assert_eq!(
        s.tool_call_stats(&Filter::default()).unwrap(),
        [stats("a", "even", 4, 0, 20, 40), stats("a", "odd", 3, 0, 5, 9), stats("a", "one", 1, 0, 17, 17)]
    );
} // mutation: `(r.n + 1) / 2` to `r.n / 2 + 1`

#[test] // HC§6.13 (1): each `latency_ms` is clamped to 0 to 86 400 000; a value of a foreign type does not break the read
fn tool_calls_latency_is_clamped() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    for ms in [-5, i64::MAX, 100] {
        s.insert_tool_call(&call("S1", "a", "mixed", true, ms, T1)).unwrap();
    }
    s.insert_tool_call(&call("S1", "a", "negative", true, -5, T1)).unwrap();
    // Foreign rows: '7' becomes an INTEGER by column affinity; 'abc', x'00' and 1.5 keep their type (TEXT, BLOB, REAL).
    Connection::open(t.db())
        .unwrap()
        .execute_batch(
            "INSERT INTO tool_calls (ts, session, module, tool, ok, latency_ms) VALUES
             (100, 'S1', 'a', 'text', 1, '7'),
             (100, 'S1', 'a', 'text_abc', 1, 'abc'),
             (100, 'S1', 'a', 'blob', 1, x'00'),
             (100, 'S1', 'a', 'real', 1, 1.5)",
        )
        .unwrap();
    let types: Vec<String> = Connection::open(t.db())
        .unwrap()
        .prepare("SELECT typeof(latency_ms) FROM tool_calls WHERE tool IN ('text_abc', 'blob', 'real') ORDER BY rowid")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(types, ["text", "blob", "real"]);
    assert_eq!(LATENCY_MS_CAP, 86_400_000);
    assert_eq!(
        s.tool_call_stats(&Filter::default()).unwrap(),
        [
            stats("a", "blob", 1, 0, 0, 0),
            stats("a", "mixed", 3, 0, 100, 86_400_000),
            stats("a", "negative", 1, 0, 0, 0),
            stats("a", "real", 1, 0, 1, 1),
            stats("a", "text", 1, 0, 7, 7),
            stats("a", "text_abc", 1, 0, 0, 0),
        ]
    );
} // mutation: no clamp; no CAST

#[test] // HC§6.13 (1): a name that is not valid UTF-8 reads as the empty (foreign) name and does not fail the read
fn tool_calls_a_non_utf8_name_does_not_fail_the_read() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    s.insert_tool_call(&call("S1", "a", "ok", true, 5, T1)).unwrap();
    Connection::open(t.db())
        .unwrap()
        .execute_batch(
            "INSERT INTO tool_calls (ts, session, module, tool, ok, latency_ms) VALUES (100, 'S1', CAST(x'ff' AS TEXT), CAST(x'c328' AS TEXT), 1, 9)",
        )
        .unwrap();
    // The rows sort by the mapped names: the empty name first.
    assert_eq!(s.tool_call_stats(&Filter::default()).unwrap(), [stats("", "", 1, 0, 9, 9), stats("a", "ok", 1, 0, 5, 5)]);
}

#[test] // a NULL `latency_ms` (only in a foreign table shape with no NOT NULL) reads as 0
fn tool_calls_null_latency_in_a_foreign_table_reads_as_zero() {
    let t = Tmp::new();
    old_db(&t.db());
    Connection::open(t.db())
        .unwrap()
        .execute_batch(
            "CREATE TABLE tool_calls (ts INTEGER, session TEXT, module TEXT, tool TEXT, ok INTEGER, latency_ms INTEGER);
             INSERT INTO tool_calls VALUES (100, 'S1', 'a', 'null', 1, NULL), (100, 'S1', 'a', 'null', 1, 40);",
        )
        .unwrap();
    let s = Store::open_read_only(&t.db()).unwrap();
    assert_eq!(s.tool_call_stats(&Filter::default()).unwrap(), [stats("a", "null", 2, 0, 0, 40)]);
} // mutation: no COALESCE

#[test] // quotes, `%`, a NUL and non-ASCII text are stored and read back as given; the session filter is an exact match
fn tool_calls_names_with_special_characters_round_trip() {
    let (session, module, tool) = ("S'1%\0é", "mo'd%\0ü", "t'o%\0日本");
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    s.insert_tool_call(&call(session, module, tool, false, 9, T1)).unwrap();
    s.insert_tool_call(&call("S'1x\0é", module, tool, true, 3, T1)).unwrap();
    let rows = raw_rows(&t.db());
    assert_eq!(rows[0], (T1, session.to_string(), module.to_string(), tool.to_string(), 0, 9));
    let f = Filter { session: Some(session.into()), since: None };
    assert_eq!(s.tool_call_stats(&f).unwrap(), [stats(module, tool, 1, 1, 9, 9)]);
    let f = Filter { session: Some("S'1%".into()), since: None };
    assert_eq!(s.tool_call_stats(&f).unwrap(), []);
}

#[test] // item 19: a reader takes a missing table as no rows, and the read makes no table
fn tool_calls_stats_on_an_old_database_read_only_is_empty() {
    let t = Tmp::new();
    old_db(&t.db());
    let s = Store::open_read_only(&t.db()).unwrap();
    assert_eq!(s.tool_call_stats(&Filter::default()).unwrap(), []);
    drop(s);
    assert!(!has_table(&t.db(), "tool_calls"));
} // mutation: the table check removed

#[test] // item 19
fn tool_calls_stats_read_only_with_the_table() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    fixture(&s);
    drop(s);
    let s = Store::open_read_only(&t.db()).unwrap();
    assert_eq!(s.tool_call_stats(&Filter::default()).unwrap(), all_stats());
}

#[test]
fn tool_calls_stats_in_reads_through_the_given_transaction() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    fixture(&s);
    let mut c = Connection::open(t.db()).unwrap();
    let tx = c.transaction().unwrap();
    for f in [Filter::default(), Filter { session: Some("S1".into()), since: None }, Filter { session: None, since: Some(T2) }] {
        assert_eq!(zygo_usage::query::tool_call_stats_in(&tx, &f).unwrap(), s.tool_call_stats(&f).unwrap());
    }
    // A row that only `tx` sees (not committed): the read through `tx` counts it; the store does not see it.
    tx.execute("INSERT INTO tool_calls (ts, session, module, tool, ok, latency_ms) VALUES (300, 'S3', 'results', 'result_search', 1, 70)", [])
        .unwrap();
    let mut seen = all_stats();
    seen[0] = stats("results", "result_search", 2, 1, 5, 70);
    assert_eq!(zygo_usage::query::tool_call_stats_in(&tx, &Filter::default()).unwrap(), seen);
    assert_eq!(s.tool_call_stats(&Filter::default()).unwrap(), all_stats());
    tx.rollback().unwrap();
    assert_eq!(s.tool_call_stats(&Filter::default()).unwrap(), all_stats());
}

fn foreign_stats(inserts: &str) -> Vec<ToolCallStats> {
    let t = Tmp::new();
    old_db(&t.db());
    Connection::open(t.db())
        .unwrap()
        .execute_batch(&format!("CREATE TABLE tool_calls (ts INTEGER, session TEXT, module, tool, ok, latency_ms INTEGER); {inserts}"))
        .unwrap();
    Store::open_read_only(&t.db()).unwrap().tool_call_stats(&Filter::default()).unwrap()
}

#[test] // a NULL `module` or `tool` reads under the empty name
fn tool_calls_null_names_in_a_foreign_table_read_as_the_empty_name() {
    assert_eq!(foreign_stats("INSERT INTO tool_calls VALUES (1, 'S', NULL, 't', 1, 5);"), [stats("", "t", 1, 0, 5, 5)]);
    assert_eq!(foreign_stats("INSERT INTO tool_calls VALUES (1, 'S', 'm', NULL, 0, 5);"), [stats("m", "", 1, 1, 5, 5)]);
}

#[test] // an integer `module` and a blob `tool` read under the empty name
fn tool_calls_non_text_names_in_a_foreign_table_read_as_the_empty_name() {
    assert_eq!(foreign_stats("INSERT INTO tool_calls VALUES (1, 'S', 7, 't', 1, 5);"), [stats("", "t", 1, 0, 5, 5)]);
    assert_eq!(foreign_stats("INSERT INTO tool_calls VALUES (1, 'S', 'm', x'00ff', 1, 5);"), [stats("m", "", 1, 0, 5, 5)]);
}

#[test] // a group whose every `ok` is NULL has 0 failed, with no error
fn tool_calls_all_null_ok_in_a_foreign_table_counts_zero_failed() {
    assert_eq!(
        foreign_stats("INSERT INTO tool_calls VALUES (1, 'S', 'm', 't', NULL, 5), (2, 'S', 'm', 't', NULL, 9);"),
        [stats("m", "t", 2, 0, 5, 9)]
    );
}
