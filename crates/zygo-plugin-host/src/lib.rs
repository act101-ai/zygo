//! The plugin host (PH§6.2): the engine, the linker of the `zygo:host` imports and the call of a contribution at each
//! extension point within its deadline and memory limit. A fault is an absent contribution (PH§6.5).

pub mod cache;
mod faults;
mod host;
mod imports;
mod inspect;
mod manifest;
mod point;
pub mod rights;
pub mod session;
pub mod usage_faults;

#[cfg(feature = "test-support")]
pub mod testing;

pub use faults::{FaultSink, LogSink, MemoryFaults, MemoryLog, OFF_AFTER};
pub use host::{Epoch, EpochHandle, Host, HostOpts, LoadedSet, DEFAULT_SET, HOST_INTERFACE, MEMORY_LIMIT, TICK};
pub use imports::{GitBuilder, HostEnv, ProcessOutput, SessionFacts};
pub use inspect::{inspect, Inspected};
pub use manifest::{Contributes, FsRoot, Manifest, PluginSource};
pub use point::{
    Call, CheckResult, Contribution, Count, FaultKind, Level, Outcome, Point, Reply, RequestMeta, ResponseMeta, SegmentText, StageResult, ToolCall,
    ToolDef, ToolResult, VerbOutput, Verdict,
};

/// The WIT text of the package `zygo:host@1.0.0` (PH§6.4).
pub const WIT: &str = include_str!("../wit/host.wit");
