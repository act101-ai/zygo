# CI-7 — `release.yml` calls `ci.yml`; `build` needs `ci`; P3 by C§11.2 item 8

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§6.7 (D8: the `ci` job of `release.yml`, `needs: ci`, the comment at line 13; D9), C§7.10, C§7.11, C§9 (row `.github/workflows/release.yml`), C§11.2 item 8, C§12 (P3; the artifact store: "`release.yml` gives the call no write permission"), C§11.3 item 5
**Files:** `.github/workflows/release.yml`, `.github/workflows/ci.yml`, `scripts/ci/workflow_test.py` (the last two only for the correction of a defect of the called workflow that the check of C§11.2 item 8 shows)
**Consumes:** `workflow_call` (CI-5), `record` (CI-6), `result.store` (CI-6), `result.p1_case2` (CI-6), `result.p3` (CI-1)
**Produces:** `ci` (first job of `release.yml`, with `uses: ./.github/workflows/ci.yml`); `result.p3` (the result of C§11.2 item 8, in the `## Result` section of this file)
**Acceptance:** `grep -c "uses: ./.github/workflows/ci.yml" .github/workflows/release.yml` → `1`; `grep -c "needs: ci" .github/workflows/release.yml` → `1`; `git ls-files .github/workflows/ci-call-probe.yml` → no output; `grep -cE '^result\.(p3|call_probe) = [a-z0-9-]+ \(.+\)$' docs/work/ci-cascade/nodes/CI-7.md` → `2`
**Premises:** `result.store` (CI-6): `refs` → the `ci` job has `permissions: contents: write` (C§6.7); `artifacts` → the `ci` job gives the call no write permission (C§12). `result.p3` (CI-1) is the start value: `yes` → `build` gets `needs: ci` and no `if` (D8 as written); `no` → `build` gets `needs: ci` and `if: ${{ !failure() && !cancelled() }}` (C§12 P3). The check of C§11.2 item 8 on the carrier, with the temporary file `.github/workflows/ci-call-probe.yml`, decides the end value: in an attempt where each unit has a record, the jobs of the called workflow with a step that ran are `scope`, `scope-test` and `record`, and `after` has the conclusion `success` with no `if` → `result.p3 = yes`, `result.call_probe = pass`; `after` does not run or does not pass with no `if`, and passes with the `if` of P3 → `result.p3 = no`, `result.call_probe = pass`, and `build` gets the `if`; the result differs from the start value → `release.yml` follows the end value; the call itself fails (a defect of `ci.yml` as a called workflow) → a defect that blocks this node: the node corrects it in `ci.yml`, with a test in `scripts/ci/workflow_test.py`, and runs the check again. `result.p1_case2` (CI-6) is `no`, so the carrier writes no record and no attempt has a record for each unit → the node does the check with an attempt in which the legs run: `after` has the conclusion `success` and the called workflow has the job `record` → `result.call_probe = pass` with the evidence `legs ran: P1 case 2`, and `result.p3` keeps the value of CI-1; the part "each unit has a record" goes to row A6 of `decisions.md`. The session cannot start a run → `result.p3 = no` and `result.call_probe = no`, each with the evidence `not-run: <reason>`, and `build` gets the `if` (D-15).

## Contract detail

This section is part of the contract.

Interfaces as they exist now (`.github/workflows/release.yml` at `origin/main` `158200fa`): the trigger is a push of a tag `v*` (lines 2-4); `permissions: contents: read` (lines 5-6); the comment at line 13; the job `build` (line 15) with a matrix of six targets; the job `publish` with `needs: build` (line 101).

What this node does:

- A first job `ci` with `uses: ./.github/workflows/ci.yml`. `build` gets `needs: ci`. The comment at line 13 says that the release calls the `ci` workflow, which tests each unit that has no record (C§6.7).
- No other line of `release.yml` changes. `publish` keeps `needs: build`.
- The probe file of C§11.2 item 8 is on the carrier only (`graph.md`, section "Live runs"): trigger `pull_request`; job `ci` with `uses: ./.github/workflows/ci.yml` and `permissions: contents: write` (no write permission with the artifact store); job `after` with `needs: ci` and one `echo` step. The first attempt tests the units that have no record. The second attempt is `gh run rerun <id>` of the probe run after its `record` job wrote the records (C§11.2 item 8: "an attempt where each unit has a record").
- The probe run and the `ci` run of the same carrier commit are in different concurrency groups (C§6.7). The node checks that the two complete and that no one cancels the other (review focus 14).
- No test tag is made (C§11.3 item 5). The release run itself is row A5 of `decisions.md`, section "After the merge".

## Plan

## Result
