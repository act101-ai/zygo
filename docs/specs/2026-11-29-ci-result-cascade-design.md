# zygo: CI result cascade and blast-radius scope — design

**Status:** approved by operator 2026-11-30
**Scope:** `.github/workflows/ci.yml`, `.github/workflows/release.yml`, one new workflow, `scripts/ci/`, one new workspace member. No change to the zygo binary.

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it before approval. Code references are `file:line` at commit `3fefd031` (`main` on 2026-11-30). `C§n` is a section of this document.

---

## 1. Intent

CI takes too long. An agent put the text `[skip ci]` on the v0.4.1 release commit (`8d02cb6d`) to prevent a CI run. The same text then stopped the release workflow on the tag, with no error. GitHub does not start a `push` or `pull_request` workflow when the head commit message holds that text, and a workflow cannot override this.

The operator's requirements **(operator)**:

- A rule that forbids the text is rejected. The pipeline must remove the reason to skip.
- "We don't need to pass the same job on the same code multiple times."
- "Results cascade and tests are scoped by blast radius."
- No brute force. The design must hold as the code grows.

Before pull request #299, the same change was tested up to three times: the pull request run (`ci.yml:24`), the push run on `main` after the merge (`ci.yml:7-8`), and a full matrix in the release workflow. Pull request #299 is merged. `release.yml` now builds and publishes only (`release.yml:13-15`), so the release has no test gate of its own. This design gives it one that costs seconds when the code is tested already.

Measured times of one full run: `test` 15 minutes on Ubuntu, 19 minutes on Windows, 29 minutes on macOS; `premises` 19 minutes on Ubuntu.

## 2. Goals

- **C-G1** No unit runs again on code that it passed **(operator)**.
- **C-G2** A result from a pull request run is valid for the push run on `main` and for the release run **(operator)**.
- **C-G3** A change runs the tests of the units that it can change, and of no other unit **(operator)**.
- **C-G4** A release needs no skip marker and repeats no passed test.
- **C-G5** The cost of the scope decision does not grow with the size of the source code.
- **C-G6** Each failure of the mechanism causes more tests, never fewer.
- **C-G7** The cost of the record read does not grow with the number of stored records, and the number of stored records has a limit.
- **C-G8** A record exists only for a unit that ran and passed.

## 3. Non-goals

- Faster individual tests and a faster premise suite. A separate pull request does this work.
- A scope smaller than a crate (C§8).
- Runner image changes as an input. This is the same as today. Two resets exist: the schema constant (C§6.3) by hand, and the age limit of a record (C§6.8), which tests each unit again about every 14 days.
- Protection against a test that passes one time by chance. Such a pass gets a record, as it gets a merge today.

## 4. Constraints

- **C-C1** GitHub skips `push` and `pull_request` workflows for a head commit message with the skip text. No workflow setting changes this.
- **C-C2** The `main` ruleset (id 27936710) targets the default branch only. Its rules are: no deletion, no non-fast-forward, a pull request with one approval. It has no required status check and does not require an up-to-date branch. Merge, squash and rebase are permitted.
- **C-C3** The default workflow token permission is read. `ci.yml:46-47` and `release.yml:5-6` also set `contents: read`.
- **C-C4** The repository is public. A fork can open a pull request.
- **C-C5** On a `pull_request` event, `actions/checkout` gives the merge commit of the pull request head and the base branch. Thus `HEAD` in a pull request run is the tree that a merge makes, if `main` does not move.
- **C-C6** The workspace has a dependency cycle through a dev-dependency: `zygo-results` needs `zygo-mcp` (`crates/zygo-results/Cargo.toml:23`, under `[dev-dependencies]` at line 20) and `zygo-mcp` needs `zygo-results` (`crates/zygo-mcp/Cargo.toml:10`). A hash that is defined by recursion on dependencies does not end.
- **C-C7** One workspace member is not in `crates/`: `zygo-test-edits` in `tools/test-edits` (`Cargo.toml:18`).
- **C-C8** `git ls-remote <remote> <pattern>` filters on the client. Git 2.56.1 sends `command=ls-refs` with no `ref-prefix` line, so the server sends each ref of the repository (309 refs, 1.2 s, measured 2026-11-29). `git fetch` with a refspec does send `ref-prefix` (same trace method). `git push` has no such filter: the server sends its full ref list to each push.
- **C-C9** The `ci` workflow had 171 runs on 2026-11-28 and 103 runs on 2026-11-29.

## 5. Terms

| Term | Meaning |
|---|---|
| Unit | One part of CI that passes or fails as a whole on one system (C§6.2). |
| System | `ubuntu`, `macos` or `windows`. It is the matrix value without `-latest`. |
| Input hash | 64 hex digits. It identifies all inputs of one unit (C§6.3). |
| Pass record | A git ref that says: unit U with input hash H ran and passed on system O (C§6.5). |
| Leg | One job on one system: `test` (ubuntu only), `install (windows-latest)`, `premises (macos-latest)`. |
| Plan | The output of the `scope` job: for each system, the units to run and their hashes (C§6.6). |
| Result list | A file that a leg writes: one line for each unit that ran and passed in that leg (C§6.6). |
| Evidence commit | The commit that a pass record points to. |

## 6. Decided approach

### 6.1 Principle

**D1 (operator).** No job runs again on code that it passed. Results cascade from a pull request run to the push run on `main` to the release run. Tests are scoped by blast radius.

**D2 (author).** The identity of "the same code" is content. It is not a commit, a branch, a tag or a diff. CI is divided into units. Each unit has an input hash. A job runs a unit only when no pass record exists for (unit, hash, system).

This one mechanism gives the two results:

- Cascade: the same hash on a different ref finds the record, so the unit does not run.
- Blast-radius scope: a hash changes only when an input of the unit changes.

It replaces the diff-base logic of the `scope` job (`ci.yml:71-106`: `BASE_REF`, `github.event.before`, the select-all fallback) and the docs paths filters (`ci.yml:9-23,25-39`). The scope does not depend on which commit is compared with which. The `scope` job needs no history: `fetch-depth: 0` (`ci.yml:67`) goes away.

```
 change (pull request, push to main, tag) -- each change, docs too
    |
    v
 scope (Ubuntu, read token)
    hash each unit from the object ids of HEAD
    read the records of these hashes by exact name, one git fetch
                                   -- read fails: plan = run all
    plan = units with no record, for each system
    |
    +--> test job (ubuntu only), when the plan holds a crate
    |        one `cargo test -p <crate>` call for each planned crate
    |        result list = the crates that ran and passed -> artifact (always)
    +--> install leg, one for each system with `install` in its plan
    |        install-script test; result list -> artifact (always)
    +--> premises leg, one for each system with `premises` in its plan
    |        result list -> artifact (always)
    +--> check leg, one for each system, when the plan holds the crate zygo
    |        `cargo check --locked -p zygo --bin zygo`, no feature, no test; no result list
    +--> scope-test (always; no record)
    +--> fmt (always; `cargo fmt --all --check`; not a unit, no record; record does not wait for it)
    |
    v
 record (write token; no checkout; same-repository runs only; never red)
    only if scope and scope-test passed; no line for zygo when check did not pass:
    for each line of a result list that is also in the plan:
    create refs/ci/pass/<system>/<unit>/<hash>/r -> evidence commit, one git push
    |
    v
 a later run on any ref with the same hashes finds the records and runs no leg

 ci-prune (daily; write token; default branch only)
    delete each record whose evidence commit is older than 14 days
```

### 6.2 Units

**D3 (author).**

| Unit | What runs | Systems |
|---|---|---|
| One for each workspace member (16 after C§6.4) | `cargo test --locked --no-fail-fast -p <crate>`, one call for each crate | ubuntu |
| `install` | `scripts/test-install.sh` (ubuntu, macos), `scripts/test-install.ps1` (windows) (`ci.yml:154-159`) | ubuntu, macos, windows |
| `premises` | The steps of the `premises` job (`ci.yml:177-192`). Each system keeps its steps: `Premise check tests` runs on Ubuntu only (`ci.yml:181-183`). | ubuntu, macos |

The name of a crate unit is the package name. `install` and `premises` are reserved names. `scope.py` stops with an error if a member has a reserved name or a name that does not match `^[a-z0-9-]+$`.

The crate units run on Linux only **(operator)**: the unit tests of the workspace members do not run on macOS and Windows. `install` and `premises` keep their systems.

There are 21 (unit, system) pairs: 16 + 3 + 2.

`scope-test` stays a job that always runs (`ci.yml:120-127`). It runs each test file of `scripts/ci/`: `python3 -m unittest discover -s scripts/ci -p '*_test.py'` (about 13 seconds on a developer machine, 2026-11-30). It has no record.

### 6.3 Input hash

**D4 (author).** `scripts/ci/scope.py` computes each hash from git object ids of the checked-out `HEAD` tree. A change to a file changes the object id of each folder above it, so one object id identifies a whole folder.

How the script gets the ids of the input paths: one `git cat-file --batch-check` process. It reads one name for each path, `HEAD:<path>`, and `HEAD^{tree}` for the root, and it prints one line for each name: the object id, or `missing` for a path that does not exist; that path hashes as `absent`. The id of a path does not depend on the other paths of the list. The cost grows with the number of input paths, not with the size of the tree. `git ls-tree HEAD -- <path>...` is not used: when the list holds a folder and also a path below it, it prints the path below and no line for the folder. A second process gives the top-level entries of each member folder, for the split of the own inputs below: `git ls-tree -z HEAD <folder>/ ...`, with one name for each member folder. It prints each entry of each named folder with its mode and its object id (`top_entries`). These come from the revision too, not from the work tree. A non-zero exit of this call, or output that is not a list of entries of the named folders, stops the script with an error; it never gives a hash. The lists stay correct only when no named folder is in another named folder, so a member folder that holds the folder of another member, or is in one, is not in the call: its whole folder is a propagating input. The number of git processes is constant (two).

The script reads file content only where it does today: the manifests, through `cargo metadata --no-deps` (`plan_main`), and `docs/conformance/*.toml` (`conformance_reads`). This cost grows with the number of crates, not with the size of the source.

Inputs:

- **Mechanism inputs** (in each unit): the constant `SCHEMA` in `scope.py` (start value 1; 2 since the test folders of a crate are alone inputs); `.github/workflows/ci.yml`. `scripts/ci/` is no input of a unit since 2026-12-02 (C-G3): a file of the CI scripts cannot change the result of a leg, and the `scope-test` job runs their tests on each run. A change to the form of the hash increases `SCHEMA`.
- **Build inputs** (in each crate unit): `Cargo.toml`, `Cargo.lock`, each root entry whose name starts with `rust-toolchain`, `.cargo/`, `.gitattributes`.

The mechanism inputs and the build inputs together are the global inputs. They are today's `ALL_FILES` and `ALL_PREFIXES` (`scope.py:33-34`) with one addition **(author)**:

- `.gitattributes`: it sets how git writes each file to the work tree (`* text=auto eol=lf`). A change to it can change the bytes that a test reads, with no change to an object id.

Definitions:

- **Own inputs of a crate**: the inputs of the crate that are also inputs of each crate that needs it. They are: the mode and the object id of each top-level entry of its manifest directory but `tests`, `benches` and `examples` (the table `TEST_FOLDERS`), each with its name (the mode, because a file that becomes executable, or that a link with the same blob replaces, changes no object id of the entry); and the object id of each `OUTSIDE_READS` path that names the crate. Thus `src/`, `Cargo.toml`, `build.rs` and each other top-level entry (a data folder, for example) are own inputs, and the three test folders are not: by the rule of cargo, a crate that needs crate A builds the library of A and not the test, bench and example targets in the `tests/`, `benches/` or `examples/` of A. The rule has exceptions, which the `OUTSIDE_READS` entries below keep as own inputs. The whole manifest directory stays an own input in three cases, each of which gives more inputs and never fewer: a member in the repository root (its directory is the root tree), a whole-tree crate (C§6.4), and a member folder that is not in the `git ls-tree` call above. `OUTSIDE_READS` holds the propagating reads: a (path, crate) pair is in it when a file of the crate outside its three test folders reads the path, that is a file in `src/` (also inside `#[cfg(test)]`), `build.rs` or `Cargo.toml`. A file in a test folder that is part of the crate outside its tests is such a path: `crates/zygo-launch/Cargo.toml` gives `tests/stub_agent/stub.rs` and `tests/stub_hook/stub.rs` as the paths of two `[[bin]]` targets (the tests of `zygo` build and run `stub-agent`), and `crates/zygo/src/cmd/compact.rs` and `up.rs` take `crates/zygo/tests/dead_port` with `#[path]`. `OUTSIDE_READS` has no entry for the whole of `fixtures/`: each folder `fixtures/<folder>` has its own entries, with the crates that read it (pull request #310). Thus a fixtures folder is an input only of the crates that read it, and of the crates that need a crate whose `src/` reads it.
- **Propagating hash of a crate**: SHA-256 of the global inputs and the own inputs of each crate in its dependency closure. The closure is the crate and each workspace member that it reaches through normal, dev and build dependencies (`members_from_metadata`). The list is sorted by crate name.
- **Test hash of a crate**: SHA-256 of its propagating hash and the object ids of its alone inputs. An alone input does not go into the hash of a dependent. The pass record of a crate unit uses the test hash. The alone inputs of a crate are: (1) its whole manifest directory, thus its `tests/`, `benches/` and `examples/`; (2) each `ALONE_READS` path that names the crate; (3) for `zygo-core`, the `crates/...` and `fixtures/...` paths that `conformance_reads` gives (the `fixtures/...` paths since pull request #310). `ALONE_READS` holds the test-only reads: a (path, crate) pair is in it when each read of the path by the crate is in a file in the crate's `tests/`, `benches/` or `examples/`. One path can be in the two tables with different crates: `src/prompt.rs` of `zygo-hooks` reads `fixtures/claude-code` (a propagating read), and only tests of `zygo-redact` read it (an alone read). The reason for the two classes: a file that only the tests of a crate read cannot change the test result of a crate that needs it. Examples: a change in `crates/zygo-launch/tests/stub_launch.rs` changes the hash of `zygo-launch` and not of `zygo`; a change in `docs/specs/2026-11-18-zygo-design.md`, which only `crates/zygo-config/tests/builtin.rs` reads, changes the hash of `zygo-config` and of no crate that needs it. `zygo-core` has the whole of `crates/` in `ALONE_READS`: `crates/zygo-core/tests/client_boundary.rs` reads each `crates/*/src/**/*.rs` file. Thus a change in each crate, also in its test folders, runs the tests of `zygo-core`, and not the tests of its dependents. `zygo-workspace` has the folders `crates/zygo-mcp`, `crates/zygo-hooks`, `crates/zygo-launch` and `crates/zygo` in `ALONE_READS`: `crates/zygo-workspace/tests/mux.rs` (`mux_one_construction_site`) reads these folders and its own for the text `Tmux::new`, and only a crate that depends on `zygo-workspace` can name the type. `scope_test.py` fails when a crate that depends on `zygo-workspace` is missing from the folder list of `mux.rs` or from the table. The guards are in `scope_test.py`. They read text and do not follow the code. (1) The scan (`test_table_covers_every_outside_read`) finds these read forms and keeps the file that holds each: `include!`, `include_str!` and `include_bytes!` with a literal path; `#[path = "…"]` and `#[cfg_attr(…, path = "…")]`; a literal with `../` on a `CARGO_MANIFEST_DIR` line or on one of the next two lines; a literal joined to a root helper with one of five known names; a `path = "…"` line and the build script in `Cargo.toml`. It fails when: a crate reads a path that no table gives to it; a file outside the test folders of a crate reads a path that only `ALONE_READS` covers; a crate reads a file in the test folders of another crate and no table names that path for the reading crate, also when it needs that crate; a file outside the test folders of a crate reads a file in the crate's own test folders and `OUTSIDE_READS` does not name it. (2) The literal guard reads each string literal of each text file of a crate. It fails when a path word of a literal names an existing test folder (from the folder of the file, the crate folder, the folder above it or the repository root, or through the folder name of a member in a literal of the same line) and no table gives the named path to the crate: for a file outside the test folders, a test folder of its own crate or of another crate, with `OUTSIDE_READS` as the only cover; for a file in the test folders, a test folder of another crate. This covers the forms that the scan does not read, for example `concat!(env!("CARGO_MANIFEST_DIR"), "/tests/x.rs")`, `.join("tests/x.rs")`, `.parent().unwrap().join("zygo-hooks/tests/golden")` and `PathBuf::from("../zygo-hooks/tests/x")`. (3) A tracked symbolic link in a crate folder fails. (4) A cargo call that names a package or a target fails: a literal `--example`, `--bin`, `--test`, `--bench`, `--package` or `--manifest-path`, the pair `"-p", "<member>"`, or such a command in one literal. A literal, a link or a cargo call that a person has judged is in a list in `scope_test.py` with its reason; on 2026-11-30 the lists hold no literal, no link and five files with a cargo call (one real call, `cargo build -p zygo-launch --bin stub-agent` in `crates/zygo/tests/common/mod.rs`, whose source `OUTSIDE_READS` has; four texts that no test runs). One test file is judged by hand: `crates/zygo/tests/definition_hooks.rs` joins `crates` to the repository root and reads only `Cargo.toml` and `src/` of the crates that it names, so the test folders of those crates are no input of `zygo`. The judgment covers only the read of `crates` and of a member folder in it; each other read of that file goes through the guards, and a test checks each line of the file and fails on a literal with a test-folder name, on a `..` after `src`, and on each form of a `crates` path that is not one of the judged forms. A second table test fails when an entry of a fixtures folder is not necessary. What the guards do not catch: a path that the code builds at run time with no literal that names the test folder (a folder name from a variable, an environment variable or a directory listing; a walk of a whole crate folder from a base that the scan does not know); the name of a test folder and the name of the member in literals on different lines, joined to an unknown base; a cargo call whose package or target is a variable, or that a script outside the crate folders makes; a read by a tool that a test runs; a literal in a file that is not UTF-8 text; a test folder with no tracked file. For these forms the tables are the only record, and a missing `OUTSIDE_READS` entry gives fewer tests: a dependent does not run. In the other direction the mistakes are safe: a pair that is in `OUTSIDE_READS` without need, and a false failure of a coarse guard, give more tests or a red `scope-test` job, never a skipped unit.
- **`install`**: SHA-256 of the mechanism inputs and the object ids of `scripts/install.sh`, `scripts/install.ps1`, `scripts/test-install.sh`, `scripts/test-install.ps1` and `crates/zygo/src/cmd/update.rs`.
- **`premises`**: SHA-256 of the mechanism inputs and the object ids of the paths that `ci.yml:101` names: `scripts/check-premises.sh`, `scripts/test-check-premises.sh`, `scripts/premises/`, `fixtures/`, `docs/premises.md`, the spec files that a premise script names, each `docs/work/<program>/nodes/`, `docs/live-checks.md`, `docs/conformance.md`. The script lists `docs/work/` to find the programs. The spec files are six: `docs/specs/2026-11-18-zygo-design.md`, `2026-11-20-workspaces-design.md`, `2026-11-21-statusline-hud-design.md`, `2026-11-24-mail-sync-design.md`, `2026-11-24-session-text-design.md` and `2026-11-25-client-model-design.md`. No premise script reads `docs/specs/` as a whole, so a change to a different spec file does not run `premises`. A test in `scope_test.py` reads `scripts/check-premises.sh`, `scripts/test-check-premises.sh` and each file of `scripts/premises/`, and fails when the spec files that they name are not exactly this list, or when a script reads the folder with a pattern.

The hashed text is JSON with sorted keys and no optional space, in UTF-8. Each value has a label (the path or the crate name), so two different input sets cannot give the same text.

Notes:

- The definition uses the closure, not the hashes of the direct dependencies, because of the cycle (C-C6). The result is the same: the hash of a crate changes when an input of the crate or an own input of a crate that it needs changes. Two crates of one cycle have the same propagating hash and different test hashes: each has its own manifest directory as an alone input.
- `premises` does not hold the build inputs. Today a change to `Cargo.toml` does not start `premises` (`ci.yml:101`), and `scripts/check-premises.sh` reads no manifest and no crate.
- `install` does not hold crate `zygo`. Today `ci.yml:107` runs the install tests when `zygo` is in the selection, and no commit gives the reason. The install scripts and their tests read no file of `crates/` and no build output: the tests make stub binaries (`scripts/test-install.sh:28-34`, `scripts/test-install.ps1:19`). The one link is the version rule that `crates/zygo/src/cmd/update.rs:12` shares with the scripts. That file is the input. `install` holds no build input for the same reason.
- The `premises` list is fixed. `scripts/check-premises.sh:275-282` opens each path that the evidence text of `docs/premises.md` cites, if it starts with `fixtures/`, `docs/` or `scripts/`. A test in `scope_test.py` reads `docs/premises.md` with the same pattern and fails when a cited path is outside the list. On 2026-11-30 each cited path is inside the list.
- The operator increases `SCHEMA` by one to make each record invalid.

### 6.4 The scan unit

**D5 (author).** The scan test becomes its own unit.

Today `tests/forbidden_content.rs` is a test target of crate `zygo` (`crates/zygo/Cargo.toml:49-51`). It scans each tracked file and each untracked file that git does not ignore (`tests/forbidden_content.rs:38-39`). `SCAN_CRATE` adds `zygo` for a changed file outside `crates/` and `docs/` (`scope.py:178,190-191`). The effect: such a change runs all tests of `zygo`, the slowest crate.

The change:

- A new workspace member `zygo-scan` in `crates/zygo-scan/`. It has a `src/lib.rs` with no code, only one empty line, which is the form that rustfmt gives an empty file (cargo needs one target that is not a test) and the test target `forbidden_content`. Its one dependency on a member is the dev-dependency `zygo-config`: the test calls `zygo_config::builtin_patterns()` (`tests/forbidden_content.rs:118,185`). The closure of `zygo-config` is `zygo-config` and `zygo-core`.
- Its dev-dependencies are `regex`, `sha2`, `hex`, `walkdir`, `tempfile` and `zygo-config`. The test uses `hex::encode` (`tests/forbidden_content.rs:77`), `tempfile::tempdir()` (line 199) and, when git is not available, `walkdir` by its full path (line 52). The scan is not made weaker: it keeps each check that it has today.
- The `[[test]]` entry leaves `crates/zygo/Cargo.toml`. The other dependencies of `zygo` stay: other tests of `zygo` use `walkdir` (`crates/zygo/tests/decision_gate.rs:300`).
- The input of the unit is the whole tree: the root tree id. `scope.py` gets a table of whole-tree crates with one entry, `zygo-scan`. The hash of `zygo-scan` is SHA-256 of `SCHEMA` and the root tree id. The root tree id holds each file of the tree, so it also holds the inputs of `zygo-config` and of its closure, as the closure rule of C§6.3 requires.
- `SCAN_CRATE`, its branch in `select()` and the `OUTSIDE_READS` line `scope.py:73` go away.
- The scan runs on ubuntu, as each crate unit does (C§6.2).

Effects:

- A change outside `crates/` runs the scan (seconds of test time, after the build of `zygo-config` and `zygo-core`), not all tests of `zygo`.
- Each change to a tracked file changes the root tree id, so the scan runs for each new tree, on ubuntu. The Ubuntu test leg thus runs for each new tree. A leg with the scan only does a checkout, a cache restore, the build of `zygo-config` and `zygo-core` (from the cache when they did not change) and one test binary. This is much less than all tests of `zygo`.
- The scan covers `docs/` in the run of the docs change (C§6.7, D11). Today a docs-only change never starts the scan (`scope.py:41`).

The command to run the scan becomes `cargo test -p zygo-scan`. No document, spec or conformance file cites `cargo test -p zygo --test forbidden_content` (`git grep` finds none). The references to the file are `CLAUDE.md:36`, `scripts/check-premises.sh:344`, `tools/test-edits/src/main.rs:2420` and `scripts/ci/scope.py:19,39,73`, `scripts/ci/scope_test.py:73`. If the file stays at `tests/forbidden_content.rs`, only `CLAUDE.md:36` and the two `scripts/ci/` files change.

### 6.5 Pass records

**D6 (author).** A pass record is a git ref in this repository:

```
refs/ci/pass/<system>/<unit>/<hash>/r   ->   evidence commit
```

The evidence commit is the pull request head commit (`github.event.pull_request.head.sha`) in a pull request run, and `github.sha` in all other runs. In a pull request run the tested tree is the merge commit (C-C5); the head commit is the durable commit that names the run.

Reasons:

- A record has an exact name that the reader can compute. The reader asks for the names that it needs and for no other (C§6.6). The read cost depends on the number of units, not on the number of stored records.
- The last part of the name is the fixed letter `r`. The read is a `git fetch` with one refspec for each name, and a refspec for a ref that does not exist stops the whole fetch with an error. A refspec with a pattern (`<name>/*`) does not: it gives each ref that matches, or none. The part `r` makes each record a ref below `<name>/`, so the pattern has something to match.
- A record is not scoped to a branch. An Actions cache that a pull request run makes cannot be read from `main` or from a tag, so the cache cannot carry a result forward.
- A record does not expire by a rule of the platform. Its life is set by this design (C§6.8).
- A record names its evidence commit.
- A ref outside `refs/heads/` and `refs/tags/` starts no workflow, and a default clone does not fetch it. The `main` ruleset targets the default branch only (C-C2), so it does not apply.

The record read does not use `git ls-remote`: its pattern does not filter on the server (C-C8). It does not use the GraphQL API: GitHub GraphQL does not accept and does not return a ref below `refs/ci/`. `createRef` answers "is not a valid ref name", and `ref(qualifiedName:)` gives `null` for a ref that exists (run 46388848188, 2026-11-30). No part of this design uses GraphQL.

The cost of the store: each `git push` to the repository, from a developer or from a workflow, gets the full ref list from the server (C-C8). The write of `record` is such a push. One record is a line of about 140 bytes in that list. C§6.8 sets the limit, and the measurement of C§11.3 item 4 gives the real size.

### 6.6 Who reads and who writes

**D7 (author).**

**`scope` job** (read token, Ubuntu). It computes all unit hashes first. This gives at most 21 record names. Then it reads those records and writes the plan.

The read is one `git fetch` in an empty scratch repository, with one refspec for each name and one sentinel refspec:

```
git fetch --depth=1 --filter=tree:0 --no-tags <remote> \
    'refs/ci/pass/<system>/<unit>/<hash>/*:refs/got/0/*' \
    'refs/ci/pass/<system>/<unit>/<hash>/*:refs/got/1/*' \
    ... \
    'refs/heads/<default branch>:refs/got/sentinel'
```

`git fetch` sends one `ref-prefix` line for each refspec (C-C8), so the server sends only the refs that match. The fetch gets one commit, with no files, for each ref that matches. Probe of 2026-11-30 against github.com with git 2.56 and protocol v2: the packet trace shows one `ref-prefix` line for each refspec, the server sent no other ref line, and the client got 1 object for 1 ref that matched. The read is one network call. It uses no API, so no API rate limit applies, and its cost does not grow with the number of stored records.

After the fetch, `refs/got/<n>/r` exists for each name that has a record, and its value is the evidence commit. A name with no such ref has no record.

The sentinel: when no refspec matches, `git fetch` exits with status 1 and prints no message (same probe). The sentinel refspec is the head of the default branch, which always matches. Thus a good read is: exit status 0, and `refs/got/sentinel` exists. Each other result is a failed read.

The fetch uses the workflow token (`contents: read`). The token comes in through the environment and goes to git as an `http.extraheader` in the environment (`GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_0`, `GIT_CONFIG_VALUE_0`). It is not in a remote URL and the script never prints it. A pull request from a fork has a read token, so its read works too.

Outputs:

| Output | Content |
|---|---|
| `plan` | JSON. For each matrix value (`ubuntu-latest`, `macos-latest`, `windows-latest`): `system`; `crates` (the crate units with no record, each with its hash, sorted by name); `install` (the hash, or null); `premises` (the hash, or null). |
| `test_os` | JSON list of the matrix values with a non-empty `crates`. The `crates` of `macos-latest` and of `windows-latest` are always empty (C§6.2), so the list is `["ubuntu-latest"]` or `[]`. |
| `test_shards` | JSON list of the shards of the `test` job: `[{"id": <n>, "crates": [{"name", "hash"}, ..]}]`. Each crate of `plan["ubuntu-latest"].crates` is in exactly one shard, no shard is empty, and the list has at most 4 shards (`MAX_TEST_SHARDS`). `scope.py` fills the shards by a weight table that it holds (`TEST_WEIGHTS`, seconds of one `cargo test -p <crate>`): the heaviest crate first, each into the shard with the least expected time. A shard with a `DEFAULT_SET_CRATES` crate counts one plugin build (`PLUGIN_BUILD_SECONDS`). A crate that is not in the table has the weight `DEFAULT_TEST_WEIGHT`. The list is `[]` when the plan holds no crate. |
| `install_os` | JSON list of the matrix values with `install`. |
| `premises_os` | JSON list of the matrix values with `premises`. |

The job prints a table, also to the job summary: unit, system, hash, and `recorded at <commit>` or `run`.

The read fails when the fetch exits with a status that is not 0, or when the sentinel ref is missing after it. After three failed tries, the plan holds each unit for each system, and the job prints a warning annotation. The job never takes a failed read as "no record for some names".

**`test` job.** It runs on `ubuntu-latest` only. Its matrix is `shard`, `fromJSON` of `test_shards`, with `fail-fast: false`: a failed shard does not stop the other shards. It has `if: needs.scope.outputs.test_os != '[]'`: it starts only when the plan of ubuntu holds a crate. It holds no write token and keeps `persist-credentials: false`. The shard comes in through `env` (`SHARD`). Each shard job reads the cache and, when its shard holds a `DEFAULT_SET_CRATES` crate, builds the plugins itself. Steps:

1. Checkout, the cargo cache and libdbus. The cache step (`Swatinem/rust-cache`) has `shared-key: test` and `save-if: false`: the job reads the cache that the `cache` job saved on `main`, and it does not save.
2. `Test`: for each crate of the shard, in the order of the shard, one call `cargo test --locked --no-fail-fast -p <crate>`. After a call that passes, the step adds the line `<system> <unit> <hash>` to the result list. After a call that fails, the step continues with the next crate. At its end the step fails if a call failed. The step also fails, before each call, when it cannot read the shard or the shard holds no crate: a job that started must not pass with no test.
3. Upload of the result list as an artifact, with `if: always()`, `if-no-files-found: ignore` and a retention of 1 day. The name is `ci-result-test-<shard id>-<run attempt>`, so each shard has its own list.

A shard job fails when a step failed. Thus a failed crate makes its shard job and the run red, and each result list holds each crate that ran and passed in its shard. The `record` job reads all lists (`ci-result-*-<run attempt>`): a crate of a failed shard that did not pass has no line, so it gets no record, and a crate that passed in that shard does.

**`install` job.** The matrix is `fromJSON` of `install_os`; the job has `if: needs.scope.outputs.install_os != '[]'` (an empty matrix is an error). It holds no write token and keeps `persist-credentials: false`. It has no Rust step. Its steps: checkout; the install-script test of its system (C§6.2); a step that adds the `install` line to the result list, which runs only when each step before it passed; the upload step, with the name `ci-result-install-<matrix value>-<run attempt>`. The line comes in through `env`, from the `system` and `install` values of the plan for the matrix value.

**`premises` job.** The matrix is `fromJSON` of `premises_os`, with the same `if` form. The steps stay (`ci.yml:174-192`). A new step after them adds the `premises` line; it runs only when each step before it passed. The upload step is the same, with the name `ci-result-premises-<matrix value>-<run attempt>`.

A result list is a text file. Each line is `<system> <unit> <hash>`: three fields with one space between them, and LF at the end.

**`check` job** (CI-1, phase 11). It builds the release binary with no test feature on `ubuntu-latest`, `macos-latest` and `windows-latest`. The dev-dependency `zygo = { path = ".", features = ["test-hooks", "stub-agent"] }` turns the test features on in each test build, and the test shards run on Linux only, so no earlier job found a `cfg(feature = "test-hooks")` gap or a macOS or Windows compile error; the first build of that kind was in `release.yml`, after the tag. The matrix is `fromJSON` of the output `check_os`, with the `if` form of `install`. `scope.py` gives `check_os` as the three systems when the crate `zygo` is in the plan and `[]` when it is not. The hash of `zygo` covers each input of the binary (it depends on each member but `zygo-scan`), so a second run on the same commit and a release call whose units all have records start no leg. Each leg runs one call, `cargo check --locked -p zygo --bin zygo`, on the native target of the runner, with no `--features` and no test. The Linux leg installs `libdbus-1-dev` and `pkg-config` and reads the shared Rust cache (`shared-key: test`, `save-if: false`); the macOS and Windows legs have no cache. A leg writes no result list. `test` (the required check) needs `check` and fails when `check` failed; it passes when `check` passed or was skipped. `record` needs `check` and reads `needs.check.result` as `RECORD_CHECK`: when it is not `success` or `skipped`, the script writes no record for the unit `zygo` and writes the other records, so the next run checks again.

**`cache` job** (new). It runs on a `push` to `main` only (`if: github.event_name == 'push'`), on Ubuntu, with no write token and `persist-credentials: false`. Steps: checkout; `Swatinem/rust-cache` with `shared-key: test`; and, only when the output `cache-hit` of that step is not `true`, libdbus and `cargo test --workspace --locked --no-run`. The action saves the cache at the end of the job, one time for each new key (the key holds a hash of the manifests, `Cargo.lock` and the toolchain file). With a cache for the key, the job ends after the restore. Reason: with the pass records, the push run on `main` mostly runs no test, so the `test` job cannot keep the cache of `main` fresh; a pull request cannot read the cache of a different pull request; and the first save for a key fixes the content of the cache, so a run that planned one crate would save a small cache. The job has no record, and `record` does not need it. Not measured: the cargo calls of the `test` job, one for each crate, can compile some dependencies again, because the feature set of a dependency in the build of one crate can differ from its set in the workspace build.

**`record` job** (new).

- `needs: [scope, scope-test, test, install, premises]` and `if: always()`, with the condition that the head repository is this repository: `github.event_name != 'pull_request' || github.event.pull_request.head.repo.full_name == github.repository`.
- `permissions: contents: write`. No checkout: the empty repository of the write holds one commit object and no file. It runs no file of the repository; its script is inline in `ci.yml`.
- `continue-on-error: true` on the job, and the script exits 0 in each case. `record` never makes a run red and never stops a release. Each problem is a warning annotation.
- Input. The plan, the results of `scope` and `scope-test`, and the evidence commit come in through `env`. The result lists come in as files (`actions/download-artifact`, pattern `ci-result-*-<run attempt>`, so a list of an earlier attempt is not read). No expression is put into the text of the script.
- It writes nothing unless `scope` and `scope-test` have the result `success`. A failed `scope-test` means that the input table can be incomplete (`ci.yml:116-119`), so a hash from that tree proves nothing.
- Validation. A line is used only when it has three fields, the system is one of `ubuntu`, `macos`, `windows`, the unit matches `^[a-z0-9-]+$`, the hash matches `^[0-9a-f]{64}$`, and the plan holds the same unit with the same hash for that system. The evidence commit must match `^[0-9a-f]{40}$`. All other input is dropped with a warning. The warning gives the reason and not the text of the line, because the line comes from a job that runs code of the repository. The same line in two lists counts one time. More than 21 lines after validation: the job writes nothing. 21 is the number of (unit, system) pairs (C§6.2); a test in `scripts/ci/workflow_test.py` fails when the workspace has a different number of pairs, so a new member cannot stop the records without a failed test.
- A record is written only for a line of a result list. `record` reads no job conclusion and no job name. A planned unit that is in no list gets no record, if it failed or not: a skipped step, a wrong key in the plan, a lost artifact.
- Write. The job makes an empty repository and fetches the evidence commit with `--depth=1 --filter=tree:0` (one commit, no files). One `git push --porcelain` then holds one refspec `<evidence commit>:refs/ci/pass/<system>/<unit>/<hash>/r` for each record. The push is not atomic, so a ref that the server rejects does not stop the others. The push has no force. The script reads the status of each ref from the porcelain output: a new ref is written; a ref that exists already at the same commit is success (present); a ref that exists at a different commit is rejected by git (`[rejected]`), because a different run wrote that record first: the record exists and stays as it is, and the script counts it as present, with a log line and no warning; a ref that the server rejects (`[remote rejected]`) is a warning (refused): that record does not exist, and the next run tests that unit again. A failed fetch or a failed push is a warning. Cost: the push gets the full ref list from the server (C-C8, C§6.5); the server has the commit already, so the push sends no file. The measurement of C§11.3 item 4 gives this cost.
- Token. The write token comes in through the environment and goes to git as an `http.extraheader` in the environment (`GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_0`, `GIT_CONFIG_VALUE_0`). It is not in a remote URL, because git prints the URL, and the script never prints it.
- The job prints the number of records written, present and refused, and the number of lines dropped. It prints one line `record write request: git push, <n> refspecs` for the push.

If Dependabot is enabled later, its pull requests get a read token on a same-repository branch. Each write is then refused, with one warning, and the run stays green. The repository has no Dependabot configuration today.

One call for each crate **(operator, R1)** has these effects:

- A failed or unstable crate does not discard the passes of the other crates of the leg.
- A cancelled leg records what it finished, if its upload step ran.
- Each crate is always tested alone, so its features do not depend on the other crates of the plan. Example: `crates/zygo/Cargo.toml:8,47` enables `test-hooks` in five other crates when `zygo` is in the same call. With one call for each crate, the record of `zygo-config` always means the same build.
- Cost: cargo can build a dependency one more time when two calls need it with different features, and each call has its own start time. The builder measures the time of one full run before and after, and reports it in the build pull request.

**`fmt` job** (no token use, Ubuntu). It runs `cargo fmt --all --check` on each workflow start, with no `needs` and no condition. It is not a unit: it has no hash, no result list and no record, and `record` does not need it. `rustfmt.toml` is an input of no unit but the whole-tree scan; the `rustfmt` component in `rust-toolchain.toml` is in a build input.

### 6.7 Triggers and release

**D8 (author).**

- `ci.yml` gets the trigger `workflow_call`.
- `release.yml` gets a first job `ci` with `uses: ./.github/workflows/ci.yml` and `permissions: contents: write`. A called workflow cannot hold more permission than the calling job gives, and the `record` job needs the write permission. All other jobs of `ci.yml` stay at `contents: read` (`ci.yml:46-47`).
- `build` (`release.yml:15`) gets `needs: ci`. The comment at `release.yml:13` changes.
- On a tag whose units all have records, the call runs `scope`, `scope-test`, `fmt` and `record` only (seconds; no `check` leg, because `zygo` has a record), and the builds start.
- On a tag with a unit that has no record, the release tests that unit, then builds. A failed test stops the release. `record` cannot stop it (C§6.6).
- The `push: main` trigger stays.
- The concurrency group becomes `ci-${{ github.workflow }}-${{ github.event.pull_request.number || github.sha }}` (today `ci.yml:44`). In a called workflow, `github.workflow` is the name of the calling workflow. Thus the release call and the push run on the same commit are in different groups and cannot block or cancel each other. The comment at `ci.yml:40-42` changes: a push run is no longer scoped by a diff.

**D11 (author; this changes what the operator sees).** The docs paths filters go away, for `push` and for `pull_request` (`ci.yml:9-23,25-39`). Each change starts the workflow, a docs-only change too.

Reason: with the filters, a docs-only merge leaves a tree on `main` that no run tested. The scan never read the new text. A unit that reads the changed file (`README.md` is an input of `zygo-proxy`, `scope.py:58`) has a new hash and no record. The next pull request, which did not make the change, or the release pays for the test and can go red from it. Flow D9 ("tag: all recorded") is then false after a docs-only merge.

The hash now decides the cost of a docs change:

- `scope`, `scope-test`, `fmt` and `record`: seconds.
- The scan unit on ubuntu, because the tree is new.
- Only the units that read the changed file. `README.md`: `zygo-proxy` only, because only a test of `zygo-proxy` reads it (C§6.3). A spec file that a premise script names (C§6.3) or a work node file: `premises`. A file that no table names: no other unit.

What the operator sees: a docs-only pull request now has a CI run with one short test leg. `CLAUDE.md:14` says that such a change starts no CI; the build corrects it.

**D9 (author).** The expected release flow:

```
version bump pull request   one full run of the crate units (the version is in Cargo.toml,
                            a build input: the blast radius of a version change is every crate)
merge                       push run: all recorded, no leg
tag                         release: all recorded, no leg
build                       six builds
publish
```

One full test run in place of three.

### 6.8 Deletion of old records

**D10 (operator).** Deletion is part of this design. A scheduled workflow deletes each record whose evidence commit has a committer date older than 14 days.

The failure that it prevents: a ref count with no limit. A run writes up to 21 refs, and nothing else removes them. The cost of each ref is real and it is not in the record read: each `git push` of each developer gets the full ref list (C§6.5), and so does each operation that lists refs (`git ls-remote`, a mirror clone).

The workflow, `.github/workflows/ci-prune.yml`:

- Triggers: `schedule`, one time a day, and `workflow_dispatch` with two inputs: `days` (default 14) and `prefix` (a choice: `refs/ci/pass/`, the default, or `refs/ci/probe/`). The job stops if the prefix is not one of the two values. GitHub runs a schedule from the default branch only.
- One job on Ubuntu with `permissions: contents: write`. No checkout. It runs no file of the repository; its script is inline.
- A concurrency group `ci-prune`, so two runs do not overlap.
- List: the job makes an empty repository and fetches `<prefix>*` with `--filter=tree:0`. The fetch sends a ref prefix (C-C8), so the server sends those refs only, and the filter gives commits without their files. `git for-each-ref` then gives each ref name with the committer date of its target. A record name ends with `/r` (C§6.5); the job deletes the ref with its full name.
- Delete: `git push --delete` for the old refs, in batches of 500 names. Each batch is one push and gets the full ref list one time. A ref that is gone already is success for that ref. The token goes to git as for the write of `record` (C§6.6): not in a URL, never printed.
- The job prints the number of refs found, deleted and kept.
- If the job fails, the refs stay and the next run deletes them.

Cost: one small workflow. A deleted record causes one more test run of its unit, which is the safe direction (C-G6).

The age is the age of the evidence commit, not the age of the record. Two effects follow, and they are accepted **(operator)**:

- A record from an old branch head can go at the first deletion run. Example: a pull request whose head commit is 20 days old passes today; its records are deleted in the next daily run; the push run after the merge then tests those units again.
- A unit that no change touches is tested again about every 14 days, by the run that comes first after the deletion. This is also the periodic check against a change of the runner image.

A tag on a commit that is older than 14 days can find no records. That release runs the tests one time, then builds.

Expected count: the `ci` workflow had 171 and 103 runs a day (C-C9), and D11 adds the docs-only runs. A run writes at most 21 records (C§6.2). If each run wrote 21, the set would grow by about 2,200 to 3,600 refs a day, and the steady count would be 30,000 to 54,000 refs (14 to 15 days), which is about 4 to 8 MB in each ref list. This is the upper limit, and the author expects that the real count is much lower: a run writes a record only for a hash that is new. A change to one crate with no dependents writes two records (the crate and the scan). The measurement after the merge gives the real count (C§11.3), and premise P5 gives the action for each result. At the upper limit, P5 moves the store to artifacts.

With the artifact store (C§12) this workflow is not built: the retention of the artifacts is the deletion.

## 7. Flows

Each flow was walked again after the changes of 2026-11-30 (result lists, no docs filter, daily deletion), and after the results of the premise probes (the read by one fetch, the write by one push).

**7.1 Normal pull request.** `scope` hashes the merge tree. The scan unit and each unit with a changed hash have no record. The `test` job runs its crates one by one. Each leg uploads its result list. `record` checks each line against the plan and creates one ref for each line.

**7.2 Docs-only pull request.** The workflow starts (D11). The plan holds the scan unit on ubuntu, and the units that read the changed file, if any. The `test` job runs, and it is short. `record` writes the scan records. After the merge with `main` not moved, the push run finds each record and runs no leg.

**7.3 Second run on the same commit.** All hashes have records. `scope`, `scope-test`, `fmt` and `record` run. No artifact of this attempt exists; a list of an earlier attempt is not read. `record` writes nothing and passes.

**7.4 One crate fails in the `test` job.** The job continues with the next crates, uploads the list of the crates that passed, and ends red. `record` writes a ref for each line. The failed crate has no line and no record. The other systems are not affected.

**7.5 "Re-run all jobs" after a failure.** `scope` runs again and finds the records of each unit that passed. The plan holds only the units that failed. This is the correct action after a failure: it costs the `scope` job (seconds) and repeats no passed unit.

**7.6 "Re-run failed jobs" after a failure.** GitHub runs the failed leg and the jobs that need it again. `scope` does not run again, so the leg gets the old plan and runs each crate of that plan again, also the crates that passed in the first attempt. The result is correct, but passed units of that one leg run again. The passed legs do not run. `record` runs again; the new list has a new attempt number in its name; lines whose refs exist are success. The build puts one line in the job summary of a failed leg: use "Re-run all jobs".

**7.7 Pull request rebased on a new `main`, or `main` merged into it.** The tree changes. Only the units whose inputs changed have new hashes. A unit that the pull request and the new commits of `main` do not touch keeps its hash and its record.

**7.8 Push to `main`, `main` did not move after the last pull request run.** The tree of `main` is the tree that the pull request run tested (C-C5). This is true for a merge commit, a squash and a rebase. All units have records, unless a deletion run removed a record of an old head commit (C§6.8). No leg runs.

**7.9 Push to `main`, `main` moved after the last pull request run.** The merged tree is new. Example: pull request A changed crate X, pull request B changed crate Y, and no dependency connects X and Y. The records of A cover X and the records of B cover Y. A crate Z that needs X and Y has a hash that no run tested, so Z runs. The scan unit runs too. This is exactly the part that no one tested.

**7.10 Tag push.** The `ci` call in `release.yml` does 7.3 when the tag is on a tested tree. If the tag commit has a change that no run tested, the release tests the units of that change, then builds. Example: the v0.4.1 tag commit `852240c0` changed only `release.yml`. In this design that commit runs the scan unit and no other unit.

**7.11 Tag pushed before the push run on `main` is complete.** The release call finds no record for the units that the push run still tests, and runs them itself. This is 7.13.

**7.12 Fork pull request.** `scope` reads the records with its read token and plans as usual. The legs run and upload their lists. `record` does not start. A fork writes no record. After the merge, the push run on `main` tests the units of the change and records them.

**7.13 Two runs with the same hash at the same time.** The two runs test the unit. The two `record` jobs push the same ref name. The first makes the ref. If the second has the same evidence commit, its push is up to date, which is success. If it has a different evidence commit, git rejects the update of that ref, because the push has no force (C§6.6): the first record stays, it is true, and the script counts it as present. The run is green. There is no lock. The cost is one repeated test.

**7.14 A cancelled run.** A new commit on a pull request cancels the old run (`ci.yml:45`). A cancelled leg runs its upload step (`always()`), so its list holds the crates that it finished. `record` has `always()` and writes those refs. Each one is true. If the upload did not run, the leg has no list and no record.

**7.15 The record read fails.** The fetch exits with a status that is not 0, or the sentinel ref is missing. The plan holds all units (C§6.6). The run is a full run. `record` writes as usual, and a ref that exists already is success.

**7.16 A record write fails or is refused.** `record` prints a warning and exits 0. The run is green if the tests passed. The record does not exist, so the next run with that hash tests the unit again. A release is not stopped.

**7.17 A result list is missing, late or wrong.** A lost artifact: no line, no record. A line with a bad name, a bad hash, an unknown system, or a unit that is not in the plan: dropped with a warning. A line cannot create a ref outside `refs/ci/pass/`, because each field is checked before it goes into a ref name.

**7.18 `scope-test` fails.** The legs run and the run is red. `record` writes nothing, because the hashes of that tree can be incomplete.

**7.19 `scope` fails.** No plan exists. The legs are skipped and the run is red. `record` writes nothing.

**7.20 A change to `scripts/ci/` or to `ci.yml`.** `ci.yml` is a mechanism input: each hash changes, so no old record matches, and the run is a full run of all 21 pairs. A change to `scripts/ci/` changes no unit hash but the hash of the whole-tree crate (C§6.4); the `scope-test` job runs the tests of the scripts. Transition: up to 2026-12-02, `scripts/ci/` was a mechanism input. For a unit with no record of its hash, `scope.py` reads one more hash, the hash of the old input set with `scripts/ci/` at commit `1b9815da` (`LEGACY_COMMIT`), only when `ci.yml` is the same object as at that commit. This lookup goes away when `ci-prune.yml` has deleted the records of that commit (2026-12-17).

**7.21 A docs change that is an input of a unit.** The change starts its own run (D11), and that run tests the unit. Example: `docs/specs/2026-11-18-zygo-design.md` is an input of `premises` and of `zygo-config`. With this design, the pull request of such a document runs these units itself. This document is no input of a unit but the scan.

**7.22 A record is deleted before a read.** The unit has no record. The next run with that hash tests the unit and writes a new record. After a deletion run, some open pull requests can test the same unit at the same time; this is 7.13.

**7.23 A record is deleted after the `scope` read of a run.** The plan of that run does not hold the unit, and the run uses nothing else from the record. The result of the run is correct: the record was true when the job read it. The next run finds no record and tests the unit.

**7.24 A deletion at the same time as a write.** The prune job lists the refs one time and deletes from that list. A ref that `record` creates after the list is not in the list and stays. If the push of `record` finds a ref (up to date) and the prune job then deletes it, no record exists; the next run tests the unit. If the prune job deletes first, `record` creates a new, true record. No case gives a false record or a red run.

**7.25 Two prune runs, or a prune run that stops in the middle.** The concurrency group prevents two runs at the same time. A run that stops leaves the remaining refs; they are true records, and the next run deletes them.

**7.26 The prune workflow does not run.** GitHub disables a schedule in a public repository with no activity for 60 days. With no activity there are also no new records. After the first new push, an operator starts the workflow by hand.

**7.27 Trust boundary.** A change to `main` needs one approval (C-C2). A push to `refs/ci/pass/*` needs write access and no approval, and a false record makes a later run or a release skip a test. This is accepted today; it is a known risk. The same person can also change the workflow on a same-repository branch, and that run has the write token in `record`, but the false record is the shorter way. A fork cannot write: its token is read-only and `record` does not start. The `test` and `premises` jobs run repository code and hold no write token. The `record` job holds the write token, runs no repository code and checks each input field (C§6.6). The prune job holds a write token too; it runs from the default branch only, runs no repository code, and can delete only below the two fixed prefixes. A false start of the prune job can only delete records, which causes tests.

## 8. Alternatives rejected

| Alternative | Reason |
|---|---|
| A rule against the skip text | Rejected by the operator. It does not remove the cause. |
| Keep the diff-based scope and add one record for the hash of the whole tree | One record, and simpler. But when `main` moves under a pull request, the merged tree is new and the full scope of the change runs again. A rebase also repeats all units in the scope. |
| Actions cache as the record store | A cache from a pull request run cannot be read from `main` or from a tag. |
| Artifacts as the first record store | No write token is necessary. But the read is one API request for each unit, the write is one upload for each unit, and a read must check the source of each artifact, because a fork run can upload one too. It is the fallback of P1 and P5. |
| Remove the `push: main` trigger | Incorrect when `main` moved under the pull request: no run tested that merged tree (C§7.9). |
| Keep the docs paths filters | A docs-only merge leaves a tree that no run tested; the next change or the release pays (D11). |
| A `workflow_dispatch` trigger on the release as a bypass (closed pull request #297) | It treats the symptom. |
| A scope smaller than a crate (one unit for each test binary) | Cargo gives no sound input set for one test binary. The slow binaries of crate `zygo` are a separate work item. |
| A record for each unit of a leg that concluded `success` | One failed crate discards each pass of the leg. A unit that a skipped step did not run gets a record. `record` must find legs by job name. |
| One `cargo test` call for all planned crates | The features of a crate then depend on the other crates of the plan, and the call gives no result for each crate. |
| One `git ls-remote` for the record read | Its pattern does not filter on the server (C-C8). The cost grows with each ref of the repository. |
| GraphQL for the read (`ref(qualifiedName:)`) and for the write (`createRef`) | The first design. GitHub GraphQL does not accept and does not return a ref below `refs/ci/` (run 46388848188). |
| One REST request for each name in the record read | It works (run 46388848188), but it is 21 requests in each `scope` run against the limit of 1,000 requests an hour of the workflow token, and a failed read makes a full run. It is the fallback of P2. |
| One REST call for each ref in `record` | Up to 21 write requests in one run. One push is one call. |
| A red run when a record write fails | A missing record costs one test. A red `record` job can stop a release for a fault that is not in the code. |
| No deletion of records | Up to 3,600 new refs a day (C§6.8), with no limit. |
| Deletion by the age of the record, not of the evidence commit | A ref has no creation date. The date would need a second store or an object for each record. |
| Record hashes from the direct dependencies of a crate | The workspace has a dependency cycle (C-C6). |
| `install` holds the propagating hash of crate `zygo` | The install tests read no file of the crate but `update.rs` (C§6.3). Each change to a crate would run them. |

## 9. Files expected to change

| File | Change |
|---|---|
| `.github/workflows/ci.yml` | the `check` job and the output `check_os` (CI-1); `workflow_call` trigger; no paths filters; new `scope` step and outputs; the `test` job on ubuntu and the matrices of `install` and `premises` from the plan; one cargo call for each crate; result lists; new `record` job; concurrency group; comments. The `fmt` job of `main` (pull request #311) stays as it is, with no `needs`. |
| `.github/workflows/ci-prune.yml` | New. The daily deletion of old records (C§6.8). |
| `.github/workflows/release.yml` | New `ci` job that calls `ci.yml` with `contents: write`; `build` gets `needs: ci`; the comment at line 13. |
| `scripts/ci/scope.py` | Hashes, record read, plan and table. `SCHEMA`, the whole-tree table and the input lists come in. `SCAN_CRATE`, `select()`, `changed_files()` and the diff modes go away. |
| `scripts/ci/scope_test.py` | Tests of C§11.1 in place of the `select()` tests. The `OutsideReads` tests stay; the cover test takes a whole-tree crate as covered. The tests that showed which crates a file selects now show which unit hashes a file changes. |
| `scripts/ci/workflow_test.py`, `scripts/ci/record_test.py`, `scripts/ci/prune_test.py` | New. Tests of the text of `ci.yml` and `release.yml`, and of the inline scripts of the `test`, `record` and prune jobs. The tests run the script text that the workflow file holds. |
| `.github/actionlint.yaml` | New. `actionlint` 1.7.7 does not know the runner label `windows-11-arm` of `release.yml`. |
| `Cargo.toml` | New member `crates/zygo-scan`. |
| `Cargo.lock` | New package `zygo-scan`. |
| `crates/zygo-scan/Cargo.toml` | New. Test target `forbidden_content` with `path = "../../tests/forbidden_content.rs"`. |
| `crates/zygo-scan/src/lib.rs` | New; no code, one empty line. |
| `crates/zygo/Cargo.toml` | Lines 49-51 (the `[[test]]` entry) go away. |
| `CLAUDE.md` | Line 14 (what CI runs; a docs-only change now starts CI), the crate list (lines 22-31) and line 36 (the owner of the scan test). |

## 10. Left to the builder

- The names of functions and of JSON keys in `scope.py`, and the layout of the table.
- If `tests/forbidden_content.rs` stays in place (the default of this design) or moves into `crates/zygo-scan/`. After a move, the `root()` function (`tests/forbidden_content.rs:32-34`), the path in `file_list` (line 222), `CLAUDE.md:36`, `scripts/check-premises.sh:344` and `tools/test-edits/src/main.rs:2420` must be true.
- The language of the inline scripts of `record` and of the prune job.
- The number of tries and the wait between tries of the record read (C§6.6 gives three tries).
- The hour of the daily schedule.
- The order of the crates in a leg, if a different order builds less.

## 11. Acceptance

`R` is `act101-ai/zygo`. Where a premise of C§12 has two outcomes, the item gives the two checks.

### 11.1 By command

`python3 -m unittest discover -s scripts/ci -p '*_test.py'` exits 0. This is the command of the `scope-test` job. `scripts/ci/scope_test.py` includes tests that show, on a fixture graph and a fixture table of object ids:

1. A changed object id of a top-level entry of a crate directory that is not `tests`, `benches` or `examples` changes the hash of that crate and of each crate that depends on it. A changed object id of `tests`, `benches` or `examples` of a crate directory changes the hash of that crate and of no crate that depends on it. Each of the two changes no other unit hash, with two exceptions that the test also shows: the crate with an alone input in or above that directory (in the real tree: `zygo-core`, through `ALONE_READS` and the conformance citations), and `install` when the change is to its input file (in the real tree: `crates/zygo/src/cmd/update.rs`). On the real tree: a change in `crates/zygo-core/tests` changes `zygo-core` and `zygo-scan` only; a change in `crates/zygo-core/src` changes `zygo-core`, each crate that depends on it, and `zygo-scan`.
2. A changed object id of a propagating outside read (`OUTSIDE_READS`) changes the hash of each crate that it names and of their dependents, and of no other unit. A changed object id of a test-only outside read (`ALONE_READS`) changes the hash of each crate that it names, and of no other unit.
3. A changed build input changes each crate hash, but not `install` and not `premises`. A changed mechanism input changes each unit hash. A changed object id of `scripts/ci/` changes no unit hash. In the transition of C§7.20, the legacy hash is the hash of the old input set, a record of it counts for its unit, there is no legacy hash when `ci.yml` is not the object of `LEGACY_COMMIT`, and the fetch also holds one refspec for each legacy hash that differs from its unit hash.
4. A changed alone input changes the hash of its crate only. The guards of C§6.3 fail on a read outside the test folders that only an alone entry covers, on a read of a file in the test folders of another crate that no table names, on a literal that names such a folder, on a link in a crate folder and on a cargo call that is not judged; they pass on the real tree. A change of the mode only of a top-level entry of a crate folder changes the hash of the dependents.
5. The same input gives the same hashes on each call.
6. A graph with a dependency cycle gives a hash for each crate.
7. A changed root tree id changes the hash of the whole-tree crate. With the same crate directories it changes no other crate hash.
8. An absent path gives `absent` in the hash.
9. The fetch command for a plan holds one refspec for each (unit, system) pair, the sentinel refspec, and no other. A fetch with exit status 0, the sentinel ref and no record ref gives a plan with all units. A fetch with an exit status that is not 0, or a missing sentinel ref, is a failed read, and the plan holds all units.
10. A member with a reserved name, or with a name outside `^[a-z0-9-]+$`, is an error.
11. Each path that `docs/premises.md` cites in backticks and that starts with `fixtures/`, `docs/` or `scripts/` is inside the `premises` input list. A fixture text with a path outside the list fails.
12. `test_table_covers_every_outside_read` passes on the real sources.

`cargo test -p zygo-scan` exits 0. `cargo test -p zygo --test forbidden_content` exits with an error (no such target). `git grep -n SCAN_CRATE` prints nothing. `grep -c "paths:" .github/workflows/ci.yml` prints 0.

### 11.2 By run, on the build pull request

`gh run view <id> --attempt <n> --json jobs --jq '.jobs[] | [.name, .conclusion, .startedAt, .completedAt] | @tsv'` gives the jobs of one attempt.

"The record exists" means, with refs: `gh api repos/R/git/ref/ci/pass/<system>/<unit>/<hash>/r` exits 0. With the artifact store: `gh api 'repos/R/actions/artifacts?name=pass.<system>.<unit>.<hash>&per_page=100' --jq .total_count` prints 1 or more.

1. Second run. After a green run, `gh run rerun <id>`. In the new attempt, the jobs with the conclusion `success` are `scope`, `scope-test`, `fmt` and `record`, and no other job has a step that ran. The latest `completedAt` minus the earliest `startedAt` of the jobs of that attempt is less than 120 seconds.
2. One crate. A change to one file in `tools/test-edits/`: the run has one test leg, on Ubuntu, and the log of its `Test` step shows exactly two cargo calls, `-p zygo-scan` and `-p zygo-test-edits`.
3. Docs. A change to one docs file that no table names: the Ubuntu test leg runs `-p zygo-scan` only, no other test leg runs, and no premises leg runs. A change to `README.md`: the leg also runs `zygo-proxy`, and no crate that depends on it.
4. Failed crate. A commit that makes one test of one crate fail: the record of the failed crate does not exist and the record of each other planned crate exists. The records of the planned `install` and `premises` units of the other systems exist. The run is red.
5. Bad list. A commit whose test leg adds three lines to its result list (a unit name with `/`, a hash of 10 digits, a unit that is not in the plan): the log of `record` has three "dropped" warnings, the job is green, and `git ls-remote origin 'refs/ci/*'` shows no ref from those lines. The builder removes the commit.
6. Read method. The log of `scope` shows one `git fetch` for the record read (P2 yes), or at most 21 REST requests (P2 no). It shows no `git ls-remote`.
7. Write method. The log of `record` shows one `git push` (P1 yes), or uploads (artifact store). No log of the run shows the token.
8. Called workflow, with nothing published. The build pull request holds a temporary file `.github/workflows/ci-call-probe.yml`: trigger `pull_request`; job `ci` with `uses: ./.github/workflows/ci.yml` and `permissions: contents: write`; job `after` with `needs: ci` and one `echo` step. Check: in an attempt where each unit has a record, the jobs of the called workflow are `scope`, `scope-test`, `fmt` and `record`, and `after` has the conclusion `success`. This decides P3; if P3 is no, `after` passes with the `if` of P3. The builder removes the file in a later commit of the same pull request, before the merge.
9. Fork. A pull request from a fork: `record` has the conclusion `skipped`.

### 11.3 After the merge

1. Push run, `main` not moved after the last run of the build pull request: the run has no test leg and no premises leg.
2. Prune and P4. The builder creates two probe refs with `git push`: `refs/ci/probe/old/<hash>` to a commit of `main` with a committer date older than 14 days, and `refs/ci/probe/new/<hash>` to the head of `main`. Then `gh workflow run ci-prune.yml -f prefix=refs/ci/probe/`. After the run, `git ls-remote origin 'refs/ci/probe/*'` shows the `new` ref only, and the count of `git ls-remote origin 'refs/ci/pass/*'` did not go down by this run. If `main` has no commit that is 14 days old, the builder also gives `-f days=<n>` with a value between the ages of the two commits. The builder deletes the `new` ref. No real record is deleted by this check. With the artifact store, this item does not apply, and the check is: 15 days after the first record, `gh api 'repos/R/actions/artifacts?name=<name of that record>&per_page=100' --jq '[.artifacts[] | select(.expired | not)] | length'` prints 0.
3. P1 cases 3 and 5 (C§12): the log of `record` in those two runs.
4. Measurement, for 7 days: the number of records that each `record` job wrote (from its log), the number of record refs after each prune run (from its log), and the size of the ref list, `git ls-remote origin | wc -c`. The builder reports the three values in the work record. P5 decides the action.
5. The next real release. No test tag is made, because a tag publishes. In the release run: the table of `scope` shows `recorded` for each unit, the run has no test leg and no premises leg, and each `build` job has the conclusion `success`. If a unit has no record at that time (C§6.8, an old commit), the check is: the run has a cargo call for that unit only.

## 12. Premises not confirmed

The builder checked P1 cases 1 and 2 and the first form of P2 first, before all other work (run 46388848188, 2026-11-30, on a `pull_request` event). Results: the `createRef` mutation is refused for a ref below `refs/ci/` ("is not a valid ref name"); a GraphQL `ref(qualifiedName:)` lookup gives `null` for such a ref that exists; `git push` with the workflow token creates the ref, also to a head commit that changes a workflow file; the REST read gives the ref, and HTTP 404 for a name that does not exist. The builder deleted the probe refs after the check. The text below is the design after these results.

**P1** A workflow token with `contents: write` can create a ref under `refs/ci/` with `git push` from an empty repository that fetched the evidence commit with `--depth=1 --filter=tree:0`. Cases 1 and 2 are confirmed. Cases 3, 4 and 5 are not.

| Case: the evidence commit and the event | When checked | If refused |
|---|---|---|
| 1. A pull request head commit that is not on `main` (`pull_request` event, same-repository branch) | Confirmed, run 46388848188 | Not refused. |
| 2. A head commit that changes a file in `.github/workflows/` | Confirmed, the same run (the head added two workflow files) | Not refused. |
| 3. A head commit of a branch that is behind a workflow change on `main` | After the merge, on the first open pull request that is behind (C§11.3) | No design change. That pull request writes no record until it is rebased. |
| 4. A tag commit, in the release run | The next real release | No design change. The release needs no record of its own. |
| 5. A commit of `main`, in a push run after `main` moved | After the merge (C§11.3) | The artifact store, below. |

**The artifact store** (the fallback of P1 and P5). All other decisions hold.

- Write: `record` uploads one artifact for each record, name `pass.<system>.<unit>.<hash>`, retention 14 days. It needs no write token.
- Read: `scope` asks `GET /repos/{owner}/{repo}/actions/artifacts?name=<name>&per_page=100` for each name, at most 21 requests. It takes an artifact only when it is not expired and the head repository of its run is this repository, because a fork run can upload an artifact too.
- `ci-prune.yml` is not built. `release.yml` gives the call no write permission.

| Premise | If yes | If no |
|---|---|---|
| **P2** The fetch read of C§6.6 works on a runner, with the default read token and the git of the runner: exit status 0, the sentinel ref, and one ref for each name that has a record. The probe of 2026-11-30 was from a developer machine. The first full run of the build checks it (C§11.2 item 6). | D7 as written. | `scope` reads with `GET /repos/{owner}/{repo}/git/ref/ci/pass/<system>/<unit>/<hash>/r` for each name: at most 21 requests, not paged, HTTP 404 means no record. Run 46388848188 confirmed this REST read on a runner, for the name without `/r`. If this read does not work too: the plan holds all units in each run (safe direction), and the store moves to artifacts. |
| **P3** When jobs inside a called workflow are skipped and no job failed, the calling job has the result `success`, and a job with `needs: ci` runs. Checked by C§11.2 item 8. | D8 as written. | `build` gets `if: ${{ !failure() && !cancelled() }}`. |
| **P4** A scheduled workflow with `contents: write` can delete a ref under `refs/ci/` with `git push --delete`. Checked after the merge by C§11.3 item 2, on the probe prefix. | D10 as written. | The job deletes with `DELETE /repos/{owner}/{repo}/git/refs/<ref>`, one request for each ref, and stops a run at 500 deletions; the next run continues. |
| **P5** After 7 days of measurement (C§11.3 item 4), the steady count is 20,000 record refs or less and the ref list of the repository is 2 MB or less. At about 140 bytes a record, 2 MB is about 14,000 records. | D10 as written: 14 days. | The limit becomes 7 days (the default of `days`). The builder measures 7 more days. If one of the two values is still above its limit: the store moves to artifacts, and the builder deletes all refs below `refs/ci/pass/`. |

## 13. Open questions

None.

## Change log

- 2026-11-30, C§6.4: the dependencies of `zygo-scan`. The first text gave `regex`, `sha2` and `walkdir` and no dependency on a member. `tests/forbidden_content.rs` also uses `hex`, `tempfile` and `zygo_config::builtin_patterns()`. Decided by the audit of the work graph (pull request #302, decision G1); it is the author's call until the operator approves it. Reason: the scan must keep each check that it has today.
- 2026-11-30, C§6.1, C§6.5, C§6.6, C§6.8, C§7 (first paragraph, 7.13, 7.15, 7.24), C§8, C§10, C§11.1 item 9, C§11.2 (the record command; items 6 and 7), C§12 (first paragraph, P1, P2): the read is one `git fetch` with a sentinel refspec, the write is one `git push`, and a record name ends with `/r`. GraphQL is not used. Decided by the controller of the work graph after the results of node CI-1 (run 46388848188: GitHub GraphQL does not accept and does not return a ref below `refs/ci/`) and a probe of the fetch from the controller session; it is the author's call until the operator approves it. Reason: the REST read, which the probe confirmed, is 53 requests in each `scope` run against 1,000 requests an hour, and a failed read makes a full run; the fetch is one call with no API limit, and its cost does not grow with the stored records. The sentence that the write "sends no git object and reads no ref list" was false for a push and is corrected: a push gets the full ref list.
- 2026-11-30, C§6.2, C§6.4, C§6.6, C§6.7 (D11), C§6.8, C§7 (7.2, 7.20), C§8, C§11.2 (items 2, 3, 4, 6), C§12 (the artifact store, P2): the crate units run on ubuntu only, and there are 21 (unit, system) pairs (16 + 3 + 2) where the text gave 53. `install` and `premises` keep their systems. Decided by the operator. Reason: CI cost; unit tests on Linux only.
- 2026-11-30, C§5 (Leg), C§6.1 (the diagram), C§6.2 (`scope-test`), C§6.6 (the outputs, the `test` job, the new `install` job, the form of a result list, the `record` job: `needs`, validation, write, counts), C§7 (7.1, 7.2, 7.4, 7.13), C§9, C§11.1 (the command): the job shape after the Linux-only decision. `test` is one job on ubuntu with no matrix; `install` is its own job with a matrix (`install_os`), as pull request #312 made it; `test_os` holds only the values with a crate. A ref that exists at a different commit counts as present, and the push has no force. A warning for a dropped line does not print the line. Author's call (the builder of the pipeline), on the operator's decisions of 2026-11-30 (cargo tests on Linux only; build the pipeline direct). Reason: with no crate unit on macOS and Windows, one job that holds the cargo steps and the install steps has no use; two small jobs are simpler.
- 2026-11-30, C§6.3 (own inputs, test hash): `OUTSIDE_READS` has one entry for each fixtures folder, and `conformance_reads` gives `fixtures/...` paths too (pull request #310). The unit hashes use these narrower inputs. Author's call. Reason: `test_table_covers_every_outside_read` proves the table against the crate sources, and the hashes read the same table, so the narrower blast radius has the same proof as the wider one.
- 2026-11-30, C§6.8 (expected count), C§8 (the row "No deletion of records"): the estimate used 30 records a run; a run writes at most 21. Author's call. Reason: the figure was from the text before the Linux-only decision.
- 2026-11-30, C§6.3 (how the script gets the ids): one `git cat-file --batch-check` process in place of `git ls-tree HEAD -- <path>...`. Review of the pipeline branch; author's call. Reason: with a folder and a path below it in one list, `git ls-tree` gives no line for the folder, so `crates/zygo`, `crates/zygo-hooks`, `fixtures`, `fixtures/claude-code` and `docs/specs` hashed as `absent`, and a change there changed no hash but the scan.
- 2026-11-30, C§6.3 (test hash, `premises`), C§6.7 (D11), C§7.21: `zygo-core` takes the whole of `crates/` as an alone input (`client_boundary.rs` reads each `crates/*/src/**/*.rs`); `premises` takes the six spec files that the premise scripts name, not the folder `docs/specs/`. Review of the pipeline branch; author's call. Reason: the first was a missing input (a wrong result); the second was a cost: each change of each spec file started `premises` on two systems.
- 2026-11-30, C§6.6 (the `test` job step 1, the new `cache` job, the input of `record`), C§7.3: the `test` job reads a shared Rust cache and does not save; a job `cache` builds and saves it on a push to `main`; the download pattern of `record` ends with the run attempt. Review of the pipeline branch; author's call. Reason: with the cascade, `main` did not save a full cache, and the first save for a key fixed a small one.
- 2026-11-30, C§6.1 (the diagram), C§6.6 (the `fmt` job), C§6.7, C§7.3, C§6.4 and C§9 (`crates/zygo-scan/src/lib.rs` holds one empty line, so the format check passes), C§9, C§11.2 (items 1 and 8; the jobs of a run with all records): `ci.yml` has a job `fmt` that runs `cargo fmt --all --check` on each workflow start. It is not a unit and has no record; `record` does not need it. Author's call. Reason: `main` added the format check (pull request #311); it is short, so it runs each time.
- 2026-11-30, C§6.3 (how the script gets the ids, `SCHEMA`, own inputs, test hash, the cycle note), C§6.7 (D11), C§11.1 (items 1, 2 and 4), C§11.2 (item 3): the `tests/`, `benches/` and `examples/` of a crate, and each outside path that only files in them read, are alone inputs of that crate; the own inputs are the other top-level entries of the crate folder (mode and object id) and the reads from `src/`, `build.rs` and `Cargo.toml`. `SCHEMA` is 2. C§6.3 names the read forms that the guards catch and the forms that they do not, and cites functions of `scope.py`, not line numbers. Author's call. Reason: a file that only the tests of a crate read cannot change the result of a dependent; a pull request that changed comments in three test files and two spec files ran 16 of 21 units.
- 2026-12-08, C§6.6 (the outputs, the `test` job): the `test` job is a matrix of at most 4 parallel shard jobs (D5 of phase 8, operator scope item 9). The scope job gives the new output `test_shards`; `scope.py` splits the planned crates by a weight table that it holds, and each crate runs in exactly one shard. Each shard reads the Rust cache, builds the plugins itself when it holds a `DEFAULT_SET_CRATES` crate, and uploads its own result list (`ci-result-test-<shard id>-<run attempt>`); the `record` job reads the lists as before. Author's call (H10). Reason: the `test` job of pull request #408 took 22 of the 25 allowed minutes for one zygo-core change, when it ran each crate in turn on one runner. The cost of the split is one more dependency compile and, for a shard with a `DEFAULT_SET_CRATES` crate, one more plugin build; no test runs twice.
- 2026-12-08, C§6.1 (the diagram), C§6.3 (test hash of `zygo-workspace`), C§6.6 (the `check` job, `test`, `record`), C§6.7, C§9 (`ci.yml`), phase 11 node CI-1: a new job `check` builds the binary of `zygo` with no test feature on Linux, macOS and Windows (`cargo check --locked -p zygo --bin zygo`); the plan gives `check_os`; a failed `check` fails `test` and stops the record of `zygo`. `zygo-workspace` reads the folders of its dependents, not the whole of `crates/`. Reason: no job built the binary without `test-hooks`, or compiled for macOS or Windows, before the release; a change in a crate that cannot name the tmux type ran the tmux tests.
