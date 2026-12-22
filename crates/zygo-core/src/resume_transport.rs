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
    profile: Option<String>,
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
        self.locked(|entries| Ok((next_generation(&self.dir, entries)?, false)))
    }

    pub fn get(&self, key: &Key) -> io::Result<Option<Transport>> {
        self.locked(|entries| Ok((entries.iter().find(|e| &e.key == key).and_then(|e| e.transport), false)))
    }

    /// The profile recorded for a conversation mode entry, or `None` when absent or written by an older zygo.
    pub fn get_profile(&self, key: &Key) -> io::Result<Option<String>> {
        self.locked(|entries| Ok((entries.iter().find(|e| &e.key == key).and_then(|e| e.profile.clone()), false)))
    }

    pub fn has_transport(&self, client: &str, store: &str, transport: Transport) -> io::Result<bool> {
        self.locked(|entries| Ok((entries.iter().any(|e| e.key.client == client && e.key.store == store && e.transport == Some(transport)), false)))
    }

    pub fn has_client_transport(&self, client: &str, transport: Transport) -> io::Result<bool> {
        self.locked(|entries| Ok((entries.iter().any(|e| e.key.client == client && e.transport == Some(transport)), false)))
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

    /// Record that `key` belongs to proxy mode with optional `profile` (AP§9.1), preserving existing style, work size,
    /// and role effort choices without advancing `generation` past a launching session's reserved generation. Returns
    /// `true` if the store changed; repeats with the same transport and profile are no-ops.
    pub fn record_proxy_mode(&self, key: &Key, profile: Option<String>) -> io::Result<bool> {
        self.locked(|entries| {
            if let Some(entry) = entries.iter().find(|e| &e.key == key)
                && entry.transport == Some(Transport::Proxy)
                && (profile.is_none() || entry.profile == profile)
            {
                return Ok((false, false));
            }
            if let Some(entry) = entries.iter_mut().find(|e| &e.key == key) {
                entry.transport = Some(Transport::Proxy);
                if profile.is_some() {
                    entry.profile = profile;
                }
            } else {
                entries.push(Entry {
                    key: key.clone(),
                    transport: Some(Transport::Proxy),
                    profile,
                    style: None,
                    work_size: None,
                    role_effort: BTreeMap::new(),
                    // 0 is strictly less than every generation returned by `reserve_generation()` (>= 1),
                    // so the launching session's exit-time `save_choices_preserving_transport` still applies.
                    generation: 0,
                });
            }
            Ok((true, true))
        })
    }

    /// Save a transport without changing an existing profile, style, work size, or role effort choice.
    pub fn save(&self, key: &Key, transport: Option<Transport>, generation: u64) -> io::Result<()> {
        self.save_inner(key, Some(transport), None, None, None, None, generation)
    }

    /// Save transport and style choices under one lock without changing an existing profile, work size, or role effort choice.
    pub fn save_choices(&self, key: &Key, transport: Option<Transport>, style: Option<String>, generation: u64) -> io::Result<()> {
        self.save_inner(key, Some(transport), None, Some(style), None, None, generation)
    }

    /// Save transport, style, role effort, and work size choices under one lock without changing an existing profile.
    /// Resets remain as tombstones.
    pub fn save_session_overrides(
        &self,
        key: &Key,
        transport: Option<Transport>,
        style: Option<String>,
        role_effort: BTreeMap<String, RoleEffort>,
        work_size: Option<String>,
        generation: u64,
    ) -> io::Result<()> {
        self.save_inner(key, Some(transport), None, Some(style), Some(role_effort), Some(work_size), generation)
    }

    /// Save style, role effort, and work size choices without modifying an existing transport or profile mode record.
    pub fn save_choices_preserving_transport(
        &self,
        key: &Key,
        style: Option<String>,
        role_effort: BTreeMap<String, RoleEffort>,
        work_size: Option<String>,
        generation: u64,
    ) -> io::Result<()> {
        self.save_inner(key, None, None, Some(style), Some(role_effort), Some(work_size), generation)
    }

    #[allow(clippy::too_many_arguments)]
    fn save_inner(
        &self,
        key: &Key,
        transport: Option<Option<Transport>>,
        profile: Option<Option<String>>,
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
                if let Some(transport) = transport {
                    entry.transport = transport;
                }
                if let Some(profile) = profile {
                    entry.profile = profile;
                }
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
                    transport: transport.flatten(),
                    profile: profile.flatten(),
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

/// Normalize a native history store path (resolving `.` and `..` components without touching the filesystem).
pub fn normalize_store_path(path: PathBuf) -> Option<String> {
    let mut normalized = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(part.as_os_str()),
        }
    }
    normalized.into_os_string().into_string().ok()
}

fn next_generation(dir: &std::path::Path, entries: &[Entry]) -> io::Result<u64> {
    let path = dir.join("generation");
    let previous = if regular_or_missing(&path)? { fs::read_to_string(&path)?.parse::<u64>().map_err(io::Error::other)? } else { 0 };
    let previous = entries.iter().map(|entry| entry.generation).max().unwrap_or(0).max(previous);
    let generation = previous.checked_add(1).ok_or_else(|| io::Error::other("resume transport generation exhausted"))?;
    crate::session_dir::write_atomic(&path, generation.to_string().as_bytes()).map_err(io::Error::other)?;
    Ok(generation)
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

    #[test]
    fn resume_profile_round_trip_legacy_file_and_preservation() {
        let dir = tempfile::tempdir().unwrap();
        let store = ResumeTransportStore::new(dir.path().to_path_buf());
        let key = Key::new("agy", "/home/u/.gemini/antigravity-cli", "11111111-1111-4111-8111-111111111111").unwrap();

        // Older store.json lacking `profile` field still reads cleanly.
        let legacy = serde_json::json!([{
            "key": {"client": "agy", "store": "/home/u/.gemini/antigravity-cli", "id": "11111111-1111-4111-8111-111111111111"},
            "transport": "proxy",
            "generation": 1
        }]);
        std::fs::write(dir.path().join("store.json"), serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert_eq!(store.get(&key).unwrap(), Some(Transport::Proxy));
        assert_eq!(store.get_profile(&key).unwrap(), None);
        assert!(store.has_transport("agy", "/home/u/.gemini/antigravity-cli", Transport::Proxy).unwrap());
        assert!(!store.has_transport("agy", "/home/u/.gemini/antigravity-cli", Transport::LocalOnly).unwrap());

        // Recording proxy mode with profile writes transport + profile without bumping generation.
        assert!(store.record_proxy_mode(&key, Some("work".into())).unwrap());
        assert_eq!(store.get(&key).unwrap(), Some(Transport::Proxy));
        assert_eq!(store.get_profile(&key).unwrap().as_deref(), Some("work"));
        // Repeating with identical transport + profile is a no-op.
        assert!(!store.record_proxy_mode(&key, Some("work".into())).unwrap());

        // Switching to another profile updates profile.
        assert!(store.record_proxy_mode(&key, Some("other".into())).unwrap());
        assert_eq!(store.get_profile(&key).unwrap().as_deref(), Some("other"));

        // Existing save methods preserve profile.
        let g = store.reserve_generation().unwrap();
        store.save(&key, Some(Transport::Proxy), g).unwrap();
        assert_eq!(store.get_profile(&key).unwrap().as_deref(), Some("other"));
        let g = store.reserve_generation().unwrap();
        store.save_choices(&key, Some(Transport::Proxy), Some("brief".into()), g).unwrap();
        assert_eq!(store.get_profile(&key).unwrap().as_deref(), Some("other"));
        let g = store.reserve_generation().unwrap();
        store.save_session_overrides(&key, Some(Transport::Proxy), Some("brief".into()), BTreeMap::new(), Some("s".into()), g).unwrap();
        assert_eq!(store.get_profile(&key).unwrap().as_deref(), Some("other"));

        // save_choices_preserving_transport keeps transport + profile even when style is updated.
        let g = store.reserve_generation().unwrap();
        store.save_choices_preserving_transport(&key, Some("concise".into()), BTreeMap::new(), None, g).unwrap();
        assert_eq!(store.get(&key).unwrap(), Some(Transport::Proxy));
        assert_eq!(store.get_profile(&key).unwrap().as_deref(), Some("other"));
        assert_eq!(store.get_style(&key).unwrap().as_deref(), Some("concise"));

        // A style-only entry (transport: None) does NOT count as a Proxy transport entry.
        let style_key = Key::new("agy", "/home/u/.gemini/antigravity-cli", "22222222-2222-4222-8222-222222222222").unwrap();
        let g = store.reserve_generation().unwrap();
        store.save_choices_preserving_transport(&style_key, Some("none".into()), BTreeMap::new(), None, g).unwrap();
        assert_eq!(store.get(&style_key).unwrap(), None);
        assert_eq!(store.get_profile(&style_key).unwrap(), None);
        assert!(!store.has_transport("agy", "/home/u/.gemini/antigravity-cli-other", Transport::Proxy).unwrap());
        let only_style_store = "/home/u/.gemini/antigravity-cli-style-only";
        let style_only_key = Key::new("agy", only_style_store, "33333333-3333-4333-8333-333333333333").unwrap();
        let g = store.reserve_generation().unwrap();
        store.save_choices_preserving_transport(&style_only_key, Some("none".into()), BTreeMap::new(), None, g).unwrap();
        assert!(!store.has_transport("agy", only_style_store, Transport::Proxy).unwrap());
        assert!(store.has_client_transport("agy", Transport::Proxy).unwrap());
        assert!(!store.has_client_transport("opencode", Transport::Proxy).unwrap());

        // record_proxy_mode preserves existing style on the entry.
        assert!(store.record_proxy_mode(&style_only_key, Some("work".into())).unwrap());
        assert_eq!(store.get(&style_only_key).unwrap(), Some(Transport::Proxy));
        assert_eq!(store.get_profile(&style_only_key).unwrap().as_deref(), Some("work"));
        assert_eq!(store.get_style(&style_only_key).unwrap().as_deref(), Some("none"));
    }

    #[test]
    fn record_proxy_mode_does_not_drop_exit_time_session_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let store = ResumeTransportStore::new(dir.path().to_path_buf());
        let key = Key::new("agy", "/home/u/.gemini/antigravity-cli", "44444444-4444-4444-8444-444444444444").unwrap();
        let effort = BTreeMap::from([("code".into(), RoleEffort::High)]);

        // Fresh conversation: launcher reserves generation G, hook records proxy mode mid-session, launcher exits with G.
        let g = store.reserve_generation().unwrap();
        assert!(store.record_proxy_mode(&key, Some("work".into())).unwrap());
        store.save_choices_preserving_transport(&key, Some("concise".into()), effort.clone(), Some("small".into()), g).unwrap();
        assert_eq!(store.get(&key).unwrap(), Some(Transport::Proxy));
        assert_eq!(store.get_profile(&key).unwrap().as_deref(), Some("work"));
        assert_eq!(store.get_style(&key).unwrap().as_deref(), Some("concise"));
        assert_eq!(store.get_work_size(&key).unwrap().as_deref(), Some("small"));
        assert_eq!(store.get_role_effort(&key).unwrap(), effort);

        // Resumed conversation with another profile: launcher reserves G2 > G, hook switches profile, launcher exits with G2.
        let g2 = store.reserve_generation().unwrap();
        let effort2 = BTreeMap::from([("lead".into(), RoleEffort::Low)]);
        assert!(store.record_proxy_mode(&key, Some("other".into())).unwrap());
        store.save_choices_preserving_transport(&key, Some("brief".into()), effort2.clone(), Some("large".into()), g2).unwrap();
        assert_eq!(store.get(&key).unwrap(), Some(Transport::Proxy));
        assert_eq!(store.get_profile(&key).unwrap().as_deref(), Some("other"));
        assert_eq!(store.get_style(&key).unwrap().as_deref(), Some("brief"));
        assert_eq!(store.get_work_size(&key).unwrap().as_deref(), Some("large"));
        assert_eq!(store.get_role_effort(&key).unwrap(), effort2);
    }
}
