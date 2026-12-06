//! The metrics `units` and `guard_events` (HC§6.9 "The metric contribution"): the functions `units` and
//! `guard_events` of `crates/zygo-usage/src/module_metrics.rs`, moved with the module `work_units` (PH-24). A metric
//! gets the usage rows of the report's filter (`Store::metric_rows`) and writes nothing; each count is named by the
//! label of the metric's former declaration.

use std::collections::BTreeSet;

use serde_json::Value;

/// The metrics of the plugin, each with the label of its count.
pub const METRICS: [(&str, &str); 2] = [("units", "work units"), ("guard_events", "guard events")];

/// The counts of the metric `name` over the usage rows `rows` (JSON text, the form of `Store::metric_rows`): `units`
/// is the count of distinct `(session, unit)` of the `work_units` rows; `guard_events` is the total of all counts of
/// their `guard_events`. Rows that do not parse, or no `work_units` rows, give 0; a name of no metric gives no count.
pub fn metric(name: &str, rows: &str) -> Vec<(String, u64)> {
    let Some((_, label)) = METRICS.iter().find(|(n, _)| *n == name) else { return Vec::new() };
    let rows: Value = serde_json::from_str(rows).unwrap_or(Value::Null);
    let units = rows.get("work_units").and_then(Value::as_array).cloned().unwrap_or_default();
    let value = match name {
        "units" => units
            .iter()
            .filter_map(|r| Some((r.get("session")?.as_str()?.to_string(), r.get("unit")?.as_str()?.to_string())))
            .collect::<BTreeSet<_>>()
            .len() as u64,
        _ => units
            .iter()
            .filter_map(|r| r.get("guard_events")?.as_object())
            .flat_map(|levels| levels.values())
            .filter_map(Value::as_object)
            .flat_map(|counts| counts.values())
            .filter_map(Value::as_u64)
            .fold(0u64, u64::saturating_add),
    };
    vec![(label.to_string(), value)]
}
