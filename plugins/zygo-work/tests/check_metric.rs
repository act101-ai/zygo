//! The config check `limits-lead-edit` and the metrics `units` and `guard_events` of `zygo-work` on the build machine
//! (PH-24): the rules of `crates/zygo-config/src/check.rs` `limits_lead_edit` and of
//! `crates/zygo-usage/src/module_metrics.rs` `units`, `guard_events` before PH-24.

use zygo_work::check::{check, LIMITS_LEAD_EDIT};
use zygo_work::metric::metric;

#[test]
fn limits_lead_edit_refuses_a_value_over_its_largest() {
    assert!(check(LIMITS_LEAD_EDIT, None).is_empty());
    assert!(check(LIMITS_LEAD_EDIT, Some("lead_edit_lines = 1000\nlead_edit_files = 50\n")).is_empty());
    assert_eq!(
        check(LIMITS_LEAD_EDIT, Some("lead_edit_lines = 1001\nlead_edit_files = 51\nmax_members = 99\n")),
        ["\nerror\tlimits.lead_edit_lines\tmust be 0-1000", "\nerror\tlimits.lead_edit_files\tmust be 0-50"]
    );
    assert!(check("mail", Some("lead_edit_lines = 1001\n")).is_empty());
}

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
