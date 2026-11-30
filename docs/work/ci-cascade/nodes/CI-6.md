# CI-6 — `ci.yml`: the `record` job; local tests only

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§6.5 (D6: the record, the evidence commit), C§6.6 (the `record` job: `needs`, `if`, permissions, input, validation, write, counts; Dependabot), C§7.3, C§7.13 to C§7.19, C§7.27, C§9 (row `.github/workflows/ci.yml`: new `record` job), C§10 (third item), C§12 (P1; the write of the artifact store)
**Files:** `.github/workflows/ci.yml`, `scripts/ci/record_test.py`, `scripts/ci/workflow_test.py`
**Consumes:** `result_list` (CI-5), `needs.scope.outputs.plan` (CI-5), `workflow_test.py` (CI-5), `plan` (CI-3), `STORE` (CI-3), `result.write_method` (CI-1), `result.store` (CI-1)
**Produces:** `record` (job of `ci.yml`; its last log lines are `records written: <n>`, `records present: <n>`, `records refused: <n>`, `lines dropped: <n>`, and one line with the words `record write request` for each network call of the write: one `git push`); `record_test.py` (the file `scripts/ci/record_test.py`, class `Record`)
**Acceptance:** `python3 scripts/ci/record_test.py Record.test_valid_lines_are_written Record.test_bad_lines_are_dropped Record.test_bad_evidence_commit_writes_nothing Record.test_more_than_53_lines_writes_nothing Record.test_failed_scope_or_scope_test_writes_nothing Record.test_no_result_list_writes_nothing Record.test_existing_ref_is_success Record.test_rejected_ref_is_a_warning_and_exit_0 Record.test_refused_and_dropped_are_different_counts Record.test_script_has_no_expression Record.test_token_is_not_in_a_url_or_the_output` → exit 0, `Ran 11 tests`, `OK`; `python3 scripts/ci/workflow_test.py RecordJob.test_if_compares_the_head_repository RecordJob.test_needs_permissions_and_no_checkout Text.test_one_store_on_each_side` → exit 0, `Ran 3 tests`, `OK`; `python3 -m unittest discover -s scripts/ci -p '*_test.py'` → exit 0
**Premises:** `result.write_method` (CI-1) is `push` → the write of C§6.6 as written: one `git push --porcelain` of all record refs, from an empty repository that fetched the evidence commit with `--depth=1 --filter=tree:0`. If a later node replaces the line with `artifact` → the write of the artifact store (C§12): one upload for each record, name `pass.<system>.<unit>.<hash>`, retention 14 days, and the job needs no write token. `result.alias_independent` (CI-1) is `na`: the push has no alias, and no node builds a mutation. P1 cases 2, 3, 4 and 5 need no different build: for each, a refused write is a warning, the run is green, and that record does not exist (C§6.6; C§12 "No design change"); CI-8, CI-9, CI-10 and CI-11 check them. This node starts no run and opens no carrier (D-22); the first run of the job is the full run of CI-8.

## Contract detail

This section is part of the contract.

Interfaces:

- From CI-5: the result lists are artifacts with the pattern `ci-result-*`; a line is `<system> <unit> <hash>`; the plan is the output `plan` of the job `scope`, in the form that CI-3 gives. The pin for the download is `actions/download-artifact@d3f86a106a0bac45b974a628896c90dbdf5c8093` (`release.yml:106`).
- The evidence commit is `github.event.pull_request.head.sha` in a pull request run and `github.sha` in all other runs (C§6.5).
- The store and the two methods are the lines of CI-1. This node does not change them (global constraints).

What this node does:

- The job `record` as C§6.6 gives it: `needs: [scope, scope-test, test, premises]`; `if: always()` with the condition on the head repository; `permissions: contents: write` (not with the artifact store); `continue-on-error: true`; no checkout; an inline script. The plan, the results of `scope` and `scope-test`, and the evidence commit come in through `env`. The result lists come in as files.
- The script prints four counts (C§6.6 gives three; the fourth keeps two outcomes apart). It reads them from the `--porcelain` output of the push: a ref that the push created (`written`), a ref that exists at the same commit (`present`), a ref that the server rejected, and each ref of a push or of a fetch that failed as a whole (`refused`), and a line that the validation dropped (`dropped`). A dropped line is never counted as refused.
- `scripts/ci/record_test.py` (D-13) ends with `unittest.main()`. It reads the script from `ci.yml` and runs it with no network. For this, the script takes the address of the remote from one environment variable, and the test gives it a scratch repository on the disk. A test that needs a rejection uses a hook of that scratch repository. The language is the builder's choice (C§10).
- The record refs have the form `refs/ci/pass/<system>/<unit>/<hash>/r` (C§6.5). The push is not atomic. The token is never printed and is never in a remote URL (C§6.6).

The tests of the class `Record`:

- `test_valid_lines_are_written`: three valid lines for three systems, each in the plan → one push with three refspecs, the three refs `.../r` exist at the evidence commit, `records written: 3`.
- `test_bad_lines_are_dropped`: a unit name with `/`, a hash of 10 digits, an unknown system, four fields, a unit that is not in the plan, a hash that differs from the plan, a line with CR → each is dropped with a warning, `lines dropped: 7`, and no refspec of the push holds one of them (C§6.6; C§7.17).
- `test_bad_evidence_commit_writes_nothing`: an evidence commit that does not match `^[0-9a-f]{40}$` → no fetch and no push (C§6.6).
- `test_more_than_53_lines_writes_nothing`: 54 valid lines → no push (C§6.6).
- `test_failed_scope_or_scope_test_writes_nothing`: the result of `scope` or of `scope-test` is not `success` → no push (C§6.6; C§7.18; C§7.19).
- `test_no_result_list_writes_nothing`: no file → no push, exit 0 (C§7.3).
- `test_existing_ref_is_success`: a ref that exists at the same commit → `records present: 1`, no warning (C§6.6; C§7.13).
- `test_rejected_ref_is_a_warning_and_exit_0`: the scratch repository rejects one ref of three → a warning for it, the other two refs are written, exit 0; a push that fails as a whole (a remote that does not exist) and a fetch of an evidence commit that does not exist → a warning, exit 0 (C§6.6; C§7.16).
- `test_refused_and_dropped_are_different_counts`: one refused write and one dropped line → `records refused: 1` and `lines dropped: 1`.
- `test_script_has_no_expression`: the text of the script in `ci.yml` holds no `${{` (C§6.6).
- `test_token_is_not_in_a_url_or_the_output`: with a token in the environment, no output line and no remote URL holds it; git gets it through `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_0` and `GIT_CONFIG_VALUE_0` (C§6.6; review focus 17).

The tests that this node adds to `scripts/ci/workflow_test.py`:

- `RecordJob.test_if_compares_the_head_repository`: the `if` of the job holds `always()` and `github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository` (C§6.6; C§7.12). This test is the check of the fork condition; no node makes a fork (D-24).
- `RecordJob.test_needs_permissions_and_no_checkout`: the `needs` list, `continue-on-error: true`, `contents: write` on this job only, no checkout step, the download pattern `ci-result-*` (C§6.6).
- `Text.test_one_store_on_each_side`: `STORE` of `scope.py`, the write of the `record` script and the prune workflow agree: with `refs`, the script pushes refs and `.github/workflows/ci-prune.yml` exists; with `artifacts`, the script uploads artifacts, no job of `ci.yml` has `contents: write`, and `ci-prune.yml` does not exist (global constraints; C§12).

## Plan
