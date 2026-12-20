use rusqlite::Connection;
use std::path::PathBuf;
use zygo_core::Agent;
use zygo_usage::*;

const R: Rates = Rates { input: 4.0, cache_read: 0.4, write: 5.0 };
const RID: &str = "01J00000000000000000000000";
fn rates(m: &str, _: &str, _: u64) -> Option<Rates> {
    match m {
        "m1" => Some(R),
        "m2" => Some(Rates { input: 40.0, cache_read: 4.0, write: 50.0 }),
        _ => None,
    }
}
struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Tmp {
        let d = std::env::temp_dir().join(format!("zygo-savings-{}", zygo_core::ids::ulid()));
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
fn row(s: &str, ts: i64, agent_id: Option<&str>, class: Option<&str>, model: &str, cr: u64, cw: u64) -> RequestRow {
    RequestRow {
        ts,
        session: s.into(),
        agent: "claude-code".into(),
        route: "/anthropic/v1/messages".into(),
        agent_id: agent_id.map(Into::into),
        request_class: class.map(Into::into),
        compaction: class == Some("compaction"),
        model: model.into(),
        provider: "p1".into(),
        status: 200,
        input_tokens: 100,
        cache_read_tokens: cr,
        cache_write_tokens: cw,
        ..Default::default()
    }
}
#[allow(clippy::too_many_arguments)]
fn req(st: &Store, s: &str, ts: i64, agent_id: Option<&str>, class: Option<&str>, model: &str, cr: u64, cw: u64) {
    st.insert_request(&row(s, ts, agent_id, class, model, cr, cw)).unwrap();
}
fn trim(s: &str, ts: i64, agent_id: Option<&str>, kept: u64, rid: Option<&str>) -> TrimRow {
    TrimRow {
        ts,
        session: s.into(),
        agent_id: agent_id.map(Into::into),
        tool: "Bash".into(),
        kind: "shaped".into(),
        stored_bytes: kept + 100,
        view_bytes: 100,
        result_id: rid.map(Into::into),
        command: Some("cargo test".into()),
        shaper: Some("libtest".into()),
    }
}
fn rb(s: &str, read_in: &str, ts: i64, bytes: u64, rid: &str) -> ReadbackRow {
    ReadbackRow { ts, session: s.into(), read_in: read_in.into(), result_id: rid.into(), tool: "result_view".into(), bytes }
}
fn sess(s: &str) -> Filter {
    Filter { session: Some(s.into()), since: None }
}
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}
/// Two growing main-loop rows (write, then read: 5.4 per Mtok with m1) and two subagent `a1` rows with `sub_model`.
fn two_contexts(st: &Store, s: &str, ts: [i64; 2], main_model: &str, sub_model: &str) {
    for (t, cr) in [(ts[0], 1_000), (ts[1], 2_000)] {
        req(st, s, t, None, None, main_model, cr, 1_000);
        req(st, s, t, Some("a1"), None, sub_model, cr, 1_000);
    }
}
/// O§6.3 worked example in session "S": the rows of tests/carry.rs `example()`, the trim (40,000 bytes) at 100,
/// the read-back (4,000 bytes) at 155.
fn worked_example(st: &Store) {
    for (ts, cr, cw) in [
        (90, 10_000, 2_000),
        (110, 10_000, 12_000),
        (120, 22_000, 1_000),
        (130, 23_000, 1_000),
        (140, 24_000, 1_000),
        (150, 25_000, 1_000),
        (160, 0, 27_000),
        (170, 27_000, 500),
        (180, 27_500, 100),
    ] {
        req(st, "S", ts, None, if ts == 170 { Some("compaction") } else { None }, "m1", cr, cw);
    }
    st.insert_trim(&trim("S", 100, None, 40_000, Some(RID))).unwrap();
    st.insert_readback(&rb("S", "S", 155, 4_000, RID)).unwrap();
}
fn key(tool: &str, command: &str, shaper: &str, views: u64, readbacks: u64, kept: i64, usd: f64) -> SavingsKey {
    SavingsKey { tool: tool.into(), command: command.into(), shaper: shaper.into(), views, readbacks, kept_out_bytes: kept, spend_usd: usd }
}
fn open(t: &Tmp) -> Store {
    Store::open(&t.db()).unwrap()
}

#[test]
fn savings_worked_example_is_0_1146_and_9000_tokens() {
    let t = Tmp::new();
    let st = open(&t);
    worked_example(&st);
    let v = st.savings(&Filter::default(), &rates).unwrap();
    assert!(near(v.spend_usd, 0.1146), "{}", v.spend_usd);
    assert_eq!((v.kept_out_bytes, v.kept_out_tokens, v.bytes_read_back, v.views, v.readbacks, v.unpriced), (36_000, 9_000, 4_000, 1, 1, 0));
    assert_eq!(v.by_key.len(), 1);
    let k = &v.by_key[0];
    assert_eq!(
        (k.tool.as_str(), k.command.as_str(), k.shaper.as_str(), k.views, k.readbacks, k.kept_out_bytes),
        ("Bash", "cargo test", "libtest", 1, 1, 36_000)
    );
    assert!(near(k.spend_usd, 0.1146), "{}", k.spend_usd);
}

#[test]
fn savings_growing_context_reads_after_the_first_row() {
    let t = Tmp::new();
    let st = open(&t);
    for (ts, cr, cw) in [(10, 100, 1_000), (20, 1_100, 2_000), (30, 3_100, 4_000), (40, 7_100, 8_000)] {
        req(&st, "G", ts, None, None, "m1", cr, cw);
    }
    st.insert_trim(&trim("G", 5, None, 4_000_000, None)).unwrap();
    let v = st.savings(&Filter::default(), &rates).unwrap();
    assert!(near(v.spend_usd, 5.0 + 3.0 * 0.4), "{}", v.spend_usd);
}

#[test]
fn savings_cut_before_the_first_request_adds_0() {
    let t = Tmp::new();
    let st = open(&t);
    for (ts, cr, cw) in [(10, 40_000, 10_000), (30, 0, 20_000), (40, 20_000, 1_000)] {
        req(&st, "C", ts, None, None, "m1", cr, cw);
    }
    st.insert_trim(&trim("C", 20, None, 40_000, None)).unwrap();
    let v = st.savings(&Filter { session: Some("C".into()), since: Some(20) }, &rates).unwrap();
    assert_eq!(v.spend_usd, 0.0);
    assert_eq!(v.kept_out_tokens, 10_000);
}

#[test]
fn savings_subagent_trim_carried_by_own_rows_only() {
    let t = Tmp::new();
    let st = open(&t);
    two_contexts(&st, "S", [10, 20], "m2", "m1");
    st.insert_trim(&trim("S", 5, Some("a1"), 4_000_000, None)).unwrap();
    let v = st.savings(&Filter::default(), &rates).unwrap();
    assert!(near(v.spend_usd, 5.4), "{}", v.spend_usd);
}

#[test]
fn savings_auxiliary_row_carries_nothing() {
    let t = Tmp::new();
    let st = open(&t);
    req(&st, "A", 10, None, None, "m1", 1_000, 1_000);
    req(&st, "A", 20, None, Some("auxiliary"), "m2", 0, 100);
    req(&st, "A", 30, None, Some("main"), "m1", 2_000, 1_000);
    st.insert_trim(&trim("A", 5, None, 4_000_000, None)).unwrap();
    let v = st.savings(&Filter::default(), &rates).unwrap();
    assert!(near(v.spend_usd, 5.4), "{}", v.spend_usd);
}

#[test]
fn savings_opencode_trim_counts_first_row_only() {
    let t = Tmp::new();
    let st = open(&t);
    for (ts, cr, cw) in [(10, 100, 1_000), (20, 1_100, 2_000), (30, 3_100, 4_000), (40, 7_100, 8_000)] {
        st.insert_request(&RequestRow { agent: "opencode".parse::<Agent>().unwrap().as_str().into(), ..row("O", ts, None, None, "m1", cr, cw) })
            .unwrap();
    }
    st.insert_trim(&trim("O", 5, None, 4_000_000, None)).unwrap();
    let v = st.savings(&Filter::default(), &rates).unwrap();
    assert!(near(v.spend_usd, 5.0), "{}", v.spend_usd);
}

#[test]
fn savings_readback_in_s2_of_s1_result() {
    let t = Tmp::new();
    let st = open(&t);
    req(&st, "S1", 110, Some("a1"), None, "m1", 1_000, 1_000);
    req(&st, "S1", 120, Some("a1"), None, "m1", 2_000, 1_000);
    req(&st, "S1", 210, None, None, "m2", 1_000, 1_000);
    req(&st, "S1", 220, None, None, "m2", 2_000, 1_000);
    two_contexts(&st, "S2", [210, 220], "m1", "m2");
    st.insert_trim(&trim("S1", 100, Some("a1"), 40_000, Some(RID))).unwrap();
    st.insert_readback(&rb("S1", "S2", 200, 4_000, RID)).unwrap();
    let v1 = st.savings(&sess("S1"), &rates).unwrap();
    assert!(near(v1.spend_usd, 0.054 - 0.0054), "{}", v1.spend_usd);
    assert_eq!((v1.readbacks, v1.bytes_read_back, v1.kept_out_bytes, v1.kept_out_tokens), (1, 4_000, 36_000, 9_000));
    assert_eq!(st.savings(&sess("S2"), &rates).unwrap(), Savings::default());
}

#[test]
fn savings_doubled_rates_double_spend() {
    let t = Tmp::new();
    let st = open(&t);
    worked_example(&st);
    let double = |m: &str, _: &str, _: u64| (m == "m1").then_some(Rates { input: 8.0, cache_read: 0.8, write: 10.0 });
    let v1 = st.savings(&Filter::default(), &rates).unwrap();
    let v2 = st.savings(&Filter::default(), &double).unwrap();
    assert!(near(v2.spend_usd, 0.2292), "{}", v2.spend_usd);
    assert!(near(v2.spend_usd, 2.0 * v1.spend_usd));
}

#[test]
fn savings_97d8767_database_reads_dash_keys() {
    let t = Tmp::new();
    let db = t.db();
    let c = Connection::open(&db).unwrap();
    c.execute_batch(SCHEMA).unwrap();
    c.execute_batch(
        "DROP TABLE readbacks; ALTER TABLE trims DROP COLUMN result_id; ALTER TABLE trims DROP COLUMN command; \
        ALTER TABLE trims DROP COLUMN shaper; PRAGMA user_version = 1",
    )
    .unwrap();
    c.execute(
        "INSERT INTO trims (ts, session, agent_id, tool, kind, stored_bytes, view_bytes) VALUES (5, 'S1', NULL, 'Bash', 'head', 1000, 100)",
        [],
    )
    .unwrap();
    drop(c);
    let v = Store::open_read_only(&db).unwrap().savings(&Filter::default(), &rates).unwrap();
    assert_eq!(v.bytes_read_back, 0);
    assert_eq!(v.by_key, vec![key("Bash", "-", "-", 1, 0, 900, 0.0)]);
}

#[test]
fn savings_unpriced_counts_distinct_rowids() {
    let t = Tmp::new();
    let st = open(&t);
    for (ts, m, cr) in [(10, "m1", 1_000), (20, "unknown", 2_000), (30, "m1", 3_000)] {
        req(&st, "U", ts, None, None, m, cr, 1_000);
    }
    st.insert_trim(&trim("U", 5, None, 4_000_000, None)).unwrap();
    st.insert_trim(&trim("U", 6, None, 4_000_000, None)).unwrap();
    let v = st.savings(&Filter::default(), &rates).unwrap();
    assert_eq!(v.unpriced, 1);
    assert!(near(v.spend_usd, 2.0 * 5.4), "{}", v.spend_usd);
}

#[test]
fn savings_no_request_rows_adds_0_keeps_tokens() {
    let t = Tmp::new();
    let st = open(&t);
    st.insert_trim(&trim("N", 5, None, 40_000, None)).unwrap();
    let v = st.savings(&Filter::default(), &rates).unwrap();
    assert_eq!((v.spend_usd, v.kept_out_tokens, v.unpriced), (0.0, 10_000, 0));
}

#[test]
fn savings_readback_without_trim_row_is_dash_key_in_main_loop() {
    let t = Tmp::new();
    let st = open(&t);
    two_contexts(&st, "R", [10, 20], "m1", "m2");
    st.insert_readback(&rb("R", "R", 5, 4_000, RID)).unwrap();
    let v = st.savings(&Filter::default(), &rates).unwrap();
    assert!(near(v.spend_usd, -0.0054), "{}", v.spend_usd);
    assert_eq!((v.kept_out_bytes, v.kept_out_tokens), (-4_000, -1_000));
    assert_eq!(v.by_key.len(), 1);
    let k = &v.by_key[0];
    assert_eq!((k.tool.as_str(), k.command.as_str(), k.shaper.as_str(), k.readbacks), ("-", "-", "-", 1));
}

#[test]
fn savings_readback_in_trim_session_carried_by_trim_context() {
    let t = Tmp::new();
    let st = open(&t);
    two_contexts(&st, "S", [10, 20], "m2", "m1");
    st.insert_trim(&trim("S", 5, Some("a1"), 40_000, Some(RID))).unwrap();
    st.insert_readback(&rb("S", "S", 15, 4_000, RID)).unwrap();
    let v = st.savings(&Filter::default(), &rates).unwrap();
    assert!(near(v.spend_usd, 0.054 - 0.005), "{}", v.spend_usd);
}

#[test]
fn savings_by_key_sorted_largest_first() {
    let t = Tmp::new();
    let st = open(&t);
    st.insert_trim(&TrimRow { command: Some("git diff".into()), shaper: Some("diff".into()), ..trim("K", 1, None, 100, None) }).unwrap();
    st.insert_trim(&trim("K", 1, None, 300, None)).unwrap();
    st.insert_trim(&TrimRow { tool: "Read".into(), command: None, shaper: Some("size".into()), ..trim("K", 1, None, 200, None) }).unwrap();
    st.insert_readback(&rb("K", "K", 1, 50, RID)).unwrap();
    let v = st.savings(&Filter::default(), &rates).unwrap();
    assert_eq!(
        v.by_key,
        vec![
            key("Bash", "cargo test", "libtest", 1, 0, 300, 0.0),
            key("Read", "-", "size", 1, 0, 200, 0.0),
            key("Bash", "git diff", "diff", 1, 0, 100, 0.0),
            key("-", "-", "-", 0, 1, -50, 0.0)
        ]
    );
}

#[test]
fn savings_since_filter_leaves_out_earlier_events() {
    let t = Tmp::new();
    let st = open(&t);
    st.insert_trim(&trim("F", 10, None, 1_000, None)).unwrap();
    st.insert_trim(&trim("F", 30, None, 2_000, None)).unwrap();
    st.insert_readback(&rb("F", "F", 10, 100, RID)).unwrap();
    st.insert_readback(&rb("F", "F", 30, 200, RID)).unwrap();
    let v = st.savings(&Filter { session: None, since: Some(20) }, &rates).unwrap();
    assert_eq!((v.kept_out_bytes, v.bytes_read_back), (2_000 - 200, 200));
}

#[test]
fn savings_negative_readback_bytes_saturate_and_agree() {
    let t = Tmp::new();
    let st = open(&t);
    Connection::open(t.db())
        .unwrap()
        .execute(
            "INSERT INTO readbacks (ts, session, read_in, result_id, tool, bytes) VALUES (5, 'M', 'M', ?1, 'result_view', ?2)",
            rusqlite::params![RID, i64::MIN],
        )
        .unwrap();
    let v = st.savings(&Filter::default(), &rates).unwrap();
    assert_eq!((v.kept_out_bytes, v.bytes_read_back), (i64::MAX, i64::MAX as u64));
    assert_eq!(v.kept_out_bytes.unsigned_abs(), v.bytes_read_back);
}

#[test]
fn savings_readbacks_without_result_id_column_are_dash_key_in_main_loop() {
    let t = Tmp::new();
    let st = open(&t);
    two_contexts(&st, "R", [10, 20], "m1", "m2");
    st.insert_readback(&rb("R", "R", 5, 4_000, RID)).unwrap();
    Connection::open(t.db()).unwrap().execute_batch("ALTER TABLE trims DROP COLUMN result_id").unwrap();
    let v = st.savings(&Filter::default(), &rates).unwrap();
    assert!(near(v.spend_usd, -0.0054), "{}", v.spend_usd);
    assert_eq!((v.readbacks, v.bytes_read_back, v.kept_out_bytes), (1, 4_000, -4_000));
    assert_eq!(v.by_key, vec![key("-", "-", "-", 0, 1, -4_000, v.by_key[0].spend_usd)]);
    assert!(near(v.by_key[0].spend_usd, -0.0054));
}

fn untrimmed(s: &str, ts: i64, agent_id: Option<&str>, tool: &str, cmd: Option<&str>, bytes: u64) -> UntrimmedRow {
    UntrimmedRow {
        ts,
        session: s.into(),
        agent_id: agent_id.map(Into::into),
        tool: tool.into(),
        kind: "below_threshold".into(),
        command: cmd.map(Into::into),
        bytes,
    }
}

#[test]
fn untrimmed_observations_price_under_carry_across_cuts_and_cache_expiries() {
    let t = Tmp::new();
    let st = open(&t);
    // Request sequence matching worked-example carry dynamics:
    // ts=110: write (5.0), ts=120: read (0.4), ts=130: cache expiry cr=0 -> write (5.0),
    // ts=140: read (0.4), ts=150: compaction (0.4, then stop), ts=160: half-prompt cut after 150.
    for (ts, cr, cw, class) in [
        (90, 10_000, 2_000, None),
        (110, 10_000, 12_000, None),
        (120, 22_000, 1_000, None),
        (130, 0, 23_000, None),
        (140, 23_000, 1_000, None),
        (150, 24_000, 1_000, Some("compaction")),
        (160, 1_000, 100, None),
        (170, 1_000, 1_000, None),
    ] {
        req(&st, "U1", ts, None, class, "m1", cr, cw);
    }
    // Separate subagent context with only one write row (5.0 per Mtok).
    req(&st, "U1", 115, Some("a1"), None, "m1", 1_000, 1_000);

    // Untrimmed observations at ts=100 in main loop: carried over 110 (5.0) + 120 (0.4) + 130 (5.0) + 140 (0.4) + 150 (0.4) = 11.2 / Mtok.
    // 40_000 bytes = 10_000 tokens -> 0.01 * 11.2 = 0.112 USD.
    st.insert_untrimmed(&untrimmed("U1", 100, None, "Bash", Some("cargo build"), 40_000)).unwrap();
    // Non-Bash observation (null command -> "-") at ts=112 in subagent a1: carried over 115 (5.0 / Mtok).
    // 8_000 bytes = 2_000 tokens -> 0.002 * 5.0 = 0.010 USD.
    st.insert_untrimmed(&untrimmed("U1", 112, Some("a1"), "Read", None, 8_000)).unwrap();
    // Observation at ts=155 sits before the half-prompt cut at ts=160 (2*1200 < 25100), so it carries 0.0.
    st.insert_untrimmed(&untrimmed("U1", 155, None, "Bash", Some("cut"), 4_000)).unwrap();
    // Observation after ts=160 (ts=165, ts=166) is carried over ts=170 (write=5.0 / Mtok): 4_000 bytes -> 0.005 USD.
    st.insert_untrimmed(&untrimmed("U1", 165, None, "Bash", Some("other"), 2_000)).unwrap();
    st.insert_untrimmed(&untrimmed("U1", 166, None, "Bash", Some("other"), 2_000)).unwrap();

    // Unpriced request in another session does not pollute `Savings::unpriced` when only untrimmed exists.
    req(&st, "U2", 200, None, None, "unknown", 1_000, 1_000);
    st.insert_untrimmed(&untrimmed("U2", 190, None, "Bash", Some("git status"), 100_000)).unwrap();

    let v = st.savings(&sess("U1"), &rates).unwrap();
    assert_eq!((v.views, v.readbacks, v.kept_out_bytes, v.kept_out_tokens, v.unpriced), (0, 0, 0, 0, 0));
    assert_eq!(v.spend_usd, 0.0);
    assert!(v.by_key.is_empty());
    assert_eq!(v.missed_by_key.len(), 4);
    assert_eq!(
        (&v.missed_by_key[0].tool, &v.missed_by_key[0].command, v.missed_by_key[0].calls, v.missed_by_key[0].bytes),
        (&"Bash".to_string(), &"cargo build".to_string(), 1, 40_000)
    );
    assert!(near(v.missed_by_key[0].spend_usd, 0.112), "{}", v.missed_by_key[0].spend_usd);
    assert_eq!(
        (&v.missed_by_key[1].tool, &v.missed_by_key[1].command, v.missed_by_key[1].calls, v.missed_by_key[1].bytes),
        (&"Read".to_string(), &"-".to_string(), 1, 8_000)
    );
    assert!(near(v.missed_by_key[1].spend_usd, 0.010), "{}", v.missed_by_key[1].spend_usd);
    assert_eq!(
        (&v.missed_by_key[2].tool, &v.missed_by_key[2].command, v.missed_by_key[2].calls, v.missed_by_key[2].bytes),
        (&"Bash".to_string(), &"other".to_string(), 2, 4_000)
    );
    assert!(near(v.missed_by_key[2].spend_usd, 0.005), "{}", v.missed_by_key[2].spend_usd);
    assert_eq!(v.missed_by_key[3], MissedKey { tool: "Bash".into(), command: "cut".into(), calls: 1, bytes: 4_000, spend_usd: 0.0 });

    // Filter `since` selects untrimmed events >= since while reading Q_C without since.
    let v_since = st.savings(&Filter { session: Some("U1".into()), since: Some(165) }, &rates).unwrap();
    assert_eq!(v_since.missed_by_key.len(), 1);
    assert_eq!(v_since.missed_by_key[0].command, "other");
    assert!(near(v_since.missed_by_key[0].spend_usd, 0.005), "{}", v_since.missed_by_key[0].spend_usd);

    // In U2 (0 spend_usd across keys), ranking falls back to bytes desc.
    let v2 = st.savings(&sess("U2"), &rates).unwrap();
    assert_eq!(v2.unpriced, 0);
    assert_eq!(v2.missed_by_key, vec![MissedKey { tool: "Bash".into(), command: "git status".into(), calls: 1, bytes: 100_000, spend_usd: 0.0 }]);
}

#[test]
fn older_database_without_untrimmed_reads_as_empty_and_upgrades_without_bump() {
    let t = Tmp::new();
    let db = t.db();
    let c = Connection::open(&db).unwrap();
    c.execute_batch(SCHEMA).unwrap();
    c.execute_batch("DROP TABLE untrimmed; PRAGMA user_version = 1").unwrap();
    drop(c);

    // Read-only open succeeds and reads untrimmed as empty in savings & daily_report.
    let ro = Store::open_read_only(&db).unwrap();
    assert!(ro.savings(&Filter::default(), &rates).unwrap().missed_by_key.is_empty());
    assert!(ro.daily_report(&Filter::default(), &rates).unwrap().is_empty());
    drop(ro);

    // Bounded open rejects insert_untrimmed without creating the table.
    let bounded = Store::open_bounded(&db, store::HOOK_DB_BOUND).unwrap();
    assert!(bounded.insert_untrimmed(&untrimmed("S", 10, None, "Bash", Some("ls"), 100)).is_err());
    bounded.prune_at(30, 1_000_000).unwrap();
    drop(bounded);
    let has_tbl: bool = Connection::open(&db)
        .unwrap()
        .query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'untrimmed')", [], |r| r.get(0))
        .unwrap();
    assert!(!has_tbl);

    // Full open creates untrimmed and keeps SCHEMA_VERSION == 1.
    let st = Store::open(&db).unwrap();
    let ver: i64 = Connection::open(&db).unwrap().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(ver, 1);
    assert_eq!(store::SCHEMA_VERSION, 1);
    st.insert_untrimmed(&untrimmed("S", 10, None, "Bash", Some("ls"), 100)).unwrap();
    assert_eq!(st.savings(&Filter::default(), &rates).unwrap().missed_by_key.len(), 1);
}

#[test]
fn prune_removes_aged_untrimmed_rows_and_keeps_recent() {
    let t = Tmp::new();
    let st = open(&t);
    let now = 10_000_000;
    let cutoff = now - 7 * 86_400;
    st.insert_untrimmed(&untrimmed("old", cutoff - 1, None, "Bash", Some("ls"), 500)).unwrap();
    st.insert_untrimmed(&untrimmed("edge", cutoff, None, "Bash", Some("pwd"), 600)).unwrap();
    st.insert_untrimmed(&untrimmed("new", now - 100, None, "Read", None, 700)).unwrap();

    st.prune_at(0, now).unwrap();
    assert_eq!(st.savings(&Filter::default(), &rates).unwrap().missed_by_key.len(), 3);

    st.prune_at(7, now).unwrap();
    let v = st.savings(&Filter::default(), &rates).unwrap();
    let mut keys: Vec<(String, String, u64)> = v.missed_by_key.iter().map(|k| (k.tool.clone(), k.command.clone(), k.bytes)).collect();
    keys.sort();
    assert_eq!(keys, vec![("Bash".into(), "pwd".into(), 600), ("Read".into(), "-".into(), 700)]);
}

#[test]
fn untrimmed_rejects_overflow_and_clamps_negative_stored_bytes() {
    let t = Tmp::new();
    let st = open(&t);
    assert!(st.insert_untrimmed(&untrimmed("S", 10, None, "Bash", Some("ls"), u64::MAX)).is_err());
    Connection::open(t.db())
        .unwrap()
        .execute("INSERT INTO untrimmed (ts, session, agent_id, tool, kind, command, bytes) VALUES (10, 'S', NULL, 'Bash', 'k', 'ls', -50)", [])
        .unwrap();
    let v = st.savings(&sess("S"), &rates).unwrap();
    assert_eq!(v.missed_by_key, vec![MissedKey { tool: "Bash".into(), command: "ls".into(), calls: 1, bytes: 0, spend_usd: 0.0 }]);
    let daily = st.daily_report(&sess("S"), &rates).unwrap();
    assert_eq!(daily.len(), 1);
    assert_eq!(daily[0].untrimmed_bytes, 0);
}

#[test]
fn daily_report_buckets_utc_calendar_days() {
    let t = Tmp::new();
    let st = open(&t);
    // 2026-12-15T00:00:00Z = 1797292800
    // 2026-12-15T23:59:59Z = 1797379199
    // 2026-12-16T00:00:00Z = 1797379200
    // 2026-12-17T12:00:00Z = 1797508800
    let d1_end = 1_797_379_199;
    let d2_start = 1_797_379_200;
    let d3_noon = 1_797_508_800;

    // Day 1: 1 request ($0.25), 1 trim at d1_end carried by Day 2 request (write=5.0 / Mtok on 40_000 bytes = 0.05), 1 untrimmed (300 bytes)
    st.insert_request(&RequestRow { estimated_usd: 0.25, ..row("D", d1_end - 10, None, None, "m1", 1_000, 1_000) }).unwrap();
    st.insert_trim(&trim("D", d1_end, None, 40_000, Some(RID))).unwrap();
    st.insert_untrimmed(&untrimmed("D", d1_end, None, "Bash", Some("cargo check"), 300)).unwrap();

    // Day 2: 2 requests ($1.50 + $0.50 = $2.00), 1 readback of 50_000 bytes (no trim on day 2 -> negative net tokens!)
    // Readback at d2_start + 5 is carried by second request on day 2 (d2_start + 20, cr=0 -> write=5.0 / Mtok on -50_000 bytes = -0.0625)
    st.insert_request(&RequestRow { estimated_usd: 1.50, ..row("D", d2_start, None, None, "m1", 10_000, 1_000) }).unwrap();
    st.insert_readback(&rb("D", "D", d2_start + 5, 50_000, RID)).unwrap();
    st.insert_request(&RequestRow { estimated_usd: 0.50, ..row("D", d2_start + 20, None, None, "m1", 0, 20_000) }).unwrap();
    st.insert_untrimmed(&untrimmed("D", d2_start + 30, None, "Read", None, 1_200)).unwrap();

    // Day 3: untrimmed only (no requests, no trims)
    st.insert_untrimmed(&untrimmed("D", d3_noon, None, "Grep", None, 450)).unwrap();

    // Other session to test Filter::session
    st.insert_untrimmed(&untrimmed("OTHER", d3_noon, None, "Bash", Some("ls"), 9_999)).unwrap();

    let rows = st.daily_report(&sess("D"), &rates).unwrap();
    assert_eq!(rows.len(), 3);

    assert_eq!(rows[0].day, "2026-12-15");
    assert_eq!(rows[0].requests, 1);
    assert!(near(rows[0].estimated_usd, 0.25));
    assert_eq!(rows[0].bytes_trimmed, 40_000);
    assert_eq!(rows[0].bytes_read_back, 0);
    assert_eq!(rows[0].kept_out_tokens, 10_000);
    // Day 1 trim at d1_end is carried by Day 2 req1 (write=5.0) + Day 2 req2 (cr=0 -> write=5.0) = 10.0 / Mtok -> 10_000 tokens * 10e-6 = 0.10
    assert!(near(rows[0].spend_avoided_usd, 0.10), "{}", rows[0].spend_avoided_usd);
    assert_eq!(rows[0].untrimmed_bytes, 300);

    assert_eq!(rows[1].day, "2026-12-16");
    assert_eq!(rows[1].requests, 2);
    assert!(near(rows[1].estimated_usd, 2.00));
    assert_eq!(rows[1].bytes_trimmed, 0);
    assert_eq!(rows[1].bytes_read_back, 50_000);
    assert_eq!(rows[1].kept_out_tokens, -12_500);
    assert!(near(rows[1].spend_avoided_usd, -0.0625), "{}", rows[1].spend_avoided_usd);
    assert_eq!(rows[1].untrimmed_bytes, 1_200);

    assert_eq!(rows[2].day, "2026-12-17");
    assert_eq!(rows[2].requests, 0);
    assert_eq!(rows[2].estimated_usd, 0.0);
    assert_eq!(rows[2].bytes_trimmed, 0);
    assert_eq!(rows[2].bytes_read_back, 0);
    assert_eq!(rows[2].kept_out_tokens, 0);
    assert_eq!(rows[2].spend_avoided_usd, 0.0);
    assert_eq!(rows[2].untrimmed_bytes, 450);

    // Since filter excludes Day 1
    let since_d2 =
        Store::open_read_only(&t.db()).unwrap().daily_report(&Filter { session: Some("D".into()), since: Some(d2_start) }, &rates).unwrap();
    assert_eq!(since_d2.len(), 2);
    assert_eq!(since_d2[0].day, "2026-12-16");
    assert_eq!(since_d2[1].day, "2026-12-17");
}

#[test]
fn daily_report_priced_covers_all_cost_classifications_and_serde_defaults() {
    let t = Tmp::new();
    let st = open(&t);
    // 2026-12-15 .. 2026-12-20
    let d1 = 1_797_292_800; // 2026-12-15: billed + passthrough + unpriced (mixed, partially priced)
    let d2 = d1 + 86_400; // 2026-12-16: team only (notional, priced)
    let d3 = d2 + 86_400; // 2026-12-17: zero-rate billed only (notional=false, unpriced=0)
    let d4 = d3 + 86_400; // 2026-12-18: all unpriced passthrough
    let d5 = d4 + 86_400; // 2026-12-19: zero-token billed only
    let d6 = d5 + 86_400; // 2026-12-20: billed only (priced)

    // d1
    st.insert_request(&RequestRow { estimated_usd: 0.25, ..row("S", d1, None, None, "m1", 0, 0) }).unwrap();
    st.insert_request(&RequestRow { passthrough: true, estimated_usd: 0.0, ..row("S", d1 + 1, None, None, "m1", 1000, 0) }).unwrap();
    st.insert_request(&RequestRow { estimated_usd: 0.0, ..row("S", d1 + 2, None, None, "unknown", 0, 0) }).unwrap();
    // d2: team row
    st.insert_request(&RequestRow { token_label: Some("team".into()), estimated_usd: 0.0, ..row("S", d2, None, None, "m1", 1000, 0) }).unwrap();
    // d3: zero-rate billed row
    st.insert_request(&RequestRow { estimated_usd: 0.0, ..row("S", d3, None, None, "zero", 0, 0) }).unwrap();
    // d4: unpriced passthrough
    st.insert_request(&RequestRow { passthrough: true, estimated_usd: 0.0, ..row("S", d4, None, None, "unknown", 0, 0) }).unwrap();
    // d5: zero-token billed
    st.insert_request(&RequestRow { input_tokens: 0, estimated_usd: 0.0, ..row("S", d5, None, None, "unknown", 0, 0) }).unwrap();
    // d6: billed
    st.insert_request(&RequestRow { estimated_usd: 1.50, ..row("S", d6, None, None, "m1", 0, 0) }).unwrap();

    let pricer = |m: &str, _: &str, i: u64, o: u64, cr: u64, cw: u64| match m {
        "m1" => Some((i + o + cr + cw) as f64 / 1000.0 * 0.05),
        "zero" => Some(0.0),
        _ => None,
    };

    let rows = st.daily_report_priced(&sess("S"), &rates, &pricer).unwrap();
    assert_eq!(rows.len(), 6);

    // d1: billed 0.25 + passthrough (1100 * 0.05 / 1000 = 0.055) + unpriced 0.0
    assert_eq!(rows[0].day, "2026-12-15");
    assert_eq!((rows[0].requests, rows[0].cost_notional, rows[0].requests_with_tokens, rows[0].cost_unpriced), (3, true, 3, 1));
    assert!(near(rows[0].estimated_usd, 0.305), "{}", rows[0].estimated_usd);
    assert_eq!(format_cost(rows[0].estimated_usd, rows[0].cost_notional, rows[0].requests_with_tokens, rows[0].cost_unpriced), "≈$0.3050+");

    // d2: team
    assert_eq!(rows[1].day, "2026-12-16");
    assert_eq!((rows[1].cost_notional, rows[1].requests_with_tokens, rows[1].cost_unpriced), (true, 1, 0));
    assert!(near(rows[1].estimated_usd, 0.055), "{}", rows[1].estimated_usd);

    // d3: zero-rate
    assert_eq!(rows[2].day, "2026-12-17");
    assert_eq!((rows[2].cost_notional, rows[2].requests_with_tokens, rows[2].cost_unpriced), (false, 1, 0));
    assert_eq!(rows[2].estimated_usd, 0.0);

    // d4: unpriced passthrough
    assert_eq!(rows[3].day, "2026-12-18");
    assert_eq!((rows[3].cost_notional, rows[3].requests_with_tokens, rows[3].cost_unpriced), (true, 1, 1));
    assert_eq!(format_cost(rows[3].estimated_usd, rows[3].cost_notional, rows[3].requests_with_tokens, rows[3].cost_unpriced), "≈$?");

    // d5: zero-token billed
    assert_eq!(rows[4].day, "2026-12-19");
    assert_eq!((rows[4].cost_notional, rows[4].requests_with_tokens, rows[4].cost_unpriced), (false, 0, 0));
    assert_eq!(format_cost(rows[4].estimated_usd, rows[4].cost_notional, rows[4].requests_with_tokens, rows[4].cost_unpriced), "$0.0000");

    // d6: billed
    assert_eq!(rows[5].day, "2026-12-20");
    assert_eq!((rows[5].cost_notional, rows[5].requests_with_tokens, rows[5].cost_unpriced), (false, 1, 0));
    assert!(near(rows[5].estimated_usd, 1.50));

    // Serde defaults for old JSON without new fields
    let old: DailyRow = serde_json::from_str(
        r#"{"day":"2026-12-15","requests":1,"estimated_usd":0.1,"bytes_trimmed":0,"bytes_read_back":0,"kept_out_tokens":0,"spend_avoided_usd":0.0,"untrimmed_bytes":0}"#,
    )
    .unwrap();
    assert_eq!((old.cost_notional, old.requests_with_tokens, old.cost_unpriced), (false, 0, 0));
}
