# SL-4 — Premise SL-PS2: the HUD changes between one row and two rows from one refresh to the next

**Spec:** status-line-design SL§11 (SL-PS2: how it is checked, "If true", "If false"), SL§6.2 (the output rule), SL§6.9 (Claude Code: the refresh interval); acceptance item 7; roadmap row P5-2
**Files:** `scripts/premises/live-hud.sh`, `docs/premises.md`, `docs/live-checks.md`, `crates/zygo-hooks/src/statusline/data.rs`, `crates/zygo-hooks/src/statusline/render.rs`, `crates/zygo-hooks/tests/statusline_data.rs`
**Consumes:** `HudData.test_line2` (SL-2), `render` (SL-3), `settings` (SL-3)
**Produces:** the test seam `ZYGO_TEST_LINE2_EVERY` (feature `test-hooks`; a whole number `n` ≥ 2: `ZYGO_TEST_LINE2` gives content only on each `n`-th run of the hook in one session directory; the count is a file of the session directory), the part `SL-PS2` of `scripts/premises/live-hud.sh` (its line `LIVE SL-PS2 verified|failed (agent <version>): <text>`, and its case in `--selfcheck`), the SL-PS2 result as one row of `docs/premises.md` or one row of the Results table of `docs/live-checks.md`; only with the outcome "false": `zygo_hooks::statusline::render::HudData.line2_latched: bool` (true from the first run of the session in which line 2 had content; stored as the field `line2` of `statusline.json`; the render then prints `\n` and the head of line 2 when line 2 has no content)
**Acceptance:** `sh scripts/premises/live-hud.sh --selfcheck` → status 0, with the SL-PS2 case of the analyzer in the output (one sample with the row change shown correctly, one with a lost or doubled row); and in the CI jobs `test` and `premises` of the node's pull request: the `zygo-hooks` test `ps2_seam_gives_content_on_each_nth_run` passes, with the outcome "false" also `ps2_latch_keeps_two_rows_after_the_first_content` and `ps2_latch_is_one_field_of_the_cache`, and `sh scripts/check-premises.sh` gives status 0
**Premises:** SL-PS2, by `sh scripts/premises/live-hud.sh --zygo <a build with --features test-hooks>` on the pinned Claude Code with `ZYGO_TEST_LINE2_EVERY=2`: true (each refresh shows the rows that the hook printed, with no row left from the refresh before) → SL§6.2 stays as SL-2 built it, and `docs/premises.md` gets the row `verified` with the agent version and the capture; false → the node builds the latch of SL§11 (from the first content until the session ends the hook prints line 2 on each run; with no content it prints the head only; the flag is one field of `statusline.json`), `docs/premises.md` gets the row `failed`, and the node changes the SL§6.2 text of the acceptance tests of SL-2 that the latch changes (only the cases with content in an earlier run); the executor cannot run the live part (no pinned Claude Code on `PATH`, no stored login, no tmux) → the default is SL§6.2 as written, no latch, no row in `docs/premises.md`, and one row `SL-PS2` in the Results table of `docs/live-checks.md` with `not run: <reason>` and the command. The id `PS1` is in use in `docs/premises.md` (line 94) for another premise, so the premises of this spec have the row ids `SL-PS1`, `SL-PS2` and `SL-PS3` in `docs/premises.md` and in `docs/live-checks.md`: the row id of this node is `SL-PS2` (the change-log line of 2026-12-01 of the status line spec; lead decision D10); `sh scripts/check-premises.sh` refuses that id form → the row id is `PSL2`. The live script sets `[statusline] style = "verbose"` for its PH2 part (`scripts/premises/live-hud.sh:434`, `:694`): the node changes that part to give two rows with `ZYGO_TEST_LINE2`, and the PH2 text of the script names line 2.

## Plan
Parent: 4feef83252696e1591eec649078b0560d9f90bc5

Plan: `SL-4-plan.md` (steps 0-10, 2.F only on the outcome "false", RP1-RP3), with D67 (a)-(o). The Parent is `git merge-base HEAD phase-5` at the start of execution (D67 o; the plan named `ad85508d`). The live run is the form `live-hud.sh --zygo <test-hooks build> --only SL-PS2` (D67 e): mock upstream, temporary `HOME`, stub key, one run. The row id is `SL-PS2` (D67 b, k): `scripts/check-premises.sh:190-192` accepts it; `PS1` is at `docs/premises.md:97`.

## Revert proofs

1. RP1, D67 a: `nth_run` gave the text when `k % every == 1`. `cargo test -p zygo-hooks --locked --test statusline_data ps2_`: FAILED at the assert `two` (left `[Some, None, Some, None]`). Restored with `git checkout`; `git diff --exit-code` 0.
2. RP2, D67 a: `nth_run` wrote no count file. The same command: FAILED at the assert `two` (left `[None, None, None, None]`). Restored; `git diff --exit-code` 0.
3. RP3, D67 c: `cmd_ps2` without the `lost` and `left` branches. `sh scripts/premises/live-hud.sh --selfcheck`: `AssertionError: ('S8 SL-PS2 lost row', 'shown', 'lost')`. Restored; `git diff --exit-code` 0.

The proofs ran after the work was committed (`83cb4dc6`, `7fc14610`).

## Report

- **Parent:** `4feef83252696e1591eec649078b0560d9f90bc5` (the merge base at the start; the plan named `ad85508d`).
- **Failing first:** step 1 compile red (E0432: `line2_seam`, `LINE2_RUNS_FILE` unresolved). The selfcheck cases S8 had no own red run (C6 runs one time; RP3 shows that they fail on a wrong analyzer).
- **Live run (step 9):** `sh scripts/premises/live-hud.sh --zygo <target-SL-4>/debug/zygo --only SL-PS2`, one run, Claude Code 2.1.334, tmux 3.8, Linux, mock upstream, temporary `HOME`, stub key; no credential of the owner. Line: `LIVE SL-PS2 verified (agent 2.1.334): 84 stable samples in 30 s (43 with one row, 41 with two), refreshInterval 2 s, line 2 on each 2nd run: each refresh shows the rows the hook printed (tmux 3.8; mock upstream)`. Class `shown`, outcome "true": SL§6.2 stays as SL-2 built it, no latch (plan step 2.F not built; C9, C10 not run). Record: row `SL-PS2` `verified` in `docs/premises.md`, fixture `fixtures/claude-code/hud/p-hud-1-sl-ps2.json` (144 samples; no credential-shaped string, no local path). No other `p-hud-1-*` fixture changed.
- **Premises:** P6 fails in the line number only (`PS1` is at `docs/premises.md:97`). P7 fails: `check-premises.sh` accepts `SL-PS2` (C7 lists it), so the row id is `SL-PS2` (D67 b, k).
- **Files outside the Files line:** `fixtures/claude-code/hud/p-hud-1-sl-ps2.json` (D67 e).
- **Goldens, conformance:** no change.

## Test runs

Own target directory `/home/kagemartin/.cache/zygo-test-tmp/target-SL-4` (cold build first: `cargo build --tests --locked -p zygo-hooks`, not a test run; `cargo build -p zygo --features test-hooks --locked` for the live run, 18.2 s).

| Id | Command | Result | Wall time | Longest single test |
|---|---|---|---|---|
| C1 red | `cargo test -p zygo-hooks --locked --test statusline_data ps2_` | compile error E0432 (red) | 3.8 s | — |
| C1 green | the same | 1 passed, 43 filtered out | 7.4 s | `ps2_seam_gives_content_on_each_nth_run` 3.29 s (run time of the binary; 0.07 s for the whole file in C3) |
| C2 | `cargo test -p zygo-hooks --locked --lib statusline::data::` | 10 passed, 26 filtered out | 1.2 s | < 0.01 s |
| C3 | `cargo test -p zygo-hooks --locked --test statusline_data` | 11 passed (the new test among them), 33 ignored | 0.3 s | whole file 0.07 s |
| C3 (aborted) | the same with `-- --report-time -Z unstable-options` | 0 tests: the test harness refuses `-Z` on stable | 0.2 s | — |
| C4 | `cargo check -p zygo-hooks --locked` (a check) | ok, no warning | 31.7 s | — |
| C5 | `cargo fmt --all --check` (a check) | exit 0 | 4.2 s | — |
| C6 | `sh scripts/premises/live-hud.sh --selfcheck` | `live-hud selfcheck: ok (22)` (17 old, 5 S8 SL-PS2), exit 0 | 0.8 s | — |
| Live | `sh scripts/premises/live-hud.sh --zygo <target-SL-4>/debug/zygo --only SL-PS2` (one run) | `LIVE SL-PS2 verified`; class `shown`; outcome "true"; exit 0 | 32.7 s | — |
| C7 | `sh scripts/check-premises.sh` | ok (SL-PS2 in the list), exit 0 | 1.2 s | — |
| RP1 | C1 | FAILED as expected | 1.9 s | — |
| RP2 | C1 | FAILED as expected | 1.5 s | — |
| RP3 | C6 | AssertionError as expected | 0.6 s | — |
| C8 | `sh scripts/check-test-edits.sh 4feef83252696e1591eec649078b0560d9f90bc5 docs/work/phase5/nodes/SL-4.md` (run 1) | `ok (391 units)`, exit 0; no second run | 8.3 s | — |

Test time (C1, C2, C3, C6, the live run, C7, the proofs): about 52 s. No single test over 10 s.

Review round 1 (M1, M2, L1-L5). M1: a stable sample with no status line after the first logo line is `lost`; only one-row and two-row samples are seen counts. M2: the fixture holds every stable sample, `seen_counts` and `max_count`. L1: a blank row below the logo line is `lost` or `left`. L3: "not observed" prints `LIVE SL-PS2 not-run`. L4: the `collect` doc names the run count write. L5: `sweep_tmp` also removes old `statusline.line2-runs.*.tmp` files; the ignored timing test `h14_24_old_temp_files_are_removed_after_a_write` gets that file (it does not run here). Code commit before the runs.

| Command | Result | Wall time |
|---|---|---|
| C6 `sh scripts/premises/live-hud.sh --selfcheck` | `live-hud selfcheck: ok (25)` (3 new S8 cases: no status line on odd counts, blank row left behind, misplaced row), exit 0 | 0.9 s |
| Proof: the M1 change undone (no `none` → `lost`, `none` samples seen); C6 | `AssertionError: ('S8 SL-PS2 no status line on odd counts', 'none', 'lost')`; restored with `git checkout`, `git diff --exit-code` 0 | 0.8 s |
| C1 `cargo test -p zygo-hooks --locked --test statusline_data` | 11 passed, 33 ignored | 2.5 s (whole file 0.17 s) |
| `cargo build -p zygo --features test-hooks --locked` (a build) | ok | 2.6 s |
| Live, one more run: `sh scripts/premises/live-hud.sh --zygo <target-SL-4>/debug/zygo --only SL-PS2` | `LIVE SL-PS2 verified (agent 2.1.334)`; class `shown`; 149 samples, 88 stable (48 one row, 40 two rows), seen counts 1-15, highest count 16; outcome "true"; exit 0. The fixture has no credential-shaped string and no local path; the `SL-PS2` row has the new numbers | 32.7 s |
| C7 `sh scripts/check-premises.sh` | ok (SL-PS2 in the list), exit 0 | 0.9 s |
| `cargo fmt --all --check` | exit 0 | 3.7 s |
| `sh scripts/check-test-edits.sh 4feef83252696e1591eec649078b0560d9f90bc5 docs/work/phase5/nodes/SL-4.md` (run 1; the `literals` entry was extended before it for L5) | `ok (391 units)`, exit 0; no second run | 4.4 s |

Round 1 test time: about 40 s. No single test over 10 s.

## Test logic edits

- literals crates/zygo-hooks/tests/statusline_data.rs: +"" x1, +"0" x1, +"1" x1, +"2" x1, +"3" x1, +"4" x2, +"ZYGO_TEST_LINE2" x1, +"ZYGO_TEST_LINE2_EVERY" x1, +"plan x" x4, +"statusline.line2-runs.7.tmp" x1, +"x" x1, +"{bad}" x2, +0 x2, +120 x1, +4 x1, +6 x1 — SL-4 seam test ps2_seam_gives_content_on_each_nth_run (SL§11 SL-PS2, D67 a); review round 1 L5: the SL-PS2 temp file in h14_24_old_temp_files_are_removed_after_a_write
- fixture fixtures/claude-code/hud/p-hud-1-sl-ps2.json — SL-PS2 live record (SL§11; D67 e)
