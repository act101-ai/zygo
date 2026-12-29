//! The `codex` kind (auth providers design A§5.1 row `codex`, A§5.6; A-D25): the ChatGPT login of a Codex account.
//! The account is a `CODEX_HOME` directory; zygo reads the access token and the account id from the vendor's
//! `auth.json` there on each request and keeps no copy. The request facts are those of premise PA1
//! (`fixtures/codex-login/result.json`): the backend URL and path, the headers, and the body fields the backend
//! refuses other values of. A token inside the margin of premise PA2 is renewed before the request goes out
//! (`refresh`: under the account's lock, written back in the vendor's form).

use std::fmt;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use bytes::Bytes;
use http::{HeaderMap, HeaderValue};
use serde_json::Value;
use sha2::{Digest, Sha256};
use zygo_config::keys::Secret;
use zygo_config::{Dialect, Provider};
use zygo_core::paths::Paths;

use super::{Credential, LoginDirs, Missing, ProviderKind, RequestCtx};
use crate::errors::ZygoError;
use crate::tee::COPY_MAX;
use crate::Url;

/// The Codex backend (PA1 `base_url`); `ProviderKind::Codex.fixed()` holds the same value.
pub const BASE_URL: &str = "https://chatgpt.com/backend-api/codex";
/// The path of a model request under `BASE_URL` (PA1 `path`).
pub const PATH: &str = "/responses";
/// The Codex version of the PA1 record (`fixtures/codex-login/result.json` `codex_version`): the `version` header and
/// the `client_version` query of `GET <BASE_URL>/models` (the live run of AP-17: the backend answers 400 without it).
pub const CLIENT_VERSION: &str = "0.173.0";
/// The PA1 headers with a plain value in the record, as recorded (Codex 0.173.0).
const PLAIN: &[(&str, &str)] = &[
    ("version", CLIENT_VERSION),
    ("x-openai-internal-codex-responses-lite", "true"),
    ("accept", "text/event-stream"),
    ("content-type", "application/json"),
    ("originator", "codex_exec"),
    ("user-agent", "codex_exec/0.173.0 (os omitted) xterm-256color (codex_exec; 0.173.0)"),
];
/// The PA1 headers zygo does not send: `content-encoding` (the body is sent as plain JSON), `accept-encoding` and
/// `cookie` (never forwarded, §7.3; the cookie is the browser's, not part of `auth.json`), and the headers whose
/// record value is only a shape word (`present`, `json`): the record does not hold a value to send. PA1 `minimal_headers`
/// got the full answer without them.
pub const NOT_SENT: &[&str] =
    &["content-encoding", "accept-encoding", "cookie", "x-codex-beta-features", "x-codex-window-id", "x-codex-turn-metadata", "x-codex-routing-hint"];
/// The largest `auth.json` read.
const AUTH_MAX: u64 = 1 << 20;
/// The token endpoint (PA2 `refresh_url`).
pub const REFRESH_URL: &str = "https://auth.openai.com/oauth/token";
/// The `client_id` of the refresh body (PA2 `refresh_body_values`).
const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
/// The `refresh_reason` of the refresh body (PA2 `refresh_body_values`, the value of each recorded refresh).
const REFRESH_REASON: &str = "proactive_expiry";
/// A token that expires within this time of now is renewed (PA2 `margin_s`).
pub const MARGIN: Duration = Duration::from_secs(300);
/// The lock file of an account, beside `auth.json`, or beside its target when `auth.json` is a symbolic link (PA2
/// records no lock file of the Codex program).
pub const LOCK_FILE: &str = "auth.json.lock";

/// The lock file of the Codex CLI beside `auth.json`, or beside its target when it is a link (D5, PA7): zygo locks it
/// before `LOCK_FILE`, so a refresh by the CLI and one by zygo never run at once. Created with mode 0600 when missing.
pub const VENDOR_LOCK_FILE: &str = "auth.lock";

/// The connect timeout of the refresh POST.
const POST_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// The read timeout of the refresh POST.
const POST_READ_TIMEOUT: Duration = Duration::from_secs(60);

/// The longest wait for one of the two locks (D5): above the worst case of a refresh in flight (the POST's connect
/// and read timeouts) by a margin of 10 s. A wait that passes it ends in `lock_failed`.
pub const LOCK_WAIT: Duration = Duration::from_secs(POST_CONNECT_TIMEOUT.as_secs() + POST_READ_TIMEOUT.as_secs() + 10);
/// The temporary file of a write-back, beside `auth.json`; written only under the lock.
const TEMP_FILE: &str = ".auth.json.zygo-tmp";
/// The recovery file, beside `auth.json`: the renewed login in the vendor's form (mode 0600) when the write of
/// `auth.json` failed after the token endpoint spent the old refresh token. Written only under the lock.
pub const RECOVERY_FILE: &str = "auth.json.zygo-recovery";
/// The largest answer of the token endpoint read.
pub(crate) const ANSWER_MAX: usize = 1 << 20;

/// The seven-day window of a Codex response (quota HUD design Q§5.3, D16): its used percent and its reset time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CodexQuota {
    /// `x-codex-<w>-used-percent`, a finite number; range checks stay in the HUD.
    pub used_percent: f64,
    /// `x-codex-<w>-reset-at` when it is digits only, else `None`.
    pub resets_at: Option<u64>,
}

/// The minutes of the seven-day window.
const SEVEN_DAYS_MIN: u64 = 10080;

/// The window of a response whose `x-codex-<w>-window-minutes` is 10080, the primary first. `None` with neither window
/// at 10080, with no headers, or with a `used-percent` that is not a finite number; `resets_at` is `None` when
/// `reset-at` is not digits.
pub fn seven_day(headers: &HeaderMap) -> Option<CodexQuota> {
    let text = |w: &str, f: &str| headers.get(format!("x-codex-{w}-{f}")).and_then(|v| v.to_str().ok()).map(str::trim);
    let w = ["primary", "secondary"].into_iter().find(|w| text(w, "window-minutes").and_then(|m| m.parse::<u64>().ok()) == Some(SEVEN_DAYS_MIN))?;
    let used_percent = text(w, "used-percent")?.parse::<f64>().ok().filter(|u| u.is_finite())?;
    let resets_at = text(w, "reset-at").filter(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit())).and_then(|r| r.parse().ok());
    Some(CodexQuota { used_percent, resets_at })
}

/// The account directory (A§5.6 item 1, A-D25): `default` or none = `<home>/.codex`; another name =
/// `<data_dir>/auth/codex/<name>`.
pub fn account_dir(paths: &Paths, home: &Path, account: Option<&str>) -> PathBuf {
    match account {
        None | Some("default") => home.join(".codex"),
        Some(name) => paths.data_dir.join("auth").join("codex").join(name),
    }
}

/// An account name that is one plain path part: no separator, not `.` or `..`, not empty.
fn plain_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

/// The parsed `auth.json` of an account (PA2 form): the access token, the account id and the token's expiry (the
/// `exp` claim of the access token, a JWT). Its `Debug` prints the expiry only.
#[derive(Clone)]
pub struct Login {
    token: Secret,
    account: Option<Secret>,
    expires: SystemTime,
}

impl Login {
    pub fn access_token(&self) -> &Secret {
        &self.token
    }
    /// `tokens.account_id`; none when absent (PA1 `minimal_without_account_id` was answered).
    pub fn account_id(&self) -> Option<&Secret> {
        self.account.as_ref()
    }
    pub fn expires(&self) -> SystemTime {
        self.expires
    }
    /// The token expires within `MARGIN` of `now` (PA2): it is renewed before use.
    pub fn due(&self, now: SystemTime) -> bool {
        now + MARGIN >= self.expires
    }
    /// The credential of this login (A§5.6 item 5: the scrub gets the access token).
    pub(crate) fn credential(self) -> Credential {
        Credential::login(self.token, self.account)
    }
}

impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Login").field("access_token", &"<redacted>").field("account_id", &"<redacted>").field("expires", &self.expires).finish()
    }
}

/// A value that can go in a header: not empty, visible ASCII only.
fn header_safe(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic())
}

/// The `exp` claim of a JWT, as a time.
fn jwt_exp(token: &str) -> Option<SystemTime> {
    let mut parts = token.split('.');
    let (Some(_), Some(claims), Some(_), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return None };
    let raw = URL_SAFE_NO_PAD.decode(claims.trim_end_matches('=')).ok()?;
    let exp = serde_json::from_slice::<Value>(&raw).ok()?.get("exp")?.as_u64()?;
    UNIX_EPOCH.checked_add(Duration::from_secs(exp))
}

/// The login in `<dir>/auth.json`: `tokens.access_token` (a JWT with an `exp` claim) and `tokens.account_id`. An
/// absent, unreadable, malformed or partial file, or a token without an expiry, is `Missing::NoLogin`.
pub fn read_login(dir: &Path) -> Result<Login, Missing> {
    let v = read_auth(dir).ok_or(Missing::NoLogin)?;
    login_of(&v).ok_or(Missing::NoLogin)
}

/// `<dir>/auth.json` as JSON; none when absent, unreadable or malformed.
fn read_auth(dir: &Path) -> Option<Value> {
    use std::io::Read;
    let f = std::fs::File::open(dir.join("auth.json")).ok()?;
    let mut raw = Vec::new();
    f.take(AUTH_MAX).read_to_end(&mut raw).ok()?;
    serde_json::from_slice(&raw).ok()
}

/// The login of the parsed `auth.json` `v`.
fn login_of(v: &Value) -> Option<Login> {
    let tokens = v.get("tokens")?;
    let token = tokens.get("access_token").and_then(Value::as_str).filter(|t| header_safe(t))?;
    let expires = jwt_exp(token)?;
    let account = tokens.get("account_id").and_then(Value::as_str).filter(|a| header_safe(a)).map(Secret::new);
    Some(Login { token: Secret::new(token), account, expires })
}

/// The state of the login of an account at `now`, with the token's expiry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginState {
    Ok(SystemTime),
    /// The token expired at or before `now`.
    Expired(SystemTime),
    NoLogin,
}

/// The state of the login in `dir` at `now`.
pub fn state(dir: &Path, now: SystemTime) -> LoginState {
    match read_login(dir) {
        Err(_) => LoginState::NoLogin,
        Ok(l) if now >= l.expires => LoginState::Expired(l.expires),
        Ok(l) => LoginState::Ok(l.expires),
    }
}

/// The account directory of provider `p`; none for an account name that is not one plain path part, or for the
/// default account without an absolute home.
pub(crate) fn dir_of(p: &Provider, dirs: &LoginDirs) -> Option<PathBuf> {
    let account = p.account.as_deref();
    if account.is_some_and(|a| !plain_name(a)) {
        return None;
    }
    let home = dirs.home.as_deref().unwrap_or(Path::new(""));
    if !home.is_absolute() && matches!(account, None | Some("default")) {
        return None;
    }
    Some(account_dir(&dirs.paths, home, account))
}

/// A refresh that did not renew the login (A§5.6 item 3): the vendor's error code, or zygo's word for the failure
/// (`no_login`, `in_runtime`, `lock_failed`, `no_answer`, `bad_answer`, `unknown`, `endpoint_refused`, `write_failed`), and the
/// HTTP status of the token endpoint's answer. It holds no token: a vendor code that holds one becomes `unknown`.
/// After a renewal whose write of `auth.json` failed, the code is `write_failed_kept_in_<RECOVERY_FILE>` and `renewed`
/// holds the new login (its `Debug` prints no token).
#[derive(Debug, Clone, thiserror::Error)]
#[error("the login could not be renewed: {code}")]
pub struct RefreshFailed {
    code: String,
    status: Option<u16>,
    renewed: Option<Login>,
}

impl PartialEq for RefreshFailed {
    fn eq(&self, o: &RefreshFailed) -> bool {
        (&self.code, self.status, self.renewed.is_some()) == (&o.code, o.status, o.renewed.is_some())
    }
}

impl Eq for RefreshFailed {}

impl RefreshFailed {
    fn new(code: &str, status: Option<u16>) -> RefreshFailed {
        RefreshFailed { code: code.to_string(), status, renewed: None }
    }
    /// The new login of a renewal whose write of `auth.json` failed while `RECOVERY_FILE` holds it: the current
    /// request uses it.
    pub fn renewed(&self) -> Option<&Login> {
        self.renewed.as_ref()
    }
    /// The vendor's error code, or zygo's word for the failure; only `[A-Za-z0-9._-]`, at most 64 characters.
    pub fn code(&self) -> &str {
        &self.code
    }
    /// The HTTP status of the token endpoint's answer; none when no answer came.
    pub fn status(&self) -> Option<u16> {
        self.status
    }
}

/// The POST of a refresh body to the token endpoint: (status, answer bytes), or `Err` when no answer came.
pub(crate) type Post<'a> = &'a dyn Fn(&Url, Vec<u8>) -> Result<(u16, Vec<u8>), ()>;

/// Renews the login of the account `dir` when its token is inside the margin of PA2 at `now` (A§5.6 item 3, A§6
/// `refresh(account)`): takes `VENDOR_LOCK_FILE` and then `LOCK_FILE` beside `auth.json`, each with a bounded wait,
/// settles the recovery file (D6), reads the file again, renews only when the token is still inside the margin, and
/// writes the file back atomically in the vendor's form. Returns the
/// login the file holds afterward. Blocks: called inside a Tokio runtime it returns the code `in_runtime` and does
/// nothing. `last_refresh` holds the wall-clock time; `now` only decides whether a renewal is due. `endpoint` is the
/// token endpoint (`REFRESH_URL`): https, or http to a loopback host.
pub fn refresh(dir: &Path, endpoint: &Url, now: SystemTime) -> Result<Login, RefreshFailed> {
    refresh_at(dir, endpoint, now, false, LOCK_WAIT)
}

/// `refresh` with the wait for each lock set to `wait` (a test seam: `LOCK_WAIT` is too long to wait out in a test).
#[cfg(feature = "test-hooks")]
pub fn refresh_with_lock_wait(dir: &Path, endpoint: &Url, now: SystemTime, wait: Duration) -> Result<Login, RefreshFailed> {
    refresh_at(dir, endpoint, now, false, wait)
}

/// `refresh`, with a crash point between the temporary file and the rename: the write stops there and the temporary
/// file stays, as after a crash of the process.
#[cfg(feature = "test-hooks")]
pub fn refresh_crash_before_rename(dir: &Path, endpoint: &Url, now: SystemTime) -> Result<Login, RefreshFailed> {
    refresh_at(dir, endpoint, now, true, LOCK_WAIT)
}

fn refresh_at(dir: &Path, endpoint: &Url, now: SystemTime, crash: bool, wait: Duration) -> Result<Login, RefreshFailed> {
    if !crate::provider::upstream_allowed(endpoint.as_str()) {
        return Err(RefreshFailed::new("endpoint_refused", None));
    }
    if tokio::runtime::Handle::try_current().is_ok() {
        return Err(RefreshFailed::new("in_runtime", None));
    }
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_| RefreshFailed::new("no_answer", None))?;
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(POST_CONNECT_TIMEOUT)
        .read_timeout(POST_READ_TIMEOUT)
        .build()
        .map_err(|_| RefreshFailed::new("no_answer", None))?;
    renew_waiting(dir, Some(endpoint), now, &|u, b| rt.block_on(post(&http, u, b)), crash, wait)
}

/// The login of `dir` for a request at `now`: as read when its token is outside the margin, else renewed by `renew`.
/// None when the account has no login.
pub(crate) fn current(dir: &Path, endpoint: Option<&Url>, now: SystemTime, post: Post) -> Result<Option<Login>, RefreshFailed> {
    match read_login(dir) {
        // No valid login in `auth.json`: a recovery file may hold one (D6), so it takes the locked path.
        Err(_) if dir.join(RECOVERY_FILE).exists() => match renew_waiting(dir, endpoint, now, post, false, LOCK_WAIT) {
            Err(e) if e.code() == "no_login" => Ok(None),
            r => r.map(Some),
        },
        Err(_) => Ok(None),
        // A recovery file takes the locked path (D6), also when the token is not due.
        // Only a due login needs the endpoint.
        Ok(_) if dir.join(RECOVERY_FILE).exists() => renew_waiting(dir, endpoint, now, post, false, LOCK_WAIT).map(Some),
        Ok(l) if !l.due(now) => Ok(Some(l)),
        Ok(_) => renew_waiting(dir, endpoint, now, post, false, LOCK_WAIT).map(Some),
    }
}

/// `current` with no token endpoint (the refresh URL is not allowed), and a POST that must not be reached (a test seam).
#[cfg(feature = "test-hooks")]
pub fn current_without_endpoint(dir: &Path, now: SystemTime) -> Result<Option<Login>, RefreshFailed> {
    current(dir, None, now, &|_, _| panic!("a POST without an endpoint"))
}

/// The POST of a refresh body with `http`: JSON, bounded by `POST_READ_TIMEOUT`, answer read up to `ANSWER_MAX` bytes.
pub(crate) async fn post(http: &reqwest::Client, url: &Url, body: Vec<u8>) -> Result<(u16, Vec<u8>), ()> {
    tokio::time::timeout(POST_CONNECT_TIMEOUT + POST_READ_TIMEOUT, async {
        let mut r = http.post(url.clone()).header("content-type", "application/json").body(body).send().await.map_err(|_| ())?;
        let status = r.status().as_u16();
        let mut out = Vec::new();
        while let Some(chunk) = r.chunk().await.map_err(|_| ())? {
            if out.len() + chunk.len() > ANSWER_MAX {
                return Ok((status, Vec::new()));
            }
            out.extend_from_slice(&chunk);
        }
        Ok((status, out))
    })
    .await
    .map_err(|_| ())?
}

/// The steps of `refresh` after its endpoint check, with the wait for each lock set to `wait`; the token endpoint is
/// reached through `post`. With no `endpoint`, a login that is not due is returned and a due login is refused.
fn renew_waiting(dir: &Path, endpoint: Option<&Url>, now: SystemTime, post: Post, crash: bool, wait: Duration) -> Result<Login, RefreshFailed> {
    let fail = |code: &str, status| RefreshFailed::new(code, status);
    // No login in the account: no lock file is made there.
    if !dir.join("auth.json").is_file() {
        return Err(fail("no_login", None));
    }
    // The CLI's lock first, then zygo's own, always in this order.
    // Both locks lie in the folder of the file that `auth.json` names when it is a link, so that every writer of one
    // target takes the same locks.
    let lock_dir = lock_dir(dir);
    let _vendor = lock_bounded(&lock_dir.join(VENDOR_LOCK_FILE), wait).map_err(|_| fail("lock_failed", None))?;
    let _held = lock_bounded(&lock_dir.join(LOCK_FILE), wait).map_err(|_| fail("lock_failed", None))?;
    // Under both locks: a recovery file is promoted or removed, then the file is read again, as another process may
    // have renewed it.
    // A valid recovery file that cannot be written back stays, and its login is used in memory, not `auth.json`.
    let kept = settle_recovery(dir).map_err(|_| fail("recovery_unreadable", None))?;
    let mut v = kept.or_else(|| read_auth(dir)).ok_or_else(|| fail("no_login", None))?;
    let login = login_of(&v).ok_or_else(|| fail("no_login", None))?;
    if !login.due(now) {
        return Ok(login);
    }
    let endpoint = endpoint.ok_or_else(|| fail("endpoint_refused", None))?;
    let rt = v["tokens"].get("refresh_token").and_then(Value::as_str).filter(|t| !t.is_empty()).ok_or_else(|| fail("no_login", None))?.to_string();
    let body = serde_json::json!({
        "client_id": CLIENT_ID,
        "grant_type": "refresh_token",
        "refresh_reason": REFRESH_REASON,
        "refresh_token": rt,
    });
    let (status, answer) = post(endpoint, body.to_string().into_bytes()).map_err(|_| fail("no_answer", None))?;
    let secrets = [rt.as_str(), login.token.expose()];
    if !(200..300).contains(&status) {
        // A code that holds a token, or a part of one of 16 characters or more, is not kept.
        let code = vendor_code(&answer).filter(|c| secrets.iter().all(|s| !c.contains(s) && (c.len() < 16 || !s.contains(c.as_str()))));
        return Err(fail(code.as_deref().unwrap_or("unknown"), Some(status)));
    }
    let a: Value = serde_json::from_slice(&answer).map_err(|_| fail("bad_answer", Some(status)))?;
    let text = |k: &str| a.get(k).and_then(Value::as_str).filter(|t| header_safe(t));
    let access = text("access_token").filter(|t| jwt_exp(t).is_some()).ok_or_else(|| fail("bad_answer", Some(status)))?;
    let tokens = v.get_mut("tokens").and_then(Value::as_object_mut).ok_or_else(|| fail("no_login", None))?;
    tokens.insert("access_token".into(), Value::String(access.to_string()));
    for k in ["id_token", "refresh_token"] {
        if let Some(t) = text(k) {
            tokens.insert(k.into(), Value::String(t.to_string()));
        }
    }
    let at = time::OffsetDateTime::from(SystemTime::now()).to_offset(time::UtcOffset::UTC);
    let stamp = at.format(&time::format_description::well_known::Rfc3339).map_err(|_| fail("write_failed", None))?;
    if let Some(o) = v.as_object_mut() {
        o.insert("last_refresh".into(), Value::String(stamp));
    }
    let renewed = login_of(&v).ok_or_else(|| fail("bad_answer", Some(status)))?;
    if write_back(dir, &v, crash).is_err() {
        // The old refresh token is spent: the new login must not be lost. It goes to the recovery file, and the
        // current request uses it.
        if write_recovery(dir, &v).is_err() {
            return Err(fail("write_failed", None));
        }
        let code = format!("write_failed_kept_in_{RECOVERY_FILE}");
        return Err(RefreshFailed { code, status: None, renewed: Some(renewed) });
    }
    let _ = std::fs::remove_file(dir.join(RECOVERY_FILE));
    Ok(renewed)
}

/// The folder of the two locks of an account: the folder of the target of `auth.json` when it is a symbolic link that
/// resolves, else the account folder `dir`.
fn lock_dir(dir: &Path) -> PathBuf {
    let link = dir.join("auth.json");
    let is_link = std::fs::symlink_metadata(&link).is_ok_and(|m| m.file_type().is_symlink());
    match is_link.then(|| std::fs::canonicalize(&link).ok()).flatten() {
        Some(target) => target.parent().map_or_else(|| dir.to_path_buf(), Path::to_path_buf),
        None => dir.to_path_buf(),
    }
}

/// An exclusive lock on `path` (created with mode 0600 when missing), polled until `wait` has passed.
fn lock_bounded(path: &Path, wait: Duration) -> Result<zygo_core::file_lock::FileLock, ()> {
    use zygo_core::file_lock::{FileLock, Mode, TryLockError};
    let mut o = OpenOptions::new();
    o.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut file = o.open(path).map_err(|_| ())?;
    let end = std::time::Instant::now() + wait;
    loop {
        match FileLock::try_lock(file, Mode::Exclusive) {
            Ok(l) => return Ok(l),
            Err(n) => match n.error {
                TryLockError::WouldBlock if std::time::Instant::now() < end => {
                    file = n.file;
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => return Err(()),
            },
        }
    }
}

/// Under both locks (D6): `RECOVERY_FILE` that parses as a login whose access token expires later than that of
/// `auth.json` (or when `auth.json` holds no login) is written back and removed; any other recovery file is removed.
/// A recovery file that cannot be written back stays, and its login is returned: it holds the valid refresh token,
/// where `auth.json` holds a spent one. A recovery file that cannot be read (not an absent one) stays, and the call
/// is an error: it may hold the only valid refresh token.
fn settle_recovery(dir: &Path) -> Result<Option<Value>, std::io::Error> {
    let path = dir.join(RECOVERY_FILE);
    let bytes = match std::fs::read(&path) {
        Ok(b) => Some(b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let rec = bytes.and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let newer = rec.as_ref().and_then(login_of).is_some_and(|r| read_auth(dir).as_ref().and_then(login_of).is_none_or(|a| r.expires() > a.expires()));
    match rec {
        Some(v) if newer => {
            if write_back(dir, &v, false).is_ok() {
                let _ = std::fs::remove_file(&path);
                Ok(None)
            } else {
                Ok(Some(v))
            }
        }
        _ => {
            let _ = std::fs::remove_file(&path);
            Ok(None)
        }
    }
}

/// Writes `v` to `<dir>/RECOVERY_FILE` with mode 0600, synced; an older recovery file is replaced.
fn write_recovery(dir: &Path, v: &Value) -> std::io::Result<()> {
    let path = dir.join(RECOVERY_FILE);
    let bytes = serde_json::to_vec_pretty(v).map_err(std::io::Error::other)?;
    let mut o = OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(&path)?;
    #[cfg(unix)]
    f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    f.write_all(&bytes)?;
    f.sync_all()?;
    #[cfg(unix)]
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// The error code of a token endpoint answer: `error` (a string, or an object's `code`), else `code`; only
/// `[A-Za-z0-9._-]`, cut to 64 characters; none when absent or empty.
fn vendor_code(answer: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(answer).ok()?;
    let raw = match v.get("error") {
        Some(Value::String(s)) => s.as_str(),
        Some(o @ Value::Object(_)) => o.get("code").or_else(|| o.get("type")).and_then(Value::as_str)?,
        _ => v.get("code").and_then(Value::as_str)?,
    };
    let c: String = raw.chars().take(64).filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).collect();
    (!c.is_empty()).then_some(c)
}

/// Writes `v` to `<dir>/auth.json` atomically: a temporary file beside it with the mode of the old file, synced, then
/// renamed over it. When `auth.json` is a symbolic link, the write goes to the file that the link names (the temporary
/// file beside that file) and the link stays. `crash`: stop after the temporary file, before the rename.
fn write_back(dir: &Path, v: &Value, crash: bool) -> std::io::Result<()> {
    let link = dir.join("auth.json");
    // A dangling link fails here, before any write: nothing is changed.
    let path = if std::fs::symlink_metadata(&link)?.file_type().is_symlink() { std::fs::canonicalize(&link)? } else { link };
    let dir = path.parent().unwrap_or(dir);
    let tmp = dir.join(TEMP_FILE);
    let perms = std::fs::metadata(&path)?.permissions();
    let bytes = serde_json::to_vec_pretty(v).map_err(std::io::Error::other)?;
    let _ = std::fs::remove_file(&tmp);
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let r = (|| {
        let mut f = o.open(&tmp)?;
        f.set_permissions(perms)?;
        f.write_all(&bytes)?;
        f.sync_all()
    })();
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if crash {
        return Err(std::io::Error::other("crash point before the rename"));
    }
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    #[cfg(unix)]
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// The token endpoint of a request: `REFRESH_URL`; with the test seam, when `test_hosts` is set, its `http` form when
/// `test_hosts` names its host and none otherwise (a test never reaches the real endpoint).
pub(crate) fn refresh_url(#[allow(unused_variables)] test_hosts: &[String]) -> Option<Url> {
    #[cfg(feature = "test-hooks")]
    if !test_hosts.is_empty() {
        let u = Url::parse(REFRESH_URL).ok()?;
        let h = u.host_str()?;
        return test_hosts
            .iter()
            .any(|t| t.eq_ignore_ascii_case(h))
            .then(|| Url::parse(&REFRESH_URL.replacen("https://", "http://", 1)).ok())
            .flatten();
    }
    Url::parse(REFRESH_URL).ok()
}

pub(super) struct Codex;

impl ProviderKind for Codex {
    /// The login of the provider's account, read now; no login (or an account name that is not one plain path
    /// part, or no home for the default account) is `Missing::NoLogin`.
    fn credential(&self, p: &Provider, ctx: &RequestCtx) -> Result<Credential, Missing> {
        let dir = dir_of(p, &ctx.keys.logins()).ok_or(Missing::NoLogin)?;
        Ok(read_login(&dir)?.credential())
    }

    /// Toward the `openai` backend: `authorization: Bearer <token>` and `chatgpt-account-id`, both marked sensitive,
    /// and the plain PA1 headers. Nothing toward another dialect.
    fn headers(&self, c: &Credential, d: Dialect) -> HeaderMap {
        let mut out = HeaderMap::new();
        let Some(k) = c.secret().filter(|_| d == Dialect::Openai) else { return out };
        let mut sensitive = |name: &'static str, v: &str| {
            if let Ok(mut v) = HeaderValue::from_str(v) {
                v.set_sensitive(true);
                out.insert(name, v);
            }
        };
        sensitive("authorization", &format!("Bearer {}", k.expose()));
        if let Some(a) = c.account() {
            sensitive("chatgpt-account-id", a.expose());
        }
        for (name, v) in PLAIN {
            out.insert(*name, HeaderValue::from_static(v));
        }
        out
    }
}

/// 16 bytes in the uuid text form, with the version 4 and RFC 9562 variant bits.
fn uuid(mut b: [u8; 16]) -> String {
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex::encode(b);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// The per-request PA1 headers of the `uuid` shape: `x-client-request-id` new for each request; `session-id` and
/// `thread-id` the same for each request of the zygo session `session` (a hash of its id, which they do not reveal).
pub(crate) fn add_request_headers(out: &mut HeaderMap, session: &str) {
    let fixed: [u8; 16] = Sha256::digest(format!("zygo-codex-session:{session}").as_bytes())[..16].try_into().unwrap_or_default();
    for (name, id) in [("x-client-request-id", uuid(rand::random())), ("session-id", uuid(fixed)), ("thread-id", uuid(fixed))] {
        if let Ok(v) = HeaderValue::from_str(&id) {
            out.insert(name, v);
        }
    }
}

/// The request body with each forced field of PA1: `store: false` and `stream: true` (the backend refuses other
/// values, 400), `instructions` (the translated system text; an empty text when the body holds no text),
/// `parallel_tool_calls: false` and `reasoning.context: "all_turns"`.
pub(crate) fn force_fields(body: &Bytes) -> Result<Bytes, ZygoError> {
    let mut v: Value = serde_json::from_slice(body).map_err(|_| ZygoError::bad_request("the body must be a JSON object"))?;
    let o = v.as_object_mut().ok_or_else(|| ZygoError::bad_request("the body must be a JSON object"))?;
    o.insert("store".into(), Value::Bool(false));
    o.insert("stream".into(), Value::Bool(true));
    if !o.get("instructions").is_some_and(Value::is_string) {
        o.insert("instructions".into(), Value::String(String::new()));
    }
    // With `x-openai-internal-codex-responses-lite` the backend answers 400 unless `parallel_tool_calls` is false and
    // `reasoning.context` is `all_turns`, the values Codex sends (PA1 `sent_by_codex`; the live run of AP-17).
    o.insert("parallel_tool_calls".into(), Value::Bool(false));
    if !o.get("reasoning").is_some_and(Value::is_object) {
        o.insert("reasoning".into(), Value::Object(Default::default()));
    }
    if let Some(r) = o.get_mut("reasoning").and_then(Value::as_object_mut) {
        r.insert("context".into(), Value::String("all_turns".into()));
    }
    serde_json::to_vec(&v).map(Bytes::from).map_err(|_| ZygoError::bad_request("the body could not be written"))
}

/// How a stream ended, by one SSE block.
enum Ended {
    /// The `response` of a `response.completed` (or `response.incomplete`) event.
    Response(Value),
    /// A `response.failed` event, with the upstream `response.error.message` when it has one.
    Failed(Option<String>),
}

/// The end of the stream in one SSE block, if it is a terminal event.
fn terminal(block: &[u8]) -> Option<Ended> {
    let text = String::from_utf8_lossy(block);
    let data: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix("data:")).map(|d| d.strip_prefix(' ').unwrap_or(d)).collect();
    let v: Value = serde_json::from_str(&data.join("\n")).ok()?;
    match v.get("type").and_then(Value::as_str) {
        Some("response.completed" | "response.incomplete") => v.get("response").filter(|r| r.is_object()).cloned().map(Ended::Response),
        Some("response.failed" | "error") => {
            let message = v.pointer("/response/error/message").or_else(|| v.pointer("/error/message"));
            Some(Ended::Failed(message.and_then(Value::as_str).map(str::to_owned)))
        }
        _ => None,
    }
}

/// What `Collector::push` has seen so far.
#[derive(Debug, PartialEq)]
pub enum Collect {
    /// No terminal event yet: more of the stream is needed.
    More,
    /// The one Response object, as JSON of at most `COPY_MAX` bytes; the rest of the stream is not needed.
    Done(Vec<u8>),
    /// The stream ended in `response.failed`; the upstream message, when it has one.
    Failed(Option<String>),
    /// A block, or the Response object, is over `COPY_MAX` bytes.
    TooLarge,
}

/// The one Response object of a streamed answer (PA1 `event_names`), found as the bytes arrive: only the SSE block
/// in progress is held, so memory is bounded by `COPY_MAX`, not by the length of the stream.
#[derive(Default)]
pub struct Collector {
    block: Vec<u8>,
}

impl Collector {
    pub fn new() -> Self {
        Self::default()
    }

    fn block_done(&mut self) -> Collect {
        let found = terminal(&self.block);
        self.block.clear();
        match found {
            None => Collect::More,
            Some(Ended::Failed(m)) => Collect::Failed(m),
            Some(Ended::Response(r)) => match serde_json::to_vec(&r) {
                Ok(out) if out.len() <= COPY_MAX => Collect::Done(out),
                _ => Collect::TooLarge,
            },
        }
    }

    /// The next bytes of the stream. A `\r\n` counts as `\n`, also when a chunk ends between the two.
    pub fn push(&mut self, chunk: &[u8]) -> Collect {
        for &b in chunk {
            if b == b'\n' && self.block.last() == Some(&b'\r') {
                self.block.pop();
            }
            self.block.push(b);
            if self.block.ends_with(b"\n\n") {
                match self.block_done() {
                    Collect::More => {}
                    done => return done,
                }
            } else if self.block.len() > COPY_MAX {
                return Collect::TooLarge;
            }
        }
        Collect::More
    }

    /// The stream ended: the last block needs no blank line after it. `More` when no terminal event came.
    pub fn end(mut self) -> Collect {
        self.block_done()
    }

    /// The Response object at the end of the stream. None when no completed answer came.
    pub fn finish(self) -> Option<Vec<u8>> {
        match self.end() {
            Collect::Done(out) => Some(out),
            _ => None,
        }
    }
}

/// `url` has the host (ASCII case-insensitive) and the effective port of `base`.
fn same_host_port(url: &Url, base: &str) -> bool {
    Url::parse(base).is_ok_and(|b| {
        url.host_str().zip(b.host_str()).is_some_and(|(h, bh)| h.eq_ignore_ascii_case(bh)) && url.port_or_known_default() == b.port_or_known_default()
    })
}

/// The URL is on the backend's host and port; with the test seam, also `test_base_url()` when `test_hosts` names
/// the host. The login goes nowhere else.
pub(crate) fn on_host(url: &Url, #[allow(unused_variables)] test_hosts: &[String]) -> bool {
    #[cfg(feature = "test-hooks")]
    if is_test_host(test_hosts) && same_host_port(url, &test_base_url()) {
        return true;
    }
    same_host_port(url, BASE_URL)
}

/// The backend's host.
#[cfg(feature = "test-hooks")]
fn host() -> String {
    Url::parse(BASE_URL).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default()
}

/// `test_hosts` names the backend's host.
#[cfg(feature = "test-hooks")]
pub(crate) fn is_test_host(test_hosts: &[String]) -> bool {
    let h = host();
    test_hosts.iter().any(|t| t.eq_ignore_ascii_case(&h))
}

/// `BASE_URL` with `http`: the test seam's base URL of a `codex` provider (port 80, which `upstream_test` resolves to
/// the fake backend's address).
#[cfg(feature = "test-hooks")]
pub(crate) fn test_base_url() -> String {
    BASE_URL.replacen("https://", "http://", 1)
}
