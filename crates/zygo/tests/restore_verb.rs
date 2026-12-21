//! `zygo restore` (zygo-restore R8, design §4.3, §4.4, §8 A4): the verb with a scratch state folder. No test starts an
//! agent or a terminal: the window command is a stub script, the terminal start is recorded, and tmux runs on a
//! private server.
#![cfg(unix)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use zygo::cmd::restore::{run_with, Ctx, RestoreArgs};
use zygo_core::paths::Paths;
use zygo_core::restore_record::{RestoreRecord, RestoreStore, EXPIRY_SECS};
use zygo_workspace::mux::testing::{require_tmux, PrivateServer};

const NOW: u64 = 2_000_000_000;

fn paths(root: &Path) -> Paths {
    Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("cache/sessions"),
        marketplaces_dir: root.join("cache/marketplaces"),
        plugin_store: root.join("data/plugins"),
        approvals_file: root.join("data/approvals.toml"),
        usage_db: root.join("data/usage.db"),
    }
}

struct Fx {
    dir: tempfile::TempDir,
    paths: Paths,
    stub: PathBuf,
    spawned: RefCell<Vec<Vec<String>>>,
}

impl Fx {
    fn new() -> Fx {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let stub = dir.path().join("zygo-stub");
        std::fs::write(&stub, "#!/bin/sh\nexec sleep 30\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        Fx { dir, paths, stub, spawned: RefCell::new(vec![]) }
    }

    fn store(&self) -> RestoreStore {
        RestoreStore::at(&self.paths)
    }

    fn ids(&self) -> Vec<String> {
        let mut v: Vec<String> = self.store().list().into_iter().map(|r| r.zygo_session).collect();
        v.sort();
        v
    }

    fn folder(&self, name: &str) -> PathBuf {
        let f = self.dir.path().join(name);
        std::fs::create_dir_all(&f).unwrap();
        f
    }

    fn rec(&self, id: &str, folder: &Path) -> RestoreRecord {
        RestoreRecord {
            zygo_session: id.into(),
            agent: "opencode".into(),
            agent_session: Some(format!("ses_{id}")),
            account: None,
            profile: None,
            folder: folder.into(),
            branch: None,
            args: vec![],
            launcher_pid: 999_999_999,
            launcher_token: Some("1".into()),
            started: NOW - 100,
            ending: None,
            written: NOW - 100,
            flags: vec![],
            resuming: None,
            agent_pid: None,
            agent_token: None,
            name: None,
            transport_override: None,
            style_override: None,
            work_size_override: None,
            role_effort_override: Default::default(),
        }
    }

    fn put(&self, rec: &RestoreRecord) {
        self.store().write_at(rec, rec.written).unwrap();
    }

    fn put_live(&self, id: &str, folder: &Path) {
        let mut live = self.rec(id, folder);
        live.launcher_pid = std::process::id() as i32;
        live.launcher_token = zygo_hooks::bg::start_token(live.launcher_pid);
        self.put(&live);
    }

    fn run(&self, tmux: Option<&Path>, socket: Option<&Path>, args: RestoreArgs) -> (i32, String, String) {
        self.run_team(tmux, socket, None, args)
    }

    fn run_team(&self, tmux: Option<&Path>, socket: Option<&Path>, team: Option<&str>, args: RestoreArgs) -> (i32, String, String) {
        let spawn = |argv: &[String]| -> std::io::Result<()> {
            self.spawned.borrow_mut().push(argv.to_vec());
            Ok(())
        };
        let ctx = Ctx {
            paths: self.paths.clone(),
            cwd: self.dir.path().to_path_buf(),
            zygo: self.stub.clone(),
            tmux: tmux.map(Path::to_path_buf),
            runtime_dir: None,
            home: self.dir.path().join("home"),
            socket: socket.map(Path::to_path_buf),
            team: team.map(|t| t.parse().unwrap()),
            now: NOW,
            spawn: &spawn,
        };
        let (mut out, mut err) = (String::new(), String::new());
        let code = run_with(&ctx, &args, &mut out, &mut err);
        (code, out, err)
    }
}

fn args(all: bool, discard: bool, sessions: &[&str]) -> RestoreArgs {
    RestoreArgs { all, discard, terminal: Some("none".into()), json: false, sessions: sessions.iter().map(|s| s.to_string()).collect() }
}

#[test]
fn list_omits_a_live_launcher_and_an_expired_record() {
    let fx = Fx::new();
    let f = fx.folder("proj");
    fx.put(&fx.rec("OPEN1", &f));
    fx.put_live("LIVE1", &f);
    let mut old = fx.rec("OLD1", &f);
    old.written = NOW - EXPIRY_SECS - 1;
    fx.put(&old);
    let (code, out, _) = fx.run(None, None, args(false, false, &[]));
    assert_eq!(code, 0);
    assert!(out.contains("OPEN1"), "{out}");
    assert!(!out.contains("LIVE1"), "{out}");
    assert!(!out.contains("OLD1"), "{out}");
    assert!(out.contains("unknown"), "ending column: {out}");
    assert_eq!(fx.ids(), ["LIVE1", "OPEN1"], "the expired record is deleted, the live one stays");
}

#[test]
fn an_empty_list_says_so() {
    let fx = Fx::new();
    let (code, out, _) = fx.run(None, None, args(false, false, &[]));
    assert_eq!((code, out.contains("no restorable session")), (0, true), "{out}");
}

#[test]
fn discard_deletes_the_named_record_and_refuses_a_live_or_unknown_one() {
    let fx = Fx::new();
    let f = fx.folder("proj");
    fx.put(&fx.rec("A1", &f));
    fx.put(&fx.rec("B1", &f));
    fx.put_live("LIVE1", &f);
    let (code, _, _) = fx.run(None, None, args(false, true, &["A1"]));
    assert_eq!(code, 0);
    assert_eq!(fx.ids(), ["B1", "LIVE1"]);
    let (code, _, err) = fx.run(None, None, args(false, true, &["LIVE1", "../x", "NOPE"]));
    assert_eq!(code, 1);
    assert!(err.contains("LIVE1") && err.contains("running"), "{err}");
    assert!(err.contains("NOPE") && err.contains("../x"), "{err}");
    assert_eq!(fx.ids(), ["B1", "LIVE1"]);
}

#[test]
fn discard_with_no_session_is_a_usage_error() {
    let fx = Fx::new();
    let (code, _, err) = fx.run(None, None, args(false, true, &[]));
    assert_eq!(code, 2, "{err}");
}

#[test]
fn a_named_live_launcher_is_refused_by_name() {
    let fx = Fx::new();
    fx.put_live("LIVE1", &fx.folder("proj"));
    let (code, out, err) = fx.run(None, None, args(false, false, &["LIVE1"]));
    assert_eq!(code, 1, "{out}");
    assert!(err.contains("LIVE1") && err.contains("running"), "{err}");
    assert_eq!(fx.ids(), ["LIVE1"]);
}

#[test]
fn all_makes_one_window_for_each_record_and_prints_one_attach_line_for_each_tmux_session() {
    let Some(_) = require_tmux() else { return };
    let ps = PrivateServer::start();
    let fx = Fx::new();
    let (a, b) = (fx.folder("proj-a"), fx.folder("proj-b"));
    fx.put(&fx.rec("S1", &a));
    fx.put(&fx.rec("S2", &a));
    fx.put(&fx.rec("S3", &b));
    let (code, out, err) = fx.run(Some(ps.wrapper()), Some(ps.socket()), args(true, false, &[]));
    assert_eq!(code, 0, "{out}\n{err}");
    let windows = |s: &str| ps.run(&["list-windows", "-t", &format!("={s}"), "-F", "#{window_name}"]).unwrap();
    assert_eq!(windows("zygo-proj-a").lines().count(), 2, "{}", windows("zygo-proj-a"));
    assert_eq!(windows("zygo-proj-b").lines().count(), 1);
    let attach: Vec<&str> = out.lines().filter(|l| l.contains("attach -t")).collect();
    assert_eq!(attach.len(), 2, "{out}");
    assert!(attach.iter().any(|l| l.contains("=zygo-proj-a")) && attach.iter().any(|l| l.contains("=zygo-proj-b")), "{out}");
    assert!(fx.spawned.borrow().is_empty(), "terminal = none opens nothing");
    assert_eq!(fx.ids(), ["S1", "S2", "S3"], "restore closes no record: the resumed launch does (D19)");
    // The window runs the recorded launch again, with the agent's resume argument.
    let cmd = ps.run(&["list-panes", "-s", "-t", "=zygo-proj-b", "-F", "#{pane_start_command}"]).unwrap();
    assert!(cmd.contains("opencode") && cmd.contains("--session=ses_S3"), "{cmd}");
    assert!(cmd.contains("ZYGO_RESTORE_OF=S3"), "the window names the record it resumes: {cmd}");
    assert!(cmd.contains("-u ZYGO_WORKSPACE"), "the window clears the workspace of a running workspace's tmux session: {cmd}");
}

#[test]
fn a_named_session_resumes_only_that_one_and_a_second_run_adds_to_the_same_tmux_session() {
    let Some(_) = require_tmux() else { return };
    let ps = PrivateServer::start();
    let fx = Fx::new();
    let a = fx.folder("proj-a");
    fx.put(&fx.rec("S1", &a));
    fx.put(&fx.rec("S2", &a));
    let (code, _, err) = fx.run(Some(ps.wrapper()), Some(ps.socket()), args(false, false, &["S1"]));
    assert_eq!(code, 0, "{err}");
    assert_eq!(fx.ids(), ["S1", "S2"]);
    let w = ps.run(&["list-windows", "-t", "=zygo-proj-a", "-F", "#{window_name}"]).unwrap();
    assert_eq!(w.lines().count(), 1, "{w}");
    let (code, _, err) = fx.run(Some(ps.wrapper()), Some(ps.socket()), args(false, false, &["S2"]));
    assert_eq!(code, 0, "{err}");
    let w = ps.run(&["list-windows", "-t", "=zygo-proj-a", "-F", "#{window_name}"]).unwrap();
    assert_eq!(w.lines().count(), 2, "{w}");
}

#[test]
fn a_terminal_gets_one_open_command_and_prints_no_attach_line() {
    let Some(_) = require_tmux() else { return };
    let ps = PrivateServer::start();
    let fx = Fx::new();
    fx.put(&fx.rec("S1", &fx.folder("proj-a")));
    let mut a = args(true, false, &[]);
    a.terminal = Some("kitty".into());
    let (code, out, err) = fx.run(Some(ps.wrapper()), Some(ps.socket()), a);
    assert_eq!(code, 0, "{out}\n{err}");
    let spawned = fx.spawned.borrow();
    assert_eq!(spawned.len(), 1);
    assert_eq!(spawned[0][0], "kitty");
    assert!(spawned[0].iter().any(|w| w == "=zygo-proj-a"), "{:?}", spawned[0]);
    assert!(!out.contains("attach -t"), "{out}");
}

#[test]
fn without_tmux_each_session_gets_one_resume_line_and_nothing_starts() {
    let fx = Fx::new();
    let (a, b) = (fx.folder("proj-a"), fx.folder("proj-b"));
    fx.put(&fx.rec("S1", &a));
    fx.put(&fx.rec("S2", &b));
    let (code, out, err) = fx.run(None, None, args(true, false, &[]));
    assert_eq!(code, 0, "{err}");
    let lines: Vec<&str> = out.lines().filter(|l| l.contains("--session=")).collect();
    assert_eq!(lines.len(), 2, "{out}");
    assert!(lines[0].contains("proj-a") && lines[0].contains("--session=ses_S1"), "{out}");
    assert!(fx.spawned.borrow().is_empty());
    assert_eq!(fx.ids(), ["S1", "S2"], "a printed command keeps the record");
}

#[test]
fn a_claude_session_whose_transcript_is_gone_is_deleted_with_one_line() {
    let fx = Fx::new();
    let f = fx.folder("proj");
    let acct = fx.folder("acct");
    std::fs::create_dir_all(acct.join("projects/-proj")).unwrap();
    let mut gone = fx.rec("G1", &f);
    gone.agent = "claude-code".into();
    gone.account = Some(acct.clone());
    gone.agent_session = Some("11111111-1111-4111-8111-111111111111".into());
    fx.put(&gone);
    let mut kept = gone.clone();
    kept.zygo_session = "K1".into();
    kept.agent_session = Some("22222222-2222-4222-8222-222222222222".into());
    fx.put(&kept);
    std::fs::write(acct.join("projects/-proj/22222222-2222-4222-8222-222222222222.jsonl"), "{}\n").unwrap();
    let (code, out, _) = fx.run(None, None, args(true, false, &[]));
    assert_eq!(code, 0);
    assert_eq!(out.lines().filter(|l| l.contains("G1")).count(), 1, "{out}");
    assert_eq!(fx.ids(), ["K1"], "the gone one is deleted; the other is only printed");
}

#[test]
fn a_folder_that_is_gone_keeps_its_record() {
    let Some(_) = require_tmux() else { return };
    let ps = PrivateServer::start();
    let fx = Fx::new();
    let a = fx.folder("proj-a");
    fx.put(&fx.rec("S1", &a));
    fx.put(&fx.rec("S2", &fx.dir.path().join("missing")));
    let (code, out, err) = fx.run(Some(ps.wrapper()), Some(ps.socket()), args(true, false, &[]));
    assert_eq!(code, 0, "{out}\n{err}");
    assert_eq!(fx.ids(), ["S1", "S2"]);
    assert!(out.contains("S2") && out.contains("is gone"), "{out}");
    let w = ps.run(&["list-windows", "-t", "=zygo-proj-a", "-F", "#{window_name}"]).unwrap();
    assert_eq!(w.lines().count(), 1, "{w}");
}

/// One `--all` run on the private server; the terminal start that the run made, and its stderr.
fn terminal_run(fx: &Fx, ps: &PrivateServer, team: Option<&str>, flag: Option<&str>) -> (Vec<Vec<String>>, String) {
    let mut a = args(true, false, &[]);
    a.terminal = flag.map(String::from);
    let (code, out, err) = fx.run_team(Some(ps.wrapper()), Some(ps.socket()), team, a);
    assert_eq!(code, 0, "{out}\n{err}");
    (fx.spawned.borrow().clone(), err)
}

#[test]
fn restore_terminal_resolves_flag_then_user_then_team() {
    let Some(_) = require_tmux() else { return };
    let ps = PrivateServer::start();
    let fx = Fx::new();
    fx.put(&fx.rec("S1", &fx.folder("proj-a")));
    let team = "[restore]\nterminal = \"konsole\"\n";
    // Team only.
    let (spawned, _) = terminal_run(&fx, &ps, Some(team), None);
    assert_eq!(spawned.len(), 1);
    assert_eq!(spawned[0][0], "konsole");
    // The user layer is over the team layer.
    fx.put(&fx.rec("S2", &fx.folder("proj-a")));
    std::fs::write(&fx.paths.config_file, "[restore]\nterminal = \"wezterm\"\n").unwrap();
    fx.spawned.borrow_mut().clear();
    let (spawned, _) = terminal_run(&fx, &ps, Some(team), None);
    assert_eq!(spawned[0][0], "wezterm");
    // The flag is over both.
    fx.put(&fx.rec("S3", &fx.folder("proj-a")));
    fx.spawned.borrow_mut().clear();
    let (spawned, _) = terminal_run(&fx, &ps, Some(team), Some("kitty"));
    assert_eq!(spawned[0][0], "kitty");
}

#[test]
fn a_bad_user_value_falls_to_the_team_value_with_one_warning() {
    let Some(_) = require_tmux() else { return };
    let ps = PrivateServer::start();
    let fx = Fx::new();
    fx.put(&fx.rec("S1", &fx.folder("proj-a")));
    std::fs::write(&fx.paths.config_file, "[restore]\nterminal = \"xterm\"\n").unwrap();
    let (spawned, err) = terminal_run(&fx, &ps, Some("[restore]\nterminal = \"konsole\"\n"), None);
    assert_eq!(spawned[0][0], "konsole");
    assert_eq!(err.lines().filter(|l| l.contains("ignored") && l.contains("xterm")).count(), 1, "{err}");
}

#[test]
fn a_session_made_on_a_workspace_socket_is_owned_by_that_workspace() {
    let Some(_) = require_tmux() else { return };
    let ps = PrivateServer::start();
    let fx = Fx::new();
    let repo = fx.folder("proj-g");
    let run_git = |args: &[&str]| {
        let st = std::process::Command::new("git").args(args).current_dir(&repo).status().unwrap();
        assert!(st.success(), "git {args:?}");
    };
    run_git(&["init", "-q"]);
    let (co, _, _) =
        zygo_workspace::up::find_checkout_with(&repo, std::time::Duration::from_secs(5), "git".as_ref(), &fx.paths.workspace_cache_dir()).unwrap();
    let id = zygo_workspace::identity::workspace_id(&co.common_dir);
    fx.put(&fx.rec("S1", &repo));
    let (code, out, err) = fx.run(Some(ps.wrapper()), Some(ps.socket()), args(false, false, &["S1"]));
    assert_eq!(code, 0, "{out}\n{err}");
    let owner = ps.run(&["show-options", "-v", "-t", "zygo-proj-g", "@zygo-ws"]).unwrap_or_default();
    assert_eq!(owner.trim(), id);
}

#[test]
fn a_record_that_a_restore_just_started_is_not_resumed_again_until_the_mark_is_old() {
    let Some(_) = require_tmux() else { return };
    let ps = PrivateServer::start();
    let fx = Fx::new();
    let a = fx.folder("proj-r");
    fx.put(&RestoreRecord { resuming: Some(NOW - 10), ..fx.rec("S1", &a) });
    fx.put(&RestoreRecord { resuming: Some(NOW - zygo_core::restore_record::RESUMING_SECS - 1), ..fx.rec("S2", &a) });
    let (_, out, _) = fx.run(Some(ps.wrapper()), Some(ps.socket()), args(false, false, &[]));
    assert!(!out.contains("S1") && out.contains("S2"), "{out}");
    let (code, out, err) = fx.run(Some(ps.wrapper()), Some(ps.socket()), args(true, false, &[]));
    assert_eq!(code, 0, "{out}\n{err}");
    assert_eq!(ps.run(&["list-windows", "-t", "=zygo-proj-r", "-F", "#{window_name}"]).unwrap().lines().count(), 1);
    let (code, _, err) = fx.run(Some(ps.wrapper()), Some(ps.socket()), args(false, false, &["S2"]));
    assert_eq!(code, 1, "S2 was just marked: {err}");
    assert!(err.contains("being resumed"), "{err}");
}

#[test]
fn a_record_whose_launcher_is_dead_but_whose_agent_lives_is_not_listed_or_resumed() {
    let fx = Fx::new();
    let a = fx.folder("proj-p");
    let pid = std::process::id() as i32;
    fx.put(&RestoreRecord { agent_pid: Some(pid), agent_token: zygo_hooks::bg::start_token(pid), ..fx.rec("S1", &a) });
    fx.put(&RestoreRecord { agent_pid: Some(pid), agent_token: Some("not-its-start".into()), ..fx.rec("S2", &a) });
    let (_, out, _) = fx.run(None, None, args(false, false, &[]));
    assert!(!out.contains("S1") && out.contains("S2"), "{out}");
    let (code, _, err) = fx.run(None, None, args(false, false, &["S1"]));
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("S1") && err.contains("running"), "{err}");
}
