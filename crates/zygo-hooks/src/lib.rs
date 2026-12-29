pub mod agy_style;
pub mod bg;
pub mod execute_run;
pub mod handoff;
pub mod mail;
pub mod mail_sync;
pub mod pre_compact;
pub mod prompt;
pub mod session_start;
pub mod session_text;
pub mod statusline;
pub mod token;
pub mod trim;
pub mod workspace;

use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_core::session_dir::SessionDir;
use zygo_plugin_host::session::Session;

/// The plugins of the session `dir` for the HUD and the session text (plugin host design PH§6.3): `None` when
/// `plugins.json` is missing, does not parse or lists no plugin, so a session with no plugin starts no engine and its
/// bytes do not change.
///
/// The sessions get the one hardened git builder (PS-C1); the call limit of the point (50 ms for a segment) still
/// bounds each git run.
pub fn plugin_session(dir: &SessionDir, paths: &Paths) -> Option<Session> {
    if ActiveSet::load(dir).is_none_or(|s| s.plugins.is_empty()) {
        return None;
    }
    Some(Session::open(dir, paths, zygo_plugin_host::hardened_git()))
}

/// Whether the `[features]` key `toggle` was on at launch: the toggles of the active set (D21).
pub(crate) fn toggle_on(s: &Session, toggle: &str) -> bool {
    s.active().toggles.iter().any(|t| t == toggle)
}
