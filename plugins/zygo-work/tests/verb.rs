//! The verb `plan` of the plugin (PH-24) on the build machine: the tests of
//! `crates/zygo/src/cmd/plan.rs` that moved with the code.

use std::path::Path;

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
