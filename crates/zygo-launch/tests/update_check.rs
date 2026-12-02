//! The background check of zygo's own releases (client model design K§6.5.2, K§11 items 39, 42, 43, 44) against a
//! local fixture server. The clock is an argument of `tick`: no test sleeps or reads the clock.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex};

use zygo_core::client::ReleaseSource;
use zygo_core::update_state::{read_client, read_zygo, write_client, write_zygo};
use zygo_core::Agent;
use zygo_launch::update_check::{check_latest, client_checks, enabled, release_base, tick, tick_all, tick_client, Check, ClientCheck};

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
        clients: Vec::new(),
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

// ---- K§6.5.4 "Check", K§6.7 "Release sources", K§11 item 48: the client checks (UP-7) ----

/// A loopback release source: each request answers `status` with the extra header lines `headers` and `body`, and
/// logs its head (request line and headers).
struct Source {
    url: &'static str,
    heads: Lines,
}

impl Source {
    fn serve(body: Vec<u8>) -> Source {
        Source::answer("200 OK", "", body)
    }

    fn answer(status: &'static str, headers: &'static str, body: Vec<u8>) -> Source {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let heads: Lines = Arc::default();
        let log = heads.clone();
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
                log.lock().unwrap().push(String::from_utf8_lossy(&buf).to_string());
                let _ = write!(s, "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(&body);
                let _ = s.flush();
            }
        });
        let url: &'static str = Box::leak(format!("http://127.0.0.1:{port}/latest").into_boxed_str());
        Source { url, heads }
    }

    fn version(v: &str) -> Source {
        Source::serve(format!("{{\"name\": \"x\", \"version\": \"{v}\"}}").into_bytes())
    }

    fn client(&self, id: &'static str) -> ClientCheck {
        ClientCheck { id, source: ReleaseSource { url: self.url, field: "version" } }
    }

    fn gets(&self) -> usize {
        self.heads.lock().unwrap().len()
    }
}

/// Item 48: with a client's flag on, one GET for each 24 h for each client, by its own `checked_at` in
/// `update-clients.json`; `update.json` is not written.
#[test]
fn client_checks_make_one_get_per_24_hours_by_their_own_checked_at() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (Source::version("9.9.9"), Source::version("8.8.8"));
    let (ca, cb) = (a.client("a"), b.client("b"));
    assert!(write_client(dir.path(), "b", &|r| r.checked_at = Some(NOW - DAY + 1)));
    let (c, lines) = check(dir.path(), String::new(), true);
    assert!(tick_client(&c, &ca, NOW));
    assert!(!tick_client(&c, &cb, NOW));
    assert_eq!((a.gets(), b.gets()), (1, 0));
    assert_eq!(read_client(dir.path(), "a").checked_at, Some(NOW));
    assert_eq!(read_client(dir.path(), "a").latest.as_deref(), Some("9.9.9"));
    assert_eq!(read_client(dir.path(), "b").latest, None);
    assert!(!tick_client(&c, &ca, NOW + 3600));
    assert!(tick_client(&c, &ca, NOW + DAY));
    assert!(tick_client(&c, &cb, NOW + 1));
    assert_eq!((a.gets(), b.gets()), (2, 1));
    assert_eq!(read_client(dir.path(), "b").latest.as_deref(), Some("8.8.8"));
    assert!(!dir.path().join("update.json").exists());
    assert!(lines.lock().unwrap().is_empty());
}

/// Item 48, K§6.5.6: with the flag off, no GET. With each fact `true`, the default flags and `announce = false` give no
/// client check; `announce = true` gives the client's descriptor source (no test ticks it: no real network). A check
/// that is off makes no GET for a client.
#[test]
fn client_flag_off_makes_no_get() {
    let cfg = |t: &str| toml::from_str::<zygo_config::Config>(t).unwrap();
    assert!(Agent::ALL.iter().all(|a| a.spec().announces_own_updates));
    assert!(client_checks(&cfg("")).is_empty());
    for a in Agent::ALL {
        let id = a.spec().id;
        assert!(client_checks(&cfg(&format!("[update.clients.{id}]\nannounce = false\n"))).is_empty(), "{id}");
        let on = client_checks(&cfg(&format!("[update.clients.{id}]\nannounce = true\n")));
        let want: Vec<ClientCheck> = a.spec().release_source.map(|source| ClientCheck { id, source }).into_iter().collect();
        assert_eq!(on, want, "{id}");
    }
    let dir = tempfile::tempdir().unwrap();
    let src = Source::version("9.9.9");
    let (c, lines) = check(dir.path(), String::new(), false);
    assert!(!tick_client(&c, &src.client("a"), NOW));
    assert_eq!(src.gets(), 0);
    assert!(!dir.path().join("update-clients.json").exists());
    assert!(lines.lock().unwrap().is_empty());
}

/// Item 48, K§6.7: an answer above 64 KiB and a version that is not semver are ignored and logged: `checked_at` is
/// written, `latest` stays, one log line names the client. An answer of exactly 64 KiB is read.
#[test]
fn client_answer_above_64_kib_or_not_semver_is_ignored_and_logged() {
    let pad = |n: usize| {
        let head = "{\"version\": \"7.7.7\", \"pad\": \"";
        let mut b = head.as_bytes().to_vec();
        b.resize(n - 2, b'x');
        b.extend_from_slice(b"\"}");
        b
    };
    let big = Source::serve(pad(64 * 1024 + 1));
    let bad = Source::version("not-a-version");
    for src in [big, bad] {
        let dir = tempfile::tempdir().unwrap();
        assert!(write_client(dir.path(), "a", &|r| {
            r.checked_at = Some(NOW - 2 * DAY);
            r.latest = Some("1.0.0".to_string());
        }));
        let (c, lines) = check(dir.path(), String::new(), true);
        assert!(tick_client(&c, &src.client("a"), NOW));
        assert_eq!(src.gets(), 1);
        let r = read_client(dir.path(), "a");
        assert_eq!((r.checked_at, r.latest.as_deref()), (Some(NOW), Some("1.0.0")));
        let lines = lines.lock().unwrap().clone();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("update check: a: failed: "), "{lines:?}");
    }
    let dir = tempfile::tempdir().unwrap();
    let full = Source::serve(pad(64 * 1024));
    let (c, lines) = check(dir.path(), String::new(), true);
    assert!(tick_client(&c, &full.client("a"), NOW));
    assert_eq!(read_client(dir.path(), "a").latest.as_deref(), Some("7.7.7"));
    assert!(lines.lock().unwrap().is_empty());
}

/// K§6.5.4 "Check", K§6.7: the request of a client check has no header but a generic `User-Agent`, with the HTTP/1.1
/// `Host` and the `Accept: */*` that the HTTP client always sends; no cookie, no credential, no version.
#[test]
fn client_request_has_no_header_but_a_generic_user_agent() {
    let dir = tempfile::tempdir().unwrap();
    let src = Source::version("9.9.9");
    let (c, _) = check(dir.path(), String::new(), true);
    assert!(tick_client(&c, &src.client("a"), NOW));
    let heads = src.heads.lock().unwrap().clone();
    assert_eq!(heads.len(), 1);
    let mut lines = heads[0].lines();
    assert_eq!(lines.next(), Some("GET /latest HTTP/1.1"));
    let mut headers: Vec<String> = lines.filter(|l| !l.is_empty()).map(|l| l.to_ascii_lowercase()).collect();
    headers.sort();
    let host = format!("host: {}", &src.url["http://".len()..src.url.len() - "/latest".len()]);
    assert_eq!(headers, vec!["accept: */*".to_string(), host, "user-agent: zygo".to_string()]);
}

/// Review round 1 (M1): the tick of the background thread runs each client check of `Check::clients`: one GET, then no
/// GET within 24 h. The zygo check of the same tick makes no GET (its `checked_at` is `NOW`).
#[test]
fn tick_all_makes_the_client_gets_of_the_check() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), Some(NOW), Some("1.0.0"));
    let src = Source::version("9.9.9");
    let (mut c, lines) = check(dir.path(), String::new(), true);
    c.clients = vec![src.client("a")];
    tick_all(&c, NOW);
    assert_eq!(src.gets(), 1);
    assert_eq!(read_client(dir.path(), "a").latest.as_deref(), Some("9.9.9"));
    tick_all(&c, NOW + 3600);
    assert_eq!(src.gets(), 1);
    assert_eq!(read_zygo(dir.path()).checked_at, Some(NOW));
    assert!(lines.lock().unwrap().is_empty());
}

/// Review round 1 (L2): a client check follows no redirect; a redirect answer is a failure: `checked_at` is written,
/// `latest` stays, one log line, and no second request.
#[test]
fn client_redirect_is_a_failure_and_is_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let src = Source::answer("302 Found", "Location: /moved\r\n", Vec::new());
    assert!(write_client(dir.path(), "a", &|r| r.latest = Some("1.0.0".to_string())));
    let (c, lines) = check(dir.path(), String::new(), true);
    assert!(tick_client(&c, &src.client("a"), NOW));
    assert_eq!(src.gets(), 1);
    let r = read_client(dir.path(), "a");
    assert_eq!((r.checked_at, r.latest.as_deref()), (Some(NOW), Some("1.0.0")));
    let lines = lines.lock().unwrap().clone();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("update check: a: failed: "), "{lines:?}");
}

/// No test reaches a real release source: under `test-hooks` a client source that is not on the loopback address is
/// not requested, and nothing is written or logged.
#[test]
fn client_source_off_the_loopback_address_is_not_requested_under_test_hooks() {
    let dir = tempfile::tempdir().unwrap();
    let (c, lines) = check(dir.path(), String::new(), true);
    let off = ClientCheck { id: "a", source: ReleaseSource { url: "http://localhost:1/latest", field: "version" } };
    assert!(!tick_client(&c, &off, NOW));
    assert!(!dir.path().join("update-clients.json").exists());
    assert!(lines.lock().unwrap().is_empty());
}
