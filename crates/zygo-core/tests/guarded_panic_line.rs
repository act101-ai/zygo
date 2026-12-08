//! A panic inside `guarded` gives exactly one stderr line, with the location and never the payload (C3, C6).
//! The child run writes the real stderr of a process; the parent reads it.
use std::process::Command;

use zygo_core::hook::guarded;

#[test]
fn panic_child() {
    if std::env::var_os("ZYGO_GUARD_CHILD").is_none() {
        return;
    }
    let (out, code) = guarded(&|_| panic!("secret payload"), b"");
    assert_eq!((out.as_str(), code), ("", 0));
}

#[test]
fn panic_line_has_a_location_and_no_payload() {
    let o = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "panic_child", "--nocapture", "--test-threads=1"])
        .env("ZYGO_GUARD_CHILD", "1")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{err}");
    assert!(!err.contains("secret payload"), "{err}");
    let lines: Vec<&str> = err.lines().collect();
    assert_eq!(lines.len(), 1, "{err}");
    assert!(lines[0].starts_with("zygo hook: internal error at "), "{err}");
    assert!(lines[0].contains("guarded_panic_line.rs:"), "{err}");
}
