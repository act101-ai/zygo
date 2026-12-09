//! The MCP tools of `zygo-work` on the build machine (PH-24): `work_begin` (the unit test `begin_replies_noted` of
//! `crates/zygo-mcp/src/tools/work.rs` before PH-24) and `plan_status`. The no-change proof through the host is
//! `crates/zygo-mcp/tests/plan_status.rs`.

use serde_json::json;
use zygo_work::plan_report::{Secret, FILE, SECRET_FOUND};
use zygo_work::tool::{call, list, INVALID, PLAN_STATUS, WORK_BEGIN};
use zygo_work::StdHost;

fn host() -> (tempfile::TempDir, StdHost) {
    let t = tempfile::tempdir().unwrap();
    let h = StdHost { now: 1_000, ..StdHost::new(t.path().to_path_buf()) };
    (t, h)
}

#[test]
fn the_tools_are_listed_in_order() {
    let names: Vec<&str> = list().iter().map(|d| d.name).collect();
    assert_eq!(names, [WORK_BEGIN, PLAN_STATUS]);
    for d in list() {
        assert!(serde_json::from_str::<serde_json::Value>(d.input_schema).unwrap().is_object(), "{}", d.name);
    }
}

#[test]
fn begin_replies_noted() {
    let (_t, h) = host();
    let begin = |v: serde_json::Value| call(&h, WORK_BEGIN, &v.to_string());
    assert_eq!(
        begin(json!({"unit": "work-graph:zygo-v1-N12", "round": 2, "check": "", "files": []})),
        Ok("noted work-graph:zygo-v1-N12 round 2".into())
    );
    assert_eq!(begin(json!({"unit": "beads:bd-a1b2", "round": 1, "future_arg": 1})), Ok("noted beads:bd-a1b2 round 1".into()));
    for bad in [
        json!({"round": 1}),
        json!({"unit": "beads", "round": 1}),
        json!({"unit": "beads:bd-a1b2", "round": 0}),
        json!({"unit": "beads:bd-a1b2", "round": 1, "check": "x".repeat(1025)}),
    ] {
        assert!(begin(bad.clone()).unwrap_err().starts_with(INVALID), "{bad}");
    }
    assert_eq!(
        begin(json!({"unit": "beads:bd-a1b2", "round": 1, "files": ["p".repeat(4097)]})),
        Err(format!("{INVALID}`files` has a path over 4,096 bytes"))
    );
    let files: Vec<String> = (0..64).map(|i| format!("src/f{i}.rs")).collect();
    assert_eq!(
        begin(json!({"unit": "beads:bd-a1b2", "round": 1, "check": "c".repeat(1024), "files": files})),
        Ok("noted beads:bd-a1b2 round 1".into())
    );
}

#[test]
fn plan_status_writes_the_report_and_refuses_a_secret() {
    let (t, h) = host();
    assert_eq!(call(&h, PLAN_STATUS, &json!({"text": " in work ", "round": 3}).to_string()), Ok("noted".into()));
    assert_eq!(std::fs::read_to_string(t.path().join(FILE)).unwrap(), r#"{"v":1,"at":1000,"text":"in work","round":3}"#);
    let h = StdHost { secret: Secret::Finding, ..StdHost::new(t.path().to_path_buf()) };
    assert_eq!(call(&h, PLAN_STATUS, &json!({"text": "x"}).to_string()), Err(SECRET_FOUND.into()));
    assert_eq!(call(&h, PLAN_STATUS, "[]"), Err("plan_status: the arguments are not an object".into()));
    assert_eq!(std::fs::read_to_string(t.path().join(FILE)).unwrap(), r#"{"v":1,"at":1000,"text":"in work","round":3}"#);
}

#[test]
fn plan_status_bad_program_refusal_names_the_path_form_and_writes_no_file() {
    let (t, h) = host();
    for bad in ["..", ".x", "a b", "docs/x"] {
        let r = call(&h, PLAN_STATUS, &json!({"text": "x", "program": bad}).to_string()).unwrap_err();
        assert!(r.starts_with("plan_status: "), "{bad}: {r}");
        assert!(r.contains("docs/<dir>/<program>"), "{bad}: {r}");
    }
    assert!(!t.path().join(FILE).exists());
}

/// A check that gives `on_program` for the text `leaky-prog` and `Clear` for any other; it records each call.
fn program_check(calls: &std::cell::RefCell<Vec<String>>, on_program: Secret) -> impl Fn(&str) -> Secret + '_ {
    move |t: &str| {
        calls.borrow_mut().push(t.to_string());
        if t == "leaky-prog" {
            on_program
        } else {
            Secret::Clear
        }
    }
}

#[test]
fn plan_report_program_with_a_secret_refuses_and_writes_no_file() {
    let (t, h) = host();
    let calls = std::cell::RefCell::new(Vec::new());
    let r = zygo_work::plan_report::store(&h, "ok", Some("leaky-prog"), Some(2), 1_000, &program_check(&calls, Secret::Finding));
    assert_eq!(r, Err("plan_status: the program holds a secret; not stored".to_string()));
    assert_eq!(*calls.borrow(), vec!["ok".to_string(), "leaky-prog".to_string()]);
    assert!(!t.path().join(FILE).exists());
}

#[test]
fn plan_report_clean_program_is_stored() {
    let (t, h) = host();
    let calls = std::cell::RefCell::new(Vec::new());
    zygo_work::plan_report::store(&h, "ok", Some("phase7"), Some(1), 1_000, &program_check(&calls, Secret::Finding)).unwrap();
    assert_eq!(*calls.borrow(), vec!["ok".to_string(), "phase7".to_string()]);
    assert_eq!(std::fs::read_to_string(t.path().join(FILE)).unwrap(), r#"{"v":1,"at":1000,"text":"ok","program":"phase7","round":1}"#);
}

#[test]
fn plan_report_program_could_not_run_refuses() {
    let (t, h) = host();
    let calls = std::cell::RefCell::new(Vec::new());
    let r = zygo_work::plan_report::store(&h, "ok", Some("leaky-prog"), None, 1_000, &program_check(&calls, Secret::CouldNotRun));
    assert_eq!(r, Err(zygo_work::plan_report::SECRET_NOT_RUN.to_string()));
    assert!(!t.path().join(FILE).exists());
}

#[test]
fn plan_report_text_refusal_skips_the_program_check() {
    let (_t, h) = host();
    let calls = std::cell::RefCell::new(Vec::new());
    let r = zygo_work::plan_report::store(&h, "ok", Some("leaky-prog"), None, 1_000, &|t: &str| {
        calls.borrow_mut().push(t.to_string());
        Secret::Finding
    });
    assert_eq!(r, Err(SECRET_FOUND.to_string()));
    assert_eq!(*calls.borrow(), vec!["ok".to_string()]);
}
