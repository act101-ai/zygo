//! Private unread mail retained across a conversation's exit.
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{anyhow, bail, Context};
use sha2::{Digest, Sha256};
use zygo_core::Agent;

use super::{active, recipient, store, MAIL_LOCK_WAIT};
use crate::identity::valid_pane_key;
use crate::state::{lock_file_as, lock_is_at, Store};

fn owner_path(mail: &Path, kind: Agent, session: &str) -> anyhow::Result<std::path::PathBuf> {
    let identity = serde_json::to_vec(&(kind, session))?;
    let digest = Sha256::digest(identity);
    let name: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(mail.join("retained").join(name))
}

// Links first, then removes the original. A retry can safely finish an interrupted move.
fn move_unread(from: &Path, to: &Path, read: Option<&Path>, state_dir: &Path, point: &'static str) -> anyhow::Result<()> {
    if !store::real_dir(from)? {
        return Ok(());
    }
    store::make_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name();
        let target = to.join(&name);
        if read.is_some_and(|dir| dir.join(&name).exists()) {
            fs::remove_file(entry.path())?;
            continue;
        }
        match fs::hard_link(entry.path(), &target) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        fs::remove_file(entry.path())?;
        super::fire_point(state_dir, point).map_err(anyhow::Error::msg)?;
    }
    Ok(())
}

fn lock_mail(store: &Store) -> anyhow::Result<zygo_core::file_lock::FileLock> {
    let mail = store.dir().join("mail");
    store::make_dir_in_place(&mail)?;
    let lock = lock_file_as(&mail.join("lock"), MAIL_LOCK_WAIT, false)?.ok_or_else(|| anyhow!("mail lock busy"))?;
    if !lock_is_at(lock.file(), &mail.join("lock")) {
        bail!("mail lock changed");
    }
    Ok(lock)
}

/// Retire a launch under the exclusive mail lock. Call without either lock held.
pub fn retire(store: &Store, key: &str, zygo_session: &str) -> anyhow::Result<()> {
    let _lock = lock_mail(store)?;
    retire_locked(store, key, zygo_session)
}

/// Retire a launch while the caller holds the exclusive mail lock, but not the state lock.
pub fn retire_locked(store: &Store, key: &str, zygo_session: &str) -> anyhow::Result<()> {
    if !valid_pane_key(key) {
        bail!("invalid member key");
    }
    let mut identity = None;
    store.update_existing(MAIL_LOCK_WAIT, &mut |ws| {
        let Some(member) = ws.members.get_mut(key) else { return Ok(()) };
        let owner = member.pending.as_ref().map(|p| p.zygo_session.as_str()).or(member.zygo_session.as_deref());
        if owner != Some(zygo_session) {
            return Ok(());
        }
        let native = member.agent_session.as_deref().filter(|s| !s.is_empty());
        identity = Some((member.launch.kind, native.map(str::to_owned)));
        member.extra.insert("mail_retired".into(), serde_json::Value::String(zygo_session.to_owned()));
        Ok(())
    })?;
    let Some((kind, native)) = identity else { return Ok(()) };
    let mail = store.dir().join("mail");
    // The first join may hold exclusive access because the mail root is absent.
    // There is then no unread mail to retain, and no parent for a retained directory.
    if !store::real_dir(&mail)? {
        return Ok(());
    }
    let retained = mail.join("retained");
    store::make_dir_in_place(&retained)?;
    // Unknown native identities are quarantined, never matched to a later name or pane.
    let id = native.unwrap_or_else(|| format!("\0launch:{zygo_session}"));
    let target = owner_path(&mail, kind, &id)?;
    store::make_dir_in_place(&target)?;
    move_unread(&mail.join(key).join("new"), &target, None, store.dir(), "mail_retire_after_move").context("retain unread mail")
}

/// Restore unread mail only to the same committed native conversation.
pub fn restore(store: &Store, key: &str, zygo_session: &str, kind: Agent, agent_session: &str) -> anyhow::Result<()> {
    if !valid_pane_key(key) || agent_session.is_empty() {
        bail!("invalid mailbox identity");
    }
    let _lock = lock_mail(store)?;
    let ws = store.read()?.ok_or_else(|| anyhow!("workspace missing"))?;
    if !active(&ws, key, zygo_session) || recipient(&ws, key) != Some((kind, agent_session.to_owned())) {
        return Ok(());
    }
    let mail = store.dir().join("mail");
    let retained = mail.join("retained");
    if !store::real_dir(&retained)? {
        return Ok(());
    }
    let source = owner_path(&mail, kind, agent_session)?;
    if !store::real_dir(&source)? {
        return Ok(());
    }
    store::make_maildir(&mail, key)?;
    let md = mail.join(key);
    move_unread(&source, &md.join("new"), Some(&md.join("cur")), store.dir(), "mail_restore_after_move").context("restore unread mail")?;
    fs::remove_dir(source)?;
    Ok(())
}
