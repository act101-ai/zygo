//! The files of the member's own session folder that the workspace hook shares with the core at the core's paths (D64):
//! `activity.json` and its lock, `view.json`, the mail id files and `session.log`. On the build machine the code opens
//! `<session folder>/<name>` itself. In the component each one reaches the plugin through the host import
//! `session-files`, which gives the files of the calling session only: the `session` root of the plugin is its own
//! folder `plugins-state/zygo-workspace` (PH§6.6), so the session folder of `ZYGO_SESSION_DIR` is not a WASI folder.

use std::path::Path;

use crate::zcore::session_dir::SessionDir;

/// The bytes of the file `name` of the session folder `dir`; `None` when it does not exist. A link or a file that is not
/// a regular file is refused (D2; FIX-22).
pub fn read(dir: &SessionDir, name: &str) -> anyhow::Result<Option<Vec<u8>>> {
    #[cfg(target_arch = "wasm32")]
    {
        use crate::bindings::zygo::host1_1_0::session_files;
        let shown = dir.root.join(name);
        session_files::read_at(name, 0, 16 << 20).map(|c| c.map(|c| c.bytes)).map_err(|e| anyhow::anyhow!("{}: {e}", shown.display()))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::hook::read_session_file(&dir.root.join(name))
    }
}

/// Replace the file `name` of the session folder `dir` in one rename.
pub fn write(dir: &SessionDir, name: &str, bytes: &[u8]) -> anyhow::Result<()> {
    #[cfg(target_arch = "wasm32")]
    {
        use crate::bindings::zygo::host1_1_0::session_files;
        session_files::write(name, bytes).map_err(|e| anyhow::anyhow!("{}: {e}", dir.root.join(name).display()))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::zcore::session_dir::write_atomic(&dir.root.join(name), bytes)
    }
}

/// Remove the file `name` of the session folder `dir`; a missing file is the error of kind `NotFound`.
pub fn remove(dir: &SessionDir, name: &str) -> std::io::Result<()> {
    #[cfg(target_arch = "wasm32")]
    {
        use crate::bindings::zygo::host1_1_0::session_files;
        let _ = dir;
        match session_files::remove(name).map_err(std::io::Error::other)? {
            true => Ok(()),
            false => Err(std::io::Error::from(std::io::ErrorKind::NotFound)),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::remove_file(dir.root.join(name))
    }
}

/// True when the entry at `path` is a regular file, no link followed (in the component `probe.stat`: the session folder
/// is not a WASI folder).
pub fn is_file(path: &Path) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        use crate::bindings::zygo::host1_1_0::probe;
        probe::stat(&path.to_string_lossy(), false).is_some_and(|m| m.kind == probe::Kind::File)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
    }
}
