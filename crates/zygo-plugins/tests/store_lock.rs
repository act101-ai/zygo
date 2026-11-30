//! `StoreLock` frees the store lock when it is dropped, also while another process holds a copy of its descriptor.
//! A `flock` lock belongs to the open file description: closing one descriptor frees it only when no other
//! descriptor refers to that description. A child process spawned by any thread gets a copy of every descriptor
//! (close-on-exec ones too) until its `exec` (Linux `posix_spawn` clones without `CLONE_FILES`; XNU `fdt_fork`
//! keeps `FP_CLOEXEC` entries when `in_exec` is false, which is the case for `fork` and `posix_spawn`). The child
//! here waits in that window on a pipe, so the test is deterministic: no sleep, no timing.
#![cfg(unix)]

use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::Instant;

use zygo_plugins::store::lock_until;

#[test] // K§6.1.3: dropping the delivered value frees the store lock (CI macOS, PR #283)
fn a_dropped_store_lock_is_free_while_a_spawning_child_holds_a_copy_of_its_descriptor() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("plugins");
    let lock = lock_until(&root, false, Instant::now()).unwrap().expect("shared store lock");
    let (mut ready_r, ready_w) = std::io::pipe().unwrap();
    let (go_r, go_w) = std::io::pipe().unwrap();
    let (ready_fd, go_fd, go_w_fd) = (ready_w.as_raw_fd(), go_r.as_raw_fd(), go_w.as_raw_fd());
    let mut c = Command::new("/bin/sh");
    c.args(["-c", "exit 0"]);
    // SAFETY: the closure calls only `close`, `write` and `read`, which are async-signal-safe, on descriptors that
    // stay open in the child until its `exec`.
    unsafe {
        c.pre_exec(move || {
            // The child's copy of the write end of `go` closes, so its read ends when the test closes `go_w`.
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
        child.unwrap().wait().unwrap()
    });
    let mut b = [0u8];
    ready_r.read_exact(&mut b).expect("the child waits before its exec");
    // The child is alive with a copy of the lock descriptor.
    drop(lock);
    let free = lock_until(&root, true, Instant::now()).unwrap().is_some();
    // Closing `go` lets the child exec; a panic above closes it too, when the unwind drops `go_w`.
    drop(go_w);
    assert!(spawner.join().unwrap().success());
    assert!(free, "the dropped shared lock must free the store although a child holds a copy of its descriptor");
}
