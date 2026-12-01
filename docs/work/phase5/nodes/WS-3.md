# WS-3 — Premises PW18 and PW19: the measurement of a tmux server started through `systemd-run`, and its record

**Spec:** docs/specs/2026-12-01-workspace-slice-design.md WS§11 (PW18, PW19), WS§1 (table row 3), WS§6.3 item 6 (the form that is measured), WS§9 (row `docs/premises.md`), WS§14 (third risk), WS-C4; acceptance items 16, 17; roadmap row P5-43 ("premise PW18 is measured first")
**Files:** `scripts/ci/scope.py` (the `ALONE_READS` entries of the new target only; decision D23), `crates/zygo-workspace/tests/slice_premise.rs` (new), `fixtures/tmux/pw18.txt` (new; the measurement writes it; absent when the measurement did not run), `docs/premises.md`, `docs/live-checks.md`, `scripts/accept/WS-3.sh` (new), `docs/specs/2026-12-01-workspace-slice-design.md` (WS§6.3 item 6, WS§13 item 9 and the change log; changed only when PW18 proves another form than the one written)
**Consumes:** —
**Produces:** `PW18: record in docs/premises.md` (a Results row with `verified` or `failed`, the tmux version, the systemd version in the evidence text, and the evidence file `fixtures/tmux/pw18.txt`; or, when the measurement did not run, no row there and one row `PW18` in the Results table of `docs/live-checks.md` with `not run: <reason>` and the default applied), `PW18_FORM: argument list` (the arguments before the tmux program that the measurement proves, as one line `form: …` in `fixtures/tmux/pw18.txt`; with no measurement, the list of WS§6.3 item 6), `PW19: record in docs/premises.md` (the tmux versions for which the panes were measured, in the PW18 evidence text; or, when no machine gave the measurement, one row `PW19` in the Results table of `docs/live-checks.md` with `not run: panes measured on tmux <versions, or none>`)
**Acceptance:** `sh scripts/accept/WS-3.sh` → exit 0. The script (new, of this node) runs `cargo test -p zygo-workspace --test slice_premise --locked` and then `sh scripts/check-premises.sh`, and stops at the first failure. The target has the test `pw18_a_server_started_through_systemd_run_is_in_the_slice` with `#[ignore]` (it measures: the server, the first pane, and a pane that a later client makes are in the slice by `/proc/<pid>/cgroup`; the stdout of `new-session -d -P`; the options `--quiet` and `--expand-environment=no`; the `-S` form; the time of the call against the tmux bound; it writes `fixtures/tmux/pw18.txt`); the test `pw18_record_is_in_the_premises_document` runs with no `--ignored` and passes: `docs/premises.md` or `docs/live-checks.md` holds a PW18 record and a PW19 record in one of the forms of **Produces**, and a Results row of PW18 names a fixture that holds a `form:` line; `check-premises.sh` exits 0
**Premises:** PW18, measured by `cargo test -p zygo-workspace --test slice_premise --locked -- --ignored` on a machine with a systemd user manager and tmux 3.2 or later: the form of WS§6.3 item 6 holds (the server, the first pane and the later pane are in the slice; `new-session -P` gives its stdout; the call returns inside the tmux bound) → Results row `verified`, and `form:` is the list of item 6; an option changes the output or is refused (WS§11) → the test finds the form that holds (for example with no `--quiet`), the Results row is `verified` with that form, and this node changes WS§6.3 item 6 and WS§13 item 9 to that form with one change-log line; no form puts the server and the first pane in the slice → Results row `failed` with the evidence, this node closes with that record, and at the close of this node the executor makes these changes of the graph: the state of WS-5 and of WS-6 becomes `DROPPED(PW18 failed)` with the evidence `fixtures/tmux/pw18.txt` in the Refs cell (WS§11 gives no other form to build: no workspace starts outside its slice); `WS-6` is removed from the Depends cell of FM-22, because a `DROPPED` dependency never becomes `DONE` (graph format §5) and FM-22 consumes no name of WS-6 (the edge is for shared files only); a row of the two that is in `backlog.md` moves to `history.md` (a closed row in `backlog.md` is a defect of the graph format); the validator `check` gives exit 0 after these changes. FM-22 and FM-32 then run with no slice part, and REL-1 applies its premise 2 (the release is made, and issue #28 stays open). No node stays `BLOCKED`; the executor cannot run the check (no systemd user session, no tmux) → no Results row (a Results row needs `verified` or `failed` and an evidence file, `scripts/check-premises.sh`), one row `PW18` in the Results table of `docs/live-checks.md` with `not run: <reason>` and the default applied (fixed rule, lead decision D11, 2026-12-01), and WS-5 builds the form of WS§6.3 item 6 as written, because the run-time check of WS§6.3 item 7 refuses each start that is outside the slice. PW19, by the same test on tmux 3.2: the pane is in the cgroup of the server → the PW18 evidence text names tmux 3.2 as measured; the pane is outside → the evidence text says so for that version, and no code changes (the check of item 7 reads the first pane and refuses the start); no machine has tmux 3.2, or the executor cannot run the check → the row `PW19` in the Results table of `docs/live-checks.md` with `not run: panes measured on tmux <versions, or none>`

## Test logic edits

- fixture fixtures/tmux/pw18.txt — the new evidence file of premise PW18. The test `pw18_a_server_started_through_systemd_run_is_in_the_slice` wrote it in its one run (plan step 5); after the run, `user@N.service` became `user(at)N.service` in three cgroup lines by hand, with the same rule in the test, because `scripts/check-premises.sh` reads that text as an e-mail address (the rule of plan step 14). No existing fixture changes

## Plan

Parent: 0d3c299d98292d1eab019e25bcbc4c4a1f316400

### What the node does

Spec WS§6.3 item 6 starts the tmux server of a workspace through `systemd-run`, so that the server and each pane run in a systemd slice. Premise PW18 (WS§11) says that this works; no record proves it. This node writes one test target with two tests. The test with `#[ignore]` measures the premise one time on this machine and writes the evidence file. The other test runs in CI, reads files only and checks that the record exists. The node then writes the record by hand from the evidence file. It builds no product code.

Facts that the steps use:

- The form of WS§6.3 item 6 (the arguments before the tmux program): `<systemd-run> --user --scope --quiet --expand-environment=no --slice=<slice> --`.
- The tmux bound is `zygo_workspace::mux::BOUND` (2 s; `crates/zygo-workspace/src/mux/mod.rs:427`).
- A process is in the slice when a line of `/proc/<pid>/cgroup` (`<n>:<controllers>:<path>`) has a path with a part, between `/`, that equals the slice name (WS§6.3 item 7).
- `scripts/check-premises.sh` accepts a Results row of `docs/premises.md` only with: a date `YYYY-MM-DD`; an Agent that has a header line (here `tmux`, header `tmux: 3.2`); a Version at or above the header, with one letter at most at its end; the Result `verified` or `failed`; and one or more evidence paths, each a code span that starts with `fixtures/`, `docs/` or `scripts/` and names a file that exists (`scripts/check-premises.sh:243`, `:323-372`). The id `PW18` is not in its list `WIDS`, so it needs no W§17 note. The script scans `fixtures/` and `docs/live-checks.md` for home paths, e-mail addresses, the host name and credentials (`:429-453`).
- `scripts/ci/scope_test.py` fails when the Evidence cell names a path outside `PREMISES_INPUTS` (`scripts/ci/scope.py:300-306`). Thus the PW18 row has one path code span only, `fixtures/tmux/pw18.txt`. Write the spec section as plain text (WS§6.3), not as a file path.
- The Results table of `docs/live-checks.md` starts at line 658: `| Id | Check | Agent | Version | Date | Result | Evidence |`. A row that was not run has `—` in Version and Date and `not run: <reason>` in Result (for example row `LC-CX1`).

### Steps

**A. The target and the CI test (fails first)**

- [x] 1. Create `crates/zygo-workspace/tests/slice_premise.rs` with these helpers. No new dependency (`tempfile` is a dev-dependency already).
  - `fn repo() -> PathBuf`: `PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")` (the pattern of `crates/zygo-config/tests/builtin.rs:9-11`).
  - `fn row(doc: &str, id: &str) -> Option<Vec<String>>`: the one line that starts with `| <id> |`, split at `|`, each cell trimmed, with no empty first and last part; cells 0 to 5 are Id, Item, Agent, Version, Date, Result, and cell 6 is the rest joined again with `|` (Evidence). It panics when two lines start with `| <id> |`.
  - `fn form_line(text: &str) -> Option<&str>`: the text after `form: ` of the first line that starts with `form: `.

  Check: `cargo test -p zygo-workspace --test slice_premise --locked` compiles.
- [x] 2. Add `#[test] fn pw18_record_is_in_the_premises_document()`. It reads `repo().join("docs/premises.md")` (P) and `repo().join("docs/live-checks.md")` (L) and no other input but the fixture below. It starts no process and reads no clock. It asserts that exactly one of these two forms holds for PW18:
  - **measured**: `row(P, "PW18")` is `Some`; its Agent is `tmux`; its Result is `verified` or `failed`; its Evidence holds `` `fixtures/tmux/pw18.txt` `` and the text `systemd ` followed by a digit; the file `repo().join("fixtures/tmux/pw18.txt")` exists and `form_line` of it is `Some` and not empty; when the Result is `failed`, the form line is `none`, and when it is `verified`, the form line starts with `<systemd-run> --user --scope ` and ends with ` --`; `row(L, "PW18")` is `None`.
  - **not run**: `row(P, "PW18")` is `None`; `row(L, "PW18")` is `Some`; its Result starts with `not run: ` and has text after it; its Evidence holds `default applied`; the file `fixtures/tmux/pw18.txt` does not exist.

  And exactly one of these two forms for PW19:
  - the Evidence of `row(P, "PW18")` holds `PW19: panes measured on tmux 3.2` (this also matches `3.2a`), and `row(L, "PW19")` is `None`;
  - `row(L, "PW19")` is `Some`, its Result starts with `not run: panes measured on tmux ` and has text after it, and `row(P, "PW19")` is `None`.

  Each assert message names the file and the form that is missing.
  Check: `cargo test -p zygo-workspace --test slice_premise --locked pw18_record_is_in_the_premises_document` fails, because no record exists.

**B. The measurement test**

- [x] 3. In the same file add `#[cfg(target_os = "linux")] #[test] #[ignore = "measurement: needs a systemd user manager and tmux; run one time by hand"] fn pw18_a_server_started_through_systemd_run_is_in_the_slice()`. Put `#[cfg(target_os = "linux")]` on each helper that only this test uses. The test does this, in order:
  1. **Probes.** tmux: `zygo_workspace::mux::testing::require_tmux()` (the first `tmux` on `PATH`, 3.2 or later). `systemd-run` and `systemctl`: the first file with each name in the absolute entries of `PATH`. `systemctl --user is-system-running` must print `running` or `degraded`. When a probe fails, the test panics with `pw18: cannot run: <reason>` and writes no file. The systemd version is the second word of the first line of `systemd-run --version`; the tmux version is the second word of `tmux -V`.
  2. **Private names.** A folder from `tempfile::Builder::new().prefix("zygo-pw18-").tempdir_in("/tmp")` (mode 0700; each socket path is 100 bytes at most). The slice is `zygopw18t<process id of the test>.slice` (no `-`, so it has no parent slice). The session name is `zp18`. A guard value with `Drop` runs, for each socket that the test used, `<tmux> -S <socket> kill-server`, and then `systemctl --user stop <slice>`. The test uses no other socket and no other unit.
  3. **Candidates**, in this order. Candidate 1 is the form of WS§6.3 item 6: `--user --scope --quiet --expand-environment=no --slice=<slice> --`. Candidate 2 has no `--quiet`: `--user --scope --expand-environment=no --slice=<slice> --`. No candidate omits `--expand-environment=no` (WS§6.3 item 6 says that it is necessary).
  4. **The call**, for one candidate, with a socket of its own (`<folder>/s1`, `<folder>/s2`): the program `systemd-run`, the candidate arguments, then `<tmux> -S <socket> -f /dev/null new-session -d -P -F '#{window_index}' -s zp18 -x 80 -y 24 -- sh -c 'echo "$1" >"$2"; exec sleep 600' sh '${ZYGO_PW18_PROBE}' <folder>/argv<n>`. Each item is one argument of `std::process::Command`; no shell joins them. The environment is that of the test with `TMUX` and `TMUX_PANE` removed and `ZYGO_PW18_PROBE=expanded` added. `-f /dev/null` is the one difference from the call of zygo: it keeps the user's tmux config out. Measure the time of `.output()` with `Instant`.
  5. **The sub-checks** of one candidate (`c` is 1 or 2):
     - `18.c.1` exit code 0 and stdout exactly `0\n`; record the number of stderr lines (this is the measure of `--quiet`).
     - `18.c.2` the server: the first line of `<tmux> -S <socket> list-sessions -F '#{pid}'`; its cgroup file has the slice part.
     - `18.c.3` the first pane: `<tmux> -S <socket> display-message -p -t '=zp18:0.0' '#{pane_pid}'`; in the slice.
     - `18.c.4` a pane of a later client: `<tmux> -S <socket> -f /dev/null new-window -d -P -F '#{pane_pid}' -t '=zp18:' -- sleep 600`, started directly, not through `systemd-run`; the printed process id is in the slice.
     - `18.c.5` the file `<folder>/argv<n>` holds exactly `${ZYGO_PW18_PROBE}` and a line feed (poll each 50 ms, 5 s at most): `systemd-run` did not expand the argument.
     - `18.c.6` the measured time is below `zygo_workspace::mux::BOUND`.

     A candidate **holds** when `18.c.1`, `18.c.2` and `18.c.3` pass. The test stops at the first candidate that holds and kills each server before the next candidate.
  6. **A second tmux (PW19).** When the variable `ZYGO_PW18_TMUX` names a tmux program and a candidate holds, the test makes the call and the sub-checks again with that program (through `zygo_workspace::mux::testing::require_tmux_at`), the chosen candidate and the socket `<folder>/s3`.
  7. **Cleanup check.** Drop the guard, then read `systemctl --user is-active <slice>`: the output must not be `active`. Each `list-sessions` on a used socket must fail (no server).
  8. **The file.** Write `repo().join("fixtures/tmux/pw18.txt")`:

     ```
     pw18: crates/zygo-workspace/tests/slice_premise.rs pw18_a_server_started_through_systemd_run_is_in_the_slice
     systemd: <version>
     form: <systemd-run> <the arguments of the candidate that holds, with <slice> for the slice name>
     tmux <version>
     18.<c>.1 <ok|FAIL> <candidate arguments>: exit <n>; stdout "<text>"; stderr lines: <n>
     18.<c>.2 <ok|FAIL> server in the slice: <yes|no>; <cgroup line>
     18.<c>.3 <ok|FAIL> first pane in the slice: <yes|no>; <cgroup line>
     18.<c>.4 <ok|FAIL> pane of a later client in the slice: <yes|no>; <cgroup line>
     18.<c>.5 <ok|FAIL> the argument ${ZYGO_PW18_PROBE} reached the pane unchanged: <yes|no>
     18.<c>.6 <ok|FAIL> the call took <n> ms; bound 2000 ms
     cleanup: servers stopped: <yes|no>; slice active after the run: <yes|no>
     ```

     The six lines are there for each candidate that was tried. A second block `tmux <version>` with its six lines follows for the second tmux. When no candidate holds, the form line is `form: none`. Scrub rule for each line that the test writes: the slice name becomes `SLICE`, the folder path becomes `DIR`, and in a cgroup line each run of digits becomes `N`. A sub-check that could not run (for example no server) is `FAIL` with the error text, scrubbed the same way.
  9. **The result of the test.** It passes when the file was written and the cleanup check passed. `form: none` and a `FAIL` line are data, not a test failure. The test also prints the file to stderr.

  Check: `cargo test -p zygo-workspace --test slice_premise --locked` compiles, shows the test as ignored and starts no process for it.

**C. The measurement (one time, on this machine)**

- [x] 4. Probe the machine: `systemctl --user is-system-running` (`running` or `degraded` is good), `command -v systemd-run`, `tmux -V` (3.2 or later). Look for a tmux 3.2 or 3.2a program on the machine (the Method line "tmux premises (node P1)" of `docs/premises.md` says that one was built for node P1); do not build one for this node. When a probe fails, do step 9 in place of steps 5 to 8.
- [x] 5. Run `cargo test -p zygo-workspace --test slice_premise --locked -- --ignored`, with `ZYGO_PW18_TMUX=<path>` when step 4 found a tmux 3.2 program. Check: the test passes; `fixtures/tmux/pw18.txt` exists; `tmux ls` of the user's own server (when one runs) shows no session `zp18`; `systemctl --user list-units 'zygopw18t*'` shows no active unit. When the test panics with `pw18: cannot run:`, do step 9. Run it one time; do not run it again to get another result.
- [x] 6. Read the file and take the one outcome that applies. Use the block of the first tmux and the lines of the candidate in the form line.
  - **Outcome 1, the form holds:** the form line is the list of WS§6.3 item 6 and the lines `18.1.1` to `18.1.6` are all `ok`. Write the Results row with `verified` (step 7). Change no spec text.
  - **Outcome 2, another form holds:** the form line is candidate 2 and the lines `18.2.1` to `18.2.6` are all `ok`. Write the Results row with `verified` and that form (step 7). Then change the spec `docs/specs/2026-12-01-workspace-slice-design.md`: the code block of WS§6.3 item 6 and the recorded list in WS§13 item 9 get the form of the file, and the change log gets one line: `- <date>, WS§6.3 item 6 and WS§13 item 9 (node WS-3, premise PW18): the wrapper is <form>; the text had --quiet, and the measurement (fixtures/tmux/pw18.txt) showed that <what line 18.1.1 shows>.` Change no other spec text.
  - **Outcome 3, no form holds:** the form line is `form: none`. Write the Results row with `failed` (step 7). Change no spec text. Report the outcome to the lead with the path `fixtures/tmux/pw18.txt`: the graph changes of the Premises line (WS-5 and WS-6 become `DROPPED(PW18 failed)`, the Depends cell of FM-22, the backlog rows) are the lead's work, not the implementer's. Do not change `graph.md`, `backlog.md` or `history.md`.
  - **A result that the contract does not name:** a candidate holds, but its line `.4`, `.5` or `.6` is `FAIL` in the block of the first tmux (the later pane is outside the slice, the argument was expanded, or the call was over the bound). The Premises line gives no action for it. Write no row, keep the file, and report it to the lead with the lines. Stop there.
- [x] 7. Write the record of a measured outcome.
  - In `docs/premises.md`, add one row after the last row of the Results table (row `ST4`):
    `| PW18 | A tmux server that systemd-run starts with the form of WS§6.3 item 6 and tmux -S is in the slice, and so are its first pane and a pane that a later client makes; the call gives the stdout of tmux and returns inside the tmux bound (workspace slice WS§11 PW18) | tmux | <tmux version of the first block> | <date of the run> | <verified or failed> | `fixtures/tmux/pw18.txt`: Linux, systemd <version>; test pw18_a_server_started_through_systemd_run_is_in_the_slice of crates/zygo-workspace/tests/slice_premise.rs, run one time on a private socket and a slice of its own. Form: <the form line, or "none: " and the FAIL lines in short>. Server, first pane and later pane in the slice: <yes or no for each>; stdout of new-session -d -P: <text>; stderr lines: <n>; the argument with ${NAME} unchanged: <yes or no>; time of the call: <n> ms (bound 2000 ms). PW19: panes measured on tmux <each measured version, joined by ", ", a version that starts with 3.2 first>; <for a 3.2 block whose line .3 or .4 is FAIL: "on tmux <version> the pane was outside the cgroup of the server; the check of WS§6.3 item 7 refuses that start"> |`
    The Evidence cell holds one code span, the fixture path, and no `|`.
  - Add one line at the end of `## Method` of `docs/premises.md`: `- Workspace slice premises (node WS-3; spec WS§11): PW18 and PW19 come from the test with #[ignore] of crates/zygo-workspace/tests/slice_premise.rs, run one time by hand on Linux with a systemd user manager. It uses a tmux server of its own (-S <socket in a private folder>, -f /dev/null) and a slice with a name of its own, and stops both. CI does not run it.`
  - PW19, when no block has a version that starts with `3.2`: add to the Results table of `docs/live-checks.md`, after the last row (`FX-33`): `| PW19 | With tmux 3.2, a pane is a child of the server and stays in the cgroup of the server (workspace slice WS§11 PW19) | tmux | — | — | not run: panes measured on tmux <each measured version> | No tmux 3.2 program on the machine of the run. The check of WS§6.3 item 7 reads the first pane at each start, so a pane outside the slice refuses the start on that version. To run: the PW18 test with ZYGO_PW18_TMUX=<a tmux 3.2 program> |`. When a block has such a version, add no row there.
- [x] 8. Check: `sh scripts/check-premises.sh` gives exit 0 and its last line names `PW18`; `cargo test -p zygo-workspace --test slice_premise --locked pw18_record_is_in_the_premises_document` passes.
- [ ] 9. **The measurement cannot run on this machine** (decision D11). Write no file `fixtures/tmux/pw18.txt` and no row in `docs/premises.md`. Add two rows after the last row of the Results table of `docs/live-checks.md`:
  - `| PW18 | A tmux server that systemd-run starts with the form of WS§6.3 item 6 is in the slice, with each pane (workspace slice WS§11 PW18) | tmux | — | — | not run: <the reason of the probe, for example "no systemd user manager on the machine of the executor"> | default applied: node WS-5 builds the form of WS§6.3 item 6 as written, because the check of WS§6.3 item 7 refuses each start that is outside the slice (decision D11). To run: cargo test -p zygo-workspace --test slice_premise --locked -- --ignored, on Linux with a systemd user manager and tmux 3.2 or later |`
  - `| PW19 | With tmux 3.2, a pane is a child of the server and stays in the cgroup of the server (workspace slice WS§11 PW19) | tmux | — | — | not run: panes measured on tmux none | The PW18 test did not run. The check of WS§6.3 item 7 reads the first pane at each start |`

  Check: as step 8, but the last line of `check-premises.sh` does not name `PW18`.

**D. The acceptance script and the last checks**

- [x] 10. Create `scripts/accept/WS-3.sh` (the folder is new):

  ```sh
  #!/bin/sh
  # Acceptance of node WS-3 (docs/work/phase5/nodes/WS-3.md): the CI test of the PW18 record, then the premise check.
  set -eu
  cd "$(dirname "$0")/../.."
  cargo test -p zygo-workspace --test slice_premise --locked
  sh scripts/check-premises.sh
  ```

  Check: `sh scripts/accept/WS-3.sh` gives exit 0; its cargo output shows `pw18_record_is_in_the_premises_document ... ok` and `pw18_a_server_started_through_systemd_run_is_in_the_slice ... ignored`.
- [x] 11. Run `python3 -m unittest discover -s scripts/ci -p '*_test.py'`. The new test target reads `docs/premises.md`, `docs/live-checks.md` and `fixtures/tmux/pw18.txt` from the repository root, and `test_table_covers_every_outside_read` (`scripts/ci/scope_test.py:1043`) fails for each such read that `ALONE_READS` of `scripts/ci/scope.py` does not give to `zygo-workspace`. The correction is in `scripts/ci/scope.py:162` and `:164` (add `"zygo-workspace"` to the two doc entries) and one new entry `("fixtures/tmux/pw18.txt", ("zygo-workspace",))` (only when the file exists; not `fixtures/tmux`, because `scope_test.py:2111` needs that folder to have no crate). `scripts/ci/scope.py` is not in the **Files:** line of this node. Report the failure text to the lead, and make this change only after the lead has added the file to the **Files:** line. Do not build the paths from parts to hide the reads from the scan. Check: the command has zero failures.
- [x] 12. `cargo fmt --all --check` → exit 0.
- [x] 13. `sh scripts/accept/WS-3.sh` → exit 0.
- [x] 14. `cargo test -p zygo-scan --test forbidden_content` → zero failures. When it names a line of `fixtures/tmux/pw18.txt`, correct the scrub rule of step 3.8 in the test and the same text in the file by hand; do not run the measurement again.
- [x] 15. Commit, then `sh scripts/check-test-edits.sh 0d3c299d98292d1eab019e25bcbc4c4a1f316400 docs/work/phase5/nodes/WS-3.md` → exit 0. When it prints an offence line, add a section `## Test logic edits` above `## Plan` in this file with that line as one list item and its reason (the pattern is `docs/work/phase5/nodes/WS-1.md:10-14`), commit, and run it again.
- [x] 16. Report to the lead: the outcome (1, 2, 3, the result with no name, or not run), the form line, the tmux and systemd versions, the PW19 record, and the answer to step 11. The pull request body of this node holds `Refs #28` and no closing keyword (graph, global constraints for `WS`).
