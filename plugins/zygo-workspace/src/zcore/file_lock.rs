//! The one file-lock guard (§4 C11): a lock that zygo takes ends by an unlock before its descriptor closes. On the
//! build machine it is the core's fs4 lock (`crates/zygo-core/src/file_lock.rs`); in the component it is the host's
//! OS lock of the same file (`lock.acquire`, D47), taken by path.
use std::fs::File;

/// The kind of lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Shared,
    Exclusive,
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::fs::File;

    pub use fs4::TryLockError;

    use super::Mode;

    /// A locked file. Its drop unlocks, then closes.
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
}

/// A lock that the host holds (`lock.held`) and the same file opened for reads and writes. Its drop unlocks.
#[cfg(target_arch = "wasm32")]
pub struct FileLock {
    file: File,
    _held: crate::bindings::zygo::host1_1_0::lock::Held,
}

#[cfg(target_arch = "wasm32")]
impl std::fmt::Debug for FileLock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FileLock")
    }
}

#[cfg(target_arch = "wasm32")]
impl FileLock {
    /// `lock.acquire` of `path` (a file in a root, named by its host path): waits at most `wait_ms`; `Ok(None)` when
    /// another holder kept it for the whole wait. The host checks that the locked file is still at `path` (the
    /// check of `lock_is_at`); a folder that does not exist is `NotFound`.
    pub fn acquire(path: &std::path::Path, mode: Mode, wait_ms: u32) -> std::io::Result<Option<FileLock>> {
        use crate::bindings::zygo::host1_1_0::lock;
        let m = match mode {
            Mode::Shared => lock::Mode::Shared,
            Mode::Exclusive => lock::Mode::Exclusive,
        };
        match lock::acquire(&path.to_string_lossy(), m, wait_ms) {
            Ok(Some(held)) => {
                let file = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
                Ok(Some(FileLock { file, _held: held }))
            }
            Ok(None) => Ok(None),
            Err(e) if e.starts_with("not found:") => Err(std::io::Error::new(std::io::ErrorKind::NotFound, e)),
            Err(e) => Err(std::io::Error::other(e)),
        }
    }

    /// The locked file, for reads, writes and metadata.
    pub fn file(&self) -> &File {
        &self.file
    }
}

#[allow(dead_code)]
fn unused(_: File) {}
