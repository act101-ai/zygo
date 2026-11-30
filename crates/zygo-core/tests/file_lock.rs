//! `FileLock` (§4 C11): a held lock refuses another taker, and its drop frees it, also while a child that another
//! thread spawned holds a copy of its descriptor. A `flock` lock belongs to the open file description: a close frees
//! it only with the last descriptor of that description, and a child holds a copy of each descriptor from its fork to
//! its `exec`. The child of the fork tests waits in that window on a pipe, so no test sleeps or reads a clock.

use std::fs::File;
use std::path::Path;

use zygo_core::file_lock::{FileLock, Mode, NotLocked, TryLockError};

/// Opens `p` read and write, created when missing, not truncated.
fn open(p: &Path) -> File {
    std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(p).unwrap()
}

#[test] // §4 C11: a held lock refuses another taker; its drop frees it
fn an_exclusive_lock_refuses_another_taker_until_dropped() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("x.lock");
    let l = FileLock::lock(open(&p), Mode::Exclusive).unwrap();
    let second = FileLock::try_lock(open(&p), Mode::Shared);
    assert!(matches!(second, Err(NotLocked { error: TryLockError::WouldBlock, .. })), "{second:?}");
    drop(l);
    assert!(FileLock::try_lock(open(&p), Mode::Exclusive).is_ok());
}

#[cfg(unix)]
mod fork {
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

    #[test] // §4 C11: the drop of an exclusive lock unlocks before the close
    fn a_dropped_exclusive_lock_is_free_while_a_spawning_child_holds_a_copy_of_its_descriptor() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("x.lock");
        let l = FileLock::lock(open(&p), Mode::Exclusive).unwrap();
        assert!(held(&p), "the lock is held before the fork");
        let w = ExecWindow::open(&[]);
        drop(l);
        let free = !held(&p);
        w.close();
        assert!(free, "the dropped exclusive lock must be free although a child holds a copy of its descriptor");
    }

    #[test] // §4 C11: the drop of a shared lock unlocks before the close
    fn a_dropped_shared_lock_is_free_while_a_spawning_child_holds_a_copy_of_its_descriptor() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("x.lock");
        let l = FileLock::try_lock(open(&p), Mode::Shared).unwrap();
        assert!(held(&p), "the lock is held before the fork");
        let w = ExecWindow::open(&[]);
        drop(l);
        let free = !held(&p);
        w.close();
        assert!(free, "the dropped shared lock must be free although a child holds a copy of its descriptor");
    }
}
