//! K§6.1.2 concern 8 (CC-8): the resume kind, the saved config folder and the turn end of each client.
use zygo_core::client::{ResumeKind, TurnEnd};
use zygo_core::{Agent, ClientSpec};

fn spec(id: &str) -> &'static ClientSpec {
    id.parse::<Agent>().unwrap().spec()
}

#[test]
fn client_specs_hold_the_concern_8_values() {
    let c = spec("claude-code");
    assert_eq!(c.resume, ResumeKind::Preassign);
    assert_eq!(c.config_dir_env, Some("CLAUDE_CONFIG_DIR"));
    assert_eq!(c.turn_end, TurnEnd::StopBlock);
    let o = spec("opencode");
    assert_eq!(o.resume, ResumeKind::Capture);
    assert_eq!(o.config_dir_env, None);
    assert_eq!(o.turn_end, TurnEnd::Wake);
}
