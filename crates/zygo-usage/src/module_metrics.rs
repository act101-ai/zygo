//! HC§6.9 "The metric contribution": the behavior table `METRICS` of the declared metrics (HC§6.1), and the module
//! report data. A metric runs in the read transaction of the report and writes nothing; it has no gate (HC§6.3) and
//! no deadline (HC§6.5).

use std::collections::BTreeMap;

use anyhow::{anyhow, Result};
use rusqlite::Transaction;
use zygo_core::module::Module;

use crate::{
    carry::Rates,
    query::{tool_call_stats_in, u64_at, Filter},
    savings::{has_table, savings_in},
    schema::{ToolCallStats, LATENCY_MS_CAP},
    store::Store,
};

/// The value of one metric, in the unit of its declaration (HC§6.2 `Unit`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MetricValue {
    Count(u64),
    Tokens(i64),
    /// `unpriced`: the count of requests that had no price.
    Usd {
        usd: f64,
        unpriced: u64,
    },
}

/// The function of one metric: it reads through the report's transaction and writes nothing.
pub type MetricFn = fn(&Transaction<'_>, &Filter, &dyn Fn(&str, &str, u64) -> Option<Rates>) -> Result<MetricValue>;

/// One row of the behavior table `METRICS` (HC§6.1): the declared metric name and its function.
pub struct Metric {
    pub name: &'static str,
    pub run: MetricFn,
}

/// The behavior table of the declared metrics (HC§6.1): one row for each name of `declared(Contribution::Metric)`.
pub const METRICS: &[Metric] = &[
    Metric { name: "kept_out", run: kept_out },
    Metric { name: "spend_avoided", run: spend_avoided },
    Metric { name: "units", run: units },
    Metric { name: "guard_events", run: guard_events },
];

/// `results` `kept_out`: the net tokens kept out of context (O§6.2), as `Store::report` gives them for `f`.
fn kept_out(tx: &Transaction<'_>, f: &Filter, rates: &dyn Fn(&str, &str, u64) -> Option<Rates>) -> Result<MetricValue> {
    Ok(MetricValue::Tokens(savings_in(tx, f, rates)?.kept_out_tokens))
}

/// `results` `spend_avoided`: the carried spend (O§6.3) and the count of unpriced requests, as `Store::report` gives
/// them for `f`.
fn spend_avoided(tx: &Transaction<'_>, f: &Filter, rates: &dyn Fn(&str, &str, u64) -> Option<Rates>) -> Result<MetricValue> {
    let v = savings_in(tx, f, rates)?;
    Ok(MetricValue::Usd { usd: v.spend_usd, unpriced: v.unpriced })
}

/// `work_units` `units`: the count of distinct `(session, unit)` with `began_at >= since`. No table gives 0.
fn units(tx: &Transaction<'_>, f: &Filter, _: &dyn Fn(&str, &str, u64) -> Option<Rates>) -> Result<MetricValue> {
    if !has_table(tx, "work_units")? {
        return Ok(MetricValue::Count(0));
    }
    let n = tx.query_row(
        "SELECT count(*) FROM (SELECT DISTINCT session, unit FROM work_units WHERE (?1 IS NULL OR session = ?1) AND (?2 IS NULL OR began_at >= ?2))",
        rusqlite::params![f.session, f.since],
        |r| u64_at(r, 0),
    )?;
    Ok(MetricValue::Count(n))
}

/// `work_units` `guard_events`: the total of all counts of `guard_events`, with the rows and the parse of
/// `summary_in` (a blob that is not valid JSON is an error). No table gives 0.
fn guard_events(tx: &Transaction<'_>, f: &Filter, _: &dyn Fn(&str, &str, u64) -> Option<Rates>) -> Result<MetricValue> {
    if !has_table(tx, "work_units")? {
        return Ok(MetricValue::Count(0));
    }
    let mut q = tx.prepare("SELECT guard_events FROM work_units WHERE (?1 IS NULL OR session = ?1) AND (?2 IS NULL OR began_at >= ?2)")?;
    let blobs = q.query_map(rusqlite::params![f.session, f.since], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut total = 0u64;
    for b in blobs {
        let m: BTreeMap<String, BTreeMap<String, u64>> = serde_json::from_str(&b)?;
        for n in m.values().flat_map(|levels| levels.values()) {
            total = total.saturating_add(*n);
        }
    }
    Ok(MetricValue::Count(total))
}

/// The value of one declared metric of `module`.
#[derive(Debug, Clone, PartialEq)]
pub struct MetricResult {
    pub module: Module,
    pub name: &'static str,
    pub value: MetricValue,
}

/// The module report data (HC§6.9): the tool call figures and the metric values.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModuleReport {
    pub tools: Vec<ToolCallStats>,
    /// In `Module::ALL` order, and then in declaration order.
    pub metrics: Vec<MetricResult>,
}

impl Store {
    /// The module report of `f` (HC§6.9), from one read transaction; it writes nothing. `tools` first, then each
    /// declared metric through its `METRICS` row, in `Module::ALL` order and then in declaration order. The `results`
    /// values equal `Store::report` for one filter (acceptance item 23). A declared metric with no row is an error.
    pub fn module_report(&self, f: &Filter, rates: &dyn Fn(&str, &str, u64) -> Option<Rates>) -> Result<ModuleReport> {
        // One deferred read transaction: every value comes from the same snapshot.
        let tx = self.conn.unchecked_transaction()?;
        let tools = tool_call_stats_in(&tx, f)?;
        let mut metrics = Vec::new();
        for module in Module::ALL {
            for d in module.spec().metrics {
                let row = METRICS.iter().find(|m| m.name == d.name).ok_or_else(|| anyhow!("metric {}: no row in the METRICS table", d.name))?;
                metrics.push(MetricResult { module, name: d.name, value: (row.run)(&tx, f, rates)? });
            }
        }
        tx.finish()?;
        Ok(ModuleReport { tools, metrics })
    }
}

impl Store {
    /// The usage rows of a plugin metric (plugin host design PH§6.3 row "Metric"; the `rows` of `metric.metric`) for
    /// `f`, as JSON text: `{"tool_calls": [...], "work_units": [...]}`, the rows of the two tables that the metrics of
    /// `METRICS` count, oldest first, from one read transaction. Each row holds metadata only (PH-C3): no tool input, no
    /// reply, no agent id. A missing table gives no rows; a `guard_events` text that is not JSON is `null`.
    pub fn metric_rows(&self, f: &Filter) -> Result<String> {
        let tx = self.conn.unchecked_transaction()?;
        let mut tool_calls = Vec::new();
        if has_table(&tx, "tool_calls")? {
            let mut q = tx.prepare(
                "SELECT ts, session, module, tool, ok, latency_ms FROM tool_calls WHERE (?1 IS NULL OR session = ?1) AND (?2 IS NULL OR ts >= ?2) \
                 ORDER BY ts, rowid",
            )?;
            let rows = q.query_map(rusqlite::params![f.session, f.since], |r| {
                Ok(serde_json::json!({
                    "ts": r.get::<_, i64>(0)?,
                    "session": r.get::<_, String>(1)?,
                    "module": r.get::<_, String>(2)?,
                    "tool": r.get::<_, String>(3)?,
                    "ok": r.get::<_, i64>(4)? != 0,
                    "latency_ms": r.get::<_, i64>(5)?.clamp(0, LATENCY_MS_CAP),
                }))
            })?;
            tool_calls = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        }
        let mut work_units = Vec::new();
        if has_table(&tx, "work_units")? {
            let mut q = tx.prepare(
                "SELECT session, unit, round, began_at, ended_at, tool_calls, failed_calls, check_ran, check_passed, guard_events, verdict \
                 FROM work_units WHERE (?1 IS NULL OR session = ?1) AND (?2 IS NULL OR began_at >= ?2) ORDER BY began_at, rowid",
            )?;
            let rows = q.query_map(rusqlite::params![f.session, f.since], |r| {
                let events = serde_json::from_str::<serde_json::Value>(&r.get::<_, String>(9)?).unwrap_or(serde_json::Value::Null);
                Ok(serde_json::json!({
                    "session": r.get::<_, String>(0)?,
                    "unit": r.get::<_, String>(1)?,
                    "round": r.get::<_, i64>(2)?,
                    "began_at": r.get::<_, i64>(3)?,
                    "ended_at": r.get::<_, Option<i64>>(4)?,
                    "tool_calls": r.get::<_, i64>(5)?,
                    "failed_calls": r.get::<_, i64>(6)?,
                    "check_ran": r.get::<_, i64>(7)? != 0,
                    "check_passed": r.get::<_, i64>(8)? != 0,
                    "guard_events": events,
                    "verdict": r.get::<_, Option<String>>(10)?,
                }))
            })?;
            work_units = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        }
        tx.finish()?;
        Ok(serde_json::json!({ "tool_calls": tool_calls, "work_units": work_units }).to_string())
    }
}

/// The rows of a missing usage store: no rows in either table (the text of [`Store::metric_rows`] on an empty store).
pub const NO_METRIC_ROWS: &str = r#"{"tool_calls":[],"work_units":[]}"#;
