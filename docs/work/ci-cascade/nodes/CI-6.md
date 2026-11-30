# CI-6 — `ci.yml`: the `record` job, with a local test of its script

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§6.5 (D6: the record, the evidence commit), C§6.6 (the `record` job: `needs`, `if`, permissions, input, validation, write, counts; Dependabot), C§7.3, C§7.13 to C§7.19, C§7.27, C§9 (row `.github/workflows/ci.yml`: new `record` job), C§10 (third item), C§11.2 item 7, C§12 (P1 cases 1 and 2; the alias sentence; the write of the artifact store)
**Files:** `.github/workflows/ci.yml`, `scripts/ci/record_test.py`
**Consumes:** `result_list` (CI-5), `needs.scope.outputs.plan` (CI-5), `plan` (CI-3), `result.write_method` (CI-1), `result.alias_independent` (CI-1), `result.p1_case2` (CI-1), `result.store` (CI-1)
**Produces:** `record` (job of `ci.yml`); `result.store` (the store after the live run, in the `## Result` section of this file); `result.p1_case2` (the same)
**Acceptance:** `python3 scripts/ci/record_test.py` → exit 0, with one test or more for each line of "Contract detail" that starts with "Test:"; `python3 -m unittest discover -s scripts/ci -p '*_test.py'` → exit 0; `grep -cE '^result\.(record_green|write_requests|records_written|store|p1_case2) = [a-z0-9-]+ \(.+\)$' docs/work/ci-cascade/nodes/CI-6.md` → `5`
**Premises:** `result.write_method` (CI-1): `mutation` → the write of C§6.6 as written; `push` → the fallback method of C§12 (`git push` from an empty repository that fetched the evidence commit with `--depth=1 --filter=tree:0`); `artifact` → the write of the artifact store (C§12): one upload for each record, name `pass.<system>.<unit>.<hash>`, retention 14 days, and the job needs no write token. `result.alias_independent` (CI-1): `yes` → one mutation with one alias for each record; `no` → one mutation for each record, at most 53 (C§12). The first run on the carrier after this node adds the job (each hash is new, C§7.20): `record` has the conclusion `success` → `result.record_green = yes`; not → a defect of this node (C§6.6: `record` never makes a run red): correct it and push again. The log of `record` in that run (C§11.2 item 7): one mutation, or one `git push`, or uploads → `result.write_requests = <number>`, with the method in the evidence. The records of that run, when `result.p1_case2` (CI-1) is `yes`: each line of each result list has its record ("the record exists", C§11.2) → `result.records_written = <number>`, `result.p1_case2 = yes`, `result.store` = the value of CI-1; a write is refused though the probe of CI-1 passed → the node applies the next action of C§12 P1 for the outcome that the log shows (the fallback method; then the artifact store), runs again, and writes the end state in `result.store`; if the end state is the artifact store and `.github/workflows/ci-prune.yml` exists, the executor adds a node that removes it (C§12). When `result.p1_case2` (CI-1) is `no`: the head of the carrier changes a workflow file, so each write is refused with a warning and the run is green (C§12 case 2) → `result.records_written = 0`, `result.p1_case2 = no`, `result.store` = the value of CI-1; no design change. P1 cases 3, 4 and 5 (a branch behind a workflow change on `main`; a tag commit in the release run; a commit of `main` in a push run after `main` moved): each can be checked only after the merge or at the next real release (C§12; C§11.3 items 3 and 5) → the node builds the write as the lines above give it, and does not wait; the checks and the actions (case 3 refused: no design change; case 4 refused: no design change; case 5 refused: the fallback method for push runs, then the artifact store) are rows A3 and A5 of `decisions.md`, section "After the merge". The session cannot start a run → `record_green = no`, `write_requests = 0`, `records_written = 0`, and `store` and `p1_case2` with the values of CI-1, each with the evidence `not-run: <reason>`; the checks by command decide the node.

## Contract detail

This section is part of the contract.

Interfaces:

- From CI-5: the result lists are artifacts with the pattern `ci-result-*`; a line is `<system> <unit> <hash>`; the plan is the output `plan` of the job `scope`, in the form that CI-3 gives. The pin for the download is `actions/download-artifact@d3f86a106a0bac45b974a628896c90dbdf5c8093` (`release.yml:106`).
- The evidence commit is `github.event.pull_request.head.sha` in a pull request run and `github.sha` in all other runs (C§6.5).

What this node does:

- The job `record` as C§6.6 gives it: `needs: [scope, scope-test, test, premises]`; `if: always()` with the condition on the head repository; `permissions: contents: write`; `continue-on-error: true`; no checkout; an inline script. The plan, the results of `scope` and `scope-test`, and the evidence commit come in through `env`. The result lists come in as files.
- `scripts/ci/record_test.py` (D-13) reads the script from `ci.yml` and runs it with no network. For this, the script sends each request through one command that the test replaces with a stub (for example a `gh` or a `curl` on the `PATH`). The tool and the language are the builder's choice (C§10).
- Test: a line is used only when it has three fields, the system is `ubuntu`, `macos` or `windows`, the unit matches `^[a-z0-9-]+$`, the hash matches `^[0-9a-f]{64}$`, and the plan holds the same unit with the same hash for that system. Each other line is dropped with a warning: a unit name with `/`, a hash of 10 digits, an unknown system, four fields, a unit that is not in the plan, a hash that differs from the plan (C§6.6; C§7.17).
- Test: an evidence commit that does not match `^[0-9a-f]{40}$` → nothing is written (C§6.6).
- Test: more than 53 lines after validation → nothing is written (C§6.6).
- Test: the result of `scope` or of `scope-test` is not `success` → nothing is written (C§6.6; C§7.18; C§7.19).
- Test: no result list → nothing is written, exit 0 (C§7.3).
- Test: an alias that fails because the ref exists is success; each other failed alias is a warning and does not stop the other aliases; a request that fails is a warning; the script exits 0 in each case (C§6.6; C§7.13; C§7.16).
- Test: the script prints the number of records written, present and refused (C§6.6).
- Test: the text of the script in `ci.yml` holds no `${{` (C§6.6: "No expression is put into the text of the script"), and the `if` of the job holds `github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository` (C§6.6).
- The live run is on a carrier (`graph.md`, section "Live runs"). This node has no temporary commit.

## Plan

## Result
