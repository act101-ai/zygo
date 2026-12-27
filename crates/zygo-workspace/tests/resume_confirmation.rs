use zygo_core::{paths::Paths, session_dir::SessionDir, Agent};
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

#[test]
fn mismatched_callback_does_not_read_mail_or_check_checkout() {
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().to_path_buf());
    let paths = Paths {
        config_file: temp.path().join("config"),
        cache_dir: temp.path().join("cache"),
        data_dir: temp.path().join("data"),
        sessions_dir: temp.path().join("sessions"),
        marketplaces_dir: temp.path().join("marketplaces"),
        plugin_store: temp.path().join("plugins"),
        approvals_file: temp.path().join("approvals"),
        usage_db: temp.path().join("usage"),
    };
    std::fs::write(dir.identity_selection_json(), r#"{"pending":true,"explicit":null,"fork":false,"expected":"requested"}"#).unwrap();
    let error = selection::bind_identity_at(&dir, &paths, "different", None, true).unwrap_err();
    assert!(error.to_string().contains("identity selection refused"));
    assert!(!paths.data_dir.exists());
    assert!(selection::identity_pending(&dir));
}
