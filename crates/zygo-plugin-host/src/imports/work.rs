//! The host functions of the interface `work-units` (D32; PH-24) for the work code of `zygo-work`: the `work_units`
//! rows and verdicts of the calling session in the usage store, the facts that the core's work seam gives the calls of
//! its process, and the tail of a message file that a guarded command names. Each one needs the right
//! `work_units = true`. No plugin gets any other usage access (D32).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use zygo_usage::{Store, WorkUnitRow};

use super::env::Grant;

/// The most bytes `read-tail` gives: the hook read bound of the work log (`zygo_work::log::TAIL_BYTES`, §13.3).
pub(crate) const TAIL_MAX: u64 = 256 * 1024;

/// The refusal of a `work-units` call when the manifest does not declare `work_units = true`.
pub(crate) fn work_right(g: &Grant) -> Result<(), String> {
    if g.work_units {
        Ok(())
    } else {
        Err("right work_units is not granted: the manifest does not declare work_units = true".to_string())
    }
}

/// The usage store of the session, or the error of a host with none.
fn store(g: &Grant) -> Result<Store, String> {
    let db = g.env.usage_db.as_ref().ok_or_else(|| "this zygo has no usage store".to_string())?;
    Store::open(db).map_err(|e| format!("usage store: {e:#}"))
}

/// `work-units.write`: the row (`WorkUnitRow` as JSON text) of the calling session, inserted or updated by its key
/// (`Store::insert_work_unit`). A row of another session is refused.
pub(crate) fn write(g: &Grant, row: &str) -> Result<(), String> {
    work_right(g)?;
    let row: WorkUnitRow = serde_json::from_str(row).map_err(|e| format!("work unit row: {e}"))?;
    if row.session != g.env.session.id {
        return Err(format!("work unit row of session {:?}: only the calling session's rows can be written", row.session));
    }
    store(g)?.insert_work_unit(&row).map_err(|e| format!("{e:#}"))
}

/// `work-units.set-verdict`: the verdict of the rows of `unit` round `round` of the calling session
/// (`Store::set_verdict`); true when such a row exists.
pub(crate) fn set_verdict(g: &Grant, unit: &str, round: u32, verdict: &str) -> Result<bool, String> {
    work_right(g)?;
    store(g)?.set_verdict(&g.env.session.id, unit, round, verdict).map_err(|e| format!("{e:#}"))
}

/// `work-units.facts`: the facts of the core's work seam for the calls of this process; none outside it.
pub(crate) fn facts(g: &Grant) -> Option<String> {
    work_right(g).ok()?;
    g.env.work_facts.clone()
}

/// `work-units.read-tail`: the last `max` bytes (at most [`TAIL_MAX`]) of the regular file at the absolute `path`,
/// as UTF-8 with each bad sequence replaced; none for a relative path, anything that is not a regular file, or a read
/// error. The guard `trailers` reads the message file that a guarded commit command names (§13.4).
pub(crate) fn read_tail(g: &Grant, path: &str, max: u64) -> Option<String> {
    work_right(g).ok()?;
    let p = Path::new(path);
    if !p.is_absolute() || !std::fs::metadata(p).ok()?.is_file() {
        return None;
    }
    let max = max.min(TAIL_MAX);
    let mut f = File::open(p).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(max))).ok()?;
    let mut buf = Vec::new();
    f.take(max).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// The most bytes `read-file` gives: one more than the read bound of the lead edit guard (L§6.2, 8 MiB).
pub(crate) const FILE_MAX: u64 = 8 * 1024 * 1024;

/// Why `read-file` gave no bytes (the WIT enum `read-error`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, wasmtime::component::ComponentType, wasmtime::component::Lift, wasmtime::component::Lower)]
#[component(enum)]
#[repr(u8)]
pub(crate) enum ReadError {
    #[component(name = "not-found")]
    NotFound,
    #[component(name = "not-a-file")]
    NotAFile,
    #[component(name = "unreadable")]
    Unreadable,
}

/// `work-units.read-file`: at most `max` + 1 (`max` at most [`FILE_MAX`]) first bytes of the regular file at the
/// absolute `path`, with no link followed at `path` (the lead edit guard reads the target of an edit and the new
/// files of its checkout, L§6.2, L§6.4 step 8).
pub(crate) fn read_file(g: &Grant, path: &str, max: u64) -> Result<Vec<u8>, ReadError> {
    work_right(g).map_err(|_| ReadError::Unreadable)?;
    let p = Path::new(path);
    if !p.is_absolute() {
        return Err(ReadError::Unreadable);
    }
    let meta = match std::fs::symlink_metadata(p) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(ReadError::NotFound),
        Err(_) => return Err(ReadError::Unreadable),
    };
    if !meta.is_file() {
        return Err(ReadError::NotAFile);
    }
    let mut open = std::fs::OpenOptions::new();
    open.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let f = open.open(p).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { ReadError::NotFound } else { ReadError::Unreadable })?;
    if !f.metadata().map_err(|_| ReadError::Unreadable)?.is_file() {
        return Err(ReadError::NotAFile);
    }
    let mut buf = Vec::new();
    f.take(max.min(FILE_MAX).saturating_add(1)).read_to_end(&mut buf).map_err(|_| ReadError::Unreadable)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use zygo_usage::{Filter, Store, WorkUnitRow};

    use super::*;
    use crate::imports::env::{HostEnv, SessionFacts};
    use crate::manifest::Manifest;

    fn grant(dir: &Path, rights: &str, facts: Option<&str>) -> Grant {
        grant_as(dir, rights, facts, true)
    }

    /// The grant of `zygo-work`; `first_party` is true for its first-party identity.
    fn grant_as(dir: &Path, rights: &str, facts: Option<&str>, first_party: bool) -> Grant {
        let text = format!("name = \"zygo-work\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"p.wasm\"\n{rights}\n");
        let m: Manifest = toml::from_str(&text).expect("manifest");
        let env = HostEnv {
            data_dir: dir.join("data"),
            session_dir: dir.join("session"),
            repo: None,
            workspace: None,
            workspace_cache: None,
            config: toml::Table::new(),
            session: SessionFacts { id: "S1".into(), ..Default::default() },
            results_dir: dir.join("results"),
            git: Arc::new(|d: &Path| {
                let mut c = std::process::Command::new("git");
                c.current_dir(d);
                c
            }),
            exec_path: None,
            moved: BTreeMap::new(),
            clock: HostEnv::system_clock(),
            core_config: None,
            secret_policy: Default::default(),
            cli: false,
            exec_seam: None,
            zygo_program: None,
            sessions_dir: None,
            approvals_file: None,
            proxy_status: None,
            session_files: Vec::new(),
            repository_loadout: None,
            user_sets: None,
            team_limit: None,
            usage_db: Some(dir.join("usage.db")),
            work_facts: facts.map(str::to_string),
            text_secret: None,
            idle: None,
        };
        Grant::new(&m, first_party, Arc::new(env))
    }

    fn row(session: &str) -> WorkUnitRow {
        WorkUnitRow { unit: "beads:bd-a1b2".into(), round: 1, session: session.into(), agent_id: "a1".into(), began_at: 100, ..Default::default() }
    }

    /// D32: `write` inserts and updates the calling session's row by its key; a row of another session and a manifest
    /// with no `work_units = true` are refused, and nothing is written.
    #[test]
    fn write_puts_the_rows_of_the_calling_session_only() {
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "work_units = true", None);
        assert_eq!(write(&g, &serde_json::to_string(&row("S1")).unwrap()), Ok(()));
        let mut ended = row("S1");
        ended.ended_at = Some(200);
        ended.tool_calls = 3;
        assert_eq!(write(&g, &serde_json::to_string(&ended).unwrap()), Ok(()));
        let rows = Store::open(&d.path().join("usage.db")).unwrap().work_units(&Filter::default()).unwrap();
        assert_eq!(rows, vec![ended]);
        assert_eq!(
            write(&g, &serde_json::to_string(&row("S2")).unwrap()),
            Err("work unit row of session \"S2\": only the calling session's rows can be written".to_string())
        );
        assert!(write(&g, "{\"unit\":").unwrap_err().starts_with("work unit row: "));
        let none = grant(d.path(), "", None);
        assert_eq!(
            write(&none, &serde_json::to_string(&row("S1")).unwrap()),
            Err("right work_units is not granted: the manifest does not declare work_units = true".to_string())
        );
        assert_eq!(Store::open(&d.path().join("usage.db")).unwrap().work_units(&Filter::default()).unwrap().len(), 1);
    }

    /// D32: `set-verdict` sets the verdict of the calling session's rows only: true when a row exists, false for a row
    /// of another session or another round; a bad verdict is the store's error.
    #[test]
    fn set_verdict_is_for_the_calling_session() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(&d.path().join("usage.db")).unwrap();
        store.insert_work_unit(&row("S1")).unwrap();
        store.insert_work_unit(&row("S2")).unwrap();
        let g = grant(d.path(), "work_units = true", None);
        assert_eq!(set_verdict(&g, "beads:bd-a1b2", 1, "keep"), Ok(true));
        assert_eq!(set_verdict(&g, "beads:bd-a1b2", 9, "keep"), Ok(false));
        assert!(set_verdict(&g, "beads:bd-a1b2", 1, "maybe").unwrap_err().contains("invalid verdict"));
        let verdicts: Vec<(String, Option<String>)> =
            store.work_units(&Filter::default()).unwrap().into_iter().map(|r| (r.session, r.verdict)).collect();
        assert!(verdicts.contains(&("S1".into(), Some("keep".into()))) && verdicts.contains(&("S2".into(), None)), "{verdicts:?}");
        assert!(set_verdict(&grant(d.path(), "", None), "beads:bd-a1b2", 1, "keep").is_err());
    }

    /// PH-24: `facts` gives the facts of the work seam to a plugin with the right; none without it or outside the seam.
    #[test]
    fn facts_need_the_right() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(facts(&grant(d.path(), "work_units = true", Some("{\"now\":1000}"))), Some("{\"now\":1000}".to_string()));
        assert_eq!(facts(&grant(d.path(), "work_units = true", None)), None);
        assert_eq!(facts(&grant(d.path(), "", Some("{\"now\":1000}"))), None);
    }

    /// PH-24, §13.4: `read-tail` gives the last bytes of a regular file at an absolute path, at most `TAIL_MAX`; none for
    /// a relative path, a folder, a missing file or no right.
    #[test]
    fn read_tail_reads_the_end_of_a_regular_file() {
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "work_units = true", None);
        let f = d.path().join("msg.txt");
        std::fs::write(&f, "subject\n\nZygo-Session: S1\n").unwrap();
        let path = f.to_str().unwrap();
        assert_eq!(read_tail(&g, path, 1024).as_deref(), Some("subject\n\nZygo-Session: S1\n"));
        assert_eq!(read_tail(&g, path, 4).as_deref(), Some(" S1\n"));
        let big = d.path().join("big.txt");
        std::fs::write(&big, vec![b'x'; (TAIL_MAX + 10) as usize]).unwrap();
        assert_eq!(read_tail(&g, big.to_str().unwrap(), u64::MAX).map(|s| s.len() as u64), Some(TAIL_MAX));
        assert_eq!(read_tail(&g, "msg.txt", 1024), None);
        assert_eq!(read_tail(&g, d.path().to_str().unwrap(), 1024), None);
        assert_eq!(read_tail(&g, d.path().join("none").to_str().unwrap(), 1024), None);
        assert_eq!(read_tail(&grant(d.path(), "", None), path, 1024), None);
    }

    /// PH-24: `read-file` gives at most `max` + 1 first bytes of a regular file, and refuses a link, a folder, a
    /// relative path, nothing at the path and a manifest with no `work_units = true`.
    #[test]
    fn read_file_reads_a_regular_file_only_with_the_right() {
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "work_units = true", None);
        let f = d.path().join("a.txt");
        std::fs::write(&f, b"0123456789").unwrap();
        let s = |p: &Path| p.to_str().unwrap().to_string();
        assert_eq!(read_file(&g, &s(&f), 100), Ok(b"0123456789".to_vec()));
        assert_eq!(read_file(&g, &s(&f), 3), Ok(b"0123".to_vec()), "max + 1 bytes: the caller sees a file above max");
        assert_eq!(read_file(&g, &s(&d.path().join("none")), 3), Err(ReadError::NotFound));
        assert_eq!(read_file(&g, &s(d.path()), 3), Err(ReadError::NotAFile));
        #[cfg(unix)]
        {
            let l = d.path().join("l");
            std::os::unix::fs::symlink(&f, &l).unwrap();
            assert_eq!(read_file(&g, &s(&l), 100), Err(ReadError::NotAFile), "a link is not followed");
        }
        assert_eq!(read_file(&g, "a.txt", 100), Err(ReadError::Unreadable));
        assert_eq!(read_file(&grant(d.path(), "", None), &s(&f), 100), Err(ReadError::Unreadable));
    }

    /// Review R4 (D32): a `zygo-work` that is not the first-party identity gets no `work-units` call, though its
    /// manifest declares `work_units = true`.
    #[test]
    fn work_units_needs_the_first_party_identity() {
        let d = tempfile::tempdir().unwrap();
        let g = grant_as(d.path(), "work_units = true", Some("{}"), false);
        let f = d.path().join("a.txt");
        std::fs::write(&f, b"0123456789").unwrap();
        assert_eq!(read_file(&g, f.to_str().unwrap(), 100), Err(ReadError::Unreadable));
        assert_eq!(read_tail(&g, f.to_str().unwrap(), 100), None);
        assert_eq!(facts(&g), None);
        assert!(write(&g, &serde_json::to_string(&row("S1")).unwrap()).is_err());
    }
}
