#![cfg(unix)]
//! The sync lock `mail/sync/lock` (S§8.3 step 3, §4 C11) is free once the sync released it, also while a child that
//! another thread spawned holds a copy of its descriptor. The test seam opens that child at `before_release`, under
//! the lock; the child waits before its `exec` on a pipe, so no test sleeps or reads the wall clock. From that moment
//! the injected clock steps past `LOCK_WAIT` at each read, so a later pass that meets the lock still held ends its wait
//! (the sync returns) instead of polling for ever.
mod common;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{Machine, Remote, ALICE, WS_ID};
use zygo_config::MailConfig;
use zygo_core::paths::Paths;
use zygo_mail_sync::env::{self, Crash, Env, Verdict};
use zygo_mail_sync::sync::{run, Mode};
use zygo_redact::DeadlinePolicy;
use zygo_workspace::state::Workspace;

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

/// The injected clock: 2023-11-14T22:13:20Z until the window opens; from then each `now()` is 31 s later than the one
/// before, more than `LOCK_WAIT` (30 s), so a `take_lock` that finds the lock held gives up at its second look.
struct Steps {
    opened: Arc<AtomicBool>,
    reads: AtomicU64,
}
impl env::Clock for Steps {
    fn now(&self) -> SystemTime {
        let steps = if self.opened.load(Ordering::SeqCst) { self.reads.fetch_add(1, Ordering::SeqCst) + 1 } else { 0 };
        UNIX_EPOCH + Duration::from_secs(1_700_000_000 + 31 * steps)
    }
}

struct Local;
impl env::Probe for Local {
    fn probe(&self, _: &str) -> Verdict {
        Verdict::Local
    }
}

struct NoSpawn;
impl env::Spawner for NoSpawn {
    fn spawn_sync(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
}

struct NoWake;
impl env::Wake for NoWake {
    fn wake(&self, _: &Paths, _: &Workspace, _: &[String], _: &MailConfig, _: SystemTime) {}
}

/// At the first `before_release` (under the lock): checks that the sync holds its lock, opens the window and starts
/// the steps of the clock. A later pass opens no second window; its `take_lock` either gets the lock or gives up on the
/// stepping clock, so the run ends and the test passes or fails, never waits.
struct OpenAt {
    lock: PathBuf,
    window: Arc<Mutex<Option<ExecWindow>>>,
    opened: Arc<AtomicBool>,
}
impl env::Seam for OpenAt {
    fn at(&self, point: &'static str) -> Result<(), Crash> {
        let mut window = self.window.lock().unwrap();
        if point == "before_release" && window.is_none() {
            assert!(held(&self.lock), "the sync must hold its lock at before_release");
            *window = Some(ExecWindow::open(&[]));
            self.opened.store(true, Ordering::SeqCst);
        }
        Ok(())
    }
}

#[test] // S§8.3 step 3, §4 C11: the released sync lock is free
fn a_released_sync_lock_is_free_while_a_spawning_child_holds_a_copy_of_its_descriptor() {
    let r = Remote::new();
    let a = Machine::new(&r);
    a.config(Some("a"), "");
    a.workspace(&[(ALICE, "alice")]);
    let window = Arc::new(Mutex::new(None));
    let opened = Arc::new(AtomicBool::new(false));
    let env = Env {
        paths: a.paths.clone(),
        clock: Box::new(Steps { opened: opened.clone(), reads: AtomicU64::new(0) }),
        probe: Box::new(Local),
        seam: Box::new(OpenAt { lock: a.sp().lock, window: window.clone(), opened }),
        spawner: Box::new(NoSpawn),
        wake: Box::new(NoWake),
        secret_policy: DeadlinePolicy { base: Duration::from_secs(3600), ..Default::default() },
    };
    let r = run(&env, WS_ID, Mode::Cli);
    assert!(r.is_ok(), "{r:?}");
    let free = !held(&a.sp().lock);
    window.lock().unwrap().take().expect("the seam opened the window").close();
    assert!(free, "the released sync lock must be free although a child holds a copy of its descriptor");
}
