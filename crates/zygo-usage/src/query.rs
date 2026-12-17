use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use zygo_core::tokens::BYTES_PER_TOKEN;

use crate::{
    carry::Rates,
    savings::{carried_events, has_table},
    schema::*,
    store::{has_column, Store},
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    pub session: Option<String>,
    pub since: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RoleModel {
    pub role: String,
    pub model: String,
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub estimated_usd: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub cache_read_share: f64,
    pub estimated_usd: f64,
    pub bytes_trimmed: u64,
    pub compaction_signals: u64,
    pub compactions_observed: u64,
    pub by_role_model: Vec<RoleModel>,
    pub guard_events: BTreeMap<String, BTreeMap<String, u64>>,
}

/// One UTC calendar day rollup of usage, savings, and untrimmed volume (D11).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DailyRow {
    /// UTC calendar day `YYYY-MM-DD`.
    pub day: String,
    pub requests: u64,
    pub estimated_usd: f64,
    pub bytes_trimmed: u64,
    pub bytes_read_back: u64,
    pub kept_out_tokens: i64,
    pub spend_avoided_usd: f64,
    pub untrimmed_bytes: u64,
}

/// Reads a stored INTEGER as u64; a negative value is a conversion error, not a wrap.
pub(crate) fn u64_at(r: &rusqlite::Row<'_>, i: usize) -> rusqlite::Result<u64> {
    let v: i64 = r.get(i)?;
    u64::try_from(v).map_err(|e| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Integer, Box::new(e)))
}

#[doc(hidden)]
pub const BYTES_TRIMMED_SQL: &str = "SELECT COALESCE(SUM(MAX(stored_bytes - view_bytes, 0)), 0) FROM trims WHERE session = ?1";

impl Store {
    /// The sessions marked by `mark_sync_pending`, sorted.
    pub fn sync_pending(&self) -> Result<Vec<String>> {
        let mut q = self.conn.prepare("SELECT session FROM sync_pending ORDER BY session")?;
        let ids = q.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(ids)
    }

    pub fn requests_for_session(&self, id: &str) -> Result<Vec<RequestRow>> {
        // A `requests` table without `plugin_set` (an old store, read without the column check) reads with no set.
        let set = if has_column(&self.conn, "requests", "plugin_set")? { "plugin_set" } else { "NULL" };
        let mut q = self.conn.prepare(&format!(
            "SELECT ts, session, token_label, agent, agent_version, agent_id, agent_type, request_class, compaction, route, role_requested, role_served, model, provider, profile, passthrough, status, latency_ms, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, estimated_usd, adjustments, redactions, repo, work_item, {set} FROM requests WHERE session = ?1 ORDER BY ts, rowid",
        ))?;
        let rows = q.query_map([id], |r| {
            let adjustments: String = r.get(23)?;
            let redactions: String = r.get(24)?;
            let json = |e: serde_json::Error| rusqlite::Error::FromSqlConversionFailure(23, rusqlite::types::Type::Text, Box::new(e));
            Ok(RequestRow {
                ts: r.get(0)?,
                session: r.get(1)?,
                token_label: r.get(2)?,
                agent: r.get(3)?,
                agent_version: r.get(4)?,
                agent_id: r.get(5)?,
                agent_type: r.get(6)?,
                request_class: r.get(7)?,
                compaction: r.get(8)?,
                route: r.get(9)?,
                role_requested: r.get(10)?,
                role_served: r.get(11)?,
                model: r.get(12)?,
                provider: r.get(13)?,
                profile: r.get(14)?,
                passthrough: r.get(15)?,
                status: r.get(16)?,
                latency_ms: u64_at(r, 17)?,
                input_tokens: u64_at(r, 18)?,
                output_tokens: u64_at(r, 19)?,
                cache_read_tokens: u64_at(r, 20)?,
                cache_write_tokens: u64_at(r, 21)?,
                estimated_usd: r.get(22)?,
                adjustments: serde_json::from_str(&adjustments).map_err(json)?,
                redactions: serde_json::from_str(&redactions).map_err(json)?,
                repo: r.get(25)?,
                work_item: r.get(26)?,
                plugin_set: r.get(27)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Work-unit rows by session, `began_at` (≥ `since`), agent id.
    pub fn work_units(&self, f: &Filter) -> Result<Vec<WorkUnitRow>> {
        let mut q = self.conn.prepare(
            "SELECT unit, round, session, agent_id, agent_type, began_at, ended_at, tool_calls, failed_calls, check_ran, check_passed, guard_events, levels, verdict FROM work_units WHERE (?1 IS NULL OR session = ?1) AND (?2 IS NULL OR began_at >= ?2) ORDER BY session, began_at, agent_id",
        )?;
        let rows = q.query_map(rusqlite::params![f.session, f.since], |r| {
            let guard_events: String = r.get(11)?;
            let levels: String = r.get(12)?;
            let json = |i: usize| move |e: serde_json::Error| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e));
            Ok(WorkUnitRow {
                unit: r.get(0)?,
                round: r.get(1)?,
                session: r.get(2)?,
                agent_id: r.get(3)?,
                agent_type: r.get(4)?,
                began_at: r.get(5)?,
                ended_at: r.get(6)?,
                tool_calls: r.get(7)?,
                failed_calls: r.get(8)?,
                check_ran: r.get(9)?,
                check_passed: r.get(10)?,
                guard_events: serde_json::from_str(&guard_events).map_err(json(11))?,
                levels: serde_json::from_str(&levels).map_err(json(12))?,
                verdict: r.get(13)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn summary(&self, f: &Filter) -> Result<Summary> {
        // One deferred read transaction: every part reads the same snapshot.
        let tx = self.conn.unchecked_transaction()?;
        let sum = summary_in(&tx, f)?;
        tx.finish()?;
        Ok(sum)
    }

    /// The call figures of `tool_calls` for `f`, in one deferred read transaction (it works on a read-only store). A
    /// store without the table gives no value.
    pub fn tool_call_stats(&self, f: &Filter) -> Result<Vec<ToolCallStats>> {
        let tx = self.conn.unchecked_transaction()?;
        let stats = tool_call_stats_in(&tx, f)?;
        tx.finish()?;
        Ok(stats)
    }

    /// The session's trimmed bytes: one SUM on the `trims_session` index (H§7.4). Equal to
    /// `summary(&Filter { session: Some(session.to_string()), since: None })?.bytes_trimmed`.
    pub fn bytes_trimmed(&self, session: &str) -> Result<u64> {
        let mut q = self.conn.prepare_cached(BYTES_TRIMMED_SQL)?;
        Ok(q.query_row([session], |r| u64_at(r, 0))?)
    }

    /// UTC calendar day `YYYY-MM-DD` rollups for `f`, sorted chronologically (D11).
    /// Older databases without `readbacks` or `untrimmed` read those columns as zero.
    pub fn daily_report(&self, f: &Filter, rates: &dyn Fn(&str, &str, u64) -> Option<Rates>) -> Result<Vec<DailyRow>> {
        let tx = self.conn.unchecked_transaction()?;
        let rows = daily_report_in(&tx, f, rates)?;
        tx.finish()?;
        Ok(rows)
    }
}

#[derive(Default)]
struct DailyAcc {
    requests: u64,
    estimated_usd: f64,
    bytes_trimmed: u64,
    bytes_read_back: u64,
    kept_out_bytes: i64,
    spend_avoided_usd: f64,
    untrimmed_bytes: u64,
}

fn utc_day(ts: i64) -> Result<String> {
    let dt = time::OffsetDateTime::from_unix_timestamp(ts).map_err(|e| anyhow!("invalid unix timestamp {ts}: {e}"))?;
    let d = dt.date();
    Ok(format!("{:04}-{:02}-{:02}", d.year(), d.month() as u8, d.day()))
}

fn daily_report_in(tx: &rusqlite::Transaction<'_>, f: &Filter, rates: &dyn Fn(&str, &str, u64) -> Option<Rates>) -> Result<Vec<DailyRow>> {
    let mut days: BTreeMap<String, DailyAcc> = BTreeMap::new();
    let p = rusqlite::params![f.session, f.since];
    {
        let mut q = tx.prepare("SELECT ts, estimated_usd FROM requests WHERE (?1 IS NULL OR session = ?1) AND (?2 IS NULL OR ts >= ?2)")?;
        let mut rows = q.query(p)?;
        while let Some(r) = rows.next()? {
            let ts: i64 = r.get(0)?;
            let usd: f64 = r.get(1)?;
            let entry = days.entry(utc_day(ts)?).or_default();
            entry.requests += 1;
            entry.estimated_usd += usd;
        }
    }
    let mut contexts = HashMap::new();
    let mut unpriced = BTreeSet::new();
    for e in carried_events(tx, f, rates, &mut contexts, &mut unpriced)? {
        let entry = days.entry(utc_day(e.ts)?).or_default();
        if e.readback {
            entry.bytes_read_back = entry.bytes_read_back.saturating_add(e.bytes.unsigned_abs());
        } else {
            entry.bytes_trimmed = entry.bytes_trimmed.saturating_add(e.bytes.max(0) as u64);
        }
        entry.kept_out_bytes = entry.kept_out_bytes.saturating_add(e.bytes);
        entry.spend_avoided_usd += e.spend_usd;
    }
    if has_table(tx, "untrimmed")? {
        let mut q = tx.prepare("SELECT ts, MAX(bytes, 0) FROM untrimmed WHERE (?1 IS NULL OR session = ?1) AND (?2 IS NULL OR ts >= ?2)")?;
        let mut rows = q.query(p)?;
        while let Some(r) = rows.next()? {
            let ts: i64 = r.get(0)?;
            let bytes = u64_at(r, 1)?;
            let entry = days.entry(utc_day(ts)?).or_default();
            entry.untrimmed_bytes = entry.untrimmed_bytes.saturating_add(bytes);
        }
    }
    Ok(days
        .into_iter()
        .map(|(day, a)| {
            let n = a.kept_out_bytes;
            DailyRow {
                day,
                requests: a.requests,
                estimated_usd: a.estimated_usd,
                bytes_trimmed: a.bytes_trimmed,
                bytes_read_back: a.bytes_read_back,
                kept_out_tokens: n.signum() * n.unsigned_abs().div_ceil(BYTES_PER_TOKEN) as i64,
                spend_avoided_usd: a.spend_avoided_usd,
                untrimmed_bytes: a.untrimmed_bytes,
            }
        })
        .collect())
}

/// The usage of one plugin set (PH§6.8, D20): tokens, cost and time of the requests that carry it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PluginSetUsage {
    /// The set id; `None` groups the requests with no set (old rows).
    pub plugin_set: Option<String>,
    /// The set's plugins, by name; none for `None` or a set whose rows are not stored.
    pub plugins: Vec<PluginSetRow>,
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub estimated_usd: f64,
    /// The sum of the requests' `latency_ms`.
    pub latency_ms: u64,
}

/// The usage of each plugin set in `requests` with `ts >= since`, sorted by set id, `None` first. One deferred read
/// transaction; it works on a read-only store. A store without the column or the table reads every request as `None`.
pub fn plugin_sets(store: &Store, since: Option<i64>) -> Result<Vec<PluginSetUsage>> {
    let tx = store.conn.unchecked_transaction()?;
    let set = if has_column(&tx, "requests", "plugin_set")? { "plugin_set" } else { "NULL" };
    let mut out = {
        let mut q = tx.prepare(&format!(
            "SELECT {set} AS s, count(*), COALESCE(SUM(input_tokens),0), COALESCE(SUM(output_tokens),0), COALESCE(SUM(cache_read_tokens),0), COALESCE(SUM(cache_write_tokens),0), COALESCE(SUM(estimated_usd),0.0), COALESCE(SUM(latency_ms),0) FROM requests WHERE (?1 IS NULL OR ts >= ?1) GROUP BY s ORDER BY s"
        ))?;
        let rows = q.query_map([since], |r| {
            Ok(PluginSetUsage {
                plugin_set: r.get(0)?,
                plugins: vec![],
                requests: u64_at(r, 1)?,
                input_tokens: u64_at(r, 2)?,
                output_tokens: u64_at(r, 3)?,
                cache_read_tokens: u64_at(r, 4)?,
                cache_write_tokens: u64_at(r, 5)?,
                estimated_usd: r.get(6)?,
                latency_ms: u64_at(r, 7)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    if table_exists(&tx, "plugin_sets")? {
        let mut q = tx.prepare("SELECT plugin, version, digest, interface FROM plugin_sets WHERE set_id = ?1 ORDER BY plugin")?;
        for u in out.iter_mut() {
            if let Some(id) = &u.plugin_set {
                u.plugins = q
                    .query_map([id], |r| Ok(PluginSetRow { plugin: r.get(0)?, version: r.get(1)?, digest: r.get(2)?, interface: r.get(3)? }))?
                    .collect::<rusqlite::Result<_>>()?;
            }
        }
    }
    tx.finish()?;
    Ok(out)
}

/// True when `tx` sees a table `name`.
fn table_exists(tx: &rusqlite::Transaction<'_>, name: &str) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)", [name], |r| r.get(0))?)
}

/// The text at column `i`, or the empty name (a foreign name, HC§6.13 (1)) when the value is not valid UTF-8.
pub(crate) fn name_at(r: &rusqlite::Row<'_>, i: usize) -> rusqlite::Result<String> {
    match r.get_ref(i)? {
        rusqlite::types::ValueRef::Text(b) => Ok(std::str::from_utf8(b).map(str::to_owned).unwrap_or_default()),
        _ => Ok(String::new()),
    }
}

/// The calls of `tool_calls`, one row each: the stored `module` and `tool` (a value that is not text is the empty
/// name), whether it failed and its clamped `latency_ms`.
const TOOL_CALLS_SQL: &str = "SELECT CASE WHEN typeof(module) = 'text' THEN module ELSE '' END, CASE WHEN typeof(tool) = 'text' THEN tool ELSE '' END, CASE WHEN ok = 0 THEN 1 ELSE 0 END, MIN(MAX(COALESCE(CAST(latency_ms AS INTEGER), 0), 0), ?3) FROM tool_calls WHERE (?1 IS NULL OR session = ?1) AND (?2 IS NULL OR ts >= ?2)";

/// The call figures of `tool_calls` for `f` (`session`, and `ts >= since`), read through `tx`: one value for each
/// `(module, tool)` after the name mapping (a name that is not valid UTF-8 is the empty name, so two such names are
/// one key and their calls count together). Each `latency_ms` is cast to an integer (NULL, in a foreign table shape,
/// is 0) and clamped to 0 to [`LATENCY_MS_CAP`] (HC§6.13 (1)); the median of an even count is the lower middle value.
/// A missing table gives no value (HC§6.9).
pub fn tool_call_stats_in(tx: &rusqlite::Transaction<'_>, f: &Filter) -> Result<Vec<ToolCallStats>> {
    if !table_exists(tx, "tool_calls")? {
        return Ok(vec![]);
    }
    let mut q = tx.prepare(TOOL_CALLS_SQL)?;
    let mut keys: BTreeMap<(String, String), (u64, Vec<u64>)> = BTreeMap::new();
    let mut rows = q.query(rusqlite::params![f.session, f.since, LATENCY_MS_CAP])?;
    while let Some(r) = rows.next()? {
        let (failed, ms) = (u64_at(r, 2)?, u64_at(r, 3)?);
        let key = keys.entry((name_at(r, 0)?, name_at(r, 1)?)).or_default();
        key.0 += failed;
        key.1.push(ms);
    }
    Ok(keys
        .into_iter()
        .map(|((module, tool), (failed, mut ms))| {
            ms.sort_unstable();
            ToolCallStats { module, tool, calls: ms.len() as u64, failed, median_ms: ms[(ms.len() + 1) / 2 - 1], max_ms: ms[ms.len() - 1] }
        })
        .collect())
}

/// The `Summary` of `f`, read through `tx` (one snapshot).
pub(crate) fn summary_in(tx: &rusqlite::Transaction<'_>, f: &Filter) -> Result<Summary> {
    let p = rusqlite::params![f.session, f.since];
    let mut sum = Summary::default();
    tx.query_row(
        "SELECT count(*), COALESCE(SUM(input_tokens),0), COALESCE(SUM(output_tokens),0), COALESCE(SUM(cache_read_tokens),0), COALESCE(SUM(cache_write_tokens),0), COALESCE(SUM(estimated_usd),0.0), COALESCE(SUM(EXISTS (SELECT 1 FROM json_each(adjustments) WHERE value IN ('context_signal','context_safety','context_compact'))),0), COALESCE(SUM(compaction),0) FROM requests WHERE (?1 IS NULL OR session = ?1) AND (?2 IS NULL OR ts >= ?2)",
        p,
        |r| {
            sum.requests = u64_at(r, 0)?;
            sum.input_tokens = u64_at(r, 1)?;
            sum.output_tokens = u64_at(r, 2)?;
            sum.cache_read_tokens = u64_at(r, 3)?;
            sum.cache_write_tokens = u64_at(r, 4)?;
            sum.estimated_usd = r.get(5)?;
            sum.compaction_signals = u64_at(r, 6)?;
            sum.compactions_observed = u64_at(r, 7)?;
            Ok(())
        },
    )?;
    let denom = sum.input_tokens + sum.cache_read_tokens + sum.cache_write_tokens;
    if denom > 0 {
        sum.cache_read_share = sum.cache_read_tokens as f64 / denom as f64;
    }
    let mut groups = tx.prepare(
        "SELECT COALESCE(role_served,''), model, count(*), SUM(input_tokens), SUM(output_tokens), SUM(cache_read_tokens), SUM(cache_write_tokens), SUM(estimated_usd) FROM requests WHERE (?1 IS NULL OR session = ?1) AND (?2 IS NULL OR ts >= ?2) GROUP BY COALESCE(role_served,''), model ORDER BY 1, 2",
    )?;
    sum.by_role_model = groups
        .query_map(p, |r| {
            Ok(RoleModel {
                role: r.get(0)?,
                model: r.get(1)?,
                requests: u64_at(r, 2)?,
                input_tokens: u64_at(r, 3)?,
                output_tokens: u64_at(r, 4)?,
                cache_read_tokens: u64_at(r, 5)?,
                cache_write_tokens: u64_at(r, 6)?,
                estimated_usd: r.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    sum.bytes_trimmed = tx.query_row(
        "SELECT COALESCE(SUM(MAX(stored_bytes - view_bytes, 0)), 0) FROM trims WHERE (?1 IS NULL OR session = ?1) AND (?2 IS NULL OR ts >= ?2)",
        p,
        |r| u64_at(r, 0),
    )?;
    if table_exists(tx, "work_units")? {
        let mut q = tx.prepare("SELECT guard_events FROM work_units WHERE (?1 IS NULL OR session = ?1) AND (?2 IS NULL OR began_at >= ?2)")?;
        let blobs = q.query_map(p, |r| name_at(r, 0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        for b in blobs {
            // A value that is not a JSON object of counts adds no events (it is `null` in `metric_rows`).
            let m: BTreeMap<String, BTreeMap<String, u64>> = serde_json::from_str(&b).unwrap_or_default();
            for (guard, levels) in m {
                for (level, n) in levels {
                    *sum.guard_events.entry(guard.clone()).or_default().entry(level).or_default() += n;
                }
            }
        }
    }
    Ok(sum)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::StatementStatus::{FullscanStep, Run};

    #[test]
    fn bytes_trimmed_runs_the_indexed_statement() {
        // H§7.4: one indexed SUM per call
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let s = Store { conn, busy_restart: true, full: false };
        for (session, stored, view) in [("A", 1000, 100), ("B", 300, 0), ("C", 50, 0)] {
            s.insert_trim(&TrimRow {
                ts: 1,
                session: session.into(),
                agent_id: None,
                tool: "Bash".into(),
                kind: "head".into(),
                stored_bytes: stored,
                view_bytes: view,
                result_id: None,
                command: None,
                shaper: None,
            })
            .unwrap();
        }
        assert_eq!(s.bytes_trimmed("A").unwrap(), 900);
        let st = s.conn.prepare_cached(BYTES_TRIMMED_SQL).unwrap();
        assert_eq!(st.get_status(Run), 1); // the method ran this exact text, once, through the cache
        assert_eq!(st.get_status(FullscanStep), 0); // by the index, not by a scan
        let mut scan =
            s.conn.prepare("SELECT COALESCE(SUM(MAX(stored_bytes - view_bytes, 0)), 0) FROM trims WHERE (?1 IS NULL OR session = ?1)").unwrap();
        scan.query_row(["A"], |r| r.get::<_, i64>(0)).unwrap();
        assert!(scan.get_status(FullscanStep) > 0); // control: the summary form scans
    }
}
