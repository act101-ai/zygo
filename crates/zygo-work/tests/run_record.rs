//! The execute run record (lead quick-edit design L§6.12) and its graph (status line design SL-D10 rule 3).

use zygo_work::lead_edit::{in_run, run_graph, start_run, RUN_FILE};

#[test]
fn run_record_keeps_the_graph() {
    let dir = tempfile::tempdir().unwrap();
    start_run(dir.path(), "execute-work", Some("docs/sdlc/ranch-hub-mvp/graph.md")).unwrap();
    assert!(in_run(dir.path()));
    assert_eq!(run_graph(dir.path()).as_deref(), Some("docs/sdlc/ranch-hub-mvp/graph.md"));
    // A new run replaces the record, graph included.
    start_run(dir.path(), "execute-work", None).unwrap();
    assert!(in_run(dir.path()));
    assert_eq!(run_graph(dir.path()), None);
}

#[test]
fn run_record_of_an_older_version_loads_with_no_graph() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(RUN_FILE), br#"{"skill":"execute-work","started":5}"#).unwrap();
    assert!(in_run(dir.path()));
    assert_eq!(run_graph(dir.path()), None);
    // No record, or a record that is not a run: no graph.
    std::fs::write(dir.path().join(RUN_FILE), b"[]").unwrap();
    assert_eq!(run_graph(dir.path()), None);
    assert_eq!(run_graph(&dir.path().join("none")), None);
}
