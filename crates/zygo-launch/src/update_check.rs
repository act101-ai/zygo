//! The check of zygo's own releases (client model design K§6.5.2, K§9 P4-10; decisions K-D35, K-D37, phase 5 D35).
//!
//! One request reads the release's public VERSION file. The start check of `zygo claude` and `zygo opencode` and
//! `zygo update` use [`check_latest`] and [`latest`]; the launcher process runs [`spawn`]: one background thread that
//! calls [`tick`] 60 s after the call and then each hour. A tick writes `checked_at` and `latest` of `update.json`
//! and nothing else: no prompt, no install, no output to the terminal. Its only output is the `log` of its [`Check`].

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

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

/// The latest release at `base`, or the reason of the failure. The request runs on its own thread, so the 2 s limit
/// also covers the client set-up and the name lookup; the request has the same limit, so the thread ends by itself.
fn latest_or_reason(base: String) -> Result<(String, semver::Version), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("update-check".into())
        .spawn(move || {
            let found = Http::new(CHECK_LIMIT, CHECK_LIMIT, Some(CHECK_LIMIT)).and_then(|h| latest(&h, &base));
            let _ = tx.send(found);
        })
        .map_err(|e| format!("cannot start the request thread: {e}"))?;
    match rx.recv_timeout(CHECK_LIMIT) {
        Ok(found) => found,
        Err(_) => Err(format!("no answer in {} s", CHECK_LIMIT.as_secs())),
    }
}

/// The latest release at `base`, or `None` on any failure or when the 2 s limit ends first.
pub fn check_latest(base: String) -> Option<(String, semver::Version)> {
    latest_or_reason(base).ok()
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
/// `update check: failed: <reason>` to `check.log`.
pub fn tick(check: &Check, now: u64) -> bool {
    if !check.enabled {
        return false;
    }
    let state = zygo_core::update_state::read_zygo(&check.cache_dir);
    if state.checked_at.is_some_and(|t| t <= now && now - t < CHECK_EVERY) {
        return false;
    }
    let found = latest_or_reason(check.release_base.clone());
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

/// Set by the first [`spawn`] of the process.
static STARTED: AtomicBool = AtomicBool::new(false);

/// Starts the one background check thread of the process: the first tick 60 s after the call, then one tick each
/// hour. A second call does nothing. The thread is detached; the exit of the process ends it.
pub fn spawn(check: Check) {
    start(check, &STARTED);
}

/// [`spawn`] with its flag. `true`: this call started the thread.
fn start(check: Check, started: &AtomicBool) -> bool {
    if started.swap(true, Ordering::SeqCst) {
        return false;
    }
    std::thread::Builder::new().name("update-tick".into()).spawn(move || run(&check)).is_ok()
}

fn run(check: &Check) {
    block_signals();
    std::thread::sleep(FIRST_TICK);
    loop {
        if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            tick(check, d.as_secs());
        }
        std::thread::sleep(TICK_EVERY);
    }
}

/// The launcher's signal handlers run on the other threads only (D35).
#[cfg(unix)]
fn block_signals() {
    // SAFETY: `set` is a local, initialised by `sigemptyset` before any other use; `pthread_sigmask` changes only the
    // mask of the calling thread.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in [libc::SIGINT, libc::SIGQUIT, libc::SIGTERM, libc::SIGHUP] {
            libc::sigaddset(&mut set, s);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }
}

#[cfg(not(unix))]
fn block_signals() {}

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

    #[test]
    fn the_timing_is_the_decided_values() {
        assert_eq!(CHECK_EVERY, 24 * 60 * 60);
        assert_eq!(CHECK_LIMIT, Duration::from_secs(2));
        assert_eq!(FIRST_TICK, Duration::from_secs(60));
        assert_eq!(TICK_EVERY, Duration::from_secs(3600));
    }

    /// One thread for the process: the second start with the same flag starts nothing. The check is off, so the
    /// started thread never reads or writes.
    #[test]
    fn the_second_start_starts_nothing() {
        let off = Check { cache_dir: PathBuf::new(), release_base: String::new(), enabled: false, log: Arc::new(|_: &str| {}) };
        let flag = AtomicBool::new(false);
        assert!(start(off.clone(), &flag));
        assert!(!start(off, &flag));
    }
}
