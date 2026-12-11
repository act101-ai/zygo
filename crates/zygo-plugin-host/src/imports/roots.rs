//! The file roots of PH§6.6: the WASI preopened folders of a plugin, and the host's own access to them for the
//! `state` import and the folder of `git`. A host-side path is `<root>` or `<root>/<relative path>`; the relative
//! path holds only plain names, and each part of it that exists must stay inside the root when its links are
//! followed.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxBuilder};

use super::env::Grant;
use crate::manifest::FsRoot;

/// The largest file that `state.get` gives a plugin: well under the memory limit of an instance.
pub(crate) const MAX_READ: u64 = 16 << 20;

/// The longest key of the `state` import, in bytes. The file name is the key in hex.
pub(crate) const MAX_KEY: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Read,
    Write,
}

/// The folder of a root for this plugin, or why the plugin does not have it.
pub(crate) fn root_dir(g: &Grant, root: &str, access: Access) -> Result<PathBuf, String> {
    let declared = |r: FsRoot, dir: &Option<PathBuf>| -> Result<PathBuf, String> {
        if !g.fs.contains(&r) {
            return Err(format!("root {root} is not declared: the manifest needs fs = [\"{}\"]", r.as_str()));
        }
        dir.clone().ok_or_else(|| format!("root {root}: this session has none"))
    };
    match root {
        "data" => Ok(g.data_root()),
        "session" => Ok(g.session_root()),
        "repo" => {
            let dir = declared(FsRoot::RepoRead, &g.env.repo)?;
            if access == Access::Write {
                return Err("root repo is read-only".to_string());
            }
            Ok(dir)
        }
        "workspace" => declared(FsRoot::Workspace, &g.env.workspace),
        // The second folder of `fs = ["workspace"]`: the workspace cache folder of today (W§7.1, PH-C1).
        "workspace-cache" => declared(FsRoot::Workspace, &g.env.workspace_cache),
        _ => Err(format!("{root:?} is not a file root: the roots are data, session, repo, workspace and workspace-cache")),
    }
}

/// Whether `path` is a folder inside one of the plugin's roots (the `HOME` of `git-ext.run`, D46), links followed.
pub(crate) fn inside_a_root(g: &Grant, path: &Path) -> bool {
    let Ok(real) = path.canonicalize() else { return false };
    if !real.is_dir() {
        return false;
    }
    let mut roots = vec![g.data_root(), g.session_root()];
    if g.fs.contains(&FsRoot::RepoRead) {
        roots.extend(g.env.repo.clone());
    }
    if g.fs.contains(&FsRoot::Workspace) {
        roots.extend(g.env.workspace.clone());
        roots.extend(g.env.workspace_cache.clone());
    }
    roots.iter().filter_map(|r| r.canonicalize().ok()).any(|r| real.starts_with(&r))
}

/// The WASI context of an instance: no network, an empty environment, no arguments, an empty stdin, stdout and stderr
/// discarded, and the plugin's roots as the only preopened folders, by root name. The plugin's own roots (`data`,
/// `session`) and the `workspace` root are made when missing; `repo` is read only.
///
/// The environment holds the names of the manifest's `env` list that are set in zygo's environment (D42). In a
/// `zygo <verb>` process (CLI mode, D42) stdin, stdout and stderr are zygo's own.
pub(crate) fn wasi_ctx(g: Option<&Grant>, cli: bool) -> Result<WasiCtx, String> {
    let mut b = WasiCtxBuilder::new();
    b.allow_tcp(false).allow_udp(false).allow_ip_name_lookup(false);
    if cli {
        b.inherit_stdio();
    }
    if let Some(g) = g {
        for n in &g.env_names {
            if let Ok(v) = std::env::var(n) {
                b.env(n, &v);
            }
        }
        let mut roots = vec![("data", g.data_root(), FsPerms::ReadWrite), ("session", g.session_root(), FsPerms::ReadWrite)];
        if let (true, Some(repo)) = (g.fs.contains(&FsRoot::RepoRead), &g.env.repo) {
            roots.push(("repo", repo.clone(), FsPerms::ReadOnly));
        }
        if let (true, Some(ws)) = (g.fs.contains(&FsRoot::Workspace), &g.env.workspace) {
            roots.push(("workspace", ws.clone(), FsPerms::ReadWrite));
        }
        if let (true, Some(cache)) = (g.fs.contains(&FsRoot::Workspace), &g.env.workspace_cache) {
            roots.push(("workspace-cache", cache.clone(), FsPerms::ReadWrite));
        }
        for (name, dir, perms) in roots {
            if perms == FsPerms::ReadWrite {
                private_root(&dir).map_err(|e| format!("root {name}: {e}"))?;
            }
            b.preopened_dir(&dir, name, perms).map_err(|e| format!("root {name}: {e:#}"))?;
            // PH-23: the same folder under its absolute host path, so a plugin names a root file by the path that the
            // host gives (`invocation.root-path`, the state and session paths of moved code). A folder whose path is
            // not UTF-8 or not absolute has its root name only.
            if let Some(abs) = dir.to_str().filter(|_| dir.is_absolute()) {
                b.preopened_dir(&dir, abs, perms).map_err(|e| format!("root {name}: {e:#}"))?;
            }
        }
    }
    Ok(b.build())
}

/// Make a folder that only the user can open.
fn make_private(dir: &Path) -> std::io::Result<()> {
    let mut b = fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(dir)
}

/// A writable root with mode 0700 (PH-22). WASI cannot set the mode of a file, so what a plugin makes in a root stays
/// private by the folder: a missing root is made with mode 0700, and an existing one gets mode 0700.
fn private_root(dir: &Path) -> std::io::Result<()> {
    make_private(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::metadata(dir)?.permissions().mode() & 0o777 != 0o700 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

/// The file of a plugin path, with the root it is in. The plugin's own roots (`data`, `session`) and a written
/// `workspace` root are made when missing.
pub(crate) fn resolve(g: &Grant, path: &str, access: Access) -> Result<(PathBuf, PathBuf), String> {
    if path.contains('\0') {
        return Err("a path holds a NUL byte".to_string());
    }
    let translated = absolute_in_root(g, path);
    let path = translated.as_deref().unwrap_or(path);
    let (root, rest) = path.split_once('/').unwrap_or((path, ""));
    let dir = root_dir(g, root, access)?;
    let rel = Path::new(rest);
    if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(format!("{path}: a path in a root holds only plain names"));
    }
    if matches!(root, "data" | "session") || (matches!(root, "workspace" | "workspace-cache") && access == Access::Write) {
        private_root(&dir).map_err(|e| format!("root {root}: {e}"))?;
    }
    let base = dir.canonicalize().map_err(|e| format!("root {root}: {e}"))?;
    let mut at = base.clone();
    for part in rel.components() {
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(_) => {
                let real = at.canonicalize().map_err(|e| format!("{path}: {e}"))?;
                if !real.starts_with(&base) {
                    return Err(format!("{path}: outside root {root}"));
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => break,
            Err(e) => return Err(format!("{path}: {e}")),
        }
    }
    Ok((base.join(rel), base))
}

/// The root path (`<root>/<relative>`) of an absolute host path inside one of the plugin's roots (PH-23: a root is
/// also preopened under its host path); `None` for any other path. The longest root folder that holds it wins.
fn absolute_in_root(g: &Grant, path: &str) -> Option<String> {
    let p = Path::new(path);
    if !p.is_absolute() {
        return None;
    }
    let mut best: Option<(usize, String)> = None;
    for name in ["data", "session", "repo", "workspace", "workspace-cache"] {
        let Ok(dir) = root_dir(g, name, Access::Read) else { continue };
        let Ok(rest) = p.strip_prefix(&dir) else { continue };
        let len = dir.as_os_str().len();
        if best.as_ref().is_none_or(|(l, _)| len > *l) {
            let rest = rest.to_str()?;
            best = Some((len, if rest.is_empty() { name.to_string() } else { format!("{name}/{rest}") }));
        }
    }
    best.map(|(_, p)| p)
}

pub(crate) fn read(g: &Grant, path: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let (file, _) = resolve(g, path, Access::Read)?;
    let mut o = fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    let f = o.open(&file).map_err(|e| format!("{path}: {e}"))?;
    let meta = f.metadata().map_err(|e| format!("{path}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("{path}: not a file"));
    }
    if meta.len() > MAX_READ {
        return Err(format!("{path}: larger than {MAX_READ} bytes"));
    }
    let mut bytes = Vec::new();
    f.take(MAX_READ.saturating_add(1)).read_to_end(&mut bytes).map_err(|e| format!("{path}: {e}"))?;
    if bytes.len() as u64 > MAX_READ {
        return Err(format!("{path}: larger than {MAX_READ} bytes"));
    }
    Ok(bytes)
}

/// Write a whole file: the data goes to a temporary file in the same folder first, then takes the file's name in one
/// step, so a failed write leaves the old file as it was.
pub(crate) fn write(g: &Grant, path: &str, data: &[u8]) -> Result<(), String> {
    let (file, base) = resolve(g, path, Access::Write)?;
    let (Some(parent), Some(name)) = (file.parent(), file.file_name()) else { return Err(format!("{path}: not a file path")) };
    if file == base {
        return Err(format!("{path}: not a file path"));
    }
    make_private(parent).map_err(|e| format!("{path}: {e}"))?;
    // A name of its own for each write, so two processes of one plugin never write one temporary file.
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let n = WRITES.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{}.{}-{n}.zygo-tmp", name.to_string_lossy(), std::process::id()));
    let written = fs::File::create(&tmp).and_then(|mut f| f.write_all(data).and_then(|()| f.sync_all())).and_then(|()| fs::rename(&tmp, &file));
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(format!("{path}: {e}"));
    }
    Ok(())
}

/// Remove a file, or a folder with its contents. A missing path is no error.
pub(crate) fn remove(g: &Grant, path: &str) -> Result<(), String> {
    let (file, base) = resolve(g, path, Access::Write)?;
    if file == base {
        return Err(format!("{path}: a root cannot be removed"));
    }
    let done = match fs::symlink_metadata(&file) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(&file),
        Ok(_) => fs::remove_file(&file),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    };
    done.map_err(|e| format!("{path}: {e}"))
}

/// The plugin path of a `state` key: `data/state/<key in hex>`.
pub(crate) fn state_path(key: &str) -> Result<String, String> {
    if key.is_empty() || key.len() > MAX_KEY {
        return Err(format!("a state key has 1 to {MAX_KEY} bytes"));
    }
    let hex: String = key.bytes().map(|b| format!("{b:02x}")).collect();
    Ok(format!("data/state/{hex}"))
}
