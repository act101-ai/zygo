//! The one file-lock guard (§4 C11): a lock that zygo takes ends by an unlock before its descriptor closes.
use std::fs::File;

pub use fs4::TryLockError;

/// The kind of lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Shared,
    Exclusive,
}

/// A locked file. Its drop unlocks, then closes (§4 C11): a close frees a `flock` only with the last descriptor of
/// the open file description, and a child that any thread starts holds a copy of each descriptor until its exec.
#[derive(Debug)]
pub struct FileLock {
    file: File,
}

/// A `try_lock` that did not lock: the file, not locked, and why.
#[derive(Debug)]
pub struct NotLocked {
    pub file: File,
    pub error: TryLockError,
}

impl FileLock {
    /// Waits for the lock of `file` (fs4 `lock` / `lock_shared`).
    pub fn lock(file: File, mode: Mode) -> std::io::Result<FileLock> {
        match mode {
            Mode::Shared => fs4::FileExt::lock_shared(&file)?,
            Mode::Exclusive => fs4::FileExt::lock(&file)?,
        }
        Ok(FileLock { file })
    }

    /// One try (fs4 `try_lock` / `try_lock_shared`).
    pub fn try_lock(file: File, mode: Mode) -> Result<FileLock, NotLocked> {
        let r = match mode {
            Mode::Shared => fs4::FileExt::try_lock_shared(&file),
            Mode::Exclusive => fs4::FileExt::try_lock(&file),
        };
        match r {
            Ok(()) => Ok(FileLock { file }),
            Err(error) => Err(NotLocked { file, error }),
        }
    }

    /// The locked file, for reads, writes and metadata.
    pub fn file(&self) -> &File {
        &self.file
    }
}

impl Drop for FileLock {
    /// Unlocks; then the field drop closes the file.
    fn drop(&mut self) {
        let _ = fs4::FileExt::unlock(&self.file);
    }
}
