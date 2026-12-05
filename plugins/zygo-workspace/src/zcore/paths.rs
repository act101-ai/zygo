#[cfg(not(target_arch = "wasm32"))]
use std::env;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub config_file: PathBuf,
    pub cache_dir: PathBuf,
    pub data_dir: PathBuf,
    pub sessions_dir: PathBuf,
    pub marketplaces_dir: PathBuf,
    pub plugin_store: PathBuf,
    pub approvals_file: PathBuf,
    pub usage_db: PathBuf,
}

#[cfg(not(target_arch = "wasm32"))]
fn var(name: &str) -> Option<PathBuf> {
    env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The OS home directory; the temp dir only if the OS gives none. Never a relative path.
#[cfg(not(target_arch = "wasm32"))]
fn os_home() -> PathBuf {
    env::home_dir().filter(|h| h.is_absolute()).unwrap_or_else(env::temp_dir)
}

/// The user config file when `ZYGO_CONFIG` is not set.
#[cfg(not(target_arch = "wasm32"))]
fn default_config_file() -> PathBuf {
    #[cfg(unix)]
    return var("HOME").unwrap_or_else(os_home).join(".config/zygo/config.toml");
    #[cfg(windows)]
    return var("APPDATA").unwrap_or_else(|| os_home().join("AppData").join("Roaming")).join("zygo").join("config.toml");
}

impl Paths {
    /// The folders and the file that hold zygo's own data for the lead guard (lead quick-edit design L§6.4 step 3b):
    /// the cache root (it holds each session directory), the folder of the default user config file (read from the
    /// environment, whatever `ZYGO_CONFIG` says), and the config file in use.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn own_data(&self) -> Vec<PathBuf> {
        let mut roots = vec![self.cache_dir.clone(), self.config_file.clone()];
        roots.extend(default_config_file().parent().map(Path::to_path_buf));
        roots
    }

    /// In the component: the folders of the host roots `workspace` (`<state>/workspaces`) and `workspace-cache`
    /// (`<cache>/workspaces`), the only zygo folders the plugin is given (`fs = ["workspace"]`); the data folder is
    /// the parent of the state folder, as for the default `~/.local/share/zygo` and `~/.local/state/zygo` pair. The
    /// approvals file is read and written through the host (`approvals`), not by this path.
    #[cfg(target_arch = "wasm32")]
    pub fn from_env() -> Paths {
        use crate::bindings::zygo::host1_1_0::invocation::root_path;
        let root = |name: &str| root_path(name).map(PathBuf::from).unwrap_or_default();
        let workspaces = root("workspace");
        let state = workspaces.parent().map(Path::to_path_buf).unwrap_or_default();
        let cache_dir = root("workspace-cache").parent().map(Path::to_path_buf).unwrap_or_default();
        let data_dir = state.parent().map(|p| p.join("share/zygo")).unwrap_or_default();
        Paths {
            // The component reads no config file by its path (`core-config`); this is the default path of the core.
            config_file: crate::pool::home().map(|h| h.join(".config/zygo/config.toml")).unwrap_or_else(|| data_dir.join("config.toml")),
            sessions_dir: cache_dir.join("sessions"),
            marketplaces_dir: cache_dir.join("marketplaces"),
            plugin_store: data_dir.join("plugins"),
            approvals_file: data_dir.join("approvals.toml"),
            usage_db: data_dir.join("usage.db"),
            cache_dir,
            data_dir,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_env() -> Paths {
        #[cfg(unix)]
        let (config_file, cache_dir, data_dir) = {
            let home = var("HOME").unwrap_or_else(os_home);
            (var("ZYGO_CONFIG").unwrap_or_else(|| home.join(".config/zygo/config.toml")), home.join(".cache/zygo"), home.join(".local/share/zygo"))
        };
        #[cfg(windows)]
        let (config_file, cache_dir, data_dir) = {
            let appdata = var("APPDATA").unwrap_or_else(|| os_home().join("AppData").join("Roaming"));
            let local = var("LOCALAPPDATA").unwrap_or_else(|| os_home().join("AppData").join("Local"));
            (var("ZYGO_CONFIG").unwrap_or_else(|| appdata.join("zygo").join("config.toml")), local.join("zygo").join("cache"), local.join("zygo"))
        };
        Paths {
            sessions_dir: cache_dir.join("sessions"),
            marketplaces_dir: cache_dir.join("marketplaces"),
            plugin_store: data_dir.join("plugins"),
            approvals_file: data_dir.join("approvals.toml"),
            usage_db: data_dir.join("usage.db"),
            config_file,
            cache_dir,
            data_dir,
        }
    }

    /// The state directory (workspaces design W§7.1): `home/.local/state/zygo` when `data_dir` is
    /// `home/.local/share/zygo`; in every other case `data_dir/state`.
    pub fn state_dir_in(&self, home: Option<&Path>) -> PathBuf {
        match home {
            Some(h) if self.data_dir == h.join(".local/share/zygo") => h.join(".local/state/zygo"),
            _ => self.data_dir.join("state"),
        }
    }

    /// In the component: the parent of the host root `workspace`.
    #[cfg(target_arch = "wasm32")]
    pub fn state_dir(&self) -> PathBuf {
        crate::bindings::zygo::host1_1_0::invocation::root_path("workspace")
            .map(PathBuf::from)
            .and_then(|w| w.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| self.data_dir.join("state"))
    }

    /// `state_dir_in` with the home directory that `from_env` uses.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn state_dir(&self) -> PathBuf {
        self.state_dir_in(Some(&var("HOME").unwrap_or_else(os_home)))
    }

    /// The durable state of every workspace (W§7.1).
    pub fn workspaces_dir(&self) -> PathBuf {
        self.state_dir().join("workspaces")
    }

    /// The cache files of every workspace (W§7.1).
    pub fn workspace_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("workspaces")
    }

    /// The directory of Claude account `name` (auth providers design A§5.5): `<data_dir>/auth/claude/<name>`, the
    /// `CLAUDE_CONFIG_DIR` that Claude Code launches with. The caller passes a name that [`valid_account_name`] accepts.
    pub fn claude_account_dir(&self, name: &str) -> PathBuf {
        self.data_dir.join("auth").join(CLAUDE_KIND).join(name)
    }
}

/// The text of the provider kind `claude` (auth providers design A-D17): its config text, its `zygo auth` provider
/// and its folder under `<data_dir>/auth/`. It is a provider kind, not a client name.
pub const CLAUDE_KIND: &str = "claude";

/// An account name (auth providers design A§5.5): 1 to 48 of `[A-Za-z0-9._-]`, the first not `.`, and not `default`
/// (reserved). So a name is one path component: never `.`, `..`, a separator or an empty name.
pub fn valid_account_name(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && !s.starts_with('.')
        && s != "default"
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// `p` without the Windows verbatim prefix when the plain form names the same file: `\\?\C:\x` → `C:\x`,
/// `\\?\UNC\host\share\x` → `\\host\share\x`. Other paths, and every path on other systems, are returned as is.
/// `canonicalize` gives verbatim paths on Windows; git, `cmd.exe` and other programs refuse or misread them.
pub fn plain(p: &std::path::Path) -> PathBuf {
    let Some(s) = p.to_str() else { return p.to_path_buf() };
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        if !rest.split('\\').any(|c| c == "." || c == "..") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        let b = rest.as_bytes();
        let disk = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
        // A component that a plain path would read differently (`.`, `..`, a trailing dot or space) keeps the prefix.
        let odd =
            rest[3.min(rest.len())..].split('\\').filter(|c| !c.is_empty()).any(|c| c == "." || c == ".." || c.ends_with('.') || c.ends_with(' '));
        if disk && !odd && !rest.contains('/') {
            return PathBuf::from(rest);
        }
    }
    p.to_path_buf()
}

/// `std::fs::canonicalize` followed by `plain`.
pub fn canonical(p: &std::path::Path) -> std::io::Result<PathBuf> {
    crate::sys::canonical(p).map(|c| plain(&c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_account_name_takes_one_plain_component() {
        for ok in ["work", "a", "Work.2_x-y", "a..b", &"x".repeat(48)] {
            assert!(valid_account_name(ok), "{ok:?}");
        }
        let long = "x".repeat(49);
        for bad in ["", ".", "..", ".hidden", "../x", "a/b", "a\\b", "default", "a b", "caf\u{e9}", "a:b", long.as_str()] {
            assert!(!valid_account_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn claude_account_dir_is_under_the_data_dir() {
        let p = Paths {
            config_file: "/c/config.toml".into(),
            cache_dir: "/c".into(),
            data_dir: "/d".into(),
            sessions_dir: "/c/sessions".into(),
            marketplaces_dir: "/c/m".into(),
            plugin_store: "/d/plugins".into(),
            approvals_file: "/d/approvals.toml".into(),
            usage_db: "/d/usage.db".into(),
        };
        assert_eq!(p.claude_account_dir("work"), Path::new("/d").join("auth").join("claude").join("work"));
    }
}
