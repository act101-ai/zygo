# CI-7 — `release.yml` calls `ci.yml`; `build` needs `ci`; local tests only

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§6.7 (D8: the `ci` job of `release.yml`, `needs: ci`, the comment at line 13; D9), C§7.10, C§7.11, C§9 (row `.github/workflows/release.yml`), C§12 (P3; the artifact store: "`release.yml` gives the call no write permission")
**Files:** `.github/workflows/release.yml`, `scripts/ci/workflow_test.py`
**Consumes:** `workflow_call` (CI-5), `workflow_test.py` (CI-5), `record` (CI-6), `STORE` (CI-3), `result.store` (CI-1), `result.p3` (CI-1)
**Produces:** `ci` (first job of `release.yml`, with `uses: ./.github/workflows/ci.yml`); `build_if` (the form of `build`: `needs: ci`, and the `if` of P3 when `result.p3 = no`)
**Acceptance:** `python3 scripts/ci/workflow_test.py Release.test_ci_job_calls_ci_yml Release.test_ci_job_permission_follows_the_store Release.test_build_needs_ci_in_the_p3_form Release.test_no_other_job_changed` → exit 0, `Ran 4 tests`, `OK`; `python3 -m unittest discover -s scripts/ci -p '*_test.py'` → exit 0
**Premises:** `result.store` (CI-1): `refs` → the `ci` job has `permissions: contents: write` (C§6.7); `artifacts` → the `ci` job gives the call no write permission (C§12). `result.p3` (CI-1): `yes` → `build` gets `needs: ci` and no `if` (D8 as written); `no` → `build` gets `needs: ci` and `if: ${{ !failure() && !cancelled() }}` (C§12 P3). The line of CI-1 has the evidence `not-run:` → its value is `no`, and `build` gets the `if` (D-15). This node starts no run and opens no carrier (D-22). The check of C§11.2 item 8 with the real `ci.yml` is in CI-8; if it gives a different value for P3, CI-8 changes `release.yml` and this test.

## Contract detail

This section is part of the contract.

Interfaces as they exist now (`.github/workflows/release.yml` at `origin/main` `158200fa`): the trigger is a push of a tag `v*` (lines 2-4); `permissions: contents: read` (lines 5-6); the comment at line 13; the job `build` (line 15) with a matrix of six targets; the job `publish` with `needs: build` (line 101).

What this node does:

- A first job `ci` with `uses: ./.github/workflows/ci.yml`. `build` gets `needs: ci`. The comment at line 13 says that the release calls the `ci` workflow, which tests each unit that has no record (C§6.7).
- No other line of `release.yml` changes. `publish` keeps `needs: build`.
- No test tag is made (C§11.3 item 5). The release run itself is the check of CI-11.

The tests that this node adds to `scripts/ci/workflow_test.py`, class `Release`:

- `test_ci_job_calls_ci_yml`: the first job is `ci`, with `uses: ./.github/workflows/ci.yml`.
- `test_ci_job_permission_follows_the_store`: with `STORE` of `scope.py` equal to `refs`, the `ci` job holds `permissions: contents: write`; with `artifacts`, it holds no write permission (C§6.7; C§12).
- `test_build_needs_ci_in_the_p3_form`: `build` has `needs: ci`; the constant `P3` at the head of the test file is the value of `result.p3`, and `build` has the `if` of C§12 P3 exactly when the constant is `no`.
- `test_no_other_job_changed`: `publish` has `needs: build` and `permissions: contents: write`; the trigger is a push of a tag `v*`.

## Plan
