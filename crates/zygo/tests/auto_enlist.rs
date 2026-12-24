//! Automatic enlistment through the CLI: `zygo claude` and `zygo opencode` in a git repository, outside tmux, are
//! members with no pane of the workspace of that repository. Every run uses the scratch home of the workspace harness;
//! `bin/tmux` fails every call, so no test reaches a tmux server.
#![cfg(unix)]

mod common;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use common::workspace::{Guarded, Harness};
use serde_json::Value;
use zygo_core::Agent;
use zygo_workspace::enlist::name_candidates;
use zygo_workspace::identity::{valid_pane_key, workspace_id};
use zygo_workspace::state::{MemberState, Phase};

const NO_WS: &str = "no workspace for this session or folder";

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn json_file(p: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

fn until(bound: Duration, mut f: impl FnMut() -> bool) -> bool {
    let t0 = std::time::Instant::now();
    loop {
        if f() {
            return true;
        }
        if t0.elapsed() >= bound {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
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

/// The harness `PATH` is `bin` only: `bin/git` is a link to the `git` of the test process, so the launcher finds the
/// checkout as it does on an operator's `PATH`.
fn link_git(h: &Harness) {
    let git = std::env::split_paths(&std::env::var_os("PATH").unwrap()).map(|d| d.join("git")).find(|p| p.is_file()).expect("git on PATH");
    let _ = std::os::unix::fs::symlink(git, h.bin.join("git"));
}

/// `root/repo` as a repository with one commit, and the linked worktree `root/repo/.claude/worktrees/phase-5`.
fn repo(h: &Harness) -> (PathBuf, PathBuf) {
    link_git(h);
    let root = h.repo();
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["commit", "-q", "--allow-empty", "-m", "a"]);
    git(&root, &["worktree", "add", "-q", "-b", "side", ".claude/worktrees/phase-5"]);
    let side = root.join(".claude/worktrees/phase-5");
    (root, side)
}

/// A control-mode stub launch `zygo <verb>` in `cwd` (the stub stays until its `exit` step): the child, the stub
/// output folder and the control folder, after the stub started.
fn start(h: &Harness, kind: Agent, verb: &str, name: &str, cwd: &Path) -> (Guarded, PathBuf, PathBuf) {
    let (out, mut env) = h.stub(kind, name);
    let ctl = h.root().join("ctl").join(name);
    env.push(("ZYGO_STUB_CONTROL", ctl.clone().into_os_string()));
    let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let mut cmd = h.zygo(&[verb], &extra);
    cmd.current_dir(cwd);
    let child = Guarded::spawn(cmd);
    assert!(
        until(Duration::from_secs(30), || std::fs::read_to_string(ctl.join("done")).is_ok_and(|d| d.starts_with("start "))),
        "{name} did not start"
    );
    (child, out, ctl)
}

/// The session view the stub received.
fn view(out: &Path) -> Value {
    serde_json::from_str(json_file(&out.join("session.json"))["view.json"].as_str().unwrap()).unwrap()
}

/// The pid of the control stub at `ctl`.
fn stub_pid(ctl: &Path) -> i32 {
    std::fs::read_to_string(ctl.join("done")).unwrap().lines().next().unwrap().strip_prefix("start ").unwrap().parse().unwrap()
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 sends nothing; it only checks the process.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// The first derived names of the workspace `repo` with the id `id`, in order.
fn derived(id: &str) -> Vec<String> {
    name_candidates("repo", id)
}

/// `zygo <args>` in `cwd` with the session environment `env` of a launch (the values the stub received).
fn zygo_as(h: &Harness, cwd: &Path, env: &Value, args: &[&str]) -> (Option<i32>, String, String) {
    let vars: Vec<(&str, OsString)> = ["ZYGO_SESSION", "ZYGO_SESSION_DIR", "ZYGO_WORKSPACE", "ZYGO_PANE"]
        .into_iter()
        .filter_map(|k| env.get(k).and_then(Value::as_str).map(|v| (k, OsString::from(v))))
        .collect();
    let extra: Vec<(&str, &OsStr)> = vars.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let mut cmd = h.zygo(args, &extra);
    cmd.current_dir(cwd);
    let o = Guarded::spawn(cmd).output("zygo");
    (o.status.code(), text(&o.stdout), text(&o.stderr))
}

/// The rule: two sessions in one repository, one in the main checkout (Claude Code) and one in a linked worktree
/// (OpenCode), both outside tmux and with no `zygo up`. The state is created; each view has the marker; the members
/// have no pane and different names; `zygo workspace` and `zygo mail ls` answer for the session; mail to one name is
/// in that member's mailbox only; `zygo down` signals neither agent; the end of a session removes its record.
#[test]
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn enlist_a_session_in_a_repository_joins_its_workspace() {
    let h = Harness::no_tmux();
    let (root, side) = repo(&h);
    let id = workspace_id(&root.join(".git"));
    assert!(!h.store(&id).dir().exists());
    let (mut a, out_a, ctl_a) = start(&h, "claude-code".parse().unwrap(), "claude", "a", &root);
    let (mut b, out_b, ctl_b) = start(&h, "opencode".parse().unwrap(), "opencode", "b", &side);
    let (env_a, env_b) = (json_file(&out_a.join("env.json")), json_file(&out_b.join("env.json")));
    let (key_a, key_b) = (env_a["ZYGO_PANE"].as_str().unwrap().to_string(), env_b["ZYGO_PANE"].as_str().unwrap().to_string());
    // One workspace for the main checkout and the linked worktree.
    assert_eq!((env_a["ZYGO_WORKSPACE"].as_str(), env_b["ZYGO_WORKSPACE"].as_str()), (Some(id.as_str()), Some(id.as_str())));
    assert!(valid_pane_key(&key_a) && valid_pane_key(&key_b) && key_a != key_b, "{key_a} {key_b}");
    let names = derived(&id);
    let (name_a, name_b) = (names[0].as_str(), names[1].as_str());
    // The marker of each session view.
    for (out, key, name) in [(&out_a, &key_a, name_a), (&out_b, &key_b, name_b)] {
        let m = &view(out)["workspace"]["member"];
        assert_eq!((m["ws_id"].as_str(), m["pane"].as_str(), m["name"].as_str()), (Some(id.as_str()), Some(key.as_str()), Some(name)), "{m}");
        assert_eq!(m["direct"], Value::Bool(true), "{m}");
    }
    // The Claude Code member has the member hooks.
    assert!(std::fs::read_to_string(out_a.join("settings.json")).unwrap().contains("workspace --event prompt"));
    // The state: no tmux session, no pane, two members with no pane.
    let ws = h.store(&id).read().unwrap().unwrap();
    assert_eq!((ws.name.as_str(), ws.phase, ws.tmux_socket.clone(), ws.panes.len()), ("repo", Phase::Down, None, 0));
    for (key, session, name) in [(&key_a, &env_a["ZYGO_SESSION"], name_a), (&key_b, &env_b["ZYGO_SESSION"], name_b)] {
        let m = &ws.members[key];
        assert!(m.direct && m.name_derived);
        assert_eq!((m.state, m.zygo_session.as_deref(), m.name.as_deref()), (MemberState::Running, session.as_str(), Some(name)));
    }
    // `zygo workspace` and `zygo mail ls` with the session environment.
    let (code, out, err) = zygo_as(&h, &side, &env_b, &["workspace"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.starts_with("workspace repo: down\n") && out.contains(&key_a) && out.contains(&key_b) && !err.contains(NO_WS), "{out}{err}");
    let (code, out, err) = zygo_as(&h, &side, &env_b, &["mail", "ls"]);
    assert_eq!(code, Some(0), "{err}");
    let mut want = vec![format!("{key_a} {name_a} 0"), format!("{key_b} {name_b} 0")];
    want.sort();
    assert_eq!(out, format!("{}\n", want.join("\n")), "{err}");
    // `zygo ls`: the workspace, down, with two running agents.
    let (code, out, err) = zygo_as(&h, &root, &env_a, &["ls"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.contains("repo") && !err.contains("zygo:"), "{out}{err}");
    // Mail from `b` to the name of `a`: in the mailbox of `a` only.
    let mut send = h.zygo(
        &["mail", "send", name_a, "--subject", "hello", "-"],
        &[
            ("ZYGO_WORKSPACE", OsStr::new(&id)),
            ("ZYGO_PANE", OsStr::new(&key_b)),
            ("ZYGO_SESSION", OsStr::new(env_b["ZYGO_SESSION"].as_str().unwrap())),
            ("ZYGO_SESSION_DIR", OsStr::new(env_b["ZYGO_SESSION_DIR"].as_str().unwrap())),
        ],
    );
    send.current_dir(&side).stdin(std::process::Stdio::piped());
    let mut child = Guarded::spawn(send);
    common::write_stdin(child.stdin().unwrap(), b"the body\n");
    let o = child.output("zygo mail send");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    // E§5.7: the sender is told that zygo cannot wake a direct member.
    let line = text(&o.stdout);
    assert!(
        line.starts_with("sent ")
            && line.ends_with(&format!(" to {name_a} (no pane: zygo cannot wake it; it reads at its turn end or its next prompt)\n")),
        "{line}"
    );
    let (_, out, err) = zygo_as(&h, &root, &env_a, &["mail", "ls", name_a]);
    assert!(out.ends_with(&format!(" {name_b} hello\n")), "{out}{err}");
    let (_, out, _) = zygo_as(&h, &side, &env_b, &["mail", "ls", name_b]);
    assert_eq!(out, "no new messages\n");
    let (code, out, err) = zygo_as(&h, &side, &env_b, &["mail", "read"]);
    assert_eq!((code, out.as_str()), (Some(0), "no new messages\n"), "{err}");
    let (code, out, err) = zygo_as(&h, &root, &env_a, &["mail", "read"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.contains("the body"), "{out}");
    // `zygo down` and `zygo down --now`: no error line about a member, and no agent is signalled.
    let (pid_a, pid_b) = (stub_pid(&ctl_a), stub_pid(&ctl_b));
    for args in [&["down"][..], &["down", "--now"][..]] {
        let (code, _, err) = zygo_as(&h, &root, &Value::Null, args);
        assert!(code.is_some() && !err.contains(&key_a) && !err.contains(&key_b), "{args:?}: {err}");
        assert!(alive(pid_a) && alive(pid_b), "{args:?}");
    }
    let ws = h.store(&id).read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 2);
    assert!(ws.members.values().all(|m| m.direct && m.state == MemberState::Running && !m.clean_stop));
    // The end of `b`: its record goes; `a` stays.
    common::stub_control(&ctl_b, "exit 0").unwrap();
    assert_eq!(b.wait("zygo opencode").code(), Some(0));
    assert_eq!(h.store(&id).read().unwrap().unwrap().members.keys().collect::<Vec<_>>(), [&key_a]);
    common::stub_control(&ctl_a, "exit 0").unwrap();
    assert_eq!(a.wait("zygo claude").code(), Some(0));
    assert!(h.store(&id).read().unwrap().unwrap().members.is_empty());
}

/// A launch outside a repository has no marker, and no workspace state is made. A record of a dead session (a
/// launcher that was killed) does not stop the next launch in the repository: the launch removes it.
#[test]
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn enlist_outside_a_repository_there_is_no_marker_and_a_stale_record_goes() {
    let h = Harness::no_tmux();
    let agent: Agent = "claude-code".parse().unwrap();
    // Outside a repository: `root/plain`.
    let plain = h.root().join("plain");
    std::fs::create_dir(&plain).unwrap();
    let (out, env) = h.stub(agent, "plain");
    let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let mut cmd = h.zygo(&["claude"], &extra);
    cmd.current_dir(&plain);
    let o = Guarded::spawn(cmd).output("zygo claude");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let e = json_file(&out.join("env.json"));
    assert!(e.get("ZYGO_WORKSPACE").is_none() && e.get("ZYGO_PANE").is_none(), "{e}");
    assert!(view(&out)["workspace"].is_null());
    assert!(!std::fs::read_to_string(out.join("settings.json")).unwrap().contains("workspace --event"));
    assert!(!h.paths.workspaces_dir().exists() || std::fs::read_dir(h.paths.workspaces_dir()).unwrap().next().is_none());
    // A launcher that is killed leaves its record.
    let (root, _) = repo(&h);
    let id = workspace_id(&root.join(".git"));
    let (a, out_a, ctl_a) = start(&h, agent, "claude", "a", &root);
    let key_a = json_file(&out_a.join("env.json"))["ZYGO_PANE"].as_str().unwrap().to_string();
    let stub = stub_pid(&ctl_a);
    // SAFETY: both are children that this test started: the launcher, then its stub agent.
    unsafe {
        libc::kill(a.id() as i32, libc::SIGKILL);
        libc::kill(stub, libc::SIGKILL);
    }
    drop(a);
    assert!(h.store(&id).read().unwrap().unwrap().members.contains_key(&key_a));
    // The next launch succeeds, removes the stale record and takes the next name, not the freed one.
    let (mut b, out_b, ctl_b) = start(&h, agent, "claude", "b", &root);
    let key_b = json_file(&out_b.join("env.json"))["ZYGO_PANE"].as_str().unwrap().to_string();
    let ws = h.store(&id).read().unwrap().unwrap();
    assert_eq!(ws.members.keys().collect::<Vec<_>>(), [&key_b]);
    assert_eq!(ws.members[&key_b].name.as_ref(), Some(&derived(&id)[1]));
    common::stub_control(&ctl_b, "exit 0").unwrap();
    assert_eq!(b.wait("zygo claude").code(), Some(0));
}

// ---- E§11 step 5 through the CLI: the direct start of `launch_hand` ----

const NOT_IN: &str = "zygo: this session is not in the workspace: ";
const NOT_SAVED: &str = "zygo: this agent is not saved by the workspace: ";

/// A capture-mode stub launch `zygo <args>` (Claude Code) in `cwd` with the stub environment and `extra`: the output
/// and the stub output folder. The stub ends after its capture.
fn run(h: &Harness, name: &str, cwd: &Path, args: &[&str], extra: &[(&str, &OsStr)]) -> (std::process::Output, PathBuf) {
    let (out, env) = h.stub("claude-code".parse().unwrap(), name);
    let mut all: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    all.extend_from_slice(extra);
    let mut cmd = h.zygo(args, &all);
    cmd.current_dir(cwd);
    (Guarded::spawn(cmd).output("zygo claude"), out)
}

/// The launch was a direct member of the workspace `id`: the environment and the view marker; gives the key.
fn assert_direct(out: &Path, id: &str, name: &str) -> String {
    let e = json_file(&out.join("env.json"));
    let key = e["ZYGO_PANE"].as_str().unwrap_or_default().to_string();
    assert!(valid_pane_key(&key), "{e}");
    assert_eq!(e["ZYGO_WORKSPACE"].as_str(), Some(id));
    let m = &view(out)["workspace"]["member"];
    assert_eq!((m["pane"].as_str(), m["name"].as_str(), &m["direct"]), (Some(key.as_str()), Some(name), &Value::Bool(true)), "{m}");
    key
}

#[test] // E§5.1: outside tmux, in a repository: a direct member, with no line
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn enlist_start_outside_tmux_in_a_repository_is_a_direct_member() {
    let h = Harness::no_tmux();
    let (root, _) = repo(&h);
    let id = workspace_id(&root.join(".git"));
    let (o, out) = run(&h, "a", &root, &["claude"], &[]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(!text(&o.stderr).contains("workspace"), "{}", text(&o.stderr));
    assert_direct(&out, &id, &derived(&id)[0]);
    let ws = h.store(&id).read().unwrap().unwrap();
    assert!(ws.auto_enlisted && ws.members.is_empty());
}

#[test] // E§5.1: `hand_start` gives V1 in a pane of a tmux session that is not a workspace's: a direct member
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn enlist_start_in_a_pane_of_another_tmux_session_is_a_direct_member() {
    let h = Harness::no_tmux();
    let (root, _) = repo(&h);
    let id = workspace_id(&root.join(".git"));
    let tmux = format!("{},1,0", h.root().join("tmux/other").display());
    let (o, out) = run(&h, "a", &root, &["claude"], &[("TMUX", OsStr::new(&tmux)), ("TMUX_PANE", OsStr::new("%3"))]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(!text(&o.stderr).contains("workspace"), "{}", text(&o.stderr));
    assert_direct(&out, &id, &derived(&id)[0]);
}

#[test] // E§5.1: `hand_start` gives V1 when ZYGO_SESSION is set (a launch from an agent): a direct member
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn enlist_start_with_zygo_session_set_is_a_direct_member() {
    let h = Harness::no_tmux();
    let (root, _) = repo(&h);
    let id = workspace_id(&root.join(".git"));
    let (o, out) = run(&h, "a", &root, &["claude"], &[("ZYGO_SESSION", OsStr::new("01JPARENTSESSIONAAAAAAAAAA"))]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_direct(&out, &id, &derived(&id)[0]);
}

#[test] // W§5, E§5.3: a linked worktree is a member of the workspace of the main checkout, named by the workspace
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn enlist_linked_worktree_joins_the_workspace_of_the_main_checkout() {
    let h = Harness::no_tmux();
    let (root, side) = repo(&h);
    let id = workspace_id(&root.join(".git"));
    let (o, out) = run(&h, "a", &side, &["claude"], &[]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_direct(&out, &id, &derived(&id)[0]);
    let ws = h.store(&id).read().unwrap().unwrap();
    assert_eq!((ws.name.as_str(), ws.main_root.clone()), ("repo", root.clone()));
}

#[test] // E AU15: outside a git repository (git found): a plain launch, no line, no state
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn enlist_start_outside_git_is_a_plain_launch_with_no_state() {
    let h = Harness::no_tmux();
    link_git(&h);
    let plain = h.root().join("plain");
    std::fs::create_dir(&plain).unwrap();
    let (o, out) = run(&h, "a", &plain, &["claude"], &[]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(!text(&o.stderr).contains("workspace"), "{}", text(&o.stderr));
    let e = json_file(&out.join("env.json"));
    assert!(e.get("ZYGO_WORKSPACE").is_none() && e.get("ZYGO_PANE").is_none(), "{e}");
    assert!(view(&out)["workspace"].is_null());
    assert!(!h.paths.workspaces_dir().exists() || std::fs::read_dir(h.paths.workspaces_dir()).unwrap().next().is_none());
}

#[test] // E§8: `--name` outside a git repository stops the launch with one line, before any agent starts
fn enlist_name_outside_git_is_refused() {
    let h = Harness::no_tmux();
    link_git(&h);
    let plain = h.root().join("plain");
    std::fs::create_dir(&plain).unwrap();
    let (o, out) = run(&h, "a", &plain, &["claude", "--name", "elena"], &[]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    assert_eq!(text(&o.stderr), format!("{}\n", zygo_workspace::enlist::NAME_NEEDS_REPO));
    assert!(!out.join("argv.json").exists());
}

#[test] // E§5.3: two sessions in one folder at the same time get two names and two keys
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn enlist_two_starts_in_one_folder_get_two_names_and_two_keys() {
    let h = Harness::no_tmux();
    let (root, _) = repo(&h);
    let id = workspace_id(&root.join(".git"));
    let agent: Agent = "claude-code".parse().unwrap();
    let (mut a, out_a, ctl_a) = start(&h, agent, "claude", "a", &root);
    let (mut b, out_b, ctl_b) = start(&h, agent, "claude", "b", &root);
    let names = derived(&id);
    let key_a = assert_direct(&out_a, &id, &names[0]);
    let key_b = assert_direct(&out_b, &id, &names[1]);
    assert_ne!(key_a, key_b);
    let ws = h.store(&id).read().unwrap().unwrap();
    assert_eq!((ws.members[&key_a].name.as_deref(), ws.members[&key_b].name.as_deref()), (Some(names[0].as_str()), Some(names[1].as_str())));
    for (c, g) in [(&ctl_a, &mut a), (&ctl_b, &mut b)] {
        common::stub_control(c, "exit 0").unwrap();
        assert_eq!(g.wait("zygo claude").code(), Some(0));
    }
    assert!(h.store(&id).read().unwrap().unwrap().members.is_empty());
}

#[test] // E§5.1 (D-a): `--name` after a not-saved line of the hand start is a direct start; the line stays the one line
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn enlist_name_after_a_not_saved_line_is_a_direct_start() {
    let h = Harness::no_tmux();
    let (root, _) = repo(&h);
    let id = workspace_id(&root.join(".git"));
    // The state names the tmux server `root/tmux/s`; `$TMUX` names another one: the not-saved line, before any tmux call.
    h.seed(&id, &mut |w| {
        w.common_dir = root.join(".git");
        w.main_root = root.clone();
    });
    let tmux = format!("{},1,0", h.root().join("tmux/other").display());
    let extra = [("TMUX", OsStr::new(&tmux)), ("TMUX_PANE", OsStr::new("%1")), ("ZYGO_WORKSPACE", OsStr::new(&id))];
    let (o, out) = run(&h, "a", &root, &["claude", "--name", "elena"], &extra);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let err = text(&o.stderr);
    assert_eq!(err.lines().filter(|l| l.starts_with("zygo: ")).count(), 1, "{err}");
    assert!(err.starts_with(NOT_SAVED) && err.contains("tmux server"), "{err}");
    let key = assert_direct(&out, &id, "elena");
    let ws = h.store(&id).read().unwrap().unwrap();
    assert!(!ws.members.contains_key(&key) && ws.phase == Phase::Up);
}

#[test] // E§8: a git call that fails gives the line also when the state exists; the launch is a plain launch
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn enlist_git_failure_gives_the_line_also_when_the_state_exists() {
    use std::os::unix::fs::PermissionsExt;
    let h = Harness::no_tmux();
    let (root, _) = repo(&h);
    let id = workspace_id(&root.join(".git"));
    h.seed(&id, &mut |w| {
        w.common_dir = root.join(".git");
        w.main_root = root.clone();
    });
    let before = std::fs::read(h.store(&id).dir().join("workspace.json")).unwrap();
    // `bin/git`: `git worktree list` fails; each other call runs the git of the test process.
    let real = std::fs::read_link(h.bin.join("git")).unwrap();
    std::fs::remove_file(h.bin.join("git")).unwrap();
    let script = format!("#!/bin/sh\nfor a in \"$@\"; do [ \"$a\" = worktree ] && exit 1; done\nexec '{}' \"$@\"\n", real.display());
    std::fs::write(h.bin.join("git"), script).unwrap();
    std::fs::set_permissions(h.bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    common::workspace::ready_exe(&h.bin.join("git"));
    let (o, out) = run(&h, "a", &root, &["claude"], &[]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let err = text(&o.stderr);
    assert!(err.contains(&format!("{NOT_IN}git worktree list failed")), "{err}");
    let e = json_file(&out.join("env.json"));
    assert!(e.get("ZYGO_PANE").is_none(), "{e}");
    assert_eq!(std::fs::read(h.store(&id).dir().join("workspace.json")).unwrap(), before);
    // With `--name`: the same line, `; nothing started`, exit 1.
    let (o, out) = run(&h, "b", &root, &["claude", "--name", "elena"], &[]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    let err = text(&o.stderr);
    assert!(err.starts_with(&format!("{NOT_IN}git worktree list failed")) && err.ends_with("; nothing started\n"), "{err}");
    assert!(!out.join("argv.json").exists());
}

/// E AU5: `--name` in a repository, outside tmux, names the direct member; a name that a running session holds stops
/// the second launch with one line, and no agent starts.
#[test]
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn enlist_a_name_flag_names_the_direct_member() {
    let h = Harness::no_tmux();
    let (root, _) = repo(&h);
    let id = workspace_id(&root.join(".git"));
    let agent: Agent = "claude-code".parse().unwrap();
    let (out, mut env) = h.stub(agent, "a");
    let ctl = h.root().join("ctl").join("a");
    env.push(("ZYGO_STUB_CONTROL", ctl.clone().into_os_string()));
    let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let mut cmd = h.zygo(&["claude", "--name", "elena"], &extra);
    cmd.current_dir(&root);
    let mut a = Guarded::spawn(cmd);
    assert!(until(Duration::from_secs(30), || std::fs::read_to_string(ctl.join("done")).is_ok_and(|d| d.starts_with("start "))));
    let key = json_file(&out.join("env.json"))["ZYGO_PANE"].as_str().unwrap().to_string();
    let ws = h.store(&id).read().unwrap().unwrap();
    let m = &ws.members[&key];
    assert!(m.direct && !m.name_derived);
    assert_eq!(m.name.as_deref(), Some("elena"));
    assert_eq!(view(&out)["workspace"]["member"]["name"].as_str(), Some("elena"));
    // The name is held: the second launch stops.
    let (out_b, env_b) = h.stub(agent, "b");
    let extra_b: Vec<(&str, &OsStr)> = env_b.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let mut cmd = h.zygo(&["claude", "--name", "elena"], &extra_b);
    cmd.current_dir(&root);
    let o = Guarded::spawn(cmd).output("zygo claude --name elena");
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    assert!(text(&o.stderr).ends_with(&format!("zygo: name elena belongs to a running session ({key}); nothing started\n")), "{}", text(&o.stderr));
    assert!(!out_b.join("argv.json").exists());
    assert_eq!(h.store(&id).read().unwrap().unwrap().members.len(), 1);
    common::stub_control(&ctl, "exit 0").unwrap();
    assert_eq!(a.wait("zygo claude").code(), Some(0));
    assert!(h.store(&id).read().unwrap().unwrap().members.is_empty());
}
