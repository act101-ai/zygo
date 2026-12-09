//! SL-11: the plan report store (status-line-design SL§6.7, SL-D13, SL-C3; acceptance
//! items 24, 25 at the store, 25a and the ages of item 32).
//!
//! No test reads a clock: `now` and `at` are literals.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use serde_json::{json, Value};
use zygo_core::session_dir::SessionDir;
use zygo_work::plan_report::{self, age, load, old, store, Report, Secret, END_SECS, FILE, SECRET_FOUND, SECRET_NOT_RUN, TEXT_MAX};

/// The clock of the tests, in seconds since the Unix epoch.
const NOW: u64 = 1_800_000_000;

// ---------------------------------------------------------------- age and old (item 32)

#[test]
fn planreport_consts() {
    assert_eq!(FILE, "plan-status.json");
    assert_eq!(END_SECS, 14_400);
    assert_eq!(TEXT_MAX, 200);
    assert_eq!(SECRET_FOUND, "plan_status: the text holds a secret; not stored");
    assert_eq!(SECRET_NOT_RUN, "plan_status: the secret check did not run; not stored");
}

#[test]
fn planreport_age_item_32() {
    assert_eq!(age(NOW, NOW + 20), "<1m");
    assert_eq!(age(NOW, NOW + 59 * 60), "59m");
    assert_eq!(age(NOW, NOW + 3 * 3600), "3h");
}

#[test]
fn planreport_age_edges() {
    assert_eq!(age(NOW, NOW), "<1m");
    assert_eq!(age(NOW, NOW + 59), "<1m");
    assert_eq!(age(NOW, NOW + 60), "1m");
    assert_eq!(age(NOW, NOW + 60 * 60), "1h");
    assert_eq!(age(NOW, NOW + 119 * 60), "1h");
    assert_eq!(age(NOW + 600, NOW), "<1m", "an `at` in the future");
}

#[test]
fn planreport_old_above_30_minutes() {
    assert!(!old(NOW, NOW + 30 * 60));
    assert!(old(NOW, NOW + 30 * 60 + 1));
    assert!(old(NOW, NOW + 59 * 60));
    assert!(!old(NOW + 600, NOW), "an `at` in the future");
}

// ---------------------------------------------------------------- helpers

/// A new session folder in a temp folder; keep the guard alive.
fn session() -> (tempfile::TempDir, SessionDir) {
    let t = tempfile::tempdir().unwrap();
    let d = SessionDir::new(t.path().to_path_buf());
    (t, d)
}

/// The secret check that finds nothing.
fn clear_check(_: &str) -> Secret {
    Secret::Clear
}

/// The path of the report file.
fn file(d: &SessionDir) -> PathBuf {
    d.root.join(FILE)
}

/// The report file, parsed.
fn stored(d: &SessionDir) -> Value {
    serde_json::from_slice(&std::fs::read(file(d)).unwrap()).unwrap()
}

/// The names in the session folder, sorted.
fn names(d: &SessionDir) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(&d.root).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

// ---------------------------------------------------------------- store (item 24)

#[test]
fn planreport_store_object_full() {
    let (_t, d) = session();
    store(&d, "  a b  ", Some("phase5"), Some(3), NOW, &clear_check).unwrap();
    assert_eq!(stored(&d), json!({"v": 1, "at": NOW, "text": "a b", "program": "phase5", "round": 3}));
}

#[test]
fn planreport_store_object_minimal() {
    let (_t, d) = session();
    store(&d, "only text", None, None, NOW, &clear_check).unwrap();
    assert_eq!(stored(&d), json!({"v": 1, "at": NOW, "text": "only text"}));
}

#[test]
fn planreport_store_replaces() {
    let (_t, d) = session();
    store(&d, "first", Some("p1"), Some(1), NOW, &clear_check).unwrap();
    store(&d, "second", None, Some(99), NOW + 5, &clear_check).unwrap();
    assert_eq!(stored(&d), json!({"v": 1, "at": NOW + 5, "text": "second", "round": 99}));
}

#[test]
fn planreport_store_rename_no_temp() {
    let (_t, d) = session();
    store(&d, "first", None, None, NOW, &clear_check).unwrap();
    #[cfg(unix)]
    let first = std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(file(&d)).unwrap());
    store(&d, "second", None, None, NOW, &clear_check).unwrap();
    assert_eq!(names(&d), vec![FILE.to_string()], "no temp file is left");
    #[cfg(unix)]
    {
        let second = std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(file(&d)).unwrap());
        assert_ne!(first, second, "the file is replaced by a rename, not written in place");
    }
}

#[test]
fn planreport_store_200_bytes() {
    let (_t, d) = session();
    let ascii = "x".repeat(200);
    store(&d, &ascii, None, None, NOW, &clear_check).unwrap();
    assert_eq!(stored(&d)["text"], json!(ascii));
    let wide = format!("{}é", "y".repeat(198));
    assert_eq!(wide.len(), 200);
    store(&d, &wide, None, None, NOW, &clear_check).unwrap();
    assert_eq!(stored(&d)["text"], json!(wide));
}

#[test]
fn planreport_store_secret_clear_called_once() {
    let (_t, d) = session();
    let seen = RefCell::new(Vec::new());
    let check = |t: &str| {
        seen.borrow_mut().push(t.to_string());
        Secret::Clear
    };
    store(&d, "\t trimmed \n", None, None, NOW, &check).unwrap();
    assert_eq!(*seen.borrow(), vec!["trimmed".to_string()]);
}

#[test]
fn planreport_store_exact_bytes() {
    let (_t, d) = session();
    store(&d, "  a b  ", Some("phase5"), Some(3), NOW, &clear_check).unwrap();
    assert_eq!(std::fs::read_to_string(file(&d)).unwrap(), r#"{"v":1,"at":1800000000,"text":"a b","program":"phase5","round":3}"#);
    store(&d, "t", None, None, NOW, &clear_check).unwrap();
    assert_eq!(std::fs::read_to_string(file(&d)).unwrap(), r#"{"v":1,"at":1800000000,"text":"t"}"#);
}

#[cfg(unix)]
#[test]
fn planreport_store_mode_0600() {
    use std::os::unix::fs::PermissionsExt;
    let (_t, d) = session();
    store(&d, "t", None, None, NOW, &clear_check).unwrap();
    assert_eq!(std::fs::metadata(file(&d)).unwrap().permissions().mode() & 0o777, 0o600);
}

#[cfg(unix)]
#[test]
fn planreport_store_replaces_symlink() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("session");
    std::fs::create_dir(&root).unwrap();
    let d = SessionDir::new(root);
    let outside = t.path().join("outside.txt");
    std::fs::write(&outside, b"outside bytes").unwrap();
    std::os::unix::fs::symlink(&outside, file(&d)).unwrap();
    store(&d, "t", None, None, NOW, &clear_check).unwrap();
    assert_eq!(std::fs::read(&outside).unwrap(), b"outside bytes", "the link target is the same");
    assert!(std::fs::symlink_metadata(file(&d)).unwrap().file_type().is_file(), "the path is now a regular file");
    assert_eq!(stored(&d), json!({"v": 1, "at": NOW, "text": "t"}));
}

#[test]
fn planreport_store_write_error() {
    let (_t, d) = session();
    std::fs::create_dir(file(&d)).unwrap();
    std::fs::write(file(&d).join("inner"), b"x").unwrap();
    let e = store(&d, "t", None, None, NOW, &clear_check).unwrap_err();
    assert!(e.starts_with("plan_status: the report was not written"), "{e}");
    assert_eq!(names(&d), vec![FILE.to_string()], "no temp file stays");
    assert!(file(&d).is_dir());
}

// ---------------------------------------------------------------- store refusals (item 25)

/// One refused input: text, program, round.
struct Bad {
    text: String,
    program: Option<&'static str>,
    round: Option<i64>,
}

/// The inputs that a rule of SL§6.7 refuses before the secret check.
fn bad_inputs() -> Vec<Bad> {
    let t = |s: &str| Bad { text: s.to_string(), program: None, round: None };
    let p = |s: &'static str| Bad { text: "ok".to_string(), program: Some(s), round: None };
    let r = |n: i64| Bad { text: "ok".to_string(), program: None, round: Some(n) };
    vec![
        t(""),
        t("   \t "),
        t(&"z".repeat(201)),
        t(&format!("  {}  ", "z".repeat(201))),
        t("a\nb"),
        t("a\r\nb"),
        t("a\u{1b}b"),
        t("a\u{0}b"),
        t("a\u{7f}b"),
        t("a\u{85}b"),
        t("a\u{9b}b"),
        p(".."),
        p("a/b"),
        p("../x"),
        p(Box::leak("p".repeat(49).into_boxed_str())),
        p(".x"),
        p(""),
        p("a b"),
        r(0),
        r(100),
        r(-1),
        r(256 + 3),
    ]
}

#[test]
fn planreport_store_refusals() {
    let (_t, d) = session();
    store(&d, "earlier", Some("p"), Some(2), NOW, &clear_check).unwrap();
    let before = std::fs::read(file(&d)).unwrap();
    for b in bad_inputs() {
        let e =
            store(&d, &b.text, b.program, b.round, NOW + 1, &clear_check).expect_err(&format!("refused: {:?} {:?} {:?}", b.text, b.program, b.round));
        assert!(e.starts_with("plan_status: "), "{e}");
        assert_eq!(std::fs::read(file(&d)).unwrap(), before, "the earlier file is the same after {e}");
        assert_eq!(names(&d), vec![FILE.to_string()]);
    }
}

#[test]
fn planreport_store_refusal_texts() {
    let (_t, d) = session();
    let s = |t: &str, p: Option<&str>, r: Option<i64>| store(&d, t, p, r, NOW, &clear_check).unwrap_err();
    assert_eq!(s(" ", None, None), "plan_status: the text is empty");
    assert_eq!(s(&"z".repeat(201), None, None), "plan_status: the text is over 200 bytes");
    assert_eq!(s("a\nb", None, None), "plan_status: the text holds a control character");
    assert_eq!(
        s("ok", Some(".."), None),
        "plan_status: expected a program name (1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not .) or a path docs/<dir>/<program>[/graph.md]"
    );
    assert_eq!(s("ok", None, Some(0)), "plan_status: the round is not 1 to 99");
    assert_eq!(s("", Some(".."), Some(0)), "plan_status: the text is empty", "the text rule is first");
    assert_eq!(
        s("ok", Some(".."), Some(0)),
        "plan_status: expected a program name (1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not .) or a path docs/<dir>/<program>[/graph.md]",
        "the program rule is before the round rule"
    );
}

#[test]
fn planreport_store_input_rule_before_secret() {
    for b in bad_inputs() {
        let (_t, d) = session();
        let calls = Cell::new(0);
        let check = |_: &str| {
            calls.set(calls.get() + 1);
            Secret::Finding
        };
        let e = store(&d, &b.text, b.program, b.round, NOW, &check).unwrap_err();
        assert_eq!(calls.get(), 0, "the secret check is not called: {e}");
        assert_ne!(e, SECRET_FOUND);
    }
}

/// Each `Secret` variant, in declaration order.
const ALL: [Secret; 3] = [Secret::Clear, Secret::Finding, Secret::CouldNotRun];

/// The index of `s` in `ALL`; the match is exhaustive, so a new variant does not compile.
fn index(s: Secret) -> usize {
    match s {
        Secret::Clear => 0,
        Secret::Finding => 1,
        Secret::CouldNotRun => 2,
    }
}

#[test]
fn planreport_secret_variants_indexed() {
    for (i, s) in ALL.iter().enumerate() {
        assert_eq!(index(*s), i);
    }
}

#[test]
fn planreport_store_secret_results() {
    for s in ALL {
        let (_t, d) = session();
        store(&d, "earlier", None, None, NOW, &clear_check).unwrap();
        let before = std::fs::read(file(&d)).unwrap();
        let r = store(&d, "new", Some("p"), Some(4), NOW + 1, &move |_: &str| s);
        match index(s) {
            0 => {
                assert_eq!(r, Ok(()));
                assert_eq!(stored(&d), json!({"v": 1, "at": NOW + 1, "text": "new", "program": "p", "round": 4}));
            }
            1 => {
                assert_eq!(r, Err(SECRET_FOUND.to_string()));
                assert_eq!(std::fs::read(file(&d)).unwrap(), before);
            }
            2 => {
                assert_eq!(r, Err(SECRET_NOT_RUN.to_string()));
                assert_eq!(std::fs::read(file(&d)).unwrap(), before);
            }
            _ => unreachable!(),
        }
        assert_eq!(names(&d), vec![FILE.to_string()]);
    }
}

#[test]
fn planreport_store_refusal_without_earlier_file() {
    let (_t, d) = session();
    for b in bad_inputs() {
        store(&d, &b.text, b.program, b.round, NOW, &clear_check).unwrap_err();
    }
    store(&d, "ok", None, None, NOW, &|_: &str| Secret::Finding).unwrap_err();
    store(&d, "ok", None, None, NOW, &|_: &str| Secret::CouldNotRun).unwrap_err();
    assert!(names(&d).is_empty(), "no file: {:?}", names(&d));
}

// ---------------------------------------------------------------- load (item 25a)

/// Writes `v` as the report file, by hand.
fn put(d: &SessionDir, v: &Value) {
    std::fs::write(file(d), serde_json::to_vec(v).unwrap()).unwrap();
}

/// A report of `text` at `at`, with no program and no round.
fn plain(at: u64, text: &str) -> Report {
    Report { at, text: text.to_string(), program: None, round: None }
}

#[test]
fn planreport_load_round_trip() {
    let (_t, d) = session();
    assert_eq!(load(&d, NOW), None, "no file");
    store(&d, " text ", Some("phase5"), Some(7), NOW, &clear_check).unwrap();
    assert_eq!(load(&d, NOW + 10), Some(Report { at: NOW, text: "text".to_string(), program: Some("phase5".to_string()), round: Some(7) }));
}

#[test]
fn planreport_load_text_300_bytes() {
    let (_t, d) = session();
    put(&d, &json!({"v": 1, "at": NOW, "text": "x".repeat(300)}));
    assert_eq!(load(&d, NOW), None);
}

#[test]
fn planreport_load_bad_program_is_absent() {
    let (_t, d) = session();
    for p in [json!("../x"), json!(5), json!(""), json!(null)] {
        put(&d, &json!({"v": 1, "at": NOW, "text": "t", "program": p, "round": 2}));
        assert_eq!(load(&d, NOW), Some(Report { round: Some(2), ..plain(NOW, "t") }), "program {p}");
    }
}

#[test]
fn planreport_load_bad_round_is_absent() {
    let (_t, d) = session();
    for r in [json!(0), json!(100), json!(-1), json!("3"), json!(2.5), json!(null)] {
        put(&d, &json!({"v": 1, "at": NOW, "text": "t", "program": "p", "round": r}));
        assert_eq!(load(&d, NOW), Some(Report { program: Some("p".to_string()), ..plain(NOW, "t") }), "round {r}");
    }
}

#[test]
fn planreport_load_bad_text() {
    let (_t, d) = session();
    for v in [
        json!({"v": 1, "at": NOW, "text": ""}),
        json!({"v": 1, "at": NOW, "text": "   "}),
        json!({"v": 1, "at": NOW, "text": "a\nb"}),
        json!({"v": 1, "at": NOW, "text": "a\u{1b}b"}),
        json!({"v": 1, "at": NOW, "text": 5}),
        json!({"v": 1, "at": NOW}),
    ] {
        put(&d, &v);
        assert_eq!(load(&d, NOW), None, "{v}");
    }
    put(&d, &json!({"v": 1, "at": NOW, "text": "  padded "}));
    assert_eq!(load(&d, NOW), Some(plain(NOW, "padded")), "the load gives the trimmed text");
}

#[test]
fn planreport_load_bad_object() {
    let (_t, d) = session();
    for bytes in [&b"not json"[..], b"", b"[1]", b"\"text\""] {
        std::fs::write(file(&d), bytes).unwrap();
        assert_eq!(load(&d, NOW), None);
    }
    for v in [
        json!({"v": 2, "at": NOW, "text": "t"}),
        json!({"v": "1", "at": NOW, "text": "t"}),
        json!({"at": NOW, "text": "t"}),
        json!({"v": 1, "text": "t"}),
        json!({"v": 1, "at": -5, "text": "t"}),
        json!({"v": 1, "at": 1.5, "text": "t"}),
        json!({"v": 1, "at": "1", "text": "t"}),
    ] {
        put(&d, &v);
        assert_eq!(load(&d, NOW), None, "{v}");
    }
    put(&d, &json!({"v": 1, "at": NOW, "text": "t", "extra": [1, 2]}));
    assert_eq!(load(&d, NOW), Some(plain(NOW, "t")), "an extra key does not change the result");
}

#[test]
fn planreport_load_end() {
    let (_t, d) = session();
    put(&d, &json!({"v": 1, "at": NOW - (4 * 3600 + 60), "text": "t"}));
    let before = std::fs::read(file(&d)).unwrap();
    assert_eq!(load(&d, NOW), None, "4 hours and 1 minute");
    assert_eq!(std::fs::read(file(&d)).unwrap(), before, "the file stays");
    put(&d, &json!({"v": 1, "at": NOW - END_SECS - 1, "text": "t"}));
    assert_eq!(load(&d, NOW), None, "4 hours and 1 second");
    put(&d, &json!({"v": 1, "at": NOW - END_SECS, "text": "t"}));
    assert_eq!(load(&d, NOW), Some(plain(NOW - END_SECS, "t")), "exactly 4 hours");
}

#[test]
fn planreport_load_future_at_kept() {
    let (_t, d) = session();
    put(&d, &json!({"v": 1, "at": NOW + 600, "text": "t"}));
    assert_eq!(load(&d, NOW), Some(plain(NOW + 600, "t")));
}

/// A valid report padded with an extra key to exactly `len` bytes.
fn padded(len: usize) -> Vec<u8> {
    let head = format!("{{\"v\":1,\"at\":{NOW},\"text\":\"t\",\"pad\":\"");
    let tail = "\"}";
    let mut s = head.clone();
    s.push_str(&"p".repeat(len - head.len() - tail.len()));
    s.push_str(tail);
    assert_eq!(s.len(), len);
    s.into_bytes()
}

#[test]
fn planreport_load_size() {
    let (_t, d) = session();
    std::fs::write(file(&d), padded(5 * 1024)).unwrap();
    assert_eq!(load(&d, NOW), None, "5 KiB");
    std::fs::write(file(&d), padded(4097)).unwrap();
    assert_eq!(load(&d, NOW), None, "4097 bytes");
    std::fs::write(file(&d), padded(4096)).unwrap();
    assert_eq!(load(&d, NOW), Some(plain(NOW, "t")), "4096 bytes");
}

#[cfg(unix)]
#[test]
fn planreport_load_fifo() {
    use std::os::unix::ffi::OsStrExt;
    let (_t, d) = session();
    let c = std::ffi::CString::new(file(&d).as_os_str().as_bytes()).unwrap();
    // SAFETY: `c` is a valid NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    assert_eq!(load(&d, NOW), None, "the call returns and gives no report");
}

#[cfg(unix)]
#[test]
fn planreport_load_symlink() {
    let (t, d) = session();
    let real = t.path().join("real.json");
    std::fs::write(&real, serde_json::to_vec(&json!({"v": 1, "at": NOW, "text": "t"})).unwrap()).unwrap();
    std::os::unix::fs::symlink(&real, file(&d)).unwrap();
    assert_eq!(load(&d, NOW), None);
    std::fs::remove_file(file(&d)).unwrap();
    std::fs::copy(&real, file(&d)).unwrap();
    assert_eq!(load(&d, NOW), Some(plain(NOW, "t")), "the same bytes in a regular file give a report");
}

// ---------------------------------------------------------------- clear

#[test]
fn planreport_clear_removes() {
    let (_t, d) = session();
    store(&d, "t", None, None, NOW, &clear_check).unwrap();
    plan_report::clear(&d).unwrap();
    assert!(names(&d).is_empty());
    assert_eq!(load(&d, NOW), None);
}

#[test]
fn planreport_clear_missing_ok() {
    let (_t, d) = session();
    plan_report::clear(&d).unwrap();
    plan_report::clear(&d).unwrap();
}

// ---------------------------------------------------------------- the program goes through the secret pass (HB-2, D3)

/// The check that gives `on_program` for the text `leaky` and `Clear` for any other string; it records each call.
fn program_check<'a>(calls: &'a RefCell<Vec<String>>, on_program: Secret) -> impl Fn(&str) -> Secret + 'a {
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
    let (_t, d) = session();
    let calls = RefCell::new(Vec::new());
    let r = store(&d, "ok", Some("leaky-prog"), Some(2), NOW, &program_check(&calls, Secret::Finding));
    assert_eq!(r, Err("plan_status: the program holds a secret; not stored".to_string()));
    assert_eq!(*calls.borrow(), vec!["ok".to_string(), "leaky-prog".to_string()]);
    assert!(names(&d).is_empty(), "no file: {:?}", names(&d));
}

#[test]
fn plan_report_program_refusal_keeps_the_earlier_file() {
    let (_t, d) = session();
    store(&d, "earlier", None, None, NOW, &clear_check).unwrap();
    let before = std::fs::read(file(&d)).unwrap();
    let calls = RefCell::new(Vec::new());
    store(&d, "new", Some("leaky-prog"), None, NOW + 1, &program_check(&calls, Secret::Finding)).unwrap_err();
    assert_eq!(std::fs::read(file(&d)).unwrap(), before);
}

#[test]
fn plan_report_clean_program_is_stored() {
    let (_t, d) = session();
    let calls = RefCell::new(Vec::new());
    store(&d, "ok", Some("phase7"), Some(1), NOW, &program_check(&calls, Secret::Finding)).unwrap();
    assert_eq!(*calls.borrow(), vec!["ok".to_string(), "phase7".to_string()]);
    assert_eq!(stored(&d), json!({"v": 1, "at": NOW, "text": "ok", "program": "phase7", "round": 1}));
}

#[test]
fn plan_report_program_could_not_run_refuses() {
    let (_t, d) = session();
    let calls = RefCell::new(Vec::new());
    let r = store(&d, "ok", Some("leaky-prog"), None, NOW, &program_check(&calls, Secret::CouldNotRun));
    assert_eq!(r, Err(SECRET_NOT_RUN.to_string()));
    assert!(names(&d).is_empty());
}

#[test]
fn plan_report_text_refusal_skips_the_program_check() {
    let (_t, d) = session();
    let calls = RefCell::new(Vec::new());
    let r = store(&d, "ok", Some("leaky-prog"), None, NOW, &|t: &str| {
        calls.borrow_mut().push(t.to_string());
        Secret::Finding
    });
    assert_eq!(r, Err(SECRET_FOUND.to_string()));
    assert_eq!(*calls.borrow(), vec!["ok".to_string()]);
}

#[test]
fn plan_report_no_program_means_one_check() {
    let (_t, d) = session();
    let calls = RefCell::new(Vec::new());
    store(&d, "ok", None, None, NOW, &program_check(&calls, Secret::Finding)).unwrap();
    assert_eq!(*calls.borrow(), vec!["ok".to_string()]);
}

// ---------------------------------------------------------------- the path form of the program (S2, SL-D10 rule 1)

/// Writes a program graph with one `TODO` row `id` at `<root>/<dir>/graph.md`.
fn path_form_graph(root: &std::path::Path, dir: &str, id: &str) {
    let d = root.join(dir);
    std::fs::create_dir_all(&d).unwrap();
    let text = format!(
        "# Work Graph\n\n<!-- work-graph -->\n\n## Nodes\n\n| ID | Node | Depends | State | Capability | Refs |\n|----|------|---------|-------|------------|------|\n| {id} | One row | — | TODO | implementation | — |\n"
    );
    std::fs::write(d.join("graph.md"), text).unwrap();
}

#[test]
fn path_form_store_and_load_keep_the_path() {
    for p in ["docs/sdlc/foo", "docs/sdlc/foo/graph.md", "./docs/sdlc/foo", "foo"] {
        let (_t, d) = session();
        store(&d, "ok", Some(p), None, NOW, &clear_check).unwrap_or_else(|e| panic!("{p}: {e}"));
        assert_eq!(load(&d, NOW).and_then(|r| r.program).as_deref(), Some(p), "{p}");
    }
}

#[test]
fn path_form_store_refuses_a_bad_path() {
    for p in ["docs/sdlc/../work/x", "/docs/sdlc/foo", "docs/foo", "docs/sdlc/foo/bar", "docs/sdlc/.x", "a/b"] {
        let (_t, d) = session();
        assert!(store(&d, "ok", Some(p), None, NOW, &clear_check).is_err(), "{p}");
        assert!(!file(&d).exists(), "{p}: no file after a refusal");
    }
}

#[test]
fn path_form_load_drops_a_bad_path() {
    let (_t, d) = session();
    put(&d, &json!({"v": 1, "at": NOW, "text": "t", "program": "docs/sdlc/../x", "round": 2}));
    assert_eq!(load(&d, NOW), Some(Report { round: Some(2), ..plain(NOW, "t") }));
}

#[test]
fn path_form_report_selects_that_graph() {
    use std::time::{Duration, Instant};
    use zygo_work::plan::{select, Outcome, Picks};
    let root = tempfile::tempdir().unwrap();
    path_form_graph(root.path(), "docs/work/foo", "W-1");
    path_form_graph(root.path(), "docs/sdlc/foo", "S-1");
    let far = Instant::now() + Duration::from_secs(3600);
    for (p, want) in [("docs/sdlc/foo", "S-1"), ("docs/sdlc/foo/graph.md", "S-1"), ("docs/work/foo", "W-1"), ("foo", "W-1")] {
        let (_t, d) = session();
        store(&d, "ok", Some(p), None, NOW, &clear_check).unwrap();
        let reported = load(&d, NOW).unwrap().program.unwrap();
        match select(root.path(), &Picks { reported: Some(&reported), ..Picks::default() }, far) {
            Outcome::Plan(plan) => assert_eq!(plan.ready, vec![want.to_string()], "{p}"),
            other => panic!("{p}: {other:?}"),
        }
    }
}
