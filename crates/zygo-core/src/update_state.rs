//! The one owner of the update state (client model design K§6.5.3, K-D36): `<cache_dir>/update.json` (zygo's own
//! release: `checked_at`, `latest`, `skip`), `<cache_dir>/update-clients.json` (one entry per client id:
//! `checked_at`, `latest`) and `<cache_dir>/update.lock`.
//!
//! A read is bounded to 4 KiB; a missing, large or unparsable file, or a field of the wrong type, is an empty value.
//! A write takes `update.lock` (500 ms; a writer that does not get it in time writes nothing), reads the file again
//! under the lock, changes only the module keys, keeps each key it does not know, writes a temporary file and renames
//! it, then lets the lock go. A caller never holds the lock during a GET or a prompt: it reads, does the GET, then
//! writes. The module holds each version as text and has no version compare (`zygo-core` gets no new dependency);
//! the caller gives the compare to [`Zygo::pending`].
use std::fs::OpenOptions;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use crate::file_lock::{FileLock, Mode};

const ZYGO_FILE: &str = "update.json";
const CLIENTS_FILE: &str = "update-clients.json";
const LOCK_FILE: &str = "update.lock";

/// The read bound of each file, in bytes.
const MAX_READ: u64 = 4096;
/// The wait for the lock of a write by [`write_zygo`] and [`write_client`].
pub const LOCK_WAIT: Duration = Duration::from_millis(500);
/// The longest wait of any write: a longer wait is cut to it, so the deadline is a time that `Instant` can hold.
const MAX_WAIT: Duration = Duration::from_secs(60 * 60);
/// The time between two tries of the lock.
const LOCK_POLL: Duration = Duration::from_millis(5);

/// The state of zygo's own release (`update.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Zygo {
    /// Unix seconds of the last check, failed or not.
    pub checked_at: Option<u64>,
    /// The version that a check found.
    pub latest: Option<String>,
    /// The version the user skipped.
    pub skip: Option<String>,
}

impl Zygo {
    /// `latest` when `newer(latest, running)` is `true` and `latest` is not `skip`.
    pub fn pending(&self, running: &str, newer: &dyn Fn(&str, &str) -> bool) -> Option<&str> {
        let latest = self.latest.as_deref()?;
        (newer(latest, running) && self.skip.as_deref() != Some(latest)).then_some(latest)
    }

    fn from_map(m: &Map<String, Value>) -> Zygo {
        Zygo { checked_at: m.get("checked_at").and_then(Value::as_u64), latest: text(m, "latest"), skip: text(m, "skip") }
    }

    fn put(&self, m: &mut Map<String, Value>) {
        m.insert("checked_at".into(), self.checked_at.into());
        m.insert("latest".into(), self.latest.clone().into());
        m.insert("skip".into(), self.skip.clone().into());
    }
}

/// The result of the last check of one client (an entry of `update-clients.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientResult {
    /// Unix seconds of the last check, failed or not.
    pub checked_at: Option<u64>,
    /// The version that a check found.
    pub latest: Option<String>,
}

impl ClientResult {
    /// `latest` when `newer(latest, running)` is `true` (K§6.5.4 "Notice"; the client has no `skip`).
    pub fn pending(&self, running: &str, newer: &dyn Fn(&str, &str) -> bool) -> Option<&str> {
        self.latest.as_deref().filter(|l| newer(l, running))
    }

    fn from_map(m: &Map<String, Value>) -> ClientResult {
        ClientResult { checked_at: m.get("checked_at").and_then(Value::as_u64), latest: text(m, "latest") }
    }

    fn put(&self, m: &mut Map<String, Value>) {
        m.insert("checked_at".into(), self.checked_at.into());
        m.insert("latest".into(), self.latest.clone().into());
    }
}

fn text(m: &Map<String, Value>, k: &str) -> Option<String> {
    m.get(k).and_then(Value::as_str).map(str::to_string)
}

/// The JSON object in `path`; `None` when the file is missing, not a regular file (a FIFO does not block the open),
/// larger than [`MAX_READ`], not JSON or not an object.
fn read_bounded(path: &Path) -> Option<Map<String, Value>> {
    let mut o = std::fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut o, libc::O_NONBLOCK);
    let f = o.open(path).ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    f.take(MAX_READ + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_READ {
        return None;
    }
    match serde_json::from_slice(&bytes).ok()? {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

/// The state in `update.json` of `cache_dir`.
pub fn read_zygo(cache_dir: &Path) -> Zygo {
    read_bounded(&cache_dir.join(ZYGO_FILE)).map(|m| Zygo::from_map(&m)).unwrap_or_default()
}

/// The result of `client_id` in `update-clients.json` of `cache_dir`.
pub fn read_client(cache_dir: &Path, client_id: &str) -> ClientResult {
    let Some(m) = read_bounded(&cache_dir.join(CLIENTS_FILE)) else { return ClientResult::default() };
    match m.get(client_id) {
        Some(Value::Object(e)) => ClientResult::from_map(e),
        _ => ClientResult::default(),
    }
}

/// Applies `change` to the state of `update.json` under the lock. `false`: nothing was written (the lock was not
/// taken in 500 ms, or the folder or the file could not be written).
pub fn write_zygo(cache_dir: &Path, change: &dyn Fn(&mut Zygo)) -> bool {
    write_zygo_within(cache_dir, LOCK_WAIT, change)
}

/// [`write_zygo`] with a lock wait of `wait` (`Duration::ZERO`: one try). For tests.
#[doc(hidden)]
pub fn write_zygo_within(cache_dir: &Path, wait: Duration, change: &dyn Fn(&mut Zygo)) -> bool {
    locked_write(cache_dir, ZYGO_FILE, wait, &mut |m| {
        let mut z = Zygo::from_map(m);
        change(&mut z);
        z.put(m);
    })
}

/// Applies `change` to the result of `client_id` in `update-clients.json` under the lock; each other entry stays.
/// `false`: nothing was written, as for [`write_zygo`].
pub fn write_client(cache_dir: &Path, client_id: &str, change: &dyn Fn(&mut ClientResult)) -> bool {
    write_client_within(cache_dir, client_id, LOCK_WAIT, change)
}

/// [`write_client`] with a lock wait of `wait` (`Duration::ZERO`: one try). For tests.
#[doc(hidden)]
pub fn write_client_within(cache_dir: &Path, client_id: &str, wait: Duration, change: &dyn Fn(&mut ClientResult)) -> bool {
    locked_write(cache_dir, CLIENTS_FILE, wait, &mut |m| {
        // An entry that is not an object is replaced.
        let mut entry = match m.remove(client_id) {
            Some(Value::Object(e)) => e,
            _ => Map::new(),
        };
        let mut r = ClientResult::from_map(&entry);
        change(&mut r);
        r.put(&mut entry);
        m.insert(client_id.to_string(), Value::Object(entry));
    })
}

/// Takes the lock within `wait`, reads `name` again (a bad file is an empty object), applies `edit`, writes the file
/// atomically and lets the lock go.
fn locked_write(cache_dir: &Path, name: &str, wait: Duration, edit: &mut dyn FnMut(&mut Map<String, Value>)) -> bool {
    let Some(_lock) = lock_within(cache_dir, wait) else { return false };
    let path = cache_dir.join(name);
    let mut m = read_bounded(&path).unwrap_or_default();
    edit(&mut m);
    let Ok(bytes) = serde_json::to_vec(&Value::Object(m)) else { return false };
    crate::session_dir::write_atomic(&path, &bytes).is_ok()
}

/// The lock of `cache_dir` (the folder made with mode 0700, the lock file with 0600). The first try is at once; more
/// tries follow each [`LOCK_POLL`] until `wait` (cut to [`MAX_WAIT`]) ends. `Duration::ZERO` gives one try. `None`:
/// the lock was not taken, or the folder or the lock file could not be made.
fn lock_within(cache_dir: &Path, wait: Duration) -> Option<FileLock> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(cache_dir).ok()?;
    let mut o = OpenOptions::new();
    o.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut file = o.open(cache_dir.join(LOCK_FILE)).ok()?;
    // Saturates: a deadline that `Instant` cannot hold gives one try, never a wait without end.
    let start = Instant::now();
    let deadline = start.checked_add(wait.min(MAX_WAIT)).unwrap_or(start);
    loop {
        match FileLock::try_lock(file, Mode::Exclusive) {
            Ok(l) => return Some(l),
            Err(n) => file = n.file,
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(LOCK_POLL);
    }
}
