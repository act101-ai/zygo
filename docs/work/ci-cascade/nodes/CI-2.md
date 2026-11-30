# CI-2 — The scan test becomes the test target of the new workspace member `zygo-scan`

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§6.4 (D5: the new member, its dev-dependencies, the `[[test]]` entry, the references; change log 2026-11-30), C§9 (rows `Cargo.toml`, `Cargo.lock`, `crates/zygo-scan/Cargo.toml`, `crates/zygo-scan/src/lib.rs`, `crates/zygo/Cargo.toml`, `CLAUDE.md` crate list and line 36), C§10 (second item), C§11.1 (`cargo test -p zygo-scan`; `cargo test -p zygo --test forbidden_content`)
**Files:** `Cargo.toml`, `Cargo.lock`, `crates/zygo-scan/Cargo.toml`, `crates/zygo-scan/src/lib.rs`, `crates/zygo/Cargo.toml`, `scripts/ci/scope.py`, `scripts/ci/scope_test.py`, `CLAUDE.md`
**Consumes:** —
**Produces:** `zygo-scan` (workspace member in `crates/zygo-scan/`; dev-dependencies `regex`, `sha2`, `hex`, `walkdir`, `tempfile` and the member `zygo-config`; no other dependency on a member; test target `forbidden_content` with `path = "../../tests/forbidden_content.rs"`; an empty `src/lib.rs`); `SCAN_CRATE = "zygo-scan"` in `scripts/ci/scope.py`
**Acceptance:** `cargo test -p zygo-scan --locked` → exit 0 and `test result: ok. 6 passed` for the target `forbidden_content`; `cargo test -p zygo --test forbidden_content` → exit status not 0, with `no test target named` in the output; `git diff --exit-code origin/main -- tests/forbidden_content.rs` → exit 0 (the test file has no change, so the scan is not weaker); `python3 scripts/ci/scope_test.py` → exit 0; `python3 scripts/ci/scope.py --files .gitignore` → `-p zygo-scan`
**Premises:** `tests/forbidden_content.rs` at the start of the node (a different work item changes Rust test files): it has six tests and the imports `regex`, `sha2`, `hex`, `walkdir`, `tempfile` and `zygo_config` → the contract as written; it has a different number of tests or one more import after a merge of `origin/main` → the dependency list of `zygo-scan` follows the imports of the file, the number in the first acceptance check is the number of tests of the file on `origin/main`, and the node records this as an author's call in the Log.

## Contract detail

This section is part of the contract.

- The scan is not made weaker (C§6.4). `tests/forbidden_content.rs` stays at its path with no change (D-9). Thus `root()` (`tests/forbidden_content.rs:32-34`), the path at line 222, `scripts/check-premises.sh:344` and `tools/test-edits/src/main.rs:2420` stay true.
- The imports of the test file on `origin/main` `158200fa`: `regex::Regex` (line 1), `sha2` (line 2), `hex::encode` (line 77), `walkdir::WalkDir` (line 52), `tempfile::tempdir` (line 199), `zygo_config::builtin_patterns` (lines 118 and 185). `regex`, `sha2`, `hex`, `walkdir` and `tempfile` are in `[workspace.dependencies]` of `Cargo.toml` now; `zygo-config` is there as a path dependency. The closure of `zygo-config` is `zygo-config` and `zygo-core`.
- The other dependencies of `zygo` stay: `crates/zygo/tests/decision_gate.rs:300` uses `walkdir`.
- `crates/zygo/Cargo.toml:49-51` (the `[[test]]` entry) goes away.
- The diff mode of `scope.py` stays in use until CI-5 removes it (D-10). This node keeps today's rule of that mode for the scan, with the new owner: a changed file outside `crates/` and `docs/` selects the scan crate alone. For this, `SCAN_CRATE` (`scope.py:178`) gets the value `zygo-scan`; the `OUTSIDE_READS` line `scope.py:73` names `zygo-scan`, because `test_table_covers_every_outside_read` finds the `path` of the new manifest; the text at `scope.py:19` and `scope.py:39-41` and at `scope_test.py:73` names the new owner; `test_file_outside_crates_and_docs_selects_zygo_alone` (`scope_test.py:203`) expects `-p zygo-scan`. The diff mode also selects `zygo-scan` as a dependent when `zygo-config` or `zygo-core` changes. The limits of the diff mode stay as they are (a docs-only change runs no scan); the plan mode of CI-3 removes them.
- `CLAUDE.md:36` names `crates/zygo-scan` as the owner of the test target. The crate list (`CLAUDE.md:22-31`) gets a line for `zygo-scan`. This node changes no other line of `CLAUDE.md`.
- With today's `ci.yml`, the pattern `*" -p zygo "*` (`ci.yml:107`) does not match `-p zygo-scan`. This node changes no workflow file.

## Plan

Premise check, 2026-11-30: `tests/forbidden_content.rs` has six tests and the imports `regex`, `sha2`, `hex`, `walkdir`, `tempfile` and `zygo_config`; it has no difference from `origin/main` `6fb7d606`. The contract applies as written.

- [ ] 1. Tests first: `scope_test.py` expects `-p zygo-scan` for a changed file outside `crates/` and `docs/` (line 210, line 211) and its text at line 73 names the new owner. Run `python3 scripts/ci/scope_test.py`: it fails.
- [ ] 2. Add the member: `crates/zygo-scan/Cargo.toml` (dev-dependencies `regex`, `sha2`, `hex`, `walkdir`, `tempfile`, `zygo-config`; test target `forbidden_content` with `path = "../../tests/forbidden_content.rs"`), an empty `crates/zygo-scan/src/lib.rs`, the member line in `Cargo.toml`. Remove the `[[test]]` entry from `crates/zygo/Cargo.toml`. Let cargo write `Cargo.lock`.
- [ ] 3. `scope.py`: `SCAN_CRATE = "zygo-scan"`; the `OUTSIDE_READS` line for `tests/forbidden_content.rs` names `zygo-scan`; the text at line 19 and lines 39 to 41 names the new owner.
- [ ] 4. `CLAUDE.md`: a line for `zygo-scan` in the crate list; line 36 names `crates/zygo-scan`.
- [ ] 5. Run each Acceptance command alone.
- [ ] 6. Verification floor: `cargo test --workspace --locked --no-fail-fast`, `python3 scripts/ci/scope_test.py`, `cargo test -p zygo-scan`.
