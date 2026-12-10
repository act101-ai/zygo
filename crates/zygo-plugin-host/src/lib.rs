//! The plugin host (PH§6.2): the engine, the linker of the `zygo:host` imports and the call of a contribution at each
//! extension point within its deadline and memory limit. A fault is an absent contribution (PH§6.5).

pub mod cache;
mod faults;
pub mod first_party;
pub mod hook_reply;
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
pub use host::{
    call_limit, Compiled, Epoch, EpochHandle, Form, Host, HostOpts, LoadedSet, Ticket, DEFAULT_SET, HOST_INTERFACE, MEMORY_LIMIT, POOL_MAX, TICK,
};
pub use imports::{
    Clock, ConfigScope, CoreConfig, ExecCall, ExecFn, GitBuilder, HostEnv, IdleAnswer, IdleProbe, MemberFacts, ProcFacts, ProcessOutput, ProxyStatus,
    RepositoryLoadout, SecretOutcome, SessionFacts, TeamLimit, TeamRead, TextSecret, UserSets,
};
/// The one git builder of every plugin session (PH§6.4, PS-C1): `zygo_config::repo_file::hardened_git_command` with the
/// maintenance overrides (mail sync S-C4).
pub fn hardened_git() -> GitBuilder {
    std::sync::Arc::new(|d: &std::path::Path| {
        let mut c = zygo_config::repo_file::hardened_git_command(d);
        c.args(["-c", "gc.auto=0", "-c", "maintenance.auto=false", "-c", "fetch.writeCommitGraph=false"]);
        c
    })
}

pub use inspect::{inspect, Inspected};
pub use manifest::{without_token, Contributes, FsRoot, Manifest, PluginSource, CREDENTIAL_SECTIONS, ENV_NAMES};
pub use point::{
    Call, CheckResult, Contribution, Count, FaultKind, Level, Outcome, Point, Reply, RequestMeta, ResponseMeta, SegmentText, StageResult, ToolCall,
    ToolDef, ToolResult, VerbOutput, Verdict,
};

/// The WIT text of the package `zygo:host@1.3.0` (PH§6.4, D41, D5 of phase 10, D6 of backlog-remediation-8).
pub const WIT: &str = include_str!("../wit/host.wit");

/// The WIT text of the package `zygo:host@1.0.0`: the version that the plugins built before 1.1.0 import. The host
/// serves its interfaces under both names (D41).
pub const WIT_1_0: &str = include_str!("../wit/deps/zygo-host-1.0.0/host.wit");

/// The WIT text of the package `zygo:host@1.1.0`: the version that the plugins built before 1.2.0 import. The host
/// serves its interfaces under both names (D5 of phase 10).
pub const WIT_1_1: &str = include_str!("../wit/deps/zygo-host-1.1.0/host.wit");

/// The WIT text of the package `zygo:host@1.2.0`: the version that the plugins built before 1.3.0 import. The host
/// serves its interfaces under both names.
pub const WIT_1_2: &str = include_str!("../wit/deps/zygo-host-1.2.0/host.wit");
