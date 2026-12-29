use std::process::Command;

#[test]
fn live_clear_and_resume_same_pane() {
    let script = format!("{}/../../scripts/premises/handoff_live.py", env!("CARGO_MANIFEST_DIR"));
    let mut failures = Vec::new();
    for mode in ["outside", "inside"] {
        let output = Command::new("python3").arg(&script).arg(mode).output().expect("start live driver");
        eprintln!("{mode}: {}\n{}{}", output.status, String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        if !output.status.success() {
            failures.push(mode);
        }
    }
    assert!(failures.is_empty(), "unavailable or failed cases: {failures:?}");
}
