# FM-8 — The hook table `TABLE` is checked with `table_faults`

**Spec:** feature-modules-design FM§6.6 ("The hook table"; "The host gates no hook call"), FM-D7, FM§6.16 (a hook with no `TABLE` row at run time), FM§14 (third risk); host-contract-design HC§6.1 (`TABLE` keeps its name and its row type), HC§6.7 rule 3, HC§11 item 7; acceptance item 13 (the `TABLE` part); roadmap row P5-16
**Files:** `crates/zygo/tests/module_registry.rs`
**Consumes:** `table_faults` (HC-5), `Words` (HC-5), `declared` (HC-6), `Contribution` (HC-6)
**Produces:** —
**Acceptance:** `cargo test --locked -p zygo --test module_registry --test cli_surface --test hook_session --test guard_hook --test work_hook` → all pass, with: the test of HC§11 item 7 for hooks in `module_registry.rs` is a `table_faults` call with the declared hook names and the names of `TABLE` (`crates/zygo/src/cmd/hook.rs:22-33`), and it still compares each `reads_stdin`; a new test with a planted declared hook that has no row, and one with a planted row that names no declared hook, each get the fault text of HC§6.7. `crates/zygo/src/cmd/hook.rs` is not changed: `TABLE`, its row type `Hook` and `run` (`:84-129`) stay, the lookup is by name, the exit code is 0 (HC-C2), and no check of a handler moves to the host (FM-D7). `cli_surface.rs` (the list of ten names) passes with no changed file.
**Premises:** the test of HC-6 for the hook names is not in `crates/zygo/tests/module_registry.rs` (another file name on the branch): the node changes the file that holds it and names it in its pull request. The words of the fault texts for this table are not fixed by a spec: the node uses `hook`, `hook table` and `the declared hooks`, in the form of HC§6.7 rule 3. `TABLE` has a row that no module declares, or a declared hook has no row (found at planning: none; the ten names are equal): the declaration is wrong → the node records the fault for the node that holds `crates/zygo-core/src/module/base.rs` at that time and does not change `TABLE`. The executor cannot run `cargo test` → the default is that the node is not done.

## Plan

Parent: 5a5752cd13d632923dde50ec6ea1455528086de7

(`git merge-base HEAD origin/phase-5`; compute it again after each merge into the node branch.)

Premise outcomes:

- The test of HC-6 for the hook names is in `crates/zygo/tests/module_registry.rs` (`module_hooks_equal_the_hook_table`, commit `ba498cde`). It was already a `table_faults` call, with the set word `the module registry`. No other file changes.
- The declared hook names and the names of `TABLE` are equal: the ten names; the test passes with no fault. `TABLE` is not changed.
- The words: entry `hook`, table `hook` (the texts say `the hook table`; HC§6.7 rule 3 adds the word `table`, as `adapter` gives `the adapter table`), set `the declared hooks`.

- [x] 1. In `module_registry.rs`: the constant `HOOK_WORDS` and the helper `hook_rows`; `module_hooks_equal_the_hook_table` calls `table_faults(&HOOK_WORDS, &declared(Contribution::Hook), &hook_rows())` and keeps the `reads_stdin` comparison.
- [x] 2. New test `module_hooks_a_declared_hook_with_no_row_is_a_fault`: the declared names and `planted-hook` give `["hook planted-hook: no row in the hook table"]`.
- [x] 3. New test `module_hooks_a_row_that_names_no_declared_hook_is_a_fault`: the rows and `planted-row` give `["hook row planted-row: no hook of the declared hooks has this id"]`.
- [x] 4. Revert proofs: with no planted name, each new test fails (`left: []`); with `work` removed from the rows and `planted-row` added, `module_hooks_equal_the_hook_table` fails with the two fault texts. Restored after each.
- [x] 5. Acceptance: all pass; `cargo fmt --all --check` exit 0.

## Test logic edits

- literals crates/zygo/tests/module_registry.rs: +"hook planted-hook: no row in the hook table" x1, +"hook row planted-row: no hook of the declared hooks has this id" x1, +"planted-hook" x1, +"planted-row" x1, +"the declared hooks" x1, -"the module registry" x1 — FM-8 (Acceptance): the set word of the hook table check is `the declared hooks` (HC§6.7 rule 3), in place of `the module registry` (the verb test keeps its own); the other literals are the two new planted tests and their HC§6.7 fault texts
