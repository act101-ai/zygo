pub mod bg;
pub mod mail;
pub mod mail_sync;
pub mod pre_compact;
pub mod prompt;
pub mod role_guard;
pub mod session_start;
pub mod session_text;
pub mod statusline;
pub mod token;
pub mod trim;
pub mod workspace;

use std::process::Command;
use std::sync::Arc;

use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_core::session_dir::SessionDir;
use zygo_plugin_host::session::Session;
use zygo_plugin_host::GitBuilder;

/// The plugins of the session `dir` for the HUD and the session text (plugin host design PH§6.3): `None` when
/// `plugins.json` is missing, does not parse or lists no plugin, so a session with no plugin starts no engine and its
/// bytes do not change.
///
/// These callers give a plugin no git: the hardened builder of the plugin store (`zygo_plugins::sync::git_command`,
/// PS-C1) is not a dependency of this crate, and a HUD segment has 50 ms. A `git.run` of a plugin here fails to start.
pub fn plugin_session(dir: &SessionDir, paths: &Paths) -> Option<Session> {
    if ActiveSet::load(dir).is_none_or(|s| s.plugins.is_empty()) {
        return None;
    }
    Some(Session::open(dir, paths, no_git()))
}

/// A git builder that gives a command with no program: its start fails, so the plugin gets an error and no git.
pub(crate) fn no_git() -> GitBuilder {
    Arc::new(|_: &std::path::Path| Command::new(""))
}

/// Whether the `[features]` key `toggle` was on at launch: the toggles of the active set (D21).
pub(crate) fn toggle_on(s: &Session, toggle: &str) -> bool {
    s.active().toggles.iter().any(|t| t == toggle)
}
