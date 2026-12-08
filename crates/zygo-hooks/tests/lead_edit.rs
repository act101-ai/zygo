//! Lead quick edit (L§10.2): the decision of the `role-guard` hook for a Claude Code input. The deadline is an
//! argument, so no test waits on the 5 s bound.

mod common {
    pub mod work_plugin;
}

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use zygo_core::hook::HookInput;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_hooks::role_guard;
use zygo_work::lead_edit::{self, Base};

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };
/// The delegation sentence of T0 (L§6.6).
const DELEGATE: &str = "Delegate this change to the zygo-code subagent with the files, the change and how to check it.";
/// The last sentence of T1, T2 and T3 (L§6.12).
const TAIL: &str = "Delegate this change to the zygo-code subagent with the files, the change and how to check it, or ask the operator to reset the count with /zygo:lead-edit reset.";
/// The count sentence of T1 and T2 (L§6.12).
const COUNT: &str = "The count includes the change in the checkout that is not committed yet, so even a small change goes to zygo-code.";

fn far() -> Instant {
    Instant::now() + Duration::from_secs(3600)
}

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

/// A session directory `<parent>/<name>` that holds `view`, in an execute run (L§6.12): the limit applies.
fn session(parent: &Path, name: &str, view: &SessionView) -> SessionDir {
    let dir = idle_session(parent, name, view);
    lead_edit::start_run(&dir.root, "act101:execute-work", None).unwrap();
    dir
}

/// A session directory `<parent>/<name>` that holds `view`, in no execute run (L§6.12).
fn idle_session(parent: &Path, name: &str, view: &SessionView) -> SessionDir {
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

fn text(p: &Path) -> &str {
    p.to_str().unwrap()
}

/// A Claude Code `PreToolUse` input of the main loop (no `agent_id` key).
fn call(tool: &str, cwd: &Path, tool_input: Value) -> Value {
    json!({
        "session_id": "00000000-0000-4000-8000-000000000001",
        "cwd": text(cwd),
        "permission_mode": "bypassPermissions",
        "hook_event_name": "PreToolUse",
        "tool_name": tool,
        "tool_input": tool_input,
        "tool_use_id": "toolu_1"
    })
}

fn write(target: &Path, content: &str) -> Value {
    call("Write", target.parent().unwrap(), json!({"file_path": text(target), "content": content}))
}

fn edit(target: &Path, old: &str, new: &str, all: bool) -> Value {
    call("Edit", target.parent().unwrap(), json!({"file_path": text(target), "old_string": old, "new_string": new, "replace_all": all}))
}

/// The stdout of the hook for `v` with the session directory `dir`. The guard is called directly and its result is
/// unwrapped, so an error of the hook cannot look like a permit (the C6 wrapper gives empty stdout for an error).
fn out_in(dir: Option<&SessionDir>, v: &Value) -> String {
    let bytes = serde_json::to_vec(v).unwrap();
    let input = HookInput::parse("claude-code".parse::<Agent>().unwrap(), &bytes).unwrap();
    role_guard::guard_at(&input, dir, far()).unwrap().to_stdout()
}

fn out(fx: &Fx, v: &Value) -> String {
    out_in(Some(&fx.dir), v)
}

fn deny(reason: &str) -> String {
    json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": reason}}).to_string()
}

fn t0() -> String {
    deny(&format!("zygo: the lead does not edit files. {DELEGATE}"))
}

fn t1(lines: u64, limit: u32) -> String {
    deny(&format!(
        "zygo: this edit is above the lead edit limit: the change that is not committed would be {lines} changed lines (limit {limit}). {COUNT} {TAIL}"
    ))
}

fn t2(files: u64, limit: u32) -> String {
    deny(&format!(
        "zygo: this edit is above the lead edit limit: the change that is not committed would be in {files} files (limit {limit}). {COUNT} {TAIL}"
    ))
}

/// The refusal of zygo's own data outside an execute run (L§6.12): a reset cannot help, so the text names none.
fn own_outside() -> String {
    deny(&format!("zygo: this edit is refused: the file is zygo's own data. {DELEGATE}"))
}

fn t3(reason: &str) -> String {
    deny(&format!("zygo: the lead edit limit cannot be measured ({reason}). {TAIL}"))
}

fn log_lines(dir: &SessionDir, agent: &str) -> Vec<Value> {
    fs::read_to_string(dir.work().join(format!("{agent}.jsonl")))
        .map(|s| s.lines().map(|l| serde_json::from_str(l).unwrap()).collect())
        .unwrap_or_default()
}

#[test]
fn refusal_texts_are_the_bytes_of_the_spec() {
    // L§6.6, byte for byte.
    let fx = fx();
    assert_eq!(
        out(&fx, &write(&fx.w.join("new.txt"), &body(41))),
        r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"zygo: this edit is above the lead edit limit: the change that is not committed would be 41 changed lines (limit 40). The count includes the change in the checkout that is not committed yet, so even a small change goes to zygo-code. Delegate this change to the zygo-code subagent with the files, the change and how to check it, or ask the operator to reset the count with /zygo:lead-edit reset."}}"#
    );
    for i in 0..5 {
        fs::write(fx.w.join(format!("n{i}")), "x\n").unwrap();
    }
    assert_eq!(
        out(&fx, &write(&fx.w.join("new.txt"), "x\n")),
        r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"zygo: this edit is above the lead edit limit: the change that is not committed would be in 6 files (limit 5). The count includes the change in the checkout that is not committed yet, so even a small change goes to zygo-code. Delegate this change to the zygo-code subagent with the files, the change and how to check it, or ask the operator to reset the count with /zygo:lead-edit reset."}}"#
    );
    assert_eq!(
        out(&fx, &write(&fx.w.join("ignored.txt"), "x\n")),
        r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"zygo: the lead edit limit cannot be measured (git ignores the file). Delegate this change to the zygo-code subagent with the files, the change and how to check it, or ask the operator to reset the count with /zygo:lead-edit reset."}}"#
    );
}

#[test]
fn write_of_40_lines_is_permitted_41_refused() {
    let fx = fx();
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), &body(40))), "");
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), &body(41))), t1(41, 40));
    // The guard does not apply the call.
    assert!(!fx.w.join("new.txt").exists());
}

#[test]
fn edit_adds_to_the_present_count() {
    let fx = fx();
    fs::write(fx.w.join("other.txt"), body(38)).unwrap();
    assert_eq!(out(&fx, &edit(&fx.w.join("a"), "line 4\n", "LINE 4\n", false)), "");
    assert_eq!(out(&fx, &edit(&fx.w.join("a"), "line 4\n", "LINE 4\nextra\n", false)), t1(41, 40));
}

#[test]
fn fifth_file_is_permitted_sixth_refused() {
    let fx = fx();
    for i in 0..4 {
        fs::write(fx.w.join(format!("n{i}")), "x\n").unwrap();
    }
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), "x\n")), "");
    fs::write(fx.w.join("n4"), "x\n").unwrap();
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), "x\n")), t2(6, 5));
}

#[test]
fn edit_of_a_file_in_the_count_adds_no_file() {
    let fx = fx();
    for i in 0..4 {
        fs::write(fx.w.join(format!("n{i}")), "x\n").unwrap();
    }
    fs::write(fx.w.join("a"), body(10).replace("line 1\n", "one\n")).unwrap();
    assert_eq!(out(&fx, &edit(&fx.w.join("a"), "line 4\n", "LINE 4\n", false)), "");
    // A new file that is in the count adds no file also.
    assert_eq!(out(&fx, &write(&fx.w.join("n0"), "y\n")), "");
    // A call that changes nothing adds no file: `a` holds this content now, and a sixth file would be above the limit.
    git(&fx.w, &["add", "-A"]);
    git(&fx.w, &["commit", "-q", "-m", "b"]);
    for i in 0..5 {
        fs::write(fx.w.join(format!("m{i}")), "x\n").unwrap();
    }
    let same = fs::read_to_string(fx.w.join("a")).unwrap();
    assert_eq!(out(&fx, &write(&fx.w.join("a"), &same)), "");
    assert_eq!(out(&fx, &write(&fx.w.join("a"), "different\n")), t2(6, 5));
}

#[test]
fn calls_cannot_be_chained() {
    let fx = fx();
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), &body(40))), "");
    fs::write(fx.w.join("new.txt"), body(40)).unwrap();
    assert_eq!(out(&fx, &edit(&fx.w.join("a"), "line 9\n", "line 9\nmore\n", false)), t1(41, 40));
    assert_eq!(out(&fx, &edit(&fx.w.join("new.txt"), "line 39\n", "line 39\nmore\n", false)), t1(41, 40));
}

#[test]
fn commit_permits_again() {
    let fx = fx();
    fs::write(fx.w.join("new.txt"), body(40)).unwrap();
    let again = edit(&fx.w.join("a"), "line 9\n", "line 9\nmore\n", false);
    assert_eq!(out(&fx, &again), t1(41, 40));
    git(&fx.w, &["add", "-A"]);
    git(&fx.w, &["commit", "-q", "-m", "b"]);
    assert_eq!(out(&fx, &again), "");
}

#[test]
fn shell_change_is_counted_by_the_next_call() {
    let fx = fx();
    let two = write(&fx.w.join("new.txt"), &body(2));
    assert_eq!(out(&fx, &two), "");
    // A change that no edit tool made: a tracked file changed on disk, as `sed -i` does it (10 lines removed, 29 added).
    fs::write(fx.w.join("a"), (0..29).map(|i| format!("changed {i}\n")).collect::<String>()).unwrap();
    assert_eq!(out(&fx, &two), t1(41, 40));
}

#[test]
fn replace_all_counts_each_occurrence() {
    let fx = fx_with(6, 5);
    fs::write(fx.w.join("a"), "x = 1\nkeep\nx = 2\nkeep\nx = 3\n").unwrap();
    git(&fx.w, &["commit", "-q", "-a", "-m", "b"]);
    assert_eq!(out(&fx, &edit(&fx.w.join("a"), "x =", "y =", true)), "");
    let tight = session(fx.t.path(), "s5", &view(5, 5));
    assert_eq!(out_in(Some(&tight), &edit(&fx.w.join("a"), "x =", "y =", true)), t1(6, 5));
    // Without `replace_all`, the first occurrence only: 2 changed lines.
    assert_eq!(out_in(Some(&tight), &edit(&fx.w.join("a"), "x =", "y =", false)), "");
}

#[test]
fn edit_text_not_found_uses_the_input_size() {
    let fx = fx_with(3, 5);
    let call = edit(&fx.w.join("a"), "not there\nnor this\n", "new\n", false);
    assert_eq!(out(&fx, &call), "");
    let tight = session(fx.t.path(), "s2", &view(2, 5));
    assert_eq!(out_in(Some(&tight), &call), t1(3, 2));
    // An empty `old_string` is the same case.
    assert_eq!(out_in(Some(&tight), &edit(&fx.w.join("a"), "", "1\n2\n3\n", false)), t1(3, 2));
    assert_eq!(out(&fx, &edit(&fx.w.join("a"), "not there\n", "new\n", true)), t3("the edit cannot be computed"));
}

/// Panics when a `.git` entry (file, folder or link) is in `dir` or above it: G1 then fails closed with
/// "git rev-parse: failed" and cannot say "outside a repository".
fn no_git_above(dir: &Path) {
    for d in dir.ancestors() {
        let git = d.join(".git");
        assert!(fs::symlink_metadata(&git).is_err(), "a .git entry above the test folder makes G1 fail closed: {}; remove it", git.display());
    }
}

#[test]
fn outside_a_repository_precondition_names_a_git_entry_above() {
    let t = TempDir::new().unwrap();
    let b = t.path().join("a").join("b");
    fs::create_dir_all(&b).unwrap();
    // The temp folder is in no repository; the helper returns.
    no_git_above(&b);
    fs::create_dir(t.path().join("a").join(".git")).unwrap();
    let panic = std::panic::catch_unwind(|| no_git_above(&b)).unwrap_err();
    let text = panic.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(text.contains(&t.path().join("a").join(".git").display().to_string()), "{text}");
}

#[test]
fn outside_a_repository_is_permitted_with_no_limit() {
    let fx = fx();
    no_git_above(&fx.out);
    let note = fx.out.join("note.md");
    assert_eq!(out(&fx, &write(&note, &body(500))), "");
    fs::write(&note, body(500)).unwrap();
    assert_eq!(out(&fx, &edit(&note, "line 4\n", &body(300), false)), "");
    let notebook = call("NotebookEdit", &fx.out, json!({"notebook_path": text(&fx.out.join("nb.ipynb")), "new_source": "x", "edit_mode": "replace"}));
    assert_eq!(out(&fx, &notebook), "");
    assert_eq!(out(&fx, &write(&fx.out.join("missing").join("deeper").join("plan.md"), &body(500))), "");
    // The launch directory makes no difference: `cwd` in the repository, the target outside it.
    assert_eq!(out(&fx, &call("Write", &fx.w, json!({"file_path": text(&note), "content": body(500)}))), "");
    // Steps 6 to 8 are after the permit: a call with no content is the client's to refuse.
    assert_eq!(out(&fx, &call("Write", &fx.out, json!({"file_path": text(&note)}))), "");
    assert!(log_lines(&fx.dir, "main").is_empty());
}

#[test]
fn target_in_a_different_repository_is_counted_there() {
    let fx = fx();
    let b = repo(fx.t.path(), "b");
    let in_b = |content: &str| call("Write", &fx.w, json!({"file_path": text(&b.join("new.txt")), "content": content}));
    assert_eq!(out(&fx, &in_b(&body(40))), "");
    assert_eq!(out(&fx, &in_b(&body(41))), t1(41, 40));
    // The count is B's: a change in B refuses a small edit in B and not one in A.
    fs::write(b.join("other.txt"), body(40)).unwrap();
    assert_eq!(out(&fx, &in_b("x\n")), t1(41, 40));
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), "x\n")), "");
    // A relative target is joined to `cwd`.
    assert_eq!(out(&fx, &call("Write", &b, json!({"file_path": "new.txt", "content": "x\n"}))), t1(41, 40));
    assert_eq!(out(&fx, &call("Write", &fx.w, json!({"file_path": "new.txt", "content": "x\n"}))), "");
}

#[test]
fn no_count_cases_refuse_with_reason() {
    let fx = fx();
    assert_eq!(out(&fx, &write(&fx.w.join("ignored.txt"), "x\n")), t3("git ignores the file"));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(fx.w.join("a"), fx.w.join("link")).unwrap();
        assert_eq!(out(&fx, &write(&fx.w.join("link"), "x\n")), t3("the file is a symbolic link"));
        // A link outside a repository is refused also: it can point into one.
        std::os::unix::fs::symlink(fx.w.join("a"), fx.out.join("link")).unwrap();
        assert_eq!(out(&fx, &write(&fx.out.join("link"), "x\n")), t3("the file is a symbolic link"));
        fs::remove_file(fx.w.join("link")).unwrap();
    }
    let incomplete = t3("the tool input is not complete");
    assert_eq!(out(&fx, &call("Write", &fx.w, json!({"file_path": text(&fx.w.join("new.txt"))}))), incomplete);
    assert_eq!(out(&fx, &call("Edit", &fx.w, json!({"file_path": text(&fx.w.join("a")), "new_string": "x"}))), incomplete);
    assert_eq!(out(&fx, &call("Write", &fx.w, json!({"content": "x\n"}))), incomplete);
    assert_eq!(out(&fx, &call("Write", &fx.w, json!({"file_path": 7, "content": "x\n"}))), incomplete);
    let mut no_cwd = call("Write", &fx.w, json!({"file_path": "new.txt", "content": "x\n"}));
    no_cwd.as_object_mut().unwrap().remove("cwd");
    assert_eq!(out(&fx, &no_cwd), incomplete);
    let notebook = call("NotebookEdit", &fx.w, json!({"notebook_path": text(&fx.w.join("nb.ipynb")), "new_source": "x", "edit_mode": "replace"}));
    assert_eq!(out(&fx, &notebook), t3("this tool has no measure"));
    assert_eq!(out(&fx, &write(&fx.w.join(".git").join("x"), "x\n")), t3("git rev-parse: failed"));
    // A directory is not a regular file.
    fs::create_dir(fx.w.join("d")).unwrap();
    assert_eq!(out(&fx, &write(&fx.w.join("d"), "x\n")), t3("the file cannot be read"));
    // A repository with no commit.
    git(fx.t.path(), &["init", "-q", "-b", "main", "fresh"]);
    assert_eq!(out(&fx, &write(&fx.t.path().join("fresh").join("new.txt"), "x\n")), t3("git diff: failed"));
}

#[test]
fn passed_deadline_refuses_with_timed_out() {
    // L§6.5: a passed deadline starts no git process and is a refusal, not a permit.
    let fx = fx();
    let bytes = serde_json::to_vec(&write(&fx.w.join("new.txt"), "x\n")).unwrap();
    let input = HookInput::parse("claude-code".parse::<Agent>().unwrap(), &bytes).unwrap();
    let got = role_guard::guard_at(&input, Some(&fx.dir), Instant::now()).unwrap().to_stdout();
    assert_eq!(got, t3("git rev-parse: timed out"));
}

/// The child of `zero_limit_refuses_with_todays_text`: its `PATH` has no git. The parent made the repository.
#[test]
#[ignore = "run by zero_limit_refuses_with_todays_text with a PATH that has no git"]
fn zero_limit_child() {
    // Run alone (not by its parent), the child has no repository: it passes with no check.
    let (Some(w), Some(outside)) = (std::env::var_os("ZYGO_TEST_LEAD_REPO"), std::env::var_os("ZYGO_TEST_LEAD_OUT")) else { return };
    let (w, outside) = (PathBuf::from(w), PathBuf::from(outside));
    assert!(Command::new("git").arg("--version").output().is_err(), "the child must not find git");
    let t = TempDir::new().unwrap();
    for (i, (lines, files)) in [(0, 5), (40, 0), (0, 0)].into_iter().enumerate() {
        let dir = session(t.path(), &format!("s{i}"), &view(lines, files));
        assert_eq!(out_in(Some(&dir), &write(&w.join("new.txt"), "x\n")), t0(), "{lines} {files}");
        assert_eq!(out_in(Some(&dir), &write(&outside.join("note.md"), "x\n")), t0(), "{lines} {files}");
        assert_eq!(out_in(Some(&dir), &edit(&w.join("a"), "line 4\n", "LINE 4\n", false)), t0(), "{lines} {files}");
        assert_eq!(log_lines(&dir, "main").len(), 3);
    }
    // With a limit that is not 0, the same call needs git: this proves that the `PATH` has none.
    let dir = session(t.path(), "on", &view(40, 5));
    assert_eq!(out_in(Some(&dir), &write(&w.join("new.txt"), "x\n")), t3("git rev-parse: tool not found"));
}

#[test]
fn zero_limit_refuses_with_todays_text() {
    let fx = fx();
    let empty = fx.t.path().join("empty-path");
    fs::create_dir(&empty).unwrap();
    let got = Command::new(std::env::current_exe().unwrap())
        .args(["zero_limit_child", "--exact", "--ignored", "--test-threads=1", "--nocapture"])
        .env("PATH", &empty)
        .env("ZYGO_TEST_LEAD_REPO", &fx.w)
        .env("ZYGO_TEST_LEAD_OUT", &fx.out)
        .output()
        .unwrap();
    let (so, se) = (String::from_utf8_lossy(&got.stdout), String::from_utf8_lossy(&got.stderr));
    assert!(got.status.success() && so.contains("1 passed"), "stdout:\n{so}\nstderr:\n{se}");
}

#[test]
fn no_view_refuses_with_todays_text() {
    let fx = fx();
    let small = write(&fx.w.join("new.txt"), "x\n");
    let outside = write(&fx.out.join("note.md"), "x\n");
    // No session directory: no execute run, so the call passes (L§6.12).
    assert_eq!(out_in(None, &small), "");
    assert_eq!(out_in(None, &outside), "");
    // A session directory in an execute run with no `view.json`.
    let bare = SessionDir::new(fx.t.path().join("bare"));
    bare.create().unwrap();
    common::work_plugin::save(&bare);
    lead_edit::start_run(&bare.root, "execute-work", None).unwrap();
    assert_eq!(out_in(Some(&bare), &small), t0());
    assert_eq!(out_in(Some(&bare), &outside), t0());
    assert_eq!(log_lines(&bare, "main").len(), 2);
    // A `view.json` that is not readable as a view.
    fs::write(bare.view_json(), b"not json").unwrap();
    assert_eq!(out_in(Some(&bare), &small), t0());
}

#[test]
fn view_limits_override_the_default() {
    let fx = fx_with(2, 1);
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), &body(2))), "");
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), &body(3))), t1(3, 2));
    fs::write(fx.w.join("one.txt"), "x\n").unwrap();
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), "x\n")), t2(2, 1));
}

#[test]
fn subagent_and_other_tools_get_no_output() {
    let fx = fx();
    let big = write(&fx.w.join("new.txt"), &body(500));
    assert_eq!(out(&fx, &big), t1(500, 40));
    let mut sub = big.clone();
    sub["agent_id"] = json!("a590dc80aeb0c1e6b");
    sub["agent_type"] = json!("zygo-code");
    assert_eq!(out(&fx, &sub), "");
    let mut null_id = big.clone();
    null_id["agent_id"] = Value::Null;
    assert_eq!(out(&fx, &null_id), "");
    assert_eq!(out(&fx, &call("Bash", &fx.w, json!({"command": "sed -i s/a/b/ a"}))), "");
    assert_eq!(out(&fx, &call("Read", &fx.w, json!({"file_path": text(&fx.w.join("a"))}))), "");
    assert_eq!(log_lines(&fx.dir, "main").len(), 1, "the one refusal of the lead call");
    assert!(log_lines(&fx.dir, "a590dc80aeb0c1e6b").is_empty());
}

#[test]
fn other_effective_role_gets_no_output() {
    let fx = fx();
    let big = write(&fx.w.join("new.txt"), &body(500));
    let code = session(fx.t.path(), "code", &SessionView { effective_role: Some("code".into()), ..view(40, 5) });
    assert_eq!(out_in(Some(&code), &big), "");
    let none = session(fx.t.path(), "none", &SessionView { effective_role: None, ..view(40, 5) });
    assert_eq!(out_in(Some(&none), &big), "");
    // A limit of 0 makes no difference: the call is not a lead call.
    let off = session(fx.t.path(), "off", &SessionView { effective_role: Some("code".into()), ..view(0, 0) });
    assert_eq!(out_in(Some(&off), &big), "");
    for dir in [&code, &none, &off] {
        assert!(log_lines(dir, "main").is_empty());
    }
    // The rule applies to the role that is `main_role`, whatever its name.
    let renamed = session(fx.t.path(), "renamed", &SessionView { main_role: "code".into(), effective_role: Some("code".into()), ..view(40, 5) });
    assert_eq!(out_in(Some(&renamed), &big), t1(500, 40));
}

#[test]
fn refusal_appends_one_guard_line_permit_none() {
    let fx = fx();
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), "x\n")), "");
    assert_eq!(out(&fx, &edit(&fx.w.join("a"), "line 4\n", "LINE 4\n", false)), "");
    assert!(log_lines(&fx.dir, "main").is_empty(), "a permit in a repository appends no line");
    let over_lines = write(&fx.w.join("new.txt"), &body(41));
    let ignored = write(&fx.w.join("ignored.txt"), "x\n");
    for (i, (v, want)) in [(&over_lines, t1(41, 40)), (&ignored, t3("git ignores the file"))].into_iter().enumerate() {
        assert_eq!(out(&fx, v), want);
        let l = log_lines(&fx.dir, "main");
        assert_eq!(l.len(), i + 1);
        assert_eq!((l[i]["t"].as_str(), l[i]["guard"].as_str(), l[i]["level"].as_str()), (Some("guard"), Some("lead"), Some("enforce")));
    }
    for i in 0..5 {
        fs::write(fx.w.join(format!("n{i}")), "x\n").unwrap();
    }
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), "x\n")), t2(6, 5));
    let l = log_lines(&fx.dir, "main");
    assert_eq!(l.len(), 3);
    assert_eq!((l[2]["t"].as_str(), l[2]["guard"].as_str(), l[2]["level"].as_str()), (Some("guard"), Some("lead"), Some("enforce")));
    assert_eq!(
        l[2].as_object().unwrap().keys().cloned().collect::<std::collections::BTreeSet<_>>(),
        ["n", "t", "ts", "guard", "level"].iter().map(|s| s.to_string()).collect()
    );
}

// ---- review of pull request #318 ----

#[test]
fn target_with_a_parent_component_is_refused() {
    // `<out>/missing/../../w/new.txt` names a file in the repository `w`. The nearest ancestor that exists is `out`,
    // which is in no work tree: the target must not be read as "outside a repository".
    let fx = fx();
    let refused = t3("git rev-parse: failed");
    let through = fx.out.join("missing").join("..").join("..").join("w").join("new.txt");
    assert_eq!(out(&fx, &write(&through, "x\n")), refused);
    assert_eq!(out(&fx, &call("Write", &fx.out, json!({"file_path": text(&through), "content": body(500)}))), refused);
    // A relative target is joined to `cwd` first.
    assert_eq!(out(&fx, &call("Write", &fx.out, json!({"file_path": "missing/../../w/f.txt", "content": "x\n"}))), refused);
    assert_eq!(out(&fx, &call("Write", &fx.out, json!({"file_path": "../w/f.txt", "content": "x\n"}))), refused);
    let relative_edit = json!({"file_path": "../w/a", "old_string": "line 4\n", "new_string": "LINE 4\n"});
    assert_eq!(out(&fx, &call("Edit", &fx.out, relative_edit)), refused);
    // Each target with a `..` component is refused, also one that stays outside a repository or inside one.
    assert_eq!(out(&fx, &write(&fx.out.join("sub").join("..").join("note.md"), "x\n")), refused);
    assert_eq!(out(&fx, &write(&fx.w.join("sub").join("..").join("new.txt"), "x\n")), refused);
    let notebook = call("NotebookEdit", &fx.out, json!({"notebook_path": "../w/nb.ipynb", "new_source": "x", "edit_mode": "replace"}));
    assert_eq!(out(&fx, &notebook), refused);
    assert_eq!(log_lines(&fx.dir, "main").len(), 8);
    assert!(!fx.w.join("new.txt").exists() && !fx.w.join("f.txt").exists());
}

#[test]
fn check_ignore_failure_is_a_refusal() {
    // An index that git cannot read: `rev-parse` gives the top directory, and `check-ignore` exits with a status
    // that is not 0 and not 1.
    let fx = fx();
    fs::write(fx.w.join(".git").join("index"), b"not an index").unwrap();
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), "x\n")), t3("git check-ignore: failed"));
}

const MIB8: usize = 8 * 1024 * 1024;

#[test]
fn eight_mib_bounds_of_the_target_and_of_the_content() {
    let fx = fx();
    let unreadable = t3("the file cannot be read");
    // The content after a `Write`: 8 MiB passes the size check (one line, so it is inside the limit), one byte more does not.
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), &"x".repeat(MIB8))), "");
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), &"x".repeat(MIB8 + 1))), unreadable);
    // The content after an `Edit`: the file has 8 MiB, and the call adds one byte.
    fs::write(fx.w.join("full.txt"), "x".repeat(MIB8)).unwrap();
    assert_eq!(out(&fx, &edit(&fx.w.join("full.txt"), "x", "y", false)), "");
    assert_eq!(out(&fx, &edit(&fx.w.join("full.txt"), "x", "xy", false)), unreadable);
    // The target: a file of 8 MiB and one byte.
    fs::write(fx.w.join("large.txt"), "x".repeat(MIB8 + 1)).unwrap();
    assert_eq!(out(&fx, &write(&fx.w.join("large.txt"), "x\n")), unreadable);
    assert_eq!(out(&fx, &edit(&fx.w.join("large.txt"), "x", "y", false)), unreadable);
}

#[test]
fn replace_all_of_one_character_in_a_large_file_is_linear() {
    // 2,097,152 occurrences in 4 MiB. A search that reads the rest of the file again for each occurrence does not end
    // in minutes; a linear one ends in a second or two. The bound is far above that, so machine load does not fail it.
    let fx = fx();
    fs::write(fx.w.join("a"), "a\n".repeat(MIB8 / 4)).unwrap();
    git(&fx.w, &["commit", "-q", "-a", "-m", "big"]);
    let start = Instant::now();
    let got = out(&fx, &edit(&fx.w.join("a"), "a", "b", true));
    let took = start.elapsed();
    // Each line is removed and added: no common line, so the size is the sum of the two line numbers.
    assert_eq!(got, t1(MIB8 as u64 / 2, 40));
    assert!(took < Duration::from_secs(60), "{took:?}");
}

#[cfg(unix)]
#[test]
fn new_file_that_cannot_be_read_is_a_refusal() {
    use std::os::unix::fs::PermissionsExt;
    let fx = fx();
    let closed = fx.w.join("closed.txt");
    fs::write(&closed, body(100)).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&closed).is_ok() {
        return; // root reads each file: the case cannot be made
    }
    // The file is in the count, and its lines are not known: a permit would count it as 0 lines.
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), "x\n")), t3("the file cannot be read"));
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), "x\n")), t1(101, 40));
}

// ---- decisions of the lead on pull request #318: zygo's own data, the view range, rows with no line count ----

/// [`out_in`] with the folders of zygo's own data given, in place of the folders of the environment.
fn out_roots(dir: &SessionDir, v: &Value, roots: &[PathBuf]) -> String {
    let bytes = serde_json::to_vec(v).unwrap();
    let input = HookInput::parse("claude-code".parse::<Agent>().unwrap(), &bytes).unwrap();
    role_guard::guard_roots(&input, Some(dir), far(), roots).unwrap().to_stdout()
}

#[test]
fn session_directory_is_zygos_own_data() {
    // The limit and the role are read from the session directory: one lead edit there could switch the guard off.
    let fx = fx();
    let own = t3("the file is zygo's own data");
    // The session directory is in no work tree: the refusal is before the "outside" permit.
    assert_eq!(out(&fx, &write(&fx.dir.view_json(), "{}")), own);
    assert_eq!(out(&fx, &edit(&fx.dir.view_json(), "\"lead_edit_lines\":40", "\"lead_edit_lines\":1000", false)), own);
    assert_eq!(out(&fx, &write(&fx.dir.root.join("overrides.json"), "{}")), own);
    assert_eq!(out(&fx, &write(&fx.dir.root.join("new").join("deeper").join("x.txt"), "x\n")), own);
    let notebook =
        call("NotebookEdit", &fx.out, json!({"notebook_path": text(&fx.dir.root.join("nb.ipynb")), "new_source": "x", "edit_mode": "replace"}));
    assert_eq!(out(&fx, &notebook), own);
    // A relative target is joined to `cwd` first.
    assert_eq!(out(&fx, &call("Write", &fx.dir.root, json!({"file_path": "view.json", "content": "{}"}))), own);
    assert_eq!(log_lines(&fx.dir, "main").len(), 6);
    // Control: a sibling of the session directory is the lead's own material.
    assert_eq!(out(&fx, &write(&fx.out.join("note.md"), "x\n")), "");
    // A session directory in a repository is refused before the count.
    let inside = session(&fx.w, "s-in-repo", &view(40, 5));
    assert_eq!(out_in(Some(&inside), &write(&inside.view_json(), "{}")), own);
}

#[test]
fn config_and_cache_folders_are_zygos_own_data() {
    let fx = fx();
    let own = t3("the file is zygo's own data");
    let config = fx.t.path().join("config");
    fs::create_dir(&config).unwrap();
    // The cache root does not exist yet: the nearest ancestor that exists is resolved, and the rest is compared.
    let cache = fx.t.path().join("cache").join("zygo");
    // A config file in use that is not in the config folder (`ZYGO_CONFIG`) is one protected file.
    let file = fx.out.join("my-zygo.toml");
    let roots = [config.clone(), cache.clone(), file.clone()];
    let r = |v: &Value| out_roots(&fx.dir, v, &roots);
    assert_eq!(r(&write(&config.join("config.toml"), "[limits]\nlead_edit_lines = 1000\n")), own);
    assert_eq!(r(&write(&config.join("new").join("x.toml"), "x\n")), own);
    assert_eq!(r(&write(&cache.join("sessions").join("other").join("view.json"), "{}")), own);
    assert_eq!(r(&write(&file, "[limits]\nlead_edit_lines = 1000\n")), own);
    // The session directory of the call is protected with each set of folders.
    assert_eq!(r(&write(&fx.dir.view_json(), "{}")), own);
    // Control: a file next to the protected file, a folder whose name starts with a protected name, a repository.
    assert_eq!(r(&write(&fx.out.join("note.md"), "x\n")), "");
    assert_eq!(r(&write(&fx.t.path().join("config-notes").join("x.md"), "x\n")), "");
    assert_eq!(r(&write(&fx.w.join("new.txt"), "x\n")), "");
    assert_eq!(r(&write(&fx.w.join("new.txt"), &body(41))), t1(41, 40));
}

#[cfg(unix)]
#[test]
fn link_into_zygos_own_data_is_refused() {
    use std::os::unix::fs::symlink;
    let fx = fx();
    let own = t3("the file is zygo's own data");
    let config = fx.t.path().join("config");
    fs::create_dir(&config).unwrap();
    fs::write(config.join("config.toml"), "").unwrap();
    let roots = [config.clone()];
    // A folder link to the session directory and one to the config folder: the path is resolved before the compare.
    symlink(&fx.dir.root, fx.out.join("to-session")).unwrap();
    symlink(&config, fx.out.join("to-config")).unwrap();
    assert_eq!(out(&fx, &write(&fx.out.join("to-session").join("view.json"), "{}")), own);
    assert_eq!(out(&fx, &write(&fx.out.join("to-session").join("new").join("x"), "x\n")), own);
    assert_eq!(out_roots(&fx.dir, &write(&fx.out.join("to-config").join("config.toml"), "x\n"), &roots), own);
    assert_eq!(out_roots(&fx.dir, &write(&fx.out.join("to-config").join("new.toml"), "x\n"), &roots), own);
    // A link in a repository to the session directory: refused before the count.
    symlink(&fx.dir.root, fx.w.join("to-session")).unwrap();
    assert_eq!(out(&fx, &write(&fx.w.join("to-session").join("view.json"), "{}")), own);
    // A link that is the target itself is refused as a link (L§6.4 step 3).
    symlink(fx.dir.view_json(), fx.out.join("view-link")).unwrap();
    assert_eq!(out(&fx, &write(&fx.out.join("view-link"), "{}")), t3("the file is a symbolic link"));
    // The protected folder is given through a link: both sides are resolved.
    symlink(&config, fx.t.path().join("config-link")).unwrap();
    let through = [fx.t.path().join("config-link")];
    assert_eq!(out_roots(&fx.dir, &write(&config.join("config.toml"), "x\n"), &through), own);
}

#[test]
fn view_value_above_the_range_is_read_as_zero() {
    // A view is written by the launcher from a checked config; a value above the range is not the launcher's.
    let fx = fx();
    let small = write(&fx.w.join("new.txt"), "x\n");
    let outside = write(&fx.out.join("note.md"), "x\n");
    for (lines, files) in [(1001, 5), (40, 51), (u32::MAX, u32::MAX)] {
        let dir = session(fx.t.path(), &format!("s-{lines}-{files}"), &view(lines, files));
        assert_eq!(out_in(Some(&dir), &small), t0(), "{lines} {files}");
        assert_eq!(out_in(Some(&dir), &outside), t0(), "{lines} {files}");
    }
    // The highest values of the range are a limit.
    let top = session(fx.t.path(), "s-top", &view(1000, 50));
    assert_eq!(out_in(Some(&top), &write(&fx.w.join("new.txt"), &body(1000))), "");
    assert_eq!(out_in(Some(&top), &write(&fx.w.join("new.txt"), &body(1001))), t1(1001, 1000));
}

#[test]
fn text_file_with_no_line_count_is_a_refusal() {
    let fx = fx();
    fs::write(fx.w.join(".gitattributes"), "*.txt -diff\n").unwrap();
    fs::write(fx.w.join("notes.txt"), body(10)).unwrap();
    git(&fx.w, &["add", "-A"]);
    git(&fx.w, &["commit", "-q", "-m", "attributes"]);
    assert_eq!(out(&fx, &write(&fx.w.join("new.md"), "x\n")), "");
    // git gives `-` for the changed text file: 500 changed lines would count as 0.
    fs::write(fx.w.join("notes.txt"), body(500)).unwrap();
    assert_eq!(
        out(&fx, &write(&fx.w.join("new.md"), "x\n")),
        r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"zygo: the lead edit limit cannot be measured (git gives no line count for a text file). Delegate this change to the zygo-code subagent with the files, the change and how to check it, or ask the operator to reset the count with /zygo:lead-edit reset."}}"#
    );
    assert_eq!(out(&fx, &edit(&fx.w.join("notes.txt"), "line 4\n", "LINE 4\n", false)), t3("git gives no line count for a text file"));
}

// ---- second review of pull request #318 ----

#[test]
fn path_that_the_client_can_read_differently_is_refused() {
    // The guard and the client must read one path. These forms can name a different file for the client (a shell-like
    // `~`, white space that is cut, a final separator or `.` that follows a link), so each is "not complete".
    let fx = fx();
    let incomplete = t3("the tool input is not complete");
    let w = text(&fx.w).to_string();
    let out_dir = text(&fx.out).to_string();
    let cases = [
        format!(" {w}/a"),
        format!("\t{w}/a"),
        format!("{w}/new.txt "),
        format!("{w}/new.txt\n"),
        "~/w/new.txt".to_string(),
        "~".to_string(),
        format!("{out_dir}/dir/"),
        format!("{w}/"),
        format!("{w}/."),
        format!("{out_dir}/sub/."),
        ".".to_string(),
        "sub/.".to_string(),
    ];
    for path in &cases {
        // `cwd` is in no work tree: before the correction, each relative form was a permit there.
        let v = call("Write", &fx.out, json!({"file_path": path, "content": "x\n"}));
        assert_eq!(out(&fx, &v), incomplete, "{path:?}");
        let v = call("Edit", &fx.out, json!({"file_path": path, "old_string": "line 4\n", "new_string": "LINE 4\n"}));
        assert_eq!(out(&fx, &v), incomplete, "{path:?}");
        let v = call("NotebookEdit", &fx.out, json!({"notebook_path": path, "new_source": "x", "edit_mode": "replace"}));
        assert_eq!(out(&fx, &v), incomplete, "{path:?}");
    }
    if cfg!(windows) {
        let v = call("Write", &fx.out, json!({"file_path": format!("{out_dir}\\dir\\"), "content": "x\n"}));
        assert_eq!(out(&fx, &v), incomplete);
    }
    // Control: white space and `~` inside the path, and a name that starts with a dot, are a usual path.
    assert_eq!(out(&fx, &write(&fx.out.join("my notes").join("a ~ b.md"), "x\n")), "");
    assert_eq!(out(&fx, &write(&fx.out.join(".hidden"), "x\n")), "");
    assert_eq!(out(&fx, &write(&fx.w.join(".config.yml"), "x\n")), "");
}

#[cfg(unix)]
#[test]
fn link_to_a_tracked_file_with_a_final_separator_is_refused() {
    // `<out>/flink/`: `flink` is a link to a tracked file. With the final separator the link is followed, so the
    // path is not a link for the guard, and its nearest ancestor that exists is in no work tree.
    let fx = fx();
    std::os::unix::fs::symlink(fx.w.join("a"), fx.out.join("flink")).unwrap();
    let path = format!("{}/flink/", text(&fx.out));
    let v = call("Write", &fx.out, json!({"file_path": path, "content": body(500)}));
    assert_eq!(out(&fx, &v), t3("the tool input is not complete"));
    assert_eq!(out(&fx, &write(&fx.out.join("flink"), &body(500))), t3("the file is a symbolic link"));
}

#[cfg(unix)]
#[test]
fn link_that_does_not_resolve_in_the_path_is_refused() {
    // `<out>/dangling/f.txt`: the client can make the folder that the link names, in a repository or not.
    let fx = fx();
    std::os::unix::fs::symlink(fx.w.join("not-there-yet"), fx.out.join("dangling")).unwrap();
    let link = t3("the file is a symbolic link");
    assert_eq!(out(&fx, &write(&fx.out.join("dangling").join("f.txt"), "x\n")), link);
    assert_eq!(out(&fx, &write(&fx.out.join("dangling").join("deeper").join("f.txt"), &body(500))), link);
    // Control: a folder link that resolves is followed, and the target is measured where it is.
    std::os::unix::fs::symlink(&fx.w, fx.out.join("to-w")).unwrap();
    assert_eq!(out(&fx, &write(&fx.out.join("to-w").join("new.txt"), &body(40))), "");
    assert_eq!(out(&fx, &write(&fx.out.join("to-w").join("new.txt"), &body(41))), t1(41, 40));
}

#[cfg(unix)]
#[test]
fn repository_whose_git_folder_cannot_be_read_is_not_outside() {
    use std::os::unix::fs::PermissionsExt;
    let fx = fx();
    let locked = repo(fx.t.path(), "locked");
    let dot_git = locked.join(".git");
    fs::set_permissions(&dot_git, fs::Permissions::from_mode(0o000)).unwrap();
    let root_user = fs::read_dir(&dot_git).is_ok();
    let got_top = out(&fx, &write(&locked.join("new.txt"), &body(500)));
    let got_below = out(&fx, &write(&locked.join("sub").join("deeper").join("new.txt"), &body(500)));
    fs::set_permissions(&dot_git, fs::Permissions::from_mode(0o755)).unwrap();
    if root_user {
        return; // root reads the folder: the case cannot be made
    }
    assert_eq!(got_top, t3("git rev-parse: failed"));
    assert_eq!(got_below, t3("git rev-parse: failed"));
    // A `.git` entry that is no repository (an empty folder, a file) above the target: not "outside" also.
    fs::create_dir_all(fx.out.join("odd").join(".git")).unwrap();
    assert_eq!(out(&fx, &write(&fx.out.join("odd").join("note.md"), "x\n")), t3("git rev-parse: failed"));
    // Control: with the permission back, the repository is measured.
    assert_eq!(out(&fx, &write(&locked.join("new.txt"), &body(41))), t1(41, 40));
}

#[test]
fn absent_text_in_a_large_file_that_is_not_utf8_is_one_pass() {
    // 8 MiB with one 0xFF byte, and a 64 KiB `old_string` that is not in the file. A search that compares the text at
    // each position does not end in a minute; one pass ends in a second or two.
    let fx = fx();
    let mut content = vec![b'a'; MIB8];
    content[MIB8 / 2] = 0xFF;
    fs::write(fx.w.join("big.txt"), &content).unwrap();
    let absent = "a".repeat(64 * 1024) + "b";
    let start = Instant::now();
    let got = out(&fx, &edit(&fx.w.join("big.txt"), &absent, "c", false));
    let all = out(&fx, &edit(&fx.w.join("big.txt"), &absent, "c", true));
    let took = start.elapsed();
    // Not found: the size of the input counts (1 + 1 lines), with the 1 line of the new file `big.txt`.
    assert_eq!(got, "");
    assert_eq!(all, t3("the edit cannot be computed"));
    assert!(took < Duration::from_secs(60), "{took:?}");
}

// ---- the lead edit base (L§6.11) ----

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

/// Writes the base entry of the checkout `fx.w` in the session directory, as a reset does.
fn set_base(fx: &Fx, head: &str, lines: u64, files: u64) {
    let top = zygo_core::paths::canonical(&fx.w).unwrap();
    lead_edit::write_base(&fx.dir.root, &top, &Base { head: head.into(), lines, files }).unwrap();
}

#[test]
fn lead_base_is_taken_from_the_count() {
    // L§6.11 acceptance item 1, with the base written directly: 60 lines in 6 files, limits 40 and 5.
    let fx = fx();
    files(&fx.w, "n", 6);
    let one = write(&fx.w.join("new.txt"), "x\n");
    assert_eq!(out(&fx, &one), t2(7, 5));
    set_base(&fx, &head(&fx.w), 60, 6);
    assert_eq!(out(&fx, &one), "");
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), &body(40))), "");
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), &body(41))), t1(41, 40));
    // T2 keeps its text: 11 files in the count, 6 in the base, and the target.
    files(&fx.w, "m", 5);
    assert_eq!(out(&fx, &one), t2(6, 5));
    // max(0, count − base): a base above the count gives 0 lines and 0 files.
    set_base(&fx, &head(&fx.w), 1000, 100);
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), &body(40))), "");
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), &body(41))), t1(41, 40));
}

#[test]
fn lead_base_is_not_used_after_a_commit() {
    // Item 2: the entry has the old `head`. The guard does not use it and does not delete it (L-C2).
    let fx = fx();
    files(&fx.w, "n", 6);
    set_base(&fx, &head(&fx.w), 60, 6);
    let one = write(&fx.w.join("new.txt"), "x\n");
    assert_eq!(out(&fx, &one), "");
    git(&fx.w, &["add", "-A"]);
    git(&fx.w, &["commit", "-q", "-m", "b"]);
    files(&fx.w, "p", 6);
    let file = fx.dir.root.join("lead-edit-base.json");
    let before = fs::read(&file).unwrap();
    assert_eq!(out(&fx, &one), t2(7, 5));
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[test]
fn lead_base_bad_file_or_other_head_is_no_base() {
    // Item 4: each case decides as with no file, and the guard leaves the file as it is.
    let fx = fx();
    files(&fx.w, "n", 6);
    let one = write(&fx.w.join("new.txt"), "x\n");
    let file = fx.dir.root.join("lead-edit-base.json");
    for text in ["not json", "[]"] {
        fs::write(&file, text).unwrap();
        assert_eq!(out(&fx, &one), t2(7, 5), "{text}");
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
    }
    fs::remove_file(&file).unwrap();
    set_base(&fx, "other", 60, 6);
    let before = fs::read(&file).unwrap();
    assert_eq!(out(&fx, &one), t2(7, 5), "a different head");
    assert_eq!(fs::read(&file).unwrap(), before);
    // An entry of a different checkout only.
    fs::remove_file(&file).unwrap();
    lead_edit::write_base(&fx.dir.root, &fx.out, &Base { head: head(&fx.w), lines: 60, files: 6 }).unwrap();
    assert_eq!(out(&fx, &one), t2(7, 5), "no entry for the checkout");
}

/// The child of `lead_base_git_calls_are_counted`: the one `git` of its `PATH` writes each call to a file and then
/// runs the real git. The parent made the repository, so each line of the file is a call of the guard.
#[cfg(unix)]
#[test]
#[ignore = "run by lead_base_git_calls_are_counted with a PATH that holds a recording git"]
fn lead_base_git_calls_child() {
    // Run alone (not by its parent), the child has no repository: it passes with no check.
    let Some(w) = std::env::var_os("ZYGO_TEST_LEAD_REPO") else { return };
    let w = PathBuf::from(w);
    let head = std::env::var("ZYGO_TEST_LEAD_HEAD").unwrap();
    let log = PathBuf::from(std::env::var_os("ZYGO_TEST_GIT_LOG").unwrap());
    let top = fs::canonicalize(&w).unwrap();
    let t = TempDir::new().unwrap();
    let dir = session(t.path(), "s", &view(40, 5));
    let one = write(&w.join("new.txt"), "x\n");
    let g = |rest: &str| format!("-c core.fsmonitor=false -C {} {rest}", top.display());
    // G1 to G4 of L§6.2: the calls before this node.
    let today = vec![
        g("rev-parse --path-format=absolute --show-toplevel"),
        g("check-ignore -q -- new.txt"),
        g("diff HEAD --numstat -z --no-renames --no-ext-diff --no-textconv --ignore-submodules=all"),
        g("ls-files --others --exclude-standard -z"),
    ];
    let with_head: Vec<String> = today.iter().cloned().chain([g("rev-parse HEAD")]).collect();
    let calls = |want: &str| -> Vec<String> {
        let _ = fs::remove_file(&log);
        assert_eq!(out_in(Some(&dir), &one), want);
        fs::read_to_string(&log).unwrap().lines().map(str::to_string).collect()
    };
    let entry = |top: &Path, head: &str| lead_edit::write_base(&dir.root, top, &Base { head: head.into(), lines: 0, files: 0 }).unwrap();
    // Item 8: no file, and no entry for the checkout: no added git process.
    assert_eq!(calls(""), today, "no file");
    fs::write(dir.root.join("lead-edit-base.json"), "not json").unwrap();
    assert_eq!(calls(""), today, "text that is not JSON");
    entry(Path::new("/elsewhere"), &head);
    assert_eq!(calls(""), today, "no entry for the checkout");
    // An entry: one `rev-parse HEAD` after G4.
    entry(&top, "other");
    assert_eq!(calls(""), with_head, "a different head");
    entry(&top, &head);
    assert_eq!(calls(""), with_head, "the head of the entry");
    // The recording git exits 1 for `rev-parse HEAD` while this file is there.
    fs::write(format!("{}.fail", log.display()), "").unwrap();
    assert_eq!(calls(&t3("git rev-parse: failed")), with_head);
}

#[cfg(unix)]
#[test]
fn lead_base_git_calls_are_counted() {
    use std::os::unix::fs::PermissionsExt;
    let fx = fx();
    let bin = fx.t.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let script = r#"#!/bin/sh
printf '%s\n' "$*" >> "$ZYGO_TEST_GIT_LOG"
case "$*" in *"rev-parse HEAD") [ -e "$ZYGO_TEST_GIT_LOG.fail" ] && exit 1 ;; esac
PATH="$ZYGO_TEST_REAL_PATH" exec git "$@"
"#;
    fs::write(bin.join("git"), script).unwrap();
    fs::set_permissions(bin.join("git"), fs::Permissions::from_mode(0o755)).unwrap();
    let got = Command::new(std::env::current_exe().unwrap())
        .args(["lead_base_git_calls_child", "--exact", "--ignored", "--test-threads=1", "--nocapture"])
        .env("PATH", &bin)
        .env("ZYGO_TEST_REAL_PATH", std::env::var_os("PATH").unwrap())
        .env("ZYGO_TEST_GIT_LOG", fx.t.path().join("git.log"))
        .env("ZYGO_TEST_LEAD_REPO", &fx.w)
        .env("ZYGO_TEST_LEAD_HEAD", head(&fx.w))
        .output()
        .unwrap();
    let (so, se) = (String::from_utf8_lossy(&got.stdout), String::from_utf8_lossy(&got.stderr));
    assert!(got.status.success() && so.contains("1 passed"), "stdout:\n{so}\nstderr:\n{se}");
}

// ---- L§6.12: the limit applies only during an execute run; the count resets at compact and clear ----

fn input_of(v: &Value) -> HookInput {
    HookInput::parse("claude-code".parse::<Agent>().unwrap(), &serde_json::to_vec(v).unwrap()).unwrap()
}

/// A Claude Code `Skill` call of the main loop.
fn skill(cwd: &Path, name: &str) -> Value {
    call("Skill", cwd, json!({"skill": name, "args": "docs/work/x/graph.md"}))
}

fn in_run(dir: &SessionDir) -> bool {
    lead_edit::in_run(&dir.root)
}

#[test]
fn outside_an_execute_run_each_lead_edit_is_permitted() {
    let fx = fx();
    let idle = idle_session(fx.t.path(), "idle", &view(40, 5));
    assert!(!in_run(&idle));
    // Above the line limit, above the file limit, a file git ignores, a file outside a repository.
    assert_eq!(out_in(Some(&idle), &write(&fx.w.join("new.txt"), &body(307))), "");
    files(&fx.w, "n", 6);
    assert_eq!(out_in(Some(&idle), &write(&fx.w.join("new.txt"), "x\n")), "");
    assert_eq!(out_in(Some(&idle), &write(&fx.w.join("ignored.txt"), "x\n")), "");
    assert_eq!(out_in(Some(&idle), &write(&fx.out.join("note.md"), "x\n")), "");
    // A limit of 0 (T0) refuses nothing outside a run.
    let zero = idle_session(fx.t.path(), "zero", &view(0, 0));
    assert_eq!(out_in(Some(&zero), &write(&fx.w.join("new.txt"), &body(41))), "");
    assert!(log_lines(&idle, "main").is_empty() && log_lines(&zero, "main").is_empty());
    // zygo's own data stays refused (L§6.4 step 3b), with a guard line and a text with no reset.
    let own = own_outside();
    assert_eq!(out_in(Some(&idle), &write(&idle.view_json(), "{}")), own);
    assert_eq!(out_in(Some(&zero), &write(&zero.root.join("overrides.json"), "{}")), own);
    assert_eq!(out_roots(&idle, &write(&fx.out.join("config.toml"), "x\n"), std::slice::from_ref(&fx.out)), own);
    assert_eq!(log_lines(&idle, "main").len(), 2);
    // The same session in a run: today's refusals.
    lead_edit::start_run(&idle.root, "execute-work", None).unwrap();
    assert_eq!(out_in(Some(&idle), &write(&fx.w.join("new.txt"), "x\n")), t2(7, 5));
}

#[cfg(unix)]
#[test]
fn outside_an_execute_run_only_zygos_own_data_is_refused() {
    // L§6.12: a target that steps 2 to 3a cannot check passes outside a run, unless its path resolves into zygo's own
    // data.
    use std::os::unix::fs::symlink;
    let fx = fx();
    let idle = idle_session(fx.t.path(), "idle", &view(40, 5));
    let pass = |v: &Value| assert_eq!(out_in(Some(&idle), v), "", "{v}");
    // A link to a repository file (CLAUDE.md -> AGENTS.md), and a link to a file outside a repository.
    fs::write(fx.w.join("AGENTS.md"), "x\n").unwrap();
    symlink("AGENTS.md", fx.w.join("CLAUDE.md")).unwrap();
    pass(&write(&fx.w.join("CLAUDE.md"), "y\n"));
    pass(&edit(&fx.w.join("CLAUDE.md"), "x", "y", false));
    symlink(fx.out.join("note.md"), fx.out.join("note-link")).unwrap();
    pass(&write(&fx.out.join("note-link"), "y\n"));
    // A `..` component inside the repository, through a folder that exists and through one that does not.
    fs::create_dir(fx.w.join("sub")).unwrap();
    pass(&write(&fx.w.join("sub").join("..").join("new.txt"), &body(41)));
    pass(&write(&fx.w.join("none").join("..").join("new.txt"), "x\n"));
    // A `..` out of the session directory into the repository.
    pass(&write(&idle.root.join("..").join("w").join("new.txt"), "x\n"));
    // A folder of the path that is a link to nothing outside zygo's data.
    symlink(fx.t.path().join("nowhere"), fx.w.join("dangling")).unwrap();
    pass(&write(&fx.w.join("dangling").join("x.txt"), "x\n"));
    // An input that is not complete: no path, a relative path with no `cwd`, white space at an end, a final separator.
    pass(&call("Write", &fx.w, json!({"content": "x"})));
    let mut relative = call("Write", &fx.w, json!({"file_path": "new.txt", "content": "x"}));
    relative.as_object_mut().unwrap().remove("cwd");
    pass(&relative);
    pass(&call("Write", &fx.w, json!({"file_path": format!("{} ", text(&fx.w.join("new.txt"))), "content": "x"})));
    pass(&call("Write", &fx.w, json!({"file_path": format!("{}/", text(&fx.w.join("sub"))), "content": "x"})));
    assert!(log_lines(&idle, "main").is_empty());
    // Each such path that resolves into the session directory is refused with the own-data text.
    let own = own_outside();
    let refuse = |v: &Value| assert_eq!(out_in(Some(&idle), v), own, "{v}");
    symlink(idle.view_json(), fx.out.join("view-link")).unwrap();
    refuse(&write(&fx.out.join("view-link"), "{}"));
    // A link to a file that does not exist yet, and a chain of two links.
    symlink(idle.root.join("new.json"), fx.out.join("new-link")).unwrap();
    refuse(&write(&fx.out.join("new-link"), "{}"));
    symlink(fx.out.join("view-link"), fx.w.join("chain")).unwrap();
    refuse(&write(&fx.w.join("chain"), "{}"));
    // A `..` path into the session directory.
    refuse(&write(&fx.out.join("..").join("idle").join("view.json"), "{}"));
    refuse(&write(&fx.w.join("none").join("..").join("..").join("idle").join("overrides.json"), "{}"));
    // A folder link to a folder of the session directory that does not exist yet.
    symlink(idle.root.join("newdir"), fx.out.join("dir-link")).unwrap();
    refuse(&write(&fx.out.join("dir-link").join("x.json"), "{}"));
    // An input that is not complete, whose path is in the session directory.
    refuse(&call("Write", &fx.w, json!({"file_path": format!("{} ", text(&idle.view_json())), "content": "x"})));
    assert_eq!(log_lines(&idle, "main").len(), 7);
    // A loop of links resolves to nothing: it passes.
    symlink(fx.out.join("loop-b"), fx.out.join("loop-a")).unwrap();
    symlink(fx.out.join("loop-a"), fx.out.join("loop-b")).unwrap();
    pass(&write(&fx.out.join("loop-a"), "x\n"));
}

#[test]
fn record_that_cannot_be_read_is_no_run() {
    let fx = fx();
    let idle = idle_session(fx.t.path(), "idle", &view(40, 5));
    let big = write(&fx.w.join("new.txt"), &body(41));
    let file = idle.root.join(lead_edit::RUN_FILE);
    fs::write(&file, b"not json").unwrap();
    assert!(!in_run(&idle));
    assert_eq!(out_in(Some(&idle), &big), "");
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert!(!in_run(&idle));
    assert_eq!(out_in(Some(&idle), &big), "");
}

#[test]
fn skill_call_of_the_main_loop_starts_a_run() {
    let fx = fx();
    let big = write(&fx.w.join("new.txt"), &body(41));
    for name in ["execute-work", "act101:execute-work", "my-plugin:execute-work"] {
        let dir = idle_session(fx.t.path(), &format!("s-{}", name.replace(':', "-")), &view(40, 5));
        assert_eq!(out_in(Some(&dir), &big), "", "{name}");
        assert_eq!(out_in(Some(&dir), &skill(&fx.w, name)), "", "{name}");
        assert!(in_run(&dir), "{name}");
        assert_eq!(out_in(Some(&dir), &big), t1(41, 40), "{name}");
    }
    // Another skill, a name that only contains the word, and a subagent's call start no run.
    let dir = idle_session(fx.t.path(), "other", &view(40, 5));
    for name in ["act101:plan-work", "my-execute-work", "execute-work-2", "act101:execute-work:x"] {
        assert_eq!(out_in(Some(&dir), &skill(&fx.w, name)), "", "{name}");
    }
    let mut sub = skill(&fx.w, "act101:execute-work");
    sub["agent_id"] = json!("a590dc80aeb0c1e6b");
    assert_eq!(out_in(Some(&dir), &sub), "");
    assert!(!in_run(&dir));
    assert!(log_lines(&dir, "main").is_empty());
}

#[test]
fn typed_execute_work_prompt_starts_a_run() {
    let fx = fx();
    let paths = zygo_core::paths::Paths::from_env();
    let prompt = |dir: &SessionDir, text: &str, sub: bool| {
        let mut v = json!({
            "session_id": "00000000-0000-4000-8000-000000000001",
            "cwd": text_of(&fx.w),
            "hook_event_name": "UserPromptSubmit",
            "prompt": text
        });
        if sub {
            v["agent_id"] = json!("a590dc80aeb0c1e6b");
        }
        let root = dir.root.clone();
        let env = move |k: &str| (k == "ZYGO_SESSION_DIR").then(|| root.clone().into_os_string());
        zygo_hooks::prompt::run_in_env(&input_of(&v), None, Duration::from_secs(4), &paths, &env).unwrap().to_stdout()
    };
    for (i, text) in ["/execute-work", "/act101:execute-work docs/work/x/graph.md", "/act101:execute-work\nresume"].into_iter().enumerate() {
        let dir = idle_session(fx.t.path(), &format!("p{i}"), &view(40, 5));
        assert_eq!(prompt(&dir, text, false), "", "{text}");
        assert!(in_run(&dir), "{text}");
    }
    let dir = idle_session(fx.t.path(), "none", &view(40, 5));
    for text in ["/act101:plan-work", "please /execute-work", "/execute-work-2", "execute-work", "/zygo:lead-edit reset"] {
        let _ = prompt(&dir, text, false);
        assert!(!in_run(&dir), "{text}");
    }
    assert_eq!(prompt(&dir, "/execute-work", true), "");
    assert!(!in_run(&dir));
}

/// SL-D10 rule 3: the first word after the skill name is the graph of the run record: `docs/<dir>/<program>` with an
/// optional `/graph.md`, or a bare program name, each part a program name (the rule of the plan reader).
#[test]
fn typed_execute_work_prompt_records_the_graph() {
    let root = PathBuf::from("/work/repo");
    let graph = |text: &str| zygo_hooks::prompt::execute_work_graph(text, || vec![root.clone()]);
    for (text, want) in [
        ("/execute-work docs/sdlc/ranch-hub-mvp/graph.md", Some("docs/sdlc/ranch-hub-mvp/graph.md")),
        ("/act101:execute-work ./docs/sdlc/ranch-hub-mvp/ go", Some("docs/sdlc/ranch-hub-mvp")),
        ("/execute-work\nranch-hub-mvp", Some("ranch-hub-mvp")),
        ("/execute-work /work/repo/docs/work/x/graph.md", Some("docs/work/x/graph.md")),
        ("/execute-work /work/repo/docs/work/x", Some("docs/work/x")),
        ("/execute-work", None),
        ("/execute-work --resume", None),
        ("/execute-work ../x/graph.md", None),
        ("/execute-work /elsewhere/docs/x/graph.md", None),
        ("/execute-work docs/../x/graph.md", None),
        ("/execute-work a:b", None),
        ("/execute-work .hidden/graph.md", None),
        // The one path rule: `docs/<dir>/<program>[/graph.md]`, each part a program name.
        ("/execute-work x/graph.md", None),
        ("/execute-work docs/work/x/y/graph.md", None),
        ("/execute-work docs/work", None),
        ("/execute-work docs/.hid/x/graph.md", None),
        ("/execute-work docs/work/x/other.md", None),
        ("/execute-work graph.md", None),
    ] {
        assert_eq!(graph(text).as_deref(), want, "{text}");
    }
    assert_eq!(zygo_hooks::prompt::execute_work_graph("/execute-work /work/x", Vec::new), None);
    // `roots` is not called for a path that is not absolute.
    assert_eq!(zygo_hooks::prompt::execute_work_graph("/execute-work docs/work/x", || panic!("no roots needed")).as_deref(), Some("docs/work/x"));

    // The record of a typed prompt holds the graph.
    let fx = fx();
    let paths = zygo_core::paths::Paths::from_env();
    let dir = idle_session(fx.t.path(), "graph", &view(40, 5));
    let v = json!({
        "session_id": "00000000-0000-4000-8000-000000000001",
        "cwd": text_of(&fx.w),
        "hook_event_name": "UserPromptSubmit",
        "prompt": "/act101:execute-work docs/sdlc/x/graph.md"
    });
    let root = dir.root.clone();
    let env = move |k: &str| (k == "ZYGO_SESSION_DIR").then(|| root.clone().into_os_string());
    zygo_hooks::prompt::run_in_env(&input_of(&v), None, Duration::from_secs(4), &paths, &env).unwrap();
    assert_eq!(zygo_work::lead_edit::run_graph(&dir.root).as_deref(), Some("docs/sdlc/x/graph.md"));
}

/// An absolute graph path is made relative to the repository root, not to the hook `cwd`, which can be a subfolder.
#[test]
fn typed_execute_work_absolute_path_is_relative_to_the_repository_root() {
    let fx = fx();
    let repo = fx.t.path().join("repo");
    let sub = repo.join("crates/x");
    std::fs::create_dir_all(&sub).unwrap();
    let git = |args: &[&str]| {
        let o = std::process::Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap();
        assert!(o.status.success(), "{args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "--allow-empty", "-m", "first"]);
    let repo = repo.canonicalize().unwrap();
    let paths = zygo_core::paths::Paths::from_env();
    let dir = idle_session(fx.t.path(), "root", &view(40, 5));
    let root = dir.root.clone();
    let env = move |k: &str| (k == "ZYGO_SESSION_DIR").then(|| root.clone().into_os_string());
    for (word, want) in [
        (format!("{}/docs/work/x/graph.md", repo.display()), Some("docs/work/x/graph.md")),
        (format!("{}/crates/x/docs/work/x/graph.md", repo.display()), None),
    ] {
        let v = json!({
            "session_id": "00000000-0000-4000-8000-000000000001",
            "cwd": text_of(&repo.join("crates/x")),
            "hook_event_name": "UserPromptSubmit",
            "prompt": format!("/execute-work {word}")
        });
        zygo_hooks::prompt::run_in_env(&input_of(&v), None, Duration::from_secs(4), &paths, &env).unwrap();
        assert_eq!(zygo_work::lead_edit::run_graph(&dir.root).as_deref(), want, "{word}");
    }
}

/// H1 D4, L§6.12: only an execute-work prompt of the main loop asks for `ZYGO_SESSION_DIR`; any other prompt reads
/// no session view.
#[test]
fn other_prompt_does_not_read_the_session_dir() {
    let fx = fx();
    let paths = zygo_core::paths::Paths::from_env();
    let asked = |text: &str, sub: bool| {
        let mut v = json!({
            "session_id": "00000000-0000-4000-8000-000000000001",
            "cwd": text_of(&fx.w),
            "hook_event_name": "UserPromptSubmit",
            "prompt": text
        });
        if sub {
            v["agent_id"] = json!("a590dc80aeb0c1e6b");
        }
        let asked = std::sync::Mutex::new(Vec::new());
        let env = |k: &str| {
            asked.lock().unwrap().push(k.to_string());
            None
        };
        zygo_hooks::prompt::run_in_env(&input_of(&v), None, Duration::from_secs(4), &paths, &env).unwrap();
        asked.into_inner().unwrap()
    };
    for text in ["hello", "/act101:plan-work", "please /execute-work", "/zygo:status"] {
        assert!(!asked(text, false).contains(&"ZYGO_SESSION_DIR".to_string()), "{text}");
    }
    assert!(!asked("/execute-work", true).contains(&"ZYGO_SESSION_DIR".to_string()));
    assert!(asked("/execute-work", false).contains(&"ZYGO_SESSION_DIR".to_string()));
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
fn clear_ends_the_run_and_compact_keeps_it() {
    let fx = fx();
    assert!(in_run(&fx.dir));
    let _ = start_out(&fx.dir, &start(&fx.w, "compact", false));
    assert!(in_run(&fx.dir));
    let _ = start_out(&fx.dir, &start(&fx.w, "clear", true));
    assert!(in_run(&fx.dir), "a subagent's start does not end the run");
    let _ = start_out(&fx.dir, &start(&fx.w, "startup", false));
    let _ = start_out(&fx.dir, &start(&fx.w, "resume", false));
    assert!(in_run(&fx.dir));
    let _ = start_out(&fx.dir, &start(&fx.w, "clear", false));
    assert!(!in_run(&fx.dir));
    assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), &body(41))), "");
    // A clear with no run is no error.
    let _ = start_out(&fx.dir, &start(&fx.w, "clear", false));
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
        // In a run (a clear ended it: start one), the reset files are not counted.
        lead_edit::start_run(&fx.dir.root, "execute-work", None).unwrap();
        assert_eq!(out(&fx, &write(&fx.w.join("new.txt"), &body(40))), "", "{source}");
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

/// J13 through the real hook and the built plugin: a planning edit is permitted at the limit, a code edit is not.
#[test]
fn planning_edit_is_permitted_at_the_limit_through_the_plugin() {
    let fx = fx_with(4, 1);
    fs::write(fx.w.join("a"), body(10).replace("line 1\n", "one\n").replace("line 2\n", "two\n")).unwrap();
    fs::create_dir_all(fx.w.join("docs/work/p")).unwrap();
    fs::create_dir_all(fx.w.join("docs/specs")).unwrap();
    assert_eq!(out(&fx, &write(&fx.w.join("docs/work/p/graph.md"), &body(30))), "");
    assert_eq!(out(&fx, &write(&fx.w.join("docs/specs/x.md"), &body(30))), "");
    assert_ne!(out(&fx, &write(&fx.w.join("src.txt"), &body(30))), "");
    // A planning file does not enter the count: the start base and the plugin's count agree.
    fs::write(fx.w.join("docs/specs/x.md"), body(30)).unwrap();
    assert_eq!(out(&fx, &write(&fx.w.join("docs/specs/x.md"), &body(31))), "");
}

/// K8: a `NotebookEdit` of a planning path is permitted at the limit; any other notebook has no measure.
#[test]
fn notebook_edit_of_a_planning_path_is_permitted_through_the_plugin() {
    let fx = fx_with(4, 1);
    fs::write(fx.w.join("a"), body(10).replace("line 1\n", "one\n").replace("line 2\n", "two\n")).unwrap();
    for dir in ["docs/work/p", "docs/workshop", "src"] {
        fs::create_dir_all(fx.w.join(dir)).unwrap();
    }
    let nb = |rel: &str| call("NotebookEdit", &fx.w, json!({"notebook_path": text(&fx.w.join(rel)), "new_source": "x", "edit_mode": "replace"}));
    assert_eq!(out(&fx, &nb("docs/work/p/nb.ipynb")), "");
    assert_eq!(out(&fx, &nb("src/nb.ipynb")), t3("this tool has no measure"));
    assert_eq!(out(&fx, &nb("docs/workshop/nb.ipynb")), t3("this tool has no measure"));
}

/// K4: the component reads the link count (`probe.link-count`), so a planning path that is a hard link of a counted
/// file is counted; a planning file with one link is not.
#[cfg(unix)]
#[test]
fn hard_linked_planning_path_is_counted_through_the_plugin() {
    let fx = fx_with(4, 1);
    fs::write(fx.w.join("a"), body(10).replace("line 1\n", "one\n").replace("line 2\n", "two\n")).unwrap();
    fs::create_dir_all(fx.w.join("docs/work/p")).unwrap();
    fs::hard_link(fx.w.join("a"), fx.w.join("docs/work/p/x.md")).unwrap();
    fs::write(fx.w.join("docs/work/p/y.md"), body(10)).unwrap();
    // The hard link is another path of a counted file: it is a new file in the count and is above the limit.
    let linked = out(&fx, &edit(&fx.w.join("docs/work/p/x.md"), "line 5", "five", false));
    assert_eq!(linked, t2(2, 1));
    // A planning file with one link is permitted.
    assert_eq!(out(&fx, &edit(&fx.w.join("docs/work/p/y.md"), "line 5", "five", false)), "");
    // A notebook at a hard-linked planning path has no measure.
    fs::hard_link(fx.w.join("a"), fx.w.join("docs/work/p/nb.ipynb")).unwrap();
    let nb =
        call("NotebookEdit", &fx.w, json!({"notebook_path": text(&fx.w.join("docs/work/p/nb.ipynb")), "new_source": "x", "edit_mode": "replace"}));
    assert_eq!(out(&fx, &nb), t3("this tool has no measure"));
}

/// A Claude Code `PostToolUse` input of the main loop for the edit `v` (a `PreToolUse` input).
fn after(v: &Value) -> Value {
    let mut p = v.clone();
    p["hook_event_name"] = json!("PostToolUse");
    p["tool_response"] = json!({"success": true});
    p
}

/// The hook `work` of the plugin for the `PostToolUse` input `v` (the lead's post-tool step).
fn post_work(fx: &Fx, v: &Value) {
    let bytes = serde_json::to_vec(v).unwrap();
    let input = HookInput::parse("claude-code".parse::<Agent>().unwrap(), &bytes).unwrap();
    let ctx = zygo_work::hooks::HookCtx {
        session_dir: &fx.dir,
        session: "00000000-0000-4000-8000-000000000001".into(),
        usage_db: fx.t.path().join("usage.db"),
        now: 1_000,
        config: &|_| None,
        item: &|_, _| None,
        warn: &|l| panic!("{l}"),
        temp_roots: Vec::new(),
    };
    zygo_work::hooks::run_in(&input, &ctx, &zygo_core::paths::Paths::from_env()).unwrap();
}

/// L§6.4 step 9a: the link is made after the pre-check. The write through the planning path changes the counted file
/// without a measure. The post-tool step sees the link count, and from then on no planning path is exempt: the next
/// guard call counts the change, also for a planning path that has one link.
#[cfg(unix)]
#[test]
fn planning_link_made_after_the_pre_check_is_counted_on_the_next_call() {
    let fx = fx_with(4, 5);
    // The hook `work` runs when the view has the toggle `work_units`, as after a launch.
    SessionView { work_units: true, ..view(4, 5) }.save(&fx.dir).unwrap();
    fs::create_dir_all(fx.w.join("docs/work/p")).unwrap();
    let (x, z) = (fx.w.join("docs/work/p/x.md"), fx.w.join("docs/work/p/z.md"));
    fs::write(&x, body(10)).unwrap();
    fs::write(&z, body(10)).unwrap();
    let first = edit(&x, "line 5", "five", false);
    // The pre-check: one link, permitted.
    assert_eq!(out(&fx, &first), "");
    // The race: the path becomes a hard link of the counted file, and the client writes 9 changed lines through it.
    fs::remove_file(&x).unwrap();
    fs::hard_link(fx.w.join("a"), &x).unwrap();
    fs::write(&x, body(10).replace("line", "LINE")).unwrap();
    post_work(&fx, &after(&first));
    // The next call, to another planning path with one link, counts the change: 10 lines out and 10 in, and the edit (2), limit 4.
    assert_eq!(out(&fx, &edit(&z, "line 5", "five", false)), t1(22, 4));
}
