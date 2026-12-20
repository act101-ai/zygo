//! Attribution tables of the plugin host (PH§6.8, D20, D27): `plugin_sets`, `plugin_sessions`, `plugin_faults` and the
//! column `requests.plugin_set`. Each addition is additive; `SCHEMA_VERSION` does not change (PH-C4).
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use zygo_usage::*;

struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Tmp {
        let d = std::env::temp_dir().join(format!("zygo-usage-ps-{}", zygo_core::ids::ulid()));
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

fn cols(db: &Path, table: &str) -> Vec<String> {
    let c = Connection::open(db).unwrap();
    let mut s = c.prepare(&format!("PRAGMA table_info({table})")).unwrap();
    s.query_map([], |r| r.get::<_, String>(1)).unwrap().map(|r| r.unwrap()).collect()
}
fn count(db: &Path, sql: &str) -> i64 {
    Connection::open(db).unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
}
fn tables(db: &Path) -> Vec<String> {
    let c = Connection::open(db).unwrap();
    let mut s = c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name").unwrap();
    s.query_map([], |r| r.get::<_, String>(0)).unwrap().map(|r| r.unwrap()).collect()
}

fn p(plugin: &str, version: &str, digest: &str) -> PluginSetRow {
    PluginSetRow { plugin: plugin.into(), version: version.into(), digest: digest.into(), interface: 1 }
}
fn set_a() -> Vec<PluginSetRow> {
    vec![p("act-lite", "0.3.0", "sha256:aa"), p("mail", "1.0.0", "sha256:bb"), p("hud", "2.1.0", "sha256:cc")]
}
fn req(session: &str, ts: i64, set: Option<&str>) -> RequestRow {
    RequestRow {
        ts,
        session: session.into(),
        agent: "claude-code".into(),
        route: "/anthropic/v1/messages".into(),
        model: "m1".into(),
        provider: "p1".into(),
        status: 200,
        latency_ms: 100,
        input_tokens: 10,
        output_tokens: 5,
        estimated_usd: 0.5,
        plugin_set: set.map(String::from),
        ..Default::default()
    }
}

#[test]
fn schema_version_is_one() {
    assert_eq!(store::SCHEMA_VERSION, 1);
    let t = Tmp::new();
    Store::open(&t.db()).unwrap();
    assert_eq!(count(&t.db(), "PRAGMA user_version"), 1);
}

#[test]
fn one_set_written_twice_gives_one_id_and_one_set_of_rows() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    let id1 = s.insert_plugin_set(&set_a()).unwrap();
    let id2 = s.insert_plugin_set(&set_a()).unwrap();
    assert_eq!(id1, id2);
    assert_eq!(id1, plugin_set_id(&set_a()));
    assert_eq!(count(&t.db(), "SELECT count(*) FROM plugin_sets"), 3);
    assert_eq!(count(&t.db(), "SELECT count(DISTINCT set_id) FROM plugin_sets"), 1);
    let mut rows = s.plugin_set(&id1).unwrap();
    let mut want = set_a();
    rows.sort_by(|a, b| a.plugin.cmp(&b.plugin));
    want.sort_by(|a, b| a.plugin.cmp(&b.plugin));
    assert_eq!(rows, want);
    // A different set gets another id and its own rows.
    let other = vec![p("act-lite", "0.3.1", "sha256:ab")];
    let id3 = s.insert_plugin_set(&other).unwrap();
    assert_ne!(id3, id1);
    assert_eq!(s.plugin_set(&id3).unwrap(), other);
    assert_eq!(count(&t.db(), "SELECT count(*) FROM plugin_sets"), 4);
}

#[test]
fn the_id_does_not_depend_on_row_order() {
    let a = set_a();
    let mut b = set_a();
    b.reverse();
    let mut c = set_a();
    c.rotate_left(1);
    assert_eq!(plugin_set_id(&a), plugin_set_id(&b));
    assert_eq!(plugin_set_id(&a), plugin_set_id(&c));
    // Each field takes part in the id.
    let base = plugin_set_id(&a);
    for change in 0..4 {
        let mut d = set_a();
        match change {
            0 => d[0].plugin = "act-lite2".into(),
            1 => d[0].version = "0.3.1".into(),
            2 => d[0].digest = "sha256:ff".into(),
            _ => d[0].interface = 2,
        }
        assert_ne!(plugin_set_id(&d), base, "change {change}");
    }
    // Field boundaries are unambiguous.
    assert_ne!(plugin_set_id(&[p("ab", "c", "d")]), plugin_set_id(&[p("a", "bc", "d")]));
    let id = plugin_set_id(&a);
    assert_eq!(id.len(), 64);
    assert!(id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
}

#[test]
fn a_set_with_one_plugin_name_twice_is_refused() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    let dup = vec![p("mail", "1.0.0", "sha256:bb"), p("mail", "1.0.1", "sha256:bc")];
    assert!(s.insert_plugin_set(&dup).is_err());
    assert_eq!(count(&t.db(), "SELECT count(*) FROM plugin_sets"), 0);
}

#[test]
fn a_sessions_set_reads_back() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    let id = s.insert_plugin_set(&set_a()).unwrap();
    assert_eq!(s.plugin_session("S1").unwrap(), None);
    s.insert_plugin_session("S1", &id, 1_000).unwrap();
    assert_eq!(s.plugin_session("S1").unwrap(), Some(id.clone()));
    assert_eq!(s.plugin_session("S2").unwrap(), None);
    // A second write for the session replaces the first: one record for each session.
    let other = s.insert_plugin_set(&[p("hud", "2.1.0", "sha256:cc")]).unwrap();
    s.insert_plugin_session("S1", &other, 2_000).unwrap();
    assert_eq!(s.plugin_session("S1").unwrap(), Some(other));
    assert_eq!(count(&t.db(), "SELECT count(*) FROM plugin_sessions"), 1);
}

#[test]
fn a_request_row_with_a_set_and_one_without_both_read() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    let id = s.insert_plugin_set(&set_a()).unwrap();
    s.insert_request(&req("S1", 1, Some(&id))).unwrap();
    s.insert_request(&req("S1", 2, None)).unwrap();
    let rows = s.requests_for_session("S1").unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].plugin_set.as_deref(), Some(id.as_str()));
    assert_eq!(rows[1].plugin_set, None);
    assert_eq!(rows[0], req("S1", 1, Some(&id)));
    // The transaction paths carry the set too.
    assert_eq!(s.replace_requests("S1", &[req("S1", 3, Some(&id))]).unwrap(), 1);
    assert_eq!(s.requests_for_session("S1").unwrap()[0].plugin_set.as_deref(), Some(id.as_str()));
    // A row from an older server (JSON without the field) reads with no set.
    let mut v = serde_json::to_value(req("S2", 1, None)).unwrap();
    v.as_object_mut().unwrap().remove("plugin_set");
    let back: RequestRow = serde_json::from_value(v).unwrap();
    assert_eq!(back.plugin_set, None);
}

#[test]
fn the_fault_count_adds_per_session_plugin_point_and_kind() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    assert_eq!(s.add_plugin_fault("S1", "mail", "hook:Stop", "trap").unwrap(), 1);
    assert_eq!(s.add_plugin_fault("S1", "mail", "hook:Stop", "trap").unwrap(), 2);
    assert_eq!(s.add_plugin_fault("S1", "mail", "hook:Stop", "deadline").unwrap(), 1);
    assert_eq!(s.add_plugin_fault("S1", "mail", "tool:mail_send", "trap").unwrap(), 1);
    assert_eq!(s.add_plugin_fault("S1", "hud", "hook:Stop", "trap").unwrap(), 1);
    assert_eq!(s.add_plugin_fault("S2", "mail", "hook:Stop", "trap").unwrap(), 1);
    assert_eq!(s.add_plugin_fault("S1", "mail", "hook:Stop", "trap").unwrap(), 3);
    assert_eq!(count(&t.db(), "SELECT count(*) FROM plugin_faults"), 5);
    assert_eq!(count(&t.db(), "SELECT SUM(count) FROM plugin_faults"), 7);
    // A second connection adds to the same count.
    let s2 = Store::open(&t.db()).unwrap();
    assert_eq!(s2.add_plugin_fault("S1", "mail", "hook:Stop", "trap").unwrap(), 4);
}

#[test]
fn usage_groups_by_plugin_set() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    let a = s.insert_plugin_set(&set_a()).unwrap();
    let b = s.insert_plugin_set(&[p("hud", "2.1.0", "sha256:cc")]).unwrap();
    s.insert_request(&req("S1", 100, Some(&a))).unwrap();
    s.insert_request(&req("S1", 200, Some(&a))).unwrap();
    s.insert_request(&req("S2", 300, Some(&b))).unwrap();
    s.insert_request(&req("S3", 50, None)).unwrap();
    let all = query::plugin_sets(&s, None).unwrap();
    let mut ids: Vec<Option<String>> = all.iter().map(|u| u.plugin_set.clone()).collect();
    let mut want = vec![None, Some(a.clone()), Some(b.clone())];
    ids.sort();
    want.sort();
    assert_eq!(ids, want);
    let ua = all.iter().find(|u| u.plugin_set.as_deref() == Some(a.as_str())).unwrap();
    assert_eq!((ua.requests, ua.input_tokens, ua.output_tokens, ua.latency_ms), (2, 20, 10, 200));
    assert!((ua.estimated_usd - 1.0).abs() < 1e-9);
    assert_eq!(ua.plugins.len(), 3);
    let none = all.iter().find(|u| u.plugin_set.is_none()).unwrap();
    assert_eq!((none.requests, none.plugins.len()), (1, 0));
    // `since` selects by `ts`.
    let late = query::plugin_sets(&s, Some(150)).unwrap();
    assert_eq!(late.iter().map(|u| u.requests).sum::<u64>(), 2);
    assert!(late.iter().all(|u| u.plugin_set.is_some()));
}

/// The `requests` table and the other tables of the current release, without any PH-4 addition.
const OLD_SCHEMA: &str = "
CREATE TABLE requests (ts INTEGER NOT NULL, session TEXT NOT NULL, token_label TEXT, agent TEXT NOT NULL, agent_version TEXT, agent_id TEXT, agent_type TEXT, request_class TEXT, compaction INTEGER NOT NULL, route TEXT NOT NULL, role_requested TEXT, role_served TEXT, model TEXT NOT NULL, provider TEXT NOT NULL, profile TEXT, passthrough INTEGER NOT NULL, status INTEGER NOT NULL, latency_ms INTEGER NOT NULL, input_tokens INTEGER NOT NULL, output_tokens INTEGER NOT NULL, cache_read_tokens INTEGER NOT NULL, cache_write_tokens INTEGER NOT NULL, estimated_usd REAL NOT NULL, adjustments TEXT NOT NULL, redactions TEXT NOT NULL, repo TEXT, work_item TEXT);
CREATE TABLE trims (ts INTEGER NOT NULL, session TEXT NOT NULL, agent_id TEXT, tool TEXT NOT NULL, kind TEXT NOT NULL, stored_bytes INTEGER NOT NULL, view_bytes INTEGER NOT NULL, result_id TEXT, command TEXT, shaper TEXT);
CREATE TABLE work_units (unit TEXT NOT NULL, round INTEGER NOT NULL, session TEXT NOT NULL, agent_id TEXT NOT NULL, agent_type TEXT, began_at INTEGER NOT NULL, ended_at INTEGER, tool_calls INTEGER NOT NULL, failed_calls INTEGER NOT NULL, check_ran INTEGER NOT NULL, check_passed INTEGER NOT NULL, guard_events TEXT NOT NULL, levels TEXT NOT NULL, verdict TEXT, PRIMARY KEY (session, agent_id, unit, round, began_at));
CREATE TABLE sync_pending (session TEXT PRIMARY KEY);
CREATE TABLE upstream_errors (ts INTEGER NOT NULL, session TEXT NOT NULL, request_class TEXT, model TEXT NOT NULL, status INTEGER NOT NULL, error_type TEXT NOT NULL, error_message TEXT NOT NULL);
CREATE TABLE readbacks (ts INTEGER NOT NULL, session TEXT NOT NULL, read_in TEXT NOT NULL, result_id TEXT NOT NULL, tool TEXT NOT NULL, bytes INTEGER NOT NULL);
CREATE TABLE tool_calls (ts INTEGER NOT NULL, session TEXT NOT NULL, module TEXT NOT NULL, tool TEXT NOT NULL, ok INTEGER NOT NULL, latency_ms INTEGER NOT NULL);
INSERT INTO requests (ts, session, agent, compaction, route, model, provider, passthrough, status, latency_ms, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, estimated_usd, adjustments, redactions) VALUES (7, 'OLD', 'claude-code', 0, '/anthropic/v1/messages', 'm1', 'p1', 0, 200, 40, 3, 2, 0, 0, 0.25, '[]', '[]');
PRAGMA journal_mode = WAL;
PRAGMA user_version = 1;
";

fn old_db(t: &Tmp) {
    Connection::open(t.db()).unwrap().execute_batch(OLD_SCHEMA).unwrap();
    assert!(!cols(&t.db(), "requests").contains(&"plugin_set".to_string()));
}

#[test]
fn a_database_of_the_current_release_opens_gets_the_additions_and_old_rows_read_with_a_null_set() {
    let t = Tmp::new();
    old_db(&t);
    // A read-only reader (no migration) reads the old rows with no set.
    let ro = Store::open_read_only(&t.db()).unwrap();
    let rows = ro.requests_for_session("OLD").unwrap();
    assert_eq!((rows.len(), rows[0].plugin_set.clone(), rows[0].input_tokens), (1, None, 3));
    let groups = query::plugin_sets(&ro, None).unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!((groups[0].plugin_set.clone(), groups[0].requests, groups[0].plugins.len()), (None, 1, 0));
    drop(ro);

    let s = Store::open(&t.db()).unwrap();
    assert!(cols(&t.db(), "requests").contains(&"plugin_set".to_string()));
    let have = tables(&t.db());
    for name in ["plugin_sets", "plugin_sessions", "plugin_faults"] {
        assert!(have.contains(&name.to_string()), "{name} in {have:?}");
    }
    assert_eq!(count(&t.db(), "PRAGMA user_version"), 1);
    let old = s.requests_for_session("OLD").unwrap();
    assert_eq!(old.len(), 1);
    assert_eq!(old[0].plugin_set, None);
    assert_eq!((old[0].ts, old[0].latency_ms, old[0].estimated_usd), (7, 40, 0.25));
    // The additions work on the opened database.
    let id = s.insert_plugin_set(&set_a()).unwrap();
    s.insert_request(&req("NEW", 8, Some(&id))).unwrap();
    s.insert_plugin_session("NEW", &id, 8).unwrap();
    assert_eq!(s.add_plugin_fault("NEW", "mail", "hook:Stop", "trap").unwrap(), 1);
    assert_eq!(s.requests_for_session("NEW").unwrap()[0].plugin_set.as_deref(), Some(id.as_str()));
    // A second open (the column is there) changes nothing.
    drop(s);
    Store::open_with_column_check(&t.db(), &[]).unwrap();
    assert_eq!(cols(&t.db(), "requests").iter().filter(|c| *c == "plugin_set").count(), 1);
}

#[test]
fn a_request_insert_on_a_requests_table_without_the_column_keeps_the_row() {
    // A bounded open does not migrate: the row is kept without its set.
    let t = Tmp::new();
    old_db(&t);
    let s = Store::open_bounded(&t.db(), std::time::Duration::from_millis(100)).unwrap();
    s.insert_request(&req("B", 9, Some("x"))).unwrap();
    let rows = s.requests_for_session("B").unwrap();
    assert_eq!((rows.len(), rows[0].plugin_set.clone()), (1, None));
}

#[test]
fn plugin_sets_priced_covers_all_cost_classifications_filters_and_serde_defaults() {
    let t = Tmp::new();
    let s = Store::open(&t.db()).unwrap();
    let set_mix = s.insert_plugin_set(&[p("act-lite", "0.3.0", "sha256:aa")]).unwrap();
    let set_team = s.insert_plugin_set(&[p("hud", "2.1.0", "sha256:cc")]).unwrap();
    let set_un = s.insert_plugin_set(&[p("mail", "1.0.0", "sha256:bb")]).unwrap();
    let set_zero = s.insert_plugin_set(&[p("zr", "1.0.0", "sha256:dd")]).unwrap();
    let set_zt = s.insert_plugin_set(&[p("zt", "1.0.0", "sha256:ee")]).unwrap();

    // set_mix (session S1): billed + passthrough + unpriced
    s.insert_request(&req("S1", 100, Some(&set_mix))).unwrap(); // 0.5 billed
    s.insert_request(&RequestRow { passthrough: true, estimated_usd: 0.0, input_tokens: 100, output_tokens: 0, ..req("S1", 200, Some(&set_mix)) })
        .unwrap(); // 0.1 notional
    s.insert_request(&RequestRow { model: "unknown".into(), estimated_usd: 0.0, ..req("S1", 300, Some(&set_mix)) }).unwrap(); // unpriced
                                                                                                                              // set_team (session S1): team row
    s.insert_request(&RequestRow {
        token_label: Some("team".into()),
        estimated_usd: 0.0,
        input_tokens: 200,
        output_tokens: 0,
        ..req("S1", 150, Some(&set_team))
    })
    .unwrap();
    // set_un (session S1): all unpriced passthrough
    s.insert_request(&RequestRow { model: "unknown".into(), passthrough: true, estimated_usd: 0.0, ..req("S1", 160, Some(&set_un)) }).unwrap();
    // set_zero (session S1): zero-rate billed
    s.insert_request(&RequestRow { model: "zero".into(), estimated_usd: 0.0, ..req("S1", 170, Some(&set_zero)) }).unwrap();
    // set_zt (session S1): zero-token passthrough
    s.insert_request(&RequestRow {
        model: "unknown".into(),
        passthrough: true,
        input_tokens: 0,
        output_tokens: 0,
        estimated_usd: 0.0,
        ..req("S1", 180, Some(&set_zt))
    })
    .unwrap();
    // None set (session S2): billed only (tests session filter)
    s.insert_request(&req("S2", 250, None)).unwrap();

    let pricer = |m: &str, _: &str, i: u64, o: u64, cr: u64, cw: u64| match m {
        "m1" => Some((i + o + cr + cw) as f64 / 1000.0 * 1.0),
        "zero" => Some(0.0),
        _ => None,
    };

    let all = query::plugin_sets_priced(&s, &Filter::default(), &pricer).unwrap();
    let find = |id: Option<&str>| all.iter().find(|u| u.plugin_set.as_deref() == id).unwrap();

    let u_mix = find(Some(&set_mix));
    assert_eq!((u_mix.requests, u_mix.cost_notional, u_mix.requests_with_tokens, u_mix.cost_unpriced), (3, true, 3, 1));
    assert!((u_mix.estimated_usd - 0.6).abs() < 1e-9, "{}", u_mix.estimated_usd);
    assert_eq!(format_cost(u_mix.estimated_usd, u_mix.cost_notional, u_mix.requests_with_tokens, u_mix.cost_unpriced), "≈$0.6000+");

    let u_team = find(Some(&set_team));
    assert_eq!((u_team.cost_notional, u_team.requests_with_tokens, u_team.cost_unpriced), (true, 1, 0));
    assert!((u_team.estimated_usd - 0.2).abs() < 1e-9);

    let u_un = find(Some(&set_un));
    assert_eq!((u_un.cost_notional, u_un.requests_with_tokens, u_un.cost_unpriced), (true, 1, 1));
    assert_eq!(format_cost(u_un.estimated_usd, u_un.cost_notional, u_un.requests_with_tokens, u_un.cost_unpriced), "≈$?");

    let u_zero = find(Some(&set_zero));
    assert_eq!((u_zero.cost_notional, u_zero.requests_with_tokens, u_zero.cost_unpriced), (false, 1, 0));
    assert_eq!(u_zero.estimated_usd, 0.0);

    let u_zt = find(Some(&set_zt));
    assert_eq!((u_zt.cost_notional, u_zt.requests_with_tokens, u_zt.cost_unpriced), (true, 0, 0));
    assert_eq!(format_cost(u_zt.estimated_usd, u_zt.cost_notional, u_zt.requests_with_tokens, u_zt.cost_unpriced), "≈$0.0000");

    let u_none = find(None);
    assert_eq!((u_none.cost_notional, u_none.requests_with_tokens, u_none.cost_unpriced), (false, 1, 0));
    assert!((u_none.estimated_usd - 0.5).abs() < 1e-9);

    // Filter by session + since
    let s1_late = query::plugin_sets_priced(&s, &Filter { session: Some("S1".into()), since: Some(200) }, &pricer).unwrap();
    assert_eq!(s1_late.len(), 1);
    assert_eq!(s1_late[0].plugin_set.as_deref(), Some(set_mix.as_str()));
    assert_eq!((s1_late[0].requests, s1_late[0].cost_notional, s1_late[0].cost_unpriced), (2, true, 1));
    assert!((s1_late[0].estimated_usd - 0.1).abs() < 1e-9);

    // Serde defaults for old JSON without new fields
    let old: PluginSetUsage = serde_json::from_str(
        r#"{"plugin_set":null,"plugins":[],"requests":1,"input_tokens":1,"output_tokens":1,"cache_read_tokens":0,"cache_write_tokens":0,"estimated_usd":0.1,"latency_ms":10}"#,
    )
    .unwrap();
    assert_eq!((old.cost_notional, old.requests_with_tokens, old.cost_unpriced), (false, 0, 0));
}
