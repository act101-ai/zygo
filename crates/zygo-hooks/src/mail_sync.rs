//! The parts of mail sync that stay in the core after the crate `zygo-mail-sync` moved into the plugin `zygo-mail`
//! (plugin host design PH§6.1, PH-22). They run where no plugin call fits:
//!
//! - the start of the sync child by the hooks (S§8.1, S§8.4): the `last_start` rate limit and the detached
//!   `<zygo> mail sync --ws-id <id> --background`, in each hook process, with no plugin engine;
//! - the reads of the session text (item 8, S§10.4): the member cache `mail/sync/members.json`;
//! - the reads of `zygo doctor` (the twin line, S§7.5) and of `zygo ws forget` (the outbox counts, S§9) and the
//!   command-start sweep of `outbox/refused/` and `outbox/tmp/` (S§9 last paragraph).
//!
//! The file forms are those of the plugin (`plugins/zygo-mail/src/sync/state.rs`, `registry.rs`, `outbox.rs`).
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use zygo_config::valid_mail_host;
use zygo_core::ids::valid_member_name;
use zygo_core::paths::Paths;

/// S§7.5 Twin: the check name that a stopped pass writes as `last_error`.
pub const TWIN_CHECK: &str = "twin";
/// S§7.5 Twin: the line the CLI prints.
pub const TWIN_LINE: &str =
    "zygo: another workspace writes with this mail identity (copied state?); run zygo mail sync --new-identity here, and set another [mail] host";

/// S§9: how old an `outbox/tmp/` file is before the sweep deletes it.
const TMP_MAX_AGE: Duration = Duration::from_secs(3600);

/// The paths of the sync state of one workspace (S§15; W§7.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncPaths {
    /// `<workspaces_dir>/<id>/mail` (M-C2).
    pub mail: PathBuf,
    /// `mail/outbox/`: messages to remote addresses that wait for a push (S§5 Outbox).
    pub outbox: PathBuf,
    /// `mail/outbox/tmp/`: partial writes.
    pub outbox_tmp: PathBuf,
    /// `mail/outbox/refused/`: messages the secret pass refused (S§8.3 step 11).
    pub refused: PathBuf,
    /// `mail/sync/`.
    pub sync: PathBuf,
    /// `mail/sync/incoming/` (S§8.5).
    pub incoming: PathBuf,
    /// `mail/sync/imported`: the imported log (S§8.5).
    pub imported: PathBuf,
    /// `mail/sync/identity` (S§5 Identity, S§7.5).
    pub identity: PathBuf,
    /// `mail/sync/state.json` (S§8.3).
    pub state: PathBuf,
    /// `mail/sync/members.json` (S§7.3).
    pub members: PathBuf,
    /// `mail/sync/lock` (S§8.3 step 3).
    pub lock: PathBuf,
    /// `mail/sync/again` (S§8.3 step 2).
    pub again: PathBuf,
    /// `mail/sync/last_start` (S§8.4).
    pub last_start: PathBuf,
    /// `<workspace_cache_dir>/<id>/mail-sync`: the side-branch worktree (S§6.3).
    pub worktree: PathBuf,
}

impl SyncPaths {
    /// The sync paths of workspace `ws_id`. An id that is not `^[0-9a-f]{16}$` (AU84) is `InvalidInput`, so no
    /// path leaves `workspaces_dir` or `workspace_cache_dir`. It creates nothing.
    pub fn new(paths: &Paths, ws_id: &str) -> io::Result<SyncPaths> {
        if !zygo_workspace::identity::valid_ws_id(ws_id) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "the workspace id is not 16 lower-case hex characters"));
        }
        let m = paths.workspaces_dir().join(ws_id).join("mail");
        let outbox = m.join("outbox");
        let sync = m.join("sync");
        Ok(SyncPaths {
            outbox_tmp: outbox.join("tmp"),
            refused: outbox.join("refused"),
            incoming: sync.join("incoming"),
            imported: sync.join("imported"),
            identity: sync.join("identity"),
            state: sync.join("state.json"),
            members: sync.join("members.json"),
            lock: sync.join("lock"),
            again: sync.join("again"),
            last_start: sync.join("last_start"),
            worktree: paths.workspace_cache_dir().join(ws_id).join("mail-sync"),
            mail: m,
            outbox,
            sync,
        })
    }
}

/// Opens `path` for reading with no link follow and no wait on a FIFO. `Ok(None)` when it does not exist; a link
/// or anything that is not a regular file is `InvalidInput`.
fn read_regular(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let refused = || io::Error::new(io::ErrorKind::InvalidInput, format!("{} is not a regular file", path.display()));
    let mut o = OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    #[cfg(not(unix))]
    match fs::symlink_metadata(path) {
        Ok(m) if !m.is_file() => return Err(refused()),
        _ => {}
    }
    let mut f = match o.open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        #[cfg(unix)]
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => return Err(refused()),
        Err(e) => return Err(e),
    };
    if !f.metadata()?.is_file() {
        return Err(refused());
    }
    let mut b = Vec::new();
    f.read_to_end(&mut b)?;
    Ok(Some(b))
}

/// W-C4, M-C4: `mail/` and the file's folder are checked (`0700`, no link), then `bytes` go to a temp file in it that
/// replaces `path`; the folder is synced.
fn write_file(sp: &SyncPaths, path: &Path, bytes: &[u8]) -> io::Result<()> {
    zygo_workspace::mail::ensure_mail_dir(&sp.mail)?;
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "write_atomic: the path has no folder"))?;
    zygo_workspace::mail::ensure_mail_dir(dir)?;
    zygo_core::session_dir::write_atomic(path, bytes).map_err(|e| match e.downcast::<io::Error>() {
        Ok(e) => e,
        Err(e) => io::Error::other(e),
    })?;
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(())
}

/// S§8.4: the start time of the last sync child, in Unix seconds; `None` when the file is missing or not a number.
pub fn read_last_start(sp: &SyncPaths) -> Option<u64> {
    let b = read_regular(&sp.last_start).ok()??;
    std::str::from_utf8(&b).ok()?.trim().parse::<u64>().ok()
}

/// S§8.4: writes the start time in its own file, atomically.
pub fn write_last_start(sp: &SyncPaths, unix: u64) -> io::Result<()> {
    write_file(sp, &sp.last_start, unix.to_string().as_bytes())
}

/// The whole seconds of `now` since the Unix epoch; `0` before it.
fn unix_secs(now: SystemTime) -> u64 {
    now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// S-C9: the clock, injected so no test depends on wall-clock time.
pub trait Clock: Send + Sync {
    fn now(&self) -> SystemTime;
}

/// The production clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// S§8.1, S-C9: the spawn of the sync child for a workspace.
pub trait Spawner: Send + Sync {
    fn spawn_sync(&self, ws_id: &str) -> io::Result<()>;
}

/// S§8.1: the production [`Spawner`]: `<zygo> mail sync --ws-id <id> --background` as a detached child.
#[derive(Debug, Clone)]
pub struct ChildSpawner {
    pub zygo: PathBuf,
}

impl ChildSpawner {
    /// The command of the child: stdin, stdout and stderr to `/dev/null`, on unix in `/` and in a new session
    /// (`setsid`).
    pub fn command(&self, ws_id: &str) -> Command {
        let mut cmd = Command::new(&self.zygo);
        cmd.args(["mail", "sync", "--ws-id", ws_id, "--background"]);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.current_dir("/");
            // SAFETY: the closure runs in the child between fork and exec and calls only `setsid`, which is
            // async-signal-safe; it allocates nothing.
            unsafe {
                cmd.pre_exec(|| if libc::setsid() == -1 { Err(io::Error::last_os_error()) } else { Ok(()) });
            }
        }
        cmd
    }
}

impl Spawner for ChildSpawner {
    // The caller does not wait for the child; a detached thread reaps it (`spawn_reaped`, S§8.1).
    fn spawn_sync(&self, ws_id: &str) -> io::Result<()> {
        spawn_reaped(self.command(ws_id)).map(|_| ())
    }
}

/// Starts `cmd` and moves the child into a detached thread that waits for it, so that no zombie stays in a
/// long-lived caller (MS-19 F1). In a short-lived caller (the hook) the thread ends with the process and `init` reaps
/// the child. Returns the pid of the child and the handle of the thread; the result of the wait is ignored.
pub fn spawn_reaped(mut cmd: Command) -> io::Result<(u32, JoinHandle<()>)> {
    let mut child = cmd.spawn()?;
    let pid = child.id();
    let handle = std::thread::Builder::new().name("zygo-sync-reap".into()).spawn(move || {
        let _ = child.wait();
    })?;
    Ok((pid, handle))
}

/// The seams of a start of the sync child by a hook (S§18): the paths, the clock and the spawner.
pub struct Env {
    pub paths: Paths,
    pub clock: Box<dyn Clock>,
    pub spawner: Box<dyn Spawner>,
}

/// S§8.4: `true` when no `last_start` is read, when `now - last_start >= gap`, or when `last_start` is later than
/// `now` (a clock set back, or a corrupt file).
pub fn due(sp: &SyncPaths, now: SystemTime, gap: Duration) -> bool {
    let Some(last) = read_last_start(sp) else { return true };
    unix_secs(now).checked_sub(last).is_none_or(|d| d >= gap.as_secs())
}

/// S§8.1, S§8.4: starts the sync child of `ws_id`. With `Some(gap)` it starts one only when [`due`], and writes
/// `last_start` first; a failed write gives one `log` line and no child. With `None` it starts one with no gap and
/// reads and writes no `last_start` (S§15). A child that cannot start gives one `log` line.
pub fn trigger(env: &Env, ws_id: &str, gap: Option<Duration>, log: &dyn Fn(&str)) {
    let sp = match SyncPaths::new(&env.paths, ws_id) {
        Ok(sp) => sp,
        Err(e) => return log(&format!("cannot start the mail sync child: {e}")),
    };
    if let Some(gap) = gap {
        let now = env.clock.now();
        if !due(&sp, now, gap) {
            return;
        }
        if let Err(e) = write_last_start(&sp, unix_secs(now)) {
            return log(&format!("cannot write mail/sync/last_start: {e}"));
        }
    }
    if let Err(e) = env.spawner.spawn_sync(ws_id) {
        log(&format!("cannot start the mail sync child: {e}"));
    }
}

/// `mail/sync/members.json` (S§7.3 Member cache, S-C8): the member names of each host, from the valid
/// registries. It holds names only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberCache {
    pub hosts: BTreeMap<String, Vec<String>>,
}

impl MemberCache {
    /// Each `<name>@<host>`, in host order, then names as stored.
    pub fn addresses(&self) -> Vec<String> {
        self.hosts.iter().flat_map(|(h, ns)| ns.iter().map(move |n| format!("{n}@{h}"))).collect()
    }
}

/// Writes the member cache, atomically; `mail/` is checked first (`0700`, no link, M-C4).
pub fn write_cache(sp: &SyncPaths, c: &MemberCache) -> io::Result<()> {
    write_file(sp, &sp.members, &serde_json::to_vec(c).map_err(io::Error::other)?)
}

/// The member cache. A missing, linked, unreadable or unparsable file is the empty cache. Only hosts in the host
/// form and names in the M§6 form are kept, checked at each read (AU84); a host left with no names is dropped.
pub fn read_cache(sp: &SyncPaths) -> MemberCache {
    let mut c = match read_regular(&sp.members) {
        Ok(Some(b)) => serde_json::from_slice::<MemberCache>(&b).unwrap_or_default(),
        _ => return MemberCache::default(),
    };
    c.hosts.retain(|h, ns| {
        ns.retain(|n| valid_member_name(n));
        valid_mail_host(h) && !ns.is_empty()
    });
    c
}

/// The `last_error` of `mail/sync/state.json`: the name of the check that failed last (S§8.3, S-C2). `None` with no
/// file, no value, or a file that is not a JSON object with a check name there.
pub fn last_error(sp: &SyncPaths) -> Option<String> {
    #[derive(Deserialize)]
    struct Last {
        #[serde(default)]
        last_error: Option<String>,
    }
    let b = read_regular(&sp.state).ok()??;
    let v: serde_json::Value = serde_json::from_slice(&b).ok()?;
    if !v.is_object() {
        return None;
    }
    let e = serde_json::from_value::<Last>(v).ok()?.last_error?;
    ((1..=64).contains(&e.len()) && e.bytes().all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-'))).then_some(e)
}

/// `true` when each of `dirs` is a folder (no link); `false` at the first that does not exist; an error at the first
/// that is not a folder.
fn real_dirs(dirs: &[&Path]) -> io::Result<bool> {
    for d in dirs {
        match fs::symlink_metadata(d) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{} is not a folder", d.display()))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

/// A message file name: `<ULID>.json` with the ULID in canonical upper-case Crockford form.
fn ulid_file(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".json") else { return false };
    stem.len() == 26
        && stem.bytes().all(|c| matches!(c, b'0'..=b'9' | b'A'..=b'H' | b'J' | b'K' | b'M' | b'N' | b'P'..=b'T' | b'V'..=b'Z'))
        && matches!(stem.as_bytes()[0], b'0'..=b'7')
}

/// The message files of the last folder of `dirs`, after the folder check of each: regular files (not links) named
/// `<ULID>.json`, by ULID (the name order). No folder is empty; a folder or entry that cannot be read is an error.
fn ulid_files(dirs: &[&Path]) -> io::Result<Vec<(String, PathBuf)>> {
    if !real_dirs(dirs)? {
        return Ok(Vec::new());
    }
    let Some(dir) = dirs.last() else { return Ok(Vec::new()) };
    let mut v = Vec::new();
    for e in fs::read_dir(dir)? {
        let e = e?;
        if !e.file_type()?.is_file() {
            continue;
        }
        if let Some(name) = e.file_name().to_str().filter(|n| ulid_file(n)) {
            v.push((name.trim_end_matches(".json").to_string(), e.path()));
        }
    }
    v.sort();
    Ok(v)
}

/// The messages in `mail/outbox/` that wait for a push, in ULID order: (ULID, path).
pub fn pending(sp: &SyncPaths) -> io::Result<Vec<(String, PathBuf)>> {
    ulid_files(&[&sp.mail, &sp.outbox])
}

/// The number of messages in `mail/outbox/`; no folder is 0, and one that cannot be read is an error (S§19 #20:
/// unsent mail is never taken for none).
pub fn count(sp: &SyncPaths) -> io::Result<usize> {
    pending(sp).map(|v| v.len())
}

/// The number of messages in `mail/outbox/refused/`; no folder is 0, and one that cannot be read is an error.
pub fn refused_count(sp: &SyncPaths) -> io::Result<usize> {
    ulid_files(&[&sp.mail, &sp.outbox, &sp.refused]).map(|v| v.len())
}

/// Deletes `outbox/refused/` files older than `keep` and `outbox/tmp/` files older than 1 h by `now` (S§9 last
/// paragraph). Queued `outbox/` files and `mail/sync/incoming/` are never touched. A `mail/`, `outbox/` or swept
/// folder that is a link or not a folder stops that folder's sweep, and a link in a swept folder is deleted itself,
/// never its target. Every error is ignored.
pub fn sweep_outbox(sp: &SyncPaths, keep: Duration, now: SystemTime) {
    for (dir, age) in [(&sp.refused, keep), (&sp.outbox_tmp, TMP_MAX_AGE)] {
        if !real_dirs(&[&sp.mail, &sp.outbox, dir]).unwrap_or(false) {
            continue;
        }
        let Ok(files) = fs::read_dir(dir) else { continue };
        for f in files.flatten() {
            let p = f.path();
            let Ok(meta) = fs::symlink_metadata(&p) else { continue };
            let Ok(m) = meta.modified() else { continue };
            if (meta.is_file() || meta.is_symlink()) && now.duration_since(m).is_ok_and(|d| d > age) {
                let _ = fs::remove_file(&p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MS-19 F1: the child of `spawn_reaped` is reaped once its thread ends: no `/proc/<pid>` stays (a zombie keeps
    /// one until a `wait`).
    #[cfg(target_os = "linux")]
    #[test]
    fn spawn_reaped_leaves_no_zombie() {
        let (pid, handle) = spawn_reaped(Command::new("true")).expect("spawn true");
        handle.join().expect("join the reap thread");
        let proc = PathBuf::from(format!("/proc/{pid}"));
        let state = fs::read_to_string(proc.join("stat")).ok();
        assert!(!proc.exists(), "child {pid} not reaped; /proc/{pid}/stat: {state:?}");
    }

    #[test]
    fn ulid_file_takes_only_the_canonical_form() {
        assert!(ulid_file("01ARZ3NDEKTSV4RRFFQ69G5FAV.json"));
        assert!(!ulid_file("81ARZ3NDEKTSV4RRFFQ69G5FAV.json"));
        assert!(!ulid_file("01arz3ndektsv4rrffq69g5fav.json"));
        assert!(!ulid_file("01ARZ3NDEKTSV4RRFFQ69G5FAV.tmp"));
        assert!(!ulid_file("01ARZ3NDEKTSV4RRFFQ69G5FA.json"));
    }
}
