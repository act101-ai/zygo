//! Private session handoff threshold and autonomous-input consent.

use std::fs::OpenOptions;
use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

use crate::session_dir::SessionDir;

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
