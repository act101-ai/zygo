# CI-5 — `ci.yml` from the plan: triggers, `scope` outputs, one cargo call for each crate, result lists; the diff mode goes away; `CLAUDE.md` CI text; local tests only

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§6.1 (the diff-base logic, the paths filters and `fetch-depth: 0` go away), C§6.2 (units; `scope-test` stays), C§6.4 (`SCAN_CRATE` and its branch in `select()` go away), C§6.6 (the `scope` job, the `test` job, the `premises` job; one call for each crate, R1), C§6.7 (D8: `workflow_call`, the concurrency group, the comments; D11: no paths filters), C§7.6 (the line in the job summary of a failed leg), C§9 (rows `.github/workflows/ci.yml`, `scripts/ci/scope.py`, `scripts/ci/scope_test.py`, `CLAUDE.md` line 14), C§10 (sixth item), C§11.1 (`SCAN_CRATE`; `paths:`)
**Files:** `.github/workflows/ci.yml`, `scripts/ci/scope.py`, `scripts/ci/scope_test.py`, `scripts/ci/workflow_test.py`, `CLAUDE.md`
**Consumes:** `scope.py plan` (CI-3), `plan` (CI-3), `test_os` (CI-3), `premises_os` (CI-3), `prune_test.py` (CI-4)
**Produces:** `workflow_call` (trigger of `ci.yml`); `needs.scope.outputs.plan`, `needs.scope.outputs.test_os`, `needs.scope.outputs.premises_os` (outputs of the job `scope`); `result_list` (an artifact with the name `ci-result-test-<matrix value>-<run attempt>` or `ci-result-premises-<matrix value>-<run attempt>`, retention 1 day; one line `<system> <unit> <hash>`, with LF, for each unit that ran and passed in the leg); `CI_RESULT_LIST` (environment variable of each leg: the path of its result list, set for each step after the checkout); the job ids `scope`, `scope-test`, `test`, `premises`; `workflow_test.py` (the file `scripts/ci/workflow_test.py`, classes `Legs` and `Text`)
**Acceptance:** `python3 scripts/ci/workflow_test.py Legs.test_failed_crate_does_not_stop_the_next_crates Legs.test_install_step_runs_after_a_failed_test_step Legs.test_result_list_lines_have_three_fields_and_lf Legs.test_premises_line_needs_each_step_before_it Text.test_no_paths_filter Text.test_triggers Text.test_concurrency_group Text.test_matrix_jobs_skip_an_empty_list Text.test_artifact_names_and_retention Text.test_failed_leg_summary_line Text.test_scope_test_runs_each_test_file Text.test_no_write_permission_in_the_legs` → exit 0, `Ran 12 tests`, `OK`; `python3 -m unittest discover -s scripts/ci -p '*_test.py'` → exit 0; `grep -c "paths:" .github/workflows/ci.yml` → `0`; `git grep -n SCAN_CRATE -- scripts .github crates tools tests` → no output
**Premises:** This node starts no run and opens no carrier (D-22): no runner is necessary for its acceptance. The first run of this `ci.yml` is the full run of CI-8; a defect that only a runner shows is corrected there, in the Files of CI-8.

## Contract detail

This section is part of the contract.

Interfaces as they exist now (`.github/workflows/ci.yml` at `origin/main` `158200fa`):

- Triggers with paths filters (lines 6-39); the concurrency group (line 44) and its comment (lines 40-42); `permissions: contents: read` (lines 46-47); the `scope` job (lines 55-115) with `fetch-depth: 0` (line 67) and the diff-base logic (lines 71-106); `scope-test` (lines 120-127); `test` (lines 128-159); `premises` (lines 164-192).
- The pins: `actions/checkout@11d5960a326750d5838078e36cf38b85af677262` and `Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0` in `ci.yml`; `actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02` (`release.yml:95`).

What this node does:

- Triggers: `push` to `main` and `pull_request` with no `paths`, and `workflow_call` (C§6.7). The concurrency group is `ci-${{ github.workflow }}-${{ github.event.pull_request.number || github.sha }}`. The comments at lines 2-5, 40-42 and 49-54 say what the workflow does now.
- `scope` job: a checkout with no `fetch-depth: 0`; one step that runs `python3 scripts/ci/scope.py plan` with `GH_TOKEN` from the workflow token and `CI_DEFAULT_BRANCH` from `github.event.repository.default_branch`, the two through `env` (the record read is one `git fetch`, C§6.6; no step prints the token); the outputs `plan`, `test_os` and `premises_os`.
- `test` job: the matrix is `fromJSON` of `test_os`, with `if: needs.scope.outputs.test_os != '[]'`; the plan comes in through `env`; the four steps of C§6.6. A failed leg puts one line in its job summary: use "Re-run all jobs" (C§7.6).
- `premises` job: the matrix is `fromJSON` of `premises_os`, with the same `if` form. Its steps and the comment above the job (lines 160-163) stay as `origin/main` has them at the start of this node (C§6.6: "The steps stay"; C§3). A different work item changes the premise suite; this node does not. The node adds only the step for the `premises` line and the upload step.
- Each leg writes its result list to the path in `CI_RESULT_LIST`. A later step of the leg can read this variable; live item 5 of CI-8 uses it, so that the item needs no change to `ci.yml`.
- `scope-test` job: its command becomes `python3 -m unittest discover -s scripts/ci -p '*_test.py'` (D-13; C§6.6). It keeps no `needs`.
- The diff mode goes away from `scope.py` (D-10; C§9): `SCAN_CRATE`, `select()`, `changed_files()`, the `<base-ref>` and `--files` arguments, and their tests in `scope_test.py`. The three `OutsideReads` tests and the class `C11` stay.
- `CLAUDE.md:14` says what CI runs now: each change starts the workflow, a docs-only change too; the hash of each unit decides what runs (C§6.7 D11). This node changes no other line of `CLAUDE.md`.
- The order of the crates in a leg is the order of the plan; a different order is the builder's choice if it builds less (C§10).
- No `record` job is in `ci.yml` after this node. CI-6 adds the job.

The tests of `scripts/ci/workflow_test.py` (D-13). The file ends with `unittest.main()`. It reads the inline scripts and the text from `ci.yml`, and it makes no request to the network:

- `Legs.test_failed_crate_does_not_stop_the_next_crates`: the script of the `Test` step runs with a stub `cargo` on the `PATH` and a plan of three crates; the second fails → three calls in the order of the plan, each `cargo test --locked --no-fail-fast -p <crate>`; the result list holds the first and the third crate; the step ends with a failure (C§6.6; C§7.4).
- `Legs.test_install_step_runs_after_a_failed_test_step`: the `if` of the `Install script` steps holds `!cancelled()` and the `install` key of the plan, and no `success()`; the script of the step adds the `install` line only after the install test passed (C§6.6 step 3).
- `Legs.test_result_list_lines_have_three_fields_and_lf`: each line that the scripts write is `<system> <unit> <hash>` with LF and no CR; the steps that write the list have `shell: bash` (C§6.6).
- `Legs.test_premises_line_needs_each_step_before_it`: the step that adds the `premises` line has no `always()` and no `!cancelled()` (C§6.6).
- `Text.test_no_paths_filter`, `Text.test_triggers`, `Text.test_concurrency_group`: C§6.7.
- `Text.test_matrix_jobs_skip_an_empty_list`: the `if` of `test` compares `test_os` with `'[]'`, and the `if` of `premises` compares `premises_os` with `'[]'` (C§6.6).
- `Text.test_artifact_names_and_retention`: the two artifact names, `if: always()`, `if-no-files-found: ignore`, retention 1 day (C§6.6 step 4).
- `Text.test_failed_leg_summary_line`: C§7.6.
- `Text.test_scope_test_runs_each_test_file`: the command of the `scope-test` job; the job has no `needs`.
- `Text.test_no_write_permission_in_the_legs`: `scope`, `scope-test`, `test` and `premises` have no `contents: write`, and each checkout has `persist-credentials: false` (C§6.6; C§7.27).

## Plan
