//! The read of `workspace.json` that the tool makes: today's checks of `zygo_workspace::state::Store::read` (AU29,
//! AU84) on the fields they check, in the root `workspace` (`<root>/<id>/workspace.json`).
//!
//! WASI has no `O_NOFOLLOW` and no `O_NONBLOCK`: a link or an entry that is not a regular file is refused by a check of
//! its metadata (no link followed) before the open, so a race that remains is inside the user's own state folder.

use std::fs;
use std::io::{ErrorKind, Read};
use std::path::Path;

use serde::Deserialize;

/// The version of `workspace.json` that this plugin knows (`zygo_workspace::state::VERSION`).
pub const VERSION: u32 = 1;
/// The largest `workspace.json` that reads (`STATE_FILE_MAX`).
const STATE_FILE_MAX: u64 = 1024 * 1024;
const STATE_FILE: &str = "workspace.json";
/// The longest workspace name (`identity::NAME_MAX`).
const NAME_MAX: usize = 32;

/// An error of the read; `Display` is today's text of `StateError`, with the host path of the state folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateError {
    Newer,
    Invalid { path: String, reason: String },
    Io(String),
    NotADirectory { path: String, link: bool },
    TooLarge { path: String },
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StateError::Newer => f.write_str("workspace state is from a newer zygo; run zygo update"),
            StateError::Invalid { path, reason } => write!(f, "{path}: {reason}"),
            StateError::Io(e) => f.write_str(e),
            StateError::NotADirectory { path, link: true } => write!(f, "{path}: state folder is a link"),
            StateError::NotADirectory { path, link: false } => write!(f, "{path}: state folder is not a folder"),
            StateError::TooLarge { path } => write!(f, "{path}: state file too large; it may be from a newer zygo, so zygo does not change it"),
        }
    }
}

/// One pane of `panes`: the field that the read checks.
#[derive(Debug, Deserialize)]
struct Pane {
    key: String,
}

/// The fields of `workspace.json` that the read needs or checks, in the order of `zygo_workspace::state::Workspace`
/// (serde names the first missing field of that order). A field this struct does not name is not checked here.
#[derive(Debug, Deserialize)]
#[allow(dead_code)] // `common_dir`, `main_root`, `loadout`, `phase_since`: required, as today, and not read
struct Workspace {
    version: u32,
    id: String,
    name: String,
    common_dir: String,
    main_root: String,
    tmux_session: String,
    loadout: String,
    phase: Phase,
    phase_since: u64,
    #[serde(default)]
    fresh_members: Vec<String>,
    #[serde(default)]
    panes: Vec<Pane>,
    #[serde(default)]
    members: std::collections::BTreeMap<String, serde_json::Value>,
}

/// The phase of a workspace (`zygo_workspace::state::Phase`).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Building,
    Up,
    Draining,
    Stopping,
    Down,
}

/// `^[0-9a-f]{16}$` on the whole string (AU84).
pub fn valid_ws_id(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// `^[a-z0-9-]{1,32}$` on the whole string (AU84).
pub fn valid_name(s: &str) -> bool {
    (1..=NAME_MAX).contains(&s.len()) && s.bytes().all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

/// `^zygo-[a-z0-9-]{1,32}$` on the whole string, and equal to `zygo-<name>` (AU84).
fn valid_tmux_session(s: &str, name: &str) -> bool {
    s.strip_prefix("zygo-").is_some_and(|rest| rest == name && valid_name(rest))
}

/// `k` and 8 characters of lower-case base32 (W§5).
fn valid_pane_key(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 9 && b[0] == b'k' && b[1..].iter().all(|c| matches!(c, b'a'..=b'z' | b'2'..=b'7'))
}

/// The checks of `validate` (`zygo_workspace::state`), in its order.
fn validate(ws: &Workspace, id: &str) -> Result<(), &'static str> {
    if ws.version != VERSION {
        Err("invalid version")
    } else if !valid_ws_id(&ws.id) || ws.id != id {
        Err("invalid id")
    } else if !valid_name(&ws.name) {
        Err("invalid name")
    } else if !valid_tmux_session(&ws.tmux_session, &ws.name) {
        Err("invalid tmux_session")
    } else if ws.panes.iter().any(|p| !valid_pane_key(&p.key))
        || ws.members.keys().any(|k| !valid_pane_key(k))
        || ws.fresh_members.iter().any(|k| !valid_pane_key(k))
    {
        Err("invalid pane key")
    } else {
        Ok(())
    }
}

/// The name of the workspace `id` from `<root>/<id>/workspace.json`, with no lock (a write replaces the file in one
/// rename): `Ok(None)` when no state exists. `host` is the host folder of `root`, for the paths in error texts.
pub fn read_name(root: &Path, host: &str, id: &str) -> Result<Option<String>, StateError> {
    let shown_dir = format!("{host}/{id}");
    let shown_file = format!("{shown_dir}/{STATE_FILE}");
    if !valid_ws_id(id) {
        return Err(StateError::Invalid { path: shown_file, reason: "invalid id".to_string() });
    }
    let dir = root.join(id);
    match fs::symlink_metadata(&dir) {
        Ok(m) if m.file_type().is_symlink() => return Err(StateError::NotADirectory { path: shown_dir, link: true }),
        Ok(m) if !m.is_dir() => return Err(StateError::NotADirectory { path: shown_dir, link: false }),
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(StateError::Io(e.to_string())),
    }
    let file = dir.join(STATE_FILE);
    match fs::symlink_metadata(&file) {
        Ok(m) if m.file_type().is_symlink() => {
            return Err(StateError::Invalid { path: shown_file, reason: "state file is a link".to_string() });
        }
        Ok(m) if !m.is_file() => {
            return Err(StateError::Invalid { path: shown_file, reason: "state file is not a regular file".to_string() });
        }
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(StateError::Io(e.to_string())),
    }
    let mut bytes = Vec::new();
    match fs::File::open(&file) {
        Ok(f) => {
            f.take(STATE_FILE_MAX + 1).read_to_end(&mut bytes).map_err(|e| StateError::Io(e.to_string()))?;
        }
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(StateError::Io(e.to_string())),
    }
    if bytes.len() as u64 > STATE_FILE_MAX {
        return Err(StateError::TooLarge { path: shown_file });
    }
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| StateError::Invalid { path: shown_file.clone(), reason: e.to_string() })?;
    // Before the typed parse: a newer form is never reported as invalid (AU29).
    if value.get("version").and_then(serde_json::Value::as_u64).is_some_and(|v| v > u64::from(VERSION)) {
        return Err(StateError::Newer);
    }
    let ws: Workspace = serde_json::from_value(value).map_err(|e| StateError::Invalid { path: shown_file.clone(), reason: e.to_string() })?;
    validate(&ws, id).map_err(|reason| StateError::Invalid { path: shown_file, reason: reason.to_string() })?;
    Ok(Some(ws.name))
}
