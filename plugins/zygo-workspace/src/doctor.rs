//! The doctor check `mail-twin` of the plugin (PH-23; FM§6.9, mail sync design S§7.5): the twin line of the workspace
//! of the mail verbs. The core prints the update line and the client lines of the session after it
//! (`crates/zygo/src/cmd/doctor.rs` `mail_twin`).

use std::ffi::OsStr;
use std::path::Path;

use crate::identity::{valid_ws_id, workspace_id};
use crate::state::Store;
use crate::up::{find_checkout, GIT_BOUND};
use crate::zcore::paths::Paths;

/// S§7.5 Twin: the line the CLI prints.
pub const TWIN_LINE: &str =
    "zygo: another workspace writes with this mail identity (copied state?); run zygo mail sync --new-identity here, and set another [mail] host";

/// The `last_error` value that the stopped pass writes (S§7.5).
const TWIN_CHECK: &str = "twin";

/// The most bytes of `state.json` that are read (the limit of the core reader).
const STATE_MAX: u64 = 1 << 20;

/// S§7.5: the twin line while the `state.json` `last_error` of the workspace of the mail verbs is the twin check. The
/// workspace is `ZYGO_WORKSPACE` (`zygo_workspace`), else the checkout of the current folder `cwd`; a workspace with
/// no state file gives no line, as no workspace does. A `state.json` that is missing, is not a regular file (a link
/// is not followed) or does not parse gives no line, so `zygo doctor` still never fails (§8.2). No git but the
/// checkout lookup, no lock.
pub fn twin_lines(paths: &Paths, cwd: Result<&Path, &std::io::Error>, zygo_workspace: Option<&OsStr>) -> Vec<String> {
    let id = match zygo_workspace {
        Some(v) => match v.to_str().filter(|s| valid_ws_id(s)) {
            Some(id) => id.to_string(),
            None => return Vec::new(),
        },
        None => {
            let Ok(cwd) = cwd else { return Vec::new() };
            match find_checkout(cwd, GIT_BOUND, &paths.workspace_cache_dir()) {
                Ok((co, _, _)) => workspace_id(&co.common_dir),
                Err(_) => return Vec::new(),
            }
        }
    };
    let real = std::fs::symlink_metadata(paths.workspaces_dir().join(&id)).is_ok_and(|m| m.is_dir());
    if !real || !matches!(Store::open(paths, &id).read(), Ok(Some(_))) {
        return Vec::new();
    }
    let state = paths.workspaces_dir().join(&id).join("mail").join("sync").join("state.json");
    (last_error(&state).as_deref() == Some(TWIN_CHECK)).then(|| TWIN_LINE.to_string()).into_iter().collect()
}

/// The `last_error` of `state.json` at `path`; `None` for a file that is missing, is not a regular file, is larger
/// than [`STATE_MAX`] or does not parse.
fn last_error(path: &Path) -> Option<String> {
    let m = std::fs::symlink_metadata(path).ok()?;
    if !m.is_file() || m.len() > STATE_MAX {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    v.get("last_error")?.as_str().map(str::to_string)
}
