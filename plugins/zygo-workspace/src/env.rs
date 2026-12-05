//! Environment cleaning. Owner: node W4 (AU64, AU93).
//! The functions compare names only. They read no value and write no log and no output (W-C7).
use std::ffi::{OsStr, OsString};

use crate::zcore::Agent;

/// The internal mark of a `ws run` that relaunched itself after an installed update (W§8.2 step 1a): that `ws run`
/// does not run the update check again.
pub const RELAUNCHED: &str = "ZYGO_RELAUNCHED";

/// The per-session zygo values (AU39) and the relaunch mark (W§8.2 step 1a).
const ZYGO_ROWS: [&str; 10] = [
    "ZYGO_SESSION",
    "ZYGO_SESSION_DIR",
    "ZYGO_AGENT",
    "ZYGO_URL",
    "ZYGO_REPO",
    "ZYGO_WORK",
    "ZYGO_MAIN_ROLE",
    "ZYGO_PANE",
    "ZYGO_WORKSPACE",
    RELAUNCHED,
];

/// A list of client rows (K§6.1.2 concern 11).
#[derive(Clone, Copy)]
enum Rows {
    Markers,
    Set,
}

const fn rows(a: Agent, r: Rows) -> &'static [&'static str] {
    match r {
        Rows::Markers => a.spec().env_markers,
        Rows::Set => a.spec().env_set,
    }
}

/// The length of `head` and then the rows `r` of each client of `Agent::ALL`.
const fn joined_len(head: &[&str], r: Rows) -> usize {
    let mut n = head.len();
    let mut i = 0;
    while i < Agent::COUNT {
        n += rows(Agent::ALL[i], r).len();
        i += 1;
    }
    n
}

/// `head`, then the rows `r` of each client of `Agent::ALL`, in that order.
const fn joined<const N: usize>(head: &[&'static str], r: Rows) -> [&'static str; N] {
    let mut out = [""; N];
    let mut k = 0;
    while k < head.len() {
        out[k] = head[k];
        k += 1;
    }
    let mut i = 0;
    while i < Agent::COUNT {
        let part = rows(Agent::ALL[i], r);
        let mut j = 0;
        while j < part.len() {
            out[k] = part[j];
            k += 1;
            j += 1;
        }
        i += 1;
    }
    out
}

const ALWAYS: [&str; joined_len(&ZYGO_ROWS, Rows::Markers)] = joined(&ZYGO_ROWS, Rows::Markers);
const INSIDE: [&str; joined_len(&[], Rows::Set)] = joined(&[], Rows::Set);

/// Removed in every case: the per-session zygo values (AU39), the relaunch mark (W§8.2 step 1a) and each client's
/// session markers (`ClientSpec::env_markers`, AU64).
pub const REMOVE_ALWAYS: &[&str] = &ALWAYS;

/// Removed only when `ZYGO_SESSION` is set (the caller runs inside a zygo agent): the values that the launcher
/// sets for its agent child (`ClientSpec::env_set`, AU64).
pub const REMOVE_INSIDE_AGENT: &[&str] = &INSIDE;

fn listed(list: &[&str], name: &OsStr) -> bool {
    list.iter().any(|n| name == OsStr::new(n))
}

/// The environment of tmux and of `ws run` (AU64): `vars` without the rows named in [`REMOVE_ALWAYS`] and, when
/// `vars` holds a row named `ZYGO_SESSION` (any value, also an empty one), without the rows named in
/// [`REMOVE_INSIDE_AGENT`]. All other rows are returned unchanged, in their order.
///
/// Provider keys and `ZYGO_TEAM_TOKEN` are kept: the in-process proxy of each pane's launcher reads them from its
/// own environment, and the launcher keeps them out of the agent child (AU64). `ZYGO_CONFIG` is a user setting and
/// is kept (AU39).
///
/// A name is compared byte for byte, with no conversion and no case fold, so a name that is not UTF-8 matches no
/// list name. No value is read. The function does not read the environment of the process (the caller passes it),
/// does not set `ZYGO_WORKSPACE` again (AU93: `ws run` does that), and writes no log.
pub fn cleaned(vars: Vec<(OsString, OsString)>) -> Vec<(OsString, OsString)> {
    let inside_agent = vars.iter().any(|(name, _)| name == OsStr::new("ZYGO_SESSION"));
    vars.into_iter().filter(|(name, _)| !listed(REMOVE_ALWAYS, name) && !(inside_agent && listed(REMOVE_INSIDE_AGENT, name))).collect()
}
