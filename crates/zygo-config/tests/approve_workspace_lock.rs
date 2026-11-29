//! `approve_workspace_in` frees `<file>.lock` when it returns (R§7.2, §4 C11), also while a child that another
//! thread spawned holds a copy of the lock descriptor. A `flock` lock belongs to the open file description: a close
//! frees it only with the last descriptor of that description, and a child holds a copy of each descriptor from its
//! fork to its `exec`. An unlock frees it.
//!
//! The approvals file is a FIFO, so the test knows when `approve_workspace_in` holds the lock: the test's writer open
//! of the FIFO ends only when `approve_workspace_in` opens it to read, after its lock. While the test holds that
//! writer, `approve_workspace_in` waits in its read; the test checks that the lock is held, opens the window (the
//! child closes its copy of the writer before it waits) and closes the writer. No sleep. The FIFO opens: the test's
//! one writer and `approve_workspace_in`'s one reader; only when `approve_workspace_in` ends before its read, the
//! worker opens one more reader (non-blocking), so that the test's writer open still ends.
#![cfg(unix)]

use std::fs::OpenOptions;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::mpsc;
use std::time::Duration;

use zygo_config::repo_def::{approve_workspace_in, Stored};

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

/// True when a second handle's exclusive fs4 `try_lock` on `p` gets `WouldBlock`; a lock it gets is unlocked, and the
/// handle closes, before the return.
fn held(p: &std::path::Path) -> bool {
    let f = std::fs::File::open(p).unwrap_or_else(|e| panic!("open {}: {e}", p.display()));
    match fs4::FileExt::try_lock(&f) {
        Ok(()) => {
            fs4::FileExt::unlock(&f).unwrap();
            false
        }
        Err(fs4::TryLockError::WouldBlock) => true,
        Err(fs4::TryLockError::Error(e)) => panic!("try_lock {}: {e}", p.display()),
    }
}

#[test] // R§7.2, §4 C11: the workspace approvals lock is free when approve_workspace_in returns
fn approve_workspace_in_frees_its_lock_while_a_spawning_child_holds_a_copy_of_its_descriptor() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("approvals.toml");
    let c = std::ffi::CString::new(file.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    let (done_tx, done_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let f = file.clone();
    let worker = std::thread::spawn(move || {
        let r = std::panic::catch_unwind(|| approve_workspace_in(&f, "0123456789abcdef", &"a".repeat(64)))
            .map_err(|_| "approve_workspace_in panicked".to_string())
            .and_then(|r| r.map_err(|e| e.to_string()));
        // When approve_workspace_in ends before its read, this reader ends the test's writer open. It stays open
        // until the test releases it (also when the test panics: its sender drops).
        let keep = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(&f);
        let _ = done_tx.send(r);
        let _ = release_rx.recv();
        drop(keep);
    });
    // approve_workspace_in holds the lock and waits in its read until this writer closes; a panic from here closes
    // it too, so approve_workspace_in ends.
    let writer = OpenOptions::new().write(true).open(&file).unwrap();
    let writer_fd = writer.as_raw_fd();
    let lock_path = t.path().join("approvals.toml.lock");
    assert!(held(&lock_path), "approve_workspace_in must hold the lock in its read");
    let w = ExecWindow::open(&[writer_fd]);
    // The read ends (EOF); approve_workspace_in writes the approval and returns.
    drop(writer);
    let res: Result<Stored, String> =
        done_rx.recv_timeout(Duration::from_secs(60)).expect("approve_workspace_in returns after its read ends");
    // A panic here closes the window through `w` and ends the worker through `release_tx`.
    assert_eq!(res, Ok(Stored::Added));
    let free = !held(&lock_path);
    w.close();
    drop(release_tx);
    worker.join().unwrap();
    assert!(free, "the workspace approvals lock is still held through the child's copy of the descriptor");
}
