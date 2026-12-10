//! The time budget of one hook call (M§7.3 "Waits"; AU56). The host limit of the hook is 4500 ms
//! (`zygo/plugin.toml`); the waits of one call (the lock waits of 1 s each, the tmux calls of 2 s each, the child of the
//! own-pane wake) add up to more, so they share one budget: each wait is cut to the time left.
use std::time::Duration;

/// The time that the waits of one hook call may use together. The rest of the 4500 ms is for the start of the call and
/// the reply (PH§6.5: a call past the limit is a fault and its reply is dropped).
pub const CALL_BUDGET: Duration = Duration::from_millis(3500);

thread_local! {
    static CALL_END: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// The budget of one hook call; the budget ends when this value drops, on each path of the call.
#[must_use = "the budget of the call ends when the guard drops"]
pub struct CallBudget(());

impl Drop for CallBudget {
    fn drop(&mut self) {
        CALL_END.with(|e| e.set(None));
    }
}

/// Starts the budget of one hook call: from now until the guard drops, every wait that passes through [`bound`]
/// shares [`CALL_BUDGET`]. A reused plugin instance gets a new budget for each call and none between calls.
pub fn start_call() -> CallBudget {
    CALL_END.with(|e| e.set(Some(std::time::Instant::now() + CALL_BUDGET)));
    CallBudget(())
}

/// `wait` cut to the time that is left of the hook call; `wait` itself when no call budget runs (a verb, a sender).
pub fn bound(wait: Duration) -> Duration {
    CALL_END.with(|e| e.get()).map_or(wait, |end| wait.min(end.saturating_duration_since(std::time::Instant::now())))
}
