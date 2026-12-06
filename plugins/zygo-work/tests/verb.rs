//! The verbs `plan` and `lead-edit` of the plugin (PH-24) on the build machine: the tests of
//! `crates/zygo/src/cmd/plan.rs` and `crates/zygo/src/cmd/lead_edit.rs` that moved with the code.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zygo_work::lead::{self, Base};
use zygo_work::plan_report::Secret;
use zygo_work::verb::{self, Action, Facts, Plan, Report, VerbOut};
use zygo_work::StdHost;

fn v(s: &[&str]) -> Vec<String> {
    s.iter().map(|t| t.to_string()).collect()
}

/// The verb `name` in the form `form` (`cli` or `slash`) with `tokens`, in the session folder `dir`.
fn call(dir: &Path, name: &str, form: &str, tokens: &[&str], facts: &Facts) -> VerbOut {
    let mut host = StdHost::new(dir.to_path_buf());
    host.now = facts.now;
    let mut args = v(&[form, "-"]);
    args.extend(v(tokens));
    verb::run(&host, dir, name, &args, facts)
}

#[test] // P1, D68 d
fn plan_parse_forms() {
    let rep = |t: &str, p: Option<&str>, r: Option<i64>| Action::Report { text: t.into(), program: p.map(str::to_string), round: r };
    assert_eq!(verb::parse(&v(&[])).unwrap(), Action::Show);
    assert_eq!(verb::parse(&v(&["clear"])).unwrap(), Action::Clear);
    assert_eq!(verb::parse(&v(&["report"])).unwrap(), rep("", None, None));
    assert_eq!(verb::parse(&v(&["report", "a", "-x", "b"])).unwrap(), rep("a -x b", None, None));
    assert_eq!(verb::parse(&v(&["--round", "-3", "report", "a"])).unwrap(), rep("a", None, Some(-3)));
    assert_eq!(verb::parse(&v(&["report", "a", "--program", "p", "b"])).unwrap(), rep("a b", Some("p"), None));
    for bad in [
        &["report", "a", "--frob"][..],
        &["--program"],
        &["report", "--program", "--round", "2"],
        &["report", "--round", "1.5"],
        &["report", "--round", "1", "--round", "2"],
        &["clear", "x"],
        &["--program", "p", "clear"],
        &["--round", "2"],
        &["frob"],
        &["report", "a", "--"],
    ] {
        assert_eq!(verb::parse(&v(bad)), Err(()), "{bad:?}");
    }
}

#[test] // SL§6.9: the plan line and the report line, escaped; `plan: none` with neither
fn plan_show_gives_the_lines_of_the_facts() {
    let d = tempfile::tempdir().unwrap();
    let plan = Plan { program: "gx".into(), total: 5, done: 2, running: v(&["G-1"]), blocked: vec![], ready: v(&["G-2", "G-3", "G-4", "G-5"]) };
    let report = Report { at: 100, text: "a\nb".into(), program: Some("gx".into()), round: Some(2) };
    let facts = Facts { session: true, now: 100 + 125, plan: Some(plan), report: Some(report), ..Default::default() };
    let out = call(d.path(), "plan", "cli", &[], &facts);
    assert_eq!(
        out,
        VerbOut { stdout: "plan: gx 2/5; running G-1; next G-2 G-3 G-4 +1; round 2\nreport: a\\nb (2m)".into(), stderr: String::new(), code: 0 }
    );
    let none = call(d.path(), "plan", "cli", &[], &Facts::default());
    assert_eq!(none.stdout, "plan: none");
}

#[test] // SL§6.7: `report` stores with the rules of the tool; `clear` removes; both refused outside a session
fn plan_report_and_clear() {
    let d = tempfile::tempdir().unwrap();
    let inside = Facts { session: true, now: 7, ..Default::default() };
    assert_eq!(
        call(d.path(), "plan", "cli", &["report", "in", "work", "--round", "3"], &inside),
        VerbOut { stdout: "noted".into(), stderr: String::new(), code: 0 }
    );
    let stored = std::fs::read_to_string(d.path().join("plan-status.json")).unwrap();
    assert_eq!(stored, r#"{"v":1,"at":7,"text":"in work","round":3}"#);
    let refused = call(d.path(), "plan", "cli", &["report", "x", "--round", "100"], &inside);
    assert_eq!((refused.code, refused.stderr.as_str()), (1, "plan_status: the round is not 1 to 99"));
    assert_eq!(call(d.path(), "plan", "cli", &["clear"], &inside).stdout, "plan report cleared");
    assert!(!d.path().join("plan-status.json").exists());
    assert_eq!(call(d.path(), "plan", "cli", &["clear"], &inside).code, 0, "a missing file is cleared");
    let outside = Facts::default();
    for tokens in [&["report", "x"][..], &["clear"]] {
        assert_eq!(call(d.path(), "plan", "cli", tokens, &outside), VerbOut { stdout: String::new(), stderr: verb::PLAN_OUTSIDE.into(), code: 2 });
    }
    assert_eq!(call(d.path(), "plan", "cli", &["frob"], &inside).code, 2);
    let mut host = StdHost::new(d.path().to_path_buf());
    host.secret = Secret::Finding;
    let found = verb::run(&host, d.path(), "plan", &v(&["cli", "-", "report", "x"]), &inside);
    assert_eq!((found.code, found.stderr.as_str()), (1, "plan_status: the text holds a secret; not stored"));
    let saved = verb::run(&StdHost::new(d.path().to_path_buf()), d.path(), "plan", &v(&["cli", "save"]), &inside);
    assert_eq!((saved.code, saved.stderr.as_str()), (2, verb::PLAN_USAGE));
}

fn base() -> Base {
    Base { head: "0123456789abcdef0123456789abcdef01234567".into(), lines: 60, files: 6 }
}

fn counted(_: &Path, _: Instant) -> Result<Option<(PathBuf, Base)>, String> {
    Ok(Some((PathBuf::from("/w"), base())))
}

fn not_counted(_: &Path, _: Instant) -> Result<Option<(PathBuf, Base)>, String> {
    Err("git diff: failed".into())
}

fn outside(_: &Path, _: Instant) -> Result<Option<(PathBuf, Base)>, String> {
    Ok(None)
}

fn later() -> Instant {
    Instant::now() + Duration::from_secs(3600)
}

/// L§6.11 "Who can reset": the shell form is refused before any other check; then the usage reply, the off reply and
/// the no-cwd reply, in that order. None of them writes a file.
#[test]
fn lead_edit_shell_usage_off_then_cwd() {
    let d = tempfile::tempdir().unwrap();
    let on = Facts { session: true, lead_on: true, ..Default::default() };
    let shell = call(d.path(), "lead-edit", "cli", &["reset"], &on);
    assert_eq!(shell, VerbOut { stdout: String::new(), stderr: verb::SHELL_REFUSED.into(), code: 2 });
    for tokens in [&[][..], &["frob"], &["reset", "now"]] {
        assert_eq!(call(d.path(), "lead-edit", "slash", tokens, &on).stdout, verb::LEAD_USAGE, "{tokens:?}");
    }
    let saved = verb::run(&StdHost::new(d.path().to_path_buf()), d.path(), "lead-edit", &v(&["slash", "save", "reset"]), &on);
    assert_eq!(saved.stdout, verb::LEAD_USAGE);
    assert_eq!(call(d.path(), "lead-edit", "slash", &["reset"], &Facts { session: true, ..Default::default() }).stdout, verb::LEAD_OFF);
    assert_eq!(call(d.path(), "lead-edit", "slash", &["reset"], &Facts { lead_on: true, ..Default::default() }).stdout, verb::LEAD_OFF);
    assert_eq!(call(d.path(), "lead-edit", "slash", &["reset"], &on).stdout, "lead edit count not reset: the hook input has no cwd");
    let relative = Facts { cwd: Some("w".into()), ..on.clone() };
    assert_eq!(call(d.path(), "lead-edit", "slash", &["reset"], &relative).stdout, "lead edit count not reset: the hook input has no cwd");
    assert!(!d.path().join(lead::BASE_FILE).exists());
}

#[test]
fn lead_edit_reset_writes_the_base_and_replies() {
    let d = tempfile::tempdir().unwrap();
    let reply = verb::reset(d.path(), Path::new("/w"), later(), counted);
    assert_eq!(reply, "lead edit count reset: 60 changed lines in 6 files are not counted until the next commit");
    assert_eq!(lead::read_base(d.path(), Path::new("/w")), Some(base()));
}

/// Plan D-c: the count gets the deadline `now` + the time left of the hook minus `MARGIN`, at most `lead::BOUND`; with
/// no time left (the CLI form), `now` + `lead::BOUND`.
#[test]
fn lead_edit_count_gets_the_hook_bound_minus_the_margin() {
    static GOT: std::sync::Mutex<Vec<Instant>> = std::sync::Mutex::new(Vec::new());
    fn recorded(_: &Path, deadline: Instant) -> Result<Option<(PathBuf, Base)>, String> {
        GOT.lock().unwrap().push(deadline);
        Ok(None)
    }
    let d = tempfile::tempdir().unwrap();
    let now = Instant::now();
    let left = Duration::from_millis(4500);
    assert_eq!(verb::reset_at(d.path(), Path::new("/w"), now, Some(left), recorded), verb::LEAD_OUTSIDE);
    assert_eq!(verb::reset_at(d.path(), Path::new("/w"), now, None, recorded), verb::LEAD_OUTSIDE);
    assert_eq!(*GOT.lock().unwrap(), [now + left - verb::MARGIN, now + lead::BOUND]);
}

/// Plan D-c and D-d: a passed deadline, a failed count, a checkout outside git and a failed write write no file.
#[test]
fn lead_edit_reset_without_a_good_count_writes_no_file() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(verb::reset(d.path(), Path::new("/w"), Instant::now(), counted), "lead edit count not reset: timed out");
    assert_eq!(verb::reset(d.path(), Path::new("/w"), later(), not_counted), "lead edit count not reset: git diff: failed");
    assert_eq!(verb::reset(d.path(), Path::new("/w"), later(), outside), verb::LEAD_OUTSIDE);
    assert!(!d.path().join(lead::BASE_FILE).exists());
    std::fs::create_dir(d.path().join(lead::BASE_FILE)).unwrap();
    std::fs::write(d.path().join(lead::BASE_FILE).join("x"), "x").unwrap();
    let reply = verb::reset(d.path(), Path::new("/w"), later(), counted);
    assert!(reply.starts_with("lead edit count not reset: "), "{reply}");
    assert!(d.path().join(lead::BASE_FILE).is_dir());
}
