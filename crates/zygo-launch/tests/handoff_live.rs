use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

// Explicit live proof: cargo test -p zygo-launch --test handoff_live -- --ignored --exact live_clear_and_resume_same_pane
#[test]
#[ignore = "live proof requires an installed and authenticated client"]
fn live_clear_and_resume_same_pane() {
    let script = format!("{}/../../scripts/premises/handoff_live.py", env!("CARGO_MANIFEST_DIR"));
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut cases = Vec::new();
    for mode in ["outside", "inside"] {
        let dir = std::env::temp_dir().join(format!("zygo-handoff-runner-{}-{mode}", std::process::id()));
        std::fs::create_dir(&dir).expect("create isolated runner directory");
        let child = Command::new("python3")
            .arg(&script)
            .arg(mode)
            .env("HANDOFF_SOCKET_DIR", &dir)
            .env("TMPDIR", &dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        cases.push((mode, dir, child));
    }
    let mut failures = Vec::new();
    for (mode, dir, child) in cases {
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
        let _ = Command::new("tmux").arg("-S").arg(dir.join("tmux.sock")).arg("kill-server").stdout(Stdio::null()).stderr(Stdio::null()).status();
        if std::fs::remove_dir_all(&dir).is_err() {
            eprintln!("{mode}: failed to remove disposable state");
            failures.push(mode);
        }
    }
    assert!(failures.is_empty(), "unavailable or failed cases: {failures:?}");
}
