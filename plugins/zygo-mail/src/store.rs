//! The maildir of each member: `mail/<pane key>/{tmp,new,cur}/<ULID>.json` (M§5, M-C3), and the subset of
//! `workspace.json` that mail reads (`zygo_workspace::state`).
//!
//! WASI has no file mode and no `O_NOFOLLOW`: a folder this plugin makes gets the mode of the host's default, and
//! the privacy of the mail rests on the `0700` workspace state folder; a link is refused by a check of its metadata
//! before the open.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The largest subject in bytes (M§5).
pub const SUBJECT_MAX: usize = 200;
/// The largest body in bytes, 1 MiB (M§5).
pub const BODY_MAX: usize = 1048576;
/// The longest wait for `mail/lock` (M§5 P1), in ms.
pub const MAIL_LOCK_WAIT_MS: u32 = 2000;
/// The largest message file read, 8 MiB (S§8.5).
pub const FILE_MAX: u64 = 8 * 1024 * 1024;
/// The largest `workspace.json` read (`STATE_FILE_MAX`).
const STATE_FILE_MAX: u64 = 1 << 20;

/// The message file, version 1 (M§5). Field order is the file's key order; unknown fields are kept (AU78).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub version: u32,
    pub id: String,
    pub from: String,
    pub to: String,
    pub sent_at: String,
    pub subject: String,
    pub body: String,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// A message in `new/`, as `list` shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: String,
    pub from: String,
    pub subject: String,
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
    AmbiguousTarget { choices: Vec<String> },
    Busy,
    NoWorkspace,
    NoRecord { key: String },
    Io(String),
}

impl std::fmt::Display for MailError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MailError::SubjectTooLong => write!(f, "zygo: subject is longer than {SUBJECT_MAX} bytes"),
            MailError::BodyTooLarge => write!(f, "zygo: body is larger than 1 MiB"),
            MailError::BadKey => write!(f, "zygo: invalid pane key"),
            MailError::BadId => write!(f, "zygo: invalid message id"),
            MailError::Full { label, max } => write!(f, "zygo: {label} has {max} unread messages"),
            MailError::Duplicate { id } => write!(f, "zygo: message {id} was already delivered"),
            MailError::UnknownTarget { known } if known.is_empty() => write!(f, "zygo: unknown target; known names: none"),
            MailError::UnknownTarget { known } => write!(f, "zygo: unknown target; known names: {}", known.join(", ")),
            MailError::AmbiguousTarget { choices } => write!(
                f,
                "zygo: ambiguous target; nothing sent; choices: {}; retry with zygo mail send <pane-key> --subject <subject> --file <file>",
                choices.join(", ")
            ),
            MailError::Busy => write!(f, "zygo: mail is busy; try again"),
            MailError::NoWorkspace => write!(f, "zygo: the workspace has no state; nothing sent"),
            MailError::NoRecord { key } => write!(f, "zygo: pane {key} has no member record; nothing delivered"),
            MailError::Io(e) => write!(f, "zygo: mail: {e}"),
        }
    }
}

impl From<std::io::Error> for MailError {
    fn from(e: std::io::Error) -> MailError {
        MailError::Io(e.to_string())
    }
}

/// One member record of `workspace.json`: the fields mail reads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Record {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub direct: bool,
    /// The name zygo derived for a direct member (E AU14): mail sync publishes no such name.
    #[serde(default)]
    pub name_derived: bool,
    /// The zygo session of the member's launcher (the wake looks for a live one).
    #[serde(default)]
    pub zygo_session: Option<String>,
    #[serde(default)]
    pub agent_session: Option<String>,
    /// Ended records remain for recovery but are not mail recipients.
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub mail_retired: Option<String>,
    /// The start that is not committed yet: its session is tried first by the wake.
    #[serde(default)]
    pub pending: Option<Pending>,
    #[serde(default)]
    pub launch: Option<Launch>,
}

/// `member.pending`: the session of a start that is not committed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Pending {
    pub zygo_session: String,
}

/// `member.launch`: the fact the wake reads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Launch {
    /// The agent of this start sends no member events (FIX-24): it counts as busy.
    #[serde(default)]
    pub events_off: bool,
}

impl Record {
    pub fn addressable(&self) -> bool {
        let owner = self.pending.as_ref().map(|p| p.zygo_session.as_str()).or(self.zygo_session.as_deref());
        let legacy = owner.is_none() && self.agent_session.is_none() && self.mail_retired.is_none();
        (self.state != "ended" || legacy) && !(self.mail_retired.is_some() && self.mail_retired.as_deref() == owner)
    }

    pub fn active(&self, session: &str) -> bool {
        let owner = self.pending.as_ref().map(|p| p.zygo_session.as_str()).or(self.zygo_session.as_deref());
        self.addressable() && owner == Some(session)
    }

    /// The stored name when it is a valid member name (AU84).
    pub fn valid_name(&self) -> Option<&str> {
        self.name.as_deref().filter(|n| valid_member_name(n))
    }
}

/// The fields of `workspace.json` that mail reads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Workspace {
    pub id: String,
    /// The workspace name (mail sync: `[mail.workspace.<name>]`).
    #[serde(default)]
    pub name: String,
    /// The git common folder and the main worktree of the repository (mail sync: the git folder of the side branch).
    #[serde(default)]
    pub common_dir: PathBuf,
    #[serde(default)]
    pub main_root: PathBuf,
    /// The `-S` socket of the workspace's own tmux server; none: the default server.
    #[serde(default)]
    pub tmux_socket: Option<PathBuf>,
    /// `zygo-<name>`, the tmux session of the workspace.
    #[serde(default)]
    pub tmux_session: String,
    /// A launch made the state and no person confirmed it (E AU13).
    #[serde(default)]
    pub auto_enlisted: bool,
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub members: BTreeMap<String, Record>,
    /// The creation token of the record (`zygo_workspace::state::Workspace::created`); absent in a record of an older zygo.
    #[serde(default)]
    pub created: Option<String>,
}

/// The checks of AU84 that follow the id (`zygo_workspace::state` `validate`), in its order: version, name,
/// tmux_session, then the keys of `panes`, `members` and `fresh_members`.
fn check_record(value: &serde_json::Value, version: Option<u64>, ws: &Workspace) -> Result<(), &'static str> {
    let keys_ok = |list: Option<&serde_json::Value>, field: Option<&str>| match list {
        None => true,
        Some(serde_json::Value::Array(a)) => a.iter().all(|e| {
            let k = match field {
                Some(f) => e.get(f),
                None => Some(e),
            };
            k.and_then(serde_json::Value::as_str).is_some_and(valid_pane_key)
        }),
        Some(_) => false,
    };
    if version != Some(1) {
        Err("invalid version")
    } else if !valid_ws_name(&ws.name) {
        Err("invalid name")
    } else if value.get("tmux_session").and_then(serde_json::Value::as_str).and_then(|t| t.strip_prefix("zygo-")) != Some(ws.name.as_str()) {
        Err("invalid tmux_session")
    } else if !keys_ok(value.get("panes"), Some("key")) || !keys_ok(value.get("fresh_members"), None) || ws.members.keys().any(|k| !valid_pane_key(k))
    {
        Err("invalid pane key")
    } else {
        Ok(())
    }
}

/// `^[a-z0-9-]{1,32}$` (AU84).
fn valid_ws_name(s: &str) -> bool {
    (1..=32).contains(&s.len()) && s.bytes().all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

/// `^k[a-z2-7]{8}$` (AU84).
pub fn valid_pane_key(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 9 && b[0] == b'k' && b[1..].iter().all(|c| matches!(c, b'a'..=b'z' | b'2'..=b'7'))
}

/// `^[0-9a-f]{16}$` (AU84).
pub fn valid_ws_id(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// A member name (M§6): `^[a-z][a-z0-9-]{0,31}$`, not `all`, `cli`, `zygo` or of pane-key form.
pub fn valid_member_name(s: &str) -> bool {
    let b = s.as_bytes();
    matches!(b.first(), Some(b'a'..=b'z'))
        && b.len() <= 32
        && b[1..].iter().all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        && !valid_pane_key(s)
        && !["all", "cli", "zygo"].contains(&s)
}

/// `^[0-9A-HJKMNP-TV-Z]{26}$` (S§8.5 without `.json`).
fn valid_id(s: &str) -> bool {
    s.len() == 26 && s.bytes().all(|c| c.is_ascii_digit() || (c.is_ascii_uppercase() && !b"ILOU".contains(&c)))
}

/// The root paths of one workspace: `root` is the folder of the root `workspace`, `name` its name for `lock`.
pub struct Paths<'a> {
    pub root: &'a Path,
    pub id: &'a str,
}

impl Paths<'_> {
    pub fn ws_dir(&self) -> PathBuf {
        self.root.join(self.id)
    }

    pub fn mail_dir(&self) -> PathBuf {
        self.ws_dir().join("mail")
    }

    /// The `lock.acquire` path of a file of the workspace folder.
    pub fn lock_path(&self, rel: &str) -> String {
        format!("workspace/{}/{rel}", self.id)
    }

    /// `workspace.json`: `Ok(None)` when it is missing; an `Err` text otherwise (`zygo_workspace::state::Store::read`).
    pub fn read_workspace(&self) -> Result<Option<Workspace>, String> {
        if !valid_ws_id(self.id) {
            return Err("invalid workspace id".to_string());
        }
        let dir = self.ws_dir();
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.file_type().is_symlink() => return Err(format!("{} is a link; it is not followed", self.shown(&dir))),
            Ok(m) if !m.is_dir() => return Err(format!("{} is not a folder", self.shown(&dir))),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        }
        let path = dir.join("workspace.json");
        let shown = self.shown(&path);
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        if meta.file_type().is_symlink() {
            return Err(format!("{shown}: state file is a link"));
        }
        if !meta.is_file() {
            return Err(format!("{shown}: state file is not a regular file"));
        }
        let mut bytes = Vec::new();
        File::open(&path).and_then(|f| f.take(STATE_FILE_MAX + 1).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > STATE_FILE_MAX {
            return Err(format!("{shown}: state file is larger than 1 MiB"));
        }
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| format!("{shown}: {e}"))?;
        let version = value.get("version").and_then(serde_json::Value::as_u64);
        if version.is_some_and(|v| v > 1) {
            return Err("workspace state is from a newer zygo; run zygo update".to_string());
        }
        let ws: Workspace = serde_json::from_value(value.clone()).map_err(|e| format!("{shown}: {e}"))?;
        if ws.id != self.id {
            return Err(format!("{shown}: id {} is not the folder's id", ws.id));
        }
        if let Err(reason) = check_record(&value, version, &ws) {
            return Err(format!("{shown}: {reason}"));
        }
        Ok(Some(ws))
    }

    /// A path of the root as the plugin names it: `workspace/<rest>`.
    fn shown(&self, p: &Path) -> String {
        match p.strip_prefix(self.root) {
            Ok(rest) => format!("workspace/{}", rest.display()),
            Err(_) => p.display().to_string(),
        }
    }
}

/// The key check, then the join (AU84).
fn maildir(mail_dir: &Path, key: &str) -> Result<PathBuf, MailError> {
    if !valid_pane_key(key) {
        return Err(MailError::BadKey);
    }
    Ok(mail_dir.join(key))
}

fn file_name(id: &str) -> String {
    format!("{id}.json")
}

/// `dir` checked with `symlink_metadata`: `Ok(true)` for a real folder, `Ok(false)` when it is missing; a link or an
/// entry that is not a folder is an error.
pub fn real_dir(dir: &Path) -> std::io::Result<bool> {
    match fs::symlink_metadata(dir) {
        Ok(m) if m.file_type().is_symlink() => {
            Err(std::io::Error::new(ErrorKind::InvalidInput, format!("{} is a link; it is not followed", dir.display())))
        }
        Ok(m) if !m.is_dir() => Err(std::io::Error::new(ErrorKind::InvalidInput, format!("{} is not a folder", dir.display()))),
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Makes `dir` (with its missing parents when `recursive`), then checks that it is a real folder (M-C4).
pub fn make_dir(dir: &Path, recursive: bool) -> std::io::Result<()> {
    let made = if recursive { fs::create_dir_all(dir) } else { fs::create_dir(dir) };
    match made {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    if !real_dir(dir)? {
        return Err(std::io::Error::new(ErrorKind::NotFound, format!("{} is missing", dir.display())));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = fs::symlink_metadata(dir)?;
        if meta.permissions().mode() & 0o7777 != 0o700 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

/// `mail/`, `mail/<key>/` and its three folders.
fn make_dirs(mail_dir: &Path, md: &Path) -> std::io::Result<()> {
    make_dir(mail_dir, true)?;
    make_dir(md, true)?;
    for s in ["tmp", "new", "cur"] {
        make_dir(&md.join(s), true)?;
    }
    Ok(())
}

/// Opens `path` for reading when it is a regular file of at most `FILE_MAX` bytes (no link).
fn open_regular(path: &Path) -> Option<File> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > FILE_MAX {
        return None;
    }
    File::open(path).ok()
}

/// The message in `f`, read to at most `FILE_MAX` bytes; `None` when it cannot be read, is larger or does not parse.
fn parse(f: &File) -> Option<Message> {
    let mut bytes = Vec::new();
    f.take(FILE_MAX + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > FILE_MAX {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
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

/// The M§5 file write: create-new, the bytes unchanged, `fsync` of the file and its folder.
pub(crate) fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    if let Some(p) = path.parent() {
        sync_dir(p);
    }
    Ok(())
}

/// Moves `staged` into `mail/<key>/new/<id>.json` (M§5): a link that never replaces a file. `Ok(false)`, and the
/// staged file removed, when the id is already in `new/` or `cur/`.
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

/// Sends `msg` to the maildir of `key`: write in `tmp/`, `fsync`, then into `new/` (M§5, M-C3). `label` names the
/// member in the full-maildir line.
pub fn deliver(mail_dir: &Path, key: &str, label: &str, msg: &Message, max_unread: u32) -> Result<(), MailError> {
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
    let bytes = serde_json::to_vec(msg).map_err(|e| MailError::Io(e.to_string()))?;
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

/// Moves messages from `new/` to `cur/`, oldest first, and returns at most `max` that parse (M§5;
/// `zygo_workspace::mail::store::read_within`). `held` is `mail/lock` held shared for the whole read (M§5 P1), taken
/// by the caller after the check that `mail/` exists.
pub fn read_held(mail_dir: &Path, key: &str, max: usize, now_ms: u64) -> Result<Vec<Message>, MailError> {
    let md = maildir(mail_dir, key)?;
    let (new, cur) = (md.join("new"), md.join("cur"));
    let mut out = Vec::new();
    let mut moved = false;
    for dir in [md.as_path(), new.as_path()] {
        if !real_dir(dir)? {
            return Ok(Vec::new());
        }
    }
    let ids = ids(&new)?;
    if !ids.is_empty() {
        match real_dir(&md) {
            Ok(false) => return Ok(Vec::new()),
            r => r.map(|_| ())?,
        }
        real_dir(&cur)?;
        match make_dir(&cur, false) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            r => r?,
        }
    }
    let read_time = std::time::UNIX_EPOCH + std::time::Duration::from_millis(now_ms);
    for id in ids {
        if out.len() >= max {
            break;
        }
        let (from, to) = (new.join(file_name(&id)), cur.join(file_name(&id)));
        match fs::hard_link(&from, &to) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&from);
                continue;
            }
            Err(_) if moved => break,
            Err(e) => return Err(e.into()),
        }
        moved = true;
        let _ = fs::remove_file(&from);
        if !fs::symlink_metadata(&to).is_ok_and(|m| m.is_file() && m.len() <= FILE_MAX) {
            continue;
        }
        // The read time as the modification time, so the sweep ages the file from its read.
        if let Ok(w) = OpenOptions::new().write(true).open(&to) {
            let _ = w.set_modified(read_time);
        }
        let Some(f) = open_regular(&to) else { continue };
        if let Some(m) = parse(&f) {
            out.push(m);
        }
    }
    Ok(out)
}

/// The messages in `new/`, oldest first; it moves nothing.
pub fn list(mail_dir: &Path, key: &str) -> Result<Vec<Summary>, MailError> {
    let new = maildir(mail_dir, key)?.join("new");
    let mut out = Vec::new();
    for id in ids(&new)? {
        let Some(f) = open_regular(&new.join(file_name(&id))) else { continue };
        if let Some(m) = parse(&f) {
            out.push(Summary { id, from: m.from, subject: m.subject });
        }
    }
    Ok(out)
}

/// The number of message files in `new/`: regular files only.
pub fn unread(mail_dir: &Path, key: &str) -> Result<usize, MailError> {
    Ok(ids(&maildir(mail_dir, key)?.join("new"))?.len())
}
