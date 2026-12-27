use zygo_core::Agent;
use zygo_workspace::selection;
use zygo_workspace::state::{MemberRecord, Pending, Workspace};

#[test]
fn requested_resume_rejects_a_different_callback() {
    let mut ws = Workspace::new("0123456789abcdef");
    let mut member = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
    member.name = Some("agent".into());
    member.pending = Some(Pending {
        zygo_session: "launch".into(),
        agent_session: Some("requested".into()),
        own_session: true,
        ..Default::default()
    });
    ws.members.insert("kabcdefgh".into(), member);

    assert!(selection::commit(&mut ws, "kabcdefgh", "launch", "different", None, false).is_none());
}
