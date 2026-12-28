//! Auto-tmux node N4: which launches wrap themselves into tmux, and the wrap itself (auto-tmux design §4).
//!
//! The product picks tmux's default server here. Every test redirects it: the environment is cleared (no `TMUX`, no
//! `TMUX_PANE`) and `TMUX_TMPDIR` is a folder of the test, so no call reaches the operator's server.
#![cfg(unix)]
mod common;

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::workspace::{ready_exe, Guarded, Harness};
use zygo::cmd::auto_tmux::{decide_eligibility, forwarded, is_one_shot, Eligibility, Facts};
use zygo::cmd::client::{agy::AGY_COMMANDS, claude_code::CLAUDE_COMMANDS};
use zygo_core::Agent;
use zygo_workspace::enlist::name_candidates;
use zygo_workspace::identity::workspace_id;
use zygo_workspace::mail::{mail_dir, store as mail_store, Message};
use zygo_workspace::state::{MemberRecord, MemberState, Pane, PaneKind, Phase, Store, Window, Workspace};

// ---- the eligibility decision ----

fn facts() -> Facts {
    Facts {
        unix: true,
        flag: None,
        auto_tmux: true,
        stdin_tty: true,
        stdout_tty: true,
        print: false,
        one_shot: false,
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
    let blocked: [(&str, fn(&mut Facts)); 7] = [
        ("Windows", |f| f.unix = false),
        ("terminal", |f| f.stdin_tty = false),
        ("terminal", |f| f.stdout_tty = false),
        ("print", |f| f.print = true),
        ("acts once", |f| f.one_shot = true),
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

#[test] // H5: one-shot commands, against the pinned help of each client
fn one_shot_commands_are_read_from_the_arguments() {
    let one_shot = |verb: &str, args: &[&str]| {
        let agent = Agent::ALL.into_iter().find(|a| a.spec().verb == verb).unwrap();
        is_one_shot(agent, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
    };
    for (verb, args) in [
        ("claude", &["--version"][..]),
        ("claude", &["-h"]),
        ("claude", &["--model", "x", "mcp", "list"]),
        ("claude", &["--add-dir=/x", "doctor"]),
        ("claude", &["fix it", "--help"]),
        ("claude", &["--bg", "fix it"]),
        ("opencode", &["models"]),
        ("opencode", &["--version"]),
        ("opencode", &["--standalone", "auth", "login"]),
        ("agy", &["--help"]),
        ("agy", &["-version"]),
        ("agy", &["--model", "x", "mcp", "list"]),
        ("agy", &["-model", "x", "models"]),
    ] {
        assert!(one_shot(verb, args), "{verb} {args:?}");
    }
    for (verb, args) in [
        ("claude", &[][..]),
        ("claude", &["fix the mcp server"]),
        ("claude", &["fix", "mcp"]),
        ("claude", &["--model", "mcp"]),
        ("claude", &["--add-dir", "a", "doctor"]),
        ("claude", &["--append-system-prompt", "--help"]),
        ("claude", &["--resume", "update"]),
        ("claude", &["--", "--help"]),
        ("opencode", &["mini"]),
        ("opencode", &["--prompt", "models"]),
        ("opencode", &["-s", "run"]),
        ("opencode", &["my/dir"]),
        ("agy", &["-i", "mcp"]),
        ("agy", &["--conversation", "models"]),
        ("agy", &["agentview"]),
    ] {
        assert!(!one_shot(verb, args), "{verb} {args:?}");
    }
    let names = |help: &str, head: &str| -> Vec<String> {
        let rows = help
            .lines()
            .skip_while(|l| *l != head)
            .skip(1)
            .filter_map(|l| l.strip_prefix("  ")?.chars().next()?.is_ascii_lowercase().then(|| l.trim_start()));
        rows.flat_map(|l| l.split_whitespace().next().unwrap().split('|').map(String::from).collect::<Vec<_>>()).collect()
    };
    assert_eq!(names(include_str!("../../../fixtures/claude-code/help.txt"), "Commands:"), CLAUDE_COMMANDS);
    let mut agy = names(include_str!("../../../fixtures/agy/help.txt"), "Available subcommands:");
    agy.retain(|n| n != "agentview");
    assert_eq!(agy, AGY_COMMANDS);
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
    let entries = left_in_wrap_folder(&rig);
    assert_eq!(entries.len(), 1, "unexpected wrap files: {entries:?}");
    assert!(entries[0].ends_with(".exit"), "unexpected wrap file: {entries:?}");
    let exit_dir = rig.h.paths.cache_dir.join("wrap").join(&entries[0]);
    let metadata = std::fs::symlink_metadata(&exit_dir).unwrap();
    assert!(metadata.file_type().is_dir());
    assert_eq!(metadata.permissions().mode() & 0o777, 0o700);
    assert_eq!(std::fs::read_dir(&exit_dir).unwrap().count(), 0, "exit handoff must start empty");
    assert!(!rig.run(&["show-environment", "-t", "=zygo-repo:"]).unwrap().contains("s3cret"));
    assert!(!rig.run(&["list-panes", "-s", "-t", "=zygo-repo:", "-F", "#{pane_start_command}"]).unwrap().contains("s3cret"));
    assert!(until(|| rig.views() == 1), "the grouped view");

    t.detach();
    assert_eq!(t.code(), Some(0), "{}", t.screen());
    assert!(until(|| left_in_wrap_folder(&rig).is_empty()), "{:?}", left_in_wrap_folder(&rig));
    assert!(until(|| rig.views() == 0));
    assert!(a.alive());
    assert_eq!(rig.windows("zygo-repo"), ["lead"]);

    a.exit(0);
    assert!(until(|| rig.run(&["has-session", "-t", "=zygo-repo:"]).is_err()), "the window closes");
    assert!(until(|| state(&rig, &id).unwrap().phase == Phase::Down));
}

#[test] // the launcher outlives the hangup of its terminal, so that it can end the view
fn a_hangup_ends_the_view_and_the_agent_runs_on() {
    let Some(rig) = Rig::new() else { return };
    let (dir, _) = repo(&rig);
    let (mut t, a) = rig.launch(&dir, "a", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert!(until(|| rig.views() == 1));
    // SAFETY: the child leads its own group, which holds the tmux client too, as a hangup of the terminal reaches both.
    unsafe { libc::killpg(t.child.id() as i32, libc::SIGHUP) };
    assert_eq!(t.code(), Some(128 + libc::SIGHUP), "{}", t.screen());
    assert!(until(|| rig.views() == 0));
    assert!(a.alive());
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
    assert_eq!(rig.windows("zygo-repo"), [name_candidates("repo", &id).remove(0)]);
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
    assert_eq!(
        rig.h.server.as_ref().unwrap().run(&["list-windows", "-t", "=zygo-repo:", "-F", "#{window_name}"]).unwrap(),
        name_candidates("repo", &id)[0]
    );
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

// ---- the review findings ----

const SAVED: &str = "kaaaaaaaa";

/// A `down` workspace `repo` that saved one window with a resumable agent.
fn saved_down(rig: &Rig, id: &str, dir: &Path) {
    Store::open(&rig.h.paths, id)
        .update(BOUND, &mut |w| {
            w.name = "repo".into();
            w.tmux_session = "zygo-repo".into();
            w.common_dir = dir.join(".git");
            w.main_root = dir.to_path_buf();
            w.phase = Phase::Down;
            w.windows = vec![Window { index: 0, name: Some("work".into()), width: 80, height: 24, active: true, ..Window::default() }];
            w.panes = vec![Pane { key: SAVED.into(), cwd: dir.to_path_buf(), kind: PaneKind::Agent(claude()), ..Pane::default() }];
            let mut m = MemberRecord::new(claude());
            m.state = MemberState::Resumable;
            m.agent_session = Some("11111111-1111-4111-8111-111111111111".into());
            w.members.insert(SAVED.into(), m);
            Ok(())
        })
        .unwrap();
}

/// The `@zygo-pane` keys of the panes of `session`, sorted.
fn keys(rig: &Rig, session: &str) -> Vec<String> {
    let mut k = rig.lines(&["list-panes", "-s", "-t", &format!("={session}:"), "-F", "#{@zygo-pane}"]);
    k.sort();
    k
}

fn up(rig: &Rig, dir: &Path) {
    let o = Guarded::spawn(piped(rig.command(dir, &["up", "--no-attach"], &[]))).output("zygo up");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
}

fn piped(mut c: Command) -> Command {
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    c
}

#[test] // D12: the saved panes survive a wrap, and `up` restores them after the workspace went down
fn a_wrap_of_a_down_workspace_keeps_the_saved_panes_for_up() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    saved_down(&rig, &id, &dir);
    let (mut t, a) = rig.launch(&dir, "a", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    // D8: the launch opens its own window only.
    assert_eq!(rig.windows("zygo-repo").len(), 1);
    a.exit(0);
    assert_eq!(t.code(), Some(0), "{}", t.screen());
    assert!(until(|| state(&rig, &id).unwrap().phase == Phase::Down));
    assert_eq!(state(&rig, &id).unwrap().panes.len(), 0, "H2: the closed pane leaves the layout");
    up(&rig, &dir);
    assert_eq!(keys(&rig, "zygo-repo"), [SAVED]);
}

#[test] // D12: `up` adds the saved window while the wrapped session runs, once
fn up_adds_the_saved_panes_to_a_running_wrapped_session() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    saved_down(&rig, &id, &dir);
    let (t, a) = rig.launch(&dir, "a", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    up(&rig, &dir);
    let got = keys(&rig, "zygo-repo");
    assert!(got.len() == 2 && got.iter().any(|k| k == SAVED), "{got:?}");
    assert_eq!(state(&rig, &id).unwrap().phase, Phase::Up);
    assert!(state(&rig, &id).unwrap().panes.iter().any(|p| p.key == SAVED));
    up(&rig, &dir);
    assert_eq!(keys(&rig, "zygo-repo"), got, "no pane twice");
    assert!(a.alive());
}

#[test] // D12: two wraps after two crashes; no pane is lost or doubled
fn repeated_wraps_accumulate_the_saved_panes() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    saved_down(&rig, &id, &dir);
    let (t, a) = rig.launch(&dir, "a", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert!(until(|| state(&rig, &id).unwrap().members.len() == 2));
    let first = state(&rig, &id).unwrap().panes[0].key.clone();
    let _ = rig.run(&["kill-server"]);
    drop(t);
    assert!(until(|| !a.alive()));
    let (t, b) = rig.launch(&dir, "b", &["claude"], &[]);
    assert!(b.started(), "{}", t.screen());
    up(&rig, &dir);
    let got = keys(&rig, "zygo-repo");
    assert_eq!(got.len(), 3, "{got:?}");
    assert!(got.iter().any(|k| k == SAVED) && got.contains(&first), "{got:?}");
}

#[test] // M4 (E AU5) and M5
fn a_wrapped_launch_has_a_derived_name_and_leaves_one_ended_record() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    let names = || {
        let mut n: Vec<String> = state(&rig, &id).map(|w| w.members.values().filter_map(|m| m.name.clone()).collect()).unwrap_or_default();
        n.sort();
        n
    };
    let (t1, a1) = rig.launch(&dir, "a", &["claude"], &[]);
    let (t2, a2) = rig.launch(&dir, "b", &["claude"], &[]);
    assert!(a1.started() && a2.started(), "{}\n{}", t1.screen(), t2.screen());
    let mut want = name_candidates("repo", &id)[..2].to_vec();
    want.sort();
    assert!(until(|| names() == want), "{:?}", names());
    a1.exit(0);
    a2.exit(0);
    assert!(until(|| state(&rig, &id).unwrap().phase == Phase::Down));
    let (t3, a3) = rig.launch(&dir, "c", &["claude"], &[]);
    assert!(a3.started(), "{}", t3.screen());
    assert!(until(|| state(&rig, &id).unwrap().members.values().any(|m| m.state == MemberState::Running)));
    assert_eq!(state(&rig, &id).unwrap().members.len(), 1, "the ended records are gone");
}

#[test] // H5: a one-shot command keeps its output on the terminal
fn a_one_shot_agent_command_launches_directly() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    let (t, a) = rig.launch(&dir, "a", &["claude", "--tmux", "--", "mcp", "list"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert_eq!(a.env("TMUX"), None);
    assert!(t.screen().contains("--tmux ignored"), "{}", t.screen());
    assert!(rig.run(&["has-session", "-t", "=zygo-repo:"]).is_err());
    assert_ne!(state(&rig, &id).map(|w| w.phase), Some(Phase::Up));
}

#[test] // H6
fn a_stopping_workspace_gets_no_window() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    saved_down(&rig, &id, &dir);
    Store::open(&rig.h.paths, &id)
        .update(BOUND, &mut |w| {
            w.phase = Phase::Stopping;
            Ok(())
        })
        .unwrap();
    let (mut t, a) = rig.launch(&dir, "a", &["claude", "--tmux"], &[]);
    assert_eq!(t.code(), Some(1), "{}", t.screen());
    assert!(t.screen().contains("is stopping"), "{}", t.screen());
    assert!(a.pid().is_none());
    assert!(rig.run(&["has-session", "-t", "=zygo-repo:"]).is_err());
}

#[test] // M2: a terminal tmux cannot use is the missing-tmux case
fn an_unusable_term_launches_directly_and_makes_nothing() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    let (mut t, a) = rig.launch(&dir, "a", &["claude", "--tmux"], &[("TERM", "dumb")]);
    assert_eq!(t.code(), Some(1), "{}", t.screen());
    assert!(a.pid().is_none());
    drop(t);
    let (t, b) = rig.launch(&dir, "b", &["claude"], &[("TERM", "dumb")]);
    assert!(b.started(), "{}", t.screen());
    assert_eq!(b.env("TMUX"), None);
    assert!(t.screen().contains("launching without tmux"), "{}", t.screen());
    assert!(rig.run(&["has-session", "-t", "=zygo-repo:"]).is_err());
    assert_ne!(state(&rig, &id).map(|w| w.phase), Some(Phase::Up));
}

#[test] // M1
fn a_clean_exit_returns_the_terminal_with_detach_on_destroy_off() {
    let Some(rig) = Rig::new() else { return };
    let (dir, _) = repo(&rig);
    rig.run(&["new-session", "-d", "-s", "other", "sleep 30"]).unwrap();
    rig.run(&["set-option", "-g", "detach-on-destroy", "off"]).unwrap();
    let (mut t, a) = rig.launch(&dir, "a", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert!(until(|| rig.views() == 1));
    a.exit(0);
    assert_eq!(t.code(), Some(0), "{}", t.screen());
}

#[test] // M6: a session without the hooks and the variable, as `zygo restore` makes one
fn a_wrap_into_a_bare_workspace_session_installs_the_hooks() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    rig.run(&["new-session", "-d", "-s", "zygo-repo", "sleep 30"]).unwrap();
    rig.run(&["set-option", "-t", "=zygo-repo:", "@zygo-ws", &id]).unwrap();
    let (t, a) = rig.launch(&dir, "a", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    assert_eq!(rig.run(&["show-environment", "-t", "=zygo-repo:", "ZYGO_WORKSPACE"]).unwrap(), format!("ZYGO_WORKSPACE={id}"));
    assert!(rig.run(&["show-hooks", "-t", "=zygo-repo:"]).unwrap().contains("--event after-new-window"));
}

#[test] // M7: a signal between the window and the release of its environment leaves nothing
fn a_signal_during_the_setup_leaves_nothing() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    let link = rig.h.bin.join("tmux");
    std::fs::remove_file(&link).unwrap();
    let body = format!("#!/bin/sh\nfor a in \"$@\"; do [ \"$a\" = rename-window ] && kill -HUP $PPID; done\nexec '{}' \"$@\"\n", rig.tmux.display());
    std::fs::write(&link, body).unwrap();
    std::fs::set_permissions(&link, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    ready_exe(&link);
    let (mut t, a) = rig.launch(&dir, "a", &["claude"], &[]);
    assert_eq!(t.code(), Some(129), "{}", t.screen());
    assert!(until(|| rig.run(&["has-session", "-t", "=zygo-repo:"]).is_err()), "the window ends");
    assert!(until(|| left_in_wrap_folder(&rig).is_empty()), "{:?}", left_in_wrap_folder(&rig));
    assert!(a.pid().is_none());
    assert_eq!(state(&rig, &id).map(|w| (w.phase, w.panes.len())), Some((Phase::Down, 0)));
}

#[test] // M7: the launcher was killed: the window that waits ends by itself and sets the state right
fn a_window_of_a_killed_launcher_ends_and_cleans_up() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    let wrap = rig.h.paths.cache_dir.join("wrap");
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&wrap).unwrap();
    std::fs::write(wrap.join("x.env.tmp"), "A=1\0").unwrap();
    rig.run(&["new-session", "-d", "-s", "zygo-repo", "sleep 30"]).unwrap();
    rig.run(&["set-option", "-t", "=zygo-repo:", "@zygo-ws", &id]).unwrap();
    let env: Vec<String> = rig.h.env().iter().map(|(k, v)| format!("{}='{}'", k.to_string_lossy(), v.to_string_lossy())).collect();
    let line = format!(
        "exec env -i {} TMUX=\"$TMUX\" TMUX_PANE=\"$TMUX_PANE\" '{}' ws wrap --ws-id {id} --env-file '{}' -- claude",
        env.join(" "),
        env!("CARGO_BIN_EXE_zygo"),
        wrap.join("x.env").display()
    );
    Store::open(&rig.h.paths, &id)
        .update(BOUND, &mut |w| {
            w.name = "repo".into();
            w.tmux_session = "zygo-repo".into();
            w.tmux_socket = Some(rig.socket());
            w.common_dir = dir.join(".git");
            w.main_root = dir.clone();
            w.phase = Phase::Up;
            Ok(())
        })
        .unwrap();
    rig.run(&["new-window", "-d", "-t", "=zygo-repo:", &line]).unwrap();
    rig.run(&["kill-window", "-t", "=zygo-repo:0"]).unwrap();
    assert!(until(|| rig.run(&["has-session", "-t", "=zygo-repo:"]).is_err()), "the window ends");
    assert_eq!(left_in_wrap_folder(&rig), Vec::<String>::new());
    assert!(until(|| state(&rig, &id).unwrap().phase == Phase::Down));
}

#[test] // D12: `ws forget-pane` reaches a pane that is set aside, and `up --reset` drops the aside set
fn forget_pane_and_reset_reach_the_panes_set_aside() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    saved_down(&rig, &id, &dir);
    Store::open(&rig.h.paths, &id)
        .update(BOUND, &mut |w| {
            w.set_aside();
            w.aside_panes[0].name = Some("lead".into());
            Ok(())
        })
        .unwrap();
    let o = Guarded::spawn(piped(rig.command(&dir, &["ws", "forget-pane", SAVED], &[]))).output("forget-pane");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let ws = state(&rig, &id).unwrap();
    assert!(ws.members.is_empty());
    assert_eq!((ws.aside_panes[0].kind, ws.aside_panes[0].name.clone()), (PaneKind::Shell, None));
    let o = Guarded::spawn(piped(rig.command(&dir, &["up", "--no-attach", "--reset"], &[]))).output("up --reset");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let ws = state(&rig, &id).unwrap();
    assert!(ws.aside_panes.is_empty() && ws.aside_windows.is_empty());
    assert!(!keys(&rig, "zygo-repo").iter().any(|k| k == SAVED));
}

/// An ended record `key` of workspace `id` that has the name `name` and one unread message, as a wrapped agent that
/// ended with mail leaves it.
fn ended_with_mail(rig: &Rig, id: &str, key: &str, name: &str) {
    let store = Store::open(&rig.h.paths, id);
    store
        .update(BOUND, &mut |w| {
            if w.name.is_empty() {
                w.name = "repo".into();
                w.tmux_session = "zygo-repo".into();
            }
            let mut m = MemberRecord::new(claude());
            m.state = MemberState::Ended;
            m.name = Some(name.into());
            w.members.insert(key.into(), m);
            Ok(())
        })
        .unwrap();
    let md = mail_dir(&rig.h.paths, id);
    let msg = Message::new("cli", name, "s", "the body", std::time::SystemTime::now()).unwrap();
    zygo_workspace::mail::ensure_mail_root(&md).unwrap();
    mail_store::deliver(&md, key, name, &msg, 8).unwrap();
}

#[test] // a new wrapped session is a new identity; the resume of an ended session's own agent session is not
fn a_wrapped_launch_takes_no_earlier_name_or_mail_but_a_resume_keeps_them() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    let names = name_candidates("repo", &id);
    let member = |key: &str| state(&rig, &id).unwrap().members.get(key).cloned();
    let named =
        |name: &str| until(|| state(&rig, &id).unwrap().members.values().any(|m| m.state == MemberState::Running && m.name.as_deref() == Some(name)));
    let unread = |key: &str| mail_store::unread(&mail_dir(&rig.h.paths, &id), key).unwrap();
    ended_with_mail(&rig, &id, "kaaaaaaab", &names[0]);
    let (t1, a1) = rig.launch(&dir, "a", &["claude"], &[]);
    assert!(a1.started(), "{}", t1.screen());
    assert!(named(&names[1]), "{:?}", state(&rig, &id).unwrap().members);
    let (t2, a2) = rig.launch(&dir, "b", &["claude"], &[]);
    assert!(a2.started(), "{}", t2.screen());
    assert!(named(&names[2]), "{:?}", state(&rig, &id).unwrap().members);
    assert_eq!(unread("kaaaaaaab"), 1);
    assert_eq!(member("kaaaaaaab").unwrap().state, MemberState::Ended);
    assert!(!keys(&rig, "zygo-repo").iter().any(|k| k == "kaaaaaaab"));
    let session = "22222222-2222-4222-8222-222222222222";
    Store::open(&rig.h.paths, &id)
        .update(BOUND, &mut |w| {
            w.members.get_mut("kaaaaaaab").unwrap().agent_session = Some(session.into());
            Ok(())
        })
        .unwrap();
    let (t3, a3) = rig.launch(&dir, "c", &["claude", "--", "--resume", session], &[]);
    assert!(a3.started(), "{}", t3.screen());
    assert!(until(|| member("kaaaaaaab").is_some_and(|m| m.state == MemberState::Running)), "{:?}", state(&rig, &id).unwrap().members);
    assert_eq!(member("kaaaaaaab").unwrap().name.as_ref(), Some(&names[0]));
    assert!(keys(&rig, "zygo-repo").iter().any(|k| k == "kaaaaaaab"));
    assert_eq!(unread("kaaaaaaab"), 1);
    assert_eq!(state(&rig, &id).unwrap().name_next, 3);
    // With the record gone, the list still gives the name and the key back.
    a3.exit(0);
    assert!(until(|| !keys(&rig, "zygo-repo").iter().any(|k| k == "kaaaaaaab")));
    std::fs::remove_dir_all(mail_dir(&rig.h.paths, &id).join("kaaaaaaab")).unwrap();
    Store::open(&rig.h.paths, &id)
        .update(BOUND, &mut |w| {
            w.members.remove("kaaaaaaab");
            w.panes.retain(|p| p.key != "kaaaaaaab");
            Ok(())
        })
        .unwrap();
    let (t4, a4) = rig.launch(&dir, "d", &["claude", "--", "--resume", session], &[]);
    assert!(a4.started(), "{}", t4.screen());
    assert!(until(|| member("kaaaaaaab").is_some_and(|m| m.state == MemberState::Running)), "{:?}", state(&rig, &id).unwrap().members);
    assert_eq!(member("kaaaaaaab").unwrap().name.as_ref(), Some(&names[0]));
}

#[test] // the base session is gone and no agent is live: the wrap kills the leftover views of this workspace only
fn a_wrap_of_a_gone_base_kills_the_leftover_views_that_it_owns() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    Store::open(&rig.h.paths, &id)
        .update(BOUND, &mut |w| {
            w.name = "repo".into();
            w.tmux_session = "zygo-repo".into();
            w.common_dir = dir.join(".git");
            w.main_root = dir.clone();
            w.phase = Phase::Up;
            w.tmux_socket = Some(rig.socket());
            Ok(())
        })
        .unwrap();
    rig.run(&["new-session", "-d", "-s", "zygo-repo", "sleep 30"]).unwrap();
    for (view, owner) in [("zygo-view-mine", id.as_str()), ("zygo-view-other", "fedcba9876543210")] {
        rig.run(&["new-session", "-d", "-t", "=zygo-repo", "-s", view]).unwrap();
        rig.run(&["set-option", "-t", &format!("={view}:"), "@zygo-ws", owner]).unwrap();
    }
    rig.run(&["kill-session", "-t", "=zygo-repo:"]).unwrap();
    let (t, a) = rig.launch(&dir, "a", &["claude"], &[]);
    assert!(a.started(), "{}", t.screen());
    let sessions = rig.lines(&["list-sessions", "-F", "#{session_name}"]);
    assert!(!sessions.iter().any(|s| s == "zygo-view-mine"), "{sessions:?}");
    assert!(sessions.iter().any(|s| s == "zygo-view-other") && sessions.iter().any(|s| s == "zygo-repo"), "{sessions:?}");
}

#[test] // the base is gone, a view holds the panes and an agent is live: the wrap says what `up` says
fn a_wrap_of_a_gone_base_with_a_live_agent_says_how_to_stop_the_views() {
    let Some(rig) = Rig::new() else { return };
    let (dir, id) = repo(&rig);
    let live = rig.h.paths.sessions_dir.join("01LIVE");
    std::fs::create_dir_all(&live).unwrap();
    std::fs::write(live.join("token"), "t").unwrap();
    let lock = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(live.join("pid")).unwrap();
    lock.try_lock().unwrap();
    Store::open(&rig.h.paths, &id)
        .update(BOUND, &mut |w| {
            w.name = "repo".into();
            w.tmux_session = "zygo-repo".into();
            w.common_dir = dir.join(".git");
            w.main_root = dir.clone();
            w.phase = Phase::Up;
            w.tmux_socket = Some(rig.socket());
            let mut m = MemberRecord::new(claude());
            m.zygo_session = Some("01LIVE".into());
            w.members.insert("kaaaaaaaa".into(), m);
            Ok(())
        })
        .unwrap();
    rig.run(&["new-session", "-d", "-s", "zygo-repo", "sleep 30"]).unwrap();
    rig.run(&["new-session", "-d", "-t", "=zygo-repo", "-s", "zygo-view-mine"]).unwrap();
    rig.run(&["set-option", "-t", "=zygo-view-mine:", "@zygo-ws", &id]).unwrap();
    rig.run(&["kill-session", "-t", "=zygo-repo:"]).unwrap();
    let (mut t, a) = rig.launch(&dir, "a", &["claude", "--tmux"], &[]);
    assert_eq!(t.code(), Some(1), "{}", t.screen());
    let line =
        "zygo: repo: tmux session zygo-repo is gone but grouped views still run its panes; close those terminals or run zygo down --now -- repo";
    assert!(t.screen().replace(['\r', '\n'], "").contains(line), "{}", t.screen());
    assert!(a.pid().is_none());
    assert_eq!(rig.lines(&["list-sessions", "-F", "#{session_name}"]), ["zygo-view-mine"]);
}
