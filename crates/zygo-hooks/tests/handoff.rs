use zygo_core::Agent;
use zygo_core::hook::{HookInput, HookOutput};
use zygo_core::session_dir::SessionDir;

#[test]
fn threshold_missing_status_does_not_intervene() {
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().to_path_buf());
    dir.set_handoff_main("main").unwrap();
    zygo_core::handoff::set_threshold(&dir, Some(1)).unwrap();
    let input = HookInput::parse(Agent::DEFAULT, br#"{"hook_event_name":"PreToolUse","session_id":"main"}"#).unwrap();
    assert!(matches!(zygo_hooks::handoff::on_event(&input, &dir).unwrap(), HookOutput::None));
}
