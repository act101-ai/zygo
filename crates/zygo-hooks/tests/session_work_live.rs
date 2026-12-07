//! §13.2 note 2026-12-06: the session text resolves the work item live at each delivery, by detection only; the
//! stored `view.json` item is the snapshot and the fallback.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use zygo_core::hook::{HookInput, HookOutput};
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::{SessionView, WorkItemView};
use zygo_core::Agent;
use zygo_hooks::session_start;

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", NULL)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn repo(parent: &Path, branch: &str) -> PathBuf {
    git(parent, &["init", "-q", "-b", branch, "r"]);
    let w = parent.join("r").canonicalize().unwrap();
    git(&w, &["commit", "-q", "--allow-empty", "-m", "i"]);
    w
}

fn folder(stored: Option<WorkItemView>) -> (tempfile::TempDir, SessionDir) {
    let t = tempfile::tempdir().unwrap();
    let d = SessionDir::new(t.path().join("s"));
    d.create().unwrap();
    SessionView {
        session: "S1".into(),
        agent: "opencode".parse::<Agent>().unwrap(),
        main_role: "lead".into(),
        work_item: stored,
        work_units: true,
        ..Default::default()
    }
    .save(&d)
    .unwrap();
    (t, d)
}

fn stored(unit: &str, title: Option<&str>) -> Option<WorkItemView> {
    Some(WorkItemView { unit: unit.into(), title: title.map(String::from) })
}

fn text(d: &SessionDir, cwd: Option<&Path>) -> String {
    let raw = match cwd {
        Some(c) => serde_json::json!({ "cwd": c }),
        None => serde_json::json!({}),
    };
    let input = HookInput::parse("opencode".parse::<Agent>().unwrap(), raw.to_string().as_bytes()).unwrap();
    match session_start::run_in(&input, d).unwrap() {
        HookOutput::Text(t) => t,
        other => panic!("not text: {}", other.to_stdout()),
    }
}

#[test]
fn live_branch_replaces_the_stored_unit() {
    let t = tempfile::tempdir().unwrap();
    let w = repo(t.path(), "a");
    let (_s, d) = folder(stored("branch:main", Some("old")));
    let out = text(&d, Some(&w));
    assert!(out.contains("Work item: branch:a"), "{out}");
    assert!(!out.contains("branch:main") && !out.contains("old"), "{out}");
}

#[test]
fn explicit_setting_after_launch_is_shown() {
    let t = tempfile::tempdir().unwrap();
    let w = repo(t.path(), "a");
    fs::write(w.join(".git/zygo-work"), "branch picked\n").unwrap();
    let (_s, d) = folder(stored("branch:main", None));
    assert!(text(&d, Some(&w)).contains("Work item: branch:picked"));
}

#[test]
fn same_unit_keeps_the_stored_title() {
    let t = tempfile::tempdir().unwrap();
    let w = repo(t.path(), "a");
    let (_s, d) = folder(stored("branch:a", Some("Kept title")));
    assert!(text(&d, Some(&w)).contains("Work item: branch:a — Kept title"));
}

#[test]
fn no_cwd_or_no_repository_gives_the_stored_value() {
    let t = tempfile::tempdir().unwrap();
    let (_s, d) = folder(stored("branch:main", Some("T")));
    assert!(text(&d, None).contains("Work item: branch:main — T"));
    let plain = t.path().join("plain");
    fs::create_dir(&plain).unwrap();
    assert!(text(&d, Some(&plain)).contains("Work item: branch:main — T"));
}
