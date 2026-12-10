//! The idle answer of a member for the wake (M§7.3): [`ready_at`] and [`Ready`]. The wake itself is in the plugin
//! `zygo-mail` (`plugins/zygo-mail/src/wake.rs`); the core holds only the AU26 rule that `probe.idle` serves.
use std::path::Path;
use std::time::{Duration, SystemTime};

use zygo_core::session_dir::SessionDir;
use zygo_proxy::client::SessionClient;

use crate::activity;
use crate::drain::{self, Idle};

/// The AU26 answer for a member at the wake time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ready {
    Idle,
    Busy,
    /// Only the rule 3 time test fails; the value is the rest of the quiet window ([`drain::quiet_left`]).
    Quiet(Duration),
}

/// The AU26 answer for the member of the live session folder `session_dir` at `now` (M§7.3): `Busy` when the
/// session's `settings.json` turns hooks off (FIX-24); else `activity.json` (read with no lock; nothing is written,
/// M§9) and one proxy status call bounded by `status_bound` go through [`drain::idle`] (`Idle` or `IdleRuleSkipped`:
/// `Idle`), then [`drain::quiet_left`] (`Some`: `Quiet`); every other answer, a status that cannot be read among them,
/// is `Busy`.
pub fn ready_at(session_dir: &Path, now: SystemTime, status_bound: Duration) -> Ready {
    let sd = SessionDir::new(session_dir.to_path_buf());
    if drain::hooks_off(&sd) {
        return Ready::Busy;
    }
    let act = activity::read(&sd).map_err(|e| e.to_string());
    let status = SessionClient::from_session_dir(session_dir)
        .map_err(|e| e.to_string())
        .and_then(|c| c.timeout(status_bound).status().map_err(|e| e.to_string()));
    let (act, status) = (act.as_ref().map_err(String::as_str), status.as_ref().map_err(String::as_str));
    match drain::idle(act, status, now) {
        Idle::Idle | Idle::IdleRuleSkipped => Ready::Idle,
        _ => drain::quiet_left(act, status, now).map_or(Ready::Busy, Ready::Quiet),
    }
}
