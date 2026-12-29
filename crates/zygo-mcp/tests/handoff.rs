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
    assert!(handoff::authorize(&dir, "main", "writer").unwrap().is_none(), "an unrecorded file must not arm");
    let mut published = tempfile::NamedTempFile::new_in(&dir.root).unwrap();
    published.write_all(&std::fs::read(dir.root.join("handoff.md")).unwrap()).unwrap();
    handoff::publish_file(&dir, "main", "writer", published).unwrap();
    let bytes = std::fs::read(dir.root.join("handoff.md")).unwrap();
    let mut substitute = tempfile::NamedTempFile::new_in(&dir.root).unwrap();
    substitute.write_all(&bytes).unwrap();
    substitute.persist(dir.root.join("handoff.md")).unwrap();
    assert!(handoff::authorize(&dir, "main", "writer").unwrap().is_none());
    let mut published = tempfile::NamedTempFile::new_in(&dir.root).unwrap();
    published.write_all(&bytes).unwrap();
    handoff::publish_file(&dir, "main", "writer", published).unwrap();
    let code = handoff::authorize(&dir, "main", "writer").unwrap().unwrap();
    let rebuilt = tools::build_from(&ctx, tools::TOOLS, |_| vec![], |_| vec![]).unwrap();
    let rebuilt_tool = rebuilt.iter().find(|t| t.def().name == "handoff").unwrap();
    assert_eq!(rebuilt_tool.call(json!({"session_id":"main","nonce":code})).unwrap()["state"], "pending");
    assert_eq!(invoke(&code)["state"], "rejected");
    assert_eq!(handoff::stopped(&dir, "other").unwrap(), None);
    assert_eq!(handoff::stopped(&dir, "main").unwrap().as_deref(), Some("writer"));
    assert_eq!(handoff::stopped(&dir, "main").unwrap(), None);
    assert!(handoff::authorize(&dir, "main", "writer").unwrap().is_none());

    let original = std::fs::read_to_string(dir.root.join("handoff.md")).unwrap().replace("nonce: writer", "nonce: newer");
    let mut replacement = tempfile::NamedTempFile::new_in(&dir.root).unwrap();
    replacement.write_all(original.as_bytes()).unwrap();
    replacement.persist(dir.root.join("handoff.md")).unwrap();
    assert!(handoff::authorize(&dir, "main", "newer").unwrap().is_none());
    let mut second = tempfile::NamedTempFile::new_in(&dir.root).unwrap();
    second.write_all(original.as_bytes()).unwrap();
    assert!(handoff::publish_file(&dir, "main", "newer", second).is_err());
    handoff::publish(&dir, Some(1), false).unwrap();
    assert_eq!(invoke("anything")["state"], "manual");
}

#[cfg(unix)]
#[test]
fn publication_rechecked_and_duplicate_requests_claim_once() {
    use std::io::Write;
    use zygo_core::{handoff, session_dir::SessionDir};

    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    dir.set_handoff_main("old").unwrap();
    handoff::publish(&dir, Some(1), true).unwrap();
    let make = |id: &str, nonce: &str| {
        let mut file = tempfile::NamedTempFile::new_in(&dir.root).unwrap();
        write!(file, "# Session handoff\n\nsession_id: {id}\n\nnonce: {nonce}\n\n").unwrap();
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
        file
    };
    handoff::publish_file(&dir, "old", "one", make("old", "one")).unwrap();
    dir.set_handoff_main("main").unwrap();
    assert!(handoff::authorize(&dir, "main", "one").unwrap().is_none());
    handoff::publish_file(&dir, "main", "two", make("main", "two")).unwrap();
    let code = handoff::authorize(&dir, "main", "two").unwrap().unwrap();
    make("main", "two").persist(dir.root.join("handoff.md")).unwrap();
    assert_eq!(handoff::request(&dir, "main", &code).unwrap(), "rejected");
    handoff::publish_file(&dir, "main", "three", make("main", "three")).unwrap();
    let code = handoff::authorize(&dir, "main", "three").unwrap().unwrap();
    let results = std::thread::scope(|scope| {
        let first = scope.spawn(|| handoff::request(&dir, "main", &code).unwrap());
        let second = scope.spawn(|| handoff::request(&dir, "main", &code).unwrap());
        [first.join().unwrap(), second.join().unwrap()]
    });
    assert_eq!(results.iter().filter(|s| **s == "pending").count(), 1);
    assert!(handoff::publish_file(&dir, "main", "four", make("main", "four")).is_err());
    make("main", "three").persist(dir.root.join("handoff.md")).unwrap();
    assert_eq!(handoff::stopped(&dir, "main").unwrap(), None);
}
