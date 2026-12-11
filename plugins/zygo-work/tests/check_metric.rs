//! The metrics `units` and `guard_events` of `zygo-work` on the build machine (PH-24): the rules of
//! `crates/zygo-usage/src/module_metrics.rs` `units`, `guard_events` before PH-24.

use zygo_work::metric::metric;

#[test]
fn the_metrics_count_units_and_guard_events() {
    let rows = r#"{"tool_calls":[],"work_units":[
        {"session":"S1","unit":"beads:a","guard_events":{"scope":{"notify":2},"claims":{"enforce":1}}},
        {"session":"S1","unit":"beads:a","guard_events":{}},
        {"session":"S2","unit":"beads:a","guard_events":{"repeat":{"monitor":4}}}]}"#;
    assert_eq!(metric("units", rows), [("work units".to_string(), 2)]);
    assert_eq!(metric("guard_events", rows), [("guard events".to_string(), 7)]);
    assert_eq!(metric("units", r#"{"tool_calls":[],"work_units":[]}"#), [("work units".to_string(), 0)]);
    assert!(metric("kept_out", rows).is_empty());
}
