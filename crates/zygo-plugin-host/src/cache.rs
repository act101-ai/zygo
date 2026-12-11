//! The precompiled cache (PH§6.2): the machine code of each plugin in `~/.cache/zygo/plugins/<digest>-<engine>.cwasm`.
//! A hook process loads the file in place of a compile. A missing, mismatched or bad file is compiled again (PH§13).
//!
//! A file is trusted only when its name holds the verified digest and this engine, and only the user can write the
//! file and its folder (PH§6.16). A file that is not trusted is not read; the plugin is compiled in memory.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use wasmtime::component::Component;

use crate::host::Host;
use crate::manifest::PluginSource;

/// The wasmtime version of the engine. The test `the_file_name_holds_the_digest_the_wasmtime_version_and_the_target`
/// compares it with `Cargo.lock`, so an engine update changes the file names (PH§13).
const WASMTIME_VERSION: &str = "51.0.0";

/// The engine part of a file name: the wasmtime version and the target, for example `wasmtime51.0.0-x86_64-linux`.
pub fn engine_name() -> String {
    format!("wasmtime{WASMTIME_VERSION}-{}-{}", std::env::consts::ARCH, std::env::consts::OS)
}

/// The file name of the precompiled module of a plugin: `<digest>-<engine>.cwasm`.
pub fn file_name(digest: &str) -> String {
    format!("{digest}-{}.cwasm", engine_name())
}

/// A digest names a file only when it is a plain token: ASCII letters and digits, as the hex SHA-256 of the plugin
/// store. No separator, no `-` (the name stays one digest and one engine), no empty text.
fn names_a_file(digest: &str) -> bool {
    !digest.is_empty() && digest.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// What the cache did, for the tests and the doctor: the cache shows "used" by these counts, not by time (PH-C5).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    /// A precompiled file was loaded.
    pub hits: u32,
    /// A plugin was compiled from its `.wasm`.
    pub compiles: u32,
    /// A precompiled file was written.
    pub writes: u32,
    /// A file with the right name did not load (corrupt, or from another engine build).
    pub bad: u32,
    /// The folder or the file can be written by another user: not read, not written.
    pub untrusted: u32,
}

/// The check of a plugin's bytes before a compile (PH-7): the session's check of the store copy against the store
/// manifest. An error stops the compile, so no precompiled file is written for bytes that did not pass.
pub type Verify = Box<dyn Fn(&PluginSource) -> anyhow::Result<()> + Send + Sync>;

/// The precompiled cache in one folder, `~/.cache/zygo/plugins/` in a session.
pub struct Cache {
    dir: PathBuf,
    counts: Mutex<Counts>,
    verify: Option<Verify>,
}

impl Cache {
    pub fn new(dir: &Path) -> Cache {
        Cache { dir: dir.to_path_buf(), counts: Mutex::new(Counts::default()), verify: None }
    }

    /// The cache with the check `verify` before each compile (PH-7).
    pub fn with_verify(mut self, verify: Verify) -> Cache {
        self.verify = Some(verify);
        self
    }

    /// The counts since this cache was made.
    pub fn counts(&self) -> Counts {
        *self.counts.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn count(&self, f: impl FnOnce(&mut Counts)) {
        f(&mut self.counts.lock().unwrap_or_else(|e| e.into_inner()));
    }

    /// True when a precompiled file for `src` exists and passes trust checks (owned by user, not group/world writable).
    pub fn is_trusted(&self, src: &PluginSource) -> bool {
        self.path(src).is_ok_and(|p| matches!(self.trust(&p), Trust::Trusted))
    }

    /// Remove stale `.cwasm` files (not matching `keep_digests` for the current engine) and leftover `.tmp` files.
    /// Returns `(removed_files, reclaimed_bytes)`. Untrusted cache directories are left untouched.
    pub fn prune(&self, keep_digests: &std::collections::HashSet<String>) -> (usize, u64) {
        if !self.dir.exists() || dir_untrusted(&self.dir).is_some() {
            return (0, 0);
        }
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return (0, 0);
        };
        let suffix = format!("-{}.cwasm", engine_name());
        let mut removed = 0usize;
        let mut bytes = 0u64;
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = entry.file_name().into_string().ok() else { continue };
            let stale_tmp = name.starts_with('.') && name.ends_with(".tmp");
            let stale_cwasm = if name.ends_with(".cwasm") {
                match name.strip_suffix(&suffix) {
                    Some(digest) => !keep_digests.contains(digest),
                    None => true, // old engine version or arch/os
                }
            } else {
                false
            };
            if !stale_tmp && !stale_cwasm {
                continue;
            }
            let size = fs::symlink_metadata(&path).map(|m| m.len()).unwrap_or(0);
            if fs::remove_file(&path).is_ok() {
                removed += 1;
                bytes = bytes.saturating_add(size);
            }
        }
        (removed, bytes)
    }

    /// Compile a plugin and write its precompiled file (the first launch after a sync). The folder is made with
    /// mode 0700 when it is missing. Refused: a digest that names no file, a folder that another user can write.
    pub fn precompile(&self, host: &Host, src: &PluginSource) -> anyhow::Result<PathBuf> {
        let path = self.path(src)?;
        self.prepare_dir()?;
        let component = self.compile(host, src)?;
        self.write(&path, &component)?;
        Ok(path)
    }

    /// The component of a plugin: from its precompiled file when the file is trusted and loads; else compiled, and
    /// written when the folder is trusted.
    pub(crate) fn component(&self, host: &Host, src: &PluginSource) -> anyhow::Result<Component> {
        let Ok(path) = self.path(src) else {
            return self.compile(host, src);
        };
        match self.trust(&path) {
            Trust::Missing => {}
            Trust::Untrusted(what) => {
                self.count(|c| c.untrusted += 1);
                host.log().line(&format!("plugin {}: precompiled file {}: {what}; compiled in memory", src.label(), path.display()));
                return self.compile(host, src);
            }
            Trust::Trusted => {
                // SAFETY: the file is trusted machine code: its name holds the verified digest and this engine, and
                // only the user can write it and its folder (PH§6.16). wasmtime checks its engine section before use.
                match unsafe { Component::deserialize_file(host.engine(), &path) } {
                    Ok(component) => {
                        self.count(|c| c.hits += 1);
                        return Ok(component);
                    }
                    Err(e) => {
                        self.count(|c| c.bad += 1);
                        host.log().line(&format!("plugin {}: precompiled file {} does not load: {e}; compiled again", src.label(), path.display()));
                    }
                }
            }
        }
        let component = self.compile(host, src)?;
        if let Err(e) = self.prepare_dir().and_then(|()| self.write(&path, &component)) {
            host.log().line(&format!("plugin {}: precompiled file {} not written: {e:#}", src.label(), path.display()));
        }
        Ok(component)
    }

    fn path(&self, src: &PluginSource) -> anyhow::Result<PathBuf> {
        if !names_a_file(&src.digest) {
            anyhow::bail!("plugin {}: digest {:?} names no precompiled file", src.label(), src.digest);
        }
        Ok(self.dir.join(file_name(&src.digest)))
    }

    fn compile(&self, host: &Host, src: &PluginSource) -> anyhow::Result<Component> {
        if let Some(verify) = &self.verify {
            verify(src)?;
        }
        self.count(|c| c.compiles += 1);
        Component::new(host.engine(), &src.wasm).map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// Make the folder (mode 0700) when it is missing; refuse a folder that another user can write.
    fn prepare_dir(&self) -> anyhow::Result<()> {
        if !self.dir.exists() {
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.create(&self.dir)?;
        }
        if let Some(what) = dir_untrusted(&self.dir) {
            anyhow::bail!("precompiled cache {}: {what}", self.dir.display());
        }
        Ok(())
    }

    /// Write the file through a temporary file in the same folder and a rename: a write that stops partway leaves
    /// no file under the final name, and the temporary file is removed.
    fn write(&self, path: &Path, component: &Component) -> anyhow::Result<()> {
        let bytes = component.serialize().map_err(|e| anyhow::anyhow!("{e}"))?;
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("plugin.cwasm");
        // A unique name per write: two threads of one process that write the same file do not share a temporary file.
        let tmp = self.dir.join(format!(".{name}.{}.{}.tmp", std::process::id(), zygo_core::ids::ulid()));
        let _ = fs::remove_file(&tmp);
        let result = (|| -> anyhow::Result<()> {
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.open(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            fs::rename(&tmp, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        } else {
            self.count(|c| c.writes += 1);
        }
        result
    }

    fn trust(&self, path: &Path) -> Trust {
        if !self.dir.exists() {
            return Trust::Missing;
        }
        if let Some(what) = dir_untrusted(&self.dir) {
            return Trust::Untrusted(what);
        }
        match fs::symlink_metadata(path) {
            Err(_) => Trust::Missing,
            Ok(meta) => match file_untrusted(&self.dir, &meta) {
                Some(what) => Trust::Untrusted(what),
                None => Trust::Trusted,
            },
        }
    }
}

enum Trust {
    Missing,
    Trusted,
    Untrusted(&'static str),
}

/// The effective user of this process: the owner that the folder and its files must have (PH§6.16, PH-2).
#[cfg(unix)]
fn me() -> u32 {
    // SAFETY: `geteuid` has no side effect and cannot fail.
    unsafe { libc::geteuid() }
}

/// Why a folder is not trusted, if it is not: it is not a folder, another user owns it, or its group or others can
/// write it.
#[cfg(unix)]
fn dir_untrusted(dir: &Path) -> Option<&'static str> {
    use std::os::unix::fs::MetadataExt;
    match fs::metadata(dir) {
        Err(_) => Some("the folder cannot be read"),
        Ok(meta) if !meta.is_dir() => Some("not a folder"),
        Ok(meta) if meta.uid() != me() => Some("another user owns the folder"),
        Ok(meta) if meta.mode() & 0o022 != 0 => Some("another user can write the folder"),
        Ok(_) => None,
    }
}

/// Why a file is not trusted, if it is not: it is not a plain file, another user owns it, or its group or others can
/// write it.
#[cfg(unix)]
fn file_untrusted(_dir: &Path, meta: &fs::Metadata) -> Option<&'static str> {
    use std::os::unix::fs::MetadataExt;
    if !meta.file_type().is_file() {
        Some("not a plain file")
    } else if meta.uid() != me() {
        Some("another user owns the file")
    } else if meta.mode() & 0o022 != 0 {
        Some("another user can write the file")
    } else {
        None
    }
}

/// On a system without Unix modes the folder is in the user's own profile; only its kind is checked.
#[cfg(not(unix))]
fn dir_untrusted(dir: &Path) -> Option<&'static str> {
    match fs::metadata(dir) {
        Ok(meta) if meta.is_dir() => None,
        _ => Some("not a folder"),
    }
}

#[cfg(not(unix))]
fn file_untrusted(_dir: &Path, meta: &fs::Metadata) -> Option<&'static str> {
    if meta.file_type().is_file() {
        None
    } else {
        Some("not a plain file")
    }
}

impl Host {
    /// [`Host::load_set`] with each component from the precompiled cache: a trusted file loads in place of a compile;
    /// a missing, mismatched or bad file is compiled again and written (PH§6.2).
    pub fn load_set_cached(&self, plugins: Vec<PluginSource>, cache: &Cache, faults: Box<dyn crate::FaultSink>) -> crate::LoadedSet {
        self.load_set_with(plugins, faults, &|src| cache.component(self, src))
    }
}
