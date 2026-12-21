//! K§6.2.7, K§6.8 flow 1 (CC-11 review round 1, F1-F3): the release gate is the step directly after the CLI shim, at
//! each entry point of the binary. `zygo <verb>` refuses a client below the bar before the update check, the `--name`
//! grammar and the hand-start checks; `zygo ws run` runs no update check for a pane whose saved client is below the bar,
//! and refuses the record that it launches (the read of W§8.2 step 1, after the update check) before the launch options
//! and the program folder of a resume; `zygo config check` reports a pane of the repository loadout (approved workspace
//! files) below the bar. The client below the bar is a shipped client named by the `test-hooks` variable `ZYGO_TEST_BELOW_BAR` (K-C5: stub agents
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
/// E§8 (automatic enlistment): `--name` outside a git repository. It takes the place of the M§6 line `--name needs a
/// pane of a workspace`: a launch in a repository is now a direct member and takes the name.
const NAME_NEEDS_REPO: &str = "zygo: --name needs a git repository; nothing started\n";

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// The K§6.2.7 line of `a`, with its newline.
fn gate_line(a: Agent) -> String {
    format!("zygo: {} is below the conformance bar; see docs/conformance.md\n", a.spec().name)
}

/// The shipped supported clients, never an empty set.
fn clients() -> Vec<Agent> {
    let v: Vec<Agent> = Agent::ALL.into_iter().filter(|a| a.spec().supported).collect();
    assert!(v.len() >= 2, "another supported client exists");
    v
}

/// The other client of the shipped set.
fn other(a: Agent) -> Agent {
    clients().into_iter().find(|b| *b != a).expect("another supported client exists")
}

/// The environment of a run with the update check on: no opt-out value, a terminal assumed, and a release server
/// that refuses the connection, so a check that runs writes `update.json` (its `checked_at`) and nothing else.
fn check_on() -> Vec<(&'static str, OsString)> {
    vec![("ZYGO_NO_UPDATE_CHECK", OsString::new()), ("ZYGO_TEST_ASSUME_TTY", "1".into()), ("ZYGO_RELEASE_BASE", dead_port::closed_url().into())]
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
        // refusal of `--name` outside a pane and outside a git repository follows (E§8).
        let passes: [Vec<(&'static str, OsString)>; 2] =
            [vec![(BELOW_BAR, a.spec().id.into()), (PREVIEW, a.spec().id.into())], vec![(BELOW_BAR, other(a).spec().id.into())]];
        for extra in passes {
            let mut env = stub.clone();
            env.extend(extra.iter().cloned());
            let o = run(&h, &[verb, "--name", "elena"], &env);
            assert_eq!((o.status.code(), text(&o.stderr)), (Some(1), NAME_NEEDS_REPO.to_string()), "{a} with {extra:?}");
        }
        assert!(!out.join("argv.json").exists(), "{a}: no agent started");
        assert!(!h.store(WS_ID).dir().exists(), "{a}: no workspace state");
        checked += 1;
    }
    assert_eq!(checked, clients().len());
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
    assert_eq!(checked, clients().len());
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
        env.extend([("TMUX", tmux.into()), ("TMUX_PANE", "%1".into()), ("ZYGO_WORKSPACE", WS_ID.into()), (BELOW_BAR, a.spec().id.into())]);
        for args in [&[a.spec().verb][..], &[a.spec().verb, "--name", "elena"]] {
            let o = run(&h, args, &env);
            assert_eq!((o.status.code(), text(&o.stderr)), (Some(2), gate_line(a)), "{a} {args:?}");
            assert_eq!(std::fs::read(&state).unwrap(), before, "{a} {args:?}: the state was written");
        }
        assert!(!out.join("argv.json").exists(), "{a}: no agent started");
        checked += 1;
    }
    assert_eq!(checked, clients().len());
}

// ---- F3, review round 2 items 1-4: `zygo ws run` ----

/// How the member of pane KEY starts.
#[derive(Clone, Copy, Debug)]
enum Start {
    /// A new member: no agent session.
    Fresh,
    /// A resume of agent session `ses_1`, no saved program.
    Resume,
    /// A resume of `ses_1` whose saved program is a stub copy, so an OpenCode resume makes the program folder (AU61,
    /// D8).
    ResumeSaved,
}

/// The member record of client `a` for `start`.
fn member_of(h: &Harness, a: Agent, start: Start) -> MemberRecord {
    let mut m = MemberRecord::new(a);
    if matches!(start, Start::Resume | Start::ResumeSaved) {
        m.state = MemberState::Resumable;
        m.agent_session = Some("ses_1".into());
    }
    if matches!(start, Start::ResumeSaved) {
        let saved = h.root().join("saved");
        std::fs::create_dir_all(&saved).unwrap();
        std::fs::copy(common::stub_agent(), saved.join(a.spec().program)).unwrap();
        ready_exe(&saved.join(a.spec().program));
        m.program = Some(saved.join(a.spec().program));
    }
    m
}

/// Seeds the workspace with one pane KEY in `<root>/repo` whose member is `m`.
fn seed_pane(h: &Harness, m: &MemberRecord) {
    let repo = h.repo();
    h.seed(WS_ID, &mut |w| {
        w.panes = vec![Pane { key: KEY.into(), cwd: repo.clone(), kind: PaneKind::Agent(m.launch.kind), ..Default::default() }];
        w.members.clear();
        w.members.insert(KEY.into(), m.clone());
        w.tmux_socket = None;
    });
}

/// `PATH` = an empty folder (no client program).
fn empty_path(h: &Harness) -> (&'static str, OsString) {
    let empty = h.root().join("empty-path");
    std::fs::create_dir_all(&empty).unwrap();
    ("PATH", empty.into())
}

/// The environment of a `ws run`: the update check on, no client program on `PATH`.
fn ws_run_env(h: &Harness) -> Vec<(&'static str, OsString)> {
    let mut env = check_on();
    env.push(empty_path(h));
    env
}

const WS_RUN: [&str; 6] = ["ws", "run", "--ws-id", WS_ID, "--pane", KEY];

/// The W§8.2 step 7 line of a launch of `a` that ended before the agent started, with `code`.
fn not_started(a: Agent, code: i32) -> String {
    format!("zygo: the {} launch failed before the agent started (exit {code})\n", a.spec().verb)
}

/// `<workspace cache>/<WS_ID>/program/KEY` (AU61, D8).
fn program_dir(h: &Harness) -> PathBuf {
    h.root().join(".cache/zygo/workspaces").join(WS_ID).join("program").join(KEY)
}

#[test] // F3, round 2 items 2-4: a pane below the bar takes the `ws run` failure path before the update check and the
        // program folder: the K§6.2.7 line, the step 7 exit line (exit 2), the shell of step 8, and no write
fn a_ws_run_pane_below_the_bar_takes_the_failure_path_before_the_update_check() {
    let mut checked = 0;
    for a in clients() {
        for start in [Start::Fresh, Start::ResumeSaved] {
            let h = Harness::no_tmux();
            seed_pane(&h, &member_of(&h, a, start));
            let mut env = ws_run_env(&h);
            env.push((BELOW_BAR, a.spec().id.into()));
            let state = h.store(WS_ID).dir().join("workspace.json");
            let before = std::fs::read(&state).unwrap();
            let o = run(&h, &WS_RUN, &env);
            assert_eq!(text(&o.stderr), format!("{}{}", gate_line(a), not_started(a, 2)), "{a} {start:?}");
            assert!(!program_dir(&h).exists(), "{a} {start:?}: the program folder was made");
            assert!(!update_cache(&h).exists(), "{a} {start:?}: the update check ran");
            assert_eq!(std::fs::read(&state).unwrap(), before, "{a} {start:?}: the state was written");
            assert!(h.root().join("shell/cwd").exists(), "{a} {start:?}: the shell of step 8 ran");
            checked += 1;
        }
        // Control (item 3): with ZYGO_PREVIEW_CLIENT=<its id> the resume pane gets past the gate and the update check
        // runs; the launch stops at the program lookup (exit 13).
        let h = Harness::no_tmux();
        seed_pane(&h, &member_of(&h, a, Start::Resume));
        let mut env = ws_run_env(&h);
        env.extend([(BELOW_BAR, a.spec().id.into()), (PREVIEW, a.spec().id.into())]);
        let o = run(&h, &WS_RUN, &env);
        let err = text(&o.stderr);
        assert!(!err.contains("conformance bar"), "{a} preview: {err}");
        assert!(err.ends_with(&not_started(a, 13)), "{a} preview: {err}");
        assert!(update_cache(&h).exists(), "{a} preview: the update check did not run");
    }
    assert_eq!(checked, clients().len() * 2);
}

/// A hold point of the member gate (D9, `ZYGO_TEST_MEMBER_GATE`): `ws run` stops at `point` while the hold file exists.
struct Hold(PathBuf);

impl Hold {
    fn new(dir: &Path, point: &str) -> Hold {
        std::fs::create_dir_all(dir).unwrap();
        let p = dir.join(format!("{point}.hold"));
        std::fs::write(&p, "").unwrap();
        Hold(p)
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Starts `ws run` with `env` and the member gate (D9, `ZYGO_TEST_MEMBER_GATE`) held at `point`; returns once `ws run`
/// is there. When `ws run` exits before it gets there, the test fails at once with its exit status and stderr.
fn held_ws_run(h: &Harness, point: &str, env: &[(&'static str, OsString)]) -> (Guarded, Hold) {
    let gate = h.root().join("gate");
    let hold = Hold::new(&gate, point);
    let mut env = env.to_vec();
    env.push(("ZYGO_TEST_MEMBER_GATE", gate.clone().into()));
    let child = Guarded::spawn(h.zygo(&WS_RUN, &pairs(&env)));
    let t0 = Instant::now();
    while !gate.join(point).exists() {
        if child.has_exited("ws run") {
            let o = child.output("ws run");
            panic!("ws run exited before the hold point {point} ({}): {}", o.status, text(&o.stderr));
        }
        assert!(t0.elapsed() < Duration::from_secs(60), "ws run never reached the hold point {point}");
        std::thread::sleep(Duration::from_millis(20));
    }
    (child, hold)
}

/// Replaces the member record of pane KEY with `m`: a writer between the first read of `ws run` and the read of step 1.
fn write_member(h: &Harness, m: &MemberRecord) {
    h.store(WS_ID)
        .update(Duration::from_secs(5), &mut |w| {
            w.members.insert(KEY.into(), m.clone());
            Ok(())
        })
        .unwrap();
}

#[test] // round 3 (c), K§6.2.7: the gate reads the record that `ws run` launches. A write at the `update` hold point
        // makes the record a client below the bar; `ws run` refuses it with the K§6.2.7 line and the step 7 line, before the
        // program folder of its resume, and writes nothing
fn a_ws_run_gates_the_record_that_it_launches() {
    let mut checked = 0;
    for a in clients() {
        let b = other(a);
        let h = Harness::no_tmux();
        seed_pane(&h, &member_of(&h, a, Start::Resume));
        let mut env = ws_run_env(&h);
        env.push((BELOW_BAR, b.spec().id.into()));
        let (child, hold) = held_ws_run(&h, "update", &env);
        write_member(&h, &member_of(&h, b, Start::ResumeSaved));
        let state = h.store(WS_ID).dir().join("workspace.json");
        let before = std::fs::read(&state).unwrap();
        drop(hold);
        let o = child.output("ws run");
        let err = text(&o.stderr);
        assert!(err.ends_with(&format!("{}{}", gate_line(b), not_started(b, 2))), "{a} then {b}: {err}");
        assert_eq!(err.matches("conformance bar").count(), 1, "{a} then {b}: {err}");
        assert!(!program_dir(&h).exists(), "{a} then {b}: the program folder was made");
        assert!(update_cache(&h).exists(), "{a} then {b}: the first read was supported, so the update check runs");
        assert_eq!(std::fs::read(&state).unwrap(), before, "{a} then {b}: the state was written");
        assert!(h.root().join("shell/cwd").exists(), "{a} then {b}: the shell of step 8 did not run");
        checked += 1;
    }
    assert_eq!(checked, clients().len());
}

#[test] // round 3 F1, W§8.2 step 1: a supported pane launches the record that step 1 reads after the update check (step
        // 1a). A `ws forget-pane` at the `update` hold point removes the record, so `ws run` prints the no-record line and
        // launches nothing
fn a_ws_run_launches_the_record_read_after_the_update_check() {
    let mut checked = 0;
    for a in clients() {
        let h = Harness::no_tmux();
        seed_pane(&h, &member_of(&h, a, Start::Fresh));
        let (child, hold) = held_ws_run(&h, "update", &ws_run_env(&h));
        assert!(!update_cache(&h).exists(), "{a}: the update check ran before the hold point");
        let o = run(&h, &["ws", "forget-pane", KEY, "--name", "app"], &[]);
        assert_eq!(o.status.code(), Some(0), "{a}: ws forget-pane: {}", text(&o.stderr));
        drop(hold);
        let o = child.output("ws run");
        let err = text(&o.stderr);
        assert!(err.ends_with(&format!("zygo: pane {KEY} has no member record; started a shell\n")), "{a}: {err}");
        assert!(!err.contains("launch failed before the agent started"), "{a}: a launch ran: {err}");
        assert!(update_cache(&h).exists(), "{a}: the update check did not run");
        let cwd = std::fs::read_to_string(h.root().join("shell/cwd")).unwrap();
        assert_eq!(cwd.trim_end(), h.repo().to_str().unwrap(), "{a}: the shell of step 8");
        checked += 1;
    }
    assert_eq!(checked, clients().len());
}

#[test] // round 3 (b), W§8.2 step 1a, K§6.2.7: a pane whose saved client is below the bar when `ws run` starts runs no
        // update check. That first read refuses nothing: a write at the `update` hold point that makes the record a supported
        // client is launched (it stops at the program lookup, exit 13)
fn a_pane_below_the_bar_at_the_first_read_runs_no_update_check_and_refuses_nothing() {
    let mut checked = 0;
    for a in clients() {
        let b = other(a);
        let h = Harness::no_tmux();
        seed_pane(&h, &member_of(&h, a, Start::Fresh));
        let mut env = ws_run_env(&h);
        env.push((BELOW_BAR, a.spec().id.into()));
        let (child, hold) = held_ws_run(&h, "update", &env);
        write_member(&h, &member_of(&h, b, Start::Resume));
        drop(hold);
        let o = child.output("ws run");
        let err = text(&o.stderr);
        assert!(!err.contains("conformance bar"), "{a} then {b}: {err}");
        assert!(err.ends_with(&not_started(b, 13)), "{a} then {b}: {err}");
        assert!(!update_cache(&h).exists(), "{a} then {b}: the update check ran for a pane below the bar");
        checked += 1;
    }
    assert_eq!(checked, clients().len());
}

/// The saved launches of `a` that W§8.2 step 2 (`ws::member_launch_opts`) cannot map, each with the line that it prints:
/// a `compact` value that does not parse, and, for a client with a config dir variable, a fresh start whose saved
/// config dir is gone.
fn unmappable(h: &Harness, a: Agent) -> Vec<(MemberRecord, String)> {
    let verb = a.spec().verb;
    let mut m = member_of(h, a, Start::Fresh);
    m.launch.compact = Some("12x".into());
    let mut out = vec![(m, format!("zygo {verb}: bad --compact value `12x`: use <tokens>, <n>k or <n>m from 100k to 10m, or off\n"))];
    if a.spec().config_dir_env.is_some() {
        let gone = h.root().join("gone-config");
        let mut m = member_of(h, a, Start::Fresh);
        m.launch.config_dir = Some(gone.to_string_lossy().into_owned());
        out.push((m, format!("zygo {verb}: --config-dir {}: not a directory\n", gone.display())));
    }
    out
}

#[test] // round 3 F2, K§6.2.7: the gate comes before the launch options (W§8.2 step 2). A pane below the bar whose saved
        // launch cannot be mapped prints the K§6.2.7 line and the step 7 line, as every refusal does; past the gate, the same
        // record prints the mapping error
fn a_ws_run_refusal_comes_before_the_launch_options() {
    let mut cases = 0;
    for a in clients() {
        let n = unmappable(&Harness::no_tmux(), a).len();
        for i in 0..n {
            let h = Harness::no_tmux();
            let (m, line) = unmappable(&h, a).swap_remove(i);
            seed_pane(&h, &m);
            let state = h.store(WS_ID).dir().join("workspace.json");
            let before = std::fs::read(&state).unwrap();
            let mut env = ws_run_env(&h);
            env.push((BELOW_BAR, a.spec().id.into()));
            let o = run(&h, &WS_RUN, &env);
            assert_eq!(text(&o.stderr), format!("{}{}", gate_line(a), not_started(a, 2)), "{a} case {i}");
            assert!(!update_cache(&h).exists(), "{a} case {i}: the update check ran");
            assert_eq!(std::fs::read(&state).unwrap(), before, "{a} case {i}: the state was written");
            assert!(h.root().join("shell/cwd").exists(), "{a} case {i}: the shell of step 8 did not run");
            // Control: another client below the bar; this one passes the gate and step 2 prints its error.
            let mut env = ws_run_env(&h);
            env.push((BELOW_BAR, other(a).spec().id.into()));
            let o = run(&h, &WS_RUN, &env);
            assert!(text(&o.stderr).ends_with(&line), "{a} case {i} control: {}", text(&o.stderr));
            cases += 1;
        }
    }
    let with_dir = clients().iter().filter(|a| a.spec().config_dir_env.is_some()).count();
    assert!(with_dir > 0, "a client with a config dir variable exists");
    assert_eq!(cases, clients().len() + with_dir);
}

#[test] // round 3 F3, AU61, D8: an OpenCode resume with a saved program makes the program folder only past the gate.
        // Refused, it makes none; with ZYGO_PREVIEW_CLIENT=opencode it passes and makes it (held at the `launch` point, before
        // the agent starts, then killed: a launch past the program lookup is a timing test)
fn an_opencode_resume_makes_the_program_folder_only_past_the_gate() {
    let a: Agent = "opencode".parse().unwrap();
    let h = Harness::no_tmux();
    seed_pane(&h, &member_of(&h, a, Start::ResumeSaved));
    let mut env = ws_run_env(&h);
    env.push((BELOW_BAR, a.spec().id.into()));
    let o = run(&h, &WS_RUN, &env);
    assert_eq!(text(&o.stderr), format!("{}{}", gate_line(a), not_started(a, 2)));
    assert!(!program_dir(&h).exists(), "the refused pane made the program folder");
    let h = Harness::no_tmux();
    seed_pane(&h, &member_of(&h, a, Start::ResumeSaved));
    let mut env = ws_run_env(&h);
    env.extend([(BELOW_BAR, a.spec().id.into()), (PREVIEW, a.spec().id.into())]);
    let (child, hold) = held_ws_run(&h, "launch", &env);
    assert!(program_dir(&h).join(a.spec().program).exists(), "the pane past the gate made no program folder");
    drop(child);
    drop(hold);
}

#[test] // PR #286 review round 1 F1, W§8.2 step 1a, K§6.2.7: `ws run --shell` starts no client, so a pane whose saved
        // client is below the bar runs the update check and opens the shell of step 8 in its cwd, with no gate text
fn ws_run_shell_on_a_pane_below_the_bar_runs_the_update_check_and_opens_the_shell() {
    let mut checked = 0;
    for a in clients() {
        let h = Harness::no_tmux();
        seed_pane(&h, &member_of(&h, a, Start::Resume));
        let mut env = ws_run_env(&h);
        env.push((BELOW_BAR, a.spec().id.into()));
        let mut args = WS_RUN.to_vec();
        args.push("--shell");
        let o = run(&h, &args, &env);
        let err = text(&o.stderr);
        assert!(!err.contains("conformance bar"), "{a}: {err}");
        assert!(!err.contains("launch failed before the agent started"), "{a}: {err}");
        assert!(update_cache(&h).exists(), "{a}: the update check did not run");
        let cwd = std::fs::read_to_string(h.root().join("shell/cwd")).unwrap();
        assert_eq!(cwd.trim_end(), h.repo().to_str().unwrap(), "{a}: the shell of step 8");
        checked += 1;
    }
    assert_eq!(checked, clients().len());
}

/// A dead session folder under the sessions folder of the harness, every entry changed 25 hours ago, no lock on its
/// `pid`: the results sweep of the next `zygo` command (§10.1) deletes it.
fn stale_session(h: &Harness) -> PathBuf {
    let d = h.root().join(".cache/zygo/sessions/old-s");
    std::fs::create_dir_all(d.join("results")).unwrap();
    for f in ["results/f0", "token", "pid"] {
        std::fs::write(d.join(f), "x").unwrap();
    }
    let t = std::time::SystemTime::now() - Duration::from_secs(25 * 3600);
    for p in [d.join("results/f0"), d.join("token"), d.join("pid"), d.join("results"), d.clone()] {
        std::fs::OpenOptions::new().read(true).open(&p).unwrap().set_modified(t).unwrap();
    }
    d
}

#[test] // round 2 item 5: a refused `zygo <verb>` runs no sweep
fn a_refused_verb_sweeps_nothing() {
    let mut checked = 0;
    for a in clients() {
        let h = Harness::no_tmux();
        let old = stale_session(&h);
        let o = run(&h, &[a.spec().verb], &[(BELOW_BAR, a.spec().id.into())]);
        assert_eq!((o.status.code(), text(&o.stderr)), (Some(2), gate_line(a)), "{a}");
        assert!(old.join("results/f0").exists(), "{a}: the refused launch swept the results");
        // Control: a client that passes the gate sweeps, then stops at the program lookup (exit 13).
        let o = run(&h, &[a.spec().verb], &[empty_path(&h), (BELOW_BAR, other(a).spec().id.into())]);
        assert_eq!(o.status.code(), Some(13), "{a}: control: {}", text(&o.stderr));
        assert!(!old.exists(), "{a}: control: no sweep");
        checked += 1;
    }
    assert_eq!(checked, clients().len());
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
    let want: Vec<String> = (0..5).map(|i| format!("error: loadout.repository.window[0].pane[{i}].kind: {}", gate_line(a).trim_end())).collect();
    assert_eq!(repository_lines(&o), want, "{}{}", text(&o.stdout), text(&o.stderr));
    assert_eq!(o.status.code(), Some(11), "{}", text(&o.stderr));
    // The preview variable with its id clears it; another client below the bar is not in the loadout.
    for extra in [vec![(BELOW_BAR, a.spec().id.into()), (PREVIEW, a.spec().id.into())], vec![(BELOW_BAR, other(a).spec().id.into())]] {
        let o = config_check(&h, &c, &extra);
        assert_eq!(text(&o.stdout), "config ok\n", "{extra:?}: {}", text(&o.stderr));
        assert_eq!(o.status.code(), Some(0), "{extra:?}");
    }
}
