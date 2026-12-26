//! Private directional grants for local workspace mail.
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::identity::{valid_ws_id, workspace_id};
use crate::state::Store;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zygo_core::file_lock::{FileLock, Mode};
use zygo_core::paths::Paths;

pub use super::store::peer_delivery::{intake, stage};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Grant {
    pub from: String,
    pub to: String,
    pub from_root: PathBuf,
    pub to_root: PathBuf,
    pub granted_at: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Serialize, Deserialize)]
struct Grants {
    version: u32,
    grants: Vec<Grant>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl Default for Grants {
    fn default() -> Self {
        Self { version: 1, grants: Vec::new(), extra: Map::new() }
    }
}

fn read(paths: &Paths) -> Result<Grants> {
    let path = paths.state_dir().join("mail-pairs.json");
    let file = match fs::File::open(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Grants::default()),
        Err(e) => return Err(e.into()),
    };
    let mut bytes = Vec::new();
    file.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 4 * 1024 * 1024 {
        bail!("pair store is too large");
    }
    let store: Grants = serde_json::from_slice(&bytes).context("invalid pair store")?;
    if store.version != 1 {
        bail!("unsupported pair store version");
    }
    let mut keys = HashSet::new();
    for g in &store.grants {
        if !valid_ws_id(&g.from)
            || !valid_ws_id(&g.to)
            || g.from == g.to
            || !g.from_root.is_absolute()
            || !g.to_root.is_absolute()
            || g.granted_at.is_empty()
            || !keys.insert((&g.from, &g.to))
        {
            bail!("invalid grant in pair store");
        }
    }
    Ok(store)
}

/// Read all grants, without changing the store.
pub fn list(paths: &Paths) -> Result<Vec<Grant>> {
    Ok(read(paths)?.grants)
}

/// Add or remove ordered grants in one locked update.
pub fn change(paths: &Paths, grants: &[Grant], add: bool) -> Result<()> {
    let dir = paths.state_dir();
    fs::create_dir_all(&dir)?;
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let _lock = FileLock::lock(options.open(dir.join("mail-pairs.json.lock"))?, Mode::Exclusive)?;
    let mut data = read(paths)?;
    let before = serde_json::to_vec(&data)?;
    for grant in grants {
        if add {
            if !valid_ws_id(&grant.from)
                || !valid_ws_id(&grant.to)
                || grant.from == grant.to
                || !grant.from_root.is_absolute()
                || !grant.to_root.is_absolute()
                || grant.granted_at.is_empty()
            {
                bail!("invalid grant");
            }
            if !data.grants.iter().any(|g| g.from == grant.from && g.to == grant.to) {
                data.grants.push(grant.clone());
            }
        } else {
            data.grants.retain(|g| g.from != grant.from || g.to != grant.to);
        }
    }
    let bytes = serde_json::to_vec_pretty(&data)?;
    if serde_json::to_vec(&data)? == before {
        return Ok(());
    }
    let tmp = dir.join(format!(".mail-pairs-{}.tmp", ulid::Ulid::from_datetime(std::time::SystemTime::now())));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let result = (|| -> Result<()> {
        let mut f = opts.open(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        fs::rename(&tmp, dir.join("mail-pairs.json"))?;
        #[cfg(unix)]
        fs::File::open(&dir)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[derive(Debug, Clone)]
pub struct Repository {
    pub id: String,
    pub root: PathBuf,
}

fn git(path: &Path, args: &[&str], deadline: Instant) -> Result<Option<String>> {
    match fs::metadata(path) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let mut cmd = zygo_config::repo_file::git_command();
    cmd.args(["-c", "core.fsmonitor=false", "-C"]).arg(path).args(args);
    cmd.env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT", "0");
    let out = zygo_work::repo::run_whole(cmd, deadline).map_err(|e| anyhow::anyhow!("git failed: {e:?}"))?;
    if !out.ok {
        let err = String::from_utf8_lossy(&out.err);
        if zygo_config::repo_file::git_absent(&err) {
            return Ok(None);
        }
        bail!("git repository check failed");
    }
    Ok(Some(String::from_utf8(out.out).context("invalid git output")?))
}

fn repo_id(path: &Path, deadline: Instant) -> Result<Option<String>> {
    let Some(out) = git(path, &["rev-parse", "--path-format=absolute", "--git-common-dir"], deadline)? else { return Ok(None) };
    let common = Path::new(out.trim()).canonicalize().context("cannot read git common directory")?;
    Ok(Some(workspace_id(&common)))
}

/// Resolve a repository and its main checkout under one time bound.
pub fn repository(path: &Path, bound: Duration) -> Result<Option<Repository>> {
    let deadline = Instant::now() + bound;
    let Some(id) = repo_id(path, deadline)? else { return Ok(None) };
    let Some(out) = git(path, &["worktree", "list", "--porcelain"], deadline)? else { return Ok(None) };
    let root = out.lines().find_map(|s| s.strip_prefix("worktree ")).context("missing main worktree")?;
    Ok(Some(Repository { id, root: Path::new(root).canonicalize()? }))
}

fn verify(paths: &Paths, grant: &Grant, deadline: Instant) -> Result<bool> {
    let Some(from) = Store::open(paths, &grant.from).read()? else { return Ok(false) };
    let Some(to) = Store::open(paths, &grant.to).read()? else { return Ok(false) };
    let roots = [
        (&from.main_root, &grant.from),
        (&grant.from_root, &grant.from),
        (&to.main_root, &grant.to),
        (&grant.to_root, &grant.to),
    ];
    let mut checked = std::collections::HashMap::new();
    for (root, expected) in roots {
        let id = match checked.entry(root) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let Some(id) = repo_id(root, deadline)? else { return Ok(false) };
                entry.insert(id)
            }
        };
        if id.as_str() != expected.as_str() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Recheck the ordered grant and both repository identities. Errors are transient.
pub fn granted(paths: &Paths, from: &str, to: &str, bound: Duration) -> Result<bool> {
    let deadline = Instant::now() + bound;
    let data = read(paths)?;
    let Some(grant) = data.grants.iter().find(|g| g.from == from && g.to == to) else { return Ok(false) };
    verify(paths, grant, deadline)
}

/// Find a verified outbound peer by its current workspace name.
pub fn lookup(paths: &Paths, from: &str, name: &str, bound: Duration) -> Result<Option<Store>> {
    let deadline = Instant::now() + bound;
    for grant in read(paths)?.grants.iter().filter(|g| g.from == from) {
        let store = Store::open(paths, &grant.to);
        if let Some(ws) = store.read()? {
            if ws.name == name && verify(paths, grant, deadline)? {
                return Ok(Some(store));
            }
        }
    }
    Ok(None)
}

/// Current verified outbound peer names and whether a verified incoming grant exists.
pub fn discovery(paths: &Paths, own: &str, bound: Duration) -> Result<(Vec<(String, Vec<String>)>, bool)> {
    let deadline = Instant::now() + bound;
    let mut peers = Vec::new();
    let mut incoming = false;
    for grant in read(paths)?.grants.iter().filter(|g| g.from == own || g.to == own) {
        if !verify(paths, grant, deadline)? {
            continue;
        }
        if grant.to == own {
            incoming = true;
            continue;
        }
        let store = Store::open(paths, &grant.to);
        if let Some(ws) = store.read()? {
            let names = super::names::members(&ws).into_iter().filter_map(|m| m.name).collect();
            peers.push((ws.name, names));
        }
    }
    peers.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((peers, incoming))
}
