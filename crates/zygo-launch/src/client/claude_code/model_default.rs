//! The user's default model across overlapping sessions (D5). Claude Code's `/model <name>` saves a role name as the
//! operator's default in the user settings file, whatever `--settings` says (`scripts/premises/live-login-roles.sh`).
//! A role name means nothing outside the session, so the launcher gives `model` back when the agent ends.
//!
//! One record for each settings file, in zygo's cache folder (never in Claude Code's folder), under a file lock. It
//! holds the original `model` and the live launchers, each by process id and start token. The last live launcher
//! restores the original, and only when the current value is a role name of any launcher that joined (the record
//! holds the names). A record whose launchers are all dead stays
//! the record of the next start. Where no start token exists (Windows, D11), a launcher keeps its own start value and
//! writes no record.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zygo_core::file_lock::{FileLock, Mode};

/// A launcher: its process id and the token of its start, so that a reused id is not taken for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub pid: i32,
    pub token: String,
}

impl Entry {
    /// This process as a launcher; `None` where no start token exists.
    #[cfg(unix)]
    pub fn current() -> Option<Entry> {
        let pid = std::process::id() as i32;
        zygo_hooks::bg::start_token(pid).map(|token| Entry { pid, token })
    }

    #[cfg(not(unix))]
    pub fn current() -> Option<Entry> {
        None
    }

    #[cfg(unix)]
    fn alive(&self) -> bool {
        // A liveness that cannot be told counts as alive: only a gone process or another start drops the entry.
        zygo_hooks::bg::start_matches_or_unknown(self.pid, &self.token).unwrap_or(true)
    }

    #[cfg(not(unix))]
    fn alive(&self) -> bool {
        false
    }
}

/// The record of one settings file. `original` holds the value at the first start, or nothing when the file had no
/// `model` key (a list, so that a `null` value stays distinct from no key).
#[derive(Serialize, Deserialize)]
struct Record {
    file: String,
    original: Vec<Value>,
    launchers: Vec<Entry>,
    /// The role names of every launcher that joined; a record written without names reads as empty.
    #[serde(default)]
    names: Vec<String>,
}

impl Record {
    /// The names of the record plus `own`, each once.
    fn union(&self, own: &[String]) -> Vec<String> {
        let mut all = self.names.clone();
        for n in own {
            if !all.contains(n) {
                all.push(n.clone());
            }
        }
        all
    }
}

/// What a launcher does at its end.
enum How {
    /// Nothing: the start found a role name and no record.
    Nothing,
    /// No record can be used (no start token, or the record fails): the value at the start, restored at the end.
    Alone(Option<Value>),
    /// The shared record.
    Shared { record: PathBuf, lock: PathBuf, me: Entry },
}

/// Gives `model` of the settings file back at the end of the session; the restore runs when the guard is dropped.
pub struct ModelDefault {
    file: PathBuf,
    names: Vec<String>,
    how: How,
    /// The line, and whether it goes to stderr too.
    log: Box<dyn Fn(&str, bool)>,
}

/// FNV-1a of `s` in hex: a file name for a key, the same in every build.
fn digest(s: &str) -> String {
    let h = s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    format!("{h:016x}")
}

/// The key of a settings file: its canonical parent folder joined with its file name (the same key with or without the
/// file, and through a symlinked folder); the absolute path where the folder cannot be resolved.
fn key_of(file: &Path) -> String {
    let resolved = match (file.parent(), file.file_name()) {
        (Some(dir), Some(name)) => {
            let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
            std::fs::canonicalize(dir).ok().map(|d| d.join(name))
        }
        _ => None,
    };
    let p = resolved.or_else(|| std::path::absolute(file).ok()).unwrap_or_else(|| file.to_path_buf());
    p.to_string_lossy().into_owned()
}

/// `model` of the settings file: `Ok(None)` for no key or no file; `Err` is the log line for a file that cannot be used.
fn read_model(file: &Path) -> Result<Option<Value>, String> {
    match std::fs::read(file) {
        Ok(b) => match serde_json::from_slice::<Value>(&b) {
            Ok(Value::Object(m)) => Ok(m.get("model").cloned()),
            _ => Err("model: the user settings file is not a JSON object; the session end leaves it as it is".into()),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("model: cannot read the user settings file ({}); the session end leaves it as it is", e.kind())),
    }
}

/// Writes `bytes` to `target` through a temporary file in its folder; `copy_mode` keeps the mode of the old file.
fn replace_file(target: &Path, bytes: &[u8], copy_mode: bool) -> std::io::Result<()> {
    let dir = target.parent().unwrap_or(Path::new("."));
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.zygo-{}", std::process::id()));
    let written = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        if copy_mode {
            f.set_permissions(std::fs::metadata(target)?.permissions())?;
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, target)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

fn lock_file(path: &Path) -> std::io::Result<FileLock> {
    let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
    FileLock::lock(f, Mode::Exclusive)
}

/// The record at `path`: `Ok(None)` when there is none.
fn read_record(path: &Path) -> Result<Option<Record>, String> {
    match std::fs::read(path) {
        Ok(b) => serde_json::from_slice(&b).map(Some).map_err(|_| "the record is not valid".to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read the record ({})", e.kind())),
    }
}

fn write_record(path: &Path, r: &Record) -> std::io::Result<()> {
    let mut out = serde_json::to_vec_pretty(r).map_err(std::io::Error::other)?;
    out.push(b'\n');
    replace_file(path, &out, false)
}

fn is_role(v: &Option<Value>, names: &[String]) -> bool {
    v.as_ref().and_then(Value::as_str).is_some_and(|n| names.iter().any(|r| r == n))
}

impl ModelDefault {
    /// Starts a launcher on `file` (the user settings file) with the record folder `cache`. `me` is this launcher; `None`
    /// keeps the start value alone. `names` are the role names of the session. `None` (with a log line) when the file
    /// exists and cannot be read as a JSON object: the end would not write it.
    pub fn start(file: PathBuf, cache: &Path, me: Option<Entry>, names: Vec<String>, log: Box<dyn Fn(&str, bool)>) -> Option<ModelDefault> {
        let current = match read_model(&file) {
            Ok(v) => v,
            Err(line) => {
                log(&line, false);
                return None;
            }
        };
        let how = match me {
            None if is_role(&current, &names) => How::Nothing,
            None => How::Alone(current),
            Some(me) => match Self::join(&file, cache, me, &current, &names) {
                Ok(how) => how,
                Err(why) => {
                    log(&format!("model: {why}; this session restores the value it found"), false);
                    if is_role(&current, &names) {
                        How::Nothing
                    } else {
                        How::Alone(current)
                    }
                }
            },
        };
        if matches!(how, How::Nothing) {
            log("model: the user settings file holds a role name and no record names the original; the session end leaves it as it is", false);
        }
        Some(ModelDefault { file, names, how, log })
    }

    /// Adds `me` to the record of `file`, under the lock; makes the record when there is none.
    fn join(file: &Path, cache: &Path, me: Entry, current: &Option<Value>, names: &[String]) -> Result<How, String> {
        let key = key_of(file);
        let dir = cache.join("model-default");
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make the record folder ({})", e.kind()))?;
        let record = dir.join(format!("{}.json", digest(&key)));
        let lock = dir.join(format!("{}.lock", digest(&key)));
        let _guard = lock_file(&lock).map_err(|e| format!("cannot lock the record ({})", e.kind()))?;
        let mut r = match read_record(&record)? {
            Some(r) => r,
            None if is_role(current, names) => return Ok(How::Nothing),
            None => Record { file: key, original: current.iter().cloned().collect(), launchers: vec![], names: vec![] },
        };
        r.names = r.union(names);
        r.launchers.retain(|e| *e != me && e.alive());
        // No live launcher left: the stored original is stale when the current value is a plain choice of the user.
        if r.launchers.is_empty() && !is_role(current, &r.names) {
            r.original = current.iter().cloned().collect();
        }
        r.launchers.push(me.clone());
        write_record(&record, &r).map_err(|e| format!("cannot write the record ({})", e.kind()))?;
        Ok(How::Shared { record, lock, me })
    }

    /// The end of a launcher of the shared record: the file is written only by the last live launcher.
    fn leave(&self, record: &Path, lock: &Path, me: &Entry) -> std::io::Result<()> {
        let _guard = lock_file(lock)?;
        let mut r = match read_record(record) {
            Ok(Some(r)) => r,
            Ok(None) => return Ok(()),
            Err(why) => {
                (self.log)(&format!("model: {why}; the session end leaves the user settings file as it is"), false);
                return Ok(());
            }
        };
        r.launchers.retain(|e| e != me && e.alive());
        if !r.launchers.is_empty() {
            return write_record(record, &r);
        }
        match self.restore(r.original.first(), &r.union(&self.names)) {
            Ok(()) => match std::fs::remove_file(record) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
            // The record stays with no live launcher: the next start takes it over, and the original is still the original.
            Err(e) => {
                let _ = write_record(record, &r);
                Err(e)
            }
        }
    }

    /// The file's new bytes when `model` has to change to `kept`, else `None`.
    fn restored(&self, bytes: &[u8], kept: Option<&Value>, names: &[String]) -> Option<Vec<u8>> {
        let Ok(Value::Object(mut m)) = serde_json::from_slice::<Value>(bytes) else {
            (self.log)("model: the user settings file is not a JSON object; left as it is", false);
            return None;
        };
        let now = m.get("model");
        if now == kept || !now.and_then(Value::as_str).is_some_and(|n| names.iter().any(|r| r == n)) {
            return None;
        }
        match kept {
            Some(v) => m.insert("model".into(), v.clone()),
            None => m.shift_remove("model"),
        };
        let mut out = serde_json::to_vec_pretty(&Value::Object(m)).ok()?;
        out.push(b'\n');
        Some(out)
    }

    fn restore(&self, kept: Option<&Value>, names: &[String]) -> std::io::Result<()> {
        let target = match std::fs::canonicalize(&self.file) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        let Some(bytes) = self.restored(&std::fs::read(&target)?, kept, names) else { return Ok(()) };
        replace_file(&target, &bytes, true)
    }
}

impl Drop for ModelDefault {
    fn drop(&mut self) {
        let done = match &self.how {
            How::Nothing => Ok(()),
            How::Alone(kept) => self.restore(kept.as_ref(), &self.names),
            How::Shared { record, lock, me } => self.leave(record, lock, me),
        };
        if let Err(e) = done {
            (self.log)(&format!("zygo: cannot restore the model in {}: {}", zygo_core::esc(&self.file.to_string_lossy()), e.kind()), true);
        }
    }
}
