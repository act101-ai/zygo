//! The core pieces that mail sync used from other crates, moved into the plugin with it (plugin host design PH§6.1
//! row `zygo-mail`, PH-22): the id and host forms (`zygo_core::ids`, `zygo_config`), the `[mail]` config and the sync
//! settings (`zygo_config::schema`), the workspace store as mail sync reads it (`zygo_workspace::state::Store`), and
//! the delivery under `mail/lock` (`zygo_workspace::mail`).
//!
//! WASI has no file mode and no `O_NOFOLLOW` (as `crate::store`): a folder or file made here gets the host's default
//! mode, the privacy rests on the `0700` workspace state folder, and a link is refused by a check of its metadata
//! before the open.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::sys::{self, Held};
pub use crate::store::{valid_member_name, valid_pane_key, valid_ws_id, Message, Workspace, BODY_MAX, FILE_MAX, SUBJECT_MAX};

/// The longest wait for `mail/lock`, by a delivery or by a removal (M§5 P1).
pub const MAIL_LOCK_WAIT: Duration = Duration::from_secs(2);

/// Names no member may take (M§6; `zygo_core::ids::RESERVED_MEMBER_NAMES`).
pub const RESERVED_MEMBER_NAMES: [&str; 3] = ["all", "cli", "zygo"];

/// A name no member may take (M§6): one of [`RESERVED_MEMBER_NAMES`], or of pane-key form `^k[a-z2-7]{8}$`.
pub fn reserved_member_name(s: &str) -> bool {
    valid_pane_key(s) || RESERVED_MEMBER_NAMES.contains(&s)
}

/// The mail host form (mail sync design S§5, S§11): `^[a-z0-9][a-z0-9-]{0,31}$`.
pub fn valid_mail_host(s: &str) -> bool {
    let b = s.as_bytes();
    let lower_digit = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    matches!(b.first(), Some(c) if lower_digit(c)) && b.len() <= 32 && b[1..].iter().all(|c| lower_digit(c) || *c == b'-')
}

/// The mail sync branch form (mail sync design S§11): `^zygo/[a-z0-9][a-z0-9-]{0,31}$`.
pub fn valid_sync_branch(s: &str) -> bool {
    s.strip_prefix("zygo/").is_some_and(valid_mail_host)
}

/// A duration written as `<n>s`, `<n>m`, `<n>h` or `<n>d` (`zygo_config::parse_duration`).
pub fn parse_duration(s: &str) -> Option<Duration> {
    let (unit, digits) = s.as_bytes().split_last()?;
    let scale: u64 = match unit {
        b's' => 1,
        b'm' => 60,
        b'h' => 3600,
        b'd' => 86400,
        _ => return None,
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n: u64 = std::str::from_utf8(digits).ok()?.parse().ok()?;
    n.checked_mul(scale).map(Duration::from_secs)
}

/// `[mail] sync_gap` (mail sync design S§11, S§8.4): [`parse_duration`] without the `d` unit.
pub fn parse_sync_gap(s: &str) -> Option<Duration> {
    if s.ends_with('d') {
        return None;
    }
    parse_duration(s)
}

static URL_USERINFO: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r#"([A-Za-z][A-Za-z0-9+.-]*://)[^\s'"`]*@"#).expect("static pattern"));

/// Free text (git stderr) with the userinfo of every `<scheme>://` token removed (`zygo_config::display::scrub_userinfo`).
pub fn scrub_userinfo(text: &str) -> String {
    URL_USERINFO.replace_all(text, "$1").into_owned()
}

/// `[mail.workspace.<name>]` (mail sync design S§11).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MailSyncWorkspace {
    pub sync: Option<String>,
    pub remote: Option<String>,
    pub host: Option<String>,
}

/// `[mail]` (M§11, S§11) as the host gives it (`core-config.section("mail")`, the user scope).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MailConfig {
    pub keep: String,
    pub max_unread: u32,
    pub wake_gap: String,
    pub host: Option<String>,
    pub sync_gap: String,
    pub workspace: BTreeMap<String, MailSyncWorkspace>,
}

impl Default for MailConfig {
    fn default() -> Self {
        MailConfig { keep: "30d".into(), max_unread: 500, wake_gap: "30s".into(), host: None, sync_gap: "60s".into(), workspace: BTreeMap::new() }
    }
}

/// The config mail sync reads: `[mail]` (the redaction config of the secret pass is the host's, `secrets.check`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    pub mail: MailConfig,
}

/// The config of the user scope (`core-config.section("mail", user)`): `Err` when the config does not load; a missing
/// section is the default.
pub fn load_config() -> Result<Config, String> {
    let text = sys::get().mail_section()?;
    let mail = match text {
        Some(t) => toml::from_str::<MailConfig>(&t).map_err(|e| e.to_string())?,
        None => MailConfig::default(),
    };
    Ok(Config { mail })
}

/// The mail sync settings of one workspace (S§11, S§7.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncSettings {
    pub branch: String,
    pub remote: String,
    pub host: String,
    pub sync_gap: Duration,
}

/// Why there is no mail sync for a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncOff {
    NotOn,
    NoHost,
    BadHost,
    BadBranch,
    BadGap,
    Unconfirmed,
}

/// The sync gate of one workspace: checks in order not on, branch form, host present, host form, `sync_gap` form.
pub fn sync_for(cfg: &Config, ws_name: &str) -> Result<SyncSettings, SyncOff> {
    let ws = cfg.mail.workspace.get(ws_name).ok_or(SyncOff::NotOn)?;
    let branch = ws.sync.as_ref().ok_or(SyncOff::NotOn)?;
    if !valid_sync_branch(branch) {
        return Err(SyncOff::BadBranch);
    }
    let host = ws.host.as_ref().or(cfg.mail.host.as_ref()).ok_or(SyncOff::NoHost)?;
    if !valid_mail_host(host) {
        return Err(SyncOff::BadHost);
    }
    let sync_gap = parse_sync_gap(&cfg.mail.sync_gap).ok_or(SyncOff::BadGap)?;
    Ok(SyncSettings { branch: branch.clone(), remote: ws.remote.clone().unwrap_or_else(|| "origin".into()), host: host.clone(), sync_gap })
}

/// [`sync_for`] of the workspace's name (E AU13, S-G6): `Unconfirmed` when a launch made the state.
pub fn sync_for_workspace(cfg: &Config, ws: &Workspace) -> Result<SyncSettings, SyncOff> {
    match sync_for(cfg, &ws.name) {
        Err(SyncOff::NotOn) => Err(SyncOff::NotOn),
        _ if ws.auto_enlisted => Err(SyncOff::Unconfirmed),
        r => r,
    }
}

/// The two roots of the workspace state (W§7.1): the state folder of every workspace (root `workspace`) and the cache
/// folder of every workspace (root `workspace-cache`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub workspaces: PathBuf,
    pub cache: PathBuf,
}

impl Paths {
    /// The durable state of every workspace.
    pub fn workspaces_dir(&self) -> PathBuf {
        self.workspaces.clone()
    }

    /// The cache files of every workspace.
    pub fn workspace_cache_dir(&self) -> PathBuf {
        self.cache.clone()
    }
}

/// `errors.log` of the state folder (W§7.1).
const ERRORS_FILE: &str = "errors.log";
/// The largest `errors.log` (`zygo_workspace::state::ERRORS_LOG_MAX`).
const ERRORS_LOG_MAX: u64 = 64 * 1024;
/// The longest line of `errors.log`.
const ERROR_LINE_MAX: usize = 1024;

/// The state of one workspace as mail sync reads it (`zygo_workspace::state::Store`).
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
    id: String,
    dir: PathBuf,
}

impl Store {
    pub fn open(paths: &Paths, id: &str) -> Store {
        Store { root: paths.workspaces_dir(), id: id.to_string(), dir: paths.workspaces_dir().join(id) }
    }

    /// `<workspaces_dir>/<id>`.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// `workspace.json`: `Ok(None)` when it is missing; the error text otherwise. The checks of AU84 (a bad name
    /// is `invalid name`) are those of [`crate::store::Paths::read_workspace`]: no raw name reaches a line of mail sync.
    pub fn read(&self) -> Result<Option<Workspace>, String> {
        crate::store::Paths { root: &self.root, id: &self.id }.read_workspace()
    }

    /// `false` only while another holder has `op.lock` (AU83).
    pub fn op_lock_free(&self) -> bool {
        let path = self.dir.join("op.lock");
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            return true;
        }
        !matches!(sys::get().lock(&path, true, 0), Ok(None))
    }

    /// One line `<unix secs> <line>` in `errors.log`, the line cut to 1024 bytes; when the log is full its newest whole
    /// lines within half of the limit stay. The state folder is made when missing. Every error is ignored.
    pub fn log_error(&self, line: &str) {
        if !valid_ws_id(&self.id) || fs::create_dir_all(&self.dir).is_err() || !fs::symlink_metadata(&self.dir).is_ok_and(|m| m.is_dir()) {
            return;
        }
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let text = line.replace(['\n', '\r'], " ");
        let mut end = text.len().min(ERROR_LINE_MAX);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let entry = format!("{secs} {}\n", &text[..end]);
        let path = self.dir.join(ERRORS_FILE);
        let len = match fs::symlink_metadata(&path) {
            Ok(m) if m.is_file() => m.len(),
            Err(e) if e.kind() == ErrorKind::NotFound => 0,
            _ => return,
        };
        if len + entry.len() as u64 <= ERRORS_LOG_MAX {
            if let Ok(mut f) = OpenOptions::new().append(true).create(true).open(&path) {
                let _ = f.write_all(entry.as_bytes());
            }
            return;
        }
        let Ok(mut f) = File::open(&path) else { return };
        let mut all = Vec::new();
        if (&mut f).take(ERRORS_LOG_MAX).read_to_end(&mut all).is_err() {
            return;
        }
        all.extend_from_slice(entry.as_bytes());
        let keep = (ERRORS_LOG_MAX / 2) as usize;
        let from = (0..all.len()).find(|&o| all.len() - o <= keep && (o == 0 || all[o - 1] == b'\n')).unwrap_or(all.len());
        let _ = write_atomic(&path, &all[from..]);
    }
}

/// The count of the temp names of [`write_atomic`] in this instance.
static TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Writes `bytes` to a new temp file in `path`'s folder, syncs it and renames it over `path`
/// (`zygo_core::session_dir::write_atomic`). The temp file is removed on a failure.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let seq = TEMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let tmp = dir.join(format!(".tmp{nanos:x}{seq:x}"));
    let written = (|| {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// A mail error; `Display` is the whole user line (`zygo_workspace::mail::MailError`).
#[derive(Debug)]
pub enum MailError {
    SubjectTooLong,
    BodyTooLarge,
    BadKey,
    BadId,
    Full { label: String, max: u32 },
    Duplicate { id: String },
    UnknownTarget { known: Vec<String> },
    Busy,
    NoWorkspace,
    NoRecord { key: String },
    BadState(std::io::Error),
    BadMail(std::io::Error),
    Io(std::io::Error),
}

impl fmt::Display for MailError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MailError::SubjectTooLong => write!(f, "zygo: subject is longer than {SUBJECT_MAX} bytes"),
            MailError::BodyTooLarge => write!(f, "zygo: body is larger than 1 MiB"),
            MailError::BadKey => write!(f, "zygo: invalid pane key"),
            MailError::BadId => write!(f, "zygo: invalid message id"),
            MailError::Full { label, max } => write!(f, "zygo: {label} has {max} unread messages"),
            MailError::Duplicate { id } => write!(f, "zygo: message {id} was already delivered"),
            MailError::UnknownTarget { known } if known.is_empty() => write!(f, "zygo: unknown target; known names: none"),
            MailError::UnknownTarget { known } => write!(f, "zygo: unknown target; known names: {}", known.join(", ")),
            MailError::Busy => write!(f, "zygo: mail is busy; try again"),
            MailError::NoWorkspace => write!(f, "zygo: the workspace has no state; nothing sent"),
            MailError::NoRecord { key } => write!(f, "zygo: pane {key} has no member record; nothing delivered"),
            MailError::BadState(e) | MailError::BadMail(e) | MailError::Io(e) => write!(f, "zygo: mail: {e}"),
        }
    }
}

impl std::error::Error for MailError {}

impl From<std::io::Error> for MailError {
    fn from(e: std::io::Error) -> MailError {
        MailError::Io(e)
    }
}

/// A new version 1 message with a ULID made from `now` and `sent_at` in whole UTC seconds (`Message::new` of the
/// core). It checks the subject and body limits.
pub fn new_message(from: &str, to: &str, subject: &str, body: &str, now: SystemTime) -> Result<Message, MailError> {
    if subject.len() > SUBJECT_MAX {
        return Err(MailError::SubjectTooLong);
    }
    if body.len() > BODY_MAX {
        return Err(MailError::BodyTooLarge);
    }
    let since = now.duration_since(UNIX_EPOCH).map_err(std::io::Error::other)?;
    Ok(Message {
        version: 1,
        id: crate::sync::ulid::Ulid::from_datetime(now).to_string(),
        from: from.to_string(),
        to: to.to_string(),
        sent_at: crate::text::rfc3339(since.as_secs()),
        subject: subject.to_string(),
        body: body.to_string(),
        extra: serde_json::Map::new(),
    })
}

/// One member a message can go to (`zygo_workspace::mail::names::Target`).
pub use crate::mail::Target;

/// Every member in key order, each with its valid name.
pub fn members(ws: &Workspace) -> Vec<Target> {
    crate::mail::members(ws)
}

/// The targets of `to` (M§8; `names::resolve`).
pub fn resolve(ws: &Workspace, to: &str, sender_key: Option<&str>) -> Result<Vec<Target>, MailError> {
    let all = members(ws);
    if to == "all" {
        return Ok(all.into_iter().filter(|t| Some(t.key.as_str()) != sender_key).collect());
    }
    let found: Vec<Target> = if valid_pane_key(to) && ws.members.contains_key(to) {
        all.iter().filter(|t| t.key == to).cloned().collect()
    } else {
        all.iter().filter(|t| t.name.as_deref() == Some(to)).cloned().collect()
    };
    if found.is_empty() {
        let known: std::collections::BTreeSet<String> = all.into_iter().filter_map(|t| t.name).collect();
        return Err(MailError::UnknownTarget { known: known.into_iter().collect() });
    }
    Ok(found)
}

/// `^[0-9A-HJKMNP-TV-Z]{26}$` on the whole string (S§8.5 without `.json`).
fn valid_id(s: &str) -> bool {
    s.len() == 26 && s.bytes().all(|c| c.is_ascii_digit() || (c.is_ascii_uppercase() && !b"ILOU".contains(&c)))
}

fn maildir(mail_dir: &Path, key: &str) -> Result<PathBuf, MailError> {
    if !valid_pane_key(key) {
        return Err(MailError::BadKey);
    }
    Ok(mail_dir.join(key))
}

fn file_name(id: &str) -> String {
    format!("{id}.json")
}

/// Makes `dir` (with its missing parents when `recursive`); a `dir` that is a link or not a folder is refused.
fn make_dir_with(dir: &Path, recursive: bool) -> std::io::Result<()> {
    let made = if recursive { fs::create_dir_all(dir) } else { fs::create_dir(dir) };
    match made {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() {
        return Err(std::io::Error::new(ErrorKind::InvalidInput, format!("{} is not a folder", dir.display())));
    }
    Ok(())
}

/// Makes `dir` and checks it (M-C4) with no parent made: a missing parent is `NotFound` and nothing is made, so a
/// sync that a forget ran under never makes the state folder again (S§8.3 step 2; `ensure_mail_dir`).
pub fn ensure_mail_dir(dir: &Path) -> std::io::Result<()> {
    make_dir_with(dir, false)
}

/// `dir` checked with `symlink_metadata`: `Ok(true)` for a real folder, `Ok(false)` when it is missing; a link or an
/// entry that is not a folder is `InvalidInput`.
pub fn real_dir(dir: &Path) -> std::io::Result<bool> {
    crate::store::real_dir(dir)
}

fn make_dirs(mail_dir: &Path, md: &Path) -> std::io::Result<()> {
    make_dir_with(mail_dir, true)?;
    make_dir_with(md, true)?;
    for s in ["tmp", "new", "cur"] {
        make_dir_with(&md.join(s), true)?;
    }
    Ok(())
}

/// The valid message ids of the regular files in `dir`, oldest first; a missing `dir` has none.
fn ids(dir: &Path) -> std::io::Result<Vec<String>> {
    let entries = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut v = Vec::new();
    for e in entries {
        let e = e?;
        if !e.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let name = e.file_name();
        if let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".json")).filter(|id| valid_id(id)) {
            v.push(id.to_string());
        }
    }
    v.sort();
    Ok(v)
}

/// The `fsync` of a folder; WASI may not open a folder as a file, so a failure is not an error.
fn sync_dir(dir: &Path) {
    if let Ok(f) = File::open(dir) {
        let _ = f.sync_all();
    }
}

/// The M§5 file write: create-new, the bytes unchanged, `fsync` of the file and its folder. It makes no folder.
pub fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    sync_dir(path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")));
    Ok(())
}

/// The number of message files in `new/` of `key`.
pub fn unread(mail_dir: &Path, key: &str) -> Result<usize, MailError> {
    Ok(ids(&maildir(mail_dir, key)?.join("new"))?.len())
}

/// Moves `staged` into `mail/<key>/new/<id>.json` without reading or rewriting its bytes (M§5; S§8.5 step 3).
/// `Ok(false)`, and the staged file removed, when the id is already in `new/` or `cur/`. A full `new/` returns the
/// M§5 error and leaves the staged file in place.
fn deliver_staged(mail_dir: &Path, key: &str, id: &str, staged: &Path, max_unread: u32) -> Result<bool, MailError> {
    let md = maildir(mail_dir, key)?;
    if !valid_id(id) {
        return Err(MailError::BadId);
    }
    let (new, cur) = (md.join("new"), md.join("cur"));
    if ids(&new)?.len() >= max_unread as usize {
        return Err(MailError::Full { label: key.to_string(), max: max_unread });
    }
    if fs::symlink_metadata(cur.join(file_name(id))).is_ok() {
        fs::remove_file(staged)?;
        return Ok(false);
    }
    make_dirs(mail_dir, &md)?;
    match fs::hard_link(staged, new.join(file_name(id))) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            fs::remove_file(staged)?;
            return Ok(false);
        }
        Err(e) => return Err(e.into()),
    }
    sync_dir(&new);
    let _ = fs::remove_file(staged);
    Ok(true)
}

/// Sends `msg` to the maildir of `key`: write in `tmp/`, `fsync`, then into `new/` (M§5, M-C3).
fn deliver(mail_dir: &Path, key: &str, label: &str, msg: &Message, max_unread: u32) -> Result<(), MailError> {
    let md = maildir(mail_dir, key)?;
    if !valid_id(&msg.id) {
        return Err(MailError::BadId);
    }
    if msg.subject.len() > SUBJECT_MAX {
        return Err(MailError::SubjectTooLong);
    }
    if msg.body.len() > BODY_MAX {
        return Err(MailError::BodyTooLarge);
    }
    let full = || MailError::Full { label: label.to_string(), max: max_unread };
    if ids(&md.join("new"))?.len() >= max_unread as usize {
        return Err(full());
    }
    make_dirs(mail_dir, &md)?;
    let bytes = serde_json::to_vec(msg).map_err(std::io::Error::other)?;
    let tmp = md.join("tmp").join(file_name(&msg.id));
    match write_synced(&tmp, &bytes) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(MailError::Duplicate { id: msg.id.clone() }),
        r => r?,
    }
    match deliver_staged(mail_dir, key, &msg.id, &tmp, max_unread) {
        Ok(true) => Ok(()),
        Ok(false) => Err(MailError::Duplicate { id: msg.id.clone() }),
        Err(MailError::Full { .. }) => Err(full()),
        Err(e) => Err(e),
    }
}

/// A delivery under `mail/lock` held shared (M§5 P1; `zygo_workspace::mail::Delivery`): the member records are read
/// under the lock, and the lock is held until the value is dropped.
pub struct Delivery {
    mail_dir: PathBuf,
    ws: Workspace,
    _lock: Held,
}

impl fmt::Debug for Delivery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Delivery").field("mail_dir", &self.mail_dir).field("ws", &self.ws.id).finish_non_exhaustive()
    }
}

impl Delivery {
    /// Takes `mail/lock` of `store`'s workspace shared within `bound` (the host checks that the locked file is still at
    /// the path), then reads the state under it. It makes `mail/` when the state folder exists, never the state folder.
    pub fn begin(store: &Store, bound: Duration) -> Result<Delivery, MailError> {
        match fs::symlink_metadata(store.dir()) {
            Ok(m) if m.file_type().is_symlink() => {
                let text = format!("{} is a link; it is not followed", store.dir().display());
                return Err(MailError::BadState(std::io::Error::new(ErrorKind::InvalidInput, text)));
            }
            Ok(m) if !m.is_dir() => {
                let text = format!("{} is not a folder", store.dir().display());
                return Err(MailError::BadState(std::io::Error::new(ErrorKind::InvalidInput, text)));
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return Err(MailError::NoWorkspace),
            Err(e) => return Err(e.into()),
        }
        let mail = store.dir().join("mail");
        match ensure_mail_dir(&mail) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return Err(MailError::NoWorkspace),
            Err(e) => return Err(MailError::BadMail(e)),
        }
        let wait = u32::try_from(bound.as_millis()).unwrap_or(u32::MAX);
        let lock = match sys::get().lock(&mail.join("lock"), false, wait) {
            Ok(Some(h)) => h,
            Ok(None) => return Err(MailError::Busy),
            Err(e) if e.starts_with("not found:") || e.starts_with("moved:") => return Err(MailError::NoWorkspace),
            Err(e) => return Err(MailError::Io(std::io::Error::other(e))),
        };
        sys::get().point(store.dir(), "mail_delivery_after_lock").map_err(|e| MailError::Io(std::io::Error::other(e)))?;
        let ws = match store.read() {
            Ok(Some(ws)) => ws,
            Ok(None) => return Err(MailError::NoWorkspace),
            Err(e) => return Err(MailError::BadState(std::io::Error::new(ErrorKind::InvalidData, e))),
        };
        Ok(Delivery { mail_dir: mail, ws, _lock: lock })
    }

    /// The state as read under the lock.
    pub fn workspace(&self) -> &Workspace {
        &self.ws
    }

    /// Releases the lock and returns the state read under it (the wake, M§7.3).
    pub fn into_workspace(self) -> Workspace {
        self.ws
    }

    /// [`deliver`] to `key` when `key` has a member record in the read under the lock; else `NoRecord`.
    pub fn deliver(&self, key: &str, label: &str, msg: &Message, max_unread: u32) -> Result<(), MailError> {
        if !self.ws.members.get(key).is_some_and(|m| m.addressable()) {
            return Err(MailError::NoRecord { key: key.to_string() });
        }
        deliver(&self.mail_dir, key, label, msg, max_unread)
    }

    /// [`deliver_staged`] to `key` when `key` has a member record in the read under the lock; else `NoRecord`, and
    /// the staged file stays for the caller.
    pub fn deliver_staged(&self, key: &str, id: &str, staged: &Path, max_unread: u32) -> Result<bool, MailError> {
        if !self.ws.members.get(key).is_some_and(|m| m.addressable()) {
            return Err(MailError::NoRecord { key: key.to_string() });
        }
        deliver_staged(&self.mail_dir, key, id, staged, max_unread)
    }

    /// Makes `mail/<key>/` and its three folders when `key` has a member record in the read under the lock.
    pub fn make_maildir(&self, key: &str) -> Result<(), MailError> {
        if !self.ws.members.get(key).is_some_and(|m| m.addressable()) {
            return Err(MailError::NoRecord { key: key.to_string() });
        }
        let md = maildir(&self.mail_dir, key)?;
        make_dirs(&self.mail_dir, &md)?;
        Ok(())
    }
}
