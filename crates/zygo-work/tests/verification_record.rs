//! The verification record `$ZYGO_SESSION_DIR/verify/<tree>.json` (verification gate design VG§7.4).

use zygo_core::session_dir::SessionDir;
use zygo_work::verification::{read, record_path, write, Outcome, Record, Selection};

const TREE: &str = "1111111111111111111111111111111111111111";

fn record(result: Outcome) -> Record {
    Record {
        result,
        tree: TREE.into(),
        commit: "2222222222222222222222222222222222222222".into(),
        policy: "a".repeat(64),
        base: "3333333333333333333333333333333333333333".into(),
        selection: Some(Selection::Mapped),
        reason: "r".into(),
        failed: vec!["t1".into()],
        logs: vec!["L1".into()],
        started_at: 1,
        ended_at: 2,
    }
}

fn session() -> (tempfile::TempDir, SessionDir) {
    let t = tempfile::tempdir().unwrap();
    let sd = SessionDir::new(t.path().to_path_buf());
    (t, sd)
}

#[test]
fn write_then_read_and_the_last_run_wins() {
    let (_t, sd) = session();
    assert_eq!(read(&sd, TREE), Ok(None));
    write(&sd, &record(Outcome::Passed)).unwrap();
    assert_eq!(read(&sd, TREE), Ok(Some(record(Outcome::Passed))));
    write(&sd, &record(Outcome::Failed)).unwrap();
    assert_eq!(read(&sd, TREE), Ok(Some(record(Outcome::Failed))));
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(record_path(&sd, TREE)).unwrap()).unwrap();
    assert_eq!(json["result"], "failed");
    assert_eq!(json["selection"], "mapped");
    assert_eq!(std::fs::read_dir(sd.root.join("verify")).unwrap().count(), 1, "no temp file stays");
}

#[cfg(unix)]
#[test]
fn mode_is_0600() {
    use std::os::unix::fs::PermissionsExt;
    let (_t, sd) = session();
    write(&sd, &record(Outcome::Passed)).unwrap();
    assert_eq!(std::fs::metadata(record_path(&sd, TREE)).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_corrupt_record_is_an_error_never_a_pass() {
    let (_t, sd) = session();
    write(&sd, &record(Outcome::Passed)).unwrap();
    let file = record_path(&sd, TREE);
    let good = std::fs::read_to_string(&file).unwrap();
    let other = good.replace(TREE, "4444444444444444444444444444444444444444");
    for bad in ["", "{", "{}", &good.replace("passed", "green"), &other] {
        std::fs::write(&file, bad).unwrap();
        assert!(read(&sd, TREE).is_err(), "{bad:?}");
    }
}

#[test]
fn a_tree_that_is_not_an_object_id_is_refused() {
    let (_t, sd) = session();
    let mut r = record(Outcome::Passed);
    r.tree = "../x".into();
    assert!(write(&sd, &r).is_err());
    assert!(read(&sd, "../x").is_err());
}
