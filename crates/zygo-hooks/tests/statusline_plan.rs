//! SL-10: the hook collects the plan (status line design SL§6.6): `common_dir` in the git part of the cache, and the
//! bounded plan read in `collect`. Acceptance items 22, 23 and 23a in the hook.
//!
//! Each case that calls `collect` runs it in a child process (`hud_child`) whose working folder is the case folder and
//! whose stdin is `{}`: the cwd is then the same with or without the stdin, so the 200 ms stdin wait does not set it
//! (D79 n). The child asserts that `collect` returns before its deadline; no test measures a duration.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::Value;
use tempfile::TempDir;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::statusline::Settings;
use zygo_hooks::statusline::data::collect;
use zygo_hooks::statusline::render::{render, ColorMode, HudData, IconSet, Outcome, RenderEnv};
use zygo_proxy::client::SessionStatus;
use zygo_work::plan::{self, Plan};
use zygo_work::plan_report::Report;
use zygo_work::repo;

/// The clock of the child runs (`ZYGO_TEST_NOW`).
const T: u64 = 1_800_000_000;
/// The variable that makes `hud_child` run; its value is the session directory.
const CHILD_VAR: &str = "ZYGO_TEST_PLANHUD_SESSION";

// ---- the child ----

/// The `Paths` of a case: everything under `<base>`, the grandparent of the session directory `<base>/sessions/S1`.
fn paths_of(base: &Path) -> Paths {
    let (cache_dir, data_dir) = (base.join("cache"), base.join("data"));
    Paths {
        config_file: base.join("config.toml"),
        sessions_dir: base.join("sessions"),
        marketplaces_dir: cache_dir.join("marketplaces"),
        plugin_store: data_dir.join("plugins"),
        approvals_file: data_dir.join("approvals.toml"),
        usage_db: data_dir.join("usage.db"),
        cache_dir,
        data_dir,
    }
}

/// One `collect` in the working folder of this process, with stdin `{}` and a deadline of 3 s. It prints the plan,
/// the other fields of `HudData`, and whether the call returned before the deadline.
#[test]
#[ignore = "a child process of the planhud_ tests; it runs only with ZYGO_TEST_PLANHUD_SESSION"]
fn hud_child() {
    let Some(session) = std::env::var_os(CHILD_VAR) else { return };
    let dir = PathBuf::from(session);
    let paths = paths_of(dir.parent().unwrap().parent().unwrap());
    let deadline = Instant::now() + Duration::from_secs(3);
    let d = collect(Box::new(Cursor::new(b"{}".to_vec())), &dir, &paths, &|k| std::env::var_os(k), deadline, &|_, _| false);
    let in_time = Instant::now() < deadline;
    println!("\n@@plan={:?}", d.plan);
    println!("\n@@report={:?}", d.report);
    println!("\n@@now={}", d.now);
    println!("\n@@rest={:?}", HudData { plan: None, ..d });
    println!("\n@@in_time={in_time}");
}

/// A new session `<base>/<name>/sessions/S1` with a token and a `view.json`, and no `url` file.
fn session(base: &Path, name: &str) -> PathBuf {
    let dir = base.join(name).join("sessions").join("S1");
    let sd = SessionDir::new(dir.clone());
    sd.create().unwrap();
    sd.write_token("tok").unwrap();
    SessionView { session: "S1".into(), profile: Some("fast".into()), ..Default::default() }.save(&sd).unwrap();
    dir
}

/// The output of one child run.
struct Run {
    /// `{:?}` of `HudData.plan`.
    plan: String,
    /// `{:?}` of the `HudData` with `plan: None`.
    rest: String,
    /// `{:?}` of `HudData.report`.
    report: String,
    /// `HudData.now`.
    now: String,
}

/// Runs `hud_child` for `session` in `cwd` at `now`, with `vars`, and a stub folder first on `PATH` when given.
fn child(t: &Path, session: &Path, cwd: &Path, now: u64, vars: &[(&str, &str)], path_first: Option<&Path>) -> Run {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["--exact", "hud_child", "--ignored", "--nocapture", "--test-threads=1"]);
    c.current_dir(cwd.canonicalize().unwrap());
    for (k, _) in std::env::vars_os() {
        if k.to_str().is_some_and(|k| k.starts_with("ZYGO_TEST_") || k == "ZYGO_WORK" || k == "ZYGO_URL") {
            c.env_remove(k);
        }
    }
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    c.env(CHILD_VAR, session)
        .env("ZYGO_TEST_NOW", now.to_string())
        .env("ZYGO_TEST_GIT_BUDGET_MS", "2000")
        .env("ZYGO_TEST_PLAN_BUDGET_MS", "2000")
        .env("GIT_CEILING_DIRECTORIES", t.canonicalize().unwrap())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null);
    for (k, v) in vars {
        c.env(k, v);
    }
    if let Some(first) = path_first {
        let rest = std::env::var_os("PATH").unwrap_or_default();
        let joined = std::env::join_paths(std::iter::once(first.to_path_buf()).chain(std::env::split_paths(&rest))).unwrap();
        c.env("PATH", joined);
    }
    let out = c.output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "child failed: {text}\n{}", String::from_utf8_lossy(&out.stderr));
    let field = |key: &str| text.lines().find_map(|l| l.split_once(key).map(|(_, v)| v.to_string())).unwrap_or_else(|| panic!("no {key} in {text}"));
    assert_eq!(field("@@in_time="), "true", "collect returned after its deadline");
    Run { plan: field("@@plan="), rest: field("@@rest="), report: field("@@report="), now: field("@@now=") }
}

/// `{:?}` of `Some(p)`, the form of `Run.plan`.
fn some(p: Plan) -> String {
    format!("{:?}", Some(p))
}

/// The git part of the cache of `session`.
fn cached_git(session: &Path) -> Value {
    let v: Value = serde_json::from_slice(&std::fs::read(session.join("statusline.json")).unwrap()).unwrap();
    v["git"].clone()
}

fn far() -> Instant {
    Instant::now() + Duration::from_secs(3600)
}

// ---- fixtures ----

fn git(dir: &Path, args: &[&str]) {
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// `<parent>/<name>`: a repository on `main` with one commit.
fn repo_at(parent: &Path, name: &str) -> PathBuf {
    git(parent, &["init", "-q", "-b", "main", name]);
    let dir = parent.join(name);
    git(&dir, &["commit", "-q", "--allow-empty", "-m", "a"]);
    dir
}

/// `<root>/docs/work/<program>/graph.md`: a work graph with one open row `<id>`.
fn graph(root: &Path, program: &str, id: &str) -> PathBuf {
    let dir = root.join("docs/work").join(program);
    std::fs::create_dir_all(&dir).unwrap();
    let text = format!(
        "# Work Graph\n\n<!-- work-graph -->\n\n## Nodes\n\n\
         | ID | Node | Depends | State | Capability | Refs |\n\
         |----|------|---------|-------|------------|------|\n\
         | {id} | One row | — | TODO | implementation | — |\n"
    );
    let path = dir.join("graph.md");
    std::fs::write(&path, text).unwrap();
    path
}

/// `<root>/<rel>/graph.md`: a work graph with one open row `<id>`, in a folder of the caller's choice.
fn graph_at(root: &Path, rel: &str, id: &str) -> PathBuf {
    let path = graph(root, "tmp-x", id);
    let dir = root.join(rel);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::rename(&path, dir.join("graph.md")).unwrap();
    std::fs::remove_dir(path.parent().unwrap()).unwrap();
    dir.join("graph.md")
}

/// The plan of `program` at `root` by the production entry `plan::select` (rule 1); `None` unless it is that program.
fn read(root: &Path, program: &str, until: Instant) -> Option<Plan> {
    match plan::select(root, &plan::Picks { reported: Some(program), ..Default::default() }, until) {
        plan::Outcome::Plan(p) if p.program == program => Some(p),
        _ => None,
    }
}

/// The plan of `program` at `root`, which must exist.
fn expect(root: &Path, program: &str) -> Plan {
    read(root, program, far()).unwrap_or_else(|| panic!("no plan {program} at {}", root.display()))
}

/// A stub `git` in `<t>/bin` that appends its arguments to `<t>/git.log` and runs the real `git`.
#[cfg(unix)]
fn stub(t: &Path) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let real =
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).map(|d| d.join("git")).find(|p| p.is_file()).expect("a git on PATH");
    let (bin, log) = (t.join("bin"), t.join("git.log"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(&log, "").unwrap();
    let script = format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexec '{}' \"$@\"\n", log.display(), real.display());
    let file = bin.join("git");
    std::fs::write(&file, script).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    (bin, log)
}

fn log_lines(log: &Path) -> Vec<String> {
    std::fs::read_to_string(log).unwrap().lines().map(str::to_string).collect()
}

#[cfg(unix)]
fn mkfifo(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: `c` is a valid NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
}

fn tmp() -> TempDir {
    tempfile::tempdir().unwrap()
}

// ---- item 22 ----

/// Item 22: a session in a linked worktree gets the plan of the graph of the main worktree, the same `graph.md` that
/// gives its work item; the cache keeps the canonical `common_dir`.
#[test]
fn planhud_linked_worktree_reads_the_main_worktree_graph() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    git(&m, &["worktree", "add", "-q", "-b", "wt", "../wt"]);
    let wt = t.path().join("wt");
    graph(&m, "fx", "F-1");
    graph(&m, "gx", "G-1");
    let main_root = repo::checkout(&wt, far()).expect("a checkout").main_root;
    assert_eq!(main_root, m.canonicalize().unwrap());
    assert_eq!(read(&wt, "fx", far()), None, "the linked worktree has a graph of its own");

    let s = session(t.path(), "a");
    let run = child(t.path(), &s, &wt, T, &[("ZYGO_WORK", "work-graph:fx/F-1")], None);
    assert_eq!(run.plan, some(expect(&main_root, "fx")));
    let common = cached_git(&s)["common_dir"].as_str().map(PathBuf::from);
    assert_eq!(common, Some(main_root.join(".git")));

    // Two open programs and no `ZYGO_WORK`: rule 3 gives no plan.
    let s = session(t.path(), "b");
    assert_eq!(child(t.path(), &s, &wt, T, &[], None).plan, "None");
}

/// SL-1: a linked worktree whose own `docs/work` holds an open program, and a main worktree with no `docs/work`,
/// gives the counts of the worktree's program.
#[test]
fn planhud_linked_worktree_reads_its_own_graph() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    git(&m, &["worktree", "add", "-q", "-b", "wt", "../wt"]);
    let wt = t.path().join("wt");
    graph(&wt, "own", "O-1");
    let wt_root = repo::checkout(&wt, far()).expect("a checkout").top;
    let s = session(t.path(), "a");
    let run = child(t.path(), &s, &wt, T, &[], None);
    assert_eq!(run.plan, some(expect(&wt_root, "own")));
}

/// SL-1: a linked worktree with no `docs/work` shows the plan of the main worktree.
#[test]
fn planhud_linked_worktree_without_a_graph_reads_the_main_worktree() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    git(&m, &["worktree", "add", "-q", "-b", "wt", "../wt"]);
    let wt = t.path().join("wt");
    graph(&m, "fx", "F-1");
    let main_root = m.canonicalize().unwrap();
    let s = session(t.path(), "a");
    assert_eq!(child(t.path(), &s, &wt, T, &[], None).plan, some(expect(&main_root, "fx")));
}

/// SL-1: with an open program in both the worktree and the main worktree, the worktree's program wins.
#[test]
fn planhud_linked_worktree_program_wins_over_the_main_worktree() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    git(&m, &["worktree", "add", "-q", "-b", "wt", "../wt"]);
    let wt = t.path().join("wt");
    graph(&m, "fx", "F-1");
    graph(&wt, "own", "O-1");
    let wt_root = repo::checkout(&wt, far()).expect("a checkout").top;
    let s = session(t.path(), "a");
    assert_eq!(child(t.path(), &s, &wt, T, &[], None).plan, some(expect(&wt_root, "own")));
}

/// SL-1: a main checkout (not linked) reads its own graph, as before; the cache keeps its top folder.
#[test]
fn planhud_main_checkout_reads_its_own_graph() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    graph(&m, "fx", "F-1");
    let s = session(t.path(), "a");
    assert_eq!(child(t.path(), &s, &m, T, &[], None).plan, some(expect(&m, "fx")));
    assert_eq!(cached_git(&s)["top"].as_str().map(PathBuf::from), Some(m.canonicalize().unwrap()));
}

// ---- item 23 ----

/// Item 23: the run that makes the git part has only the two starts of the git worker; a run that takes the git part
/// from the cache gives the same plan and starts no process.
#[cfg(unix)]
#[test]
fn planhud_cached_git_part_gives_the_plan_and_starts_no_process() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    graph(&m, "fx", "F-1");
    let (bin, log) = stub(t.path());
    let s = session(t.path(), "a");
    let expected = some(expect(&m, "fx"));

    assert_eq!(child(t.path(), &s, &m, T, &[], Some(&bin)).plan, expected);
    let lines = log_lines(&log);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("rev-parse --path-format=absolute"), "{lines:?}");
    assert!(lines[1].contains("rev-list --left-right"), "{lines:?}");

    std::fs::write(&log, "").unwrap();
    assert_eq!(child(t.path(), &s, &m, T + 1, &[], Some(&bin)).plan, expected);
    assert_eq!(log_lines(&log), Vec::<String>::new(), "a cached git part started a process");
}

/// Item 23: a git part of an older zygo (no `common_dir`) gives no plan until the part is due again.
#[cfg(unix)]
#[test]
fn planhud_old_git_part_gives_no_plan_until_it_is_due() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    graph(&m, "fx", "F-1");
    let (bin, log) = stub(t.path());
    let s = session(t.path(), "a");
    let cwd = m.canonicalize().unwrap();
    let old = serde_json::json!({
        "v": 2, "at": T, "outcome": "ok", "retry_at": 0,
        "git": { "at": T, "cwd": cwd, "branch": "main", "linked": false },
    });
    std::fs::write(s.join("statusline.json"), old.to_string()).unwrap();

    assert_eq!(child(t.path(), &s, &m, T + 1, &[], Some(&bin)).plan, "None");
    assert_eq!(log_lines(&log), Vec::<String>::new());

    assert_eq!(child(t.path(), &s, &m, T + 30, &[], Some(&bin)).plan, some(expect(&m, "fx")));
    assert_eq!(log_lines(&log).len(), 2);
    assert_eq!(cached_git(&s)["common_dir"].as_str().map(PathBuf::from), Some(cwd.join(".git")));
}

// ---- item 23a ----

/// Item 23a: a FIFO at `graph.md` gives no plan, the other fields equal those of a run with no graph, and the call
/// returns before its deadline.
#[cfg(unix)]
#[test]
fn planhud_fifo_at_graph_gives_no_plan() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    let base = child(t.path(), &session(t.path(), "a"), &m, T, &[], None);
    assert_eq!(base.plan, "None");

    let path = graph(&m, "fx", "F-1");
    assert_eq!(child(t.path(), &session(t.path(), "b"), &m, T, &[], None).plan, some(expect(&m, "fx")));

    std::fs::remove_file(&path).unwrap();
    mkfifo(&path);
    let run = child(t.path(), &session(t.path(), "c"), &m, T, &[], None);
    assert_eq!(run.plan, "None");
    assert_eq!(run.rest, base.rest);
}

/// Item 23a: 65 program folders give no plan (only the first 64 are read; the open graph is the 65th).
#[test]
fn planhud_65_program_folders_give_no_plan() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    let base = child(t.path(), &session(t.path(), "a"), &m, T, &[], None);

    let names: Vec<String> = (0..64).map(|i| format!("p{i:02}")).collect();
    for name in &names {
        std::fs::create_dir_all(m.join("docs/work").join(name)).unwrap();
    }
    graph(&m, "p64", "F-1");
    let run = child(t.path(), &session(t.path(), "b"), &m, T, &[], None);
    assert_eq!(run.plan, "None");
    assert_eq!(run.rest, base.rest);

    std::fs::remove_dir(m.join("docs/work/p00")).unwrap();
    assert_eq!(child(t.path(), &session(t.path(), "c"), &m, T, &[], None).plan, some(expect(&m, "p64")));
}

/// Item 23a: the delay seam (a read that took more than the budget) gives no plan.
#[test]
fn planhud_delay_seam_gives_no_plan() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    let base = child(t.path(), &session(t.path(), "a"), &m, T, &[], None);

    graph(&m, "fx", "F-1");
    assert_eq!(child(t.path(), &session(t.path(), "b"), &m, T, &[], None).plan, some(expect(&m, "fx")));
    let run = child(t.path(), &session(t.path(), "c"), &m, T, &[("ZYGO_TEST_PLAN_DELAY_MS", "2000")], None);
    assert_eq!(run.plan, "None");
    assert_eq!(run.rest, base.rest);
}

// ---- the root rule ----

/// A bare repository (`common_dir` named `repo.git`) gives no plan, also when the worktree has a graph.
#[test]
fn planhud_bare_repository_gives_no_plan() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    graph(&m, "fx", "F-1");
    assert_eq!(child(t.path(), &session(t.path(), "a"), &m, T, &[], None).plan, some(expect(&m, "fx")));

    git(t.path(), &["clone", "-q", "--bare", "m", "repo.git"]);
    git(&t.path().join("repo.git"), &["worktree", "add", "-q", "../one"]);
    let one = t.path().join("one");
    graph(&one, "fx", "F-1");
    graph(t.path(), "fx", "F-1");
    expect(&one, "fx");
    assert_eq!(child(t.path(), &session(t.path(), "b"), &one, T, &[], None).plan, "None");
}

/// A folder in no repository has no git part and so no plan.
#[test]
fn planhud_no_git_part_gives_no_plan() {
    let t = tmp();
    let plain = t.path().join("plain");
    graph(&plain, "fx", "F-1");
    expect(&plain, "fx");
    assert_eq!(child(t.path(), &session(t.path(), "a"), &plain, T, &[], None).plan, "None");

    let m = repo_at(t.path(), "m");
    graph(&m, "fx", "F-1");
    assert_eq!(child(t.path(), &session(t.path(), "b"), &m, T, &[], None).plan, some(expect(&m, "fx")));
}

// ---- the render ----

/// Line 1 of the render does not change with a plan; during an execute run the plan adds line 2 (SL§6.8, SL-14,
/// L§6.12).
#[test]
fn planhud_render_line_1_does_not_change_with_a_plan() {
    const REPLY: &str = r#"{"session":"S1","profile":"p1","work":"ENG-42","used_context":412345,"effective_window":600000,"compact":600000,"cache_read_share":0.6,"expires_at":"2026-11-21T00:00:00Z","usage_note":null}"#;
    let status: SessionStatus = serde_json::from_str(REPLY).unwrap();
    let without = HudData { status: Some(status), outcome: Outcome::Ok, branch: Some("main".into()), in_run: true, ..Default::default() };
    let plan = Plan { program: "fx".into(), total: 3, done: 1, running: vec!["F-1".into()], ..Default::default() };
    let with = HudData { plan: Some(plan), ..without.clone() };
    let settings = Settings::default();
    for icons in [IconSet::Nerd, IconSet::Plain] {
        for color in [ColorMode::Off, ColorMode::Ansi16, ColorMode::Ansi256] {
            for width in 1..=200u16 {
                let env = RenderEnv { icons, color, width, force_panic: false };
                let a = render(&with, &env, &settings);
                let (line_1, _) = a.split_once('\n').unwrap_or_else(|| panic!("{icons:?} {color:?} {width}: {a:?}"));
                assert_eq!(line_1, render(&without, &env, &settings), "{icons:?} {color:?} {width}");
                assert_eq!(a.matches('\n').count(), 1, "{icons:?} {color:?} {width}: {a:?}");
            }
        }
    }
}

// ---- SL-14: the plan report in `collect` (status line design SL§6.7, SL§6.8, SL-D10) ----

/// Writes the report `{"v":1,"at":at,"text":"waiting on CI","program":program}` to the session folder.
fn report_file(session: &Path, at: u64, program: &str) {
    let v = serde_json::json!({ "v": 1, "at": at, "text": "waiting on CI", "program": program });
    std::fs::write(session.join(zygo_work::plan_report::FILE), v.to_string()).unwrap();
}

/// SL§6.7 "Read": `collect` reads the report of the session folder and gives the clock of the run; in a folder that is
/// not a repository the report is there and the plan is not.
#[test]
fn line2_collect_reads_the_report_and_now() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    graph(&m, "fx", "F-1");
    let s = session(t.path(), "a");
    report_file(&s, T, "fx");
    let run = child(t.path(), &s, &m, T, &[], None);
    let want = Report { at: T, text: "waiting on CI".into(), program: Some("fx".into()), round: None };
    assert_eq!(run.report, format!("{:?}", Some(want.clone())));
    assert_eq!(run.now, T.to_string());
    assert_eq!(run.plan, some(expect(&m, "fx")));

    let plain = t.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let s = session(t.path(), "b");
    report_file(&s, T, "fx");
    let run = child(t.path(), &s, &plain, T, &[], None);
    assert_eq!(run.report, format!("{:?}", Some(want)));
    assert_eq!(run.plan, "None");
}

/// Rule 1 of SL-D10: the program of the report comes before the program of `ZYGO_WORK`.
#[test]
fn line2_report_program_is_rule_1() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    graph(&m, "fx", "F-1");
    graph(&m, "gx", "G-1");
    let work = [("ZYGO_WORK", "work-graph:gx/G-1")];
    assert_eq!(child(t.path(), &session(t.path(), "a"), &m, T, &work, None).plan, some(expect(&m, "gx")));
    let s = session(t.path(), "b");
    report_file(&s, T, "fx");
    assert_eq!(child(t.path(), &s, &m, T, &work, None).plan, some(expect(&m, "fx")));
}

/// Rules 2 and 3 of SL-D10: a report program with no graph gives the program of `ZYGO_WORK`, else the one open program.
#[test]
fn line2_report_program_with_no_graph_gives_rule_2_or_3() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    graph(&m, "fx", "F-1");
    graph(&m, "gx", "G-1");
    let s = session(t.path(), "a");
    report_file(&s, T, "hx");
    assert_eq!(child(t.path(), &s, &m, T, &[("ZYGO_WORK", "work-graph:gx/G-1")], None).plan, some(expect(&m, "gx")));

    let n = repo_at(t.path(), "n");
    graph(&n, "fx", "F-1");
    let s = session(t.path(), "b");
    report_file(&s, T, "hx");
    assert_eq!(child(t.path(), &s, &n, T, &[], None).plan, some(expect(&n, "fx")));
}

/// SL-10 review L2: with the git part from the cache, the plan read starts before the wait for the status fetch, so a
/// fetch that hangs to the work end still gives the plan.
#[test]
fn line2_cached_git_part_starts_the_plan_read_before_the_status_fetch() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    graph(&m, "fx", "F-1");
    let s = session(t.path(), "a");
    let cwd = m.canonicalize().unwrap();
    let cached = serde_json::json!({
        "v": 2, "at": T, "outcome": "ok", "retry_at": 0,
        "git": { "at": T, "cwd": cwd, "branch": "main", "linked": false, "common_dir": cwd.join(".git") },
    });
    std::fs::write(s.join("statusline.json"), cached.to_string()).unwrap();
    let run = child(t.path(), &s, &m, T + 1, &[("ZYGO_TEST_STATUSLINE_BLOCK", "1")], None);
    assert_eq!(run.plan, some(expect(&m, "fx")));
}

// ---- the pick, the run graph and the ambiguous outcome (SL-D10 rules 2, 3 and 6) ----

/// Rule 6: two open programs and no pick give no plan and `ambiguous: Some(2)`; with the others closed there is a plan.
#[test]
fn pick_two_open_programs_are_ambiguous() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    graph(&m, "fx", "F-1");
    graph(&m, "gx", "G-1");
    let run = child(t.path(), &session(t.path(), "a"), &m, T, &[], None);
    assert_eq!(run.plan, "None");
    assert!(run.rest.contains("ambiguous: Some(2)"), "{}", run.rest);
    // A graph in another folder of `docs` counts too.
    graph_at(&m, "docs/sdlc/hx", "H-1");
    let run = child(t.path(), &session(t.path(), "b"), &m, T, &[], None);
    assert!(run.rest.contains("ambiguous: Some(3)"), "{}", run.rest);
    // With one open program only (the others are closed) there is a plan, and no `ambiguous`.
    for (dir, id) in [("docs/work/gx", "G-1"), ("docs/sdlc/hx", "H-1")] {
        let file = m.join(dir).join("graph.md");
        let closed =
            std::fs::read_to_string(&file).unwrap().replace(&format!("| {id} | One row | — | TODO"), &format!("| {id} | One row | — | DONE"));
        std::fs::write(&file, closed).unwrap();
    }
    let run = child(t.path(), &session(t.path(), "c"), &m, T, &[], None);
    assert_eq!(run.plan, some(expect(&m, "fx")));
    assert!(!run.rest.contains("ambiguous: Some"), "{}", run.rest);
}

/// Rule 2: the session verb's `overrides.json` pick comes over the launch pick of `view.json`; each comes over the
/// scan. With no pick the two open programs are ambiguous.
#[test]
fn pick_session_pick_over_launch_pick() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    graph(&m, "fx", "F-1");
    graph(&m, "gx", "G-1");
    graph_at(&m, "docs/sdlc/hx", "H-1");
    let s = session(t.path(), "a");
    let sd = SessionDir::new(s.clone());
    let launch = SessionView { session: "S1".into(), statusline: Some(serde_json::json!({ "program": "fx" })), ..Default::default() };
    launch.save(&sd).unwrap();
    assert_eq!(child(t.path(), &s, &m, T, &[], None).plan, some(expect(&m, "fx")), "the launch pick");
    let session_pick = zygo_core::overrides::Overrides { statusline: Some(serde_json::json!({ "program": "hx" })), ..Default::default() };
    session_pick.save(&sd).unwrap();
    let run = child(t.path(), &s, &m, T, &[], None);
    assert!(run.plan.contains("program: \"hx\""), "the session pick: {}", run.plan);
    // `reset` removes the key: the launch pick is back. A bad session value is ignored alone.
    zygo_core::overrides::Overrides { statusline: Some(serde_json::json!({ "program": "a/b" })), ..Default::default() }.save(&sd).unwrap();
    assert_eq!(child(t.path(), &s, &m, T, &[], None).plan, some(expect(&m, "fx")), "a bad session value");
}

/// Rule 3: the graph of the run record gives the plan when two programs are open; the report (rule 1) and the pick
/// (rule 2) come before it.
#[test]
fn pick_run_graph_gives_the_plan() {
    let t = tmp();
    let m = repo_at(t.path(), "m");
    graph(&m, "fx", "F-1");
    graph(&m, "gx", "G-1");
    graph_at(&m, "docs/sdlc/hx", "H-1");
    let s = session(t.path(), "a");
    zygo_work::lead_edit::start_run(&s, "execute-work", Some("docs/sdlc/hx/graph.md")).unwrap();
    let run = child(t.path(), &s, &m, T, &[], None);
    assert!(run.plan.contains("program: \"hx\""), "{}", run.plan);
    assert!(run.rest.contains("in_run: true") && run.rest.contains("ambiguous: None"), "{}", run.rest);
    report_file(&s, T, "gx");
    assert_eq!(child(t.path(), &s, &m, T, &[], None).plan, some(expect(&m, "gx")), "the report is rule 1");
}
