//! The seams that the sync walks share (mail sync design S§19): the injected clock and public probe, the crash and
//! count hook, the multiplexer stub, the `Env` that holds them, the one-pass helpers and the guards that keep a
//! spawning test and a lock-sensitive test apart. Moved from `sync_pass.rs` (F8) so that the no-content walks reuse them.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use std::path::Path;

use super::{git, git_in, plain, Machine, Remote, WS_ID};
use zygo_mail::store::Workspace;
use zygo_mail::sync::address::Address;
use zygo_mail::sync::core::{Config, MailConfig, Paths};
use zygo_mail::sync::env::{self, Crash, Env, Seam, Spawner, Verdict, Wake};
use zygo_mail::sync::sync::{run, run_with, Mode, Opts};
use zygo_mail::sync::ulid::Ulid;

/// The wake text of the core (`zygo_workspace::mail::wake::WAKE_TEXT`), which [`StubWake`] records.
pub const WAKE_TEXT: &str = "zygo: you have mail; read it with mail_read";

/// Every test holds this lock: a lock-sensitive test for writing, every other test for reading. A child that another
/// thread of this process starts holds a copy of each open file description from its fork to its exec (O_CLOEXEC
/// closes the copy only at the exec), so an `flock` this process released can stay busy for that moment. With no
/// other test running, nothing spawns while a lock-sensitive test takes or retakes the sync lock (MS-13 round 2).
pub static SPAWNS: RwLock<()> = RwLock::new(());

/// The guard of a test that takes the sync lock in child mode, retakes it after a mark, takes it itself, or steps the
/// injected clock while it waits for it.
pub fn exclusive() -> RwLockWriteGuard<'static, ()> {
    SPAWNS.write().unwrap_or_else(|e| e.into_inner())
}

/// The guard of every other test: it may spawn while others of its kind run.
pub fn shared() -> RwLockReadGuard<'static, ()> {
    SPAWNS.read().unwrap_or_else(|e| e.into_inner())
}

/// 2023-11-14T22:13:20Z.
pub const T0: u64 = 1_700_000_000;
pub const BRANCH: &str = "zygo/mail";

/// The injected clock: `now()` gives `UNIX_EPOCH + secs`, then adds `step` seconds (0: a fixed clock).
pub struct Clock(pub Arc<AtomicU64>, pub u64);
impl Clock {
    pub fn at(secs: u64) -> Clock {
        Clock(Arc::new(AtomicU64::new(secs)), 0)
    }
    pub fn stepping(secs: u64, step: u64) -> Clock {
        Clock(Arc::new(AtomicU64::new(secs)), step)
    }
}
impl env::Clock for Clock {
    fn now(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(self.0.fetch_add(self.1, Ordering::SeqCst))
    }
}

/// The injected public probe.
pub struct Says(pub Verdict);
impl env::Probe for Says {
    fn probe(&self, _: &str) -> Verdict {
        self.0.clone()
    }
}

pub type HookFn = Box<dyn FnMut(&'static str) -> Result<(), Crash> + Send>;
/// The test seam: a closure called at each named point.
pub struct Hook(Mutex<HookFn>);
impl Hook {
    pub fn none() -> Hook {
        Hook::new(|_| Ok(()))
    }
    pub fn new(f: impl FnMut(&'static str) -> Result<(), Crash> + Send + 'static) -> Hook {
        Hook(Mutex::new(Box::new(f)))
    }
    /// `Err(Crash(point))` at the first call at `point`.
    pub fn crash_at(point: &'static str) -> Hook {
        let mut done = false;
        Hook::new(move |p| {
            if p == point && !done {
                done = true;
                Err(Crash(p))
            } else {
                Ok(())
            }
        })
    }
}
impl Seam for Hook {
    fn at(&self, p: &'static str) -> Result<(), Crash> {
        (self.0.lock().unwrap())(p)
    }
}

pub struct NoSpawn;
impl Spawner for NoSpawn {
    fn spawn_sync(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
}

pub type Typed = Arc<Mutex<Vec<(String, String)>>>;

/// The wake seam (PH-22): the plugin asks the core for the M§7.3 wake of the keys (`zygo mail wake`); this stub
/// records `(%3, WAKE_TEXT)` for each key when the member is idle, and nothing when it is busy. The gap and idle
/// rules of the core wake are tested in `crates/zygo-workspace/tests/mail_wake.rs`.
pub struct StubWake {
    pub idle: bool,
    pub typed: Typed,
}
impl StubWake {
    pub fn busy() -> StubWake {
        StubWake { idle: false, typed: Typed::default() }
    }
}
impl Wake for StubWake {
    fn wake(&self, _: &Paths, _: &Workspace, keys: &[String], _: &MailConfig, _: SystemTime) {
        if self.idle {
            self.typed.lock().unwrap().extend(keys.iter().map(|_| ("%3".to_string(), WAKE_TEXT.to_string())));
        }
    }
}

pub fn env(m: &Machine, seam: Hook, clock: Clock, probe: Verdict, wake: StubWake) -> Env {
    m.use_config(); // the `[mail]` section of `m` (PH-22: the host of this thread reads one config)
    Env {
        paths: m.paths.clone(),
        clock: Box::new(clock),
        probe: Box::new(Says(probe)),
        seam: Box::new(seam),
        spawner: Box::new(NoSpawn),
        wake: Box::new(wake),
    }
}

pub fn plain_env(m: &Machine) -> Env {
    env(m, Hook::none(), Clock::at(T0), Verdict::Local, StubWake::busy())
}
pub fn hook_env(m: &Machine, h: Hook) -> Env {
    env(m, h, Clock::at(T0), Verdict::Local, StubWake::busy())
}
pub fn sync(m: &Machine) -> zygo_mail::sync::sync::Report {
    run(&plain_env(m), WS_ID, Mode::Cli).unwrap()
}

/// One message from member `from` to `to.0@to.1` through the send path of MS-9, at `secs`.
pub fn send_at(m: &Machine, from: &str, to: (&str, &str), body: &str, secs: u64) -> Ulid {
    send_with(m, &config(m), from, to, body, secs)
}

/// The config of machine `m`, as the sync loads it.
pub fn config(m: &Machine) -> Config {
    {
        m.use_config();
        zygo_mail::sync::core::load_config().unwrap()
    }
}

/// [`send_at`] with the config `cfg` of `m`.
pub fn send_with(m: &Machine, cfg: &Config, from: &str, to: (&str, &str), body: &str, secs: u64) -> Ulid {
    send_subject(m, cfg, from, to, "status", body, secs)
}

/// [`send_with`] with the subject `subject`.
pub fn send_subject(m: &Machine, cfg: &Config, from: &str, to: (&str, &str), subject: &str, body: &str, secs: u64) -> Ulid {
    let s = zygo_mail::sync::core::sync_for(&cfg, "app");
    let to = Address { name: to.0.into(), host: to.1.into() };
    zygo_mail::sync::outbox::send_remote(&m.sp(), s.as_ref(), Some(from), &to, subject, body, &m.root, UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap()
}

/// [`send_at`] at `T0` plus a counter of this process, so the ULIDs of two sends differ in time.
pub fn send(m: &Machine, from: &str, to: (&str, &str), body: &str) -> Ulid {
    static N: AtomicU64 = AtomicU64::new(1);
    send_at(m, from, to, body, T0 + N.fetch_add(1, Ordering::SeqCst))
}

/// A hook that counts the calls at each point in `counts`, then runs `f`.
pub fn counting(counts: Arc<Mutex<BTreeMap<&'static str, usize>>>, mut f: impl FnMut(&'static str, usize) + Send + 'static) -> Hook {
    Hook::new(move |p| {
        let n = {
            let mut c = counts.lock().unwrap();
            let n = c.entry(p).or_default();
            *n += 1;
            *n
        };
        f(p, n);
        Ok(())
    })
}

/// One year, in seconds (S§19 #18).
pub const YEAR: u64 = 365 * 86_400;

/// One CLI sync of `m` with `zygo mail sync --prune`, the clock fixed at `secs`.
pub fn prune_now(m: &Machine, secs: u64) -> zygo_mail::sync::sync::Report {
    run_with(&env(m, Hook::none(), Clock::at(secs), Verdict::Local, StubWake::busy()), WS_ID, Mode::Cli, &Opts { prune: true }).unwrap()
}

/// The commit count of `refs/heads/zygo/mail` in the bare repository.
pub fn count(r: &Remote) -> u64 {
    git(&r.bare, &["rev-list", "--count", "refs/heads/zygo/mail"]).parse().unwrap()
}

/// `n` new commits on `refname` in `repo` with one `git fast-import` (one process): each has the tree of the one
/// before and that one as parent; the first starts at the current `refname`, or is a root when it does not exist.
/// Returns the new tip.
pub fn grow(repo: &Path, refname: &str, n: u64) -> String {
    let o = plain(repo).args(["rev-parse", "--verify", "-q", refname]).output().unwrap();
    let from = String::from_utf8(o.stdout).unwrap().trim_end().to_string();
    let mut s = String::new();
    for i in 0..n {
        s.push_str(&format!("commit {refname}\ncommitter t <t@t.invalid> {T0} +0000\ndata 0\n"));
        if i == 0 && !from.is_empty() {
            s.push_str(&format!("from {from}\n"));
        }
        s.push('\n');
    }
    git_in(repo, &["fast-import", "--quiet"], s.as_bytes());
    git(repo, &["rev-parse", refname])
}
