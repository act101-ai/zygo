//! The check of zygo's own releases (client model design K§6.5.2, K§9 P4-10; decisions K-D35, K-D37, phase 5 D35).
//!
//! One request reads the release's public VERSION file. The start check of `zygo claude` and `zygo opencode` and
//! `zygo update` use [`check_latest`] and [`latest`]; the launcher process runs [`spawn`]: one background thread that
//! calls [`tick`] 60 s after the call and then each hour. A tick writes `checked_at` and `latest` of `update.json`
//! and nothing else: no prompt, no install, no output to the terminal. Its only output is the `log` of its [`Check`].
//!
//! The client checks (K§6.5.4 "Check", K§6.7; node UP-7): each tick also runs [`tick_client`] for each client of
//! [`Check::clients`] (the clients whose flag `[update.clients.<id>] announce` is on and that have a release source).
//! A client check makes one GET of the client's release source each 24 h, by the client's own `checked_at` in
//! `update-clients.json`, and sends no header but a generic `User-Agent`.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use zygo_core::client::ReleaseSource;
use zygo_core::Agent;

/// The release repository.
const RELEASE_REPO: &str = "act101-ai/zygo";

/// The least time between two checks, in seconds.
const CHECK_EVERY: u64 = 24 * 60 * 60;

/// The total time limit of one check.
const CHECK_LIMIT: Duration = Duration::from_secs(2);

/// The time from [`spawn`] to the first tick.
const FIRST_TICK: Duration = Duration::from_secs(60);

/// The time between two ticks.
const TICK_EVERY: Duration = Duration::from_secs(60 * 60);

/// The most bytes of a client release source answer that a client check reads (K§6.7).
const CLIENT_BODY_MAX: usize = 64 * 1024;

/// The one header of a client check that zygo chooses (K§6.5.4 "Check"): generic, with no version and no system.
const CLIENT_USER_AGENT: &str = "zygo";

/// Under `test-hooks`, the only client sources that a client check requests: the loopback stubs of the tests (scheme
/// `http`, host `127.0.0.1`, no user part), so no test reaches a real release source.
#[cfg(feature = "test-hooks")]
fn loopback_source(url: &str) -> bool {
    reqwest::Url::parse(url)
        .is_ok_and(|u| u.scheme() == "http" && u.host_str() == Some("127.0.0.1") && u.username().is_empty() && u.password().is_none())
}

/// A runtime and a client for the release downloads. The runtime ends in the background: a name lookup that hangs
/// in its blocking thread does not hold the caller past the request's time limit.
#[doc(hidden)]
pub struct Http {
    rt: Option<tokio::runtime::Runtime>,
    client: reqwest::Client,
}

impl Http {
    /// `total` bounds a whole request (connect, send and body); `None` leaves only `connect` and `read`.
    pub fn new(connect: Duration, read: Duration, total: Option<Duration>) -> Result<Http, String> {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| format!("cannot start runtime: {e}"))?;
        let client = match total {
            None => build_client(connect, read),
            Some(t) => build(client_builder(connect, read).timeout(t)),
        }?;
        Ok(Http { rt: Some(rt), client })
    }

    pub fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        let rt = self.rt.as_ref().ok_or_else(|| "the runtime has ended".to_string())?;
        fetch(&self.client, rt, url)
    }
}

impl Drop for Http {
    fn drop(&mut self) {
        if let Some(rt) = self.rt.take() {
            rt.shutdown_background();
        }
    }
}

/// `v` without one leading `v`, and parsed; `None` when it breaks the version rule shared with `scripts/install.sh`
/// and `scripts/install.ps1` (`^v?MAJOR.MINOR.PATCH(-PRE)?(+BUILD)?$`). The semver grammar is that rule with stricter
/// identifiers, so the semver parse alone gives the result of the rule and the parse together.
#[doc(hidden)]
pub fn parsed(v: &str) -> Option<(String, semver::Version)> {
    let s = v.strip_prefix('v').unwrap_or(v);
    semver::Version::parse(s).ok().map(|p| (s.to_string(), p))
}

/// The version in the release's public VERSION file: the one request of a check.
#[doc(hidden)]
pub fn latest(http: &Http, base: &str) -> Result<(String, semver::Version), String> {
    let url = format!("{base}/latest/download/VERSION");
    let body = http.get(&url)?;
    let text = String::from_utf8_lossy(&body);
    parsed(text.trim()).ok_or_else(|| format!("bad VERSION from {url}"))
}

/// What one request gives: the latest release or the reason of the failure.
type Found = Result<(String, semver::Version), String>;

/// The latest release at `base`, or the reason of the failure; `None` when the request thread did not start (no GET
/// was made). The request runs on its own thread, so the 2 s limit also covers the client set-up and the name lookup;
/// the request has the same limit, so the thread ends by itself.
fn latest_or_reason(base: String) -> Option<Found> {
    on_request_thread(move || Http::new(CHECK_LIMIT, CHECK_LIMIT, Some(CHECK_LIMIT)).and_then(|h| latest(&h, &base)))
}

/// Runs `request` on its own thread and waits for its answer at most 2 s; `None` when the thread did not start.
fn on_request_thread(request: impl FnOnce() -> Found + Send + 'static) -> Option<Found> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("update-check".into())
        .spawn(move || {
            let _ = tx.send(request());
        })
        .ok()?;
    Some(answer(rx.recv_timeout(CHECK_LIMIT)))
}

/// The latest release of a client at its release source (K§6.7): one GET with no header but the generic
/// `User-Agent`, no system proxy, no redirect followed, HTTPS only (not under `test-hooks`: the test stubs are plain
/// HTTP), 2 s in total; a redirect answer, an answer above 64 KiB, a body that is not JSON and a field that is not a
/// version are failures.
fn client_latest(source: ReleaseSource) -> Found {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| format!("cannot start runtime: {e}"))?;
    let builder = client_builder(CHECK_LIMIT, CHECK_LIMIT)
        .timeout(CHECK_LIMIT)
        .user_agent(CLIENT_USER_AGENT)
        .redirect(reqwest::redirect::Policy::none());
    #[cfg(not(feature = "test-hooks"))]
    let builder = builder.https_only(true);
    let client = build(builder)?;
    let body = rt.block_on(fetch_bounded(&client, source.url, CLIENT_BODY_MAX));
    // A name lookup that hangs in a blocking thread does not hold this thread.
    rt.shutdown_background();
    let body = body?;
    let doc: serde_json::Value = serde_json::from_slice(&body).map_err(|_| format!("bad answer from {}", source.url))?;
    doc.get(source.field).and_then(serde_json::Value::as_str).and_then(parsed).ok_or_else(|| format!("bad version from {}", source.url))
}

/// The body at `url`, read chunk by chunk; more than `max` bytes is a failure, so a large answer is not read whole.
async fn fetch_bounded(client: &reqwest::Client, url: &str, max: usize) -> Result<Vec<u8>, String> {
    let mut resp = client.get(url).send().await.map_err(|e| format!("cannot download {url}: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("cannot download {url}: HTTP {status}"));
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("cannot download {url}: {e}"))? {
        if body.len() + chunk.len() > max {
            return Err(format!("answer from {url} is larger than {max} bytes"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The answer of the request thread, or the reason that there is none.
fn answer(got: Result<Found, std::sync::mpsc::RecvTimeoutError>) -> Found {
    match got {
        Ok(found) => found,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(format!("no answer in {} s", CHECK_LIMIT.as_secs())),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err("the request thread ended with no answer".to_string()),
    }
}

/// The latest release at `base`, or `None` on any failure or when the 2 s limit ends first.
pub fn check_latest(base: String) -> Option<(String, semver::Version)> {
    latest_or_reason(base).and_then(Result::ok)
}

/// The release base URL. Under `test-hooks`, `ZYGO_RELEASE_BASE` (read through `env`) replaces it.
pub fn release_base(env: &dyn Fn(&str) -> Option<OsString>) -> String {
    #[cfg(feature = "test-hooks")]
    if let Some(b) = env("ZYGO_RELEASE_BASE").and_then(|b| b.into_string().ok()) {
        return b;
    }
    #[cfg(not(feature = "test-hooks"))]
    let _ = env;
    format!("https://github.com/{RELEASE_REPO}/releases")
}

fn client_builder(connect: Duration, read: Duration) -> reqwest::ClientBuilder {
    reqwest::Client::builder().no_proxy().connect_timeout(connect).read_timeout(read)
}

/// Installs the rustls `ring` provider (once; an earlier install is not an error), so every caller is safe.
fn build_client(connect: Duration, read: Duration) -> Result<reqwest::Client, String> {
    build(client_builder(connect, read))
}

fn build(b: reqwest::ClientBuilder) -> Result<reqwest::Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    b.build().map_err(|e| format!("http client: {e}"))
}

fn fetch(client: &reqwest::Client, rt: &tokio::runtime::Runtime, url: &str) -> Result<Vec<u8>, String> {
    rt.block_on(async {
        let resp = client.get(url).send().await.map_err(|e| format!("cannot download {url}: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("cannot download {url}: HTTP {status}"));
        }
        resp.bytes().await.map(|b| b.to_vec()).map_err(|e| format!("cannot download {url}: {e}"))
    })
}

/// What the background check needs.
#[derive(Clone)]
pub struct Check {
    /// The directory of `update.json`.
    pub cache_dir: PathBuf,
    /// The release base URL ([`release_base`]).
    pub release_base: String,
    /// `false`: no tick reads, requests or writes anything ([`enabled`]).
    pub enabled: bool,
    /// The client checks of each tick ([`client_checks`]).
    pub clients: Vec<ClientCheck>,
    /// The one sink of the check: a failure line goes here.
    pub log: Arc<dyn Fn(&str) + Send + Sync>,
}

/// The background check is on: `[update] check` (`cfg_check`) is true and `ZYGO_NO_UPDATE_CHECK` is unset or empty.
/// The session and pane markers (`ZYGO_SESSION`, `ZYGO_WORKSPACE`), a terminal and `-p` do not count (K§6.5.2).
#[doc(hidden)]
pub fn enabled(cfg_check: bool, env: &dyn Fn(&str) -> Option<OsString>) -> bool {
    cfg_check && !env("ZYGO_NO_UPDATE_CHECK").is_some_and(|v| !v.is_empty())
}

/// One check at the time `now` (Unix seconds). `true`: one GET was made. No GET when `check.enabled` is false or the
/// last check is less than 24 h before `now`; a check time after `now` (the clock went back) does not count. After
/// the GET, `checked_at` is `now`, and `latest` is the found version; a failure keeps `latest` and gives one line
/// `update check: failed: <reason>` to `check.log`. When the request thread does not start, no GET is made and
/// nothing is written.
pub fn tick(check: &Check, now: u64) -> bool {
    tick_with(check, now, &latest_or_reason)
}

/// [`tick`] with its request: `request` gives `None` when it made no GET.
fn tick_with(check: &Check, now: u64, request: &dyn Fn(String) -> Option<Found>) -> bool {
    if !check.enabled {
        return false;
    }
    let state = zygo_core::update_state::read_zygo(&check.cache_dir);
    if state.checked_at.is_some_and(|t| t <= now && now - t < CHECK_EVERY) {
        return false;
    }
    let Some(found) = request(check.release_base.clone()) else { return false };
    let version = found.as_ref().ok().map(|(v, _)| v.clone());
    // A write that does not get the lock is silent: the next tick makes the GET again (D35).
    zygo_core::update_state::write_zygo(&check.cache_dir, &|z| {
        z.checked_at = Some(now);
        if let Some(v) = &version {
            z.latest = Some(v.clone());
        }
    });
    if let Err(reason) = found {
        (check.log)(&format!("update check: failed: {}", zygo_core::esc(&reason)));
    }
    true
}

/// One client check (K§6.5.4 "Check"): the client id and its release source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientCheck {
    /// The client id: the key of its record in `update-clients.json`.
    pub id: &'static str,
    /// The release source of the client's descriptor.
    pub source: ReleaseSource,
}

/// The client checks of `cfg`: each client whose flag `[update.clients.<id>] announce` is on
/// ([`zygo_config::announce_client_updates`]) and that has a release source, in `Agent::ALL` order. A flag that is on
/// for a client with no release source gives no check (`zygo config check` reports it).
pub fn client_checks(cfg: &zygo_config::Config) -> Vec<ClientCheck> {
    Agent::ALL
        .iter()
        .map(|a| a.spec())
        .filter(|s| zygo_config::announce_client_updates(cfg, s))
        .filter_map(|s| s.release_source.map(|source| ClientCheck { id: s.id, source }))
        .collect()
}

/// One client check at the time `now` (Unix seconds). `true`: one GET was made. No GET when `check.enabled` is false
/// or the client's last check is less than 24 h before `now` (its own `checked_at` in `update-clients.json`; a check
/// time after `now` does not count). After the GET, the client's `checked_at` is `now` and `latest` is the found
/// version; a failure keeps `latest` and gives one line `update check: <id>: failed: <reason>` to `check.log`. Under
/// `test-hooks` a source that is not on the loopback address is not requested.
pub fn tick_client(check: &Check, client: &ClientCheck, now: u64) -> bool {
    if !check.enabled {
        return false;
    }
    #[cfg(feature = "test-hooks")]
    if !loopback_source(client.source.url) {
        return false;
    }
    let state = zygo_core::update_state::read_client(&check.cache_dir, client.id);
    if state.checked_at.is_some_and(|t| t <= now && now - t < CHECK_EVERY) {
        return false;
    }
    let source = client.source;
    let Some(found) = on_request_thread(move || client_latest(source)) else { return false };
    let version = found.as_ref().ok().map(|(v, _)| v.clone());
    // A write that does not get the lock is silent: the next tick makes the GET again (D35).
    zygo_core::update_state::write_client(&check.cache_dir, client.id, &|r| {
        r.checked_at = Some(now);
        if let Some(v) = &version {
            r.latest = Some(v.clone());
        }
    });
    if let Err(reason) = found {
        (check.log)(&format!("update check: {}: failed: {}", zygo_core::esc(client.id), zygo_core::esc(&reason)));
    }
    true
}

/// Set by the first [`spawn`] of the process.
static STARTED: AtomicBool = AtomicBool::new(false);

/// Starts the one background check thread of the process: the first tick 60 s after the call, then one tick each
/// hour. A second call does nothing. The thread is detached; the exit of the process ends it.
pub fn spawn(check: Check) {
    start(check, &STARTED);
}

/// [`spawn`] with its flag. `true`: this call started the thread and gave the caller its signal mask back. The thread
/// is made while the caller blocks SIGINT, SIGQUIT, SIGTERM and SIGHUP, so it has them blocked from its first
/// instruction: the launcher's signal handlers run on the other threads only (D35). When the signals cannot be
/// blocked, no thread starts.
fn start(check: Check, started: &AtomicBool) -> bool {
    if started.swap(true, Ordering::SeqCst) {
        return false;
    }
    let spawned = with_signals_blocked(move || std::thread::Builder::new().name("update-tick".into()).spawn(move || run(&check)).is_ok());
    matches!(spawned, Some((true, true)))
}

fn run(check: &Check) {
    std::thread::sleep(FIRST_TICK);
    loop {
        if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            tick_all(check, d.as_secs());
        }
        std::thread::sleep(TICK_EVERY);
    }
}

/// One tick of the background thread at the time `now`: the check of zygo's own releases ([`tick`]), then each client
/// check of [`Check::clients`] ([`tick_client`]).
#[doc(hidden)]
pub fn tick_all(check: &Check, now: u64) {
    tick(check, now);
    for c in &check.clients {
        tick_client(check, c, now);
    }
}

/// Runs `f` while the calling thread blocks SIGINT, SIGQUIT, SIGTERM and SIGHUP, then sets the caller's old mask
/// again. `None`: the signals could not be blocked and `f` did not run. Else the value of `f` and `true` when the old
/// mask was set again.
#[cfg(unix)]
fn with_signals_blocked<T>(f: impl FnOnce() -> T) -> Option<(T, bool)> {
    // SAFETY: `set` and `old` are locals; `set` is initialised by `sigemptyset` and `old` is written by the first
    // `pthread_sigmask` before any read. `pthread_sigmask` changes only the mask of the calling thread.
    let mut old: libc::sigset_t = unsafe { std::mem::zeroed() };
    let blocked = unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in [libc::SIGINT, libc::SIGQUIT, libc::SIGTERM, libc::SIGHUP] {
            libc::sigaddset(&mut set, s);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, &mut old) == 0
    };
    if !blocked {
        return None;
    }
    let out = f();
    // SAFETY: `old` is the mask that the call above gave.
    let restored = unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &old, std::ptr::null_mut()) } == 0;
    Some((out, restored))
}

#[cfg(not(unix))]
fn with_signals_blocked<T>(f: impl FnOnce() -> T) -> Option<(T, bool)> {
    Some((f(), true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    /// Serves one connection: writes `head`, then `body`, then holds the socket `hold_ms`. Returns the URL.
    fn serve_once(head: &'static str, body: &'static [u8], hold_ms: u64) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let Ok((mut s, _)) = l.accept() else { return };
            let mut buf = [0u8; 1024];
            let _ = std::io::Read::read(&mut s, &mut buf);
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body);
            let _ = s.flush();
            std::thread::sleep(Duration::from_millis(hold_ms));
        });
        format!("http://127.0.0.1:{port}/f")
    }

    fn rt() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
    }

    #[test]
    #[ignore = "timing: asserts elapsed time of a 300 ms read timeout"]
    fn fetch_ends_a_stalled_read_after_the_read_timeout() {
        let url = serve_once("HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n", b"abc", 4000);
        let c = build_client(Duration::from_secs(5), Duration::from_millis(300)).unwrap();
        let t = Instant::now();
        let e = fetch(&c, &rt(), &url).unwrap_err();
        assert!(e.starts_with(&format!("cannot download {url}: ")), "{e}");
        assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
    }

    #[test]
    #[ignore = "timing: the server thread must answer inside a 300 ms read timeout"]
    fn fetch_still_reads_a_moving_body_whole() {
        let url = serve_once("HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\n", b"abcd", 100);
        let c = build_client(Duration::from_secs(5), Duration::from_millis(300)).unwrap();
        assert_eq!(fetch(&c, &rt(), &url).unwrap(), b"abcd");
    }

    #[test] // reqwest prints `connect_timeout` in the Debug of a ClientBuilder (async_impl/client.rs, `Config::fmt_fields`)
    fn client_builder_carries_the_connect_timeout() {
        let b = client_builder(Duration::from_millis(1234), Duration::from_millis(5678));
        let d = format!("{b:?}");
        assert!(d.contains("connect_timeout: 1.234s"), "{d}");
    }

    #[test]
    fn version_rule() {
        for ok in ["1.2.3", "v1.2.3", "1.2.3-rc.1", "1.2.3+b.1"] {
            assert_eq!(parsed(ok).map(|(s, _)| s).as_deref(), Some(ok.trim_start_matches('v')), "{ok}");
        }
        for bad in ["1.2", "abc", "1.2.3.4", "1.2.3-", "../x", "", "vv1.2.3", " 1.2.3", "1.2.3 ", "01.2.3", "1.2.3-a..b", "=1.2.3"] {
            assert_eq!(parsed(bad), None, "{bad}");
        }
    }

    /// Review round 1 (L3): under `test-hooks` a client source must be plain HTTP on 127.0.0.1 with no user part.
    #[cfg(feature = "test-hooks")]
    #[test]
    fn only_a_loopback_source_is_a_test_source() {
        for (url, ok) in [
            ("http://127.0.0.1:1/latest", true),
            ("http://127.0.0.1:1@example.com/", false),
            ("http://localhost:1/latest", false),
            ("https://127.0.0.1:1/latest", false),
            ("http://user@127.0.0.1:1/latest", false),
        ] {
            assert_eq!(loopback_source(url), ok, "{url}");
        }
    }

    #[test]
    fn the_timing_is_the_decided_values() {
        assert_eq!(CHECK_EVERY, 24 * 60 * 60);
        assert_eq!(CHECK_LIMIT, Duration::from_secs(2));
        assert_eq!(FIRST_TICK, Duration::from_secs(60));
        assert_eq!(TICK_EVERY, Duration::from_secs(3600));
    }

    /// A request thread that ends with no answer has its own reason; the 2 s limit has the other one.
    #[test]
    fn a_request_thread_with_no_answer_has_its_own_reason() {
        use std::sync::mpsc::RecvTimeoutError;
        assert_eq!(answer(Err(RecvTimeoutError::Disconnected)), Err("the request thread ended with no answer".to_string()));
        assert_eq!(answer(Err(RecvTimeoutError::Timeout)), Err("no answer in 2 s".to_string()));
        assert_eq!(answer(Ok(Err("x".to_string()))), Err("x".to_string()));
    }

    /// A request thread that does not start makes no GET: the tick gives `false`, writes nothing and logs nothing.
    #[test]
    fn a_tick_whose_request_thread_does_not_start_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let lines: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let sink = lines.clone();
        let c = Check {
            cache_dir: dir.path().to_path_buf(),
            release_base: "http://127.0.0.1:1".to_string(),
            enabled: true,
            clients: Vec::new(),
            log: Arc::new(move |l: &str| sink.lock().unwrap().push(l.to_string())),
        };
        assert!(!tick_with(&c, 1_800_000_000, &|_| None));
        assert!(!dir.path().join("update.json").exists());
        assert!(lines.lock().unwrap().is_empty());
    }

    /// The tick thread is made with the four signals blocked, so it has them blocked; the caller gets its old mask
    /// back.
    #[cfg(unix)]
    #[test]
    fn the_tick_thread_has_the_signals_blocked_and_the_caller_keeps_its_mask() {
        fn blocked_now() -> Vec<bool> {
            // SAFETY: `cur` is a local that `pthread_sigmask` writes before it is read.
            unsafe {
                let mut cur: libc::sigset_t = std::mem::zeroed();
                assert_eq!(libc::pthread_sigmask(libc::SIG_BLOCK, std::ptr::null(), &mut cur), 0);
                [libc::SIGINT, libc::SIGQUIT, libc::SIGTERM, libc::SIGHUP].iter().map(|s| libc::sigismember(&cur, *s) == 1).collect()
            }
        }
        std::thread::spawn(|| {
            assert_eq!(blocked_now(), vec![false; 4]);
            let (inner, restored) = with_signals_blocked(|| std::thread::spawn(blocked_now).join().unwrap()).unwrap();
            assert_eq!(inner, vec![true; 4]);
            assert!(restored);
            assert_eq!(blocked_now(), vec![false; 4]);
        })
        .join()
        .unwrap();
    }

    /// One thread for the process: the second start with the same flag starts nothing. The check is off, so the
    /// started thread never reads or writes.
    #[test]
    fn the_second_start_starts_nothing() {
        let off = Check { cache_dir: PathBuf::new(), release_base: String::new(), enabled: false, clients: Vec::new(), log: Arc::new(|_: &str| {}) };
        let flag = AtomicBool::new(false);
        assert!(start(off.clone(), &flag));
        assert!(!start(off, &flag));
    }
}
