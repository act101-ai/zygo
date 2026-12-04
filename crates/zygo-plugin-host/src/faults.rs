//! The fault count and the log of the host (PH§6.5).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::point::{FaultKind, Point};

/// After this many faults in one session, the host turns a plugin off for the rest of the session (PH§6.5).
pub const OFF_AFTER: u32 = 3;

/// Where the host counts the faults of a session. The usage store is the sink of a real session (PH§6.8).
pub trait FaultSink: Send {
    /// Count one fault; give the session count of the plugin's faults after it.
    fn record(&self, plugin: &str, point: Point, kind: FaultKind) -> u32;
}

impl<T: FaultSink + Sync> FaultSink for Arc<T> {
    fn record(&self, plugin: &str, point: Point, kind: FaultKind) -> u32 {
        (**self).record(plugin, point, kind)
    }
}

/// The in-process fault sink: the counts live as long as the sink.
#[derive(Debug, Default)]
pub struct MemoryFaults {
    counts: Mutex<HashMap<String, u32>>,
}

impl MemoryFaults {
    /// The fault count of a plugin.
    pub fn count(&self, plugin: &str) -> u32 {
        self.counts.lock().unwrap_or_else(|e| e.into_inner()).get(plugin).copied().unwrap_or(0)
    }
}

impl FaultSink for MemoryFaults {
    fn record(&self, plugin: &str, _point: Point, _kind: FaultKind) -> u32 {
        let mut counts = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        let n = counts.entry(plugin.to_string()).or_insert(0);
        *n += 1;
        *n
    }
}

/// Where the host writes its log lines: the fault lines, the off lines and the lines of a plugin's `log` import.
pub trait LogSink: Send + Sync {
    fn line(&self, line: &str);
}

/// A log that keeps its lines in memory.
#[derive(Debug, Default)]
pub struct MemoryLog {
    lines: Mutex<Vec<String>>,
}

impl MemoryLog {
    /// The lines so far, oldest first.
    pub fn lines(&self) -> Vec<String> {
        self.lines.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl LogSink for MemoryLog {
    fn line(&self, line: &str) {
        self.lines.lock().unwrap_or_else(|e| e.into_inner()).push(line.to_string());
    }
}
