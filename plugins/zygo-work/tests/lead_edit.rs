//! The plugin's copy of the lead edit decision (`src/lead.rs`) on the build machine: it agrees with
//! `crates/zygo-work/src/lead_edit.rs` for the planning folders (L§5, L§6.4 step 9a).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::json;
use tempfile::TempDir;
use zygo_work::lead::{self, Decision, Limit};

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false", "-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", NULL)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("LC_ALL", "C")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn body(n: usize) -> String {
    (0..n).map(|i| format!("line {i}\n")).collect()
}

/// A checkout at the limit (4 changed lines in 1 file: `a`).
fn at_limit() -> (TempDir, PathBuf) {
    let t = TempDir::new().unwrap();
    git(t.path(), &["init", "-q", "-b", "main", "w"]);
    let w = t.path().join("w");
    fs::write(w.join("a"), body(10)).unwrap();
    git(&w, &["add", "-A"]);
    git(&w, &["commit", "-q", "-m", "a"]);
    fs::write(w.join("a"), body(10).replace("line 1\n", "one\n").replace("line 2\n", "two\n")).unwrap();
    (t, w)
}

fn far() -> Instant {
    Instant::now() + Duration::from_secs(3600)
}

fn write(w: &Path, rel: &str, text: &str) -> Decision {
    let input = json!({"file_path": w.join(rel).to_string_lossy(), "content": text});
    lead::decide("Write", Some(&input), None, Limit { lines: 4, files: 1 }, &[], None, far())
}

#[test]
fn planning_edit_is_permitted_at_the_limit_and_is_not_counted() {
    let (_t, w) = at_limit();
    fs::create_dir_all(w.join("docs/work/p")).unwrap();
    fs::create_dir_all(w.join("docs/specs")).unwrap();
    fs::write(w.join("docs/work/p/graph.md"), body(50)).unwrap();
    fs::write(w.join("docs/specs/x.md"), body(50)).unwrap();
    assert_eq!(write(&w, "docs/work/p/graph.md", &body(30)), Decision::Permit);
    assert_eq!(write(&w, "docs/specs/x.md", &body(30)), Decision::Permit);
    let (_, base) = lead::checkout_count(&w, far()).unwrap().unwrap();
    assert_eq!((base.lines, base.files), (4, 1));
    fs::create_dir_all(w.join("docs/workshop")).unwrap();
    assert!(matches!(write(&w, "docs/workshop/x.md", &body(9)), Decision::OverFiles { .. }));
    assert!(matches!(write(&w, "docs/other.md", &body(9)), Decision::OverFiles { .. }));
}

#[cfg(unix)]
#[test]
fn planning_a_hard_link_to_a_counted_file_is_not_exempt() {
    let (_t, w) = at_limit();
    fs::create_dir_all(w.join("docs/work")).unwrap();
    fs::hard_link(w.join("a"), w.join("docs/work/x.md")).unwrap();
    assert!(matches!(write(&w, "docs/work/x.md", &body(30)), Decision::OverFiles { .. }));
}
