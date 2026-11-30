# CI-4 — `ci-prune.yml`: the daily deletion of old records, with a local test

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§6.8 (D10: triggers, the job, the list, the deletion, the counts), C§7.24 to C§7.27, C§9 (row `.github/workflows/ci-prune.yml`), C§10 (third and fifth items), C§12 (the artifact store: "`ci-prune.yml` is not built")
**Files:** `.github/workflows/ci-prune.yml`, `scripts/ci/prune_test.py`
**Consumes:** `result.store` (CI-1)
**Produces:** `ci-prune.yml` (workflow `ci-prune`; `workflow_dispatch` inputs `days`, default 14, and `prefix`, a choice of `refs/ci/pass/` and `refs/ci/probe/`); `prune_test.py` (the file `scripts/ci/prune_test.py`, class `Prune`)
**Acceptance:** When `docs/work/ci-cascade/results.md` holds `result.store = refs`: `python3 scripts/ci/prune_test.py Prune.test_old_ref_is_deleted_and_new_ref_stays Prune.test_bad_prefix_stops Prune.test_probe_prefix_keeps_pass_refs Prune.test_501_refs_are_two_batches Prune.test_missing_ref_is_success Prune.test_counts_are_printed Prune.test_workflow_text Prune.test_token_is_not_in_a_url_or_the_output` → exit 0, `Ran 8 tests`, `OK`. When it holds `result.store = artifacts`: `git ls-files .github/workflows/ci-prune.yml scripts/ci/prune_test.py` → no output
**Premises:** `result.store` (CI-1): `refs` → the node builds the workflow as C§6.8 gives it; `artifacts` → the workflow is not built (C§6.8, last sentence; C§12): the node changes no file and closes `DONE` with the second acceptance check (not `DROPPED`, because CI-5 depends on this node). P4 and P5 can be checked only after the merge (C§11.3 items 2 and 4) → this node builds D10 as written (`git push --delete`; the default of `days` is 14) and does not wait; CI-9 checks P4 and CI-10 checks P5, and each has the action for "no" in its Files.

## Contract detail

This section is part of the contract.

- This node merges before CI-5 (the edge CI-4 to CI-5): `scripts/ci/` is a mechanism input (C§6.3), and a file that comes into it after the full run of CI-8 makes each record invalid.
- The script of the job is inline in the workflow and runs no file of the repository (C§6.8). The local test reads the script from the workflow file and runs it against a scratch repository on the disk. For this, the script takes the address of the remote, the prefix and the number of days from environment variables; the workflow sets them from `github` values and from the inputs, through `env`.
- The test file is `scripts/ci/prune_test.py` (D-13), and it ends with `unittest.main()`. After CI-5, the `scope-test` job runs it with the other `scripts/ci/*_test.py` files. It uses `git` and Python only, and it makes no request to the network.
- A record name ends with `/r` (`refs/ci/pass/<system>/<unit>/<hash>/r`, C§6.5). The fetch of `<prefix>*` gives these names, and the job deletes each ref with its full name. The test refs below `refs/ci/pass/` have this form.
- `Prune.test_old_ref_is_deleted_and_new_ref_stays`: a ref whose commit has a committer date older than the limit is deleted; a ref whose commit is newer stays (C§6.8).
- `Prune.test_token_is_not_in_a_url_or_the_output`: the script gives the token to git through `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_0` and `GIT_CONFIG_VALUE_0`; no output line and no remote URL holds it (C§6.8; review focus 17).
- `Prune.test_bad_prefix_stops`: a prefix that is not `refs/ci/pass/` or `refs/ci/probe/` stops the job before a deletion (C§6.8; C§7.27).
- `Prune.test_probe_prefix_keeps_pass_refs`: with the prefix `refs/ci/probe/`, no ref below `refs/ci/pass/` is deleted, also when it is old (C§11.3 item 2).
- `Prune.test_501_refs_are_two_batches`: 501 old refs are deleted in two pushes (batches of 500 names) (C§6.8).
- `Prune.test_missing_ref_is_success`: a ref that is gone before its batch is success for that ref (C§6.8).
- `Prune.test_counts_are_printed`: the script prints the number of refs found, deleted and kept (C§6.8).
- `Prune.test_workflow_text`: the workflow has the triggers `schedule` and `workflow_dispatch` with the inputs `days` and `prefix`, `permissions: contents: write` on its one job, the concurrency group `ci-prune`, and no checkout step (C§6.8; C§7.27). The text of the script holds no `${{`, because each value comes in through `env`.
- The hour of the daily schedule and the language of the script are the builder's choice (C§10).
- The list step fetches `<prefix>*` with `--filter=tree:0` into an empty repository; it does not use `git ls-remote` and no GraphQL request (C§6.8; C§6.5; C-C8).

## Plan
