//! Lead quick-edit design L§6.11 acceptance items 1, 3, 5, 6 and 7: `/zygo:lead-edit reset` through the `zygo` binary,
//! with the prompt hook and the role guard, and the refusal of the shell form `zygo lead-edit`.

mod common;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use zygo_core::{session_dir::SessionDir, session_view::SessionView, Agent};

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };
/// L§6.11 "Who can reset": the line of the refused shell form.
const SHELL_REFUSED: &str = "zygo lead-edit: type /zygo:lead-edit reset in the session\n";
const USAGE: &str = "usage: /zygo:lead-edit reset";
const OFF: &str = "lead edit is off for this session; nothing to reset";
const T2_SEVEN: &str = "zygo: this edit is above the lead edit limit: the change that is not committed would be in 7 files (limit 5). The count includes the change in the checkout that is not committed yet, so even a small change goes to zygo-code. Delegate this change to the zygo-code subagent with the files, the change and how to check it, or ask the operator to reset the count with /zygo:lead-edit reset.";
const T1_41: &str = "zygo: this edit is above the lead edit limit: the change that is not committed would be 41 changed lines (limit 40). The count includes the change in the checkout that is not committed yet, so even a small change goes to zygo-code. Delegate this change to the zygo-code subagent with the files, the change and how to check it, or ask the operator to reset the count with /zygo:lead-edit reset.";

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/claude-code/hooks").join(name);
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

/// The session directory `home/s` with a view of a lead session: the effective role is the main role when `lead`,
/// and the limits are the defaults that a `view.json` without the fields reads (40 lines, 5 files).
fn session(home: &Path, lead: bool) -> SessionDir {
    std::fs::write(home.join("config.toml"), "").unwrap();
    let sd = SessionDir::new(home.join("s"));
    sd.create().unwrap();
    SessionView { session: "S1".into(), agent: "claude-code".parse::<Agent>().unwrap(), main_role: "lead".into(), ..Default::default() }
        .save(&sd)
        .unwrap();
    let mut view = SessionView::load(&sd).unwrap();
    view.effective_role = lead.then(|| "lead".to_string());
    view.save(&sd).unwrap();
    assert_eq!((view.lead_edit_lines, view.lead_edit_files), (40, 5));
    // L§6.12: the limit applies during an execute run only.
    zygo_work::lead_edit::start_run(&sd.root, "act101:execute-work", None).unwrap();
    // PH-24: the verb `lead-edit` and the hook `role-guard` are of the plugin `zygo-work` of the session's set.
    common::default_set_in_session(home, &sd, &["work_units"]);
    sd
}

/// The `zygo` binary with a scratch home and no inherited `GIT_*` or `ZYGO_*` variable; `ZYGO_SESSION_DIR` is `sd`
/// or absent. The current directory is `home`, which is in no repository.
fn zygo(home: &Path, sd: Option<&SessionDir>) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    for (k, _) in std::env::vars_os() {
        if k.to_str().is_some_and(|k| k.starts_with("GIT_") || k.starts_with("ZYGO_")) {
            cmd.env_remove(k);
        }
    }
    cmd.env("HOME", home).env("LOCALAPPDATA", home).env("APPDATA", home).env("ZYGO_CONFIG", home.join("config.toml")).current_dir(home);
    if let Some(sd) = sd {
        cmd.env("ZYGO_SESSION_DIR", &sd.root);
    }
    cmd
}

fn output(mut cmd: Command, stdin: &[u8]) -> (Option<i32>, String, String) {
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    common::write_stdin(child.stdin.take().unwrap(), stdin);
    let out = child.wait_with_output().unwrap();
    (out.status.code(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

/// The input of the prompt hook: the claude-code fixture with `line` as the prompt and `cwd` as the `cwd` (removed
/// for `None`).
fn prompt_input(cwd: Option<&str>, line: &str) -> Value {
    let mut v = fixture("UserPromptSubmit-main.json");
    v["prompt"] = json!(line);
    match cwd {
        Some(c) => v["cwd"] = json!(c),
        None => {
            v.as_object_mut().unwrap().remove("cwd");
        }
    }
    v
}

/// `zygo hook prompt --agent claude-code` with `cmd`; returns the block JSON that it printed.
fn prompt_with(mut cmd: Command, cwd: Option<&str>, line: &str) -> Value {
    cmd.args(["hook", "prompt", "--agent", "claude-code"]);
    let (code, out, err) = output(cmd, prompt_input(cwd, line).to_string().as_bytes());
    assert_eq!((code, err.as_str()), (Some(0), ""), "{line}");
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("{line}: {e}: {out:?}"))
}

fn prompt(home: &Path, sd: Option<&SessionDir>, cwd: &Path, line: &str) -> Value {
    prompt_with(zygo(home, sd), Some(cwd.to_str().unwrap()), line)
}

/// L§6.11 item 7: the hook blocks the typed line with the reply, so the line does not reach the model.
fn block(reply: &str) -> Value {
    json!({
        "decision": "block",
        "reason": format!("zygo: {reply}"),
        "hookSpecificOutput": { "hookEventName": "UserPromptSubmit", "suppressOriginalPrompt": true }
    })
}

/// `zygo hook role-guard --agent claude-code` with the real 5 s bound.
fn role_guard(home: &Path, sd: &SessionDir, input: &Value) -> (Option<i32>, String, String) {
    let mut cmd = zygo(home, Some(sd));
    cmd.args(["hook", "role-guard", "--agent", "claude-code"]);
    output(cmd, input.to_string().as_bytes())
}

/// A lead `Write` of `content` to `target`, with the `cwd` `cwd`.
fn write(cwd: &Path, target: &Path, content: &str) -> Value {
    let mut w = fixture("PreToolUse-Write-main.json");
    w["cwd"] = json!(cwd.to_str().unwrap());
    w["tool_input"] = json!({"file_path": target.to_str().unwrap(), "content": content});
    w
}

fn permit() -> (Option<i32>, String, String) {
    (Some(0), String::new(), String::new())
}

fn deny(reason: &str) -> (Option<i32>, String, String) {
    let out = json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": reason}});
    (Some(0), out.to_string(), String::new())
}

fn git(dir: &Path, args: &[&str]) -> String {
    let mut cmd = Command::new("git");
    for (k, _) in std::env::vars_os() {
        if k.to_str().is_some_and(|k| k.starts_with("GIT_")) {
            cmd.env_remove(k);
        }
    }
    let out = cmd
        .arg("-C")
        .arg(dir)
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false", "-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", NULL)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn lines(n: usize) -> String {
    (0..n).map(|i| format!("line {i}\n")).collect()
}

/// A repository `home/<name>` with one commit and a change of 60 lines in 6 files that are not tracked.
fn repo(home: &Path, name: &str) -> PathBuf {
    git(home, &["init", "-q", "-b", "main", name]);
    let w = home.join(name);
    // No background maintenance after a commit: it writes `.git/objects/maintenance.lock` while a test compares the
    // files of the home.
    git(&w, &["config", "maintenance.auto", "false"]);
    git(&w, &["config", "gc.auto", "0"]);
    std::fs::write(w.join("a"), "one\ntwo\nthree\n").unwrap();
    git(&w, &["add", "-A"]);
    git(&w, &["commit", "-q", "-m", "a"]);
    dirty(&w);
    w
}

/// Six files of 10 lines each that git does not track: a count of 60 lines in 6 files.
fn dirty(w: &Path) {
    for i in 0..6 {
        std::fs::write(w.join(format!("f{i}.txt")), lines(10)).unwrap();
    }
}

/// Each file below `dir` with its bytes, sorted.
/// Each file with the size and a hash of its bytes: a failure message names the changed paths, not the bytes of
/// every file (the home holds megabytes of plugin files).
fn tree(dir: &Path) -> Vec<(PathBuf, usize, u64)> {
    let mut v: Vec<_> = walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| {
            let bytes = std::fs::read(e.path()).unwrap();
            let mut h = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash(&bytes, &mut h);
            (e.path().strip_prefix(dir).unwrap().to_path_buf(), bytes.len(), std::hash::Hasher::finish(&h))
        })
        .collect();
    v.sort();
    v
}

fn canonical(p: &Path) -> String {
    zygo_core::paths::canonical(p).unwrap().to_str().unwrap().to_string()
}

/// L§6.11 acceptance item 1, and item 7 (the hook blocks the typed line).
#[test]
fn lead_edit_reset_lets_the_lead_continue() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    let sd = session(home, true);
    let w = repo(home, "w");
    let new = w.join("new.txt");
    assert_eq!(role_guard(home, &sd, &write(&w, &new, &lines(1))), deny(T2_SEVEN));
    let out = prompt(home, Some(&sd), &w, "/zygo:lead-edit reset");
    assert_eq!(out, block("lead edit count reset: 60 changed lines in 6 files are not counted until the next commit"));
    let base: Value = serde_json::from_slice(&std::fs::read(sd.root.join("lead-edit-base.json")).unwrap()).unwrap();
    assert_eq!(base, json!({ canonical(&w): { "head": git(&w, &["rev-parse", "HEAD"]), "lines": 60, "files": 6 } }));
    assert_eq!(role_guard(home, &sd, &write(&w, &new, &lines(1))), permit());
    assert_eq!(role_guard(home, &sd, &write(&w, &new, &lines(40))), permit());
    assert_eq!(role_guard(home, &sd, &write(&w, &new, &lines(41))), deny(T1_41));
    assert!(!new.exists(), "the hook applied a call");
}

/// L§6.11 acceptance item 3: a reset in one worktree keeps the count of a second worktree of the same session.
#[test]
fn lead_edit_reset_in_one_worktree_keeps_the_other() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    let sd = session(home, true);
    let a = repo(home, "a");
    git(&a, &["worktree", "add", "-q", "-b", "b", home.join("b").to_str().unwrap()]);
    let b = home.join("b");
    dirty(&b);
    // The hook process runs in worktree B; the `cwd` of the hook input is worktree A, and A is the one reset.
    let mut cmd = zygo(home, Some(&sd));
    cmd.current_dir(&b);
    let out = prompt_with(cmd, a.to_str(), "/zygo:lead-edit reset");
    assert_eq!(out, block("lead edit count reset: 60 changed lines in 6 files are not counted until the next commit"));
    assert_eq!(role_guard(home, &sd, &write(&a, &a.join("new.txt"), &lines(1))), permit());
    assert_eq!(role_guard(home, &sd, &write(&b, &b.join("new.txt"), &lines(1))), deny(T2_SEVEN));
    let base: Value = serde_json::from_slice(&std::fs::read(sd.root.join("lead-edit-base.json")).unwrap()).unwrap();
    let keys: Vec<&String> = base.as_object().unwrap().keys().collect();
    assert_eq!(keys, [&canonical(&a)]);
}

/// L§6.11 acceptance item 5: the shell form exits 2 with the line, with and without `ZYGO_SESSION_DIR`, and writes
/// no file.
#[test]
fn lead_edit_shell_form_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    let sd = session(home, true);
    let w = repo(home, "w");
    let before = tree(home);
    for with_dir in [true, false] {
        for args in [&["lead-edit", "reset"][..], &["lead-edit"], &["lead-edit", "frob"], &["lead-edit", "reset", "--save"]] {
            let mut cmd = zygo(home, with_dir.then_some(&sd));
            cmd.args(args).current_dir(&w);
            let (code, out, err) = output(cmd, b"");
            assert_eq!((code, out.as_str(), err.as_str()), (Some(2), "", SHELL_REFUSED), "{args:?} {with_dir}");
            assert_eq!(tree(home), before, "{args:?} {with_dir}: a file changed");
        }
    }
    assert!(!sd.root.join("lead-edit-base.json").exists());
}

/// L§6.11, FM-13: the refused shell form runs no results sweep. A session folder that ended 25 hours ago, which the
/// sweep of any other `zygo` command deletes (`results_sweep.rs`), is still there after the refusal.
#[test]
fn lead_edit_shell_form_runs_no_sweep() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    std::fs::write(home.join("config.toml"), "").unwrap();
    // Paths::from_env: unix `$HOME/.cache/zygo`; windows `$LOCALAPPDATA/zygo/cache` (crates/zygo-core/src/paths.rs).
    let sessions = if cfg!(windows) { home.join("zygo").join("cache").join("sessions") } else { home.join(".cache/zygo/sessions") };
    let old = sessions.join("old-s");
    std::fs::create_dir_all(old.join("results")).unwrap();
    for f in ["results/f0", "token", "pid"] {
        std::fs::write(old.join(f), "x").unwrap();
    }
    let t = std::time::SystemTime::now() - std::time::Duration::from_secs(25 * 3600);
    for p in [old.join("results/f0"), old.join("token"), old.join("pid"), old.join("results"), old.clone()] {
        let mut o = std::fs::OpenOptions::new();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            o.write(true).custom_flags(0x0200_0000); // FILE_FLAG_BACKUP_SEMANTICS: lets a directory be opened
        }
        #[cfg(not(windows))]
        o.read(true);
        o.open(&p).unwrap().set_modified(t).unwrap();
    }
    let mut cmd = zygo(home, None);
    cmd.args(["lead-edit", "reset"]);
    let (code, out, err) = output(cmd, b"");
    assert_eq!((code, out.as_str(), err.as_str()), (Some(2), "", SHELL_REFUSED));
    assert!(old.join("results/f0").exists(), "the refused shell form ran the results sweep");
}

/// L§6.11 acceptance item 6, rows 1 and 2: the usage reply and the off reply write no file.
#[test]
fn lead_edit_usage_and_off_replies_write_no_file() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    let sd = session(home, true);
    let w = repo(home, "w");
    let before = tree(&sd.root);
    for line in
        ["/zygo:lead-edit", "/zygo:lead-edit frob", "/zygo:lead-edit reset now", "/zygo:lead-edit reset --save", "/zygo:lead-edit --save reset"]
    {
        assert_eq!(prompt(home, Some(&sd), &w, line), block(USAGE), "{line}");
        assert_eq!(tree(&sd.root), before, "{line}");
    }
    // Off: no session directory; a view that is not the lead's; a limit of 0; no readable view.
    assert_eq!(prompt(home, None, &w, "/zygo:lead-edit reset"), block(OFF));
    let mut view = SessionView::load(&sd).unwrap();
    view.effective_role = None;
    view.save(&sd).unwrap();
    assert_eq!(prompt(home, Some(&sd), &w, "/zygo:lead-edit reset"), block(OFF));
    view.effective_role = Some("lead".into());
    view.lead_edit_lines = 0;
    view.save(&sd).unwrap();
    assert_eq!(prompt(home, Some(&sd), &w, "/zygo:lead-edit reset"), block(OFF));
    std::fs::remove_file(sd.view_json()).unwrap();
    let off = tree(&sd.root);
    assert_eq!(prompt(home, Some(&sd), &w, "/zygo:lead-edit reset"), block(OFF));
    assert_eq!(tree(&sd.root), off);
    assert!(!sd.root.join("lead-edit-base.json").exists());
}

/// L§6.11 acceptance item 6, row 3: a `cwd` in no git work tree.
#[test]
fn lead_edit_outside_a_repository_writes_no_file() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    let sd = session(home, true);
    let notes = home.join("notes");
    std::fs::create_dir(&notes).unwrap();
    let before = tree(&sd.root);
    assert_eq!(prompt(home, Some(&sd), &notes, "/zygo:lead-edit reset"), block("the directory is not in a git repository; nothing to reset"));
    assert_eq!(tree(&sd.root), before);
}

/// L§6.11 "What a reset does" item 1 (plan D-b): the reset needs the `cwd` of the hook input; with none, or with a
/// relative one, it writes no file, also when the hook runs in a repository.
#[test]
fn lead_edit_without_an_absolute_cwd_writes_no_file() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    let sd = session(home, true);
    let w = repo(home, "w");
    let before = tree(&sd.root);
    let want = block("lead edit count not reset: the hook input has no cwd");
    for cwd in [None, Some("."), Some("w")] {
        let mut cmd = zygo(home, Some(&sd));
        cmd.current_dir(&w);
        assert_eq!(prompt_with(cmd, cwd, "/zygo:lead-edit reset"), want, "{cwd:?}");
        assert_eq!(tree(&sd.root), before, "{cwd:?}");
    }
}

/// L§6.11 acceptance item 6, row 4: a git call that fails gives its reason and writes no file. The one `git` of the
/// `PATH` fails `rev-parse HEAD` and passes each other call to the real git.
#[cfg(unix)]
#[test]
fn lead_edit_git_failure_writes_no_file() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    let sd = session(home, true);
    let w = repo(home, "w");
    let bin = home.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let script = "#!/bin/sh\ncase \"$*\" in *\"rev-parse HEAD\") exit 1 ;; esac\nPATH=\"$ZYGO_TEST_REAL_PATH\" exec git \"$@\"\n";
    std::fs::write(bin.join("git"), script).unwrap();
    std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let before = tree(&sd.root);
    let mut cmd = zygo(home, Some(&sd));
    cmd.env("PATH", &bin).env("ZYGO_TEST_REAL_PATH", std::env::var_os("PATH").unwrap_or_else(OsString::new));
    assert_eq!(prompt_with(cmd, w.to_str(), "/zygo:lead-edit reset"), block("lead edit count not reset: git rev-parse: failed"));
    assert_eq!(tree(&sd.root), before);
}

/// L§6.11 acceptance item 7: the command file of the verb has `disable-model-invocation: true` and the hint `reset`.
#[test]
fn lead_edit_command_file_disables_model_invocation() {
    let files = zygo_plugins::embedded::files();
    let (_, body) = files.iter().find(|(n, _)| n == "commands/lead-edit.md").expect("commands/lead-edit.md");
    let text = String::from_utf8(body.clone()).unwrap();
    assert!(text.contains("\ndisable-model-invocation: true\n"), "{text}");
    assert!(text.contains("\nargument-hint: \"reset\"\n"), "{text}");
}

// ---- L§6.12: the execute run and the reset at compact and clear, through the binary ----

/// `zygo hook <args>` with `input` on stdin; the exit code, stdout and stderr.
fn hook(home: &Path, sd: &SessionDir, args: &[&str], input: &Value) -> (Option<i32>, String, String) {
    let mut cmd = zygo(home, Some(sd));
    cmd.arg("hook").args(args);
    output(cmd, input.to_string().as_bytes())
}

#[test]
fn typed_execute_work_starts_the_run_and_clear_ends_it() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    let sd = session(home, true);
    std::fs::remove_file(sd.root.join("execute-run.json")).unwrap();
    let w = repo(home, "w");
    let new = w.join("new.txt");
    // No run: the edit above the limit passes.
    assert_eq!(role_guard(home, &sd, &write(&w, &new, &lines(41))), permit());
    // The typed skill passes to the model and starts the run.
    assert_eq!(hook(home, &sd, &["prompt", "--agent", "claude-code"], &prompt_input(Some(w.to_str().unwrap()), "/act101:execute-work")), permit());
    assert!(sd.root.join("execute-run.json").is_file());
    assert_eq!(role_guard(home, &sd, &write(&w, &new, &lines(1))), deny(T2_SEVEN));
    // `/clear` ends the run, and resets the count.
    let mut clear = fixture("SessionStart-main.json");
    clear["source"] = json!("clear");
    clear["cwd"] = json!(w.to_str().unwrap());
    let (code, _, err) = hook(home, &sd, &["session-start", "--agent", "claude-code"], &clear);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert!(!sd.root.join("execute-run.json").exists());
    assert_eq!(role_guard(home, &sd, &write(&w, &new, &lines(41))), permit());
    assert!(!new.exists(), "the hook applied a call");
}

#[test]
fn compact_resets_the_count_through_the_binary() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    let sd = session(home, true);
    let w = repo(home, "w");
    let new = w.join("new.txt");
    assert_eq!(role_guard(home, &sd, &write(&w, &new, &lines(1))), deny(T2_SEVEN));
    let mut compact = fixture("SessionStart-main.json");
    compact["source"] = json!("compact");
    compact["cwd"] = json!(w.to_str().unwrap());
    let (code, out, err) = hook(home, &sd, &["session-start", "--agent", "claude-code"], &compact);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert!(out.contains("Your file edits"), "{out}");
    let base: Value = serde_json::from_slice(&std::fs::read(sd.root.join("lead-edit-base.json")).unwrap()).unwrap();
    assert_eq!(base, json!({ canonical(&w): { "head": git(&w, &["rev-parse", "HEAD"]), "lines": 60, "files": 6 } }));
    // The run goes on after a compaction, with the reset count.
    assert!(sd.root.join("execute-run.json").is_file());
    assert_eq!(role_guard(home, &sd, &write(&w, &new, &lines(40))), permit());
    assert_eq!(role_guard(home, &sd, &write(&w, &new, &lines(41))), deny(T1_41));
}
