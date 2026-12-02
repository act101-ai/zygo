//! Node W7: `zygo up` for one workspace: plan, build, repair, attach (W§8.1 steps 2-13, W§12).
//!
//! Every test and helper is `cfg(unix)`: the stand-in programs are shell scripts (D26). Every test takes `serial()`, so
//! no test writes a script while another test forks (ETXTBSY). The tmux tests use a private server
//! (`PrivateServer`), so no call reaches the default tmux server.
#![cfg(unix)]

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Read;
use std::os::fd::FromRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_config::{Config, Loadout, LoadoutPane, LoadoutWindow};
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_workspace::down::{self, DownOpts, DownTarget, ProcIdentity};
use zygo_workspace::identity::workspace_id;
use zygo_workspace::loadout::PlanSource;
use zygo_workspace::mail::{mail_dir, store as mail_store, Message};
use zygo_workspace::mux::testing::{require_tmux, PrivateServer};
use zygo_workspace::mux::tmux::Tmux;
use zygo_workspace::mux::{Multiplexer, UnsafePath};
use zygo_workspace::repair;
use zygo_workspace::state::{BuildPlan, MemberRecord, MemberState, Pane, PaneKind, Pending, Phase, Store, Subagent, Window, Workspace};
use zygo_workspace::up::{self, preflight, Exit, UpOpts};

const S5: Duration = Duration::from_secs(5);
const OTHER_ID: &str = "fedcba9876543210";
const AU54: &str = "zygo: the zygo path or tmux socket path holds a quote, a backslash, a $ or a control character; workspaces cannot use it";

// ---- helpers (step 1) ----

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

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn canon(p: &Path) -> PathBuf {
    p.canonicalize().unwrap()
}

/// `<parent>/<name>`: a repository on `main` with one commit; returns the canonical path.
fn repo(parent: &Path, name: &str) -> PathBuf {
    fs::create_dir_all(parent).unwrap();
    git(parent, &["init", "-q", "-b", "main", name]);
    git(&parent.join(name), &["commit", "-q", "--allow-empty", "-m", "a"]);
    canon(&parent.join(name))
}

/// An executable `#!/bin/sh` program `<dir>/<name>`.
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let f = dir.join(name);
    fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
    f
}

/// A tmux stand-in that prints `line` for every call.
fn version_tmux(dir: &Path, name: &str, line: &str) -> PathBuf {
    script(dir, name, &format!("printf '%s\\n' '{line}'"))
}

/// A tmux stand-in that logs each call to `<dir>/tmux.log`, answers `-V` with 3.4 and every other call with "no server".
fn gone_tmux(dir: &Path) -> PathBuf {
    let log = dir.join("tmux.log");
    let body = format!(
        "printf '%s\\036' \"$*\" >> '{}'\nfor a in \"$@\"; do if [ \"$a\" = -V ]; then echo 'tmux 3.4'; exit 0; fi; done\n\
         echo 'no server running on /tmp/zygo-none/s' >&2\nexit 1",
        log.display()
    );
    script(dir, "gtmux", &body)
}

fn tmux_log(dir: &Path) -> Vec<String> {
    let s = fs::read_to_string(dir.join("tmux.log")).unwrap_or_default();
    s.split('\u{1e}').filter(|l| !l.is_empty()).map(str::to_string).collect()
}

/// The zygo stand-in of D25: `ws run` copies the state to `<dir>/runs/<key>.json`, waits `delay`, changes to the pane's
/// cwd read from that copy and runs `sleep 600`; every other call exits 0.
fn stand_in(dir: &Path, state: &Path, delay: &str) -> PathBuf {
    let runs = dir.join("runs");
    let body = format!(
        "if [ \"$1\" = ws ] && [ \"$2\" = run ]; then\n\
         mkdir -p '{runs}'\ncp '{state}' '{runs}'/\"$6\".json\nsleep {delay}\n\
         d=$(awk -v k=\"\\\"$6\\\"\" '/\"key\": / {{ f = index($0, k) > 0 }} f && /\"cwd\": / {{ sub(/.*\"cwd\": \"/, \"\"); sub(/\",?$/, \"\"); print; exit }}' '{runs}'/\"$6\".json)\n\
         cd \"$d\"\nexec sleep 600\nfi\nexit 0",
        runs = runs.display(),
        state = state.display()
    );
    script(dir, "zygo", &body)
}

fn opts(t: &Path, cwd: &Path, tmux: &Path, zygo: &Path) -> UpOpts {
    let mut vars = BTreeMap::new();
    vars.insert(OsString::from("PATH"), std::env::var_os("PATH").unwrap_or_default());
    vars.insert(OsString::from("HOME"), t.join("home").into_os_string());
    UpOpts {
        name: None,
        loadout: None,
        reset: false,
        no_attach: true,
        cwd: cwd.to_path_buf(),
        zygo: zygo.to_path_buf(),
        tmux: tmux.to_path_buf(),
        tmux_env: None,
        zygo_session: None,
        vars,
        paths: paths(t),
        config: Config::default(),
        default_loadout_set: false,
        git: None,
        runtime_dir: None,
        systemd_run: None,
        proc_dir: None,
    }
}

fn text(b: Vec<u8>) -> String {
    String::from_utf8(b).unwrap()
}

fn run(o: &UpOpts) -> (i32, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = up::testing::run_with(o, &mut out, &mut err);
    (code, text(out), text(err))
}

fn attach_run(o: &UpOpts, tmux_env: Option<&str>, name: Option<&str>) -> (i32, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let env = tmux_env.map(OsString::from);
    let code = up::testing::attach_with(&o.paths, &o.tmux, env.as_deref(), name, &o.cwd, &mut out, &mut err);
    (code, text(out), text(err))
}

fn repair_run(store: &Store, mux: &dyn Multiplexer, zygo: &Path) -> (anyhow::Result<()>, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let r = repair::repair(store, mux, zygo, &mut out, &mut err);
    (r, text(out), text(err))
}

fn state_of(o: &UpOpts, repo: &Path) -> Store {
    Store::open(&o.paths, &workspace_id(&canon(&repo.join(".git"))))
}

fn state_file(store: &Store) -> PathBuf {
    store.dir().join("workspace.json")
}

fn raw(store: &Store) -> Vec<u8> {
    fs::read(state_file(store)).unwrap()
}

fn put_raw(store: &Store, v: &Value) {
    fs::create_dir_all(store.dir()).unwrap();
    fs::write(state_file(store), serde_json::to_vec_pretty(v).unwrap()).unwrap();
}

/// A version 1 state document for `store`'s workspace; a test changes one field.
fn doc(store: &Store, repo: &Path) -> Value {
    let id = store.dir().file_name().unwrap().to_str().unwrap().to_string();
    json!({"version": 1, "id": id, "name": "app", "common_dir": canon(&repo.join(".git")), "main_root": repo,
        "tmux_session": "zygo-app", "loadout": "solo", "phase": "down", "phase_since": 1700000000u64})
}

fn member(kind: Agent, state: MemberState, session: Option<&str>) -> MemberRecord {
    let mut m = MemberRecord::new(kind);
    m.state = state;
    m.agent_session = session.map(String::from);
    m
}

fn win(index: u32, name: Option<&str>, layout: &str, width: u32, height: u32) -> Window {
    Window { index, name: name.map(String::from), layout: layout.into(), width, height, ..Window::default() }
}

fn pane(key: &str, window: u32, index: u32, kind: PaneKind, cwd: &Path) -> Pane {
    Pane { key: key.into(), window, index, cwd: cwd.to_path_buf(), kind, ..Pane::default() }
}

/// A saved state of the workspace of `repo`: name `app`, phase `down`, loadout `solo`, and the three lists.
fn saved(store: &Store, repo: &Path, windows: Vec<Window>, panes: Vec<Pane>, members: Vec<(&str, MemberRecord)>) {
    let common = canon(&repo.join(".git"));
    store
        .update(S5, &mut |ws| {
            ws.name = "app".into();
            ws.tmux_session = "zygo-app".into();
            ws.common_dir = common.clone();
            ws.main_root = repo.to_path_buf();
            ws.loadout = "solo".into();
            ws.phase = Phase::Down;
            ws.windows = windows.clone();
            ws.panes = panes.clone();
            ws.members = members.iter().map(|(k, m)| (k.to_string(), m.clone())).collect();
            Ok(())
        })
        .unwrap();
}

fn set(store: &Store, f: impl Fn(&mut Workspace)) {
    store
        .update(S5, &mut |ws| {
            f(ws);
            Ok(())
        })
        .unwrap();
}

fn read(store: &Store) -> Workspace {
    store.read().unwrap().unwrap()
}

/// Delivers `n` messages to `mail/<key>/new` of workspace `id` (M§5 send).
fn mail_to(p: &Paths, id: &str, key: &str, n: usize) {
    for i in 0..n {
        let m = Message::new("cli", "x", &format!("s{i}"), "b", SystemTime::now()).unwrap();
        mail_store::deliver(&mail_dir(p, id), key, "x", &m, 500).unwrap();
    }
}

/// The AU18 probe of `down`: one namespace for this process and the server; the server's comm is tmux.
fn same_ns(p: &str) -> Option<ProcIdentity> {
    let comm = if p == "self" { "up-test" } else { "tmux: server" };
    Some(ProcIdentity { mnt_ns: "mnt:[1]".into(), pid_ns: "pid:[1]".into(), comm: Some(comm.into()) })
}

fn lp(kind: &str) -> LoadoutPane {
    LoadoutPane { kind: kind.into(), ..LoadoutPane::default() }
}

fn lw(name: Option<&str>, layout: Option<&str>, pane: Vec<LoadoutPane>) -> LoadoutWindow {
    LoadoutWindow { name: name.map(String::from), layout: layout.map(String::from), pane }
}

fn with_loadout(name: &str, window: Vec<LoadoutWindow>) -> Config {
    let mut c = Config::default();
    c.loadout.insert(name.into(), Loadout { slice: None, window });
    c
}

/// `pair`: window `agents` (main-vertical; claude-code and a shell on `branch:feature-x`) and window `logs` (a shell).
fn pair() -> Config {
    let shell = LoadoutPane { cwd: Some("branch:feature-x".into()), ..lp("shell") };
    with_loadout("pair", vec![lw(Some("agents"), Some("main-vertical"), vec![lp("claude-code"), shell]), lw(Some("logs"), None, vec![lp("shell")])])
}

/// A `split` hook that refuses call `n` (1-based) with the tmux "no space" text.
fn fail_split(dir: &Path, n: usize) {
    let calls = AtomicUsize::new(0);
    up::testing::hook(
        dir,
        "split",
        Some(Box::new(move || if calls.fetch_add(1, Ordering::SeqCst) + 1 == n { Err("no space for new pane".into()) } else { Ok(()) })),
    );
}

// ---- live harness ----

static LIVE: Mutex<()> = Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

struct Live {
    t: TempDir,
    srv: PrivateServer,
    repo: PathBuf,
    wt: PathBuf,
    id: String,
    runs: PathBuf,
    o: UpOpts,
}

impl Live {
    fn store(&self) -> Store {
        Store::open(&self.o.paths, &self.id)
    }
}

/// Repository `app` with worktree `../wt-x` on the new branch `feature-x`, a private server and the stand-in zygo.
fn live(delay: &str) -> Live {
    let t = TempDir::new().unwrap();
    let srv = PrivateServer::start();
    let repo = repo(t.path(), "app");
    git(&repo, &["worktree", "add", "-q", "-b", "feature-x", "../wt-x"]);
    let wt = canon(&t.path().join("wt-x"));
    let id = workspace_id(&canon(&repo.join(".git")));
    let p = paths(t.path());
    let state = p.workspaces_dir().join(&id).join("workspace.json");
    let zygo = stand_in(t.path(), &state, delay);
    let o = opts(t.path(), &repo, srv.wrapper(), &zygo);
    let runs = t.path().join("runs");
    Live { t, srv, repo, wt, id, runs, o }
}

fn globals(srv: &PrivateServer) -> Vec<String> {
    [&["show-options", "-g"][..], &["show-options", "-gw"], &["show-hooks", "-g"], &["show-hooks", "-gw"]]
        .iter()
        .map(|a| srv.run(a).unwrap())
        .collect()
}

/// `@zygo-pane` → (window index, pane id) for each pane of `zygo-app`.
fn by_key(srv: &PrivateServer) -> BTreeMap<String, (u32, String)> {
    let out = srv.run(&["list-panes", "-s", "-t", "=zygo-app:", "-F", "#{@zygo-pane} #{window_index} #{pane_id}"]).unwrap();
    out.lines()
        .filter_map(|l| {
            let mut f = l.split(' ');
            let (k, w, p) = (f.next()?, f.next()?, f.next()?);
            (!k.is_empty()).then(|| (k.to_string(), (w.parse().unwrap(), p.to_string())))
        })
        .collect()
}

/// `@zygo-pane` → `#{pane_start_command}` for each pane of `zygo-app`.
fn start_commands(srv: &PrivateServer) -> BTreeMap<String, String> {
    let out = srv.run(&["list-panes", "-s", "-t", "=zygo-app:", "-F", "#{@zygo-pane} #{pane_start_command}"]).unwrap();
    out.lines().filter(|l| l.len() > 10).map(|l| (l[..9].to_string(), l[10..].to_string())).collect()
}

fn wait_for(limit: Duration, f: impl Fn() -> bool) -> bool {
    let t0 = Instant::now();
    loop {
        if f() {
            return true;
        }
        if t0.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A tmux client of `cols`×`rows` attached to `session`, on a pseudo-terminal (D25, M5).
fn pty_client(srv: &PrivateServer, session: &str, cols: u16, rows: u16) -> Child {
    let (mut master, mut slave) = (0, 0);
    let mut ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: both out pointers are valid; name and termios are null, the size is a valid struct. The `*mut` pointers
    // fit Apple's signature and coerce to the `*const` of Linux, so one call compiles on both.
    let rc = unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &raw mut ws) };
    assert_eq!(rc, 0, "openpty");
    // SAFETY: openpty gave two open descriptors that nothing else owns.
    let (master, slave) = unsafe { (fs::File::from_raw_fd(master), fs::File::from_raw_fd(slave)) };
    let mut c = Command::new(srv.program());
    c.arg("-S").arg(srv.socket()).args(["-f", "/dev/null", "attach-session", "-t", &format!("={session}:")]);
    c.env_remove("TMUX").env("TERM", "xterm-256color");
    c.stdin(Stdio::from(slave.try_clone().unwrap())).stdout(Stdio::from(slave.try_clone().unwrap())).stderr(Stdio::from(slave));
    // SAFETY: setsid and ioctl are async-signal-safe; fd 0 is the slave after the redirections.
    unsafe {
        c.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = c.spawn().unwrap();
    let mut m = master;
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while matches!(m.read(&mut buf), Ok(n) if n > 0) {}
    });
    child
}

// ---- tests without a tmux server (steps 2-6) ----

#[test] // W§18 #65, W§8.1 step 2
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn preflight_tmux_version() {
    let _g = serial();
    let t = TempDir::new().unwrap();
    let r = repo(t.path(), "app");
    let old = version_tmux(t.path(), "tmux31", "tmux 3.1");
    let o = opts(t.path(), &r, &old, &stand_in(t.path(), &t.path().join("s"), "0"));
    let msg = "zygo: tmux 3.1 is too old; workspaces need tmux 3.2 or later";
    assert_eq!(run(&o), (2, String::new(), format!("{msg}\n")));
    assert_eq!(preflight(&o.paths, &old, None, &r), Err(Exit { code: 2, message: msg.into() }));
    assert_eq!(
        preflight(&o.paths, &t.path().join("none"), None, &r),
        Err(Exit { code: 2, message: "zygo: workspaces need tmux; install tmux 3.2 or later".into() })
    );
    let odd = version_tmux(t.path(), "tmuxm", "tmux master");
    assert!(
        matches!(preflight(&o.paths, &odd, None, &r), Err(Exit { code: 2, message }) if message.starts_with("zygo: cannot read the tmux version: "))
    );
    assert!(!o.paths.workspaces_dir().exists());
}

/// zygo's workspaces cache folder of [`paths`]`(t)` (`Paths::workspace_cache_dir`), where the mail-sync worktree lives.
fn cache(t: &Path) -> PathBuf {
    paths(t).workspace_cache_dir()
}

/// The first `git` file on the `PATH` of the test process (read only: no test changes that `PATH`).
fn real_git() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).map(|d| d.join("git")).find(|g| g.is_file()).expect("git on PATH")
}

/// `<dir>/<sub>/git` (by `script`): a call whose arguments hold `worktree list` prints `line` (no `'`) to stderr and
/// exits 1; every other call is `exec '<real_git()>' "$@"`. Returns the program, for the `git` seam of
/// `up::find_checkout_with` and `up::preflight_with`.
fn failing_list_git(dir: &Path, sub: &str, line: &str) -> PathBuf {
    list_git(dir, sub, &format!("echo '{line}' >&2; exit 1"))
}

/// `<dir>/<sub>/git` (by `script`): a call whose arguments hold `worktree list` runs the shell code `list`; every other
/// call is `exec '<real_git()>' "$@"`. Returns the program.
fn list_git(dir: &Path, sub: &str, list: &str) -> PathBuf {
    let bin = dir.join(sub);
    fs::create_dir_all(&bin).unwrap();
    let body = format!("case \" $* \" in *\" worktree list \"*) {list};; esac\nexec '{}' \"$@\"", real_git().display());
    script(&bin, "git", &body)
}

#[test] // FX-25 review R2 F7, W§8.1 step 3: a failed list shows only git's first non-empty stderr line, cut to 200
        // characters and `…`; here from 64 KiB of stderr in many lines, at both list sites
fn failed_list_shows_the_first_stderr_line_cut_to_200_characters() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let r = repo(t, "app");
    repo(t, "w");
    git(t, &["clone", "-q", "--bare", "w", "repo.git"]);
    // An empty line, then one line of 250 two-byte characters, then lines of `y` past 64 KiB in all.
    let first = "\u{e4}".repeat(250);
    let mut text = format!("\n  \n  {first}  \n");
    while text.len() <= 64 * 1024 {
        text.push_str(&format!("{}\n", "y".repeat(99)));
    }
    let err = t.join("stderr.txt");
    fs::write(&err, &text).unwrap();
    let stub = list_git(t, "long", &format!("cat '{}' >&2; exit 1", err.display()));
    let want = Some(Exit { code: 1, message: format!("git worktree list failed: {}\u{2026}", "\u{e4}".repeat(200)) });
    let far = Duration::from_secs(3600);
    assert_eq!(up::find_checkout_with(&r, far, stub.as_os_str(), &cache(t)).err(), want);
    assert_eq!(up::find_checkout_with(&t.join("repo.git"), far, stub.as_os_str(), &cache(t)).err(), want);
    // A line of 200 characters or less is kept whole, with no `…`.
    let short = "\u{e4}".repeat(200);
    let stub = failing_list_git(t, "short", &format!("{short}\nsecond line"));
    assert_eq!(
        up::find_checkout_with(&r, far, stub.as_os_str(), &cache(t)).err(),
        Some(Exit { code: 1, message: format!("git worktree list failed: {short}") })
    );
}

#[test] // FX-25 review F6, W§8.1 step 3: only git's "not a git repository" is "not a repository"; another phrase of
        // `zygo_config::repo_file::GIT_ABSENT` from `worktree list` is a failed list with its text, exit 1
fn other_absent_phrase_of_worktree_list_exits_1_with_the_text() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    repo(t, "w");
    git(t, &["clone", "-q", "--bare", "w", "repo.git"]);
    let stub = failing_list_git(t, "invalid", "fatal: invalid object name x");
    // The probe list in a bare repository's own folder, where `rev-parse` finds no work tree.
    assert_eq!(
        up::find_checkout_with(&t.join("repo.git"), Duration::from_secs(3600), stub.as_os_str(), &cache(t)).err(),
        Some(Exit { code: 1, message: "git worktree list failed: fatal: invalid object name x".into() })
    );
}

#[test] // FX-25 review R2 F6, W§8.1 step 3: after `rev-parse` found the checkout, git's "not a git repository" from its
        // list is a failed list that keeps git's text
fn not_a_repository_from_the_found_checkout_list_keeps_the_text() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let r = repo(t, "app");
    // git's own answer for a folder in no repository (the one `GIT_ABSENT` phrase of `ListError::NotARepository`).
    let line = "fatal: not a git repository (or any of the parent directories): .git";
    let stub = failing_list_git(t, "nar", line);
    assert_eq!(
        up::find_checkout_with(&r, Duration::from_secs(3600), stub.as_os_str(), &cache(t)).err(),
        Some(Exit { code: 1, message: format!("git worktree list failed: {line}") })
    );
}

#[test] // FX-25 f6, W§8.1 step 3, AU25: a failed or timed-out list keeps its reason, exit 1, no write
fn worktree_list_failure_exits_1_with_the_reason() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let r = repo(t, "app");
    let far = Duration::from_secs(3600);
    // Timed out: with no time left, no git starts.
    assert_eq!(up::find_checkout(&r, Duration::ZERO, &cache(t)).err(), Some(Exit { code: 1, message: "git worktree list timed out".into() }));
    // Failed: the list of the checkout found from a work tree, and the probe list in a bare repository's own folder.
    let stub = failing_list_git(t, "bin", "fatal: stub");
    let failed = Some(Exit { code: 1, message: "git worktree list failed: fatal: stub".into() });
    assert_eq!(up::find_checkout_with(&r, far, stub.as_os_str(), &cache(t)).err(), failed);
    git(t, &["clone", "-q", "--bare", "app", "repo.git"]);
    assert_eq!(up::find_checkout_with(&t.join("repo.git"), far, stub.as_os_str(), &cache(t)).err(), failed);
    // `zygo up` (and attach, down) prints the reason with its `zygo: ` prefix, and writes nothing.
    let o = opts(t, &r, &version_tmux(t, "tmux34", "tmux 3.4"), &t.join("zygo"));
    assert_eq!(
        up::preflight_with(&o.paths, &o.tmux, None, &r, stub.as_os_str()).err(),
        Some(Exit { code: 1, message: "zygo: git worktree list failed: fatal: stub".into() })
    );
    assert!(!o.paths.workspaces_dir().exists());
    // No git: the program cannot start.
    let missing = t.join("empty").join("git");
    assert_eq!(up::find_checkout_with(&r, far, missing.as_os_str(), &cache(t)).err(), Some(Exit { code: 1, message: "git not found".into() }));
}

/// The folder that [`find_checkout_child`] looks up; set on the child process only.
const CHILD_DIR: &str = "ZYGO_TEST_FIND_CHECKOUT_DIR";

/// `up::find_checkout(<dir>, 1 h)`, run by [`find_checkout_child`] in a child process of this test binary with `env`
/// added to that child only, so every git call of the lookup (`rev-parse` and `worktree list`) gets `env` and no test
/// changes the environment of its own process. `None` when the lookup succeeds.
fn find_checkout_in_child(dir: &Path, env: &[(&str, &OsStr)]) -> Option<Exit> {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["--exact", "find_checkout_child", "--ignored", "--nocapture", "--test-threads=1"]).env(CHILD_DIR, dir);
    for (k, v) in env {
        c.env(k, v);
    }
    let o = c.stdin(Stdio::null()).output().unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(o.status.success(), "{out}{}", String::from_utf8_lossy(&o.stderr));
    // The harness prints `test find_checkout_child ... ` before the line of the child on the same line.
    let line = out.lines().find_map(|l| l.split_once("FIND_CHECKOUT ").map(|(_, r)| r)).unwrap_or_else(|| panic!("no result: {out}"));
    match line.split_once('\t') {
        Some((code, message)) => Some(Exit { code: code.parse().unwrap(), message: message.into() }),
        None => {
            assert_eq!(line, "ok");
            None
        }
    }
}

#[test]
#[ignore = "the child run of find_checkout_in_child; does nothing without its folder"]
fn find_checkout_child() {
    let _g = serial();
    let Some(dir) = std::env::var_os(CHILD_DIR) else { return };
    match up::find_checkout(Path::new(&dir), Duration::from_secs(3600), &Path::new(&dir).join("no-cache")) {
        Ok(_) => println!("FIND_CHECKOUT ok"),
        Err(e) => println!("FIND_CHECKOUT {}\t{}", e.code, e.message),
    }
}

#[test] // AU25, AU77 unchanged: not a repository and a bare repository with no worktree exit 2
fn not_a_repository_and_a_bare_repository_exit_2() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    // FX-25 review F5d: on the git children only, so a TMPDIR inside a repository cannot change the result.
    let ceiling = [("GIT_CEILING_DIRECTORIES", t.parent().unwrap().as_os_str())];
    let plain = t.join("plain");
    fs::create_dir_all(&plain).unwrap();
    assert_eq!(find_checkout_in_child(&plain, &ceiling), Some(Exit { code: 2, message: "zygo up needs a git repository".into() }));
    repo(t, "w");
    git(t, &["clone", "-q", "--bare", "w", "repo.git"]);
    assert_eq!(
        find_checkout_in_child(&t.join("repo.git"), &ceiling),
        Some(Exit { code: 2, message: "zygo up needs a worktree; this repository is bare".into() })
    );
}

#[test] // FX-25 review F5a, W§8.1 step 3: no git at all (neither `rev-parse` nor the probe list can start) is exit 1
fn no_git_at_all_exits_1_git_not_found() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let r = repo(t, "app");
    let empty = t.join("empty");
    fs::create_dir_all(&empty).unwrap();
    assert_eq!(find_checkout_in_child(&r, &[]), None);
    assert_eq!(find_checkout_in_child(&r, &[("PATH", empty.as_os_str())]), Some(Exit { code: 1, message: "git not found".into() }));
}

/// `<dir>/slow/git` (by `script`): a call whose arguments hold `worktree list` adds its arguments as one line to
/// `<dir>/slow/list.log`, then opens the FIFO `<dir>/slow/fifo`, which no one writes, so it never ends by itself; every
/// other call is `exec '<real_git()>' "$@"`. Returns the program and the log.
fn blocking_list_git(dir: &Path) -> (PathBuf, PathBuf) {
    let bin = dir.join("slow");
    fs::create_dir_all(&bin).unwrap();
    let (fifo, log) = (bin.join("fifo"), bin.join("list.log"));
    let made = Command::new("mkfifo").arg(&fifo).status().unwrap();
    assert!(made.success());
    let body = format!(
        "case \" $* \" in *\" worktree list \"*) printf '%s\\n' \"$*\" >> '{}'; exec cat '{}';; esac\nexec '{}' \"$@\"",
        log.display(),
        fifo.display(),
        real_git().display()
    );
    (script(&bin, "git", &body), log)
}

#[test] // FX-25 review F5b, W§8.1 step 3: the list of the checkout found from the cwd times out: exit 1 with the reason
fn worktree_list_of_the_found_checkout_timed_out_exits_1() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let r = repo(t, "app");
    let sub = r.join("sub");
    fs::create_dir_all(&sub).unwrap();
    let (stub, log) = blocking_list_git(t);
    // FX-25 review R2 F8: `rev-parse` (the real git) has one hour, so its time never decides the result; the list of
    // `r` has its own 2 s bound (`up::Bounds::list`), which starts when that list starts, and the stub waits past it.
    let bounds = up::Bounds { all: Duration::from_secs(3600), main: None, list: Some(Duration::from_secs(2)) };
    assert_eq!(
        up::find_checkout_by(&sub, bounds, stub.as_os_str(), &cache(t)).err(),
        Some(Exit { code: 1, message: "git worktree list timed out".into() })
    );
    // One list ran, in the found checkout `r` (the second site), not the probe in the cwd `sub`.
    let calls = fs::read_to_string(&log).unwrap();
    assert_eq!(calls.lines().collect::<Vec<_>>(), [format!("-c core.fsmonitor=false -C {} worktree list --porcelain", r.display())]);
}

#[test] // FX-25 f6, W§8.1 step 3: from the bare folder, a main worktree with no checkout is exit 1
fn bare_folder_with_its_main_worktree_gone_exits_1() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let far = Duration::from_secs(3600);
    repo(t, "w");
    git(t, &["clone", "-q", "--bare", "w", "repo.git"]);
    git(&t.join("repo.git"), &["worktree", "add", "-q", "--detach", "../one", "main"]);
    fs::remove_dir_all(t.join("one")).unwrap();
    assert_eq!(
        up::find_checkout(&t.join("repo.git"), far, &cache(t)).err(),
        Some(Exit { code: 1, message: format!("no checkout at the main worktree {}", t.join("one").display()) })
    );
}

#[test] // FX-25 review R2 F5, W§8.1 step 3: from the bare folder, a `rev-parse` of the main worktree that the deadline
        // stops is the timeout, not "no checkout"
fn bare_folder_main_worktree_read_timed_out_exits_1_timed_out() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let far = Duration::from_secs(3600);
    repo(t, "w");
    git(t, &["clone", "-q", "--bare", "w", "repo.git"]);
    git(&t.join("repo.git"), &["worktree", "add", "-q", "--detach", "../one", "main"]);
    // The probe list gets one hour; the read of the main worktree `one` gets no time, so no git starts for it.
    let bounds = up::Bounds { all: far, main: Some(Duration::ZERO), list: None };
    assert_eq!(
        up::find_checkout_by(&t.join("repo.git"), bounds, OsStr::new("git"), &cache(t)).err(),
        Some(Exit { code: 1, message: "git worktree list timed out".into() })
    );
    // With time, the same lookup finds `one`.
    let found = up::find_checkout_by(&t.join("repo.git"), up::Bounds::all(far), OsStr::new("git"), &cache(t));
    assert_eq!(found.map(|(co, _, main)| (co.top, main)).ok(), Some((t.join("one"), t.join("one"))));
}

#[test] // W§18 #3, #11, #29, AU2, AU20, AU25, AU77, D1, D4, D5
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn preflight_finds_the_workspace() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let p = paths(t);
    let ok = version_tmux(t, "tmux34", "tmux 3.4");
    let plain = t.join("plain");
    fs::create_dir_all(&plain).unwrap();
    let app = repo(&t.join("x"), "app");
    Store::open(&p, OTHER_ID)
        .update(S5, &mut |ws| {
            ws.name = "app".into();
            ws.tmux_session = "zygo-app".into();
            ws.common_dir = "/srv/app/.git".into();
            ws.main_root = "/srv/app".into();
            ws.loadout = "solo".into();
            Ok(())
        })
        .unwrap();
    assert_eq!(preflight(&p, &ok, None, &plain), Err(Exit { code: 2, message: "zygo up needs a git repository".into() })); // #29
    repo(t, "w");
    git(t, &["clone", "-q", "--bare", "w", "repo.git"]);
    assert_eq!(
        preflight(&p, &ok, None, &t.join("repo.git")),
        Err(Exit { code: 2, message: "zygo up needs a worktree; this repository is bare".into() })
    ); // #3, AU77
    git(&t.join("repo.git"), &["worktree", "add", "-q", "../main", "main"]);
    let (main, bare) = (canon(&t.join("main")), canon(&t.join("repo.git")));
    for cwd in [&main, &bare] {
        let tg = preflight(&p, &ok, None, cwd).unwrap();
        assert_eq!(
            (tg.id.clone(), tg.name.clone(), tg.main_root.clone(), tg.common_dir.clone()),
            (workspace_id(&bare), "main".into(), main.clone(), bare.clone()),
            "{cwd:?}"
        );
        assert_eq!(tg.state, Ok(None));
    }
    assert_eq!(preflight(&p, &ok, None, &app).unwrap().name, "app-2"); // AU2
    assert_eq!(preflight(&p, &ok, Some("app"), &plain).unwrap().id, OTHER_ID); // AU20
    assert_eq!(preflight(&p, &ok, Some("nosuch"), &plain), Err(Exit { code: 1, message: "zygo: no workspace named nosuch".into() }));
    // #11: a newer state is refused and stays unchanged
    let store = Store::open(&p, &workspace_id(&canon(&app.join(".git"))));
    let mut v = doc(&store, &app);
    v["version"] = json!(2);
    put_raw(&store, &v);
    let before = raw(&store);
    assert_eq!(preflight(&p, &ok, None, &app), Err(Exit { code: 1, message: "zygo: workspace state is from a newer zygo; run zygo update".into() }));
    assert_eq!(raw(&store), before);
    // D1: a state that fails AU84 is given to the caller
    let mut v = doc(&store, &app);
    v["name"] = json!("a b");
    put_raw(&store, &v);
    let tg = preflight(&p, &ok, None, &app).unwrap();
    let Err(text) = &tg.state else { panic!("{:?}", tg.state) };
    assert!(text.contains("workspace.json") && text.contains("invalid name"), "{text}");
    assert_eq!(tg.name, "app-2");
}

#[test] // W§18 #11, #15, AU54, AU83, D1, D28
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn refused_before_anything_changes() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = td.path();
    let r = repo(t, "app");
    let g = gone_tmux(t);
    let mut o = opts(t, &r, &g, &t.join("zygo"));
    let store = state_of(&o, &r);
    let fresh = || {
        let _ = fs::remove_file(t.join("tmux.log"));
    };
    for z in ["zy'go", "zy$go"] {
        fresh();
        o.zygo = t.join(z);
        assert_eq!(run(&o), (2, String::new(), format!("{AU54}\n")), "{z}");
        assert!(!state_file(&store).exists());
        assert_eq!(tmux_log(t), ["-u -V"]);
    }
    o.zygo = t.join("zygo");
    // #11, D1
    let mut v = doc(&store, &r);
    v["version"] = json!(2);
    put_raw(&store, &v);
    let before = raw(&store);
    let newer = (1, String::new(), "zygo: workspace state is from a newer zygo; run zygo update\n".to_string());
    fresh();
    assert_eq!(run(&o), newer);
    assert_eq!(raw(&store), before);
    o.reset = true;
    assert_eq!(run(&o), newer);
    assert_eq!(raw(&store), before);
    o.reset = false;
    // W§10, D28
    let mut v = doc(&store, &r);
    v["name"] = json!("a b");
    put_raw(&store, &v);
    let before = raw(&store);
    let (code, out, err) = run(&o);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.starts_with("zygo: ") && err.contains("workspace.json"), "{err}");
    assert_eq!(raw(&store), before);
    assert!(!store.dir().join("workspace.json.bad").exists());
    // AU83
    fs::remove_file(state_file(&store)).unwrap();
    let held = store.op_lock().unwrap();
    fresh();
    assert_eq!(run(&o), (1, String::new(), "zygo: up or down is in progress for app\n".to_string()));
    assert!(!state_file(&store).exists());
    assert_eq!(tmux_log(t), ["-u -V"]);
    drop(held);
    // an unknown loadout
    o.loadout = Some("nosuch".into());
    fresh();
    assert_eq!(run(&o), (2, String::new(), "zygo: unknown loadout `nosuch`\n".to_string()));
    assert!(!state_file(&store).exists());
    assert!(tmux_log(t).iter().all(|l| !l.contains("new-session")));
}

#[test] // D31, AU96
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn plan_values_are_checked_before_the_write() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = td.path();
    let r = repo(t, "app");
    let g = gone_tmux(t);
    let mut o = opts(t, &r, &g, &t.join("zygo"));
    let store = state_of(&o, &r);
    let cases: [(&str, Window); 4] = [
        ("zygo: window 0: name \"a\\nb\" refused: window name holds a control character\n", win(0, Some("a\nb"), "tiled", 200, 50)),
        ("zygo: window 0: size 0x50 is outside 1..=10000\n", win(0, None, "tiled", 0, 50)),
        ("zygo: window 0: size 10001x50 is outside 1..=10000\n", win(0, None, "tiled", 10001, 50)),
        ("zygo: window 0: size 200x10001 is outside 1..=10000\n", win(0, None, "tiled", 200, 10001)),
    ];
    for (line, w) in cases {
        saved(&store, &r, vec![w], vec![pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &r)], vec![]);
        let before = raw(&store);
        let _ = fs::remove_file(t.join("tmux.log"));
        assert_eq!(run(&o), (1, String::new(), line.to_string()));
        assert_eq!(raw(&store), before);
        assert!(tmux_log(t).iter().all(|l| !l.contains("new-session")));
    }
    fs::remove_file(state_file(&store)).unwrap();
    o.config = with_loadout("bad", vec![lw(Some("x\u{1b}y"), None, vec![lp("shell")])]);
    o.loadout = Some("bad".into());
    assert_eq!(run(&o), (1, String::new(), "zygo: window 0: name \"x\\u{1b}y\" refused: window name holds a control character\n".to_string()));
    assert!(!state_file(&store).exists());
    assert!(tmux_log(t).iter().all(|l| !l.contains("new-session")));
}

#[test] // AU62, W§18 #34 part, D17
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn saved_socket_must_be_private() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let r = repo(t, "app");
    let g = gone_tmux(t);
    let o = opts(t, &r, &g, &t.join("zygo"));
    let store = state_of(&o, &r);
    let open = t.join("open");
    fs::create_dir_all(&open).unwrap();
    fs::set_permissions(&open, fs::Permissions::from_mode(0o755)).unwrap();
    saved(&store, &r, vec![win(0, None, "tiled", 200, 50)], vec![pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &r)], vec![]);
    set(&store, |ws| ws.tmux_socket = Some(open.join("s")));
    let before = raw(&store);
    let (code, out, err) = run(&o);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains(&open.join("s").display().to_string()) && err.contains("not private"), "{err}");
    assert_eq!(raw(&store), before);
    assert_eq!(tmux_log(t), ["-u -V"]);
    set(&store, |ws| ws.tmux_socket = Some(t.join("new/sub/s")));
    let (code, _, err) = run(&o);
    assert_eq!(code, 1);
    assert!(err.ends_with("zygo: tmux: no server running on /tmp/zygo-none/s\n"), "{err}");
    assert_eq!(fs::metadata(t.join("new/sub")).unwrap().permissions().mode() & 0o777, 0o700);
}

// ---- live tests (steps 7-24) ----

#[test] // W§18 #13, AU68, W-C3, W§7.4 triggers
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn first_up_builds_the_loadout() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    l.srv.run(&["new-session", "-d", "-s", "base", "sleep", "600"]).unwrap();
    // A global `destroy-unattached on` ends every unattached session at once, `base` too; `exit-empty off` keeps the
    // server (probe, tmux 3.2a and 3.7c; W7 I2).
    l.srv.run(&["set-option", "-g", "exit-empty", "off"]).unwrap();
    l.srv.run(&["set-option", "-g", "destroy-unattached", "on"]).unwrap();
    l.srv.run(&["set-option", "-gw", "remain-on-exit", "on"]).unwrap();
    let g0 = globals(&l.srv);
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    let (code, out, err) = run(&l.o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    let ws = read(&l.store());
    assert_eq!((ws.phase, ws.down_all, ws.loadout.as_str()), (Phase::Up, false, "pair"));
    assert_eq!(ws.windows.iter().map(|w| w.name.clone()).collect::<Vec<_>>(), [Some("agents".to_string()), Some("logs".to_string())]);
    assert_eq!(
        ws.panes.iter().map(|p| p.kind).collect::<Vec<_>>(),
        [PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), PaneKind::Shell, PaneKind::Shell]
    );
    let m = &ws.members[&ws.panes[0].key];
    assert_eq!(
        (ws.members.len(), m.state, m.agent_session.clone(), m.launch.kind),
        (1, MemberState::Running, None, "claude-code".parse::<Agent>().unwrap())
    );
    let w0 = format!("=zygo-app:{}", ws.windows[0].index);
    let lay = l.srv.run(&["display-message", "-p", "-t", &w0, "#{window_layout}"]).unwrap();
    l.srv.run(&["select-layout", "-t", &w0, "main-vertical"]).unwrap(); // main-vertical again changes nothing
    assert_eq!(l.srv.run(&["display-message", "-p", "-t", &w0, "#{window_layout}"]).unwrap(), lay);
    assert_eq!(l.srv.run(&["show-environment", "-t", "=zygo-app:", "ZYGO_WORKSPACE"]).unwrap(), format!("ZYGO_WORKSPACE={}", l.id));
    assert_eq!(l.srv.run(&["show-environment", "-t", "=zygo-app:", "ZYGO_SESSION"]).unwrap(), "-ZYGO_SESSION");
    assert_eq!(l.srv.run(&["show-options", "-v", "-t", "=zygo-app:", "destroy-unattached"]).unwrap(), "off");
    for w in &ws.windows {
        assert_eq!(l.srv.run(&["show-options", "-wv", "-t", &format!("=zygo-app:{}", w.index), "remain-on-exit"]).unwrap(), "off");
    }
    assert_eq!(globals(&l.srv), g0); // also: global destroy-unattached and remain-on-exit still on
    let s = l.srv.run(&["show-hooks", "-t", "=zygo-app:"]).unwrap();
    assert!(!s.contains("after-select-pane") && !s.contains("after-select-window"));
    for h in ["after-new-window", "after-split-window", "client-detached", "after-kill-pane"] {
        assert!(s.contains(h), "{h}: {s}");
    }
    let v = l.srv.tmux().version().unwrap();
    for w in &ws.windows {
        let wh = l.srv.run(&["show-hooks", "-w", "-t", &format!("=zygo-app:{}", w.index)]).unwrap();
        for h in ["window-layout-changed", "window-renamed", "pane-exited"] {
            assert!(wh.contains(h), "{h}: {wh}");
        }
        if v < (3, 3) {
            assert!(wh.contains("window-unlinked"), "{wh}");
        }
    }
    if v >= (3, 3) {
        assert!(s.contains("window-unlinked"), "{s}");
    }
}

#[test] // W§18 #14, AU48, AU15, AU46, D8
#[ignore = "timing: a stand-in sleeps 0.5 s before its cd, raced against the 2 s cwd wait of up"]
fn panes_are_written_before_ws_run_reads_them() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0.5");
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    let t0 = Instant::now();
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let ws = read(&l.store());
    assert!(wait_for(S5 * 2, || ws.panes.iter().all(|p| l.runs.join(format!("{}.json", p.key)).exists())));
    for p in &ws.panes {
        let copy: Workspace = serde_json::from_slice(&fs::read(l.runs.join(format!("{}.json", p.key))).unwrap()).unwrap();
        assert_eq!(copy.phase, Phase::Building);
        assert!(copy.panes.iter().any(|q| q.key == p.key));
    }
    assert_eq!(ws.panes[1].cwd, l.wt); // the branch: cwd survived the final snapshot (D8)
    assert!(t0.elapsed() >= Duration::from_millis(500));
    let sock = l.srv.run(&["display-message", "-p", "-t", "=zygo-app:", "#{socket_path}"]).unwrap();
    assert_eq!(ws.tmux_socket.as_deref(), Some(Path::new(&sock)));
    assert!(Path::new(&sock).is_absolute());
    let starts = start_commands(&l.srv);
    assert_eq!(starts.len(), 3, "{starts:?}");
    for p in &ws.panes {
        let c = &starts[&p.key];
        assert!(c.contains(&format!("ws run --ws-id {} --pane {}", l.id, p.key)), "{c}");
        assert_eq!(c.ends_with("--shell"), p.kind == PaneKind::Shell, "{c}");
    }
    // AU55: a split that the user makes in an attached client opens in `#{session_path}`, the `-c` of new-session. A
    // split from a command-line client opens in that client's own folder (probe, tmux 3.7c; W7 I4), so the test reads
    // the session path.
    assert_eq!(l.srv.run(&["display-message", "-p", "-t", "=zygo-app:", "#{session_path}"]).unwrap(), l.repo.display().to_string());
}

#[test] // W§18 #15, AU54
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn hook_commands_are_literal() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let ws = read(&l.store());
    let want = format!("'{}' ws snapshot --ws-id {} --event ", l.o.zygo.display(), l.id);
    let mut lists = vec![l.srv.run(&["show-hooks", "-t", "=zygo-app:"]).unwrap()];
    for w in &ws.windows {
        lists.push(l.srv.run(&["show-hooks", "-w", "-t", &format!("=zygo-app:{}", w.index)]).unwrap());
    }
    let mut events = std::collections::BTreeSet::new();
    for line in lists.iter().flat_map(|s| s.lines()).filter(|l| !l.trim().is_empty()) {
        assert!(line.contains(&want) && !line.contains("#{@"), "{line}");
        let e = line.split("--event ").nth(1).unwrap().trim_end_matches('"');
        events.insert(e.to_string());
    }
    let eight = [
        "after-kill-pane",
        "after-new-window",
        "after-split-window",
        "client-detached",
        "pane-exited",
        "window-layout-changed",
        "window-renamed",
        "window-unlinked",
    ];
    assert_eq!(events.into_iter().collect::<Vec<_>>(), eight);
}

/// FIX-30 F-1 (W§18 #15): `real` as a tmux whose server is chosen by tmux itself, with `TMUX_TMPDIR` = `folder` and
/// `$TMUX` unset: no `-S` is given, so the socket is `<folder>/tmux-<uid>/default`, which `up` reads at step 9.
fn tmpdir_tmux(dir: &Path, real: &Path, folder: &Path) -> PathBuf {
    script(
        dir,
        "tmuxf",
        &format!("unset TMUX\nTMUX_TMPDIR='{}'\nexport TMUX_TMPDIR\nexec '{}' -f /dev/null \"$@\"", folder.display(), real.display()),
    )
}

/// FIX-30 F-1: the default socket of the tmux server that [`tmpdir_tmux`] starts in `folder`.
fn tmpdir_socket(folder: &Path) -> PathBuf {
    // SAFETY: getuid has no precondition and cannot fail.
    let uid = unsafe { libc::getuid() };
    folder.join(format!("tmux-{uid}")).join("default")
}

#[test] // W§18 #15, AU54 (the socket check after the server exists)
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn socket_with_a_dollar_kills_the_new_session() {
    let _g = serial();
    let Some(real) = require_tmux() else { return };
    let mut l = live("0");
    let folder = tempfile::Builder::new().prefix("zygo-w7$").tempdir_in("/tmp").unwrap();
    fs::set_permissions(folder.path(), fs::Permissions::from_mode(0o700)).unwrap();
    // FIX-30 F-1: the `$` socket comes through `TMUX_TMPDIR` (W§18 #15); a `$TMUX` socket is refused at step 6.
    l.o.tmux = tmpdir_tmux(l.t.path(), &real, folder.path());
    l.o.tmux_env = None;
    let (code, out, err) = run(&l.o);
    // WS§6.2: the loadout line comes after `new-session`, before the socket check.
    assert_eq!((code, out.as_str(), err.as_str()), (2, "", format!("{SOLO_FALLBACK}{AU54}\n").as_str()));
    let ws = read(&l.store());
    assert_eq!((ws.phase, ws.tmux_socket), (Phase::Down, None));
    let sock = tmpdir_socket(folder.path());
    let has = Command::new(&real).arg("-S").arg(&sock).args(["has-session", "-t", "=zygo-app:"]).output().unwrap();
    assert!(!has.status.success());
    let _ = Command::new(&real).arg("-S").arg(&sock).arg("kill-server").output();
}

#[test] // W§18 #3, AU77
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn bare_repository_is_named_after_its_worktree() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let t = canon(l.t.path());
    git(&t, &["clone", "-q", "--bare", "app", "repo.git"]);
    git(&t.join("repo.git"), &["worktree", "add", "-q", "../main", "main"]);
    let main = canon(&t.join("main"));
    l.o.cwd = main.clone();
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let ws = read(&Store::open(&l.o.paths, &workspace_id(&canon(&t.join("repo.git")))));
    assert_eq!((ws.name.as_str(), ws.main_root.clone(), ws.panes[0].cwd.clone()), ("main", main.clone(), main));
    l.srv.run(&["has-session", "-t", "=zygo-main:"]).unwrap();
}

#[test] // W§18 #29, AU37, D22
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn reset_and_running() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    saved(
        &store,
        &l.repo,
        vec![win(0, None, "tiled", 200, 50)],
        vec![pane("kaaaaaaaa", 0, 0, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &l.repo)],
        vec![
            ("kaaaaaaaa", member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("c-1"))),
            ("kbbbbbbbb", member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("c-2"))),
            ("kcccccccc", member("claude-code".parse::<Agent>().unwrap(), MemberState::Ended, Some("c-3"))),
        ],
    );
    l.o.reset = true;
    let (code, out, err) = run(&l.o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert!(err.contains("zygo: --reset drops claude-code agent session c-1 (pane kaaaaaaaa)\n"), "{err}");
    assert!(err.contains("zygo: --reset drops claude-code agent session c-2 (pane kbbbbbbbb)\n"), "{err}");
    assert!(!err.contains("c-3"), "{err}");
    let ws = read(&store);
    assert_eq!((ws.loadout.as_str(), ws.panes.len(), ws.members.len()), ("solo", 1, 1));
    assert!(["kaaaaaaaa", "kbbbbbbbb", "kcccccccc"].iter().all(|k| !ws.members.contains_key(*k)));
    let before = raw(&store);
    let running = (1, String::new(), "zygo: app is running; run zygo down -- app first\n".to_string());
    assert_eq!(run(&l.o), running);
    l.o.reset = false;
    l.o.loadout = Some("solo".into());
    assert_eq!(run(&l.o), running);
    assert_eq!(raw(&store), before);
}

#[test] // W§18 #35, AU63
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn session_of_another_workspace_is_not_touched() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    saved(&store, &l.repo, vec![win(0, None, "tiled", 200, 50)], vec![pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &l.repo)], vec![]);
    let sock = l.srv.socket().to_path_buf();
    set(&store, |ws| {
        ws.tmux_socket = Some(sock.clone());
        ws.phase = Phase::Up;
    });
    l.srv.run(&["new-session", "-d", "-s", "zygo-app", "sleep", "600"]).unwrap();
    l.srv.run(&["set-option", "-t", "=zygo-app:", "@zygo-ws", OTHER_ID]).unwrap();
    let before = raw(&store);
    let msg =
        (1, String::new(), "zygo: tmux session zygo-app does not belong to this workspace; rename it or run zygo ws forget -- app\n".to_string());
    assert_eq!(run(&l.o), msg);
    assert_eq!(attach_run(&l.o, None, None), msg);
    assert_eq!(l.srv.run(&["show-options", "-qv", "-t", "=zygo-app:", "@zygo-ws"]).unwrap(), OTHER_ID);
    assert_eq!(l.srv.run(&["list-panes", "-s", "-t", "=zygo-app:", "-F", "#{pane_id}"]).unwrap().lines().count(), 1);
    assert_eq!(raw(&store), before);
    l.srv.run(&["set-option", "-u", "-t", "=zygo-app:", "@zygo-ws"]).unwrap();
    assert_eq!(run(&l.o), msg);
    assert_eq!(raw(&store), before);
}

#[test] // AU37, AU63, W§12 `zygo attach`, FIX-16: each hint gives the name after `--`, so a name that starts with `-` works
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn dash_name_hints_pass_the_name_after_double_dash() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    saved(&store, &l.repo, vec![win(0, None, "tiled", 200, 50)], vec![pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &l.repo)], vec![]);
    let sock = l.srv.socket().to_path_buf();
    set(&store, |ws| {
        ws.name = "-x".into();
        ws.tmux_session = "zygo--x".into();
        ws.tmux_socket = Some(sock.clone());
        ws.phase = Phase::Up;
    });
    l.srv.run(&["new-session", "-d", "-s", "zygo--x", "sleep", "600"]).unwrap();
    let before = raw(&store);
    // AU63: a session of another workspace.
    l.srv.run(&["set-option", "-t", "=zygo--x:", "@zygo-ws", OTHER_ID]).unwrap();
    let owner =
        (1, String::new(), "zygo: tmux session zygo--x does not belong to this workspace; rename it or run zygo ws forget -- -x\n".to_string());
    assert_eq!(run(&l.o), owner);
    assert_eq!(attach_run(&l.o, None, None), owner);
    assert_eq!(raw(&store), before);
    // AU37: the workspace's own session runs.
    l.srv.run(&["set-option", "-t", "=zygo--x:", "@zygo-ws", l.id.as_str()]).unwrap();
    let running = (1, String::new(), "zygo: -x is running; run zygo down -- -x first\n".to_string());
    l.o.reset = true;
    assert_eq!(run(&l.o), running);
    l.o.reset = false;
    l.o.loadout = Some("solo".into());
    assert_eq!(run(&l.o), running);
    assert_eq!(raw(&store), before);
    // W§12 `zygo attach`: a stopped workspace with no saved socket.
    l.srv.run(&["kill-session", "-t", "=zygo--x:"]).unwrap();
    set(&store, |ws| {
        ws.phase = Phase::Down;
        ws.tmux_socket = None;
    });
    assert_eq!(attach_run(&l.o, None, None), (1, String::new(), "zygo: -x is down; run zygo up -- -x\n".to_string()));
}

#[test] // W§10, D28, W§18 #11 part 2, AU78
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn unreadable_state_reset_and_extra_fields() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    let t = canon(l.t.path());
    let open = t.join("open");
    fs::create_dir_all(&open).unwrap();
    fs::set_permissions(&open, fs::Permissions::from_mode(0o755)).unwrap();
    let mut v = doc(&store, &l.repo);
    v["name"] = json!("a b");
    v["phase"] = json!("building");
    v["tmux_socket"] = json!(open.join("s"));
    put_raw(&store, &v);
    let old = raw(&store);
    l.o.reset = true;
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("not private") && !err.contains("does not belong"), "{err}");
    assert_eq!(fs::read(store.dir().join("workspace.json.bad")).unwrap(), old);
    let ws = read(&store);
    assert_eq!((ws.name.as_str(), ws.loadout.as_str(), ws.tmux_socket.clone()), ("app", "solo", Some(l.srv.socket().to_path_buf())));
    drop(l);
    // (b) AU78 in a new folder
    let mut l = live("0");
    let store = l.store();
    saved(&store, &l.repo, vec![win(0, None, "tiled", 200, 50)], vec![pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &l.repo)], vec![]);
    let mut v: Value = serde_json::from_slice(&raw(&store)).unwrap();
    v["x_future"] = json!(7);
    v["panes"][0]["glow"] = json!(true);
    put_raw(&store, &v);
    l.o.reset = false;
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let v: Value = serde_json::from_slice(&raw(&store)).unwrap();
    assert_eq!((v["x_future"].clone(), v["panes"][0]["glow"].clone()), (json!(7), json!(true)));
}

#[test] // W§8.1 steps 7 and 12, AU55, AU70, AU30, W§7.5 rule 3, W§10, D6, D15, D23
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn restore_first_window_name_resumes_and_reports() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    let mut w0 = win(0, Some("#(touch pwned) a"), "even-horizontal", 200, 50);
    w0.active = false;
    let mut w1 = win(1, None, "tiled", 200, 50);
    w1.active = true;
    w1.zoomed = true;
    let mut pd = pane("kdddddddd", 1, 1, PaneKind::Agent("opencode".parse::<Agent>().unwrap()), &l.repo);
    pd.active = true;
    let mut ma = member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("c-1"));
    ma.launch.args = vec!["--dangerously-skip-permissions".into()];
    ma.launch.yolo = true;
    ma.dropped_flags = vec!["--agents".into()];
    saved(
        &store,
        &l.repo,
        vec![w0, w1],
        vec![
            pane("kaaaaaaaa", 0, 0, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &l.repo),
            pane("kbbbbbbbb", 0, 1, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &l.repo),
            pane("kcccccccc", 1, 0, PaneKind::Shell, &l.repo),
            pd,
        ],
        vec![
            ("kaaaaaaaa", ma),
            ("kbbbbbbbb", member("claude-code".parse::<Agent>().unwrap(), MemberState::Running, None)),
            ("kdddddddd", member("opencode".parse::<Agent>().unwrap(), MemberState::Ended, Some("o-1"))),
            ("keeeeeeee", member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("c-5"))),
        ],
    );
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    for line in [
        "zygo: pane kaaaaaaaa: claude-code agent session c-1 resumes with --dangerously-skip-permissions, yolo = true\n",
        "zygo: pane kaaaaaaaa: --agents had an inline value; not restored\n",
        "zygo: pane kbbbbbbbb: no agent session id saved; started a shell\n",
        "zygo: claude-code agent session c-5 is detached (its pane was closed); resume it by hand or run zygo ws forget-pane keeeeeeee\n",
    ] {
        assert!(err.contains(line), "{err}");
    }
    let ws = read(&store);
    // Round 2 M4: the member of a pane restored as a shell (no agent session id) is deleted
    assert!(ws.members["kaaaaaaaa"].note_pending && !ws.members.contains_key("kbbbbbbbb"));
    assert_eq!(ws.windows.iter().map(|w| w.name.clone()).collect::<Vec<_>>(), [Some("#(touch pwned) a".to_string()), None]);
    assert!(!l.repo.join("pwned").exists() && !l.o.paths.data_dir.join("pwned").exists());
    let starts = start_commands(&l.srv);
    for (k, c) in &starts {
        assert_eq!(!c.ends_with("--shell"), k == "kaaaaaaaa", "{k}: {c}");
    }
    let keys = by_key(&l.srv);
    let (wd, pdid) = keys["kdddddddd"].clone();
    assert_eq!(l.srv.run(&["display-message", "-p", "-t", "=zygo-app:", "#{window_index}"]).unwrap(), wd.to_string());
    let wt = format!("=zygo-app:{wd}");
    assert_eq!(l.srv.run(&["display-message", "-p", "-t", &wt, "#{window_zoomed_flag}"]).unwrap(), "1");
    assert_eq!(l.srv.run(&["display-message", "-p", "-t", &wt, "#{pane_id}"]).unwrap(), pdid);
    assert_eq!(ws.phase, Phase::Up);
    assert!(ws.snapshot_seq >= 2, "{}", ws.snapshot_seq);
}

#[test] // W§18 #79, AU96
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn first_window_keeps_its_saved_size_and_follows_a_client() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    l.srv.run(&["new-session", "-d", "-s", "scratch", "-x", "173", "-y", "47", "sleep", "600"]).unwrap();
    l.srv.run(&["resize-window", "-t", "=scratch:0", "-x", "173", "-y", "47"]).unwrap();
    for _ in 0..2 {
        l.srv.run(&["split-window", "-d", "-t", "=scratch:0", "sleep", "600"]).unwrap();
    }
    l.srv.run(&["select-layout", "-t", "=scratch:0", "main-vertical"]).unwrap();
    let lay = l.srv.run(&["display-message", "-p", "-t", "=scratch:0", "#{window_layout}"]).unwrap();
    let sizes = l.srv.run(&["list-panes", "-t", "=scratch:0", "-F", "#{pane_width}x#{pane_height}"]).unwrap();
    l.srv.run(&["kill-session", "-t", "=scratch:"]).unwrap();
    let mut w0 = win(0, None, &lay, 173, 47);
    w0.active = true;
    saved(
        &store,
        &l.repo,
        vec![w0],
        ["kaaaaaaaa", "kbbbbbbbb", "kcccccccc"].iter().enumerate().map(|(i, k)| pane(k, 0, i as u32, PaneKind::Shell, &l.repo)).collect(),
        vec![],
    );
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let w = format!("=zygo-app:{}", read(&store).windows[0].index);
    assert_eq!(l.srv.run(&["display-message", "-p", "-t", &w, "#{window_width}x#{window_height}"]).unwrap(), "173x47");
    assert_eq!(l.srv.run(&["list-panes", "-t", &w, "-F", "#{pane_width}x#{pane_height}"]).unwrap(), sizes);
    let global = l.srv.run(&["show-options", "-gwv", "window-size"]).unwrap();
    assert_ne!(global, "manual");
    assert_eq!(l.srv.run(&["display-message", "-p", "-t", &w, "#{window-size}"]).unwrap(), global);
    let mut c = pty_client(&l.srv, "zygo-app", 100, 30);
    assert!(wait_for(S5 * 2, || l.srv.run(&["display-message", "-p", "-t", &w, "#{window_width}x#{window_height}"]).unwrap() == "100x29"));
    c.kill().unwrap();
    c.wait().unwrap();
}

#[test] // W§18 #38, AU96, D10, D13
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn splits_that_do_not_fit() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let keys: Vec<String> = "abcdefghijkl".chars().map(|c| format!("k{}", c.to_string().repeat(8))).collect();
    for case in ['A', 'B'] {
        let l = live("0");
        let store = l.store();
        let (w, h, n) = if case == 'A' { (80, 24, 8) } else { (10, 5, 12) };
        let mut members = vec![];
        let panes: Vec<Pane> = keys[..n]
            .iter()
            .enumerate()
            .map(|(i, k)| {
                let agent = case == 'A' && (i == 1 || i == 2);
                pane(k, 0, i as u32, if agent { PaneKind::Agent("claude-code".parse::<Agent>().unwrap()) } else { PaneKind::Shell }, &l.repo)
            })
            .collect();
        if case == 'A' {
            members.push((keys[1].as_str(), member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("s-1"))));
            members.push((keys[2].as_str(), member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("s-2"))));
        } else {
            members.push((keys[11].as_str(), member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("s-11"))));
        }
        saved(&store, &l.repo, vec![win(0, None, "even-vertical", w, h)], panes, members);
        let (code, _, err) = run(&l.o);
        assert_eq!(code, 0, "{case}: {err}");
        let ws = read(&store);
        let live_keys = by_key(&l.srv);
        let mut reported_any = false;
        for k in &keys[..n] {
            let built = ws.panes.iter().any(|p| &p.key == k) && live_keys.contains_key(k);
            let reported = err.contains(&format!("zygo: pane {k} not built (no space)"));
            assert!(built != reported, "{case} {k}: {err}");
            reported_any |= reported;
            if reported && let Some(m) = ws.members.get(k) {
                assert_eq!(m.state, MemberState::Resumable);
            }
        }
        assert_eq!(ws.phase, Phase::Up);
        if case == 'B' {
            assert!(reported_any, "{err}");
            if err.contains("zygo: pane kllllllll not built (no space)") {
                assert!(err.contains("zygo: pane kllllllll not built (no space); agent session s-11 is detached\n"), "{err}");
            }
        }
    }
}

#[test] // D30, M2
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn fresh_member_whose_split_failed_has_no_record() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    l.o.config = with_loadout("duo", vec![lw(None, None, vec![lp("shell"), lp("claude-code")])]);
    l.o.loadout = Some("duo".into());
    fs::create_dir_all(store.dir()).unwrap();
    fail_split(store.dir(), 1);
    let (code, _, err) = run(&l.o);
    up::testing::hook(store.dir(), "split", None);
    assert_eq!(code, 0, "{err}");
    let ws = read(&store);
    assert_eq!(ws.panes.len(), 1);
    assert!(ws.members.is_empty());
    let shell = &ws.panes[0].key;
    assert!(wait_for(S5, || l.runs.join(format!("{shell}.json")).exists()));
    let copy: Workspace = serde_json::from_slice(&fs::read(l.runs.join(format!("{shell}.json"))).unwrap()).unwrap();
    let k = copy.panes.iter().map(|p| p.key.clone()).find(|k| !ws.panes.iter().any(|p| &p.key == k)).unwrap();
    assert!(err.contains(&format!("zygo: pane {k} not built (no space)\n")), "{err}");
    l.srv.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
    l.o.loadout = None;
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("no agent session id saved"), "{err}");
}

#[test] // D29, B3, AU98
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn loadout_server_with_user_info_stays_a_v1_pane() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let agent = LoadoutPane { server: Some("https://u:p@h".into()), ..lp("claude-code") };
    l.o.config = with_loadout("u", vec![lw(None, None, vec![agent, lp("shell")])]);
    l.o.loadout = Some("u".into());
    let (code, out, err) = run(&l.o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert_eq!(err.matches("zygo: --server holds user info; this agent is not saved by the workspace\n").count(), 1, "{err}");
    let ws = read(&l.store());
    assert!(ws.members.is_empty());
    assert!(ws.panes.iter().all(|p| p.kind == PaneKind::Shell));
    let starts = start_commands(&l.srv);
    assert_eq!(starts.len(), 2);
    assert!(starts.values().all(|c| c.ends_with("--shell")), "{starts:?}");
}

#[test] // D32, M4, AU30
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn loadout_argument_paths_use_the_pane_folder() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    fs::write(l.wt.join("x.json"), "{}").unwrap();
    assert!(!Path::new("x.json").exists());
    let agent = LoadoutPane { cwd: Some("branch:feature-x".into()), args: vec!["--agents".into(), "./x.json".into()], ..lp("claude-code") };
    l.o.config = with_loadout("a", vec![lw(None, None, vec![agent])]);
    l.o.loadout = Some("a".into());
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let ws = read(&l.store());
    let m = ws.members.values().next().unwrap();
    let want = std::path::absolute(l.wt.join("./x.json")).unwrap().to_str().unwrap().to_string();
    assert_eq!(m.launch.args, ["--agents".to_string(), want]);
    assert!(m.dropped_flags.is_empty());
}

#[test] // FIX-24 D1, AU30: up writes no events_off; the ws run start of the pane sets it
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn loadout_attach_pane_is_saved_without_the_subcommand() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let oc = LoadoutPane { args: vec!["attach".into(), "http://h".into()], ..lp("opencode") };
    let cc = LoadoutPane { args: vec!["attach".into()], ..lp("claude-code") };
    l.o.config = with_loadout("a", vec![lw(None, None, vec![oc, cc])]);
    l.o.loadout = Some("a".into());
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let ws = read(&l.store());
    for kind in ["opencode".parse::<Agent>().unwrap(), "claude-code".parse::<Agent>().unwrap()] {
        let m = ws.members.values().find(|m| m.launch.kind == kind).unwrap_or_else(|| panic!("no {kind:?} member"));
        assert!(!m.launch.events_off, "{kind:?}");
        assert!(m.launch.args.is_empty(), "{kind:?}: {:?}", m.launch.args);
    }
}

#[test] // W§18 #39, AU95, AU100, AU64 (D19), W§12
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn attach_paths() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let sock = l.srv.socket().display().to_string();
    let calls = l.t.path().join("calls.log");
    l.o.tmux = script(l.t.path(), "ltmux", &format!("printf '%s\\n' \"$*\" >> '{}'\nexec '{}' \"$@\"", calls.display(), l.srv.wrapper().display()));
    l.o.no_attach = false;
    l.o.zygo_session = Some("01X".into());
    let (code, out, err) = run(&l.o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert!(
        err.contains("zygo: started a new tmux server from inside a zygo agent; its panes have no provider keys from the environment\n"),
        "{err}"
    );
    assert_eq!(l.srv.run(&["show-environment", "-t", "=zygo-app:", "ANTHROPIC_BASE_URL"]).unwrap(), "-ANTHROPIC_BASE_URL");
    l.o.zygo_session = None;
    l.o.tmux_env = Some("/tmp/zygo-other/s,1,0".into());
    let other = (0, format!("zygo: app runs on another tmux server; attach with: tmux -S '{sock}' attach -t =zygo-app\n"), String::new());
    assert_eq!(run(&l.o), other);
    assert_eq!(attach_run(&l.o, Some("/tmp/zygo-other/s,1,0"), None), other);
    assert!(!fs::read_to_string(&calls).unwrap().contains("switch-client"));
    l.o.tmux_env = Some(format!("{sock},1,0").into());
    let (code, out, err) = run(&l.o);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.starts_with("zygo: tmux: "), "{err}");
    assert!(fs::read_to_string(&calls).unwrap().contains("switch-client -t =zygo-app:"));
    l.srv.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
    assert_eq!(attach_run(&l.o, None, None), (1, String::new(), "zygo: app is down; run zygo up -- app\n".to_string()));
}

#[test] // W§18 #46, AU83, D33
#[ignore = "timing: a holder thread must release op.lock inside the 200 ms retry of up"]
fn op_lock_held_at_the_wait_is_retried() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    let lock = store.op_lock().unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let holder = std::thread::spawn(move || {
        rx.recv().unwrap();
        drop(lock);
    });
    let held = Arc::new(AtomicBool::new(false));
    let count = Arc::new(AtomicUsize::new(0));
    let (h, c, s) = (held.clone(), count.clone(), store.clone());
    let tx = Mutex::new(tx);
    up::testing::hook(
        store.dir(),
        "before_op_lock",
        Some(Box::new(move || {
            h.store(!s.op_lock_free(), Ordering::SeqCst);
            c.fetch_add(1, Ordering::SeqCst);
            let _ = tx.lock().unwrap().send(());
            Ok(())
        })),
    );
    let (code, _, err) = run(&l.o);
    up::testing::hook(store.dir(), "before_op_lock", None);
    holder.join().unwrap();
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("in progress"), "{err}");
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert!(held.load(Ordering::SeqCst));
}

#[test] // D34, M10
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn pending_final_snapshot_uses_the_written_socket() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    saved(&store, &l.repo, vec![win(0, None, "tiled", 200, 50)], vec![pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &l.repo)], vec![]);
    let sock = l.srv.socket().to_path_buf();
    set(&store, |ws| {
        ws.tmux_socket = Some(sock.clone());
        ws.phase = Phase::Up;
    });
    let held: Arc<Mutex<Option<fs::File>>> = Arc::new(Mutex::new(None));
    let (h1, h2) = (held.clone(), held.clone());
    let lock_path = store.dir().join("lock");
    up::testing::hook(
        store.dir(),
        "before_final_snapshot",
        Some(Box::new(move || {
            let f = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&lock_path).unwrap();
            fs4::FileExt::try_lock(&f).unwrap();
            *h1.lock().unwrap() = Some(f);
            Ok(())
        })),
    );
    up::testing::hook(
        store.dir(),
        "after_final_snapshot",
        Some(Box::new(move || {
            h2.lock().unwrap().take();
            Ok(())
        })),
    );
    let (code, _, err) = run(&l.o);
    up::testing::hook(store.dir(), "before_final_snapshot", None);
    up::testing::hook(store.dir(), "after_final_snapshot", None);
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("final snapshot not saved"), "{err}");
    assert!(!store.dir().join("snapshot.pending").exists());
    let ws = read(&store);
    assert_eq!(ws.snapshot_seq, 2);
    assert!(ws.snapshot_at.is_some());
}

// ---- repair (step 24) ----

/// `up` with `pair`, then the mux of the written state.
fn up_pair(l: &mut Live) -> Tmux {
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    l.o.loadout = None;
    let ws = read(&l.store());
    up::server(&l.o.tmux, ws.tmux_socket.as_deref(), None)
}

fn second_agents_pane(l: &Live) -> String {
    let ws = read(&l.store());
    ws.panes.iter().filter(|p| p.window == ws.windows[0].index).nth(1).unwrap().key.clone()
}

#[test] // AU67, W§8.1 step 5, D20
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn repair_from_building() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let mux = up_pair(&mut l);
    let store = l.store();
    let ws = read(&store);
    let keys: Vec<String> = ws.panes.iter().map(|p| p.key.clone()).collect();
    let second = second_agents_pane(&l);
    let logs_key = ws.panes[2].key.clone();
    let seq = ws.snapshot_seq;
    l.srv.run(&["kill-pane", "-t", &by_key(&l.srv)[&second].1]).unwrap();
    l.srv.run(&["kill-window", "-t", &format!("=zygo-app:{}", ws.windows[1].index)]).unwrap();
    set(&store, |w| w.phase = Phase::Building);
    let (r, _, err) = repair_run(&store, &mux, &l.o.zygo);
    r.unwrap();
    let now = by_key(&l.srv);
    assert!(keys.iter().all(|k| now.contains_key(k)), "{now:?} {err}");
    let logs_w = now[&logs_key].0;
    assert_eq!(l.srv.run(&["display-message", "-p", "-t", &format!("=zygo-app:{logs_w}"), "#{window_name}"]).unwrap(), "logs");
    let ws = read(&store);
    assert_eq!((ws.phase, ws.snapshot_seq), (Phase::Up, seq));
    l.srv.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
    set(&store, |w| w.phase = Phase::Building);
    let panes = read(&store).panes;
    repair_run(&store, &mux, &l.o.zygo).0.unwrap();
    let ws = read(&store);
    assert_eq!((ws.phase, ws.panes), (Phase::Down, panes));
}

#[test] // B1, D12, D27
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn repair_after_a_failure_after_new_session() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    fs::create_dir_all(store.dir()).unwrap();
    up::testing::hook(store.dir(), "after_new_session", Some(Box::new(|| Err("injected".into()))));
    let r1 = run(&l.o);
    up::testing::hook(store.dir(), "after_new_session", None);
    // WS§6.2: the loadout line, after the session exists.
    assert_eq!((r1.0, r1.2.as_str()), (1, "zygo: app: loadout pair (--loadout); zygo loadout show pair prints it\nzygo: tmux: injected\n"));
    let ws = read(&store);
    assert_eq!(ws.phase, Phase::Building);
    assert_eq!(remain(&l, 0), "on"); // the build hold that the stopped up left
    assert_eq!(l.srv.run(&["show-options", "-qv", "-t", "=zygo-app:", "@zygo-ws"]).unwrap(), l.id);
    assert!(by_key(&l.srv).contains_key(&ws.panes[0].key));
    l.o.loadout = None;
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let now = by_key(&l.srv);
    assert!(ws.panes.iter().all(|p| now.contains_key(&p.key)), "{now:?}");
    assert_eq!(read(&store).phase, Phase::Up);
    // W7 I3: the dead `up` wrote no `tmux_socket`; repair records it, so later snapshots run
    assert_eq!(ws.tmux_socket, None);
    assert_eq!(read(&store).tmux_socket.as_deref(), Some(l.srv.socket()));
    assert_eq!(l.srv.run(&["show-environment", "-t", "=zygo-app:", "ZYGO_WORKSPACE"]).unwrap(), format!("ZYGO_WORKSPACE={}", l.id));
    let hooks = l.srv.run(&["show-hooks", "-t", "=zygo-app:"]).unwrap();
    // Each line names its hook twice (`after-new-window[0] … --event after-new-window`): count the entries.
    assert_eq!(hooks.lines().filter(|l| l.starts_with("after-new-window[")).count(), 1, "{hooks}");
    for w in by_key(&l.srv).values().map(|(w, _)| *w).collect::<BTreeSet<u32>>() {
        assert_eq!(remain(&l, w), "off", "window {w}"); // AU67 repair releases every window
    }
}

#[test] // M1, M7, AU96
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn repair_removes_panes_that_do_not_fit() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let mux = up_pair(&mut l);
    let store = l.store();
    let second = second_agents_pane(&l);
    let seq = read(&store).snapshot_seq;
    l.srv.run(&["kill-pane", "-t", &by_key(&l.srv)[&second].1]).unwrap();
    set(&store, |w| w.phase = Phase::Building);
    fail_split(store.dir(), 1);
    let (r, _, err) = repair_run(&store, &mux, &l.o.zygo);
    up::testing::hook(store.dir(), "split", None);
    r.unwrap();
    assert!(err.contains(&format!("zygo: pane {second} not built (no space)\n")), "{err}");
    let ws = read(&store);
    assert!(!ws.panes.iter().any(|p| p.key == second));
    assert_eq!(ws.snapshot_seq, seq + 1);
}

#[test] // W§8.1 step 5
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn repair_from_draining() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let mux = up_pair(&mut l);
    let store = l.store();
    set(&store, |w| w.phase = Phase::Draining);
    repair_run(&store, &mux, &l.o.zygo).0.unwrap();
    assert_eq!(read(&store).phase, Phase::Up);
    l.srv.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
    set(&store, |w| w.phase = Phase::Draining);
    repair_run(&store, &mux, &l.o.zygo).0.unwrap();
    assert_eq!(read(&store).phase, Phase::Down);
}

/// A live launcher session `sessions/<name>` (as `tests/state.rs`): a token and a held lock on `pid`.
fn live_session(p: &Paths, name: &str) -> fs::File {
    let dir = p.sessions_dir.join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("token"), "t").unwrap();
    let f = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join("pid")).unwrap();
    fs4::FileExt::try_lock(&f).unwrap();
    f
}

#[test] // AU75, W§8.1 step 5
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn repair_from_stopping() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let mux = up_pair(&mut l);
    let store = l.store();
    // session there, no live launcher: the stop is completed
    set(&store, |w| w.phase = Phase::Stopping);
    repair_run(&store, &mux, &l.o.zygo).0.unwrap();
    assert!(l.srv.run(&["has-session", "-t", "=zygo-app:"]).is_err());
    assert_eq!(read(&store).phase, Phase::Down);
    // gone
    set(&store, |w| w.phase = Phase::Stopping);
    repair_run(&store, &mux, &l.o.zygo).0.unwrap();
    assert_eq!(read(&store).phase, Phase::Down);
    // session there and a live member
    let mux = up_pair(&mut l);
    let _live = live_session(&l.o.paths, "01LIVE");
    let agent = read(&store).panes[0].key.clone();
    let mut z = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
    z.clean_stop = true;
    z.closed_units = vec!["u2".into()];
    z.saved_for = Some("01OLD".into());
    let (a2, z2) = (agent.clone(), z.clone());
    set(&store, move |w| {
        w.phase = Phase::Stopping;
        // the restore made this pane a shell and deleted its record (Round 2 M4); the live member is written here
        let m = w.members.entry(a2.clone()).or_insert_with(|| MemberRecord::new("claude-code".parse::<Agent>().unwrap()));
        m.zygo_session = Some("01LIVE".into());
        m.clean_stop = true;
        m.closed_units = vec!["u1".into()];
        m.interrupted = vec![Subagent { agent_id: "a".into(), agent_type: "t".into(), ..Subagent::default() }];
        m.saved_for = Some("01LIVE".into());
        w.members.insert("kzzzzzzzz".into(), z2.clone());
    });
    repair_run(&store, &mux, &l.o.zygo).0.unwrap();
    let ws = read(&store);
    assert_eq!(ws.phase, Phase::Up);
    let m = &ws.members[&agent];
    assert!(!m.clean_stop && m.closed_units.is_empty() && m.interrupted.is_empty());
    assert_eq!(m.saved_for, None);
    assert_eq!(ws.members["kzzzzzzzz"], z);
    l.srv.run(&["has-session", "-t", "=zygo-app:"]).unwrap();
}

#[test] // AU87, AU63, B1, D20
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn repair_refusals() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let mux = up_pair(&mut l);
    let store = l.store();
    let agent = read(&store).panes[0].key.clone();
    // Building, the session gone, a live member
    l.srv.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
    let live_file = live_session(&l.o.paths, "01LIVE");
    let a2 = agent.clone();
    set(&store, move |w| {
        w.phase = Phase::Building;
        w.members.get_mut(&a2).unwrap().zygo_session = Some("01LIVE".into());
    });
    let e = repair_run(&store, &mux, &l.o.zygo).0.unwrap_err();
    assert!(format!("{e:#}").contains("has live agents (pane "), "{e:#}");
    assert_eq!(read(&store).phase, Phase::Building);
    drop(live_file);
    // a session without our `@zygo-ws` is never adopted
    l.srv.run(&["new-session", "-d", "-s", "zygo-app", "sleep", "600"]).unwrap();
    for phase in [Phase::Building, Phase::Stopping] {
        for value in [None, Some(OTHER_ID)] {
            match value {
                None => l.srv.run(&["set-option", "-u", "-t", "=zygo-app:", "@zygo-ws"]).map(|_| ()).unwrap(),
                Some(v) => l.srv.run(&["set-option", "-t", "=zygo-app:", "@zygo-ws", v]).map(|_| ()).unwrap(),
            }
            set(&store, |w| w.phase = phase);
            let e = repair_run(&store, &mux, &l.o.zygo).0.unwrap_err();
            assert!(format!("{e:#}").contains("does not belong"), "{e:#}");
            assert_eq!(read(&store).phase, phase);
            assert_eq!(l.srv.run(&["list-panes", "-s", "-t", "=zygo-app:", "-F", "#{pane_id}"]).unwrap().lines().count(), 1);
        }
    }
    // phases up and down: no tmux call
    let stub = script(l.t.path(), "logtmux", &format!("echo \"$*\" >> '{}'", l.t.path().join("stub.log").display()));
    let quiet = Tmux::new(stub, None);
    for phase in [Phase::Up, Phase::Down] {
        set(&store, |w| w.phase = phase);
        let before = raw(&store);
        repair_run(&store, &quiet, &l.o.zygo).0.unwrap();
        assert_eq!(raw(&store), before);
    }
    assert!(!l.t.path().join("stub.log").exists());
}

// ---- Round 2 ----

/// A tmux wrapper that runs the real tmux only for a call with `-S` (or `-V`); every other call gets "no server", so
/// no call can reach the default tmux server.
fn socket_only_tmux(dir: &Path, real: &Path) -> PathBuf {
    let body = format!(
        "for a in \"$@\"; do case \"$a\" in -S|-V) exec '{}' -f /dev/null \"$@\";; esac; done\n\
         echo 'no server running on /tmp/zygo-none/s' >&2\nexit 1",
        real.display()
    );
    script(dir, "stmux", &body)
}

fn agent_was_built(l: &Live, ws: &Workspace) {
    assert_eq!(
        ws.panes.iter().map(|p| p.kind).collect::<Vec<_>>(),
        [PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), PaneKind::Shell, PaneKind::Shell]
    );
    assert_eq!(ws.members[&ws.panes[0].key].state, MemberState::Running);
    let starts = start_commands(&l.srv);
    assert!(!starts[&ws.panes[0].key].ends_with("--shell"), "{starts:?}");
}

#[test] // Round 2 B1: a failed first `up` leaves no plan behind
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn failed_first_up_leaves_no_plan_and_the_next_up_builds_the_loadout() {
    let _g = serial();
    let Some(real) = require_tmux() else { return };
    let mut l = live("0");
    let folder = tempfile::Builder::new().prefix("zygo-w7$").tempdir_in("/tmp").unwrap();
    fs::set_permissions(folder.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let wrapper = l.o.tmux.clone();
    // FIX-30 F-1: the `$` socket comes through `TMUX_TMPDIR` (W§18 #15); a `$TMUX` socket is refused at step 6.
    l.o.tmux = tmpdir_tmux(l.t.path(), &real, folder.path());
    l.o.tmux_env = None;
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    let (code, _, err) = run(&l.o);
    let _ = Command::new(&real).arg("-S").arg(tmpdir_socket(folder.path())).arg("kill-server").output();
    assert_eq!(code, 2, "{err}");
    let ws = read(&l.store());
    assert_eq!((ws.phase, ws.tmux_socket.clone()), (Phase::Down, None));
    assert!(ws.windows.is_empty() && ws.panes.is_empty() && ws.members.is_empty(), "{ws:?}");
    l.o.tmux = wrapper;
    l.o.tmux_env = None;
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("no agent session id saved") && !err.contains("--loadout applies only"), "{err}");
    agent_was_built(&l, &read(&l.store()));
}

#[test] // Round 2 B1: repair from `building` to `down` when no build ever finished
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn crash_in_building_without_a_snapshot_rebuilds_the_loadout() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    fs::create_dir_all(store.dir()).unwrap();
    up::testing::hook(store.dir(), "after_new_session", Some(Box::new(|| Err("injected".into()))));
    let first = run(&l.o);
    up::testing::hook(store.dir(), "after_new_session", None);
    assert_eq!(first.0, 1, "{}", first.2);
    l.srv.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
    let ws = read(&store);
    assert_eq!((ws.phase, ws.snapshot_at, ws.panes.len()), (Phase::Building, None, 3));
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("no agent session id saved") && !err.contains("--loadout applies only"), "{err}");
    agent_was_built(&l, &read(&store));
}

#[test] // Round 2 M1: a value that ends with `;` would end a tmux command
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn trailing_semicolon_is_refused_before_the_write() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let g = gone_tmux(t);
    let refused = |o: &UpOpts, repo: &Path, value: &str| {
        let _ = fs::remove_file(t.join("tmux.log"));
        let (code, out, err) = run(o);
        assert_eq!((code, out.as_str()), (1, ""), "{err}");
        assert!(err.contains(&format!("{value:?}")) && err.contains("ends with `;`"), "{value}: {err}");
        assert!(!state_file(&state_of(o, repo)).exists());
        assert!(tmux_log(t).iter().all(|l| !l.contains("new-session")));
    };
    // a path: the main worktree, the `-c` of new-session and new-window
    let r = repo(t, "app;");
    refused(&opts(t, &r, &g, &t.join("zygo")), &r, &r.display().to_string());
    // an argument: the zygo path is the first item of each pane's argument list
    let r = repo(t, "app2");
    let z = t.join("zygo;");
    let mut o = opts(t, &r, &g, &z);
    refused(&o, &r, &z.display().to_string());
    // window names
    o.zygo = t.join("zygo");
    for name in ["a;", ";"] {
        o.config = with_loadout("w", vec![lw(Some(name), None, vec![lp("shell")])]);
        o.loadout = Some("w".into());
        refused(&o, &r, name);
    }
}

#[test] // Round 2 M2: the attach path after a repair from `building` takes the final snapshot
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn building_repair_then_attach_path_takes_a_snapshot() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let _ = up_pair(&mut l);
    let store = l.store();
    let ws = read(&store);
    let logs = format!("=zygo-app:{}", ws.windows[1].index);
    l.srv.run(&["kill-window", "-t", &logs]).unwrap();
    l.srv.run(&["new-window", "-d", "-t", &logs, "sleep", "600"]).unwrap(); // the old index is taken
    set(&store, |w| w.phase = Phase::Building);
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let ws = read(&store);
    assert_eq!(ws.phase, Phase::Up);
    let tmux_windows: std::collections::BTreeSet<u32> =
        l.srv.run(&["list-windows", "-t", "=zygo-app:", "-F", "#{window_index}"]).unwrap().lines().map(|s| s.parse().unwrap()).collect();
    assert_eq!(ws.windows.iter().map(|w| w.index).collect::<std::collections::BTreeSet<_>>(), tmux_windows);
    let keys = by_key(&l.srv);
    for p in &ws.panes {
        assert_eq!(keys[&p.key].0, p.window, "{}", p.key);
    }
}

#[test] // Round 2 M3: the server of `$TMUX` is in `tmux_socket` before `new_session`
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn the_server_of_tmux_env_is_written_before_new_session() {
    let _g = serial();
    let Some(real) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    l.o.tmux = socket_only_tmux(l.t.path(), &real);
    l.o.tmux_env = Some(OsString::from(format!("{},1,0", l.srv.socket().display())));
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    fs::create_dir_all(store.dir()).unwrap();
    up::testing::hook(store.dir(), "after_new_session", Some(Box::new(|| Err("injected".into()))));
    let first = run(&l.o);
    up::testing::hook(store.dir(), "after_new_session", None);
    // WS§6.2: the loadout line, after the session exists.
    assert_eq!((first.0, first.2.as_str()), (1, "zygo: app: loadout pair (--loadout); zygo loadout show pair prints it\nzygo: tmux: injected\n"));
    assert_eq!(read(&store).tmux_socket.as_deref(), Some(l.srv.socket()));
    // the next `up`, outside tmux, repairs on the same server
    l.o.tmux_env = None;
    l.o.loadout = None;
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let ws = read(&store);
    assert_eq!((ws.phase, ws.tmux_socket.as_deref()), (Phase::Up, Some(l.srv.socket())));
    let keys = by_key(&l.srv);
    assert!(ws.panes.iter().all(|p| keys.contains_key(&p.key)), "{keys:?}");
}

#[test] // Round 2 M4: a pane restored as a shell has no member, so its kind stays shell
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn a_pane_restored_as_a_shell_loses_its_member_and_stays_a_shell() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    saved(
        &store,
        &l.repo,
        vec![win(0, None, "tiled", 200, 50)],
        vec![pane("kaaaaaaaa", 0, 0, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &l.repo)],
        vec![("kaaaaaaaa", member("claude-code".parse::<Agent>().unwrap(), MemberState::Running, None))],
    );
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("zygo: pane kaaaaaaaa: no agent session id saved; started a shell\n"), "{err}");
    let ws = read(&store);
    assert!(!ws.members.contains_key("kaaaaaaaa"));
    assert_eq!(ws.panes[0].kind, PaneKind::Shell);
    let mux = Tmux::new(l.o.tmux.clone(), ws.tmux_socket.clone());
    let r = zygo_workspace::snapshot::run(&l.o.paths, &mux, &l.id, None, true, zygo_workspace::snapshot::OP_WAIT).unwrap();
    assert_eq!(r, zygo_workspace::snapshot::SnapshotOutcome::Written);
    assert_eq!(read(&store).panes[0].kind, PaneKind::Shell);
    l.srv.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("no agent session id saved"), "{err}");
}

#[test] // Round 2 M5: `up <name>` with a newer or an invalid state
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn preflight_by_name_refuses_a_newer_or_invalid_state() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let p = paths(t);
    let ok = version_tmux(t, "tmux34", "tmux 3.4");
    let plain = t.join("plain");
    fs::create_dir_all(&plain).unwrap();
    let r = repo(t, "app");
    // Round 3 R3-5: the folder id is the hash of `common_dir`
    let id = workspace_id(&canon(&r.join(".git")));
    let store = Store::open(&p, &id);
    let mut v = doc(&store, &r);
    v["version"] = json!(2);
    put_raw(&store, &v);
    assert_eq!(
        preflight(&p, &ok, Some("app"), &plain),
        Err(Exit { code: 1, message: "zygo: workspace state is from a newer zygo; run zygo update".into() })
    );
    let mut v = doc(&store, &r);
    v["tmux_session"] = json!("zygo-other");
    put_raw(&store, &v);
    let tg = preflight(&p, &ok, Some("app"), &plain).unwrap();
    assert_eq!((tg.id.as_str(), tg.name.as_str(), tg.main_root.clone()), (id.as_str(), "app", r.clone()));
    let Err(text) = &tg.state else { panic!("{:?}", tg.state) };
    assert!(text.contains("workspace.json") && text.contains("invalid tmux_session"), "{text}");
    // `up app` names the file and exits 1; with `--reset` the file becomes `workspace.json.bad`
    let g = gone_tmux(t);
    let mut o = opts(t, &plain, &g, &t.join("zygo"));
    o.name = Some("app".into());
    let before = raw(&store);
    let (code, out, err) = run(&o);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.starts_with("zygo: ") && err.contains("workspace.json"), "{err}");
    assert_eq!(raw(&store), before);
    assert!(!store.dir().join("workspace.json.bad").exists());
    o.reset = true;
    let (code, _, err) = run(&o);
    assert_eq!(fs::read(store.dir().join("workspace.json.bad")).unwrap(), before);
    assert_eq!(code, 1);
    assert!(err.ends_with("zygo: tmux: no server running on /tmp/zygo-none/s\n"), "{err}");
}

#[test] // FIX-17 D8, AU84: the name claim reads at most 1 MiB + 1 byte; a larger invalid state does not match by name
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn preflight_by_name_skips_an_invalid_state_over_1_mib() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let p = paths(t);
    let ok = version_tmux(t, "tmux34", "tmux 3.4");
    let plain = t.join("plain");
    fs::create_dir_all(&plain).unwrap();
    let r = repo(t, "app");
    let store = Store::open(&p, &workspace_id(&canon(&r.join(".git"))));
    // An invalid state that claims the name `app` by the rules of Round 3 R3-5, padded with spaces to `len` bytes.
    let put_padded = |len: usize| {
        let mut v = doc(&store, &r);
        v["tmux_session"] = json!("zygo-other");
        let mut b = serde_json::to_vec_pretty(&v).unwrap();
        b.resize(len, b' ');
        fs::create_dir_all(store.dir()).unwrap();
        fs::write(state_file(&store), &b).unwrap();
        b
    };
    // Exactly 1 MiB: still read, so it claims the name (the boundary).
    put_padded(1024 * 1024);
    let tg = preflight(&p, &ok, Some("app"), &plain).unwrap();
    assert!(matches!(&tg.state, Err(text) if text.contains("invalid tmux_session")), "{:?}", tg.state);
    // 2 MiB: its name is never read, so `up app` finds no workspace and changes nothing.
    let before = put_padded(2 * 1024 * 1024);
    assert_eq!(preflight(&p, &ok, Some("app"), &plain), Err(Exit { code: 1, message: "zygo: no workspace named app".into() }));
    let g = gone_tmux(t);
    let mut o = opts(t, &plain, &g, &t.join("zygo"));
    o.name = Some("app".into());
    assert_eq!(run(&o), (1, String::new(), "zygo: no workspace named app\n".to_string()));
    assert!(raw(&store) == before, "up changed the state file");
}

#[test]
// FIX-17 Round 2 F1, AU29, AU84: a state file over 1 MiB may be from a newer zygo: `up` and `up --reset` refuse
// it with exit 1 and leave it in place (no `.bad` rename)
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn up_reset_refuses_a_state_file_over_1_mib() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let r = repo(t, "app");
    let store = Store::open(&paths(t), &workspace_id(&canon(&r.join(".git"))));
    let mut bytes = serde_json::to_vec_pretty(&doc(&store, &r)).unwrap();
    bytes.resize(2 * 1024 * 1024, b' ');
    fs::create_dir_all(store.dir()).unwrap();
    fs::write(state_file(&store), &bytes).unwrap();
    let line = format!("zygo: {}: state file too large; it may be from a newer zygo, so zygo does not change it\n", state_file(&store).display());
    let g = gone_tmux(t);
    let mut o = opts(t, &r, &g, &t.join("zygo"));
    o.reset = true;
    assert_eq!(run(&o), (1, String::new(), line.clone()));
    assert!(raw(&store) == bytes, "up --reset changed the state file");
    assert!(!store.dir().join("workspace.json.bad").exists());
    o.reset = false;
    assert_eq!(run(&o), (1, String::new(), line));
    assert!(raw(&store) == bytes, "up changed the state file");
}

// ---- Round 3 ----

/// A tmux wrapper as `socket_only_tmux` whose `new-session` exits 1 with `injected`: `fail` makes no session, `make`
/// runs the real call first (the session is ours), `foreign` first makes a session `zygo-app` with no `@zygo-ws`.
fn failing_new_session(dir: &Path, real: &Path, mode: &str) -> PathBuf {
    let r = real.display();
    let body = format!(
        "sock=; prev=; for a in \"$@\"; do [ \"$prev\" = -S ] && sock=$a; prev=$a; done\n\
         case \"$*\" in *new-session*)\n\
         case {mode} in make) '{r}' -f /dev/null \"$@\" ;; foreign) '{r}' -f /dev/null -S \"$sock\" new-session -d -s zygo-app sleep 600 ;; esac\n\
         echo injected >&2; exit 1 ;;\n\
         esac\n\
         for a in \"$@\"; do case \"$a\" in -S|-V) exec '{r}' -f /dev/null \"$@\";; esac; done\n\
         echo 'no server running on /tmp/zygo-none/s' >&2\nexit 1"
    );
    script(dir, &format!("ftmux-{mode}"), &body)
}

/// `$TMUX` of a client of the private server.
fn inside(l: &Live) -> Option<OsString> {
    Some(OsString::from(format!("{},1,0", l.srv.socket().display())))
}

/// WS§6.2: a restore that stops after `new-session`: the restore line, then the error.
const RESTORED_INJECTED: &str = "zygo: app: restored the saved layout of loadout solo\nzygo: tmux: injected\n";
const AU67_OLDER: &str = "zygo: app: the state has no build plan (an older zygo wrote it); its layout and members stay";

#[test] // Round 3 R3-1: a failed `new-session` that left our session keeps `building`; the next `up` repairs it
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn new_session_error_with_our_session_keeps_building() {
    let _g = serial();
    let Some(real) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    l.o.tmux = failing_new_session(l.t.path(), &real, "make");
    l.o.tmux_env = inside(&l);
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("injected"), "{err}");
    let ws = read(&store);
    assert_eq!((ws.phase, ws.panes.len(), ws.tmux_socket.as_deref()), (Phase::Building, 3, Some(l.srv.socket())));
    assert_eq!((ws.build_plan, ws.fresh_members.len()), (Some(BuildPlan::Loadout), 1));
    assert_eq!(l.srv.run(&["show-options", "-qv", "-t", "=zygo-app:", "@zygo-ws"]).unwrap(), l.id);
    l.o.tmux = socket_only_tmux(l.t.path(), &real);
    l.o.tmux_env = None;
    l.o.loadout = None;
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let ws = read(&store);
    assert_eq!((ws.phase, ws.build_plan, ws.fresh_members.len()), (Phase::Up, None, 0));
    let keys = by_key(&l.srv);
    assert_eq!(keys.len(), 3, "{keys:?}");
    assert!(ws.panes.iter().all(|p| keys.contains_key(&p.key)), "{keys:?}");
    agent_was_built(&l, &ws);
}

#[test] // Round 3 R3-1: a failed `new-session` with no session undoes the plan; a session of another owner is AU63
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn new_session_error_without_our_session_undoes_the_plan() {
    let _g = serial();
    let Some(real) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    l.o.tmux_env = inside(&l);
    for mode in ["fail", "foreign"] {
        l.o.tmux = failing_new_session(l.t.path(), &real, mode);
        let (code, _, err) = run(&l.o);
        assert_eq!(code, 1, "{mode}: {err}");
        assert!(err.contains("injected"), "{mode}: {err}");
        let ws = read(&store);
        assert_eq!((ws.phase, ws.tmux_socket.clone(), ws.build_plan), (Phase::Down, None, None), "{mode}");
        assert!(ws.windows.is_empty() && ws.panes.is_empty() && ws.members.is_empty() && ws.fresh_members.is_empty(), "{ws:?}");
        if mode == "foreign" {
            assert!(err.contains("zygo: tmux session zygo-app does not belong to this workspace"), "{err}");
            assert_eq!(l.srv.run(&["list-panes", "-s", "-t", "=zygo-app:", "-F", "#{pane_id}"]).unwrap().lines().count(), 1);
            l.srv.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
        }
    }
    l.o.tmux = socket_only_tmux(l.t.path(), &real);
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    agent_was_built(&l, &read(&store));
}

#[test] // Round 3 R3-2: a crash in `building` after `--reset`, with `snapshot_at` set, rebuilds the loadout
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn crash_after_reset_with_a_snapshot_rebuilds_the_loadout() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let _ = up_pair(&mut l);
    let store = l.store();
    assert!(read(&store).snapshot_at.is_some());
    l.srv.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
    set(&store, |w| w.phase = Phase::Down);
    l.o.reset = true;
    l.o.loadout = Some("pair".into());
    up::testing::hook(store.dir(), "after_new_session", Some(Box::new(|| Err("injected".into()))));
    let first = run(&l.o);
    up::testing::hook(store.dir(), "after_new_session", None);
    assert_eq!(first.0, 1, "{}", first.2);
    let ws = read(&store);
    assert_eq!((ws.phase, ws.build_plan, ws.fresh_members.len()), (Phase::Building, Some(BuildPlan::Loadout), 1));
    assert!(ws.snapshot_at.is_some());
    l.srv.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
    l.o.reset = false;
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("no agent session id saved") && !err.contains("--loadout applies only"), "{err}");
    agent_was_built(&l, &read(&store));
}

#[test] // Round 3 R3-2: a restore that crashed in `building` keeps its layout, also when no snapshot was saved
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn restore_crash_keeps_the_layout() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let _ = up_pair(&mut l);
    let store = l.store();
    let agent = read(&store).panes[0].key.clone();
    set(&store, move |w| w.members.get_mut(&agent).unwrap().agent_session = Some("s-1".into()));
    // the second pass: the build finished with "final snapshot not saved", so `snapshot_at` is unset
    for snapshot_saved in [true, false] {
        let _ = l.srv.run(&["kill-session", "-t", "=zygo-app:"]);
        set(&store, |w| {
            w.phase = Phase::Down;
            if !snapshot_saved {
                w.snapshot_at = None;
            }
        });
        let before = read(&store);
        up::testing::hook(store.dir(), "after_new_session", Some(Box::new(|| Err("injected".into()))));
        let first = run(&l.o);
        up::testing::hook(store.dir(), "after_new_session", None);
        assert_eq!(first.0, 1, "{}", first.2);
        let mid = read(&store);
        assert_eq!((mid.phase, mid.build_plan, mid.fresh_members.len()), (Phase::Building, Some(BuildPlan::Restore), 0));
        l.srv.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
        let mux = up::server(&l.o.tmux, mid.tmux_socket.as_deref(), None);
        let (r, _, err) = repair_run(&store, &mux, &l.o.zygo);
        r.unwrap();
        let after = read(&store);
        assert_eq!((after.phase, after.build_plan), (Phase::Down, None), "{err}");
        assert_eq!((&after.windows, &after.panes), (&before.windows, &before.panes), "snapshot saved: {snapshot_saved}");
        let ids = |w: &Workspace| w.members.iter().map(|(k, m)| (k.clone(), m.agent_session.clone())).collect::<Vec<_>>();
        assert_eq!(ids(&after), ids(&before));
    }
}

#[test] // Round 3 R3-3, R3-4: the repair deletes only `fresh_members` with no agent session id; an older state keeps all
#[ignore = "timing: stand-in tmux under the fixed 2 s tmux bound"]
fn repair_deletes_only_fresh_members_without_an_id() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let r = repo(t, "app");
    let g = gone_tmux(t);
    let o = opts(t, &r, &g, &t.join("zygo"));
    let store = state_of(&o, &r);
    let mut with_pending = member("claude-code".parse::<Agent>().unwrap(), MemberState::Running, None);
    with_pending.pending = Some(Pending { zygo_session: "01DEAD".into(), agent_session: Some("p-1".into()), started_at: 1, ..Pending::default() });
    let older = member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, None);
    let panes = vec![
        pane("kaaaaaaaa", 0, 0, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &r),
        pane("kbbbbbbbb", 0, 1, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &r),
        pane("kcccccccc", 0, 2, PaneKind::Shell, &r),
    ];
    saved(
        &store,
        &r,
        vec![win(0, None, "tiled", 200, 50)],
        panes.clone(),
        vec![
            ("kaaaaaaaa", member("claude-code".parse::<Agent>().unwrap(), MemberState::Running, None)),
            ("kbbbbbbbb", with_pending.clone()),
            ("kdddddddd", older.clone()),
        ],
    );
    set(&store, |w| {
        w.phase = Phase::Building;
        w.build_plan = Some(BuildPlan::Loadout);
        w.fresh_members = vec!["kaaaaaaaa".into(), "kbbbbbbbb".into()];
    });
    let seq = read(&store).snapshot_seq;
    let quiet = Tmux::new(g.clone(), None);
    let (res, _, err) = repair_run(&store, &quiet, &o.zygo);
    res.unwrap();
    let ws = read(&store);
    assert_eq!((ws.phase, ws.build_plan, ws.snapshot_seq), (Phase::Down, None, seq + 1), "{err}");
    assert!(ws.windows.is_empty() && ws.panes.is_empty() && ws.fresh_members.is_empty(), "{ws:?}");
    assert_eq!(ws.members.keys().map(String::as_str).collect::<Vec<_>>(), ["kbbbbbbbb", "kdddddddd"]);
    assert_eq!((&ws.members["kbbbbbbbb"], &ws.members["kdddddddd"]), (&with_pending, &older));
    // a state of an older zygo (no build plan): everything stays, and one line says so
    set(&store, |w| {
        w.phase = Phase::Building;
        w.panes = panes.clone();
    });
    let before = read(&store);
    let (res, _, err) = repair_run(&store, &quiet, &o.zygo);
    res.unwrap();
    assert_eq!(err, format!("{AU67_OLDER}\n"));
    let ws = read(&store);
    assert_eq!((ws.phase, &ws.panes, &ws.members, ws.snapshot_seq), (Phase::Down, &before.panes, &before.members, before.snapshot_seq));
}

#[test] // Round 3 R3-4: a restore deletes only a bare member record; a failed restore puts back what it deleted
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn restore_forgets_only_bare_members_and_undo_puts_them_back() {
    let _g = serial();
    let Some(real) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    let mut pend = member("claude-code".parse::<Agent>().unwrap(), MemberState::Running, None);
    pend.pending = Some(Pending { zygo_session: "01DEAD".into(), agent_session: Some("p-1".into()), started_at: 1, ..Pending::default() });
    let mut start = member("claude-code".parse::<Agent>().unwrap(), MemberState::Running, None);
    start.pending = Some(Pending { zygo_session: "01DEAD2".into(), agent_session: None, started_at: 2, ..Pending::default() });
    let mut bare = member("claude-code".parse::<Agent>().unwrap(), MemberState::Running, None);
    bare.launch.profile = Some("fast".into());
    bare.dropped_flags = vec!["--agents".into()];
    saved(
        &store,
        &l.repo,
        vec![win(0, None, "tiled", 200, 50)],
        vec![
            pane("kaaaaaaaa", 0, 0, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &l.repo),
            pane("kbbbbbbbb", 0, 1, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &l.repo),
            pane("kcccccccc", 0, 2, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &l.repo),
        ],
        vec![("kaaaaaaaa", bare.clone()), ("kbbbbbbbb", pend.clone()), ("kcccccccc", start.clone())],
    );
    let sock = l.srv.socket().to_path_buf();
    set(&store, move |w| w.tmux_socket = Some(sock.clone()));
    // a restore whose new-session fails: the undo puts back the bare record with all its fields
    let mut o = l.o.clone();
    o.tmux = failing_new_session(l.t.path(), &real, "fail");
    let (code, _, err) = run(&o);
    assert_eq!(code, 1, "{err}");
    let ws = read(&store);
    assert_eq!((ws.phase, ws.build_plan, ws.panes.len()), (Phase::Down, None, 3));
    assert_eq!((&ws.members["kaaaaaaaa"], &ws.members["kbbbbbbbb"], &ws.members["kcccccccc"]), (&bare, &pend, &start));
    // the restore: only the bare record goes
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let ws = read(&store);
    assert!(!ws.members.contains_key("kaaaaaaaa"), "{err}");
    assert_eq!((&ws.members["kbbbbbbbb"], &ws.members["kcccccccc"]), (&pend, &start));
}

#[test] // Round 3 R3-5: an invalid state matches a name only with a valid name, absolute paths and its own hash
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn preflight_by_name_matches_an_invalid_state_only_by_its_rules() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let p = paths(t);
    let ok = version_tmux(t, "tmux34", "tmux 3.4");
    let plain = t.join("plain");
    fs::create_dir_all(&plain).unwrap();
    let (r, r2) = (repo(t, "app"), repo(t, "app2"));
    let store = Store::open(&p, &workspace_id(&canon(&r.join(".git"))));
    let s2 = Store::open(&p, &workspace_id(&canon(&r2.join(".git"))));
    let invalid = |store: &Store, repo: &Path| {
        let mut v = doc(store, repo);
        v["tmux_session"] = json!("zygo-other");
        v
    };
    let none = |name: &str| {
        let e = preflight(&p, &ok, Some(name), &plain).unwrap_err();
        assert_eq!(e.code, 1);
        assert!(e.message.starts_with("zygo: no workspace named "), "{name}: {}", e.message);
    };
    // missing, empty or relative paths
    for (k, value) in [("common_dir", None), ("main_root", None), ("common_dir", Some("")), ("main_root", Some("rel/app"))] {
        let mut v = invalid(&store, &r);
        match value {
            None => drop(v.as_object_mut().unwrap().remove(k)),
            Some(s) => v[k] = json!(s),
        }
        put_raw(&store, &v);
        none("app");
    }
    // a name that is not valid
    let mut v = invalid(&store, &r);
    v["name"] = json!("App!");
    put_raw(&store, &v);
    none("App!");
    // a folder that is not the hash of `common_dir`
    fs::remove_dir_all(store.dir()).unwrap();
    let other = Store::open(&p, OTHER_ID);
    put_raw(&other, &invalid(&other, &r));
    none("app");
    fs::remove_dir_all(other.dir()).unwrap();
    // two claimants of one name
    put_raw(&store, &invalid(&store, &r));
    put_raw(&s2, &invalid(&s2, &r2));
    let e = preflight(&p, &ok, Some("app"), &plain).unwrap_err();
    assert_eq!(e.code, 1);
    for s in [&store, &s2] {
        assert!(e.message.contains(&state_file(s).display().to_string()), "{}", e.message);
    }
}

#[test] // Round 3 R3-6: layouts are checked too, before every write of this run, also before the `.bad` rename
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn trailing_semicolon_in_a_layout_and_before_the_bad_rename() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let g = gone_tmux(t);
    let r = repo(t, "app");
    let mut o = opts(t, &r, &g, &t.join("zygo"));
    o.config = with_loadout("w", vec![lw(None, Some("tiled;"), vec![lp("shell")])]);
    o.loadout = Some("w".into());
    let store = state_of(&o, &r);
    let refused = |o: &UpOpts, value: &str, tail: &str| {
        let (code, out, err) = run(o);
        assert_eq!((code, out.as_str()), (1, ""), "{err}");
        assert!(
            err.contains(&format!("{value:?}")) && err.ends_with(&format!("ends with `;`, which tmux reads as the end of a command; {tail}\n")),
            "{err}"
        );
    };
    // a loadout layout
    refused(&o, "tiled;", "nothing was written");
    assert!(!state_file(&store).exists());
    // a saved layout
    saved(&store, &r, vec![win(0, None, "even;", 200, 50)], vec![pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &r)], vec![]);
    o.loadout = None;
    let before = raw(&store);
    refused(&o, "even;", "nothing was written");
    assert_eq!(raw(&store), before);
    // `--reset` on a state that fails AU84: no `.bad` file, the state as it was
    let mut v = doc(&store, &r);
    v["tmux_session"] = json!("zygo-other");
    put_raw(&store, &v);
    let before = raw(&store);
    o.reset = true;
    o.loadout = Some("w".into());
    refused(&o, "tiled;", "nothing was written");
    assert!(!store.dir().join("workspace.json.bad").exists());
    assert_eq!(raw(&store), before);
    // after the step 5 repair wrote: "nothing of this plan was written"
    fs::remove_file(state_file(&store)).unwrap();
    o.reset = false;
    saved(&store, &r, vec![], vec![], vec![]);
    set(&store, |w| w.phase = Phase::Draining);
    refused(&o, "tiled;", "nothing of this plan was written");
    assert_eq!(read(&store).phase, Phase::Down);
}

#[test] // Round 3 R3-7: an undo whose write fails says so
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn failed_undo_write_is_reported() {
    let _g = serial();
    let Some(real) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    l.o.tmux = failing_new_session(l.t.path(), &real, "fail");
    l.o.tmux_env = inside(&l);
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    fs::create_dir_all(store.dir()).unwrap();
    let file = state_file(&store);
    up::testing::hook(store.dir(), "before_undo", Some(Box::new(move || fs::write(&file, b"{").map_err(|e| e.to_string()))));
    let (code, _, err) = run(&l.o);
    up::testing::hook(store.dir(), "before_undo", None);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("\nzygo: state not cleaned: ") || err.starts_with("zygo: state not cleaned: "), "{err}");
    assert_eq!(raw(&store), b"{");
}

#[test] // Round 3 R3-8: a socket that another writer set before step 8 stays after the undo
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn undo_keeps_a_socket_that_another_writer_set() {
    let _g = serial();
    let Some(real) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    saved(&store, &l.repo, vec![], vec![], vec![]);
    let folder = tempfile::Builder::new().prefix("zygo-w7r3").tempdir_in("/tmp").unwrap();
    fs::set_permissions(folder.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let x = folder.path().join("s");
    l.o.tmux = failing_new_session(l.t.path(), &real, "fail");
    l.o.tmux_env = inside(&l);
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    let (s2, x2) = (store.clone(), x.clone());
    up::testing::hook(
        store.dir(),
        "before_plan_write",
        Some(Box::new(move || {
            s2.update(S5, &mut |w| {
                w.tmux_socket = Some(x2.clone());
                Ok(())
            })
            .map(|_| ())
            .map_err(|e| e.to_string())
        })),
    );
    let (code, _, err) = run(&l.o);
    up::testing::hook(store.dir(), "before_plan_write", None);
    assert_eq!(code, 1, "{err}");
    let ws = read(&store);
    assert_eq!((ws.phase, ws.tmux_socket.as_deref()), (Phase::Down, Some(x.as_path())), "{err}");
}

#[test] // M5 round 2 finding 1 (FIX-28 folded), W§8.1 step 9: the first pane starts with `ZYGO_WORKSPACE`; the server does not
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn first_pane_of_a_new_session_gets_zygo_workspace_in_session_scope_only() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    // A zygo stand-in whose `ws run` writes its process environment to `<envs>/<key>.env` (complete when it exists).
    let envs = l.t.path().join("envs");
    let body = format!(
        "if [ \"$1\" = ws ] && [ \"$2\" = run ]; then\nmkdir -p '{d}'\nenv > '{d}'/\"$6\".tmp\nmv '{d}'/\"$6\".tmp '{d}'/\"$6\".env\nexec sleep 600\nfi\nexit 0",
        d = envs.display()
    );
    l.o.zygo = script(l.t.path(), "zygo-env", &body);
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let ws = read(&l.store());
    let first = envs.join(format!("{}.env", ws.panes[0].key));
    assert!(wait_for(S5 * 2, || first.exists()), "no environment from the first pane");
    let env = fs::read_to_string(&first).unwrap();
    assert!(env.lines().any(|x| x == format!("ZYGO_WORKSPACE={}", l.id)), "{env}");
    // This `up` started the server, which copied the client environment into its global environment.
    let global = l.srv.run(&["show-environment", "-g"]).unwrap();
    assert!(!global.lines().any(|x| x.starts_with("ZYGO_WORKSPACE")), "{global}");
}

// ---- FIX-29: panes that exit at once during the build ----

/// FIX-29: a zygo stand-in whose `ws run` runs `body` at once; every other call exits 0.
fn ws_run_does(l: &Live, name: &str, body: &str) -> PathBuf {
    script(l.t.path(), name, &format!("if [ \"$1\" = ws ] && [ \"$2\" = run ]; then {body}; fi\nexit 0"))
}

/// FIX-29: true when `zygo-app` has `n` panes and all are dead, or when the session or its server is gone (the
/// defect: then there is nothing to wait for).
fn all_dead(wrapper: &Path, n: usize) -> bool {
    let out = Command::new(wrapper).args(["list-panes", "-s", "-t", "=zygo-app:", "-F", "#{pane_dead}"]).output().unwrap();
    if !out.status.success() {
        return true;
    }
    let s = String::from_utf8_lossy(&out.stdout).into_owned();
    let v: Vec<&str> = s.lines().collect();
    v.len() == n && v.iter().all(|x| *x == "1")
}

type Hook = Box<dyn Fn() -> Result<(), String> + Send + Sync>;

/// FIX-29: hooks that make the panes exit before `up` goes on: at `after_new_session` the first pane, at
/// `before_final_snapshot` all `n` panes (each wait at most 5 s). `None` clears both.
fn wait_for_dead_panes(dir: &Path, wrapper: Option<&Path>, n: usize) {
    let (a, b) = match wrapper {
        Some(w) => {
            let (w1, w2) = (w.to_path_buf(), w.to_path_buf());
            let a: Hook = Box::new(move || {
                assert!(wait_for(S5, || all_dead(&w1, 1)), "after_new_session: the first pane did not die within 5 s");
                Ok(())
            });
            let b: Hook = Box::new(move || {
                assert!(wait_for(S5, || all_dead(&w2, n)), "before_final_snapshot: the {n} panes did not all die within 5 s");
                Ok(())
            });
            (Some(a), Some(b))
        }
        None => (None, None),
    };
    up::testing::hook(dir, "after_new_session", a);
    up::testing::hook(dir, "before_final_snapshot", b);
}

/// FIX-29: the line of a pane that exited while held; `how` is `exit <n>` or `no exit status`.
fn exited(key: &str, how: &str, socket: &Path, pane: &str) -> String {
    format!("zygo: pane {key} exited during up ({how}); its dead pane stays: tmux -S '{}' respawn-pane -t {pane} starts it again\n", socket.display())
}

/// FIX-29: `remain-on-exit` of window `w` of `zygo-app`.
fn remain(l: &Live, w: u32) -> String {
    l.srv.run(&["show-options", "-wv", "-t", &format!("=zygo-app:{w}"), "remain-on-exit"]).unwrap()
}

#[test] // FIX-29, W§8.1 steps 9-12, AU68, W-C3: panes whose command exits at once stay as dead panes; one line each
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn restored_panes_that_exit_at_once_stay_dead_and_are_reported() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    saved(
        &store,
        &l.repo.clone(),
        vec![win(0, Some("one"), "tiled", 120, 40), win(1, Some("two"), "tiled", 120, 40)],
        vec![
            pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &l.repo),
            pane("kbbbbbbbb", 0, 1, PaneKind::Shell, &l.wt),
            pane("kcccccccc", 1, 0, PaneKind::Shell, &l.wt),
        ],
        vec![],
    );
    l.o.zygo = ws_run_does(&l, "zygo-exits", "exit 3");
    l.srv.run(&["new-session", "-d", "-s", "base", "sleep", "600"]).unwrap();
    let g0 = globals(&l.srv);
    wait_for_dead_panes(store.dir(), Some(l.srv.wrapper()), 3);
    let t0 = Instant::now();
    let (code, out, err) = run(&l.o);
    let took = t0.elapsed();
    wait_for_dead_panes(store.dir(), None, 0);
    // The test bound proves no hang; the product has no time limit.
    assert!(took < Duration::from_secs(30), "up took {took:?}");
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert!(!err.contains("zygo: tmux:"), "{err}");
    let sock = read(&store).tmux_socket.unwrap();
    assert_eq!(sock, l.srv.socket());
    let ids = by_key(&l.srv);
    assert_eq!(ids.keys().cloned().collect::<Vec<_>>(), ["kaaaaaaaa", "kbbbbbbbb", "kcccccccc"]);
    for (k, (_, id)) in &ids {
        assert_eq!(err.matches(&exited(k, "exit 3", &sock, id)).count(), 1, "{err}");
    }
    assert_eq!(
        l.srv.run(&["list-panes", "-s", "-t", "=zygo-app:", "-F", "#{@zygo-pane} #{pane_dead} #{pane_dead_status}"]).unwrap(),
        "kaaaaaaaa 1 3\nkbbbbbbbb 1 3\nkcccccccc 1 3"
    );
    assert_eq!((remain(&l, 0), remain(&l, 1)), ("off".to_string(), "off".to_string()));
    assert_eq!(globals(&l.srv), g0);
    let ws = read(&store);
    assert_eq!((ws.phase, ws.down_all, ws.build_plan, ws.fresh_members.len()), (Phase::Up, false, None, 0));
    assert_eq!(ws.windows.iter().map(|w| w.name.clone()).collect::<Vec<_>>(), [Some("one".to_string()), Some("two".to_string())]);
    assert_eq!(
        ws.panes.iter().map(|p| (p.key.clone(), p.cwd.clone())).collect::<Vec<_>>(),
        [("kaaaaaaaa".to_string(), l.repo.clone()), ("kbbbbbbbb".to_string(), l.wt.clone()), ("kcccccccc".to_string(), l.wt.clone())]
    );
}

#[test] // FIX-29 reproduction (M5 implementer): up --all after a server death, panes whose command exits at once
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn up_all_after_a_server_death_reports_panes_that_exit_at_once() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    up_pair(&mut l);
    let store = l.store();
    let before = read(&store);
    let keys: Vec<String> = before.panes.iter().map(|p| p.key.clone()).collect();
    let cwds: Vec<PathBuf> = before.panes.iter().map(|p| p.cwd.clone()).collect();
    assert_eq!(keys.len(), 3);
    // There is no `base` session, so the server ends with the workspace session, as in the reproduction.
    l.srv.kill_server();
    l.o.zygo = ws_run_does(&l, "zygo-exits", "exit 3");
    wait_for_dead_panes(store.dir(), Some(l.srv.wrapper()), 3);
    let (mut o, mut e) = (Vec::new(), Vec::new());
    let code = up::testing::run_all_with(&l.o, &mut o, &mut e);
    wait_for_dead_panes(store.dir(), None, 0);
    let (out, err) = (text(o), text(e));
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert!(!err.contains("zygo: tmux:") && !err.contains("skipped"), "{err}");
    let sock = read(&store).tmux_socket.unwrap();
    let ids = by_key(&l.srv);
    for k in &keys {
        assert_eq!(err.matches(&exited(k, "exit 3", &sock, &ids[k].1)).count(), 1, "{err}");
    }
    let ws = read(&store);
    assert_eq!(ws.phase, Phase::Up);
    assert_eq!(ws.panes.iter().map(|p| p.key.clone()).collect::<Vec<_>>(), keys);
    assert_eq!(ws.panes.iter().map(|p| p.cwd.clone()).collect::<Vec<_>>(), cwds);
}

#[test] // FIX-29 (review item 7b): a pane ended by a signal has no exit status
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn a_pane_ended_by_a_signal_is_reported_with_no_exit_status() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    saved(&store, &l.repo.clone(), vec![win(0, None, "tiled", 120, 40)], vec![pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &l.repo)], vec![]);
    l.o.zygo = ws_run_does(&l, "zygo-killed", "kill -9 $$");
    wait_for_dead_panes(store.dir(), Some(l.srv.wrapper()), 1);
    let (code, out, err) = run(&l.o);
    wait_for_dead_panes(store.dir(), None, 0);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    let sock = read(&store).tmux_socket.unwrap();
    let ids = by_key(&l.srv);
    assert_eq!(err.matches(&exited("kaaaaaaaa", "no exit status", &sock, &ids["kaaaaaaaa"].1)).count(), 1, "{err}");
}

#[test] // FIX-29 (review items 2, 7c): a release failure is one line; up goes on and keeps its exit code
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn a_failed_release_is_reported_and_up_goes_on() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    fs::create_dir_all(store.dir()).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    up::testing::hook(
        store.dir(),
        "release",
        Some(Box::new(move || if c.fetch_add(1, Ordering::SeqCst) == 0 { Err("injected".into()) } else { Ok(()) })),
    );
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    let (code, out, err) = run(&l.o);
    up::testing::hook(store.dir(), "release", None);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    // Both windows were tried: there was no early return.
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(err.matches("zygo: app: could not release the build hold of window 0: injected\n").count(), 1, "{err}");
    assert_eq!((remain(&l, 0), remain(&l, 1)), ("on".to_string(), "off".to_string()));
    assert_eq!(read(&store).phase, Phase::Up);
    // Diff review round 2, finding 3 (W§8.1 step 6, AU68): the next `up` attaches to the live session and first ends
    // the hold that the failed release left.
    l.o.loadout = None;
    let (code2, _, err2) = run(&l.o);
    assert_eq!(code2, 0, "{err2}");
    assert!(!err2.contains("could not release"), "{err2}");
    assert_eq!((remain(&l, 0), remain(&l, 1)), ("off".to_string(), "off".to_string()));
}

#[test] // FIX-29 (review item 8), AU67: a repair prints the line of a pane that died during the hold
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn repair_reports_a_pane_that_died_during_the_hold() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    let normal = l.o.zygo.clone();
    saved(
        &store,
        &l.repo.clone(),
        vec![win(0, Some("one"), "tiled", 120, 40)],
        vec![pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &l.repo), pane("kbbbbbbbb", 0, 1, PaneKind::Shell, &l.wt)],
        vec![],
    );
    l.o.zygo = ws_run_does(&l, "zygo-exits", "exit 3");
    let w = l.srv.wrapper().to_path_buf();
    up::testing::hook(
        store.dir(),
        "after_new_session",
        Some(Box::new(move || {
            assert!(wait_for(S5, || all_dead(&w, 1)), "after_new_session: the first pane did not die within 5 s");
            Err("injected".into())
        })),
    );
    let r1 = run(&l.o);
    up::testing::hook(store.dir(), "after_new_session", None);
    assert_eq!((r1.0, r1.2.as_str()), (1, RESTORED_INJECTED));
    assert_eq!(read(&store).phase, Phase::Building);
    assert_eq!(remain(&l, 0), "on");
    l.o.zygo = normal;
    let (code, out, err) = run(&l.o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    let sock = read(&store).tmux_socket.unwrap();
    let ids = by_key(&l.srv);
    assert_eq!(err.matches(&exited("kaaaaaaaa", "exit 3", &sock, &ids["kaaaaaaaa"].1)).count(), 1, "{err}");
    // `kbbbbbbbb` was built alive by the repair.
    assert_eq!(err.matches("exited during up").count(), 1, "{err}");
    assert_eq!(remain(&l, 0), "off");
    assert_eq!(read(&store).phase, Phase::Up);
}

/// FIX-29 round 2: the number of dead panes of `zygo-app`; 0 when the session or its server is gone.
fn dead_count(wrapper: &Path) -> usize {
    let out = Command::new(wrapper).args(["list-panes", "-s", "-t", "=zygo-app:", "-F", "#{pane_dead}"]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).lines().filter(|x| *x == "1").count()
}

#[test] // FIX-29 diff review round 2, finding 1, AU67: a repair builds with the hold; a pane it creates may exit at once
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn repair_holds_the_panes_it_creates_and_reports_them() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    saved(
        &store,
        &l.repo.clone(),
        vec![win(0, Some("one"), "tiled", 120, 40), win(1, Some("two"), "tiled", 120, 40)],
        vec![
            pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &l.repo),
            pane("kbbbbbbbb", 0, 1, PaneKind::Shell, &l.wt),
            pane("kcccccccc", 1, 0, PaneKind::Shell, &l.wt),
        ],
        vec![],
    );
    // The first `up` stops after `new-session`: only `kaaaaaaaa` exists, alive.
    up::testing::hook(store.dir(), "after_new_session", Some(Box::new(|| Err("injected".into()))));
    let r1 = run(&l.o);
    up::testing::hook(store.dir(), "after_new_session", None);
    assert_eq!((r1.0, r1.2.as_str()), (1, RESTORED_INJECTED));
    assert_eq!(read(&store).phase, Phase::Building);
    // The repair creates `kbbbbbbbb` (a split) and `kcccccccc` (a new window); both exit at once.
    let exits = ws_run_does(&l, "zygo-exits", "exit 3");
    let w = l.srv.wrapper().to_path_buf();
    up::testing::hook(
        store.dir(),
        "release",
        Some(Box::new(move || {
            assert!(wait_for(S5, || dead_count(&w) == 2), "the two repaired panes did not die within 5 s");
            Ok(())
        })),
    );
    let mux = up::server(&l.o.tmux, Some(l.srv.socket()), None);
    let (r, _, err) = repair_run(&store, &mux, &exits);
    up::testing::hook(store.dir(), "release", None);
    assert!(r.is_ok(), "repair failed: {r:?} {err}");
    assert!(!err.contains("tmux:"), "{err}");
    let ids = by_key(&l.srv);
    assert_eq!(
        ids.iter().map(|(k, (w, _))| (k.clone(), *w)).collect::<Vec<_>>(),
        [("kaaaaaaaa".to_string(), 0), ("kbbbbbbbb".to_string(), 0), ("kcccccccc".to_string(), 1)]
    );
    let sock = l.srv.socket().to_path_buf();
    for k in ["kbbbbbbbb", "kcccccccc"] {
        assert_eq!(err.matches(&exited(k, "exit 3", &sock, &ids[k].1)).count(), 1, "{err}");
    }
    assert_eq!(err.matches("exited during up").count(), 2, "{err}");
    assert_eq!(read(&store).phase, Phase::Up);
    for w in ids.values().map(|(w, _)| *w).collect::<BTreeSet<u32>>() {
        assert_eq!(remain(&l, w), "off", "window {w}");
    }
}

#[test] // FIX-29 diff review round 2, finding 4, W§8.1 step 12: a failed read of the panes is one line; up goes on
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn a_failed_dead_pane_read_is_one_line_and_up_goes_on() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    fs::create_dir_all(store.dir()).unwrap();
    up::testing::hook(store.dir(), "dead_lines", Some(Box::new(|| Err("injected".into()))));
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    let (code, out, err) = run(&l.o);
    up::testing::hook(store.dir(), "dead_lines", None);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert_eq!(err.matches("zygo: app: could not read the dead panes: injected\n").count(), 1, "{err}");
    assert_eq!(read(&store).phase, Phase::Up);
}

#[test] // FIX-29 diff review round 2, finding 4, W§8.1 step 12: a failed read of one pane is one line; the rest are read
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn a_failed_read_of_one_pane_is_one_line_and_up_goes_on() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    fs::create_dir_all(store.dir()).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    up::testing::hook(
        store.dir(),
        "dead_pane",
        Some(Box::new(move || if c.fetch_add(1, Ordering::SeqCst) == 0 { Err("injected".into()) } else { Ok(()) })),
    );
    l.o.config = pair();
    l.o.loadout = Some("pair".into());
    let (code, out, err) = run(&l.o);
    up::testing::hook(store.dir(), "dead_pane", None);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    let ws = read(&store);
    // Each of the three panes was read: there was no early return.
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(err.matches(&format!("zygo: app: could not read pane {}: injected\n", ws.panes[0].key)).count(), 1, "{err}");
    assert_eq!(err.matches("could not read pane").count(), 1, "{err}");
    assert_eq!(ws.phase, Phase::Up);
}

/// FIX-29 round 3: after `up` with `pair`, a user window with no zygo pane and `remain-on-exit on`, and window 0
/// left `on` (a hold that a failed release left); returns the user window index.
fn user_window_and_left_hold(l: &mut Live) -> u32 {
    up_pair(l);
    let w = l.srv.run(&["new-window", "-d", "-P", "-F", "#{window_index}", "-t", "=zygo-app:", "--", "sleep", "600"]).unwrap();
    let w: u32 = w.parse().unwrap();
    l.srv.run(&["set-option", "-w", "-t", &format!("=zygo-app:{w}"), "remain-on-exit", "on"]).unwrap();
    l.srv.run(&["set-option", "-w", "-t", "=zygo-app:0", "remain-on-exit", "on"]).unwrap();
    assert_eq!(l.srv.run(&["display-message", "-p", "-t", &format!("=zygo-app:{w}"), "#{@zygo-pane}"]).unwrap(), "");
    w
}

#[test] // FIX-29 diff review round 3, finding 5, AU68: the step 6 release changes only windows with a zygo pane
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn an_attaching_up_leaves_a_user_window_alone() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let user = user_window_and_left_hold(&mut l);
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("could not release"), "{err}");
    assert_eq!((remain(&l, 0), remain(&l, 1), remain(&l, user)), ("off".to_string(), "off".to_string(), "on".to_string()));
}

#[test] // FIX-29 diff review round 3, finding 6, AU68: `up --all` ends a left hold of a live session, zygo windows only
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn up_all_ends_a_left_hold_of_a_live_session() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let user = user_window_and_left_hold(&mut l);
    let (mut o, mut e) = (Vec::new(), Vec::new());
    let code = up::testing::run_all_with(&l.o, &mut o, &mut e);
    let (out, err) = (text(o), text(e));
    assert_eq!((code, out.as_str(), err.as_str()), (0, "", "zygo: up --all found no workspace to restore\n"));
    assert_eq!((remain(&l, 0), remain(&l, 1), remain(&l, user)), ("off".to_string(), "off".to_string(), "on".to_string()));
}

#[test] // FIX-29 diff review round 3, finding 7, W§8.1 step 6: a failed window read of the release is one line
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn a_failed_window_read_of_the_step_6_release_is_one_line() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    up_pair(&mut l);
    let store = l.store();
    up::testing::hook(store.dir(), "release_all", Some(Box::new(|| Err("injected".into()))));
    let (code, out, err) = run(&l.o);
    up::testing::hook(store.dir(), "release_all", None);
    assert_eq!((code, out.as_str(), err.as_str()), (0, "zygo: app is up\n", "zygo: app: could not release the build hold: injected\n"));
}

#[test] // FIX-29 diff review round 3, finding 7, W§8.1 step 6: a session that is gone at the release gives no line
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn a_gone_session_at_the_step_6_release_gives_no_line() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    up_pair(&mut l);
    let store = l.store();
    let w = l.srv.wrapper().to_path_buf();
    up::testing::hook(
        store.dir(),
        "release_all",
        Some(Box::new(move || {
            let st = Command::new(&w).args(["kill-session", "-t", "=zygo-app:"]).status().unwrap();
            assert!(st.success(), "kill-session failed");
            Ok(())
        })),
    );
    let (code, out, err) = run(&l.o);
    up::testing::hook(store.dir(), "release_all", None);
    assert!(l.srv.run(&["has-session", "-t", "=zygo-app:"]).is_err(), "the hook did not run");
    assert_eq!((code, out.as_str(), err.as_str()), (0, "zygo: app is up\n", ""));
}

#[test] // FIX-29 diff review round 3, finding 1, AU67: a repair whose split fails ends the hold of every window
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn a_repair_that_stops_in_the_middle_releases_every_window() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let ids = stopped_repair("split");
    assert_eq!(ids, [("kaaaaaaaa".to_string(), 0), ("kbbbbbbbb".to_string(), 1)]);
}

#[test] // FIX-29 diff review round 3, finding 1, AU67: a window that a failed `add_window` made is released too
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn a_repair_whose_new_window_fails_releases_that_window() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    // The window was made (held) but got no key before the error.
    let ids = stopped_repair("add_window");
    assert_eq!(ids, [("kaaaaaaaa".to_string(), 0)]);
}

/// FIX-29 round 3, finding 1: an `up` stops after `new-session` (window 0, `kaaaaaaaa`); the repair of the next `up`
/// sets the hold on window 0, makes window 1 (`kbbbbbbbb`, `kcccccccc`) with the hold, and fails at the test point
/// `point`. Asserts the one error line, `phase = building`, and windows 0 and 1 `off`; returns key → window.
fn stopped_repair(point: &'static str) -> Vec<(String, u32)> {
    let l = live("0");
    let store = l.store();
    saved(
        &store,
        &l.repo.clone(),
        vec![win(0, Some("one"), "tiled", 120, 40), win(1, Some("two"), "tiled", 120, 40)],
        vec![
            pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &l.repo),
            pane("kbbbbbbbb", 1, 0, PaneKind::Shell, &l.wt),
            pane("kcccccccc", 1, 1, PaneKind::Shell, &l.wt),
        ],
        vec![],
    );
    up::testing::hook(store.dir(), "after_new_session", Some(Box::new(|| Err("injected".into()))));
    let r1 = run(&l.o);
    up::testing::hook(store.dir(), "after_new_session", None);
    assert_eq!((r1.0, r1.2.as_str()), (1, RESTORED_INJECTED));
    up::testing::hook(store.dir(), point, Some(Box::new(|| Err("injected".into()))));
    let r2 = run(&l.o);
    up::testing::hook(store.dir(), point, None);
    assert_eq!(r2, (1, String::new(), "zygo: tmux: injected\n".to_string()), "{point}");
    let windows = l.srv.run(&["list-windows", "-t", "=zygo-app:", "-F", "#{window_index}"]).unwrap();
    assert_eq!(windows, "0\n1", "{point}");
    assert_eq!((remain(&l, 0), remain(&l, 1)), ("off".to_string(), "off".to_string()), "{point}");
    assert_eq!(read(&store).phase, Phase::Building, "{point}");
    by_key(&l.srv).into_iter().map(|(k, (w, _))| (k, w)).collect()
}

/// FIX-29 round 2, finding 2: a state in phase `building` whose saved `tmux_socket` holds `'`.
fn quoted_socket_state(t: &Path) -> (UpOpts, Store, PathBuf) {
    quoted_socket_state_in(t, Phase::Building)
}

#[test] // FIX-29 diff review round 3, findings 2-3, AU54: in phase `up`, `up` (attach) and `zygo attach` refuse the socket
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn up_and_attach_refuse_a_saved_socket_with_a_quote_in_phase_up() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let (mut o, store, sock) = quoted_socket_state_in(t, Phase::Up);
    o.no_attach = false;
    let before = raw(&store);
    assert_eq!(run(&o), (2, String::new(), format!("{AU54}\n")), "up");
    assert_eq!(tmux_log(t), ["-u -V"], "up");
    let _ = fs::remove_file(t.join("tmux.log"));
    assert_eq!(attach_run(&o, None, None), (2, String::new(), format!("{AU54}\n")), "zygo attach");
    assert_eq!(tmux_log(t), ["-u -V"], "zygo attach");
    assert_eq!(raw(&store), before);
    assert!(!sock.parent().unwrap().exists(), "the socket folder was created");
}

#[test] // FIX-29 diff review round 3, findings 2-3, AU54: `up --all` skips a state whose saved socket holds a quote
#[ignore = "timing: stand-in tmux version probe under the fixed 2 s tmux bound"]
fn up_all_skips_a_saved_socket_with_a_quote() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let (o, store, sock) = quoted_socket_state_in(t, Phase::Up);
    let before = raw(&store);
    let (mut out, mut e) = (Vec::new(), Vec::new());
    let code = up::testing::run_all_with(&o, &mut out, &mut e);
    let (out, err) = (text(out), text(e));
    assert_eq!((code, out.as_str()), (1, ""), "{err}");
    let reason = AU54.trim_start_matches("zygo: ");
    assert_eq!(err, format!("zygo: app skipped: {reason}\nzygo: up --all found no workspace to restore\n"));
    assert_eq!(tmux_log(t), ["-u -V"]);
    assert_eq!(raw(&store), before);
    assert!(!sock.parent().unwrap().exists(), "the socket folder was created");
}

/// FIX-29 round 3: a state in `phase` whose saved `tmux_socket` holds `'`.
fn quoted_socket_state_in(t: &Path, phase: Phase) -> (UpOpts, Store, PathBuf) {
    let r = repo(t, "app");
    let g = gone_tmux(t);
    let o = opts(t, &r, &g, &t.join("zygo"));
    let store = state_of(&o, &r);
    let sock = t.join("so'ck").join("s");
    saved(&store, &r, vec![win(0, None, "tiled", 200, 50)], vec![pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &r)], vec![]);
    set(&store, |ws| {
        ws.phase = phase;
        ws.tmux_socket = Some(sock.clone());
    });
    (o, store, sock)
}

#[test] // FIX-29 diff review round 2, finding 2, AU54: up refuses a saved socket with `'` before any use, as at step 9
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn up_refuses_a_saved_socket_that_holds_a_quote_before_the_repair() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let (o, store, sock) = quoted_socket_state(t);
    let before = raw(&store);
    assert_eq!(run(&o), (2, String::new(), format!("{AU54}\n")));
    assert_eq!(raw(&store), before);
    assert_eq!(tmux_log(t), ["-u -V"]);
    assert!(!sock.parent().unwrap().exists(), "the socket folder was created");
}

#[test] // FIX-29 diff review round 2, finding 2, AU54: repair itself refuses the saved socket before any tmux call
fn repair_refuses_a_saved_socket_that_holds_a_quote() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let (o, store, sock) = quoted_socket_state(t);
    let before = raw(&store);
    let mux = up::server(&o.tmux, Some(&sock), None);
    let (r, out, err) = repair_run(&store, &mux, &o.zygo);
    let e = r.unwrap_err();
    assert_eq!(e.downcast_ref::<UnsafePath>(), Some(&UnsafePath), "{e:#}");
    assert_eq!((out.as_str(), err.as_str()), ("", ""));
    assert_eq!(raw(&store), before);
    assert!(tmux_log(t).is_empty(), "{:?}", tmux_log(t));
}

#[test] // FIX-30, AU54, W§8.1 steps 5-6: no saved socket; the `$TMUX` socket with a quote is refused before its first tmux call
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn au54_up_refuses_a_tmux_env_socket_with_a_quote_before_its_first_use() {
    let _g = serial();
    // `building`: the first call on the `$TMUX` socket is the repair's session check (step 5); `down`: step 6
    for phase in [Phase::Building, Phase::Down] {
        let td = TempDir::new().unwrap();
        let t = &canon(td.path());
        let (mut o, store, sock) = quoted_socket_state_in(t, phase);
        set(&store, |ws| ws.tmux_socket = None);
        o.tmux_env = Some(OsString::from(format!("{},1,0", sock.display())));
        let before = raw(&store);
        assert_eq!(run(&o), (2, String::new(), format!("{AU54}\n")), "{phase:?}");
        assert_eq!(raw(&store), before, "{phase:?}");
        assert_eq!(tmux_log(t), ["-u -V"], "{phase:?}");
    }
}

#[test] // FIX-30, AU54: `up --all` skips a workspace whose server is the `$TMUX` socket with a quote
#[ignore = "timing: stand-in tmux version probe under the fixed 2 s tmux bound"]
fn au54_up_all_skips_a_tmux_env_socket_with_a_quote() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = &canon(td.path());
    let (mut o, store, sock) = quoted_socket_state_in(t, Phase::Up);
    set(&store, |ws| ws.tmux_socket = None);
    o.tmux_env = Some(OsString::from(format!("{},1,0", sock.display())));
    let before = raw(&store);
    let (mut out, mut e) = (Vec::new(), Vec::new());
    let code = up::testing::run_all_with(&o, &mut out, &mut e);
    let (out, err) = (text(out), text(e));
    assert_eq!((code, out.as_str()), (1, ""), "{err}");
    let reason = AU54.trim_start_matches("zygo: ");
    assert_eq!(err, format!("zygo: app skipped: {reason}\nzygo: up --all found no workspace to restore\n"));
    assert_eq!(tmux_log(t), ["-u -V"]);
    assert_eq!(raw(&store), before);
}

// ---- ML-14: unread counts (M§9) ----

#[test] // M§9, W§7.5, D23: the detached line ends with the member's unread count when it is not zero
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn mail_up_detached_line_ends_with_the_unread_count() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    saved(
        &store,
        &l.repo,
        vec![win(0, None, "tiled", 200, 50)],
        vec![pane("kaaaaaaaa", 0, 0, PaneKind::Shell, &l.repo)],
        vec![
            ("keeeeeeee", member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("c-5"))),
            ("kffffffff", member("opencode".parse::<Agent>().unwrap(), MemberState::Resumable, Some("o-6"))),
        ],
    );
    mail_to(&l.o.paths, &l.id, "keeeeeeee", 3);
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains(
        "zygo: claude-code agent session c-5 is detached (its pane was closed); resume it by hand or run zygo ws forget-pane keeeeeeee; unread 3\n"
    ), "{err}");
    assert!(
        err.contains("zygo: opencode agent session o-6 is detached (its pane was closed); resume it by hand or run zygo ws forget-pane kffffffff\n"),
        "{err}"
    );
    assert_eq!(mail_store::unread(&mail_dir(&l.o.paths, &l.id), "keeeeeeee").unwrap(), 3);
    // up reads no mail
}

#[test] // M§9: `down` does not wait for unread mail (it is durable)
#[ignore = "timing: real tmux under the fixed 2 s tmux bound"]
fn mail_down_does_not_wait_for_unread_mail() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    // The mail goes to an agent member with a pane and a member record, as M§5 sends do.
    let key = "kaaaaaaaa";
    saved(
        &store,
        &l.repo,
        vec![win(0, None, "tiled", 200, 50)],
        vec![pane(key, 0, 0, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &l.repo)],
        vec![(key, member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("c-1")))],
    );
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let ws = read(&store);
    assert_eq!(ws.phase, Phase::Up);
    assert!(
        ws.members.contains_key(key) && ws.panes.iter().any(|p| p.key == key && p.kind == PaneKind::Agent("claude-code".parse::<Agent>().unwrap())),
        "{ws:?}"
    );
    mail_to(&l.o.paths, &l.id, key, 2);
    let d = DownOpts {
        target: DownTarget::Name("app".into()),
        now: false,
        timeout: None,
        wait: false,
        cwd: l.repo.clone(),
        zygo: l.o.zygo.clone(),
        tmux: l.o.tmux.clone(),
        tmux_env: None,
        tmux_pane: None,
        zygo_session: None,
        proc_probe: same_ns,
        paths: l.o.paths.clone(),
        config: Config::default(),
    };
    let (mut o2, mut e2) = (Vec::new(), Vec::new());
    let code = down::run(&d, &mut o2, &mut e2);
    let (o2, e2) = (text(o2), text(e2));
    assert_eq!((code, o2.as_str()), (0, "zygo: app is down (0 agents saved)\n"), "{e2}");
    let ws = read(&store);
    assert_eq!(ws.phase, Phase::Down);
    assert!(ws.members.contains_key(key), "{ws:?}");
    let m = mail_dir(&l.o.paths, &l.id);
    assert_eq!(mail_store::unread(&m, key).unwrap(), 2); // kept unread
    assert_eq!(fs::read_dir(m.join(key).join("new")).unwrap().count(), 2); // still in new/
}

// ---- EN-7: `up` and `attach` with direct members (E§11 step 8) ----

/// A direct member (a member with no pane, E§5): kind `claude-code`, `state`, `zygo_session`.
fn direct(state: MemberState, zygo_session: &str) -> MemberRecord {
    let mut m = member("claude-code".parse::<Agent>().unwrap(), state, None);
    m.zygo_session = Some(zygo_session.into());
    m.direct = true;
    m
}

/// An enlisted state of the workspace of `repo` (E§5.2): name `app`, phase `down`, no socket, no pane, no loadout,
/// `auto_enlisted`, and `members`.
fn enlisted(store: &Store, repo: &Path, members: Vec<(&str, MemberRecord)>) {
    saved(store, repo, vec![], vec![], members);
    set(store, |ws| {
        ws.loadout = String::new();
        ws.auto_enlisted = true;
    });
}

/// The E§5.8 refusal line of `up` for the loadout pane name `n` that the direct record `k` has.
fn name_line(n: &str, k: &str) -> String {
    format!(
        "zygo: loadout pane name {n} is the name of session {k} of this workspace; rename it with zygo ws name {k} <new name>, or end that session, or run zygo ws forget-pane {k} when it has ended\n"
    )
}

#[test] // E§5.8 zygo up
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn enlist_up_refuses_a_loadout_name_that_a_direct_record_has() {
    let _g = serial();
    for live in [true, false] {
        let td = TempDir::new().unwrap();
        let t = td.path();
        let r = repo(t, "app");
        let g = gone_tmux(t);
        let mut o = opts(t, &r, &g, &t.join("zygo"));
        o.config = with_loadout("rev", vec![lw(None, None, vec![LoadoutPane { name: Some("review".into()), ..lp("claude-code") }])]);
        o.loadout = Some("rev".into());
        let store = state_of(&o, &r);
        let _l = live.then(|| live_session(&o.paths, "01LIVE"));
        let mut d = direct(if live { MemberState::Running } else { MemberState::Ended }, "01LIVE");
        d.name = Some("review".into());
        enlisted(&store, &r, vec![("kbbbbbbbb", d)]);
        if !live {
            mail_to(&o.paths, &store.dir().file_name().unwrap().to_string_lossy(), "kbbbbbbbb", 1);
            // the sweep keeps it
        }
        let before = read(&store).members;
        assert_eq!(run(&o), (1, String::new(), name_line("review", "kbbbbbbbb")), "live {live}");
        let ws = read(&store);
        assert_eq!((ws.members, ws.auto_enlisted, ws.phase), (before, true, Phase::Down), "live {live}");
        assert!(tmux_log(t).iter().all(|l| !l.contains("new-session")), "{:?}", tmux_log(t));
    }
}

#[test] // E§5.8 --reset: a fresh pane key never takes the key of a kept direct record
fn enlist_up_reset_keeps_direct_keys_taken() {
    let mut ws = Workspace::new("0123456789abcdef");
    ws.panes = vec![pane("kaaaaaaaa", 0, 0, PaneKind::Shell, Path::new("/srv/app"))];
    ws.members.insert("kaaaaaaaa".into(), member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("c-1")));
    ws.members.insert("kcccccccc".into(), member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("c-3")));
    ws.members.insert("kbbbbbbbb".into(), direct(MemberState::Running, "01LIVE"));
    let set = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<BTreeSet<String>>();
    assert_eq!(up::taken_keys(Some(&ws), true), set(&["kbbbbbbbb"]));
    assert_eq!(up::taken_keys(Some(&ws), false), set(&["kaaaaaaaa", "kbbbbbbbb", "kcccccccc"]));
    assert_eq!(up::taken_keys(None, true), set(&[]));
}

#[test] // E§5.6, W§8.1 step 5
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn enlist_up_repair_step_sweeps_stale_direct_records() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = td.path();
    let r = repo(t, "app");
    let g = gone_tmux(t);
    let o = opts(t, &r, &g, &t.join("zygo"));
    let store = state_of(&o, &r);
    let id = store.dir().file_name().unwrap().to_string_lossy().into_owned();
    let _l = live_session(&o.paths, "01LIVE");
    enlisted(
        &store,
        &r,
        vec![
            ("kbbbbbbbb", direct(MemberState::Running, "01LIVE")),
            ("kcccccccc", direct(MemberState::Running, "01DEADC")),
            ("kdddddddd", direct(MemberState::Running, "01DEADD")),
            ("keeeeeeee", member("claude-code".parse::<Agent>().unwrap(), MemberState::Running, None)),
        ],
    );
    let mail = mail_dir(&o.paths, &id);
    fs::create_dir_all(mail.join("kcccccccc/new")).unwrap();
    fs::create_dir_all(mail.join("keeeeeeee/new")).unwrap();
    mail_to(&o.paths, &id, "kdddddddd", 1);
    let before = read(&store).members;
    let (code, _, err) = run(&o); // the build fails at new-session; the sweep ran at step 5, before it
    assert_ne!(code, 0, "{err}");
    let ws = read(&store);
    assert!(!ws.members.contains_key("kcccccccc"), "{ws:?}");
    assert!(fs::symlink_metadata(mail.join("kcccccccc")).is_err());
    assert_eq!(ws.members["kdddddddd"].state, MemberState::Ended);
    assert_eq!(mail_store::unread(&mail, "kdddddddd").unwrap(), 1);
    assert_eq!(ws.members["kbbbbbbbb"], before["kbbbbbbbb"]);
    assert_eq!(ws.members["keeeeeeee"], before["keeeeeeee"]);
    assert!(mail.join("keeeeeeee").is_dir());
}

#[test] // E§5.6: a held `mail/lock` skips the sweep of the repair step with no line
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds, and the fixed 2 s mail/lock wait of the sweep"]
fn enlist_up_repair_step_skips_the_sweep_while_mail_lock_is_held() {
    let _g = serial();
    let mut errs = Vec::new();
    for held in [true, false] {
        let td = TempDir::new().unwrap();
        let t = td.path();
        let r = repo(t, "app");
        let g = gone_tmux(t);
        let o = opts(t, &r, &g, &t.join("zygo"));
        let store = state_of(&o, &r);
        enlisted(&store, &r, vec![("kcccccccc", direct(MemberState::Running, "01DEADC"))]); // stale, no mail
        fs::create_dir_all(store.dir().join("mail")).unwrap();
        let f = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(store.dir().join("mail/lock")).unwrap();
        // FileLock unlocks before the close (zygo-core file_lock.rs).
        let lock = held.then(|| zygo_core::file_lock::FileLock::try_lock(f, zygo_core::file_lock::Mode::Exclusive).unwrap());
        let (code, out, err) = run(&o); // the build fails at new-session; the sweep step ran before it
        drop(lock); // unlock, then close
        assert_ne!(code, 0, "{err}");
        assert_eq!(out, "");
        assert_eq!(read(&store).members.contains_key("kcccccccc"), held, "held {held}");
        errs.push(err);
    }
    // The skipped sweep adds no line. The held lock also stops the M§5 P1 prune of the undo, which reports it with its
    // own line of today; that line is the only other difference.
    let prune = "zygo: maildirs without a member record not removed: ";
    assert_eq!(errs[0].lines().filter(|l| l.starts_with(prune)).count(), 1, "{}", errs[0]);
    assert_eq!(errs[0].lines().filter(|l| !l.starts_with(prune)).collect::<Vec<_>>(), errs[1].lines().collect::<Vec<_>>());
}

#[test] // E AU8, AU87
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn enlist_up_with_a_live_direct_member_is_not_unreachable() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = td.path();
    let r = repo(t, "app");
    let g = gone_tmux(t);
    let o = opts(t, &r, &g, &t.join("zygo"));
    let store = state_of(&o, &r);
    let _l = live_session(&o.paths, "01LIVE");
    enlisted(&store, &r, vec![("kbbbbbbbb", direct(MemberState::Running, "01LIVE"))]);
    let before = read(&store).members;
    let (_, _, err) = run(&o);
    assert!(!err.contains("unreachable") && !err.contains("live agent launcher"), "{err}");
    assert!(tmux_log(t).iter().any(|l| l.contains("new-session")), "{:?}", tmux_log(t)); // step 9 was reached
    assert_eq!(read(&store).members["kbbbbbbbb"], before["kbbbbbbbb"]);
}

#[test] // E§5.8 zygo attach
#[ignore = "timing: stand-in tmux and git under the fixed 2 s tmux and 5 s git bounds"]
fn enlist_attach_to_an_enlisted_workspace_says_down() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = td.path();
    let r = repo(t, "app");
    let g = gone_tmux(t);
    let o = opts(t, &r, &g, &t.join("zygo"));
    let store = state_of(&o, &r);
    let _l = live_session(&o.paths, "01LIVE");
    enlisted(&store, &r, vec![("kbbbbbbbb", direct(MemberState::Running, "01LIVE"))]);
    let down = (1, String::new(), "zygo: app is down; run zygo up -- app\n".to_string());
    // Case 1: no socket.
    assert_eq!(attach_run(&o, None, None), down);
    assert!(tmux_log(t).iter().all(|l| !l.contains("has-session")), "{:?}", tmux_log(t));
    // Case 2: phase up with a saved socket whose server is gone: no `unreachable` line.
    let folder = t.join("sock");
    fs::create_dir_all(&folder).unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
    set(&store, |ws| {
        ws.phase = Phase::Up;
        ws.tmux_socket = Some(folder.join("s"));
    });
    assert_eq!(attach_run(&o, None, None), down);
}

#[test] // E§5.8, W§7.5
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn enlist_up_prints_no_detached_line_for_a_direct_record() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    // `kcccccccc` has a live launcher, so the sweep keeps it as it is (a direct record in state `resumable`: a
    // hand-edited or foreign file).
    let _lc = live_session(&l.o.paths, "01LIVEC");
    let mut c = direct(MemberState::Resumable, "01LIVEC");
    c.agent_session = Some("d-1".into());
    let mut d = direct(MemberState::Running, "01DEADD");
    d.agent_session = Some("d-2".into());
    saved(
        &store,
        &l.repo,
        vec![win(0, None, "tiled", 200, 50)],
        vec![pane("kaaaaaaaa", 0, 0, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &l.repo)],
        vec![
            ("kaaaaaaaa", member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("c-1"))),
            ("kbbbbbbbb", member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("p-1"))),
            ("kcccccccc", c),
            ("kdddddddd", d),
        ],
    );
    mail_to(&l.o.paths, &l.id, "kdddddddd", 1);
    let (code, _, err) = run(&l.o);
    assert_eq!(code, 0, "{err}");
    let detached: Vec<&str> = err.lines().filter(|x| x.contains("is detached")).collect();
    assert_eq!(
        detached,
        ["zygo: claude-code agent session p-1 is detached (its pane was closed); resume it by hand or run zygo ws forget-pane kbbbbbbbb"],
        "{err}"
    );
    assert!(!err.contains("kcccccccc") && !err.contains("kdddddddd"), "{err}");
}

#[test] // E§5.8, E§13 item 7
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn enlist_up_builds_the_loadout_on_an_enlisted_state_and_keeps_direct_records() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    let _lb = live_session(&l.o.paths, "01LIVE");
    enlisted(
        &store,
        &l.repo,
        vec![
            ("kbbbbbbbb", direct(MemberState::Running, "01LIVE")),
            ("kcccccccc", direct(MemberState::Running, "01DEADC")),
            ("kdddddddd", direct(MemberState::Running, "01DEADD")),
        ],
    );
    mail_to(&l.o.paths, &l.id, "kdddddddd", 1);
    let before = read(&store).members;
    let (code, out, err) = run(&l.o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    let ws = read(&store);
    assert!(!ws.panes.is_empty());
    let directs = ["kbbbbbbbb", "kcccccccc", "kdddddddd"];
    assert!(ws.panes.iter().all(|p| !directs.contains(&p.key.as_str())), "{:?}", ws.panes);
    let keys = by_key(&l.srv);
    assert_eq!(keys.keys().cloned().collect::<BTreeSet<_>>(), ws.panes.iter().map(|p| p.key.clone()).collect::<BTreeSet<_>>());
    assert!(keys.keys().all(|k| !directs.contains(&k.as_str())), "{keys:?}");
    assert_eq!(ws.members["kbbbbbbbb"], before["kbbbbbbbb"]);
    assert!(!ws.members.contains_key("kcccccccc"), "{ws:?}"); // the sweep
    assert_eq!(ws.members["kdddddddd"].state, MemberState::Ended);
}

#[test] // E AU13, E§6
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn enlist_up_removes_auto_enlisted() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    enlisted(&store, &l.repo, vec![]);
    assert!(read(&store).auto_enlisted);
    let (code, out, err) = run(&l.o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert!(!read(&store).auto_enlisted);
    let v: Value = serde_json::from_slice(&raw(&store)).unwrap();
    assert!(v.get("auto_enlisted").is_none(), "{v}");
}

#[test] // E§5.8 --reset
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn enlist_up_reset_keeps_direct_records() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let mut l = live("0");
    let store = l.store();
    let _lb = live_session(&l.o.paths, "01LIVE");
    let mut b = direct(MemberState::Running, "01LIVE");
    b.agent_session = Some("d-1".into());
    saved(
        &store,
        &l.repo,
        vec![win(0, None, "tiled", 200, 50)],
        vec![pane("kaaaaaaaa", 0, 0, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &l.repo)],
        vec![("kaaaaaaaa", member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some("p-1"))), ("kbbbbbbbb", b)],
    );
    let before = read(&store).members;
    l.o.reset = true;
    let (code, out, err) = run(&l.o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    let ws = read(&store);
    assert!(!ws.members.contains_key("kaaaaaaaa"), "{ws:?}");
    assert_eq!(ws.members["kbbbbbbbb"], before["kbbbbbbbb"]);
    assert!(err.contains("zygo: --reset drops claude-code agent session p-1 (pane kaaaaaaaa)\n"), "{err}");
    assert!(!err.contains("d-1"), "{err}");
}

#[test] // E§5.8, E§13 item 6
#[ignore = "timing: real tmux under the fixed 2 s tmux bound and the 2 s cwd wait"]
fn enlist_up_restore_keeps_direct_records_and_makes_no_pane_for_them() {
    let _g = serial();
    let Some(_) = require_tmux() else { return };
    let l = live("0");
    let store = l.store();
    let _lc = live_session(&l.o.paths, "01LIVE");
    let yolo = |s: &str| {
        let mut m = member("claude-code".parse::<Agent>().unwrap(), MemberState::Resumable, Some(s));
        m.launch.args = vec!["--dangerously-skip-permissions".into()];
        m.launch.yolo = true;
        m
    };
    saved(
        &store,
        &l.repo,
        vec![win(0, None, "tiled", 200, 50)],
        vec![
            pane("kaaaaaaaa", 0, 0, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &l.repo),
            pane("kbbbbbbbb", 0, 1, PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), &l.repo),
        ],
        vec![("kaaaaaaaa", yolo("c-1")), ("kbbbbbbbb", yolo("c-2")), ("kcccccccc", direct(MemberState::Running, "01LIVE"))],
    );
    let before = read(&store).members;
    let (code, out, err) = run(&l.o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    for line in [
        "zygo: pane kaaaaaaaa: claude-code agent session c-1 resumes with --dangerously-skip-permissions, yolo = true\n",
        "zygo: pane kbbbbbbbb: claude-code agent session c-2 resumes with --dangerously-skip-permissions, yolo = true\n",
    ] {
        assert!(err.contains(line), "{err}");
    }
    let ws = read(&store);
    assert_eq!(ws.panes.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), ["kaaaaaaaa", "kbbbbbbbb"]);
    assert_eq!(by_key(&l.srv).keys().map(String::as_str).collect::<Vec<_>>(), ["kaaaaaaaa", "kbbbbbbbb"]);
    assert!(!l.runs.join("kcccccccc.json").exists());
    assert_eq!(ws.members["kcccccccc"], before["kcccccccc"]);
}

// ---- the loadout line (WS§6.2, WS-2) ----

#[test] // WS§6.2: the loadout form names the source; the restore form has none; no `\n`
fn loadout_line_gives_the_two_forms() {
    let applied = up::loadout_line("app", "solo", Some(PlanSource::Fallback), None);
    assert_eq!(applied, "zygo: app: loadout solo (fallback); zygo loadout show solo prints it");
    let restored = up::loadout_line("app", "solo", None, None);
    assert_eq!(restored, "zygo: app: restored the saved layout of loadout solo");
    assert!(!applied.contains('\n') && !restored.contains('\n'));
}

#[test] // WS§6.2, WS-2 D-d: the restore line prints values of the state file: the names go through `esc`
fn loadout_line_escapes_state_values() {
    let restored = up::loadout_line("a\u{7}p", "so\nlo", None, None);
    assert_eq!(restored, "zygo: a\\u{07}p: restored the saved layout of loadout so\\nlo");
    let applied = up::loadout_line("app", "x\u{1b}y", Some(PlanSource::Flag), None);
    assert_eq!(applied, "zygo: app: loadout x\\u{1b}y (--loadout); zygo loadout show x\\u{1b}y prints it");
}

/// The build stand-in (WS-2 D-e): a tmux with no server that answers each call of a full `up`. `new-session` makes
/// `up-<session>` (the session exists) and `ws-<session>` (its `@zygo-ws`) in the folder `@D`; `has-session`,
/// `show-options` and `display-message` answer from them; the socket path is `@D/sock/s` (a 0700 folder);
/// `split-window` and `new-window` print a pane id and a window index; `list-panes` answers "no server", so the cwd
/// wait of step 12 ends at once; `kill-session` removes `up-<session>`; every other call exits 0.
const BUILD_BODY: &str = r##"d='@D'
printf '%s\036' "$*" >> "$d/tmux.log"
gone() { echo 'no server running on /tmp/zygo-none/s' >&2; exit 1; }
skip=; sub=; tgt=; name=; id=; prev=; last=
for a in "$@"; do
  if [ -n "$skip" ]; then
    case "$prev" in
      -t) [ -z "$tgt" ] && tgt=$a ;;
      -s) [ -z "$name" ] && name=$a ;;
    esac
    skip=
  else
    case "$a" in
      -V) echo 'tmux 3.4'; exit 0 ;;
      -S|-t|-F|-s|-c|-x|-y|-n|-e) skip=1 ;;
      -*) ;;
      *) [ -z "$sub" ] && sub=$a ;;
    esac
  fi
  [ "$prev" = @zygo-ws ] && id=$a
  prev=$a; last=$a
done
if [ "$sub" = new-session ]; then s=$name; else s=${tgt#=}; s=${s%%:*}; fi
case "$sub" in
  new-session) printf '%s' "$id" > "$d/ws-$s"; : > "$d/up-$s"; echo 0 ;;
  has-session) [ -f "$d/up-$s" ] || gone ;;
  show-options) [ -f "$d/up-$s" ] || gone; cat "$d/ws-$s" ;;
  display-message)
    [ -f "$d/up-$s" ] || gone
    case "$last" in
      '#{socket_path}') echo "$d/sock/s" ;;
      '#{pane_id}') echo '%0' ;;
      *) gone ;;
    esac ;;
  split-window) echo '%1' ;;
  new-window) echo 1 ;;
  list-panes) gone ;;
  kill-session) rm -f "$d/up-$s" ;;
esac
exit 0"##;

/// The build stand-in in the new folder `<dir>/bt`, with its 0700 socket folder.
fn build_tmux(dir: &Path) -> PathBuf {
    let d = dir.join("bt");
    fs::create_dir_all(d.join("sock")).unwrap();
    fs::set_permissions(d.join("sock"), fs::Permissions::from_mode(0o700)).unwrap();
    script(&d, "btmux", &BUILD_BODY.replace("@D", &d.display().to_string()))
}

/// The session `zygo-<name>` of the build stand-in of `t` is gone (the server stopped).
fn build_session_gone(t: &Path, name: &str) {
    fs::remove_file(t.join("bt").join(format!("up-zygo-{name}"))).unwrap();
}

/// Repository `app` in `t` and the options of an `up --no-attach` on the build stand-in.
fn build_fx(t: &Path) -> UpOpts {
    let repo = repo(t, "app");
    opts(t, &repo, &build_tmux(t), &t.join("zygo"))
}

fn count(text: &str, line: &str) -> usize {
    text.matches(line).count()
}

const SOLO_FALLBACK: &str = "zygo: app: loadout solo (fallback); zygo loadout show solo prints it\n";

#[test] // WS§13 item 5, WS-C3: a first `up` with no name prints the fallback line to stderr; stdout does not change
fn loadout_line_fallback_on_a_first_up() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = canon(td.path());
    let o = build_fx(&t);
    let (code, out, err) = run(&o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert_eq!(count(&err, SOLO_FALLBACK), 1, "{err}");
    assert!(!out.contains("loadout"), "{out}");
}

#[test] // WS§13 item 5: `--loadout pair` gives the source `--loadout`
fn loadout_line_names_the_flag() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = canon(td.path());
    let mut o = build_fx(&t);
    o.config = with_loadout("pair", vec![lw(None, None, vec![lp("shell")])]);
    o.loadout = Some("pair".into());
    let (code, out, err) = run(&o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert_eq!(count(&err, "zygo: app: loadout pair (--loadout); zygo loadout show pair prints it\n"), 1, "{err}");
}

#[test] // WS§13 item 5: a user `[workspace] default_loadout` gives the source `default_loadout`
fn loadout_line_names_default_loadout() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = canon(td.path());
    let mut o = build_fx(&t);
    o.config = with_loadout("pair", vec![lw(None, None, vec![lp("shell")])]);
    o.config.workspace.default_loadout = "pair".into();
    o.default_loadout_set = true;
    let (code, out, err) = run(&o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert_eq!(count(&err, "zygo: app: loadout pair (default_loadout); zygo loadout show pair prints it\n"), 1, "{err}");
}

#[test] // WS§13 item 6: a second `up` after the server is gone restores the saved layout and says so
fn loadout_line_restore_after_the_server_is_gone() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = canon(td.path());
    let o = build_fx(&t);
    assert_eq!(run(&o).0, 0);
    build_session_gone(&t, "app");
    let (code, out, err) = run(&o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert_eq!(count(&err, "zygo: app: restored the saved layout of loadout solo\n"), 1, "{err}");
    assert!(!err.contains("(fallback)"), "{err}");
}

#[test] // WS§13 item 6: an `up` that only attaches to the live session prints no loadout line
fn loadout_line_not_printed_on_attach() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = canon(td.path());
    let o = build_fx(&t);
    assert_eq!(run(&o).0, 0);
    let (code, out, err) = run(&o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert!(!err.contains("loadout"), "{err}");
}

#[test] // WS§6.2: `up --all` prints the line once for each workspace that it starts; stdout has only the `is up` lines
fn loadout_line_once_for_each_workspace_of_up_all() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = canon(td.path());
    let o = build_fx(&t);
    let b = opts(&t, &repo(&t, "bpp"), &o.tmux, &o.zygo);
    assert_eq!(run(&o).0, 0);
    assert_eq!(run(&b).0, 0);
    build_session_gone(&t, "app");
    build_session_gone(&t, "bpp");
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = up::testing::run_all_with(&o, &mut out, &mut err);
    let (out, err) = (text(out), text(err));
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\nzygo: bpp is up\n"), "{err}");
    for name in ["app", "bpp"] {
        assert_eq!(count(&err, &format!("zygo: {name}: restored the saved layout of loadout solo\n")), 1, "{err}");
    }
    assert!(!err.contains("(fallback)"), "{err}");
}

#[test] // WS§6.2: `up --reset` on a saved workspace applies the loadout: the loadout form, not the restore form
fn loadout_line_reset_gives_the_loadout_form() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = canon(td.path());
    let mut o = build_fx(&t);
    assert_eq!(run(&o).0, 0);
    build_session_gone(&t, "app");
    o.reset = true;
    let (code, out, err) = run(&o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert_eq!(count(&err, SOLO_FALLBACK), 1, "{err}");
    assert!(!err.contains("restored the saved layout"), "{err}");
}

/// A saved workspace `app` of the build fixture with no pane and `down_all` set: `up --all` plans its loadout.
fn no_pane_for_up_all(o: &UpOpts) {
    let store = state_of(o, &o.cwd);
    saved(&store, &o.cwd, vec![], vec![], vec![]);
    set(&store, |ws| ws.down_all = true);
}

fn up_all_run(o: &UpOpts) -> (i32, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = up::testing::run_all_with(o, &mut out, &mut err);
    (code, text(out), text(err))
}

#[test] // WS§6.2, R§10 `up --all` row: no name and no read: `solo`, the source `fallback`
fn loadout_line_up_all_with_no_pane_and_no_name_is_fallback() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = canon(td.path());
    let o = build_fx(&t);
    no_pane_for_up_all(&o);
    let (code, out, err) = up_all_run(&o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert_eq!(count(&err, SOLO_FALLBACK), 1, "{err}");
}

#[test] // WS§6.2, R§10 `up --all` row: a user default `repository` with no user table: `solo` with one line, `fallback`
fn loadout_line_up_all_default_repository_is_fallback() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = canon(td.path());
    let mut o = build_fx(&t);
    o.config.workspace.default_loadout = "repository".into();
    o.default_loadout_set = true;
    no_pane_for_up_all(&o);
    let (code, out, err) = up_all_run(&o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert_eq!(count(&err, "zygo: up --all reads no repository workspace files; using solo\n"), 1, "{err}");
    assert_eq!(count(&err, SOLO_FALLBACK), 1, "{err}");
}

#[test] // WS§6.2: `up --all` with a user default `pair`: the source `default_loadout`
fn loadout_line_up_all_default_loadout() {
    let _g = serial();
    let td = TempDir::new().unwrap();
    let t = canon(td.path());
    let mut o = build_fx(&t);
    o.config = with_loadout("pair", vec![lw(None, None, vec![lp("shell")])]);
    o.config.workspace.default_loadout = "pair".into();
    o.default_loadout_set = true;
    no_pane_for_up_all(&o);
    let (code, out, err) = up_all_run(&o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    assert_eq!(count(&err, "zygo: app: loadout pair (default_loadout); zygo loadout show pair prints it\n"), 1, "{err}");
}
