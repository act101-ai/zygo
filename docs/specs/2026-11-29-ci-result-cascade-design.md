# zygo: CI result cascade and blast-radius scope — design

**Status:** proposed 2026-11-29
**Scope:** `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `scripts/ci/`, one new workspace member. No change to the zygo binary.
**Depends on:** pull request #299 (open on 2026-11-29). It removes the `test` job from `release.yml`. This design assumes that #299 is merged.

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it before approval. Code references are `file:line` at commit `72436b6e`. `C§n` is a section of this document.

---

## 1. Intent

CI takes too long. An agent put the text `[skip ci]` on the v0.4.1 release commit (`8d02cb6d`) to prevent a CI run. The same text then stopped the release workflow on the tag, with no error. GitHub does not start a `push` or `pull_request` workflow when the head commit message holds that text, and a workflow cannot override this.

The operator's requirements **(operator)**:

- A rule that forbids the text is rejected. The pipeline must remove the reason to skip.
- "We don't need to pass the same job on the same code multiple times."
- "Results cascade and tests are scoped by blast radius."
- No brute force. The design must hold as the code grows.

Today the same change is tested up to three times:

1. The pull request run (`ci.yml:24`).
2. The push run on `main` after the merge (`ci.yml:7-8`).
3. The release run: `release.yml:14-30` runs the full matrix again, and `build` needs it (`release.yml:32`). Pull request #299 removes this job.

Measured times of one full run: `test` 15 minutes on Ubuntu, 19 minutes on Windows, 29 minutes on macOS; `premises` 19 minutes on Ubuntu.

## 2. Goals

- **C-G1** No job runs again on code that it passed **(operator)**.
- **C-G2** A result from a pull request run is valid for the push run on `main` and for the release run **(operator)**.
- **C-G3** A change runs the tests of the units that it can change, and of no other unit **(operator)**.
- **C-G4** A release needs no skip marker and repeats no passed test.
- **C-G5** The cost of the scope decision does not grow with the size of the source code.
- **C-G6** Each failure of the mechanism causes more tests, never fewer.

## 3. Non-goals

- Faster individual tests and a faster premise suite. A separate pull request does this work.
- A scope smaller than a crate (C§8).
- Deletion of old pass records. C§6.8 gives the cost and the trigger to start that work.
- Runner image changes as an input. This is the same as today. The schema constant (C§6.3) is the manual reset.
- Cargo feature unification. A crate that is tested together with a different set of crates can build with different features. This is true today too. Example: `crates/zygo/Cargo.toml:8,47` enables `test-hooks` in five other crates when `zygo` is in the selection.
- Protection against a test that passes one time by chance. Such a pass gets a record, as it gets a merge today.

## 4. Constraints

- **C-C1** GitHub skips `push` and `pull_request` workflows for a head commit message with the skip text. No workflow setting changes this.
- **C-C2** The `main` ruleset (id 27936710) targets the default branch only. Its rules are: no deletion, no non-fast-forward, a pull request with one approval. It has no required status check and does not require an up-to-date branch. Merge, squash and rebase are permitted.
- **C-C3** The default workflow token permission is read. `ci.yml:46-47` and `release.yml:5-6` also set `contents: read`.
- **C-C4** The repository is public. A fork can open a pull request. A read of the refs needs no credential.
- **C-C5** On a `pull_request` event, `actions/checkout` gives the merge commit of the pull request head and the base branch. Thus `HEAD` in a pull request run is the tree that a merge makes, if `main` does not move.
- **C-C6** The workspace has a dependency cycle through a dev-dependency: `zygo-results` needs `zygo-mcp` (`crates/zygo-results/Cargo.toml:23`, under `[dev-dependencies]` at line 20) and `zygo-mcp` needs `zygo-results` (`crates/zygo-mcp/Cargo.toml:10`). A hash that is defined by recursion on dependencies does not end.
- **C-C7** One workspace member is not in `crates/`: `zygo-test-edits` in `tools/test-edits` (`Cargo.toml:18`).
- **C-C8** `git ls-remote <remote> <pattern>` filters on the client. Git 2.56.1 sends `command=ls-refs` with no `ref-prefix` line, so the server sends each ref of the repository (309 refs, 1.2 s, measured 2026-11-29).

## 5. Terms

| Term | Meaning |
|---|---|
| Unit | One part of CI that passes or fails as a whole on one system (C§6.2). |
| System | `ubuntu`, `macos` or `windows`. It is the matrix value without `-latest`. |
| Input hash | 64 hex digits. It identifies all inputs of one unit (C§6.3). |
| Pass record | A git ref that says: unit U with input hash H passed on system O (C§6.5). |
| Leg | One matrix job on one system: `test (ubuntu-latest)`, `premises (macos-latest)`. |
| Plan | The output of the `scope` job: for each system, the units to run and their hashes (C§6.6). |
| Evidence commit | The commit that a pass record points to. |

## 6. Decided approach

### 6.1 Principle

**D1 (operator).** No job runs again on code that it passed. Results cascade from a pull request run to the push run on `main` to the release run. Tests are scoped by blast radius.

**D2 (author).** The identity of "the same code" is content. It is not a commit, a branch, a tag or a diff. CI is divided into units. Each unit has an input hash. A job runs a unit only when no pass record exists for (unit, hash, system).

This one mechanism gives the two results:

- Cascade: the same hash on a different ref finds the record, so the unit does not run.
- Blast-radius scope: a hash changes only when an input of the unit changes.

It replaces the diff-base logic of the `scope` job (`ci.yml:71-106`: `BASE_REF`, `github.event.before`, the select-all fallback). The scope does not depend on which commit is compared with which. The `scope` job needs no history: `fetch-depth: 0` (`ci.yml:67`) goes away.

```
 change (pull request, push to main, tag)
    |
    v
 scope (Ubuntu, read token)
    hash each unit from the object ids of HEAD
    read refs/ci/pass/*            -- read fails: plan = run all
    plan = units with no record, for each system
    |
    +--> test leg, one for each system with a crate or install unit in its plan
    |        cargo test -p <crates in the plan>; install-script test if in the plan
    +--> premises leg, one for each system with `premises` in its plan
    +--> scope-test (always; no record)
    |
    v
 record (write token; no checkout; same-repository runs only)
    for each leg that concluded success, and only if scope-test passed:
    create refs/ci/pass/<system>/<unit>/<hash> -> evidence commit
    |
    v
 a later run on any ref with the same hashes finds the records and runs no leg
```

### 6.2 Units

**D3 (author).**

| Unit | What runs | Systems |
|---|---|---|
| One for each workspace member (16 after C§6.4) | `cargo test -p <crate>` | ubuntu, macos, windows |
| `install` | `scripts/test-install.sh` (ubuntu, macos), `scripts/test-install.ps1` (windows) (`ci.yml:154-159`) | ubuntu, macos, windows |
| `premises` | The steps of the `premises` job (`ci.yml:177-192`). Each system keeps its steps: `Premise check tests` runs on Ubuntu only (`ci.yml:181-183`). | ubuntu, macos |

The name of a crate unit is the package name. `install` and `premises` are reserved names: `scope.py` stops with an error if a member has one of them.

There are 53 (unit, system) pairs: 16 x 3 + 3 + 2.

`scope-test` stays a job that always runs (`ci.yml:120-127`, about 2 seconds for 21 tests). It has no record.

### 6.3 Input hash

**D4 (author).** `scripts/ci/scope.py` computes each hash from git object ids of the checked-out `HEAD` tree. A change to a file changes the object id of each folder above it, so one object id identifies a whole folder.

How the script gets the ids: `git rev-parse HEAD^{tree}` for the root, and `git ls-tree HEAD -- <path>...` for all other paths in one call. `git ls-tree` prints no line for a path that does not exist; that path hashes as `absent`. The number of git processes is constant.

The script reads file content only where it does today: the manifests, through `cargo metadata --no-deps` (`scope.py:240`), and `docs/conformance/*.toml` (`scope.py:116-119`). This cost grows with the number of crates, not with the size of the source.

Inputs:

- **Mechanism inputs** (in each unit): the constant `SCHEMA` in `scope.py` (start value 1); `.github/workflows/ci.yml`; `scripts/ci/`.
- **Build inputs** (in each crate unit and in `install`): `Cargo.toml`, `Cargo.lock`, each root entry whose name starts with `rust-toolchain`, `.cargo/`, `.gitattributes`.

The mechanism inputs and the build inputs together are the global inputs. They are today's `ALL_FILES` and `ALL_PREFIXES` (`scope.py:33-34`) with two additions **(author)**:

- `scripts/ci/`: a change to the mechanism must not pass on old records.
- `.gitattributes`: it sets how git writes each file to the work tree (`* text=auto eol=lf`). A change to it can change the bytes that a test reads, with no change to an object id.

Definitions:

- **Own inputs of a crate**: the object id of its manifest directory, and the object id of each `OUTSIDE_READS` path that names the crate (`scope.py:47-74`).
- **Propagating hash of a crate**: SHA-256 of the global inputs and the own inputs of each crate in its dependency closure. The closure is the crate and each workspace member that it reaches through normal, dev and build dependencies (`members_from_metadata`, `scope.py:138-153`). The list is sorted by crate name.
- **Test hash of a crate**: SHA-256 of its propagating hash and the object ids of its alone inputs. The alone inputs are today's `alone_reads`: the `crates/...` paths that `conformance_reads` gives for `zygo-core` (`scope.py:81-121`). An alone input does not go into the hash of a dependent. This keeps today's rule (`scope.py:198-201`). The pass record of a crate unit uses the test hash.
- **`install`**: SHA-256 of the global inputs, the object ids of `scripts/install.sh`, `scripts/install.ps1`, `scripts/test-install.sh`, `scripts/test-install.ps1`, and the propagating hash of crate `zygo`.
- **`premises`**: SHA-256 of the mechanism inputs and the object ids of the paths that `ci.yml:101` names: `scripts/check-premises.sh`, `scripts/test-check-premises.sh`, `scripts/premises/`, `fixtures/`, `docs/premises.md`, `docs/specs/`, each `docs/work/<program>/nodes/`, `docs/live-checks.md`, `docs/conformance.md`. The script lists `docs/work/` to find the programs.

The hashed text is JSON with sorted keys and no optional space, in UTF-8. Each value has a label (the path or the crate name), so two different input sets cannot give the same text.

Notes:

- The definition uses the closure, not the hashes of the direct dependencies, because of the cycle (C-C6). The result is the same: the hash of a crate changes when an input of the crate or of a crate that it needs changes.
- `premises` does not hold the build inputs. Today a change to `Cargo.toml` does not start `premises` (`ci.yml:101`), and `scripts/check-premises.sh` reads no manifest and no crate.
- `install` holds crate `zygo` because `ci.yml:107` sets `install=true` when `zygo` is in the selection. No commit and no comment gives the reason. The install-script tests read no file of `crates/`; the one link is a version rule that `crates/zygo/src/cmd/update.rs:12` shares with the scripts. The rule stays, because it is the safe direction.
- The operator increases `SCHEMA` by one to make each record invalid.

### 6.4 The scan unit

**D5 (author).** The scan test becomes its own unit.

Today `tests/forbidden_content.rs` is a test target of crate `zygo` (`crates/zygo/Cargo.toml:49-51`). It scans each tracked file and each untracked file that git does not ignore (`tests/forbidden_content.rs:38-39`). `SCAN_CRATE` adds `zygo` for a changed file outside `crates/` and `docs/` (`scope.py:178,190-191`). The effect: such a change runs all tests of `zygo`, the slowest crate.

The change:

- A new workspace member `zygo-scan` in `crates/zygo-scan/`. It depends on no other member. It has an empty `src/lib.rs` (cargo needs one target that is not a test) and the test target `forbidden_content`.
- Its dev-dependencies are `regex`, `sha2` and `walkdir`. The test uses `walkdir` by its full path (`tests/forbidden_content.rs:52`) when git is not available.
- The `[[test]]` entry leaves `crates/zygo/Cargo.toml`. The other dependencies of `zygo` stay: other tests of `zygo` use `walkdir` (`crates/zygo/tests/decision_gate.rs:300`).
- The input of the unit is the whole tree: the root tree id. `scope.py` gets a table of whole-tree crates with one entry, `zygo-scan`. The hash of `zygo-scan` is SHA-256 of `SCHEMA` and the root tree id.
- `SCAN_CRATE`, its branch in `select()` and the `OUTSIDE_READS` line `scope.py:73` go away.
- The scan keeps its three systems.

Effects:

- A change outside `crates/` runs the scan (seconds of test time), not all tests of `zygo`.
- Each change to a tracked file changes the root tree id, so the scan runs for each new tree, on three systems. Each system thus has a test leg for each new tree. A leg with the scan only does a checkout, a cache restore and one small test binary.
- The scan now covers `docs/` at the first CI run after a docs change. Today a docs-only change never starts the scan (`scope.py:41`).

The command to run the scan becomes `cargo test -p zygo-scan`. No document, spec or conformance file cites `cargo test -p zygo --test forbidden_content` (`git grep` finds none). The references to the file are `CLAUDE.md:36`, `scripts/check-premises.sh:344`, `tools/test-edits/src/main.rs:2420` and `scripts/ci/scope.py:19,39,73`, `scripts/ci/scope_test.py:73`. If the file stays at `tests/forbidden_content.rs`, only `CLAUDE.md:36` and the two `scripts/ci/` files change.

### 6.5 Pass records

**D6 (author).** A pass record is a git ref in this repository:

```
refs/ci/pass/<system>/<unit>/<hash>   ->   evidence commit
```

The evidence commit is the pull request head commit (`github.event.pull_request.head.sha`) in a pull request run, and `github.sha` in all other runs. In a pull request run the tested tree is the merge commit (C-C5); the head commit is the durable commit that names the run.

Reasons:

- One request reads all records: `git ls-remote origin 'refs/ci/pass/*'`. It needs no token (C-C4).
- A record is not scoped to a branch. An Actions cache that a pull request run makes cannot be read from `main` or from a tag, so the cache cannot carry a result forward.
- A record does not expire.
- A record names its evidence commit.
- A ref outside `refs/heads/` and `refs/tags/` starts no workflow, and a default clone does not fetch it. The `main` ruleset targets the default branch only (C-C2), so it does not apply.

The pattern of `git ls-remote` does not filter on the server (C-C8). The read cost grows with the total number of refs of the repository. C§6.8 gives the limit.

### 6.6 Who reads and who writes

**D7 (author).**

**`scope` job** (read token, Ubuntu). It computes all unit hashes, reads the records and writes the plan. Outputs:

| Output | Content |
|---|---|
| `plan` | JSON. For each matrix value (`ubuntu-latest`, `macos-latest`, `windows-latest`): `args` (the `-p <crate>` words for the crate units with no record, sorted; empty for none), `install` (true or false), `premises` (true or false), `test_units` and `premises_units` (lists of unit and hash for the units that the leg runs). |
| `test_os` | JSON list of the matrix values with a non-empty `args` or `install` true. |
| `premises_os` | JSON list of the matrix values with `premises` true. |

The job prints a table, also to the job summary: unit, system, hash, and `recorded at <commit>` or `run`. It prints the number of record refs and the time of the read.

If the read fails after three tries, the plan holds each unit for each system, and the job prints a warning annotation.

**`test` and `premises` jobs.** As today, with these changes: the matrix is `fromJSON` of `test_os` or `premises_os`; the job has `if: <list> != '[]'` (an empty matrix is an error); each step condition reads `fromJSON(needs.scope.outputs.plan)[matrix.os]` in place of the global `sel` and `install` (`ci.yml:130,143-158,166`). They hold no write token and keep `persist-credentials: false`.

**`record` job** (new).

- `needs: [scope, scope-test, test, premises]` and `if: always()`, with the condition that the head repository is this repository: `github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository`.
- `permissions: contents: write, actions: read`. No checkout. It runs no file of the repository; its script is inline in `ci.yml`.
- It writes nothing unless `scope` and `scope-test` concluded `success`. A failed `scope-test` means that the input table can be incomplete (`ci.yml:116-119`), so a hash from that tree proves nothing.
- It reads the jobs of this run attempt: `GET /repos/{owner}/{repo}/actions/runs/{run_id}/attempts/{run_attempt}/jobs`. It finds a leg by the end of the job name, `test (<matrix value>)` or `premises (<matrix value>)`, because a called workflow puts the name of the calling job before it (`ci / test (ubuntu-latest)`).
- For each leg that concluded `success`, it creates the refs for the units of that leg in the plan. One failed crate fails the leg, so a failed leg gives no record.
- The write is one `git push` of all refs. The job makes an empty repository, fetches the evidence commit only (`--depth=1 --filter=tree:0`) and pushes it to each ref name. Then it reads the refs again. The job passes when each wanted ref exists, with any target. A ref that exists already is success.
- If the job fails, the missing records do not exist and the next run tests those units again. The run is red; a re-run of the failed job repeats the write only.

If Dependabot is enabled later, its pull requests get a read token on a same-repository branch. The condition of the job then also excludes `github.actor == 'dependabot[bot]'`. The repository has no Dependabot configuration today.

### 6.7 Release

**D8 (author).**

- `ci.yml` gets the trigger `workflow_call`.
- `release.yml` gets a first job `ci` with `uses: ./.github/workflows/ci.yml` and `permissions: contents: write, actions: read`. A called workflow cannot hold more permission than the calling job gives, and the `record` job needs the write permission. All other jobs of `ci.yml` stay at `contents: read` (`ci.yml:46-47`).
- `build` gets `needs: ci`.
- On a tag whose units all have records, the call runs `scope`, `scope-test` and `record` only (seconds), and the builds start.
- On a tag with a unit that has no record, the release tests that unit, then builds. A failed test stops the release.
- The `push: main` trigger and the docs paths filters stay (`ci.yml:7-39`).
- The concurrency group becomes `ci-${{ github.workflow }}-${{ github.event.pull_request.number || github.sha }}` (today `ci.yml:44`). In a called workflow, `github.workflow` is the name of the calling workflow. Thus the release call and the push run on the same commit are in different groups and cannot block or cancel each other. The comment at `ci.yml:40-42` changes: a push run is no longer scoped by a diff.

**D9 (author).** The expected release flow:

```
version bump pull request   one full run (the version is in Cargo.toml, a global input:
                            the blast radius of a version change is every crate)
merge                       push run: all recorded, no test leg
tag                         release: all recorded, no test leg
build                       six builds
publish
```

One full test run in place of three.

### 6.8 Growth of the record set

A run writes at most 53 records, and only for hashes that are new. The read cost is linear in the number of refs (C-C8).

Measured on 2026-11-28 and 2026-11-29: 171 and 103 `ci` runs a day. If a run writes 30 records, the set grows by about 3,000 refs a day.

Trigger **(author)**: the deletion work starts when the read in the `scope` job takes more than 5 seconds, or when the repository has more than 100,000 record refs, whichever is first. The `scope` job prints the two values in each run (C§6.6). At the measured rate this is about 5 weeks after the first record. The deletion work is thus the next work item after this one. It is not part of this design, and no part of this design depends on it: a deleted record causes one more test run of its unit, and nothing else.

## 7. Flows

**7.1 Normal pull request.** `scope` hashes the merge tree. The scan unit and each crate unit with a changed hash have no record. The legs run them. `record` writes a ref for each unit of each passed leg.

**7.2 Second run on the same commit.** All hashes have records. `scope`, `scope-test` and `record` run. `record` has an empty list and passes.

**7.3 Re-run of the failed jobs.** GitHub runs the failed leg and the jobs that need it again. `scope` does not run again, so the plan is the same. The failed system runs its units again. The passed systems do not run: their legs are not started, and their records are from the first attempt. `record` runs again and writes the refs of the leg that now passed. If the job list of the new attempt also shows the legs of the first attempt, `record` finds that their refs exist; the result is the same.

**7.4 Re-run of all jobs.** `scope` runs again and finds the records of the passed systems. Only the system that failed has a leg.

**7.5 Pull request rebased on a new `main`, or `main` merged into it.** The tree changes. Only the units whose inputs changed have new hashes. A unit that the pull request and the new commits of `main` do not touch keeps its hash and its record.

**7.6 Push to `main`, `main` did not move after the last pull request run.** The tree of `main` is the tree that the pull request run tested (C-C5). This is true for a merge commit, a squash and a rebase. All units have records. No test leg runs.

**7.7 Push to `main`, `main` moved after the last pull request run.** The merged tree is new. Example: pull request A changed crate X, pull request B changed crate Y, and no dependency connects X and Y. The records of A cover X and the records of B cover Y. A crate Z that needs X and Y has a hash that no run tested, so Z runs. This is exactly the part that no one tested.

**7.8 Tag push.** The `ci` call in `release.yml` does 7.2 when the tag is on a tested tree. If the tag commit has a change that no run tested, the release tests the units of that change. Example: the v0.4.1 tag commit `852240c0` changed only `release.yml`. In this design that commit runs the scan unit and no other unit, then the builds.

**7.9 Tag pushed before the push run on `main` is complete.** The release call finds no record and runs the units itself. This is 7.11.

**7.10 Fork pull request.** `scope` reads the records and plans as usual. The legs run with a read token. `record` does not start. A fork writes no record.

**7.11 Two runs with the same hash at the same time.** The two runs test the unit. The two runs push the same ref name. The first push makes the ref. The second push is a no-op (same commit), moves the ref to its own evidence commit (a fast-forward) or is refused for that ref. In each case `record` then reads the refs, finds the ref and passes. There is no lock. The cost is one repeated test.

**7.12 A failure in a leg.** The leg concludes `failure`. `record` writes nothing for that system. The records of the other systems exist.

**7.13 A cancelled run.** A new commit on a pull request cancels the old run (`ci.yml:45`). `record` has `always()`, so it can run and write the refs of the legs that concluded `success` before the cancel. Those refs are true.

**7.14 The record read fails.** The plan holds all units (C§6.6). The run is a full run. `record` writes as usual, and a ref that exists already is success.

**7.15 The record write fails.** No ref, or some refs. Each ref that exists is true, because the push is made only for passed legs. The next run tests the units with no ref.

**7.16 A change to `scripts/ci/` or to `ci.yml`.** These are mechanism inputs. Each hash changes, so no old record matches. A change to the mechanism cannot use old records to pass. The run is a full run.

**7.17 A docs change that is an input of a unit.** The paths filters stay (D8), so a change to only `README.md` or to a file in `docs/specs/` starts no CI. But `zygo-proxy` reads `README.md` (`scope.py:58`), and `premises` reads `docs/specs/` and `docs/work/<program>/nodes/` (`ci.yml:101`). The hash of that unit is new, so the next CI run of any change tests the unit. Today that test never runs for such a change. The design closes this hole; the next pull request pays the time. This document is such a change: the first run after its merge runs `premises`.

**7.18 Trust boundary.** A person with write access can create a false record with `git push`. That person can already change the workflow, so the record adds no new power. A pull request from a same-repository branch runs the `ci.yml` of that branch, with the write token in `record`; this needs write access too. A fork cannot write: its token is read-only and `record` does not start. The `test` and `premises` jobs run repository code and hold no write token. The `record` job holds the write token and runs no repository code.

## 8. Alternatives rejected

| Alternative | Reason |
|---|---|
| A rule against the skip text | Rejected by the operator. It does not remove the cause. |
| Keep the diff-based scope and add one record for the hash of the whole tree | One record, and simpler. But when `main` moves under a pull request, the merged tree is new and the full scope of the change runs again. A rebase also repeats all units in the scope. |
| Actions cache as the record store | A cache from a pull request run cannot be read from `main` or from a tag. |
| Artifacts as the record store | No write token is necessary. But it needs one upload step and one API query for each unit, and an artifact expires after 90 days at most. It is the fallback of P1 only. |
| Remove the `push: main` trigger | Incorrect when `main` moved under the pull request: no run tested that merged tree (C§7.7). |
| A `workflow_dispatch` trigger on the release as a bypass (closed pull request #297) | It treats the symptom. |
| A scope smaller than a crate (one unit for each test binary) | Cargo gives no sound input set for one test binary. The slow binaries of crate `zygo` are a separate work item. |
| One REST call for each ref in `record` | Up to 53 write requests in one run, about 3,000 a day at the measured rate. GitHub limits the rate of write requests. One `git push` is one request. REST stays the fallback of P1. |
| Record hashes from the direct dependencies of a crate | The workspace has a dependency cycle (C-C6). |

## 9. Files expected to change

| File | Change |
|---|---|
| `.github/workflows/ci.yml` | `workflow_call` trigger; new `scope` step and outputs; matrix and conditions from the plan; new `record` job; concurrency group; comments. |
| `.github/workflows/release.yml` | New `ci` job that calls `ci.yml` with the two permissions; `build` gets `needs: ci`. |
| `scripts/ci/scope.py` | Hashes, record read, plan and table. `SCHEMA`, the whole-tree table and the global input lists come in. `SCAN_CRATE`, `select()`, `changed_files()` and the diff modes go away. |
| `scripts/ci/scope_test.py` | Tests of C§11.1 in place of the `select()` tests. The three `OutsideReads` tests stay; the cover test takes a whole-tree crate as covered. |
| `Cargo.toml` | New member `crates/zygo-scan`. |
| `Cargo.lock` | New package `zygo-scan`. |
| `crates/zygo-scan/Cargo.toml` | New. Test target `forbidden_content` with `path = "../../tests/forbidden_content.rs"`. |
| `crates/zygo-scan/src/lib.rs` | New, empty. |
| `crates/zygo/Cargo.toml` | Lines 49-51 (the `[[test]]` entry) go away. |
| `CLAUDE.md` | Line 14 (what CI runs and when), the crate list (lines 22-31) and line 36 (the owner of the scan test). |

## 10. Left to the builder

- The names of functions and of JSON keys in `scope.py`, and the layout of the table.
- If `tests/forbidden_content.rs` stays in place (the default of this design) or moves into `crates/zygo-scan/`. After a move, the `root()` function (`tests/forbidden_content.rs:32-34`), the path in `file_list` (line 222), `CLAUDE.md:36`, `scripts/check-premises.sh:344` and `tools/test-edits/src/main.rs:2420` must be true.
- If `scope.py` or an inline script holds the record read. The record write is inline in `ci.yml` (C§6.6).
- `--workspace` or the full `-p` list when each member is in the plan. The two select the same packages.
- The number of tries and the wait between tries of the record read (C§6.6 gives three tries).
- Explicit `name:` values for the legs, if the builder wants a simpler match in `record`.

## 11. Acceptance

### 11.1 By command

`python3 scripts/ci/scope_test.py` exits 0 and includes tests that show, on a fixture graph and a fixture table of object ids:

1. A changed object id in a crate directory changes the hash of that crate and of each crate that depends on it, and of no other unit.
2. A changed object id of an outside read changes the hash of each crate that reads it and of their dependents, and of no other unit.
3. A changed global input changes each crate hash and `install`. A changed mechanism input also changes `premises`.
4. A changed alone input changes the hash of its crate only.
5. The same input gives the same hashes on each call.
6. A graph with a dependency cycle gives a hash for each crate.
7. A changed root tree id changes the hash of the whole-tree crate. A change with the same crate directories changes no other crate hash.
8. An absent path and an empty read of the records each give a defined result: `absent` in the hash, and a plan with all units.
9. `test_table_covers_every_outside_read` passes on the real sources.

`cargo test -p zygo-scan` exits 0. `cargo test -p zygo --test forbidden_content` exits with an error (no such target).

`git grep -n SCAN_CRATE` prints nothing.

### 11.2 By run, on the build pull request

`gh run view <id> --json jobs --jq '.jobs[] | [.name, .conclusion] | @tsv'` decides each item.

1. A second run on the same commit (`gh run rerun <id>` after a green run): only `scope`, `scope-test` and `record` have the conclusion `success`; all legs are absent or `skipped`. The run takes less than 2 minutes (`gh run view <id> --json createdAt,updatedAt`).
2. After the merge, with `main` not moved: the push run has no test leg and no premises leg.
3. A tag on that commit: the `release` run has no test leg, and the `build` jobs start.
4. A commit that makes one test fail on one system only: `git ls-remote origin 'refs/ci/pass/<system>/*'` shows no ref with a hash of that run for that system, and shows the refs for the other two systems.
5. A change to one file of a crate with no dependents (`tools/test-edits/`): each system has one test leg, and the `Test` step runs `-p zygo-scan -p zygo-test-edits` only.
6. A pull request from a fork: `record` is `skipped`.

## 12. Premises not confirmed

The builder checks P1 first, before all other work. The check: a pull request from a same-repository branch whose `ci.yml` has a job with `contents: write` that pushes one ref `refs/ci/pass/probe/probe/<hash>`. The builder deletes the probe refs after the check.

| Premise | If yes | If no |
|---|---|---|
| **P1a** A workflow token with `contents: write`, on a `pull_request` event of a same-repository branch, can create a ref under `refs/ci/` with `git push` to a commit that is on `main`. | D6 and D7 as written. | Try `POST /repos/{owner}/{repo}/git/refs`. If that works, `record` uses it, one call for each ref, and takes HTTP 422 "Reference already exists" as success. If that fails too: records are artifacts. Each leg uploads one artifact for each unit, name `pass.<system>.<unit>.<hash>`, as its last step. `scope` reads with `GET /repos/{owner}/{repo}/actions/artifacts?name=<name>` and takes an artifact only when the head repository of its run is this repository. Retention is 90 days. The `record` job and the write permission go away. All other decisions hold. |
| **P1b** The same write works when the evidence commit changes a file in `.github/workflows/` (the probe pull request is such a commit). | D6 as written. | The `scope` job uses `fetch-depth: 2` and sets an output when the pull request changes a file in `.github/workflows/` (`git diff --quiet HEAD^1 HEAD -- .github/workflows`). `record` then writes nothing and prints a notice. The push run on `main` tests in full one time and records with `github.sha`, which is on `main`. Such a change makes each hash new (C§7.16), so the cost is one more full run for a workflow change only. |
| **P2** `git ls-remote origin 'refs/ci/pass/*'` returns the record refs on a runner, with no credential. | D6 as written. | `scope` reads with `GET /repos/{owner}/{repo}/git/matching-refs/ci/pass/` and the read token, with pagination. |
| **P3** When jobs inside a called workflow are skipped and no job failed, the calling job has the result `success`, and `build` with `needs: ci` runs. | D8 as written. | `build` gets `if: ${{ !failure() && !cancelled() }}`. |

## 13. Open questions

None.
