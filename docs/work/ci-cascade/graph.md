# CI Cascade Work Graph

<!-- work-graph -->

**Goal:** Build the CI result cascade and the blast-radius scope as the approved design specifies: no unit runs again on code that it passed, and a release needs no skip marker.
**Authority:** `docs/specs/2026-11-29-ci-result-cascade-design.md` (C§n), approved by the operator 2026-11-30 (pull request #300 merged)
**Run:** parallel=3 · worktrees=.worktrees/ci-cascade/ · disk-per-node=—
**Workflows:** Graph closure: when every node is `DONE` or `DROPPED`, the delivery pull request deletes `graph.md`, `history.md` and `nodes/`; `decisions.md` stays — `CLAUDE.md` "Work graphs".

To continue in any session: "resume the work in `docs/work/ci-cascade/graph.md`".

## Global constraints

Spec constraints (C = `docs/specs/2026-11-29-ci-result-cascade-design.md`):

- Each failure of the mechanism causes more tests, never fewer. A failed record read gives a plan with each unit for each system; it is never taken as "no record for some names" — C§2 C-G6; C§6.6
- A record exists only for a unit that ran and passed. A record is written only for a line of a result list that is also in the plan — C§2 C-G8; C§6.6
- The `test` and `premises` jobs hold no write token and keep `persist-credentials: false`. The `record` job and the prune job hold the write token, have no checkout and run no file of the repository; their scripts are inline — C§6.6; C§6.8; C§7.27
- No expression is put into the text of the `record` script. Each input comes in through `env` or as a file — C§6.6
- `record` never makes a run red and never stops a release: `continue-on-error: true`, and its script exits 0 in each case — C§6.6; C§7.16
- The record read does not use `git ls-remote` — C§6.5; C§4 C-C8
- A rule that forbids the skip text is rejected. No node adds one. The pipeline removes the reason to skip — C§1 (operator)
- No test tag is made, because a tag publishes — C§11.3 item 5
- The build creates a ref only below `refs/ci/pass/` or `refs/ci/probe/`. Each probe ref is deleted after its check — C§6.5; C§12; C§11.3 item 2
- Faster individual tests and a faster premise suite are not part of this work. The steps of the `premises` job stay — C§3; C§6.6
- 53 (unit, system) pairs: 16 workspace members on three systems, `install` on three systems, `premises` on two systems — C§6.2

Project rules:

- No Claude attribution in commits, pull requests, tags, release notes or files; commit trailers `Zygo-Session: <session>` and, when a unit is named, `Zygo-Work: <unit>` — operator, 2026-11-22; `docs/work/phase3/decisions.md` OD-8; `docs/specs/2026-11-18-zygo-design.md` §8.5
- Never rerun CI without the operator's word — operator, 2026-11-24; `docs/work/phase4/decisions.md` OD-5. The operator's word for this graph is the approved spec: C§11.2 item 1 (`gh run rerun` after a green run) and C§11.2 item 8 (an attempt where each unit has a record). A node makes no other rerun.

## Verification floor

- A change to a crate, a manifest or `Cargo.lock`: `cargo test --workspace --locked --no-fail-fast` — `CLAUDE.md` "Commands"
- A change in `scripts/ci/`: `python3 scripts/ci/scope_test.py` → exit 0 — `.github/workflows/ci.yml:126-127` (job `scope-test`); C§11.1
- Each change, the scan of every tracked file: `cargo test -p zygo --test forbidden_content` before CI-2 is `DONE`, `cargo test -p zygo-scan` after — `CLAUDE.md` "Architecture" (`tests/forbidden_content.rs`); C§6.4
- A change to a workflow file: a run on a `pull_request` event (section "Live runs") — `CLAUDE.md` "Commands" ("A branch gets CI through its pull request only"); C§11.2

## Live runs

This section is method, not a rule. Its source is C§11.2 and C§12 (each live check runs on a `pull_request` event) and the planning decisions D-7 and D-8 in `decisions.md`.

- A node runs in its own checkout on its own branch. That branch is not the head of a pull request, so a push to it starts no workflow. A push to the work branch cancels the run of the pull request of the work branch (`ci.yml:45`), so a check that needs a full run cannot use that pull request while other nodes merge.
- A node with a live check makes a **carrier**: a branch `<node branch>-live` from the node branch, and a draft pull request from the carrier into the work branch, with the title `carrier: <node id> (do not merge)`. Each temporary commit (a probe workflow, a failed test, a changed docs file) goes on the carrier only.
- When the node has its results, it closes the carrier pull request without a merge and deletes the carrier branch. No temporary commit reaches the work branch. The node writes each result in the `## Result` section of its node file.
- A result line has the form `result.<key> = <value> (<evidence>)`. The evidence is the run id and the attempt, or `not-run: <reason>`. A value with `not-run` is the default that the **Premises:** line of the node gives.
- The command that gives the jobs of one attempt is in C§11.2: `gh run view <id> --attempt <n> --json jobs --jq '.jobs[] | [.name, .conclusion, .startedAt, .completedAt] | @tsv'`.

## Delivery

Source: `CLAUDE.md` "Work graphs"; planning decision D-6 in `decisions.md`.

- The delivery pull request deletes `graph.md`, `history.md` and `nodes/` (`CLAUDE.md` "Work graphs"). Before the deletion, the same commit copies each `## Result` section of the node files into `decisions.md`, below a heading with the node id.
- The text of the delivery pull request holds: the section "After the merge" of `decisions.md`; each result line with `not-run`, with its reason; the two times of a full run from CI-5 (C§6.6).
- The checks of C§11.3 and the premise cases P1-3, P1-4, P1-5, P4 and P5 run after the merge or at the next real release. They do not block a node or the delivery.

## Review focus

1. A failed record read taken as "no record": an HTTP failure, an answer with an `errors` member, an answer that lacks one alias — the plan holds each unit for each system, and a warning annotation is printed — test in CI-3 — C§6.6; C§11.1 item 9
2. A result line that can create a false record or a ref outside `refs/ci/pass/`: a unit name with `/`, a hash of 10 digits, an unknown system, four fields, a unit or a hash that the plan does not hold, an evidence commit that is not 40 hex digits, 54 valid lines — dropped with a warning, or nothing is written; the job is green — test in CI-6 (local), CI-8 (C§11.2 item 5) — C§6.6; C§7.17
3. `record` after a failed `scope` or a failed `scope-test` — it writes nothing — test in CI-6 — C§6.6; C§7.18; C§7.19
4. A leg with one failed crate: the next crates run, the result list holds each crate that passed and not the failed one, the `Install script` step runs, the step fails at its end — test in CI-5 (local), CI-8 (C§11.2 item 4) — C§6.6; C§7.4
5. A dependency cycle through a dev-dependency (C-C6) — each crate gets a hash and the computation ends — test in CI-3 — C§6.3; C§11.1 item 6
6. An input that must not propagate: an alone input changes its crate only; a build input changes no `install` hash and no `premises` hash; a changed root tree id with the same crate directories changes the whole-tree crate only — test in CI-3 — C§6.3; C§11.1 items 3, 4, 7
7. Two different input sets that give the same hashed text (a path that looks like a crate name, an absent path against a present one) — each value has a label, and an absent path hashes as `absent` — test in CI-3 — C§6.3; C§11.1 item 8
8. A mutation alias that fails: "the ref exists" is success; each other failure is a warning, does not stop the other aliases, and the script exits 0 — test in CI-6 — C§6.6; C§7.13; C§7.16
9. An empty plan: `test_os` or `premises_os` is `[]` — the job is skipped by its `if`, and the run is green — test in CI-3 (the two lists), CI-8 (C§11.2 item 1) — C§6.6
10. A pull request from a fork — `record` does not start; the `if` of the job compares the head repository with this repository — test in CI-6 (the `if` text), CI-8 (C§11.2 item 9) — C§6.6; C§7.12
11. The prune job with a prefix that is not one of the two values, with 501 old refs, with a ref that is gone already, and with the prefix `refs/ci/probe/` while `refs/ci/pass/` holds old refs — it stops; two batches; success; no ref below `refs/ci/pass/` is deleted — test in CI-4 — C§6.8; C§7.27
12. The scan test after the move: `cargo test -p zygo-scan` runs the tests of `tests/forbidden_content.rs`, and the other tests of `zygo` that use `walkdir` still build — test in CI-2 — C§6.4
13. A result list written on Windows (line ends, the `bash` shell of the step) — each line has three fields and passes the validation, so the Windows units get records — test in CI-8 (C§11.2 item 1: no Windows leg in the second attempt) — C§6.6
14. The release call and the `ci` run on the same commit — they are in different concurrency groups and the two complete — test in CI-7 (C§11.2 item 8) — C§6.7

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| CI-1 | Premise probes on a pull request: P1 cases 1 and 2, alias independence, P2, P3 by a stand-in; the result selects the store | — | TODO | judgment | — |
| CI-2 | The scan test becomes the test target of the new workspace member `zygo-scan` | — | TODO | implementation | — |
| CI-3 | `scope.py`: unit hashes, the record read and the plan output, with the tests of C§11.1 | CI-1, CI-2 | TODO | judgment | — |
| CI-4 | `ci-prune.yml`: the daily deletion of old records, with a local test | CI-1 | TODO | judgment | — |
| CI-5 | `ci.yml` from the plan: triggers, `scope` outputs, one cargo call for each crate, result lists; the diff mode goes away; `CLAUDE.md` CI text | CI-3 | TODO | judgment | — |
| CI-6 | `ci.yml`: the `record` job, with a local test of its script | CI-5 | TODO | judgment | — |
| CI-7 | `release.yml` calls `ci.yml`; `build` needs `ci`; P3 by C§11.2 item 8 | CI-6 | TODO | implementation | — |
| CI-8 | Live acceptance checks by run: C§11.2 items 1 to 5 and 9, on the final `ci.yml` | CI-7 | TODO | judgment | — |

## Log

| Date | Event |
|------|-------|
| 2026-11-30 | Graph created from `docs/specs/2026-11-29-ci-result-cascade-design.md`. Planning decisions and author's calls: `decisions.md`. |
