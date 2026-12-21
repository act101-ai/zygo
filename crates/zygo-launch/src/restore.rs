//! The restore record of a direct launch (restore design §4.1, §4.2, D4): the launcher writes it after the spawn and
//! deletes it only at a clean ending.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use zygo_core::restore_record::{Ending, RestoreRecord, RestoreStore};

/// The variable that `zygo restore` sets in the window of a resumed launch: the zygo session id of the record that
/// this launch resumes (restore D19). The launcher closes that record after it writes its own.
pub const RESTORE_OF_ENV: &str = "ZYGO_RESTORE_OF";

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
    pub flags: Vec<String>,
    /// The pid of the agent child: the agent can outlive a launcher that is killed, and a restore must not start a second one.
    pub agent_pid: Option<i32>,
    pub name: Option<String>,
    pub transport_override: Option<zygo_core::Transport>,
    pub style_override: Option<String>,
    pub work_size_override: Option<String>,
    pub role_effort_override: std::collections::BTreeMap<String, zygo_core::RoleEffort>,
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
            flags: s.flags,
            resuming: None,
            agent_pid: s.agent_pid,
            agent_token: s.agent_pid.and_then(start_token),
            name: s.name,
            transport_override: s.transport_override,
            style_override: s.style_override,
            work_size_override: s.work_size_override,
            role_effort_override: s.role_effort_override,
        };
        store.write(&rec)?;
        Ok(Open { store, session: s.session })
    }

    /// D19: deletes the record `old` of the session that this launch resumes, after this launch wrote its own. The id
    /// of this launch itself is never deleted. An id that is not a session id, or a record that is absent, is Ok.
    pub(crate) fn close_restored(&self, old: &str) -> std::io::Result<()> {
        if old == self.session {
            return Ok(());
        }
        self.store.close(old)
    }

    /// Reads the latest `agent_session` stored on disk (hooks may have captured or replaced it on `/clear`).
    pub(crate) fn agent_session(&self) -> Option<String> {
        self.store.get(&self.session).and_then(|r| r.agent_session)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn start(session: &str) -> Start {
        Start {
            session: session.into(),
            agent: "opencode".into(),
            agent_session: Some("ses_1".into()),
            account: None,
            profile: None,
            folder: "/w".into(),
            branch: None,
            args: vec![],
            flags: vec![],
            name: None,
            transport_override: None,
            style_override: None,
            work_size_override: None,
            role_effort_override: Default::default(),
            agent_pid: None,
        }
    }

    #[test]
    fn the_new_record_is_written_before_the_old_one_is_closed() {
        let d = tempfile::tempdir().unwrap();
        let store = RestoreStore::new(d.path().to_path_buf());
        Open::write(store.clone(), start("OLD1")).unwrap();
        let open = Open::write(store.clone(), start("NEW1")).unwrap();
        // Until the launch calls `close_restored`, a launch that failed before its write would have left OLD1.
        assert_eq!(store.list().len(), 2);
        open.close_restored("OLD1").unwrap();
        let ids: Vec<String> = store.list().into_iter().map(|r| r.zygo_session).collect();
        assert_eq!(ids, ["NEW1"]);
    }

    #[test]
    fn start_preserves_explicit_style() {
        let d = tempfile::tempdir().unwrap();
        let store = RestoreStore::new(d.path().to_path_buf());
        let mut s = start("NEW1");
        s.style_override = Some("none".into());
        Open::write(store.clone(), s).unwrap();
        assert_eq!(store.get("NEW1").unwrap().style_override.as_deref(), Some("none"));
    }

    #[test]
    fn closing_the_own_record_or_a_bad_id_leaves_the_records() {
        let d = tempfile::tempdir().unwrap();
        let store = RestoreStore::new(d.path().to_path_buf());
        let open = Open::write(store.clone(), start("NEW1")).unwrap();
        open.close_restored("NEW1").unwrap();
        assert!(open.close_restored("../x").is_err());
        assert!(open.close_restored("ABSENT").is_ok());
        assert_eq!(store.list().len(), 1);
    }
}
