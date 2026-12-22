//! The guards of `zygo-work` on the build machine (PH-24): `scope` and `trailers` with the facts of the core's guard
//! seam; the other four allow a `PreToolUse` call. The no-change proof through the host is
//! `crates/zygo-work/tests/guards.rs`.

use std::path::Path;

use zygo_work::guard::{check, Level, Verdict};
use zygo_work::StdHost;

fn host(root: &Path, agent: &str) -> StdHost {
    let facts =
        serde_json::json!({"agent": agent, "has_agent_id": true, "cwd": root.join("repo"), "session": "S1", "temp_roots": [root.join("tmp")]});
    StdHost { facts: Some(facts.to_string()), ..StdHost::new(root.join("session")) }
}

fn setup() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    for d in ["repo/.git", "repo/src", "session/work", "tmp"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    std::fs::write(root.join("session/work/a1.begin.json"), r#"{"unit":"beads:bd-1","round":1,"files":["src/a.rs","docs/"]}"#).unwrap();
    t
}

#[test]
fn scope_judges_an_edit_against_the_files_of_the_open_unit() {
    let t = setup();
    let root = t.path().canonicalize().unwrap();
    let h = host(&root, "a1");
    let edit = |p: &Path| serde_json::json!({"file_path": p, "old_string": "a", "new_string": "b"}).to_string();
    let text = "zygo: `src/b.rs` is not in this unit's files; if the change is needed, report it.";
    assert_eq!(check(&h, "scope", "Edit", &edit(&root.join("repo/src/b.rs")), Level::Notify), Verdict::Notify(text.into()));
    assert_eq!(
        check(&h, "scope", "Edit", &edit(&root.join("repo/src/b.rs")), Level::Enforce),
        Verdict::Deny(format!("{text} Ask the lead to widen the brief."))
    );
    for listed in ["repo/src/a.rs", "repo/docs/x.md", "tmp/x"] {
        assert_eq!(check(&h, "scope", "Write", &edit(&root.join(listed)), Level::Enforce), Verdict::Allow, "{listed}");
    }
    // No open unit (another agent), or the lead: no scope.
    assert_eq!(check(&host(&root, "a2"), "scope", "Edit", &edit(&root.join("repo/src/b.rs")), Level::Enforce), Verdict::Allow);
}

#[test]
fn trailers_reads_the_inline_and_the_file_message() {
    let t = setup();
    let root = t.path().canonicalize().unwrap();
    let h = host(&root, "a1");
    let bash = |c: &str| serde_json::json!({"command": c}).to_string();
    let text = "Add the commit trailers `Zygo-Session: S1` and, when your brief names a unit, `Zygo-Work: beads:bd-1`, each on its own line at the end of the message.";
    assert_eq!(check(&h, "trailers", "Bash", &bash("git commit -m 'x'"), Level::Notify), Verdict::Notify(text.into()));
    assert_eq!(check(&h, "trailers", "Bash", &bash("git commit -m 'x\n\nZygo-Session: S1\nZygo-Work: beads:bd-1'"), Level::Notify), Verdict::Allow);
    std::fs::write(root.join("repo/msg"), "x\n\nZygo-Session: S1\n").unwrap();
    assert_eq!(check(&h, "trailers", "Bash", &bash("git commit -F msg"), Level::Enforce), Verdict::Deny(text.into()));
    std::fs::write(root.join("repo/msg"), "x\n\nZygo-Session: S1\nZygo-Work: beads:bd-1\n").unwrap();
    assert_eq!(check(&h, "trailers", "Bash", &bash("git commit -F msg"), Level::Enforce), Verdict::Allow);
    assert_eq!(check(&h, "trailers", "Bash", &bash("git status"), Level::Enforce), Verdict::Allow);
}

#[test]
fn the_guards_with_no_pretooluse_check_allow() {
    let t = setup();
    let root = t.path().canonicalize().unwrap();
    for name in ["claims", "repeat", "dispositions", "verification", "lead"] {
        assert_eq!(check(&host(&root, "a1"), name, "Bash", r#"{"command":"git commit -m x"}"#, Level::Enforce), Verdict::Allow, "{name}");
    }
}
