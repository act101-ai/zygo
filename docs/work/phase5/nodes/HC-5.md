# HC-5 — The shared table check `zygo_core::registry::table_faults`; the client tables call it

**Spec:** host-contract-design HC§6.7 (rules 2 and 3; the three message texts and the three words), HC-G3, HC-D12, HC-C8, HC§9 (`registry.rs`, the two client table files); acceptance item 14; roadmap row P5-25
**Files:** `crates/zygo-core/src/registry.rs`, `crates/zygo-core/src/lib.rs`, `crates/zygo-launch/src/client/mod.rs`, `crates/zygo/src/cmd/client/mod.rs`
**Consumes:** —
**Produces:** `zygo_core::registry::Words { pub entry: &'static str, pub table: &'static str, pub set: &'static str }`, `zygo_core::registry::table_faults(words: &Words, declared: &[&str], rows: &[&str]) -> Vec<String>`
**Acceptance:** `cargo test --locked --lib -p zygo-core -p zygo-launch -p zygo -- table two_rows names_no` → all pass: the unit tests of `registry.rs`, each named `table_faults_…` (one for each of the three texts of HC§6.7 rule 3, with words that are not the client words, and one for the order: the declared names first, in order, then the rows); the four adapter table tests of `crates/zygo-launch/src/client/mod.rs:63-94` with no change to an expected text; the shim table test `the_shim_table_has_one_row_per_client`, which calls `table_faults`; `crates/zygo-launch/src/client/mod.rs` holds no function `table_faults` of its own
**Premises:** code outside the two table files calls `zygo_launch::client::table_faults` (found at planning: none): none → the function is removed from `zygo-launch`; a caller exists → the caller moves to `zygo_core::registry::table_faults` with the words `client`, `adapter` and `Agent::ALL`. The words `client`, `adapter` and `Agent::ALL` give a text that differs from a text that the adapter tests pin (`:79`, `:86`, `:93`): no → done; yes → the function is wrong, not the test: the node corrects the function and changes no expected text (item 14); the executor cannot run `cargo test` → the default is that the node is not done.

## Plan
