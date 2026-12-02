//! The background check of zygo's own releases (client model design K§6.5.2, K§11 items 39, 42, 43, 44) against a
//! local fixture server. The clock is an argument of `tick`: no test sleeps or reads the clock.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex};

use zygo_core::update_state::{read_zygo, write_zygo};
use zygo_launch::update_check::{check_latest, enabled, release_base, tick, Check};

const NOW: u64 = 1_800_000_000;
const DAY: u64 = 24 * 60 * 60;
const VERSION_PATH: &str = "/latest/download/VERSION";

/// A loopback server: each path of `files` answers 200 with its body, each path of `failing` answers 500, any other
/// path answers 404. Each request path is logged.
struct Fixture {
    port: u16,
    log: Arc<Mutex<Vec<String>>>,
}

impl Fixture {
    fn start_failing(files: Vec<(String, Vec<u8>)>, failing: Vec<String>) -> Fixture {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let log = Arc::new(Mutex::new(Vec::new()));
        let log2 = log.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { continue };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let head = String::from_utf8_lossy(&buf).to_string();
                let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
                log2.lock().unwrap().push(path.clone());
                let hit = files.iter().find(|(p, _)| *p == path);
                let (status, body): (&str, &[u8]) = match hit {
                    _ if failing.contains(&path) => ("500 Internal Server Error", b"failed"),
                    Some((_, b)) => ("200 OK", b),
                    None => ("404 Not Found", b"not found"),
                };
                let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(body);
                let _ = s.flush();
            }
        });
        Fixture { port, log }
    }

    /// Serves `body` as the VERSION file.
    fn version(body: &str) -> Fixture {
        Fixture::start_failing(vec![(VERSION_PATH.to_string(), body.as_bytes().to_vec())], Vec::new())
    }

    fn base(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn requests(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

type Lines = Arc<Mutex<Vec<String>>>;

fn check(cache_dir: &Path, base: String, enabled: bool) -> (Check, Lines) {
    let lines: Lines = Arc::default();
    let sink = lines.clone();
    let c = Check {
        cache_dir: cache_dir.to_path_buf(),
        release_base: base,
        enabled,
        log: Arc::new(move |l: &str| sink.lock().unwrap().push(l.to_string())),
    };
    (c, lines)
}

fn seed(cache_dir: &Path, checked_at: Option<u64>, latest: Option<&str>) {
    assert!(write_zygo(cache_dir, &|z| {
        z.checked_at = checked_at;
        z.latest = latest.map(str::to_string);
    }));
}

fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
    let pairs: Vec<(String, OsString)> = pairs.iter().map(|(k, v)| (k.to_string(), OsString::from(v))).collect();
    move |k: &str| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
}

/// Item 39: with no state, or a check exactly 24 h old, one GET; `checked_at` and `latest` are written.
#[test]
fn a_stale_throttle_makes_one_get_and_writes_checked_at_and_latest() {
    for seeded in [None, Some(NOW - DAY)] {
        let dir = tempfile::tempdir().unwrap();
        if seeded.is_some() {
            seed(dir.path(), seeded, None);
        }
        let fx = Fixture::version("9.9.9\n");
        let (c, lines) = check(dir.path(), fx.base(), true);
        assert!(tick(&c, NOW), "{seeded:?}");
        assert_eq!(fx.requests(), vec![VERSION_PATH.to_string()], "{seeded:?}");
        let z = read_zygo(dir.path());
        assert_eq!(z.checked_at, Some(NOW), "{seeded:?}");
        assert_eq!(z.latest.as_deref(), Some("9.9.9"), "{seeded:?}");
        assert!(lines.lock().unwrap().is_empty(), "{seeded:?}");
    }
}

/// Item 39: a check less than 24 h old makes no GET and no write.
#[test]
fn a_check_inside_24_hours_makes_no_get() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), Some(NOW - DAY + 1), Some("1.0.0"));
    let before = std::fs::read(dir.path().join("update.json")).unwrap();
    let fx = Fixture::version("9.9.9\n");
    let (c, _) = check(dir.path(), fx.base(), true);
    assert!(!tick(&c, NOW));
    assert!(fx.requests().is_empty());
    assert_eq!(std::fs::read(dir.path().join("update.json")).unwrap(), before);

    // A second tick one hour after a check: no GET.
    let dir = tempfile::tempdir().unwrap();
    let (c, _) = check(dir.path(), fx.base(), true);
    assert!(tick(&c, NOW));
    assert_eq!(fx.requests().len(), 1);
    let before = std::fs::read(dir.path().join("update.json")).unwrap();
    assert!(!tick(&c, NOW + 3600));
    assert_eq!(fx.requests().len(), 1);
    assert_eq!(std::fs::read(dir.path().join("update.json")).unwrap(), before);
}

/// Item 39: a `checked_at` in the future (the clock went back) does not count as a check.
#[test]
fn a_clock_that_went_back_does_not_count() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), Some(NOW + 3600), None);
    let fx = Fixture::version("9.9.9\n");
    let (c, _) = check(dir.path(), fx.base(), true);
    assert!(tick(&c, NOW));
    assert_eq!(fx.requests().len(), 1);
    assert_eq!(read_zygo(dir.path()).checked_at, Some(NOW));
}

/// Item 42: `enabled` false makes no GET and no write.
#[test]
fn enabled_false_makes_no_get_and_no_write() {
    let dir = tempfile::tempdir().unwrap();
    let fx = Fixture::version("9.9.9\n");
    let (c, lines) = check(dir.path(), fx.base(), false);
    assert!(!tick(&c, NOW));
    assert!(fx.requests().is_empty());
    assert!(!dir.path().join("update.json").exists());
    assert!(lines.lock().unwrap().is_empty());
}

/// Item 42: the session and pane markers do not turn the check off; only `[update] check = false` and a
/// `ZYGO_NO_UPDATE_CHECK` that is not empty do. `Check` and `tick` take no terminal and no agent arguments, so a
/// launch off a TTY or with `-p` ticks too.
#[test]
fn the_tick_runs_in_a_session_a_pane_off_a_tty_and_with_print() {
    for marks in [
        vec![("ZYGO_SESSION", ""), ("ZYGO_WORKSPACE", "")],
        vec![("ZYGO_SESSION", "01ABC"), ("ZYGO_WORKSPACE", "ws1")],
        vec![("ZYGO_NO_UPDATE_CHECK", "")],
    ] {
        let env = env_of(&marks);
        assert!(enabled(true, &env), "{marks:?}");
        let dir = tempfile::tempdir().unwrap();
        let fx = Fixture::version("9.9.9\n");
        let (c, _) = check(dir.path(), fx.base(), enabled(true, &env));
        assert!(tick(&c, NOW), "{marks:?}");
        assert_eq!(fx.requests().len(), 1, "{marks:?}");
    }
    assert!(!enabled(false, &env_of(&[])));
    assert!(!enabled(false, &env_of(&[("ZYGO_SESSION", "s")])));
    assert!(!enabled(true, &env_of(&[("ZYGO_NO_UPDATE_CHECK", "1")])));
    assert!(enabled(true, &env_of(&[])));
}

/// Item 43: a newer version found by a tick is not asked about and not installed: the bytes of the running binary
/// stay, and only the VERSION file is read.
#[test]
fn a_newer_version_does_not_prompt_or_write_the_binary() {
    let exe = std::env::current_exe().unwrap();
    let before = std::fs::read(&exe).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let fx = Fixture::version("9.9.9\n");
    let (c, lines) = check(dir.path(), fx.base(), true);
    assert!(tick(&c, NOW));
    assert_eq!(std::fs::read(&exe).unwrap(), before);
    assert_eq!(fx.requests(), vec![VERSION_PATH.to_string()]);
    assert!(lines.lock().unwrap().is_empty());
}

/// Item 44: a failed GET writes `checked_at`, keeps `latest` and gives one log line.
#[test]
fn a_failed_get_writes_checked_at_and_one_log_line() {
    let failing = Fixture::start_failing(Vec::new(), vec![VERSION_PATH.to_string()]);
    let bad = Fixture::version("not-a-version\n");
    for fx in [failing, bad] {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path(), Some(NOW - 2 * DAY), Some("1.0.0"));
        let (c, lines) = check(dir.path(), fx.base(), true);
        assert!(tick(&c, NOW));
        assert_eq!(fx.requests().len(), 1);
        let z = read_zygo(dir.path());
        assert_eq!(z.checked_at, Some(NOW));
        assert_eq!(z.latest.as_deref(), Some("1.0.0"));
        let lines = lines.lock().unwrap().clone();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("update check: failed: "), "{lines:?}");
        assert!(lines[0].len() > "update check: failed: ".len(), "{lines:?}");
    }
}

/// Under `test-hooks` (the self dev-dependency) `ZYGO_RELEASE_BASE` replaces the release base.
#[test]
fn the_release_base_is_the_fixture_under_test_hooks() {
    assert_eq!(release_base(&env_of(&[("ZYGO_RELEASE_BASE", "http://127.0.0.1:1")])), "http://127.0.0.1:1");
    assert_eq!(release_base(&env_of(&[])), "https://github.com/act101-ai/zygo/releases");
}

/// Item 43: the module has no terminal sink; its only output is the `log` of the `Check`.
#[test]
fn the_check_module_writes_nothing_to_the_terminal() {
    let src = include_str!("../src/update_check.rs");
    for word in ["print!", "println!", "eprint", "std::io::stdout", "std::io::stderr", "stdin", "read_line"] {
        assert!(!src.contains(word), "{word}");
    }
}

/// The version parse after the move keeps the version rule of `scripts/install.sh`.
#[test]
fn the_version_parse_matches_the_version_rule() {
    for ok in ["1.2.3", "v1.2.3", "1.2.3-rc.1", "1.2.3+b.1"] {
        let fx = Fixture::version(&format!("{ok}\n"));
        let found = check_latest(fx.base());
        assert_eq!(found.map(|(s, _)| s).as_deref(), Some(ok.trim_start_matches('v')), "{ok}");
    }
    for bad in ["1.2", "abc", "1.2.3.4", "1.2.3-", "../x", "", "vv1.2.3"] {
        let fx = Fixture::version(&format!("{bad}\n"));
        assert_eq!(check_latest(fx.base()), None, "{bad}");
    }
}
