//! N35: `zygo usage` and `zygo doctor` (spec §10.7, §17, §8.1 A-13, §10.5, §15.3).
use serde_json::json;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
#[cfg(unix)]
use std::time::Duration;
use tempfile::TempDir;
#[cfg(unix)]
use zygo::cmd::doctor::probe_version;
use zygo::cmd::doctor::{absolute_entries, agent_lines, compiled_act_lite_version, report as doctor_report, Env, Probe};
use zygo::cmd::usage::{self, Args};
use zygo::cmd::verbs::VerbCtx;
use zygo::cmd::UsageError;
use zygo_config::keys::{Auto, Backend, FileStore, MemStore, Secret, SecretStore};
use zygo_config::{load, LoadContext};
use zygo_core::overrides::Overrides;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::statusline::Settings;
use zygo_core::{Agent, ClientSpec};
use zygo_hooks::statusline::preview::lines as preview_lines;
use zygo_hooks::statusline::render::{ColorMode, RenderEnv};
use zygo_plugins::sync::SyncOpts;
use zygo_usage::{ReadbackRow, RedactionCount, RequestRow, Store, TrimRow, WorkUnitRow};
use zygo_work::policy::Policy;
use zygo_work::report::parse_since;
use zygo_workspace::mux::MuxError;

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
fn ctx(p: &Paths, slash: bool) -> VerbCtx {
    VerbCtx { slash, save: false, session_dir: None, paths: p.clone() }
}
fn v(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}
#[allow(clippy::too_many_arguments)] // test row builder: one positional field per column
fn req(s: &str, ts: i64, role: &str, model: &str, t: [u64; 4], usd: f64, adj: &[&str], compaction: bool) -> RequestRow {
    RequestRow {
        ts,
        session: s.into(),
        role_served: Some(role.into()),
        model: model.into(),
        input_tokens: t[0],
        output_tokens: t[1],
        cache_read_tokens: t[2],
        cache_write_tokens: t[3],
        estimated_usd: usd,
        adjustments: adj.iter().map(|a| a.to_string()).collect(),
        compaction,
        ..Default::default()
    }
}
fn trim(s: &str, ts: i64, stored: u64, view: u64) -> TrimRow {
    TrimRow {
        ts,
        session: s.into(),
        tool: "Bash".into(),
        kind: "head".into(),
        stored_bytes: stored,
        view_bytes: view,
        agent_id: None,
        result_id: None,
        command: None,
        shaper: None,
    }
}
fn unit(s: &str, u: &str, at: i64, g: &str, l: &str, n: u32) -> WorkUnitRow {
    WorkUnitRow {
        unit: u.into(),
        round: 1,
        session: s.into(),
        agent_id: "main".into(),
        began_at: at,
        guard_events: BTreeMap::from([(g.to_string(), BTreeMap::from([(l.to_string(), n)]))]),
        ..Default::default()
    }
}
/// S1: two `code`/`m-a` requests, S2: one `lead`/`m-b`; returns the UTC midnight of 2026-11-18.
fn seed(p: &Paths) -> i64 {
    let b = parse_since("2026-11-18").unwrap();
    let s = Store::open(&p.usage_db).unwrap();
    s.insert_request(&req("S1", b + 10, "code", "m-a", [100, 20, 300, 0], 0.01, &[], false)).unwrap();
    s.insert_request(&req("S1", b + 20, "code", "m-a", [50, 10, 150, 50], 0.005, &["context_signal"], true)).unwrap();
    s.insert_request(&req("S2", b + 30, "lead", "m-b", [200, 40, 0, 0], 0.02, &[], false)).unwrap();
    s.insert_trim(&trim("S1", b + 11, 5000, 1000)).unwrap();
    s.insert_trim(&trim("S2", b + 31, 2000, 500)).unwrap();
    s.insert_work_unit(&unit("S1", "ENG-1", b + 5, "claims", "notify", 2)).unwrap();
    s.insert_work_unit(&unit("S2", "ENG-2", b + 25, "scope", "enforce", 1)).unwrap();
    b
}
fn run(p: &Paths, a: &[&str], env: Option<&str>) -> anyhow::Result<String> {
    usage::run(&ctx(p, false), &v(a), env)
}
/// The O§6.3 test row: input 4, cache_read 0.4, cache_write_5m 5, cache_write 8 USD per Mtok.
const PRICED: &str = "[model.route.price_usd_per_mtok]\ninput = 4.0\ncache_read = 0.4\ncache_write = 8.0\ncache_write_5m = 5.0";
fn creq(s: &str, ts: i64, model: &str, provider: &str, cr: u64, cw: u64, compaction: bool) -> RequestRow {
    RequestRow {
        ts,
        session: s.into(),
        agent: "claude-code".into(),
        route: "/anthropic/v1/messages".into(),
        model: model.into(),
        provider: provider.into(),
        status: 200,
        input_tokens: 100,
        cache_read_tokens: cr,
        cache_write_tokens: cw,
        compaction,
        request_class: compaction.then(|| "compaction".into()),
        ..Default::default()
    }
}
fn ktrim(s: &str, ts: i64, key: (&str, Option<&str>, Option<&str>), kept: u64, rid: &str) -> TrimRow {
    TrimRow {
        ts,
        session: s.into(),
        tool: key.0.into(),
        kind: "shaped".into(),
        stored_bytes: kept + 100,
        view_bytes: 100,
        agent_id: None,
        result_id: Some(rid.into()),
        command: key.1.map(Into::into),
        shaper: key.2.map(Into::into),
    }
}
fn rb(s: &str, ts: i64, bytes: u64, rid: &str) -> ReadbackRow {
    ReadbackRow { ts, session: s.into(), read_in: s.into(), result_id: rid.into(), tool: "result_view".into(), bytes }
}
fn after_trimmed(out: &str) -> Vec<&str> {
    out.lines().skip_while(|l| !l.starts_with("tokens trimmed (estimate): ")).skip(1).collect()
}
fn spend_line(p: &Paths, a: &[&str]) -> String {
    run(p, a, None).unwrap().lines().find(|l| l.starts_with("estimated spend avoided: ")).unwrap().to_string()
}

/// Held by every test that forks a process, from its first stub write or fork until its last program has ended, so no
/// other test forks while a stub is open for writing (ETXTBSY).
static STUBS: Mutex<()> = Mutex::new(());
fn forks() -> std::sync::MutexGuard<'static, ()> {
    STUBS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Writes an executable `#!/bin/sh` program; the caller holds `forks()`.
#[cfg(unix)]
fn stub(dir: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let f = dir.join(name);
    std::fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
}

const ALL: &str = "scope: all sessions\nrequests: 3\ntokens: 350 in, 70 out, 450 cache read, 50 cache write\ncache read share: 53%\nestimated cost: $0.0350\nbytes trimmed: 5500\ntokens trimmed (estimate): 1375\nbytes read back: 0\ntokens kept out of context (estimate): 1375\nestimated spend avoided: ≈$0.0000\nviews: 2, read-backs: 0, view to read-back ratio: -\nby tool and command:\n  Bash - -: 2 views, 0 read-backs, 5500 bytes kept out, ≈$0.0000\ncompaction signals: 1\ncompactions observed: 1\nguard events: claims notify 2, scope enforce 1\nby role and model:\n  code m-a: 2 requests, 150 in, 30 out, 450 cache read, 50 cache write, $0.0150\n  lead m-b: 1 requests, 200 in, 40 out, 0 cache read, 0 cache write, $0.0200";
const S1: &str = "scope: session S1\nrequests: 2\ntokens: 150 in, 30 out, 450 cache read, 50 cache write\ncache read share: 69%\nestimated cost: $0.0150\nbytes trimmed: 4000\ntokens trimmed (estimate): 1000\nbytes read back: 0\ntokens kept out of context (estimate): 1000\nestimated spend avoided: ≈$0.0000\nviews: 1, read-backs: 0, view to read-back ratio: -\nby tool and command:\n  Bash - -: 1 view, 0 read-backs, 4000 bytes kept out, ≈$0.0000\ncompaction signals: 1\ncompactions observed: 1\nguard events: claims notify 2\nby role and model:\n  code m-a: 2 requests, 150 in, 30 out, 450 cache read, 50 cache write, $0.0150";

#[test]
fn usage_report_all_sessions() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    seed(&p);
    assert_eq!(run(&p, &[], None).unwrap(), ALL);
}

#[test]
fn usage_report_one_session() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    seed(&p);
    assert_eq!(run(&p, &["--session", "S1"], None).unwrap(), S1);
    assert_eq!(run(&p, &["--session=S1"], None).unwrap(), S1);
}

#[test]
fn usage_report_since_boundary() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let b = parse_since("2026-11-18").unwrap();
    let s = Store::open(&p.usage_db).unwrap();
    s.insert_request(&req("S3", b - 1, "code", "m-a", [7, 0, 0, 0], 0.0, &[], false)).unwrap();
    s.insert_request(&req("S3", b, "code", "m-a", [11, 0, 0, 0], 0.0, &[], false)).unwrap();
    let want = "scope: since 2026-11-18\nrequests: 1\ntokens: 11 in, 0 out, 0 cache read, 0 cache write\ncache read share: 0%\nestimated cost: $?\nbytes trimmed: 0\ntokens trimmed (estimate): 0\nbytes read back: 0\ntokens kept out of context (estimate): 0\nestimated spend avoided: ≈$0.0000\nviews: 0, read-backs: 0, view to read-back ratio: -\nby tool and command: none\ncompaction signals: 0\ncompactions observed: 0\nguard events: none\nby role and model:\n  code m-a: 1 requests, 11 in, 0 out, 0 cache read, 0 cache write, $?";
    assert_eq!(run(&p, &["--since", "2026-11-18"], None).unwrap(), want);
    assert_eq!(run(&p, &["--since=2026-11-18"], None).unwrap(), want);
}

#[test]
fn usage_report_env_session_default() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    seed(&p);
    assert_eq!(run(&p, &[], Some("S1")).unwrap(), S1);
    assert!(run(&p, &["--since", "2026-11-18"], Some("S1")).unwrap().starts_with("scope: since 2026-11-18\nrequests: 3\n"));
    assert!(run(&p, &["--session", "S2"], Some("S1")).unwrap().starts_with("scope: session S2\nrequests: 1\n"));
    assert!(run(&p, &["--session", "S1", "--since", "2026-11-18"], None).unwrap().starts_with("scope: session S1 since 2026-11-18\nrequests: 2\n"));
}

#[test]
fn usage_report_empty_store_creates_nothing() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let want = "scope: all sessions\nrequests: 0\ntokens: 0 in, 0 out, 0 cache read, 0 cache write\ncache read share: -\nestimated cost: $0.0000\nbytes trimmed: 0\ntokens trimmed (estimate): 0\nbytes read back: 0\ntokens kept out of context (estimate): 0\nestimated spend avoided: ≈$0.0000\nviews: 0, read-backs: 0, view to read-back ratio: -\nby tool and command: none\ncompaction signals: 0\ncompactions observed: 0\nguard events: none\nby role and model: none";
    assert_eq!(run(&p, &[], None).unwrap(), want);
    assert!(!p.usage_db.exists() && !p.data_dir.exists());
}

/// H§14 #18, AU26: the exact `bytes trimmed` line stays, and the estimate `ceil(bytes ÷ 4)` follows it as a whole number.
#[test]
fn h14_18_usage_keeps_bytes_and_adds_estimated_tokens() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let s = Store::open(&p.usage_db).unwrap();
    s.insert_trim(&trim("S1", 1, 100_000, 7_840)).unwrap();
    s.insert_trim(&trim("S2", 2, 5, 0)).unwrap();
    let lines = |a: &[&str]| -> Vec<String> { run(&p, a, None).unwrap().lines().map(str::to_string).collect() };
    let one = lines(&["--session", "S1"]);
    let at = one.iter().position(|l| l == "bytes trimmed: 92160").unwrap_or_else(|| panic!("{one:?}"));
    assert_eq!(one[at + 1], "tokens trimmed (estimate): 23040");
    assert!(has(&one, "compaction signals: 0"), "{one:?}");
    // 5 bytes are 2 estimated tokens: the estimate rounds up.
    let two = lines(&["--session", "S2"]);
    assert!(has(&two, "bytes trimmed: 5") && has(&two, "tokens trimmed (estimate): 2"), "{two:?}");
    let all = lines(&[]);
    assert!(has(&all, "bytes trimmed: 92165") && has(&all, "tokens trimmed (estimate): 23042"), "{all:?}");
}

#[test]
fn savings_usage_prints_o66_block() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    std::fs::write(&p.config_file, cfg(&[("p1", PRICED)])).unwrap();
    let s = Store::open(&p.usage_db).unwrap();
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
        s.insert_request(&creq("S", ts, "m1", "p1", cr, cw, ts == 170)).unwrap();
    }
    let (lib, diff, size) = (("Bash", Some("cargo test"), Some("libtest")), ("Bash", Some("git diff"), Some("diff")), ("Read", None, Some("size")));
    for (i, kept) in [5_000, 5_000, 5_000, 5_000, 5_000, 5_500].into_iter().enumerate() {
        s.insert_trim(&ktrim("S", 100, lib, kept, &format!("L{i}"))).unwrap();
    }
    for i in 0..3 {
        s.insert_trim(&ktrim("S", 100, diff, 3_000, &format!("D{i}"))).unwrap();
    }
    for i in 0..5 {
        s.insert_trim(&ktrim("S", 100, size, 100, &format!("Z{i}"))).unwrap();
    }
    for (rid, bytes) in [("L0", 1_000), ("L1", 1_000), ("Z0", 2_000)] {
        s.insert_readback(&rb("S", 155, bytes, rid)).unwrap();
    }
    let out = run(&p, &[], None).unwrap();
    let b = after_trimmed(&out);
    assert_eq!(
        b[..8],
        [
            "bytes read back: 4000",
            "tokens kept out of context (estimate): 9000",
            "estimated spend avoided: ≈$0.1146",
            "views: 14, read-backs: 3, view to read-back ratio: 4.67",
            "by tool and command:",
            "  Bash cargo test libtest: 6 views, 2 read-backs, 28500 bytes kept out, ≈$0.0888",
            "  Bash git diff diff: 3 views, 0 read-backs, 9000 bytes kept out, ≈$0.0270",
            "  Read - size: 5 views, 1 read-back, -1500 bytes kept out, ≈-$0.0012",
        ],
        "{out}"
    );
    assert!(b[8].starts_with("compaction signals: "), "{out}");
}

#[test]
fn savings_usage_rates_follow_catalog_provider_and_tier() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let p2 = |k: f64| {
        format!(
            "[model.route.price_usd_per_mtok]\ninput = {:?}\ncache_read = {:?}\ncache_write = {:?}\ncache_write_5m = {:?}",
            400.0 * k,
            40.0 * k,
            800.0 * k,
            500.0 * k
        )
    };
    let long = format!("{PRICED}\nlong_context = {{ above = 5000, input = 40.0, output = 0.0, cache_read = 4.0, cache_write = 80.0 }}");
    let write = |k: f64| std::fs::write(&p.config_file, cfg(&[("p0", ""), ("p1", &long), ("p2", &p2(k))])).unwrap();
    write(1.0);
    let s = Store::open(&p.usage_db).unwrap();
    for (sess, prov, c) in [("A", "p2", 1_000), ("B", "", 1_000), ("C", "p0", 1_000), ("D", "p1", 3_000)] {
        s.insert_request(&creq(sess, 20, "m1", prov, c, c, false)).unwrap();
        s.insert_trim(&ktrim(sess, 10, ("Bash", None, None), 4_000_000, sess)).unwrap();
    }
    assert_eq!(spend_line(&p, &["--session", "A"]), "estimated spend avoided: ≈$500.0000"); // the named provider's cache_write_5m
    assert_eq!(spend_line(&p, &["--session", "B"]), "estimated spend avoided: ≈$5.0000"); // no provider: first priced (p1)
    assert_eq!(spend_line(&p, &["--session", "C"]), "estimated spend avoided: ≈$5.0000"); // p0 has no price: first priced (p1)
    assert_eq!(spend_line(&p, &["--session", "D"]), "estimated spend avoided: ≈$80.0000"); // prompt 6100 > 5000: tier cache_write
    write(2.0);
    assert_eq!(spend_line(&p, &["--session", "A"]), "estimated spend avoided: ≈$1000.0000");
    // O-C5: doubled catalog rates
}

#[test]
fn savings_usage_names_unpriced_requests() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let s = Store::open(&p.usage_db).unwrap();
    s.insert_request(&creq("E", 20, "m-none", "p1", 1_000, 1_000, false)).unwrap();
    s.insert_request(&creq("E", 30, "m-none", "p1", 2_000, 1_000, false)).unwrap();
    s.insert_trim(&ktrim("E", 10, ("Bash", None, None), 4_000, "E0")).unwrap();
    assert_eq!(spend_line(&p, &[]), "estimated spend avoided: ≈$0.0000 (2 requests had no price)");
}

#[test]
fn savings_usage_config_does_not_load_prints_unknown() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    seed(&p);
    std::fs::write(&p.config_file, "[[model]\n").unwrap();
    assert!(ALL.contains("\nestimated spend avoided: ≈$0.0000\n"));
    let key = "\n  Bash - -: 2 views, 0 read-backs, 5500 bytes kept out, ≈$0.0000\n";
    assert!(ALL.contains(key));
    let want = ALL
        .replace("\nestimated spend avoided: ≈$0.0000\n", "\nestimated spend avoided: unknown (config does not load)\n")
        .replace(key, "\n  Bash - -: 2 views, 0 read-backs, 5500 bytes kept out, unknown\n");
    assert_eq!(run(&p, &[], None).unwrap(), want);
}

/// O§6.6 sign: a negative amount that rounds to zero at four decimals prints `≈$0.0000`, on the total and the key.
#[test]
fn savings_usage_negative_rounding_to_zero_has_no_sign() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    std::fs::write(&p.config_file, cfg(&[("p1", PRICED)])).unwrap();
    let s = Store::open(&p.usage_db).unwrap();
    s.insert_trim(&ktrim("S", 10, ("Bash", None, None), 4, "R0")).unwrap();
    s.insert_readback(&rb("S", 15, 8, "R0")).unwrap();
    s.insert_request(&creq("S", 20, "m1", "p1", 1_000, 1_000, false)).unwrap();
    // trim 1 token × 5 − read-back 2 tokens × 5 USD per Mtok = −0.000005
    let out = run(&p, &[], None).unwrap();
    assert!(out.contains("\nestimated spend avoided: ≈$0.0000\n"), "{out}");
    assert!(out.contains("\n  Bash - -: 1 view, 1 read-back, -4 bytes kept out, ≈$0.0000\n"), "{out}");
}

/// O§6.3 step 3: a prompt equal to `above` takes the base tier (`>`, as `Prices::cost`); a tier with no
/// `cache_write_5m` writes at `cache_write`.
#[test]
fn savings_usage_rate_tier_boundary_and_no_5m_rate() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let long = format!("{PRICED}\nlong_context = {{ above = 5000, input = 40.0, output = 0.0, cache_read = 4.0, cache_write = 80.0 }}");
    let no5m = "[model.route.price_usd_per_mtok]\ninput = 4.0\noutput = 0.0\ncache_read = 0.4\ncache_write = 8.0";
    std::fs::write(&p.config_file, cfg(&[("p1", &long), ("p3", no5m)])).unwrap();
    let s = Store::open(&p.usage_db).unwrap();
    for (sess, prov, c) in [("F", "p1", 2_450), ("G", "p3", 1_000)] {
        s.insert_request(&creq(sess, 20, "m1", prov, c, c, false)).unwrap();
        s.insert_trim(&ktrim(sess, 10, ("Bash", None, None), 4_000_000, sess)).unwrap();
    }
    assert_eq!(spend_line(&p, &["--session", "F"]), "estimated spend avoided: ≈$5.0000"); // prompt 5000 = above: base cache_write_5m
    assert_eq!(spend_line(&p, &["--session", "G"]), "estimated spend avoided: ≈$8.0000");
    // no cache_write_5m: cache_write
}

#[test]
fn savings_usage_97d8767_database_prints_dash_keys() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    std::fs::create_dir_all(&p.data_dir).unwrap();
    let c = rusqlite::Connection::open(&p.usage_db).unwrap();
    c.execute_batch(zygo_usage::SCHEMA).unwrap();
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
    let before = std::fs::read(&p.usage_db).unwrap();
    let out = run(&p, &[], None).unwrap(); // Ok is exit 0
    assert_eq!(std::fs::read(&p.usage_db).unwrap(), before, "the database bytes changed");
    let files: Vec<_> = std::fs::read_dir(&p.data_dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(files, [OsString::from("usage.db")]);
    assert_eq!(
        after_trimmed(&out)[..6],
        [
            "bytes read back: 0",
            "tokens kept out of context (estimate): 225",
            "estimated spend avoided: ≈$0.0000",
            "views: 1, read-backs: 0, view to read-back ratio: -",
            "by tool and command:",
            "  Bash - -: 1 view, 0 read-backs, 900 bytes kept out, ≈$0.0000",
        ],
        "{out}"
    );
}

#[test]
fn savings_usage_escapes_tool_command_shaper() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let s = Store::open(&p.usage_db).unwrap();
    s.insert_trim(&ktrim("S1", 1, ("Bash\nforged: t", Some("c\u{1b}"), Some("s\nforged: s")), 4_000, "X0")).unwrap();
    let out = run(&p, &[], None).unwrap();
    assert!(!out.lines().any(|l| l.starts_with("forged:")), "{out}");
    assert!(out.contains("\n  Bash\\nforged: t c\\u{1b} s\\nforged: s: 1 view, 0 read-backs, 4000 bytes kept out, ≈$0.0000\n"), "{out}");
}

#[test]
fn usage_report_slash_equals_cli() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    seed(&p);
    let slash = usage::run(&ctx(&p, true), &v(&[]), None).unwrap();
    assert_eq!(slash, usage::run(&ctx(&p, false), &v(&[]), None).unwrap());
    assert_eq!(slash, ALL);
}

#[test]
fn usage_report_names_no_row_text() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let s = Store::open(&p.usage_db).unwrap();
    let t = || Some("x-sentinel-n35".to_string());
    s.insert_request(&RequestRow {
        ts: 1,
        session: "S9".into(),
        role_served: Some("code".into()),
        model: "m".into(),
        repo: t(),
        work_item: t(),
        agent_id: t(),
        token_label: t(),
        profile: t(),
        provider: "prov-sentinel-n35".into(),
        agent_type: t(),
        adjustments: vec!["adj-sentinel-n35".into()],
        redactions: vec![RedactionCount { id: "red-sentinel-n35".into(), count: 3 }],
        ..Default::default()
    })
    .unwrap();
    s.insert_work_unit(&unit("S9", "unit-sentinel-n35", 1, "claims", "notify", 1)).unwrap();
    for a in [&[][..], &["--session", "S9"][..]] {
        let out = run(&p, a, None).unwrap();
        assert!(out.contains("requests: 1"), "{out}");
        assert!(!out.contains("sentinel"), "{out}");
    }
}

#[test]
fn usage_report_escapes_role_and_model() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let s = Store::open(&p.usage_db).unwrap();
    s.insert_request(&req("S1", 1, "code\nforged: x\u{1b}", "m\nforged: y", [1, 0, 0, 0], 0.0, &[], false)).unwrap();
    let out = run(&p, &[], None).unwrap();
    assert!(!out.lines().any(|l| l.starts_with("forged:")), "{out}");
    assert!(out.contains("code\\nforged: x\\u{1b}") && out.contains("m\\nforged: y"), "{out}");
    assert_eq!(out.lines().count(), 17, "{out}");
}

#[test]
fn usage_report_corrupt_db_error() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    std::fs::create_dir_all(&p.data_dir).unwrap();
    std::fs::write(&p.usage_db, b"not a database").unwrap();
    let e = run(&p, &[], None).unwrap_err();
    assert!(e.to_string().starts_with("zygo usage: "), "{e}");
    assert!(e.downcast_ref::<UsageError>().is_none());
}

#[test]
fn usage_args_parse_table() {
    let s = |a: &[&str]| usage::parse(&v(a)).unwrap();
    assert_eq!(s(&[]), Args::default());
    for a in [&["--session", "S1"][..], &["--session=S1"][..]] {
        assert_eq!(s(a), Args { session: Some("S1".into()), ..Default::default() });
    }
    for a in [&["--since", "2026-11-18"][..], &["--since=2026-11-18"][..]] {
        assert_eq!(s(a), Args { since: Some("2026-11-18".into()), ..Default::default() });
    }
    assert_eq!(s(&["--daily"]), Args { daily: true, ..Default::default() });
    assert_eq!(s(&["--sync"]), Args { sync: true, ..Default::default() });
    assert_eq!(
        s(&["--session", "S1", "--since", "2026-11-18"]),
        Args { session: Some("S1".into()), since: Some("2026-11-18".into()), daily: false, sync: false, modules: false, plugins: false, json: false }
    );
    assert_eq!(
        s(&["--daily", "--session", "S1", "--since", "2026-11-18", "--json"]),
        Args { session: Some("S1".into()), since: Some("2026-11-18".into()), daily: true, sync: false, modules: false, plugins: false, json: true }
    );
}

#[test]
fn usage_args_errors_are_usage_errors() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let usage_text = "zygo usage: usage [--session <id> | --since <date>] [--daily] [--sync] [--modules] [--plugins] [--json]";
    for a in [
        &["--session"][..],
        &["--since"],
        &["--bogus"],
        &["S1"],
        &["--session", "a", "--session", "b"],
        &["--since", "a", "--since", "b"],
        &["--daily", "--sync"],
        &["--daily", "--modules"],
        &["--daily", "--plugins"],
        &["--sync", "--daily"],
    ] {
        let e = run(&p, a, None).unwrap_err();
        assert_eq!(e.downcast_ref::<UsageError>().unwrap_or_else(|| panic!("{a:?}: {e}")).0, usage_text, "{a:?}");
    }
    for bad in ["nope", "2026-13-45"] {
        let e = run(&p, &["--since", bad], None).unwrap_err();
        assert_eq!(e.downcast_ref::<UsageError>().unwrap().0, format!("zygo usage: --since takes a date YYYY-MM-DD, not `{bad}`"));
    }
    let e = run(&p, &["--sync"], None).unwrap_err();
    assert!(e.downcast_ref::<UsageError>().is_none() && e.to_string().contains("--sync"), "{e}");
}

#[test]
fn usage_args_binary_takes_session_value() {
    let _g = forks();
    let d = TempDir::new().unwrap();
    let zygo = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_zygo"))
            .args(args)
            .env("HOME", d.path())
            .env("LOCALAPPDATA", d.path())
            .env("APPDATA", d.path())
            .env("ZYGO_CONFIG", d.path().join("config.toml"))
            .env_remove("ZYGO_SESSION")
            .env_remove("ZYGO_SESSION_DIR")
            .current_dir(d.path())
            .output()
            .unwrap()
    };
    let o = zygo(&["usage", "--session", "S1"]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("scope: session S1\nrequests: 0\n"));
    let o = zygo(&["usage", "--since", "nope"]);
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(String::from_utf8_lossy(&o.stderr), "zygo usage: --since takes a date YYYY-MM-DD, not `nope`\n");
}

#[test]
fn usage_prints_unshaped_context_volume_ranked_by_carried_usd() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    std::fs::write(&p.config_file, cfg(&[("p1", PRICED)])).unwrap();
    let s = Store::open(&p.usage_db).unwrap();
    s.insert_request(&creq("U1", 110, "m1", "p1", 10_000, 1_000, false)).unwrap();
    s.insert_request(&creq("U1", 120, "m1", "p1", 11_000, 1_000, false)).unwrap();
    s.insert_request(&creq("U1", 160, "m1", "p1", 0, 20_000, false)).unwrap();
    s.insert_request(&creq("U1", 170, "m1", "p1", 20_000, 500, true)).unwrap();

    // cargo build: 40_000 bytes (10_000 tok) at ts=100 -> carried by 110 (5.0), 120 (0.4), 160 (5.0), 170 (0.4, compaction stops), total 10.8 -> $0.1080
    s.insert_untrimmed(&zygo_usage::UntrimmedRow {
        ts: 100,
        session: "U1".into(),
        agent_id: None,
        tool: "Bash".into(),
        kind: "text".into(),
        command: Some("cargo build".into()),
        bytes: 40_000,
    })
    .unwrap();
    // Read: 8_000 bytes (2_000 tok) at ts=115 -> carried by 120 (start: 5.0), 160 (5.0), 170 (0.4) = 10.4 -> $0.0208
    s.insert_untrimmed(&zygo_usage::UntrimmedRow {
        ts: 115,
        session: "U1".into(),
        agent_id: None,
        tool: "Read".into(),
        kind: "text".into(),
        command: None,
        bytes: 8_000,
    })
    .unwrap();
    // other: 2 calls of 2_000 bytes (1_000 tok total) at ts=165 -> carried by 170 (start: 5.0) -> $0.0050
    for ts in [165, 166] {
        s.insert_untrimmed(&zygo_usage::UntrimmedRow {
            ts,
            session: "U1".into(),
            agent_id: None,
            tool: "Bash".into(),
            kind: "text".into(),
            command: Some("other".into()),
            bytes: 2_000,
        })
        .unwrap();
    }

    let out = run(&p, &[], None).unwrap();
    let lines: Vec<&str> = out.lines().collect();
    let idx = lines.iter().position(|l| *l == "unshaped context volume:").unwrap_or_else(|| panic!("missing unshaped section:\n{out}"));
    assert_eq!(
        &lines[idx..idx + 4],
        &[
            "unshaped context volume:",
            "  Bash cargo build: 1 call, 40000 bytes, ≈$0.1080",
            "  Read -: 1 call, 8000 bytes, ≈$0.0208",
            "  Bash other: 2 calls, 4000 bytes, ≈$0.0050",
        ],
        "{out}"
    );

    // JSON includes unshaped_context ranked by carried USD.
    let j: serde_json::Value = serde_json::from_str(&run(&p, &["--json"], None).unwrap()).unwrap();
    let unshaped = j["unshaped_context"].as_array().unwrap_or_else(|| panic!("missing unshaped_context in json: {j}"));
    assert_eq!(unshaped.len(), 3);
    assert_eq!(unshaped[0]["tool"], "Bash");
    assert_eq!(unshaped[0]["command"], "cargo build");
    assert_eq!(unshaped[0]["calls"], 1);
    assert_eq!(unshaped[0]["bytes"], 40_000);
    assert!((unshaped[0]["estimated_usd"].as_f64().unwrap() - 0.108).abs() < 1e-9);
    assert_eq!(unshaped[1]["tool"], "Read");
    assert_eq!(unshaped[1]["command"], "-");
    assert_eq!(unshaped[2]["calls"], 2);

    // When config fails to load, amounts print `unknown`.
    std::fs::write(&p.config_file, "[[model]\n").unwrap();
    let out_unpriced = run(&p, &[], None).unwrap();
    assert!(out_unpriced.contains("  Bash cargo build: 1 call, 40000 bytes, unknown\n"), "{out_unpriced}");
}

#[test]
fn usage_unshaped_end_to_end_via_trim_hook_records_closed_list_only() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    std::fs::write(&p.config_file, cfg(&[("p1", PRICED)])).unwrap();
    let sd = SessionDir::new(d.path().join("sess"));
    sd.create().unwrap();
    let claude = "claude-code".parse::<Agent>().unwrap();
    SessionView { session: "S-E2E".into(), agent: claude, results: true, shape: true, ..Default::default() }.save(&sd).unwrap();
    let st = Store::open(&p.usage_db).unwrap();

    let call = |payload: serde_json::Value| {
        let bytes = serde_json::to_vec(&payload).unwrap();
        let input = zygo_core::hook::HookInput::parse(claude, &bytes).unwrap();
        let out = zygo_hooks::trim::trim_in_paths(&input, &sd, &p, &zygo_hooks::trim::TrimOpts::default()).unwrap();
        assert!(matches!(out, zygo_core::hook::HookOutput::None));
    };

    let secret_arg = "/private/secret/repo/file.rs";
    let secret_out = "SECRET_OUTPUT_CONTENT_XYZ\n";
    call(json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Bash",
        "tool_input": {"command": format!("git status --short {secret_arg}")},
        "tool_response": {"stdout": secret_out, "stderr": "", "isImage": false}
    }));
    call(json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Bash",
        "tool_input": {"command": "secretbin --api-key=secret123"},
        "tool_response": {"stdout": "ok\n", "stderr": "", "isImage": false}
    }));
    call(json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Read",
        "tool_input": {"file_path": secret_arg},
        "tool_response": {"type": "text", "file": {"filePath": secret_arg, "content": "hello world\n"}}
    }));

    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    st.insert_request(&creq("S-E2E", now + 10, "m1", "p1", 1_000, 1_000, false)).unwrap();
    drop(st);

    let out = run(&p, &["--session", "S-E2E"], None).unwrap();
    assert!(out.contains("unshaped context volume:\n"), "{out}");
    assert!(out.contains("  Bash git status: 1 call, 26 bytes, "), "{out}");
    assert!(out.contains("  Read -: 1 call, 12 bytes, "), "{out}");
    assert!(out.contains("  Bash other: 1 call, 3 bytes, "), "{out}");
    for forbidden in [secret_arg, "SECRET_OUTPUT_CONTENT_XYZ", "secretbin", "secret123", "--short"] {
        assert!(!out.contains(forbidden), "output leaked {forbidden}: {out}");
    }
    let db_bytes = std::fs::read(&p.usage_db).unwrap();
    let db_lossy = String::from_utf8_lossy(&db_bytes);
    for forbidden in [secret_arg, "SECRET_OUTPUT_CONTENT_XYZ", "secretbin", "secret123", "--short"] {
        assert!(!db_lossy.contains(forbidden), "usage.db leaked {forbidden}");
    }
}

#[test]
fn usage_daily_text_and_json_output() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());

    // Missing usage.db creates no file and returns empty daily report.
    assert_eq!(run(&p, &["--daily"], None).unwrap(), "scope: all sessions\ndaily (UTC): none");
    let empty_json: serde_json::Value = serde_json::from_str(&run(&p, &["--daily", "--json"], None).unwrap()).unwrap();
    assert_eq!(empty_json, json!({"scope": "all sessions", "days": []}));
    assert!(!p.usage_db.exists() && !p.data_dir.exists());

    std::fs::write(&p.config_file, cfg(&[("p1", PRICED)])).unwrap();
    let s = Store::open(&p.usage_db).unwrap();
    let d1_end = 1_797_379_199; // 2026-12-15T23:59:59Z
    let d2_start = 1_797_379_200; // 2026-12-16T00:00:00Z
    let d3_noon = 1_797_508_800; // 2026-12-17T12:00:00Z

    s.insert_request(&RequestRow { estimated_usd: 0.25, ..creq("D", d1_end - 10, "m1", "p1", 1_000, 1_000, false) }).unwrap();
    s.insert_trim(&ktrim("D", d1_end, ("Bash", Some("cargo test"), Some("libtest")), 40_000, "R1")).unwrap();
    s.insert_untrimmed(&zygo_usage::UntrimmedRow {
        ts: d1_end,
        session: "D".into(),
        agent_id: None,
        tool: "Bash".into(),
        kind: "text".into(),
        command: Some("cargo check".into()),
        bytes: 300,
    })
    .unwrap();

    s.insert_request(&RequestRow { estimated_usd: 1.50, ..creq("D", d2_start, "m1", "p1", 10_000, 1_000, false) }).unwrap();
    s.insert_readback(&rb("D", d2_start + 5, 50_000, "R1")).unwrap();
    s.insert_request(&RequestRow { estimated_usd: 0.50, ..creq("D", d2_start + 20, "m1", "p1", 0, 20_000, false) }).unwrap();
    s.insert_untrimmed(&zygo_usage::UntrimmedRow {
        ts: d2_start + 30,
        session: "D".into(),
        agent_id: None,
        tool: "Read".into(),
        kind: "text".into(),
        command: None,
        bytes: 1_200,
    })
    .unwrap();

    s.insert_untrimmed(&zygo_usage::UntrimmedRow {
        ts: d3_noon,
        session: "D".into(),
        agent_id: None,
        tool: "Grep".into(),
        kind: "text".into(),
        command: None,
        bytes: 450,
    })
    .unwrap();

    // Another session excluded by --session D.
    s.insert_untrimmed(&zygo_usage::UntrimmedRow {
        ts: d3_noon,
        session: "OTHER".into(),
        agent_id: None,
        tool: "Bash".into(),
        kind: "text".into(),
        command: Some("ls".into()),
        bytes: 9_999,
    })
    .unwrap();
    drop(s);

    let out = run(&p, &["--daily", "--session", "D"], None).unwrap();
    assert_eq!(
        out,
        concat!(
            "scope: session D\n",
            "daily (UTC):\n",
            "  2026-12-15: 1 requests, $0.2500, 40000 bytes trimmed, 0 bytes read back, 10000 net tokens kept out, ≈$0.1000 avoided, 300 unshaped bytes\n",
            "  2026-12-16: 2 requests, $2.0000, 0 bytes trimmed, 50000 bytes read back, -12500 net tokens kept out, ≈-$0.0625 avoided, 1200 unshaped bytes\n",
            "  2026-12-17: 0 requests, $0.0000, 0 bytes trimmed, 0 bytes read back, 0 net tokens kept out, ≈$0.0000 avoided, 450 unshaped bytes"
        )
    );

    let j: serde_json::Value =
        serde_json::from_str(&run(&p, &["--daily", "--session", "D", "--since", "2026-12-16", "--json"], None).unwrap()).unwrap();
    assert_eq!(j["scope"], "session D since 2026-12-16");
    let days = j["days"].as_array().unwrap();
    assert_eq!(days.len(), 2);
    assert_eq!(days[0]["day"], "2026-12-16");
    assert_eq!(days[0]["requests"], 2);
    assert!((days[0]["estimated_usd"].as_f64().unwrap() - 2.0).abs() < 1e-9);
    assert_eq!(days[0]["bytes_trimmed"], 0);
    assert_eq!(days[0]["bytes_read_back"], 50_000);
    assert_eq!(days[0]["kept_out_tokens"], -12_500);
    assert!((days[0]["spend_avoided_usd"].as_f64().unwrap() - (-0.0625)).abs() < 1e-9);
    assert_eq!(days[0]["untrimmed_bytes"], 1_200);
    assert_eq!(days[1]["day"], "2026-12-17");
    assert_eq!(days[1]["untrimmed_bytes"], 450);

    // Config parse failure prints `unknown` for avoided spend.
    std::fs::write(&p.config_file, "[[model]\n").unwrap();
    let unpriced = run(&p, &["--daily", "--session", "D"], None).unwrap();
    assert!(unpriced.contains("unknown avoided, 300 unshaped bytes"), "{unpriced}");
}

#[test]
fn usage_notional_cost_default_and_json() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let priced = "[model.route.price_usd_per_mtok]\ninput = 4.0\noutput = 20.0\ncache_read = 0.4\ncache_write = 8.0\ncache_write_5m = 5.0";
    std::fs::write(&p.config_file, cfg(&[("p1", priced)])).unwrap();
    let b = parse_since("2026-12-10").unwrap();
    let s = Store::open(&p.usage_db).unwrap();

    // Pure billed row (role=code, model=m-billed): stored $0.0500.
    s.insert_request(&RequestRow {
        ts: b + 10,
        session: "S1".into(),
        role_served: Some("code".into()),
        model: "m-billed".into(),
        provider: "p1".into(),
        input_tokens: 1_000,
        output_tokens: 100,
        estimated_usd: 0.05,
        ..Default::default()
    })
    .unwrap();
    // Passthrough row on custom model m1 (uses cache_write_5m = 5.0, not cache_write = 8.0):
    // 10_000 * 4 + 2_000 * 20 + 5_000 * 0.4 + 4_000 * 5 = 40_000 + 40_000 + 2_000 + 20_000 = 102_000 / 1e6 = 0.1020
    s.insert_request(&RequestRow {
        ts: b + 20,
        session: "S1".into(),
        role_served: Some("lead".into()),
        model: "m1".into(),
        provider: "p1".into(),
        passthrough: true,
        input_tokens: 10_000,
        output_tokens: 2_000,
        cache_read_tokens: 5_000,
        cache_write_tokens: 4_000,
        estimated_usd: 0.0,
        ..Default::default()
    })
    .unwrap();
    // Team row on built-in model claude-fable-5-2 (not in user config -> built-in fallback):
    // input=8.0, output=40.0, cache_read=0.20, cache_write_5m=10.0
    // 1_000 * 8 + 500 * 40 + 10_000 * 0.2 + 2_000 * 10 = 8_000 + 20_000 + 2_000 + 20_000 = 50_000 / 1e6 = 0.0500
    s.insert_request(&RequestRow {
        ts: b + 30,
        session: "S2".into(),
        role_served: Some("code".into()),
        model: "claude-fable-5-2".into(),
        provider: "claude".into(),
        token_label: Some("team-tok".into()),
        input_tokens: 1_000,
        output_tokens: 500,
        cache_read_tokens: 10_000,
        cache_write_tokens: 2_000,
        estimated_usd: 0.0,
        ..Default::default()
    })
    .unwrap();
    drop(s);

    let out = run(&p, &[], None).unwrap();
    assert!(out.contains("\nestimated cost: ≈$0.2020\n"), "{out}");
    assert!(out.contains("\n  code claude-fable-5-2: 1 requests, 1000 in, 500 out, 10000 cache read, 2000 cache write, ≈$0.0500"), "{out}");
    assert!(out.contains("\n  code m-billed: 1 requests, 1000 in, 100 out, 0 cache read, 0 cache write, $0.0500"), "{out}");
    assert!(out.contains("\n  lead m1: 1 requests, 10000 in, 2000 out, 5000 cache read, 4000 cache write, ≈$0.1020"), "{out}");

    // --session S1 and --since scope properly.
    let s1 = run(&p, &["--session", "S1"], None).unwrap();
    assert!(s1.contains("\nestimated cost: ≈$0.1520\n"), "{s1}");
    let since = run(&p, &["--since", "2026-12-10"], None).unwrap();
    assert!(since.contains("\nestimated cost: ≈$0.2020\n"), "{since}");

    // --json fields at top-level and in by_role_model.
    let j: serde_json::Value = serde_json::from_str(&run(&p, &["--json"], None).unwrap()).unwrap();
    assert!((j["estimated_usd"].as_f64().unwrap() - 0.202).abs() < 1e-9, "{j}");
    assert_eq!(j["cost_notional"], true, "{j}");
    assert_eq!(j["cost_unpriced"], 0, "{j}");
    let rows = j["by_role_model"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["model"], "claude-fable-5-2");
    assert!((rows[0]["estimated_usd"].as_f64().unwrap() - 0.05).abs() < 1e-9);
    assert_eq!(rows[0]["cost_notional"], true);
    assert_eq!(rows[0]["cost_unpriced"], 0);
    assert_eq!(rows[1]["model"], "m-billed");
    assert!((rows[1]["estimated_usd"].as_f64().unwrap() - 0.05).abs() < 1e-9);
    assert_eq!(rows[1]["cost_notional"], false);
    assert_eq!(rows[1]["cost_unpriced"], 0);
    assert_eq!(rows[2]["model"], "m1");
    assert!((rows[2]["estimated_usd"].as_f64().unwrap() - 0.102).abs() < 1e-9);
    assert_eq!(rows[2]["cost_notional"], true);
    assert_eq!(rows[2]["cost_unpriced"], 0);
}

#[test]
fn usage_unpriced_partial_and_zero_token_markers() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let s = Store::open(&p.usage_db).unwrap();
    // S1: unpriced billed row with tokens -> $?
    s.insert_request(&req("S1", 10, "code", "unknown-b", [100, 10, 0, 0], 0.0, &[], false)).unwrap();
    // S2: unpriced passthrough row with tokens -> ≈$?
    s.insert_request(&RequestRow { passthrough: true, ..req("S2", 20, "code", "unknown-p", [100, 10, 0, 0], 0.0, &[], false) }).unwrap();
    // S3: partially priced mixed (1 priced billed + 1 unpriced passthrough) -> ≈$0.0400+
    s.insert_request(&req("S3", 30, "code", "billed-ok", [100, 10, 0, 0], 0.04, &[], false)).unwrap();
    s.insert_request(&RequestRow { passthrough: true, ..req("S3", 31, "code", "unknown-p", [100, 10, 0, 0], 0.0, &[], false) }).unwrap();
    // S4: partially priced billed (1 priced billed + 1 unpriced billed) -> $0.0300+
    s.insert_request(&req("S4", 40, "code", "billed-ok", [100, 10, 0, 0], 0.03, &[], false)).unwrap();
    s.insert_request(&req("S4", 41, "code", "unknown-b", [50, 5, 0, 0], 0.0, &[], false)).unwrap();
    // S5: zero-token passthrough row -> ≈$0.0000
    s.insert_request(&RequestRow { passthrough: true, ..req("S5", 50, "code", "unknown-z", [0, 0, 0, 0], 0.0, &[], false) }).unwrap();
    drop(s);

    for (sess, want_cost, want_usd, want_notional, want_unpriced) in [
        ("S1", "$?", 0.0, false, 1),
        ("S2", "≈$?", 0.0, true, 1),
        ("S3", "≈$0.0400+", 0.04, true, 1),
        ("S4", "$0.0300+", 0.03, false, 1),
        ("S5", "≈$0.0000", 0.0, true, 0),
    ] {
        let out = run(&p, &["--session", sess], None).unwrap();
        assert!(out.contains(&format!("\nestimated cost: {want_cost}\n")), "{sess}: {out}");
        let j: serde_json::Value = serde_json::from_str(&run(&p, &["--session", sess, "--json"], None).unwrap()).unwrap();
        assert!((j["estimated_usd"].as_f64().unwrap() - want_usd).abs() < 1e-9, "{sess}: {j}");
        assert_eq!(j["cost_notional"], want_notional, "{sess}: {j}");
        assert_eq!(j["cost_unpriced"], want_unpriced, "{sess}: {j}");
    }
}

#[test]
fn usage_notional_cost_broken_config_fallback() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    std::fs::write(&p.config_file, "[[model]\n").unwrap();
    let b = 1_797_379_200; // 2026-12-16T00:00:00Z
    let s = Store::open(&p.usage_db).unwrap();
    // Built-in model in passthrough mode: when config fails to load, pricer returns None (no crash, counted as unpriced).
    s.insert_request(&RequestRow {
        ts: b,
        session: "BROKEN".into(),
        role_served: Some("code".into()),
        model: "claude-fable-5-2".into(),
        provider: "claude".into(),
        passthrough: true,
        input_tokens: 1_000,
        output_tokens: 500,
        estimated_usd: 0.0,
        ..Default::default()
    })
    .unwrap();
    // Stored billed row remains priced.
    s.insert_request(&req("MIX", b, "code", "billed-ok", [100, 10, 0, 0], 0.025, &[], false)).unwrap();
    s.insert_request(&RequestRow {
        ts: b + 1,
        session: "MIX".into(),
        role_served: Some("code".into()),
        model: "claude-fable-5-2".into(),
        provider: "claude".into(),
        token_label: Some("team".into()),
        input_tokens: 1_000,
        output_tokens: 100,
        estimated_usd: 0.0,
        ..Default::default()
    })
    .unwrap();
    drop(s);

    let out = run(&p, &["--session", "BROKEN"], None).unwrap();
    assert!(out.contains("\nestimated cost: ≈$?\n"), "{out}");
    assert!(out.contains("\n  code claude-fable-5-2: 1 requests, 1000 in, 500 out, 0 cache read, 0 cache write, ≈$?"), "{out}");
    let j: serde_json::Value = serde_json::from_str(&run(&p, &["--session", "BROKEN", "--json"], None).unwrap()).unwrap();
    assert_eq!(j["estimated_usd"], 0.0);
    assert_eq!(j["cost_notional"], true);
    assert_eq!(j["cost_unpriced"], 1);

    let mix = run(&p, &["--session", "MIX"], None).unwrap();
    assert!(mix.contains("\nestimated cost: ≈$0.0250+\n"), "{mix}");
    let daily = run(&p, &["--daily", "--session", "MIX"], None).unwrap();
    assert!(daily.contains("2026-12-16: 2 requests, ≈$0.0250+,"), "{daily}");
    let daily_j: serde_json::Value = serde_json::from_str(&run(&p, &["--daily", "--session", "MIX", "--json"], None).unwrap()).unwrap();
    let day = &daily_j["days"][0];
    assert!((day["estimated_usd"].as_f64().unwrap() - 0.025).abs() < 1e-9, "{day}");
    assert_eq!(day["cost_notional"], true, "{day}");
    assert_eq!(day["cost_unpriced"], 1, "{day}");
}

#[test]
fn usage_billed_zero_usd_requires_zero_rate_route_not_positive_fallback() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let zero_priced = "[model.route.price_usd_per_mtok]\ninput = 0.0\ncache_read = 0.0\ncache_write = 0.0";
    std::fs::write(&p.config_file, cfg(&[("local-free", zero_priced)])).unwrap();
    let ts = 1_797_379_200; // 2026-12-16T00:00:00Z
    let s = Store::open(&p.usage_db).unwrap();

    // Billed row with estimated_usd == 0.0 on a built-in model ID via unpriced custom provider -> $? (D7).
    s.insert_request(&RequestRow {
        ts,
        session: "BUILTIN_UNPRICED".into(),
        role_served: Some("code".into()),
        model: "claude-sonnet-5-5".into(),
        provider: "custom-unpriced".into(),
        passthrough: false,
        input_tokens: 1_000,
        output_tokens: 500,
        estimated_usd: 0.0,
        ..Default::default()
    })
    .unwrap();

    // Billed row with estimated_usd == 0.0 on a configured zero-rate route -> $0.0000 (priced).
    s.insert_request(&RequestRow {
        ts: ts + 1,
        session: "ZERO_RATE".into(),
        role_served: Some("code".into()),
        model: "m1".into(),
        provider: "local-free".into(),
        passthrough: false,
        input_tokens: 1_000,
        output_tokens: 500,
        estimated_usd: 0.0,
        ..Default::default()
    })
    .unwrap();
    drop(s);

    let unpriced_out = run(&p, &["--session", "BUILTIN_UNPRICED"], None).unwrap();
    assert!(unpriced_out.contains("\nestimated cost: $?\n"), "{unpriced_out}");
    let unpriced_j: serde_json::Value = serde_json::from_str(&run(&p, &["--session", "BUILTIN_UNPRICED", "--json"], None).unwrap()).unwrap();
    assert_eq!(unpriced_j["estimated_usd"], 0.0);
    assert_eq!(unpriced_j["cost_notional"], false);
    assert_eq!(unpriced_j["cost_unpriced"], 1);

    let zero_out = run(&p, &["--session", "ZERO_RATE"], None).unwrap();
    assert!(zero_out.contains("\nestimated cost: $0.0000\n"), "{zero_out}");
    let zero_j: serde_json::Value = serde_json::from_str(&run(&p, &["--session", "ZERO_RATE", "--json"], None).unwrap()).unwrap();
    assert_eq!(zero_j["estimated_usd"], 0.0);
    assert_eq!(zero_j["cost_notional"], false);
    assert_eq!(zero_j["cost_unpriced"], 0);
}

#[test]
fn usage_daily_notional_unpriced_partial_and_json() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    std::fs::write(&p.config_file, cfg(&[("p1", PRICED)])).unwrap();
    let d1 = 1_797_292_800; // 2026-12-15T00:00:00Z
    let d2 = 1_797_379_200; // 2026-12-16T00:00:00Z
    let d3 = 1_797_465_600; // 2026-12-17T00:00:00Z
    let d4 = 1_797_552_000; // 2026-12-18T00:00:00Z
    let s = Store::open(&p.usage_db).unwrap();

    // Day 1: billed $0.1000 + passthrough m1 (1000*4 + 2000*5 = 14000 / 1e6 = 0.0140) -> ≈$0.1140
    s.insert_request(&req("S", d1, "code", "m-b", [100, 10, 0, 0], 0.1, &[], false)).unwrap();
    s.insert_request(&RequestRow {
        ts: d1 + 10,
        session: "S".into(),
        model: "m1".into(),
        provider: "p1".into(),
        passthrough: true,
        input_tokens: 1_000,
        cache_write_tokens: 2_000,
        estimated_usd: 0.0,
        ..Default::default()
    })
    .unwrap();
    // Day 2: unpriced team row + zero-token passthrough -> ≈$?
    s.insert_request(&RequestRow {
        ts: d2,
        session: "S".into(),
        model: "unknown-t".into(),
        token_label: Some("t".into()),
        input_tokens: 500,
        estimated_usd: 0.0,
        ..Default::default()
    })
    .unwrap();
    s.insert_request(&RequestRow { ts: d2 + 1, session: "S".into(), model: "unknown-z".into(), passthrough: true, ..Default::default() }).unwrap();
    // Day 3: partially priced billed -> $0.2000+
    s.insert_request(&req("S", d3, "code", "m-b", [100, 10, 0, 0], 0.2, &[], false)).unwrap();
    s.insert_request(&req("S", d3 + 1, "code", "unknown-b", [100, 10, 0, 0], 0.0, &[], false)).unwrap();
    // Day 4: zero requests (only untrimmed) -> $0.0000
    s.insert_untrimmed(&zygo_usage::UntrimmedRow {
        ts: d4,
        session: "S".into(),
        agent_id: None,
        tool: "Read".into(),
        kind: "text".into(),
        command: None,
        bytes: 100,
    })
    .unwrap();
    drop(s);

    let out = run(&p, &["--daily", "--session", "S"], None).unwrap();
    assert!(out.contains("2026-12-15: 2 requests, ≈$0.1140,"), "{out}");
    assert!(out.contains("2026-12-16: 2 requests, ≈$?,"), "{out}");
    assert!(out.contains("2026-12-17: 2 requests, $0.2000+,"), "{out}");
    assert!(out.contains("2026-12-18: 0 requests, $0.0000,"), "{out}");

    let j: serde_json::Value = serde_json::from_str(&run(&p, &["--daily", "--session", "S", "--json"], None).unwrap()).unwrap();
    let days = j["days"].as_array().unwrap();
    assert_eq!(days.len(), 4);
    assert!((days[0]["estimated_usd"].as_f64().unwrap() - 0.114).abs() < 1e-9);
    assert_eq!(days[0]["cost_notional"], true);
    assert_eq!(days[0]["cost_unpriced"], 0);
    assert_eq!(days[1]["estimated_usd"], 0.0);
    assert_eq!(days[1]["cost_notional"], true);
    assert_eq!(days[1]["cost_unpriced"], 1);
    assert!((days[2]["estimated_usd"].as_f64().unwrap() - 0.2).abs() < 1e-9);
    assert_eq!(days[2]["cost_notional"], false);
    assert_eq!(days[2]["cost_unpriced"], 1);
    assert_eq!(days[3]["estimated_usd"], 0.0);
    assert_eq!(days[3]["cost_notional"], false);
    assert_eq!(days[3]["cost_unpriced"], 0);
}

#[test]
fn usage_daily_binary_and_mutual_exclusion() {
    let _g = forks();
    let d = TempDir::new().unwrap();
    let zygo = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_zygo"))
            .args(args)
            .env("HOME", d.path())
            .env("LOCALAPPDATA", d.path())
            .env("APPDATA", d.path())
            .env("ZYGO_CONFIG", d.path().join("config.toml"))
            .env_remove("ZYGO_SESSION")
            .env_remove("ZYGO_SESSION_DIR")
            .current_dir(d.path())
            .output()
            .unwrap()
    };
    let o = zygo(&["usage", "--daily"]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(String::from_utf8_lossy(&o.stdout), "scope: all sessions\ndaily (UTC): none\n");

    let o = zygo(&["usage", "--daily", "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let j: serde_json::Value = serde_json::from_str(&String::from_utf8_lossy(&o.stdout)).unwrap();
    assert_eq!(j, json!({"scope": "all sessions", "days": []}));

    for bad in [&["usage", "--daily", "--sync"][..], &["usage", "--daily", "--modules"], &["usage", "--daily", "--plugins"]] {
        let o = zygo(bad);
        assert_eq!(o.status.code(), Some(2), "{bad:?}: {}", String::from_utf8_lossy(&o.stderr));
    }
}

fn no_env(_: &str) -> Option<OsString> {
    None
}
fn found(s: &str) -> Probe {
    Probe::Output(s.into())
}
fn mn(a: Agent) -> String {
    zygo_config::builtin::min_agent_version(a).to_string()
}
fn lines_with(p: &Paths, secrets: &dyn SecretStore, probe: &dyn Fn(&str) -> Probe) -> Vec<String> {
    let m = load(&LoadContext { paths: p.clone(), repo: None, team: None }).unwrap();
    doctor_report(
        &Env {
            paths: p,
            repo: None,
            search_path: None,
            claude_config_dir: None,
            secrets,
            env: &no_env,
            probe,
            server: None,
            tmux: Err(MuxError::TimedOut),
            tty: false,
        },
        &m,
    )
}
fn lines(p: &Paths, probe: &dyn Fn(&str) -> Probe) -> Vec<String> {
    lines_with(p, &MemStore::new(), probe)
}
fn has(l: &[String], t: &str) -> bool {
    l.iter().any(|x| x == t)
}

#[test]
fn doctor_agents_versions() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let (c, o) = (mn("claude-code".parse::<Agent>().unwrap()), mn("opencode".parse::<Agent>().unwrap()));
    let act = compiled_act_lite_version();
    let l = lines(&p, &|prog| match prog {
        "claude" => found(&format!("{c} (Claude Code)")),
        "opencode" => found(&o),
        "act-lite" => found(&format!("act-lite {act}")),
        _ => Probe::NotFound,
    });
    assert!(has(&l, &format!("agent claude-code: {c} (minimum {c})")), "{l:?}");
    assert!(has(&l, &format!("agent opencode: {o} (minimum {o})")), "{l:?}");
    assert!(has(&l, &format!("act-lite: {act} (list compiled for {act})")), "{l:?}");
    let l = lines(&p, &|prog| if prog == "claude" { found("99.0.0 (Claude Code)") } else { Probe::NotFound });
    assert!(has(&l, &format!("agent claude-code: 99.0.0 (minimum {c})")), "{l:?}");
    let l = lines(&p, &|prog| if prog == "claude" { found("1.0.0\n99.0.0") } else { Probe::NotFound });
    assert!(has(&l, &format!("agent claude-code: 1.0.0 (minimum {c}; below minimum)")), "{l:?}");
}

#[test]
fn doctor_agy_version_check() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let min = mn("agy".parse::<Agent>().unwrap());
    let ok = lines(&p, &|prog| if prog == "agy" { found(&min) } else { Probe::NotFound });
    assert!(has(&ok, &format!("agent agy: {min} (minimum {min})")), "{ok:?}");
    let old = lines(&p, &|prog| if prog == "agy" { found("1.5.0") } else { Probe::NotFound });
    assert!(has(&old, &format!("agent agy: 1.5.0 (minimum {min}; below minimum)")), "{old:?}");
}

#[test]
fn doctor_agents_below_minimum_missing_unreadable() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let (c, o) = (mn("claude-code".parse::<Agent>().unwrap()), mn("opencode".parse::<Agent>().unwrap()));
    let l = lines(&p, &|prog| if prog == "claude" { found("0.0.1 (Claude Code)") } else { Probe::NotFound });
    assert!(has(&l, &format!("agent claude-code: 0.0.1 (minimum {c}; below minimum)")), "{l:?}");
    assert!(has(&l, "agent opencode: not found"), "{l:?}");
    let l = lines(&p, &|prog| if prog == "claude" { found(&format!("{c}-beta (Claude Code)")) } else { Probe::NotFound });
    assert!(has(&l, &format!("agent claude-code: {c}-beta (minimum {c}; below minimum)")), "{l:?}");
    let l = lines(&p, &|prog| if prog == "claude" { found("garbage") } else { Probe::Failed });
    assert!(has(&l, &format!("agent claude-code: unknown (minimum {c})")), "{l:?}");
    assert!(has(&l, &format!("agent opencode: unknown (minimum {o})")), "{l:?}");
}

#[test] // OC-9, V§6.5 bullet 4, acceptance item 18
fn oc2_version_doctor_lines() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let o = mn("opencode".parse::<Agent>().unwrap());
    assert_eq!(o, "2.4.3");
    let probe_oc = |v: &'static str| move |prog: &str| if prog == "opencode" { found(v) } else { Probe::NotFound };
    let l = lines(&p, &probe_oc("1.19.6"));
    assert!(has(&l, "agent opencode: 1.19.6 (minimum 2.4.3; not supported)"), "{l:?}");
    let l = lines(&p, &probe_oc("2.0.0-beta.1"));
    assert!(has(&l, "agent opencode: 2.0.0-beta.1 (minimum 2.4.3; not supported)"), "{l:?}");
    let l = lines(&p, &probe_oc("2.1.0"));
    assert!(has(&l, "agent opencode: 2.1.0 (minimum 2.4.3; below minimum)"), "{l:?}");
    let l = lines(&p, &probe_oc("2.4.3"));
    assert!(has(&l, "agent opencode: 2.4.3 (minimum 2.4.3)"), "{l:?}");
}

#[test] // OC-9: the `max_version` line stays for a client that sets one (no client does today; R3 option A)
fn doctor_agents_past_max_version_line() {
    let spec = ClientSpec { max_version: Some("3.0.0"), ..Agent::DEFAULT.spec().clone() };
    let c = mn(Agent::DEFAULT);
    let want = format!("agent claude-code: 3.0.0 (supported {c} up to but not including 3.0.0; not supported)");
    assert_eq!(agent_lines(&[&spec], &|_| found("3.0.0")), [want]);
}

#[test]
fn doctor_agents_act_lite_versions() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let act = compiled_act_lite_version();
    let at = |r: Probe| lines(&p, &move |prog| if prog == "act-lite" { r.clone() } else { Probe::NotFound });
    assert!(has(&at(found("act-lite 9.9.9")), &format!("act-lite: 9.9.9 (list compiled for {act}; version mismatch)")));
    assert!(has(&at(Probe::NotFound), "act-lite: not found"));
    assert!(has(&at(found("???")), "act-lite: unknown"));
    assert!(has(&at(Probe::Failed), "act-lite: unknown"));
}

#[test]
fn doctor_agents_hostile_version_output() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let c = mn("claude-code".parse::<Agent>().unwrap());
    let l = lines(&p, &|prog| if prog == "claude" { found("\u{1b}[2J\nagent claude-code: 99.0.0") } else { Probe::NotFound });
    assert!(has(&l, &format!("agent claude-code: unknown (minimum {c})")), "{l:?}");
    assert!(!l.iter().any(|x| x.starts_with("agent claude-code: 99.0.0")), "{l:?}");
    assert!(!l.iter().any(|x| x.contains('\u{1b}')), "{l:?}");
}

#[test]
fn doctor_agents_compiled_version_is_the_fixture() {
    let t = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/act-lite/languages.json")).unwrap();
    let j: serde_json::Value = serde_json::from_str(&t).unwrap();
    assert_eq!(j["act_lite"].as_str().unwrap().trim_start_matches('v'), compiled_act_lite_version());
}

#[cfg(unix)]
#[test]
#[ignore = "timing: the 5 s probe bound on a stub shell"]
fn doctor_probe_reads_version_output() {
    let d = TempDir::new().unwrap();
    let _g = forks();
    stub(d.path(), "act-lite", "[ \"$1\" = --version ] || exit 3; echo \"act-lite 1.2.5\"");
    assert_eq!(probe_version("act-lite", Some(d.path().as_os_str()), Duration::from_secs(5)), Probe::Output("act-lite 1.2.5".into()));
}

#[cfg(unix)]
#[test]
#[ignore = "timing: the 5 s probe bound on a stub shell"]
fn doctor_probe_skips_leading_blank_lines() {
    let d = TempDir::new().unwrap();
    let _g = forks();
    stub(d.path(), "act-lite", "printf '\\n  \\nfoo 1.2.3\\n'");
    assert_eq!(probe_version("act-lite", Some(d.path().as_os_str()), Duration::from_secs(5)), Probe::Output("foo 1.2.3".into()));
}

#[cfg(unix)]
#[test]
fn doctor_probe_not_found_and_failed() {
    let d = TempDir::new().unwrap();
    assert_eq!(probe_version("act-lite", Some(d.path().as_os_str()), Duration::from_secs(5)), Probe::NotFound);
    let _g = forks();
    stub(d.path(), "act-lite", "exit 1");
    assert_eq!(probe_version("act-lite", Some(d.path().as_os_str()), Duration::from_secs(5)), Probe::Failed);
}

#[cfg(unix)]
#[test]
fn doctor_probe_past_deadline_spawns_nothing() {
    let d = TempDir::new().unwrap();
    let marker = d.path().join("marker");
    let _g = forks();
    stub(d.path(), "act-lite", &format!("echo ran > \"{}\"; echo 1.0.0", marker.display()));
    assert_eq!(probe_version("act-lite", Some(d.path().as_os_str()), Duration::ZERO), Probe::Failed);
    assert!(!marker.exists());
}

#[cfg(unix)]
#[test]
#[ignore = "timing: asserts elapsed time against the probe bound"]
fn doctor_probe_kills_a_hung_program() {
    let d = TempDir::new().unwrap();
    let pidfile = d.path().join("pid");
    let _g = forks();
    stub(d.path(), "act-lite", &format!("echo $$ > \"{}\"; exec sleep 30", pidfile.display()));
    let t = std::time::Instant::now();
    assert_eq!(probe_version("act-lite", Some(d.path().as_os_str()), Duration::from_secs(1)), Probe::Failed);
    assert!(t.elapsed() < Duration::from_secs(5));
    let pid = std::fs::read_to_string(&pidfile).unwrap();
    let alive = Command::new("kill").args(["-0", pid.trim()]).output().unwrap().status.success();
    assert!(!alive, "the hung program is still running");
}

#[cfg(unix)]
#[test]
#[ignore = "timing: the 5 s probe bound on a stub shell"]
fn doctor_probe_output_is_capped() {
    let d = TempDir::new().unwrap();
    let _g = forks();
    stub(d.path(), "act-lite", "head -c 10000 /dev/zero | tr '\\0' x; echo ' 1.0.0'");
    let Probe::Output(s) = probe_version("act-lite", Some(d.path().as_os_str()), Duration::from_secs(5)) else { panic!("no output") };
    assert!(s.len() <= 4096 && !s.contains("1.0.0"), "{}", s.len());
}

/// The pid in `pidfile` names a live process (or an unreaped zombie).
#[cfg(unix)]
fn alive(pidfile: &Path) -> bool {
    let pid = std::fs::read_to_string(pidfile).unwrap();
    Command::new("kill").args(["-0", pid.trim()]).output().unwrap().status.success()
}

#[cfg(unix)]
#[test]
#[ignore = "timing: asserts the probe ends within its 2 s bound"]
fn doctor_probe_grandchild_holding_stdout_keeps_the_version() {
    let d = TempDir::new().unwrap();
    let _g = forks();
    stub(d.path(), "act-lite", "sleep 31 &\necho 1.0.0");
    let t = std::time::Instant::now();
    assert_eq!(probe_version("act-lite", Some(d.path().as_os_str()), Duration::from_secs(2)), Probe::Output("1.0.0".into()));
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
}

#[cfg(unix)]
#[test]
#[ignore = "timing: 2 s probe bound and a 2 s poll for the reaped grandchild"]
fn doctor_probe_no_grandchild_survives() {
    for last in ["exit 1", "echo 1.0.0"] {
        let d = TempDir::new().unwrap();
        let pf = d.path().join("pid");
        let _g = forks();
        stub(d.path(), "act-lite", &format!("sleep 31 &\necho $! > \"{}\"\n{last}", pf.display()));
        let r = probe_version("act-lite", Some(d.path().as_os_str()), Duration::from_secs(2));
        assert_eq!(r, if last == "exit 1" { Probe::Failed } else { Probe::Output("1.0.0".into()) });
        // The killed grandchild is reaped by init; give it a moment.
        let t = std::time::Instant::now();
        while alive(&pf) && t.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let a = alive(&pf);
        if a {
            let _ = Command::new("kill").args(["-9", std::fs::read_to_string(&pf).unwrap().trim()]).output();
        }
        assert!(!a, "the grandchild of `{last}` survives the probe");
    }
}

#[cfg(unix)]
#[test]
#[ignore = "timing: asserts elapsed time against the probe bound"]
fn doctor_probe_kills_a_term_ignoring_endless_printer() {
    let d = TempDir::new().unwrap();
    let pf = d.path().join("pid");
    let _g = forks();
    stub(d.path(), "act-lite", &format!("trap '' TERM\necho $$ > \"{}\"\nwhile :; do echo xxxxxxxxxxxxxxxxxxxxxxxx; done", pf.display()));
    let t = std::time::Instant::now();
    assert_eq!(probe_version("act-lite", Some(d.path().as_os_str()), Duration::from_secs(1)), Probe::Failed);
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
    assert!(!alive(&pf), "the printer is still running");
}

#[test]
fn doctor_probe_skips_relative_path_entries() {
    let d = TempDir::new().unwrap();
    let joined = std::env::join_paths(["bin".as_ref(), Path::new("."), Path::new(""), d.path()]).unwrap();
    assert_eq!(absolute_entries(Some(&joined)).unwrap(), d.path().as_os_str());
    assert!(absolute_entries(None).is_none());
    assert!(absolute_entries(Some(&std::env::join_paths(["bin", "."]).unwrap())).is_none());
}

/// A config with one model and one `[[model.route]]` and `[provider.<name>]` per `(name, extra)`; `extra` is a route
/// table (`[model.route.…]`) or lines of the provider entry.
fn cfg(providers: &[(&str, &str)]) -> String {
    let mut t = String::from("[[model]]\nid = \"m1\"\n[model.facts]\nreasoning = \"always\"\neffort_levels = [\"low\", \"high\"]\ncontext_window = 200000\nmax_output_tokens = 64000\n");
    for (n, extra) in providers {
        let (route, entry) = if extra.starts_with('[') { (*extra, "") } else { ("", *extra) };
        t += &format!(
            "[[model.route]]\nprovider = \"{n}\"\nupstream_model = \"u\"\n{route}\n[provider.{n}]\nbase_url = \"https://p.example.invalid\"\ndialects = [\"anthropic\"]\n{entry}\n"
        );
    }
    t
}
fn never(_: &str) -> Probe {
    Probe::NotFound
}

#[test]
fn doctor_keys_secret_store_backend() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    assert!(has(&lines_with(&p, &MemStore::new(), &never), "secret store: os-keychain"));
    let file = Auto::new(None, FileStore::new(d.path().join("keys.toml")));
    assert!(has(&lines_with(&p, &file, &never), &format!("secret store: {}", Backend::File)));
}

struct Broken;
impl SecretStore for Broken {
    fn backend(&self) -> Backend {
        Backend::OsKeychain
    }
    fn get(&self, _: &str) -> anyhow::Result<Option<Secret>> {
        Err(anyhow::anyhow!("store unavailable"))
    }
    fn set(&self, _: &str, _: &Secret) -> anyhow::Result<Backend> {
        unreachable!()
    }
    fn delete(&self, _: &str) -> anyhow::Result<bool> {
        unreachable!()
    }
}

#[test]
fn doctor_keys_per_provider_and_no_value_printed() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    std::fs::write(
        &p.config_file,
        cfg(&[
            ("acme", "key = \"keychain:acme\""),
            ("viaenv", "key = \"env:ZYGO_N35_KEY\""),
            ("local", ""),
            ("off", "key = \"env:ZYGO_N35_OFF\"\nenabled = false"),
        ]),
    )
    .unwrap();
    let store = MemStore::new();
    let stored = format!("k-{}", ulid::Ulid::generate());
    store.set("acme", &Secret::new(stored.clone())).unwrap();
    let from_env = format!("e-{}", ulid::Ulid::generate());
    let m = load(&LoadContext { paths: p.clone(), repo: None, team: None }).unwrap();
    let with_env = |value: Option<String>| {
        let env = move |n: &str| if n == "ZYGO_N35_KEY" { value.clone().map(OsString::from) } else { None };
        doctor_report(
            &Env {
                paths: &p,
                repo: None,
                search_path: None,
                claude_config_dir: None,
                secrets: &store,
                env: &env,
                probe: &never,
                server: None,
                tmux: Err(MuxError::TimedOut),
                tty: false,
            },
            &m,
        )
    };
    let first = with_env(None);
    assert!(has(&first, "provider acme: keychain:acme set"), "{first:?}");
    assert!(has(&first, "provider viaenv: env:ZYGO_N35_KEY unset"), "{first:?}");
    assert!(has(&first, "provider local: no key"), "{first:?}");
    assert!(!first.iter().any(|l| l.starts_with("provider off:")), "{first:?}");
    let second = with_env(Some(from_env.clone()));
    assert!(has(&second, "provider viaenv: env:ZYGO_N35_KEY set"), "{second:?}");
    let all = [first, second].concat().join("\n");
    assert!(!all.contains(&stored) && !all.contains(&from_env));
    let l = lines_with(&p, &Broken, &never);
    assert!(has(&l, "provider acme: keychain:acme unreadable (other)"), "{l:?}");
    assert!(!l.join("\n").contains("store unavailable"));
}

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .env("GIT_CONFIG_GLOBAL", NULL)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// A repository at `dir` with the plugin `demo` 1.0.0 whose `.mcp.json` is `mcp`, tagged `v1.0.0`; its path.
fn market_with(dir: &Path, mcp: &str) -> String {
    std::fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    write(
        dir,
        ".claude-plugin/marketplace.json",
        r#"{"name":"team","owner":{"name":"Owner"},"plugins":[{"name":"demo","source":"./plugins/demo","description":"Demo","version":"1.0.0"}]}"#,
    );
    write(dir, "plugins/demo/.claude-plugin/plugin.json", r#"{"name":"demo","version":"1.0.0","description":"Demo plugin","license":"MIT"}"#);
    write(dir, "plugins/demo/skills/hello/SKILL.md", "---\nname: hello\ndescription: Says hello\n---\nSay hello.\n");
    write(dir, "plugins/demo/.mcp.json", mcp);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "1.0.0"]);
    git(dir, &["tag", "v1.0.0"]);
    dir.display().to_string()
}
fn market(dir: &Path) -> String {
    market_with(dir, r#"{"mcpServers":{"nav":{"command":"zygo-n35-absent-tool"}}}"#)
}

/// Adds and enables `demo` from `src` into the store of `p`.
fn fill(p: &Paths, src: &str, tmp: &Path) {
    let empty = tmp.join("empty-gitconfig");
    std::fs::write(&empty, "").unwrap();
    zygo::cmd::marketplace::run_io(
        &ctx(p, false),
        &v(&["add", src, "--enable", "demo"]),
        None,
        Some(toml::Table::new()),
        &mut Cursor::new(String::new()),
        &mut Vec::new(),
        &SyncOpts { git_config_global: Some(empty), ..Default::default() },
    )
    .unwrap();
}

fn plug_lines(p: &Paths, search: Option<&Path>, claude: Option<&Path>) -> Vec<String> {
    let m = load(&LoadContext { paths: p.clone(), repo: None, team: None }).unwrap();
    doctor_report(
        &Env {
            paths: p,
            repo: None,
            search_path: search.map(|s| s.as_os_str().to_owned()),
            claude_config_dir: claude.map(Path::to_path_buf),
            secrets: &MemStore::new(),
            env: &no_env,
            probe: &never,
            server: None,
            tmux: Err(MuxError::TimedOut),
            tty: false,
        },
        &m,
    )
}
fn claude_dir(d: &Path, json: &str) -> PathBuf {
    let c = d.join("claude");
    write(&c, "plugins/installed_plugins.json", json);
    c
}

#[test]
#[ignore = "timing: the 5 s/20 s marketplace git bounds (zygo-plugins sync)"]
fn doctor_plugins_store_states() {
    let _g = forks();
    let d = TempDir::new().unwrap();
    let p = paths(&d.path().join("a"));
    assert!(has(&plug_lines(&p, None, None), "plugin store: manifest missing"));
    write(&p.plugin_store, "manifest.json", "{");
    assert!(plug_lines(&p, None, None).iter().any(|l| l.starts_with("plugin store: manifest invalid (")));

    let p = paths(&d.path().join("b"));
    fill(&p, &market(&d.path().join("src")), d.path());
    let l = plug_lines(&p, None, None);
    assert!(has(&l, "plugin store: manifest valid, plugins: 1"), "{l:?}");
    assert!(has(&l, "plugin zygo:act-lite: not in store; run zygo plugins sync"), "{l:?}");
    let mcp = p.plugin_store.join("team/demo/1.0.0/.mcp.json");
    let mut bytes = std::fs::read(&mcp).unwrap();
    bytes.push(b' ');
    std::fs::write(&mcp, bytes).unwrap();
    let l = plug_lines(&p, None, None);
    assert!(has(&l, "plugin team:demo: store copy changed; run zygo plugins sync"), "{l:?}");
}

#[test]
#[ignore = "timing: the 5 s/20 s marketplace git bounds (zygo-plugins sync)"]
fn doctor_plugins_missing_commands() {
    let _g = forks();
    let d = TempDir::new().unwrap();
    let p = paths(&d.path().join("a"));
    fill(&p, &market(&d.path().join("src")), d.path());
    let bin = d.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let l = plug_lines(&p, Some(&bin), None);
    assert!(has(&l, "plugin team:demo: zygo-n35-absent-tool not found (mcp server nav)"), "{l:?}");
    #[cfg(unix)]
    {
        stub(&bin, "zygo-n35-absent-tool", "exit 0");
        let l = plug_lines(&p, Some(&bin), None);
        assert!(!l.iter().any(|x| x.starts_with("plugin ") && x.contains("not found")), "{l:?}");
    }
}

#[test]
#[ignore = "timing: the 5 s/20 s marketplace git bounds (zygo-plugins sync)"]
fn doctor_plugins_echoed_fields_are_escaped() {
    let _g = forks();
    let d = TempDir::new().unwrap();
    let bin = d.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let p = paths(&d.path().join("a"));
    fill(&p, &market_with(&d.path().join("src"), r#"{"mcpServers":{"na\nv\u001b":{"command":"zygo-n35-absent\nforged: line\u001b[2J"}}}"#), d.path());
    let known = [
        "agent ",
        "act-lite:",
        "tmux:",
        "secret store:",
        "provider ",
        "server:",
        "plugin store:",
        "plugin ",
        "claude config:",
        "icons:",
        "preview: ",
        "repo policy:",
        "output style",
    ];
    let sane = |l: &[String]| {
        assert!(!l.iter().any(|x| x.starts_with("forged:") || x.contains('\u{1b}')), "{l:?}");
        assert!(l.iter().all(|x| known.iter().any(|k| x.starts_with(k))), "{l:?}");
    };
    let l = plug_lines(&p, Some(&bin), None);
    sane(&l);
    let want = r"plugin team:demo: zygo-n35-absent\nforged: line\u{1b}[2J not found (mcp server na\nv\u{1b})";
    assert_eq!(l.iter().filter(|x| **x == want).count(), 1, "{l:?}");

    let c = claude_dir(d.path(), r#"{"version":2,"plugins":{"demo@evil\nforged: line\u001b":[]}}"#);
    let l = plug_lines(&p, Some(&bin), Some(&c));
    sane(&l);
    let want = r"plugin team:demo: also installed in Claude Code as demo@evil\nforged: line\u{1b}; it would load twice";
    assert_eq!(l.iter().filter(|x| **x == want).count(), 1, "{l:?}");

    let p2 = paths(&d.path().join("b"));
    write(&p2.plugin_store, "manifest.json", "{\"plugins\":\n[1]}");
    let l = plug_lines(&p2, None, None);
    sane(&l);
    assert_eq!(l.iter().filter(|x| x.starts_with("plugin store: manifest invalid (")).count(), 1, "{l:?}");
}

#[test]
fn doctor_plugins_also_in_claude_config() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    std::fs::write(
        &p.config_file,
        "[[marketplace]]\nname = \"team\"\nsource = \"github:example/agent-plugins\"\nref = \"v1.4.0\"\n[plugins]\nenable = [\"team:demo\"]\n",
    )
    .unwrap();
    let c = claude_dir(d.path(), r#"{"version":2,"plugins":{"demo@other-market":[{"scope":"user"}],"unrelated@x":[]}}"#);
    let l = plug_lines(&p, None, Some(&c));
    assert!(has(&l, "plugin team:demo: also installed in Claude Code as demo@other-market; it would load twice"), "{l:?}");
    assert!(!l.iter().any(|x| x.contains("unrelated")), "{l:?}");
    let none = d.path().join("none");
    let l = plug_lines(&p, None, Some(&none));
    assert!(!l.iter().any(|x| x.contains("also installed") || x.starts_with("claude config:")), "{l:?}");
    let c = claude_dir(&d.path().join("bad"), "{");
    assert!(plug_lines(&p, None, Some(&c)).iter().any(|x| x.starts_with("claude config: cannot read ")));
}

fn with_server(p: &Paths, server: Option<&str>) -> Vec<String> {
    let m = load(&LoadContext { paths: p.clone(), repo: None, team: None }).unwrap();
    doctor_report(
        &Env {
            paths: p,
            repo: None,
            search_path: None,
            claude_config_dir: None,
            secrets: &MemStore::new(),
            env: &no_env,
            probe: &never,
            server: server.map(str::to_string),
            tmux: Err(MuxError::TimedOut),
            tty: false,
        },
        &m,
    )
}

#[test]
fn doctor_report_server_line() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    assert!(has(&with_server(&p, None), "server: local mode"));
    assert!(has(&with_server(&p, Some("https://zygo.example.invalid")), "server: https://zygo.example.invalid"));
    let l = with_server(&p, Some("u\nforged: x"));
    assert!(has(&l, r"server: u\nforged: x"), "{l:?}");
    assert!(!l.iter().any(|x| x.starts_with("forged:")));
}

#[test]
#[ignore = "timing: the 2 s .zygo.toml git bound (zygo-config repo_file)"]
fn doctor_report_repo_policy_line() {
    let _g = forks();
    let d = TempDir::new().unwrap();
    let p = paths(&d.path().join("home"));
    assert_eq!(with_server(&p, None).last().unwrap(), "repo policy: defaults");
    let root = d.path().join("repo");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    write(&root, ".zygo.toml", "version = 1\n");
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "init"]);
    let m = load(&LoadContext { paths: p.clone(), repo: Some(root.clone()), team: None }).unwrap();
    let l = doctor_report(
        &Env {
            paths: &p,
            repo: Some(&root),
            search_path: None,
            claude_config_dir: None,
            secrets: &MemStore::new(),
            env: &no_env,
            probe: &never,
            server: None,
            tmux: Err(MuxError::TimedOut),
            tty: false,
        },
        &m,
    );
    let last = l.last().unwrap();
    assert_eq!(*last, Policy::resolve(&m, &root).describe());
    assert!(last.starts_with(&format!("repo policy: {}@main (", root.display())), "{last}");
}

#[cfg(unix)]
#[test]
#[ignore = "timing: the 2 s .zygo.toml git bound (zygo-config repo_file)"]
fn doctor_report_policy_line_is_escaped() {
    let d = TempDir::new().unwrap();
    let _g = forks();
    let p = paths(&d.path().join("home"));
    let root = d.path().join("re\npo\u{202e}x");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    write(&root, ".zygo.toml", "version = 1\n");
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "init"]);
    let m = load(&LoadContext { paths: p.clone(), repo: Some(root.clone()), team: None }).unwrap();
    let l = doctor_report(
        &Env {
            paths: &p,
            repo: Some(&root),
            search_path: None,
            claude_config_dir: None,
            secrets: &MemStore::new(),
            env: &no_env,
            probe: &never,
            server: None,
            tmux: Err(MuxError::TimedOut),
            tty: false,
        },
        &m,
    );
    assert!(!l.iter().any(|x| x.contains('\n') || x.contains('\u{202e}')), "{l:?}");
    let last = l.last().unwrap();
    assert!(last.starts_with("repo policy: ") && last.contains(r"re\npo\u{202e}x@main ("), "{last}");
}

fn icon_lines(p: &Paths, vars: &[(&str, &str)]) -> Vec<String> {
    let m = load(&LoadContext { paths: p.clone(), repo: None, team: None }).unwrap();
    let env = |n: &str| vars.iter().find(|(k, _)| *k == n).map(|(_, v)| OsString::from(v));
    let l = doctor_report(
        &Env {
            paths: p,
            repo: None,
            search_path: None,
            claude_config_dir: None,
            secrets: &MemStore::new(),
            env: &env,
            probe: &never,
            server: None,
            tmux: Err(MuxError::TimedOut),
            tty: false,
        },
        &m,
    );
    l.into_iter().filter(|x| x.starts_with("icons: ")).collect()
}

/// The Nerd glyphs of H§6.5, in its order: stripe, logo, reflection, tmux, mail, branch, GitHub issue, work graph,
/// bead, worktree, ahead, behind, model, profile, ctx, bar filled, bar empty, notional, cache, trimmed, run
/// time, truncation.
const NERD_GLYPHS: [&str; 22] = [
    "\u{258c}",
    "\u{1d607}\u{1d606}\u{1d5f4}\u{1d5fc}",
    "z\u{28e}\u{183}o",
    "\u{ebc8}",
    "\u{2709}",
    "\u{e0a0}",
    "\u{f408}",
    "\u{25c6}",
    "\u{f41b}",
    "\u{f0645}",
    "\u{2191}",
    "\u{2193}",
    "\u{f4bc}",
    "\u{f0626}",
    "\u{f035b}",
    "\u{25b0}",
    "\u{25b1}",
    "\u{2248}",
    "\u{f01bc}",
    "\u{2702}",
    "\u{f0150}",
    "\u{2026}",
];

/// H§14 #32, AU2: one line holds the Nerd glyphs of H§6.5 and names the active set.
#[test]
fn h14_32_doctor_icon_line_holds_the_nerd_glyphs_and_names_the_set() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let test = NERD_GLYPHS.join(" ");
    let nerd = format!("icons: nerd set (ZYGO_NERD_FONT=0 selects the plain set); test: {test}");
    let plain = format!("icons: plain set (ZYGO_NERD_FONT=1 selects the nerd set); test: {test}");
    // The set is the one the status line uses (AU2). `xterm` selects no set by itself on any platform. On a Windows
    // build `WT_SESSION` and `TERM_PROGRAM` select no set either (the PH8 and PH10 fallback), so there the
    // automatic set is plain; elsewhere it is nerd.
    let auto = if cfg!(windows) { &plain } else { &nerd };
    let cases: [(&[(&str, &str)], &String); 8] = [
        (&[("ZYGO_NERD_FONT", "1")], &nerd),
        (&[("ZYGO_NERD_FONT", "1"), ("TERM", "dumb")], &nerd),
        (&[("ZYGO_NERD_FONT", "0")], &plain),
        (&[("ZYGO_NERD_FONT", "0"), ("TERM", "xterm"), ("WT_SESSION", "1")], &plain),
        (&[("TERM", "linux")], &plain),
        (&[("TERM", "dumb"), ("ZYGO_NERD_FONT", "yes")], &plain),
        (&[("TERM", "xterm"), ("TERM_PROGRAM", "x"), ("NO_COLOR", "1")], auto),
        (&[("TERM", "xterm"), ("WT_SESSION", "1")], auto),
    ];
    for (vars, want) in cases {
        assert_eq!(icon_lines(&p, vars), std::slice::from_ref(want), "{vars:?}");
    }
    for g in NERD_GLYPHS {
        assert!(nerd.contains(g) && plain.contains(g), "{g:?}");
    }
    // One line, with no escape byte.
    assert!(!nerd.contains('\n') && !nerd.contains('\x1b'));
}

#[test]
fn h14_32_doctor_cli_prints_the_icon_line() {
    let d = TempDir::new().unwrap();
    let _g = forks();
    for (value, set) in [("1", "icons: nerd set "), ("0", "icons: plain set ")] {
        let o = doctor_cmd(d.path(), &cfg(&[])).env("ZYGO_NERD_FONT", value).output().unwrap();
        let out = String::from_utf8(o.stdout).unwrap();
        assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
        let icons: Vec<&str> = out.lines().filter(|l| l.starts_with("icons: ")).collect();
        assert_eq!(icons.len(), 1, "{out}");
        assert!(icons[0].starts_with(set) && icons[0].ends_with(&format!("test: {}", NERD_GLYPHS.join(" "))), "{out}");
    }
}

/// W§12, AU7: the tmux line after the act-lite line.
#[test]
fn doctor_tmux_line() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    std::fs::write(&p.config_file, "").unwrap();
    let m = load(&LoadContext { paths: p.clone(), repo: None, team: None }).unwrap();
    let never = |_: &str| Probe::NotFound;
    let line = |tmux: Result<(u32, u32), MuxError>| -> Vec<String> {
        let l = doctor_report(
            &Env {
                paths: &p,
                repo: None,
                search_path: None,
                claude_config_dir: None,
                secrets: &MemStore::new(),
                env: &no_env,
                probe: &never,
                server: None,
                tmux,
                tty: false,
            },
            &m,
        );
        l.into_iter().filter(|x| x.starts_with("tmux: ")).collect()
    };
    assert_eq!(line(Ok((3, 7))), ["tmux: 3.7 (minimum 3.2)"]);
    assert_eq!(line(Ok((3, 2))), ["tmux: 3.2 (minimum 3.2)"]);
    assert_eq!(line(Ok((3, 1))), ["tmux: 3.1 (minimum 3.2; below minimum)"]);
    assert_eq!(line(Ok((2, 9))), ["tmux: 2.9 (minimum 3.2; below minimum)"]);
    // M1 review round 1 (N2): `not found` only for a spawn error of kind `NotFound`; any other spawn error is named
    let spawn = |e: std::io::Error| line(Err(MuxError::Spawn { message: e.to_string() }));
    assert_eq!(spawn(std::io::Error::from(std::io::ErrorKind::NotFound)), ["tmux: not found"]);
    assert_eq!(spawn(std::io::Error::from_raw_os_error(2)), ["tmux: not found"]); // ENOENT; ERROR_FILE_NOT_FOUND on Windows
    let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    assert_eq!(spawn(denied), [format!("tmux: cannot run: {}", std::io::Error::from(std::io::ErrorKind::PermissionDenied))]);
    #[cfg(unix)]
    assert_eq!(spawn(std::io::Error::from_raw_os_error(13)), ["tmux: cannot run: Permission denied (os error 13)"]);
    assert_eq!(line(Err(MuxError::Spawn { message: "No such file or directory".into() })), ["tmux: cannot run: No such file or directory"]);
    assert_eq!(line(Err(MuxError::Spawn { message: "no pipes\u{1b}[2K\nforged".into() })), ["tmux: cannot run: no pipes\\u{1b}[2K\\nforged"]);
    assert_eq!(line(Err(MuxError::TimedOut)), ["tmux: unknown (minimum 3.2)"]);
    assert_eq!(line(Err(MuxError::Failed { message: "unknown tmux version: tmux master".into() })), ["tmux: unknown (minimum 3.2)"]);
}

#[test]
fn doctor_report_section_order() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    std::fs::write(&p.config_file, cfg(&[("acme", "key = \"keychain:acme\"")])).unwrap();
    let l = with_server(&p, Some("https://zygo.example.invalid"));
    let at = |pre: &str| l.iter().position(|x| x.starts_with(pre)).unwrap_or_else(|| panic!("{pre}: {l:?}"));
    let pos: Vec<usize> = [
        "agent claude-code",
        "agent opencode",
        "act-lite",
        "tmux: ",
        "secret store",
        "provider ",
        "server",
        "plugin store",
        "icons: ",
        "repo policy",
    ]
    .iter()
    .map(|x| at(x))
    .collect();
    assert!(pos.windows(2).all(|w| w[0] < w[1]), "{pos:?}");
    assert_eq!(*pos.last().unwrap(), l.len() - 1);
}

#[test]
fn doctor_cli_invalid_config_closed_stderr() {
    let _g = forks();
    let d = TempDir::new().unwrap();
    std::fs::write(d.path().join("config.toml"), "not = = toml").unwrap();
    let cmd = |stderr: Stdio| {
        Command::new(env!("CARGO_BIN_EXE_zygo"))
            .arg("doctor")
            .env("HOME", d.path())
            .env("LOCALAPPDATA", d.path())
            .env("APPDATA", d.path())
            .env("ZYGO_CONFIG", d.path().join("config.toml"))
            .env_remove("ZYGO_SESSION_DIR")
            .env_remove("ZYGO_AGENT")
            .current_dir(d.path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .output()
            .unwrap()
    };
    let (r, w) = std::io::pipe().unwrap();
    drop(r);
    let o = cmd(w.into());
    assert_eq!(o.status.code(), Some(11));
    let o = cmd(Stdio::piped());
    assert_eq!(o.status.code(), Some(11));
    assert!(String::from_utf8_lossy(&o.stderr).starts_with("zygo doctor: "), "{}", String::from_utf8_lossy(&o.stderr));
}

/// `zygo doctor` in a temporary home whose `config.toml` holds `config`, with an empty `PATH` directory (no probe finds
/// a program).
fn doctor_cli(d: &Path, config: &str) -> std::process::Output {
    doctor_cmd(d, config).output().unwrap()
}

/// The command of `doctor_cli`, not yet run.
fn doctor_cmd(d: &Path, config: &str) -> Command {
    std::fs::write(d.join("config.toml"), config).unwrap();
    let bin = d.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    cmd.arg("doctor")
        .env("HOME", d)
        .env("LOCALAPPDATA", d)
        .env("APPDATA", d)
        .env("ZYGO_CONFIG", d.join("config.toml"))
        .env("PATH", &bin)
        .env("CLAUDE_CONFIG_DIR", d.join("claude"))
        .env_remove("ZYGO_SESSION_DIR")
        .env_remove("ZYGO_AGENT")
        .current_dir(d)
        .stdin(Stdio::null());
    cmd
}

#[test]
fn doctor_cli_bad_key_ref_is_not_echoed() {
    let d = TempDir::new().unwrap();
    let _g = forks();
    let value = format!("sk-ant-{}", ulid::Ulid::generate());
    let o = doctor_cli(d.path(), &cfg(&[("acme", &format!("key = \"{value}\""))]));
    let (out, err) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert_eq!(o.status.code(), Some(11), "{err}");
    assert!(err.starts_with("zygo doctor: ") && err.contains("expected env:<NAME> or keychain:<name>"), "{err}");
    assert!(!out.contains(&value) && !err.contains(&value), "{out}{err}");
}

#[test]
fn doctor_cli_valid_config_exits_zero() {
    let d = TempDir::new().unwrap();
    let _g = forks();
    let o = doctor_cli(d.path(), &cfg(&[("acme", "key = \"env:ZYGO_N35_KEY\"")]));
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let l: Vec<String> = out.lines().map(str::to_string).collect();
    assert!(has(&l, "agent claude-code: not found") && has(&l, "act-lite: not found"), "{out}");
    assert!(has(&l, "tmux: not found"), "{out}");
    assert!(l.iter().any(|x| x.starts_with("provider acme: env:ZYGO_N35_KEY ")), "{out}");
    // No git on `PATH`: the lookup of `zygo up` exits 1 `git not found` (W§8.1 step 3, FX-25), which R§10 shows as the
    // unread line (WD-16 review F1); it comes after the policy line.
    let tail: Vec<&str> = l.iter().rev().take(2).rev().map(String::as_str).collect();
    assert_eq!(tail, ["repo policy: defaults", "workspace files: unread (git not found)"], "{out}");
}

/// D2 (plan review F7): `zygo doctor` looks for tmux only in the absolute entries of `PATH`. Kills: a `find_tmux` that
/// searches a relative `PATH` entry (the command's cwd is `d`, so `.` names the folder of the relative fake).
#[cfg(unix)]
#[test]
#[ignore = "timing: the tmux version bound on a fake tmux script in the zygo binary"]
fn doctor_tmux_is_found_only_in_absolute_path_entries() {
    use std::os::unix::fs::PermissionsExt;
    let d = TempDir::new().unwrap();
    let _g = forks();
    let used = d.path().join("relative-used");
    let write = |f: &Path, text: &str| {
        std::fs::write(f, text).unwrap();
        std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    write(&d.path().join("tmux"), &format!("#!/bin/sh\ntouch \"{}\"\necho \"tmux 9.9\"\n", used.display()));
    let abs = d.path().join("abs");
    std::fs::create_dir_all(&abs).unwrap();
    write(&abs.join("tmux"), "#!/bin/sh\necho \"tmux 3.7\"\n");
    let run = |path: OsString| -> Vec<String> {
        let o = doctor_cmd(d.path(), "").env("PATH", path).output().unwrap();
        String::from_utf8_lossy(&o.stdout).lines().map(str::to_string).collect()
    };
    let mut both = OsString::from(".:");
    both.push(&abs);
    let l = run(both);
    assert!(has(&l, "tmux: 3.7 (minimum 3.2)"), "{l:?}");
    assert!(!used.exists(), "the relative fake ran");
    let l = run(OsString::from("."));
    assert!(has(&l, "tmux: not found"), "{l:?}");
    assert!(!used.exists(), "the relative fake ran");
}

/// The `tmux` lines of `zygo doctor` with `PATH` = the one absolute folder `dir` (D2, D9).
#[cfg(unix)]
fn doctor_tmux_lines(d: &Path, dir: &Path) -> Vec<String> {
    let o = doctor_cmd(d, "").env("PATH", dir).output().unwrap();
    String::from_utf8_lossy(&o.stdout).lines().filter(|x| x.starts_with("tmux: ")).map(str::to_string).collect()
}

/// D2: a file named `tmux` that is not executable, in an absolute `PATH` entry, is not tmux. Kills: a `find_tmux` that
/// takes the first entry named `tmux` that exists, with no executable check (`dir.join("tmux").exists()`): the doctor
/// would then spawn it and print `tmux: cannot run: Permission denied (os error 13)`.
#[cfg(unix)]
#[test]
fn doctor_tmux_skips_a_file_that_is_not_executable() {
    use std::os::unix::fs::PermissionsExt;
    let d = TempDir::new().unwrap();
    let _g = forks();
    let dir = d.path().join("abs");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("tmux"), "#!/bin/sh\necho \"tmux 3.7\"\n").unwrap();
    std::fs::set_permissions(dir.join("tmux"), std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(doctor_tmux_lines(d.path(), &dir), ["tmux: not found"]);
}

/// D2: a directory named `tmux`, in an absolute `PATH` entry, is not tmux. Kills: a `find_tmux` that takes the first
/// entry named `tmux` that exists (`dir.join("tmux").exists()`), or one that checks only the execute bits of the mode
/// (a directory has them): the doctor would then spawn the directory and print `tmux: cannot run: Permission denied
/// (os error 13)`.
#[cfg(unix)]
#[test]
fn doctor_tmux_skips_a_directory() {
    let d = TempDir::new().unwrap();
    let _g = forks();
    let dir = d.path().join("abs");
    std::fs::create_dir_all(dir.join("tmux")).unwrap();
    assert_eq!(doctor_tmux_lines(d.path(), &dir), ["tmux: not found"]);
}

#[test]
fn doctor_cli_toml_syntax_error_is_not_echoed() {
    let d = TempDir::new().unwrap();
    let _g = forks();
    let value = format!("sk-ant-{}", ulid::Ulid::generate());
    let o = doctor_cli(d.path(), &format!("[user]\nkey = {value}\n"));
    let (out, err) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert_eq!(o.status.code(), Some(11), "{err}");
    assert!(err.starts_with("zygo doctor: ") && err.contains("TOML parse error at line 2, column "), "{err}");
    assert!(!out.contains(&value) && !err.contains(&value), "{out}{err}");
}

#[test]
fn doctor_cli_type_error_is_not_echoed() {
    let d = TempDir::new().unwrap();
    let _g = forks();
    let value = format!("sk-ant-{}", ulid::Ulid::generate());
    let o = doctor_cli(d.path(), &cfg(&[]).replace("context_window = 200000", &format!("context_window = \"{value}\"")));
    let (out, err) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert_eq!(o.status.code(), Some(11), "{err}");
    assert!(err.starts_with("zygo doctor: ") && err.contains("model[0].facts.context_window at line 6: expected u64, found a string"), "{err}");
    assert!(!out.contains(&value) && !err.contains(&value), "{out}{err}");
}

#[test]
fn doctor_and_status_never_print_a_marketplace_source() {
    let d = TempDir::new().unwrap();
    let _g = forks();
    let tk = format!("tk{}", ulid::Ulid::generate());
    let config = cfg(&[]) + &format!("[[marketplace]]\nname = \"a\"\nsource = \"git+https://bob:{tk}@h.example/o/r.git\"\nref = \"v1.0.0\"\n");
    let o = doctor_cli(d.path(), &config);
    let (out, err) = (String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned());
    assert!(!out.contains(&tk) && !err.contains(&tk), "doctor: {out}{err}");
    let o = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .arg("status")
        .env("HOME", d.path())
        .env("LOCALAPPDATA", d.path())
        .env("APPDATA", d.path())
        .env("ZYGO_CONFIG", d.path().join("config.toml"))
        .env("PATH", d.path().join("bin"))
        .env("CLAUDE_CONFIG_DIR", d.path().join("claude"))
        .env_remove("ZYGO_SESSION_DIR")
        .env_remove("ZYGO_AGENT")
        .current_dir(d.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let (out, err) = (String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned());
    assert!(!out.contains(&tk) && !err.contains(&tk), "status: {out}{err}");
}

/// The `report` lines with `config.toml` = `config`, the variables `vars`, and output to a terminal or not (`tty`).
fn preview_report(p: &Paths, config: &str, vars: &[(&str, &str)], tty: bool) -> Vec<String> {
    std::fs::write(&p.config_file, config).unwrap();
    let m = load(&LoadContext { paths: p.clone(), repo: None, team: None }).unwrap();
    let env = |n: &str| vars.iter().find(|(k, _)| *k == n).map(|(_, v)| OsString::from(v));
    doctor_report(
        &Env {
            paths: p,
            repo: None,
            search_path: None,
            claude_config_dir: None,
            secrets: &MemStore::new(),
            env: &env,
            probe: &never,
            server: None,
            tmux: Err(MuxError::TimedOut),
            tty,
        },
        &m,
    )
}

/// The `preview: ` lines of `settings` under `vars`; with no terminal (`tty` false) the color mode is off (SL§6.5).
fn want_preview(settings: &Settings, vars: &[(&str, &str)], tty: bool) -> Vec<String> {
    let env = |n: &str| vars.iter().find(|(k, _)| *k == n).map(|(_, v)| OsString::from(v));
    let mut r = RenderEnv::from_env(&env, settings);
    if !tty {
        r.color = ColorMode::Off;
    }
    preview_lines(&r, settings).into_iter().filter(|l| !l.is_empty()).map(|l| format!("preview: {l}")).collect()
}

/// The lines of `l` that start with `preview: `.
fn previews(l: &[String]) -> Vec<&str> {
    l.iter().filter(|x| x.starts_with("preview: ")).map(String::as_str).collect()
}

/// A user config with a custom layout and one changed color (SL§13 item 19).
const CUSTOM: &str = "[statusline]\nline1 = [[\"model\"], [\"ctx\"]]\n[statusline.colors]\nmodel = \"208\"\n";
/// A terminal with 256 colors (H AU23).
const RICH: [(&str, &str); 1] = [("TERM", "xterm-256color")];

#[test] // SL§6.5, SL§13 item 19: two `preview: ` lines directly after the icon line, with the custom layout and color
fn preview_doctor_prints_two_lines_after_the_icon_line() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let l = preview_report(&p, CUSTOM, &RICH, true);
    let at = l.iter().position(|x| x.starts_with("icons: ")).unwrap();
    let s = load(&LoadContext { paths: p.clone(), repo: None, team: None }).unwrap().config.statusline.settings().0;
    assert_eq!(l[at + 1..at + 3], want_preview(&s, &RICH, true)[..], "{l:?}");
    assert!(l[at + 1].contains("38;5;208"), "{l:?}");
    assert!(l[at + 3].starts_with("repo policy: "), "{l:?}");
}

#[test] // SL§6.5, SL§13 item 19: no escape character when the output is not a terminal, and with `NO_COLOR`
fn preview_doctor_lines_hold_no_escape_off_a_terminal_and_with_no_color() {
    let _g = forks();
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let no_color = [("TERM", "xterm-256color"), ("NO_COLOR", "1")];
    for (vars, tty, escape) in [(&RICH[..], true, true), (&RICH[..], false, false), (&no_color[..], true, false)] {
        let l = preview_report(&p, CUSTOM, vars, tty);
        let pv = previews(&l);
        assert_eq!(pv.len(), 2, "{l:?}");
        assert!(pv.iter().all(|x| x.contains('\u{1b}') == escape), "{vars:?} {tty}: {l:?}");
    }
    let o = doctor_cmd(d.path(), CUSTOM).env("TERM", "xterm-256color").env_remove("NO_COLOR").output().unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(out.lines().filter(|x| x.starts_with("preview: ")).count(), 2, "{out}");
    assert!(!out.contains('\u{1b}'), "{out}");
}

#[test] // SL§6.5, SL§13 item 19: in a session the preview follows `overrides.json` over `view.json`, whatever user config holds
fn preview_doctor_in_a_session_follows_the_view_and_the_overrides() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let sd = SessionDir::new(d.path().join("session"));
    sd.create().unwrap();
    SessionView { session: "S1".into(), statusline: Some(json!({ "line1": [["model"], ["ctx"]] })), ..Default::default() }.save(&sd).unwrap();
    std::fs::write(sd.overrides_json(), r#"{"statusline":{"colors":{"model":"208"}}}"#).unwrap();
    let vars = [("TERM", "xterm-256color"), ("ZYGO_SESSION_DIR", sd.root.to_str().unwrap())];
    let s = zygo_hooks::statusline::settings(&Overrides::load(&sd), SessionView::load(&sd).ok().as_ref());
    let want = want_preview(&s, &vars, true);
    assert!(want.len() == 2 && want[0].contains("38;5;208"), "{want:?}");
    for config in ["", "[statusline]\nline1 = [[\"tokens\"]]\nline2 = false\nicons = \"fancy\"\n"] {
        let l = preview_report(&p, config, &vars, true);
        assert_eq!(previews(&l), want, "{config}: {l:?}");
        assert_eq!(l.iter().any(|x| x.starts_with("statusline: icons ignored")), !config.is_empty(), "{l:?}");
    }
}

#[test] // SL§6.5: outside a session a fault of user config is one line before the preview, and the preview uses the default
fn preview_doctor_names_a_user_config_fault_and_uses_the_default() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let l = preview_report(&p, "[statusline]\nicons = \"fancy\"\n", &RICH, true);
    let at = l.iter().position(|x| x.starts_with("icons: ")).unwrap();
    assert_eq!(l[at + 1], "statusline: icons ignored: expected auto, nerd or plain", "{l:?}");
    assert_eq!(l[at + 2..at + 4], want_preview(&Settings::default(), &RICH, true)[..], "{l:?}");
}

#[test] // SL§6.5, SL-D15: `line2 = false` gives one `preview: ` line, line 1
fn preview_doctor_with_line2_false_prints_line_1_only() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let l = preview_report(&p, "[statusline]\nline2 = false\n", &RICH, true);
    let want = want_preview(&Settings { line2: Some(false), ..Settings::default() }, &RICH, true);
    assert_eq!(want.len(), 1, "{want:?}");
    assert_eq!(previews(&l), want, "{l:?}");
}

/// PH-18: a segment plugin whose segment gives its own name as text (a bump allocator; return area at 1024).
const SEGMENT_WAT: &str = r#"(module
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
    (local $p i32)
    global.get $heap
    local.get 2
    i32.add
    i32.const 1
    i32.sub
    i32.const 0
    local.get 2
    i32.sub
    i32.and
    local.set $p
    local.get $p
    local.get 3
    i32.add
    global.set $heap
    local.get $p)
  (func (export "zygo:host/segment@1.0.0#render") (param i32 i32 i32 i32 i32) (result i32)
    (i32.store8 (i32.const 1024) (i32.const 1))
    (i32.store (i32.const 1028) (local.get 0))
    (i32.store (i32.const 1032) (local.get 1))
    (i32.store (i32.const 1036) (i32.const 1))
    (i32.const 1024)))"#;

#[test] // PH-18, PH§6.3 row "HUD segment": the preview of a session renders the segments of the session's plugins
fn preview_doctor_in_a_session_renders_the_segments_of_its_plugins() {
    use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let sd = SessionDir::new(d.path().join("session"));
    sd.create().unwrap();
    let store = d.path().join("store/pv");
    std::fs::create_dir_all(store.join("zygo")).unwrap();
    std::fs::write(
        store.join("zygo/plugin.toml"),
        "name = \"pv\"\nversion = \"1.0.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n\n[contributes]\nsegments = [\"pvseg\"]\n",
    )
    .unwrap();
    std::fs::write(store.join("zygo/plugin.wasm"), zygo_plugin_host::testing::component(SEGMENT_WAT)).unwrap();
    let plugin = ActivePlugin {
        name: "pv".into(),
        marketplace: "mk".into(),
        version: "1.0.0".into(),
        digest: "digest-pv-ph18".into(),
        interface: 1,
        toggle: None,
        store_dir: store,
        config: String::new(),
    };
    ActiveSet { set_id: "s".into(), plugins: vec![plugin], toggles: vec![] }.save(&sd).unwrap();
    let vars = [("TERM", "xterm-256color"), ("COLUMNS", "400"), ("ZYGO_SESSION_DIR", sd.root.to_str().unwrap())];
    let l = preview_report(&p, "", &vars, false);
    let pv = previews(&l);
    assert!(pv.first().is_some_and(|one| one.contains("pvseg")), "the preview has no segment of the session's plugin: {l:?}");
}

#[test] // SL§6.5, H-C6: a fault key of user config with a control character is escaped in the doctor fault line
fn preview_doctor_fault_line_escapes_a_control_key() {
    let _g = forks();
    let d = TempDir::new().unwrap();
    let o = doctor_cmd(d.path(), "[statusline.colors]\n\"a\\u001bb\" = \"red\"\n").output().unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let faults: Vec<&str> = out.lines().filter(|x| x.starts_with("statusline: ")).collect();
    assert_eq!(faults, [r"statusline: colors.a\u{1b}b ignored: unknown slot"], "{out}");
    assert!(!out.contains('\u{1b}'), "{out}");
}

// ---- PS-3: the `zygo doctor` output style lines and the `plugins list` mark (PS§6.8; items 21, 25, 26, 28-31, 33) ----
// Library calls (plan R14); the store is staged with no git, as in `zygo-launch` `tests/output_style.rs` (plan R12).

const ST_MK: &str = "[[marketplace]]\nname = \"mk\"\nsource = \"/x/mk\"\nref = \"v1\"\n";
const ST_ACT: &str = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"act-lite\"]\n";
const ST_ENABLE: &str = "[plugins]\nenable = [\"mk:acme\"]\n";

/// The plugin `<mk>:<name>` with a skill and `styles`, staged into the store of `p` and recorded in its manifest with
/// the source `/x/<mk>`.
fn st_put(p: &Paths, mk: &str, name: &str, styles: &[(&str, &str)]) -> zygo_plugins::store::StoredEntry {
    use zygo_plugins::store;
    let t = TempDir::new().unwrap();
    let mut files: Vec<(&str, String)> = vec![
        (".claude-plugin/plugin.json", format!(r#"{{"name":"{name}","version":"1.0.0"}}"#)),
        ("skills/hello/SKILL.md", "---\nname: hello\ndescription: d\n---\nbody\n".to_string()),
    ];
    files.extend(styles.iter().map(|(r, b)| (*r, b.to_string())));
    for (rel, text) in &files {
        write(t.path(), rel, text);
    }
    let copied: Vec<String> = files.iter().map(|(r, _)| r.to_string()).collect();
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let staged = store::stage(&p.plugin_store, mk, t.path(), &copied, &Default::default(), deadline).unwrap();
    store::swap_in(&p.plugin_store, &staged).unwrap();
    let mut m = store::read_manifest(&p.plugin_store).unwrap().unwrap_or_default();
    m.marketplaces.insert(mk.into(), store::PinEntry { source: format!("/x/{mk}"), ..Default::default() });
    m.plugins.retain(|x| !(x.marketplace == mk && x.plugin == name));
    m.plugins.push(staged.entry.clone());
    store::write_manifest(&p.plugin_store, &m).unwrap();
    staged.entry
}

fn st_approve(p: &Paths, e: &zygo_plugins::store::StoredEntry) {
    zygo_plugins::approve::approve_in(&p.approvals_file, &e.marketplace, &e.plugin, e.digest.as_deref().unwrap()).unwrap();
}

/// The user config `user` over the built-in layer with the marketplace blocks `builtin_mk` (or none).
fn st_merged(p: &Paths, user: &str, builtin_mk: &str) -> zygo_config::Merged {
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, user).unwrap();
    let mut b = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    b.remove("marketplace");
    if !builtin_mk.is_empty() {
        let t: toml::Table = builtin_mk.parse().unwrap();
        b.insert("marketplace".into(), t["marketplace"].clone());
    }
    zygo_config::load_with_builtin(&LoadContext { paths: p.clone(), repo: None, team: None }, b).unwrap()
}

/// The `output style` lines of `zygo doctor`.
fn st_lines(p: &Paths, user: &str, builtin_mk: &str) -> Vec<String> {
    let m = st_merged(p, user, builtin_mk);
    let env = Env {
        paths: p,
        repo: None,
        search_path: None,
        claude_config_dir: None,
        secrets: &MemStore::new(),
        env: &no_env,
        probe: &never,
        server: None,
        tmux: Err(MuxError::TimedOut),
        tty: false,
    };
    doctor_report(&env, &m).into_iter().filter(|l| l.starts_with("output style")).collect()
}

fn st_list(p: &Paths, user: &str, builtin_mk: &str) -> Vec<String> {
    zygo_plugins::select::list(&st_merged(p, user, builtin_mk), None, p, None)
}

#[test]
fn output_style_doctor_lines() {
    let d = TempDir::new().unwrap();
    let key = |v: &str| format!("{ST_MK}{ST_ENABLE}output_style = \"{v}\"\n");
    // Approved, not selected, not stored, not approved.
    let p = paths(&d.path().join("a"));
    let e = st_put(&p, "mk", "acme", &[("output-styles/a.md", "A.\n"), ("output-styles/f.md", "---\nforce-for-plugin: true\n---\nF.\n")]);
    st_approve(&p, &e);
    assert_eq!(st_lines(&p, &key("mk:acme:a"), ""), ["output style mk:acme:a: ok"]);
    assert_eq!(
        st_lines(&p, &format!("{ST_MK}[plugins]\noutput_style = \"mk:acme:a\"\n"), ""),
        ["output style mk:acme:a: plugin mk:acme is not selected"]
    );
    assert_eq!(st_lines(&p, &key("mk:acme:z"), ""), ["output style mk:acme:z: plugin mk:acme has no such style"]);
    assert_eq!(st_lines(&p, &key("mk:acme:f"), ""), ["output style mk:acme:f: the style sets force-for-plugin"]);
    assert_eq!(st_lines(&p, &key("bad"), ""), ["output style: plugins.output_style is not a style name"]);
    assert_eq!(
        st_lines(&p, &format!("{}[profile.r]\noutput_style = \"mk:acme:a\"\n", key("mk:acme:a")), ""),
        ["output style mk:acme:a: ok", "output style mk:acme:a: ok"]
    );
    assert!(st_lines(&p, &key("none"), "").is_empty());
    let p = paths(&d.path().join("b"));
    assert_eq!(st_lines(&p, &key("mk:acme"), ""), ["output style mk:acme: plugin mk:acme is not in the store; run zygo plugins sync"]);
    st_put(&p, "mk", "acme", &[("output-styles/a.md", "A.\n")]);
    assert_eq!(st_lines(&p, &key("mk:acme"), ""), ["output style mk:acme: plugin mk:acme needs approval; run zygo plugins approve mk:acme"]);
}

#[test]
fn output_style_short_form_doctor_and_list() {
    let d = TempDir::new().unwrap();
    let user = format!("{ST_MK}{ST_ENABLE}output_style = \"mk:acme\"\n");
    let p = paths(&d.path().join("one"));
    let e = st_put(&p, "mk", "acme", &[("output-styles/a.md", "A.\n")]);
    st_approve(&p, &e);
    assert_eq!(st_lines(&p, &user, ""), ["output style mk:acme: ok"]);
    let rows = st_list(&p, &user, "");
    assert!(rows.iter().any(|r| r.starts_with("mk:acme ") && r.contains(" · styles: a (selected) · ")), "{rows:?}");
    let p = paths(&d.path().join("two"));
    let e = st_put(&p, "mk", "acme", &[("output-styles/a.md", "A.\n"), ("output-styles/b.md", "B.\n")]);
    st_approve(&p, &e);
    assert_eq!(st_lines(&p, &user, ""), ["output style mk:acme: plugin mk:acme has 2 styles (a, b); write mk:acme:<style>"]);
    let rows = st_list(&p, &user, "");
    assert_eq!(
        rows.last().map(String::as_str),
        Some("  output style mk:acme: not applied, plugin mk:acme has 2 styles (a, b); write mk:acme:<style>")
    );
}

const SD_LABEL: &str = "output style zygo:structured-dialog (default)";

#[test]
fn default_style_doctor_ok_needs_approval_and_disabled() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let mut e = st_put(&p, "zygo", "structured-dialog", &[("output-styles/structured-dialog.md", "Be structured.\n")]);
    // It is external, as the real one is: a plugin in the marketplace tree needs no approval (PS§6.11, note 2026-12-27).
    let mut m = zygo_plugins::store::read_manifest(&p.plugin_store).unwrap().unwrap();
    let repo = "act101-ai/structured-dialog".into();
    e.origin = Some(zygo_plugins::store::Origin { repo, path: None, git_ref: None, sha: None, commit: "a".repeat(40) });
    m.plugins[0] = e.clone();
    zygo_plugins::store::write_manifest(&p.plugin_store, &m).unwrap();
    assert_eq!(
        st_lines(&p, "", ST_ACT),
        [format!("{SD_LABEL}: plugin zygo:structured-dialog needs approval; run zygo plugins approve zygo:structured-dialog")]
    );
    st_approve(&p, &e);
    assert_eq!(st_lines(&p, "", ST_ACT), [format!("{SD_LABEL}: ok")]);
    let rows = st_list(&p, "", ST_ACT);
    assert!(
        rows.iter().any(|r| r.starts_with("zygo:structured-dialog ") && r.contains("(default)") && r.contains("structured-dialog (selected)")),
        "{rows:?}"
    );
    assert!(st_lines(&p, "[plugins]\ndisable = [\"zygo:structured-dialog\"]\n", ST_ACT).is_empty());
    assert!(st_lines(&p, "[plugins]\noutput_style = \"none\"\n", ST_ACT).is_empty());
}

#[test]
fn default_style_doctor_reasons_of_a_bad_plugin() {
    let d = TempDir::new().unwrap();
    let p = paths(&d.path().join("two"));
    let e = st_put(&p, "zygo", "structured-dialog", &[("output-styles/a.md", "A.\n"), ("output-styles/b.md", "B.\n")]);
    st_approve(&p, &e);
    assert_eq!(
        st_lines(&p, "", ST_ACT),
        [format!("{SD_LABEL}: plugin zygo:structured-dialog has 2 styles (a, b); write zygo:structured-dialog:<style>")]
    );
    let p = paths(&d.path().join("forced"));
    let e = st_put(&p, "zygo", "structured-dialog", &[("output-styles/f.md", "---\nforce-for-plugin: true\n---\nF.\n")]);
    st_approve(&p, &e);
    assert_eq!(st_lines(&p, "", ST_ACT), [format!("{SD_LABEL}: the style sets force-for-plugin")]);
}

#[test] // Q§5.7, QH-7: the layout holds `spend` and the sample shows the quota block, so the report lists `spend` as not shown
fn preview_doctor_lists_spend_as_not_shown_in_the_sample() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let l = preview_report(&p, "", &RICH, false);
    let last = l.iter().rposition(|x| x.starts_with("preview: ")).unwrap();
    assert_eq!(l[last + 1], "preview not shown: spend", "{l:?}");
    // A layout with no `spend` has nothing to list.
    let l = preview_report(&p, CUSTOM, &RICH, true);
    assert!(!l.iter().any(|x| x.starts_with("preview not shown")), "{l:?}");
}
