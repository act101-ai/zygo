# HC-3 — Golden files of the embedded plugin files

**Spec:** host-contract-design HC§6.10 (the embedded plugin files row, `ZYGO_BLESS`), HC-C1, HC-G5, HC-D13; acceptance items 2 (`embedded_golden`), 3, 4; roadmap row P5-29 (fixtures)
**Files:** `crates/zygo-plugins/tests/embedded_golden.rs`, `crates/zygo-plugins/tests/golden/embedded/`
**Consumes:** —
**Produces:** `embedded_golden::embedded_files_match_the_goldens()`, `embedded_golden::a_changed_byte_fails_the_compare()`, `embedded_golden::bless_writes_the_golden_again()`
**Acceptance:** `cargo test --locked -p zygo-plugins --test embedded_golden` → the three tests named in Produces run and pass (0 tests run is a fail); `embedded_files_match_the_goldens` compares, byte for byte, each file that `zygo_plugins::embedded::files()` gives (`crates/zygo-plugins/src/embedded.rs:23`) with the stored file of the same relative path under `crates/zygo-plugins/tests/golden/embedded/`, and fails on a stored file that `files()` does not give; the diff of the node holds no path under `crates/*/src`
**Premises:** a file of `files()` holds a value that changes with the version (a version number of the package): no → the stored file holds the raw bytes; yes → a placeholder in its place before the compare (HC§10). A path that `files()` gives is not a safe relative path (absolute, or with a `..` part): not the case → the stored file has that path; the case → the test fails with the path, and the node stores no such file; the executor cannot run `cargo test` → the default is that the node is not done.

## Test logic edits

- fixture crates/zygo-plugins/tests/golden/embedded/.claude-plugin/plugin.json — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/compact-tool.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/compact.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/decision.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/down.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/guards.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/help.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/ls.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/mail.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/marketplace.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/plugins.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/profile.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/redaction.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/results.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/status.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/statusline.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/units.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/usage.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/work.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/commands/workspace.md — new golden of HC§6.10
- fixture crates/zygo-plugins/tests/golden/embedded/skills/zygo-cli/SKILL.md — new golden of HC§6.10

## Plan

Parent: cbea29165a03c17f562c30c649a2df5886cf1efd

### Facts of the live code (read at planning)

- `zygo_plugins::embedded::files() -> Vec<(String, Vec<u8>)>` (`crates/zygo-plugins/src/embedded.rs:23-56`) gives 21 files, sorted by path, with `/` between the parts:
  - `.claude-plugin/plugin.json`: `serde_json::to_vec_pretty` of `name`, `version`, `description` in that order (`:24-28`, `:30`); no newline at the end. `version` is `env!("CARGO_PKG_VERSION")` (`:26`), today `0.4.5` (`Cargo.toml:23`).
  - `commands/<verb>.md`: one for each of the 19 entries of `zygo_core::verbs::VERB_SPECS` (`crates/zygo-core/src/verbs.rs:19`), made from constants (`:33-53`).
  - `skills/zygo-cli/SKILL.md`: the bytes of `crates/zygo-plugins/embedded/skills/zygo-cli/SKILL.md` (`:8`, `:31`). This is the only file of the source folder `crates/zygo-plugins/embedded/`.
- `zygo-plugins` has `tempfile` as a dev-dependency and `zygo-core` as a dependency (`crates/zygo-plugins/Cargo.toml:8`, `:24`). No manifest changes.
- The pattern is `crates/zygo-mcp/tests/tools_list_golden.rs` (`problems` `:14-37`, `files_below` `:41-52`, the sample-root tests `:73-127`, the `ZYGO_BLESS` read `:167`).

### Premises: the check and the outcome

- Premise 1 (a version value): the check is `embedded.rs:26`. Outcome: **yes**, in `.claude-plugin/plugin.json` only. The test puts the placeholder `@VERSION@` in place of the version before the compare and before a bless write (HC§10; the form of `@TOKEN@` in `crates/zygo-launch/tests/claude_code.rs:204-214`). The stored `plugin.json` holds `"version": "@VERSION@"`. The test fails when a file still holds the version after the mask. If step 7 shows a version or a path of the machine in another stored file: stop and report; do not widen the mask.
- Premise 2 (an unsafe relative path): the check is `unsafe_path` in the test, on each path that `files()` gives, before a read or a write. Expected outcome: **not the case** (each path is a constant or `commands/<verb name>.md`). Not the case → each stored file has the path of `files()`. The case → `embedded_files_match_the_goldens` fails with the line `<path>: not a safe relative path`, no file is written for that path; stop and report, and change no source file.
- Premise 3 (`cargo test` cannot run): the node is not done; report it.

### Binary files and line endings

The compare reads raw bytes (`std::fs::read`) and makes no change to them. `.gitattributes:2` (`* text=auto eol=lf`) makes git store a text file with LF: a stored file with CRLF passes on this machine and fails after a fresh checkout. Git does not change a file that it judges as binary (a NUL byte). Today each file of `files()` is text with LF and no CR. Step 7 checks this. If a stored file holds a CR byte or is not text: stop and report (the correction is a `-text` line in `.gitattributes`, which is not in **Files:**).

### Produces (copied from the contract)

`embedded_golden::embedded_files_match_the_goldens()`, `embedded_golden::a_changed_byte_fails_the_compare()`, `embedded_golden::bless_writes_the_golden_again()`

### Steps

- [x] 1. Create `crates/zygo-plugins/tests/embedded_golden.rs` with a `//!` line (the embedded plugin files against their stored files, HC§6.10; `ZYGO_BLESS=1` writes the stored files again) and these four private helpers. No test in this step.

  ```rust
  const MANIFEST: &str = ".claude-plugin/plugin.json";

  /// True when `rel` is not a safe relative path with `/` between its parts: it is empty, it holds `\` or `:`, or
  /// a part of `rel.split('/')` is empty, `.` or `..`. (An absolute path has an empty first part.)
  fn unsafe_path(rel: &str) -> bool;

  /// `files` with, in the file `MANIFEST` only, each `"version": "<version>"` replaced by `"version": "@VERSION@"`
  /// (HC§10). The manifest is UTF-8 (`String::from_utf8(..).unwrap()`). No other file changes.
  fn masked(files: Vec<(String, Vec<u8>)>, version: &str) -> Vec<(String, Vec<u8>)>;

  /// The faults of the stored files under `root` against `got`, one line for each fault, in this order: one line
  /// for each entry of `got` in its order, then the stored files that `got` does not name, sorted.
  /// - an entry with `unsafe_path(name)`: the line `<name>: not a safe relative path`; no read and no write;
  /// - `bless` false: `<name>: missing` when `std::fs::read(root.join(name))` fails; `<name>: differs from files()`
  ///   when the bytes are not equal;
  /// - `bless` true: `create_dir_all` of the parent, then `std::fs::write` of the bytes; no line;
  /// - each file of `files_below(root)` whose name is not in `got`: `<name>: files() does not give this file`.
  /// `bless` never deletes a file.
  fn problems(root: &Path, got: &[(String, Vec<u8>)], bless: bool) -> Vec<String>;

  /// Each file below `dir`, to each depth, as its path below the start with the parts joined by `/`. A directory
  /// that does not exist has no entry. (Copy `tools_list_golden.rs:41-52`.)
  fn files_below(dir: &Path, prefix: &str, out: &mut Vec<String>);
  ```

- [x] 2. Add the two tests that prove the compare. They use a sample and a temporary root only, never the stored folder, so a `ZYGO_BLESS=1` run of the target cannot race them. They do not read `ZYGO_BLESS`.

  ```rust
  fn sample() -> Vec<(String, Vec<u8>)> {
      [(MANIFEST, "{\n  \"k\": 1\n}"), ("commands/down.md", "---\nd\n---\nbody\n"), ("skills/s/SKILL.md", "# s\n")]
          .into_iter()
          .map(|(n, b)| (n.to_string(), b.as_bytes().to_vec()))
          .collect()
  }
  const NONE: Vec<String> = Vec::new();
  const DIFFERS: [&str; 1] = ["commands/down.md: differs from files()"];

  #[test]
  fn a_changed_byte_fails_the_compare() {
      let got = sample();
      let d = tempfile::tempdir().unwrap();
      assert_eq!(
          problems(d.path(), &got, false),
          [".claude-plugin/plugin.json: missing", "commands/down.md: missing", "skills/s/SKILL.md: missing"]
      );
      assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0); // no write without bless
      assert_eq!(problems(d.path(), &got, true), NONE);
      assert_eq!(problems(d.path(), &got, false), NONE);
      let f = d.path().join("commands").join("down.md");
      let good = std::fs::read(&f).unwrap();
      let mut bad = good.clone();
      bad[0] ^= 1;
      let mut longer = good.clone();
      longer.push(b'\n');
      assert_eq!(good.last(), Some(&b'\n'));
      // a changed byte, a removed trailing newline, a cut file, an empty file, an added byte
      for other in [&bad[..], &good[..good.len() - 1], &good[..good.len() / 2], &b""[..], &longer[..]] {
          std::fs::write(&f, other).unwrap();
          assert_eq!(problems(d.path(), &got, false), DIFFERS, "{other:?}");
          assert_eq!(std::fs::read(&f).unwrap(), other); // the compare writes nothing
      }
      std::fs::remove_file(&f).unwrap();
      assert_eq!(problems(d.path(), &got, false), ["commands/down.md: missing"]);
      std::fs::write(&f, &good).unwrap();
      std::fs::write(d.path().join("commands").join("extra.md"), b"x").unwrap();
      std::fs::create_dir(d.path().join("other")).unwrap();
      std::fs::write(d.path().join("other").join("plain.md"), b"x").unwrap();
      assert_eq!(
          problems(d.path(), &got, false),
          ["commands/extra.md: files() does not give this file", "other/plain.md: files() does not give this file"]
      );
      // premise 2: an unsafe path is a fault and is never written, also with bless
      let e = tempfile::tempdir().unwrap();
      let root = e.path().join("root");
      for p in ["/abs.md", "../up.md", "a/../b.md", "a//b.md", "./a.md", "a/", "", "a\\b.md", "C:/a.md"] {
          assert!(unsafe_path(p), "{p}");
          for bless in [false, true] {
              assert_eq!(problems(&root, &[(p.to_string(), b"x".to_vec())], bless), [format!("{p}: not a safe relative path")]);
          }
      }
      assert_eq!(std::fs::read_dir(e.path()).unwrap().count(), 0);
      for (p, _) in &got {
          assert!(!unsafe_path(p), "{p}");
      }
  }

  #[test]
  fn bless_writes_the_golden_again() {
      let got = sample();
      let d = tempfile::tempdir().unwrap();
      assert_eq!(problems(d.path(), &got, true), NONE);
      for (n, bytes) in &got {
          assert_eq!(&std::fs::read(d.path().join(n)).unwrap(), bytes, "{n}");
      }
      let f = d.path().join("skills").join("s").join("SKILL.md");
      std::fs::write(&f, b"x").unwrap();
      assert_eq!(problems(d.path(), &got, true), NONE);
      assert_eq!(std::fs::read(&f).unwrap(), b"# s\n");
      let extra = d.path().join("commands").join("extra.md");
      std::fs::write(&extra, b"x").unwrap();
      assert_eq!(problems(d.path(), &got, true), ["commands/extra.md: files() does not give this file"]);
      assert!(extra.exists()); // bless never deletes
  }
  ```

- [x] 3. Add the test of the stored files. It is the only test of the target that reads `ZYGO_BLESS` (HC§6.12).

  ```rust
  #[test]
  fn embedded_files_match_the_goldens() {
      let bless = std::env::var("ZYGO_BLESS").as_deref() == Ok("1");
      let version = env!("CARGO_PKG_VERSION");
      // the mask (premise 1): the manifest only, the same bytes for each version
      let m = |v: &str| vec![(MANIFEST.to_string(), format!("{{\n  \"version\": \"{v}\"\n}}").into_bytes()), ("x.md".to_string(), v.as_bytes().to_vec())];
      let a = masked(m("9.8.7"), "9.8.7");
      assert_eq!(a[0].1, b"{\n  \"version\": \"@VERSION@\"\n}");
      assert_eq!(a[1].1, b"9.8.7");
      assert_eq!(masked(m("10.0.1"), "10.0.1")[0], a[0]);

      let raw = zygo_plugins::embedded::files();
      assert_eq!(raw.len(), zygo_core::verbs::VERB_SPECS.len() + 2); // the manifest, the skill, one command for each verb
      assert!(raw.iter().any(|(n, b)| n == MANIFEST && b.windows(version.len()).any(|w| w == version.as_bytes())));
      let got = masked(raw, version);
      // no machine value (HC§10), checked before a bless write
      for (n, bytes) in &got {
          assert!(!bytes.windows(version.len()).any(|w| w == version.as_bytes()), "{n} holds the version");
      }
      let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/embedded");
      let p = problems(&root, &got, bless);
      assert!(p.is_empty(), "{}", p.join("\n"));
  }
  ```

- [x] 4. `cargo fmt --all`, then the red step for the stored files: `cargo test --locked -p zygo-plugins --test embedded_golden`. Pass means: `a_changed_byte_fails_the_compare` and `bless_writes_the_golden_again` pass; `embedded_files_match_the_goldens` fails with 21 lines that end in `: missing`, the first `.claude-plugin/plugin.json: missing`; `crates/zygo-plugins/tests/golden` does not exist.

- [x] 5. Write the stored files one time: `ZYGO_BLESS=1 cargo test --locked -p zygo-plugins --test embedded_golden` → `3 passed; 0 failed`. Do not edit a stored file by hand, now or later.

- [x] 6. Check the list and the count. `find crates/zygo-plugins/tests/golden/embedded -type f | sort` prints exactly 21 paths: `.claude-plugin/plugin.json`, `skills/zygo-cli/SKILL.md`, and `commands/<name>.md` for each of `compact`, `compact-tool`, `decision`, `down`, `guards`, `help`, `ls`, `mail`, `marketplace`, `plugins`, `profile`, `redaction`, `results`, `statusline`, `status`, `units`, `usage`, `work`, `workspace`. These are the names of `VERB_SPECS` (`crates/zygo-core/src/verbs.rs:20-48`). Against the source folder: `cmp crates/zygo-plugins/embedded/skills/zygo-cli/SKILL.md crates/zygo-plugins/tests/golden/embedded/skills/zygo-cli/SKILL.md` → exit 0; `find crates/zygo-plugins/embedded -type f` prints that one source file only. A different list: stop and report.

- [x] 7. Check the content.
  - `crates/zygo-plugins/tests/golden/embedded/.claude-plugin/plugin.json` is exactly these 5 lines, with no newline after `}`: `{`, `  "name": "zygo",`, `  "version": "@VERSION@",`, `  "description": "zygo commands and the zygo-cli skill"`, `}`.
  - No machine value (premise 1): `grep -rnE '[0-9]+\.[0-9]+\.[0-9]+|/home/|/tmp/|/Users/|/var/' crates/zygo-plugins/tests/golden/embedded` → no line, exit 1.
  - Line endings: `grep -rlU "$(printf '\r')" crates/zygo-plugins/tests/golden/embedded` → no line; `git add crates/zygo-plugins/tests`; `git ls-files --eol crates/zygo-plugins/tests/golden/embedded` → each of the 21 lines starts with `i/lf` and `w/lf`, none with `i/-text`, `i/crlf` or `i/mixed`.
  - Read `commands/down.md`, `commands/mail.md` and `commands/status.md`: the text is that of `embedded.rs:11`, `:15`, `:34-50` (`status.md` has no `argument-hint` line).

  A value that does not agree: stop and report (see "Premises" and "Binary files and line endings").

- [x] 8. Compare without bless: `cargo test --locked -p zygo-plugins --test embedded_golden` → `3 passed; 0 failed`; `git status --short crates/zygo-plugins/tests` shows only added files (`A `), no unstaged change.

- [x] 9. Red step on the real stored files (they are staged from step 7). Run the command of step 8 after each change; each time only `embedded_files_match_the_goldens` fails, with exactly the line given.
  - Change one byte of `crates/zygo-plugins/tests/golden/embedded/commands/down.md` in an editor → `commands/down.md: differs from files()`. `git restore crates/zygo-plugins/tests/golden`.
  - Copy that file to `crates/zygo-plugins/tests/golden/embedded/commands/extra.md` → `commands/extra.md: files() does not give this file`. Delete the copy.
  - Delete `crates/zygo-plugins/tests/golden/embedded/commands/ls.md` → `commands/ls.md: missing`. `git restore crates/zygo-plugins/tests/golden`.

  Then `git status --short` shows only added files and no unstaged change, and the command of step 8 passes.

- [x] 10. Commit the test file and the 21 stored files. `git diff --name-only cbea29165a03c17f562c30c649a2df5886cf1efd HEAD` → only `docs/work/phase5/nodes/HC-3.md`, `crates/zygo-plugins/tests/embedded_golden.rs` and the 21 paths under `crates/zygo-plugins/tests/golden/embedded/`; no path under `crates/*/src`; no `Cargo.toml`, no `Cargo.lock`, no `.gitattributes`.

- [x] 11. `cargo fmt --all --check` → exit 0.

- [x] 12. Acceptance: `cargo test --locked -p zygo-plugins --test embedded_golden` → the output names `embedded_files_match_the_goldens`, `a_changed_byte_fails_the_compare` and `bless_writes_the_golden_again`, each `ok`, and `test result: ok. 3 passed; 0 failed`. A result with `0 passed` is a fail.

- [x] 13. `cargo test -p zygo-plugins --locked` → zero failures (the existing targets, `snapshot` among them, are not changed).

- [x] 14. `cargo test -p zygo-scan --test forbidden_content` → zero failures. The scan reads each new stored file. If it refuses a word or a credential-shaped string in a stored file: stop and report; do not change the stored file, the scan or its lists.

- [x] 15. `python3 -m unittest discover -s scripts/ci -p '*_test.py'` → `OK`. The new target reads only files under `crates/zygo-plugins/`, so `scripts/ci/scope.py` is not changed.

- [x] 16. With a clean tree: `sh scripts/check-test-edits.sh cbea29165a03c17f562c30c649a2df5886cf1efd docs/work/phase5/nodes/HC-3.md`. The check counts each new stored file as a fixture. Add a `## Test logic edits` section to this file, above `## Plan`, with one entry for each of the 21 stored files, the path copied from the output of the check, in the form `- fixture <path> — new golden of HC§6.10`. Commit, and run the check again → exit 0, no line. An offence that is not one of the 21 new stored files: stop and report.
