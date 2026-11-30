# CI-8 — Live acceptance checks by run: C§11.2 items 1 to 5 and 9

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§11.2 (the two commands; "the record exists"; items 1, 2, 3, 4, 5 and 9), C§7.1 to C§7.5, C§7.12, C§7.17, C§2 (C-G1, C-G3, C-G6, C-G8), C§12 (P1 case 2; the artifact store)
**Files:** `.github/workflows/ci.yml`, `scripts/ci/scope.py`, `scripts/ci/scope_test.py`, `scripts/ci/workflow_test.py`, `scripts/ci/record_test.py` (only for the correction of a defect that a check shows; when each check passes, the node changes no file but its node file)
**Consumes:** `ci` (CI-7), `record` (CI-6), `result.store` (CI-6), `result.p1_case2` (CI-6), `result_list` (CI-5), `scope.py plan` (CI-3), `zygo-scan` (CI-2)
**Produces:** —
**Acceptance:** `grep -cE '^result\.item(1|2|3|4|5|9) = (pass|notrun) \(.+\)$' docs/work/ci-cascade/nodes/CI-8.md` → `6`; `grep -c '^result\.item[0-9] = fail' docs/work/ci-cascade/nodes/CI-8.md` → `0`
**Premises:** Each item of C§11.2 has one result line `result.item<n>`: the check passes as C§11.2 gives it → `pass`, with the run id and the attempt as evidence; the check does not pass → a defect that blocks this node: the node corrects it in the file that owns it (**Files:**), with a test in the `scripts/ci/` test file of that code, merges the correction into the carrier, and runs the item again. `result.store` (CI-6): `refs` → "the record exists" is `gh api repos/act101-ai/zygo/git/ref/ci/pass/<system>/<unit>/<hash>` with exit 0; `artifacts` → it is the artifact command of C§11.2. `result.p1_case2` (CI-6) is `no` (the carrier changes a workflow file relative to `main`, so it writes no record): items 1, 2 and 3 and the part "the record of each other planned crate exists" of item 4 cannot pass on a pull request before the merge → each of the items 1, 2 and 3 gets `notrun` with the evidence `not-run: P1 case 2`, and goes to row A6 of `decisions.md`; item 4 is checked for its other parts (the run is red; the failed crate has no record) and gets `pass` with this limit in the evidence; items 5 and 9 run as written. Item 9, the session cannot make a fork or open a pull request from it (no account for a fork, or the fork is refused) → `result.item9 = notrun (not-run: <reason>)`; the `if` text test of CI-6 stands in, and the item goes to row A6. The session cannot start a run at all → each item gets `notrun` with its reason, and each goes to row A6.

## Contract detail

This section is part of the contract.

- Each check runs on a carrier (`graph.md`, section "Live runs"). Each temporary commit is on the carrier only: the changed file in `tools/test-edits/`, the changed docs files, the failed test, the bad result lines. Thus "The builder removes the commit" (C§11.2 item 5) is done when the carrier is deleted.
- The node file is not changed on the carrier between two runs of one item: `docs/work/<program>/nodes/` is an input of `premises` (C§6.3), and a change there starts the premises legs.
- Item 1 starts from a green run in which each unit of the carrier tree got its record. The rerun is `gh run rerun <id>` (C§11.2 item 1; `graph.md`, project rules). The check is: the jobs with the conclusion `success` are `scope`, `scope-test` and `record`; no other job has a step that ran; the latest `completedAt` minus the earliest `startedAt` is less than 120 seconds. This run also shows that the Windows units have records (review focus 13).
- Item 2: one changed file in `tools/test-edits/`. Each system has one test leg, and its `Test` step shows exactly two cargo calls, `-p zygo-scan` and `-p zygo-test-edits`.
- Item 3: first a docs file that no table names. The executor selects one that is not below an `OUTSIDE_READS` entry and not below an entry of the `premises` input list (candidates on `origin/main`: `docs/install.md`, `docs/workspace-files.md`, a file in `docs/roadmap/`). Each leg runs `-p zygo-scan` only, and no premises leg runs. Then a change to `README.md`: the legs also run `zygo-proxy` and each crate that depends on it.
- Item 4: one test that fails on one system only, in a crate with no dependent crate. For that system, the record of the failed crate does not exist and the record of each other planned crate exists. The records of the other two systems exist. The run is red.
- Item 5: a commit whose test leg adds three lines to its result list (a unit name with `/`, a hash of 10 digits, a unit that is not in the plan). The log of `record` has three "dropped" warnings, the job is green, and `git ls-remote origin 'refs/ci/*'` shows no ref from those lines. This commit changes `ci.yml`, so its run is a full run (C§7.20).
- Item 9: a pull request from a fork into the work branch. `record` has the conclusion `skipped`. The executor closes the pull request after the check.
- A result value is `pass` or `notrun`. A line with `notrun` gives its reason after `not-run:` in the evidence. The value `fail` does not close the node.
- The records that these runs write below `refs/ci/pass/` are true records of trees that ran and passed (C-G8). They stay; the prune job deletes them by age (C§6.8).

## Plan

## Result
