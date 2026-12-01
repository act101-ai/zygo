# LQ-1 — Lead edit base: the file `lead-edit-base.json`, and the guard takes the base from the count

**Spec:** docs/specs/2026-11-30-lead-quick-edit-design.md L§6.11 ("What a reset does" item 3: the file form and the write; "What the guard does with the base"; "Files": `lead_edit.rs`, `role_guard.rs`), L-D14, L-C2; L§6.11 acceptance items 2, 4, 8; roadmap row P5-41
**Files:** `crates/zygo-work/src/lead_edit.rs`, `crates/zygo-hooks/src/role_guard.rs`, `crates/zygo-work/tests/lead_edit.rs`, `crates/zygo-hooks/tests/lead_edit.rs`
**Consumes:** —
**Produces:** `zygo_work::lead_edit::BASE_FILE: &str` (= `lead-edit-base.json`), `zygo_work::lead_edit::Base` (struct with `head: String`, `lines: u64`, `files: u64`), `zygo_work::lead_edit::read_base(session_dir: &Path, top: &Path) -> Option<Base>` (no file, a file that cannot be read, text that is not the object of L§6.11, or no entry for `top`: `None`), `zygo_work::lead_edit::write_base(session_dir: &Path, top: &Path, base: &Base) -> std::io::Result<()>` (replaces the entry of `top`, keeps the other entries; a new file and a rename), `zygo_work::lead_edit::checkout_count(cwd: &Path, deadline: Instant) -> Result<Option<(PathBuf, Base)>, String>` (`None`: `cwd` is in no git work tree; else the top of the checkout, its `HEAD` and its count as the guard measures it; `Err`: the reason of L§6.6), `zygo_work::lead_edit::decide(tool: &str, input: Option<&Value>, cwd: Option<&str>, limit: Limit, own: &[PathBuf], session_dir: Option<&Path>, deadline: Instant) -> Decision` (the parameter `session_dir` is new)
**Acceptance:** `cargo test -p zygo-work -p zygo-hooks --locked --test lead_edit lead_base_` → the target `lead_edit` of each of the two crates runs one test or more named `lead_base_…` (0 tests in a crate is a fail) and all pass: with a base whose `head` is `HEAD`, the count is `max(0, count − base)` for lines and for files, and T1 and T2 keep their texts; after a commit the base is not used (item 2); a file that is not JSON, and an entry with a different `head`, decide as no file (item 4); a failed `rev-parse` with an entry gives T3 with `git rev-parse: <why>`; with no file the guard starts the same git processes as before this node, by a count of the calls (item 8); `write_base` keeps the entry of a second checkout; and the tests of the two targets that exist now pass
**Premises:** —

## Test logic edits

- literals crates/zygo-hooks/tests/lead_edit.rs: +"" x10, +"--exact" x1, +"--ignored" x1, +"--nocapture" x1, +"--test-threads=1" x1, +"-A" x1, +"-C" x1, +"-c core.fsmonitor=false -C {} {rest}" x1, +"-m" x1, +"-q" x1, +"/elsewhere" x1, +"1 passed" x1, +"HEAD" x1, +"PATH" x2, +"ZYGO_TEST_GIT_LOG" x2, +"ZYGO_TEST_LEAD_HEAD" x2, +"ZYGO_TEST_LEAD_REPO" x2, +"ZYGO_TEST_REAL_PATH" x1, +"[]" x1, +"a different head" x2, +"add" x1, +"b" x1, +"bin" x1, +"check-ignore -q -- new.txt" x1, +"commit" x1, +"diff HEAD --numstat -z --no-renames --no-ext-diff --no-textconv --ignore-submodules=all" x1, +"git rev-parse: failed" x1, +"git" x3, +"git.log" x1, +"lead-edit-base.json" x3, +"lead_base_git_calls_child" x1, +"ls-files --others --exclude-standard -z" x1, +"m" x1, +"n" x3, +"new.txt" x8, +"no entry for the checkout" x2, +"no file" x1, +"not json" x2, +"other" x2, +"p" x1, +"rev-parse --path-format=absolute --show-toplevel" x1, +"rev-parse HEAD" x1, +"rev-parse" x1, +"run by lead_base_git_calls_are_counted with a PATH that holds a recording git" x1, +"s" x1, +"stdout:\n{so}\nstderr:\n{se}" x1, +"text that is not JSON" x1, +"the head of the entry" x1, +"x\n" x4, +"{prefix}{i}" x1, +"{text}" x1, +"{}.fail" x1, +0 x3, +0o755 x1, +10 x1, +100 x1, +1000 x1, +40 x5, +41 x4, +5 x8, +6 x9, +60 x4, +7 x5, +r#"#!/bin/sh\nprintf '%s\n' "$*" >> "$ZYGO_TEST_GIT_LOG"\ncase "$*" in *"rev-parse HEAD") [ -e "$ZYGO_TEST_GIT_LOG.fail" ] && exit 1 ;; esac\nPATH="$ZYGO_TEST_REAL_PATH" exec git "$@"\n"# x1 — new tests `lead_base_…` and their helpers of the lead edit base (L§6.11); no test that existed is changed
- literals crates/zygo-work/tests/lead_edit.rs: +" " x1, +"-C" x1, +"-b" x1, +"-q" x1, +"/co/a" x12, +"/co/b" x5, +"HEAD" x1, +"[]" x1, +"a" x2, +"above the bound" x1, +"at the bound" x1, +"files" x2, +"git diff: failed" x1, +"git rev-parse: failed" x1, +"git rev-parse: timed out" x1, +"git" x1, +"h" x7, +"h1" x1, +"h2" x5, +"h3" x3, +"head" x2, +"in no git work tree" x1, +"init" x1, +"kept" x2, +"lead-edit-base.json" x10, +"lines" x2, +"main" x1, +"missing" x1, +"new" x1, +"no commit" x1, +"no file" x1, +"no temporary file stays" x1, +"not json" x2, +"real" x1, +"rev-parse" x1, +"s" x1, +"sub" x2, +"the top, not the cwd" x1, +"w" x2, +"x" x2, +"{entry}{}" x1, +"{text}" x1, +0 x1, +0o600 x1, +1 x18, +1024 x2, +12 x1, +2 x9, +3 x4, +5 x2, +6 x2, +60 x2, +64 x2, +7 x3, +r#"{"/co/a":{"head":"h","lines":-1,"files":0}}"# x1, +r#"{"/co/a":{"head":"h","lines":1}}"# x1, +r#"{"/co/a":{"head":"h","lines":60,"files":6}}"# x1, +r#"{"/co/b":{"head":"h","lines":1,"files":1}}"# x1, +r#"{{"{top}":{{"head":"h","lines":1,"files":1}}}}"# x1 — new tests `lead_base_…` and their helpers of the lead edit base (L§6.11); no test that existed is changed

## Plan

Spec in short (L§6.11). The session directory can hold `lead-edit-base.json`: one JSON object, one entry for each checkout, `"<top>": { "head": "<commit id>", "lines": <n>, "files": <n> }`. `<top>` is the canonical top directory of the checkout. The guard (`decide`) reads the entry of the checkout of the target. When `git -C <top> rev-parse HEAD` gives the `head` of the entry, the guard uses `max(0, count − base)` for lines and for files. In each other case the count does not change. The guard never writes or deletes the file (L-C2). This node builds no command; node LQ-2 calls `checkout_count` and `write_base`.

### Interfaces

Consumes (contract: —). The plan uses this live code:

- `crates/zygo-work/src/lead_edit.rs`: `fn locate(target: &Path, deadline: Instant) -> Result<Found, String>` (:201), `fn tree(top: &Path, deadline: Instant) -> Result<Tree, String>` (:279), `Tree::files(&self) -> u64` (:255), `Tree::lines(&self, top: &Path, deadline: Instant) -> Result<u64, String>` (:266), `fn run(top: &Path, call: &str, args: &[&str], deadline: Instant) -> Result<Ran, String>` (:233), `fn git_reason(call: &str, why: RunError) -> String` (:123), `fn g1(dir: &Path) -> Command` (:183), `fn outside(stderr: &[u8]) -> bool` (:191), `fn git_entry_above(dir: &Path) -> bool` (:174).
- `zygo_core::session_dir::write_atomic(target: &Path, bytes: &[u8]) -> anyhow::Result<()>` (`crates/zygo-core/src/session_dir.rs:155`): a temporary file next to `target`, then a rename.
- `zygo_core::paths::canonical(p: &std::path::Path) -> std::io::Result<PathBuf>` (`crates/zygo-core/src/paths.rs:115`).
- `zygo_core::session_dir::SessionDir { pub root: PathBuf }` (`session_dir.rs:36`).

Produces (all in `crates/zygo-work/src/lead_edit.rs`):

```rust
pub const BASE_FILE: &str = "lead-edit-base.json";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Base { pub head: String, pub lines: u64, pub files: u64 }

pub fn read_base(session_dir: &Path, top: &Path) -> Option<Base>;
pub fn write_base(session_dir: &Path, top: &Path, base: &Base) -> std::io::Result<()>;
pub fn checkout_count(cwd: &Path, deadline: Instant) -> Result<Option<(PathBuf, Base)>, String>;
// Now (:514): decide(tool, input, cwd, limit, own, deadline). New parameter `session_dir`, before `deadline`:
pub fn decide(tool: &str, input: Option<&Value>, cwd: Option<&str>, limit: Limit, own: &[PathBuf], session_dir: Option<&Path>, deadline: Instant) -> Decision;
```

The one caller of `decide` is `crates/zygo-hooks/src/role_guard.rs:62`.

### Task 1: the base file (`read_base`, `write_base`)

- [x] 1.1 In `crates/zygo-work/tests/lead_edit.rs`, change the import line 8 to `use zygo_work::lead_edit::{self, changed_lines, count, lines, Base, Count, Measured};` and add at the end of the file this helper and these tests:

```rust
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
```

- [x] 1.2 Run `cargo test -p zygo-work --locked --test lead_edit lead_base_`. Pass of this step: the build fails with `E0432` (no `Base` in `lead_edit`).
- [x] 1.3 In `crates/zygo-work/src/lead_edit.rs` add `BASE_FILE`, `Base`, `read_base` and `write_base` with the signatures of "Produces". Fixed points:
  - The file is `session_dir.join(BASE_FILE)`. Its text is a `std::collections::BTreeMap<String, Base>` of `serde_json`. The key is `top.to_str()`.
  - `read_base`: `None` when `std::fs::read` fails, when the bytes do not parse as that map, when `top` is not UTF-8, or when the map has no key for `top`. It writes nothing.
  - `write_base`: the start map is the map of the file, or an empty map when the file is absent or does not parse. Insert the entry. Write with `zygo_core::session_dir::write_atomic(&path, &bytes).map_err(std::io::Error::other)`. A `top` that is not UTF-8 gives `std::io::ErrorKind::InvalidInput` and writes nothing.
  - Add to the module comment (line 3) that `write_base` is the one function here that writes a file, and that the guard does not call it.
- [x] 1.4 Run the command of 1.2. Pass: `3 passed`.
- [x] 1.5 Commit: `feat(lead-edit): the file lead-edit-base.json (read, write)` with the trailers of your brief.

### Task 2: `checkout_count`

- [x] 2.1 In `crates/zygo-work/tests/lead_edit.rs` add:

```rust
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
    assert_eq!(lead_edit::checkout_count(t.path(), far()), Ok(None), "in no git work tree");
    assert_eq!(lead_edit::checkout_count(&t.path().join("missing"), far()), Err("git rev-parse: failed".to_string()));
    git(t.path(), &["init", "-q", "-b", "main", "w"]);
    assert_eq!(lead_edit::checkout_count(&t.path().join("w"), far()), Err("git diff: failed".to_string()), "no commit");
    let (_t2, w) = repo();
    assert_eq!(lead_edit::checkout_count(&w, Instant::now()), Err("git rev-parse: timed out".to_string()));
}
```

- [x] 2.2 Run `cargo test -p zygo-work --locked --test lead_edit lead_base_checkout`. Pass of this step: the build fails with `E0425` (no `checkout_count`).
- [x] 2.3 In `crates/zygo-work/src/lead_edit.rs`:
  - Move the G1 part of `locate` (lines 209 to 216: the run of `g1`, the test of "outside", the first line made canonical) into `fn top_of(dir: &Path, deadline: Instant) -> Result<Option<PathBuf>, String>`. `dir` is canonical. `Ok(None)` is "outside a repository". The errors and their texts do not change. `locate` calls it; the behaviour of `locate` does not change.
  - Add `fn head(top: &Path, deadline: Instant) -> Result<String, String>`: `run(top, "rev-parse", &["rev-parse", "HEAD"], deadline)?`; when `ok` is false, when stdout is not UTF-8, or when its first line is empty after `trim`: `Err(git_reason("rev-parse", RunError::Failed))`; else the first line after `trim`.
  - Add `pub fn checkout_count` (signature in "Produces"), in this order: `zygo_core::paths::canonical(cwd)`, on error `Err("git rev-parse: failed")`; `top_of`, `None` gives `Ok(None)`; `tree(&top, deadline)?` (G3, G4; no G2); `tree.lines(&top, deadline)?` and `tree.files()`; `head(&top, deadline)?`. Result: `Ok(Some((top, Base { head, lines, files })))`. The count is the full count: no base is taken from it.
- [x] 2.4 Run `cargo test -p zygo-work --locked --test lead_edit`. Pass: 0 failed (the tests that exist now and the 5 `lead_base_` tests).
- [x] 2.5 Commit: `feat(lead-edit): checkout_count gives the top, HEAD and count of a checkout`.

### Task 3: the guard takes the base from the count

- [x] 3.1 In `crates/zygo-hooks/tests/lead_edit.rs` add `use zygo_work::lead_edit::{self, Base};` and, at the end of the file, these helpers and tests:

```rust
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
    let w = PathBuf::from(std::env::var_os("ZYGO_TEST_LEAD_REPO").unwrap());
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
```

  The parent and child pattern is the one of `zero_limit_refuses_with_todays_text` (:380) and `zero_limit_child` (:362). No test waits on a clock: each call gets the deadline `far()`, and the parent waits for the exit of the child with no bound.
- [x] 3.2 Run `cargo test -p zygo-hooks --locked --test lead_edit lead_base_`. Pass of this step: three tests fail. `lead_base_is_taken_from_the_count` and `lead_base_is_not_used_after_a_commit` fail at `assert_eq!(out(&fx, &one), "")` (left: the T2 text with 7). `lead_base_git_calls_are_counted` fails (the child, "a different head": 4 calls, not 5). `lead_base_bad_file_or_other_head_is_no_base` passes now: it fixes behaviour that must stay.
- [x] 3.3 In `crates/zygo-work/src/lead_edit.rs`: add the parameter `session_dir: Option<&Path>` before `deadline` to `decide` (signature in "Produces") and to `decide_in`; `decide` passes it on. In `decide_in`, directly after the line `let tree = tree(&place.top, deadline)?;` (step 10) and before step 11:

```rust
// L§6.11: the base of the checkout, when its entry has the `HEAD` of now. No entry: no git call.
let base = match session_dir.and_then(|d| read_base(d, &place.top)) {
    Some(base) if head(&place.top, deadline)? == base.head => base,
    _ => Base { head: String::new(), lines: 0, files: 0 },
};
```

  Step 11 becomes `tree.files().saturating_sub(base.files) + u64::from(changes && !tree.holds(&place.rel))`. Step 12 becomes `tree.lines(&place.top, deadline)?.saturating_sub(base.lines) + size`. Nothing else in `decide_in` changes. Add to the doc comment of `decide`: `session_dir` is the session directory, which can hold `lead-edit-base.json` (L§6.11); `None` is "no base".
- [x] 3.4 In `crates/zygo-hooks/src/role_guard.rs` line 62, pass the session directory: `lead_edit::decide(tool, input.tool_input.as_ref(), cwd, limit, &own, dir.map(|d| d.root.as_path()), deadline)`. No refusal text and no other line changes.
- [x] 3.5 Run `cargo test -p zygo-hooks --locked --test lead_edit`. Pass: 0 failed (the tests that exist now and the 4 `lead_base_` tests that are not ignored); the ignored list has one more test, `lead_base_git_calls_child`.
- [x] 3.6 Commit: `feat(lead-edit): the guard takes the base of lead-edit-base.json from the count`.

### Task 4: final checks

- [x] 4.1 `git diff --name-only origin/phase-5...HEAD` → only the four files of **Files:** and this node file.
- [x] 4.2 `cargo fmt --all --check` → exit 0, no output.
- [x] 4.3 `cargo test -p zygo-work -p zygo-hooks --locked --test lead_edit lead_base_` → two `lead_edit` targets run; `zygo-work`: `5 passed`; `zygo-hooks`: `4 passed; 0 failed; 1 ignored`. 0 tests in one of the two crates is a fail.
- [x] 4.4 `cargo test -p zygo-work -p zygo-hooks --locked --test lead_edit` → 0 failed in each of the two targets (the tests that exist now pass).
- [x] 4.5 `cargo test -p zygo-scan --test forbidden_content` → pass.

### Map: requirement → test

| Requirement | Test |
|---|---|
| File form; a new file and a rename; replace one entry, keep the others (L§6.11 "What a reset does" item 3) | `lead_base_write_keeps_the_entry_of_a_second_checkout`, `lead_base_write_replaces_text_that_is_not_the_object` |
| `read_base` gives `None` for no file, bad text, no entry | `lead_base_read_gives_none_without_the_object` |
| `checkout_count`: top, `HEAD`, count; `None`; `Err` | `lead_base_checkout_count_gives_top_head_and_count`, `lead_base_checkout_count_outside_and_failures` |
| `max(0, count − base)` for lines and files; T1 and T2 keep their texts | `lead_base_is_taken_from_the_count` |
| Item 2: after a commit the base is not used; it is not deleted (L-C2; review focus 17) | `lead_base_is_not_used_after_a_commit` |
| Item 4: not JSON, a different `head` (review focus 17) | `lead_base_bad_file_or_other_head_is_no_base` |
| Item 8: with no file, the same git processes; with an entry, one `rev-parse HEAD`; its failure is T3 `git rev-parse: failed` (review focus 17) | `lead_base_git_calls_are_counted` (with `lead_base_git_calls_child`) |
