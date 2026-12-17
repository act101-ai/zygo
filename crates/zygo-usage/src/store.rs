use std::{
    path::Path,
    time::{Duration, Instant},
};

use anyhow::{anyhow, Result};
use rusqlite::{named_params, Connection, ErrorCode, OpenFlags, Transaction, TransactionBehavior};

use crate::schema::*;

pub struct Store {
    pub(crate) conn: Connection,
    /// False only for [`Store::open_bounded_total`]: its busy wait has one bound for the connection ([`BusyWait::total`]).
    pub(crate) busy_restart: bool,
    /// True only for the full open ([`Store::open`]): it may add a column that a table lost (PH§6.8).
    pub(crate) full: bool,
}

const INSERT_REQUEST: &str = "INSERT INTO requests (ts, session, token_label, agent, agent_version, agent_id, agent_type, request_class, compaction, route, role_requested, role_served, model, provider, profile, passthrough, status, latency_ms, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, estimated_usd, adjustments, redactions, repo, work_item, plugin_set) VALUES (:ts, :session, :token_label, :agent, :agent_version, :agent_id, :agent_type, :request_class, :compaction, :route, :role_requested, :role_served, :model, :provider, :profile, :passthrough, :status, :latency_ms, :input_tokens, :output_tokens, :cache_read_tokens, :cache_write_tokens, :estimated_usd, :adjustments, :redactions, :repo, :work_item, :plugin_set)";
/// [`INSERT_REQUEST`] without `plugin_set`: for a `requests` table that no new full open has touched yet (PH§6.8).
const INSERT_REQUEST_OLD: &str = "INSERT INTO requests (ts, session, token_label, agent, agent_version, agent_id, agent_type, request_class, compaction, route, role_requested, role_served, model, provider, profile, passthrough, status, latency_ms, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, estimated_usd, adjustments, redactions, repo, work_item) VALUES (:ts, :session, :token_label, :agent, :agent_version, :agent_id, :agent_type, :request_class, :compaction, :route, :role_requested, :role_served, :model, :provider, :profile, :passthrough, :status, :latency_ms, :input_tokens, :output_tokens, :cache_read_tokens, :cache_write_tokens, :estimated_usd, :adjustments, :redactions, :repo, :work_item)";

const INSERT_TRIM: &str = "INSERT INTO trims (ts, session, agent_id, tool, kind, stored_bytes, view_bytes, result_id, command, shaper) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)";
const INSERT_TRIM_SEVEN: &str = "INSERT INTO trims (ts, session, agent_id, tool, kind, stored_bytes, view_bytes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)";

/// The request insert on `conn`: [`INSERT_REQUEST`]. When `requests` has no `plugin_set` column, a `full` store (the
/// full open) adds the column and keeps the set id; any other store uses [`INSERT_REQUEST_OLD`] and the row is kept
/// without its set (O§6.5 item 3).
fn prepare_insert_request(conn: &Connection, full: bool) -> Result<rusqlite::CachedStatement<'_>> {
    match conn.prepare_cached(INSERT_REQUEST) {
        Ok(st) => Ok(st),
        Err(e) if sqlite_message(&e).is_some_and(|m| m == "table requests has no column named plugin_set") => {
            if full {
                add_column(conn, "requests", "plugin_set", "TEXT")?;
                Ok(conn.prepare_cached(INSERT_REQUEST)?)
            } else {
                Ok(conn.prepare_cached(INSERT_REQUEST_OLD)?)
            }
        }
        Err(e) => Err(e.into()),
    }
}

/// One `requests` row on `conn` (a connection or an open transaction). A `full` store that finds `plugin_set` missing,
/// at the prepare or at the run (a statement that was prepared before another process dropped the column), adds it
/// once and writes the row again with its set.
fn insert_row(conn: &Connection, full: bool, r: &RequestRow) -> Result<()> {
    let missing = |e: &anyhow::Error| {
        e.downcast_ref::<rusqlite::Error>().and_then(sqlite_message).is_some_and(|m| m == "table requests has no column named plugin_set")
    };
    match bind_request(&mut *prepare_insert_request(conn, full)?, r) {
        Err(e) if full && missing(&e) => {
            add_column(conn, "requests", "plugin_set", "TEXT")?;
            bind_request(&mut *prepare_insert_request(conn, full)?, r)
        }
        done => done,
    }
}

fn bind_request(stmt: &mut rusqlite::Statement<'_>, r: &RequestRow) -> Result<()> {
    if !r.estimated_usd.is_finite() {
        return Err(anyhow!("estimated_usd is not finite: {}", r.estimated_usd));
    }
    let (latency_ms, input_tokens, output_tokens) = (i64::try_from(r.latency_ms)?, i64::try_from(r.input_tokens)?, i64::try_from(r.output_tokens)?);
    let (cache_read_tokens, cache_write_tokens) = (i64::try_from(r.cache_read_tokens)?, i64::try_from(r.cache_write_tokens)?);
    let (adjustments, redactions) = (serde_json::to_string(&r.adjustments)?, serde_json::to_string(&r.redactions)?);
    let mut params: Vec<(&str, &dyn rusqlite::ToSql)> = named_params! {
        ":ts": r.ts,
        ":session": r.session,
        ":token_label": r.token_label,
        ":agent": r.agent,
        ":agent_version": r.agent_version,
        ":agent_id": r.agent_id,
        ":agent_type": r.agent_type,
        ":request_class": r.request_class,
        ":compaction": r.compaction,
        ":route": r.route,
        ":role_requested": r.role_requested,
        ":role_served": r.role_served,
        ":model": r.model,
        ":provider": r.provider,
        ":profile": r.profile,
        ":passthrough": r.passthrough,
        ":status": r.status,
        ":latency_ms": latency_ms,
        ":input_tokens": input_tokens,
        ":output_tokens": output_tokens,
        ":cache_read_tokens": cache_read_tokens,
        ":cache_write_tokens": cache_write_tokens,
        ":estimated_usd": r.estimated_usd,
        ":adjustments": adjustments,
        ":redactions": redactions,
        ":repo": r.repo,
        ":work_item": r.work_item,
    }
    .to_vec();
    if stmt.parameter_index(":plugin_set")?.is_some() {
        params.push((":plugin_set", &r.plugin_set));
    }
    stmt.execute(params.as_slice())?;
    Ok(())
}

/// One `upstream_errors` row on `conn` (a connection or an open transaction).
fn insert_error(conn: &Connection, e: &UpstreamErrorRow) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO upstream_errors (ts, session, request_class, model, status, error_type, error_message) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?
    .execute(rusqlite::params![e.ts, e.session, e.request_class, e.model, e.status, e.error_type, e.error_message])?;
    Ok(())
}

/// The schema version this build writes to `PRAGMA user_version`.
pub const SCHEMA_VERSION: i64 = 1;

/// The longest wait, in elapsed time, on a busy usage database: in total for one trim-hook call, and for each
/// statement of the MCP server's read-back write (O§7.11, O-C10).
pub const HOOK_DB_BOUND: Duration = Duration::from_millis(100);

/// The sleep of the bounded open's busy handler at each busy count, the last one repeated (O§7.11: a mechanic, not a
/// contract; SQLite's first seven delays).
const BUSY_SLEEPS_MS: [u64; 7] = [1, 2, 5, 10, 15, 20, 25];

/// The bounded open's busy handler state (O§7.11, O-C10): the bound and the instant of the first busy call of the
/// current lock cycle. SQLite's own busy timeout adds up requested sleeps, not elapsed time (OS-38).
#[doc(hidden)]
pub struct BusyWait {
    bound: Duration,
    start: Option<Instant>,
    /// True: the clock restarts at each busy count 0 (one bound for each statement); false: one bound for the connection.
    restart: bool,
}

impl BusyWait {
    /// For each statement: the clock restarts at each busy count 0.
    pub fn new(bound: Duration) -> BusyWait {
        BusyWait { bound, start: None, restart: true }
    }

    /// For one call: the clock starts at the first busy call and never restarts.
    pub fn total(bound: Duration) -> BusyWait {
        BusyWait { bound, start: None, restart: false }
    }

    /// The busy call `count` of a lock cycle at `now`: `Some(sleep)` retries after `sleep`, `None` gives up. With `new`,
    /// the clock restarts at each busy count 0, which SQLite passes at the first busy call of each step; with `total`, it
    /// starts at the first busy call and never restarts. With `new`, a busy
    /// call during a prepare can carry the previous step's count and keep its start; it then gives up sooner, never later
    /// than the bound. No sleep passes the bound.
    pub fn next(&mut self, count: i32, now: Instant) -> Option<Duration> {
        if count == 0 && self.restart {
            self.start = Some(now);
        }
        let start = *self.start.get_or_insert(now);
        let left = self.bound.checked_sub(now.saturating_duration_since(start)).filter(|d| !d.is_zero())?;
        let i = usize::try_from(count).unwrap_or(0).min(BUSY_SLEEPS_MS.len() - 1);
        Some(Duration::from_millis(BUSY_SLEEPS_MS[i]).min(left))
    }
}

/// The columns the full open adds to an older table, by table, in order: `trims` (O§6.5 item 3), `requests` and
/// `plugin_faults` (PH§6.8).
const ADDED_COLUMNS: [(&str, &str, &str); 6] = [
    ("trims", "result_id", "TEXT"),
    ("trims", "command", "TEXT"),
    ("trims", "shaper", "TEXT"),
    ("requests", "plugin_set", "TEXT"),
    ("plugin_faults", "ts", "INTEGER"),
    ("plugin_sets", "ts", "INTEGER"),
];
/// The tables of [`ADDED_COLUMNS`], in order.
const ADDED_COLUMN_TABLES: [&str; 4] = ["trims", "requests", "plugin_faults", "plugin_sets"];
/// The database paths whose added columns this process has checked (O§6.5 item 3: one time per process).
static TRIM_COLUMNS_CHECKED: std::sync::Mutex<std::collections::BTreeSet<std::path::PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// The message of an SQLite failure, when there is one.
fn sqlite_message(e: &rusqlite::Error) -> Option<&str> {
    match e {
        rusqlite::Error::SqliteFailure(_, Some(m)) => Some(m),
        _ => None,
    }
}

/// True when `PRAGMA table_xinfo(table)` lists `column` (`table_info` hides generated columns).
pub(crate) fn has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    let have: Vec<String> = conn.prepare(&format!("PRAGMA table_xinfo({table})"))?.query_map([], |r| r.get(1))?.collect::<rusqlite::Result<_>>()?;
    Ok(have.iter().any(|h| h == column))
}

/// The [`ADDED_COLUMNS`] entries of `table` that `PRAGMA table_xinfo(table)` lacks, plus each name in `report_missing`
/// (the O§16 item 15 seam), in order.
fn missing_columns(conn: &Connection, table: &str, report_missing: &[&str]) -> rusqlite::Result<Vec<(&'static str, &'static str)>> {
    let have: Vec<String> = conn.prepare(&format!("PRAGMA table_xinfo({table})"))?.query_map([], |r| r.get(1))?.collect::<rusqlite::Result<_>>()?;
    Ok(ADDED_COLUMNS
        .into_iter()
        .filter(|(t, name, _)| *t == table && (!have.iter().any(|h| h == name) || report_missing.contains(name)))
        .map(|(_, name, ty)| (name, ty))
        .collect())
}

#[cfg(test)]
fn missing_trim_columns(conn: &Connection, report_missing: &[&str]) -> rusqlite::Result<Vec<(&'static str, &'static str)>> {
    missing_columns(conn, "trims", report_missing)
}

/// Adds one column. "duplicate column name" means another process added it first: success.
fn add_column(conn: &Connection, table: &str, name: &str, ty: &str) -> rusqlite::Result<()> {
    match conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {name} {ty}")) {
        Err(e) if !sqlite_message(&e).is_some_and(|m| m.starts_with("duplicate column name")) => Err(e),
        _ => Ok(()),
    }
}

/// Adds each column of `missing_columns`, table by table, then dates each `plugin_faults` row that has no `ts`: with
/// the `ts` of its session's `plugin_sessions` row, else with `now`; and each `plugin_sets` row that has no `ts`: with
/// the earliest `ts` of a `plugin_sessions` row that names the set, else with `now`. A second call changes nothing.
fn add_columns(conn: &Connection, report_missing: &[&str], now: i64) -> rusqlite::Result<()> {
    for table in ADDED_COLUMN_TABLES {
        for (name, ty) in missing_columns(conn, table, report_missing)? {
            add_column(conn, table, name, ty)?;
        }
    }
    conn.execute(
        "UPDATE plugin_faults SET ts = COALESCE((SELECT s.ts FROM plugin_sessions s WHERE s.session = plugin_faults.session), ?1) WHERE ts IS NULL",
        [now],
    )?;
    conn.execute(
        "UPDATE plugin_sets SET ts = COALESCE((SELECT MIN(s.ts) FROM plugin_sessions s WHERE s.plugin_set = plugin_sets.set_id), ?1) WHERE ts IS NULL",
        [now],
    )?;
    Ok(())
}

const VERDICTS: [&str; 3] = ["keep", "discard", "rework"];

fn is_busy(e: &rusqlite::Error) -> bool {
    matches!(e.sqlite_error_code(), Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked))
}

impl Store {
    /// The full open: creates the file and the schema, and adds each missing `trims` and `requests` column one time per
    /// process for this path (O§6.5 item 3, PH§6.8). The trim hook and the MCP server's read-back write do not use it; they use
    /// [`Store::open_bounded_total`] and [`Store::open_bounded`] (O§7.11).
    pub fn open(path: &Path) -> Result<Store> {
        let checked = TRIM_COLUMNS_CHECKED.lock().unwrap_or_else(|e| e.into_inner()).contains(path);
        Store::open_full(path, if checked { None } else { Some(&[] as &[&str]) })
    }

    /// `open`, with the column check always run and each name of `report_missing` treated as missing (O§16 item 15).
    #[doc(hidden)]
    pub fn open_with_column_check(path: &Path, report_missing: &[&str]) -> Result<Store> {
        Store::open_full(path, Some(report_missing))
    }

    fn open_full(path: &Path, column_check: Option<&[&str]>) -> Result<Store> {
        prepare_private_db(path)?;
        let mut conn = Connection::open(path)?;
        harden_db_files(path);
        conn.busy_timeout(Duration::from_secs(5))?;
        let start = Instant::now();
        loop {
            let attempt = (|| -> rusqlite::Result<i64> {
                let mode: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
                if mode != "wal" {
                    return Err(rusqlite::Error::InvalidParameterName(format!("journal_mode is {mode}")));
                }
                let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
                if version > SCHEMA_VERSION {
                    return Ok(version);
                }
                // Every full open runs the idempotent schema, so a table added after version 1 is created. The schema and the version are one transaction, and the version is read again in the lock: a bounded create
                // never sees the tables with version 0.
                let tx = Transaction::new(&mut conn, TransactionBehavior::Immediate)?;
                let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
                if version > SCHEMA_VERSION {
                    return Ok(version);
                }
                tx.execute_batch(SCHEMA)?;
                if let Some(report_missing) = column_check {
                    add_columns(&tx, report_missing, time::OffsetDateTime::now_utc().unix_timestamp())?;
                }
                if version < SCHEMA_VERSION {
                    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
                }
                tx.commit()?;
                Ok(SCHEMA_VERSION)
            })();
            match attempt {
                Ok(version) if version > SCHEMA_VERSION => {
                    return Err(anyhow!("usage database schema version {version} is newer than supported version {SCHEMA_VERSION}"));
                }
                Ok(_) => break,
                Err(e) if is_busy(&e) && start.elapsed() < Duration::from_secs(5) => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => return Err(e.into()),
            }
        }
        if column_check.is_some() {
            TRIM_COLUMNS_CHECKED.lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_path_buf());
        }
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        harden_db_files(path);
        Ok(Store { conn, busy_restart: true, full: true })
    }

    /// Truncates the WAL and compacts the SQLite file in place, preserving private file permissions.
    pub fn vacuum(path: &Path) -> Result<()> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")?;
        harden_db_files(path);
        Ok(())
    }

    /// For readers on a short deadline (the status line): no directory or file is created, no migration, no busy
    /// wait. A database of another schema version is an error.
    pub fn open_read_only(path: &Path) -> Result<Store> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.busy_timeout(Duration::ZERO)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version != SCHEMA_VERSION {
            return Err(anyhow!("usage database schema version {version} is not {SCHEMA_VERSION}"));
        }
        Ok(Store { conn, busy_restart: true, full: false })
    }

    /// The bounded open of the MCP server's read-back write (O§7.11): each statement waits at most
    /// `bound` of elapsed time on a busy database (its own busy handler, [`BusyWait`], not SQLite's busy timeout), with no retry loop
    /// (SQLite's own WAL-read retry is not governed by the busy handler). No database file,
    /// directory, schema or column is created (O§6.5 item 3), so the open takes no write lock; SQLite may create the `-wal`
    /// and `-shm` side files of an existing WAL database on first read. A database of another schema version is an error.
    pub fn open_bounded(path: &Path, bound: Duration) -> Result<Store> {
        Store::open_with_wait(path, BusyWait::new(bound))
    }

    /// The bounded open of the trim hook (O§7.11, O-C10): as [`Store::open_bounded`], but the total wait of all statements
    /// on the connection is at most `bound` of elapsed time from the first busy call ([`BusyWait::total`]). For a store that
    /// lives for one call.
    pub fn open_bounded_total(path: &Path, bound: Duration) -> Result<Store> {
        Store::open_with_wait(path, BusyWait::total(bound))
    }

    /// As [`Store::open_bounded`], but a missing file, and an existing file with `user_version` 0 that holds no tables
    /// (as a create leaves it), get the full schema, under the same bound (no retry loop): the open of a fault write,
    /// which must reach the count of the next process (PH§6.5). The schema and the version are written in one
    /// `BEGIN IMMEDIATE` transaction that reads the version again in the lock, so a second opener waits, then reads
    /// version 1. A version-0 file with tables is an error and nothing is written to it. A file of another version is
    /// opened as `open_bounded` opens it. A read of the count uses `open_bounded`. The switch to WAL gets no busy wait: when a
    /// writer holds the file, the bounded create skips the busy failure of the switch, and the file stays in rollback-journal mode
    /// until a full open sets WAL.
    pub fn open_bounded_create(path: &Path, bound: Duration) -> Result<Store> {
        prepare_private_db(path)?;
        let mut conn = Connection::open(path)?;
        harden_db_files(path);
        let mut wait = BusyWait::new(bound);
        conn.busy_handler(Some(move |count: i32| match wait.next(count, Instant::now()) {
            Some(sleep) => {
                std::thread::sleep(sleep);
                true
            }
            None => false,
        }))?;
        // The version and the table count in one statement, so one read snapshot: two reads could see version 0, then the
        // tables of a full open that committed between them.
        let (version, tables): (i64, i64) =
            conn.query_row("SELECT (SELECT user_version FROM pragma_user_version), (SELECT count(*) FROM sqlite_master)", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        if version == 0 {
            if tables > 0 {
                return Err(anyhow!("usage database schema version 0 is not {SCHEMA_VERSION}"));
            }
            // SQLite does not call the busy handler for the lock of a switch to WAL: a writer that holds the file makes the
            // switch fail at once. The lock below waits under the handler; a file whose switch was busy stays in its journal mode until a full open sets WAL.
            match conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0)) {
                Ok(mode) if mode != "wal" => return Err(anyhow!("journal_mode is {mode}")),
                Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::DatabaseBusy => {}
                Err(e) => return Err(e.into()),
                Ok(_) => {}
            }
            let tx = Transaction::new(&mut conn, TransactionBehavior::Immediate)?;
            let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            if version == 0 {
                if table_count(&tx)? > 0 {
                    return Err(anyhow!("usage database schema version 0 is not {SCHEMA_VERSION}"));
                }
                tx.execute_batch(SCHEMA)?;
                tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            tx.commit()?;
        }
        drop(conn);
        Store::open_bounded(path, bound)
    }

    fn open_with_wait(path: &Path, mut wait: BusyWait) -> Result<Store> {
        let busy_restart = wait.restart;
        let mut conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.busy_handler(Some(move |count: i32| match wait.next(count, Instant::now()) {
            Some(sleep) => {
                std::thread::sleep(sleep);
                true
            }
            None => false,
        }))?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version != SCHEMA_VERSION {
            return Err(anyhow!("usage database schema version {version} is not {SCHEMA_VERSION}"));
        }
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Ok(Store { conn, busy_restart, full: false })
    }

    /// True when the busy wait's clock restarts at each step ([`BusyWait::new`]); false for one bound on the connection.
    #[doc(hidden)]
    pub fn busy_wait_restarts(&self) -> bool {
        self.busy_restart
    }

    #[doc(hidden)]
    pub fn busy_timeout_ms(&self) -> Result<i64> {
        Ok(self.conn.query_row("PRAGMA busy_timeout", [], |r| r.get(0))?)
    }

    pub fn insert_request(&self, r: &RequestRow) -> Result<()> {
        insert_row(&self.conn, self.full, r)
    }

    /// One `upstream_errors` row (§14, FIX-10).
    pub fn insert_upstream_error(&self, row: &UpstreamErrorRow) -> Result<()> {
        insert_error(&self.conn, row)
    }

    /// The request row and its `upstream_errors` row in one `BEGIN IMMEDIATE` transaction: both or neither (FIX-10 M3).
    pub fn insert_request_and_error(&self, r: &RequestRow, e: &UpstreamErrorRow) -> Result<()> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        insert_row(&tx, self.full, r)?;
        insert_error(&tx, e)?;
        tx.commit()?;
        Ok(())
    }

    /// The `upstream_errors` rows of `session`, by `ts`, then insertion order.
    pub fn upstream_errors(&self, session: &str) -> Result<Vec<UpstreamErrorRow>> {
        let mut q = self.conn.prepare(
            "SELECT ts, session, request_class, model, status, error_type, error_message FROM upstream_errors WHERE session = ?1 ORDER BY ts, rowid",
        )?;
        let rows = q.query_map([session], |r| {
            Ok(UpstreamErrorRow {
                ts: r.get(0)?,
                session: r.get(1)?,
                request_class: r.get(2)?,
                model: r.get(3)?,
                status: r.get(4)?,
                error_type: r.get(5)?,
                error_message: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Serve-mode replay: inserts every row in one `BEGIN IMMEDIATE` transaction, or none
    /// when the session already has any `requests` row. All rows must share one session.
    /// Returns the number of rows inserted.
    pub fn insert_requests(&self, rows: &[RequestRow]) -> Result<usize> {
        let Some(first) = rows.first() else { return Ok(0) };
        if let Some(r) = rows.iter().find(|r| r.session != first.session) {
            return Err(anyhow!("insert_requests: rows span sessions {:?} and {:?}", first.session, r.session));
        }
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let stored: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM requests WHERE session = ?1)", [&first.session], |r| r.get(0))?;
        if stored {
            return Ok(0);
        }
        for r in rows {
            insert_row(&tx, self.full, r)?;
        }
        tx.commit()?;
        Ok(rows.len())
    }

    /// A serve session whose server rows are not (all) local yet; `zygo usage --sync` retries it (§14).
    pub fn mark_sync_pending(&self, session: &str) -> Result<()> {
        self.conn.execute("INSERT OR IGNORE INTO sync_pending (session) VALUES (?1)", [session])?;
        Ok(())
    }

    pub fn clear_sync_pending(&self, session: &str) -> Result<()> {
        self.conn.execute("DELETE FROM sync_pending WHERE session = ?1", [session])?;
        Ok(())
    }

    /// `zygo usage --sync`: the session's rows become `rows` (delete, then insert, in one `BEGIN IMMEDIATE`); every row
    /// must carry `session`.
    pub fn replace_requests(&self, session: &str, rows: &[RequestRow]) -> Result<usize> {
        if let Some(r) = rows.iter().find(|r| r.session != session) {
            return Err(anyhow!("replace_requests: a row of session {:?} for session {session:?}", r.session));
        }
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM requests WHERE session = ?1", [session])?;
        tx.execute("DELETE FROM upstream_errors WHERE session = ?1", [session])?;
        for r in rows {
            insert_row(&tx, self.full, r)?;
        }
        tx.commit()?;
        Ok(rows.len())
    }

    /// Ten columns; on a table without the new columns, the seven old ones (O§6.5 item 4).
    pub fn insert_trim(&self, t: &TrimRow) -> Result<()> {
        let (stored, view) = (i64::try_from(t.stored_bytes)?, i64::try_from(t.view_bytes)?);
        match self.conn.prepare_cached(INSERT_TRIM) {
            Ok(mut st) => {
                st.execute(rusqlite::params![t.ts, t.session, t.agent_id, t.tool, t.kind, stored, view, t.result_id, t.command, t.shaper])?;
            }
            // O§6.5 item 4: a table no new full open has touched yet. Only a missing column falls back.
            Err(e) if sqlite_message(&e).is_some_and(|m| m.starts_with("table trims has no column named ") || m.starts_with("no such column")) => {
                self.conn.prepare_cached(INSERT_TRIM_SEVEN)?.execute(rusqlite::params![t.ts, t.session, t.agent_id, t.tool, t.kind, stored, view])?;
            }
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    /// One `readbacks` row (O§6.4). The MCP server writes it through the bounded open (OS-5).
    pub fn insert_readback(&self, r: &ReadbackRow) -> Result<()> {
        self.conn
            .prepare_cached("INSERT INTO readbacks (ts, session, read_in, result_id, tool, bytes) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?
            .execute(rusqlite::params![r.ts, r.session, r.read_in, r.result_id, r.tool, i64::try_from(r.bytes)?])?;
        Ok(())
    }

    /// One `untrimmed` observation row (D11). The trim hook writes it through the bounded open; on a store without
    /// the table (before a full open has created it), the write is an error and makes no table.
    pub fn insert_untrimmed(&self, row: &UntrimmedRow) -> Result<()> {
        let bytes = i64::try_from(row.bytes)?;
        self.conn
            .prepare_cached("INSERT INTO untrimmed (ts, session, agent_id, tool, kind, command, bytes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?
            .execute(rusqlite::params![row.ts, row.session, row.agent_id, row.tool, row.kind, row.command, bytes])?;
        Ok(())
    }

    /// One `tool_calls` row (HC§6.9). The MCP server writes it through the bounded open; on a store without the table
    /// (before the launcher's full open), the write is an error and makes no table.
    pub fn insert_tool_call(&self, r: &ToolCallRow) -> Result<()> {
        self.conn
            .prepare_cached("INSERT INTO tool_calls (ts, session, module, tool, ok, latency_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?
            .execute(rusqlite::params![r.ts, r.session, r.module, r.tool, r.ok, r.latency_ms])?;
        Ok(())
    }

    pub fn insert_work_unit(&self, u: &WorkUnitRow) -> Result<()> {
        if let Some(v) = u.verdict.as_deref().filter(|v| !VERDICTS.contains(v)) {
            return Err(anyhow!("invalid verdict {v:?}: expected keep, discard or rework"));
        }
        self.conn.prepare_cached(
            "INSERT INTO work_units (unit, round, session, agent_id, agent_type, began_at, ended_at, tool_calls, failed_calls, check_ran, check_passed, guard_events, levels, verdict) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14) ON CONFLICT(session, agent_id, unit, round, began_at) DO UPDATE SET agent_type = excluded.agent_type, ended_at = excluded.ended_at, tool_calls = excluded.tool_calls, failed_calls = excluded.failed_calls, check_ran = excluded.check_ran, check_passed = excluded.check_passed, guard_events = excluded.guard_events, levels = excluded.levels, verdict = COALESCE(excluded.verdict, work_units.verdict)",
        )?.execute(rusqlite::params![
            u.unit,
            u.round,
            u.session,
            u.agent_id,
            u.agent_type,
            u.began_at,
            u.ended_at,
            u.tool_calls,
            u.failed_calls,
            u.check_ran,
            u.check_passed,
            serde_json::to_string(&u.guard_events)?,
            serde_json::to_string(&u.levels)?,
            u.verdict,
        ])?;
        Ok(())
    }

    pub fn prune(&self, retain_days: u32) -> Result<()> {
        self.prune_at(retain_days, time::OffsetDateTime::now_utc().unix_timestamp())
    }

    /// `prune` with `now` (Unix seconds) in place of the clock read: the test seam of the boundary (HC-C5).
    #[doc(hidden)]
    pub fn prune_at(&self, retain_days: u32, now: i64) -> Result<()> {
        if retain_days == 0 {
            return Ok(());
        }
        let cutoff = now - i64::from(retain_days) * 86_400;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM requests WHERE ts < ?1", [cutoff])?;
        tx.execute("DELETE FROM upstream_errors WHERE ts < ?1", [cutoff])?;
        tx.execute("DELETE FROM trims WHERE ts < ?1", [cutoff])?;
        tx.execute("DELETE FROM readbacks WHERE ts < ?1", [cutoff])?;
        if crate::savings::has_table(&tx, "untrimmed")? {
            tx.execute("DELETE FROM untrimmed WHERE ts < ?1", [cutoff])?;
        }
        tx.execute("DELETE FROM tool_calls WHERE ts < ?1", [cutoff])?;
        tx.execute("DELETE FROM work_units WHERE began_at < ?1", [cutoff])?;
        // The plugin tables (PH§6.8). A fault row with no `ts` (a table that no full open has dated) is kept.
        if has_column(&tx, "plugin_faults", "ts")? {
            tx.execute("DELETE FROM plugin_faults WHERE ts < ?1", [cutoff])?;
        }
        tx.execute("DELETE FROM plugin_sessions WHERE ts < ?1", [cutoff])?;
        let named_by_requests = if has_column(&tx, "requests", "plugin_set")? {
            " AND set_id NOT IN (SELECT plugin_set FROM requests WHERE plugin_set IS NOT NULL)"
        } else {
            ""
        };
        // A set younger than the cutoff stays: its `plugin_sessions` row may not be written yet. A set with no `ts` stays.
        if has_column(&tx, "plugin_sets", "ts")? {
            tx.execute(
                &format!("DELETE FROM plugin_sets WHERE ts < ?1 AND set_id NOT IN (SELECT plugin_set FROM plugin_sessions){named_by_requests}"),
                [cutoff],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Writes the rows of a plugin set (PH§6.8) and returns its [`plugin_set_id`]. Idempotent: a set already stored adds
    /// no row. A set that names one plugin twice is an error and writes nothing.
    pub fn insert_plugin_set(&self, rows: &[PluginSetRow]) -> Result<String> {
        let mut names: Vec<&str> = rows.iter().map(|r| r.plugin.as_str()).collect();
        names.sort_unstable();
        if let Some(w) = names.windows(2).find(|w| w[0] == w[1]) {
            return Err(anyhow!("plugin set names plugin {:?} twice", w[0]));
        }
        let id = plugin_set_id(rows);
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        // The write dates the set, also a set that is stored already: the prune keeps a set younger than its cutoff, so
        // a set that waits for its `plugin_sessions` row is never deleted (a table with no `ts` is written without it).
        match tx.prepare_cached("INSERT OR IGNORE INTO plugin_sets (set_id, plugin, version, digest, interface, ts) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")
        {
            Ok(mut st) => {
                for r in rows {
                    st.execute(rusqlite::params![id, r.plugin, r.version, r.digest, r.interface, now])?;
                }
                drop(st);
                tx.execute("UPDATE plugin_sets SET ts = ?2 WHERE set_id = ?1", rusqlite::params![id, now])?;
            }
            Err(e) if sqlite_message(&e).is_some_and(|m| m == "table plugin_sets has no column named ts") => {
                let mut st =
                    tx.prepare_cached("INSERT OR IGNORE INTO plugin_sets (set_id, plugin, version, digest, interface) VALUES (?1, ?2, ?3, ?4, ?5)")?;
                for r in rows {
                    st.execute(rusqlite::params![id, r.plugin, r.version, r.digest, r.interface])?;
                }
            }
            Err(e) => return Err(e.into()),
        }
        tx.commit()?;
        Ok(id)
    }

    /// The rows of the plugin set `set_id`, by plugin name; no row for an unknown id.
    pub fn plugin_set(&self, set_id: &str) -> Result<Vec<PluginSetRow>> {
        let mut q = self.conn.prepare_cached("SELECT plugin, version, digest, interface FROM plugin_sets WHERE set_id = ?1 ORDER BY plugin")?;
        let rows = q.query_map([set_id], |r| Ok(PluginSetRow { plugin: r.get(0)?, version: r.get(1)?, digest: r.get(2)?, interface: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The session record of the plugin set (PH§6.8, D27): one row for each session; a second write replaces the first.
    pub fn insert_plugin_session(&self, session: &str, set_id: &str, ts: i64) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO plugin_sessions (session, plugin_set, ts) VALUES (?1, ?2, ?3) ON CONFLICT(session) DO UPDATE SET plugin_set = excluded.plugin_set, ts = excluded.ts",
            )?
            .execute(rusqlite::params![session, set_id, ts])?;
        Ok(())
    }

    /// The plugin set id recorded for `session`, if any.
    pub fn plugin_session(&self, session: &str) -> Result<Option<String>> {
        use rusqlite::OptionalExtension;
        Ok(self.conn.prepare_cached("SELECT plugin_set FROM plugin_sessions WHERE session = ?1")?.query_row([session], |r| r.get(0)).optional()?)
    }

    /// Adds one fault of `plugin` at extension point `point` with `kind` (trap, deadline, memory) in `session` (PH§6.5,
    /// PH§6.8) and returns the count after the add.
    pub fn add_plugin_fault(&self, session: &str, plugin: &str, point: &str, kind: &str) -> Result<u32> {
        self.add_plugin_fault_at(session, plugin, point, kind, time::OffsetDateTime::now_utc().unix_timestamp())
    }

    /// [`Store::add_plugin_fault`] with `now` (Unix seconds) in place of the clock read: the `ts` of the row. On a
    /// table that has no `ts` yet (no full open has upgraded it), the fault is kept without `ts`; the next full open
    /// dates the row.
    #[doc(hidden)]
    pub fn add_plugin_fault_at(&self, session: &str, plugin: &str, point: &str, kind: &str, now: i64) -> Result<u32> {
        const WITH_TS: &str = "INSERT INTO plugin_faults (session, plugin, point, kind, count, ts) VALUES (?1, ?2, ?3, ?4, 1, ?5) ON CONFLICT(session, plugin, point, kind) DO UPDATE SET count = count + 1, ts = excluded.ts RETURNING count";
        const NO_TS: &str = "INSERT INTO plugin_faults (session, plugin, point, kind, count) VALUES (?1, ?2, ?3, ?4, 1) ON CONFLICT(session, plugin, point, kind) DO UPDATE SET count = count + 1 RETURNING count";
        match self.conn.prepare_cached(WITH_TS) {
            Ok(mut st) => Ok(st.query_row(rusqlite::params![session, plugin, point, kind, now], |r| r.get(0))?),
            Err(e) if sqlite_message(&e).is_some_and(|m| m == "table plugin_faults has no column named ts") => {
                Ok(self.conn.prepare_cached(NO_TS)?.query_row(rusqlite::params![session, plugin, point, kind], |r| r.get(0))?)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// The faults of `plugin` in `session`, over every point and kind (PH§6.5): the count that turns it off.
    pub fn plugin_fault_count(&self, session: &str, plugin: &str) -> Result<u32> {
        Ok(self
            .conn
            .prepare_cached("SELECT COALESCE(SUM(count), 0) FROM plugin_faults WHERE session = ?1 AND plugin = ?2")?
            .query_row(rusqlite::params![session, plugin], |r| r.get(0))?)
    }

    /// Records the verdict on every row of the unit and round (all agents).
    /// Returns true when at least one row changed.
    pub fn set_verdict(&self, session: &str, unit: &str, round: u32, verdict: &str) -> Result<bool> {
        if !VERDICTS.contains(&verdict) {
            return Err(anyhow!("invalid verdict {verdict:?}: expected keep, discard or rework"));
        }
        let n = self.conn.execute(
            "UPDATE work_units SET verdict = ?1 WHERE session = ?2 AND unit = ?3 AND round = ?4",
            rusqlite::params![verdict, session, unit, round],
        )?;
        Ok(n > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test] // review round 1 F3: `PRAGMA table_info` hides a generated column; the check must still see it
    fn readbacks_schema_missing_columns_see_generated_column() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE trims (ts INTEGER NOT NULL, result_id TEXT, command TEXT, shaper TEXT GENERATED ALWAYS AS ('x') VIRTUAL)")
            .unwrap();
        assert_eq!(missing_trim_columns(&conn, &[]).unwrap(), []);
        assert_eq!(missing_trim_columns(&conn, &["shaper"]).unwrap(), [("shaper", "TEXT")]);
    }
}

fn prepare_private_db(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let mut b = std::fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(parent)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        if !path.exists() {
            let _ = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path);
        }
    }
    Ok(())
}

fn harden_db_files(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::Permissions::from_mode(0o600);
        let _ = std::fs::set_permissions(path, mode.clone());
        let mut wal = path.as_os_str().to_os_string();
        wal.push("-wal");
        let _ = std::fs::set_permissions(Path::new(&wal), mode.clone());
        let mut shm = path.as_os_str().to_os_string();
        shm.push("-shm");
        let _ = std::fs::set_permissions(Path::new(&shm), mode);
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn table_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))?)
}
