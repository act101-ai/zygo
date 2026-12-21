//! Durable explicit transport overrides for native conversations.

use crate::{paths::Paths, RoleEffort, Transport};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::PathBuf};

/// A client, its effective native store and its main conversation identifier.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    client: String,
    store: String,
    id: String,
}

impl Key {
    pub fn new(client: &str, store: &str, id: &str) -> io::Result<Self> {
        let plain = |s: &str| !s.is_empty() && s.len() <= 256 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !plain(client) || !plain(id) || store.is_empty() || store.len() > 4096 || store.chars().any(char::is_control) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid native conversation key"));
        }
        Ok(Self { client: client.into(), store: store.into(), id: id.into() })
    }
}

#[derive(Serialize, Deserialize)]
struct Entry {
    key: Key,
    transport: Option<Transport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    work_size: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    role_effort: BTreeMap<String, RoleEffort>,
    generation: u64,
}

/// A private store separate from crash restore records.
pub struct ResumeTransportStore {
    dir: PathBuf,
}

impl ResumeTransportStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn at(paths: &Paths) -> Self {
        Self::new(paths.state_dir().join("resume-transport"))
    }

    fn locked<T>(&self, f: impl FnOnce(&mut Vec<Entry>) -> io::Result<(T, bool)>) -> io::Result<T> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&self.dir)?;
        if !fs::symlink_metadata(&self.dir)?.file_type().is_dir() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "resume transport store is not a directory"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))?;
        }
        let lock_path = self.dir.join("store.lock");
        regular_or_missing(&lock_path)?;
        let lock = fs::OpenOptions::new().create(true).write(true).truncate(false).open(lock_path)?;
        let _guard = crate::file_lock::FileLock::lock(lock, crate::file_lock::Mode::Exclusive)?;
        let path = self.dir.join("store.json");
        let mut entries: Vec<Entry> =
            if regular_or_missing(&path)? { serde_json::from_slice(&fs::read(&path)?).map_err(io::Error::other)? } else { Vec::new() };
        let (result, changed) = f(&mut entries)?;
        if changed {
            let bytes = serde_json::to_vec(&entries).map_err(io::Error::other)?;
            crate::session_dir::write_atomic(&path, &bytes).map_err(io::Error::other)?;
        }
        Ok(result)
    }

    /// Reserve an ordering number at launch, before the native conversation is known.
    pub fn reserve_generation(&self) -> io::Result<u64> {
        self.locked(|entries| {
            let path = self.dir.join("generation");
            let previous = if regular_or_missing(&path)? { fs::read_to_string(&path)?.parse::<u64>().map_err(io::Error::other)? } else { 0 };
            let previous = entries.iter().map(|entry| entry.generation).max().unwrap_or(0).max(previous);
            let generation = previous.checked_add(1).ok_or_else(|| io::Error::other("resume transport generation exhausted"))?;
            crate::session_dir::write_atomic(&path, generation.to_string().as_bytes()).map_err(io::Error::other)?;
            Ok((generation, false))
        })
    }

    pub fn get(&self, key: &Key) -> io::Result<Option<Transport>> {
        self.locked(|entries| Ok((entries.iter().find(|e| &e.key == key).and_then(|e| e.transport), false)))
    }

    pub fn has_overrides(&self, client: &str, store: &str) -> io::Result<bool> {
        self.locked(|entries| Ok((entries.iter().any(|e| e.key.client == client && e.key.store == store && e.transport.is_some()), false)))
    }

    /// Whether any store for this client has an applicable override.
    pub fn has_client_override(&self, client: &str, id: Option<&str>) -> io::Result<bool> {
        self.locked(|entries| {
            Ok((entries.iter().any(|e| e.key.client == client && id.is_none_or(|id| e.key.id == id) && e.transport.is_some()), false))
        })
    }

    pub fn get_style(&self, key: &Key) -> io::Result<Option<String>> {
        self.locked(|entries| Ok((entries.iter().find(|e| &e.key == key).and_then(|e| e.style.clone()), false)))
    }

    pub fn has_style_overrides(&self, client: &str, store: &str) -> io::Result<bool> {
        self.locked(|entries| Ok((entries.iter().any(|e| e.key.client == client && e.key.store == store && e.style.is_some()), false)))
    }

    pub fn has_client_style_override(&self, client: &str, id: Option<&str>) -> io::Result<bool> {
        self.locked(|entries| Ok((entries.iter().any(|e| e.key.client == client && id.is_none_or(|id| e.key.id == id) && e.style.is_some()), false)))
    }

    pub fn get_work_size(&self, key: &Key) -> io::Result<Option<String>> {
        self.locked(|entries| Ok((entries.iter().find(|e| &e.key == key).and_then(|e| e.work_size.clone()), false)))
    }

    pub fn has_work_size_overrides(&self, client: &str, store: &str) -> io::Result<bool> {
        self.locked(|entries| Ok((entries.iter().any(|e| e.key.client == client && e.key.store == store && e.work_size.is_some()), false)))
    }

    pub fn has_client_work_size_override(&self, client: &str, id: Option<&str>) -> io::Result<bool> {
        self.locked(|entries| {
            Ok((entries.iter().any(|e| e.key.client == client && id.is_none_or(|id| e.key.id == id) && e.work_size.is_some()), false))
        })
    }

    pub fn get_role_effort(&self, key: &Key) -> io::Result<BTreeMap<String, RoleEffort>> {
        self.locked(|entries| Ok((entries.iter().find(|e| &e.key == key).map(|e| e.role_effort.clone()).unwrap_or_default(), false)))
    }

    pub fn has_role_effort_overrides(&self, client: &str, store: &str) -> io::Result<bool> {
        self.locked(|entries| Ok((entries.iter().any(|e| e.key.client == client && e.key.store == store && !e.role_effort.is_empty()), false)))
    }

    pub fn has_client_role_effort_override(&self, client: &str, id: Option<&str>) -> io::Result<bool> {
        self.locked(|entries| {
            Ok((entries.iter().any(|e| e.key.client == client && id.is_none_or(|id| e.key.id == id) && !e.role_effort.is_empty()), false))
        })
    }

    /// Save a transport without changing an existing style, work size, or role effort choice.
    pub fn save(&self, key: &Key, transport: Option<Transport>, generation: u64) -> io::Result<()> {
        self.save_inner(key, transport, None, None, None, generation)
    }

    /// Save transport and style choices under one lock without changing an existing work size or role effort choice.
    pub fn save_choices(&self, key: &Key, transport: Option<Transport>, style: Option<String>, generation: u64) -> io::Result<()> {
        self.save_inner(key, transport, Some(style), None, None, generation)
    }

    /// Save transport, style, role effort, and work size choices under one lock. Resets remain as tombstones.
    pub fn save_session_overrides(
        &self,
        key: &Key,
        transport: Option<Transport>,
        style: Option<String>,
        role_effort: BTreeMap<String, RoleEffort>,
        work_size: Option<String>,
        generation: u64,
    ) -> io::Result<()> {
        self.save_inner(key, transport, Some(style), Some(role_effort), Some(work_size), generation)
    }

    fn save_inner(
        &self,
        key: &Key,
        transport: Option<Transport>,
        style: Option<Option<String>>,
        role_effort: Option<BTreeMap<String, RoleEffort>>,
        work_size: Option<Option<String>>,
        generation: u64,
    ) -> io::Result<()> {
        self.locked(|entries| {
            if let Some(entry) = entries.iter_mut().find(|e| &e.key == key) {
                if entry.generation >= generation {
                    return Ok(((), false));
                }
                entry.transport = transport;
                if let Some(style) = style {
                    entry.style = style;
                }
                if let Some(role_effort) = role_effort {
                    entry.role_effort = role_effort;
                }
                if let Some(work_size) = work_size {
                    entry.work_size = work_size;
                }
                entry.generation = generation;
            } else {
                entries.push(Entry {
                    key: key.clone(),
                    transport,
                    style: style.flatten(),
                    work_size: work_size.flatten(),
                    role_effort: role_effort.unwrap_or_default(),
                    generation,
                });
            }
            Ok(((), true))
        })
    }
}

fn regular_or_missing(path: &std::path::Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_file() => Ok(true),
        Ok(_) => Err(io::Error::new(io::ErrorKind::InvalidData, "resume transport store is not a regular file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_work_size_round_trip_and_stale_rejection() {
        let dir = tempfile::tempdir().unwrap();
        let store = ResumeTransportStore::new(dir.path().to_path_buf());
        let key = Key::new("claude-code", "/store", "id-1").unwrap();
        let effort = BTreeMap::from([("code".into(), RoleEffort::Low)]);
        store
            .save_session_overrides(&key, Some(Transport::LocalOnly), Some("none".into()), effort.clone(), Some("mk:sizing:units".into()), 2)
            .unwrap();
        assert_eq!(store.get_work_size(&key).unwrap().as_deref(), Some("mk:sizing:units"));
        assert!(store.has_work_size_overrides("claude-code", "/store").unwrap());
        assert!(store.has_client_work_size_override("claude-code", Some("id-1")).unwrap());
        assert!(!store.has_work_size_overrides("opencode", "/store").unwrap());
        // Older generation cannot overwrite.
        store.save_session_overrides(&key, None, None, BTreeMap::new(), Some("none".into()), 1).unwrap();
        assert_eq!(store.get_work_size(&key).unwrap().as_deref(), Some("mk:sizing:units"));
        // save and save_choices preserve work_size.
        store.save(&key, Some(Transport::Proxy), 3).unwrap();
        assert_eq!(store.get_work_size(&key).unwrap().as_deref(), Some("mk:sizing:units"));
        store.save_choices(&key, Some(Transport::Proxy), Some("brief".into()), 4).unwrap();
        assert_eq!(store.get_work_size(&key).unwrap().as_deref(), Some("mk:sizing:units"));
        assert_eq!(store.get_role_effort(&key).unwrap(), effort);
        // Newer reset clears work_size as a tombstone.
        store.save_session_overrides(&key, None, None, BTreeMap::new(), None, 5).unwrap();
        assert_eq!(store.get_work_size(&key).unwrap(), None);
        assert!(!store.has_work_size_overrides("claude-code", "/store").unwrap());
    }

    #[test]
    fn resume_role_effort_round_trip_and_stale_rejection() {
        let dir = tempfile::tempdir().unwrap();
        let store = ResumeTransportStore::new(dir.path().to_path_buf());
        let key = Key::new("claude", "/store", "id-1").unwrap();
        let effort = BTreeMap::from([("code".into(), RoleEffort::Low)]);
        store.save_session_overrides(&key, Some(Transport::LocalOnly), Some("none".into()), effort.clone(), None, 2).unwrap();
        assert_eq!(store.get_role_effort(&key).unwrap(), effort);
        assert!(store.has_role_effort_overrides("claude", "/store").unwrap());
        assert!(store.has_client_role_effort_override("claude", Some("id-1")).unwrap());
        assert!(!store.has_role_effort_overrides("opencode", "/store").unwrap());
        // Older generation cannot overwrite.
        store.save_session_overrides(&key, None, None, BTreeMap::from([("code".into(), RoleEffort::High)]), None, 1).unwrap();
        assert_eq!(store.get_role_effort(&key).unwrap(), effort);
        // save_choices preserves role_effort.
        store.save_choices(&key, Some(Transport::Proxy), None, 3).unwrap();
        assert_eq!(store.get_role_effort(&key).unwrap(), effort);
        assert_eq!(store.get(&key).unwrap(), Some(Transport::Proxy));
    }

    #[test]
    fn resume_style_round_trip_and_transport_compatibility() {
        let dir = tempfile::tempdir().unwrap();
        let store = ResumeTransportStore::new(dir.path().to_path_buf());
        let key = Key::new("claude", "/store", "id-1").unwrap();
        store.save_choices(&key, None, Some("none".into()), 1).unwrap();
        assert_eq!(store.get_style(&key).unwrap().as_deref(), Some("none"));
        assert!(store.has_style_overrides("claude", "/store").unwrap());
        assert!(store.has_client_style_override("claude", Some("id-1")).unwrap());
        assert!(!store.has_overrides("claude", "/store").unwrap());
        assert!(!store.has_client_override("claude", None).unwrap());
        store.save(&key, Some(Transport::Proxy), 2).unwrap();
        assert_eq!(store.get_style(&key).unwrap().as_deref(), Some("none"));
        store.save_choices(&key, None, None, 3).unwrap();
        store.save_choices(&key, Some(Transport::Proxy), Some("old".into()), 2).unwrap();
        assert_eq!(store.get_style(&key).unwrap(), None);
        assert_eq!(store.get(&key).unwrap(), None);
        assert!(!store.has_style_overrides("claude", "/store").unwrap());
    }

    #[test]
    fn resume_transport_separates_keys_and_rejects_stale_writes() {
        let dir = tempfile::tempdir().unwrap();
        let store = ResumeTransportStore::new(dir.path().to_path_buf());
        let a = Key::new("claude", "/store/a", "id-1").unwrap();
        let b = Key::new("claude", "/store/b", "id-1").unwrap();
        let c = Key::new("opencode", "/store/a", "id-1").unwrap();
        store.save(&a, Some(crate::Transport::LocalOnly), 20).unwrap();
        store.save(&a, Some(crate::Transport::Proxy), 10).unwrap();
        assert_eq!(store.get(&a).unwrap(), Some(crate::Transport::LocalOnly));
        assert_eq!(store.get(&b).unwrap(), None);
        assert_eq!(store.get(&c).unwrap(), None);
        assert!(store.has_overrides("claude", "/store/a").unwrap());
        assert!(!store.has_overrides("claude", "/store/b").unwrap());
        store.save(&a, None, 30).unwrap();
        store.save(&a, Some(crate::Transport::Proxy), 20).unwrap();
        assert_eq!(store.get(&a).unwrap(), None);
        assert!(!store.has_overrides("claude", "/store/a").unwrap());
    }

    #[test]
    fn resume_transport_reserves_generation_before_out_of_order_exits() {
        let dir = tempfile::tempdir().unwrap();
        let store = ResumeTransportStore::new(dir.path().to_path_buf());
        let key = Key::new("claude", "/store", "id-1").unwrap();
        let older = store.reserve_generation().unwrap();
        let newer = store.reserve_generation().unwrap();
        assert!(newer > older);
        store.save(&key, Some(Transport::LocalOnly), newer).unwrap();
        store.save(&key, Some(Transport::Proxy), older).unwrap();
        assert_eq!(store.get(&key).unwrap(), Some(Transport::LocalOnly));
        let reopened = ResumeTransportStore::new(dir.path().to_path_buf());
        assert!(reopened.reserve_generation().unwrap() > newer);
    }

    #[cfg(unix)]
    #[test]
    fn resume_transport_rejects_a_linked_store_directory() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("target");
        std::fs::create_dir(&target).unwrap();
        let link = root.path().join("link");
        symlink(&target, &link).unwrap();
        let store = ResumeTransportStore::new(link);
        assert!(store.has_overrides("claude", "/store").is_err());
    }

    #[test]
    fn resume_transport_rejects_invalid_keys() {
        assert!(Key::new("", "/store", "id").is_err());
        assert!(Key::new("claude", "", "id").is_err());
        assert!(Key::new("claude", "/store", "../id").is_err());
    }
}
