//! Auto-tmux node N4: which launches wrap themselves into tmux, and the wrap itself (auto-tmux design §4).
//!
//! The product picks tmux's default server here. Every test redirects it: the environment is cleared (no `TMUX`, no
//! `TMUX_PANE`) and `TMUX_TMPDIR` is a folder of the test, so no call reaches the operator's server.
#![cfg(unix)]
mod common;

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::workspace::{ready_exe, Guarded, Harness};
use zygo::cmd::auto_tmux::{decide_eligibility, forwarded, Eligibility, Facts};
use zygo_core::Agent;
use zygo_workspace::identity::workspace_id;
use zygo_workspace::state::{Phase, Store, Workspace};

// ---- the eligibility decision ----

fn facts() -> Facts {
    Facts {
        unix: true,
        flag: None,
        auto_tmux: true,
        stdin_tty: true,
        stdout_tty: true,
        print: false,
        zygo_session: false,
        in_tmux: false,
        tmux: Ok(()),
    }
}

#[test]
fn an_interactive_launch_outside_tmux_wraps() {
    assert_eq!(decide_eligibility(&facts()), Eligibility::Wrap);
    assert_eq!(decide_eligibility(&Facts { flag: Some(true), auto_tmux: false, ..facts() }), Eligibility::Wrap);
}

#[test]
fn the_setting_and_no_tmux_keep_the_launch_direct_and_silent() {
    assert_eq!(decide_eligibility(&Facts { auto_tmux: false, ..facts() }), Eligibility::Direct);
    assert_eq!(decide_eligibility(&Facts { flag: Some(false), tmux: Err("x".into()), ..facts() }), Eligibility::Direct);
}

#[test] // D6, D7: never wrap; an explicit `--tmux` gets one warning line
fn a_launch_that_must_stay_direct_warns_only_for_the_explicit_flag() {
    let blocked: [(&str, fn(&mut Facts)); 6] = [
        ("Windows", |f| f.unix = false),
        ("terminal", |f| f.stdin_tty = false),
        ("terminal", |f| f.stdout_tty = false),
        ("print", |f| f.print = true),
        ("ZYGO_SESSION", |f| f.zygo_session = true),
        ("already in tmux", |f| f.in_tmux = true),
    ];
    for (word, block) in blocked {
        let mut f = facts();
        block(&mut f);
        assert_eq!(decide_eligibility(&f), Eligibility::Direct, "{word}");
        // A missing tmux changes nothing for a launch that never wraps.
        f.tmux = Err("no tmux".into());
        assert_eq!(decide_eligibility(&f), Eligibility::Direct, "{word}");
        f.flag = Some(true);
        let Eligibility::Warn(line) = decide_eligibility(&f) else { panic!("{word}") };
        assert!(line.starts_with("zygo: --tmux ignored: ") && line.contains(word) && !line.contains('\n'), "{line}");
    }
}

#[test] // D10
fn an_unusable_tmux_falls_back_by_default_and_fails_with_the_flag() {
    let mut f = Facts { tmux: Err("tmux is not found".into()), ..facts() };
    assert_eq!(decide_eligibility(&f), Eligibility::Warn("zygo: tmux is not found; launching without tmux".into()));
    f.flag = Some(true);
    assert_eq!(decide_eligibility(&f), Eligibility::Fail("zygo: tmux is not found".into()));
}

#[test]
fn the_window_command_drops_the_tmux_flags_of_zygo_only() {
    let os = |v: &[&str]| v.iter().map(OsString::from).collect::<Vec<_>>();
    let got = forwarded(os(&["claude", "--tmux", "--name", "a", "--no-tmux", "--", "--tmux", "a;", ";"]));
    // tmux reads a final `;` as a command separator, so each one gets a `\`.
    assert_eq!(got, os(&["claude", "--name", "a", "--", "--tmux", "a\\;", "\\;"]));
}

// ---- the flags ----

fn claude() -> Agent {
    "claude-code".parse().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn tmux_and_no_tmux_exclude_each_other_on_each_client() {
    let h = Harness::no_tmux();
    for verb in ["claude", "agy", "opencode"] {
        let o = Guarded::spawn(h.zygo(&[verb, "--tmux", "--no-tmux"], &[])).output(verb);
        assert_eq!(o.status.code(), Some(2), "{verb}");
        assert!(text(&o.stderr).contains("cannot be used with"), "{}", text(&o.stderr));
    }
}

#[test] // D6: piped stdio never wraps; `--tmux` says so and the launch goes on
fn a_piped_launch_with_tmux_flag_stays_direct() {
    let h = Harness::no_tmux();
    let (out, env) = h.stub(claude(), "a");
    let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let o = Guarded::spawn(h.zygo(&["claude", "--tmux"], &extra)).output("piped");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_eq!(text(&o.stderr).matches("--tmux ignored").count(), 1, "{}", text(&o.stderr));
    assert!(out.join("argv.json").exists());
}

// ---- a terminal ----

const BOUND: Duration = Duration::from_secs(8);

fn until(mut f: impl FnMut() -> bool) -> bool {
    let t0 = Instant::now();
    loop {
        if f() {
            return true;
        }
        if t0.elapsed() >= BOUND {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A command on its own pseudo-terminal, which is its controlling terminal.
struct Term {
    child: Child,
    master: std::fs::File,
    seen: Arc<Mutex<Vec<u8>>>,
}

impl Term {
    fn spawn(mut c: Command) -> Term {
        let (mut m, mut s) = (0, 0);
        let size = libc::winsize { ws_row: 40, ws_col: 120, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: the two out pointers are valid; no name and no termios are given.
        assert_eq!(unsafe { libc::openpty(&mut m, &mut s, std::ptr::null_mut(), std::ptr::null(), &size) }, 0);
        // SAFETY: `openpty` gave two new descriptors that nothing else owns.
        let (master, slave) = unsafe {
            libc::fcntl(m, libc::F_SETFD, libc::FD_CLOEXEC);
            libc::fcntl(s, libc::F_SETFD, libc::FD_CLOEXEC);
            (std::fs::File::from_raw_fd(m), std::fs::File::from_raw_fd(s))
        };
        c.stdin(Stdio::from(slave.try_clone().unwrap())).stdout(Stdio::from(slave.try_clone().unwrap())).stderr(Stdio::from(slave));
        // SAFETY: `setsid` and `ioctl` are async-signal-safe.
        unsafe {
            c.pre_exec(|| {
                libc::setsid();
                libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                Ok(())
            });
        }
        let child = c.spawn().unwrap();
        drop(c);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (mut r, into) = (master.try_clone().unwrap(), seen.clone());
        std::thread::spawn(move || {
            let mut buf = [0; 4096];
            while let Ok(n @ 1..) = r.read(&mut buf) {
                into.lock().unwrap().extend_from_slice(&buf[..n]);
            }
        });
        Term { child, master, seen }
    }

    fn screen(&self) -> String {
        text(&self.seen.lock().unwrap())
    }

    /// The default detach keys.
    fn detach(&mut self) {
        self.master.write_all(b"\x02d").unwrap();
    }

    fn code(&mut self) -> Option<i32> {
        let mut status = None;
        until(|| {
            status = self.child.try_wait().unwrap();
            status.is_some()
        });
        status.and_then(|s| s.code())
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        // SAFETY: the child leads its own session and group.
        unsafe { libc::killpg(self.child.id() as i32, libc::SIGKILL) };
        let _ = self.child.wait();
    }
}

/// A harness whose default tmux server is in its own folder of `/tmp` (a socket path is short).
struct Rig {
    h: Harness,
    tmp: tempfile::TempDir,
    tmux: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = self.run(&["kill-server"]);
    }
}

impl Rig {
    fn new() -> Option<Rig> {
        let h = Harness::new()?;
        let tmux = h.server.as_ref().unwrap().program().to_path_buf();
        let tmp = tempfile::Builder::new().prefix("zygo-at-").tempdir_in("/tmp").unwrap();
        let rig = Rig { h, tmp, tmux };
        // For the test's own `new-session` before the product's first call: tmux makes this folder only without `-S`.
        let dir = rig.socket().parent().unwrap().to_path_buf();
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).unwrap();
        Some(rig)
    }

    /// The default server's socket under the redirected `TMUX_TMPDIR`.
    fn socket(&self) -> PathBuf {
        // SAFETY: getuid has no precondition and cannot fail.
        let uid = unsafe { libc::getuid() };
        std::fs::canonicalize(self.tmp.path()).unwrap().join(format!("tmux-{uid}/default"))
    }

    fn run(&self, args: &[&str]) -> Result<String, String> {
        let o = Command::new(&self.tmux).arg("-S").arg(self.socket()).args(["-f", "/dev/null"]).args(args).env_clear().output().unwrap();
        if o.status.success() {
            Ok(text(&o.stdout).trim_end().to_string())
        } else {
            Err(text(&o.stderr))
        }
    }

    fn lines(&self, args: &[&str]) -> Vec<String> {
        self.run(args).unwrap_or_default().lines().map(String::from).collect()
    }

    fn windows(&self, session: &str) -> Vec<String> {
        self.lines(&["list-windows", "-t", &format!("={session}:"), "-F", "#{window_name}"])
    }

    fn views(&self) -> usize {
        self.lines(&["list-sessions", "-F", "#{session_name}"]).iter().filter(|s| s.starts_with("zygo-view-")).count()
    }

    fn command(&self, dir: &Path, args: &[&str], extra: &[(&str, OsString)]) -> Command {
        let mut all: Vec<(&str, &OsStr)> = vec![("TMUX_TMPDIR", self.tmp.path().as_os_str()), ("TERM", OsStr::new("xterm"))];
        all.extend(extra.iter().map(|(k, v)| (*k, v.as_os_str())));
        let mut c = self.h.zygo(args, &all);
        c.current_dir(dir);
        c
    }

    /// A terminal that runs `zygo <args>` in `dir` with a stub agent `name` in control mode.
    fn launch(&self, dir: &Path, name: &str, args: &[&str], more: &[(&str, &str)]) -> (Term, Agentic) {
        let (out, env) = self.h.stub(claude(), name);
        let ctl = self.h.root().join("ctl").join(name);
        let mut extra: Vec<(&str, OsString)> = env;
        extra.push(("ZYGO_STUB_CONTROL", ctl.clone().into()));
        extra.extend(more.iter().map(|(k, v)| (*k, OsString::from(v))));
        (Term::spawn(self.command(dir, args, &extra)), Agentic { out, ctl })
    }
}

/// A stub agent in control mode.
struct Agentic {
    out: PathBuf,
    ctl: PathBuf,
}

impl Agentic {
    fn pid(&self) -> Option<i32> {
        std::fs::read_to_string(self.ctl.join("done")).ok()?.lines().find_map(|l| l.strip_prefix("start ")?.parse().ok())
    }

    fn started(&self) -> bool {
        until(|| self.pid().is_some())
    }

    fn alive(&self) -> bool {
        // SAFETY: signal 0 only asks whether the process exists.
        self.pid().is_some_and(|p| unsafe { libc::kill(p, 0) } == 0)
    }

    fn exit(&self, code: i32) {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(self.ctl.join("steps")).unwrap();
        writeln!(f, "exit {code}").unwrap();
    }

    fn env(&self, name: &str) -> Option<String> {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(self.out.join("env.json")).ok()?).ok()?;
        v.get(name)?.as_str().map(String::from)
    }

    fn argv(&self) -> String {
        std::fs::read_to_string(self.out.join("argv.json")).unwrap_or_default()
    }
}

/// `git init` in the harness's `repo`, and the workspace id of it.
fn repo(rig: &Rig) -> (PathBuf, String) {
    let dir = rig.h.repo();
    let ok = Command::new("git").args(["init", "-q"]).current_dir(&dir).env_clear().env("PATH", std::env::var_os("PATH").unwrap()).status().unwrap();
    assert!(ok.success());
    let id = workspace_id(&dir.join(".git"));
    (dir, id)
}

fn state(rig: &Rig, id: &str) -> Option<Workspace> {
    Store::open(&rig.h.paths, id).read().unwrap()
}

fn left_in_wrap_folder(rig: &Rig) -> Vec<String> {
    std::fs::read_dir(rig.h.paths.cache_dir.join("wrap"))
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.ends_with(".lock")).collect())
        .unwrap_or_default()
}

#[test]
fn a_repository_launch_is_a_window_of_the_workspace_and_survives_a_detach() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    let (mut t, a) = rig.launch(&dir, "a", &["claude", "--tmux", "--name", "lead", "--", "--model", "x;"], &[("MY_TOKEN", "s3cret-value")]);
    assert!(a.started(), "{}", t.screen());
    assert_eq!(rig.windows("zygo-repo"), ["lead"]);
    assert_eq!(rig.run(&["show-options", "-qv", "-t", "=zygo-repo:", "@zygo-ws"]).unwrap(), id);
    // The caller's environment reaches the agent, and the agent is a member in a pane of that server.
    assert_eq!(a.env("MY_TOKEN").as_deref(), Some("s3cret-value"));
    assert_eq!(a.env("ZYGO_WORKSPACE").as_deref(), Some(id.as_str()));
    assert!(a.argv().contains("\"x;\""), "{}", a.argv());
    let ws = state(&rig, &id).unwrap();
    let tmux_env = a.env("TMUX").unwrap();
    assert_eq!(ws.tmux_socket.as_deref(), Some(Path::new(tmux_env.split(',').next().unwrap())));
    assert_eq!(ws.tmux_socket.as_deref(), Some(rig.socket().as_path()));
    assert_eq!((ws.phase, ws.name.as_str(), ws.tmux_session.as_str()), (Phase::Up, "repo", "zygo-repo"));
    assert!(until(|| state(&rig, &id).unwrap().members.values().any(|m| !m.direct)), "a pane member");
    // No value of the environment stays in a file, a command line or the session environment.
    assert_eq!(left_in_wrap_folder(&rig), Vec::<String>::new());
    assert!(!rig.run(&["show-environment", "-t", "=zygo-repo:"]).unwrap().contains("s3cret"));
    assert!(!rig.run(&["list-panes", "-s", "-t", "=zygo-repo:", "-F", "#{pane_start_command}"]).unwrap().contains("s3cret"));
    assert!(until(|| rig.views() == 1), "the grouped view");

    t.detach();
    assert_eq!(t.code(), Some(0), "{}", t.screen());
    assert!(until(|| rig.views() == 0));
    assert!(a.alive());
    assert_eq!(rig.windows("zygo-repo"), ["lead"]);

    a.exit(0);
    assert!(until(|| rig.run(&["has-session", "-t", "=zygo-repo:"]).is_err()), "the window closes");
    assert!(until(|| state(&rig, &id).unwrap().phase == Phase::Down));
}

#[test]
fn a_clean_exit_returns_the_terminal_with_code_0() {
    let Some(rig) = Rig::new() else { return };
    let (dir, _) = repo(&rig);
    let (mut t, a) = rig.launch(&dir, "a", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert!(until(|| rig.views() == 1));
    a.exit(0);
    assert_eq!(t.code(), Some(0), "{}", t.screen());
}

#[test]
fn two_terminals_at_once_share_one_session_with_two_windows() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    let (t1, a1) = rig.launch(&dir, "a", &["claude", "--name", "one"], &[]);
    let (t2, a2) = rig.launch(&dir, "b", &["claude", "--name", "two"], &[]);
    assert!(a1.started() && a2.started(), "{}\n{}", t1.screen(), t2.screen());
    let mut windows = rig.windows("zygo-repo");
    windows.sort();
    assert_eq!(windows, ["one", "two"]);
    assert!(until(|| rig.views() == 2));
    assert!(until(|| state(&rig, &id).unwrap().members.len() == 2));
    assert_eq!(state(&rig, &id).unwrap().phase, Phase::Up);
}

#[test] // design §4.5; a global `destroy-unattached on` must not end the folder session
fn outside_a_repository_the_session_is_named_for_the_folder_and_has_no_state() {
    let Some(rig) = Rig::new() else { return };
    std::fs::write(rig.h.root().join(".tmux.conf"), "set -g destroy-unattached on\n").unwrap();
    let dir = rig.h.root().join("My Folder");
    std::fs::create_dir(&dir).unwrap();
    let (mut t, a) = rig.launch(&dir, "a", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert_eq!(rig.windows("zygo-my-folder"), ["my-folder"]);
    assert_eq!(a.env("ZYGO_WORKSPACE"), None);
    assert!(!rig.h.paths.data_dir.join("state/workspaces").read_dir().is_ok_and(|mut d| d.next().is_some()));
    t.detach();
    assert_eq!(t.code(), Some(0), "{}", t.screen());
    assert!(until(|| rig.views() == 0));
    assert!(a.alive());
    assert_eq!(rig.windows("zygo-my-folder").len(), 1);
}

#[test] // D5, D10: a folder launch never takes over a workspace session
fn a_folder_launch_refuses_a_session_of_a_workspace() {
    let Some(rig) = Rig::new() else { return };
    let dir = rig.h.root().join("app");
    std::fs::create_dir(&dir).unwrap();
    rig.run(&["new-session", "-d", "-s", "zygo-app", "sleep 30"]).unwrap();
    rig.run(&["set-option", "-t", "=zygo-app:", "@zygo-ws", "0123456789abcdef"]).unwrap();
    let (mut t, _) = rig.launch(&dir, "a", &["claude", "--tmux"], &[]);
    assert_eq!(t.code(), Some(1), "{}", t.screen());
    assert!(t.screen().contains("belongs to a workspace"), "{}", t.screen());
    assert_eq!(rig.windows("zygo-app").len(), 1);
}

#[test] // D10
fn a_foreign_session_falls_back_by_default_and_fails_with_the_flag() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    rig.run(&["new-session", "-d", "-s", "zygo-repo", "sleep 30"]).unwrap();
    let (mut t, a) = rig.launch(&dir, "a", &["claude", "--tmux"], &[]);
    assert_eq!(t.code(), Some(1), "{}", t.screen());
    assert!(a.pid().is_none());
    assert!(state(&rig, &id).is_none(), "no state");
    drop(t);

    let (t, a) = rig.launch(&dir, "b", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert_eq!(t.screen().matches("launching without tmux").count(), 1, "{}", t.screen());
    assert_eq!(a.env("TMUX"), None);
    assert_eq!(rig.windows("zygo-repo").len(), 1);
    assert_ne!(state(&rig, &id).map(|w| w.phase), Some(Phase::Up));
}

#[test] // D8 and the states that are neither up nor down
fn a_building_workspace_gets_no_window() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    Store::open(&rig.h.paths, &id)
        .update(BOUND, &mut |w| {
            w.name = "repo".into();
            w.tmux_session = "zygo-repo".into();
            w.common_dir = dir.join(".git");
            w.main_root = dir.clone();
            w.phase = Phase::Building;
            Ok(())
        })
        .unwrap();
    let (mut t, _) = rig.launch(&dir, "a", &["claude", "--tmux"], &[]);
    assert_eq!(t.code(), Some(1), "{}", t.screen());
    assert!(t.screen().contains("is building"), "{}", t.screen());
    assert!(rig.run(&["list-sessions"]).is_err());
    assert_eq!(state(&rig, &id).unwrap().phase, Phase::Building);
}

#[test] // D8: a down workspace with a loadout gets only the launched window
fn a_down_workspace_gets_only_the_launched_window() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    rig.h.config("[workspace]\ndefault_loadout = \"two\"\n[loadout.two]\npanes = [{ agent = \"claude\" }, { agent = \"claude\" }]\n");
    let (t, a) = rig.launch(&dir, "a", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert_eq!(rig.windows("zygo-repo"), ["repo"]);
    assert_eq!(state(&rig, &id).unwrap().loadout, "");
}

#[test] // the opt-out layers reach the launch
fn no_tmux_and_the_setting_keep_the_launch_direct() {
    let Some(rig) = Rig::new() else { return };
    let (dir, _) = repo(&rig);
    let (t, a) = rig.launch(&dir, "a", &["claude", "--no-tmux"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert_eq!(a.env("TMUX"), None);
    drop(t);
    rig.h.config("[workspace]\nauto_tmux = false\n");
    let (t, a) = rig.launch(&dir, "b", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert_eq!(a.env("TMUX"), None);
    assert!(rig.run(&["list-sessions"]).is_err());
}

#[test] // the profile layer is above the user layer, and a bad value warns once
fn the_profile_setting_reaches_the_launch_and_a_bad_value_warns_once() {
    let Some(rig) = Rig::new() else { return };
    let (dir, _) = repo(&rig);
    rig.h.config("[workspace]\nauto_tmux = false\n[profile.p]\nauto_tmux = true\n[profile.q]\nauto_tmux = \"yes\"\n");
    let (t, a) = rig.launch(&dir, "a", &["claude", "--profile", "p"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert!(a.env("TMUX").is_some());
    drop(t);
    let (t, a) = rig.launch(&dir, "b", &["claude", "--profile", "q"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert_eq!(a.env("TMUX"), None);
    assert_eq!(t.screen().matches("[profile.q] auto_tmux ignored").count(), 1, "{}", t.screen());
}

#[test] // D10 with no usable tmux: no real tmux is needed
fn a_missing_or_old_tmux_falls_back_by_default_and_fails_with_the_flag() {
    let h = Harness::no_tmux();
    let tmux = h.bin.join("tmux");
    for (n, (body, why)) in [(None, "tmux is not found"), (Some("#!/bin/sh\necho tmux 3.1c\n"), "tmux 3.1 is too old")].into_iter().enumerate() {
        let _ = std::fs::remove_file(&tmux);
        if let Some(body) = body {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(&tmux, body).unwrap();
            std::fs::set_permissions(&tmux, std::fs::Permissions::from_mode(0o755)).unwrap();
            ready_exe(&tmux);
        }
        let (out, env) = h.stub(claude(), &n.to_string());
        let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
        let mut t = Term::spawn(h.zygo(&["claude", "--tmux"], &extra));
        assert_eq!(t.code(), Some(1), "{}", t.screen());
        assert!(t.screen().contains(why) && !out.join("argv.json").exists(), "{}", t.screen());
        let mut t = Term::spawn(h.zygo(&["claude"], &extra));
        assert_eq!(t.code(), Some(0), "{}", t.screen());
        assert!(t.screen().contains(why) && out.join("argv.json").exists(), "{}", t.screen());
    }
}

#[test] // design §4.5: two folders with one name share the session, a window for each
fn two_folders_with_one_name_share_the_session() {
    let Some(rig) = Rig::new() else { return };
    let (x, y) = (rig.h.root().join("x/app"), rig.h.root().join("y/app"));
    std::fs::create_dir_all(&x).unwrap();
    std::fs::create_dir_all(&y).unwrap();
    let (t1, a1) = rig.launch(&x, "a", &["claude"], &[]);
    assert!(a1.started(), "{}", t1.screen());
    let (t2, a2) = rig.launch(&y, "b", &["claude"], &[]);
    assert!(a2.started(), "{}", t2.screen());
    assert_eq!(rig.windows("zygo-app"), ["app", "app"]);
    drop((t1, t2));
    // `--name` needs a repository; the launch itself says so, with no window.
    let (mut t, _) = rig.launch(&x, "c", &["claude", "--name", "n"], &[]);
    assert_eq!(t.code(), Some(1), "{}", t.screen());
    assert!(t.screen().contains("--name needs a git repository"), "{}", t.screen());
    assert_eq!(rig.windows("zygo-app").len(), 2);
}

#[test] // D4: the saved socket of a down workspace is the server of its next window
fn a_down_workspace_uses_its_saved_socket() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    let socket = rig.h.server.as_ref().unwrap().socket().to_path_buf();
    Store::open(&rig.h.paths, &id)
        .update(BOUND, &mut |w| {
            w.name = "repo".into();
            w.tmux_session = "zygo-repo".into();
            w.common_dir = dir.join(".git");
            w.main_root = dir.clone();
            w.tmux_socket = Some(socket.clone());
            Ok(())
        })
        .unwrap();
    let (t, a) = rig.launch(&dir, "a", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert_eq!(rig.h.server.as_ref().unwrap().run(&["list-windows", "-t", "=zygo-repo:", "-F", "#{window_name}"]).unwrap(), "repo");
    assert!(rig.run(&["list-sessions"]).is_err(), "nothing on the default server");
    assert_eq!(state(&rig, &id).unwrap().phase, Phase::Up);
}

#[test] // a failure after the session was made leaves no session, no state and no agent in a window
fn a_failed_setup_leaves_nothing_and_launches_directly() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    let link = rig.h.bin.join("tmux");
    std::fs::remove_file(&link).unwrap();
    let body = format!("#!/bin/sh\nfor a in \"$@\"; do [ \"$a\" = set-hook ] && exit 1; done\nexec '{}' \"$@\"\n", rig.tmux.display());
    std::fs::write(&link, body).unwrap();
    std::fs::set_permissions(&link, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    ready_exe(&link);
    let (t, a) = rig.launch(&dir, "a", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert_eq!(a.env("TMUX"), None);
    assert!(t.screen().contains("launching without tmux"), "{}", t.screen());
    assert!(rig.run(&["has-session", "-t", "=zygo-repo:"]).is_err());
    assert_ne!(state(&rig, &id).map(|w| w.phase), Some(Phase::Up));
}
