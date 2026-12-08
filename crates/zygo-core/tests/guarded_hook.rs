//! `guarded` swaps no process-wide panic hook per call. The file holds one test function, so no other test of this
//! process sets a hook.
use std::cell::Cell;

use zygo_core::hook::{guarded, silent_while_flagged, HookOutput};

thread_local! { static CALLS: Cell<u32> = const { Cell::new(0) }; }

#[test]
fn guarded_leaves_the_panic_hook() {
    // The first call installs the flag-aware hook once; the test hook goes on top of it afterwards.
    let _ = guarded(&|_| Ok(HookOutput::None), b"");
    std::panic::set_hook(silent_while_flagged(|_| CALLS.with(|c| c.set(c.get() + 1))));
    let (out, code) = guarded(&|_| panic!("secret payload"), b"");
    let inside = CALLS.with(Cell::get);
    let _ = std::panic::catch_unwind(|| panic!("outside the guard"));
    let outside = CALLS.with(Cell::get);
    assert_eq!((out.as_str(), code), ("", 0));
    assert_eq!(inside, 0, "guarded did not silence its own panic");
    assert_eq!(outside, 1, "the hook of the process was lost");
}
