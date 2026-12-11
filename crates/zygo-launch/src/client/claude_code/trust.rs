//! G12 (D13-D18): the folder trust dialog of Claude Code never stops a zygo launch.
//!
//! Claude Code shows a blocking dialog at the first start in a folder unless its state file has
//! `projects[<folder>].hasTrustDialogAccepted = true`. [`trust`] sets that key, and `hasCompletedProjectOnboarding`, for
//! each form of the launch folder before the agent starts. The entries stay at the end of the session (D17).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use zygo_core::file_lock::{FileLock, Mode};

use crate::adapter::LaunchCtx;
use crate::env::Env;

/// The bound of the git call that finds the main worktree root.
const BOUND: Duration = Duration::from_secs(2);
/// The number of times a write starts again when the file changed under it.
/// The longest wait for the lock of the state file.
const LOCK_WAIT: Duration = Duration::from_secs(5);
const ATTEMPTS: usize = 5;
const KEYS: [&str; 2] = ["hasTrustDialogAccepted", "hasCompletedProjectOnboarding"];

/// Marks the launch folder as trusted. `Some(line)` is the one warning line when the file was left as it was.
pub(super) fn trust(ctx: &LaunchCtx) -> Option<String> {
    let file = state_file(&ctx.env, &ctx.cwd)?;
    let keys = folder_keys(ctx);
    match apply(&file, &keys) {
        Ok(()) => None,
        Err(why) => Some(format!(
            "zygo: cannot set the folder trust in {}: {why}; the file is unchanged and Claude Code may ask about the folder",
            zygo_core::esc(&file.to_string_lossy())
        )),
    }
}

/// D14: `<CLAUDE_CONFIG_DIR>/.claude.json`, else `.claude.json` in the home folder. `None` when neither is known.
fn state_file(env: &Env, cwd: &Path) -> Option<PathBuf> {
    let var = |n: &str| env.get(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    match var("CLAUDE_CONFIG_DIR") {
        Some(d) => Some(cwd.join(d).join(".claude.json")),
        None => var(home).map(|h| h.join(".claude.json")),
    }
}

/// D15: the distinct forms of the launch folder: as given, canonical, `PWD` when it names the same folder, and the main
/// worktree root of its linked git checkout (D19). P3: native path forms (no `\\?\` prefix on Windows).
fn folder_keys(ctx: &LaunchCtx) -> Vec<String> {
    let canon = ctx.cwd.canonicalize().ok();
    let mut paths = vec![ctx.cwd.clone()];
    paths.extend(canon.clone());
    if let (Some(pwd), Some(c)) = (ctx.env.get("PWD").filter(|v| !v.is_empty()), &canon)
        && Path::new(pwd).canonicalize().ok().as_ref() == Some(c)
    {
        paths.push(PathBuf::from(pwd));
    }
    paths.extend(linked_main_root(ctx));
    let mut keys: Vec<String> = vec![];
    for p in paths {
        if let Some(k) = native(&p)
            && !keys.contains(&k)
        {
            keys.push(k);
        }
    }
    keys
}

/// D19: the main worktree root, only for a launch folder in a linked worktree, and never the home folder or a folder
/// above it (a trust entry there would cover every folder below).
fn linked_main_root(ctx: &LaunchCtx) -> Option<PathBuf> {
    let c = zygo_work::repo::checkout(&ctx.cwd, Instant::now() + BOUND)?;
    if c.top == c.main_root {
        return None;
    }
    let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = ctx.env.get(home).filter(|v| !v.is_empty()).and_then(|h| Path::new(h).canonicalize().ok());
    if home.is_some_and(|h| h.starts_with(&c.main_root)) {
        return None;
    }
    Some(c.main_root)
}

/// The path as text; on Windows without the verbatim prefix that `canonicalize` adds.
fn native(p: &Path) -> Option<String> {
    let s = p.to_str()?;
    if cfg!(windows) {
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return Some(format!(r"\\{rest}"));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return Some(rest.to_string());
        }
    }
    Some(s.to_string())
}

/// Sets both keys for each folder key in `file`. A file that needs no write, or cannot be used, is left with no lock. A
/// write holds the zygo lock of the file from the read to the rename, so zygo writers do not drop each other's
/// entries. P2: the file is read again just before the rename, for a writer that is not zygo; when it changed, the
/// work starts again from the new content.
fn apply(file: &Path, keys: &[String]) -> Result<(), String> {
    let target = resolve(file)?;
    if changed(read(&target)?.as_deref(), keys)?.is_none() {
        return Ok(());
    }
    let dir = target.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create its folder ({})", e.kind()))?;
    let _lock = lock(&target)?;
    // Re-resolve symlinks under the lock to close TOCTOU window if `file` became a symlink after initial resolve.
    let target = resolve(file)?;
    for _ in 0..ATTEMPTS {
        let before = read(&target)?;
        let Some(bytes) = changed(before.as_deref(), keys)? else { return Ok(()) };
        if write(&target, &bytes, before.as_deref())? {
            return Ok(());
        }
    }
    Err("the file kept changing".into())
}

/// The zygo lock on `<target>.zygo-lock`, with a bounded wait.
fn lock(target: &Path) -> Result<FileLock, String> {
    use zygo_core::file_lock::TryLockError;
    let mut name = target.as_os_str().to_owned();
    name.push(".zygo-lock");
    let io = |e: std::io::Error| format!("cannot open its lock file ({})", e.kind());
    let mut file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&name).map_err(io)?;
    let end = Instant::now() + LOCK_WAIT;
    loop {
        match FileLock::try_lock(file, Mode::Exclusive) {
            Ok(l) => return Ok(l),
            Err(n) if matches!(n.error, TryLockError::WouldBlock) => {
                if Instant::now() >= end {
                    return Err("another zygo launch holds its lock".into());
                }
                file = n.file;
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(n) => return Err(format!("cannot lock {} ({})", name.to_string_lossy(), n.error)),
        }
    }
}

/// The file to write: a symlink is followed, so the link stays a link.
fn resolve(file: &Path) -> Result<PathBuf, String> {
    match std::fs::canonicalize(file) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => match std::fs::symlink_metadata(file) {
            Ok(_) => Err("a link that points nowhere".into()),
            Err(_) => Ok(file.to_path_buf()),
        },
        Err(e) => Err(format!("cannot resolve it ({})", e.kind())),
    }
}

fn read(target: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(target) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read it ({})", e.kind())),
    }
}

/// The new content, or `None` when every entry is set already. `Err` when the content is not an object, or `projects` or
/// an entry is not an object (D16).
fn changed(before: Option<&[u8]>, keys: &[String]) -> Result<Option<Vec<u8>>, String> {
    let mut root = match before {
        None => Map::new(),
        Some(b) => match serde_json::from_slice::<Value>(b) {
            Ok(Value::Object(m)) => m,
            Ok(_) => return Err("it is not a JSON object".into()),
            Err(_) => return Err("it is not valid JSON".into()),
        },
    };
    let mut edited = false;
    let projects = object(root.entry("projects").or_insert_with(|| Value::Object(Map::new())), "projects")?;
    for key in keys {
        let entry = object(projects.entry(key.as_str()).or_insert_with(|| Value::Object(Map::new())), "a projects entry")?;
        for k in KEYS {
            if entry.get(k) != Some(&Value::Bool(true)) {
                entry.insert(k.into(), Value::Bool(true));
                edited = true;
            }
        }
    }
    if !edited {
        return Ok(None);
    }
    let mut out = serde_json::to_vec_pretty(&Value::Object(root)).map_err(|e| e.to_string())?;
    out.push(b'\n');
    Ok(Some(out))
}

fn object<'a>(v: &'a mut Value, what: &str) -> Result<&'a mut Map<String, Value>, String> {
    v.as_object_mut().ok_or_else(|| format!("{what} is not a JSON object"))
}

/// Writes `bytes` to a temp file next to `target` and renames it over `target`. `Ok(false)`: the file changed since
/// `before` was read, and nothing was renamed.
fn write(target: &Path, bytes: &[u8], before: Option<&[u8]>) -> Result<bool, String> {
    let dir = target.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.zygo-trust-{}", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let done = (|| -> Result<bool, String> {
        let io = |what: &'static str| move |e: std::io::Error| format!("cannot {what} ({})", e.kind());
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(io("write a temp file"))?;
        match std::fs::metadata(target) {
            Ok(m) => f.set_permissions(m.permissions()).map_err(io("copy the permissions"))?,
            Err(_) => private(&f).map_err(io("set the permissions"))?,
        }
        f.write_all(bytes).map_err(io("write a temp file"))?;
        f.sync_all().map_err(io("write a temp file"))?;
        drop(f);
        if read(target)?.as_deref() != before {
            return Ok(false);
        }
        std::fs::rename(&tmp, target).map_err(io("replace it"))?;
        Ok(true)
    })();
    if !matches!(done, Ok(true)) {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// A new state file holds account data: owner only.
#[cfg(unix)]
fn private(f: &std::fs::File) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    f.set_permissions(std::fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn private(_f: &std::fs::File) -> std::io::Result<()> {
    Ok(())
}
