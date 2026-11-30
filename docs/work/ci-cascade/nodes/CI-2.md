# CI-2 — The scan test becomes the test target of the new workspace member `zygo-scan`

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§6.4 (D5: the new member, its dev-dependencies, the `[[test]]` entry, the references), C§9 (rows `Cargo.toml`, `Cargo.lock`, `crates/zygo-scan/Cargo.toml`, `crates/zygo-scan/src/lib.rs`, `crates/zygo/Cargo.toml`, `CLAUDE.md` crate list and line 36), C§10 (second item), C§11.1 (`cargo test -p zygo-scan`; `cargo test -p zygo --test forbidden_content`)
**Files:** `Cargo.toml`, `Cargo.lock`, `crates/zygo-scan/Cargo.toml`, `crates/zygo-scan/src/lib.rs`, `crates/zygo/Cargo.toml`, `scripts/ci/scope.py`, `scripts/ci/scope_test.py`, `CLAUDE.md`
**Consumes:** —
**Produces:** `zygo-scan` (workspace member in `crates/zygo-scan/`, with no dependency on a member; test target `forbidden_content` with `path = "../../tests/forbidden_content.rs"`; an empty `src/lib.rs`); `SCAN_CRATE = "zygo-scan"` in `scripts/ci/scope.py`
**Acceptance:** `cargo test -p zygo-scan --locked` → exit 0, and the output shows the tests of the target `forbidden_content` (`no_forbidden_content` is one of them); `cargo test -p zygo --test forbidden_content` → an error: no test target with this name; `python3 scripts/ci/scope_test.py` → exit 0; `python3 scripts/ci/scope.py --files .gitignore` → `-p zygo-scan`
**Premises:** —

## Contract detail

This section is part of the contract.

- `tests/forbidden_content.rs` stays at its path (D-9). Thus `root()` (`tests/forbidden_content.rs:32-34`), the path at line 222, `scripts/check-premises.sh:344` and `tools/test-edits/src/main.rs:2420` stay true with no change.
- The dev-dependencies of `zygo-scan` are `regex`, `sha2` and `walkdir` (C§6.4). Each is in `[workspace.dependencies]` of `Cargo.toml` now. The other dependencies of `zygo` stay: `crates/zygo/tests/decision_gate.rs:300` uses `walkdir`.
- `crates/zygo/Cargo.toml:49-51` (the `[[test]]` entry) goes away.
- The diff mode of `scope.py` stays correct until CI-5 removes it (D-10): `SCAN_CRATE` (`scope.py:178`) gets the value `zygo-scan`; the `OUTSIDE_READS` line `scope.py:73` names `zygo-scan`, because `test_table_covers_every_outside_read` finds the `path` of the new manifest; the text at `scope.py:19` and `scope.py:39-41` and at `scope_test.py:73` names the new owner; `test_file_outside_crates_and_docs_selects_zygo_alone` (`scope_test.py:203`) expects `-p zygo-scan`.
- `CLAUDE.md:36` names `crates/zygo-scan` as the owner of the test target. The crate list (`CLAUDE.md:22-31`) gets a line for `zygo-scan`. This node changes no other line of `CLAUDE.md`.
- With today's `ci.yml`, the pattern `*" -p zygo "*` (`ci.yml:107`) does not match `-p zygo-scan`. This node changes no workflow file.

## Plan
