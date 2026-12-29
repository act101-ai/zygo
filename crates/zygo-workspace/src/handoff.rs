//! Durable state for a session handoff.

use std::io;
use zygo_core::session_dir::SessionDir;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Attempt {
    old_id: String,
    nonce: String,
    last_confirmed_step: String,
    #[serde(default)]
    phase: String,
    #[serde(default)]
    manual_action: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Clear,
    Resume,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Sent,
    Manual,
}

#[cfg(unix)]
fn private(file: &std::fs::File) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 || metadata.mode() & 0o077 != 0 || metadata.uid() != unsafe { libc::geteuid() } {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid handoff attempt file"));
    }
    Ok(())
}

#[cfg(unix)]
fn lock(dir: &SessionDir) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    dir.check_handoff_dir()?;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(dir.root.join("handoff-attempt.lock"))?;
    private(&file)?;
    file.lock()?;
    Ok(file)
}

#[cfg(unix)]
fn load(dir: &SessionDir) -> io::Result<Option<Attempt>> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(dir.root.join("handoff-attempt.json"))
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    private(&file)?;
    let mut data = Vec::new();
    file.take(16385).read_to_end(&mut data)?;
    if data.len() > 16384 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "handoff attempt is too large"));
    }
    serde_json::from_slice(&data).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[cfg(unix)]
fn save(dir: &SessionDir, state: &Attempt) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let path = dir.root.join(format!(".handoff-attempt-{}", ulid::Ulid::generate()));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
        serde_json::to_writer(&mut file, state).map_err(io::Error::other)?;
        file.flush()?;
        file.sync_all()?;
        std::fs::rename(&path, dir.root.join("handoff-attempt.json"))?;
        std::fs::File::open(&dir.root)?.sync_all()
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
}

/// Return whether both clear key operations have been confirmed.
#[cfg(unix)]
pub fn sent_clear(dir: &SessionDir, old_id: &str, nonce: &str) -> io::Result<bool> {
    let _lock = lock(dir)?;
    Ok(load(dir)?
        .is_some_and(|state| !nonce.is_empty() && state.old_id == old_id && state.nonce == nonce && state.last_confirmed_step == "clear_enter"))
}

#[cfg(not(unix))]
pub fn sent_clear(_dir: &SessionDir, _old_id: &str, _nonce: &str) -> io::Result<bool> {
    Ok(false)
}

/// The public entry point remains fail-closed until production target verification is wired.
pub fn send(_dir: &SessionDir, _id: &str, _nonce: &str, _step: Step) -> Outcome {
    Outcome::Manual
}

/// Run the clear sequence with a caller-verified target and readiness check.
/// The caller must hold the mail wake and workspace operation locks throughout.
#[cfg(unix)]
pub fn send_with<M: crate::mux::Multiplexer>(
    dir: &SessionDir,
    id: &str,
    nonce: &str,
    mux: &M,
    target: &str,
    mut ready: impl FnMut() -> bool,
) -> Outcome {
    fn run<M: crate::mux::Multiplexer>(
        dir: &SessionDir,
        id: &str,
        nonce: &str,
        mux: &M,
        target: &str,
        ready: &mut impl FnMut() -> bool,
    ) -> io::Result<Outcome> {
        let _lock = lock(dir)?;
        if load(dir)?.is_some() || !zygo_core::handoff::claimed(dir, id, nonce)? || !ready() {
            return Ok(Outcome::Manual);
        }
        let mut state = Attempt {
            old_id: id.into(),
            nonce: nonce.into(),
            last_confirmed_step: "none".into(),
            phase: "attempting_text".into(),
            manual_action: format!(
                "Delivery may be ambiguous. Inspect the prompt and {} before continuing manually; do not retry keys.",
                dir.root.join("handoff.md").display()
            ),
        };
        save(dir, &state)?;
        if mux.send_keys_literal(target, "/clear").is_err() {
            return Ok(Outcome::Manual);
        }
        state.last_confirmed_step = "text".into();
        state.phase = "text".into();
        save(dir, &state)?;
        if !zygo_core::handoff::claimed(dir, id, nonce)? || !ready() {
            return Ok(Outcome::Manual);
        }
        state.phase = "attempting_enter".into();
        save(dir, &state)?;
        if mux.send_enter(target).is_err() {
            return Ok(Outcome::Manual);
        }
        state.last_confirmed_step = "clear_enter".into();
        state.phase = "clear_enter".into();
        save(dir, &state)?;
        Ok(Outcome::Sent)
    }
    run(dir, id, nonce, mux, target, &mut ready).unwrap_or(Outcome::Manual)
}
