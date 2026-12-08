//! The seams `Host::load_set` and `LoadedSet::call` (PH§6.2 to PH§6.5), with test components made from the WAT text in
//! `tests/fixtures/`. The deadline tests drive the epoch by hand and measure no time (PH-C5).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use zygo_plugin_host::testing::component;
use zygo_plugin_host::*;

const POINTS: &str = include_str!("fixtures/points.wat");
const FAULTS: &str = include_str!("fixtures/faults.wat");
const OUTSIDE: &str = include_str!("fixtures/outside.wat");

/// The host with the check of a component against its manifest off (PH§6.7): the driver fixtures export every point and
/// declare only some. The check at load is tested in `tests/rights.rs`.
fn host(log: &Arc<MemoryLog>) -> Host {
    Host::new(HostOpts { log: log.clone(), epoch: Epoch::Manual }).expect("host").without_rights_check()
}

fn source(name: &str, contributes: &str, wat: &str) -> PluginSource {
    source_with(name, "interface = [1]", contributes, wat)
}

fn source_with(name: &str, interface: &str, contributes: &str, wat: &str) -> PluginSource {
    let text = format!("name = \"{name}\"\nversion = \"0.1.0\"\n{interface}\nwasm = \"plugin.wasm\"\n\n[contributes]\n{contributes}\n");
    let manifest: Manifest = toml::from_str(&text).expect("manifest");
    PluginSource { marketplace: "act101".to_string(), manifest, wasm: component(wat), digest: format!("digest-{name}") }
}

fn faults() -> Box<dyn FaultSink> {
    Box::new(Arc::new(MemoryFaults::default()))
}

fn one(set: &LoadedSet, point: Point) -> Contribution {
    let mut list = set.contributions(point);
    assert_eq!(list.len(), 1, "{point:?}: {list:?}");
    list.remove(0)
}

fn names(set: &LoadedSet, point: Point) -> Vec<(String, String)> {
    set.contributions(point).into_iter().map(|c| (c.plugin, c.name)).collect()
}

/// The host lines of the log: the lines that are not a plugin's own `log` import.
fn host_lines(log: &MemoryLog) -> Vec<String> {
    log.lines().into_iter().filter(|l| !l.contains(" log: ")).collect()
}

#[test]
fn a_component_that_exports_each_point_is_called_and_its_reply_returned() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let contributes = r#"
stages = ["stage"]
hooks = ["hook"]
guards = ["guard"]
segments = ["segment"]
filters = ["filter"]
tools = ["echo"]
verbs = ["verb"]
sentences = ["sentence"]
doctor = ["doctor"]
config = ["config"]
metrics = ["metric"]
"#;
    let mut set = host.load_set(vec![source("all", contributes, POINTS)], faults());
    assert_eq!(set.lines, Vec::<String>::new());
    for point in Point::ALL {
        let c = one(&set, *point);
        assert_eq!(c.plugin, "all");
        assert_eq!(c.point, *point);
    }

    let stage = one(&set, Point::ProxyStage);
    let meta = RequestMeta { provider: "anthropic".into(), model: "m".into(), path: "/v1/messages".into() };
    let got = set.call(&stage, Call::StageRequest { meta, body: b"{}".to_vec() });
    assert_eq!(got, Outcome::Contributed(Reply::Stage(StageResult::Changed(b"req!".to_vec()))));
    let meta = ResponseMeta { status: 200, model: "m".into() };
    let got = set.call(&stage, Call::StageResponse { meta, events: vec!["e".into()] });
    assert_eq!(got, Outcome::Contributed(Reply::Stage(StageResult::Pass)));

    let hook = one(&set, Point::Hook);
    let payload = r#"{"additionalContext":"x"}"#.to_string();
    let got = set.call(&hook, Call::Hook { event: "Stop".into(), payload: payload.clone() });
    assert_eq!(got, Outcome::Contributed(Reply::Hook(Some(payload))));

    let guard = one(&set, Point::Guard);
    let call = ToolCall { tool: "Bash".into(), input: r#"{"command":"rm -rf /"}"#.into() };
    let got = set.call(&guard, Call::Guard { call, level: Level::Enforce });
    assert_eq!(got, Outcome::Contributed(Reply::Guard(Verdict::Deny("deny: rm".into()))));

    let segment = one(&set, Point::Segment);
    let got = set.call(&segment, Call::Segment { status: "{}".into(), width: 80 });
    assert_eq!(got, Outcome::Contributed(Reply::Segment(Some(SegmentText { text: "seg".into(), drop: 7 }))));

    let filter = one(&set, Point::Filter);
    let got = set.call(&filter, Call::FilterMatches { command: "cargo test".into() });
    assert_eq!(got, Outcome::Contributed(Reply::Matches(true)));
    let got = set.call(&filter, Call::FilterShape { command: "cargo test".into(), output: "long".into() });
    assert_eq!(got, Outcome::Contributed(Reply::Shape(Some("short".into()))));

    let tool = one(&set, Point::Tool);
    let got = set.call(&tool, Call::ToolList);
    let def = ToolDef { name: "echo".into(), description: "Echo.".into(), input_schema: "{}".into() };
    assert_eq!(got, Outcome::Contributed(Reply::Tools(vec![def])));
    let got = set.call(&tool, Call::ToolCall { args: "{}".into() });
    assert_eq!(got, Outcome::Contributed(Reply::ToolResult(ToolResult { text: "done".into(), is_error: false })));

    let verb = one(&set, Point::Verb);
    let got = set.call(&verb, Call::Verb { args: vec!["a".into()], tty: false });
    let out = VerbOutput { stdout: "out\n".into(), stderr: String::new(), code: 3 };
    assert_eq!(got, Outcome::Contributed(Reply::Verb(out)));

    let sentence = one(&set, Point::Sentence);
    let got = set.call(&sentence, Call::Sentence { facts: "{}".into() });
    assert_eq!(got, Outcome::Contributed(Reply::Sentence(Some("Facts.".into()))));

    let doctor = one(&set, Point::Doctor);
    let got = set.call(&doctor, Call::Doctor);
    assert_eq!(got, Outcome::Contributed(Reply::Doctor(CheckResult::Warn("slow".into()))));

    let config = one(&set, Point::Config);
    let got = set.call(&config, Call::Config { config: "a = 1".into() });
    assert_eq!(got, Outcome::Contributed(Reply::ConfigErrors(vec!["bad key".into()])));

    let metric = one(&set, Point::Metric);
    let got = set.call(&metric, Call::Metric { rows: "[]".into() });
    assert_eq!(got, Outcome::Contributed(Reply::Metric(vec![Count { name: "calls".into(), value: 42 }])));

    assert_eq!(log.lines(), Vec::<String>::new());
}

#[test] // D13: the hot points are the variants ProxyStage, Guard, Segment, Filter, not a deadline value
fn the_hot_points_are_proxy_stage_guard_segment_and_filter() {
    for point in Point::ALL {
        let hot = matches!(point, Point::ProxyStage | Point::Guard | Point::Segment | Point::Filter);
        assert_eq!(point.is_hot(), hot, "{point:?}");
    }
}

#[test]
fn the_deadline_of_each_point_is_50_ms_or_2_s() {
    use std::time::Duration;
    let fast = [Point::ProxyStage, Point::Guard, Point::Segment, Point::Filter];
    for point in Point::ALL {
        let want = if fast.contains(point) { Duration::from_millis(50) } else { Duration::from_secs(2) };
        assert_eq!(point.deadline(), want, "{point:?}");
    }
    assert_eq!(HOST_INTERFACE, &[1]);
}

fn fault_call(hook_name: &str, tick: bool) -> (Outcome, Vec<String>) {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let mut set = host.load_set(vec![source("faulty", &format!("hooks = [\"{hook_name}\"]"), FAULTS)], faults());
    assert_eq!(set.lines, Vec::<String>::new());
    let c = one(&set, Point::Hook);
    let done = Arc::new(AtomicBool::new(false));
    let ticker = tick.then(|| {
        let epoch = host.epoch();
        let done = done.clone();
        std::thread::spawn(move || {
            while !done.load(Ordering::SeqCst) {
                epoch.tick();
                std::thread::yield_now();
            }
        })
    });
    let got = set.call(&c, Call::Hook { event: "Stop".into(), payload: "{}".into() });
    done.store(true, Ordering::SeqCst);
    if let Some(t) = ticker {
        t.join().expect("ticker");
    }
    (got, host_lines(&log))
}

#[test]
fn a_call_past_its_deadline_is_absent_with_one_line() {
    let (got, lines) = fault_call("spin", true);
    assert_eq!(got, Outcome::Absent(FaultKind::Deadline));
    assert_eq!(lines, vec!["plugin act101:faulty: hook spin: deadline; contribution absent".to_string()]);
}

#[test]
fn a_call_past_64_mib_is_absent_with_one_line() {
    let (got, lines) = fault_call("grow", false);
    assert_eq!(got, Outcome::Absent(FaultKind::Memory));
    assert_eq!(lines, vec!["plugin act101:faulty: hook grow: memory; contribution absent".to_string()]);
}

#[test]
fn a_trap_is_absent_with_one_line() {
    let (got, lines) = fault_call("trap", false);
    assert_eq!(got, Outcome::Absent(FaultKind::Trap));
    assert_eq!(lines, vec!["plugin act101:faulty: hook trap: trap; contribution absent".to_string()]);
}

#[test]
fn the_third_fault_turns_the_plugin_off_and_later_calls_are_absent_with_no_call() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let sink = Arc::new(MemoryFaults::default());
    let mut set = host.load_set(vec![source("faulty", "hooks = [\"logtrap\", \"quiet\"]", FAULTS)], Box::new(sink.clone()));
    let hooks = set.contributions(Point::Hook);
    let (logtrap, quiet) = (&hooks[0], &hooks[1]);
    let call = || Call::Hook { event: "Stop".into(), payload: "{}".into() };
    let called = |log: &MemoryLog| log.lines().iter().filter(|l| l.as_str() == "plugin act101:faulty log: called").count();

    for n in 1..=2 {
        assert_eq!(set.call(logtrap, call()), Outcome::Absent(FaultKind::Trap));
        assert_eq!(sink.count("faulty"), n);
        assert!(!set.is_off("faulty"));
    }
    assert_eq!(set.call(quiet, call()), Outcome::Contributed(Reply::Hook(None)));
    assert_eq!(set.call(logtrap, call()), Outcome::Absent(FaultKind::Trap));
    assert_eq!(sink.count("faulty"), 3);
    assert!(set.is_off("faulty"));
    assert_eq!(called(&log), 3);
    let off: Vec<String> = log.lines().into_iter().filter(|l| l.ends_with("off: faults")).collect();
    assert_eq!(off, vec!["plugin act101:faulty off: faults".to_string()]);

    // Off: no call is made, so no log line, no fault and no output from either contribution.
    assert_eq!(set.call(logtrap, call()), Outcome::Absent(FaultKind::Trap));
    assert!(matches!(set.call(quiet, call()), Outcome::Absent(_)));
    assert_eq!(called(&log), 3);
    assert_eq!(sink.count("faulty"), 3);
}

/// Call `contribution` three times with the epoch ticked by hand; the sink and the log tell what the faults did.
fn three_faults(contributes: &str, point: Point, name: &str, tick: bool, call: impl Fn() -> Call) -> (Vec<Outcome>, u32, bool, Vec<String>) {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let sink = Arc::new(MemoryFaults::default());
    let mut set = host.load_set(vec![source("faulty", contributes, FAULTS)], Box::new(sink.clone()));
    assert_eq!(set.lines, Vec::<String>::new());
    let c = set.contributions(point).into_iter().find(|c| c.name == name).expect("contribution");
    let mut got = Vec::new();
    for _ in 0..3 {
        let done = Arc::new(AtomicBool::new(false));
        let epoch = host.epoch();
        let flag = done.clone();
        let ticker = tick.then(|| {
            std::thread::spawn(move || {
                while !flag.load(Ordering::SeqCst) {
                    epoch.tick();
                    std::thread::yield_now();
                }
            })
        });
        got.push(set.call(&c, call()));
        done.store(true, Ordering::SeqCst);
        if let Some(t) = ticker {
            t.join().expect("ticker");
        }
    }
    (got, sink.count("faulty"), set.is_off("faulty"), host_lines(&log))
}

fn segment() -> Call {
    Call::Segment { status: "{}".into(), width: 80 }
}

#[test]
fn a_deadline_miss_at_a_segment_point_is_absent_and_never_turns_the_plugin_off() {
    let (got, count, off, lines) = three_faults("segments = [\"spin\"]", Point::Segment, "spin", true, segment);
    assert_eq!(got, vec![Outcome::Absent(FaultKind::Deadline); 3]);
    assert_eq!(count, 0);
    assert!(!off);
    assert_eq!(lines, vec!["plugin act101:faulty: segment spin: deadline; contribution absent".to_string(); 3]);
}

#[test]
fn three_traps_at_a_segment_point_turn_the_plugin_off() {
    let (got, count, off, lines) = three_faults("segments = [\"trap\"]", Point::Segment, "trap", false, segment);
    assert_eq!(got, vec![Outcome::Absent(FaultKind::Trap); 3]);
    assert_eq!(count, 3);
    assert!(off);
    assert_eq!(lines.last().map(String::as_str), Some("plugin act101:faulty off: faults"));
}

#[test]
fn three_deadline_misses_at_a_hook_point_turn_the_plugin_off() {
    let hook = || Call::Hook { event: "Stop".into(), payload: "{}".into() };
    let (got, count, off, _) = three_faults("hooks = [\"spin\"]", Point::Hook, "spin", true, hook);
    assert_eq!(got, vec![Outcome::Absent(FaultKind::Deadline); 3]);
    assert_eq!(count, 3);
    assert!(off);
}

#[test]
fn a_manifest_with_no_supported_major_is_refused_with_the_mismatch_line() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let set = host.load_set(vec![source_with("old", "interface = [2]", "hooks = [\"hook\"]", POINTS)], faults());
    assert_eq!(set.lines, vec!["plugin act101:old: needs host interface 2, zygo has 1; plugin off".to_string()]);
    assert_eq!(set.contributions(Point::Hook), Vec::new());
}

#[test]
fn a_second_contribution_of_one_name_is_refused_with_one_line_naming_both_plugins() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let plugins = vec![source("beta", "hooks = [\"same\", \"own\"]", POINTS), source("alpha", "hooks = [\"same\"]", POINTS)];
    let set = host.load_set(plugins, faults());
    assert_eq!(set.lines, vec!["plugin act101:beta: hook same is already given by plugin act101:alpha; refused".to_string()]);
    let want = vec![("alpha".to_string(), "same".to_string()), ("beta".to_string(), "own".to_string())];
    assert_eq!(names(&set, Point::Hook), want);
}

#[test]
fn contributions_follow_the_order_rule() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let plugins = vec![
        source("zzz-other", "tools = [\"zeta\", \"alpha_tool\"]", POINTS),
        source("zygo-mail", "tools = [\"mail_extra\", \"mail_send\"]", POINTS),
        source("aaa-other", "tools = [\"aaa\"]", POINTS),
        source("zygo-compact", "tools = [\"compact_extra\", \"compact\"]", POINTS),
    ];
    let set = host.load_set(plugins, faults());
    assert_eq!(set.lines, Vec::<String>::new());
    let want: Vec<(String, String)> = [
        // Core-listed names, in the order of `zygo_core::module::order::TOOLS`.
        ("zygo-compact", "compact"),
        ("zygo-mail", "mail_send"),
        // The default set, in the order of PH§6.1.
        ("zygo-compact", "compact_extra"),
        ("zygo-mail", "mail_extra"),
        // Other plugins, by plugin name.
        ("aaa-other", "aaa"),
        ("zzz-other", "zeta"),
        ("zzz-other", "alpha_tool"),
    ]
    .iter()
    .map(|(p, n)| (p.to_string(), n.to_string()))
    .collect();
    assert_eq!(names(&set, Point::Tool), want);
}

#[test]
fn a_component_that_imports_outside_zygo_host_is_refused_at_load() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let set = host.load_set(vec![source("evil", "", OUTSIDE)], faults());
    assert_eq!(set.lines, vec!["plugin act101:evil: imports evil:net/socket, outside zygo:host; plugin off".to_string()]);
    assert_eq!(set.contributions(Point::Hook), Vec::new());
}

fn marketplace_source(marketplace: &str, name: &str, contributes: &str) -> PluginSource {
    let mut src = source(name, contributes, POINTS);
    src.marketplace = marketplace.to_string();
    src
}

fn hooks_of(set: &LoadedSet, plugin: &str, name: &str) -> (Vec<(String, String)>, Vec<String>) {
    let (kept, lines) = set.first_party_hooks(plugin, name);
    (kept.into_iter().map(|c| (c.plugin, c.name)).collect(), lines)
}

#[test]
fn first_party_hooks_drop_the_hook_of_a_plugin_that_is_not_first_party_with_one_line_each() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let set = host.load_set(vec![source("other", "hooks = [\"role-guard\", \"work\", \"keep\"]", POINTS)], faults());
    // The load refuses `role-guard` and `work`; the call-time filter drops the rest.
    assert_eq!(set.lines.len(), 2, "{:?}", set.lines);
    for name in ["role-guard", "work"] {
        assert_eq!(hooks_of(&set, "zygo-work", name), (vec![], vec![]));
    }
    assert_eq!(
        hooks_of(&set, "zygo-work", "keep"),
        (vec![], vec![format!("plugin act101:other: hook keep is only for the first-party plugin zygo-work; dropped")])
    );
    assert_eq!(hooks_of(&set, "zygo-work", "absent"), (vec![], vec![]));
}

#[test]
fn first_party_hooks_keep_the_hooks_of_the_first_party_zygo_work_with_no_line() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let tm = zygo_plugin_host::first_party::TEST_MARKETPLACE;
    let set = host.load_set(vec![marketplace_source(tm, "zygo-work", "hooks = [\"role-guard\", \"work\"]")], faults());
    assert_eq!(set.lines, Vec::<String>::new());
    for name in ["role-guard", "work"] {
        assert_eq!(hooks_of(&set, "zygo-work", name), (vec![("zygo-work".to_string(), name.to_string())], vec![]));
    }
}

#[test]
fn first_party_hooks_drop_a_same_named_zygo_work_of_another_marketplace() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let set = host.load_set(vec![marketplace_source("act101", "zygo-work", "hooks = [\"role-guard\", \"work\"]")], faults());
    assert_eq!(set.lines.len(), 2, "{:?}", set.lines);
    for name in ["role-guard", "work"] {
        assert_eq!(hooks_of(&set, "zygo-work", name), (vec![], vec![]));
    }
}

#[test]
fn first_party_hooks_are_refused_at_load_for_a_plugin_that_is_not_first_party_and_do_not_shadow_zygo_work() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let tm = zygo_plugin_host::first_party::TEST_MARKETPLACE;
    let plugins = vec![
        source("aaa-other", "hooks = [\"role-guard\", \"work\", \"keep\"]", POINTS),
        marketplace_source(tm, "zygo-work", "hooks = [\"role-guard\", \"work\"]"),
    ];
    let set = host.load_set(plugins, faults());
    assert_eq!(
        set.lines,
        vec![
            "plugin act101:aaa-other: hook role-guard is only for the first-party plugin zygo-work; refused".to_string(),
            "plugin act101:aaa-other: hook work is only for the first-party plugin zygo-work; refused".to_string(),
        ]
    );
    for name in ["role-guard", "work"] {
        assert_eq!(hooks_of(&set, "zygo-work", name), (vec![("zygo-work".to_string(), name.to_string())], vec![]));
    }
}

#[test]
fn first_party_hooks_are_refused_at_load_for_a_first_party_plugin_other_than_zygo_work() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let tm = zygo_plugin_host::first_party::TEST_MARKETPLACE;
    let plugins = vec![
        marketplace_source(tm, "zygo-compact", "hooks = [\"role-guard\"]"),
        marketplace_source(tm, "zygo-work", "hooks = [\"role-guard\", \"work\"]"),
    ];
    let set = host.load_set(plugins, faults());
    assert_eq!(set.lines, vec![format!("plugin {tm}:zygo-compact: hook role-guard is only for the first-party plugin zygo-work; refused")]);
    assert_eq!(hooks_of(&set, "zygo-work", "role-guard"), (vec![("zygo-work".to_string(), "role-guard".to_string())], vec![]));
}

fn no_control(s: &str) -> bool {
    !s.chars().any(|c| c.is_control())
}

#[test]
fn dropped_hook_line_has_no_control_character_in_the_name_or_the_marketplace() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let bad = "a\u{1b}[31m\u{9b}2J\u{7}b\nc";
    let mut named = source("other", "hooks = [\"keep\"]", POINTS);
    named.manifest.name = bad.to_string();
    let mut market = source("other2", "hooks = [\"keep\"]", POINTS);
    market.marketplace = bad.to_string();
    for src in [named, market] {
        let set = host.load_set(vec![src], faults());
        let (kept, lines) = set.first_party_hooks("zygo-work", "keep");
        assert!(kept.is_empty());
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(no_control(&lines[0]), "{:?}", lines[0]);
        assert!(lines[0].ends_with("hook keep is only for the first-party plugin zygo-work; dropped"), "{:?}", lines[0]);
    }
}

#[test]
fn refused_and_already_given_lines_have_no_control_character_in_the_name() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let bad = "a\u{1b}[31m\u{9b}2J\u{7}b\nc";
    let mut refused = source("other", "hooks = [\"work\"]", POINTS);
    refused.manifest.name = bad.to_string();
    let set = host.load_set(vec![refused], faults());
    assert_eq!(set.lines.len(), 1, "{:?}", set.lines);
    assert!(no_control(&set.lines[0]), "{:?}", set.lines[0]);
    assert!(set.lines[0].ends_with("hook work is only for the first-party plugin zygo-work; refused"), "{:?}", set.lines[0]);

    let mut second = source("zzz", "tools = [\"same\"]", POINTS);
    second.manifest.name = bad.to_string();
    let set = host.load_set(vec![source("aaa", "tools = [\"same\"]", POINTS), second], faults());
    assert_eq!(set.lines.len(), 1, "{:?}", set.lines);
    assert!(no_control(&set.lines[0]), "{:?}", set.lines[0]);
    assert!(set.lines[0].contains("is already given by plugin"), "{:?}", set.lines[0]);
}

#[test]
fn dropped_hook_line_is_empty_for_work_and_role_guard_in_each_set() {
    let log = Arc::new(MemoryLog::default());
    let host = host(&log);
    let sets = [
        host.load_set(vec![source("other", "hooks = [\"role-guard\", \"work\", \"keep\"]", POINTS)], faults()),
        host.load_set(vec![marketplace_source("act101", "zygo-work", "hooks = [\"role-guard\", \"work\"]")], faults()),
    ];
    for set in &sets {
        for name in ["role-guard", "work"] {
            assert_eq!(hooks_of(set, "zygo-work", name), (vec![], vec![]));
        }
    }
}
