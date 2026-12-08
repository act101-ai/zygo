//! Lead quick edit (L§10.1): the line measure and the count of a checkout. No test waits on wall-clock time.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use zygo_work::lead_edit::{self, changed_lines, count, lines, Base, Count, Decision, Limit, Measured};

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// A deadline one hour away: a test not about time never times out under machine load.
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

/// `<tmp>/w` on `main` with one commit: `a` (10 lines), `six` (6 lines), `four` (4 lines), `bin` (binary) and a
/// `.gitignore` that holds `ignored.txt`.
fn repo() -> (TempDir, PathBuf) {
    let t = TempDir::new().unwrap();
    git(t.path(), &["init", "-q", "-b", "main", "w"]);
    let w = t.path().join("w");
    fs::write(w.join("a"), body(10)).unwrap();
    fs::write(w.join("six"), body(6)).unwrap();
    fs::write(w.join("four"), body(4)).unwrap();
    fs::write(w.join("bin"), [0u8, 1, 2, 3, b'\n']).unwrap();
    fs::write(w.join(".gitignore"), "ignored.txt\n").unwrap();
    git(&w, &["add", "-A"]);
    git(&w, &["commit", "-q", "-m", "a"]);
    (t, w)
}

fn inside(target: &Path) -> Count {
    match count(target, far()) {
        Ok(Measured::Inside(c)) => c,
        other => panic!("{}: {other:?}", target.display()),
    }
}

fn c(lines: u64, files: u64) -> Count {
    Count { lines, files }
}

#[test]
fn lines_counts_the_last_line_without_newline() {
    assert_eq!(lines(b""), 0);
    assert_eq!(lines(b"a"), 1);
    assert_eq!(lines(b"a\n"), 1);
    assert_eq!(lines(b"a\nb"), 2);
}

#[test]
fn changed_lines_of_one_changed_line_is_two() {
    let before = body(10);
    let after = before.replace("line 4\n", "LINE 4\n");
    assert_eq!(changed_lines(before.as_bytes(), after.as_bytes()), 2);
    assert_eq!(changed_lines(before.as_bytes(), before.as_bytes()), 0);
}

#[test]
fn changed_lines_added_and_removed() {
    let ten = body(10);
    let thirteen = body(13);
    assert_eq!(changed_lines(ten.as_bytes(), thirteen.as_bytes()), 3);
    assert_eq!(changed_lines(thirteen.as_bytes(), ten.as_bytes()), 3);
    assert_eq!(changed_lines(b"a\nb", b"a\nb\n"), 2);
}

#[test]
fn changed_lines_crlf_file_one_line_edit_is_two() {
    let before: String = (0..10).map(|i| format!("line {i}\r\n")).collect();
    let after = before.replace("line 4\r\n", "LINE 4\r\n");
    assert_eq!(changed_lines(before.as_bytes(), after.as_bytes()), 2);
}

#[test]
fn changed_lines_binary_is_zero() {
    let text = body(10);
    let binary = b"a\n\0b\nc\n";
    assert_eq!(changed_lines(binary, text.as_bytes()), 0);
    assert_eq!(changed_lines(text.as_bytes(), binary), 0);
    // A NUL byte after the first 8000 bytes does not make the content binary.
    let mut late = vec![b'x'; 8000];
    late.extend_from_slice(b"\n\0\n");
    assert_eq!(changed_lines(b"", &late), 2);
}

#[test]
fn changed_lines_large_inputs_use_the_sum() {
    // 4001 × 4001 lines is above the 16,000,000 product. The first and the last lines differ, and the two contents
    // share each second line, so a longest common subsequence would give less than the sum.
    let left: String = (0..4001).map(|i| if i % 2 == 1 { format!("same {i}\n") } else { format!("left {i}\n") }).collect();
    let right: String = (0..4001).map(|i| if i % 2 == 1 { format!("same {i}\n") } else { format!("right {i}\n") }).collect();
    assert_eq!(changed_lines(left.as_bytes(), right.as_bytes()), 8002);
    // The common lines at the start and at the end are removed first: below the product, the result is exact.
    let small_left: String = (0..4000).map(|i| if i == 2000 { "left\n".to_string() } else { format!("same {i}\n") }).collect();
    let small_right: String = (0..4000).map(|i| if i == 2000 { "right\n".to_string() } else { format!("same {i}\n") }).collect();
    assert_eq!(changed_lines(small_left.as_bytes(), small_right.as_bytes()), 2);
}

#[test]
fn count_clean_tree_is_zero() {
    let (_t, w) = repo();
    assert_eq!(inside(&w.join("a")), c(0, 0));
    assert_eq!(inside(&w.join("new.txt")), c(0, 0));
}

#[test]
fn count_staged_and_unstaged_are_one_count() {
    let (_t, w) = repo();
    fs::write(w.join("a"), body(10).replace("line 1\n", "one\n")).unwrap();
    git(&w, &["add", "a"]);
    fs::write(w.join("a"), body(10).replace("line 1\n", "one\n").replace("line 8\n", "eight\n")).unwrap();
    assert_eq!(inside(&w.join("a")), c(4, 1));
}

#[test]
fn count_untracked_file_counts_each_line() {
    let (_t, w) = repo();
    fs::write(w.join("new.txt"), body(7)).unwrap();
    fs::write(w.join("ignored.txt"), body(30)).unwrap();
    assert_eq!(inside(&w.join("a")), c(7, 1));
}

#[test]
fn count_deleted_file_counts_removed_lines() {
    let (_t, w) = repo();
    fs::remove_file(w.join("six")).unwrap();
    assert_eq!(inside(&w.join("a")), c(6, 1));
}

#[test]
fn count_rename_is_delete_plus_add() {
    let (_t, w) = repo();
    git(&w, &["mv", "four", "vier"]);
    assert_eq!(inside(&w.join("a")), c(8, 2));
    let (_t, w) = repo();
    fs::rename(w.join("four"), w.join("vier")).unwrap();
    assert_eq!(inside(&w.join("a")), c(8, 2));
}

#[test]
fn count_binary_file_is_one_file_no_lines() {
    let (_t, w) = repo();
    fs::write(w.join("bin"), [0u8, 9, 9, 9, b'\n', 7, b'\n']).unwrap();
    assert_eq!(inside(&w.join("a")), c(0, 1));
    // A new binary file is one file and no lines also.
    fs::write(w.join("new.bin"), [1u8, 0, b'\n', 2, b'\n']).unwrap();
    assert_eq!(inside(&w.join("a")), c(0, 2));
}

#[test]
fn count_nested_repository_is_not_counted() {
    let (_t, w) = repo();
    git(&w, &["init", "-q", "-b", "main", "nested"]);
    fs::write(w.join("nested").join("n.txt"), body(9)).unwrap();
    git(&w.join("nested"), &["add", "-A"]);
    git(&w.join("nested"), &["commit", "-q", "-m", "n"]);
    fs::write(w.join("nested").join("more.txt"), body(3)).unwrap();
    assert_eq!(inside(&w.join("a")), c(0, 0));
    // A target in the nested repository is measured there.
    assert_eq!(inside(&w.join("nested").join("n.txt")), c(3, 1));
}

#[test]
fn count_commit_resets() {
    let (_t, w) = repo();
    fs::write(w.join("a"), body(12)).unwrap();
    assert_eq!(inside(&w.join("a")), c(2, 1));
    git(&w, &["commit", "-q", "-a", "-m", "b"]);
    assert_eq!(inside(&w.join("a")), c(0, 0));
}

#[test]
fn count_worktree_has_its_own_head() {
    let (t, w) = repo();
    let second = t.path().join("second");
    git(&w, &["worktree", "add", "-q", "-b", "other", second.to_str().unwrap()]);
    fs::write(second.join("a"), body(15)).unwrap();
    assert_eq!(inside(&w.join("a")), c(0, 0));
    assert_eq!(inside(&second.join("a")), c(5, 1));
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
fn outside_a_repository_is_its_own_result() {
    let t = TempDir::new().unwrap();
    no_git_above(t.path());
    assert_eq!(count(&t.path().join("note.md"), far()), Ok(Measured::Outside));
    assert_eq!(count(&t.path().join("missing").join("deeper").join("note.md"), far()), Ok(Measured::Outside));
}

#[test]
fn git_directory_and_bare_repository_are_failures() {
    let (t, w) = repo();
    assert_eq!(count(&w.join(".git").join("x"), far()), Err("git rev-parse: failed".to_string()));
    git(t.path(), &["init", "-q", "--bare", "bare.git"]);
    assert_eq!(count(&t.path().join("bare.git").join("x"), far()), Err("git rev-parse: failed".to_string()));
}

#[test]
fn count_passed_deadline_is_timed_out() {
    let (_t, w) = repo();
    assert_eq!(count(&w.join("a"), Instant::now()), Err("git rev-parse: timed out".to_string()));
}

#[test]
fn count_no_commit_is_diff_failed() {
    let t = TempDir::new().unwrap();
    git(t.path(), &["init", "-q", "-b", "main", "w"]);
    let w = t.path().join("w");
    fs::write(w.join("a"), body(3)).unwrap();
    assert_eq!(count(&w.join("a"), far()), Err("git diff: failed".to_string()));
}

// ---- review of pull request #318 ----

#[test]
fn target_with_a_parent_component_is_a_failure() {
    let (t, w) = repo();
    let out = t.path().join("out");
    fs::create_dir(&out).unwrap();
    no_git_above(&out);
    let failed = Err("git rev-parse: failed".to_string());
    // The nearest ancestor that exists is `out`, in no work tree; the path names a file in `w`.
    assert_eq!(count(&out.join("missing").join("..").join("..").join("w").join("a"), far()), failed);
    assert_eq!(count(&out.join("..").join("w").join("a"), far()), failed);
    assert_eq!(count(&out.join("sub").join("..").join("note.md"), far()), failed);
    assert_eq!(count(&w.join("sub").join("..").join("a"), far()), failed);
    // Control: the same directories without `..`.
    assert_eq!(count(&out.join("note.md"), far()), Ok(Measured::Outside));
    assert_eq!(inside(&w.join("a")), c(0, 0));
}

#[cfg(unix)]
#[test]
fn count_new_file_that_cannot_be_read_is_a_failure() {
    use std::os::unix::fs::PermissionsExt;
    let (_t, w) = repo();
    fs::write(w.join("closed.txt"), body(7)).unwrap();
    fs::set_permissions(w.join("closed.txt"), fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(w.join("closed.txt")).is_ok() {
        return; // root reads each file: the case cannot be made
    }
    assert_eq!(count(&w.join("a"), far()), Err("the file cannot be read".to_string()));
    fs::set_permissions(w.join("closed.txt"), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(inside(&w.join("a")), c(7, 1));
}

#[cfg(unix)]
#[test]
fn count_new_symbolic_link_is_one_line_and_is_not_followed() {
    let (_t, w) = repo();
    std::os::unix::fs::symlink(w.join("a"), w.join("link")).unwrap();
    std::os::unix::fs::symlink(w.join("nowhere"), w.join("dangling")).unwrap();
    assert_eq!(inside(&w.join("a")), c(2, 2));
}

// ---- rows with no line count (decision of the lead on pull request #318) ----

/// [`repo`] with `.gitattributes` = `*.txt -diff` and `*.dat binary`, `notes.txt` (10 lines) and `text.dat` (3 lines).
fn repo_with_attributes() -> (TempDir, PathBuf) {
    let (t, w) = repo();
    fs::write(w.join(".gitattributes"), "*.txt -diff\n*.dat binary\n").unwrap();
    fs::write(w.join("notes.txt"), body(10)).unwrap();
    fs::write(w.join("text.dat"), body(3)).unwrap();
    git(&w, &["add", "-A"]);
    git(&w, &["commit", "-q", "-m", "attributes"]);
    (t, w)
}

#[test]
fn count_text_file_with_no_line_count_is_a_failure() {
    let no_count = Err("git gives no line count for a text file".to_string());
    let (_t, w) = repo_with_attributes();
    assert_eq!(inside(&w.join("a")), c(0, 0));
    // `-diff`: git gives `-\t-` for a text file, so its changed lines are not known.
    fs::write(w.join("notes.txt"), body(500)).unwrap();
    assert_eq!(count(&w.join("a"), far()), no_count);
    // `binary` on a text file: the same.
    let (_t, w) = repo_with_attributes();
    fs::write(w.join("text.dat"), body(40)).unwrap();
    assert_eq!(count(&w.join("a"), far()), no_count);
    // A deleted file with a `-` row: its content is not there for the test.
    let (_t, w) = repo_with_attributes();
    fs::remove_file(w.join("notes.txt")).unwrap();
    assert_eq!(count(&w.join("a"), far()), no_count);
    let (_t, w) = repo_with_attributes();
    fs::remove_file(w.join("bin")).unwrap();
    assert_eq!(count(&w.join("a"), far()), no_count);
}

#[test]
fn count_binary_file_with_an_attribute_is_one_file_no_lines() {
    // A file that is binary by zygo's own test (a NUL byte in its first 8000 bytes) stays 1 file and 0 lines, with
    // and without an attribute.
    let (_t, w) = repo_with_attributes();
    fs::write(w.join("text.dat"), [b'a', 0, b'\n', b'b', b'\n']).unwrap();
    fs::write(w.join("bin"), [0u8, 9, 9, 9, b'\n', 7, b'\n']).unwrap();
    assert_eq!(inside(&w.join("a")), c(0, 2));
}

// ---- the lead edit base (L§6.11) ----

fn base(head: &str, lines: u64, files: u64) -> Base {
    Base { head: head.into(), lines, files }
}

#[test]
fn lead_base_read_gives_none_without_the_object() {
    let t = TempDir::new().unwrap();
    let (top, file) = (Path::new("/co/a"), t.path().join("lead-edit-base.json"));
    assert_eq!(lead_edit::BASE_FILE, "lead-edit-base.json");
    assert_eq!(lead_edit::read_base(t.path(), top), None, "no file");
    for text in [
        "not json",
        "[]",
        r#"{"/co/a":{"head":"h","lines":-1,"files":0}}"#,
        r#"{"/co/a":{"head":"h","lines":1}}"#,
        r#"{"/co/b":{"head":"h","lines":1,"files":1}}"#,
    ] {
        fs::write(&file, text).unwrap();
        assert_eq!(lead_edit::read_base(t.path(), top), None, "{text}");
    }
    fs::write(&file, r#"{"/co/a":{"head":"h","lines":60,"files":6}}"#).unwrap();
    assert_eq!(lead_edit::read_base(t.path(), top), Some(base("h", 60, 6)));
}

#[test]
fn lead_base_write_keeps_the_entry_of_a_second_checkout() {
    let t = TempDir::new().unwrap();
    let (a, b) = (Path::new("/co/a"), Path::new("/co/b"));
    lead_edit::write_base(t.path(), a, &base("h1", 60, 6)).unwrap();
    lead_edit::write_base(t.path(), b, &base("h2", 3, 1)).unwrap();
    lead_edit::write_base(t.path(), a, &base("h3", 7, 2)).unwrap();
    assert_eq!(lead_edit::read_base(t.path(), a), Some(base("h3", 7, 2)));
    assert_eq!(lead_edit::read_base(t.path(), b), Some(base("h2", 3, 1)));
    // The form of L§6.11, and no temporary file stays (a new file and a rename).
    let v: serde_json::Value = serde_json::from_slice(&fs::read(t.path().join("lead-edit-base.json")).unwrap()).unwrap();
    assert_eq!(v, serde_json::json!({"/co/a": {"head": "h3", "lines": 7, "files": 2}, "/co/b": {"head": "h2", "lines": 3, "files": 1}}));
    assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1);
}

#[test]
fn lead_base_write_replaces_text_that_is_not_the_object() {
    let t = TempDir::new().unwrap();
    fs::write(t.path().join("lead-edit-base.json"), "not json").unwrap();
    lead_edit::write_base(t.path(), Path::new("/co/a"), &base("h", 1, 1)).unwrap();
    assert_eq!(lead_edit::read_base(t.path(), Path::new("/co/a")), Some(base("h", 1, 1)));
}

/// The commit id of `HEAD` in `dir`.
fn head(dir: &Path) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(["rev-parse", "HEAD"]).output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

#[test]
fn lead_base_checkout_count_gives_top_head_and_count() {
    let (_t, w) = repo();
    fs::write(w.join("a"), body(12)).unwrap(); // 2 lines, 1 file
    fs::write(w.join("new"), body(3)).unwrap(); // 3 lines, 1 file
    fs::create_dir(w.join("sub")).unwrap();
    let want = Some((zygo_core::paths::canonical(&w).unwrap(), base(&head(&w), 5, 2)));
    assert_eq!(lead_edit::checkout_count(&w, far()), Ok(want.clone()));
    assert_eq!(lead_edit::checkout_count(&w.join("sub"), far()), Ok(want), "the top, not the cwd");
    // The same count as the guard measures (L§6.2).
    assert_eq!(inside(&w.join("a")), c(5, 2));
}

#[test]
fn lead_base_checkout_count_outside_and_failures() {
    let t = TempDir::new().unwrap();
    no_git_above(t.path());
    assert_eq!(lead_edit::checkout_count(t.path(), far()), Ok(None), "in no git work tree");
    assert_eq!(lead_edit::checkout_count(&t.path().join("missing"), far()), Err("git rev-parse: failed".to_string()));
    git(t.path(), &["init", "-q", "-b", "main", "w"]);
    assert_eq!(lead_edit::checkout_count(&t.path().join("w"), far()), Err("git diff: failed".to_string()), "no commit");
    let (_t2, w) = repo();
    assert_eq!(lead_edit::checkout_count(&w, Instant::now()), Err("git rev-parse: timed out".to_string()));
}

/// The text of one entry for `top`, with spaces after it up to `len` bytes: JSON of each length.
fn padded(top: &str, len: usize) -> String {
    let entry = format!(r#"{{"{top}":{{"head":"h","lines":1,"files":1}}}}"#);
    format!("{entry}{}", " ".repeat(len - entry.len()))
}

#[test]
fn lead_base_file_above_the_bound_is_no_base() {
    // 64 KiB is the largest file that is read.
    let t = TempDir::new().unwrap();
    let (a, b, file) = (Path::new("/co/a"), Path::new("/co/b"), t.path().join("lead-edit-base.json"));
    fs::write(&file, padded("/co/b", 64 * 1024)).unwrap();
    assert_eq!(lead_edit::read_base(t.path(), b), Some(base("h", 1, 1)), "at the bound");
    fs::write(&file, padded("/co/b", 64 * 1024 + 1)).unwrap();
    assert_eq!(lead_edit::read_base(t.path(), b), None, "above the bound");
    // A write starts from no entries, as for text that is not the object.
    lead_edit::write_base(t.path(), a, &base("h2", 2, 2)).unwrap();
    assert_eq!(lead_edit::read_base(t.path(), a), Some(base("h2", 2, 2)));
    assert_eq!(lead_edit::read_base(t.path(), b), None);
}

#[test]
fn lead_base_path_that_is_not_a_regular_file_is_no_base() {
    let t = TempDir::new().unwrap();
    fs::create_dir(t.path().join("lead-edit-base.json")).unwrap();
    assert_eq!(lead_edit::read_base(t.path(), Path::new("/co/a")), None);
}

#[test]
fn lead_base_write_with_a_directory_at_the_path_is_an_error() {
    // The present result: the rename onto a directory fails, the error goes to the caller, nothing is deleted.
    let t = TempDir::new().unwrap();
    let dir = t.path().join("lead-edit-base.json");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("kept"), "x").unwrap();
    assert!(lead_edit::write_base(t.path(), Path::new("/co/a"), &base("h", 1, 1)).is_err());
    assert_eq!(fs::read_to_string(dir.join("kept")).unwrap(), "x");
    assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1, "no temporary file stays");
}

/// A FIFO at the path is not a base. The open does not wait for a writer, so the read cannot block.
#[cfg(unix)]
#[test]
fn lead_base_fifo_at_the_path_is_no_base() {
    use std::os::unix::ffi::OsStrExt;
    let t = TempDir::new().unwrap();
    let path = std::ffi::CString::new(t.path().join("lead-edit-base.json").as_os_str().as_bytes()).unwrap();
    // SAFETY: `path` is a NUL-terminated string that lives for the call.
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    assert_eq!(lead_edit::read_base(t.path(), Path::new("/co/a")), None);
}

#[cfg(unix)]
#[test]
fn lead_base_symbolic_link_to_a_base_file_is_no_base() {
    let t = TempDir::new().unwrap();
    let (real, session) = (t.path().join("real"), t.path().join("s"));
    fs::create_dir_all(&real).unwrap();
    fs::create_dir_all(&session).unwrap();
    lead_edit::write_base(&real, Path::new("/co/a"), &base("h", 1, 1)).unwrap();
    assert_eq!(lead_edit::read_base(&real, Path::new("/co/a")), Some(base("h", 1, 1)));
    std::os::unix::fs::symlink(real.join("lead-edit-base.json"), session.join("lead-edit-base.json")).unwrap();
    assert_eq!(lead_edit::read_base(&session, Path::new("/co/a")), None);
}

fn call(tool: &str, w: &Path, rel: &str, text: &str) -> Decision {
    let path = w.join(rel).to_string_lossy().into_owned();
    let input = if tool == "Write" {
        serde_json::json!({"file_path": path, "content": text})
    } else {
        serde_json::json!({"file_path": path, "old_string": "line 0\n", "new_string": text})
    };
    lead_edit::decide(tool, Some(&input), None, Limit { lines: 4, files: 1 }, &[], None, far())
}

/// A checkout at the limit: 4 changed lines in 1 file.
fn at_limit() -> (TempDir, PathBuf) {
    let (t, w) = repo();
    fs::write(w.join("a"), body(10).replace("line 1\n", "one\n").replace("line 2\n", "two\n")).unwrap();
    (t, w)
}

#[test]
fn planning_edit_of_a_planning_path_is_permitted_at_the_limit() {
    let (_t, w) = at_limit();
    fs::create_dir_all(w.join("docs/work/p")).unwrap();
    fs::create_dir_all(w.join("docs/specs")).unwrap();
    fs::write(w.join("docs/work/p/graph.md"), "line 0\n").unwrap();
    for tool in ["Edit", "Write"] {
        assert_eq!(call(tool, &w, "docs/work/p/graph.md", &body(30)), Decision::Permit, "{tool}");
        assert_eq!(call(tool, &w, "docs/specs/x.md", &body(30)), Decision::Permit, "{tool}");
    }
}

#[test]
fn planning_changed_lines_do_not_count_toward_a_later_code_edit() {
    let (_t, w) = repo();
    fs::create_dir_all(w.join("docs/work/p")).unwrap();
    fs::create_dir_all(w.join("docs/specs")).unwrap();
    fs::write(w.join("docs/work/p/graph.md"), body(50)).unwrap();
    fs::write(w.join("docs/specs/x.md"), body(50)).unwrap();
    fs::write(w.join("docs/specs/y.md"), body(50)).unwrap();
    assert_eq!(inside(&w.join("a")), c(0, 0));
    assert_eq!(call("Write", &w, "six", &body(2)), Decision::Permit);
    // A tracked planning file that changed does not count either.
    git(&w, &["add", "-A"]);
    git(&w, &["commit", "-q", "-m", "p"]);
    fs::write(w.join("docs/specs/x.md"), body(5)).unwrap();
    assert_eq!(inside(&w.join("a")), c(0, 0));
}

#[test]
fn planning_other_paths_are_still_counted() {
    let (_t, w) = at_limit();
    fs::create_dir_all(w.join("docs/workshop")).unwrap();
    fs::write(w.join("CLAUDE.md"), body(1)).unwrap();
    fs::write(w.join("docs/other.md"), body(1)).unwrap();
    fs::write(w.join("docs/workshop/x.md"), body(1)).unwrap();
    assert_eq!(inside(&w.join("a")), c(7, 4));
    assert!(matches!(call("Write", &w, "CLAUDE.md", &body(2)), Decision::OverFiles { .. }));
    assert!(matches!(call("Write", &w, "docs/other.md", &body(2)), Decision::OverFiles { .. }));
    assert!(matches!(call("Write", &w, "docs/workshop/x.md", &body(9)), Decision::OverFiles { .. }));
}

#[cfg(unix)]
#[test]
fn planning_a_link_or_parent_path_does_not_become_exempt() {
    let (t, w) = at_limit();
    fs::create_dir_all(w.join("docs")).unwrap();
    fs::create_dir_all(w.join("src")).unwrap();
    std::os::unix::fs::symlink(w.join("src"), w.join("docs/work")).unwrap();
    // The link target is `src`: the count sees `src/n.md`, which is not exempt.
    assert!(matches!(call("Write", &w, "docs/work/n.md", &body(9)), Decision::OverFiles { .. }));
    assert!(matches!(call("Write", &w, "docs/specs/../../src/n.md", &body(9)), Decision::NoCount(_)));
    let _ = t;
}

#[cfg(unix)]
#[test]
fn planning_a_hard_link_to_a_counted_file_is_not_exempt() {
    let (_t, w) = at_limit();
    fs::create_dir_all(w.join("docs/work")).unwrap();
    fs::hard_link(w.join("a"), w.join("docs/work/x.md")).unwrap();
    // The path is under `docs/work`, but the file is also `a`: counted, so it is over the file limit.
    assert!(matches!(call("Write", &w, "docs/work/x.md", &body(30)), Decision::OverFiles { .. }));
    // A file with one link is still exempt, and a path that is not there yet.
    fs::write(w.join("docs/work/y.md"), "line 0\n").unwrap();
    assert_eq!(call("Write", &w, "docs/work/y.md", &body(30)), Decision::Permit);
    assert_eq!(call("Write", &w, "docs/work/new.md", &body(30)), Decision::Permit);
}
