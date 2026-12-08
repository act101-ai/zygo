# ML-6 — The moved mail sync tests assert again what the old tests asserted, or the report proves why not

**Spec:** design.md §3.9; mail sync design S§8.3, S§19 #23 (`docs/specs/2026-11-24-mail-sync-design.md`); workspace mail design M§7.3
**Files:** `plugins/zygo-mail/tests/public.rs`, `plugins/zygo-mail/tests/import.rs`, `plugins/zygo-mail/tests/sync_pass.rs`, `plugins/zygo-mail/tests/sync_lock.rs` (new), `plugins/zygo-mail/tests/common/mod.rs`, `crates/zygo/src/cmd/mail.rs`
**Consumes:** —
**Produces:** —
**Seams:** the mail sync of the plugin through the test host of `plugins/zygo-mail/tests/common`; `zygo::cmd::mail::sync_env`
**Acceptance:** `cargo test --manifest-path plugins/Cargo.toml -p zygo-mail --test sync_pass` → all tests pass

`[plugin-host:92]`, part 1 (the single tests). Commit `8baaef82` moved the tests of the removed crate `zygo-mail-sync` (deleted in `1d358bc3`) into `plugins/zygo-mail/tests/`. These assertions changed or went away:

- `probe_command_is_anonymous`: the old test asserted `c.get_current_dir() == Some(home)` and that `GIT_ASKPASS` and `SSH_ASKPASS` are removed. The new test (`plugins/zygo-mail/tests/public.rs:139-162`) has no current-folder assert and asserts an empty `GIT_ASKPASS`.
- `sync_env_keeps_paths_and_default_policy`: the policy assert is gone; the test is now `sync_env_keeps_paths` (`crates/zygo/src/cmd/mail.rs:745-752`).
- `incoming_is_never_swept`: the sweep step and its assert of three files are gone (`plugins/zygo-mail/tests/import.rs:495`, comment "the sweep is not in the plugin").
- `idle_member_is_woken_once_busy_member_is_not`: the old test asserted one wake; the new one asserts two (`plugins/zygo-mail/tests/sync_pass.rs:1340` onward). The `live(&b.paths, "sbob")` guard is gone.
- `a_released_sync_lock_is_free_while_a_spawning_child_holds_a_copy_of_its_descriptor` (old `crates/zygo-mail-sync/tests/sync_lock.rs:183`) has no copy in the plugin tests.

Required: each old assertion that still holds for the plugin is in the moved test again. For each one that cannot hold, the node report gives file:line evidence of the behaviour that replaced it (for example the host's `secrets.check` for the policy; the host lock for the descriptor case). A wake count is a fact of S§19 #23: an idle member is woken once within `wake_gap`, a busy one not at all. The new test counts wake requests to the host, and its comment puts the gap rule in the core (`sync_pass.rs`, "each import asks the host for a wake"). The node shows, with a test, that the layer which applies the gap gives one wake for the two requests. If no layer does, that is a defect, and the node fixes the code, not the test. The acceptance covers `sync_pass`; the other changed targets (`public`, `import`, `sync_lock`, the `zygo` unit test) run in the CI shards of their crates.
