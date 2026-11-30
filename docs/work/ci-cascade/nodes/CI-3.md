# CI-3 — `scope.py`: unit hashes, the record read and the plan output, with the tests of C§11.1

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§6.2 (D3: units, reserved names), C§6.3 (D4: input hash), C§6.4 (the whole-tree table; the `OUTSIDE_READS` line), C§6.5 (D6: the record name), C§6.6 (the `scope` job: the read, the three outputs, the table, the failed read), C§9 (rows `scripts/ci/scope.py`, `scripts/ci/scope_test.py`), C§10 (first and fourth items), C§11.1 items 1 to 12, C§12 (P2; the read of the artifact store)
**Files:** `scripts/ci/scope.py`, `scripts/ci/scope_test.py`
**Consumes:** `zygo-scan` (CI-2), `SCAN_CRATE` (CI-2), `result.read_method` (CI-1), `result.store` (CI-1)
**Produces:** `scope.py plan` (the command `python3 scripts/ci/scope.py plan`; its inputs and outputs are in "Contract detail"); `plan` (JSON, the form is in "Contract detail"); `test_os`; `premises_os`; `SCHEMA` (constant in `scope.py`, start value 1); `STORE` (constant in `scope.py`: `refs` or `artifacts`, the value of `result.store`)
**Acceptance:** `python3 scripts/ci/scope_test.py C11.test_item_01 C11.test_item_02 C11.test_item_03 C11.test_item_04 C11.test_item_05 C11.test_item_06 C11.test_item_07 C11.test_item_08 C11.test_item_09 C11.test_item_10 C11.test_item_11 C11.test_all_recorded_gives_empty_lists C11.test_labels_keep_input_sets_apart OutsideReads.test_table_covers_every_outside_read` → exit 0, `Ran 14 tests`, `OK` (a name that does not exist is an error); `python3 scripts/ci/scope_test.py` → exit 0; `env -u GH_TOKEN -u GITHUB_TOKEN -u GITHUB_REPOSITORY -u GITHUB_OUTPUT -u GITHUB_STEP_SUMMARY python3 scripts/ci/scope.py plan` → exit 0, one `::warning::` line for the failed read, and a table with 53 unit rows, each with `run`
**Premises:** `result.read_method` (CI-1): `graphql` → the read of C§6.6 as written, one request with one alias for each name; `rest` → `GET /repos/{owner}/{repo}/git/ref/ci/pass/<system>/<unit>/<hash>` for each name, at most 53 requests, not paged, HTTP 404 means no record (C§12 P2); `artifact` → the read of the artifact store (C§12): `GET /repos/{owner}/{repo}/actions/artifacts?name=<name>&per_page=100` for each name, and an artifact counts only when it is not expired and the head repository of its run is this repository. A path that `docs/premises.md` cites in backticks, that starts with `fixtures/`, `docs/` or `scripts/`, and that is outside the `premises` input list at the time of this node (C§11.1 item 11 on the real file): none → the list of C§6.3 as written; one or more → the list gets the entry that holds each such path, because the list must hold each file that `scripts/check-premises.sh:275-282` opens (C-G6), and the node records this as an author's call in the Log.

## Contract detail

This section is part of the contract.

Interfaces as they exist now (`scripts/ci/scope.py` at `origin/main` `158200fa`; CI-2 changes the value of `SCAN_CRATE` and the crate of line 73 only):

- `ALL_FILES`, `ALL_PREFIXES` (lines 33-34); `OUTSIDE_READS` (lines 47-74); `conformance_reads(root)` (line 81); `members_from_metadata(meta)` (line 138); `select(files, members, outside_reads=OUTSIDE_READS, alone_reads=(), scan_crate=SCAN_CRATE)` (line 181); `main(argv)` (line 228), which reads `cargo metadata --format-version 1 --no-deps` (line 240).
- `scripts/ci/scope_test.py`: 21 tests; the class `OutsideReads` has `test_scan_finds_path_attributes_that_leave_the_crate`, `test_table_covers_every_outside_read` and `test_table_names_existing_paths_and_crates`. The file ends with `unittest.main(verbosity=2)`, so test names on the command line select tests.

The tests of the class `C11` in `scripts/ci/scope_test.py`:

- `test_item_01` to `test_item_11`: the items 1 to 11 of C§11.1, on a fixture graph and a fixture table of object ids. Item 12 is `OutsideReads.test_table_covers_every_outside_read`, which takes a whole-tree crate as covered (C§9).
- `test_item_09` also shows: after three failed tries the plan holds each unit for each system; an answer with an `errors` member and an answer that lacks one alias are each a failed read (review focus 1).
- `test_all_recorded_gives_empty_lists`: an answer with a target for each alias gives a plan with no crate, `install` null and `premises` null for each matrix value, `test_os` equal to `[]` and `premises_os` equal to `[]` (review focus 10).
- `test_labels_keep_input_sets_apart`: two input sets with the same object ids at different paths, and a path whose name is a crate name, give different hashes (review focus 8).
- The tests give the wait between tries as a parameter, so that the `scope-test` job stays a job of seconds (C§6.2).

What this node adds:

- The plan mode comes in beside the diff mode (D-10). `scope.py <base-ref>` and `scope.py --files` keep their output, and their tests stay. CI-5 removes them.
- The `OUTSIDE_READS` line for `tests/forbidden_content.rs` goes away. `scope.py` gets a table of whole-tree crates with one entry, `zygo-scan` (C§6.4). `SCAN_CRATE` stays for the diff mode.
- `python3 scripts/ci/scope.py plan` (D-11). Inputs: the checked-out `HEAD`; the environment variables `GH_TOKEN` (the token for the read) and `GITHUB_REPOSITORY` (`<owner>/<repo>`). Outputs: the lines `plan=<JSON>`, `test_os=<JSON>` and `premises_os=<JSON>` appended to the file that `GITHUB_OUTPUT` names, when it is set; the table of C§6.6 on stdout and appended to the file that `GITHUB_STEP_SUMMARY` names, when it is set; one line on stdout for each request of the record read, with the words `record read request`, so that the check of C§11.2 item 6 can count them. Exit status: 0 after a read that worked and after a failed read (the plan then holds each unit for each system, with a warning annotation `::warning::`); not 0 when a member has a reserved name or a name outside `^[a-z0-9-]+$`.
- The form of `plan`: one JSON object with the keys `ubuntu-latest`, `macos-latest` and `windows-latest`. Each value is an object with `system` (`ubuntu`, `macos` or `windows`), `crates` (a list of objects `{"name": <package name>, "hash": <64 hex digits>}`, sorted by name; only the crate units with no record), `install` (the hash, or null) and `premises` (the hash, or null; always null for `windows-latest`). `test_os` and `premises_os` are JSON lists of matrix values (C§6.6).
- The number of git processes is constant: `git rev-parse HEAD^{tree}` and one `git ls-tree HEAD -- <path>...` (C§6.3).
- The read fails after three failed tries (C§6.6). The wait between tries is the builder's choice (C§10).
- A record name is `refs/ci/pass/<system>/<unit>/<hash>` (C§6.5). With the artifact store it is the artifact name `pass.<system>.<unit>.<hash>` (C§12). The constant `STORE` holds the store, so that the test `Text.test_one_store_on_each_side` of CI-6 can compare the sides.
- The names of the other functions and the layout of the table are the builder's choice (C§10).

## Plan
