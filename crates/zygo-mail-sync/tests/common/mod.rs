//! MS-10 test harness: one test `HOME` per process, local bare remotes and their clones. No helper waits on
//! wall-clock time.
#![allow(dead_code)]

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_mail_sync::state::SyncPaths;
use zygo_workspace::state::{MemberRecord, Phase, Store};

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

/// The injected clock of a CLI sync that waits for the lock that `zygo ws forget` holds (MS-21 review F1): the
/// second `now()` (the first look after the lock was busy) runs `forget` once; the time stays at `secs`, so the wait
/// ends only when the lock is free.
pub struct ForgetClock(u64, Mutex<Option<Box<dyn FnOnce() + Send>>>, AtomicU64);
impl ForgetClock {
    pub fn new(secs: u64, forget: Box<dyn FnOnce() + Send>) -> ForgetClock {
        ForgetClock(secs, Mutex::new(Some(forget)), AtomicU64::new(0))
    }
}
impl zygo_mail_sync::env::Clock for ForgetClock {
    fn now(&self) -> SystemTime {
        if self.2.fetch_add(1, Ordering::SeqCst) == 1
            && let Some(f) = self.1.lock().unwrap().take()
        {
            f();
        }
        UNIX_EPOCH + Duration::from_secs(self.0)
    }
}

/// A deadline one hour away: a test not about time never times out under machine load.
pub fn far() -> Instant {
    Instant::now() + Duration::from_secs(3600)
}

/// The test `HOME` of this process: its `.gitconfig` turns on `commit.gpgSign` and `push.gpgSign` with a spy gpg
/// program that records each call and fails, and sets `push.default = matching` (a push with no refspec connects). The first call sets `HOME`, `XDG_CONFIG_HOME` and `GIT_SSH_COMMAND` (a
/// spy ssh that records each call and fails; the builder keeps a set `GIT_SSH_COMMAND`) and removes the git author
/// and config variables from the process environment, so the code under test (which starts git with the process
/// environment) reads only this config.
pub fn home() -> &'static Path {
    static HOME: OnceLock<TempDir> = OnceLock::new();
    HOME.get_or_init(|| {
        let t = tempfile::Builder::new().prefix("home").tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let h = t.path().canonicalize().unwrap();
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
        // SAFETY: every test calls `home()` (directly or through `git`, `Remote::new` or `Machine::new`) before it
        // spawns a process, and `OnceLock` blocks the other callers until the variables are set.
        unsafe {
            std::env::set_var("HOME", &h);
            std::env::set_var("XDG_CONFIG_HOME", h.join(".config"));
            std::env::set_var("GIT_SSH_COMMAND", &ssh);
            for k in CLEARED {
                std::env::remove_var(k);
            }
        }
        t
    })
    .path()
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
    home();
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
    home();
    let t = TempDir::new().unwrap();
    let p = t.path().canonicalize().unwrap();
    (t, p)
}

/// One remote and the machines that use it: the set-up that several tests of a file share.
pub struct World {
    pub remote: Remote,
    pub machines: Vec<Machine>,
}

/// The template folders of this process, which [`remove_templates`] deletes when the process exits.
static TEMPLATES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Deletes the template folders of [`TEMPLATES`]; called by `exit` (`atexit`), after every test thread has ended. A
/// template is kept in a `static`, so no destructor removes its folders.
extern "C" fn remove_templates() {
    if let Ok(dirs) = TEMPLATES.try_lock() {
        for d in dirs.iter() {
            let _ = fs::remove_dir_all(d);
        }
    }
}

/// A copy of the world that `build` makes. `build` runs once per process (the template, kept in `cell`); each call
/// gives a new copy with its own folders, so a test gets the same state as from its own `build`, at the cost of a file
/// copy and not of the git calls and syncs that made it.
pub fn shared_world(cell: &'static OnceLock<World>, build: impl FnOnce() -> World) -> World {
    cell.get_or_init(|| {
        static AT_EXIT: std::sync::Once = std::sync::Once::new();
        // SAFETY: `remove_templates` is an `extern "C" fn()` that does not unwind.
        AT_EXIT.call_once(|| assert_eq!(unsafe { libc::atexit(remove_templates) }, 0));
        let w = build();
        let mut t = TEMPLATES.lock().unwrap();
        t.push(w.remote.bare.parent().unwrap().to_path_buf());
        t.extend(w.machines.iter().map(|m| m.root.parent().unwrap().to_path_buf()));
        w
    })
    .copy()
}

impl World {
    /// A copy of this world in new temp folders (one for the remote, one for each machine). The absolute paths of the
    /// old folders, which git and zygo write into config, `gitdir` and state files, are changed to the new ones in
    /// every file outside the git object stores (whose files name no path); an old and a new temp folder path have the
    /// same length, so no file changes its size. Modes and modification times are kept.
    pub fn copy(&self) -> World {
        let (rdir, rp) = canonical_dir();
        let mut map = vec![(self.remote.bare.parent().unwrap().to_path_buf(), rp.clone())];
        let mut dirs = Vec::new();
        for m in &self.machines {
            let (d, p) = canonical_dir();
            map.push((m.root.parent().unwrap().to_path_buf(), p));
            dirs.push(d);
        }
        let bytes: Vec<(Vec<u8>, Vec<u8>)> = map
            .iter()
            .map(|(o, n)| {
                let (o, n) = (o.as_os_str().as_encoded_bytes().to_vec(), n.as_os_str().as_encoded_bytes().to_vec());
                assert_eq!(o.len(), n.len(), "a template folder and its copy differ in path length");
                (o, n)
            })
            .collect();
        for (o, n) in &map {
            copy_tree(o, n, &bytes, false);
        }
        let bare = rp.join("bare.git");
        let remote = Remote { dir: rdir, url: format!("file://{}", bare.display()), bare };
        let machines: Vec<Machine> = dirs
            .into_iter()
            .zip(&map[1..])
            .map(|(dir, (_, p))| {
                let paths = paths(p);
                let wt = SyncPaths::new(&paths, WS_ID).unwrap().worktree;
                Machine { dir, root: p.join("user"), wt, paths }
            })
            .collect();
        // The S§8.2 public-check cache names each remote URL by its SHA-256, which the path rewrite cannot change:
        // each key of the template's remote URL becomes the key of the copy's URL, so a pass on the copy hits the
        // cache as a pass on a world built fresh does.
        let (old, new) = (public_key(&self.remote.url), public_key(&remote.url));
        for m in &machines {
            let sp = m.sp();
            let Ok(meta) = fs::metadata(&sp.state) else { continue };
            let mut st = zygo_mail_sync::state::load(&sp).unwrap();
            let Some(c) = st.public.as_mut() else { continue };
            for k in c.url_sha256.iter_mut().filter(|k| **k == old) {
                k.clone_from(&new);
            }
            c.url_sha256.sort();
            zygo_mail_sync::state::save(&sp, &st).unwrap();
            fs::File::options().write(true).open(&sp.state).unwrap().set_modified(meta.modified().unwrap()).unwrap();
            fs::set_permissions(&sp.state, meta.permissions()).unwrap();
        }
        World { remote, machines }
    }
}

/// The key of `url` in the S§8.2 public-check cache (`public::check`): the SHA-256 hex of the URL without user info.
fn public_key(url: &str) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(zygo_config::display::scrub_userinfo(url).as_bytes()))
}

/// `bytes` with each `old` changed to its `new` (each pair of one length).
fn rewrite(mut bytes: Vec<u8>, map: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    for (old, new) in map {
        let mut i = 0;
        while i + old.len() <= bytes.len() {
            if bytes[i..].starts_with(old) {
                bytes[i..i + old.len()].copy_from_slice(new);
                i += old.len();
            } else {
                i += 1;
            }
        }
    }
    bytes
}

/// Copies the folder `from` into the existing folder `to`: folders, regular files (rewritten by `map` unless they are
/// in a git object store, `in_objects`) and symbolic links (their targets rewritten); modes and modification times
/// kept. Any other kind of file fails the test. A git object store must not name another repository
/// (`objects/info/alternates`), as its files are not rewritten.
fn copy_tree(from: &Path, to: &Path, map: &[(Vec<u8>, Vec<u8>)], in_objects: bool) {
    use std::os::unix::ffi::OsStrExt;
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let meta = fs::symlink_metadata(&src).unwrap();
        let ft = meta.file_type();
        if ft.is_dir() {
            fs::create_dir(&dst).unwrap();
            copy_tree(&src, &dst, map, in_objects || e.file_name() == "objects");
            fs::File::open(&dst).unwrap().set_modified(meta.modified().unwrap()).unwrap();
            fs::set_permissions(&dst, meta.permissions()).unwrap();
        } else if ft.is_symlink() {
            let target = rewrite(fs::read_link(&src).unwrap().as_os_str().as_bytes().to_vec(), map);
            std::os::unix::fs::symlink(std::ffi::OsStr::from_bytes(&target), &dst).unwrap();
        } else if ft.is_file() {
            assert!(!(in_objects && e.file_name() == "alternates"), "{}: the copy cannot rewrite it", src.display());
            let bytes = fs::read(&src).unwrap();
            let f = fs::File::create(&dst).unwrap();
            (&f).write_all(&if in_objects { bytes } else { rewrite(bytes, map) }).unwrap();
            f.set_modified(meta.modified().unwrap()).unwrap();
            drop(f);
            fs::set_permissions(&dst, meta.permissions()).unwrap();
        } else {
            panic!("{}: a world copy holds only folders, files and links", src.display());
        }
    }
}

/// The zygo paths of a test machine, under `p`.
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

/// One clone of a [`Remote`] (`root`), the path of its side-branch worktree (`wt`, not made) and its zygo paths.
pub struct Machine {
    pub dir: TempDir,
    pub root: PathBuf,
    pub wt: PathBuf,
    pub paths: Paths,
}

impl Machine {
    pub fn new(remote: &Remote) -> Machine {
        let (dir, p) = canonical_dir();
        git(&p, &["clone", "-q", &remote.url, "user"]);
        let paths = paths(&p);
        let wt = SyncPaths::new(&paths, WS_ID).unwrap().worktree;
        Machine { dir, root: p.join("user"), wt, paths }
    }

    /// Writes `paths.config_file`: `[mail]` with `host = "<host>"` when given, then `[mail.workspace.app]`
    /// `sync = "zygo/mail"`, then `extra` as it is.
    pub fn config(&self, host: Option<&str>, extra: &str) {
        let mut s = String::from("[mail]\n");
        if let Some(h) = host {
            s.push_str(&format!("host = \"{h}\"\n"));
        }
        s.push_str("[mail.workspace.app]\nsync = \"zygo/mail\"\n");
        s.push_str(extra);
        fs::write(&self.paths.config_file, s).unwrap();
    }

    /// The workspace record `app` of [`WS_ID`], phase up, with exactly the members `(pane key, name)`, each with
    /// the zygo session `s<name>`.
    pub fn workspace(&self, members: &[(&str, &str)]) {
        let root = self.root.clone();
        Store::open(&self.paths, WS_ID)
            .update(Duration::from_secs(10), &mut |ws| {
                ws.name = "app".into();
                ws.common_dir = root.join(".git");
                ws.main_root = root.clone();
                ws.tmux_session = "zygo-app".into();
                ws.loadout = "solo".into();
                ws.phase = Phase::Up;
                ws.members.clear();
                for (key, name) in members {
                    let mut m = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
                    m.name = Some(name.to_string());
                    m.zygo_session = Some(format!("s{name}"));
                    ws.members.insert(key.to_string(), m);
                }
                Ok(())
            })
            .unwrap();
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

/// A live session `<sessions_dir>/<id>`: `token` and a held lock on `pid`, which lasts as long as the returned file.
pub fn live(paths: &Paths, id: &str) -> fs::File {
    let dir = paths.sessions_dir.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("token"), "t").unwrap();
    let f = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join("pid")).unwrap();
    fs4::FileExt::try_lock(&f).unwrap();
    f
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
