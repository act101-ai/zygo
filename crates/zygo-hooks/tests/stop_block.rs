//! CC-6 review round 1 F1: one Stop-block renderer. `mail::stop_block_for` renders the M§7.1 block through the
//! client's `hook_output`; `mail::stop_block` is that render for the client of a value with no client.

use zygo_core::Agent;
use zygo_hooks::mail::{stop_block, stop_block_for};

/// The bytes of `json!({"decision": "block", "reason": delivery_line(3)}).to_string()`, the body of `stop_block` at
/// 523402a0 (`crates/zygo-hooks/src/mail.rs:119-121`).
const BLOCK_3: &str = r#"{"decision":"block","reason":"zygo: 3 new messages; read them with mail_read"}"#;

#[test]
fn stop_block_for_renders_through_the_client_spec() {
    for id in ["claude-code", "opencode"] {
        let spec = id.parse::<Agent>().unwrap().spec();
        assert_eq!(stop_block_for(spec, 3), BLOCK_3, "{id}");
    }
}

#[test]
fn stop_block_is_the_render_of_the_default_client() {
    assert_eq!(stop_block(3), stop_block_for(Agent::DEFAULT.spec(), 3));
    assert_eq!(stop_block(3), BLOCK_3);
}
