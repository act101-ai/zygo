//! PH-14: the metric seam of the plugin host (plugin host design PH§6.3 row "Metric", PH§6.5, PH§6.16; D14, D21).
//! `zygo usage --modules` calls the metric contributions of the plugins with the usage rows of its filter and prints
//! each plugin's counts after the module blocks. A session is a session folder whose `plugins.json` names store copies
//! of a test component (`zygo_plugin_host::testing::component`). No network, no process-environment change, no timing
//! assertion.

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo::cmd::usage;
use zygo::cmd::verbs::VerbCtx;
use zygo_core::paths::Paths;
use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_plugin_host::testing::component;
use zygo_usage::module_metrics::NO_METRIC_ROWS;
use zygo_usage::{Filter, Store, ToolCallRow, WorkUnitRow};

const SESSION: &str = "S1";

/// A plugin whose metrics answer by the first letter of the metric name: `r` gives one count `rows bytes`, the byte
/// length of the rows it got; `t` traps; any other gives the counts `alpha` 7 and `be<newline>ta` 3.
///
/// Memory: the list at 1024 (pointer, length), the counts at 3072 (16 bytes each: name pointer, name length, value),
/// the names at 2048, the heap of `cabi_realloc` from 16384.
const METRIC: &str = r#"
(module
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (data (i32.const 2048) "alpha")
  (data (i32.const 2056) "be\nta")
  (data (i32.const 2064) "rows bytes")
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
  (func (export "zygo:host/metric@1.0.0#metric")
    (param i32 i32 i32 i32) (result i32)
    (local $c i32)
    (local.set $c (i32.load8_u (local.get 0)))
    (if (i32.eq (local.get $c) (i32.const 116))
      (then unreachable))
    (i32.store (i32.const 1024) (i32.const 3072))
    (if (i32.eq (local.get $c) (i32.const 114))
      (then
        (i32.store (i32.const 3072) (i32.const 2064))
        (i32.store (i32.const 3076) (i32.const 10))
        (i64.store (i32.const 3080) (i64.extend_i32_u (local.get 3)))
        (i32.store (i32.const 1028) (i32.const 1))
        (return (i32.const 1024))))
    (i32.store (i32.const 3072) (i32.const 2048))
    (i32.store (i32.const 3076) (i32.const 5))
    (i64.store (i32.const 3080) (i64.const 7))
    (i32.store (i32.const 3088) (i32.const 2056))
    (i32.store (i32.const 3092) (i32.const 5))
    (i64.store (i32.const 3096) (i64.const 3))
    (i32.store (i32.const 1028) (i32.const 2))
    (i32.const 1024))
)
"#;

struct Rig {
    t: TempDir,
    sd: SessionDir,
    paths: Paths,
}

fn rig() -> Rig {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    let paths = Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("cache/sessions"),
        marketplaces_dir: root.join("cache/marketplaces"),
        plugin_store: root.join("data/plugins"),
        approvals_file: root.join("data/approvals.toml"),
        usage_db: root.join("data/usage.db"),
    };
    let sd = SessionDir::new(paths.sessions_dir.join(SESSION));
    sd.create().unwrap();
    SessionView { session: SESSION.into(), agent: "claude-code".parse::<Agent>().unwrap(), main_role: "lead".into(), ..Default::default() }
        .save(&sd)
        .unwrap();
    Rig { t, sd, paths }
}

/// A store copy of the plugin `name` with the metric contributions `metrics`, as an active plugin.
fn plugin(rig: &Rig, name: &str, metrics: &[&str], toggle: Option<&str>) -> ActivePlugin {
    let store_dir = rig.t.path().join("store").join(name).join("0.1.0");
    let zygo = store_dir.join("zygo");
    std::fs::create_dir_all(&zygo).unwrap();
    let metrics: Vec<String> = metrics.iter().map(|m| format!("\"{m}\"")).collect();
    let toggle_line = toggle.map(|t| format!("toggle = \"{t}\"\n")).unwrap_or_default();
    let manifest = format!(
        "name = \"{name}\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n{toggle_line}\n[contributes]\nmetrics = [{}]\n",
        metrics.join(", ")
    );
    std::fs::write(zygo.join("plugin.toml"), manifest).unwrap();
    std::fs::write(zygo.join("plugin.wasm"), component(METRIC)).unwrap();
    ActivePlugin {
        name: name.into(),
        marketplace: "act101".into(),
        version: "0.1.0".into(),
        digest: format!("digest{name}"),
        interface: 1,
        toggle: toggle.map(String::from),
        store_dir,
        config: String::new(),
    }
}

fn save_set(rig: &Rig, plugins: Vec<ActivePlugin>, toggles: &[&str]) {
    ActiveSet { set_id: "set".into(), plugins, toggles: toggles.iter().map(|t| t.to_string()).collect() }.save(&rig.sd).unwrap();
}

/// The usage store with its tables (the launcher's full open).
fn open_store(rig: &Rig) -> Store {
    std::fs::create_dir_all(rig.paths.usage_db.parent().unwrap()).unwrap();
    Store::open(&rig.paths.usage_db).unwrap()
}

fn unit(s: &str, u: &str, at: i64) -> WorkUnitRow {
    WorkUnitRow {
        unit: u.into(),
        round: 1,
        session: s.into(),
        agent_id: "agent".into(),
        agent_type: Some("zygo-code".into()),
        began_at: at,
        ended_at: Some(at + 9),
        tool_calls: 4,
        failed_calls: 1,
        check_ran: true,
        check_passed: false,
        guard_events: [("scope".to_string(), [("notify".to_string(), 2u32)].into_iter().collect())].into_iter().collect(),
        levels: Default::default(),
        verdict: Some("keep".into()),
    }
}

fn call(ts: i64, s: &str, module: &str, tool: &str) -> ToolCallRow {
    ToolCallRow { ts, session: s.into(), module: module.into(), tool: tool.into(), ok: true, latency_ms: 12 }
}

/// Rows of the sessions S1 and S2, and one call of a name the registry does not hold (the `other:` block).
fn seed(rig: &Rig) {
    let s = open_store(rig);
    s.insert_work_unit(&unit("S1", "ENG-1", 100)).unwrap();
    s.insert_work_unit(&unit("S2", "ENG-2", 200)).unwrap();
    s.insert_tool_call(&call(110, "S1", "results", "result_view")).unwrap();
    s.insert_tool_call(&call(120, "S1", "nope", "nope_tool")).unwrap();
    s.insert_tool_call(&call(210, "S2", "results", "result_view")).unwrap();
}

fn modules(rig: &Rig, extra: &[&str]) -> String {
    let ctx = VerbCtx { slash: false, save: false, session_dir: Some(rig.sd.clone()), paths: rig.paths.clone() };
    let mut args = vec!["--modules".to_string()];
    args.extend(extra.iter().map(|a| a.to_string()));
    usage::run(&ctx, &args, None).unwrap()
}

fn session_log(rig: &Rig) -> Vec<String> {
    std::fs::read_to_string(rig.sd.log()).unwrap_or_default().lines().map(String::from).collect()
}

const COUNTS: &str = "\nact101:p:\n  alpha: 7\n  be\\nta: 3";

#[test] // PH§6.3 row "Metric", PH§6.16: a plugin's counts follow the module blocks, each text scrubbed; with no plugins.json the report is today's
fn plugin_counts_follow_the_module_blocks() {
    let rig = rig();
    let today = modules(&rig, &[]);
    assert!(today.starts_with("scope: all sessions\n"), "{today}");
    assert!(!rig.paths.cache_dir.join("plugins").exists(), "no plugins.json starts no engine");
    save_set(&rig, vec![plugin(&rig, "p", &["counts"], None)], &[]);
    assert_eq!(modules(&rig, &[]), format!("{today}{COUNTS}"));
    // Two metrics of one plugin give one block.
    save_set(&rig, vec![plugin(&rig, "p", &["counts", "more"], None)], &[]);
    assert_eq!(modules(&rig, &[]), format!("{today}{COUNTS}\n  alpha: 7\n  be\\nta: 3"));
}

#[test] // the plugin blocks come before the last block `other:` (HC§6.9)
fn plugin_blocks_come_before_the_other_block() {
    let rig = rig();
    seed(&rig);
    let today = modules(&rig, &[]);
    let (modules_part, other) = today.split_once("\nother:").expect("an other: block");
    save_set(&rig, vec![plugin(&rig, "p", &["counts"], None)], &[]);
    assert_eq!(modules(&rig, &[]), format!("{modules_part}{COUNTS}\nother:{other}"));
}

#[test] // PH§6.3 row "Metric": `metric(rows)` gets the usage rows of the report's filter
fn a_plugin_metric_gets_the_usage_rows_of_the_filter() {
    let rig = rig();
    seed(&rig);
    let rows = Store::open_read_only(&rig.paths.usage_db).unwrap().metric_rows(&Filter { session: Some("S1".into()), since: None }).unwrap();
    let v: Value = serde_json::from_str(&rows).unwrap();
    assert_eq!(
        v,
        json!({
            "tool_calls": [
                {"ts": 110, "session": "S1", "module": "results", "tool": "result_view", "ok": true, "latency_ms": 12},
                {"ts": 120, "session": "S1", "module": "nope", "tool": "nope_tool", "ok": true, "latency_ms": 12},
            ],
            "work_units": [{
                "session": "S1", "unit": "ENG-1", "round": 1, "began_at": 100, "ended_at": 109, "tool_calls": 4,
                "failed_calls": 1, "check_ran": true, "check_passed": false, "guard_events": {"scope": {"notify": 2}},
                "verdict": "keep",
            }],
        })
    );
    save_set(&rig, vec![plugin(&rig, "p", &["rows"], None)], &[]);
    let out = modules(&rig, &["--session", "S1"]);
    assert!(out.contains(&format!("\nact101:p:\n  rows bytes: {}\n", rows.len())), "{out}");
    let all = Store::open_read_only(&rig.paths.usage_db).unwrap().metric_rows(&Filter::default()).unwrap();
    assert_ne!(all.len(), rows.len());
    assert!(modules(&rig, &[]).contains(&format!("\n  rows bytes: {}\n", all.len())));
}

#[test] // HC§6.9: no usage store gives the rows of no table, and the report makes no store file
fn with_no_store_a_plugin_metric_gets_empty_rows() {
    let rig = rig();
    save_set(&rig, vec![plugin(&rig, "p", &["rows"], None)], &[]);
    let out = modules(&rig, &[]);
    assert!(out.ends_with(&format!("\nact101:p:\n  rows bytes: {}", NO_METRIC_ROWS.len())), "{out}");
    assert!(!rig.paths.usage_db.exists());
}

#[test] // PH§6.5: a metric that traps gives no count, one log line and one fault; the other metrics of the plugin still count
fn a_metric_that_faults_gives_no_count() {
    let rig = rig();
    open_store(&rig);
    let today = modules(&rig, &[]);
    save_set(&rig, vec![plugin(&rig, "p", &["trap", "counts"], None)], &[]);
    assert_eq!(modules(&rig, &[]), format!("{today}{COUNTS}"));
    assert_eq!(session_log(&rig), ["plugin act101:p: metric trap: trap; contribution absent"]);
    assert_eq!(open_store(&rig).plugin_fault_count(SESSION, "p").unwrap(), 1);
    // A plugin whose only metric faults gives no block.
    save_set(&rig, vec![plugin(&rig, "q", &["trap"], None)], &[]);
    assert_eq!(modules(&rig, &[]), today);
}

#[test] // D21: a metric of a plugin whose toggle is off is not called
fn a_metric_of_a_plugin_whose_toggle_is_off_is_not_called() {
    let rig = rig();
    let today = modules(&rig, &[]);
    save_set(&rig, vec![plugin(&rig, "p", &["counts"], Some("loop_detection"))], &[]);
    assert_eq!(modules(&rig, &[]), today);
    save_set(&rig, vec![plugin(&rig, "p", &["counts"], Some("loop_detection"))], &["loop_detection"]);
    assert_eq!(modules(&rig, &[]), format!("{today}{COUNTS}"));
}
