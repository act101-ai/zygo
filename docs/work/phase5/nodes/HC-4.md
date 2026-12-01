# HC-4 — Golden files of the verb list: `zygo help` and `zygo --help`

**Spec:** host-contract-design HC§6.10 (the verb list row, `ZYGO_BLESS`), HC§10 (the mask), HC-C1, HC-G5, HC-D13; acceptance items 2 (`help_golden`), 3, 4; roadmap row P5-29 (fixtures)
**Files:** `crates/zygo/tests/help_golden.rs`, `crates/zygo/tests/golden/help/verb-help.txt`, `crates/zygo/tests/golden/help/cli-help.txt`
**Consumes:** —
**Produces:** `help_golden::verb_help_matches_the_golden()`, `help_golden::cli_help_matches_the_golden()`, `help_golden::a_changed_byte_fails_the_compare()`, `help_golden::bless_writes_the_golden_again()`
**Acceptance:** `cargo test --locked -p zygo --test help_golden` → the four tests named in Produces run and pass (0 tests run is a fail); the output of `zygo help` equals `verb-help.txt` and the output of `zygo --help` equals `cli-help.txt`, byte for byte; the diff of the node holds no path under `crates/*/src`
**Premises:** the output of `zygo help` or of `zygo --help` holds a value that changes with the machine, the config or the version (a `now:` value, a version number, a path): no → the stored file holds the raw bytes; yes → the test runs the binary with an empty home and a fixed environment, and puts a placeholder in the place of a value that still changes (HC§10). The output differs between the operating systems of the developers (a line end, the name of the binary): no → one stored file; yes → the test makes the output equal before the compare (line ends to `\n`, the binary name to `zygo`) and the stored file holds that form; the executor cannot run `cargo test` → the default is that the node is not done.

## Test logic edits

- fixture crates/zygo/tests/golden/help/cli-help.txt — new golden of HC§6.10: the stdout of `zygo --help`, written one time with `ZYGO_BLESS=1` by the new target `help_golden`
- fixture crates/zygo/tests/golden/help/verb-help.txt — new golden of HC§6.10: the stdout of `zygo help`, written one time with `ZYGO_BLESS=1` by the new target `help_golden`

## Plan

Parent: 0cfb9c465450b9e0eee7a0e316ef744045e93633

### Facts of the live code (read and run at planning)

- `zygo help` (`crates/zygo/src/cmd/help.rs:73-94`) prints one head line and one line for each entry of `zygo_core::verbs::VERB_SPECS` (19 entries), in table order. `finish` (`crates/zygo/src/cmd/mod.rs:188-194`) writes the text and one `\n` to stdout. Exit code 0. Stderr is empty.
- `zygo --help` is the help of clap (`mod.rs:212`, `mod.rs:561-571`): stdout, exit code 0, stderr empty. It holds no version number.
- A line of `zygo help` can end with `(now: <value>)` (`help.rs:43-70`, `help.rs:88-90`). The value comes from the config (`results`, `redaction`, `guards`, `units`, `profile`, `compact-tool`, `statusline`), from the session of `ZYGO_SESSION_DIR` (`compact`, `statusline`; `crates/zygo-core/src/session_dir.rs:46-48`) and from the `.zygo.toml` of the repository that holds the working directory (`help.rs:97`; `crates/zygo/src/cmd/status.rs:21-24` starts the program `git`, found through `PATH`).
- The config file and the cache come from `ZYGO_CONFIG`, `HOME`, `APPDATA`, `LOCALAPPDATA` (`crates/zygo-core/src/paths.rs:43-54`).
- With an empty home, no session and no repository, 7 lines hold a `now:` value, and each value is a built-in default (for example `(now: on, threshold 16384)`). Two runs with two different homes gave the same 1825 bytes (20 lines) for `help` and the same 1893 bytes (42 lines) for `--help`. No path, no version, no date and no `\r` is in the output.
- `CLICOLOR_FORCE=1` puts colour codes in the output of `--help`. `COLUMNS`, `NO_COLOR` and `TERM` change nothing.
- The usage line of `--help` holds the file name of the program as it was started: a copy with the name `other.exe` prints `Usage: other.exe <COMMAND>`. Thus Windows prints `Usage: zygo.exe <COMMAND>`.
- With `PATH` set to an empty folder, `zygo help` starts no `git`, exits 0, writes nothing to stderr and gives the same bytes.
- `.gitattributes:2` (`* text=auto eol=lf`) checks out the stored files with `\n` on each operating system.
- The other tests of the crate start the binary with `Command::new(env!("CARGO_BIN_EXE_zygo"))` (`crates/zygo/tests/cli_surface.rs:9`). `tempfile` is a dev-dependency of the crate, and `zygo-core` is a dependency (`crates/zygo/Cargo.toml`). `Cargo.toml` and `Cargo.lock` do not change.

### Decisions for the premises

- Premise 1 (a value that changes with the machine, the config or the version): **yes** for the config, the session, the repository and the colour variable. The test starts the child with an empty home and a fixed environment (step 5). After that no value changes, so the stored files hold no placeholder. Check: steps 8 and 10. If step 8 finds a path, a version, a user name or a date: stop, do not commit the file, and report the line; the mask of HC§10 (`crates/zygo-launch/tests/claude_code.rs:204-214`) is then necessary and the plan must change.
- Premise 2 (a difference between operating systems): **no** for the line end (one stored file, no conversion). **Yes** for the name of the binary on Windows: the function `plain` of step 5 changes `Usage: <file name> ` to `Usage: zygo ` before the compare, and the stored file holds `Usage: zygo <COMMAND>`. Check: step 9. If step 9 shows that the usage line does not follow the file name: keep `plain` (it changes nothing then) and write the result in the pull request.
- Premise 3: if `cargo test` cannot run, the node is not done. Stop and report.

### Rules for the test file

- The child gets no variable of the parent: `env_clear()`. This removes `ZYGO_SESSION_DIR`, `ZYGO_CONFIG`, `ZYGO_SESSION`, `ZYGO_AGENT`, `ZYGO_MAIN_ROLE`, `ZYGO_PANE`, `ZYGO_REPO`, `ZYGO_URL`, `ZYGO_WORK`, `ZYGO_WORKSPACE`, `ZYGO_TEAM_TOKEN`, each `ZYGO_TEST_*`, `ZYGO_BLESS`, each `GIT_*` and `CLICOLOR_FORCE`. The child then gets only `HOME`, `LOCALAPPDATA`, `APPDATA`, `ZYGO_CONFIG` and `PATH` (and `SystemRoot` on Windows, which a Windows process needs).
- No test sets the environment of the test process. Only the function `bless` reads `ZYGO_BLESS`.
- `Command::output()` waits for the child with no deadline. The file has no sleep, no `Instant` and no timeout.
- The two tests of the compare logic use a temporary root, so a `ZYGO_BLESS=1` run of the target cannot change what they see.
- A message of the test names `ZYGO_BLESS=1` and the test target. It holds no cargo command.

### Produces (from the contract)

`help_golden::verb_help_matches_the_golden()`, `help_golden::cli_help_matches_the_golden()`, `help_golden::a_changed_byte_fails_the_compare()`, `help_golden::bless_writes_the_golden_again()`

### Steps

- [x] 1. Create `crates/zygo/tests/help_golden.rs` with the compare helpers as stubs and the two tests of the compare logic. At this step the body of `problem` is `None` and the body of `extra` is `Vec::new()` (give the unused parameters a `_` prefix for this step only).

      //! The output of `zygo help` and of `zygo --help` against its stored file (host contract design HC§6.10).
      //! `ZYGO_BLESS=1` writes the stored files again.

      use std::path::{Path, PathBuf};
      use std::process::{Command, Stdio};

      use zygo_core::verbs::VERB_SPECS;

      /// The names of the stored files, sorted.
      const NAMES: [&str; 2] = ["cli-help.txt", "verb-help.txt"];
      const NONE: Vec<String> = Vec::new();
      const TEXT: &str = "zygo verbs\nhelp — text\n";

      fn missing(name: &str) -> String {
          format!("{name}: missing; ZYGO_BLESS=1 with the test target help_golden writes it")
      }

      fn differs(name: &str) -> String {
          format!("{name}: differs from the output; ZYGO_BLESS=1 with the test target help_golden writes it again")
      }

      /// The fault of the stored file `root/name` against `got`. `bless` writes the file and deletes no file.
      fn problem(root: &Path, name: &str, got: &str, bless: bool) -> Option<String>

      /// The entries of `root` that `names` does not hold, sorted. A folder that does not exist has no entry.
      fn extra(root: &Path, names: &[&str]) -> Vec<String>

      #[test]
      fn a_changed_byte_fails_the_compare() {
          let d = tempfile::tempdir().unwrap();
          let root = d.path().join("help");
          assert_eq!(problem(&root, "a.txt", TEXT, false), Some(missing("a.txt")));
          assert!(!root.exists()); // no write without bless
          assert_eq!(problem(&root, "a.txt", TEXT, true), None);
          assert_eq!(problem(&root, "a.txt", TEXT, false), None);
          let f = root.join("a.txt");
          let good = std::fs::read(&f).unwrap();
          assert_eq!(good, TEXT.as_bytes());
          let mut changed = good.clone();
          changed[0] ^= 1;
          let mut longer = good.clone();
          longer.push(b'\n');
          // a changed byte, a removed trailing newline, a cut file, an added byte, an empty file
          for other in [&changed[..], &good[..good.len() - 1], &good[..good.len() / 2], &longer[..], &b""[..]] {
              std::fs::write(&f, other).unwrap();
              assert_eq!(problem(&root, "a.txt", TEXT, false), Some(differs("a.txt")), "{other:?}");
              assert_eq!(std::fs::read(&f).unwrap(), other); // the compare writes nothing
          }
          std::fs::remove_file(&f).unwrap();
          assert_eq!(problem(&root, "a.txt", TEXT, false), Some(missing("a.txt")));
          std::fs::write(&f, &good).unwrap();
          assert_eq!(extra(&root, &["a.txt"]), NONE);
          std::fs::write(root.join("b.txt"), b"x").unwrap();
          std::fs::create_dir(root.join("sub")).unwrap();
          assert_eq!(extra(&root, &["a.txt"]), ["b.txt", "sub"]);
          assert_eq!(extra(&d.path().join("absent"), &["a.txt"]), NONE);
      }

      #[test]
      fn bless_writes_the_golden_again() {
          let d = tempfile::tempdir().unwrap();
          let root = d.path().join("deep").join("help"); // bless makes the folders
          let f = root.join("a.txt");
          assert_eq!(problem(&root, "a.txt", TEXT, true), None);
          assert_eq!(std::fs::read(&f).unwrap(), TEXT.as_bytes());
          std::fs::write(&f, b"x").unwrap();
          assert_eq!(problem(&root, "a.txt", TEXT, true), None);
          assert_eq!(std::fs::read(&f).unwrap(), TEXT.as_bytes());
          // bless deletes no file: an extra file stays and is still a fault
          std::fs::write(root.join("b.txt"), b"x").unwrap();
          assert_eq!(problem(&root, "a.txt", TEXT, true), None);
          assert_eq!(std::fs::read(root.join("b.txt")).unwrap(), b"x");
          assert_eq!(extra(&root, &["a.txt"]), ["b.txt"]);
      }

  `PathBuf`, `Command`, `Stdio`, `VERB_SPECS` and `NAMES` are for step 5; add them at step 5 if the compiler warns.

- [x] 2. Red step for the compare logic: `cargo test --locked -p zygo --test help_golden`. Pass means: the target compiles; `a_changed_byte_fails_the_compare` fails at its first `assert_eq!` (left `None`); `bless_writes_the_golden_again` fails at the first `read(&f).unwrap()` (the file is not found).

- [x] 3. Write the two bodies in `crates/zygo/tests/help_golden.rs`:

      fn problem(root: &Path, name: &str, got: &str, bless: bool) -> Option<String> {
          let file = root.join(name);
          if bless {
              std::fs::create_dir_all(root).unwrap();
              std::fs::write(&file, got).unwrap();
              return None;
          }
          match std::fs::read(&file) {
              Err(_) => Some(missing(name)),
              Ok(bytes) if bytes != got.as_bytes() => Some(differs(name)),
              Ok(_) => None,
          }
      }

      fn extra(root: &Path, names: &[&str]) -> Vec<String> {
          let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
          let mut found: Vec<String> =
              entries.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| !names.contains(&n.as_str())).collect();
          found.sort();
          found
      }

- [x] 4. `cargo test --locked -p zygo --test help_golden` → `test result: ok. 2 passed; 0 failed`.

- [x] 5. Add the child run and the two golden tests to `crates/zygo/tests/help_golden.rs`:

      /// HC§6.12: the one read of `ZYGO_BLESS` in this target.
      fn bless() -> bool {
          std::env::var("ZYGO_BLESS").as_deref() == Ok("1")
      }

      fn root() -> PathBuf {
          Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/help")
      }

      /// `text` with the program file name `exe` of the clap usage line changed to `zygo` (`zygo.exe` on Windows).
      fn plain(text: &str, exe: &str) -> String {
          text.replace(&format!("Usage: {exe} "), "Usage: zygo ")
      }

      /// The stdout of `zygo <args>` with an empty home, no session, no repository and no variable of this process.
      /// `PATH` is the empty home, so the child finds no `git`. The wait has no deadline.
      fn output_of(args: &[&str]) -> String {
          let d = tempfile::tempdir().unwrap();
          let home = d.path();
          let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
          cmd.args(args)
              .env_clear()
              .env("HOME", home)
              .env("LOCALAPPDATA", home)
              .env("APPDATA", home)
              .env("ZYGO_CONFIG", home.join("config.toml"))
              .env("PATH", home)
              .current_dir(home)
              .stdin(Stdio::null());
          #[cfg(windows)]
          if let Some(v) = std::env::var_os("SystemRoot") {
              cmd.env("SystemRoot", v);
          }
          let out = cmd.output().unwrap();
          assert_eq!(String::from_utf8_lossy(&out.stderr), "", "{args:?}");
          assert_eq!(out.status.code(), Some(0), "{args:?}");
          let text = String::from_utf8(out.stdout).unwrap();
          // no machine value (HC§10): the home of this run and the version
          assert!(!text.contains(&*home.to_string_lossy()), "{args:?} holds the home path");
          assert!(!text.contains(env!("CARGO_PKG_VERSION")), "{args:?} holds the version");
          let exe = Path::new(env!("CARGO_BIN_EXE_zygo")).file_name().unwrap().to_str().unwrap();
          plain(&text, exe)
      }

      #[test]
      fn verb_help_matches_the_golden() {
          let text = output_of(&["help"]);
          // one head line, then one line for each verb of the table, in table order
          let lines: Vec<&str> = text.lines().collect();
          assert_eq!(lines.len(), 1 + VERB_SPECS.len(), "{text}");
          for (i, s) in VERB_SPECS.iter().enumerate() {
              assert!(lines[i + 1].starts_with(&format!("{} ", s.name)), "{}", lines[i + 1]);
          }
          assert_eq!(problem(&root(), "verb-help.txt", &text, bless()), None);
          assert_eq!(extra(&root(), &NAMES), NONE);
      }

      #[test]
      fn cli_help_matches_the_golden() {
          assert_eq!(plain("Usage: zygo.exe <COMMAND>\n", "zygo.exe"), "Usage: zygo <COMMAND>\n");
          let text = output_of(&["--help"]);
          assert!(text.lines().any(|l| l == "Usage: zygo <COMMAND>"), "{text}");
          assert_eq!(problem(&root(), "cli-help.txt", &text, bless()), None);
          assert_eq!(extra(&root(), &NAMES), NONE);
      }

  Then `cargo fmt --all`.

- [x] 6. Red step for the stored files: `cargo test --locked -p zygo --test help_golden`. Pass means: `2 passed; 2 failed`; `verb_help_matches_the_golden` fails with left `Some("verb-help.txt: missing; ...")`, `cli_help_matches_the_golden` fails with left `Some("cli-help.txt: missing; ...")`; the folder `crates/zygo/tests/golden` does not exist after the run.

- [x] 7. Write the two stored files one time, from the binary as it is: `ZYGO_BLESS=1 cargo test --locked -p zygo --test help_golden` → `4 passed; 0 failed`. `find crates/zygo/tests/golden -type f | sort` prints `crates/zygo/tests/golden/help/cli-help.txt` and `crates/zygo/tests/golden/help/verb-help.txt` and no other path.

- [x] 8. Check the stored files before the commit (premise 1).
  - `wc -lc crates/zygo/tests/golden/help/verb-help.txt` → 20 lines, 1825 bytes. `wc -lc crates/zygo/tests/golden/help/cli-help.txt` → 42 lines, 1893 bytes. On another number, read the file and find the cause before the next step.
  - Read `verb-help.txt`. Line 1 is `zygo verbs: /zygo:<verb> in Claude Code, zygo <verb> in a shell`. Lines 2 to 20 start, in this order, with `help`, `status`, `usage`, `compact`, `results`, `redaction`, `guards`, `units`, `work`, `plugins`, `marketplace`, `profile`, `compact-tool`, `statusline`, `down`, `ls`, `workspace`, `decision`, `mail` (the names of `SPECS` in `crates/zygo-core/src/verbs.rs`; compare with that table). The `compact` line has no `now:` value. The 7 `now:` values are: `on, threshold 16384`; `secrets on, content on`; the 7 guard levels; `on` (units); `none` (profile); `on` (compact-tool); `compact` (statusline).
  - Read `cli-help.txt`. Line 1 is `Wraps Claude Code and OpenCode`, line 3 is `Usage: zygo <COMMAND>`, the last line is `  -V, --version  Print version`. The file has no escape byte: `grep -c "$(printf '\033')" crates/zygo/tests/golden/help/cli-help.txt` → `0`.
  - No machine value: `grep -nE "/home/|/tmp/|/Users/|/var/|[0-9]+\.[0-9]+\.[0-9]+|20[0-9][0-9]-|$(id -un)" crates/zygo/tests/golden/help/verb-help.txt crates/zygo/tests/golden/help/cli-help.txt` → no line, exit 1. `grep -c "$(printf '\r')"` on each file → `0`.
  - The stream and the exit code, by hand, without the test code: `d=$(mktemp -d)`; `cd "$d"`; `env -i HOME="$d" ZYGO_CONFIG="$d/config.toml" PATH="$d" <checkout>/target/debug/zygo help > "$d.out" 2> "$d.err"`; `echo $?` → `0`; `"$d.err"` has 0 bytes; `cmp "$d.out" <checkout>/crates/zygo/tests/golden/help/verb-help.txt` → no output. The same with `--help` and `cli-help.txt`. Delete the three temporary paths.

- [x] 9. Check the name of the binary (premise 2): copy `target/debug/zygo` to a temporary folder with the name `other.exe`; run it with `--help` and the environment of step 8 → line 3 is `Usage: other.exe <COMMAND>`. This shows that the usage line follows the file name, and that `plain` is necessary for Windows. Delete the copy. The test of `plain` in `cli_help_matches_the_golden` covers the Windows form on each operating system.

- [x] 10. Compare without bless, two times (each run has a new home): `cargo test --locked -p zygo --test help_golden` → `4 passed; 0 failed` each time. `git status --short crates/zygo/tests` shows the test file and the two stored files (or the folder `golden/`) as new, with no change between the runs.

- [x] 11. Red step on the real stored files. First `git add crates/zygo/tests`. Run the command of step 10 after each change:
  - Change one byte of `crates/zygo/tests/golden/help/verb-help.txt` in an editor → only `verb_help_matches_the_golden` fails, with left `Some("verb-help.txt: differs from the output; ...")`. Then `git restore crates/zygo/tests/golden/help/verb-help.txt`.
  - Delete `crates/zygo/tests/golden/help/cli-help.txt` → only `cli_help_matches_the_golden` fails, with left `Some("cli-help.txt: missing; ...")`. Then `git restore crates/zygo/tests/golden/help/cli-help.txt`.
  - Create `crates/zygo/tests/golden/help/x.txt` with one byte → the two golden tests fail, with left `["x.txt"]`. Then delete `x.txt`.
  - After the three: the command of step 10 → `4 passed; 0 failed`, and `git diff --stat` prints nothing for `crates/zygo/tests/golden`.

- [x] 12. `git diff --name-only 0cfb9c465450b9e0eee7a0e316ef744045e93633` (after the commit: add `HEAD`) → only `docs/work/phase5/nodes/HC-4.md`, `crates/zygo/tests/help_golden.rs`, `crates/zygo/tests/golden/help/verb-help.txt`, `crates/zygo/tests/golden/help/cli-help.txt`. No path under `crates/*/src`; no `Cargo.toml`, no `Cargo.lock`.

- [x] 13. `cargo fmt --all --check` → exit 0.

- [x] 14. Acceptance: `cargo test --locked -p zygo --test help_golden` → the output names `verb_help_matches_the_golden`, `cli_help_matches_the_golden`, `a_changed_byte_fails_the_compare` and `bless_writes_the_golden_again`, each `ok`, and `test result: ok. 4 passed; 0 failed`. A line `running 0 tests` or a number other than 4 is a fail.

- [x] 15. `cargo test -p zygo --locked` → zero failures (no other target of the crate is changed).

- [x] 16. `cargo test -p zygo-scan --test forbidden_content` → zero failures.

- [x] 17. `python3 -m unittest discover -s scripts/ci -p '*_test.py'` → `OK`. The new target reads only its own `tests/golden/help/` through `CARGO_MANIFEST_DIR` with no `../`, and no literal of it holds a cargo command, so `scripts/ci/scope.py` is not changed.

- [x] 18. Commit (the tree must be clean), then `sh scripts/check-test-edits.sh 0cfb9c465450b9e0eee7a0e316ef744045e93633 docs/work/phase5/nodes/HC-4.md` → exit 0. The check counts each new stored file as a fixture. If it prints an offence, add a section `## Test logic edits` to this file, directly before `## Plan`, with each entry copied from the output of the check; the expected entries are `- fixture crates/zygo/tests/golden/help/cli-help.txt — new golden of HC§6.10` and `- fixture crates/zygo/tests/golden/help/verb-help.txt — new golden of HC§6.10`. Commit and run the check again → exit 0.
