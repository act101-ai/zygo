//! PH-8: `zygo usage --plugins` (plugin host design PH§6.8, D20): tokens, cost and time by plugin set, and each
//! plugin with and without. Rows are written through `zygo_usage::Store`.

use std::path::Path;

use tempfile::TempDir;
use zygo::cmd::usage::{self, Args};
use zygo::cmd::verbs::VerbCtx;
use zygo::cmd::UsageError;
use zygo_core::paths::Paths;
use zygo_usage::{plugin_set_id, PluginSetRow, RequestRow, Store};
use zygo_work::report::parse_since;

const USAGE_TEXT: &str = "zygo usage: usage [--session <id> | --since <date>] [--daily] [--sync] [--modules] [--plugins] [--json]";

fn paths(root: &Path) -> Paths {
    Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("cache/sessions"),
        marketplaces_dir: root.join("cache/marketplaces"),
        plugin_store: root.join("data/plugins"),
        approvals_file: root.join("data/approvals.toml"),
        usage_db: root.join("data/usage.db"),
    }
}
fn v(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}
fn run(p: &Paths, a: &[&str], env: Option<&str>) -> anyhow::Result<String> {
    usage::run(&VerbCtx { slash: false, save: false, session_dir: None, paths: p.clone() }, &v(a), env)
}
fn b() -> i64 {
    parse_since("2026-11-18").unwrap()
}
fn plugin(name: &str, version: &str) -> PluginSetRow {
    PluginSetRow { plugin: name.into(), version: version.into(), digest: format!("sha256:{name}{version}"), interface: 1 }
}
/// `[input, output, cache read, cache write]`, USD and latency of one request.
fn req(s: &str, ts: i64, set: Option<&str>, t: [u64; 4], usd: f64, ms: u64) -> RequestRow {
    RequestRow {
        ts,
        session: s.into(),
        model: "m".into(),
        input_tokens: t[0],
        output_tokens: t[1],
        cache_read_tokens: t[2],
        cache_write_tokens: t[3],
        estimated_usd: usd,
        latency_ms: ms,
        plugin_set: set.map(str::to_owned),
        ..Default::default()
    }
}
fn short(id: &str) -> &str {
    &id[..12]
}
/// The ids of set A (`alpha 1.0`) and set B (`alpha 1.0`, `beta 2.0`), stored.
fn sets(s: &Store) -> (String, String) {
    let a = s.insert_plugin_set(&[plugin("alpha", "1.0")]).unwrap();
    let bb = s.insert_plugin_set(&[plugin("beta", "2.0"), plugin("alpha", "1.0")]).unwrap();
    (a, bb)
}
/// S1: two requests with set A (one before the `--since` day); S2: one request with set B, one with no set.
fn seed(p: &Paths) -> (String, String) {
    let s = Store::open(&p.usage_db).unwrap();
    let (a, bb) = sets(&s);
    let b = b();
    s.insert_request(&req("S1", b + 10, Some(&a), [100, 20, 300, 0], 0.01, 400)).unwrap();
    s.insert_request(&req("S1", b - 100, Some(&a), [50, 10, 0, 5], 0.005, 100)).unwrap();
    s.insert_request(&req("S2", b + 20, Some(&bb), [200, 40, 0, 0], 0.02, 900)).unwrap();
    s.insert_request(&req("S2", b + 30, None, [7, 1, 0, 0], 0.001, 50)).unwrap();
    (a, bb)
}
/// The two groups of A and B sorted by set id (the order of `query::plugin_sets`), each with its set line.
fn ordered<'a>(a: (&'a str, String), bb: (&'a str, String)) -> Vec<(&'a str, String)> {
    let mut v = vec![a, bb];
    v.sort();
    v
}

#[test]
fn usage_plugins_two_sets_give_one_group_each_with_their_sums() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let s = Store::open(&p.usage_db).unwrap();
    let (a, bb) = sets(&s);
    let b = b();
    s.insert_request(&req("S1", b + 10, Some(&a), [100, 20, 300, 0], 0.01, 400)).unwrap();
    s.insert_request(&req("S1", b + 11, Some(&a), [50, 10, 0, 5], 0.005, 100)).unwrap();
    s.insert_request(&req("S2", b + 20, Some(&bb), [200, 40, 0, 0], 0.02, 900)).unwrap();
    drop(s);
    let out = run(&p, &["--plugins"], None).unwrap();
    let groups = ordered(
        (&a, format!("  set {}: alpha 1.0\n    2 requests, 150 in, 30 out, 300 cache read, 5 cache write, $0.0150, 500 ms", short(&a))),
        (&bb, format!("  set {}: alpha 1.0, beta 2.0\n    1 requests, 200 in, 40 out, 0 cache read, 0 cache write, $0.0200, 900 ms", short(&bb))),
    );
    let want = format!(
        "scope: all sessions\nby plugin set:\n{}\n{}\nby plugin, with and without:\n  alpha:\n    with: 3 requests, 350 in, 70 out, 300 cache read, 5 cache write, $0.0350, 1400 ms\n    without: 0 requests, 0 in, 0 out, 0 cache read, 0 cache write, $0.0000, 0 ms\n  beta:\n    with: 1 requests, 200 in, 40 out, 0 cache read, 0 cache write, $0.0200, 900 ms\n    without: 2 requests, 150 in, 30 out, 300 cache read, 5 cache write, $0.0150, 500 ms",
        groups[0].1, groups[1].1
    );
    assert_eq!(out, want);
}

#[test]
fn usage_plugins_a_plugin_in_one_set_only_shows_with_and_without() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let s = Store::open(&p.usage_db).unwrap();
    let (a, _) = sets(&s);
    // Set C: `gamma` only; `alpha` is in A, not in C; `gamma` is in C, not in A.
    let c = s.insert_plugin_set(&[plugin("gamma", "0.1")]).unwrap();
    let b = b();
    s.insert_request(&req("S1", b + 1, Some(&a), [10, 1, 0, 0], 0.1, 10)).unwrap();
    s.insert_request(&req("S1", b + 2, Some(&c), [20, 2, 0, 0], 0.2, 20)).unwrap();
    s.insert_request(&req("S1", b + 3, Some(&c), [30, 3, 0, 0], 0.3, 30)).unwrap();
    drop(s);
    let out = run(&p, &["--plugins"], None).unwrap();
    let tail = "by plugin, with and without:\n  alpha:\n    with: 1 requests, 10 in, 1 out, 0 cache read, 0 cache write, $0.1000, 10 ms\n    without: 2 requests, 50 in, 5 out, 0 cache read, 0 cache write, $0.5000, 50 ms\n  gamma:\n    with: 2 requests, 50 in, 5 out, 0 cache read, 0 cache write, $0.5000, 50 ms\n    without: 1 requests, 10 in, 1 out, 0 cache read, 0 cache write, $0.1000, 10 ms";
    assert!(out.ends_with(tail), "{out}");
    // `beta` is stored in set B, which no request carries: it is not shown.
    assert!(!out.contains("beta"), "{out}");
}

#[test]
fn usage_plugins_rows_with_a_null_set_are_one_group() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let s = Store::open(&p.usage_db).unwrap();
    let (a, _) = sets(&s);
    let b = b();
    s.insert_request(&req("S1", b + 1, None, [1, 2, 3, 4], 0.001, 5)).unwrap();
    s.insert_request(&req("S2", b + 2, None, [10, 20, 30, 40], 0.01, 50)).unwrap();
    s.insert_request(&req("S2", b + 3, Some(&a), [100, 0, 0, 0], 0.1, 500)).unwrap();
    drop(s);
    let out = run(&p, &["--plugins"], None).unwrap();
    let want = format!(
        "scope: all sessions\nby plugin set:\n  no set:\n    2 requests, 11 in, 22 out, 33 cache read, 44 cache write, $0.0110, 55 ms\n  set {}: alpha 1.0\n    1 requests, 100 in, 0 out, 0 cache read, 0 cache write, $0.1000, 500 ms\nby plugin, with and without:\n  alpha:\n    with: 1 requests, 100 in, 0 out, 0 cache read, 0 cache write, $0.1000, 500 ms\n    without: 0 requests, 0 in, 0 out, 0 cache read, 0 cache write, $0.0000, 0 ms",
        short(&a)
    );
    assert_eq!(out, want);
}

#[test]
fn usage_plugins_set_with_no_stored_rows_and_empty_set() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let s = Store::open(&p.usage_db).unwrap();
    let (a, _) = sets(&s);
    let empty = s.insert_plugin_set(&[]).unwrap();
    assert_eq!(empty, plugin_set_id(&[]));
    let b = b();
    s.insert_request(&req("S1", b + 1, Some(&a), [1, 0, 0, 0], 0.0, 1)).unwrap();
    s.insert_request(&req("S1", b + 2, Some(&empty), [2, 0, 0, 0], 0.0, 2)).unwrap();
    s.insert_request(&req("S1", b + 3, Some("f00dfeedcafe0000"), [4, 0, 0, 0], 0.0, 4)).unwrap();
    drop(s);
    let out = run(&p, &["--plugins"], None).unwrap();
    assert!(out.contains(&format!("  set {}: no plugins\n    1 requests, 2 in,", short(&empty))), "{out}");
    assert!(out.contains("  set f00dfeedcafe: plugins not stored\n    1 requests, 4 in,"), "{out}");
    // The core-only set counts as without; a set whose plugins are not stored counts in neither figure.
    assert!(out.ends_with("  alpha:\n    with: 1 requests, 1 in, 0 out, 0 cache read, 0 cache write, $?, 1 ms\n    without: 1 requests, 2 in, 0 out, 0 cache read, 0 cache write, $?, 2 ms"), "{out}");
}

#[test]
fn usage_plugins_with_sync_is_a_usage_error() {
    let s = |a: &[&str]| usage::parse(&v(a)).unwrap();
    assert_eq!(s(&["--plugins"]), Args { plugins: true, ..Default::default() });
    for a in [&["--plugins", "--sync"][..], &["--sync", "--plugins"], &["--plugins=x"], &["--plugins", "--modules"]] {
        assert_eq!(usage::parse(&v(a)).unwrap_err().0, USAGE_TEXT, "{a:?}");
    }
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let e = run(&p, &["--plugins", "--sync"], None).unwrap_err();
    assert_eq!(e.downcast_ref::<UsageError>().unwrap_or_else(|| panic!("{e}")).0, USAGE_TEXT);
    assert!(!p.usage_db.exists() && !p.data_dir.exists());
}

#[test]
fn usage_plugins_no_database_gives_none_and_makes_no_file() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let out = run(&p, &["--plugins"], None).unwrap();
    assert_eq!(out, "scope: all sessions\nby plugin set: none\nby plugin, with and without: none");
    assert!(!p.usage_db.exists() && !p.data_dir.exists());
}

#[test]
fn usage_plugins_session_and_since_filter_the_rows() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let (a, bb) = seed(&p);
    let set_a = |n: &str| format!("  set {}: alpha 1.0\n    {n}", short(&a));
    // --session S1: both S1 rows, set A only.
    let out = run(&p, &["--plugins", "--session", "S1"], None).unwrap();
    assert!(out.starts_with("scope: session S1\nby plugin set:\n"), "{out}");
    assert!(out.contains(&set_a("2 requests, 150 in, 30 out, 300 cache read, 5 cache write, $0.0150, 500 ms")), "{out}");
    assert!(!out.contains(short(&bb)) && !out.contains("no set") && !out.contains("beta"), "{out}");
    // The session of the environment applies when no flag names a scope.
    assert_eq!(run(&p, &["--plugins"], Some("S1")).unwrap(), out);
    // --since: the S1 row before the day is out; S2's rows are in.
    let out = run(&p, &["--plugins", "--since", "2026-11-18"], Some("S1")).unwrap();
    assert!(out.starts_with("scope: since 2026-11-18\nby plugin set:\n  no set:\n    1 requests, 7 in,"), "{out}");
    assert!(out.contains(&set_a("1 requests, 100 in, 20 out, 300 cache read, 0 cache write, $0.0100, 400 ms")), "{out}");
    assert!(out.contains(&format!("  set {}: alpha 1.0, beta 2.0\n    1 requests, 200 in,", short(&bb))), "{out}");
    // Both: the S1 row on or after the day.
    let out = run(&p, &["--plugins", "--session", "S1", "--since", "2026-11-18"], None).unwrap();
    assert_eq!(
        out,
        format!(
            "scope: session S1 since 2026-11-18\nby plugin set:\n{}\nby plugin, with and without:\n  alpha:\n    with: 1 requests, 100 in, 20 out, 300 cache read, 0 cache write, $0.0100, 400 ms\n    without: 0 requests, 0 in, 0 out, 0 cache read, 0 cache write, $0.0000, 0 ms",
            set_a("1 requests, 100 in, 20 out, 300 cache read, 0 cache write, $0.0100, 400 ms")
        )
    );
    // A session with no rows gives none.
    assert_eq!(
        run(&p, &["--plugins", "--session", "S9"], None).unwrap(),
        "scope: session S9\nby plugin set: none\nby plugin, with and without: none"
    );
}

#[test]
fn usage_plugins_notional_unpriced_partial_and_json() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    std::fs::write(
        &p.config_file,
        "[[model]]\nid = \"m1\"\n[model.facts]\nreasoning = \"always\"\neffort_levels = [\"low\"]\ncontext_window = 200000\nmax_output_tokens = 64000\n[[model.route]]\nprovider = \"p1\"\nupstream_model = \"u\"\n[model.route.price_usd_per_mtok]\ninput = 4.0\noutput = 20.0\ncache_read = 0.4\ncache_write = 8.0\ncache_write_5m = 5.0\n[provider.p1]\nbase_url = \"https://p.example.invalid\"\ndialects = [\"anthropic\"]\n",
    )
    .unwrap();
    let s = Store::open(&p.usage_db).unwrap();
    let (a, bb) = sets(&s);
    let empty = s.insert_plugin_set(&[]).unwrap();
    let b = b();
    // Set A: passthrough priced row on m1 (1000*4 + 2000*5 = 14000 / 1e6 = 0.0140) -> ≈$0.0140
    s.insert_request(&RequestRow {
        ts: b + 10,
        session: "S1".into(),
        model: "m1".into(),
        provider: "p1".into(),
        passthrough: true,
        input_tokens: 1_000,
        cache_write_tokens: 2_000,
        estimated_usd: 0.0,
        latency_ms: 100,
        plugin_set: Some(a.clone()),
        ..Default::default()
    })
    .unwrap();
    // Set B: billed $0.0500 + unpriced passthrough -> ≈$0.0500+
    s.insert_request(&req("S2", b + 20, Some(&bb), [100, 10, 0, 0], 0.05, 200)).unwrap();
    s.insert_request(&RequestRow {
        ts: b + 21,
        session: "S2".into(),
        model: "unknown-m".into(),
        passthrough: true,
        input_tokens: 50,
        estimated_usd: 0.0,
        latency_ms: 50,
        plugin_set: Some(bb.clone()),
        ..Default::default()
    })
    .unwrap();
    // Empty set: zero-token passthrough -> ≈$0.0000
    s.insert_request(&RequestRow {
        ts: b + 30,
        session: "S3".into(),
        model: "unknown-z".into(),
        passthrough: true,
        latency_ms: 10,
        plugin_set: Some(empty.clone()),
        ..Default::default()
    })
    .unwrap();
    drop(s);

    let out = run(&p, &["--plugins"], None).unwrap();
    assert!(
        out.contains(&format!("  set {}: alpha 1.0\n    1 requests, 1000 in, 0 out, 0 cache read, 2000 cache write, ≈$0.0140, 100 ms", short(&a))),
        "{out}"
    );
    assert!(
        out.contains(&format!(
            "  set {}: alpha 1.0, beta 2.0\n    2 requests, 150 in, 10 out, 0 cache read, 0 cache write, ≈$0.0500+, 250 ms",
            short(&bb)
        )),
        "{out}"
    );
    assert!(
        out.contains(&format!("  set {}: no plugins\n    1 requests, 0 in, 0 out, 0 cache read, 0 cache write, ≈$0.0000, 10 ms", short(&empty))),
        "{out}"
    );
    // `with` / `without` merges cost_notional, requests_with_tokens, and cost_unpriced across sets.
    assert!(out.contains("  alpha:\n    with: 3 requests, 1150 in, 10 out, 0 cache read, 2000 cache write, ≈$0.0640+, 350 ms\n    without: 1 requests, 0 in, 0 out, 0 cache read, 0 cache write, ≈$0.0000, 10 ms"), "{out}");
    assert!(out.contains("  beta:\n    with: 2 requests, 150 in, 10 out, 0 cache read, 0 cache write, ≈$0.0500+, 250 ms\n    without: 2 requests, 1000 in, 0 out, 0 cache read, 2000 cache write, ≈$0.0140, 110 ms"), "{out}");

    // JSON fields on every plugin_sets item.
    let j: serde_json::Value = serde_json::from_str(&run(&p, &["--plugins", "--json"], None).unwrap()).unwrap();
    let items = j["plugin_sets"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    let find = |id: &str| items.iter().find(|it| it["plugin_set"] == id).unwrap();
    let ja = find(&a);
    assert!((ja["estimated_usd"].as_f64().unwrap() - 0.014).abs() < 1e-9);
    assert_eq!(ja["cost_notional"], true);
    assert_eq!(ja["cost_unpriced"], 0);
    let jb = find(&bb);
    assert!((jb["estimated_usd"].as_f64().unwrap() - 0.05).abs() < 1e-9);
    assert_eq!(jb["cost_notional"], true);
    assert_eq!(jb["cost_unpriced"], 1);
    let je = find(&empty);
    assert_eq!(je["estimated_usd"], 0.0);
    assert_eq!(je["cost_notional"], true);
    assert_eq!(je["cost_unpriced"], 0);

    // --session filter applies through query::plugin_sets_priced.
    let js: serde_json::Value = serde_json::from_str(&run(&p, &["--plugins", "--session", "S2", "--json"], None).unwrap()).unwrap();
    let sitems = js["plugin_sets"].as_array().unwrap();
    assert_eq!(sitems.len(), 1);
    assert_eq!(sitems[0]["plugin_set"], bb);
    assert_eq!(sitems[0]["cost_notional"], true);
    assert_eq!(sitems[0]["cost_unpriced"], 1);
    assert!((sitems[0]["estimated_usd"].as_f64().unwrap() - 0.05).abs() < 1e-9);
}

#[test]
fn usage_plugins_team_builtin_fallback_and_broken_config() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let s = Store::open(&p.usage_db).unwrap();
    let (a, _) = sets(&s);
    // claude-fable-5-2 built-in: input=8.0, output=40.0 -> 1000*8 + 500*40 = 28000 / 1e6 = 0.0280
    s.insert_request(&RequestRow {
        ts: b() + 10,
        session: "T1".into(),
        model: "claude-fable-5-2".into(),
        provider: "claude".into(),
        token_label: Some("team".into()),
        input_tokens: 1_000,
        output_tokens: 500,
        estimated_usd: 0.0,
        latency_ms: 10,
        plugin_set: Some(a.clone()),
        ..Default::default()
    })
    .unwrap();
    drop(s);

    // No user config -> built-in fallback prices the team row.
    let ok = run(&p, &["--plugins"], None).unwrap();
    assert!(ok.contains("≈$0.0280, 10 ms"), "{ok}");
    let j: serde_json::Value = serde_json::from_str(&run(&p, &["--plugins", "--json"], None).unwrap()).unwrap();
    assert!((j["plugin_sets"][0]["estimated_usd"].as_f64().unwrap() - 0.028).abs() < 1e-9);
    assert_eq!(j["plugin_sets"][0]["cost_notional"], true);
    assert_eq!(j["plugin_sets"][0]["cost_unpriced"], 0);

    // Broken user config -> pricer returns None, command still succeeds, prints ≈$?.
    std::fs::write(&p.config_file, "[[model]\n").unwrap();
    let broken = run(&p, &["--plugins"], None).unwrap();
    assert!(broken.contains("≈$?, 10 ms"), "{broken}");
    let jb: serde_json::Value = serde_json::from_str(&run(&p, &["--plugins", "--json"], None).unwrap()).unwrap();
    assert_eq!(jb["plugin_sets"][0]["estimated_usd"], 0.0);
    assert_eq!(jb["plugin_sets"][0]["cost_notional"], true);
    assert_eq!(jb["plugin_sets"][0]["cost_unpriced"], 1);
}
