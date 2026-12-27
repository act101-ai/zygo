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
        let read_target = read.map(|dir| dir.join(&name));
        if let Some(path) = read_target.as_ref().filter(|path| path.exists()) {
            if fs::read(entry.path())? != fs::read(path)? {
                bail!("mail collision at {}", path.display());
            }
        } else {
            match fs::hard_link(entry.path(), &target) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    if fs::read(entry.path())? != fs::read(&target)? {
                        bail!("mail collision at {}", target.display());
                    }
                }
                Err(e) => return Err(e.into()),
            }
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

/// Transfer legacy unread mail while the caller holds the exclusive mail lock.
pub fn transfer_legacy_locked(
    store: &Store,
    sources: &[String],
    key: &str,
    zygo_session: &str,
    kind: Agent,
    agent_session: &str,
) -> anyhow::Result<()> {
    if !valid_pane_key(key) || agent_session.is_empty() || sources.iter().any(|source| !valid_pane_key(source) || source == key) {
        bail!("invalid mailbox identity");
    }
    let ws = store.read()?.ok_or_else(|| anyhow!("workspace missing"))?;
    if !active(&ws, key, zygo_session) || recipient(&ws, key) != Some((kind, agent_session.to_owned())) {
        return Ok(());
    }
    let mail = store.dir().join("mail");
    if !store::real_dir(&mail)? {
        return Ok(());
    }
    for source in sources {
        let parent = mail.join(source);
        if store::real_dir(&parent)? {
            store::real_dir(&parent.join("new"))?;
        }
    }
    store::make_maildir(&mail, key)?;
    let destination = mail.join(key);
    let mut names = std::collections::HashMap::new();
    for source in sources {
        let parent = mail.join(source);
        if !store::real_dir(&parent)? || !store::real_dir(&parent.join("new"))? {
            continue;
        }
        for entry in fs::read_dir(parent.join("new"))? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let name = entry.file_name();
            let path = entry.path();
            for existing in [names.get(&name).cloned(), Some(destination.join("new").join(&name)), Some(destination.join("cur").join(&name))]
                .into_iter()
                .flatten()
            {
                match fs::symlink_metadata(&existing) {
                    Ok(metadata) if metadata.is_file() && fs::read(&path)? == fs::read(&existing)? => {}
                    Ok(_) => bail!("mail collision at {}", existing.display()),
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
            }
            names.insert(name, path);
        }
    }
    for source in sources {
        let parent = mail.join(source);
        if store::real_dir(&parent)? {
            move_unread(&parent.join("new"), &destination.join("new"), Some(&destination.join("cur")), store.dir(), "mail_restore_after_move")?;
        }
    }
    Ok(())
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
