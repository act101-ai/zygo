//! `session-files` (D64): the files of the calling session's own folder that a first-party plugin shares with the core
//! at the core's paths. The `session` root of every plugin is `<session>/plugins-state/<name>/` (PH§6.6); a plugin
//! of [`crate::first_party::SESSION_FILES`], as its first-party identity, reaches the files of its list here and no
//! other file of the session folder: never `token`, `url`, `pid` or `settings.json`.

use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use wasmtime::component::{ComponentType, Lift, Lower};

use super::env::Grant;
use super::ext::{Held, LockMode};
use super::roots::MAX_READ;

/// What a call does with a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Read,
    Write,
    Append,
    Remove,
    Lock,
}

/// `session-files.chunk`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct Chunk {
    pub size: u64,
    pub bytes: Vec<u8>,
}

/// An agent name of the work log: 1 to 64 ASCII letters, digits, `_` and `-` (`check_agent` of the work log).
fn agent_name(n: &str) -> bool {
    (1..=64).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Whether the plugin `plugin` may do `op` on `file` of its session folder.
fn listed(plugin: &str, file: &str, op: Op) -> bool {
    match plugin {
        "zygo-work" => {
            if matches!(file, "plan-status.json" | "lead-edit-base.json" | "execute-run.json") {
                return op != Op::Append && op != Op::Lock;
            }
            let Some(name) = file.strip_prefix("work/") else { return false };
            let ends = |suffix: &str| name.strip_suffix(suffix).is_some_and(agent_name);
            (ends(".jsonl") && op != Op::Lock) || (ends(".begin.json") && op != Op::Append && op != Op::Lock) || (ends(".lock") && op == Op::Lock)
        }
        "zygo-workspace" => match file {
            "activity.json" | "view.json" | "mail-seen.json" | "mail-offered.json" => op != Op::Append && op != Op::Lock,
            "activity.lock" => op == Op::Lock,
            "session.log" => op == Op::Append,
            _ => false,
        },
        _ => false,
    }
}

/// The host path of `file` for `op`, or why the plugin may not reach it. Only the first-party identity of a plugin of
/// [`super::HostEnv::session_files`] gets a file, and only a file of its list. A write, an append or a lock makes the
/// folder `work` (mode 0700) when it is missing; a `work` that is a link or not a folder is refused.
pub(crate) fn path(g: &Grant, file: &str, op: Op) -> Result<PathBuf, String> {
    if !g.first_party || !g.env.session_files.contains(&g.name) {
        return Err(format!("session-files is only for the first-party plugins {}", crate::first_party::SESSION_FILES.join(", ")));
    }
    if !listed(&g.name, file, op) {
        return Err(format!("{file:?} is not a session file that the host gives {} for this call", g.name));
    }
    let dir = &g.env.session_dir;
    match fs::symlink_metadata(dir) {
        Ok(m) if m.is_dir() => {}
        Ok(_) => return Err("the session folder is not a folder".to_string()),
        Err(e) => return Err(format!("the session folder: {e}")),
    }
    if file.starts_with("work/") {
        let work = dir.join("work");
        match fs::symlink_metadata(&work) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err("work: not a folder".to_string()),
            Err(e) if e.kind() == ErrorKind::NotFound && matches!(op, Op::Write | Op::Append | Op::Lock) => {
                let mut b = fs::DirBuilder::new();
                #[cfg(unix)]
                std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
                match b.create(&work) {
                    Ok(()) => {}
                    Err(e) if e.kind() == ErrorKind::AlreadyExists && work.symlink_metadata().is_ok_and(|m| m.is_dir()) => {}
                    Err(e) => return Err(format!("work: {e}")),
                }
            }
            Err(_) => {}
        }
    }
    Ok(dir.join(file))
}

/// Open `file` for a read with no link followed and no wait on a FIFO (unix); `None` when it does not exist. A file
/// that is not a regular file is an error.
fn open_read(g: &Grant, file: &str) -> Result<Option<fs::File>, String> {
    let p = path(g, file, Op::Read)?;
    let mut o = fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    #[cfg(not(unix))]
    if fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("{file}: is a link; not read"));
    }
    let f = match o.open(&p) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{file}: {e}")),
    };
    if !f.metadata().is_ok_and(|m| m.is_file()) {
        return Err(format!("{file}: not a regular file"));
    }
    Ok(Some(f))
}

/// `session-files.read-at`.
pub(crate) fn read_at(g: &Grant, file: &str, offset: u64, max: u64) -> Result<Option<Chunk>, String> {
    let Some(mut f) = open_read(g, file)? else { return Ok(None) };
    let size = f.metadata().map_err(|e| format!("{file}: {e}"))?.len();
    let mut bytes = Vec::new();
    f.seek(SeekFrom::Start(offset)).map_err(|e| format!("{file}: {e}"))?;
    f.take(max.min(MAX_READ)).read_to_end(&mut bytes).map_err(|e| format!("{file}: {e}"))?;
    Ok(Some(Chunk { size, bytes }))
}

/// `session-files.read-tail`.
pub(crate) fn read_tail(g: &Grant, file: &str, max: u64) -> Result<Option<Chunk>, String> {
    let Some(mut f) = open_read(g, file)? else { return Ok(None) };
    let size = f.metadata().map_err(|e| format!("{file}: {e}"))?.len();
    let max = max.min(MAX_READ);
    let mut bytes = Vec::new();
    f.seek(SeekFrom::Start(size.saturating_sub(max))).map_err(|e| format!("{file}: {e}"))?;
    f.take(max).read_to_end(&mut bytes).map_err(|e| format!("{file}: {e}"))?;
    Ok(Some(Chunk { size, bytes }))
}

/// `session-files.write`: the data goes to a temporary file of the same folder (mode 0600) first, then takes the
/// file's name in one rename; a failed write leaves the old file as it was.
pub(crate) fn write(g: &Grant, file: &str, data: &[u8]) -> Result<(), String> {
    let p = path(g, file, Op::Write)?;
    if data.len() as u64 > MAX_READ {
        return Err(format!("{file}: larger than {MAX_READ} bytes"));
    }
    let (Some(parent), Some(name)) = (p.parent(), p.file_name()) else { return Err(format!("{file}: not a file path")) };
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let n = WRITES.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{}.{}-{n}.zygo-tmp", name.to_string_lossy(), std::process::id()));
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let written = o.open(&tmp).and_then(|mut f| f.write_all(data).and_then(|()| f.sync_all())).and_then(|()| fs::rename(&tmp, &p));
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(format!("{file}: {e}"));
    }
    Ok(())
}

/// `session-files.append`.
pub(crate) fn append(g: &Grant, file: &str, data: &[u8]) -> Result<(), String> {
    let p = path(g, file, Op::Append)?;
    let mut o = fs::OpenOptions::new();
    o.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    #[cfg(not(unix))]
    if fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("{file}: is a link; not written"));
    }
    let mut f = o.open(&p).map_err(|e| format!("{file}: {e}"))?;
    if !f.metadata().is_ok_and(|m| m.is_file()) {
        return Err(format!("{file}: not a regular file"));
    }
    f.write_all(data).map_err(|e| format!("{file}: {e}"))
}

/// `session-files.remove`: true when the file was there. A folder is not removed.
pub(crate) fn remove(g: &Grant, file: &str) -> Result<bool, String> {
    let p = path(g, file, Op::Remove)?;
    match fs::symlink_metadata(&p) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("{file}: {e}")),
        Ok(m) if m.is_dir() => return Err(format!("{file}: a folder")),
        Ok(_) => {}
    }
    match fs::remove_file(&p) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{file}: {e}")),
    }
}

/// `session-files.lock`: the lock of `lock.acquire` on the file.
pub(crate) fn lock(g: &Grant, file: &str, mode: LockMode, wait: Duration) -> Result<Option<Held>, String> {
    let p = path(g, file, Op::Lock)?;
    super::ext::acquire_at(&p, file, mode, wait)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use super::*;
    use crate::imports::env::HostEnv;
    use crate::manifest::Manifest;

    /// The grant of the plugin `name` over the session folder `<dir>/s`; `first_party` is its identity.
    fn grant(dir: &std::path::Path, name: &str, first_party: bool) -> Grant {
        let text = format!("name = \"{name}\"\nversion = \"1.0.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n");
        let m: Manifest = toml::from_str(&text).unwrap();
        let session = dir.join("s");
        std::fs::create_dir_all(&session).unwrap();
        let env = HostEnv {
            data_dir: dir.join("data"),
            session_dir: session,
            repo: None,
            workspace: None,
            workspace_cache: None,
            config: toml::Table::new(),
            session: Default::default(),
            results_dir: dir.join("results"),
            git: Arc::new(|d: &std::path::Path| {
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
            session_files: crate::first_party::SESSION_FILES.iter().map(|s| s.to_string()).collect(),
            repository_loadout: None,
            user_sets: None,
            team_limit: None,
            usage_db: None,
            work_facts: None,
            text_secret: None,
            idle: None,
        };
        Grant::new(&m, first_party, Arc::new(env))
    }

    /// D64: no plugin reaches `token`, `url`, `pid` or `settings.json` of its session, or a path outside its list.
    #[test]
    fn the_token_files_are_never_given() {
        let d = tempfile::tempdir().unwrap();
        for name in ["zygo-work", "zygo-workspace"] {
            let g = grant(d.path(), name, true);
            for f in ["token", "url", "pid", "settings.json", "plugins.json", "work/../token", "work/a/b.jsonl", "/etc/passwd", "", "work/.jsonl"] {
                std::fs::write(d.path().join("s/token"), "secret").unwrap();
                assert!(read_at(&g, f, 0, 100).is_err(), "{name} read {f}");
                assert!(read_tail(&g, f, 100).is_err(), "{name} read-tail {f}");
                assert!(write(&g, f, b"x").is_err(), "{name} write {f}");
                assert!(append(&g, f, b"x").is_err(), "{name} append {f}");
                assert!(remove(&g, f).is_err(), "{name} remove {f}");
                assert!(lock(&g, f, LockMode::Exclusive, Duration::ZERO).is_err(), "{name} lock {f}");
            }
            assert_eq!(std::fs::read_to_string(d.path().join("s/token")).unwrap(), "secret");
        }
    }

    /// D64: only the first-party identity of a plugin of the list gets its files.
    #[test]
    fn only_the_first_party_identity_gets_the_files() {
        let d = tempfile::tempdir().unwrap();
        for (name, first_party) in [("zygo-work", false), ("zygo-workspace", false), ("alpha", true), ("zygo-mail", true)] {
            let g = grant(d.path(), name, first_party);
            let e = write(&g, "plan-status.json", b"x").unwrap_err();
            assert!(e.starts_with("session-files is only for the first-party plugins"), "{name}: {e}");
            assert!(read_at(&g, "activity.json", 0, 10).is_err(), "{name}");
        }
        assert!(!d.path().join("s/plan-status.json").exists());
    }

    /// D64: the files of `zygo-work`: the plan report, the lead edit files and the work log of an agent; the folder
    /// `work` is made by a write, an append or a lock.
    #[test]
    fn zygo_work_reads_and_writes_its_files() {
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "zygo-work", true);
        assert_eq!(read_at(&g, "plan-status.json", 0, 100), Ok(None));
        write(&g, "plan-status.json", b"{\"v\":1}").unwrap();
        assert_eq!(std::fs::read(d.path().join("s/plan-status.json")).unwrap(), b"{\"v\":1}");
        assert_eq!(read_at(&g, "plan-status.json", 0, 100), Ok(Some(Chunk { size: 7, bytes: b"{\"v\":1}".to_vec() })));
        assert_eq!(remove(&g, "plan-status.json"), Ok(true));
        assert_eq!(remove(&g, "plan-status.json"), Ok(false));

        let held = lock(&g, "work/main.lock", LockMode::Exclusive, Duration::ZERO).unwrap().expect("free");
        assert!(lock(&g, "work/main.lock", LockMode::Exclusive, Duration::from_millis(10)).unwrap().is_none(), "held");
        drop(held);
        append(&g, "work/main.jsonl", b"one\n").unwrap();
        append(&g, "work/main.jsonl", b"two\n").unwrap();
        assert_eq!(read_tail(&g, "work/main.jsonl", 4), Ok(Some(Chunk { size: 8, bytes: b"two\n".to_vec() })));
        assert_eq!(read_at(&g, "work/main.jsonl", 4, 100), Ok(Some(Chunk { size: 8, bytes: b"two\n".to_vec() })));
        write(&g, "work/main.begin.json", b"{}").unwrap();
        assert!(append(&g, "work/main.begin.json", b"x").is_err(), "a begin file is written whole");
        assert!(write(&g, "work/main.lock", b"x").is_err(), "a lock file is only locked");
        assert!(append(&g, "session.log", b"x").is_err(), "a file of zygo-workspace");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &str| std::fs::metadata(d.path().join("s").join(p)).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode("work"), mode("work/main.jsonl"), mode("work/main.begin.json")), (0o700, 0o600, 0o600));
        }
    }

    /// D64: the files of `zygo-workspace`: the activity, its lock, the view, the mail id files and the session log
    /// (append only).
    #[test]
    fn zygo_workspace_reads_and_writes_its_files() {
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "zygo-workspace", true);
        write(&g, "activity.json", b"{}").unwrap();
        write(&g, "view.json", b"{\"v\":2}").unwrap();
        write(&g, "mail-seen.json", b"[]").unwrap();
        assert_eq!(read_at(&g, "view.json", 0, 100).unwrap().unwrap().bytes, b"{\"v\":2}");
        assert_eq!(remove(&g, "mail-offered.json"), Ok(false));
        let held = lock(&g, "activity.lock", LockMode::Exclusive, Duration::ZERO).unwrap().expect("free");
        drop(held);
        append(&g, "session.log", b"line\n").unwrap();
        assert_eq!(std::fs::read(d.path().join("s/session.log")).unwrap(), b"line\n");
        assert!(read_at(&g, "session.log", 0, 100).is_err(), "the log is append only");
        assert!(write(&g, "plan-status.json", b"x").is_err(), "a file of zygo-work");
    }

    /// No link is followed and an entry that is not a regular file is refused.
    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed() {
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "zygo-workspace", true);
        std::fs::write(d.path().join("s/token"), "secret").unwrap();
        std::os::unix::fs::symlink(d.path().join("s/token"), d.path().join("s/view.json")).unwrap();
        assert!(read_at(&g, "view.json", 0, 100).is_err());
        std::os::unix::fs::symlink(d.path().join("s/token"), d.path().join("s/session.log")).unwrap();
        assert!(append(&g, "session.log", b"x").is_err());
        assert_eq!(std::fs::read_to_string(d.path().join("s/token")).unwrap(), "secret");
        std::fs::create_dir(d.path().join("s/activity.json")).unwrap();
        assert!(read_at(&g, "activity.json", 0, 100).is_err());
        let w = grant(d.path(), "zygo-work", true);
        std::os::unix::fs::symlink(d.path(), d.path().join("s/work")).unwrap();
        assert!(append(&w, "work/main.jsonl", b"x").is_err(), "a work folder that is a link");
    }
}
