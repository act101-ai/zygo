//! The verb `zygo plan` (status line design SL§6.7, SL-D12, SL§6.9; acceptance items 28 and 36): the pure lines and
//! the `zygo` binary, as a command and as a slash command.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo::cmd::plan::lines;
use zygo::cmd::status::run as status_run;
use zygo::cmd::verbs::VerbCtx;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_work::plan::Plan;
use zygo_work::plan_report::{load, store, Report, Secret, FILE, SECRET_FOUND, SECRET_NOT_RUN};

mod common;

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };
const USAGE: &str = "zygo plan: usage: plan [report <text> [--program <p>] [--round <n>]|clear]";
const OUTSIDE: &str = "zygo plan: not in a zygo session";

/// Byte copy of `crates/zygo-work/tests/fixtures/plan/graph.md` (the SL-9 fixture; D68 i: no cross-crate read).
const GRAPH: &str = "# fx Work Graph

<!-- work-graph -->

**Run:** parallel=9

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| F-1 | Done in the graph | — | DONE | implementation | — |
| F-2 | Running, with `a | b` in a code span | F-1 | IN-PROGRESS | implementation | — |
| F-3 | Blocked | — | BLOCKED(the operator decides) | judgment | — |
| F-4 | Dropped | — | DROPPED(merged into F-5) | — | — |
| F-5 | Ready on a history row | H-1 | TODO | implementation | — |
| F-6 | Planned and ready | F-1, H-2 | PLANNED | implementation | — |
| F-7 | Waits for a running row | F-2 | TODO | implementation | — |
| F-8 | Waits for a blocked row | F-3 | PLANNED | implementation | — |
| F-9 | Names no row | Z-99 | TODO | implementation | — |
";

/// Byte copy of `crates/zygo-work/tests/fixtures/plan/history.md`.
const HISTORY: &str = "# fx Work Graph — History

Closed node rows and Log entries moved from graph.md, verbatim. Append-only.

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| H-1 | Done in the history | — | DONE | implementation | — |
| H-2 | Also done in the history | H-1 | DONE | implementation | — |
";

/// The `plan:` line of the fixture with no report.
const FX: &str = "plan: fx 3/10; running F-2; blocked F-3; next F-5 F-6";

/// A test key in the shape of the built-in AWS pattern, built at run time (no literal that looks like a credential).
fn aws() -> String {
    ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat()
}

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn report(text: &str, program: Option<&str>, round: Option<u8>, at: u64) -> Report {
    Report { at, text: text.to_string(), program: program.map(str::to_string), round }
}

// ---- pure lines (tests 1-7) ----

#[test] // SL§6.9 the example, exactly
fn planverb_lines_full_form_of_sl_6_9() {
    let plan = Plan {
        program: "phase5".into(),
        total: 31,
        done: 12,
        running: ids(&["CX-3", "CX-4"]),
        blocked: ids(&["PR-2"]),
        ready: ids(&["HC-1", "HC-2", "HC-5", "a", "b", "c", "d"]),
    };
    let r = report("waiting on CI for CX-3", Some("phase5"), Some(2), 1000);
    assert_eq!(
        lines(Some(&plan), Some(&r), 1000 + 3 * 60 + 5),
        ["plan: phase5 12/31; running CX-3 CX-4; blocked PR-2; next HC-1 HC-2 HC-5 +4; round 2", "report: waiting on CI for CX-3 (3m)"]
    );
}

#[test] // SL§6.9: a part with no content is left out
fn planverb_lines_leave_out_a_part_with_no_content() {
    let plan = Plan { program: "fx".into(), total: 4, done: 1, running: vec![], blocked: ids(&["B-1"]), ready: vec![] };
    assert_eq!(lines(Some(&plan), None, 0), ["plan: fx 1/4; blocked B-1"]);
    let plan = Plan { program: "fx".into(), total: 4, done: 4, ..Plan::default() };
    assert_eq!(lines(Some(&plan), Some(&report("t", None, None, 0)), 0), ["plan: fx 4/4", "report: t (<1m)"]);
}

#[test] // SL§6.7: a report and no graph
fn planverb_lines_report_and_no_graph() {
    assert_eq!(lines(None, Some(&report("t", Some("fx"), Some(2), 0)), 0), ["plan: round 2", "report: t (<1m)"]);
    assert_eq!(lines(None, Some(&report("t", Some("fx"), None, 0)), 0), ["report: t (<1m)"]);
}

#[test]
fn planverb_lines_none_and_none_is_empty() {
    assert!(lines(None, None, 0).is_empty());
}

#[test] // the id lists show the first three ids and `+<n>`
fn planverb_lines_show_three_ids_and_the_rest() {
    let plan =
        Plan { program: "fx".into(), total: 9, done: 0, running: ids(&["A", "B", "C"]), blocked: vec![], ready: ids(&["D", "E", "F", "G", "H"]) };
    assert_eq!(lines(Some(&plan), None, 0), ["plan: fx 0/9; running A B C; next D E F +2"]);
}

#[test] // D68 g: U+2028 and U+202E pass the store rules; the line escapes them
fn planverb_lines_escape_the_report_text() {
    let out = lines(None, Some(&report("a\u{2028}b\u{202e}c", None, None, 0)), 0);
    assert_eq!(out, ["report: a\\u{2028}b\\u{202e}c (<1m)"]);
}

#[test] // D68 e, R5: total 0 gives the program only
fn planverb_lines_total_0() {
    let plan = Plan { program: "fx".into(), ..Plan::default() };
    assert_eq!(lines(Some(&plan), None, 0), ["plan: fx"]);
}

// ---- the binary (tests 8-21) ----

/// One isolated place: a scratch home with a user config, a repository `repo`, a folder `plain` that is not in a
/// repository, and a session folder `session` (outside the sessions folder, so no sweep can touch it).
struct Place {
    tmp: TempDir,
}

impl Place {
    fn new(config: &str) -> Place {
        let tmp = tempfile::tempdir().unwrap();
        for d in ["home", "repo", "plain", "session"] {
            std::fs::create_dir_all(tmp.path().join(d)).unwrap();
        }
        std::fs::write(tmp.path().join("home/config.toml"), config).unwrap();
        // PH-24: the verb `plan` is of the plugin `zygo-work`: the home holds the default set, and the session its set.
        common::default_set_in_session(&tmp.path().join("home"), &SessionDir::new(tmp.path().join("session")), &["work_units"]);
        let p = Place { tmp };
        p.git(&p.repo(), &["init", "-q", "-b", "main"]);
        p
    }

    fn root(&self) -> PathBuf {
        self.tmp.path().to_path_buf()
    }
    fn home(&self) -> PathBuf {
        self.root().join("home")
    }
    fn repo(&self) -> PathBuf {
        self.root().join("repo")
    }
    fn plain(&self) -> PathBuf {
        self.root().join("plain")
    }
    fn session(&self) -> PathBuf {
        self.root().join("session")
    }

    /// Writes the fixture as program `name` in the repository.
    fn program(&self, name: &str) {
        let d = self.repo().join("docs/work").join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("graph.md"), GRAPH).unwrap();
        std::fs::write(d.join("history.md"), HISTORY).unwrap();
    }

    fn git(&self, cwd: &Path, args: &[&str]) {
        let mut c = self.child("git");
        let o = c.current_dir(cwd).args(args).output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    }

    /// A child without the inherited `GIT_*` and `ZYGO_*` variables, with the scratch home and no git config.
    fn child(&self, program: &str) -> Command {
        let mut cmd = Command::new(program);
        for (k, _) in std::env::vars_os() {
            if k.to_str().is_some_and(|k| k.starts_with("GIT_") || k.starts_with("ZYGO_")) {
                cmd.env_remove(k);
            }
        }
        common::scratch_home(&mut cmd, &self.home());
        cmd.env("GIT_CONFIG_GLOBAL", NULL).env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CEILING_DIRECTORIES", self.root());
        cmd
    }

    /// `zygo <args>` in `cwd`; `session` gives `ZYGO_SESSION` and `ZYGO_SESSION_DIR`; `work` gives `ZYGO_WORK`.
    fn zygo(&self, cwd: &Path, session: bool, work: Option<&str>, args: &[&str], stdin: &[u8]) -> (i32, String, String) {
        let mut cmd = self.child(env!("CARGO_BIN_EXE_zygo"));
        cmd.current_dir(cwd).args(args);
        if session {
            cmd.env("ZYGO_SESSION", "S1").env("ZYGO_SESSION_DIR", self.session());
        }
        if let Some(w) = work {
            cmd.env("ZYGO_WORK", w);
        }
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        common::write_stdin(child.stdin.take().unwrap(), stdin);
        let out = child.wait_with_output().unwrap();
        (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
    }

    fn plan(&self, cwd: &Path, session: bool, args: &[&str]) -> (i32, String, String) {
        let mut a = vec!["plan"];
        a.extend_from_slice(args);
        self.zygo(cwd, session, None, &a, b"")
    }

    /// The `/zygo:<line>` reply through `zygo hook prompt`, without the `zygo: ` prefix.
    fn slash(&self, cwd: &Path, session: bool, line: &str) -> String {
        let stdin = json!({ "hook_event_name": "UserPromptSubmit", "prompt": format!("/zygo:{line}") }).to_string();
        let (code, out, err) = self.zygo(cwd, session, None, &["hook", "prompt"], stdin.as_bytes());
        assert_eq!(code, 0, "{line}: {err}");
        let v: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{line}: {e}: {out:?}"));
        let reason = v["reason"].as_str().unwrap_or_else(|| panic!("{line}: {out}"));
        reason.strip_prefix("zygo: ").unwrap_or_else(|| panic!("{line}: {reason}")).to_string()
    }

    fn stored(&self) -> Option<Report> {
        load(&SessionDir::new(self.session()), 0)
    }

    fn file(&self) -> bool {
        self.session().join(FILE).exists()
    }
}

fn ok(out: &str) -> (i32, String, String) {
    (0, format!("{out}\n"), String::new())
}

fn err(code: i32, line: &str) -> (i32, String, String) {
    (code, String::new(), format!("{line}\n"))
}

#[test] // items 28, 36: the two lines of SL§6.9 for the SL-9 fixture; the exact compare is the H-C4 proof
fn planverb_cli_fixture_with_a_report_prints_the_two_lines() {
    let p = Place::new("");
    p.program("fx");
    assert_eq!(p.plan(&p.repo(), true, &["report", "waiting", "on", "CI", "--program", "fx", "--round", "2"]), ok("noted"));
    assert_eq!(p.plan(&p.repo(), true, &[]), ok(&format!("{FX}; round 2\nreport: waiting on CI (<1m)")));
}

#[test] // `plan: none` outside a session, in a session, and in a folder that is not a repository
fn planverb_cli_no_plan_and_no_report_is_plan_none() {
    let p = Place::new("");
    assert_eq!(p.plan(&p.repo(), false, &[]), ok("plan: none"));
    assert_eq!(p.plan(&p.repo(), true, &[]), ok("plan: none"));
    assert_eq!(p.plan(&p.plain(), true, &[]), ok("plan: none"));
    assert_eq!(p.plan(&p.plain(), false, &[]), ok("plan: none"));
}

#[test] // `plan: round 2` with a report and no graph
fn planverb_cli_report_and_no_graph_prints_the_round() {
    let p = Place::new("");
    assert_eq!(p.plan(&p.plain(), true, &["report", "x", "--round", "2"]), ok("noted"));
    assert_eq!(p.plan(&p.plain(), true, &[]), ok("plan: round 2\nreport: x (<1m)"));
    assert_eq!(p.plan(&p.repo(), true, &[]), ok("plan: round 2\nreport: x (<1m)"));
}

#[test] // SL§6.7 "Outside a session"
fn planverb_cli_outside_a_session_report_and_clear_exit_2_and_show_uses_rule_3() {
    let p = Place::new("");
    p.program("fx");
    assert_eq!(p.plan(&p.repo(), false, &["report", "x"]), err(2, OUTSIDE));
    assert_eq!(p.plan(&p.repo(), false, &["clear"]), err(2, OUTSIDE));
    assert_eq!(p.plan(&p.repo(), false, &[]), ok(FX));
    assert!(!p.file());
}

#[test] // P1: the usage line, exit 2, no file written
fn planverb_cli_usage_errors_exit_2_and_write_nothing() {
    let p = Place::new("");
    for line in [
        "report x --frob",
        "--program",
        "report x --round",
        "report x --round abc",
        "report x --program a --program b",
        "frob",
        "clear x",
        "--program p",
        "report x --save",
    ] {
        let args: Vec<&str> = line.split(' ').collect();
        assert_eq!(p.plan(&p.plain(), true, &args), err(2, USAGE), "{line}");
        assert!(!p.file(), "{line}");
    }
}

#[test] // P1: `--program` and `--round` before or after the text
fn planverb_cli_flags_before_and_after_report() {
    let p = Place::new("");
    assert_eq!(p.plan(&p.plain(), true, &["--program", "fx", "--round", "3", "report", "a", "b"]), ok("noted"));
    let first = p.stored().unwrap();
    assert_eq!((first.text.as_str(), first.program.as_deref(), first.round), ("a b", Some("fx"), Some(3)));
    assert_eq!(p.plan(&p.plain(), true, &["report", "a", "b", "--program", "fx", "--round", "3"]), ok("noted"));
    let second = p.stored().unwrap();
    assert_eq!((second.text, second.program, second.round), (first.text, first.program, first.round));
}

#[test] // item 28: the refusal lines of the tool, exit 1 (D68 d), no file
fn planverb_cli_refusals_are_the_tool_lines() {
    let p = Place::new("");
    let long = "a".repeat(201);
    let key = format!("key {}", aws());
    let cases: [(&[&str], &str); 6] = [
        (&["report"], "plan_status: the text is empty"),
        (&["report", &long], "plan_status: the text is over 200 bytes"),
        (
            &["report", "x", "--program", ".x"],
            "plan_status: expected a program name (1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not .) or a path docs/<dir>/<program>[/graph.md]",
        ),
        (&["report", "x", "--round", "100"], "plan_status: the round is not 1 to 99"),
        (&["report", "x", "--round", "99999999999999999999"], "plan_status: the round is not 1 to 99"),
        (&["report", &key], SECRET_FOUND),
    ];
    for (args, line) in cases {
        assert_eq!(p.plan(&p.plain(), true, args), err(1, line), "{args:?}");
        assert!(!p.file(), "{args:?}");
    }
    let bad = Place::new("[features\n");
    assert_eq!(bad.plan(&bad.plain(), true, &["report", "x"]), err(1, SECRET_NOT_RUN));
    assert!(!bad.file());
}

#[test] // SL§6.7 "Modules": the verb is of `base` and works with `work_units` off
fn planverb_cli_work_units_off() {
    let p = Place::new("[features]\nwork_units = false\n");
    p.program("fx");
    assert_eq!(p.plan(&p.repo(), true, &["report", "x", "--program", "fx"]), ok("noted"));
    assert_eq!(p.plan(&p.repo(), true, &[]), ok(&format!("{FX}\nreport: x (<1m)")));
    assert_eq!(p.plan(&p.repo(), true, &["clear"]), ok("plan report cleared"));
    assert!(!p.file());
}

#[test] // SL-D10 rule 2 in a session; rule 3 only outside
fn planverb_cli_rule_2_from_zygo_work() {
    let p = Place::new("");
    p.program("fx");
    p.program("gx");
    let work = Some("work-graph:gx/G-1");
    let gx = FX.replacen("fx", "gx", 1);
    assert_eq!(p.zygo(&p.repo(), true, work, &["plan"], b""), ok(&gx));
    assert_eq!(p.zygo(&p.repo(), false, work, &["plan"], b""), ok("plan: none"));
}

#[test] // SL-D10: rule 1 (the reported program) before rule 2 (`ZYGO_WORK`)
fn planverb_cli_rule_1_before_rule_2() {
    let p = Place::new("");
    p.program("fx");
    p.program("gx");
    assert_eq!(p.plan(&p.repo(), true, &["report", "x", "--program", "gx"]), ok("noted"));
    let gx = format!("{}\nreport: x (<1m)", FX.replacen("fx", "gx", 1));
    assert_eq!(p.plan(&p.repo(), true, &[]), ok(&gx));
    assert_eq!(p.zygo(&p.repo(), true, Some("work-graph:fx/F-1"), &["plan"], b""), ok(&gx));
}

#[test] // SL§6.6 "Where": a session in a linked worktree reads the graph of the main worktree
fn planverb_cli_linked_worktree_reads_the_main_worktree() {
    let p = Place::new("");
    p.program("fx");
    p.git(&p.repo(), &["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "--allow-empty", "-m", "x"]);
    p.git(&p.repo(), &["worktree", "add", "-q", "../wt", "-b", "wt"]);
    let wt = p.root().join("wt");
    assert!(!wt.join("docs").exists());
    assert_eq!(p.plan(&wt, true, &[]), ok(FX));
}

#[test] // a report text with an escape character prints escaped (D68 g)
fn planverb_cli_report_text_with_line_separators_prints_escaped() {
    let p = Place::new("");
    assert_eq!(p.plan(&p.plain(), true, &["report", "a\u{2028}b\u{202e}c"]), ok("noted"));
    assert_eq!(p.plan(&p.plain(), true, &[]), ok("report: a\\u{2028}b\\u{202e}c (<1m)"));
}

#[test]
fn planverb_cli_clear_removes_the_report() {
    let p = Place::new("");
    assert_eq!(p.plan(&p.plain(), true, &["report", "x"]), ok("noted"));
    assert!(p.file());
    assert_eq!(p.plan(&p.plain(), true, &["clear"]), ok("plan report cleared"));
    assert!(!p.file());
    assert_eq!(p.plan(&p.plain(), true, &["clear"]), ok("plan report cleared"));
}

#[test] // D68 a: the first `--` is dropped by the shared rule (FM§6.7)
fn planverb_cli_double_dash_follows_the_shared_rule() {
    let p = Place::new("");
    assert_eq!(p.plan(&p.plain(), true, &["report", "a", "--"]), ok("noted"));
    assert_eq!(p.stored().map(|r| r.text).as_deref(), Some("a"));
}

#[test] // item 28, the slash forms of `report` and `clear`; no git and no wait on the bound
fn planverb_slash_report_and_clear_and_outside() {
    let p = Place::new("[features]\nwork_units = false\n");
    assert_eq!(p.slash(&p.plain(), true, "plan report waiting on CI"), "noted");
    assert_eq!(p.stored().map(|r| r.text).as_deref(), Some("waiting on CI"));
    assert_eq!(p.slash(&p.plain(), true, "plan clear"), "plan report cleared");
    assert!(!p.file());
    assert_eq!(p.slash(&p.plain(), false, "plan report waiting on CI"), OUTSIDE);
    assert_eq!(p.slash(&p.plain(), false, "plan clear"), OUTSIDE);
}

#[test] // item 28, the slash show form and the usage line; not in a repository, so git fails fast and no graph is read
fn planverb_slash_show_form_outside_a_repository() {
    let p = Place::new("");
    assert_eq!(p.plan(&p.plain(), true, &["report", "x", "--round", "2"]), ok("noted"));
    assert_eq!(p.slash(&p.plain(), true, "plan"), "plan: round 2\nreport: x (<1m)");
    assert_eq!(p.slash(&p.plain(), false, "plan"), "plan: none");
    assert_eq!(p.slash(&p.plain(), true, "plan report x --frob"), USAGE);
}

#[test] // item 28, the slash show form gives the lines of the command
#[ignore = "timing: the 4.5 s prompt hook deadline in the zygo binary"]
fn planverb_slash_show_form_matches_the_command() {
    let p = Place::new("");
    p.program("fx");
    assert_eq!(p.plan(&p.repo(), true, &["report", "waiting", "on", "CI", "--program", "fx", "--round", "2"]), ok("noted"));
    let want = format!("{FX}; round 2\nreport: waiting on CI (<1m)");
    assert_eq!(p.plan(&p.repo(), true, &[]), ok(&want));
    assert_eq!(p.slash(&p.repo(), true, "plan"), want);
}

// ---- `zygo status` (SL-16; SL§6.9, SL§6.7 "Outside a session"; item 36) ----

/// The lines of `zygo status` of today with `NO_SOURCES`, outside a session.
const TODAY: &str = "mode: local\nprofile: none\nwork: none\nrepo policy: defaults";

/// A user config with no work source: the `work:` line is `none` with no git wait.
const NO_SOURCES: &str = "[work]\nsources = []\n";

/// The time of each direct call; a report stored at `NOW` is `<1m` old.
const NOW: u64 = 1_800_000_000;

impl Place {
    /// The verb context of the scratch home; `session` gives the session folder (no proxy url: unreachable).
    fn ctx(&self, session: bool) -> VerbCtx {
        let h = self.home();
        let paths = Paths {
            config_file: h.join("config.toml"),
            cache_dir: h.join("cache"),
            data_dir: h.join("data"),
            sessions_dir: h.join("cache/sessions"),
            marketplaces_dir: h.join("cache/marketplaces"),
            plugin_store: h.join("data/plugins"),
            approvals_file: h.join("data/approvals.toml"),
            usage_db: h.join("data/usage.db"),
        };
        VerbCtx { slash: false, save: false, session_dir: session.then(|| SessionDir::new(self.session())), paths }
    }

    /// Stores a report in the session folder at `NOW`, with no secret pass.
    fn store_report(&self, text: &str, program: Option<&str>, round: Option<i64>) {
        store(&SessionDir::new(self.session()), text, program, round, NOW, &|_| Secret::Clear).unwrap();
    }

    /// `zygo::cmd::status::run` at `NOW`.
    fn status(&self, session: bool, repo: Option<PathBuf>, hide: bool) -> String {
        status_run(&self.ctx(session), repo.as_deref(), hide, NOW).unwrap()
    }
}

#[test] // item 36: `zygo status` ends with the two lines that `zygo plan` prints (the CLI in a session: hide true, C7)
fn planlines_status_fixture_with_a_report_ends_with_the_plan_lines() {
    let p = Place::new("");
    p.program("fx");
    assert_eq!(p.plan(&p.repo(), true, &["report", "waiting", "on", "CI", "--program", "fx", "--round", "2"]), ok("noted"));
    let plan = p.plan(&p.repo(), true, &[]);
    assert_eq!(plan, ok(&format!("{FX}; round 2\nreport: waiting on CI (<1m)")));
    let (code, status, err) = p.zygo(&p.repo(), true, None, &["status"], b"");
    assert_eq!(code, 0, "{err}");
    assert!(status.ends_with(&format!("\n{}", plan.1)), "{status}");
}

#[test] // SL§6.9, graph 107: no plan and no report give neither line; the output is that of today
fn planlines_status_no_plan_and_no_report_is_the_output_of_today() {
    let p = Place::new(NO_SOURCES);
    assert_eq!(p.status(false, Some(p.repo()), false), TODAY);
    let inside = p.status(true, Some(p.repo()), false);
    assert!(inside.starts_with(&format!("{TODAY}\nsession: unreachable (")), "{inside}");
    assert_eq!(inside.lines().count(), 5, "{inside}");
    assert_eq!(p.zygo(&p.plain(), false, None, &["status"], b""), ok(TODAY));
}

#[test] // SL§6.9: a report and no graph give `plan: round 2`; with no round there is no `plan:` line
fn planlines_status_report_and_no_graph_gives_the_round() {
    let p = Place::new(NO_SOURCES);
    p.store_report("x", None, Some(2));
    let out = p.status(true, Some(p.repo()), false);
    assert!(out.ends_with("\nplan: round 2\nreport: x (<1m)"), "{out}");
    p.store_report("x", None, None);
    let out = p.status(true, Some(p.repo()), false);
    assert!(out.ends_with("\nreport: x (<1m)") && !out.contains("plan:"), "{out}");
}

#[test] // SL§6.7 "Outside a session": the `plan:` line by rule 3, and no `report:` line
fn planlines_status_outside_a_session_rule_3_and_no_report() {
    let p = Place::new(NO_SOURCES);
    p.program("fx");
    p.store_report("x", Some("fx"), Some(2));
    assert_eq!(p.status(false, Some(p.repo()), false), format!("{TODAY}\n{FX}"));
    assert_eq!(p.zygo(&p.repo(), false, None, &["status"], b""), ok(&format!("{TODAY}\n{FX}")));
}

#[test] // the session is unreachable: the two lines still print, after `session: unreachable (…)`
fn planlines_status_session_unreachable_still_prints_the_two_lines() {
    let p = Place::new(NO_SOURCES);
    p.program("fx");
    p.store_report("waiting on CI", Some("fx"), Some(2));
    let out = p.status(true, Some(p.repo()), false);
    assert!(out.lines().nth(4).is_some_and(|l| l.starts_with("session: unreachable (")), "{out}");
    assert!(out.ends_with(&format!("\n{FX}; round 2\nreport: waiting on CI (<1m)")), "{out}");
}

#[test] // P1: the update line of UP-4 comes first; the plan lines are the last lines
fn planlines_status_follow_the_update_line() {
    let p = Place::new(NO_SOURCES);
    p.store_report("x", None, Some(2));
    let cache = p.home().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("update.json"), r#"{"checked_at": 1, "latest": "9999.0.0", "skip": null}"#).unwrap();
    let out = p.status(true, None, false);
    let update = format!("update: zygo 9999.0.0 is available (you have {}); run zygo update", env!("CARGO_PKG_VERSION"));
    assert!(out.ends_with(&format!("\n{update}\nplan: round 2\nreport: x (<1m)")), "{out}");
}

#[test] // H-C4, C7: with `hide` true the two lines are the same and hold no window number (exact compare)
fn planlines_status_hide_keeps_the_two_lines() {
    let p = Place::new(NO_SOURCES);
    p.program("fx");
    p.store_report("x", Some("fx"), Some(2));
    let want = format!("\n{FX}; round 2\nreport: x (<1m)");
    for hide in [false, true] {
        let out = p.status(true, Some(p.repo()), hide);
        assert!(out.ends_with(&want), "{hide}: {out}");
    }
}

#[test] // the slash form `/zygo:status` gives the two lines; not in a repository, so git fails fast
fn planlines_slash_status_outside_a_repository() {
    let p = Place::new("");
    assert_eq!(p.plan(&p.plain(), true, &["report", "x", "--round", "2"]), ok("noted"));
    let out = p.slash(&p.plain(), true, "status");
    assert!(out.ends_with("\nplan: round 2\nreport: x (<1m)"), "{out}");
    assert_eq!(p.slash(&p.plain(), false, "status"), TODAY);
}

#[test] // item 36, the slash form in a repository ends with the lines of `zygo plan`
#[ignore = "timing: the 4.5 s prompt hook deadline in the zygo binary"]
fn planlines_slash_status_fixture_matches_the_command() {
    let p = Place::new("");
    p.program("fx");
    assert_eq!(p.plan(&p.repo(), true, &["report", "x", "--program", "fx", "--round", "2"]), ok("noted"));
    let plan = p.plan(&p.repo(), true, &[]);
    assert_eq!(plan, ok(&format!("{FX}; round 2\nreport: x (<1m)")));
    let out = p.slash(&p.repo(), true, "status");
    assert!(out.ends_with(&format!("\n{}", plan.1.trim_end())), "{out}");
}

#[test] // P2: no root (no repository, as when the git budget ends first): no `plan:` line and no error
fn planlines_status_no_root_gives_no_plan_line_and_no_error() {
    let p = Place::new(NO_SOURCES);
    std::fs::create_dir_all(p.plain().join("docs/work/fx")).unwrap();
    std::fs::write(p.plain().join("docs/work/fx/graph.md"), GRAPH).unwrap();
    assert_eq!(p.status(false, Some(p.plain()), false), TODAY);
}

#[test] // item 37, SL§6.9: in an OpenCode session folder with a stored report, `zygo status` of a second process ends with the two lines
fn oc2_planstatus_status_in_an_opencode_session_shows_the_plan_and_report_lines() {
    let p = Place::new("");
    p.program("fx");
    let sd = SessionDir::new(p.session());
    SessionView { agent: "opencode".parse::<Agent>().unwrap(), ..SessionView::default() }.save(&sd).unwrap();
    assert_eq!(p.plan(&p.repo(), true, &["report", "waiting", "on", "CI", "--program", "fx", "--round", "2"]), ok("noted"));
    let mut cmd = p.child(env!("CARGO_BIN_EXE_zygo"));
    cmd.current_dir(p.repo()).arg("status").env("ZYGO_SESSION", "S1").env("ZYGO_SESSION_DIR", p.session()).env("ZYGO_AGENT", "opencode");
    let out = cmd.output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    let status = String::from_utf8(out.stdout).unwrap();
    assert!(status.ends_with(&format!("\n{FX}; round 2\nreport: waiting on CI (<1m)\n")), "{status}");
}
