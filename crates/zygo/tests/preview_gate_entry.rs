//! K§6.2.7, K§6.8 flow 1 (CC-11 review round 1, F1-F3): the release gate is the step directly after the CLI shim, at
//! each entry point of the binary. `zygo <verb>` refuses a client below the bar before the update check, the `--name`
//! grammar and the hand-start checks; `zygo ws run` refuses it before the update check and the program folder of a
//! resume; `zygo config check` reports a pane of the repository loadout (approved workspace files) below the bar. The
//! client below the bar is a shipped client named by the `test-hooks` variable `ZYGO_TEST_BELOW_BAR` (K-C5: stub agents
//! only). Every test runs the binary of a workspace harness, so the file is `cfg(unix)` (OP5).
#![cfg(unix)]
mod common;
mod dead_port;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use common::workspace::{ready_exe, Guarded, Harness, WS_ID};
use zygo_config::repo_def::{approve_workspace_in, check_default, SystemGit, Use};
use zygo_core::Agent;
use zygo_workspace::state::{MemberRecord, MemberState, Pane, PaneKind};

const KEY: &str = "kaaaaaaaa";
const BELOW_BAR: &str = "ZYGO_TEST_BELOW_BAR";
const PREVIEW: &str = "ZYGO_PREVIEW_CLIENT";
const NAME_NEEDS_PANE: &str = "zygo: --name needs a pane of a workspace; nothing started\n";

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// The K§6.2.7 line of `a`, with its newline.
fn gate_line(a: Agent) -> String {
    format!("zygo: {} is below the conformance bar; see docs/conformance.md\n", a.spec().name)
}

/// The shipped clients, never an empty set.
fn clients() -> [Agent; Agent::COUNT] {
    assert!(Agent::COUNT >= 2, "another client exists");
    Agent::ALL
}

/// The other client of the shipped set.
fn other(a: Agent) -> Agent {
    Agent::ALL.into_iter().find(|b| *b != a).expect("another client exists")
}

/// The environment of a run with the update check on: no opt-out value, a terminal assumed, and a release server
/// that refuses the connection, so a check that runs writes `update.json` (its `checked_at`) and nothing else.
fn check_on() -> Vec<(&'static str, OsString)> {
    vec![
        ("ZYGO_NO_UPDATE_CHECK", OsString::new()),
        ("ZYGO_TEST_ASSUME_TTY", "1".into()),
        ("ZYGO_RELEASE_BASE", dead_port::closed_url().into()),
    ]
}

fn pairs<'a>(v: &'a [(&'static str, OsString)]) -> Vec<(&'a str, &'a OsStr)> {
    v.iter().map(|(k, v)| (*k, v.as_os_str())).collect()
}

/// The update cache of the harness: the update check writes it on every check, failed or not.
fn update_cache(h: &Harness) -> PathBuf {
    h.root().join(".cache/zygo/update.json")
}

fn run(h: &Harness, args: &[&str], extra: &[(&'static str, OsString)]) -> Output {
    Guarded::spawn(h.zygo(args, &pairs(extra))).output(&args.join(" "))
}

// ---- F1: `zygo <verb>` ----

#[test] // F1, K§6.8 flow 1: the gate refuses before the `--name` grammar and the hand-start checks (exit 2, one line)
fn the_verb_gate_comes_before_the_name_grammar_and_the_hand_start() {
    let mut checked = 0;
    for a in clients() {
        let h = Harness::no_tmux();
        let (out, stub) = h.stub(a, "a");
        let verb = a.spec().verb;
        for name in ["elena", "Not A Name"] {
            let mut env = stub.clone();
            env.push((BELOW_BAR, a.spec().id.into()));
            let o = run(&h, &[verb, "--name", name], &env);
            assert_eq!((o.status.code(), text(&o.stderr)), (Some(2), gate_line(a)), "{a} --name {name:?}");
        }
        // Control: the preview variable with its id, or another client below the bar, passes the gate; the M§6
        // refusal of `--name` outside a pane follows.
        let passes: [Vec<(&'static str, OsString)>; 2] = [
            vec![(BELOW_BAR, a.spec().id.into()), (PREVIEW, a.spec().id.into())],
            vec![(BELOW_BAR, other(a).spec().id.into())],
        ];
        for extra in passes {
            let mut env = stub.clone();
            env.extend(extra.iter().cloned());
            let o = run(&h, &[verb, "--name", "elena"], &env);
            assert_eq!((o.status.code(), text(&o.stderr)), (Some(1), NAME_NEEDS_PANE.to_string()), "{a} with {extra:?}");
        }
        assert!(!out.join("argv.json").exists(), "{a}: no agent started");
        assert!(!h.store(WS_ID).dir().exists(), "{a}: no workspace state");
        checked += 1;
    }
    assert_eq!(checked, Agent::COUNT);
}

#[test] // F1: the gate refuses before the update check of `zygo <verb>`
fn the_verb_gate_comes_before_the_update_check() {
    let mut checked = 0;
    for a in clients() {
        let h = Harness::no_tmux();
        let mut env = check_on();
        env.push((BELOW_BAR, a.spec().id.into()));
        let o = run(&h, &[a.spec().verb], &env);
        assert_eq!((o.status.code(), text(&o.stderr)), (Some(2), gate_line(a)), "{a}");
        assert!(!update_cache(&h).exists(), "{a}: the update check ran");
        // Control: a client that passes the gate runs the check (the cache is written), then its launch, which stops
        // at the program lookup (exit 13: `PATH` is an empty folder).
        let empty = h.root().join("empty-path");
        std::fs::create_dir_all(&empty).unwrap();
        let mut env = check_on();
        env.extend([(BELOW_BAR, other(a).spec().id.into()), ("PATH", empty.into())]);
        let o = run(&h, &[a.spec().verb], &env);
        assert_eq!(o.status.code(), Some(13), "{a}: control: {}", text(&o.stderr));
        assert!(update_cache(&h).exists(), "{a}: control");
        checked += 1;
    }
    assert_eq!(checked, Agent::COUNT);
}

#[test] // F1: in a workspace pane, the gate refuses before the hand-start checks; the state is not written
fn the_verb_gate_in_a_workspace_pane_prints_one_line_and_writes_nothing() {
    let mut checked = 0;
    for a in clients() {
        let h = Harness::no_tmux();
        h.seed(WS_ID, &mut |_| {});
        let state = h.store(WS_ID).dir().join("workspace.json");
        let before = std::fs::read(&state).unwrap();
        let (out, mut env) = h.stub(a, "a");
        let tmux = format!("{},1,0", h.socket().display());
        env.extend([
            ("TMUX", tmux.into()),
            ("TMUX_PANE", "%1".into()),
            ("ZYGO_WORKSPACE", WS_ID.into()),
            (BELOW_BAR, a.spec().id.into()),
        ]);
        for args in [&[a.spec().verb][..], &[a.spec().verb, "--name", "elena"]] {
            let o = run(&h, args, &env);
            assert_eq!((o.status.code(), text(&o.stderr)), (Some(2), gate_line(a)), "{a} {args:?}");
            assert_eq!(std::fs::read(&state).unwrap(), before, "{a} {args:?}: the state was written");
        }
        assert!(!out.join("argv.json").exists(), "{a}: no agent started");
        checked += 1;
    }
    assert_eq!(checked, Agent::COUNT);
}

// ---- F3: `zygo ws run` ----

/// The member of pane KEY of a seeded workspace: `a`, resumable with agent session `ses_1`, its saved program a stub
/// copy, `PATH` with no client program, so an OpenCode resume makes the program folder (AU61, D8). Returns the
/// environment of the run, with the update check on.
fn resumable_pane(h: &Harness, a: Agent) -> Vec<(&'static str, OsString)> {
    let saved = h.root().join("saved");
    std::fs::create_dir_all(&saved).unwrap();
    std::fs::copy(common::stub_agent(), saved.join(a.spec().program)).unwrap();
    ready_exe(&saved.join(a.spec().program));
    let mut m = MemberRecord::new(a);
    m.state = MemberState::Resumable;
    m.agent_session = Some("ses_1".into());
    m.program = Some(saved.join(a.spec().program));
    let repo = h.repo();
    h.seed(WS_ID, &mut |w| {
        w.panes = vec![Pane { key: KEY.into(), cwd: repo.clone(), kind: PaneKind::Agent(a), ..Default::default() }];
        w.members.clear();
        w.members.insert(KEY.into(), m.clone());
        w.tmux_socket = None;
    });
    let empty = h.root().join("empty-path");
    std::fs::create_dir_all(&empty).unwrap();
    let mut env = check_on();
    env.push(("PATH", empty.into()));
    env
}

/// `<workspace cache>/<WS_ID>/program/KEY` (AU61, D8).
fn program_dir(h: &Harness) -> PathBuf {
    h.root().join(".cache/zygo/workspaces").join(WS_ID).join("program").join(KEY)
}

#[test] // F3: `ws run` refuses a pane below the bar before the update check and the program folder; then its shell
fn a_ws_run_resume_below_the_bar_runs_no_update_check_and_makes_no_program_folder() {
    let mut checked = 0;
    for a in clients() {
        let h = Harness::no_tmux();
        let mut env = resumable_pane(&h, a);
        env.push((BELOW_BAR, a.spec().id.into()));
        let state = h.store(WS_ID).dir().join("workspace.json");
        let before = std::fs::read(&state).unwrap();
        let o = run(&h, &["ws", "run", "--ws-id", WS_ID, "--pane", KEY], &env);
        let err = text(&o.stderr);
        assert_eq!(err.matches(&gate_line(a)).count(), 1, "{a}: {err}");
        assert!(!err.contains("launch failed"), "{a}: the launcher was reached: {err}");
        assert!(!program_dir(&h).exists(), "{a}: the program folder was made");
        assert!(!update_cache(&h).exists(), "{a}: the update check ran");
        assert_eq!(std::fs::read(&state).unwrap(), before, "{a}: the state was written");
        assert!(h.root().join("shell").exists(), "{a}: the shell of step 8 ran");
        checked += 1;
    }
    assert_eq!(checked, Agent::COUNT);
}

// ---- F2: `zygo config check` ----

/// `git -C <dir> <args>` with no user or system config and a fixed identity; asserts success.
fn git(dir: &Path, args: &[&str]) {
    let o = Command::new("git")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TEMPLATE_DIR", "")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .args(["-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-C"])
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("git on PATH");
    assert!(o.status.success(), "git {args:?}: {}", text(&o.stderr));
}

/// A clone `<root>/fx/c` (no checkout) whose default branch holds `.zygo/workspace.toml` = `version = 1` (the R§9.2
/// default set: five panes of `Agent::DEFAULT`), approved in the approvals file of the harness.
fn approved_files(h: &Harness) -> PathBuf {
    let t = h.root().join("fx");
    let (o, w, c) = (t.join("o.git"), t.join("w"), t.join("c"));
    std::fs::create_dir_all(w.join(".zygo")).unwrap();
    git(&t, &["init", "-q", "--bare", "-b", "main", o.to_str().unwrap()]);
    git(&w, &["init", "-q", "-b", "main"]);
    std::fs::write(w.join(".zygo/workspace.toml"), "version = 1\n").unwrap();
    git(&w, &["add", ".zygo/workspace.toml"]);
    git(&w, &["commit", "-q", "-m", "c"]);
    git(&w, &["remote", "add", "origin", "../o.git"]);
    git(&w, &["push", "-q", "origin", "main"]);
    git(&t, &["clone", "-q", "--no-checkout", "o.git", "c"]);
    let found = zygo_work::repo::checkout(&c, Instant::now() + Duration::from_secs(60)).unwrap();
    let id = zygo_workspace::identity::workspace_id(&found.common_dir);
    let digest = match check_default(&c, &id, &t.join("none.toml"), &SystemGit) {
        Use::NotApproved { digest, .. } => digest,
        u => panic!("not NotApproved: {u:?}"),
    };
    approve_workspace_in(&h.root().join(".local/share/zygo/approvals.toml"), &id, &digest).unwrap();
    c
}

/// `zygo config check` in `dir` with `extra`; `git` is on `PATH` for the read of the workspace files.
fn config_check(h: &Harness, dir: &Path, extra: &[(&'static str, OsString)]) -> Output {
    let git = which::which("git").expect("git on PATH");
    let path = std::env::join_paths([h.root().join("bin"), git.parent().unwrap().to_path_buf()]).unwrap();
    let mut env = extra.to_vec();
    env.push(("PATH", path));
    env.push(("GIT_CONFIG_GLOBAL", "/dev/null".into()));
    env.push(("GIT_CONFIG_NOSYSTEM", "1".into()));
    let mut c = h.zygo(&["config", "check"], &pairs(&env));
    c.current_dir(dir);
    Guarded::spawn(c).output("config check")
}

/// The stdout lines of `config check` that name the repository loadout.
fn repository_lines(o: &Output) -> Vec<String> {
    text(&o.stdout).lines().filter(|l| l.contains("loadout.repository")).map(String::from).collect()
}

#[test] // F2, F5, K§6.2.7: a pane of the approved repository loadout below the bar is a `config check` error
fn config_check_reports_a_repository_loadout_pane_below_the_bar() {
    let h = Harness::no_tmux();
    let c = approved_files(&h);
    let a = Agent::DEFAULT;
    let o = config_check(&h, &c, &[(BELOW_BAR, a.spec().id.into())]);
    let want: Vec<String> = (0..5)
        .map(|i| format!("error: loadout.repository.window[0].pane[{i}].kind: {}", gate_line(a).trim_end()))
        .collect();
    assert_eq!(repository_lines(&o), want, "{}{}", text(&o.stdout), text(&o.stderr));
    assert_eq!(o.status.code(), Some(11), "{}", text(&o.stderr));
    // The preview variable with its id clears it; another client below the bar is not in the loadout.
    for extra in [vec![(BELOW_BAR, a.spec().id.into()), (PREVIEW, a.spec().id.into())], vec![(BELOW_BAR, other(a).spec().id.into())]] {
        let o = config_check(&h, &c, &extra);
        assert_eq!(text(&o.stdout), "config ok\n", "{extra:?}: {}", text(&o.stderr));
        assert_eq!(o.status.code(), Some(0), "{extra:?}");
    }
}
