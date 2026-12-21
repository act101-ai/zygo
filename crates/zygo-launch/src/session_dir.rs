//! The session directory at launch and at exit (§8.2 steps 2 and 6).

use std::fs::File;
use std::io::Write;
use std::path::Path;

use crate::adapter::ProxyConnection;
use zygo_core::file_lock::{FileLock, Mode, NotLocked};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_usage::Store;
use zygo_work::{fold, log as work_log};

/// The session directory exists already: another session's, or the same name under another case (B-1).
#[derive(Debug)]
pub(crate) struct Taken;

impl std::fmt::Display for Taken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the session directory already exists")
    }
}

impl std::error::Error for Taken {}

/// Creates `<sessions>/<session>` (0700; refused with [`Taken`] when it exists), then `pid` (this process id) with its
/// lock taken (U3), then `token` (0600) and `url` only for a proxy connection. The session is live while the
/// returned lock is held; its drop unlocks before the close (§4 C11). `None` when the lock failed with an error other
/// than held (V3).
pub(crate) fn open(paths: &Paths, session: &str, proxy: Option<&ProxyConnection>) -> anyhow::Result<(SessionDir, Option<FileLock>)> {
    SessionDir::new(paths.sessions_dir.clone()).create()?; // the parents, each new one 0700 (N-1)
    let sd = SessionDir::new(paths.sessions_dir.join(session));
    #[cfg(unix)]
    let b = {
        let mut b = std::fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        b
    };
    #[cfg(not(unix))]
    let b = std::fs::DirBuilder::new();
    // Not recursive: an existing directory (or one that differs only in case) is another session's (B-1).
    b.create(&sd.root).map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { anyhow::Error::new(Taken) } else { e.into() })?;
    sd.create()?; // exists now; sets 0700 against the umask
    let pid = File::create(sd.root.join(crate::serve_client::PID_FILE))?;
    let pid = match FileLock::try_lock(pid, Mode::Exclusive) {
        Ok(l) => {
            let mut f = l.file();
            write!(f, "{}", std::process::id())?;
            Some(l)
        }
        Err(NotLocked { mut file, error }) => {
            // A `WouldBlock` stops the launch; another error is logged and the launch goes on (V3).
            lock_or_log(&sd, Err(error))?;
            write!(file, "{}", std::process::id())?;
            None
        }
    };
    if let Some(proxy) = proxy {
        sd.write_token(&proxy.token)?;
        std::fs::write(sd.url(), proxy.url.as_str())?;
    }
    Ok((sd, pid))
}

/// "Held by another" stops the launch; any other lock error (for example `ENOLCK`) is logged and the launch goes on
/// with `pid` not locked, so `zygo usage --sync` does not count the session live (V3).
fn lock_or_log(sd: &SessionDir, r: Result<(), fs4::TryLockError>) -> std::io::Result<()> {
    match r {
        Err(fs4::TryLockError::Error(e)) => {
            sd.append_log(&format!("pid not locked ({e}); zygo usage --sync does not count this session live"));
            Ok(())
        }
        r => r.map_err(std::io::Error::from),
    }
}

/// Folds every open unit (`<agent>.begin.json`) into its `work_units` row; `ended_at` = the unit's stop, else `now`.
/// Errors are ignored.
pub(crate) fn fold_units(sd: &SessionDir, usage_db: &Path, now: i64) {
    let dir = sd.work();
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    let mut rows = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(agent) = name.to_str().and_then(|n| n.strip_suffix(".begin.json")) else { continue };
        let Some(begin) = work_log::open_unit(&dir, agent) else { continue };
        let Some(mut row) = fold::fold_begin(&dir, agent, &begin) else { continue };
        row.ended_at = begin.stopped_at.or(Some(now));
        rows.push(row);
    }
    if rows.is_empty() {
        return;
    }
    let Ok(store) = Store::open(usage_db) else { return };
    for r in &rows {
        let _ = store.insert_work_unit(r);
    }
}

/// Removes every entry but `results/`; without `results/` the directory itself goes (§8.2 step 6, §10.1).
pub(crate) fn remove_except_results(sd: &SessionDir) {
    let Ok(entries) = std::fs::read_dir(&sd.root) else { return };
    for e in entries.flatten() {
        if e.file_name() == "results" {
            continue;
        }
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(&p);
        } else {
            let _ = std::fs::remove_file(&p);
        }
    }
    let _ = std::fs::remove_dir(&sd.root);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_session_directory_has_no_proxy_files() {
        let tmp = tempfile::tempdir().unwrap();
        let mut paths = Paths::from_env();
        paths.sessions_dir = tmp.path().join("sessions");
        let (sd, _lock) = open(&paths, "local-session", None).unwrap();
        assert!(sd.root.join(crate::serve_client::PID_FILE).exists());
        assert!(!sd.url().exists());
        assert!(!sd.root.join("token").exists());
    }

    #[test]
    fn a_lock_error_other_than_held_is_logged_and_the_launch_goes_on() {
        // V3 (round 4)
        let d = tempfile::tempdir().unwrap();
        let sd = SessionDir::new(d.path().to_path_buf());
        let no_locks = std::io::Error::other("no locks on this file system"); // as ENOLCK
        assert!(lock_or_log(&sd, Err(fs4::TryLockError::Error(no_locks))).is_ok());
        let log = std::fs::read_to_string(sd.log()).unwrap();
        assert!(log.starts_with("pid not locked ("), "{log}");
        assert!(lock_or_log(&sd, Err(fs4::TryLockError::WouldBlock)).is_err());
        assert!(lock_or_log(&sd, Ok(())).is_ok());
    } // mutations: every lock error stops the launch; WouldBlock ignored too

    #[cfg(unix)]
    /// A child process held before its exec: from its fork it holds a copy of each descriptor of this process. No sleep.
    struct ExecWindow {
        go: Option<std::io::PipeWriter>,
        spawner: Option<std::thread::JoinHandle<std::process::ExitStatus>>,
        _one: OneWindow,
    }

    #[cfg(unix)]
    /// One open window at a time in this process: two children that wait at once would each hold a copy of the other's
    /// `go` write end, so neither read of `go` would end. Released after the window's child was joined.
    struct OneWindow;

    #[cfg(unix)]
    static WINDOW: (std::sync::Mutex<bool>, std::sync::Condvar) = (std::sync::Mutex::new(false), std::sync::Condvar::new());

    #[cfg(unix)]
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

    #[cfg(unix)]
    impl Drop for OneWindow {
        fn drop(&mut self) {
            *WINDOW.0.lock().unwrap_or_else(|e| e.into_inner()) = false;
            WINDOW.1.notify_all();
        }
    }

    #[cfg(unix)]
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

    #[cfg(unix)]
    impl Drop for ExecWindow {
        /// On a panic: closes `go` and joins, ignoring the result, so no test leaves a child or hangs.
        fn drop(&mut self) {
            drop(self.go.take());
            if let Some(s) = self.spawner.take() {
                let _ = s.join();
            }
        }
    }

    #[cfg(unix)]
    #[test] // §14 Serve-mode note, §4 C11: the launcher's pid lock is free when its value is dropped
    fn a_dropped_launcher_pid_lock_leaves_the_session_dead_while_a_spawning_child_holds_a_copy() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        let paths = Paths {
            config_file: p.join("config.toml"),
            cache_dir: p.join("cache"),
            data_dir: p.join("data"),
            sessions_dir: p.join("cache/sessions"),
            marketplaces_dir: p.join("cache/marketplaces"),
            plugin_store: p.join("data/plugins"),
            approvals_file: p.join("data/approvals.toml"),
            usage_db: p.join("data/usage.db"),
        };
        let proxy = ProxyConnection {
            url: zygo_proxy::Url::parse("http://127.0.0.1:1/").unwrap(),
            token: "tok".into(),
            mode: zygo_proxy::session::LaunchMode::Key,
        };
        let (sd, pid) = open(&paths, "S1", Some(&proxy)).unwrap();
        assert!(zygo_core::session_dir::live(&sd.root), "open must hold the pid lock");
        let w = ExecWindow::open(&[]);
        drop(pid);
        let dead = !zygo_core::session_dir::live(&sd.root);
        w.close();
        assert!(dead, "the launcher's dropped pid lock leaves the session live through a child's copy of its descriptor");
    }
}
