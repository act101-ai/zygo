//! A9 fix: the SessionStart lead edit reset keeps the discovery rules of the guard (lead-edit design S3, N2), and the
//! live work item has its own bound: a slow count does not change the work item line (§3.9: the output is unchanged).
//! Each test sets process environment variables, so they run one at a time.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use zygo_core::hook::HookInput;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::{SessionView, WorkItemView};
use zygo_core::Agent;
use zygo_hooks::session_start;

static ENV: Mutex<()> = Mutex::new(());

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn repo(parent: &Path) -> PathBuf {
    git(parent, &["init", "-q", "-b", "a", "r"]);
    let w = parent.join("r").canonicalize().unwrap();
    git(&w, &["commit", "-q", "--allow-empty", "-m", "i"]);
    fs::create_dir(w.join("sub")).unwrap();
    w
}

fn session(parent: &Path) -> SessionDir {
    let dir = SessionDir::new(parent.join("s"));
    dir.create().unwrap();
    SessionView {
        session: "S1".into(),
        agent: "claude-code".parse::<Agent>().unwrap(),
        main_role: "lead".into(),
        effective_role: Some("lead".into()),
        lead_edit_lines: 40,
        lead_edit_files: 5,
        work_item: Some(WorkItemView { unit: "branch:main".into(), title: Some("old".into()) }),
        work_units: true,
        ..Default::default()
    }
    .save(&dir)
    .unwrap();
    dir
}

fn compact_start(dir: &SessionDir, cwd: &Path) -> String {
    let raw = serde_json::json!({ "cwd": cwd, "hook_event_name": "SessionStart", "source": "compact" });
    let input = HookInput::parse("claude-code".parse::<Agent>().unwrap(), raw.to_string().as_bytes()).unwrap();
    session_start::run_in(&input, dir).unwrap().to_stdout()
}

/// N2: a `GIT_CEILING_DIRECTORIES` of the caller does not stop the reset, as it does not stop the guard.
#[test]
fn the_reset_runs_under_a_ceiling_of_the_caller() {
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let w = repo(t.path());
    let dir = session(t.path());
    // SAFETY: the tests of this file hold `ENV`.
    unsafe { std::env::set_var("GIT_CEILING_DIRECTORIES", &w) };
    compact_start(&dir, &w.join("sub"));
    unsafe { std::env::remove_var("GIT_CEILING_DIRECTORIES") };
    assert!(zygo_work::lead_edit::read_base(&dir.root, &w).is_some(), "the base of the checkout is written");
}

/// A count that runs past its bound does not starve the work item: the line is the live one.
#[cfg(unix)]
#[test]
fn a_slow_count_does_not_change_the_work_item_line() {
    use std::os::unix::fs::PermissionsExt;
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let w = repo(t.path());
    let dir = session(t.path());
    let real = String::from_utf8(Command::new("sh").args(["-c", "command -v git"]).output().unwrap().stdout).unwrap();
    let bin = t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    // `git diff` (the count) is slow; each other call is the real git.
    let shim = format!("#!/bin/sh\ncase \"$*\" in *\" diff \"*) exec sleep 5;; esac\nexec {} \"$@\"\n", real.trim());
    fs::write(bin.join("git"), shim).unwrap();
    fs::set_permissions(bin.join("git"), fs::Permissions::from_mode(0o755)).unwrap();
    let old = std::env::var("PATH").unwrap();
    // SAFETY: the tests of this file hold `ENV`.
    unsafe {
        std::env::set_var("PATH", format!("{}:{old}", bin.display()));
        std::env::set_var("ZYGO_GIT_BOUND_MS", "1500");
    }
    let out = compact_start(&dir, &w);
    unsafe {
        std::env::set_var("PATH", old);
        std::env::remove_var("ZYGO_GIT_BOUND_MS");
    }
    assert!(out.contains("Work item: branch:a"), "{out}");
}
