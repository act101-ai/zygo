//! The files of the session folder that `zygo-work` shares with the core at the core's paths (D64): the work log
//! `work/`, the plan report and the lead edit files. In the component the code names them `session/<file>`, and each
//! one reaches the plugin through the host import `session-files`: the `session` root of the plugin is its own folder
//! `plugins-state/zygo-work` (PH§6.6), which holds none of them. On the build machine the code opens the files itself.

use std::io;
use std::path::Path;

use crate::bindings::zygo::host1_1_0::session_files;

/// The name of the session file `path` (`session/<file>`) for `session-files`.
pub fn file(path: &Path) -> io::Result<String> {
    let rel = path.strip_prefix("session").map_err(|_| io::Error::other(format!("{}: not a file of the session folder", path.display())))?;
    let parts: Vec<&str> = rel.iter().map(|p| p.to_str().unwrap_or("")).collect();
    Ok(parts.join("/"))
}

fn err(e: String) -> io::Error {
    io::Error::other(e)
}

/// At most `max` bytes of the session file `path` from `offset`, with the file's size; `None` when it does not exist.
pub fn read_at(path: &Path, offset: u64, max: u64) -> io::Result<Option<(u64, Vec<u8>)>> {
    Ok(session_files::read_at(&file(path)?, offset, max).map_err(err)?.map(|c| (c.size, c.bytes)))
}

/// The last `max` bytes of the session file `path`, with the file's size; `None` when it does not exist.
pub fn read_tail(path: &Path, max: u64) -> io::Result<Option<(u64, Vec<u8>)>> {
    Ok(session_files::read_tail(&file(path)?, max).map_err(err)?.map(|c| (c.size, c.bytes)))
}

/// The whole session file `path` (at most 16 MiB); a missing file is the error of kind `NotFound`, as `fs::read`.
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    match read_at(path, 0, 16 << 20)? {
        Some((_, bytes)) => Ok(bytes),
        None => Err(io::Error::from(io::ErrorKind::NotFound)),
    }
}

/// Replace the session file `path` in one rename.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    session_files::write(&file(path)?, bytes).map_err(err)
}

/// Append to the session file `path`.
pub fn append(path: &Path, bytes: &[u8]) -> io::Result<()> {
    session_files::append(&file(path)?, bytes).map_err(err)
}

/// Remove the session file `path`; a missing file is the error of kind `NotFound`, as `fs::remove_file`.
pub fn remove(path: &Path) -> io::Result<()> {
    match session_files::remove(&file(path)?).map_err(err)? {
        true => Ok(()),
        false => Err(io::Error::from(io::ErrorKind::NotFound)),
    }
}
