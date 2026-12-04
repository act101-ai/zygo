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
/// The store is opened with the bounded open, which creates no table: on a database that the launcher's full open
/// has not yet upgraded, a write fails. A failed write or read is not an error of the call (a hook always exits 0,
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
        let stored = self.store().and_then(|s| {
            s.add_plugin_fault(&self.session, plugin, point.as_str(), kind.as_str())?;
            s.plugin_fault_count(&self.session, plugin)
        });
        stored.map_or(local, |n| n.max(local))
    }
}
