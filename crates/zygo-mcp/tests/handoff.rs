#[test]
fn handoff_tool_is_registered() {
    assert!(zygo_mcp::tools::TOOLS.iter().any(|row| row.names.contains(&"handoff")));
}

#[cfg(unix)]
#[test]
fn registered_tool_requires_authorization_and_claims_once() {
    use serde_json::json;
    use std::io::Write;
    use zygo_core::{handoff, session_dir::SessionDir, Agent};
    use zygo_mcp::{tool::McpCtx, tools};

    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    dir.set_handoff_main("main").unwrap();
    handoff::publish(&dir, Some(1), true).unwrap();
    let mut file = tempfile::NamedTempFile::new_in(&dir.root).unwrap();
    write!(file, "# Session handoff\n\nsession_id: main\n\nnonce: writer\n\n").unwrap();
    for key in [
        "goal",
        "done",
        "constraints",
        "permissions",
        "decisions",
        "assumptions",
        "repository",
        "branch",
        "changes",
        "checks",
        "duties",
        "blockers",
        "questions",
        "next_action",
        "graph_reentry",
    ] {
        write!(file, "## {key}\n\nvalue\n\n").unwrap();
    }
    file.persist(dir.root.join("handoff.md")).unwrap();
    let ctx = McpCtx { agent: Agent::DEFAULT, features: Default::default(), session_dir: Some(dir.clone()) };
    let tools = tools::build_from(&ctx, tools::TOOLS, |_| vec![], |_| vec![]).unwrap();
    let tool = tools.iter().find(|t| t.def().name == "handoff").unwrap();
    let invoke = |nonce: &str| tool.call(json!({"session_id":"main","nonce":nonce})).unwrap();
    assert_eq!(invoke("writer")["state"], "manual");
    let code = handoff::authorize(&dir, "main", "writer").unwrap().unwrap();
    assert_eq!(invoke(&code)["state"], "pending");
    assert_eq!(invoke(&code)["state"], "rejected");
    assert_eq!(handoff::stopped(&dir, "other").unwrap(), None);
    assert_eq!(handoff::stopped(&dir, "main").unwrap().as_deref(), Some("writer"));
    assert_eq!(handoff::stopped(&dir, "main").unwrap(), None);
    assert!(handoff::authorize(&dir, "main", "writer").unwrap().is_none());

    let original = std::fs::read_to_string(dir.root.join("handoff.md")).unwrap().replace("nonce: writer", "nonce: newer");
    let mut replacement = tempfile::NamedTempFile::new_in(&dir.root).unwrap();
    replacement.write_all(original.as_bytes()).unwrap();
    replacement.persist(dir.root.join("handoff.md")).unwrap();
    let code = handoff::authorize(&dir, "main", "newer").unwrap().unwrap();
    let mut substitution = tempfile::NamedTempFile::new_in(&dir.root).unwrap();
    substitution.write_all(original.as_bytes()).unwrap();
    substitution.persist(dir.root.join("handoff.md")).unwrap();
    assert_eq!(invoke(&code)["state"], "rejected");
    handoff::publish(&dir, Some(1), false).unwrap();
    assert_eq!(invoke("anything")["state"], "manual");
}
