# HC-5 — The shared table check `zygo_core::registry::table_faults`; the client tables call it

**Spec:** host-contract-design HC§6.7 (rules 2 and 3; the three message texts and the three words), HC-G3, HC-D12, HC-C8, HC§9 (`registry.rs`, the two client table files); acceptance item 14; roadmap row P5-25
**Files:** `crates/zygo-core/src/registry.rs`, `crates/zygo-core/src/lib.rs`, `crates/zygo-launch/src/client/mod.rs`, `crates/zygo/src/cmd/client/mod.rs`
**Consumes:** —
**Produces:** `zygo_core::registry::Words { pub entry: &'static str, pub table: &'static str, pub set: &'static str }`, `zygo_core::registry::table_faults(words: &Words, declared: &[&str], rows: &[&str]) -> Vec<String>`
**Acceptance:** `cargo test --locked --lib -p zygo-core -p zygo-launch -p zygo -- table two_rows names_no` → all pass: the unit tests of `registry.rs`, each named `table_faults_…` (one for each of the three texts of HC§6.7 rule 3, with words that are not the client words, and one for the order: the declared names first, in order, then the rows); the four adapter table tests of `crates/zygo-launch/src/client/mod.rs:63-94` with no change to an expected text; the shim table test `the_shim_table_has_one_row_per_client`, which calls `table_faults`; `crates/zygo-launch/src/client/mod.rs` holds no function `table_faults` of its own
**Premises:** code outside the two table files calls `zygo_launch::client::table_faults` (found at planning: none): none → the function is removed from `zygo-launch`; a caller exists → the caller moves to `zygo_core::registry::table_faults` with the words `client`, `adapter` and `Agent::ALL`. The words `client`, `adapter` and `Agent::ALL` give a text that differs from a text that the adapter tests pin (`:79`, `:86`, `:93`): no → done; yes → the function is wrong, not the test: the node corrects the function and changes no expected text (item 14); the executor cannot run `cargo test` → the default is that the node is not done.

## Test logic edits

- literals crates/zygo-launch/src/client/mod.rs: +"Agent::ALL" x1, +"adapter" x1, +"client" x1 — the three words of the adapter table, which the four tests now give to `zygo_core::registry::table_faults` (HC§6.7 rule 3); no expected text changes
- literals crates/zygo/src/cmd/client/mod.rs: +"Agent::ALL" x1, +"client" x1, +"shim" x1 — the three words of the shim table for the new call of `table_faults` in `the_shim_table_has_one_row_per_client`; no assertion of the parent is removed

## Plan

Parent: 61bd260c333dfd2c6467de3136d7ba6d24e7f023

### What the node does

The check of a behavior table moves from `zygo-launch` to `zygo-core`, and gets three words as an argument. The adapter table test and the shim table test call the shared function. No text that a test expects changes. The user gets no change.

Produces (copy of the contract):

```rust
// crates/zygo-core/src/registry.rs
pub struct Words { pub entry: &'static str, pub table: &'static str, pub set: &'static str }
pub fn table_faults(words: &Words, declared: &[&str], rows: &[&str]) -> Vec<String>
```

Rules for all steps:

- Change only the four files of the **Files:** line and this node file. Change no `Cargo.toml` and no `Cargo.lock`: `zygo-core` gets no dependency.
- `ADAPTERS`, `adapter_for`, `SHIMS`, `shim_for` and the panic texts in `adapter_for` and `shim_for` do not change.
- Each commit ends with the trailers that your brief gives. No Claude attribution.
- Run each command in the top folder of the checkout.

### Part 1 — `zygo_core::registry`

- [x] **1. Write the failing tests.** Create `crates/zygo-core/src/registry.rs` with only this test module. Add `pub mod registry;` to `crates/zygo-core/src/lib.rs`, between `pub mod paths;` and `pub mod session_dir;`. The words are not the client words.

```rust
#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: Words = Words { entry: "tool", table: "handler", set: "order::TOOLS" };

    #[test] // HC§6.7 rule 3, text 1
    fn table_faults_reports_a_declared_name_with_no_row() {
        assert_eq!(table_faults(&WORDS, &["a", "b"], &["a"]), ["tool b: no row in the handler table"]);
    }

    #[test] // HC§6.7 rule 3, text 2
    fn table_faults_reports_a_declared_name_with_more_than_one_row() {
        assert_eq!(table_faults(&WORDS, &["a", "b"], &["b", "a", "b", "b"]), ["tool b: 3 rows in the handler table"]);
    }

    #[test] // HC§6.7 rule 3, text 3
    fn table_faults_reports_a_row_that_names_nothing_declared() {
        assert_eq!(table_faults(&WORDS, &["a"], &["a", "x"]), ["handler row x: no tool of order::TOOLS has this id"]);
    }

    #[test] // HC§6.7 rule 3: the declared names first, in their order; then the rows, in their order
    fn table_faults_gives_the_declared_names_first_in_order_then_the_rows() {
        assert_eq!(
            table_faults(&WORDS, &["c", "a", "b"], &["y", "b", "x", "b"]),
            [
                "tool c: no row in the handler table",
                "tool a: no row in the handler table",
                "tool b: 2 rows in the handler table",
                "handler row y: no tool of order::TOOLS has this id",
                "handler row x: no tool of order::TOOLS has this id",
            ]
        );
        assert_eq!(table_faults(&WORDS, &["c", "a", "b"], &["b", "c", "a"]), Vec::<String>::new());
    }
}
```

- [x] **2. See them fail.** `cargo test --locked --lib -p zygo-core -- table_faults` → the build fails: `Words` and `table_faults` are not found in this scope.

- [x] **3. Implement.** In `crates/zygo-core/src/registry.rs`, above the test module, add the two items of "Produces" with exactly that signature, each with a doc comment that names HC§6.7 rule 3. Use `std` only. The behavior:
  - For each name of `declared`, in order: count the rows equal to the name. Count 0 gives `format!("{entry} {name}: no row in the {table} table")`. Count 1 gives nothing. Count `n` > 1 gives `format!("{entry} {name}: {n} rows in the {table} table")`.
  - Then, for each row of `rows`, in order: a row that is equal to no name of `declared` gives `format!("{table} row {row}: no {entry} of {set} has this id")`.
  - `entry`, `table` and `set` are the fields of `words`. The function writes no other text.

- [x] **4. See them pass.** `cargo test --locked --lib -p zygo-core -- table_faults` → `4 passed; 0 failed`.

- [x] **5. Commit.** `cargo fmt --all`, then commit `registry.rs` and `lib.rs`: `feat(core): table_faults, the shared check of a behavior table (HC-5)`.

### Part 2 — the adapter table (`crates/zygo-launch/src/client/mod.rs`)

- [x] **6. Premise 1: find the callers.** `grep -rn "table_faults" --include='*.rs' crates tools tests`. Expected (found at planning): lines of `crates/zygo-core/src/registry.rs` and `crates/zygo-launch/src/client/mod.rs` only. Outcome "none outside": do step 9 as written. Outcome "a caller exists in another file": stop and report if that file is not in the **Files:** line; else, in step 9, change that caller to `zygo_core::registry::table_faults` with the words `client`, `adapter` and `Agent::ALL`, the ids of `Agent::ALL` as `declared`, and its rows.

- [x] **7. Change the calls in the four tests.** In the module `tests` of `crates/zygo-launch/src/client/mod.rs`, add after `use super::*;`:

```rust
    use zygo_core::registry::{table_faults, Words};

    const WORDS: Words = Words { entry: "client", table: "adapter", set: "Agent::ALL" };
```

  Then change only the call on four lines (line numbers of the parent). The second argument of each `assert_eq!` stays as it is, byte for byte:
  - `:66` `table_faults(&rows)` → `table_faults(&WORDS, &ids(), &rows)`
  - `:79` `table_faults(head)` → `table_faults(&WORDS, &ids, head)` (here `ids` is the local variable)
  - `:86` `table_faults(&rows)` → `table_faults(&WORDS, &ids(), &rows)`
  - `:93` `table_faults(&rows)` → `table_faults(&WORDS, &ids(), &rows)`

  Do not remove the old function yet. The named import in the test module takes the place of the old function there.

- [x] **8. Premise 2: do the words give the pinned texts?** `cargo test --locked --lib -p zygo-launch -- table two_rows names_no` → `4 passed; 0 failed` (`the_adapter_table_has_one_row_per_client`, `a_table_with_a_client_missing_fails`, `a_client_with_two_rows_fails`, `a_row_that_names_no_client_fails`). This is the check that decides the premise.
  - Pass (expected: the three formats of step 3 with these words are the three texts of the old function): continue.
  - A test fails on a text: the function of step 3 is wrong, not the test. Correct `registry.rs` and its tests of step 1 to the texts of HC§6.7 rule 3. Change no expected text in this file. Run steps 4 and 8 again.

- [x] **9. Remove the old function.** Delete `pub fn table_faults(rows: &[&str]) -> Vec<String>` with its doc comment (parent lines `:27-45`) from `crates/zygo-launch/src/client/mod.rs`. Add nothing in its place. Check: `grep -c "fn table_faults" crates/zygo-launch/src/client/mod.rs` → `0`.

- [x] **10. See the tests pass.** `cargo test --locked --lib -p zygo-launch -- table two_rows names_no` → `4 passed; 0 failed`, and the build gives no warning for this file.

### Part 3 — the shim table (`crates/zygo/src/cmd/client/mod.rs`)

- [x] **11. The shim test calls the shared check.** In the module `tests`, add `use zygo_core::registry::{table_faults, Words};` after `use super::*;`. In `the_shim_table_has_one_row_per_client`, add these lines directly after the line `let rows: Vec<&str> = ...;`. Change no other line of the test. The words follow the panic text of `shim_for` (`client {id}: no row in the shim table`).

```rust
        let declared: Vec<&str> = Agent::ALL.iter().map(|a| a.spec().id).collect();
        let words = Words { entry: "client", table: "shim", set: "Agent::ALL" };
        assert_eq!(table_faults(&words, &declared, &rows), Vec::<String>::new());
```

- [x] **12. See it pass, and see that it can fail.** `cargo test --locked --lib -p zygo -- the_shim_table_has_one_row_per_client` → `1 passed; 0 failed`. Then, for one run only, change `&rows` to `&rows[1..]` in the new assertion: the test fails with one fault of the form `client <id>: no row in the shim table`. Restore the line; the test passes again.

- [x] **13. Commit.** `cargo fmt --all`, then commit the two client table files: `refactor(client): the adapter table and the shim table call zygo_core::registry::table_faults (HC-5)`.

### Part 4 — test logic edits

This node changes test code that exists at the parent: the four calls of step 7 and the test of step 11.

- [x] **14. Run the check with a clean tree.** `git status --short` → no output. Then `sh scripts/check-test-edits.sh 61bd260c333dfd2c6467de3136d7ba6d24e7f023 docs/work/phase5/nodes/HC-5.md`. Exit 2 means that the tree is not clean or the helper did not build: correct that first. Expected: exit 1 and one line for each of the two client table files, of the form `literals <file>: +"Agent::ALL" x1, ...` (the new word literals).

- [x] **15. Write the section.** Add `## Test logic edits` to this node file, between the **Premises:** line and `## Plan` (as in `docs/work/phase5/nodes/HC-1.md:10`). Each line of the output of step 14 becomes one entry: `- <the output line, copied exactly> — <reason>`. The true reasons:
  - `crates/zygo-launch/src/client/mod.rs`: the three words of the adapter table, which the four tests now give to `zygo_core::registry::table_faults` (HC§6.7 rule 3); no expected text changes.
  - `crates/zygo/src/cmd/client/mod.rs`: the three words of the shim table for the new call of `table_faults` in `the_shim_table_has_one_row_per_client`; no assertion of the parent is removed.
  - A line for another file, or a line that is not `literals` (a removed or renamed test, a changed attribute): this plan has no reason for it. Undo that change; do not list it.
  - Exit 0 at step 14 with no offence line: write the section with the one line `None.`.

- [x] **16. Commit and run the check again.** Commit the node file: `docs(phase-5): test logic edits of node HC-5`. Then run the command of step 14 → exit 0, no offence line.

### Part 5 — verification

- [x] **17.** `cargo fmt --all --check` → exit 0, no output.
- [x] **18. Acceptance, exactly:** `cargo test --locked --lib -p zygo-core -p zygo-launch -p zygo -- table two_rows names_no` → each of the three test binaries has `0 failed`, with these counts: `zygo-core` 4 passed (the `registry::tests::table_faults_…` tests); `zygo-launch` 4 passed (the adapter table tests); `zygo` 2 passed (`cmd::client::tests::the_shim_table_has_one_row_per_client`, and `cmd::work::tests::parse_table`, which the word `table` also matches). A lower count means that a test was renamed or lost: correct it.
- [x] **19.** `grep -c "fn table_faults" crates/zygo-launch/src/client/mod.rs` → `0`. `git diff --stat 61bd260c333dfd2c6467de3136d7ba6d24e7f023 -- '*.toml' Cargo.lock` → no output. `git diff --name-only 61bd260c333dfd2c6467de3136d7ba6d24e7f023` → the four files of the **Files:** line and this node file only.
- [x] **20.** `cargo test --locked -p zygo-core -p zygo-launch -p zygo` → `0 failed` in each test binary. If `cargo test` cannot run, the node is not done (Premises): report it.
- [x] **21.** `cargo test -p zygo-scan --test forbidden_content` → `0 failed`.
- [x] **22.** `python3 -m unittest discover -s scripts/ci -p '*_test.py'` → `OK`.
- [x] **23.** `git status --short` → no output; then the command of step 14 → exit 0.
