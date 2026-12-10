//! The idle rules of `probe.idle` (host 1.3.0): the core rules of the mail wake and `zygo down`
//! (`zygo_workspace::mail::wake::ready_at`) over the session folder `<sessions_dir>/<id>`.
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use zygo_plugin_host::{IdleAnswer, IdleProbe};
use zygo_workspace::mail::wake::{ready_at, Ready};
use zygo_workspace::state::valid_session_id;

struct CoreIdle {
    sessions_dir: PathBuf,
    now: Arc<dyn Fn() -> SystemTime + Send + Sync>,
}

impl IdleProbe for CoreIdle {
    fn idle(&self, session: &str, timeout: Duration) -> Result<IdleAnswer, String> {
        if !valid_session_id(session) {
            return Err("not a session id".to_string());
        }
        Ok(match ready_at(&self.sessions_dir.join(session), (self.now)(), timeout) {
            Ready::Idle => IdleAnswer::Idle,
            Ready::Busy => IdleAnswer::Busy,
            Ready::Quiet(left) => IdleAnswer::Quiet(u32::try_from(left.as_millis()).unwrap_or(u32::MAX)),
        })
    }
}

/// The prober of the core rules over the session folders of `sessions_dir`, at the system time.
pub fn core_idle(sessions_dir: PathBuf) -> Arc<dyn IdleProbe> {
    Arc::new(CoreIdle { sessions_dir, now: Arc::new(SystemTime::now) })
}

/// [`core_idle`] with the clock `now`, for a test.
#[doc(hidden)]
pub fn core_idle_at(sessions_dir: PathBuf, now: Arc<dyn Fn() -> SystemTime + Send + Sync>) -> Arc<dyn IdleProbe> {
    Arc::new(CoreIdle { sessions_dir, now })
}
