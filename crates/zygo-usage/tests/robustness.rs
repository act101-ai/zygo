//! The usage store with bad or missing rows, the prune of the plugin tables and the plugin fault count with no
//! `usage.db` (US-1: PH§6.5, PH§6.8, HC§6.13 (1), O§6.5 item 3).
use rusqlite::Connection;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use zygo_usage::*;

struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Tmp {
        let d = std::env::temp_dir().join(format!("zygo-usage-rb-{}", zygo_core::ids::ulid()));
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

const BOUND: Duration = Duration::from_millis(100);

fn raw(db: &Path) -> Connection {
    Connection::open(db).unwrap()
}
fn count(db: &Path, sql: &str) -> i64 {
    raw(db).query_row(sql, [], |r| r.get(0)).unwrap()
}
fn cols(db: &Path, table: &str) -> Vec<String> {
    let c = raw(db);
    let mut s = c.prepare(&format!("PRAGMA table_info({table})")).unwrap();
    s.query_map([], |r| r.get::<_, String>(1)).unwrap().map(|r| r.unwrap()).collect()
}
fn all() -> Filter {
    Filter::default()
}
fn no_rates(_: &str, _: &str, _: u64) -> Option<Rates> {
    None
}

fn unit(name: &str, events: &[(&str, &str, u32)]) -> WorkUnitRow {
    let mut guard_events = std::collections::BTreeMap::new();
    for (g, l, n) in events {
        guard_events.entry(g.to_string()).or_insert_with(std::collections::BTreeMap::new).insert(l.to_string(), *n);
    }
    WorkUnitRow { unit: name.into(), round: 1, session: "S".into(), agent_id: "a".into(), began_at: 100, guard_events, ..Default::default() }
}

fn two_units(t: &Tmp) -> Store {
    let s = Store::open(&t.db()).unwrap();
    s.insert_work_unit(&unit("good", &[("g", "warn", 2)])).unwrap();
    s.insert_work_unit(&unit("bad", &[("g", "warn", 5)])).unwrap();
    s.insert_work_unit(&unit("good2", &[("g", "warn", 3)])).unwrap();
    s
}

#[test]
fn report_and_summary_skip_a_guard_events_value_that_is_not_json() {
    let t = Tmp::new();
    let s = two_units(&t);
    raw(&t.db()).execute("UPDATE work_units SET guard_events = 'not json' WHERE unit = 'bad'", []).unwrap();
    assert_eq!(s.summary(&all()).unwrap().guard_events["g"]["warn"], 5);
    let (sum, _) = s.report(&all(), &no_rates).unwrap();
    assert_eq!(sum.guard_events["g"]["warn"], 5);
    // A JSON value that is not an object of counts adds no events either.
    raw(&t.db()).execute("UPDATE work_units SET guard_events = '[1,2]' WHERE unit = 'bad'", []).unwrap();
    assert_eq!(s.summary(&all()).unwrap().guard_events["g"]["warn"], 5);
}

#[test]
fn report_and_summary_succeed_with_no_work_units_table() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    raw(&t.db()).execute_batch("DROP TABLE work_units").unwrap();
    assert!(s.summary(&all()).unwrap().guard_events.is_empty());
    let (sum, _) = s.report(&all(), &no_rates).unwrap();
    assert!(sum.guard_events.is_empty());
}

fn insert_call(db: &Path, session: &str, module: &str, tool: &str, ok: i64, ms: i64) {
    raw(db)
        .execute(
            &format!("INSERT INTO tool_calls (ts, session, module, tool, ok, latency_ms) VALUES (1, {session}, {module}, {tool}, {ok}, {ms})"),
            [],
        )
        .unwrap();
}
const BAD_A: &str = "CAST(x'ff41' AS TEXT)";
const BAD_B: &str = "CAST(x'fe42' AS TEXT)";

#[test]
fn metric_rows_succeeds_on_names_that_are_not_utf8() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    insert_call(&t.db(), BAD_A, BAD_B, "'t'", 1, 5);
    insert_call(&t.db(), "'s'", "'m'", BAD_A, 0, 7);
    s.insert_work_unit(&unit("u", &[])).unwrap();
    raw(&t.db()).execute(&format!("UPDATE work_units SET session = {BAD_A}, unit = {BAD_B}"), []).unwrap();
    let v: serde_json::Value = serde_json::from_str(&s.metric_rows(&all()).unwrap()).unwrap();
    assert_eq!(v["tool_calls"].as_array().unwrap().len(), 2);
    assert_eq!((v["tool_calls"][0]["session"].as_str(), v["tool_calls"][0]["module"].as_str()), (Some(""), Some("")));
    assert_eq!(v["tool_calls"][1]["tool"], "");
    assert_eq!((v["work_units"][0]["session"].as_str(), v["work_units"][0]["unit"].as_str()), (Some(""), Some("")));
}

#[test]
fn tool_call_stats_gives_one_row_for_two_non_utf8_module_names() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    for (m, ok, ms) in [(BAD_A, 1, 10), (BAD_A, 0, 40), (BAD_B, 1, 20), (BAD_B, 0, 30)] {
        insert_call(&t.db(), "'s'", m, "'t'", ok, ms);
    }
    insert_call(&t.db(), "'s'", "'m'", "'t'", 1, 99);
    let rows = s.tool_call_stats(&all()).unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    let unknown = &rows[0];
    assert_eq!((unknown.module.as_str(), unknown.tool.as_str()), ("", "t"));
    assert_eq!((unknown.calls, unknown.failed, unknown.median_ms, unknown.max_ms), (4, 2, 20, 40));
    assert_eq!((rows[1].module.as_str(), rows[1].calls, rows[1].median_ms), ("m", 1, 99));
}

fn old_faults_db(t: &Tmp) {
    let s = Store::open(&t.db()).unwrap();
    s.insert_plugin_session("WITH", "set1", 5000).unwrap();
    drop(s);
    let c = raw(&t.db());
    c.execute_batch("ALTER TABLE plugin_faults DROP COLUMN ts").unwrap();
    c.execute_batch(
        "INSERT INTO plugin_faults (session, plugin, point, kind, count) VALUES ('WITH', 'p', 'x', 'trap', 1), ('WITHOUT', 'p', 'x', 'trap', 2)",
    )
    .unwrap();
}

#[test]
fn a_full_open_adds_ts_to_plugin_faults_and_dates_the_old_rows_once() {
    let t = Tmp::new();
    old_faults_db(&t);
    assert!(!cols(&t.db(), "plugin_faults").contains(&"ts".to_string()));
    let before = time::OffsetDateTime::now_utc().unix_timestamp();
    drop(Store::open_with_column_check(&t.db(), &[]).unwrap());
    assert_eq!(cols(&t.db(), "plugin_faults").iter().filter(|c| *c == "ts").count(), 1);
    assert_eq!(count(&t.db(), "SELECT ts FROM plugin_faults WHERE session = 'WITH'"), 5000);
    let without = count(&t.db(), "SELECT ts FROM plugin_faults WHERE session = 'WITHOUT'");
    assert!(without >= before, "{without} < {before}");
    // A second open changes nothing.
    std::thread::sleep(Duration::from_millis(1100));
    drop(Store::open_with_column_check(&t.db(), &[]).unwrap());
    assert_eq!(count(&t.db(), "SELECT ts FROM plugin_faults WHERE session = 'WITH'"), 5000);
    assert_eq!(count(&t.db(), "SELECT ts FROM plugin_faults WHERE session = 'WITHOUT'"), without);
    assert_eq!(count(&t.db(), "SELECT count(*) FROM plugin_faults"), 2);
}

#[test]
fn prune_at_deletes_old_plugin_rows_and_the_sets_that_nothing_names() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    let now = 10_000_000;
    let (old, new) = (now - 3 * 86_400, now - 3600);
    let set = |n: &str| s.insert_plugin_set(&[PluginSetRow { plugin: n.into(), version: "1".into(), digest: "d".into(), interface: 1 }]).unwrap();
    let (kept_by_session, kept_by_request, orphan, old_session_only) = (set("a"), set("b"), set("c"), set("d"));
    raw(&t.db()).execute("UPDATE plugin_sets SET ts = ?1", [old]).unwrap();
    s.insert_plugin_session("new", &kept_by_session, new).unwrap();
    s.insert_plugin_session("old", &old_session_only, old).unwrap();
    s.insert_request(&RequestRow { ts: new, session: "r".into(), plugin_set: Some(kept_by_request.clone()), ..Default::default() }).unwrap();
    s.add_plugin_fault_at("new", "p", "x", "trap", new).unwrap();
    s.add_plugin_fault_at("old", "p", "x", "trap", old).unwrap();
    s.prune_at(0, now).unwrap();
    assert_eq!(count(&t.db(), "SELECT count(*) FROM plugin_faults"), 2);
    assert_eq!(count(&t.db(), "SELECT count(DISTINCT set_id) FROM plugin_sets"), 4);
    s.prune_at(1, now).unwrap();
    assert_eq!(count(&t.db(), "SELECT count(*) FROM plugin_faults WHERE session = 'new'"), 1);
    assert_eq!(count(&t.db(), "SELECT count(*) FROM plugin_faults"), 1);
    assert_eq!(count(&t.db(), "SELECT count(*) FROM plugin_sessions"), 1);
    let sets: Vec<String> = {
        let c = raw(&t.db());
        let mut q = c.prepare("SELECT DISTINCT set_id FROM plugin_sets ORDER BY set_id").unwrap();
        q.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
    };
    let mut want = vec![kept_by_session, kept_by_request];
    want.sort();
    assert_eq!(sets, want);
    assert!(!sets.contains(&orphan) && !sets.contains(&old_session_only));
}

#[test]
fn a_fault_written_through_a_bounded_open_of_a_table_without_ts_is_kept() {
    let t = Tmp::new();
    old_faults_db(&t);
    let s = Store::open_bounded(&t.db(), BOUND).unwrap();
    assert_eq!(s.add_plugin_fault_at("NEW", "p", "x", "trap", 77).unwrap(), 1);
    assert_eq!(s.add_plugin_fault_at("NEW", "p", "x", "trap", 78).unwrap(), 2);
    assert_eq!(s.plugin_fault_count("NEW", "p").unwrap(), 2);
    assert!(!cols(&t.db(), "plugin_faults").contains(&"ts".to_string()));
    // The next full open dates the row.
    drop(Store::open_with_column_check(&t.db(), &[]).unwrap());
    assert_eq!(count(&t.db(), "SELECT count(*) FROM plugin_faults WHERE ts IS NULL"), 0);
}

#[test]
fn open_bounded_create_makes_a_missing_store_and_only_that() {
    let t = Tmp::new();
    let db = t.0.join("deeper").join("usage.db");
    assert!(Store::open_bounded(&db, BOUND).is_err());
    assert!(!db.exists());
    let s = Store::open_bounded_create(&db, BOUND).unwrap();
    assert_eq!(s.add_plugin_fault_at("S", "p", "x", "trap", 5).unwrap(), 1);
    assert_eq!(s.plugin_fault_count("S", "p").unwrap(), 1);
    assert_eq!(count(&db, "PRAGMA user_version"), 1);
    assert_eq!(count(&db, "SELECT ts FROM plugin_faults"), 5);
    drop(s);
}

#[test]
fn open_bounded_create_gives_an_empty_file_its_schema() {
    let t = Tmp::new();
    let bare = t.0.join("bare.db");
    drop(Connection::open(&bare).unwrap());
    let s = Store::open_bounded_create(&bare, BOUND).unwrap();
    assert_eq!(s.add_plugin_fault_at("S", "p", "x", "trap", 5).unwrap(), 1);
    drop(s);
    assert_eq!(count(&bare, "PRAGMA user_version"), 1);
    assert_eq!(count(&bare, "SELECT count(*) FROM plugin_faults"), 1);
}

#[test]
fn open_bounded_create_waits_for_a_short_write_lock_and_reads_version_1() {
    let t = Tmp::new();
    let db = t.db();
    drop(Connection::open(&db).unwrap());
    let holder = raw(&db);
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    // The holder writes the schema and version 1 in its lock, and drops one table: a second schema write would bring it back.
    holder.execute_batch(zygo_usage::SCHEMA).unwrap();
    holder.execute_batch("DROP TABLE plugin_sets; PRAGMA user_version = 1").unwrap();
    let h = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        holder.execute_batch("COMMIT").unwrap();
    });
    let s = Store::open_bounded_create(&db, Duration::from_secs(5)).unwrap();
    h.join().unwrap();
    assert_eq!(s.add_plugin_fault_at("S", "p", "x", "trap", 5).unwrap(), 1);
    drop(s);
    assert_eq!(count(&db, "PRAGMA user_version"), 1);
    assert_eq!(count(&db, "SELECT count(*) FROM sqlite_master WHERE name = 'plugin_sets'"), 0);
    // The switch to WAL was busy and is skipped: the file stays in its rollback journal mode until a full open.
    let mode: String = raw(&db).query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    assert_eq!(mode, "delete");
}

#[test]
fn a_bounded_create_never_sees_the_schema_of_a_first_full_open_without_its_version() {
    for _ in 0..8 {
        let t = Tmp::new();
        let db = t.db();
        let go = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let reader = {
            let (db, go) = (db.clone(), go.clone());
            std::thread::spawn(move || {
                let mut errors = Vec::new();
                while !go.load(std::sync::atomic::Ordering::SeqCst) {
                    if let Err(e) = Store::open_bounded_create(&db, Duration::from_secs(5)) {
                        errors.push(e.to_string());
                    }
                }
                errors
            })
        };
        Store::open(&db).unwrap();
        go.store(true, std::sync::atomic::Ordering::SeqCst);
        let errors = reader.join().unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(count(&db, "PRAGMA user_version"), 1);
    }
}

#[test]
fn open_bounded_create_leaves_a_version_0_file_with_tables_alone() {
    let t = Tmp::new();
    let foreign = t.0.join("foreign.db");
    raw(&foreign).execute_batch("CREATE TABLE other (a)").unwrap();
    assert!(Store::open_bounded_create(&foreign, BOUND).is_err());
    assert_eq!(count(&foreign, "SELECT count(*) FROM sqlite_master"), 1);
    assert_eq!(count(&foreign, "PRAGMA user_version"), 0);
}

#[test]
fn a_full_open_store_keeps_the_set_id_when_requests_lost_its_column() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    raw(&t.db()).execute_batch("ALTER TABLE requests DROP COLUMN plugin_set").unwrap();
    let row = RequestRow { ts: 9, session: "B".into(), plugin_set: Some("setx".into()), ..Default::default() };
    s.insert_request(&row).unwrap();
    assert_eq!(s.requests_for_session("B").unwrap()[0].plugin_set.as_deref(), Some("setx"));
    raw(&t.db()).execute_batch("ALTER TABLE requests DROP COLUMN plugin_set").unwrap();
    let row = RequestRow { session: "C".into(), ..row };
    s.insert_requests(&[row]).unwrap();
    assert_eq!(s.requests_for_session("C").unwrap()[0].plugin_set.as_deref(), Some("setx"));
}

fn one_set(s: &Store, name: &str) -> String {
    s.insert_plugin_set(&[PluginSetRow { plugin: name.into(), version: "1".into(), digest: "d".into(), interface: 1 }]).unwrap()
}

#[test]
fn prune_at_keeps_a_new_set_that_has_no_session_row_yet() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let id = one_set(&s, "young");
    s.prune_at(1, now).unwrap();
    assert_eq!(s.plugin_set(&id).unwrap().len(), 1);
    // A set that an old row held and a new launch writes again is young again.
    raw(&t.db()).execute("UPDATE plugin_sets SET ts = 1", []).unwrap();
    assert_eq!(one_set(&s, "young"), id);
    s.prune_at(1, now).unwrap();
    assert_eq!(s.plugin_set(&id).unwrap().len(), 1);
}

#[test]
fn prune_at_deletes_an_old_set_that_nothing_names() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let (old, young) = (one_set(&s, "old"), one_set(&s, "young"));
    raw(&t.db()).execute("UPDATE plugin_sets SET ts = ?1 WHERE set_id = ?2", rusqlite::params![now - 3 * 86_400, old]).unwrap();
    s.prune_at(1, now).unwrap();
    assert!(s.plugin_set(&old).unwrap().is_empty());
    assert_eq!(s.plugin_set(&young).unwrap().len(), 1);
}

#[test]
fn a_full_open_dates_the_sets_of_an_older_table_from_their_sessions() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    let (named, loose) = (one_set(&s, "named"), one_set(&s, "loose"));
    s.insert_plugin_session("a", &named, 9000).unwrap();
    s.insert_plugin_session("b", &named, 7000).unwrap();
    drop(s);
    raw(&t.db()).execute_batch("ALTER TABLE plugin_sets DROP COLUMN ts").unwrap();
    let before = time::OffsetDateTime::now_utc().unix_timestamp();
    drop(Store::open_with_column_check(&t.db(), &[]).unwrap());
    let ts = |id: &str| raw(&t.db()).query_row("SELECT ts FROM plugin_sets WHERE set_id = ?1", [id], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(ts(&named), 7000);
    assert!(ts(&loose) >= before);
}
