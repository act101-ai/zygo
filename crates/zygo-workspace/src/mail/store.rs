//! The maildir of each member: mail/<pane key>/{tmp,new,cur}/<ULID>.json (M§5, M-C3, M-C4).
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::{MailError, Message, BODY_MAX, MAIL_LOCK_WAIT, SUBJECT_MAX};
use crate::identity::valid_pane_key;

/// A file in `tmp/` older than this is a failed write; the sweep deletes it (M§10 "Write fails partway").
const TMP_MAX_AGE: Duration = Duration::from_secs(3600);

/// Delivery of mail between locally paired workspaces.
pub mod peer_delivery {
    use super::*;
    use crate::mail::{names, peer, recipient, Delivery};
    use crate::state::{Phase, Store};
    use anyhow::{anyhow, bail, Context};
    use std::time::Instant;

    fn remaining(deadline: Instant) -> anyhow::Result<Duration> {
        deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()).ok_or_else(|| anyhow!("peer mail deadline expired"))
    }

    fn address(s: &str) -> anyhow::Result<(&str, &str)> {
        let (member, workspace) = s.split_once("@ws:").ok_or_else(|| anyhow!("invalid peer address"))?;
        // Validate the shape only. The resolver below decides whether an
        // initial capital is the display form of a generated agent name.
        if !zygo_core::ids::valid_member_name(&member.to_ascii_lowercase())
            || matches!(member, "all" | "cli" | "zygo")
            || crate::identity::valid_pane_key(member)
            || !crate::identity::valid_name(workspace)
        {
            bail!("invalid peer address");
        }
        Ok((member, workspace))
    }

    fn valid_message(msg: &Message, id: &str) -> bool {
        msg.version == 1 && msg.id == id && msg.subject.len() <= SUBJECT_MAX && msg.body.len() <= BODY_MAX
    }

    // Invalid content is a definite refusal. I/O failures must leave the staged item intact.
    fn read_item<T: serde::de::DeserializeOwned>(path: &Path) -> anyhow::Result<Option<T>> {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = match options.open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound || e.raw_os_error() == Some(libc::ELOOP) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() > FILE_MAX {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        file.take(FILE_MAX + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > FILE_MAX {
            return Ok(None);
        }
        Ok(serde_json::from_slice(&bytes).ok())
    }

    fn max_unread(store: &Store, ws: &crate::state::Workspace) -> u32 {
        let context = zygo_config::LoadContext { paths: store.paths().clone(), repo: Some(PathBuf::from(&ws.main_root)), team: None };
        zygo_config::load(&context).map(|merged| merged.config.mail.max_unread).unwrap_or_else(|_| zygo_config::MailConfig::default().max_unread)
    }

    /// Consume an outgoing handoff and stage it at the selected workspace.
    pub fn stage(store: &Store, from_key: &str, id: &str, bound: Duration) -> anyhow::Result<(String, String, String)> {
        if !valid_id(id) {
            bail!("invalid message identifier");
        }
        let path = store.dir().join("mail/peer/out").join(file_name(id));
        let result = stage_inner(store, from_key, id, &path, Instant::now() + bound);
        let _ = fs::remove_file(&path);
        result
    }

    fn stage_inner(store: &Store, from_key: &str, id: &str, path: &Path, deadline: Instant) -> anyhow::Result<(String, String, String)> {
        let f = open_regular(path).ok_or_else(|| anyhow!("invalid outgoing handoff"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        let mut msg = parse(&f).ok_or_else(|| anyhow!("invalid outgoing handoff"))?;
        if !valid_message(&msg, id) {
            bail!("invalid outgoing message");
        }
        let (target_name, target_ws) = address(&msg.to)?;
        let target_name = target_name.to_owned();
        let target_ws = target_ws.to_owned();
        let sender = Delivery::begin(store, remaining(deadline)?.min(Duration::from_secs(1)))?;
        let own = sender.workspace();
        if own.phase == Phase::Stopping {
            bail!("workspace is stopping");
        }
        let sender_name = own.members.get(from_key).and_then(|m| m.valid_name()).ok_or_else(|| anyhow!("peer mail needs a named sender"))?;
        let member = &own.members[from_key];
        // Member shells may lack a session directory. A launcher that supplies one
        // must still own the sending mailbox when core consumes the handoff.
        if let Some(dir) = std::env::var_os("ZYGO_SESSION_DIR").filter(|v| !v.is_empty()) {
            let launch = Path::new(&dir).file_name().and_then(|v| v.to_str()).context("invalid sender session")?;
            if !super::super::active(own, from_key, launch) {
                bail!("inactive sender session");
            }
        }
        if !zygo_core::agent_name::matches(&own.name, sender_name, member.name_derived, &msg.from) || !super::super::addressable(own, from_key) {
            bail!("invalid sender");
        }
        let own_id = own.id.clone();
        let own_name = own.name.clone();
        let target = peer::lookup(store.paths(), &own_id, &target_ws, remaining(deadline)?)?
            .ok_or_else(|| anyhow!("this workspace may not send to ws:{target_ws}; the operator pairs workspaces with: zygo mail pair <path>"))?;
        let delivery = Delivery::begin(&target, remaining(deadline)?.min(Duration::from_secs(1)))?;
        let ws = delivery.workspace();
        let choices = names::resolve(ws, &target_name, None)?;
        let selected = choices.first().ok_or_else(|| anyhow!("unknown recipient"))?;
        let key = selected.key.clone();
        let owner = recipient(ws, &key).ok_or_else(|| anyhow!("recipient has no committed session"))?;
        let target_id = ws.id.clone();
        msg.from = format!("{sender_name}@ws:{own_name}");
        let peer_dir = target.dir().join("mail/peer");
        make_dir_in_place(&peer_dir)?;
        let root = peer_dir.join("in");
        make_dir_in_place(&root)?;
        let _guard = crate::state::lock_file_as(&root.join("lock"), remaining(deadline)?.min(Duration::from_secs(1)), false)?
            .ok_or_else(|| anyhow!("peer staging busy"))?;
        let dir = root.join(&own_id);
        let tmp = root.join("tmp");
        make_dir(&dir)?;
        make_dir(&tmp)?;
        let binding = dir.join(format!("{id}.owner"));
        let bytes = serde_json::to_vec(&(key.clone(), owner))?;
        let staged_path = dir.join(file_name(id));
        if staged_path.exists() {
            let existing: Option<Message> = read_item(&staged_path)?;
            let existing_binding: Option<(String, (zygo_core::Agent, String))> = read_item(&binding)?;
            if existing.as_ref().is_some_and(|m| serde_json::to_vec(m).ok() == serde_json::to_vec(&msg).ok())
                && existing_binding.as_ref().is_some_and(|b| serde_json::to_vec(b).ok().as_deref() == Some(bytes.as_slice()))
            {
                sync_dir(&dir)?;
                return Ok((target_id, key, msg.to));
            }
            bail!("message identifier already staged");
        }
        let max = max_unread(&target, ws);
        if ids(&dir)?.len() >= max as usize {
            bail!("ws:{target_ws} has {max} messages of this workspace that wait for delivery");
        }
        write_synced(&binding, &bytes)?;
        let partial = tmp.join(file_name(id));
        let mut linked = false;
        let result = (|| -> anyhow::Result<()> {
            write_synced(&partial, &serde_json::to_vec(&msg)?)?;
            fs::hard_link(&partial, &staged_path)?;
            linked = true;
            sync_dir(&dir).context("staged message durability uncertain")?;
            Ok(())
        })();
        let _ = fs::remove_file(&partial);
        if result.is_err() && !linked {
            let _ = fs::remove_file(&binding);
        }
        result?;
        Ok((target_id, key, msg.to))
    }

    /// Deliver authorized staged messages, retaining temporary failures for a later intake.
    pub fn intake(store: &Store, bound: Duration) -> anyhow::Result<usize> {
        let deadline = Instant::now() + bound;
        let root = store.dir().join("mail/peer/in");
        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(e.into()),
        };
        let mut sources = Vec::new();
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if crate::identity::valid_ws_id(&name) && entry.file_type()?.is_dir() {
                sources.push(name);
            }
        }
        if sources.is_empty() {
            return Ok(0);
        }
        let mut staged = Vec::new();
        for source in sources {
            let dir = root.join(&source);
            for id in ids(&dir)? {
                staged.push((id, source.clone()));
            }
        }
        staged.sort();
        if staged.is_empty() {
            return Ok(0);
        }
        let delivery = Delivery::begin(store, remaining(deadline)?.min(Duration::from_secs(1)))?;
        let own = delivery.workspace();
        if own.phase == Phase::Stopping {
            return Ok(0);
        }
        let max = max_unread(store, own);
        let mut delivered = 0;
        let mut prepared = std::collections::HashMap::new();
        for (id, source) in staged {
            remaining(deadline)?;
            let path = root.join(&source).join(file_name(&id));
            let binding = root.join(&source).join(format!("{id}.owner"));
            if !prepared.contains_key(&source) {
                let name = if peer::granted(store.paths(), &source, &own.id, remaining(deadline)?)? {
                    let sender = Store::open(store.paths(), &source).read()?.ok_or_else(|| anyhow!("sender workspace missing"))?;
                    Some(sender.name)
                } else {
                    None
                };
                prepared.insert(source.clone(), name);
            }
            let sender_name = &prepared[&source];
            if sender_name.is_none() {
                match fs::remove_file(&path) {
                    Ok(()) => sync_dir(path.parent().expect("staged path has a parent"))?,
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
                let _ = fs::remove_file(&binding);
                let _ = sync_dir(path.parent().expect("staged path has a parent"));
                store.log_error(&format!("peer mail dropped: no grant: {id} from {source}"));
                continue;
            }
            let msg: Option<Message> = read_item(&path)?;
            let owner: Option<(String, (zygo_core::Agent, String))> = read_item(&binding)?;
            let matched: Vec<_> = owner
                .as_ref()
                .map(|(_, owner)| own.members.keys().filter(|key| recipient(own, key).as_ref() == Some(owner)).cloned().collect())
                .unwrap_or_default();
            let checked = msg.as_ref().is_some_and(|m| {
                valid_message(m, &id)
                    && address(&m.from).is_ok_and(|(_, ws)| Some(ws) == sender_name.as_deref())
                    && address(&m.to).is_ok_and(|(_, ws)| ws == own.name)
                    && matched.len() == 1
            });
            if !checked {
                match fs::remove_file(&path) {
                    Ok(()) => sync_dir(path.parent().expect("staged path has a parent"))?,
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
                let _ = fs::remove_file(&binding);
                let _ = sync_dir(path.parent().expect("staged path has a parent"));
                store.log_error(&format!("peer mail dropped: invalid recipient or message: {id} from {source}"));
                continue;
            }
            let key = &matched[0];
            match delivery.deliver_staged(key, &id, &path, max) {
                Ok(new) => {
                    if new {
                        delivered += 1;
                    }
                    // The delivery helper can leave the staged name after an interrupted remove.
                    // Keep its binding so the next intake can safely deduplicate it.
                    if fs::symlink_metadata(&path).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
                        let _ = sync_dir(path.parent().expect("staged path has a parent"));
                        let _ = fs::remove_file(&binding);
                        let _ = sync_dir(path.parent().expect("staged path has a parent"));
                    }
                }
                Err(MailError::Full { .. }) => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(delivered)
    }
}

/// The largest message file read, 8 MiB (S§8.5: a 1 MiB body can grow to 6 MiB with JSON escapes).
pub const FILE_MAX: u64 = 8 * 1024 * 1024;

/// A message in `new/`, as `list` shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: String,
    pub from: String,
    pub subject: String,
}

/// `^[0-9A-HJKMNP-TV-Z]{26}$` on the whole string (S§8.5 without `.json`).
fn valid_id(s: &str) -> bool {
    s.len() == 26 && s.bytes().all(|c| c.is_ascii_digit() || (c.is_ascii_uppercase() && !b"ILOU".contains(&c)))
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

/// Makes the missing parts of `dir` and its parents, `0700` on unix, then sets `dir` itself to `0700` when it is
/// not (M-C4). A `dir` that is a symlink or not a folder is refused.
pub(crate) fn make_dir(dir: &Path) -> std::io::Result<()> {
    make_dir_with(dir, true)
}

/// [`make_dir`] that makes no parent: a missing parent is `NotFound` and nothing is made (mail sync design S§8.3
/// step 2, MS-21 review R2-1).
pub(crate) fn make_dir_in_place(dir: &Path) -> std::io::Result<()> {
    make_dir_with(dir, false)
}

fn make_dir_with(dir: &Path, recursive: bool) -> std::io::Result<()> {
    let mut b = DirBuilder::new();
    b.recursive(recursive);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    match b.create(dir) {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() {
        return Err(std::io::Error::new(ErrorKind::InvalidInput, format!("{} is not a folder", dir.display())));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o7777 != 0o700 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

/// `dir` checked with `symlink_metadata` (no link follow): `Ok(true)` for a real folder, `Ok(false)` when it is
/// missing; a link or an entry that is not a folder is `InvalidInput`.
pub(crate) fn real_dir(dir: &Path) -> std::io::Result<bool> {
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

/// `mail/`, `mail/<key>/` and its three folders, each `0700` (M-C4).
fn make_dirs(mail_dir: &Path, md: &Path) -> std::io::Result<()> {
    super::ensure_mail_root(mail_dir)?;
    make_dir(md)?;
    for s in ["tmp", "new", "cur"] {
        make_dir(&md.join(s))?;
    }
    Ok(())
}

/// [`make_dirs`] for the maildir of `key`, after the key check. It takes no `mail/lock`; production callers use
/// [`super::Delivery::make_maildir`] (M§5 P1).
pub(crate) fn make_maildir(mail_dir: &Path, key: &str) -> Result<(), MailError> {
    let md = maildir(mail_dir, key)?;
    make_dirs(mail_dir, &md)?;
    Ok(())
}

/// Opens `path` for reading with no link follow and no wait on a FIFO; `None` unless it is a regular file of at
/// most `FILE_MAX` bytes.
fn open_regular(path: &Path) -> Option<File> {
    let mut o = OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let f = o.open(path).ok()?;
    let meta = f.metadata().ok()?;
    (meta.is_file() && meta.len() <= FILE_MAX).then_some(f)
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

/// The valid message ids of the regular files in `dir` (no symlink, folder or FIFO), oldest first (byte order is
/// ULID order); a missing `dir` has none.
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

fn sync_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        File::open(dir)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

/// The M§5 file write: create-new, `0600`, the bytes unchanged, `fsync` of the file and its folder. It makes no
/// folder.
pub fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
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
    sync_dir(path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")))
}

/// Moves `staged` (written with `write_synced` under `mail_dir`) into `mail/<key>/new/<id>.json` without reading
/// or rewriting its bytes (M§5; S§8.5 step 3). `Ok(false)`, and the staged file removed, when the id is already in
/// `new/` or `cur/`. A full `new/` returns the M§5 error and leaves the staged file in place. It takes no
/// `mail/lock`; production callers use [`super::Delivery::deliver_staged`] (M§5 P1).
pub fn deliver_staged(mail_dir: &Path, key: &str, id: &str, staged: &Path, max_unread: u32) -> Result<bool, MailError> {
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
    // A link never replaces a file: an existing new/<id>.json stays as it is (lead's change; no check then rename).
    match fs::hard_link(staged, new.join(file_name(id))) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            fs::remove_file(staged)?;
            return Ok(false);
        }
        Err(e) => return Err(e.into()),
    }
    // The message is in new/ now: a failed fsync of the folder is not an error, or the sender would retry and the
    // message would arrive twice.
    let _ = sync_dir(&new);
    // A staged name left by a failed remove is a later duplicate or a swept tmp/ file.
    let _ = fs::remove_file(staged);
    Ok(true)
}

/// Sends `msg` to the maildir of `key`: write in `tmp/`, `fsync`, then into `new/` (M§5, M-C3). `label` names the
/// member in the full-maildir line. On a failed write the file stays in `tmp/` for the sweep (M§10).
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

/// Moves messages from `new/` to `cur/`, oldest first, and returns at most `max` that parse (M§5). The move is a
/// link that never replaces a file, then the removal of the `new/` name: a file gone before its link was taken by
/// another reader, and an id already in `cur/` is a duplicate, removed from `new/` and not returned. A moved file
/// gets the read time as its modification time, so the sweep ages it from its read. A moved file that cannot be
/// read or parsed stays in `cur/` for the sweep. An error before the first move is returned; after it, `read` stops
/// and returns what it has. `mail/`, `mail/<key>/`, `new/` and `cur/` are never followed as links: a link or an
/// entry that is not a folder at any of them is an `Io` error; a missing `mail/`, `mail/<key>/` or `new/` has no
/// messages and nothing is made; only `cur/` is made, when `new/` has a message, and an existing `cur/` is set to
/// `0700` then (M-C4). The list and the moves run under `mail/lock` held shared (M§5 P1), so no removal of
/// `mail/<key>/` runs between them; [`read_within`] with [`MAIL_LOCK_WAIT`].
pub fn read(mail_dir: &Path, key: &str, max: usize) -> Result<Vec<Message>, MailError> {
    read_within(mail_dir, key, max, MAIL_LOCK_WAIT)
}

/// [`read`], waiting at most `bound` for `mail/lock`: a lock held for the whole bound is `Busy`. A missing `mail/`
/// takes no lock and is not made. A locked file that is no longer the file at `mail/lock` (a forget renamed the state
/// folder while this waited; FX-24 review R2 F3) has no messages, as a missing `mail/`.
pub fn read_within(mail_dir: &Path, key: &str, max: usize, bound: Duration) -> Result<Vec<Message>, MailError> {
    let md = maildir(mail_dir, key)?;
    let (new, cur) = (md.join("new"), md.join("cur"));
    let mut out = Vec::new();
    let mut moved = false;
    // No link is followed (M-C4): `mail/`, `mail/<key>/` and `new/` are checked without a follow; a missing one has
    // no messages and nothing is made.
    if !real_dir(mail_dir)? {
        return Ok(Vec::new());
    }
    // Held until the end of the read (M§5 P1).
    let lock = match crate::state::lock_file_as(&mail_dir.join("lock"), bound, true) {
        Ok(Some(f)) => f,
        Ok(None) => return Err(MailError::Busy),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let state_dir = mail_dir.parent().unwrap_or(mail_dir);
    crate::up::fire(state_dir, "mail_read_after_lock").map_err(|e| std::io::Error::other(e.to_string()))?;
    if !crate::state::lock_is_at(lock.file(), &mail_dir.join("lock")) {
        return Ok(Vec::new());
    }
    for dir in [md.as_path(), new.as_path()] {
        if !real_dir(dir)? {
            return Ok(Vec::new());
        }
    }
    let ids = ids(&new)?;
    if !ids.is_empty() {
        // M§5 P1: a read never makes mail/<key>/. Only cur/ is made, in a maildir that exists; a maildir removed since
        // the listing has nothing to return.
        crate::up::fire(state_dir, "mail_read_before_dirs").map_err(|e| std::io::Error::other(e.to_string()))?;
        match real_dir(&md) {
            Ok(false) => return Ok(Vec::new()),
            r => r.map(|_| ())?,
        }
        // A link at cur/ is refused; a missing cur/ is made, and an existing one is set to 0700 (M-C4).
        real_dir(&cur)?;
        match make_dir_in_place(&cur) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            r => r?,
        }
    }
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
        let Some(f) = open_regular(&to) else { continue };
        let _ = f.set_modified(SystemTime::now());
        if let Some(m) = parse(&f) {
            out.push(m);
        }
    }
    Ok(out)
}

/// The messages in `new/`, oldest first; it moves nothing.
pub fn list(mail_dir: &Path, key: &str) -> Result<Vec<Summary>, MailError> {
    let md = maildir(mail_dir, key)?;
    let new = md.join("new");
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
    Ok(unread_ids(mail_dir, key)?.len())
}

/// The message ids of the files in `new/`, oldest first: regular files only, and no file is opened (M-C2).
pub fn unread_ids(mail_dir: &Path, key: &str) -> Result<Vec<String>, MailError> {
    Ok(ids(&maildir(mail_dir, key)?.join("new"))?)
}

/// Deletes each message of `new/` of `key` that is older than `keep` at `now`, by the ULID time of its file name; no
/// file is opened (M-C2). For the mailbox of a stale direct record (automatic enlistment E§5.6): mail older than
/// `[mail] keep` does not pass to the session that takes the mailbox. Returns the count of files deleted; a file that
/// cannot be deleted stays.
pub fn drop_unread_older(mail_dir: &Path, key: &str, keep: Duration, now: SystemTime) -> Result<usize, MailError> {
    let new = maildir(mail_dir, key)?.join("new");
    let mut n = 0;
    for id in ids(&new)? {
        let Ok(u) = ulid::Ulid::from_string(&id) else { continue };
        if now.duration_since(u.datetime()).is_ok_and(|age| age > keep) && fs::remove_file(new.join(format!("{id}.json"))).is_ok() {
            n += 1;
        }
    }
    Ok(n)
}

/// Deletes `cur/` files older than `keep` and `tmp/` files older than 1 h in each maildir; `new/` and folders that
/// are not pane keys (such as `sync/`) are never touched. A `cur/` or `tmp/` that is not a real folder is skipped,
/// and a symlink in one is deleted itself, never its target. Every error is ignored.
pub fn sweep(mail_dir: &Path, keep: Duration, now: SystemTime) {
    // Only partial and outgoing peer writes expire. Staged messages never expire.
    let peer = mail_dir.join("peer");
    let incoming = peer.join("in");
    if real_dir(mail_dir).unwrap_or(false) && real_dir(&peer).unwrap_or(false) {
        let mut dirs = vec![peer.join("out")];
        if real_dir(&incoming).unwrap_or(false) {
            dirs.push(incoming.join("tmp"));
        }
        for dir in dirs {
            if !real_dir(&dir).unwrap_or(false) {
                continue;
            }
            let Ok(files) = fs::read_dir(dir) else { continue };
            for file in files.flatten() {
                let Ok(meta) = fs::symlink_metadata(file.path()) else { continue };
                if (meta.is_file() || meta.is_symlink())
                    && meta.modified().ok().and_then(|t| now.duration_since(t).ok()).is_some_and(|age| age > TMP_MAX_AGE)
                {
                    let _ = fs::remove_file(file.path());
                }
            }
        }
    }
    let Ok(entries) = fs::read_dir(mail_dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(key) = name.to_str().filter(|k| valid_pane_key(k)) else { continue };
        let md = mail_dir.join(key);
        if !fs::symlink_metadata(&md).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        for (s, age) in [("cur", keep), ("tmp", TMP_MAX_AGE)] {
            let dir = md.join(s);
            if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
                continue;
            }
            let Ok(files) = fs::read_dir(&dir) else { continue };
            for f in files.flatten() {
                let p = f.path();
                let Ok(meta) = fs::symlink_metadata(&p) else { continue };
                let Ok(m) = meta.modified() else { continue };
                if (meta.is_file() || meta.is_symlink()) && now.duration_since(m).is_ok_and(|d| d > age) {
                    let _ = fs::remove_file(&p);
                }
            }
        }
    }
}

/// Removes each entry of `dir` that is not a folder (a link as a link, never its target) and returns the count of the
/// message files `<ULID>.json` among them. A missing `dir` has none; a `dir` that is a link or not a folder is an error.
fn empty(dir: &Path) -> std::io::Result<usize> {
    if !real_dir(dir)? {
        return Ok(0);
    }
    let mut n = 0;
    for e in fs::read_dir(dir)? {
        let e = e?;
        let kind = e.file_type()?;
        if !kind.is_dir() {
            fs::remove_file(e.path())?;
            n += usize::from(kind.is_file() && e.file_name().to_str().and_then(|s| s.strip_suffix(".json")).is_some_and(valid_id));
        }
    }
    Ok(n)
}

/// The folders in `dir`, links left out; a missing `dir` has none.
fn folders(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if real_dir(dir)? {
        for e in fs::read_dir(dir)? {
            let e = e?;
            if e.file_type()?.is_dir() {
                out.push(e.path());
            }
        }
    }
    Ok(out)
}

/// Removes the imports of mail sync that wait in `sync/incoming/`. Each ULID goes to the imported log first, so the
/// next sync acknowledges the message and does not import it again (S§8.5).
fn clear_incoming(sync: &Path) -> std::io::Result<usize> {
    let incoming = sync.join("incoming");
    if !real_dir(sync)? || !real_dir(&incoming)? {
        return Ok(0);
    }
    let mut n = 0;
    for e in fs::read_dir(&incoming)? {
        let e = e?;
        let name = e.file_name();
        let Some((_, rest)) = name.to_str().and_then(|s| s.split_once('.')) else { continue };
        let Some(id) = rest.strip_suffix(".json").filter(|id| valid_id(id)) else { continue };
        if !e.file_type()?.is_file() {
            continue;
        }
        let mut o = OpenOptions::new();
        o.append(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        // The first `\n` ends a torn entry of the log; the log reader skips an empty line.
        let mut log = o.open(sync.join("imported"))?;
        log.write_all(format!("\n{id}\n").as_bytes())?;
        log.sync_all()?;
        fs::remove_file(e.path())?;
        n += 1;
    }
    Ok(n)
}

/// Deletes all mail of `store`'s workspace under `mail/lock` held exclusive (at most `bound`), and returns the count of
/// messages: `new/`, `cur/` and `tmp/` of each maildir, the retained unread mail, and the received messages that wait
/// for delivery (`peer/in/`, `sync/incoming/`). The maildirs stay, as do `outbox/`, `peer/out/` and the sync state. A
/// lock held for the whole bound is `Busy`.
pub fn clear(store: &crate::state::Store, bound: Duration) -> Result<usize, MailError> {
    super::with_exclusive(store, bound, |held| {
        if !held {
            return Err(MailError::Busy);
        }
        let mail = store.dir().join("mail");
        let mut n = 0;
        for md in folders(&mail)? {
            if md.file_name().and_then(|k| k.to_str()).is_some_and(valid_pane_key) {
                n += empty(&md.join("new"))? + empty(&md.join("cur"))?;
                empty(&md.join("tmp"))?;
            }
        }
        for dir in folders(&mail.join("retained"))? {
            n += empty(&dir)?;
        }
        if real_dir(&mail.join("peer"))? {
            for dir in folders(&mail.join("peer").join("in"))? {
                let found = empty(&dir)?;
                if !dir.ends_with("tmp") {
                    n += found;
                }
            }
        }
        Ok(n + clear_incoming(&mail.join("sync"))?)
    })
}

/// Deletes the maildir of `key`; a missing one is no error. It takes no `mail/lock` and reads no member record, so it
/// has no production caller: production removals use [`super::remove_maildir`] and [`super::prune`] (M§5 P1). It
/// stays `pub` and hidden because the integration tests (`tests/mail_store.rs`, `tests/mail_lifecycle.rs`) call it.
#[doc(hidden)]
pub fn remove_pane(mail_dir: &Path, key: &str) -> std::io::Result<()> {
    if !valid_pane_key(key) {
        return Err(std::io::Error::new(ErrorKind::InvalidInput, "invalid pane key"));
    }
    match fs::remove_dir_all(mail_dir.join(key)) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        r => r,
    }
}
