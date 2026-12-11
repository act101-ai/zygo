//! The host functions of the interfaces that `zygo:host@1.1.0` adds (D41 to D48): `invocation`, `member`,
//! `core-config`, `lock`, `secrets` and `probe`. `spawn` and `git-ext` are in `process`.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use wasmtime::component::{ComponentType, Lift, Lower};
use zygo_core::file_lock::{FileLock, Mode, NotLocked, TryLockError};
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;

use super::env::{ConfigScope, Grant, IdleAnswer};
use super::roots::{self, Access};
use crate::manifest::CREDENTIAL_SECTIONS;

/// `member.facts`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct MemberFacts {
    pub workspace: String,
    pub pane: String,
    pub direct: bool,
    pub mail: bool,
}

/// `member.get`: the member marker of the session view of the session folder, with the view's `mail` flag; `None`
/// with no view or no marker (D47).
pub(crate) fn member(g: &Grant) -> Option<MemberFacts> {
    let view = SessionView::load(&SessionDir::new(g.env.session_dir.clone())).ok()?;
    let w = view.workspace?;
    Some(MemberFacts { workspace: w.member.ws_id, pane: w.member.pane, direct: w.member.direct, mail: view.mail })
}

/// `core-config.section`: a section that the manifest lists (`config = [...]`), from the loader of the environment.
pub(crate) fn section(g: &Grant, name: &str, scope: ConfigScope) -> Result<Option<String>, String> {
    if !g.config.iter().any(|c| c == name) {
        return Err(format!("config section {name} is not declared: the manifest needs config = [\"{name}\"]"));
    }
    match &g.env.core_config {
        Some(load) => load(name, scope)?.map(|text| crate::manifest::without_token(name, &text)).transpose(),
        None => Err("the core config is not available".to_string()),
    }
}

/// `core-config.user-sets` (PH-23, R§10): whether the user config file sets the dotted key `key`, for a key whose
/// first part is a section that the manifest lists (`config = [...]`). A credential key is never set for a plugin (D3,
/// D5): a key under [`CREDENTIAL_SECTIONS`] and `server.token` give `false`, whatever the user config holds.
pub(crate) fn user_sets(g: &Grant, key: &str) -> Result<bool, String> {
    // The reader parses the key with `split_key` and answers for the longest recorded prefix: decide on the same
    // parse, not on the raw text.
    let segs = zygo_config::layers::split_key(key);
    let section = segs.first().map(String::as_str).unwrap_or_default();
    if CREDENTIAL_SECTIONS.contains(&section) || segs.starts_with(&["server".to_string(), "token".to_string()]) {
        return Ok(false);
    }
    if !g.config.iter().any(|c| c == section) {
        return Err(format!("config section {section} is not declared: the manifest needs config = [\"{section}\"]"));
    }
    match &g.env.user_sets {
        Some(read) => read(key),
        None => Err("the core config is not available".to_string()),
    }
}

/// `core-config.team-max-members` (PH-23, R§9.4, R§12): the caller's team read, for a plugin that declares
/// `config = ["limits"]`.
pub(crate) fn team_max_members(g: &Grant) -> Result<super::env::TeamLimit, String> {
    if !g.config.iter().any(|c| c == "limits") {
        return Err("config section limits is not declared: the manifest needs config = [\"limits\"]".to_string());
    }
    match &g.env.team_limit {
        Some(read) => read(),
        None => Err("the team read of the caller is not available".to_string()),
    }
}

/// `core-config.workspace-files`: the caller's read, for a plugin that declares `config = ["workspace"]`; none for any
/// other plugin.
pub(crate) fn workspace_files(g: &Grant) -> Option<super::env::RepositoryLoadout> {
    g.config.iter().any(|c| c == "workspace").then_some(g.env.repository_loadout).flatten()
}

/// `lock.mode`.
#[allow(dead_code)] // made only by the lift of a plugin's argument
#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(enum)]
#[repr(u8)]
pub enum LockMode {
    #[component(name = "shared")]
    Shared,
    #[component(name = "exclusive")]
    Exclusive,
}

/// The host side of a `lock.held` handle.
pub struct Held(#[allow(dead_code)] FileLock);

/// The wait between two tries of a lock (the poll of the core's lock files).
const LOCK_POLL: Duration = Duration::from_millis(5);

/// `lock.acquire`: open or create the root file `path` (no link followed, not blocking on a FIFO), mode 0600, and take
/// its lock within `wait` (the plugin's `wait_ms`, at most the time left of the call); then the locked file must still be the file at `path` (same device and inode). `None`:
/// another holder kept the lock for the whole wait. The error text starts with `not found:` when a folder of the path
/// does not exist, and with `moved:` when the locked file is no longer at the path.
pub(crate) fn acquire(g: &Grant, path: &str, mode: LockMode, wait: Duration) -> Result<Option<Held>, String> {
    let (file, _) = roots::resolve(g, path, Access::Write)?;
    acquire_at(&file, path, mode, wait)
}

/// [`acquire`] of the host file `file`, named `path` in the error texts (`session-files.lock`, D64).
pub(crate) fn acquire_at(file: &Path, path: &str, mode: LockMode, wait: Duration) -> Result<Option<Held>, String> {
    let file = file.to_path_buf();
    let mut o = fs::OpenOptions::new();
    o.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let f = match o.open(&file) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(format!("not found: {path}: {e}")),
        Err(e) => return Err(format!("{path}: {e}")),
    };
    if !f.metadata().is_ok_and(|m| m.is_file()) {
        return Err(format!("{path}: not a regular file"));
    }
    let deadline = Instant::now().checked_add(wait);
    let want = match mode {
        LockMode::Shared => Mode::Shared,
        LockMode::Exclusive => Mode::Exclusive,
    };
    let mut f = f;
    let held = loop {
        match FileLock::try_lock(f, want) {
            Ok(l) => break l,
            Err(NotLocked { error: TryLockError::Error(e), .. }) => return Err(format!("{path}: {e}")),
            Err(NotLocked { file, error: TryLockError::WouldBlock }) => {
                if deadline.is_some_and(|d| Instant::now() >= d) {
                    return Ok(None);
                }
                std::thread::sleep(deadline.map_or(LOCK_POLL, |d| LOCK_POLL.min(d.saturating_duration_since(Instant::now()))));
                f = file;
            }
        }
    };
    if !lock_is_at(held.file(), &file) {
        return Err(format!("moved: {path}: the locked file is no longer at the path"));
    }
    Ok(Some(Held(held)))
}

/// The locked file is still the file at `path`: the same device and inode, no link followed (unix).
fn lock_is_at(lock: &fs::File, path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (lock.metadata(), fs::symlink_metadata(path)) {
            (Ok(open), Ok(at)) => (open.dev(), open.ino()) == (at.dev(), at.ino()),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (lock, path);
        true
    }
}

/// `secrets.outcome`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(variant)]
pub enum SecretOutcome {
    #[component(name = "clear")]
    Clear,
    #[component(name = "finding")]
    Finding(Vec<String>),
    #[component(name = "could-not-run")]
    CouldNotRun(String),
}

/// `secrets.check`: the send-time secret pass of mail sync S§8.6 (`zygo_redact::secret_pass::check`) on the message
/// `json`, with the redaction config of the user scope and the act-lite store of the checkout `root` (D48).
pub(crate) fn secrets(g: &Grant, json: &str, root: &str) -> SecretOutcome {
    let Ok(msg) = serde_json::from_str::<serde_json::Value>(json) else {
        return SecretOutcome::CouldNotRun("message_json".to_string());
    };
    let redaction = match g.env.core_config.as_ref().map(|load| load("redaction", ConfigScope::User)) {
        Some(Ok(Some(text))) => match toml::from_str::<zygo_config::schema::RedactionConfig>(&text) {
            Ok(r) => r,
            Err(_) => return SecretOutcome::CouldNotRun("redaction_patterns".to_string()),
        },
        Some(Ok(None)) => zygo_config::schema::RedactionConfig::default(),
        Some(Err(_)) | None => return SecretOutcome::CouldNotRun("redaction_patterns".to_string()),
    };
    match zygo_redact::secret_pass::check(&msg, &redaction, Path::new(root), &g.env.secret_policy) {
        zygo_redact::secret_pass::Outcome::Clear => SecretOutcome::Clear,
        zygo_redact::secret_pass::Outcome::Finding(ids) => SecretOutcome::Finding(ids),
        zygo_redact::secret_pass::Outcome::CouldNotRun(c) => SecretOutcome::CouldNotRun(c.to_string()),
    }
}

/// `secrets.text-check`: the secret pass of the session on one text (PH-24, the store rule of `plan_status`); a host
/// with no pass gives `could-not-run`.
pub(crate) fn text_secret(g: &Grant, text: &str) -> SecretOutcome {
    match &g.env.text_secret {
        Some(pass) => pass(text),
        None => SecretOutcome::CouldNotRun("no secret pass".to_string()),
    }
}

/// `probe.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(enum)]
#[repr(u8)]
pub enum Kind {
    #[component(name = "file")]
    File,
    #[component(name = "dir")]
    Dir,
    #[component(name = "link")]
    Link,
    #[component(name = "fifo")]
    Fifo,
    #[component(name = "socket")]
    Socket,
    #[component(name = "other")]
    Other,
}

/// `probe.meta`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct Meta {
    pub kind: Kind,
    pub uid: u32,
    pub mode: u32,
    pub dev: u64,
    pub ino: u64,
}

/// The refusal of a probe call when the manifest does not declare `probe = true`.
pub(crate) fn probe_right(g: &Grant) -> Result<(), String> {
    if g.probe {
        Ok(())
    } else {
        Err("right probe is not granted: the manifest does not declare probe = true".to_string())
    }
}

/// `probe.idle`: the idle rules of the caller's prober for the session `session`, the proxy status read bounded by
/// `timeout`; an error text when the caller is not the first-party `zygo-mail` or the host has no prober.
pub(crate) fn idle(g: &Grant, session: &str, timeout: Duration) -> Result<IdleAnswer, String> {
    if !g.idle {
        return Err(format!("probe.idle is for the first-party plugin {} only", crate::first_party::IDLE));
    }
    g.env.idle.as_ref().ok_or_else(|| "no idle probe: this host has no idle rules".to_string())?.idle(session, timeout)
}

/// `probe.link-count`: the number of hard links of an absolute path, the link itself when `follow` is false; none for
/// a path that is not there, not absolute, or on a system with no link count.
pub(crate) fn link_count(path: &str, follow: bool) -> Option<u32> {
    let p = PathBuf::from(path);
    if !p.is_absolute() {
        return None;
    }
    let m = if follow { fs::metadata(&p) } else { fs::symlink_metadata(&p) }.ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        u32::try_from(m.nlink()).ok()
    }
    #[cfg(not(unix))]
    {
        let _ = m;
        None
    }
}

/// `probe.stat`: the metadata of an absolute path, the link itself when `follow` is false; never its content.
pub(crate) fn stat(path: &str, follow: bool) -> Option<Meta> {
    let p = PathBuf::from(path);
    if !p.is_absolute() {
        return None;
    }
    let m = if follow { fs::metadata(&p) } else { fs::symlink_metadata(&p) }.ok()?;
    let t = m.file_type();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        let kind = if t.is_symlink() {
            Kind::Link
        } else if t.is_dir() {
            Kind::Dir
        } else if t.is_file() {
            Kind::File
        } else if t.is_fifo() {
            Kind::Fifo
        } else if t.is_socket() {
            Kind::Socket
        } else {
            Kind::Other
        };
        Some(Meta { kind, uid: m.uid(), mode: m.mode(), dev: m.dev(), ino: m.ino() })
    }
    #[cfg(not(unix))]
    {
        let kind = if t.is_symlink() {
            Kind::Link
        } else if t.is_dir() {
            Kind::Dir
        } else if t.is_file() {
            Kind::File
        } else {
            Kind::Other
        };
        Some(Meta { kind, uid: 0, mode: 0, dev: 0, ino: 0 })
    }
}

/// `probe.uid`: the uid of the zygo process (unix; 0 elsewhere).
pub(crate) fn uid() -> u32 {
    #[cfg(unix)]
    {
        // SAFETY: getuid has no precondition and cannot fail.
        unsafe { libc::getuid() }
    }
    #[cfg(not(unix))]
    0
}

/// `probe.private-socket`: the socket and its folder are the user's and the folder has mode 0700; with
/// `create_parent`, a missing folder is made with mode 0700 (the check of the core's tmux socket, AU62). The path is
/// absolute, else the call fails. Only the socket's own folder is made, and only when its parent exists.
#[cfg(unix)]
pub(crate) fn private_socket(path: &str, create_parent: bool) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let path = Path::new(path);
    if !path.is_absolute() {
        return Err(format!("tmux socket {}: the path is not absolute", path.display()));
    }
    let refused =
        || format!("tmux socket {} is not private: the socket and its folder must be yours and the folder must have mode 0700", path.display());
    let uid = uid();
    let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return Err(refused());
    };
    let meta = match fs::symlink_metadata(parent) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound && create_parent => {
            fs::DirBuilder::new().mode(0o700).create(parent).map_err(|e| format!("tmux socket {}: cannot create its folder: {e}", path.display()))?;
            fs::symlink_metadata(parent).map_err(|_| refused())?
        }
        Err(_) => return Err(refused()),
    };
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o777 != 0o700 {
        return Err(refused());
    }
    match fs::symlink_metadata(path) {
        Ok(m) if m.uid() != uid => Err(refused()),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err(refused()),
    }
}

/// Other systems: no socket check.
#[cfg(not(unix))]
pub(crate) fn private_socket(_path: &str, _create_parent: bool) -> Result<(), String> {
    Ok(())
}

/// `invocation.root-path`: the host folder of the root `root` of the plugin (PH-22), as the host resolves a root
/// path; none for a root the plugin does not have. A plugin passes it to `git-ext.run` and `spawn` (absolute paths).
pub(crate) fn root_path(g: &Grant, root: &str) -> Option<String> {
    roots::root_dir(g, root, Access::Read).ok().map(|p| p.to_string_lossy().into_owned())
}

/// `invocation.cwd`: the working folder of this zygo process; empty when it cannot be read.
pub(crate) fn cwd() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `invocation.read-arg-file`: the bytes of `path` when it is one of the verb arguments `args`, read as given or
/// resolved against the working folder: at most `max` bytes, plus one byte that shows there was more (D42).
pub(crate) fn read_arg_file(args: &[String], path: &str, max: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    if !args.iter().any(|a| a == path) {
        return Err(format!("{path}: not an argument of this verb call"));
    }
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    file.take(max.saturating_add(1)).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

/// The first signal that arrived since `trap-signals(true)`; 0 for none.
static SIGNAL: AtomicI32 = AtomicI32::new(0);

#[cfg(unix)]
extern "C" fn record(sig: libc::c_int) {
    let _ = SIGNAL.compare_exchange(0, sig, Ordering::SeqCst, Ordering::SeqCst);
}

/// The signals that `trap-signals` holds.
#[cfg(unix)]
const TRAPPED: [libc::c_int; 3] = [libc::SIGINT, libc::SIGHUP, libc::SIGTERM];

/// `invocation.trap-signals`: while on, SIGINT, SIGHUP and SIGTERM do not end zygo; the first one is recorded. Off
/// gives the signals their default action again.
pub(crate) fn trap_signals(on: bool) {
    #[cfg(unix)]
    for sig in TRAPPED {
        let handler = if on { record as extern "C" fn(libc::c_int) as libc::sighandler_t } else { libc::SIG_DFL };
        // SAFETY: `record` only stores into an atomic, which is async-signal-safe; the action struct is fully set.
        unsafe {
            let mut act: libc::sigaction = std::mem::zeroed();
            act.sa_sigaction = handler;
            libc::sigemptyset(&mut act.sa_mask);
            libc::sigaction(sig, &act, std::ptr::null_mut());
        }
    }
    #[cfg(not(unix))]
    let _ = on;
}

/// `invocation.take-signal`: the first recorded signal, then clear it.
pub(crate) fn take_signal() -> Option<i32> {
    match SIGNAL.swap(0, Ordering::SeqCst) {
        0 => None,
        s => Some(s),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use super::*;
    use crate::imports::env::{HostEnv, TeamLimit};
    use crate::manifest::Manifest;

    fn grant(dir: &Path, rights: &str) -> Grant {
        grant_as(dir, rights, false)
    }

    fn grant_first_party(dir: &Path, rights: &str) -> Grant {
        grant_as(dir, rights, true)
    }

    fn grant_as(dir: &Path, rights: &str, first_party: bool) -> Grant {
        let text = format!("name = \"alpha\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"p.wasm\"\n{rights}\n");
        let m: Manifest = toml::from_str(&text).expect("manifest");
        let env = HostEnv {
            data_dir: dir.join("data"),
            session_dir: dir.join("session"),
            repo: None,
            workspace: Some(dir.join("ws")),
            workspace_cache: Some(dir.join("wscache")),
            config: toml::Table::new(),
            session: Default::default(),
            results_dir: dir.join("results"),
            git: Arc::new(|d: &Path| {
                let mut c = std::process::Command::new("git");
                c.current_dir(d);
                c
            }),
            exec_path: None,
            moved: BTreeMap::new(),
            clock: HostEnv::system_clock(),
            core_config: Some(Arc::new(|name: &str, scope: ConfigScope| Ok(Some(format!("{name} {scope:?}"))))),
            secret_policy: Default::default(),
            cli: false,
            exec_seam: None,
            zygo_program: None,
            sessions_dir: Some(dir.join("sessions")),
            approvals_file: Some(dir.join("approvals.toml")),
            proxy_status: Some(Arc::new(|d: &Path, t: Duration| Ok(format!("{{\"dir\":{:?},\"ms\":{}}}", d.display().to_string(), t.as_millis())))),
            session_files: Vec::new(),
            repository_loadout: Some(super::super::env::RepositoryLoadout::NotRead),
            user_sets: Some(Arc::new(|key: &str| {
                if key == "bad.key" {
                    Err("config does not load".to_string())
                } else {
                    Ok(key == "workspace.default_loadout")
                }
            })),
            team_limit: Some(Arc::new(|| Ok(TeamLimit { max_members: 4, lines: vec!["zygo: team line".to_string()] }))),
            usage_db: None,
            work_facts: None,
            text_secret: None,
            idle: None,
        };
        Grant::new(&m, first_party, Arc::new(env))
    }

    /// PH-23, R§10: `core-config.user-sets` gives the caller's fact "the user config file sets this key", for a key whose
    /// section the manifest lists; a key of another section is refused; a config that does not load is the error.
    #[test]
    fn user_sets_needs_the_section_of_the_key() {
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "config = [\"workspace\", \"bad\"]");
        assert_eq!(user_sets(&g, "workspace.default_loadout"), Ok(true));
        assert_eq!(user_sets(&g, "workspace.pool"), Ok(false));
        assert_eq!(user_sets(&g, "bad.key"), Err("config does not load".to_string()));
        assert_eq!(
            user_sets(&g, "limits.max_members"),
            Err("config section limits is not declared: the manifest needs config = [\"limits\"]".to_string())
        );
        assert!(user_sets(&grant(d.path(), ""), "workspace.default_loadout").is_err());
        let mut none = grant(d.path(), "config = [\"workspace\"]");
        Arc::get_mut(&mut none.env).unwrap().user_sets = None;
        assert_eq!(user_sets(&none, "workspace.default_loadout"), Err("the core config is not available".to_string()));
    }

    /// PH-23, R§9.4, R§12: `core-config.team-max-members` gives the caller's team read of `[limits] max_members` (the
    /// value that `zygo up` uses and the lines of the read) to a plugin that declares `config = ["limits"]` only; with no
    /// read set by the caller it is an error.
    #[test]
    fn team_max_members_needs_the_limits_section() {
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "config = [\"limits\"]");
        assert_eq!(team_max_members(&g), Ok(TeamLimit { max_members: 4, lines: vec!["zygo: team line".to_string()] }));
        assert_eq!(
            team_max_members(&grant(d.path(), "config = [\"workspace\"]")),
            Err("config section limits is not declared: the manifest needs config = [\"limits\"]".to_string())
        );
        let mut none = grant(d.path(), "config = [\"limits\"]");
        Arc::get_mut(&mut none.env).unwrap().team_limit = None;
        assert_eq!(team_max_members(&none), Err("the team read of the caller is not available".to_string()));
    }

    /// D47: an exclusive lock keeps a second taker out for its wait; a shared lock admits a second shared one; the
    /// lock ends with the handle.
    #[test]
    fn lock_takes_the_os_lock_of_a_root_file() {
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "fs = [\"workspace\"]");
        std::fs::create_dir_all(d.path().join("ws/x")).unwrap();
        let held = acquire(&g, "workspace/x/lock", LockMode::Exclusive, Duration::ZERO).unwrap().expect("free");
        assert!(acquire(&g, "workspace/x/lock", LockMode::Shared, Duration::from_millis(20)).unwrap().is_none(), "held exclusive");
        drop(held);
        let a = acquire(&g, "workspace/x/lock", LockMode::Shared, Duration::ZERO).unwrap().expect("free");
        let b = acquire(&g, "workspace/x/lock", LockMode::Shared, Duration::ZERO).unwrap().expect("shared with shared");
        assert!(acquire(&g, "workspace/x/lock", LockMode::Exclusive, Duration::ZERO).unwrap().is_none());
        drop((a, b));
        let e = acquire(&g, "workspace/missing/lock", LockMode::Shared, Duration::ZERO).map(|_| ()).unwrap_err();
        assert!(e.starts_with("not found: "), "{e}");
        assert!(acquire(&g, "workspace/../lock", LockMode::Shared, Duration::ZERO).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(d.path().join("elsewhere"), d.path().join("ws/x/link")).unwrap();
            assert!(acquire(&g, "workspace/x/link", LockMode::Shared, Duration::ZERO).is_err(), "no link followed");
        }
    }

    /// PH-22 (the removed `a_released_sync_lock_is_free_while_a_spawning_child_holds_a_copy_of_its_descriptor` of
    /// `zygo-mail-sync`; `crates/zygo-core/tests/file_lock.rs` tests `FileLock` alone): a `lock.acquire` lock that is
    /// released is free for the next taker while a spawning child holds a copy of its descriptor. A `flock` lock
    /// belongs to the open file description, so a close frees it only with the last copy; the release must unlock.
    /// The child waits between its fork and its `exec` on a pipe, so the test reads no clock.
    #[cfg(unix)]
    #[test]
    fn a_released_lock_is_free_while_a_spawning_child_holds_a_copy_of_its_descriptor() {
        use std::io::Read;
        use std::os::fd::AsRawFd;
        use std::os::unix::process::CommandExt;
        for mode in [LockMode::Exclusive, LockMode::Shared] {
            let d = tempfile::tempdir().unwrap();
            let g = grant(d.path(), "fs = [\"workspace\"]");
            std::fs::create_dir_all(d.path().join("ws/x")).unwrap();
            let held = acquire(&g, "workspace/x/lock", mode, Duration::ZERO).unwrap().expect("free");
            let taker = if mode == LockMode::Exclusive { LockMode::Shared } else { LockMode::Exclusive };
            assert!(acquire(&g, "workspace/x/lock", taker, Duration::ZERO).unwrap().is_none(), "held before the fork");
            let (mut ready_r, ready_w) = std::io::pipe().unwrap();
            let (go_r, go_w) = std::io::pipe().unwrap();
            let (ready_fd, go_fd, go_w_fd) = (ready_w.as_raw_fd(), go_r.as_raw_fd(), go_w.as_raw_fd());
            let mut c = std::process::Command::new("/bin/sh");
            c.args(["-c", "exit 0"]);
            // SAFETY: the closure calls only `close`, `write` and `read`, which are async-signal-safe, on descriptors
            // that stay open in the child until its `exec`; it allocates nothing.
            unsafe {
                c.pre_exec(move || {
                    libc::close(go_w_fd);
                    let b = [1u8];
                    libc::write(ready_fd, b.as_ptr().cast(), 1);
                    let mut x = [0u8];
                    libc::read(go_fd, x.as_mut_ptr().cast(), 1);
                    Ok(())
                });
            }
            let spawner = std::thread::spawn(move || {
                let child = c.spawn();
                drop((ready_w, go_r));
                child.expect("spawn /bin/sh").wait().expect("wait for the child")
            });
            let mut b = [0u8];
            ready_r.read_exact(&mut b).expect("the child waits before its exec");
            drop(held);
            let free = acquire(&g, "workspace/x/lock", taker, Duration::ZERO);
            drop(go_w);
            let status = spawner.join().expect("the spawner thread");
            assert!(status.success(), "{status:?}");
            assert!(free.unwrap().is_some(), "the released {mode:?} lock must be free although a child holds a copy of its descriptor");
        }
    }

    /// D47: `member.get` reads the marker of the session view; none with no view.
    #[test]
    fn member_reads_the_view_marker() {
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "");
        assert_eq!(member(&g), None);
        let sd = SessionDir::new(d.path().join("session"));
        sd.create().unwrap();
        let mut view = SessionView { mail: true, ..Default::default() };
        view.workspace = Some(zygo_core::session_view::ViewWorkspace {
            member: zygo_core::session_view::Member {
                ws_id: "0123456789abcdef".into(),
                pane: "klead2222".into(),
                direct: true,
                ..Default::default()
            },
            ..Default::default()
        });
        view.save(&sd).unwrap();
        assert_eq!(member(&g), Some(MemberFacts { workspace: "0123456789abcdef".into(), pane: "klead2222".into(), direct: true, mail: true }));
    }

    /// PH-23: `probe.realpath` gives the canonical path of an absolute path, links followed; none for a relative or a
    /// missing path.
    #[cfg(unix)]
    #[test]
    fn probe_realpath_follows_links_of_absolute_paths() {
        let d = tempfile::tempdir().unwrap();
        let real = d.path().canonicalize().unwrap().join("real");
        fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, d.path().join("link")).unwrap();
        let link = d.path().join("link").join("..").join("link");
        assert_eq!(super::super::members::realpath(link.to_str().unwrap()), Some(real.to_str().unwrap().to_string()));
        assert_eq!(super::super::members::realpath("rel/x"), None);
        assert_eq!(super::super::members::realpath(d.path().join("missing").to_str().unwrap()), None);
    }

    /// PH-24: `probe.read-link` gives the text of a link at an absolute path, a dangling link included, never what it
    /// names; none for a path that is not a link, a relative path or a missing path.
    #[cfg(unix)]
    #[test]
    fn probe_read_link_gives_the_text_of_a_link() {
        let d = tempfile::tempdir().unwrap();
        let link = d.path().join("dangling");
        std::os::unix::fs::symlink("../gone/x.rs", &link).unwrap();
        assert_eq!(super::super::members::read_link(link.to_str().unwrap()), Some("../gone/x.rs".to_string()));
        fs::write(d.path().join("file"), "x").unwrap();
        assert_eq!(super::super::members::read_link(d.path().join("file").to_str().unwrap()), None);
        assert_eq!(super::super::members::read_link("dangling"), None);
        assert_eq!(super::super::members::read_link(d.path().join("missing").to_str().unwrap()), None);
    }

    /// PH-23: `probe.home` gives the home folder that `HOME` names when it is absolute, else the OS home folder; never a
    /// relative path.
    #[test]
    fn probe_home_is_an_absolute_home_folder() {
        let abs = |v: Option<&str>| super::super::members::home_with(&|_| v.map(std::ffi::OsString::from));
        assert_eq!(abs(Some("/home/u")), Some("/home/u".to_string()));
        assert!(abs(Some("rel/home")).is_none_or(|h| std::path::Path::new(&h).is_absolute()));
        assert!(abs(None).is_none_or(|h| std::path::Path::new(&h).is_absolute()));
    }

    /// PH-23: the caller's workspace-files read goes only to a plugin that declares the section `workspace`.
    #[test]
    fn workspace_files_needs_the_workspace_section() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(workspace_files(&grant(d.path(), "config = [\"workspace\"]")), Some(super::super::env::RepositoryLoadout::NotRead));
        assert_eq!(workspace_files(&grant(d.path(), "config = [\"mail\"]")), None);
    }

    /// D47: only a declared section is read.
    #[test]
    fn section_reads_only_a_declared_section() {
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "config = [\"mail\"]");
        assert_eq!(section(&g, "mail", ConfigScope::User), Ok(Some("mail User".into())));
        assert!(section(&g, "workspace", ConfigScope::User).unwrap_err().contains("not declared"));
    }

    /// D48: metadata only; a relative path gives none.
    #[cfg(unix)]
    #[test]
    fn stat_gives_metadata_of_absolute_paths() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("f");
        std::fs::write(&f, "x").unwrap();
        std::os::unix::fs::symlink(&f, d.path().join("l")).unwrap();
        assert_eq!(stat(f.to_str().unwrap(), false).map(|m| m.kind), Some(Kind::File));
        assert_eq!(stat(d.path().join("l").to_str().unwrap(), false).map(|m| m.kind), Some(Kind::Link));
        assert_eq!(stat(d.path().join("l").to_str().unwrap(), true).map(|m| m.kind), Some(Kind::File));
        assert_eq!(stat("f", false), None);
        assert_eq!(stat(d.path().to_str().unwrap(), false).map(|m| m.uid), Some(uid()));
        let sock = d.path().join("s/sock");
        assert!(private_socket(sock.to_str().unwrap(), false).is_err(), "no folder");
        assert_eq!(private_socket(sock.to_str().unwrap(), true), Ok(()));
        assert_eq!(probe_right(&grant(d.path(), "")).map_err(|e| e.contains("probe = true")), Err(true));
    }

    /// K4: the count of hard links of an existing absolute path; none for a missing or a relative path.
    #[cfg(unix)]
    #[test]
    fn link_count_counts_hard_links() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("f");
        std::fs::write(&f, "x").unwrap();
        let (fp, lp, sp) = (f.to_str().unwrap(), d.path().join("l"), d.path().join("s"));
        assert_eq!(link_count(fp, true), Some(1));
        std::fs::hard_link(&f, &lp).unwrap();
        std::os::unix::fs::symlink(&f, &sp).unwrap();
        assert_eq!(link_count(fp, false), Some(2));
        assert_eq!(link_count(lp.to_str().unwrap(), true), Some(2));
        assert_eq!(link_count(sp.to_str().unwrap(), true), Some(2));
        assert_eq!(link_count(sp.to_str().unwrap(), false), Some(1));
        assert_eq!(link_count(d.path().join("gone").to_str().unwrap(), true), None);
        assert_eq!(link_count("f", true), None);
    }

    /// D42: only a path that is a verb argument is read, with the cap plus one byte.
    #[test]
    fn read_arg_file_reads_only_an_argument() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("body");
        std::fs::write(&f, "hello").unwrap();
        let p = f.to_str().unwrap().to_string();
        let args = vec!["send".to_string(), "--file".to_string(), p.clone()];
        assert_eq!(read_arg_file(&args, &p, 10), Ok(b"hello".to_vec()));
        assert_eq!(read_arg_file(&args, &p, 3), Ok(b"hell".to_vec()));
        assert!(read_arg_file(&args, "/etc/passwd", 10).is_err());
    }

    /// PH-24: `secrets.text-check` gives the outcome of the session's pass, and could-not-run with no pass.
    #[test]
    fn text_check_runs_the_pass_of_the_session() {
        let t = tempfile::tempdir().unwrap();
        let mut g = grant(t.path(), "");
        assert!(matches!(text_secret(&g, "x"), SecretOutcome::CouldNotRun(_)));
        let mut env = (*g.env).clone();
        env.text_secret = Some(Arc::new(|t: &str| if t.contains("key") { SecretOutcome::Finding(vec![]) } else { SecretOutcome::Clear }));
        g.env = Arc::new(env);
        assert_eq!(text_secret(&g, "a key"), SecretOutcome::Finding(vec![]));
        assert_eq!(text_secret(&g, "plain"), SecretOutcome::Clear);
    }

    /// D48: the secret pass of the core: a clear message, and a message with a key.
    #[test]
    fn secrets_runs_the_core_pass() {
        let d = tempfile::tempdir().unwrap();
        let mut g = grant(d.path(), "");
        let mut env = (*g.env).clone();
        let builtin = zygo_config::schema::RedactionConfig { pattern: zygo_config::builtin_patterns(), ..Default::default() };
        let text = toml::to_string(&builtin).unwrap();
        env.core_config = Some(Arc::new(move |_: &str, _: ConfigScope| Ok(Some(text.clone()))));
        g.env = Arc::new(env);
        let root = d.path().to_str().unwrap();
        assert_eq!(secrets(&g, r#"{"body":"hello"}"#, root), SecretOutcome::Clear);
        let key = ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat();
        match secrets(&g, &format!(r#"{{"body":"{key}"}}"#), root) {
            SecretOutcome::Finding(ids) => assert!(!ids.is_empty()),
            other => panic!("{other:?}"),
        }
        assert_eq!(secrets(&g, "not json", root), SecretOutcome::CouldNotRun("message_json".into()));
    }

    /// PH-22: `fs = ["workspace"]` gives the root `workspace-cache` (the workspace cache folder of today, W§7.1), and
    /// `invocation.root-path` gives the host folder of each root the plugin has; none for a root it does not have.
    #[test]
    fn root_path_gives_the_host_folder_of_a_granted_root() {
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "fs = [\"workspace\"]");
        let s = |p: PathBuf| Some(p.to_string_lossy().into_owned());
        assert_eq!(root_path(&g, "workspace"), s(d.path().join("ws")));
        assert_eq!(root_path(&g, "workspace-cache"), s(d.path().join("wscache")));
        assert_eq!(root_path(&g, "repo"), None);
        assert_eq!(root_path(&g, "elsewhere"), None);
        assert_eq!(root_path(&grant(d.path(), ""), "workspace-cache"), None);
        let (file, _) = roots::resolve(&g, "workspace-cache/0123456789abcdef/f", Access::Write).expect("a root path");
        assert!(file.starts_with(d.path().join("wscache").canonicalize().unwrap()), "{}", file.display());
        assert!(roots::inside_a_root(&g, &d.path().join("wscache")));
    }

    /// PH-22: `git-ext.run-until` ends git at the sooner of its own bound and the call's limit (S§8.7), with the text
    /// of a time limit; no call limit (CLI mode) leaves the bound.
    #[cfg(unix)]
    #[test]
    fn run_until_stops_git_at_its_bound() {
        use crate::imports::process::{self, GitKind};
        assert_eq!(process::until(None, 250), Some(Duration::from_millis(250)));
        assert_eq!(process::until(Some(Duration::from_millis(100)), 250), Some(Duration::from_millis(100)));
        assert_eq!(process::until(Some(Duration::from_secs(9)), 250), Some(Duration::from_millis(250)));
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "git = true");
        let dir = d.path().to_string_lossy().into_owned();
        let args: Vec<String> = ["-c", "alias.slow=!sleep 5", "slow"].map(String::from).to_vec();
        let at = Instant::now();
        let e = process::git_ext(&g, GitKind::Hardened, Some(&dir), &args, &[], Vec::new(), process::until(None, 200)).unwrap_err();
        assert!(e.contains("past the time limit"), "{e}");
        assert!(at.elapsed() < Duration::from_secs(4), "{:?}", at.elapsed());
    }

    /// An executable `/bin/sh` script `name` in `dir` with `body`. A child `sh` writes the file, so the test
    /// process never holds a write descriptor of it: a fork of another test thread cannot copy one into a child
    /// that then fails to execute the script with `ETXTBSY`.
    #[cfg(unix)]
    fn script(dir: &Path, name: &str, body: &str) -> std::path::PathBuf {
        use std::io::Write;
        let p = dir.join(name);
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
            .arg(&p)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(format!("#!/bin/sh\n{body}\n").as_bytes()).unwrap();
        assert!(child.wait().unwrap().success());
        p
    }

    /// Whether the process `pid` is gone within 2 s (a killed child of an ended parent is a zombie until init reaps it).
    #[cfg(unix)]
    fn gone(pid: &str) -> bool {
        let end = Instant::now() + Duration::from_secs(2);
        loop {
            let alive = std::process::Command::new("kill").args(["-0", pid]).stderr(std::process::Stdio::null()).status().unwrap().success();
            if !alive {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The grant of `exec = ["prog"]` whose search path is `dir`, then the system folders.
    #[cfg(unix)]
    fn sh_grant(dir: &Path) -> Grant {
        let g = grant(dir, "exec = [\"prog\"]");
        let mut env = (*g.env).clone();
        env.exec_path = Some(format!("{}:/usr/bin:/bin", dir.display()).into());
        Grant { env: Arc::new(env), ..g }
    }

    /// PH-23: `spawn.run-until` stops the program at its own bound and kills its whole process group (the shell and
    /// its background child), with the text of a time limit.
    #[cfg(unix)]
    #[test]
    fn run_until_kills_the_group_at_its_bound() {
        use crate::imports::process::{self, RunOpts};
        let d = tempfile::tempdir().unwrap();
        script(d.path(), "prog", "dir=$(dirname \"$0\")\necho $$ > \"$dir/shell\"\nsleep 10 &\necho $! > \"$dir/child\"\nwait");
        let g = sh_grant(d.path());
        let at = Instant::now();
        let e = process::spawn_run_until(&g, "prog", &[], Vec::new(), &RunOpts::default(), None, 300).unwrap_err();
        assert!(e.contains("past the time limit"), "{e}");
        assert!(at.elapsed() >= Duration::from_millis(300) && at.elapsed() < Duration::from_secs(3), "{:?}", at.elapsed());
        for f in ["shell", "child"] {
            let pid = std::fs::read_to_string(d.path().join(f)).unwrap().trim().to_string();
            assert!(gone(&pid), "{f} {pid} still runs");
        }
    }

    /// PH-23: the program exits, but its background child keeps stdout open: at the bound the host kills the group
    /// and gives the status and the output read so far.
    #[cfg(unix)]
    #[test]
    fn run_until_gives_the_output_read_so_far_when_a_child_holds_the_pipe() {
        use crate::imports::process::{self, RunOpts};
        let d = tempfile::tempdir().unwrap();
        script(d.path(), "prog", "dir=$(dirname \"$0\")\nsleep 10 &\necho $! > \"$dir/child\"\necho held\nexit 3");
        let g = sh_grant(d.path());
        let at = Instant::now();
        let o = process::spawn_run_until(&g, "prog", &[], Vec::new(), &RunOpts::default(), None, 300).unwrap();
        assert!(at.elapsed() >= Duration::from_millis(300), "{:?}", at.elapsed());
        assert_eq!((o.status, o.stdout.as_slice(), o.stderr.as_slice()), (3, &b"held\n"[..], &b""[..]));
        let pid = std::fs::read_to_string(d.path().join("child")).unwrap().trim().to_string();
        assert!(gone(&pid), "child {pid} still runs");
    }

    /// PH-23: a program that ends in time gives its status and output, with `set-env` applied and stdin passed.
    #[cfg(unix)]
    #[test]
    fn run_until_gives_status_and_output_of_a_program_in_time() {
        use crate::imports::process::{self, RunOpts};
        let d = tempfile::tempdir().unwrap();
        script(d.path(), "prog", "printf '%s' \"$K\"\ncat >&2\nexit 2");
        let g = sh_grant(d.path());
        let opts = RunOpts { set_env: vec![("K".into(), "v".into())], ..Default::default() };
        let o = process::spawn_run_until(&g, "prog", &[], b"in".to_vec(), &opts, None, 5000).unwrap();
        assert_eq!((o.status, o.stdout.as_slice(), o.stderr.as_slice()), (2, &b"v"[..], &b"in"[..]));
    }

    /// Review R6: `set-env` of `spawn.run`, `spawn.run-until` and `spawn.start` refuses a dynamic-loader variable
    /// (`LD_*`, `DYLD_*`) with a value other than zygo's own, and a `PATH` with a folder inside a root of the plugin;
    /// nothing starts. Other names, and a `PATH` of system folders, pass.
    #[cfg(unix)]
    #[test]
    fn set_env_refuses_loader_variables_and_a_path_into_a_root() {
        use crate::imports::process::{self, Detached, RunOpts};
        let d = tempfile::tempdir().unwrap();
        script(d.path(), "prog", "printf '%s|%s' \"$K\" \"$PATH\" > \"$(dirname \"$0\")/ran\"");
        let g = sh_grant(d.path());
        let data = g.data_root();
        std::fs::create_dir_all(&data).unwrap();
        let bad = [
            ("LD_PRELOAD", format!("{}/x.so", data.display())),
            ("LD_LIBRARY_PATH", data.display().to_string()),
            ("LD_AUDIT", "/tmp/a.so".to_string()),
            ("LD_ZYGO_TEST_UNSET", "x".to_string()),
            ("DYLD_INSERT_LIBRARIES", "/tmp/a.dylib".to_string()),
            ("DYLD_LIBRARY_PATH", "/tmp".to_string()),
            ("BASH_ENV", format!("{}/evil.sh", data.display())),
            ("PYTHONPATH", data.display().to_string()),
            ("NODE_OPTIONS", "--require=/tmp/x.js".to_string()),
            ("GIT_SSH_COMMAND", "/tmp/evil".to_string()),
            ("HOME", data.display().to_string()),
            ("ZYGO_SESSION", "forged".to_string()),
            ("PATH", format!("{}:/usr/bin:/bin", data.display())),
            ("PATH", format!("/usr/bin:{}/bin", data.display())),
        ];
        for (k, v) in &bad {
            let opts = RunOpts { set_env: vec![((*k).into(), v.clone())], ..Default::default() };
            let e = process::spawn_run(&g, "prog", &[], Vec::new(), &opts, None, false).expect_err(k);
            assert!(e.contains(k), "{k}: {e}");
            assert!(process::spawn_run_until(&g, "prog", &[], Vec::new(), &opts, None, 5000).is_err(), "{k}");
            let start = Detached { log: None, set_env: opts.set_env.clone() };
            assert!(process::spawn_start(&g, "prog", &[], &start).is_err(), "{k}");
            assert!(!d.path().join("ran").exists(), "{k}: the program started");
        }
        let opts = RunOpts { set_env: vec![("K".into(), "v".into()), ("PATH".into(), "/usr/bin:/bin".into())], ..Default::default() };
        let o = process::spawn_run(&g, "prog", &[], Vec::new(), &opts, None, false).unwrap();
        assert_eq!(o.status, 0);
        assert_eq!(std::fs::read_to_string(d.path().join("ran")).unwrap(), "v|/usr/bin:/bin");
    }

    /// Child half of `run_until_with_sigchld_ignored_gives_an_unknown_status`: runs only when the parent sets
    /// `ZYGO_HOST_SIGCHLD_DIR`.
    #[cfg(unix)]
    #[test]
    fn child_run_until_sigchld_ignored() {
        use crate::imports::process::{self, RunOpts, UNKNOWN_STATUS};
        let Ok(dir) = std::env::var("ZYGO_HOST_SIGCHLD_DIR") else { return };
        // SAFETY: `signal` with `SIG_IGN` has no memory effect; this process runs this one test only.
        unsafe { libc::signal(libc::SIGCHLD, libc::SIG_IGN) };
        let g = sh_grant(Path::new(&dir));
        let o = process::spawn_run_until(&g, "prog", &[], Vec::new(), &RunOpts::default(), None, 5000).unwrap();
        assert_eq!((o.status, o.stdout.as_slice()), (UNKNOWN_STATUS, &b"done\n"[..]));
    }

    /// PH-23: with SIGCHLD ignored the kernel reaps the program itself; the exit is not an error, its status is
    /// unknown (the lowest `s32`) and the output is given.
    #[cfg(unix)]
    #[test]
    fn run_until_with_sigchld_ignored_gives_an_unknown_status() {
        let d = tempfile::tempdir().unwrap();
        script(d.path(), "prog", "echo done");
        let o = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "imports::ext::tests::child_run_until_sigchld_ignored", "--nocapture", "--test-threads=1"])
            .env("ZYGO_HOST_SIGCHLD_DIR", d.path())
            .output()
            .unwrap();
        let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        assert_eq!(o.status.code(), Some(0), "{text}");
        assert!(text.contains("1 passed"), "{text}");
    }

    /// PH-23: the test seam `zygo_program` is the file that `exec zygo` runs; the `zygo_verbs` check still applies.
    #[cfg(unix)]
    #[test]
    fn the_zygo_program_seam_is_the_file_of_exec_zygo() {
        use crate::imports::process::{self, RunOpts};
        let d = tempfile::tempdir().unwrap();
        let stub = script(d.path(), "zygo-stub", "printf '%s ' \"$@\"");
        let g = grant(d.path(), "exec = [\"zygo\"]\nzygo_verbs = [\"down\"]");
        let mut env = (*g.env).clone();
        env.zygo_program = Some(stub);
        let g = Grant { env: Arc::new(env), ..g };
        let args: Vec<String> = ["down", "--", "app"].map(String::from).to_vec();
        let o = process::spawn_run_until(&g, "zygo", &args, Vec::new(), &RunOpts::default(), None, 5000).unwrap();
        assert_eq!(o.stdout, b"down -- app ");
        assert!(process::spawn_run_until(&g, "zygo", &["up".to_string()], Vec::new(), &RunOpts::default(), None, 5000).is_err());
    }

    /// PH-23: `sessions` needs `fs = ["workspace"]` and a valid id; `live` is the core rule (token and a held `pid`
    /// lock).
    #[test]
    fn sessions_live_is_the_core_rule_behind_the_workspace_right() {
        use crate::imports::members;
        let d = tempfile::tempdir().unwrap();
        let g = grant_first_party(d.path(), "fs = [\"workspace\"]");
        let sd = d.path().join("sessions/S1");
        std::fs::create_dir_all(&sd).unwrap();
        assert!(!members::live(&g, "S1"), "no token");
        std::fs::write(sd.join("token"), "t").unwrap();
        std::fs::write(sd.join("pid"), "1").unwrap();
        assert!(!members::live(&g, "S1"), "no holder");
        let held = FileLock::try_lock(std::fs::File::open(sd.join("pid")).unwrap(), Mode::Exclusive).unwrap();
        assert!(members::live(&g, "S1"));
        assert!(!members::live(&grant(d.path(), "fs = [\"workspace\"]"), "S1"), "third-party refused");
        assert!(!members::live(&grant_first_party(d.path(), ""), "S1"), "no workspace right");
        for bad in ["", "../S1", "S1/..", "S-1", "S1\0"] {
            assert!(!members::live(&g, bad), "{bad:?}");
            assert!(members::read(&g, bad, "activity.json", 10).is_err(), "{bad:?}");
        }
        drop(held);
        assert!(!members::live(&g, "S1"));
    }

    /// PH-23: `sessions.read` gives only the files of its list, capped at `max` + 1, never through a link.
    #[test]
    fn sessions_read_gives_the_listed_files_only() {
        use crate::imports::members;
        let d = tempfile::tempdir().unwrap();
        let g = grant_first_party(d.path(), "fs = [\"workspace\"]");
        let sd = d.path().join("sessions/S1");
        std::fs::create_dir_all(sd.join("work")).unwrap();
        std::fs::write(sd.join("activity.json"), "0123456789").unwrap();
        std::fs::write(sd.join("token"), "secret").unwrap();
        std::fs::write(sd.join("work/a-1.begin.json"), "{}").unwrap();
        std::fs::write(sd.join("work/b.json"), "{}").unwrap();
        assert_eq!(members::read(&g, "S1", "activity.json", 100).unwrap(), Some(b"0123456789".to_vec()));
        assert_eq!(members::read(&g, "S1", "activity.json", 4).unwrap(), Some(b"01234".to_vec()), "max + 1 bytes");
        assert_eq!(members::read(&g, "S1", "settings.json", 100).unwrap(), None);
        assert_eq!(members::read(&g, "S1", "work/a-1.begin.json", 100).unwrap(), Some(b"{}".to_vec()));
        for refused in ["token", "url", "pid", "work/b.json", "work/../token", "work/a b.begin.json", "/etc/passwd"] {
            assert!(members::read(&g, "S1", refused, 100).is_err(), "{refused}");
        }
        assert_eq!(members::list_work(&g, "S1").unwrap(), ["a-1.begin.json", "b.json"]);
        assert_eq!(members::list_work(&g, "S2").unwrap(), Vec::<String>::new());
        #[cfg(unix)]
        {
            std::fs::remove_file(sd.join("activity.json")).unwrap();
            std::os::unix::fs::symlink(sd.join("token"), sd.join("activity.json")).unwrap();
            assert!(members::read(&g, "S1", "activity.json", 100).is_err(), "no link followed");
        }
    }

    /// Review R2: `sessions.read` of `settings.json` gives only its top-level `disableAllHooks` (the one key a plugin
    /// reads, AU26), never the `env` table that holds the proxy token header (PH§6.6: no plugin gets a token).
    #[test]
    fn sessions_read_of_settings_json_gives_no_token() {
        use crate::imports::members;
        let d = tempfile::tempdir().unwrap();
        let g = grant_first_party(d.path(), "fs = [\"workspace\"]");
        let sd = d.path().join("sessions/S1");
        std::fs::create_dir_all(&sd).unwrap();
        let settings = r#"{"env":{"ANTHROPIC_CUSTOM_HEADERS":"X-Zygo-Session: S1\nX-Zygo-Token: tok-secret"},"disableAllHooks":true,"statusLine":{"command":"zygo hook statusline"}}"#;
        std::fs::write(sd.join("settings.json"), settings).unwrap();
        let got = members::read(&g, "S1", "settings.json", 1 << 20).unwrap().expect("settings.json");
        let text = String::from_utf8(got).unwrap();
        assert!(!text.contains("tok-secret") && !text.contains("X-Zygo-Token") && !text.contains("env"), "{text}");
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap(), serde_json::json!({"disableAllHooks": true}));
        std::fs::write(sd.join("settings.json"), r#"{"env":{"ANTHROPIC_CUSTOM_HEADERS":"X-Zygo-Token: tok-secret"}}"#).unwrap();
        assert_eq!(members::read(&g, "S1", "settings.json", 1 << 20).unwrap(), Some(b"{}".to_vec()));
        std::fs::write(sd.join("settings.json"), "X-Zygo-Token: tok-secret not json").unwrap();
        assert_eq!(members::read(&g, "S1", "settings.json", 1 << 20).unwrap(), Some(b"{}".to_vec()), "a file that is not JSON");
        std::fs::write(sd.join("settings.json"), settings).unwrap();
        assert!(members::read(&g, "S1", "settings.json", 8).is_err(), "a file over max is not read");
    }

    /// PH-23: `sessions.proxy-status` calls the core client with the session folder and the bound; with no client it is
    /// an error.
    #[test]
    fn sessions_proxy_status_calls_the_core_client() {
        use crate::imports::members;
        let d = tempfile::tempdir().unwrap();
        let g = grant_first_party(d.path(), "fs = [\"workspace\"]");
        let want = format!("{{\"dir\":{:?},\"ms\":1500}}", d.path().join("sessions/S1").display().to_string());
        assert_eq!(members::proxy_status(&g, "S1", Duration::from_millis(1500)).unwrap(), want);
        assert!(members::proxy_status(&grant(d.path(), "fs = [\"workspace\"]"), "S1", Duration::from_millis(1500)).is_err(), "third-party refused");
        assert!(members::proxy_status(&grant_first_party(d.path(), ""), "S1", Duration::from_millis(1500)).is_err());
    }

    /// PH-23: `sessions.terminate` sends SIGTERM to the process of the session's `pid` only when first-party and the
    /// `pid` file lock is actively held; a value that is not a process id above 1 is refused.
    #[cfg(unix)]
    #[test]
    fn sessions_terminate_sends_sigterm_to_the_pid_of_the_session() {
        use std::os::unix::process::ExitStatusExt;

        use crate::imports::members;
        let d = tempfile::tempdir().unwrap();
        let g = grant_first_party(d.path(), "fs = [\"workspace\"]");
        let sd = d.path().join("sessions/S1");
        std::fs::create_dir_all(&sd).unwrap();
        // Start a child that locks `pid`, writes its own PID, and sleeps.
        let pid_file = sd.join("pid");
        let mut child = std::process::Command::new("python3")
            .args([
                "-c",
                "import fcntl, os, sys, time; f=open(sys.argv[1],'w'); fcntl.flock(f, fcntl.LOCK_EX); f.write(f'{os.getpid()}\\n'); f.flush(); print('ready', flush=True); time.sleep(30)",
                pid_file.to_str().unwrap(),
            ])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.take().unwrap()), &mut line).unwrap();
        assert_eq!(line.trim(), "ready");
        // Third-party plugin with fs = ["workspace"] is refused.
        assert!(members::terminate(&grant(d.path(), "fs = [\"workspace\"]"), "S1").is_err(), "third-party refused");
        members::terminate(&g, "S1").unwrap();
        assert_eq!(child.wait().unwrap().signal(), Some(libc::SIGTERM));
        // After exit, the unlocked pid file is refused.
        assert!(members::terminate(&g, "S1").is_err(), "unlocked pid refused");
        for (text, want) in [("1", "pid file holds 1, which no launcher has"), ("-5", "pid file holds -5"), ("x", "pid file holds no process id: x")]
        {
            std::fs::write(sd.join("pid"), text).unwrap();
            assert!(members::terminate(&g, "S1").unwrap_err().starts_with(want), "{text}");
        }
        assert!(members::terminate(&g, "S2").is_err(), "no pid file");
        assert!(members::terminate(&grant_first_party(d.path(), ""), "S1").is_err(), "no workspace right");
    }

    /// PH-23: `approvals` reads and writes the workspace entries of the approvals file only, behind first-party + workspace right.
    #[test]
    fn approvals_store_a_workspace_entry_once() {
        use crate::imports::members;
        let d = tempfile::tempdir().unwrap();
        let g = grant_first_party(d.path(), "fs = [\"workspace\"]");
        let (id, digest) = ("0123456789abcdef", "a".repeat(64));
        assert!(!members::approved(&g, id, &digest));
        assert_eq!(members::approve(&g, id, &digest), Ok(true));
        assert_eq!(members::approve(&g, id, &digest), Ok(false));
        assert!(members::approved(&g, id, &digest));
        assert!(!members::approved(&grant(d.path(), "fs = [\"workspace\"]"), id, &digest), "third-party refused");
        assert!(members::approve(&grant(d.path(), "fs = [\"workspace\"]"), id, &digest).is_err(), "third-party refused");
        assert!(!members::approved(&grant_first_party(d.path(), ""), id, &digest), "no workspace right");
        assert!(members::approve(&grant_first_party(d.path(), ""), id, &digest).is_err());
        assert!(members::approve(&g, "short", &digest).is_err());
        let text = std::fs::read_to_string(d.path().join("approvals.toml")).unwrap();
        assert!(text.contains("[[workspace]]") && !text.contains("[[plugin"), "{text}");
    }

    /// PH-23: `probe.process` reads the namespaces and the name of a process; `probe.cgroup` and `probe.list-dir` read
    /// the given folder; invalid process ids name no path.
    #[test]
    fn probe_process_cgroup_and_list_dir() {
        use crate::imports::members;
        let d = tempfile::tempdir().unwrap();
        for bad in ["", "0x1", "../1", "12345678901", "self/../1"] {
            assert_eq!(members::process(bad), None, "{bad}");
            assert_eq!(members::cgroup(bad), None, "{bad}");
        }
        #[cfg(target_os = "linux")]
        {
            let own = members::process("self").expect("own facts");
            assert!(own.mnt_ns.starts_with("mnt:[") && own.pid_ns.starts_with("pid:["), "{own:?}");
            assert!(own.comm.is_some());
        }
        std::fs::create_dir_all(d.path().join("proc/42")).unwrap();
        std::fs::write(d.path().join("proc/42/cgroup"), "0::/user.slice/x.scope\n").unwrap();
        let proc_dir = d.path().join("proc").display().to_string();
        let proc_dir = Path::new(&proc_dir);
        assert_eq!(members::cgroup_in(proc_dir, "42").as_deref(), Some("0::/user.slice/x.scope\n"));
        assert_eq!(members::cgroup_in(proc_dir, "self"), None);
        assert_eq!(members::cgroup_in(Path::new("proc"), "42"), None, "a relative folder");
        assert_eq!(members::cgroup_in(proc_dir, "43"), None);
        std::fs::create_dir(d.path().join("pool")).unwrap();
        std::fs::create_dir(d.path().join("pool/b")).unwrap();
        std::fs::write(d.path().join("pool/a"), "").unwrap();
        let listed = members::list_dir(&d.path().join("pool").display().to_string()).unwrap();
        assert_eq!(listed, [("a".to_string(), Kind::File), ("b".to_string(), Kind::Dir)]);
        assert!(members::list_dir("pool").is_err());
    }

    /// Review R5: `probe.cgroup` reads `/proc` only and accepts no caller-chosen folder.
    #[cfg(unix)]
    #[test]
    fn probe_cgroup_reads_proc_only() {
        use crate::imports::members;
        assert_eq!(members::cgroup("../1"), None);
        #[cfg(target_os = "linux")]
        assert!(members::cgroup(&std::process::id().to_string()).is_some());
    }

    /// PH-23: a root file named by its absolute host path resolves as its root path (the roots are also preopened under
    /// their host paths); a path outside every root does not.
    #[test]
    fn an_absolute_path_inside_a_root_is_its_root_path() {
        let d = tempfile::tempdir().unwrap();
        let g = grant(d.path(), "fs = [\"workspace\"]");
        std::fs::create_dir_all(d.path().join("ws/x")).unwrap();
        let abs = d.path().join("ws/x/lock").display().to_string();
        let held = acquire(&g, &abs, LockMode::Exclusive, Duration::ZERO).unwrap().expect("free");
        assert!(acquire(&g, "workspace/x/lock", LockMode::Shared, Duration::ZERO).unwrap().is_none(), "the same file");
        drop(held);
        assert!(acquire(&g, &d.path().join("elsewhere/lock").display().to_string(), LockMode::Shared, Duration::ZERO).is_err());
        assert!(acquire(&g, &d.path().join("ws/../lock").display().to_string(), LockMode::Shared, Duration::ZERO).is_err());
    }
}
