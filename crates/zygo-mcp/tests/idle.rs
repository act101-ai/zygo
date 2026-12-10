#![cfg(unix)]
//! `probe.idle` on the core idle rules (`zygo_mcp::idle::core_idle_at`): the answers of the mail wake check (M§7.3).
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zygo_mcp::idle::core_idle_at;
use zygo_plugin_host::IdleAnswer;

/// 2023-11-14T22:14:40Z, the end of the last request in the tests.
const T: u64 = 1_700_000_080;
const END: &str = "2023-11-14T22:14:40Z";

fn at(s: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(s)
}

fn activity(dir: &Path, busy: bool) {
    std::fs::write(dir.join("activity.json"), format!(r#"{{"version":1,"busy":{busy}}}"#)).unwrap();
}

/// A loopback proxy that answers each status call with no request in flight and the last request ended at `END`.
fn proxy(dir: &Path) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    std::fs::write(dir.join("url"), format!("http://127.0.0.1:{}/", listener.local_addr().unwrap().port())).unwrap();
    let body = format!(r#"{{"session":"s1","requests_in_flight":0,"last_request_end":"{END}"}}"#);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
                head.push(byte[0]);
            }
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
}

#[test]
fn idle_quiet_and_busy_are_the_core_answers() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("s1");
    std::fs::create_dir_all(&dir).unwrap();
    activity(&dir, false);
    std::fs::write(dir.join("token"), "t").unwrap();
    proxy(&dir);
    let probe = |now: u64| core_idle_at(tmp.path().to_path_buf(), Arc::new(move || at(now)));
    let two = Duration::from_secs(2);
    // Past the quiet window: idle.
    assert_eq!(probe(T + 11).idle("s1", two), Ok(IdleAnswer::Idle));
    // 3 s after the last request ended: 7 s of the window left.
    assert_eq!(probe(T + 3).idle("s1", two), Ok(IdleAnswer::Quiet(7000)));
    // An open turn is busy, not quiet.
    activity(&dir, true);
    assert_eq!(probe(T + 3).idle("s1", two), Ok(IdleAnswer::Busy));
    // An id that is not a session id is an error, and no path outside the sessions folder is read.
    assert!(probe(T).idle("../s1", two).is_err());
}
