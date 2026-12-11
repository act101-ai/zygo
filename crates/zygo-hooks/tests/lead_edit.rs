//! Lead quick edit (L§10.2): the reset of the count at `compact` and `clear`. The guard of the hook `role-guard` is
//! gone; the reset goes with step 4a.

mod common {
    pub mod work_plugin;
}

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;
use zygo_core::hook::HookInput;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_work::lead_edit::{self, Base};

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// A setup git call that must succeed: no global or system config, a pinned identity.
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

/// `<parent>/<name>` on `main` with one commit: `a` (10 lines) and a `.gitignore` that holds `ignored.txt`.
fn repo(parent: &Path, name: &str) -> PathBuf {
    git(parent, &["init", "-q", "-b", "main", name]);
    let w = parent.join(name);
    fs::write(w.join("a"), body(10)).unwrap();
    fs::write(w.join(".gitignore"), "ignored.txt\n").unwrap();
    git(&w, &["add", "-A"]);
    git(&w, &["commit", "-q", "-m", "a"]);
    w
}

fn view(lines: u32, files: u32) -> SessionView {
    SessionView {
        session: "sess-1".into(),
        agent: "claude-code".parse::<Agent>().unwrap(),
        main_role: "lead".into(),
        effective_role: Some("lead".into()),
        lead_edit_lines: lines,
        lead_edit_files: files,
        ..Default::default()
    }
}

/// A session directory `<parent>/<name>` that holds `view`.
fn session(parent: &Path, name: &str, view: &SessionView) -> SessionDir {
    let dir = SessionDir::new(parent.join(name));
    dir.create().unwrap();
    view.save(&dir).unwrap();
    common::work_plugin::save(&dir);
    dir
}

/// A temporary directory with the repository `w`, the directory `out` (in no work tree) and a session whose view has
/// the limits `lines` and `files`.
struct Fx {
    t: TempDir,
    w: PathBuf,
    out: PathBuf,
    dir: SessionDir,
}

fn fx_with(lines: u32, files: u32) -> Fx {
    let t = TempDir::new().unwrap();
    let w = repo(t.path(), "w");
    let out = t.path().join("out");
    fs::create_dir(&out).unwrap();
    let dir = session(t.path(), "s", &view(lines, files));
    Fx { t, w, out, dir }
}

fn fx() -> Fx {
    fx_with(40, 5)
}

/// The commit id of `HEAD` in `dir`.
fn head(dir: &Path) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(["rev-parse", "HEAD"]).output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// `n` files `<prefix>0`… that are not tracked, 10 lines each.
fn files(w: &Path, prefix: &str, n: usize) {
    for i in 0..n {
        fs::write(w.join(format!("{prefix}{i}")), body(10)).unwrap();
    }
}

fn input_of(v: &Value) -> HookInput {
    HookInput::parse("claude-code".parse::<Agent>().unwrap(), &serde_json::to_vec(v).unwrap()).unwrap()
}

fn text_of(p: &Path) -> String {
    p.to_str().unwrap().to_string()
}

/// A Claude Code `SessionStart` input of the main loop (`sub` false) or of a subagent.
fn start(cwd: &Path, source: &str, sub: bool) -> Value {
    let mut v = json!({
        "session_id": "00000000-0000-4000-8000-000000000001",
        "cwd": text_of(cwd),
        "hook_event_name": "SessionStart",
        "source": source
    });
    if sub {
        v["agent_id"] = json!("a590dc80aeb0c1e6b");
        v["agent_type"] = json!("claude");
    }
    v
}

fn start_out(dir: &SessionDir, v: &Value) -> String {
    zygo_hooks::session_start::run_in(&input_of(v), dir).unwrap().to_stdout()
}

#[test]
fn compact_and_clear_reset_the_count() {
    for source in ["compact", "clear"] {
        let fx = fx();
        files(&fx.w, "n", 6);
        let top = zygo_core::paths::canonical(&fx.w).unwrap();
        let want = start_out(&fx.dir, &start(&fx.w, "startup", false));
        assert_eq!(lead_edit::read_base(&fx.dir.root, &top), None, "startup does not reset");
        assert_eq!(start_out(&fx.dir, &start(&fx.w, source, false)), want, "{source}: the output does not change");
        assert_eq!(lead_edit::read_base(&fx.dir.root, &top), Some(Base { head: head(&fx.w), lines: 60, files: 6 }), "{source}");
        // A subagent's start does not reset.
        files(&fx.w, "m", 2);
        let _ = start_out(&fx.dir, &start(&fx.w, source, true));
        assert_eq!(lead_edit::read_base(&fx.dir.root, &top).map(|b| b.files), Some(6), "{source}");
    }
}

#[test]
fn reset_at_start_fails_silently_and_needs_quick_edit() {
    let fx = fx();
    files(&fx.w, "n", 6);
    let top = zygo_core::paths::canonical(&fx.w).unwrap();
    // Quick edit off: no reset.
    let off = session(fx.t.path(), "off", &view(0, 0));
    let _ = start_out(&off, &start(&fx.w, "compact", false));
    assert_eq!(lead_edit::read_base(&off.root, &top), None);
    // No repository, a missing directory, a relative cwd: the output is that of a start with no reset (`startup`) in the
    // same cwd (the session text resolves its work item live from the cwd, so the cwd is the same for both).
    let want = start_out(&fx.dir, &start(&fx.w, "startup", false));
    for cwd in [fx.out.clone(), fx.t.path().join("gone"), PathBuf::from("relative")] {
        let no_reset = start_out(&fx.dir, &start(&cwd, "startup", false));
        assert_eq!(start_out(&fx.dir, &start(&cwd, "compact", false)), no_reset, "{cwd:?}");
    }
    // A write that fails (a directory at the base file) changes nothing in the output.
    fs::create_dir(fx.dir.root.join(lead_edit::BASE_FILE)).unwrap();
    assert_eq!(start_out(&fx.dir, &start(&fx.w, "compact", false)), want);
    assert!(fx.dir.root.join(lead_edit::BASE_FILE).is_dir());
}
