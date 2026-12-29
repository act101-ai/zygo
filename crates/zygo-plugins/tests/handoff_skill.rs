use zygo_plugins::embedded;

#[test]
fn installed_handoff_skill_has_manual_reentry_contract() {
    let files = embedded::files();
    let skill = files.iter().find(|(path, _)| path == "skills/handoff/SKILL.md").expect("installed handoff skill");
    let text = std::str::from_utf8(&skill.1).unwrap();
    for required in [
        "name: handoff", "zygo handoff-file", "ZYGO_SESSION_DIR", "goal", "done", "constraints",
        "permissions", "decisions", "assumptions", "repository", "branch", "changes", "checks",
        "duties", "blockers", "questions", "next_action", "graph_reentry", "program", "skill",
        "reentry", "verify", "/clear", "secrets", "transcript",
    ] {
        assert!(text.contains(required), "missing {required}");
    }
    assert!(!files.iter().any(|(path, _)| path == "commands/handoff-file.md"));
    if zygo_core::verbs::VERB_SPECS.iter().any(|verb| verb.name == "handoff") {
        assert!(files.iter().any(|(path, _)| path == "commands/handoff.md"));
    }
}
