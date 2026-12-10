//! The restore record of a direct launch (restore design §4.1, §4.2, D4): the launcher writes it after the spawn and
//! deletes it only at a clean ending.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use zygo_core::restore_record::{Ending, RestoreRecord, RestoreStore};

/// Whether an ending is clean (D4): the agent exited on its own with code 0, ended by no signal, and the launcher
/// received no hangup and no kill signal. Every other ending leaves the record restorable.
pub fn is_clean(code: Option<i32>, signal: Option<i32>, received: bool) -> bool {
    code == Some(0) && signal.is_none() && !received
}

/// The ending that a restorable record stores: the signal that ended the agent, else the signal that the launcher
/// received, else the exit code.
pub(crate) fn ending(code: i32, signal: Option<i32>, received: Option<i32>) -> Ending {
    signal.or(received).map_or(Ending::Code(code), Ending::Signal)
}

/// The open record of a launch: the store and the session it names.
pub(crate) struct Open {
    store: RestoreStore,
    session: String,
}

/// What the record holds that the launch knows at the spawn.
pub(crate) struct Start {
    pub session: String,
    pub agent: String,
    pub agent_session: Option<String>,
    pub account: Option<PathBuf>,
    pub profile: Option<String>,
    pub folder: PathBuf,
    pub branch: Option<String>,
    pub args: Vec<String>,
}

#[cfg(unix)]
fn start_token(pid: i32) -> Option<String> {
    zygo_hooks::bg::start_token(pid)
}

#[cfg(not(unix))]
fn start_token(_pid: i32) -> Option<String> {
    None
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Open {
    /// Writes the record of a session that has started. On a write error nothing is open.
    pub(crate) fn write(store: RestoreStore, s: Start) -> std::io::Result<Open> {
        let pid = std::process::id() as i32;
        let now = now();
        let rec = RestoreRecord {
            zygo_session: s.session.clone(),
            agent: s.agent,
            agent_session: s.agent_session,
            account: s.account,
            profile: s.profile,
            folder: s.folder,
            branch: s.branch,
            args: s.args,
            launcher_pid: pid,
            launcher_token: start_token(pid),
            started: now,
            ending: None,
            written: now,
        };
        store.write(&rec)?;
        Ok(Open { store, session: s.session })
    }

    /// The end of the launch (D4): a clean ending deletes the record; any other stores the ending.
    pub(crate) fn end(self, code: i32, signal: Option<i32>, received: Option<i32>) -> std::io::Result<()> {
        if is_clean(Some(code), signal, received.is_some()) {
            self.store.close(&self.session)
        } else {
            self.store.set_ending(&self.session, ending(code, signal, received))
        }
    }
}
