//! Private session handoff threshold and autonomous-input consent.

use std::fs::OpenOptions;
use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

use crate::session_dir::SessionDir;

/// The configuration key for the handoff threshold.
pub const KEY: &str = crate::module::tools::HANDOFF;
/// The hook event for handoff tool calls.
pub const EVENT: &str = crate::module::tools::HANDOFF;

#[derive(Default, Deserialize, Serialize)]
struct State {
    launch_threshold: Option<u64>,
    consent: bool,
}

fn read(dir: &SessionDir) -> io::Result<State> {
    dir.check_handoff_dir()?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    let file = match options.open(dir.root.join("handoff-state.json")) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(State::default()),
        Err(e) => return Err(e),
    };
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid handoff state"));
    }
    let mut data = Vec::new();
    file.take(4097).read_to_end(&mut data)?;
    if data.len() > 4096 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "handoff state is too large"));
    }
    serde_json::from_slice(&data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Read the main conversation identifier recorded by the startup hook.
pub fn current(dir: &SessionDir) -> io::Result<Option<String>> {
    dir.handoff_main()
}

/// Read the selected threshold. Missing and explicit off both return None.
pub fn threshold(dir: &SessionDir) -> io::Result<Option<u64>> {
    Ok(read(dir)?.launch_threshold)
}

/// Set the threshold without granting autonomous input consent.
pub fn set_threshold(dir: &SessionDir, count: Option<u64>) -> io::Result<()> {
    publish(dir, count, false)
}

/// Read the current pane's autonomous-input consent.
pub fn consent(dir: &SessionDir) -> io::Result<bool> {
    let state = read(dir)?;
    Ok(state.consent && state.launch_threshold.is_some_and(|count| count > 0))
}

/// Publish the threshold and consent together before starting the child.
pub fn publish(dir: &SessionDir, count: Option<u64>, consent: bool) -> io::Result<()> {
    if count == Some(0) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "handoff threshold must be positive"));
    }
    dir.check_handoff_dir()?;
    let state = State { launch_threshold: count, consent: consent && count.is_some() };
    let mut file = tempfile::NamedTempFile::new_in(&dir.root)?;
    serde_json::to_writer(&mut file, &state).map_err(io::Error::other)?;
    file.flush()?;
    file.as_file().sync_all()?;
    file.persist(dir.root.join("handoff-state.json")).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(unix)]
mod transfer {
    use super::*;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

    const SECTIONS: &[&str] = &[
        "goal",
        "done",
        "constraints",
        "permissions",
        "decisions",
        "assumptions",
        "repository",
        "branch",
        "changes",
        "checks",
        "duties",
        "blockers",
        "questions",
        "next_action",
        "graph_reentry",
    ];

    #[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
    struct Identity {
        device: u64,
        inode: u64,
        size: u64,
        modified: i64,
        modified_ns: i64,
        changed: i64,
        changed_ns: i64,
    }

    #[derive(Deserialize, Serialize)]
    struct Transfer {
        file_identity: Identity,
        session_id: String,
        writer_nonce: String,
        one_use_nonce: String,
        phase: String,
        #[serde(default)]
        successor_id: String,
    }

    fn private(metadata: &std::fs::Metadata) -> bool {
        metadata.is_file() && metadata.nlink() == 1 && metadata.mode() & 0o077 == 0 && metadata.uid() == unsafe { libc::geteuid() }
    }

    fn lock(dir: &SessionDir) -> io::Result<std::fs::File> {
        dir.check_handoff_dir()?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(dir.root.join("handoff-transfer.lock"))?;
        if !private(&file.metadata()?) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid handoff lock"));
        }
        file.lock()?;
        Ok(file)
    }

    fn load(dir: &SessionDir) -> io::Result<Option<Transfer>> {
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(dir.root.join("handoff-transfer.json"))
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        if !private(&file.metadata()?) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid handoff transfer"));
        }
        let mut data = Vec::new();
        file.take(16385).read_to_end(&mut data)?;
        if data.len() > 16384 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "handoff transfer is too large"));
        }
        serde_json::from_slice(&data).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    fn save(dir: &SessionDir, state: &Transfer) -> io::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(&dir.root)?;
        serde_json::to_writer(&mut file, state).map_err(io::Error::other)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(dir.root.join("handoff-transfer.json")).map_err(|e| e.error)?;
        Ok(())
    }

    fn identity(metadata: &std::fs::Metadata) -> Identity {
        Identity {
            device: metadata.dev(),
            inode: metadata.ino(),
            size: metadata.len(),
            modified: metadata.mtime(),
            modified_ns: metadata.mtime_nsec(),
            changed: metadata.ctime(),
            changed_ns: metadata.ctime_nsec(),
        }
    }

    fn identity_at(path: &std::path::Path, id: &str, nonce: &str) -> io::Result<Option<Identity>> {
        let file = match OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC).open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(libc::ELOOP) => return Ok(None),
            Err(e) => return Err(e),
        };
        let metadata = file.metadata()?;
        if !private(&metadata) || metadata.len() > 1024 * 1024 {
            return Ok(None);
        }
        let before = identity(&metadata);
        let mut data = String::new();
        (&file).take(1024 * 1024 + 1).read_to_string(&mut data)?;
        if identity(&file.metadata()?) != before {
            return Ok(None);
        }
        let prefix = format!("# Session handoff\n\nsession_id: {id}\n\nnonce: {nonce}\n\n");
        let Some(mut rest) = data.strip_prefix(&prefix) else { return Ok(None) };
        for (i, section) in SECTIONS.iter().enumerate() {
            let heading = format!("## {section}\n\n");
            let Some(body) = rest.strip_prefix(&heading) else { return Ok(None) };
            if let Some(next) = SECTIONS.get(i + 1) {
                let delimiter = format!("\n\n## {next}\n\n");
                let Some((text, remaining)) = body.split_once(&delimiter) else { return Ok(None) };
                if text.trim().is_empty() {
                    return Ok(None);
                }
                rest = &body[text.len() + 2..];
                let _ = remaining;
            } else if body.trim().is_empty() {
                return Ok(None);
            }
        }
        Ok(Some(before))
    }

    fn file_identity(dir: &SessionDir, id: &str, nonce: &str) -> io::Result<Option<Identity>> {
        identity_at(&dir.root.join("handoff.md"), id, nonce)
    }

    pub fn publish_file(dir: &SessionDir, id: &str, nonce: &str, tmp: tempfile::NamedTempFile) -> io::Result<()> {
        let _lock = lock(dir)?;
        if current(dir)?.as_deref() != Some(id) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "conversation changed"));
        }
        if load(dir)?.is_some_and(|s| s.session_id == id && matches!(s.phase.as_str(), "pending" | "stopped" | "confirmed")) {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "handoff already pending or claimed"));
        }
        if identity_at(tmp.path(), id, nonce)?.is_none() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid handoff file"));
        }
        tmp.persist(dir.root.join("handoff.md")).map_err(|e| e.error)?;
        let file_identity = file_identity(dir, id, nonce)?.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid handoff file"))?;
        save(
            dir,
            &Transfer {
                file_identity,
                session_id: id.into(),
                writer_nonce: nonce.into(),
                one_use_nonce: String::new(),
                phase: "published".into(),
                successor_id: String::new(),
            },
        )
    }

    pub fn prepared(dir: &SessionDir, id: &str) -> io::Result<bool> {
        let _lock = lock(dir)?;
        let Some(state) = load(dir)? else { return Ok(false) };
        Ok(state.session_id == id && file_identity(dir, id, &state.writer_nonce)?.as_ref() == Some(&state.file_identity))
    }

    pub fn authorize(dir: &SessionDir, id: &str, writer_nonce: &str) -> io::Result<Option<String>> {
        let _lock = lock(dir)?;
        if current(dir)?.as_deref() != Some(id) || !consent(dir)? || id.contains('\n') || writer_nonce.contains('\n') || writer_nonce.is_empty() {
            return Ok(None);
        }
        let Some(previous) = load(dir)? else { return Ok(None) };
        if previous.phase != "published" || previous.session_id != id || previous.writer_nonce != writer_nonce {
            return Ok(None);
        }
        let Some(file_identity) = file_identity(dir, id, writer_nonce)? else { return Ok(None) };
        if previous.file_identity != file_identity {
            return Ok(None);
        }
        let code = ulid::Ulid::generate().to_string();
        save(
            dir,
            &Transfer {
                file_identity,
                session_id: id.to_owned(),
                writer_nonce: writer_nonce.to_owned(),
                one_use_nonce: code.clone(),
                phase: "authorized".into(),
                successor_id: String::new(),
            },
        )?;
        Ok(Some(code))
    }

    pub fn request(dir: &SessionDir, id: &str, nonce: &str) -> io::Result<&'static str> {
        let _lock = lock(dir)?;
        if current(dir)?.as_deref() != Some(id) || !consent(dir)? {
            return Ok("manual");
        }
        let Some(mut state) = load(dir)? else { return Ok("manual") };
        if state.session_id != id || state.one_use_nonce != nonce {
            return Ok("manual");
        }
        if state.phase != "authorized" {
            return Ok("rejected");
        }
        if file_identity(dir, id, &state.writer_nonce)?.as_ref() != Some(&state.file_identity) {
            state.phase = "rejected".into();
            save(dir, &state)?;
            return Ok("rejected");
        }
        state.phase = "pending".into();
        save(dir, &state)?;
        Ok("pending")
    }

    pub fn claimed(dir: &SessionDir, id: &str, nonce: &str) -> io::Result<bool> {
        let _lock = lock(dir)?;
        if current(dir)?.as_deref() != Some(id) || !consent(dir)? || nonce.is_empty() {
            return Ok(false);
        }
        let Some(state) = load(dir)? else { return Ok(false) };
        Ok(state.phase == "stopped"
            && state.session_id == id
            && state.writer_nonce == nonce
            && file_identity(dir, id, &state.writer_nonce)?.as_ref() == Some(&state.file_identity))
    }

    fn snapshot_path(dir: &SessionDir, state: &Transfer) -> io::Result<std::path::PathBuf> {
        let generation =
            ulid::Ulid::from_string(&state.one_use_nonce).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid handoff generation"))?;
        Ok(dir.root.join(format!("handoff.md.{generation}")))
    }

    fn freeze(dir: &SessionDir, state: &Transfer) -> io::Result<Identity> {
        let source =
            OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC).open(dir.root.join("handoff.md"))?;
        if !private(&source.metadata()?) || identity(&source.metadata()?) != state.file_identity {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "handoff changed"));
        }
        let mut snapshot = tempfile::NamedTempFile::new_in(&dir.root)?;
        io::copy(&mut (&source).take(1024 * 1024 + 1), &mut snapshot)?;
        if identity(&source.metadata()?) != state.file_identity
            || file_identity(dir, &state.session_id, &state.writer_nonce)?.as_ref() != Some(&state.file_identity)
        {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "handoff changed"));
        }
        snapshot.flush()?;
        snapshot.as_file().sync_all()?;
        let path = snapshot_path(dir, state)?;
        snapshot.persist_noclobber(&path).map_err(|e| e.error)?;
        identity_at(&path, &state.session_id, &state.writer_nonce)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid handoff snapshot"))
    }

    /// Confirm the successor while the caller holds the workspace attempt lock.
    pub fn confirm(dir: &SessionDir, old_id: &str, nonce: &str, new_id: &str) -> io::Result<Option<String>> {
        let _lock = lock(dir)?;
        if old_id.is_empty() || nonce.is_empty() || new_id.is_empty() || old_id == new_id || new_id.contains('\n') || !consent(dir)? {
            return Ok(None);
        }
        let Some(mut state) = load(dir)? else { return Ok(None) };
        if current(dir)?.as_deref() != Some(old_id) {
            return Ok(None);
        }
        if state.phase != "stopped"
            || state.session_id != old_id
            || state.writer_nonce != nonce
            || file_identity(dir, old_id, nonce)?.as_ref() != Some(&state.file_identity)
        {
            return Ok(None);
        }
        state.file_identity = freeze(dir, &state)?;
        state.phase = "confirmed".into();
        state.successor_id = new_id.into();
        save(dir, &state)?;
        Ok(Some(state.writer_nonce))
    }

    /// Find the private snapshot for the just-confirmed successor.
    pub fn confirmed_snapshot(dir: &SessionDir, id: &str) -> io::Result<Option<std::path::PathBuf>> {
        let _lock = lock(dir)?;
        let Some(state) = load(dir)? else { return Ok(None) };
        if state.phase != "confirmed" || state.successor_id != id || !consent(dir)? {
            return Ok(None);
        }
        let path = snapshot_path(dir, &state)?;
        if identity_at(&path, &state.session_id, &state.writer_nonce)?.as_ref() != Some(&state.file_identity) {
            return Ok(None);
        }
        Ok(Some(path))
    }

    /// Read the confirmed successor without consuming it.
    pub fn confirmed(dir: &SessionDir, id: &str) -> io::Result<Option<String>> {
        let _lock = lock(dir)?;
        let Some(state) = load(dir)? else { return Ok(None) };
        if !id.is_empty()
            && state.phase == "confirmed"
            && state.successor_id == id
            && current(dir)?.as_deref() == Some(id)
            && consent(dir)?
            && identity_at(&snapshot_path(dir, &state)?, &state.session_id, &state.writer_nonce)?.as_ref() == Some(&state.file_identity)
        {
            return Ok(Some(state.writer_nonce));
        }
        Ok(None)
    }

    pub fn stopped(dir: &SessionDir, id: &str) -> io::Result<Option<String>> {
        let _lock = lock(dir)?;
        if current(dir)?.as_deref() != Some(id) || !consent(dir)? {
            return Ok(None);
        }
        let Some(mut state) = load(dir)? else { return Ok(None) };
        if state.session_id != id || state.phase != "pending" || file_identity(dir, id, &state.writer_nonce)?.as_ref() != Some(&state.file_identity) {
            return Ok(None);
        }
        state.phase = "stopped".into();
        save(dir, &state)?;
        Ok(Some(state.writer_nonce))
    }
}

/// Authorize one tool call for a verified main conversation.
#[cfg(unix)]
pub use transfer::{authorize, claimed, confirm, confirmed, confirmed_snapshot, prepared, publish_file, request, stopped};

#[cfg(not(unix))]
pub fn confirm(_: &SessionDir, _: &str, _: &str, _: &str) -> io::Result<Option<String>> {
    Ok(None)
}
#[cfg(not(unix))]
pub fn confirmed(_: &SessionDir, _: &str) -> io::Result<Option<String>> {
    Ok(None)
}
#[cfg(not(unix))]
pub fn confirmed_snapshot(_: &SessionDir, _: &str) -> io::Result<Option<std::path::PathBuf>> {
    Ok(None)
}

#[cfg(not(unix))]
pub fn publish_file(dir: &SessionDir, _: &str, _: &str, tmp: tempfile::NamedTempFile) -> io::Result<()> {
    tmp.persist(dir.root.join("handoff.md")).map_err(|e| e.error)?;
    Ok(())
}
#[cfg(not(unix))]
pub fn prepared(_: &SessionDir, _: &str) -> io::Result<bool> {
    Ok(false)
}

/// Platforms without verified private file identity use manual handoff.
#[cfg(not(unix))]
pub fn authorize(_: &SessionDir, _: &str, _: &str) -> io::Result<Option<String>> {
    Ok(None)
}
/// Platforms without verified private file identity use manual handoff.
#[cfg(not(unix))]
pub fn request(_: &SessionDir, _: &str, _: &str) -> io::Result<&'static str> {
    Ok("manual")
}
/// Platforms without verified private file identity cannot validate a claim.
#[cfg(not(unix))]
pub fn claimed(_: &SessionDir, _: &str, _: &str) -> io::Result<bool> {
    Ok(false)
}
/// Platforms without verified private file identity cannot claim a transfer.
#[cfg(not(unix))]
pub fn stopped(_: &SessionDir, _: &str) -> io::Result<Option<String>> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_and_consent_are_published_together() {
        let temp = tempfile::tempdir().unwrap();
        let dir = SessionDir::new(temp.path().join("session"));
        dir.create().unwrap();
        assert_eq!(threshold(&dir).unwrap(), None);
        assert!(!consent(&dir).unwrap());
        publish(&dir, Some(42), true).unwrap();
        assert_eq!(threshold(&dir).unwrap(), Some(42));
        assert!(consent(&dir).unwrap());
        set_threshold(&dir, None).unwrap();
        assert_eq!(threshold(&dir).unwrap(), None);
        assert!(!consent(&dir).unwrap());
        assert!(set_threshold(&dir, Some(0)).is_err());
    }
}
