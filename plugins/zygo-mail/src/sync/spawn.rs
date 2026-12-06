//! The start of the sync child and its rate limit (mail sync design S§8.1, S§8.4, S§15). The hook path and
//! `zygo mail watch` start a child when `now - last_start >= sync_gap` and write `mail/sync/last_start` before the
//! spawn; a send starts one with no gap and writes no `last_start`. Only a detached thread waits for the child (to reap it); nothing here
//! runs git.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::sync::env::{Env, Spawner};
use crate::sync::state::{read_last_start, write_last_start, SyncPaths};

/// S§8.1: the production [`Spawner`]: `zygo mail sync --ws-id <id> --background` as a detached child of the running
/// zygo binary (`spawn.start`, D44): a new session (`setsid`), cwd `/`, stdin, stdout and stderr null; the host reaps
/// it, so no zombie stays in a long-lived caller such as `zygo mcp` (MS-19 F1).
#[derive(Debug, Clone, Copy, Default)]
pub struct ChildSpawner;

impl Spawner for ChildSpawner {
    fn spawn_sync(&self, ws_id: &str) -> std::io::Result<()> {
        crate::sync::sys::get().spawn_sync(ws_id).map_err(std::io::Error::other)
    }
}

/// The whole seconds of `now` since the Unix epoch; `0` before it.
fn unix_secs(now: SystemTime) -> u64 {
    now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// S§8.4: `true` when no `last_start` is read, when `now - last_start >= gap`, or when `last_start` is later than
/// `now` (a clock set back, or a corrupt file).
pub fn due(sp: &SyncPaths, now: SystemTime, gap: Duration) -> bool {
    let Some(last) = read_last_start(sp) else { return true };
    unix_secs(now).checked_sub(last).is_none_or(|d| d >= gap.as_secs())
}

/// S§8.1, S§8.4: starts the sync child of `ws_id`. With `Some(gap)` (the hooks, `zygo mail watch`) it starts one only
/// when [`due`], and writes `last_start` first; a failed write gives one `log` line and no child. With `None` (a send)
/// it starts one with no gap and reads and writes no `last_start` (S§15). A child that cannot start gives one `log`
/// line.
pub fn trigger(env: &Env, ws_id: &str, gap: Option<Duration>, log: &dyn Fn(&str)) {
    let sp = match SyncPaths::new(&env.paths, ws_id) {
        Ok(sp) => sp,
        Err(e) => return log(&format!("cannot start the mail sync child: {e}")),
    };
    if let Some(gap) = gap {
        let now = env.clock.now();
        if !due(&sp, now, gap) {
            return;
        }
        if let Err(e) = write_last_start(&sp, unix_secs(now)) {
            return log(&format!("cannot write mail/sync/last_start: {e}"));
        }
    }
    if let Err(e) = env.spawner.spawn_sync(ws_id) {
        log(&format!("cannot start the mail sync child: {e}"));
    }
}
