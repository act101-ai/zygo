use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn live_clear_and_resume_same_pane() {
    let script = format!("{}/../../scripts/premises/handoff_live.py", env!("CARGO_MANIFEST_DIR"));
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut cases = Vec::new();
    for mode in ["outside", "inside"] {
        let child = Command::new("python3").arg(&script).arg(mode).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
        cases.push((mode, child));
    }
    let mut failures = Vec::new();
    for (mode, child) in cases {
        match child {
            Ok(mut child) => {
                loop {
                    match child.try_wait() {
                        Ok(Some(_)) => break,
                        Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
                        _ => {
                            let _ = child.kill();
                            break;
                        }
                    }
                }
                match child.wait_with_output() {
                    Ok(output) => {
                        eprintln!("{mode}: {}\n{}", output.status, String::from_utf8_lossy(&output.stdout));
                        if !output.status.success() {
                            failures.push(mode);
                        }
                    }
                    Err(_) => failures.push(mode),
                }
            }
            Err(_) => {
                eprintln!("{mode}: unavailable; needed: python3");
                failures.push(mode);
            }
        }
    }
    assert!(failures.is_empty(), "unavailable or failed cases: {failures:?}");
}
