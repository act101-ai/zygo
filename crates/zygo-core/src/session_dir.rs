use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Context;

use crate::file_lock::{FileLock, Mode, NotLocked, TryLockError};

/// The launcher's lock file in its session directory: its process id (for people), locked by the launcher from
/// before `token` is written until its exit ends (N37 U3, §14 note).
pub const PID_FILE: &str = "pid";

/// Appends one line to the log file `path`: the one writer of the rules of a log (H1 D21). Each `\n` and `\r` in
/// `line` becomes a space, then one `\n` ends the line. Created with mode 0600 on unix and opened with
/// `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, so a link is not followed and a FIFO does not make the writer wait;
/// only a regular file is written. Every error is ignored.
pub fn append_line(path: &Path, line: &str) {
    let mut o = fs::OpenOptions::new();
    o.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    let Ok(mut f) = o.open(path) else { return };
    if !f.metadata().is_ok_and(|m| m.file_type().is_file()) {
        return;
    }
    let mut text = line.replace(['\n', '\r'], " ");
    text.push('\n');
    let _ = f.write_all(text.as_bytes());
}

/// A session is live while its directory holds `token` and another holder has the lock on `pid` (N37 R1, U3); a
/// missing `pid` counts as dead. A lock ends with its holder, so a reused process id does not matter. The check of a
/// dead session takes its lock and releases it as §4 C11 requires.
pub fn live(dir: &Path) -> bool {
    live_with(dir, &mut || {})
}

/// [`live`] with a test seam: `probed` runs while the check holds the lock of a dead session's `pid`.
pub(crate) fn live_with(dir: &Path, probed: &mut dyn FnMut()) -> bool {
    dir.join("token").exists()
        && fs::File::open(dir.join(PID_FILE)).is_ok_and(|f| match FileLock::try_lock(f, Mode::Exclusive) {
            Ok(held) => {
                probed();
                // Unlocks, then closes.
                drop(held);
                false
            }
            Err(NotLocked { error: TryLockError::WouldBlock, .. }) => true,
            Err(_) => false,
        })
}

#[derive(Debug, Clone)]
pub struct SessionDir {
    pub root: PathBuf,
}

impl SessionDir {
    pub fn new(root: PathBuf) -> Self {
        SessionDir { root }
    }

    /// From `ZYGO_SESSION_DIR`.
    pub fn from_env() -> Option<Self> {
        std::env::var_os("ZYGO_SESSION_DIR").filter(|v| !v.is_empty()).map(|v| SessionDir::new(PathBuf::from(v)))
    }

    /// Creates the directory and any missing parents, mode 0700 on unix.
    pub fn create(&self) -> anyhow::Result<()> {
        let mut b = fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(&self.root)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.root, fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    /// Check that the session directory is private and its path contains no symbolic links.
    pub fn check_handoff_dir(&self) -> std::io::Result<()> {
        use std::io::{Error, ErrorKind};
        if !self.root.is_absolute() {
            return Err(Error::new(ErrorKind::InvalidInput, "session directory must be absolute"));
        }
        for path in self.root.ancestors() {
            let metadata = fs::symlink_metadata(path)?;
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                return Err(Error::new(ErrorKind::PermissionDenied, "unsafe session directory path"));
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let metadata = fs::symlink_metadata(&self.root)?;
            if metadata.uid() != unsafe { libc::geteuid() } || metadata.mode() & 0o077 != 0 {
                return Err(Error::new(ErrorKind::PermissionDenied, "session directory is not private"));
            }
        }
        Ok(())
    }

    /// Record the identifier from a main session startup.
    pub fn set_handoff_main(&self, id: &str) -> std::io::Result<()> {
        if id.trim().is_empty() || id.contains(['\n', '\r']) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid session identifier"));
        }
        self.check_handoff_dir()?;
        let mut file = tempfile::NamedTempFile::new_in(&self.root)?;
        file.write_all(id.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(self.root.join("handoff-main")).map_err(|e| e.error)?;
        Ok(())
    }

    /// Read the current main session identifier, if startup has recorded one.
    pub fn handoff_main(&self) -> std::io::Result<Option<String>> {
        self.check_handoff_dir()?;
        let path = self.root.join("handoff-main");
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
        }
        let file = match options.open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        if !file.metadata()?.is_file() {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid main session state"));
        }
        use std::io::Read;
        let mut id = String::new();
        file.take(4097).read_to_string(&mut id)?;
        if id.trim().is_empty() || id.len() > 4096 || id.contains(['\n', '\r']) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid main session identifier"));
        }
        Ok(Some(id))
    }

    /// Bind an agy callback to the first valid native conversation identifier.
    pub fn bind_agy_identity(&self, session: &str, conversation: &str) -> anyhow::Result<bool> {
        fn valid(id: &str) -> bool {
            id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() })
        }
        if !valid(session) || !valid(conversation) || !session.eq_ignore_ascii_case(conversation) {
            return Ok(false);
        }
        let path = self.root.join("agy-identity");
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(path)?;
        let lock = FileLock::lock(file, Mode::Exclusive)?;
        use std::io::{Read, Seek, SeekFrom};
        let mut file = lock.file();
        let mut current = String::new();
        file.read_to_string(&mut current)?;
        if current.is_empty() {
            file.seek(SeekFrom::Start(0))?;
            file.write_all(session.to_ascii_lowercase().as_bytes())?;
            file.sync_all()?;
            Ok(true)
        } else {
            Ok(current.eq_ignore_ascii_case(session))
        }
    }

    /// Read the native identity recorded by an agy callback.
    pub fn agy_identity(&self) -> Option<String> {
        use std::io::Read;
        let file = fs::File::open(self.root.join("agy-identity")).ok()?;
        let lock = FileLock::lock(file, Mode::Exclusive).ok()?;
        let mut id = String::new();
        lock.file().take(37).read_to_string(&mut id).ok()?;
        (id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() }))
            .then_some(id)
    }

    pub fn token(&self) -> PathBuf {
        self.root.join("token")
    }
    /// The proxy base URL, written by the launcher next to `token` (§8.2 step 2).
    pub fn url(&self) -> PathBuf {
        self.root.join("url")
    }
    pub fn settings_json(&self) -> PathBuf {
        self.root.join("settings.json")
    }
    pub fn view_json(&self) -> PathBuf {
        self.root.join("view.json")
    }
    /// Delayed native selection metadata, removed after the selected identity is bound.
    pub fn identity_selection_json(&self) -> PathBuf {
        self.root.join("identity-selection.json")
    }
    /// The session log (§8.4), next to `token`; removed at exit with the directory, §8.2 step 6.
    pub fn log(&self) -> PathBuf {
        self.root.join("session.log")
    }
    /// The active plugin set of the session (plugin host design PH§6.8), written by the launcher.
    pub fn plugins_json(&self) -> PathBuf {
        self.root.join("plugins.json")
    }
    /// The active work-size definition of the session (optional work sizing), written by delivery.
    pub fn work_size_json(&self) -> PathBuf {
        self.root.join("work-size.json")
    }
    /// The copy of the zygo part of each plugin of the active set and its record `manifest.json` (PH§6.2), written by
    /// the launcher: `<marketplace>/<name>/<version>/zygo/` under it.
    pub fn plugin_set(&self) -> PathBuf {
        self.root.join("plugin-set")
    }
    pub fn overrides_json(&self) -> PathBuf {
        self.root.join("overrides.json")
    }
    pub fn results(&self) -> PathBuf {
        self.root.join("results")
    }
    pub fn work(&self) -> PathBuf {
        self.root.join("work")
    }
    /// Per-subagent re-inject flags (session text design T§9.2): directory 0700, files 0600.
    pub fn reinject(&self) -> PathBuf {
        self.root.join("reinject")
    }
    /// Turn and subagent state of a workspace member (workspaces design W§9.1).
    pub fn activity_json(&self) -> PathBuf {
        self.root.join("activity.json")
    }
    /// The fs4 lock for changes to `activity.json` (AU56).
    pub fn activity_lock(&self) -> PathBuf {
        self.root.join("activity.lock")
    }

    /// Appends one line to the session log (§8.4): the one writer of `session.log` (H1 D21). Each `\n` and `\r` in
    /// `line` becomes a space, then one `\n` ends the line. Created with mode 0600 on unix and opened with
    /// `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, so a link is not followed and a FIFO does not make the writer wait;
    /// only a regular file is written. Every error is ignored.
    pub fn append_log(&self, line: &str) {
        append_line(&self.log(), line);
    }

    pub fn read_token(&self) -> anyhow::Result<String> {
        let t = fs::read_to_string(self.token()).context("read session token")?;
        Ok(t.trim().to_string())
    }

    /// Writes the token, mode 0600 on unix; the mode is set before any byte is written.
    pub fn write_token(&self, t: &str) -> anyhow::Result<()> {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(self.token())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        f.set_len(0)?;
        f.write_all(t.as_bytes())?;
        Ok(())
    }
}

/// Writes `bytes` to a unique temp file next to `target` (mode 0600 on unix), syncs it, then renames it over `target`.
pub fn write_atomic(target: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let dir = match target.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file().set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(target)?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A child process held before its exec: from its fork it holds a copy of each descriptor of this process. No sleep.
    struct ExecWindow {
        go: Option<std::io::PipeWriter>,
        spawner: Option<std::thread::JoinHandle<std::process::ExitStatus>>,
        _one: OneWindow,
    }

    /// One open window at a time in this process: two children that wait at once would each hold a copy of the other's
    /// `go` write end, so neither read of `go` would end. Released after the window's child was joined.
    struct OneWindow;

    static WINDOW: (std::sync::Mutex<bool>, std::sync::Condvar) = (std::sync::Mutex::new(false), std::sync::Condvar::new());

    impl OneWindow {
        fn take() -> OneWindow {
            let mut open = WINDOW.0.lock().unwrap_or_else(|e| e.into_inner());
            while *open {
                open = WINDOW.1.wait(open).unwrap_or_else(|e| e.into_inner());
            }
            *open = true;
            OneWindow
        }
    }

    impl Drop for OneWindow {
        fn drop(&mut self) {
            *WINDOW.0.lock().unwrap_or_else(|e| e.into_inner()) = false;
            WINDOW.1.notify_all();
        }
    }

    impl ExecWindow {
        /// Spawns `/bin/sh -c 'exit 0'` from another thread, with a `pre_exec` that closes each fd of `close_in_child`
        /// and its copy of the write end of `go`, writes one byte to `ready` and reads `go`; returns when `ready` gave its
        /// byte (a failed spawn ends that read with EOF).
        fn open(close_in_child: &[std::os::fd::RawFd]) -> ExecWindow {
            use std::io::Read;
            use std::os::fd::AsRawFd;
            use std::os::unix::process::CommandExt;
            let one = OneWindow::take();
            let (mut ready_r, ready_w) = std::io::pipe().unwrap();
            let (go_r, go_w) = std::io::pipe().unwrap();
            let (ready_fd, go_fd, go_w_fd) = (ready_w.as_raw_fd(), go_r.as_raw_fd(), go_w.as_raw_fd());
            let close = close_in_child.to_vec();
            let mut c = std::process::Command::new("/bin/sh");
            c.args(["-c", "exit 0"]);
            // SAFETY: the closure calls only `close`, `write` and `read`, which are async-signal-safe, on descriptors that
            // stay open in the child until its `exec`; it allocates nothing.
            unsafe {
                c.pre_exec(move || {
                    for &fd in &close {
                        libc::close(fd);
                    }
                    // The child's copy of the write end of `go` closes, so its read ends when the test closes `go`.
                    libc::close(go_w_fd);
                    let b = [1u8];
                    libc::write(ready_fd, b.as_ptr().cast(), 1);
                    let mut g = [0u8];
                    libc::read(go_fd, g.as_mut_ptr().cast(), 1);
                    Ok(())
                });
            }
            // The spawner owns the ends the child uses and closes them when `spawn` returns, so a failed spawn ends the
            // read of `ready` with EOF.
            let spawner = std::thread::spawn(move || {
                let child = c.spawn();
                drop((ready_w, go_r));
                child.expect("spawn /bin/sh").wait().expect("wait for the child")
            });
            // From here a panic drops the window: `go` closes and the spawner is joined.
            let w = ExecWindow { go: Some(go_w), spawner: Some(spawner), _one: one };
            let mut b = [0u8];
            ready_r.read_exact(&mut b).expect("the child waits before its exec");
            w
        }

        /// Closes `go` (the child execs and exits), joins, and asserts the child's exit status is success.
        fn close(mut self) {
            drop(self.go.take());
            let status = self.spawner.take().expect("the spawner").join().expect("the spawner thread");
            assert!(status.success(), "the child exits 0: {status:?}");
        }
    }

    impl Drop for ExecWindow {
        /// On a panic: closes `go` and joins, ignoring the result, so no test leaves a child or hangs.
        fn drop(&mut self) {
            drop(self.go.take());
            if let Some(s) = self.spawner.take() {
                let _ = s.join();
            }
        }
    }

    /// A session directory with `token` and an empty `pid`.
    fn session() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("token"), "t").unwrap();
        fs::write(t.path().join(PID_FILE), "").unwrap();
        t
    }

    #[test] // §14 Serve-mode note, §4 C11: the check that locks a dead session's pid releases it
    fn a_dead_session_reads_dead_while_a_child_holds_a_copy_of_the_check_descriptor() {
        let t = session();
        let d = t.path();
        let (mut seen, mut w) = (None, None);
        let r = live_with(d, &mut || {
            seen = Some(matches!(fs4::FileExt::try_lock(&fs::File::open(d.join(PID_FILE)).unwrap()), Err(fs4::TryLockError::WouldBlock)));
            w = Some(ExecWindow::open(&[]));
        });
        assert!(!r, "a session whose pid no holder locks reads dead");
        assert_eq!(seen, Some(true), "the check holds the pid lock while it probes");
        let again = live(d);
        w.expect("the check probed").close();
        assert!(!again, "a dead session reads live while a child holds a copy of the check's pid descriptor");
    }

    #[test] // §14 Serve-mode note: a held pid reads live, a released one dead
    fn a_session_reads_live_while_its_pid_is_locked() {
        let t = session();
        let d = t.path();
        let l = fs::File::open(d.join(PID_FILE)).unwrap();
        fs4::FileExt::lock(&l).unwrap();
        assert!(live(d));
        fs4::FileExt::unlock(&l).unwrap();
        assert!(!live(d));
    }
}
