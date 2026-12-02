# WS-5 — A workspace with a slice: its own socket, the checks before a write, and the server start through `systemd-run`

**Spec:** docs/specs/2026-12-01-workspace-slice-design.md WS§6.3 ("The state": the step 8 write; "The server" items 1 to 6, 9, 10; "Nested slices"), WS§6.2 (the `slice` part of the two lines), WS§6.4 (rows 2 to 4), WS§6.5 (normal path; failure partway: `systemd-run`; each other entry; hostile input 1, 2, 4, 5), WS§8 (item 4), WS§9 (rows 7 and 8), WS§10 (items 3 and 4), WS§12 (rows "W§8.1 steps 5 to 9, step 13": the checks before a write, the stored `slice`, the own socket, the wrapper; "AU62"), WS§14 (risks 1, 2, 4), WS-G3, WS-C1, WS-C2, WS-C4, WS-D7, WS-D8, WS-D10; acceptance items 9, 11, 12, 13, 14, 15 (the tmux arguments), 17; roadmap row P5-43
**Files:** `crates/zygo-workspace/src/up.rs`, `crates/zygo-workspace/src/mux/tmux.rs`, `crates/zygo-workspace/tests/up_slice.rs` (new), `crates/zygo-workspace/tests/up.rs`, `crates/zygo-workspace/tests/up_all.rs`, `crates/zygo-workspace/tests/up_definition.rs`, `crates/zygo-workspace/tests/down.rs`, `crates/zygo-workspace/tests/mail_lifecycle.rs`, `crates/zygo-workspace/tests/mux.rs`, `crates/zygo/src/cmd/up.rs`, `docs/specs/2026-11-20-workspaces-design.md`
**Consumes:** `Loadout.slice` (WS-4), `valid_slice` (WS-4), `SLICE_RULE` (WS-4), `Plan.slice` (WS-4), `Workspace.slice` (WS-4), `loadout_line` (WS-2), `PW18_FORM` (WS-3)
**Produces:** `zygo_workspace::up::UpOpts.runtime_dir: Option<PathBuf>`, `zygo_workspace::up::UpOpts.systemd_run: Option<PathBuf>`, `zygo_workspace::up::UpOpts.proc_dir: Option<PathBuf>` (`None`: `/proc`; WS-5 adds the field and reads nothing from it), `zygo_workspace::mux::tmux::Tmux::with_start_wrapper(self, wrapper: Vec<OsString>) -> Tmux` (only `new_session` uses the list; `TMUX` and `TMUX_PANE` are not in the environment of that call), `zygo::cmd::up::find_systemd_run() -> Option<PathBuf>` (the first `systemd-run` in the absolute entries of `PATH`; `None` with no search when the platform is not Linux)
**Acceptance:** `cargo test -p zygo-workspace -p zygo --locked` → zero failures in the two crates, and at least 12 tests named `slice_start_…` run in the target `up_slice` (0 tests is a fail), with a script as `systemd-run` and a script as the tmux program and no `PrivateServer` (WS§10): the recorded argument list and environment of item 9, and the state after it; each refusal of item 11 with its exit code, its line, the state file as before and no `--reset drops` line; the failing `systemd-run` script of item 11; the restore of item 12; the two `--reset` cases of item 13 with the undo; the stored bad value of item 14; an own socket path longer than 100 bytes; the two loadout lines with `, slice <slice>`; the whole `zygo-workspace` suite passes with no change of a tmux argument for a workspace with no slice (item 15); one test or more named `systemd_run_…` runs and passes for `find_systemd_run`
**Premises:** the PW18 record of WS-3: a Results row `verified` → the wrapper is the `form:` list of `fixtures/tmux/pw18.txt` (the list of WS§6.3 item 6, or the form that the measurement proved); the row `PW18` of `docs/live-checks.md` with `not run:` → the wrapper is the list of WS§6.3 item 6 as written; a Results row `failed` → the state of this node is `DROPPED(PW18 failed)` with the evidence `fixtures/tmux/pw18.txt` (set at the close of WS-3), and no part of the node is built

## Plan

Parent: 3d932cc182c5d6b0ab3df36f2c96161c19d7f6c8

- Plan: `WS-5-plan.md` (15 steps), with lead decision D62 (items (a)-(w)); D62 overrides the plan where they differ.
- Code: `UpOpts` gets `runtime_dir`, `systemd_run`, `proc_dir`; the internal `Plan` of `up` gets `slice`; the checks before a write run directly after `check_plan`; step 8 writes the own socket and `slice`, and the undo puts both back; step 9 starts the server through the `systemd-run` wrapper (`Tmux::with_start_wrapper`); the binary finds `systemd-run` (`find_systemd_run`).
- Tests: the new target `crates/zygo-workspace/tests/up_slice.rs` (`slice_start_…`, tmux and `systemd-run` stand-in scripts, not ignored, D62 (r)) and the new module `systemd_run_tests` in `crates/zygo/src/cmd/up.rs`.
- The `forbidden_content` scan is not run in this node (D62 (s)).
- Record: the node adds a new test module, `#[cfg(test)] mod systemd_run_tests` of `crates/zygo/src/cmd/up.rs` (4 tests: `systemd_run_is_found_in_an_absolute_path_entry`, `systemd_run_skips_relative_path_entries`, `systemd_run_none_when_no_entry_has_it`, `runtime_dir_is_xdg_runtime_dir_as_given`). It does not exist at the parent, so it is not a unit of the test-edit check (EN-3 precedent); the record is here.
- Red run (step 4, one time): `cmd::up::systemd_run_tests` 2 passed, 2 failed (`systemd_run_is_found_in_an_absolute_path_entry`, `runtime_dir_is_xdg_runtime_dir_as_given`); cargo stopped after that failed target, so the `up_slice` target did not run in the red run.
- Green run (step 10): `systemd_run_tests` 4 passed; `up_slice` 24 passed, 2 failed (two test defects: the second `up` kept `--loadout team` and printed the `--loadout` ignored line); after the fix, those 2 tests by name: 2 passed. 26 `slice_start_` tests in `up_slice`, none ignored.
- Changed test files (step 11): `down` 2 passed, 47 ignored; `mail_lifecycle` 17 passed, 8 ignored; `mux` 21 passed, 37 ignored; `up` 23 passed, 82 ignored; `up_all` 0 passed, 7 ignored; `up_definition` 50 passed; 0 failed.

- Test-edit check (step 15, one run): `sh scripts/check-test-edits.sh 3d932cc182c5d6b0ab3df36f2c96161c19d7f6c8 docs/work/phase5/nodes/WS-5.md`: `check-test-edits: ok (387 units)`, exit 0. Not run again after review round 1: the round changes only `up_slice.rs` (not at the parent) and the new module `systemd_run_tests`.
- Review round 1:
  - M1: `find_in(path, cwd)` takes the current folder; `find_systemd_run` passes `std::env::current_dir()`. `systemd_run_skips_relative_path_entries` passes the folder that holds the stand-in `systemd-run` as the current folder, with the entries `.` and `""`. Proof: with the `absolute_entries` filter removed, the test FAILED (the entry `.` found the stand-in); 0 passed, 1 failed. The edit was undone.
  - M2: the tmux stand-in writes its environment on `new-session`; `slice_start_no_slice_has_no_wrapper` puts `TMUX` and `TMUX_PANE` in `vars` and finds both in that environment. Proof: with the `wrapped &&` condition removed from `Tmux::new_session`, the test FAILED (no `TMUX`); 0 passed, 1 failed. Restored with `git checkout`.
  - L1: `/// The plan-time checks of D31.` is above `fn check_plan` again.
  - Final run, one piece: `cargo test -p zygo-workspace -p zygo --locked --no-fail-fast --lib --test up_slice -- slice_start_ systemd_run_`: `zygo` lib 4 passed (`systemd_run_tests`); `zygo-workspace` lib 0 tests; `up_slice` 26 passed (26 `slice_start_` tests; M2 changed an existing test, so no test was added); 0 failed, 0 ignored.

## Test logic edits

None.

## Revert proofs

Each a scratch edit of `crates/zygo-workspace/src/up.rs`, undone with `git checkout` before the next:
- RP1 (no `--expand-environment=no` in `start_wrapper`): `slice_start_goes_through_systemd_run_with_the_recorded_arguments` fails; 0 passed, 1 failed.
- RP2 (the undo of before WS-5: clear `tmux_socket` only when the write set it from none; no `slice` restore): `slice_start_reset_to_a_slice_replaces_the_saved_socket_and_the_undo_puts_it_back` fails (the own socket stays in place of the saved socket); 0 passed, 1 failed.
- RP3 (the `slice_checks` call moved after the bad-file rename and the `--reset drops` lines): `slice_start_refusal_keeps_a_bad_state_file_and_prints_no_reset_drops` fails (the bad file was renamed); 0 passed, 1 failed.
