//! `approve_in` frees `<file>.lock` when it returns, also while a forked child holds a copy of the lock descriptor.
//! A `flock` lock belongs to the open file description: a close frees it only with the last descriptor of that
//! description, and from fork to exec (here: to exit) the child holds one. An unlock frees it.
//!
//! The approvals file is a FIFO, so the test knows when `approve_in` holds the lock: the test's writer open of the
//! FIFO ends only when `approve_in` opens it to read, after its lock. While the test holds that writer, `approve_in`
//! waits in its read; the test puts a regular empty file at the path (so the second read, in `is_approved_in`,
//! waits for nothing), checks that the lock is held, forks the child and closes the writer. No sleep, no timing.
//! The FIFO opens: the test's one writer and `approve_in`'s one reader; only when `approve_in` ends before its
//! read, the worker opens one more reader (non-blocking), so that the test's writer open still ends.
#![cfg(unix)]

use std::fs::OpenOptions;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::mpsc;

use zygo_plugins::approve::approve_in;

/// The forked child and its pipe. On drop (also in a panic) it closes the write end, which lets the child exit,
/// reaps the child only if the fork made one, and closes the read end.
struct Reap {
    w: Option<std::io::PipeWriter>,
    r: Option<std::io::PipeReader>,
    child: libc::pid_t,
}

impl Drop for Reap {
    fn drop(&mut self) {
        drop(self.w.take());
        if self.child > 0 {
            unsafe { libc::waitpid(self.child, std::ptr::null_mut(), 0) };
        }
        drop(self.r.take());
    }
}

#[test] // §15.7: the approvals lock is free when approve_in returns
fn approve_in_frees_its_lock_while_a_forked_child_holds_the_descriptor() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("approvals.toml");
    let regular = t.path().join("regular");
    std::fs::write(&regular, "").unwrap();
    let c = std::ffi::CString::new(file.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    let (done_tx, done_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let f = file.clone();
    let worker = std::thread::spawn(move || {
        let r = std::panic::catch_unwind(|| approve_in(&f, "act101", "act-lite", &"a".repeat(64)))
            .map_err(|_| "approve_in panicked".to_string())
            .and_then(|r| r.map_err(|e| e.to_string()));
        // When approve_in ends before its read, this reader ends the test's writer open. It stays open until the
        // test releases it (also when the test panics: its sender drops).
        let keep = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(&f);
        let _ = done_tx.send(r);
        let _ = release_rx.recv();
        drop(keep);
    });
    // approve_in holds the lock and waits in its read until this writer closes.
    let writer = OpenOptions::new().write(true).open(&file).unwrap();
    let writer_fd = writer.as_raw_fd();
    // The second read finds a regular file; from here a panic (which closes the writer) lets approve_in end.
    std::fs::rename(&regular, &file).unwrap();
    let lock_path = t.path().join("approvals.toml.lock");
    // The lock is held before the fork; the probe's descriptor closes before the fork.
    let held = OpenOptions::new().read(true).open(&lock_path).map_err(fs4::TryLockError::from).and_then(|l| fs4::FileExt::try_lock(&l));
    assert!(matches!(held, Err(fs4::TryLockError::WouldBlock)), "approve_in must hold the lock in its read: {held:?}");
    let (r, w) = std::io::pipe().unwrap();
    let mut g = Reap { w: Some(w), r: Some(r), child: 0 };
    let (r_fd, w_fd) = (g.r.as_ref().unwrap().as_raw_fd(), g.w.as_ref().unwrap().as_raw_fd());
    g.child = unsafe { libc::fork() };
    if g.child == 0 {
        // The child keeps its copy of the lock descriptor. Only async-signal-safe calls: it closes its copies of
        // the FIFO writer (so approve_in's read ends) and of the pipe's write end, and waits until the parent
        // closes the pipe.
        let mut b = 0u8;
        unsafe {
            libc::close(writer_fd);
            libc::close(w_fd);
            libc::read(r_fd, (&mut b as *mut u8).cast(), 1);
            libc::_exit(0);
        }
    }
    // The read ends (EOF); approve_in reads the regular file, writes the approval and returns.
    drop(writer);
    let res = done_rx.recv().unwrap();
    // A panic here releases and reaps the child through `g` and ends the worker through `release_tx`.
    assert_eq!(res, Ok(()));
    let lock = OpenOptions::new().read(true).open(&lock_path).unwrap();
    let free = fs4::FileExt::try_lock(&lock).is_ok();
    drop(lock);
    let child = g.child;
    drop(g);
    drop(release_tx);
    worker.join().unwrap();
    assert!(child > 0);
    assert!(free, "the approvals lock is still held through the child's copy of the descriptor");
}
