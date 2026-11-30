# CI-5 — `ci.yml` from the plan: triggers, `scope` outputs, one cargo call for each crate, result lists; the diff mode goes away; `CLAUDE.md` CI text

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§6.1 (the diff-base logic, the paths filters and `fetch-depth: 0` go away), C§6.2 (units; `scope-test` stays), C§6.4 (`SCAN_CRATE` and its branch in `select()` go away), C§6.6 (the `scope` job, the `test` job, the `premises` job; one call for each crate, R1; the time of one full run), C§6.7 (D8: `workflow_call`, the concurrency group, the comments; D11: no paths filters), C§7.6 (the line in the job summary of a failed leg), C§9 (rows `.github/workflows/ci.yml`, `scripts/ci/scope.py`, `scripts/ci/scope_test.py`, `CLAUDE.md` line 14), C§10 (sixth item), C§11.1 (`SCAN_CRATE`; `paths:`), C§11.2 item 6
**Files:** `.github/workflows/ci.yml`, `scripts/ci/scope.py`, `scripts/ci/scope_test.py`, `scripts/ci/workflow_test.py`, `CLAUDE.md`
**Consumes:** `scope.py plan` (CI-3), `plan` (CI-3), `test_os` (CI-3), `premises_os` (CI-3), `result.read_method` (CI-1)
**Produces:** `workflow_call` (trigger of `ci.yml`); `needs.scope.outputs.plan`, `needs.scope.outputs.test_os`, `needs.scope.outputs.premises_os` (outputs of the job `scope`); `result_list` (an artifact with the name `ci-result-test-<matrix value>-<run attempt>` or `ci-result-premises-<matrix value>-<run attempt>`, retention 1 day; one line `<system> <unit> <hash>` for each unit that ran and passed in the leg); the job ids `scope`, `scope-test`, `test`, `premises`
**Acceptance:** `python3 -m unittest discover -s scripts/ci -p '*_test.py'` → exit 0; `python3 scripts/ci/scope_test.py` → exit 0; `grep -c "paths:" .github/workflows/ci.yml` → `0`; `git grep -n SCAN_CRATE -- scripts .github crates tools tests` → no output; `grep -cE '^result\.(run_green|read_requests|full_run_before|full_run_after) = [a-z0-9-]+ \(.+\)$' docs/work/ci-cascade/nodes/CI-5.md` → `4`
**Premises:** The first run of the new `ci.yml` on the carrier (a `pull_request` event; each hash is new, because `ci.yml` is a mechanism input, C§7.20): `scope`, `scope-test` and each leg of the plan have the conclusion `success`, and each leg uploads its result list → `result.run_green = yes`; a job fails → a defect of this node: correct it and push to the carrier again. The log of `scope` in that run (C§11.2 item 6): one GraphQL request for the record read with `result.read_method = graphql`, or at most 53 REST requests with `rest` or `artifact`, and no `git ls-remote` → `result.read_requests = <number>`; the read fails in the run (a warning annotation, the plan holds each unit) though the probe of CI-1 passed → the node applies the next read method of C§12 P2 in `scope.py`, runs again, and writes the new method in the evidence of `result.read_requests`. The time of one full run (C§6.6, last item of the R1 list): `result.full_run_before = <seconds>` from the last `ci` run on `main` before this work in which the three `test` legs ran, and `result.full_run_after = <seconds>` from the run above; each is the latest `completedAt` minus the earliest `startedAt` of the `test` jobs. The session cannot start a run → `run_green = no`, `read_requests = 0`, `full_run_before = 0` and `full_run_after = 0`, each with the evidence `not-run: <reason>`; the checks by command decide the node.

## Contract detail

This section is part of the contract.

Interfaces as they exist now (`.github/workflows/ci.yml` at `origin/main` `158200fa`):

- Triggers with paths filters (lines 6-39); the concurrency group (line 44) and its comment (lines 40-42); `permissions: contents: read` (lines 46-47); the `scope` job (lines 55-115) with `fetch-depth: 0` (line 67) and the diff-base logic (lines 71-106); `scope-test` (lines 120-127); `test` (lines 128-159); `premises` (lines 164-192).
- The pins: `actions/checkout@11d5960a326750d5838078e36cf38b85af677262` and `Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0` in `ci.yml`; `actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02` (`release.yml:95`).

What this node does:

- Triggers: `push` to `main` and `pull_request` with no `paths`, and `workflow_call` (C§6.7). The concurrency group is `ci-${{ github.workflow }}-${{ github.event.pull_request.number || github.sha }}`. The comments at lines 2-5, 40-42 and 49-54 say what the workflow does now.
- `scope` job: a checkout with no `fetch-depth: 0`; one step that runs `python3 scripts/ci/scope.py plan` with `GH_TOKEN` from the workflow token; the outputs `plan`, `test_os` and `premises_os`.
- `test` job: the matrix is `fromJSON` of `test_os`, with `if: needs.scope.outputs.test_os != '[]'`; the plan comes in through `env`; the four steps of C§6.6. A failed leg puts one line in its job summary: use "Re-run all jobs" (C§7.6).
- `premises` job: the matrix is `fromJSON` of `premises_os`, with the same `if` form. Its steps and the comment above the job (lines 160-163) stay as `origin/main` has them at the start of this node (C§6.6: "The steps stay"; C§3). A different work item changes the premise suite; this node does not. The node adds only the step for the `premises` line and the upload step.
- The script of the `Test` step is inline. `scripts/ci/workflow_test.py` (D-13) reads it from `ci.yml` and runs it with a stub `cargo` on the `PATH`: three planned crates, the second fails → three calls in the order of the plan, each `cargo test --locked --no-fail-fast -p <crate>`; the result list holds the first and the third crate; the step ends with a failure. The same file checks the text of `ci.yml`: no `paths:`, the three triggers, the concurrency group, the two artifact names, `if-no-files-found: ignore`, retention 1 day.
- `scope-test` job: its command becomes `python3 -m unittest discover -s scripts/ci -p '*_test.py'` (D-13). It keeps no `needs`.
- The diff mode goes away from `scope.py` (D-10; C§9): `SCAN_CRATE`, `select()`, `changed_files()`, the `<base-ref>` and `--files` arguments, and their tests in `scope_test.py`. The three `OutsideReads` tests stay.
- `CLAUDE.md:14` says what CI runs now: each change starts the workflow, a docs-only change too; the hash of each unit decides what runs (C§6.7 D11). This node changes no other line of `CLAUDE.md`.
- The order of the crates in a leg is the order of the plan; a different order is the builder's choice if it builds less (C§10).
- No `record` job is in `ci.yml` after this node. Each run is then a full run of the units of its plan, which is the safe direction (C-G6). CI-6 adds the job.
- The live run is on a carrier (`graph.md`, section "Live runs"). This node has no temporary commit: the carrier head is the node branch head.

## Plan

## Result
