//! The restore record store (restore design §4.1 to §4.3): one JSON file for each direct session, in
//! `Paths::state_dir()/restore`, outside the session folder.

use crate::paths::Paths;
use crate::session_dir::write_atomic;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// A record older than this many seconds is deleted by [`RestoreStore::expire`] (design §4.3, D6): 30 days.
pub const EXPIRY_SECS: u64 = 30 * 24 * 60 * 60;

/// A record that `zygo restore` marked as resuming less than this many seconds ago is not restorable again (the resumed
/// launch has not yet written its own record and closed this one). A longer-ago mark means the launch failed.
pub const RESUMING_SECS: u64 = 120;

/// How a session ended when the launcher could still write (design §4.2). No stored value means "unknown".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ending {
    Signal(i32),
    Code(i32),
}

/// The record of one direct session (design §4.1). Times are seconds since the Unix epoch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreRecord {
    pub zygo_session: String,
    pub agent: String,
    pub agent_session: Option<String>,
    pub account: Option<PathBuf>,
    pub profile: Option<String>,
    pub folder: PathBuf,
    pub branch: Option<String>,
    pub args: Vec<String>,
    /// The launch flags outside `--` (`--server`, `--yolo`, ...), as arguments, so a restore runs the same launch (D12).
    #[serde(default)]
    pub flags: Vec<String>,
    pub launcher_pid: i32,
    pub launcher_token: Option<String>,
    pub started: u64,
    pub ending: Option<Ending>,
    pub written: u64,
    /// When `zygo restore` started a resume of this record (seconds since the Unix epoch). Until the resumed launch
    /// closes the record, another restore skips it for [`RESUMING_SECS`].
    #[serde(default)]
    pub resuming: Option<u64>,
    /// The pid of the agent child and its start token: the agent can outlive a launcher that was killed.
    #[serde(default)]
    pub agent_pid: Option<i32>,
    #[serde(default)]
    pub agent_token: Option<String>,
    /// Optional workspace member name passed via `--name` at launch.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport_override: Option<crate::Transport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_size_override: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub role_effort_override: BTreeMap<String, crate::RoleEffort>,
}

/// The folder of the records.
#[derive(Debug, Clone)]
pub struct RestoreStore {
    dir: PathBuf,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl RestoreStore {
    pub fn new(dir: PathBuf) -> RestoreStore {
        RestoreStore { dir }
    }

    pub fn at(paths: &Paths) -> RestoreStore {
        RestoreStore::new(paths.state_dir().join("restore"))
    }

    /// The file of a session. An id that is not one plain name is refused, so no id leaves the folder.
    fn file(&self, zygo_session: &str) -> io::Result<PathBuf> {
        let ok = !zygo_session.is_empty()
            && !zygo_session.starts_with('.')
            && zygo_session.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !ok {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("not a session id: {zygo_session:?}")));
        }
        Ok(self.dir.join(format!("{zygo_session}.json")))
    }

    /// Locks a session while its initial record is created.
    pub fn lock_session(&self, session: &str) -> io::Result<crate::file_lock::FileLock> {
        self.file(session)?;
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&self.dir)?;
        let file = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(self.dir.join(format!("{session}.lock")))?;
        crate::file_lock::FileLock::lock(file, crate::file_lock::Mode::Exclusive)
    }

    /// Writes the record atomically, with `written` set to now.
    pub fn write(&self, rec: &RestoreRecord) -> io::Result<()> {
        self.write_at(rec, now_secs())
    }

    /// [`write`](Self::write) with the time given.
    pub fn write_at(&self, rec: &RestoreRecord, now: u64) -> io::Result<()> {
        let path = self.file(&rec.zygo_session)?;
        let mut b = std::fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(&self.dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.dir, std::fs::Permissions::from_mode(0o700));
        }
        let rec = RestoreRecord { written: now, ..rec.clone() };
        let bytes = serde_json::to_vec_pretty(&rec).map_err(io::Error::other)?;
        write_atomic(&path, &bytes).map_err(|e| match e.downcast::<io::Error>() {
            Ok(e) => e,
            Err(e) => io::Error::other(e),
        })
    }

    /// The record in `path`: `None` when absent or malformed.
    fn read(path: &Path) -> Option<RestoreRecord> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }

    /// Reads one record by session id; `None` when absent, invalid or malformed.
    pub fn get(&self, zygo_session: &str) -> Option<RestoreRecord> {
        Self::read(&self.file(zygo_session).ok()?)
    }

    /// Rewrites the record of `zygo_session` with `f` applied. False when there is no readable record.
    fn update(&self, zygo_session: &str, f: impl FnOnce(&mut RestoreRecord)) -> io::Result<bool> {
        let path = self.file(zygo_session)?;
        if !self.dir.exists() {
            return Ok(false);
        }
        let lock = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(self.dir.join(format!("{zygo_session}.lock")))?;
        let _lock = crate::file_lock::FileLock::lock(lock, crate::file_lock::Mode::Exclusive)?;
        let Some(mut rec) = Self::read(&path) else {
            return Ok(false);
        };
        f(&mut rec);
        self.write(&rec)?;
        Ok(true)
    }

    /// Stores the explicit next-start transport.
    pub fn set_transport_override(&self, session: &str, transport: crate::Transport) -> io::Result<bool> {
        self.update(session, |r| r.transport_override = Some(transport))
    }

    /// Stores the explicit next-start style, or clears it.
    pub fn set_style_override(&self, session: &str, style: Option<String>) -> io::Result<bool> {
        self.update(session, |r| r.style_override = style)
    }

    /// Stores the explicit next-start work size, or clears it.
    pub fn set_work_size_override(&self, session: &str, work_size: Option<String>) -> io::Result<bool> {
        self.update(session, |r| r.work_size_override = work_size)
    }

    /// Stores the explicit next-start effort for one built-in role without disturbing other overrides.
    pub fn set_role_effort_override(&self, session: &str, role: String, effort: crate::RoleEffort) -> io::Result<bool> {
        self.update(session, |r| {
            r.role_effort_override.insert(role, effort);
        })
    }

    /// Stores the agent session id. False when the session has no record.
    pub fn set_agent_session(&self, zygo_session: &str, id: &str) -> io::Result<bool> {
        self.update(zygo_session, |r| r.agent_session = Some(id.to_string()))
    }

    /// Stores the agent session id only when the record exists and currently has no agent session id.
    pub fn set_agent_session_if_none(&self, zygo_session: &str, id: &str) -> io::Result<bool> {
        let path = self.file(zygo_session)?;
        if !self.dir.exists() {
            return Ok(false);
        }
        let lock = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(self.dir.join(format!("{zygo_session}.lock")))?;
        let _lock = crate::file_lock::FileLock::lock(lock, crate::file_lock::Mode::Exclusive)?;
        let Some(mut rec) = Self::read(&path) else {
            return Ok(false);
        };
        if rec.agent_session.is_some() {
            return Ok(false);
        }
        rec.agent_session = Some(id.to_string());
        self.write(&rec)?;
        Ok(true)
    }

    /// Marks the record as resuming since `now`. False when the session has no record.
    /// `written` stays as it was: a mark is no activity of the session, so its age and its expiry do not move.
    pub fn set_resuming(&self, zygo_session: &str, now: u64) -> io::Result<bool> {
        let path = self.file(zygo_session)?;
        if !self.dir.exists() {
            return Ok(false);
        }
        let lock = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(self.dir.join(format!("{zygo_session}.lock")))?;
        let _lock = crate::file_lock::FileLock::lock(lock, crate::file_lock::Mode::Exclusive)?;
        let Some(mut rec) = Self::read(&path) else {
            return Ok(false);
        };
        rec.resuming = Some(now);
        self.write_at(&rec, rec.written)?;
        Ok(true)
    }

    /// Stores the pid and start token of the agent child. False when the session has no record.
    pub fn set_agent(&self, zygo_session: &str, pid: i32, token: Option<String>) -> io::Result<bool> {
        self.update(zygo_session, |r| {
            r.agent_pid = Some(pid);
            r.agent_token = token;
        })
    }

    /// Stores the ending. A session with no record is left as it is.
    pub fn set_ending(&self, zygo_session: &str, ending: Ending) -> io::Result<()> {
        self.update(zygo_session, |r| r.ending = Some(ending)).map(|_| ())
    }

    /// Deletes the record. An absent record is Ok.
    pub fn close(&self, zygo_session: &str) -> io::Result<()> {
        let path = self.file(zygo_session)?;
        if !self.dir.exists() {
            return Ok(());
        }
        let lock = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(self.dir.join(format!("{zygo_session}.lock")))?;
        let _lock = crate::file_lock::FileLock::lock(lock, crate::file_lock::Mode::Exclusive)?;
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Each readable record, oldest start first. A file that is not a record is skipped.
    pub fn list(&self) -> Vec<RestoreRecord> {
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut v: Vec<RestoreRecord> =
            rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).filter_map(|p| Self::read(&p)).collect();
        v.sort_by(|a, b| (a.started, &a.zygo_session).cmp(&(b.started, &b.zygo_session)));
        v
    }

    /// Deletes each record written more than 30 days before `now`; returns their session ids.
    pub fn expire(&self, now: u64) -> Vec<String> {
        let mut gone = Vec::new();
        for r in self.list() {
            if now.saturating_sub(r.written) > EXPIRY_SECS && self.close(&r.zygo_session).is_ok() {
                gone.push(r.zygo_session);
            }
        }
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;
    const NOW: u64 = 100 * DAY;

    fn rec(id: &str) -> RestoreRecord {
        RestoreRecord {
            zygo_session: id.into(),
            agent: "claude".into(),
            agent_session: None,
            account: Some("/acct".into()),
            profile: Some("p".into()),
            folder: "/work/x".into(),
            branch: Some("main".into()),
            args: vec!["--model".into(), "m".into()],
            launcher_pid: 42,
            launcher_token: Some("tok".into()),
            started: 5,
            ending: None,
            written: 0,
            flags: vec![],
            resuming: None,
            agent_pid: None,
            agent_token: None,
            name: None,
            transport_override: None,
            style_override: None,
            work_size_override: None,
            role_effort_override: BTreeMap::new(),
        }
    }

    fn store() -> (tempfile::TempDir, RestoreStore) {
        let d = tempfile::tempdir().unwrap();
        let s = RestoreStore::new(d.path().join("restore"));
        (d, s)
    }

    fn ids(s: &RestoreStore) -> Vec<String> {
        s.list().into_iter().map(|r| r.zygo_session).collect()
    }

    #[test]
    fn a_record_without_the_newer_fields_parses() {
        let mut v = serde_json::to_value(rec("a")).unwrap();
        for k in ["flags", "resuming", "agent_pid", "agent_token"] {
            v.as_object_mut().unwrap().remove(k);
        }
        let r: RestoreRecord = serde_json::from_value(v).unwrap();
        assert_eq!((r.flags, r.resuming, r.agent_pid, r.agent_token), (vec![], None, None, None));
    }

    #[test]
    fn style_override_updates_without_changing_transport() {
        let (_dir, store) = store();
        let mut record = rec("style");
        record.transport_override = Some(crate::Transport::Proxy);
        store.write(&record).unwrap();
        assert!(store.set_style_override("style", Some("none".into())).unwrap());
        let saved = store.get("style").unwrap();
        assert_eq!(saved.style_override.as_deref(), Some("none"));
        assert_eq!(saved.transport_override, Some(crate::Transport::Proxy));
        assert!(store.set_style_override("style", None).unwrap());
        assert_eq!(store.get("style").unwrap().style_override, None);
    }

    #[test]
    fn work_size_override_updates_independently_and_keeps_other_overrides() {
        let (_dir, store) = store();
        let mut record = rec("ws");
        record.transport_override = Some(crate::Transport::LocalOnly);
        record.style_override = Some("none".into());
        record.role_effort_override.insert("code".into(), crate::RoleEffort::Low);
        store.write(&record).unwrap();
        assert!(store.set_work_size_override("ws", Some("mk:sizing:units".into())).unwrap());
        let saved = store.get("ws").unwrap();
        assert_eq!(saved.work_size_override.as_deref(), Some("mk:sizing:units"));
        assert_eq!(saved.transport_override, Some(crate::Transport::LocalOnly));
        assert_eq!(saved.style_override.as_deref(), Some("none"));
        assert_eq!(saved.role_effort_override.get("code"), Some(&crate::RoleEffort::Low));
        assert!(store.set_work_size_override("ws", None).unwrap());
        assert_eq!(store.get("ws").unwrap().work_size_override, None);
    }

    #[test]
    fn role_effort_override_updates_independently_and_keeps_other_overrides() {
        let (_dir, store) = store();
        let mut record = rec("effort");
        record.transport_override = Some(crate::Transport::LocalOnly);
        record.style_override = Some("none".into());
        store.write(&record).unwrap();
        assert!(store.set_role_effort_override("effort", "code".into(), crate::RoleEffort::Low).unwrap());
        assert!(store.set_role_effort_override("effort", "design".into(), crate::RoleEffort::High).unwrap());
        let saved = store.get("effort").unwrap();
        assert_eq!(saved.transport_override, Some(crate::Transport::LocalOnly));
        assert_eq!(saved.style_override.as_deref(), Some("none"));
        assert_eq!(saved.role_effort_override, BTreeMap::from([("code".into(), crate::RoleEffort::Low), ("design".into(), crate::RoleEffort::High)]));
    }

    #[test]
    fn set_resuming_marks_and_keeps_written() {
        let (_d, s) = store();
        s.write_at(&rec("a"), 7).unwrap();
        assert!(s.set_resuming("a", 99).unwrap());
        assert!(!s.set_resuming("b", 99).unwrap());
        let r = &s.list()[0];
        assert_eq!((r.resuming, r.written), (Some(99), 7));
    }

    #[test]
    fn write_and_list_round_trip() {
        let (_d, s) = store();
        assert!(s.list().is_empty());
        s.write_at(&rec("a"), NOW).unwrap();
        assert_eq!(s.list(), vec![RestoreRecord { written: NOW, ..rec("a") }]);
    }

    #[test]
    fn write_sets_written_to_now() {
        let (_d, s) = store();
        s.write(&rec("a")).unwrap();
        assert!(s.list()[0].written > 1_700_000_000);
    }

    #[test]
    fn set_agent_session_updates_and_reports_absent() {
        let (_d, s) = store();
        assert!(!s.set_agent_session("a", "x").unwrap());
        s.write(&rec("a")).unwrap();
        assert!(s.set_agent_session("a", "ag-1").unwrap());
        assert_eq!(s.list()[0].agent_session.as_deref(), Some("ag-1"));
    }

    #[test]
    fn set_ending_stores_the_ending() {
        let (_d, s) = store();
        s.set_ending("a", Ending::Code(1)).unwrap();
        assert!(s.list().is_empty());
        s.write(&rec("a")).unwrap();
        s.set_ending("a", Ending::Signal(1)).unwrap();
        assert_eq!(s.list()[0].ending, Some(Ending::Signal(1)));
        s.set_ending("a", Ending::Code(2)).unwrap();
        assert_eq!(s.list()[0].ending, Some(Ending::Code(2)));
    }

    #[test]
    fn close_deletes_and_absent_is_ok() {
        let (_d, s) = store();
        s.write(&rec("a")).unwrap();
        s.write(&rec("b")).unwrap();
        s.close("a").unwrap();
        s.close("a").unwrap();
        assert_eq!(ids(&s), vec!["b"]);
    }

    #[test]
    fn expire_deletes_30_day_old_and_keeps_29_day_old() {
        let (_d, s) = store();
        s.write_at(&rec("old"), NOW - 30 * DAY - 1).unwrap();
        s.write_at(&rec("new"), NOW - 29 * DAY).unwrap();
        assert_eq!(s.expire(NOW), vec!["old"]);
        assert_eq!(ids(&s), vec!["new"]);
    }

    #[test]
    fn malformed_file_is_skipped() {
        let (_d, s) = store();
        s.write_at(&rec("a"), NOW).unwrap();
        std::fs::write(s.dir.join("bad.json"), b"{not json").unwrap();
        std::fs::write(s.dir.join("note.txt"), b"x").unwrap();
        assert_eq!(ids(&s), vec!["a"]);
        assert_eq!(s.expire(NOW + 365 * DAY), vec!["a"]);
    }

    #[test]
    fn session_id_cannot_leave_the_folder() {
        let (_d, s) = store();
        for bad in ["", "../x", "a/b", ".hidden"] {
            assert!(s.close(bad).is_err(), "{bad}");
            assert!(s.write(&rec(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn at_uses_the_state_dir() {
        let p = Paths::from_env();
        assert_eq!(RestoreStore::at(&p).dir, p.state_dir().join("restore"));
    }

    #[test]
    fn get_returns_written_record_and_none_for_absent_invalid_or_malformed() {
        let (_d, s) = store();
        assert_eq!(s.get("missing"), None);
        assert_eq!(s.get("../x"), None);
        s.write_at(&rec("a"), NOW).unwrap();
        assert_eq!(s.get("a"), Some(RestoreRecord { written: NOW, ..rec("a") }));
        std::fs::write(s.dir.join("bad.json"), b"{not json").unwrap();
        assert_eq!(s.get("bad"), None);
    }
}
