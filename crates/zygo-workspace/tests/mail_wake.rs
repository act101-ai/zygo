#![cfg(unix)]
//! The AU26 answer of the wake (M§7.3): `ready_at` over a session folder and a proxy status. The wake itself, its
//! retries and its pane checks are tests of the plugin `zygo-mail` (`plugins/zygo-mail/src/wake.rs`).
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tempfile::TempDir;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use zygo_proxy::client::SessionStatus;
use zygo_workspace::mail::wake::{ready_at, Ready};

/// 2023-11-14T22:13:20Z.
const T0: u64 = 1_700_000_000;
/// The end of the member's last model request.
const T: u64 = T0 + 100;

fn at(s: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(s)
}

fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}

/// The production idle rule: `ready_at` with the sender's 2 s status bound.
fn ready(dir: &Path, now: SystemTime) -> Ready {
    ready_at(dir, now, secs(2))
}

/// `at(s)` as RFC 3339, as the proxy reports `last_request_end`.
fn rfc(s: u64) -> String {
    OffsetDateTime::from(at(s)).format(&Rfc3339).unwrap()
}

/// A proxy status with no request in flight and the last request ended at `end`.
fn ended_at(end: u64) -> SessionStatus {
    SessionStatus { requests_in_flight: Some(0), last_request_end: Some(rfc(end)), ..SessionStatus::default() }
}

/// `activity.json` of the session folder `dir` with `busy`.
fn write_activity(dir: &Path, busy: bool) {
    fs::write(dir.join("activity.json"), format!(r#"{{"version":1,"busy":{busy}}}"#)).unwrap();
}

/// A loopback proxy for one session folder: it writes the folder's `url` file and answers each `GET …/status` with
/// the status that `set` gave last, or, for `None`, accepts the call and never answers.
struct StatusServer {
    reply: Arc<Mutex<Option<String>>>,
}

impl StatusServer {
    fn start(session_dir: &Path, status: Option<SessionStatus>) -> StatusServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/", listener.local_addr().unwrap().port());
        fs::write(session_dir.join("url"), url).unwrap();
        let reply = Arc::new(Mutex::new(status.map(|s| serde_json::to_string(&s).unwrap())));
        let r = reply.clone();
        std::thread::spawn(move || {
            let mut held: Vec<TcpStream> = Vec::new();
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
                    head.push(byte[0]);
                }
                let Some(body) = r.lock().unwrap().clone() else {
                    held.push(stream);
                    continue;
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        StatusServer { reply }
    }

    fn set(&self, status: Option<SessionStatus>) {
        *self.reply.lock().unwrap() = status.map(|s| serde_json::to_string(&s).unwrap());
    }
}

#[test] // FX-35: M-F1, one clock for the idle rule and the gap (M§7.3)
fn ready_at_applies_the_given_clock_to_rule_3() {
    let t = TempDir::new().unwrap();
    let dir = t.path();
    // The proxy client reads the session's `token` and `url` files.
    fs::write(dir.join("token"), "t").unwrap();
    write_activity(dir, false);
    let srv = StatusServer::start(dir, Some(ended_at(T)));
    assert_eq!(ready(dir, at(T + 3)), Ready::Quiet(secs(7)));
    assert_eq!(ready(dir, at(T + 11)), Ready::Idle);
    // A last request that ended after the wake time (a clock step) is in the window on that side too.
    assert_eq!(ready(dir, at(T - 5)), Ready::Quiet(secs(15)));
    // More than the window after the wake time: AU26 skips rule 3, so the member is idle.
    assert_eq!(ready(dir, at(T - 11)), Ready::Idle);
    // A turn that is open is busy, not quiet.
    write_activity(dir, true);
    assert_eq!(ready(dir, at(T + 3)), Ready::Busy);
    write_activity(dir, false);
    // A request in flight is busy.
    srv.set(Some(SessionStatus { requests_in_flight: Some(1), ..ended_at(T) }));
    assert_eq!(ready(dir, at(T + 3)), Ready::Busy);
    // A status that cannot be read is busy (AU26) and gives no retry.
    srv.set(Some(ended_at(T)));
    fs::remove_file(dir.join("url")).unwrap();
    assert_eq!(ready(dir, at(T + 3)), Ready::Busy);
    assert_eq!(ready_at(dir, at(T + 3), secs(1)), Ready::Busy);
}
