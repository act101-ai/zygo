# CI-4 — `ci-prune.yml`: the daily deletion of old records, with a local test

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§6.8 (D10: triggers, the job, the list, the deletion, the counts), C§7.24 to C§7.27, C§9 (row `.github/workflows/ci-prune.yml`), C§10 (third and fifth items), C§12 (P4; the artifact store: "`ci-prune.yml` is not built"), C§11.3 item 2
**Files:** `.github/workflows/ci-prune.yml`, `scripts/ci/prune_test.py`
**Consumes:** `result.store` (CI-1)
**Produces:** `ci-prune.yml` (workflow `ci-prune`; `workflow_dispatch` inputs `days`, default 14, and `prefix`, a choice of `refs/ci/pass/` and `refs/ci/probe/`)
**Acceptance:** `python3 scripts/ci/prune_test.py` → exit 0, with one test or more for each line of "Contract detail" that starts with "Test:"; `grep -cE '^result\.(p4|p5) = [a-z]+ \(.+\)$' docs/work/ci-cascade/nodes/CI-4.md` → `2`
**Premises:** `result.store` (CI-1): `refs` → the node builds the workflow as C§6.8 gives it; `artifacts` → the node is not built (C§6.8, last sentence; C§12), and the executor sets it `DROPPED(store = artifacts: CI-1 result, C§12)`. P4 (a scheduled workflow with `contents: write` can delete a ref below `refs/ci/` with `git push --delete`): it can be checked only on the default branch, after the merge (C§11.3 item 2) → the node builds D10 as written and writes the result line `result.p4 = yes (not-run: a schedule and a manual start run from the default branch only)`; the check and the action for P4 no (the job deletes with `DELETE /repos/{owner}/{repo}/git/refs/<ref>`, one request for each ref, and stops a run at 500 deletions) are row A2 of `decisions.md`, section "After the merge". P5 (after 7 days of measurement, 20,000 record refs or less and a ref list of 2 MB or less): it can be measured only after the merge (C§11.3 item 4) → the node builds the default of `days` as 14 (D10 as written) and writes the result line `result.p5 = yes (not-run: the measurement takes 7 days after the merge)`; the check and the action for P5 no (the default of `days` becomes 7; 7 more days; then the artifact store) are row A4.

## Contract detail

This section is part of the contract.

- The script of the job is inline in the workflow and runs no file of the repository (C§6.8). The local test reads the script from the workflow file and runs it against a scratch repository on the disk. For this, the script takes the address of the remote, the prefix and the number of days from environment variables; the workflow sets them from `github` values and from the inputs, through `env`.
- The test file is `scripts/ci/prune_test.py` (D-13). After CI-5, the `scope-test` job runs it with the other `scripts/ci/*_test.py` files. It uses `git` and Python only, and it makes no request to the network.
- Test: a ref whose commit has a committer date older than the limit is deleted; a ref whose commit is newer stays (C§6.8).
- Test: a prefix that is not `refs/ci/pass/` or `refs/ci/probe/` stops the job before a deletion (C§6.8; C§7.27).
- Test: with the prefix `refs/ci/probe/`, no ref below `refs/ci/pass/` is deleted, also when it is old (C§11.3 item 2).
- Test: 501 old refs are deleted in two pushes (batches of 500 names) (C§6.8).
- Test: a ref that is gone before its batch is success for that ref (C§6.8).
- Test: the script prints the number of refs found, deleted and kept (C§6.8).
- Test: the workflow has the triggers `schedule` and `workflow_dispatch` with the inputs `days` and `prefix`, `permissions: contents: write` on its one job, the concurrency group `ci-prune`, and no checkout step (C§6.8; C§7.27). The text of the script holds no `${{`, because each value comes in through `env` (the first item of this list).
- The hour of the daily schedule and the language of the script are the builder's choice (C§10).
- The list step fetches `<prefix>*` with `--filter=tree:0` into an empty repository; it does not use `git ls-remote` (C§6.8; C-C8).

## Plan

## Result
