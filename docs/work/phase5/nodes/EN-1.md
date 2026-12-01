# EN-1 — Enlistment base: `live_direct`, the sweep as a function, and the tests of E§11 steps 1 to 3

**Spec:** docs/specs/2026-11-30-auto-enlistment-design.md E§11 steps 1, 2 and 3, E§5.2, E§5.3, E§5.6, E§6; acceptance items 3, 8, 12 of E§13; roadmap row P5-40 (the part that pull request #324 did not build)
**Files:** `crates/zygo-workspace/src/state.rs`, `crates/zygo-workspace/src/enlist.rs`, `crates/zygo-workspace/tests/state.rs`, `crates/zygo-workspace/tests/enlist.rs`, `crates/zygo-core/src/session_view.rs`, `docs/specs/2026-11-30-auto-enlistment-design.md` (one change-log line: which function names of E§11 step 3 the code has)
**Consumes:** —
**Produces:** `zygo_workspace::state::Store::live_direct(&self, ws: &Workspace) -> Vec<String>` (the keys of the direct records whose launcher is live, in key order), `zygo_workspace::enlist::sweep(store: &Store, sessions_dir: &Path, keep: Duration, now: u64, bound: Duration) -> Vec<String>` (E§5.6; the removed keys; `join` calls it)
**Acceptance:** `cargo test -p zygo-workspace --locked enlist_ && cargo test -p zygo-core --locked enlist_` → each command runs one test or more (0 tests is a fail) and all pass; each test name of E§11 steps 1, 2 and 3 exists (22 names: 4, 3 and 15) and runs with no `--ignored`; a test of today with the same behavior under another name gets the name of E§11; the bound of the wait for `lock` is 5 s (E§5.2), by a constant that a test reads
**Premises:** the structure of `main` (pull request #324: the name choice and the new state are inside `enlist::join`, not the functions `choose` and `new_state` of E§11 step 3): the 15 tests of step 3 can state their behavior through `join` → `join` stays, and this node records the names in the change log of the spec; a test of step 3 cannot state its behavior through `join` → this node makes the function of E§11 step 3 that the test needs, with the signature of E§11

## Plan
