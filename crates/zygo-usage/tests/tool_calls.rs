//! HC-10: the usage store table `tool_calls` (HC§6.9). No test reads the clock or measures elapsed time (item 26).

use rusqlite::Connection;
use std::path::{Path, PathBuf};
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
