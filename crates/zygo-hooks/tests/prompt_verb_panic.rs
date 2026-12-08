//! A verb that panics on the worker thread of `zygo hook prompt` gives one stderr line (C6): the process panic hook
//! stays silent for the worker, and `guarded` writes the line. The file holds one test function, so no other test of
//! this process sets a hook.
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use zygo_core::hook::{guarded, silent_while_flagged, HookInput, HookOutput};

static CALLS: AtomicU32 = AtomicU32::new(0);

fn verb(_: &str, _: &str) -> anyhow::Result<String> {
    panic!("verb panicked")
}

#[test]
fn a_panicking_verb_does_not_reach_the_process_panic_hook() {
    // The first call installs the flag-aware hook once; the counting hook goes on top of it afterwards.
    let _ = guarded(&|_| Ok(HookOutput::None), b"");
    std::panic::set_hook(silent_while_flagged(|_| {
        CALLS.fetch_add(1, Ordering::SeqCst);
    }));
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/claude-code/hooks/UserPromptSubmit-main.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).expect("fixture")).expect("json");
    v["prompt"] = serde_json::json!("/zygo:status");
    let input = HookInput::parse("claude-code".parse().expect("agent"), v.to_string().as_bytes()).expect("input");
    let (out, code) = guarded(&|_| zygo_hooks::prompt::run_with(&input, Some(verb), Duration::from_secs(5)), b"");
    assert_eq!((out.as_str(), code), ("", 0));
    assert_eq!(CALLS.load(Ordering::SeqCst), 0, "the verb thread wrote its own panic line");
}
