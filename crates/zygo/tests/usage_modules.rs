//! HC-13: `zygo usage --modules` (host contract design HC§6.9, HC§6.13 (1) and (3), HC-C7; feature modules design
//! FM-D17, FM§6.2, FM§6.8, FM§13 item 34; acceptance items 22, 23, 24, 26).
//!
//! No test measures elapsed time (item 26). The context values of the expected texts come from `context_tokens`,
//! which `usage_modules_context_tokens_counts_defs_and_sentences` pins by a second walk (plan R8).

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo::cmd::usage::{self, context_tokens, modules_text, modules_text_with, Args, PluginMetrics};
use zygo::cmd::verbs::VerbCtx;
use zygo::cmd::UsageError;
use zygo_core::module::{order, owner, Contribution, Module};
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_mcp::{serve_recorded, Clock, Tool, ToolCalls, ToolDef, ToolError};
use zygo_plugin_host::Count;
use zygo_usage::module_metrics::ModuleReport;
use zygo_usage::store::HOOK_DB_BOUND;
use zygo_usage::{ReadbackRow, RequestRow, Store, ToolCallRow, TrimRow, WorkUnitRow};
use zygo_work::report::parse_since;

mod common;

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
fn ctx(p: &Paths) -> VerbCtx {
    VerbCtx { slash: false, save: false, session_dir: None, paths: p.clone() }
}
fn v(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}
fn run(p: &Paths, a: &[&str], env: Option<&str>) -> anyhow::Result<String> {
    usage::run(&ctx(p), &v(a), env)
}
fn b() -> i64 {
    parse_since("2026-11-18").unwrap()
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
/// The rows of `seed` in `usage_doctor.rs`: S1 two requests, S2 one; trims of 4000 and 1500 kept bytes; two units.
fn seed(p: &Paths) {
    let b = b();
    let s = Store::open(&p.usage_db).unwrap();
    s.insert_request(&req("S1", b + 10, "code", "m-a", [100, 20, 300, 0], 0.01, &[], false)).unwrap();
    s.insert_request(&req("S1", b + 20, "code", "m-a", [50, 10, 150, 50], 0.005, &["context_signal"], true)).unwrap();
    s.insert_request(&req("S2", b + 30, "lead", "m-b", [200, 40, 0, 0], 0.02, &[], false)).unwrap();
    s.insert_trim(&trim("S1", b + 11, 5000, 1000)).unwrap();
    s.insert_trim(&trim("S2", b + 31, 2000, 500)).unwrap();
    s.insert_work_unit(&unit("S1", "ENG-1", b + 5, "claims", "notify", 2)).unwrap();
    s.insert_work_unit(&unit("S2", "ENG-2", b + 25, "scope", "enforce", 1)).unwrap();
}
fn tc(ts: i64, s: &str, module: &str, tool: &str, ok: bool, ms: i64) -> ToolCallRow {
    ToolCallRow { ts, session: s.into(), module: module.into(), tool: tool.into(), ok, latency_ms: ms }
}
/// The tool-call fixture of plan §2a (rows 1 to 9).
fn seed_calls(p: &Paths) {
    let b = b();
    let s = Store::open(&p.usage_db).unwrap();
    for r in [
        tc(b + 12, "S1", "base", "handoff", true, 8),
        tc(b + 12, "S1", "results", "result_view", true, 30),
        tc(b + 13, "S1", "results", "result_view", false, 50),
        tc(b + 14, "S2", "results", "result_view", true, 10),
        tc(b - 50, "S2", "compact_tool", "compact", true, 7),
        tc(b + 17, "S2", "compact_tool", "compact", false, -5),
        tc(b + 18, "S2", "compact_tool", "compact", true, 1_000_000_000_000),
        tc(b + 15, "S1", "ghost", "x", true, 1),
        tc(b + 16, "S2", "results", "ghost_tool", true, 1),
        tc(b - 60, "S1", "mail", "compact", true, 1),
    ] {
        s.insert_tool_call(&r).unwrap();
    }
}
/// The O§6.3 test row: input 4, cache_read 0.4, cache_write_5m 5, cache_write 8 USD per Mtok.
const PRICED: &str = "[model.route.price_usd_per_mtok]\ninput = 4.0\ncache_read = 0.4\ncache_write = 8.0\ncache_write_5m = 5.0";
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
fn module(id: &str) -> Module {
    Module::ALL.into_iter().find(|m| m.as_str() == id).unwrap_or_else(|| panic!("no module {id}"))
}
fn k(id: &str) -> u64 {
    context_tokens(module(id))
}

/// The varying values of the expected text of plan §2a.
struct Want<'a> {
    scope: &'a str,
    handoff: &'a str,
    rv: &'a str,
    cp: &'a str,
    kept: i64,
    spend: &'a str,
    units: u64,
    guards: u64,
    other: u64,
    /// The default set is installed, so the block of the plugin `zygo-work` holds `units` and `guard_events`.
    plugin: bool,
}

/// The expected text of `zygo usage --modules` (plan §2a template). The modules `work_units`, `workspace_tool`, `mail`,
/// `plan` and `compact_tool` moved into plugins of the default set (PH-16, PH-21, PH-23, PH-24): each keeps a block
/// with its call lines in the former module order and no context line, as a plugin tool has no context estimate
/// (D38). The metrics `units` and `guard_events` are metrics of the plugin `zygo-work` (PH-24, PH§6.3 row "Metric"):
/// they print in the block `work_units`, after its tool lines (D7); the plugin block of the first-party `zygo-work` is
/// not printed.
fn expected(w: &Want) -> String {
    let work = if w.plugin { format!("\n  work units: {}\n  guard events: {}", w.units, w.guards) } else { String::new() };
    let mut t = format!(
        "scope: {}\nbase:\n  handoff: {}\n  context in each request (estimate): {} tokens\nresults:\n  result_view: {}\n  result_search: 0 calls\n  result_tree: 0 calls\n  context in each request (estimate): {} tokens\n  tokens kept out of context (estimate): {}\n  estimated spend avoided: {}\nwork_units:\n  work_begin: 0 calls\n  work_verdict: 0 calls{}\nworkspace_tool:\n  workspace_down: 0 calls\nmail:\n  mail_send: 0 calls\n  mail_read: 0 calls\n  mail_list: 0 calls\nplan:\n  plan_status: 0 calls\ncompact_tool:\n  compact: {}",
        w.scope,
        w.handoff,
        k("base"),
        w.rv,
        k("results"),
        w.kept,
        w.spend,
        work,
        w.cp,
    );
    if w.other > 0 {
        t += &format!("\nother:\n  {} calls of names that this zygo does not know", w.other);
    }
    t
}

#[test]
fn usage_modules_text_on_a_stored_fixture() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    seed(&p);
    seed_calls(&p);
    // The plugin `zygo-work` gives the metrics `units` and `guard_events` (PH-24).
    zygo_plugins::testing::install_default_set(&p).unwrap_or_else(|e| panic!("the default set: {e:#}"));
    for id in ["base", "results"] {
        assert!(k(id) > 0, "{id}: the context line is present");
    }
    let rv = "3 calls, 1 failed, median 30 ms, max 50 ms";
    let all = expected(&Want {
        scope: "all sessions",
        handoff: "1 calls, 0 failed, median 8 ms, max 8 ms",
        rv,
        cp: "3 calls, 1 failed, median 7 ms, max 86400000 ms",
        kept: 1375,
        spend: "≈$0.0000",
        units: 2,
        guards: 3,
        other: 3,
        plugin: true,
    });
    let s1 = expected(&Want {
        scope: "session S1",
        handoff: "1 calls, 0 failed, median 8 ms, max 8 ms",
        rv: "2 calls, 1 failed, median 30 ms, max 50 ms",
        cp: "0 calls",
        kept: 1000,
        spend: "≈$0.0000",
        units: 1,
        guards: 2,
        other: 2,
        plugin: true,
    });
    let since = expected(&Want {
        scope: "since 2026-11-18",
        handoff: "1 calls, 0 failed, median 8 ms, max 8 ms",
        rv,
        cp: "2 calls, 1 failed, median 0 ms, max 86400000 ms",
        kept: 1375,
        spend: "≈$0.0000",
        units: 2,
        guards: 3,
        other: 2,
        plugin: true,
    });
    assert_eq!(run(&p, &["--modules"], None).unwrap(), all);
    assert_eq!(run(&p, &["--modules", "--session", "S1"], None).unwrap(), s1);
    assert_eq!(run(&p, &["--modules", "--session=S1"], None).unwrap(), s1);
    assert_eq!(run(&p, &["--modules"], Some("S1")).unwrap(), s1);
    assert_eq!(run(&p, &["--modules", "--since", "2026-11-18"], None).unwrap(), since);
    for out in [&all, &s1, &since] {
        for absent in ["statusline:", "workspace:", "lead_edit:", "no data", "ghost", "ghost_tool", "x:"] {
            assert!(!out.lines().any(|l| l.contains(absent)), "{absent}: {out}");
        }
    }
}

/// The `prefix` value of the first line of `out` that starts with `prefix`.
fn value<'a>(out: &'a str, prefix: &str) -> &'a str {
    out.lines().find_map(|l| l.strip_prefix(prefix)).unwrap_or_else(|| panic!("no `{prefix}` line: {out}"))
}

/// Item 23: the spend and kept values of `--modules` equal those of `zygo usage` for the same filter; gives the spend.
fn same_values(p: &Paths, filter: &[&str]) -> String {
    let plain = run(p, filter, None).unwrap();
    let mut a = vec!["--modules"];
    a.extend_from_slice(filter);
    let m = run(p, &a, None).unwrap();
    let kept = "tokens kept out of context (estimate): ";
    let spend = "estimated spend avoided: ";
    assert_eq!(value(&m, &format!("  {kept}")), value(&plain, kept), "{filter:?}");
    assert_eq!(value(&m, &format!("  {spend}")), value(&plain, spend), "{filter:?}");
    value(&m, &format!("  {spend}")).to_string()
}

#[test]
fn usage_modules_spend_forms_equal_usage() {
    // (a) priced: the rows of `savings_usage_prints_o66_block`.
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
    drop(s);
    assert_eq!(same_values(&p, &[]), "≈$0.1146");
    same_values(&p, &["--session", "S"]);

    // (b) unpriced: the rows of `savings_usage_names_unpriced_requests`.
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let s = Store::open(&p.usage_db).unwrap();
    s.insert_request(&creq("E", 20, "m-none", "p1", 1_000, 1_000, false)).unwrap();
    s.insert_request(&creq("E", 30, "m-none", "p1", 2_000, 1_000, false)).unwrap();
    s.insert_trim(&ktrim("E", 10, ("Bash", None, None), 4_000, "E0")).unwrap();
    drop(s);
    assert_eq!(same_values(&p, &[]), "≈$0.0000 (2 requests had no price)");
    same_values(&p, &["--session", "E"]);

    // (c) the config does not load.
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    seed(&p);
    std::fs::write(&p.config_file, "[[model]\n").unwrap();
    assert_eq!(same_values(&p, &[]), "unknown (config does not load)");
    same_values(&p, &["--session", "S1"]);
}

#[test]
fn usage_modules_no_database_zero_values_and_no_file() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let zero = |spend| Want {
        scope: "all sessions",
        handoff: "0 calls",
        rv: "0 calls",
        cp: "0 calls",
        kept: 0,
        spend,
        units: 0,
        guards: 0,
        other: 0,
        plugin: false,
    };
    assert_eq!(run(&p, &["--modules"], None).unwrap(), expected(&zero("≈$0.0000")));
    assert!(!p.usage_db.exists() && !p.data_dir.exists());
    std::fs::write(&p.config_file, "[[model]\n").unwrap();
    assert_eq!(run(&p, &["--modules"], None).unwrap(), expected(&zero("unknown (config does not load)")));
    assert!(!p.usage_db.exists() && !p.data_dir.exists());
}

#[test]
fn usage_modules_args_and_sync_is_a_usage_error() {
    let s = |a: &[&str]| usage::parse(&v(a)).unwrap();
    assert_eq!(s(&["--modules"]), Args { modules: true, ..Default::default() });
    assert_eq!(s(&["--modules", "--modules"]), Args { modules: true, ..Default::default() });
    assert_eq!(
        s(&["--modules", "--session", "S1", "--since", "2026-11-18"]),
        Args { session: Some("S1".into()), since: Some("2026-11-18".into()), daily: false, sync: false, modules: true, plugins: false, json: false }
    );
    for a in [&["--modules=x"][..], &["--modules", "--sync"], &["--sync", "--modules"]] {
        assert_eq!(usage::parse(&v(a)).unwrap_err().0, USAGE_TEXT, "{a:?}");
    }
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let e = run(&p, &["--modules", "--sync"], None).unwrap_err();
    assert_eq!(e.downcast_ref::<UsageError>().unwrap_or_else(|| panic!("{e}")).0, USAGE_TEXT);
    assert!(!p.usage_db.exists() && !p.data_dir.exists());
}

#[test]
fn usage_modules_render_no_context_line_when_zero() {
    let out = modules_text("all sessions", &ModuleReport::default(), &|m| if m.as_str() == "results" { 0 } else { 9 }, true);
    let mut blocks: Vec<(String, Vec<&str>)> = Vec::new();
    for l in out.lines().skip(1) {
        match l.strip_prefix("  ") {
            Some(body) => blocks.last_mut().unwrap().1.push(body),
            None => blocks.push((l.to_string(), Vec::new())),
        }
    }
    assert_eq!(
        blocks.iter().map(|b| b.0.as_str()).collect::<Vec<_>>(),
        ["base:", "results:", "work_units:", "workspace_tool:", "mail:", "plan:", "compact_tool:"],
        "{out}"
    );
    for (head, body) in &blocks {
        let has = body.iter().any(|l| l.starts_with("context in each request"));
        // `results` has the context 0; the block of a module that moved into a plugin has no context line (D38).
        if head != "base:" {
            assert!(!has, "{out}");
        } else {
            assert!(body.contains(&"context in each request (estimate): 9 tokens"), "{head}: {out}");
        }
    }
}

/// The context bytes of `m` by a second walk: the group rows of `zygo_mcp::tools::TOOLS` with `defs(direct)` and the
/// sentence rows of `order::SENTENCES`.
fn walk(m: Module, direct: bool) -> u64 {
    let mut bytes = 0usize;
    for g in zygo_mcp::tools::TOOLS {
        for (name, def) in g.names.iter().zip((g.defs)(direct)) {
            if owner(Contribution::Tool, name) == Some(m) {
                bytes += serde_json::to_string(&def).unwrap().len();
            }
        }
    }
    for name in order::SENTENCES {
        if owner(Contribution::Sentence, name) == Some(m) {
            bytes += zygo_hooks::session_text::SENTENCES.iter().find(|s| s.name == *name).unwrap().text.len();
        }
    }
    (bytes as u64).div_ceil(4)
}

#[test]
fn usage_modules_context_tokens_counts_defs_and_sentences() {
    for m in Module::ALL {
        assert_eq!(context_tokens(m), walk(m, false), "{}", m.as_str());
    }
    // `workspace` and `lead_edit` are no modules since PH-23 and PH-24; `mail` since PH-21, so its direct definitions
    // are no longer measured here.
    assert_eq!(k("statusline"), 0, "statusline");
    let text = |n: &str| zygo_hooks::session_text::SENTENCES.iter().find(|s| s.name == n).unwrap().text.len() as u64;
    let handoff = serde_json::to_string(&zygo_mcp::tools::handoff::defs(false)[0]).unwrap().len() as u64;
    assert_eq!(k("base"), (text("redact") + text("attribution") + text("nav") + handoff).div_ceil(4));
}

#[test]
fn usage_modules_no_window_and_no_threshold() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    seed(&p);
    seed_calls(&p);
    std::fs::write(&p.config_file, cfg(&[("p1", PRICED)])).unwrap();
    let out = run(&p, &["--modules"], None).unwrap();
    for absent in ["window", "threshold", "200000"] {
        assert!(!out.contains(absent), "{absent}: {out}");
    }
}

struct Named(&'static str);
impl Tool for Named {
    fn def(&self) -> ToolDef {
        ToolDef { name: self.0.into(), description: "d".into(), input_schema: json!({"type":"object"}) }
    }
    fn call(&self, _: Value) -> Result<Value, ToolError> {
        Ok(json!("ok"))
    }
}
fn wall() -> i64 {
    parse_since("2026-11-18").unwrap() + 1
}
fn mono() -> u64 {
    0
}

#[test]
fn usage_modules_counts_a_call_through_serve_recorded() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    drop(Store::open(&p.usage_db).unwrap());
    let calls = ToolCalls::new(p.usage_db.clone(), Some("S-rec".into()), HOOK_DB_BOUND, Clock { wall_s: wall, mono_ms: mono });
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(Named("compact"))];
    let input = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"compact\",\"arguments\":{}}}\n";
    let mut out = Vec::new();
    serve_recorded("claude-code".parse::<Agent>().unwrap(), &tools, input.as_bytes(), &mut out, &calls).unwrap();
    drop(calls);
    let text = run(&p, &["--modules", "--session", "S-rec"], None).unwrap();
    assert!(text.ends_with("\ncompact_tool:\n  compact: 1 calls, 0 failed, median 0 ms, max 0 ms"), "{text}");
}

/// Every file named `usage.db` under `dir`.
fn usage_dbs(dir: &Path) -> Vec<std::path::PathBuf> {
    walkdir::WalkDir::new(dir).into_iter().filter_map(Result::ok).filter(|e| e.file_name() == "usage.db").map(|e| e.into_path()).collect()
}

#[test]
fn usage_modules_binary_accepts_the_flag() {
    let h = TempDir::new().unwrap();
    let home = h.path();
    let zygo = |args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
        for (k, _) in std::env::vars_os() {
            if k.to_str().is_some_and(|k| k.starts_with("ZYGO_") || k.starts_with("XDG_")) {
                cmd.env_remove(k);
            }
        }
        common::scratch_home(&mut cmd, home);
        for (k, d) in [("XDG_CONFIG_HOME", "xdg-config"), ("XDG_DATA_HOME", "xdg-data"), ("XDG_CACHE_HOME", "xdg-cache")] {
            cmd.env(k, home.join(d));
        }
        cmd.args(args).current_dir(home).output().unwrap()
    };
    let o = zygo(&["usage", "--modules"]);
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(out.starts_with("scope: all sessions\nbase:\n") && out.ends_with('\n'), "{out}");
    let o = zygo(&["usage", "--modules", "--sync"]);
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(String::from_utf8_lossy(&o.stderr), format!("{USAGE_TEXT}\n"));
    assert!(usage_dbs(home).is_empty(), "{:?}", usage_dbs(home));
}

fn counts(c: &[(&str, u64)]) -> Vec<Count> {
    c.iter().map(|(n, v)| Count { name: n.to_string(), value: *v }).collect()
}

#[test]
fn usage_modules_work_counts_follow_the_work_units_tool_lines_and_others_keep_their_block() {
    let render = |p: &[PluginMetrics]| modules_text_with("all sessions", &ModuleReport::default(), &|_| 0, true, p);
    let work = |first_party: Option<&str>, c: &[(&str, u64)]| PluginMetrics {
        label: "m:zygo-work".into(),
        first_party: first_party.map(Into::into),
        counts: counts(c),
    };
    // First-party: both counts move into `work_units`; no `m:zygo-work:` block.
    let out = render(&[work(Some("zygo-work"), &[("work units", 2), ("guard events", 3)])]);
    assert!(
        out.contains("work_units:\n  work_begin: 0 calls\n  work_verdict: 0 calls\n  work units: 2\n  guard events: 3\nworkspace_tool:"),
        "{out}"
    );
    assert!(!out.contains("m:zygo-work:"), "{out}");
    // First-party with another count: that count keeps the plugin block.
    let out = render(&[work(Some("zygo-work"), &[("work units", 2), ("extra", 9), ("guard events", 3)])]);
    assert!(out.contains("work_verdict: 0 calls\n  work units: 2\n  guard events: 3\nworkspace_tool:"), "{out}");
    assert!(out.ends_with("\nm:zygo-work:\n  extra: 9"), "{out}");
    // A plugin of that name that is not verified first-party keeps its own block and adds nothing to `work_units`.
    let out = render(&[work(None, &[("work units", 5)])]);
    assert!(out.contains("work_verdict: 0 calls\nworkspace_tool:"), "{out}");
    assert!(out.ends_with("\nm:zygo-work:\n  work units: 5"), "{out}");
    // Another plugin keeps its block.
    let other = PluginMetrics { label: "m:other".into(), first_party: None, counts: counts(&[("guard events", 1)]) };
    assert!(render(&[other]).ends_with("\nm:other:\n  guard events: 1"));
}

#[test]
fn usage_modules_a_plugin_with_no_counts_keeps_its_block_line() {
    let render = |p: &[PluginMetrics]| modules_text_with("all sessions", &ModuleReport::default(), &|_| 0, true, p);
    let third = PluginMetrics { label: "m:third".into(), first_party: None, counts: vec![] };
    assert!(render(&[third]).ends_with("\nm:third:"));
    // D7: only a block whose counts all moved into `work_units` is dropped.
    let work = PluginMetrics { label: "m:zygo-work".into(), first_party: Some("zygo-work".into()), counts: counts(&[("work units", 2)]) };
    assert!(!render(&[work]).contains("m:zygo-work:"));
}
