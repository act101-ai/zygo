# CI Cascade Work Graph

<!-- work-graph -->

**Goal:** Build the CI result cascade and the blast-radius scope as the approved design specifies: no unit runs again on code that it passed, and a release needs no skip marker.
**Authority:** `docs/specs/2026-11-29-ci-result-cascade-design.md` (C§n), approved by the operator 2026-11-30 (pull request #300 merged)
**Run:** parallel=3 · worktrees=.worktrees/ci-cascade/ · disk-per-node=—
**Workflows:** (1) Graph closure: when every node is `DONE` or `DROPPED`, the delivery pull request deletes `graph.md`, `history.md` and `nodes/`; `decisions.md` stays; a graph with an open node keeps all its files — `CLAUDE.md` "Work graphs". (2) The pull request of the work branch opens at the delivery of the build only, after CI-8 is `DONE`, so no merge of a node into the work branch starts a run — planning decision D-20 in `decisions.md` (audit G12); `CLAUDE.md` "Commands" ("A branch gets CI through its pull request only").

To continue in any session: "resume the work in `docs/work/ci-cascade/graph.md`".

## Global constraints

Spec constraints (C = `docs/specs/2026-11-29-ci-result-cascade-design.md`):

- Each failure of the mechanism causes more tests, never fewer. A failed record read gives a plan with each unit for each system; it is never taken as "no record for some names" — C§2 C-G6; C§6.6
- A record exists only for a unit that ran and passed. A record is written only for a line of a result list that is also in the plan — C§2 C-G8; C§6.6
- The `test` and `premises` jobs hold no write token and keep `persist-credentials: false`. The `record` job and the prune job hold the write token, have no checkout and run no file of the repository; their scripts are inline — C§6.6; C§6.8; C§7.27
- No expression is put into the text of the `record` script. Each input comes in through `env` or as a file — C§6.6
- `record` never makes a run red and never stops a release: `continue-on-error: true`, and its script exits 0 in each case — C§6.6; C§7.16
- The record read does not use `git ls-remote`, and no part of the mechanism uses the GraphQL API: GitHub GraphQL does not accept and does not return a ref below `refs/ci/` — C§6.5; C§4 C-C8; `results.md` (`result.p1_case1`, `result.p2`)
- A token is never printed and is never in a remote URL. It goes to git as an `http.extraheader` in the environment — C§6.6; C§6.8
- A rule that forbids the skip text is rejected. No node adds one. The pipeline removes the reason to skip — C§1 (operator)
- No test tag is made, because a tag publishes — C§11.3 item 5
- The build creates a ref only below `refs/ci/pass/` or `refs/ci/probe/`. Each probe ref is deleted after its check — C§6.5; C§12; C§11.3 item 2
- Faster individual tests and a faster premise suite are not part of this work. The steps of the `premises` job stay — C§3; C§6.6
- 53 (unit, system) pairs: 16 workspace members on three systems, `install` on three systems, `premises` on two systems — C§6.2
- One store at each time. The read of `scope.py`, the write of `record` and the deletion of the prune job use the same store and its methods. CI-1 selects them. A later node that must change one of them changes all sides in the same node — C§12 (the artifact store: "All other decisions hold"); C§6.5; C§6.6; C§6.8

Project rules:

- No Claude attribution in commits, pull requests, tags, release notes or files; commit trailers `Zygo-Session: <session>` and, when a unit is named, `Zygo-Work: <unit>` — operator, 2026-11-22; `docs/work/phase3/decisions.md` OD-8; `docs/specs/2026-11-18-zygo-design.md` §8.5
- Never rerun CI without the operator's word — operator, 2026-11-24; `docs/work/phase4/decisions.md` OD-5. The operator's word for this graph is the approved spec: C§11.2 item 1 (`gh run rerun` after a green run) and C§11.2 item 8 (an attempt where each unit has a record). A node makes no other rerun. `gh run cancel` is not a rerun.

## Verification floor

- A change to a crate, a manifest or `Cargo.lock`: `cargo test --workspace --locked --no-fail-fast` — `CLAUDE.md` "Commands"
- A change in `scripts/ci/` or to a workflow file: `python3 scripts/ci/scope_test.py` → exit 0 before CI-5 is `DONE`; `python3 -m unittest discover -s scripts/ci -p '*_test.py'` → exit 0 after — `.github/workflows/ci.yml:126-127` (job `scope-test`); C§11.1; C§6.6 (D-13)
- Each change, the scan of every tracked file: `cargo test -p zygo --test forbidden_content` before CI-2 is `DONE`, `cargo test -p zygo-scan` after — `CLAUDE.md` "Architecture" (`tests/forbidden_content.rs`); C§6.4

## Live runs

This section is method, not a rule. Its sources are C§11.2 and C§12 (each live check runs on a `pull_request` event) and the planning decisions D-7, D-8 and D-20 to D-24 in `decisions.md`.

- Only CI-1, CI-8 and CI-9 start runs. CI-5, CI-6 and CI-7 close on local tests and start no run. CI-10 and CI-11 read runs that exist.
- A node runs in its own checkout on its own branch. That branch is not the head of a pull request, so a push to it starts no workflow. The work branch has no pull request before the delivery (**Workflows:** 2).
- A node with a live check makes a **carrier**: a branch `<node branch>-live` from the node branch, and a draft pull request from the carrier into the work branch, with the title `carrier: <node id> (do not merge)`. Each temporary commit (a probe workflow, a failed test, a changed docs file) goes on the carrier only. The node closes the carrier pull request without a merge and deletes the carrier branch.
- A push to a carrier also starts the `ci` workflow. When that `ci` run is not the check (each push of CI-1; a push that only corrects a probe file), the executor cancels it at once with `gh run cancel <id>`. The node puts its probes in as few pushes as possible.
- A temporary change for a live item is a line in `scripts/test-install.sh`, a file of one leaf crate, a docs file or a probe workflow file. It is never a change to `.github/workflows/ci.yml` or to `scripts/ci/`: these are mechanism inputs, and a change there makes each record invalid and each run a full run (C§7.20).
- The mechanism id of a tree is `<a>-<b>`: `a` is `git rev-parse --short=12 :.github/workflows/ci.yml` and `b` is `git rev-parse --short=12 $(git write-tree --prefix=scripts/ci/)`. The two commands read the index, so they give the same id in a checkout with no change and in a merge that is not committed.
- A job that fails for a cause outside the diff of the node (an unstable test, a runner fault) is not run again (project rules). The node writes the result with the evidence `not-run: outside failure: <job, test, why it is outside>`, and the next node that has the item (CI-9 for the items of CI-8) is the next evidence. The node is not blocked by it.
- Results are lines in `docs/work/ci-cascade/results.md`, not in `nodes/`: `docs/work/<program>/nodes/` is an input of the `premises` unit (C§6.3), and `results.md` is no input of a unit but the scan. A line has the form `result.<key> = <value> (<evidence>)`, with no space before `result`. One key has one line; a node that gets a new value for a key replaces the line.

## Delivery

Source: `CLAUDE.md` "Work graphs"; planning decisions D-20 and D-21 in `decisions.md`.

- The build is delivered when CI-8 is `DONE`: the pull request of the work branch opens then. CI-9, CI-10 and CI-11 are open at that time, so the delivery pull request of the build deletes no graph file (`CLAUDE.md` "Work graphs"). Its text can name the open nodes, and it gives the two times of a full run from `results.md` (`result.full_run_before`, `result.full_run_after`; C§6.6).
- CI-9, CI-10 and CI-11 check what can be checked only on the default branch, over 7 days, or at a real release. The first check of each is in its contract. When that check is false, the node is not started, and the session ends its run of the graph with the build delivered.
- When each node is `DONE` or `DROPPED`, the closure is as `CLAUDE.md` "Work graphs" gives it. `results.md` and `decisions.md` stay.

## Review focus

1. A failed record read taken as "no record": the fetch exits with a status that is not 0 (also the status 1 with no message, when no refspec matches), or the sentinel ref is missing after exit 0 — the plan holds each unit for each system, and a warning annotation is printed; a good read with the sentinel and no record ref is not a failed read — tests `C11.test_item_09`, `C11.test_missing_sentinel_is_a_failed_read` in CI-3; the runner proof in CI-8 (`item6`, `item1`) — C§6.6; C§11.1 item 9; C§12 P2
2. A result line that can create a false record or a ref outside `refs/ci/pass/`: a unit name with `/`, a hash of 10 digits, an unknown system, four fields, a unit or a hash that the plan does not hold, an evidence commit that is not 40 hex digits, 54 valid lines — dropped with a warning and counted as dropped, or nothing is written; the job is green — tests `Record.test_bad_lines_are_dropped`, `Record.test_bad_evidence_commit_writes_nothing`, `Record.test_more_than_53_lines_writes_nothing` in CI-6; live item 5 in CI-8 — C§6.6; C§7.17
3. `record` after a failed `scope` or a failed `scope-test` — it writes nothing — test `Record.test_failed_scope_or_scope_test_writes_nothing` in CI-6 — C§6.6; C§7.18; C§7.19
4. A leg with one failed crate: the next crates run, the result list holds each crate that passed and not the failed one, the step fails at its end — test `Legs.test_failed_crate_does_not_stop_the_next_crates` in CI-5; live item 4 in CI-8, with a failed crate that sorts before one other planned crate — C§6.6; C§7.4
5. The `Install script` step after a failed `Test` step — it runs when the plan holds `install`, and its line goes into the result list — test `Legs.test_install_step_runs_after_a_failed_test_step` in CI-5; live item 4 in CI-8, with a plan that holds `install` — C§6.6
6. A dependency cycle through a dev-dependency (C-C6) — each crate gets a hash and the computation ends — test `C11.test_item_06` in CI-3 — C§6.3; C§11.1 item 6
7. An input that must not propagate: an alone input changes its crate only; a build input changes no `install` hash and no `premises` hash; a changed root tree id with the same crate directories changes the whole-tree crate only — tests `C11.test_item_03`, `C11.test_item_04`, `C11.test_item_07` in CI-3 — C§6.3; C§11.1 items 3, 4, 7
8. Two different input sets that give the same hashed text (a path that looks like a crate name, an absent path against a present one) — each value has a label, and an absent path hashes as `absent` — tests `C11.test_labels_keep_input_sets_apart`, `C11.test_item_08` in CI-3 — C§6.3; C§11.1 item 8
9. A ref that the push does not create: a ref that exists at the same commit (up to date) is success; a ref that the server rejects is a warning and does not stop the other refs; a failed fetch of the evidence commit or a failed push is a warning; the script exits 0 in each case — tests `Record.test_existing_ref_is_success`, `Record.test_rejected_ref_is_a_warning_and_exit_0` in CI-6 — C§6.6; C§7.13; C§7.16
10. Each unit has a record: `test_os` and `premises_os` are `[]` — test `C11.test_all_recorded_gives_empty_lists` in CI-3; the `if` of the two jobs in `Text.test_matrix_jobs_skip_an_empty_list` in CI-5; live item 1 in CI-8 — C§6.6
11. A pull request from a fork — `record` does not start; the `if` of the job compares the head repository with this repository — test `RecordJob.test_if_compares_the_head_repository` in CI-6. No node makes a fork; the live item 9 is `notrun` — C§6.6; C§7.12
12. The prune job with a prefix that is not one of the two values, with 501 old refs, with a ref that is gone already, and with the prefix `refs/ci/probe/` while `refs/ci/pass/` holds old refs — it stops; two batches; success; no ref below `refs/ci/pass/` is deleted — tests `Prune.test_bad_prefix_stops`, `Prune.test_501_refs_are_two_batches`, `Prune.test_missing_ref_is_success`, `Prune.test_probe_prefix_keeps_pass_refs` in CI-4 — C§6.8; C§7.27
13. The scan test after the move: `cargo test -p zygo-scan` runs the six tests of `tests/forbidden_content.rs` with each check that they have today, and the other tests of `zygo` that use `walkdir` still build — acceptance of CI-2 — C§6.4
14. A result list written on Windows (line ends, the `bash` shell of the step) — each line has three fields and passes the validation — test `Legs.test_result_list_lines_have_three_fields_and_lf` in CI-5; live in CI-8: the full run has 0 dropped lines and one record for each planned pair of the three systems — C§6.6
15. The store changes on one side only (the read from artifacts, the write to refs) — no state has this: one node changes all sides — test `Text.test_one_store_on_each_side` in CI-6 — C§12; global constraints
16. The release call and the `ci` run on the same commit — they are in different concurrency groups and the two complete — test `Text.test_concurrency_group` in CI-5; live item 8 in CI-8 — C§6.7
17. The token in a log or in a remote URL that git prints — no output line and no URL holds it; it comes to git through `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_0` and `GIT_CONFIG_VALUE_0` — tests `C11.test_token_is_not_in_a_url_or_the_output` in CI-3, `Record.test_token_is_not_in_a_url_or_the_output` in CI-6, `Prune.test_token_is_not_in_a_url_or_the_output` in CI-4; live `item7` in CI-8 — C§6.6; C§6.8

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| CI-1 | Premise probes on a pull request: P1 cases 1 and 2, alias independence, P2, P3 by a stand-in; the one owner of the store and its methods | — | DONE | judgment | a1db4792, 58ff1ec9; acceptance: 8 result lines, no probe ref; run 46388848188 |
| CI-2 | The scan test becomes the test target of the new workspace member `zygo-scan` | — | TODO | implementation | — |
| CI-3 | `scope.py`: unit hashes, the record read and the plan output, with the tests of C§11.1 | CI-1, CI-2 | TODO | judgment | — |
| CI-4 | `ci-prune.yml`: the daily deletion of old records, with a local test | CI-1 | TODO | judgment | — |
| CI-5 | `ci.yml` from the plan: triggers, `scope` outputs, one cargo call for each crate, result lists; the diff mode goes away; `CLAUDE.md` CI text; local tests only | CI-3, CI-4 | TODO | judgment | — |
| CI-6 | `ci.yml`: the `record` job; local tests only | CI-5 | TODO | judgment | — |
| CI-7 | `release.yml` calls `ci.yml`; `build` needs `ci`; local tests only | CI-6 | TODO | implementation | — |
| CI-8 | All live checks before the merge, on the final mechanism: one full run, then C§11.2 items 1 to 9 | CI-7 | TODO | judgment | — |
| CI-9 | After the merge, on the default branch: the push run on `main`, the prune probe and P4, P1 cases 3 and 5, and each item that CI-8 did not run | CI-8 | TODO | judgment | — |
| CI-10 | After the merge: the 7-day record measurement and P5, with its actions | CI-9 | TODO | judgment | — |
| CI-11 | The next real release: the release run and P1 case 4 | CI-10 | TODO | implementation | — |

## Log

| Date | Event |
|------|-------|
| 2026-11-30 | Graph created from `docs/specs/2026-11-29-ci-result-cascade-design.md`. Planning decisions and author's calls: `decisions.md`. |
| 2026-11-30 | Audit (pull request #302) applied: decisions G1 to G13, rows D-20 to D-27 of `decisions.md`. Three nodes added for the checks after the merge (CI-9, CI-10, CI-11). |
| 2026-11-30 | CI-1 DONE (run 46388848188): GraphQL does not see refs below `refs/ci/`; write_method=push, read_method=rest, p1_case2=yes, p3=yes, store=refs. `origin/main` merged into the work branch. |
| 2026-11-30 | Author's call (controller, D-31): read_method=fetch (one `git fetch` with a sentinel refspec), write by one `git push`, record names end with `/r`; REST is the P2 fallback. Spec C§6.5, C§6.6, C§6.8, C§7, C§11, C§12 rewritten; CI-3, CI-4, CI-6, CI-8 contracts follow. |
