//! The fault sink of a real session: the table `plugin_faults` of the usage store (PH§6.5, PH§6.8). Each hook process
//! is its own process, so the count that turns a plugin off is the count of the store, not of one process.

use std::path::{Path, PathBuf};
use std::time::Duration;

use zygo_usage::Store;

use crate::faults::{FaultSink, MemoryFaults};
use crate::point::{FaultKind, Point};

/// The longest wait of one store statement on a busy database. A fault write never holds a hook for long.
const BOUND: Duration = Duration::from_millis(250);

/// The [`FaultSink`] on `plugin_faults` for one session.
///
/// A write opens the store with `open_bounded_create`: with no `usage.db` it makes the file with the full schema, so the
/// next hook process reads the count. A read uses `open_bounded` and makes nothing: no file reads as 0. A failed write
/// or read is not an error of the call (a hook always exits 0,
/// PH-C2): the sink then counts in this process only, so three faults in one process still turn the plugin off.
#[derive(Debug)]
pub struct UsageFaults {
    db: PathBuf,
    session: String,
    local: MemoryFaults,
}

impl UsageFaults {
    pub fn new(db: &Path, session: &str) -> UsageFaults {
        UsageFaults { db: db.to_path_buf(), session: session.to_string(), local: MemoryFaults::default() }
    }

    /// The faults of `plugin` in the session, from every process: the store count, or the count of this process
    /// when the store cannot be read and that count is higher.
    pub fn count(&self, plugin: &str) -> u32 {
        let stored = self.store().and_then(|s| s.plugin_fault_count(&self.session, plugin)).unwrap_or(0);
        stored.max(self.local.count(plugin))
    }

    fn store(&self) -> anyhow::Result<Store> {
        Store::open_bounded(&self.db, BOUND)
    }
}

impl FaultSink for UsageFaults {
    fn record(&self, plugin: &str, point: Point, kind: FaultKind) -> u32 {
        let local = self.local.record(plugin, point, kind);
        let stored = Store::open_bounded_create(&self.db, BOUND).and_then(|s| {
            s.add_plugin_fault(&self.session, plugin, point.as_str(), kind.as_str())?;
            s.plugin_fault_count(&self.session, plugin)
        });
        stored.map_or(local, |n| n.max(local))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test] // plugin-host:47: with no usage.db, a fault write makes the store; the next process reads the count
    fn a_fault_with_no_usage_db_reaches_the_next_process() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sub").join("usage.db");
        assert_eq!(UsageFaults::new(&db, "S").count("p"), 0);
        assert!(!db.exists(), "a read made the file");
        assert_eq!(UsageFaults::new(&db, "S").record("p", Point::Hook, FaultKind::Trap), 1);
        assert_eq!(UsageFaults::new(&db, "S").record("p", Point::Hook, FaultKind::Trap), 2);
        assert_eq!(UsageFaults::new(&db, "S").count("p"), 2);
    }
}
