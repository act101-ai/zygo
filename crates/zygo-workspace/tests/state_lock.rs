#![cfg(unix)]
//! The workspace locks of `lock_open` (§4 C11): `Store::update` (exclusive, the state `lock`) and `Delivery`
//! (shared, `mail/lock`) free their lock when they end, also while a child that another thread spawned holds a copy
//! of its descriptor. The child waits before its `exec` on a pipe, so no test sleeps or reads a clock.
use std::path::Path;
use std::time::Duration;

use zygo_core::paths::Paths;
use zygo_workspace::mail::Delivery;
use zygo_workspace::state::{Phase, Store, Workspace};

const ID: &str = "0123456789abcdef";

fn paths(p: &Path) -> Paths {
    Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    }
}

/// The identity fields of a valid state (as tests/mail_wake.rs `ws`).
fn fill(w: &mut Workspace) {
    w.name = "app".into();
    w.tmux_session = "zygo-app".into();
    w.common_dir = "/srv/app/.git".into();
    w.main_root = "/srv/app".into();
    w.loadout = "solo".into();
    w.phase = Phase::Up;
}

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

#[test] // W§7.3, §4 C11: the lock of `update` is free when it returns
fn a_store_update_frees_its_lock_while_a_spawning_child_holds_a_copy_of_its_descriptor() {
    let t = tempfile::tempdir().unwrap();
    let p = paths(t.path());
    let store = Store::open(&p, ID);
    let lock = store.dir().join("lock");
    let mut win = None;
    let r = store.update(Duration::ZERO, &mut |w| {
        assert!(held(&lock), "update must hold the state lock in its closure");
        win = Some(ExecWindow::open(&[]));
        fill(w);
        Ok(())
    });
    assert!(r.is_ok(), "{r:?}");
    let free = !held(&lock);
    win.expect("the closure ran").close();
    assert!(free, "the state lock is still held through the child's copy of the descriptor");
}

#[test] // M§5 P1, §4 C11: the shared `mail/lock` of a delivery is free when the delivery is dropped
fn a_dropped_delivery_frees_mail_lock_while_a_spawning_child_holds_a_copy_of_its_descriptor() {
    let t = tempfile::tempdir().unwrap();
    let p = paths(t.path());
    let store = Store::open(&p, ID);
    store
        .update(Duration::ZERO, &mut |w| {
            fill(w);
            Ok(())
        })
        .unwrap();
    let mail_lock = store.dir().join("mail/lock");
    let d = Delivery::begin(&store, Duration::ZERO).unwrap();
    assert!(held(&mail_lock), "Delivery::begin must hold mail/lock");
    let w = ExecWindow::open(&[]);
    drop(d);
    let free = !held(&mail_lock);
    w.close();
    assert!(free, "mail/lock is still held through the child's copy of the descriptor");
}
