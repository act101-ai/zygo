//! The native host of the mail sync tests (PH-22): the tests of the removed crate `zygo-mail-sync`, moved here. The
//! host calls of [`zygo_mail::sync::sys::Sys`] run on the test machine: git with the environment of the hardened
//! builder (`zygo_plugins::sync::git_command`, `zygo_config::repo_file::git_command_for`), the OS lock of
//! `lock.acquire`, the device and inode of `probe.stat`, a recorded sync start and wake, and the `[mail]` section of
//! the machine's config file. Local bare repositories on `file://` URLs; no network host is asked.
#![allow(dead_code)]

use std::cell::RefCell;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use zygo_mail::sync::core::Paths;
use zygo_mail::sync::state::SyncPaths;
use zygo_mail::sync::sys::{self, Builder, Held, Output, Secret, Sys, PAST_LIMIT};

/// The workspace id of every test machine.
pub const WS_ID: &str = "0123456789abcdef";
/// The pane key of member `alice` on machine A.
pub const ALICE: &str = "kalice222";
/// The pane key of member `bob` on machine B.
pub const BOB: &str = "kbobbb222";

/// The git variables that would make a child git read another repository, another config or another author.
const CLEARED: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_SYSTEM",
    "GIT_CONFIG_NOSYSTEM",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_PARAMETERS",
    "GIT_AUTHOR_NAME",
    "GIT_AUTHOR_EMAIL",
    "GIT_COMMITTER_NAME",
    "GIT_COMMITTER_EMAIL",
    "ACT_CONFIG_DIR",
];

/// The config of every hardened git call (`zygo_plugins::sync` `OVERRIDES`, after `core.hooksPath`).
const OVERRIDES: &[&str] = &[
    "core.fsmonitor=false",
    "core.autocrlf=false",
    "protocol.ext.allow=never",
    "filter.lfs.process=",
    "filter.lfs.smudge=",
    "filter.lfs.clean=",
    "filter.lfs.required=false",
    "submodule.recurse=false",
];

/// A folder under the cargo test temp folder, removed on drop.
pub struct TempDir(PathBuf);

impl TempDir {
    /// A new folder; the host of this thread is installed first, so the code under test can run in it.
    pub fn new() -> TempDir {
        host();
        TempDir::raw()
    }

    fn raw() -> TempDir {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("zm-{}-{n}-{nanos}", std::process::id()));
        fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The wall clock of the host, as `clock.wall-ms` gives it, unless a test sets it.
#[derive(Default)]
pub struct Host {
    /// The `[mail]` section: `Ok(None)` reads the config file of [`Host::config`].
    pub mail: RefCell<Option<Result<Option<String>, String>>>,
    /// The user config file of the machine (its `[mail]` table is the section).
    pub config: RefCell<Option<PathBuf>>,
    /// The answer of `secrets.check`.
    pub secret: RefCell<Option<Secret>>,
    /// Each workspace id of a `spawn_sync`.
    pub spawned: RefCell<Vec<String>>,
    /// The answer of `spawn_sync`.
    pub spawn_fails: RefCell<Option<String>>,
    /// Each wake: the workspace id and the keys.
    pub woke: RefCell<Vec<(String, Vec<String>)>>,
    /// An error that `lock.acquire` gives in place of a lock (the host's `moved:` check, for example).
    pub lock_error: RefCell<Option<String>>,
    /// The answer of `probe.stat` for a path, in place of the real device and inode ([`pin_file_id`]).
    pub file_ids: RefCell<Vec<(PathBuf, (u64, u64))>>,
    /// The test point hooks: `(state folder, point, hook)`; `Err` stops the step ([`hook`]).
    pub points: RefCell<Vec<(PathBuf, &'static str, PointFn)>>,
    /// Each `git` call: the folder it runs in, the `HOME` it sets, and the entries of that folder at the call.
    pub git_runs: RefCell<Vec<GitRun>>,
}

/// One recorded `git` host call ([`Host::git_runs`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRun {
    pub dir: Option<PathBuf>,
    pub home: Option<String>,
    pub entries: Option<usize>,
}

/// A test point hook.
pub type PointFn = Box<dyn FnMut() -> Result<(), String>>;

/// Sets (`Some`) or clears (`None`) the hook of `point` for the state folder `dir` on the host of this thread
/// (`zygo_workspace::up::testing::hook` in the crate tests).
pub fn hook(dir: &Path, point: &'static str, f: Option<Box<dyn FnMut() -> Result<(), String> + Send>>) {
    let h = host();
    let mut points = h.points.borrow_mut();
    points.retain(|(d, n, _)| !(d == dir && *n == point));
    if let Some(f) = f {
        points.push((dir.to_path_buf(), point, f));
    }
}

/// Makes `probe.stat` of `path` give `id` on the host of this thread: a file system that gives a folder the same
/// device and inode again after a delete.
pub fn pin_file_id(path: &Path, id: (u64, u64)) {
    host().file_ids.borrow_mut().push((path.to_path_buf(), id));
}

// The host of this thread, installed by [`install`].
thread_local! {
    static HOST: RefCell<Option<Rc<Host>>> = const { RefCell::new(None) };
}

/// Installs a new [`Host`] on this thread and gives it.
pub fn install() -> Rc<Host> {
    home();
    let h = Rc::new(Host::default());
    sys::install(h.clone());
    HOST.with(|c| *c.borrow_mut() = Some(h.clone()));
    h
}

/// The host of this thread; installs one when there is none.
pub fn host() -> Rc<Host> {
    HOST.with(|c| c.borrow().clone()).unwrap_or_else(install)
}

/// The hardened git builder of the host (`zygo_plugins::sync::git_command`) in `cwd`.
pub fn hardened(cwd: Option<&Path>) -> Command {
    let mut c = Command::new("git");
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    c.arg("--no-optional-locks");
    c.args(["-c", OVERRIDES[0], "-c", "core.hooksPath=/dev/null"]);
    for kv in &OVERRIDES[1..] {
        c.args(["-c", kv]);
    }
    for k in &CLEARED[..12] {
        c.env_remove(k);
    }
    for (k, _) in std::env::vars_os() {
        if k.to_str().is_some_and(|k| k.to_ascii_uppercase().starts_with("GIT_CONFIG")) {
            c.env_remove(k);
        }
    }
    c.env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .env("GIT_ALLOW_PROTOCOL", "file:https:ssh")
        .env("LC_ALL", "C");
    if let Some(p) = cwd.and_then(Path::parent) {
        c.env("GIT_CEILING_DIRECTORIES", p);
    }
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        c.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    }
    c
}

/// The repository-query builder of the host (`zygo_config::repo_file::git_command_for`) in `cwd`.
fn repo_builder(cwd: Option<&Path>) -> Command {
    let mut c = Command::new("git");
    if let Some(d) = cwd {
        c.current_dir(d);
    }
    for k in &CLEARED[..12] {
        c.env_remove(k);
    }
    for (k, _) in std::env::vars_os() {
        if k.to_str().is_some_and(|k| k.starts_with("GIT_CONFIG")) {
            c.env_remove(k);
        }
    }
    c.env("LC_ALL", "C");
    c
}

/// Runs `c` with stdin empty until it exits or `timeout` passes (then it is killed: [`PAST_LIMIT`]).
fn run_bounded(mut c: Command, timeout: Duration) -> Result<Output, String> {
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut ch = c.spawn().map_err(|e| format!("git: {e}"))?;
    let (mut so, mut se) = (ch.stdout.take().unwrap(), ch.stderr.take().unwrap());
    let out = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = so.read_to_end(&mut b);
        b
    });
    let err = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = se.read_to_end(&mut b);
        b
    });
    let end = Instant::now() + timeout;
    let status = loop {
        if let Some(s) = ch.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if Instant::now() >= end {
            let _ = ch.kill();
            let _ = ch.wait();
            return Err(format!("git: {PAST_LIMIT}"));
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    Ok(Output { status: status.code().unwrap_or(-1), stdout: out.join().unwrap(), stderr: err.join().unwrap() })
}

impl Sys for Host {
    fn git(&self, builder: Builder, dir: Option<&Path>, args: &[&str], set_env: &[(&str, &str)], timeout: Duration) -> Result<Output, String> {
        let mut c = match builder {
            Builder::Hardened => hardened(dir),
            Builder::Repo => repo_builder(dir),
        };
        c.args(args);
        self.git_runs.borrow_mut().push(GitRun {
            dir: dir.map(Path::to_path_buf),
            home: set_env.iter().find(|(k, _)| *k == "HOME").map(|(_, v)| (*v).to_string()),
            entries: dir.and_then(|d| fs::read_dir(d).ok()).map(Iterator::count),
        });
        for (k, v) in set_env {
            assert!(k.starts_with("GIT_") || *k == "HOME", "git-ext takes only GIT_* and HOME: {k}");
            c.env(k, v);
        }
        run_bounded(c, timeout)
    }

    fn now(&self) -> SystemTime {
        SystemTime::now()
    }

    fn lock(&self, path: &Path, exclusive: bool, wait_ms: u32) -> Result<Option<Held>, String> {
        if let Some(e) = self.lock_error.borrow().clone() {
            return Err(e);
        }
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        // The host opens with `O_NOFOLLOW`: a link is the open's error.
        if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(format!("{}: {}", path.display(), std::io::Error::from_raw_os_error(if cfg!(target_os = "macos") { 62 } else { 40 })));
        }
        let f = match fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(format!("not found: {}: {e}", path.display())),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        if !f.metadata().is_ok_and(|m| m.is_file()) {
            return Err(format!("{}: not a regular file", path.display()));
        }
        let end = Instant::now() + Duration::from_millis(u64::from(wait_ms));
        loop {
            let r = if exclusive { f.try_lock() } else { f.try_lock_shared() };
            match r {
                Ok(()) => break,
                Err(fs::TryLockError::WouldBlock) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
                Err(fs::TryLockError::WouldBlock) => return Ok(None),
                Err(fs::TryLockError::Error(e)) => return Err(format!("{}: {e}", path.display())),
            }
        }
        let same = match (f.metadata(), fs::symlink_metadata(path)) {
            (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
            _ => false,
        };
        if !same {
            return Err(format!("moved: {}: the locked file is no longer at the path", path.display()));
        }
        Ok(Some(Box::new(Locked(f))))
    }

    fn file_id(&self, path: &Path) -> Option<(u64, u64)> {
        use std::os::unix::fs::MetadataExt;
        if let Some((_, id)) = self.file_ids.borrow().iter().find(|(p, _)| p == path) {
            return Some(*id);
        }
        fs::symlink_metadata(path).ok().map(|m| (m.dev(), m.ino()))
    }

    /// The set answer; with none, a stand-in of the core pass for the one built-in pattern these tests send (an AWS
    /// access key id, `aws_access_key_id`); the pass itself is tested in `crates/zygo-redact/tests/secret_pass.rs`.
    fn secrets(&self, json: &str, _root: &Path) -> Secret {
        if let Some(s) = self.secret.borrow().clone() {
            return s;
        }
        static AWS: OnceLock<regex::Regex> = OnceLock::new();
        let aws = AWS.get_or_init(|| regex::Regex::new(r"\bAKIA[0-9A-Z]{16}\b").unwrap());
        let mut ids = std::collections::BTreeSet::new();
        if aws.is_match(json) {
            ids.insert("aws_access_key_id".to_string());
        }
        // The `[[redaction.pattern]]` tables of the machine's config file (the user patterns of the core pass).
        let text = self.config.borrow().as_ref().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
        let table: toml::Table = toml::from_str(&text).unwrap_or_default();
        let pats = table.get("redaction").and_then(|r| r.get("pattern")).and_then(|p| p.as_array()).cloned().unwrap_or_default();
        for p in pats {
            let (Some(id), Some(re)) = (p.get("id").and_then(|v| v.as_str()), p.get("pattern").and_then(|v| v.as_str())) else { continue };
            if regex::Regex::new(re).is_ok_and(|r| r.is_match(json)) {
                ids.insert(id.to_string());
            }
        }
        if ids.is_empty() {
            Secret::Clear
        } else {
            Secret::Finding(ids.into_iter().collect())
        }
    }

    fn spawn_sync(&self, ws_id: &str) -> Result<(), String> {
        self.spawned.borrow_mut().push(ws_id.to_string());
        match self.spawn_fails.borrow().clone() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    fn wake(&self, ws_id: &str, keys: &[String]) {
        self.woke.borrow_mut().push((ws_id.to_string(), keys.to_vec()));
    }

    fn mail_section(&self) -> Result<Option<String>, String> {
        if let Some(r) = self.mail.borrow().clone() {
            return r;
        }
        let Some(p) = self.config.borrow().clone() else { return Ok(None) };
        let text = match fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let t: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
        Ok(t.get("mail").and_then(|m| m.as_table()).map(|m| toml::to_string(m).unwrap()))
    }

    fn host_path(&self, p: &Path) -> PathBuf {
        p.to_path_buf()
    }

    fn point(&self, dir: &Path, name: &'static str) -> Result<(), String> {
        let mut points = self.points.borrow_mut();
        match points.iter_mut().find(|(d, n, _)| d == dir && *n == name) {
            Some((_, _, f)) => f(),
            None => Ok(()),
        }
    }
}

/// The injected clock of a CLI sync that waits for the lock that `zygo ws forget` holds (MS-21 review F1): the
/// second `now()` (the first look after the lock was busy) runs `forget` once; the time stays at `secs`, so the wait
/// ends only when the lock is free.
pub struct ForgetClock(u64, std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>, AtomicU64);
impl ForgetClock {
    pub fn new(secs: u64, forget: Box<dyn FnOnce() + Send>) -> ForgetClock {
        ForgetClock(secs, std::sync::Mutex::new(Some(forget)), AtomicU64::new(0))
    }
}
impl zygo_mail::sync::env::Clock for ForgetClock {
    fn now(&self) -> SystemTime {
        if self.2.fetch_add(1, Ordering::SeqCst) == 1
            && let Some(f) = self.1.lock().unwrap().take()
        {
            f();
        }
        UNIX_EPOCH + Duration::from_secs(self.0)
    }
}

/// A held lock: its drop unlocks, then closes, as the host's `FileLock` does (§4 C11).
struct Locked(fs::File);
impl Drop for Locked {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// A deadline one hour away: a test not about time never times out under machine load.
pub fn far() -> Instant {
    Instant::now() + Duration::from_secs(3600)
}

/// The test `HOME` of this process: its `.gitconfig` turns on `commit.gpgSign` and `push.gpgSign` with a spy gpg
/// program that records each call and fails, and sets `push.default = matching` (a push with no refspec connects).
/// The first call sets `HOME`, `XDG_CONFIG_HOME` and `GIT_SSH_COMMAND` (a spy ssh that records each call and fails;
/// the builder keeps a set `GIT_SSH_COMMAND`) and removes the git author and config variables from the process
/// environment, so the code under test (which starts git with the process environment) reads only this config.
pub fn home() -> &'static Path {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let t = TempDir::raw();
        let h = t.path().canonicalize().unwrap();
        std::mem::forget(t);
        let spy = h.join("gpg-spy");
        fs::write(&spy, format!("#!/bin/sh\necho ran >> '{}'\nexit 1\n", h.join("gpg-ran").display())).unwrap();
        fs::set_permissions(&spy, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(
            h.join(".gitconfig"),
            format!(
                "[commit]\n\tgpgSign = true\n[push]\n\tgpgSign = true\n\tdefault = matching\n[gpg]\n\tprogram = {}\n[init]\n\tdefaultBranch = main\n",
                spy.display(),
            ),
        )
        .unwrap();
        let ssh = h.join("ssh-spy");
        fs::write(&ssh, format!("#!/bin/sh\necho ran >> '{}'\nexit 1\n", h.join("ssh-ran").display())).unwrap();
        fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
        fs::create_dir_all(h.join(".config")).unwrap();
        // SAFETY: every test calls `home()` (through `install`, `git`, `Remote::new` or `Machine::new`) before it
        // spawns a process, and `OnceLock` blocks the other callers until the variables are set.
        unsafe {
            std::env::set_var("HOME", &h);
            std::env::set_var("XDG_CONFIG_HOME", h.join(".config"));
            std::env::set_var("GIT_SSH_COMMAND", &ssh);
            for k in CLEARED {
                std::env::remove_var(k);
            }
        }
        h
    })
}

/// The count of gpg calls in this process so far.
pub fn gpg_calls() -> usize {
    fs::read_to_string(home().join("gpg-ran")).map(|s| s.lines().count()).unwrap_or(0)
}

/// The count of ssh calls in this process so far.
pub fn ssh_calls() -> usize {
    fs::read_to_string(home().join("ssh-ran")).map(|s| s.lines().count()).unwrap_or(0)
}

/// A plain `git` in `cwd` with the test `HOME`, without the git variables of [`CLEARED`].
pub fn plain(cwd: &Path) -> Command {
    host();
    let mut c = Command::new("git");
    c.current_dir(cwd);
    for k in CLEARED {
        c.env_remove(k);
    }
    c
}

/// `git -c commit.gpgSign=false -c push.gpgSign=false -c user.name=t -c user.email=t@t.invalid <args>` in `cwd`;
/// asserts success and returns stdout without its last `\n`.
pub fn git(cwd: &Path, args: &[&str]) -> String {
    let o = plain(cwd)
        .args(["-c", "commit.gpgSign=false", "-c", "push.gpgSign=false", "-c", "user.name=t", "-c", "user.email=t@t.invalid"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?} in {}: {}", cwd.display(), String::from_utf8_lossy(&o.stderr));
    let mut s = String::from_utf8(o.stdout).unwrap();
    if s.ends_with('\n') {
        s.pop();
    }
    s
}

/// `git <args>` in `cwd` with `input` on stdin; asserts success and returns stdout without its last `\n`.
pub fn git_in(cwd: &Path, args: &[&str], input: &[u8]) -> String {
    let mut ch = plain(cwd).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    ch.stdin.take().unwrap().write_all(input).unwrap();
    let o = ch.wait_with_output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    let mut s = String::from_utf8(o.stdout).unwrap();
    if s.ends_with('\n') {
        s.pop();
    }
    s
}

/// The blob id of `bytes`, written into the repository at `cwd`.
pub fn blob(cwd: &Path, bytes: &[u8]) -> String {
    git_in(cwd, &["hash-object", "-w", "--stdin"], bytes)
}

/// A tree of the entries `(mode, name, hex id)` in the given order, written without git's checks.
pub fn tree_literally(cwd: &Path, entries: &[(&str, &[u8], &str)]) -> String {
    let mut b = Vec::new();
    for (mode, name, id) in entries {
        b.extend_from_slice(mode.as_bytes());
        b.push(b' ');
        b.extend_from_slice(name);
        b.push(0);
        b.extend_from_slice(&hex::decode(id).unwrap());
    }
    git_in(cwd, &["hash-object", "-t", "tree", "-w", "--literally", "--stdin"], &b)
}

/// `git commit-tree <tree> [-p <parent>] -m t`.
pub fn commit_tree(cwd: &Path, tree: &str, parent: Option<&str>) -> String {
    let mut a = vec!["commit-tree", tree];
    if let Some(p) = parent {
        a.extend(["-p", p]);
    }
    a.extend(["-m", "t"]);
    git(cwd, &a)
}

/// The sorted entry names of `dir`.
pub fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

/// A canonical temp folder.
fn canonical_dir() -> (TempDir, PathBuf) {
    host();
    let t = TempDir::new();
    let p = t.path().canonicalize().unwrap();
    (t, p)
}

/// One remote and the machines that use it: the set-up that several tests of a file share.
pub struct World {
    pub remote: Remote,
    pub machines: Vec<Machine>,
}

/// The world that `build` makes. PH-22: each call builds a new world (the crate tests copied one template per
/// process, and an `atexit` hook removed it; this harness has no `libc`), so `cell` is not used.
pub fn shared_world(cell: &'static OnceLock<World>, build: impl FnOnce() -> World) -> World {
    let _ = cell;
    build()
}

/// The zygo roots of a test machine under `p`: the workspace state folders and the workspace caches.
fn paths(p: &Path) -> Paths {
    Paths { workspaces: p.join("data/workspaces"), cache: p.join("cache/workspaces") }
}

/// A local bare repository with a `main` branch, used by a `file://` URL.
pub struct Remote {
    pub dir: TempDir,
    pub bare: PathBuf,
    pub url: String,
}

impl Remote {
    pub fn new() -> Remote {
        let (dir, p) = canonical_dir();
        git(&p, &["init", "-q", "--bare", "bare.git"]);
        let bare = p.join("bare.git");
        let url = format!("file://{}", bare.display());
        git(&p, &["clone", "-q", &url, "seed"]);
        let seed = p.join("seed");
        fs::write(seed.join("README"), "x\n").unwrap();
        git(&seed, &["add", "README"]);
        git(&seed, &["commit", "-q", "-m", "seed"]);
        git(&seed, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
        Remote { dir, bare, url }
    }

    /// A second local bare repository with every ref of this one (`git clone --mirror`), used by its own `file://`
    /// URL: the second push URL of a remote (FX-40).
    pub fn mirror(&self) -> Remote {
        let (dir, p) = canonical_dir();
        git(&p, &["clone", "-q", "--mirror", &self.url, "bare.git"]);
        let bare = p.join("bare.git");
        let url = format!("file://{}", bare.display());
        Remote { dir, bare, url }
    }

    /// The commit of `refs/heads/<branch>` on the remote, or `None`.
    pub fn tip(&self, branch: &str) -> Option<String> {
        let o = plain(&self.bare).args(["rev-parse", "--verify", "-q", &format!("refs/heads/{branch}")]).output().unwrap();
        o.status.success().then(|| String::from_utf8(o.stdout).unwrap().trim_end().to_string())
    }
}

/// One clone of a [`Remote`] (`root`), the path of its side-branch worktree (`wt`, not made) and its zygo roots.
pub struct Machine {
    pub dir: TempDir,
    pub root: PathBuf,
    pub wt: PathBuf,
    pub paths: Paths,
    /// The user config file (its `[mail]` table is the `core-config` section of this machine).
    pub config_file: PathBuf,
}

impl Machine {
    pub fn new(remote: &Remote) -> Machine {
        let (dir, p) = canonical_dir();
        git(&p, &["clone", "-q", &remote.url, "user"]);
        let paths = paths(&p);
        let wt = SyncPaths::new(&paths, WS_ID).unwrap().worktree;
        Machine { dir, root: p.join("user"), wt, paths, config_file: p.join("config.toml") }
    }

    /// Makes this machine's config the `[mail]` section of the host of this thread.
    pub fn use_config(&self) {
        *host().config.borrow_mut() = Some(self.config_file.clone());
    }

    /// Writes the config file: `[mail]` with `host = "<host>"` when given, then `[mail.workspace.app]`
    /// `sync = "zygo/mail"`, then `extra` as it is; it is then the section of the host of this thread.
    pub fn config(&self, host: Option<&str>, extra: &str) {
        let mut s = String::from("[mail]\n");
        if let Some(h) = host {
            s.push_str(&format!("host = \"{h}\"\n"));
        }
        s.push_str("[mail.workspace.app]\nsync = \"zygo/mail\"\n");
        s.push_str(extra);
        fs::write(&self.config_file, s).unwrap();
        self.use_config();
    }

    /// The workspace record `app` of [`WS_ID`], phase up, with exactly the members `(pane key, name)`, each with
    /// the zygo session `s<name>` (the fields of `workspace.json` that the core writes and mail reads).
    pub fn workspace(&self, members: &[(&str, &str)]) {
        write_workspace(&self.paths, &self.root, members, true);
    }

    /// [`Machine::workspace`] with the creation token `created` (`Workspace::created` of the core).
    pub fn workspace_created(&self, members: &[(&str, &str)], created: &str) {
        self.workspace(members);
        self.edit_workspace(|v| v["created"] = serde_json::json!(created));
    }

    /// Changes `workspace.json` of [`WS_ID`] with `f` (the core's `Store::update` in the crate tests).
    pub fn edit_workspace(&self, f: impl FnOnce(&mut serde_json::Value)) {
        let p = self.paths.workspaces_dir().join(WS_ID).join("workspace.json");
        let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
        f(&mut v);
        zygo_mail::sync::core::write_atomic(&p, &serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    }

    /// The sync paths of [`WS_ID`].
    pub fn sp(&self) -> SyncPaths {
        SyncPaths::new(&self.paths, WS_ID).unwrap()
    }

    /// The text of the workspace's `errors.log`; empty when it is missing.
    pub fn errors(&self) -> String {
        fs::read_to_string(self.paths.workspaces_dir().join(WS_ID).join("errors.log")).unwrap_or_default()
    }
}

/// Writes `workspace.json` of [`WS_ID`] under `paths`: the state `app`, phase up, the git folders of `main_root`, and
/// exactly the members `(pane key, name)`, each with the zygo session `s<name>` when `sessions` (the fields of
/// `workspace.json` that the core writes and mail reads; the core's `Store::update` in the crate tests).
pub fn write_workspace(paths: &Paths, main_root: &Path, members: &[(&str, &str)], sessions: bool) {
    let dir = paths.workspaces_dir().join(WS_ID);
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let mut m = serde_json::Map::new();
    for (key, name) in members {
        let mut r = serde_json::json!({"agent": "claude-code", "name": name, "direct": false});
        if sessions {
            r["zygo_session"] = serde_json::json!(format!("s{name}"));
        }
        m.insert(key.to_string(), r);
    }
    let ws = serde_json::json!({
        "version": 1,
        "id": WS_ID,
        "name": "app",
        "common_dir": main_root.join(".git"),
        "main_root": main_root,
        "tmux_session": "zygo-app",
        "loadout": "solo",
        "phase": "up",
        "members": m,
    });
    zygo_mail::sync::core::write_atomic(&dir.join("workspace.json"), &serde_json::to_vec_pretty(&ws).unwrap()).unwrap();
}

/// Sets the push URLs of `origin` in `m`'s checkout to `urls`, in that order (`remote.origin.pushurl`, FX-40).
pub fn push_urls(m: &Machine, urls: &[&str]) {
    for u in urls {
        git(&m.root, &["remote", "set-url", "--add", "--push", "origin", u]);
    }
}

/// A new commit on `refs/heads/<branch>` of the bare repository with the tip's tree and the tip as parent.
pub fn advance(remote: &Remote, branch: &str) -> String {
    let tip = remote.tip(branch).unwrap();
    let tree = git(&remote.bare, &["rev-parse", &format!("{tip}^{{tree}}")]);
    let c = commit_tree(&remote.bare, &tree, Some(&tip));
    git(&remote.bare, &["update-ref", &format!("refs/heads/{branch}"), &c]);
    c
}

/// The bytes of `<tip>:<path>` of `refs/heads/<branch>` in the bare repository; `None` when absent.
pub fn tip_file(remote: &Remote, branch: &str, path: &str) -> Option<Vec<u8>> {
    let tip = remote.tip(branch)?;
    let o = plain(&remote.bare).args(["cat-file", "blob", &format!("{tip}:{path}")]).output().unwrap();
    o.status.success().then_some(o.stdout)
}
pub mod scan;
pub mod seams;
