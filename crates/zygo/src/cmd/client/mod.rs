//! The CLI shims (K§6.1.1): one module per client, and the shim table that reaches a shim from a saved member launch.

use std::path::PathBuf;

use zygo_core::paths::Paths;
use zygo_core::{Agent, ClientSpec};
use zygo_launch::env::Env;
use zygo_launch::LaunchOpts;
use zygo_workspace::state::MemberRecord;

pub mod claude_code;
pub mod opencode;

/// The flags of a resume command in a shim's order, each with its value (`None`: a flag with no value), and the
/// saved agent arguments.
pub(crate) type ResumeFlags = (Vec<(&'static str, Option<String>)>, Vec<String>);

/// One client's CLI shim, for a start from a saved member launch (K§6.1.1).
pub(crate) struct Shim {
    /// The client id of this row (`ClientSpec::id`).
    pub(crate) id: &'static str,
    /// W§8.2 step 2: the launch options of the saved launch of `rec`; the `bool` is true when the launch resumes the
    /// member's agent session.
    pub(crate) member_launch_opts: fn(&MemberRecord, bool, Env, PathBuf, Paths) -> Result<LaunchOpts, String>,
    /// D7: the `zygo <verb>` flags and agent arguments of the resume command of `rec`.
    pub(crate) resume_flags: fn(&MemberRecord) -> ResumeFlags,
}

/// The shim table: one row per client of `Agent::ALL`, keyed by client id.
pub(crate) const SHIMS: &[Shim] = &[claude_code::SHIM, opencode::SHIM];

/// The shim of `agent`, from its row of [`SHIMS`].
pub(crate) fn shim_for(agent: Agent) -> &'static Shim {
    let id = agent.spec().id;
    SHIMS.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("client {id}: no row in the shim table (test the_shim_table_has_one_row_per_client)"))
}

/// K§6.2.7: a client is listed by `zygo --help` and `zygo doctor` only when its descriptor is supported.
pub fn listed(spec: &ClientSpec) -> bool {
    spec.supported
}

#[cfg(test)]
mod tests {
    use super::*;
    use zygo_core::registry::{table_faults, Words};

    #[test] // K§6.1.1: one shim row per client of Agent::ALL, as the adapter table has
    fn the_shim_table_has_one_row_per_client() {
        let rows: Vec<&str> = SHIMS.iter().map(|s| s.id).collect();
        let declared: Vec<&str> = Agent::ALL.iter().map(|a| a.spec().id).collect();
        let words = Words { entry: "client", table: "shim", set: "Agent::ALL" };
        assert_eq!(table_faults(&words, &declared, &rows), Vec::<String>::new());
        for a in Agent::ALL {
            assert_eq!(rows.iter().filter(|r| **r == a.spec().id).count(), 1, "{a}");
            assert_eq!(shim_for(a).id, a.spec().id, "{a}");
        }
        assert_eq!(rows.len(), Agent::COUNT);
    }
}
