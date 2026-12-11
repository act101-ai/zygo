//! The host functions that PH-23 adds to 1.1.0 for the workspace code of `zygo-workspace`: the member sessions
//! (`sessions`), the workspace entries of the approvals file (`approvals`) and the process facts and folder listing of
//! `probe`. Each one is a primitive of the core that a workspace move needs and WASI cannot give: a lock probe, a file
//! outside the roots, a signal, a proxy request, `/proc`.

use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use wasmtime::component::{ComponentType, Lift, Lower};
use zygo_core::session_dir::{self, SessionDir};

use super::env::Grant;
use super::ext::Kind;
use crate::manifest::FsRoot;

/// The most bytes read from a launcher's `pid` file (D21 of the workspaces design).
const PID_MAX_BYTES: u64 = 32;

/// The refusal of a `sessions` or `approvals` call when the plugin is not first-party or its manifest does not
/// declare `fs = ["workspace"]`: member sessions and workspace approvals are first-party workspace primitives (PH-23).
pub(crate) fn workspace_right(g: &Grant) -> Result<(), String> {
    if !g.first_party {
        return Err("right fs workspace for sessions/approvals is restricted to first-party plugins".to_string());
    }
    if g.fs.contains(&FsRoot::Workspace) {
        Ok(())
    } else {
        Err("right fs workspace is not granted: the manifest does not declare fs = [\"workspace\"]".to_string())
    }
}

/// The folder of the session `id`: `id` is 1 or more ASCII letters and digits (`valid_session_id` of the core), so it
/// names one folder of the sessions folder and no other path.
fn session_folder(g: &Grant, id: &str) -> Result<PathBuf, String> {
    workspace_right(g)?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(format!("invalid session id {id:?}"));
    }
    let dir = g.env.sessions_dir.as_ref().ok_or_else(|| "this zygo has no sessions folder".to_string())?;
    Ok(dir.join(id))
}

/// `sessions.live`: the core live rule (`session_dir::live`): the folder holds `token` and another holder locks its
/// `pid`. An invalid id or a missing right is not live.
pub(crate) fn live(g: &Grant, id: &str) -> bool {
    session_folder(g, id).is_ok_and(|d| session_dir::live(&d))
}

/// Whether `file` is a file of a session that `sessions.read` gives: `activity.json`, `settings.json`, `view.json`,
/// or `work/<name>.begin.json` with a name of 1 to 64 ASCII letters, digits, `_` and `-`. Never `token`, `url` or
/// `pid`; of `settings.json` only its `disableAllHooks` ([`settings_view`]).
fn readable(file: &str) -> bool {
    if matches!(file, "activity.json" | "settings.json" | "view.json") {
        return true;
    }
    file.strip_prefix("work/")
        .and_then(|f| f.strip_suffix(".begin.json"))
        .is_some_and(|n| (1..=64).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
}

/// `sessions.read`: at most `max` bytes of `file` of the session `id`, plus one byte that shows there was more;
/// `None` when the file does not exist. No link is followed and no FIFO is waited on (unix); a file that is not a
/// regular file is an error.
pub(crate) fn read(g: &Grant, id: &str, file: &str, max: u64) -> Result<Option<Vec<u8>>, String> {
    let dir = session_folder(g, id)?;
    if !readable(file) {
        return Err(format!("{file:?} is not a session file that the host gives"));
    }
    let path = dir.join(file);
    let mut o = fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    let f = match o.open(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{file}: {e}")),
    };
    let meta = f.metadata().map_err(|e| format!("{file}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("{file}: not a regular file"));
    }
    let mut bytes = Vec::new();
    f.take(max.saturating_add(1)).read_to_end(&mut bytes).map_err(|e| format!("{file}: {e}"))?;
    if file == "settings.json" {
        return settings_view(bytes, max).map(Some);
    }
    Ok(Some(bytes))
}

/// The part of a session's `settings.json` that a plugin gets (review R2): the top-level `disableAllHooks` alone, as a
/// JSON object (`{}` when it is absent or the file is not a JSON object). The file's `env` table holds the proxy token
/// header (`X-Zygo-Token` in `ANTHROPIC_CUSTOM_HEADERS`), and no plugin gets a token (PH§6.6). A file over `max` bytes
/// is an error, so no part of it is given.
fn settings_view(bytes: Vec<u8>, max: u64) -> Result<Vec<u8>, String> {
    if bytes.len() as u64 > max {
        return Err(format!("settings.json: larger than {max} bytes"));
    }
    let mut out = serde_json::Map::new();
    if let Ok(serde_json::Value::Object(mut o)) = serde_json::from_slice::<serde_json::Value>(&bytes)
        && let Some(v) = o.remove("disableAllHooks")
    {
        out.insert("disableAllHooks".to_string(), v);
    }
    serde_json::to_vec(&serde_json::Value::Object(out)).map_err(|e| format!("settings.json: {e}"))
}

/// `sessions.list-work`: the names in the folder `work` of the session `id`, sorted; empty when it does not exist.
pub(crate) fn list_work(g: &Grant, id: &str) -> Result<Vec<String>, String> {
    let dir = session_folder(g, id)?.join("work");
    match fs::symlink_metadata(&dir) {
        Ok(m) if m.is_dir() => {}
        Ok(_) => return Ok(Vec::new()),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("work: {e}")),
    }
    let mut names: Vec<String> =
        fs::read_dir(&dir).map_err(|e| format!("work: {e}"))?.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
    names.sort();
    Ok(names)
}

/// `sessions.proxy-status`: the proxy status of the session `id` as JSON text, within `timeout` (the plugin's `timeout_ms`, at most the time left of the call; the core client
/// of [`super::HostEnv::proxy_status`]).
pub(crate) fn proxy_status(g: &Grant, id: &str, timeout: Duration) -> Result<String, String> {
    let dir = session_folder(g, id)?;
    let f = g.env.proxy_status.as_ref().ok_or_else(|| "this zygo has no proxy status client".to_string())?;
    f(&dir, timeout)
}

/// `sessions.terminate`: SIGTERM to the launcher whose process id is in `<session>/pid` (D21 of the workspaces
/// design): verifies that another process still holds the exclusive lock on `pid` (preventing recycled-PID kills),
/// refuses values <= 1, sends SIGTERM, and only after SIGTERM succeeds closes any matching restore record.
pub(crate) fn terminate(g: &Grant, id: &str) -> Result<(), String> {
    use zygo_core::file_lock::{FileLock, Mode, NotLocked, TryLockError};
    let dir = session_folder(g, id)?;
    let pid_path = SessionDir::new(dir).root.join(session_dir::PID_FILE);
    let mut o = fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    let file = o.open(&pid_path).map_err(|e| e.to_string())?;
    let mut text = String::new();
    (&file).take(PID_MAX_BYTES).read_to_string(&mut text).map_err(|e| e.to_string())?;
    let pid: i32 = text.trim().parse().map_err(|_| format!("pid file holds no process id: {}", zygo_core::esc(text.trim())))?;
    if pid <= 1 {
        return Err(format!("pid file holds {pid}, which no launcher has"));
    }
    match FileLock::try_lock(file, Mode::Exclusive) {
        Ok(held) => {
            drop(held);
            return Err("launcher pid file is not locked; session already exited".into());
        }
        Err(NotLocked { error: TryLockError::WouldBlock, .. }) => {}
        Err(NotLocked { error, .. }) => return Err(error.to_string()),
    }
    #[cfg(unix)]
    {
        // SAFETY: a plain `kill`; `pid` is above 1 and its `pid` file lock is actively held by the launcher.
        if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        // Close the restore record only after SIGTERM succeeded.
        let _ = zygo_core::restore_record::RestoreStore::at(&zygo_core::paths::Paths::from_env()).close(id);
        Ok(())
    }
    #[cfg(not(unix))]
    {
        Err("signals need unix".into())
    }
}

/// `approvals.approved`: the workspace entry `(ws-id, digest)` is in the approvals file
/// (`zygo_config::repo_def::is_workspace_approved_in`); an unreadable file approves nothing.
pub(crate) fn approved(g: &Grant, ws_id: &str, digest: &str) -> bool {
    workspace_right(g).is_ok() && g.env.approvals_file.as_deref().is_some_and(|f| zygo_config::repo_def::is_workspace_approved_in(f, ws_id, digest))
}

/// `approvals.approve`: adds the workspace entry once (`zygo_config::repo_def::approve_workspace_in`): true when it
/// was added, false when it was there.
pub(crate) fn approve(g: &Grant, ws_id: &str, digest: &str) -> Result<bool, String> {
    workspace_right(g)?;
    let file = g.env.approvals_file.as_deref().ok_or_else(|| "this zygo has no approvals file".to_string())?;
    match zygo_config::repo_def::approve_workspace_in(file, ws_id, digest) {
        Ok(zygo_config::repo_def::Stored::Added) => Ok(true),
        Ok(zygo_config::repo_def::Stored::AlreadyPresent) => Ok(false),
        Err(e) => Err(format!("{e:#}")),
    }
}

/// `probe.proc-facts`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct ProcFacts {
    /// The link text of `/proc/<pid>/ns/mnt`; empty on a system with no `/proc`.
    #[component(name = "mnt-ns")]
    pub mnt_ns: String,
    /// The link text of `/proc/<pid>/ns/pid`; empty on a system with no `/proc`.
    #[component(name = "pid-ns")]
    pub pid_ns: String,
    /// `/proc/<pid>/comm` without its final newline; none on a system with no `/proc`.
    pub comm: Option<String>,
}

/// `self` or 1 to 10 ASCII digits: a value that names one process and no other path.
fn valid_pid_text(pid: &str) -> bool {
    pid == "self" || ((1..=10).contains(&pid.len()) && pid.bytes().all(|b| b.is_ascii_digit()))
}

/// `probe.process`: the namespaces and the name of the process `pid` (`self` or digits), as `proc_identity` of the
/// core reads them; none when `pid` is not valid or a fact cannot be read. Other systems: empty namespaces and no
/// name for every valid `pid`.
pub(crate) fn process(pid: &str) -> Option<ProcFacts> {
    if !valid_pid_text(pid) {
        return None;
    }
    #[cfg(target_os = "linux")]
    {
        let link = |ns: &str| fs::read_link(format!("/proc/{pid}/ns/{ns}")).ok().map(|p| p.to_string_lossy().into_owned());
        let comm = fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        Some(ProcFacts { mnt_ns: link("mnt")?, pid_ns: link("pid")?, comm: Some(comm.trim_end_matches('\n').to_string()) })
    }
    #[cfg(not(target_os = "linux"))]
    {
        Some(ProcFacts { mnt_ns: String::new(), pid_ns: String::new(), comm: None })
    }
}

/// The most bytes of a `cgroup` file that `probe.cgroup` gives.
const CGROUP_MAX: u64 = 64 * 1024;

/// `probe.cgroup`: the text of `/proc/<pid>/cgroup`, at most 64 KiB; none when `pid` is not 1 to 10 digits, the
/// file is longer than 64 KiB or the file cannot be read.
pub(crate) fn cgroup(pid: &str) -> Option<String> {
    cgroup_in(Path::new("/proc"), pid)
}

/// [`cgroup`] in the folder `proc`: the test seam of this crate. The file is opened with no link followed at its
/// last part (unix).
pub(crate) fn cgroup_in(proc: &Path, pid: &str) -> Option<String> {
    if pid == "self" || !valid_pid_text(pid) || !proc.is_absolute() {
        return None;
    }
    let mut o = fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    let f = o.open(proc.join(pid).join("cgroup")).ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    f.take(CGROUP_MAX + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= CGROUP_MAX).then_some(text)
}

/// `probe.list-dir`: the names and kinds of the entries of an absolute folder, sorted by name; links are not followed
/// and no entry is opened. A name that is not UTF-8 is left out.
pub(crate) fn list_dir(path: &str) -> Result<Vec<(String, Kind)>, String> {
    let p = Path::new(path);
    if !p.is_absolute() {
        return Err(format!("{path}: not an absolute path"));
    }
    let mut out = Vec::new();
    for e in fs::read_dir(p).map_err(|e| e.to_string())? {
        let e = e.map_err(|e| e.to_string())?;
        let Ok(name) = e.file_name().into_string() else { continue };
        let Some(meta) = super::ext::stat(&e.path().to_string_lossy(), false) else { continue };
        out.push((name, meta.kind));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// `probe.realpath`: `std::fs::canonicalize` of an absolute path (with the Windows verbatim prefix removed, as
/// `zygo_core::paths::canonical`); none for a relative path, a path that cannot be resolved or one that is not UTF-8.
pub(crate) fn realpath(path: &str) -> Option<String> {
    let p = Path::new(path);
    if !p.is_absolute() {
        return None;
    }
    zygo_core::paths::canonical(p).ok()?.into_os_string().into_string().ok()
}

/// `probe.read-link`: the text of the link at the absolute `path` (`std::fs::read_link`), never what it names; none for
/// a relative path, a path that is not a link or cannot be read, or a text that is not UTF-8. The scope guard of
/// `zygo-work` judges a dangling link by its target (G9, PH-24); WASI cannot read a link outside the roots.
pub(crate) fn read_link(path: &str) -> Option<String> {
    let p = Path::new(path);
    if !p.is_absolute() {
        return None;
    }
    fs::read_link(p).ok()?.into_os_string().into_string().ok()
}

/// `probe.home`: the home folder of the zygo process, as the core's pool rule reads it (`zygo_workspace::pool::home`):
/// `HOME` (`USERPROFILE` on Windows) when it is absolute, else the OS home folder; none when neither is an absolute
/// path, or the path is not UTF-8.
pub(crate) fn home() -> Option<String> {
    home_with(&|k| std::env::var_os(k))
}

/// [`home`] with the environment `var`.
pub(crate) fn home_with(var: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> Option<String> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    var(key)
        .map(std::path::PathBuf::from)
        .filter(|h| h.is_absolute())
        .or_else(std::env::home_dir)
        .filter(|h| h.is_absolute())?
        .into_os_string()
        .into_string()
        .ok()
}

#[cfg(all(test, unix))]
mod cgroup_tests {
    use super::*;

    fn text_of(len: usize) -> Option<String> {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("7")).unwrap();
        std::fs::write(d.path().join("7/cgroup"), "a".repeat(len)).unwrap();
        cgroup_in(d.path(), "7")
    }

    /// A file of `CGROUP_MAX` bytes gives its text; one byte more gives none, as the core refuses it.
    #[test]
    fn probe_cgroup_over_64_kib_is_none() {
        let max = CGROUP_MAX as usize;
        assert_eq!(text_of(max).map(|t| t.len()), Some(max));
        assert_eq!(text_of(max + 1), None);
        assert_eq!(text_of(0).as_deref(), Some(""));
    }
}
