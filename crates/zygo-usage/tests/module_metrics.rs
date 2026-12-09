//! HC§6.9 "The metric contribution": the behavior table `METRICS` against the declared metrics (HC§6.1, HC§6.7 rule
//! 3), the four `MetricDecl` rows of the HC§6.9 table, and `Store::module_report` (HC-G6, HC-D17): the `results`
//! values equal `Store::report` for one filter (acceptance item 23), a missing table gives zero values, and the report
//! writes nothing. No test measures time (item 26).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use rusqlite::Connection;
use zygo_core::module::{declared, Contribution, Module, Unit};
use zygo_core::registry::{table_faults, Words};
use zygo_usage::module_metrics::{MetricValue, ModuleReport, METRICS};
use zygo_usage::*;

const WORDS: Words = Words { entry: "metric", table: "METRICS", set: "the module registry" };
const R: Rates = Rates { input: 4.0, cache_read: 0.4, write: 5.0 };
const R2: Rates = Rates { input: 40.0, cache_read: 4.0, write: 50.0 };
const RID: &str = "01J00000000000000000000000";

/// A price for each request.
fn all(m: &str, _: &str, _: u64) -> Option<Rates> {
    match m {
        "m1" => Some(R),
        "m2" => Some(R2),
        _ => None,
    }
}

/// A price for no request.
fn none(_: &str, _: &str, _: u64) -> Option<Rates> {
    None
}

/// A price for the `m1` requests only.
fn part(m: &str, _: &str, _: u64) -> Option<Rates> {
    (m == "m1").then_some(R)
}

struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Tmp {
        let d = std::env::temp_dir().join(format!("zygo-module-metrics-{}", zygo_core::ids::ulid()));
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

fn req(st: &Store, s: &str, ts: i64, model: &str, cr: u64) {
    st.insert_request(&RequestRow {
        ts,
        session: s.into(),
        agent: "claude-code".into(),
        route: "/anthropic/v1/messages".into(),
        model: model.into(),
        provider: "p1".into(),
        status: 200,
        input_tokens: 100,
        cache_read_tokens: cr,
        cache_write_tokens: 1_000,
        ..Default::default()
    })
    .unwrap();
}

fn trim(st: &Store, s: &str, ts: i64, kept: u64, rid: Option<&str>) {
    st.insert_trim(&TrimRow {
        ts,
        session: s.into(),
        agent_id: None,
        tool: "Bash".into(),
        kind: "shaped".into(),
        stored_bytes: kept + 100,
        view_bytes: 100,
        result_id: rid.map(Into::into),
        command: Some("cargo test".into()),
        shaper: Some("libtest".into()),
    })
    .unwrap();
}

fn rb(st: &Store, s: &str, read_in: &str, ts: i64, bytes: u64, rid: &str) {
    st.insert_readback(&ReadbackRow { ts, session: s.into(), read_in: read_in.into(), result_id: rid.into(), tool: "result_view".into(), bytes })
        .unwrap();
}

fn unit(st: &Store, session: &str, unit: &str, round: u32, agent: &str, began_at: i64, guard_events: &[(&str, &str, u32)]) {
    let mut ge: BTreeMap<String, BTreeMap<String, u32>> = BTreeMap::new();
    for (guard, level, n) in guard_events {
        ge.entry(guard.to_string()).or_default().insert(level.to_string(), *n);
    }
    st.insert_work_unit(&WorkUnitRow {
        unit: unit.into(),
        round,
        session: session.into(),
        agent_id: agent.into(),
        began_at,
        guard_events: ge,
        ..Default::default()
    })
    .unwrap();
}

fn call(st: &Store, session: &str, ts: i64, module: &str, tool: &str, ok: bool, latency_ms: i64) {
    st.insert_tool_call(&ToolCallRow { ts, session: session.into(), module: module.into(), tool: tool.into(), ok, latency_ms }).unwrap();
}

/// Sessions `S1` and `S2`: main-loop requests of `m1` and `m2` at 10, 20, 110 and 120 (a growing prompt); trims at 5
/// and 105 in each session; one read-back in `S2` of an `S1` result at 115; five `work_units` rows of three
/// `(session, unit)`; three `tool_calls` rows.
fn fixture(st: &Store) {
    for s in ["S1", "S2"] {
        for (ts, model, cr) in [(10, "m1", 1_000), (20, "m2", 2_000), (110, "m1", 3_000), (120, "m2", 4_000)] {
            req(st, s, ts, model, cr);
        }
    }
    trim(st, "S1", 5, 40_000, Some(RID));
    trim(st, "S1", 105, 8_000, None);
    trim(st, "S2", 5, 20_000, None);
    trim(st, "S2", 105, 12_000, None);
    // Small enough that the net spend of each filter stays above 0: an `m2` write prices it at 50 per Mtok.
    rb(st, "S1", "S2", 115, 400, RID);
    unit(st, "S1", "U-1", 1, "a", 5, &[("scope", "warn", 1)]);
    unit(st, "S1", "U-1", 2, "a", 105, &[("scope", "warn", 2), ("scope", "block", 1)]);
    unit(st, "S1", "U-2", 1, "a", 5, &[("trailers", "warn", 3)]);
    unit(st, "S1", "U-2", 1, "b", 5, &[]);
    unit(st, "S2", "U-1", 1, "a", 5, &[("scope", "block", 4), ("trailers", "warn", 1)]);
    call(st, "S1", 10, "results", "result_view", true, 5);
    call(st, "S1", 110, "work_units", "work_begin", false, 7);
    call(st, "S2", 20, "results", "result_view", true, 9);
}

fn f0() -> Filter {
    Filter::default()
}
fn fs() -> Filter {
    Filter { session: Some("S1".into()), since: None }
}
fn ft() -> Filter {
    Filter { session: None, since: Some(100) }
}

fn rows() -> Vec<&'static str> {
    METRICS.iter().map(|m| m.name).collect()
}

/// The value of the metric `name` of `r`.
fn value(r: &ModuleReport, name: &str) -> MetricValue {
    r.metrics.iter().find(|m| m.name == name).unwrap_or_else(|| panic!("no metric {name}")).value
}

fn filled() -> (Tmp, Store) {
    let t = Tmp::new();
    let st = Store::open(&t.db()).unwrap();
    fixture(&st);
    (t, st)
}

/// A store at `t` (with the fixture when `fill`), then the tables `drop` dropped, opened read-only.
fn store_without(t: &Tmp, fill: bool, drop_tables: &[&str]) -> Store {
    let st = Store::open(&t.db()).unwrap();
    if fill {
        fixture(&st);
    }
    drop(st);
    let c = Connection::open(t.db()).unwrap();
    for name in drop_tables {
        c.execute_batch(&format!("DROP TABLE {name}")).unwrap();
    }
    drop(c);
    Store::open_read_only(&t.db()).unwrap()
}

/// The declared metrics that a module owns: the metrics of the table. `units` and `guard_events` are declarations of
/// `PLUGIN_DECLS` (the plugin `zygo-work`, PH-24) with no row.
fn module_metrics() -> Vec<&'static str> {
    declared(Contribution::Metric).into_iter().filter(|n| zygo_core::module::owner(Contribution::Metric, n).is_some()).collect()
}

#[test] // HC§6.1, HC§6.7 rule 3
fn metrics_table_matches_the_declared_metrics() {
    assert_eq!(declared(Contribution::Metric), ["kept_out", "spend_avoided", "units", "guard_events"]);
    let names = module_metrics();
    assert_eq!(names, ["kept_out", "spend_avoided"]);
    assert_eq!(table_faults(&WORDS, &names, &rows()), Vec::<String>::new());
}

#[test] // HC§6.7 rule 3, texts 1 and 3
fn metrics_planted_row_with_no_declaration_is_a_fault() {
    let names = module_metrics();
    let mut planted = rows();
    planted.push("planted");
    assert_eq!(table_faults(&WORDS, &names, &planted), ["METRICS row planted: no metric of the module registry has this id"]);
    let mut more = names.clone();
    more.push("planted");
    assert_eq!(table_faults(&WORDS, &more, &rows()), ["metric planted: no row in the METRICS table"]);
}

#[test] // HC§6.9 table of four metrics; HC§6.2
fn metrics_descriptors_hold_the_four_rows_of_the_table() {
    for module in Module::ALL {
        let got: Vec<(&str, &str, Unit)> = module.spec().metrics.iter().map(|d| (d.name, d.label, d.unit)).collect();
        let want: Vec<(&str, &str, Unit)> = match module.as_str() {
            "results" => {
                vec![("kept_out", "tokens kept out of context (estimate)", Unit::Tokens), ("spend_avoided", "estimated spend avoided", Unit::Usd)]
            }
            "work_units" => vec![("units", "work units", Unit::Count), ("guard_events", "guard events", Unit::Count)],
            _ => vec![],
        };
        assert_eq!(got, want, "metrics of {module}");
    }
}

#[test] // item 23
fn metrics_results_equal_store_report_for_each_filter_and_rates() {
    let (_t, st) = filled();
    let rates: [(&str, &dyn Fn(&str, &str, u64) -> Option<Rates>); 3] = [("all", &all), ("none", &none), ("part", &part)];
    let mut kept = Vec::new();
    for f in [f0(), fs(), ft()] {
        for (which, r) in rates {
            let (_, v) = st.report(&f, r).unwrap();
            let m = st.module_report(&f, r).unwrap();
            assert_eq!(value(&m, "kept_out"), MetricValue::Tokens(v.kept_out_tokens), "kept_out {f:?} {which}");
            assert_eq!(value(&m, "spend_avoided"), MetricValue::Usd { usd: v.spend_usd, unpriced: v.unpriced }, "spend_avoided {f:?} {which}");
            match which {
                "all" => assert!(v.unpriced == 0 && v.spend_usd > 0.0, "{f:?} {which}: {v:?}"),
                "none" => assert!(v.unpriced > 0 && v.spend_usd == 0.0, "{f:?} {which}: {v:?}"),
                _ => assert!(v.unpriced > 0 && v.spend_usd > 0.0, "{f:?} {which}: {v:?}"),
            }
        }
        kept.push(st.report(&f, &all).unwrap().1.kept_out_tokens);
    }
    assert!(kept[0] != kept[1] && kept[0] != kept[2] && kept[1] != kept[2], "{kept:?}");
}

#[test] // HC§6.9 `units`, `guard_events`: metrics of the plugin `zygo-work` (PH-24); the core report has no row of them,
        // and the rows of the plugin's call hold the `work_units` rows of each filter
fn metrics_units_and_guard_events_for_each_filter() {
    let (_t, st) = filled();
    let mut seen = Vec::new();
    for f in [f0(), fs(), ft()] {
        let rows = st.work_units(&f).unwrap();
        let m = st.module_report(&f, &all).unwrap();
        assert!(m.metrics.iter().all(|r| r.name != "units" && r.name != "guard_events"), "{f:?}: {:?}", m.metrics);
        let given: serde_json::Value = serde_json::from_str(&st.metric_rows(&f).unwrap()).unwrap();
        assert_eq!(given["work_units"].as_array().unwrap().len(), rows.len(), "metric rows {f:?}");
        if f == f0() {
            assert_eq!(rows.len(), 5);
        }
        seen.push(rows.len());
    }
    assert!(seen[0] != seen[1] && seen[0] != seen[2], "{seen:?}");
}

#[test] // Produces: `metrics` in `Module::ALL` order, then declaration order
fn metrics_module_report_order_and_tools() {
    let (_t, st) = filled();
    for f in [f0(), fs()] {
        let m = st.module_report(&f, &all).unwrap();
        let order: Vec<(&str, &str)> = m.metrics.iter().map(|r| (r.module.as_str(), r.name)).collect();
        assert_eq!(order, [("results", "kept_out"), ("results", "spend_avoided")], "PH-24: `units` and `guard_events` are of zygo-work");
        assert_eq!(m.tools, st.tool_call_stats(&f).unwrap(), "{f:?}");
    }
    let a = st.module_report(&f0(), &all).unwrap().tools;
    let b = st.module_report(&fs(), &all).unwrap().tools;
    assert!(!a.is_empty() && a != b, "{a:?} {b:?}");
}

#[test] // HC§6.9: a missing table gives zero values and no error
fn metrics_missing_tables_give_zero_values_and_no_error() {
    let t = Tmp::new();
    let st = store_without(&t, false, &["tool_calls", "readbacks", "work_units"]);
    let m = st.module_report(&f0(), &all).unwrap();
    assert_eq!(m.tools, vec![]);
    let values: Vec<MetricValue> = m.metrics.iter().map(|r| r.value).collect();
    assert_eq!(values, [MetricValue::Tokens(0), MetricValue::Usd { usd: 0.0, unpriced: 0 }]);

    let t = Tmp::new();
    let st = store_without(&t, true, &["tool_calls"]);
    let m = st.module_report(&f0(), &all).unwrap();
    assert_eq!(m.tools, vec![]);

    let t = Tmp::new();
    let st = store_without(&t, true, &["readbacks"]);
    let m = st.module_report(&f0(), &all).unwrap();
    let (_, v) = st.report(&f0(), &all).unwrap();
    assert_eq!(value(&m, "kept_out"), MetricValue::Tokens(v.kept_out_tokens));
    assert!(v.kept_out_tokens > 0);

    let t = Tmp::new();
    let st = store_without(&t, true, &["work_units"]);
    let m = st.module_report(&f0(), &all).unwrap();
    assert!(!m.tools.is_empty());
}

#[test] // HC§6.9: one read transaction; it writes nothing
fn metrics_module_report_writes_nothing() {
    let t = Tmp::new();
    let db = t.db();
    let st = Store::open(&db).unwrap();
    fixture(&st);
    drop(st);
    let b0 = std::fs::read(&db).unwrap();
    // A bound of the busy wait, not a measure (item 26).
    let st = Store::open_bounded(&db, Duration::from_secs(1)).unwrap();
    for f in [f0(), fs(), ft()] {
        st.module_report(&f, &all).unwrap();
    }
    drop(st);
    let b1 = std::fs::read(&db).unwrap();
    assert!(b0 == b1, "usage.db changed");
    assert!(!t.0.join("usage.db-wal").exists(), "a -wal file is left");
}

#[test] // P2: one bad `guard_events` row adds no events to the usage report (US-1); the module report reads no `guard_events` since PH-24
        // (the plugin `zygo-work` gets the row with `null`, `Store::metric_rows`)
fn metrics_invalid_guard_events_json_adds_no_events_to_the_usage_report() {
    let (t, st) = filled();
    Connection::open(t.db())
        .unwrap()
        .execute(
            "INSERT INTO work_units (unit, round, session, agent_id, began_at, tool_calls, failed_calls, check_ran, check_passed, guard_events, levels) \
             VALUES ('U-9', 1, 'S3', 'a', 5, 0, 0, 0, 0, '{', '{}')",
            [],
        )
        .unwrap();
    assert!(st.report(&f0(), &all).is_ok());
    assert!(st.module_report(&f0(), &all).is_ok());
    assert!(st.report(&fs(), &all).is_ok());
    assert!(st.module_report(&fs(), &all).is_ok());
}
