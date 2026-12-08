# MP-4 — The vendoring tool of act-lite is gone, and no test of `zygo-plugins` reads the vendored copy

**Spec:** design.md §4.11; `docs/specs/2026-12-07-zygo-marketplace-design.md` MK§6.2
**Files:** `scripts/vendor-act-lite.sh` (deleted), `scripts/test-build-marketplace.sh`, `crates/zygo-plugins/src/builtin.rs`, `crates/zygo-plugins/examples/pin_digests.rs`, `crates/zygo-plugins/tests/builtin.rs`, `crates/zygo-plugins/tests/trust.rs`, `crates/zygo-plugins/Cargo.toml` and `Cargo.lock` (only when a dependency has no other user), `scripts/ci/scope.py`, `scripts/ci/scope_test.py`
**Consumes:** `zygo_config::marketplace_pin::pinned_names` (MP-3)
**Produces:** —
**Seams:** the test target `builtin` of `zygo-plugins`: `zygo_plugins::builtin::{approved, approved_from_pin, approved_from, render_approved}`, `zygo_plugins::select::selection` and `zygo_plugins::snapshot::snapshot_in` on a marketplace repository that the test makes
**Acceptance:** `cargo test -p zygo-plugins --test builtin` → all pass, and: (1) no test of the target reads a path under `marketplace/` or `fixtures/act-lite/`; (2) the tests of the pin pre-approval (a pinned plugin with code is delivered with no question; another digest is not) pass on a plugin tree that the test writes; (3) the crate builds with no `write_fixture`

**The defect: the vendoring tool has no use after this program.** design.md §4 delivers act-lite as an external entry, so no copy is written. The copy has one writer: `scripts/vendor-act-lite.sh` calls `pin_digests fixture` (`scripts/vendor-act-lite.sh:44-49`), which calls `write_fixture` (`crates/zygo-plugins/examples/pin_digests.rs:57`; `crates/zygo-plugins/src/builtin.rs:221`). No other code calls `write_fixture`: the other hits of a search for the name are its tests (`crates/zygo-plugins/tests/builtin.rs`, the block that starts at line 67) and the vendor script.

Required:

- `scripts/vendor-act-lite.sh` is deleted, with its cases of `scripts/test-build-marketplace.sh` (case 6, lines 125-135, and line 6 and line 9 of the header).
- `write_fixture` is removed from `crates/zygo-plugins/src/builtin.rs`, with each item that only it uses: `write_fixture_in`, `rel_of`, `neutralize`, `person`, `replace`, `history_ids`, `norm`, `has_word`, `name_hit`, `strings` and their constants (`builtin.rs:22-55`, `:232-365`, `:393-503`). `disk_modes` stays: `check_on_disk` uses it (`builtin.rs:201-204`). `approved`, `approved_from_pin`, `approved_from` and `render_approved` do not change.
- The command `fixture` of the example `pin_digests` is removed (`pin_digests.rs:57`, the usage text, the module comment). The command `render` does not change.
- The tests of `write_fixture` are removed from `crates/zygo-plugins/tests/builtin.rs`. If node TR-1 added a `write_fixture` test to `crates/zygo-plugins/tests/trust.rs` (its Acceptance item 7, second part), that part is removed also; the `render_approved` part stays.
- `act_lite_src` reads `marketplace/plugins/act-lite` (`crates/zygo-plugins/tests/builtin.rs:459-461`), and `act_lite_tree` copies it (`builtin.rs:540-549`). Required: the tests that use them make their own plugin tree: a plugin with `.claude-plugin/plugin.json` and an `.mcp.json` that names one command, so that it has code and a digest. What each test asserts does not change.
- The test `act_lite_language_list_is_for_the_vendored_version` (`builtin.rs:528-536`) is removed: no vendored version exists. The language list stays a fixture of one recorded act-lite version (design.md §4.7).
- `scripts/ci/scope.py`: the row of `scripts/vendor-act-lite.sh` (`scope.py:213`) goes. The row that gives `fixtures/act-lite` to `zygo-plugins` (`scope.py:187`) goes when no file of that crate reads the folder (the one reader today is `builtin.rs:530`). `scripts/ci/scope_test.py` follows (`scope_test.py:1376-1378`).

Each removed test is a test-logic edit: write one entry for it in the node file section `## Test logic edits`, as `scripts/check-test-edits.sh` needs.

The copy `marketplace/plugins/act-lite/` and `marketplace/act-lite.pin` stay in this node. Node MP-5 deletes them when the marketplace lists the external entry.

**Note for the lead.** Node TR-1 changes `write_fixture` (no `<wasm>.pin` record) and tests it. This node removes the function after TR-1. If MP-4 is cut before TR-1 starts, TR-1 can leave the `write_fixture` part out.

## Test logic edits

- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_keeps_only_the_named_plugins — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_neutralizes_every_person_field — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_stops_when_a_rewrite_changes_a_digest — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_refuses_a_history_name_in_a_kept_file — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_skips_the_github_web_committer — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_refuses_a_first_name_alone — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_refuses_a_name_with_other_whitespace — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_refuses_a_name_as_a_json_key — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_refuses_a_name_in_markdown_front_matter — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_matches_name_words_at_word_boundaries_only — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_refuses_a_name_word_in_a_path — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_refuses_a_camel_case_name — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_refuses_a_github_handle — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_refuses_a_part_of_a_hyphenated_name — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_skips_service_accounts — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_skips_the_release_account — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::the_release_account_is_the_identity_of_the_release_commit — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_keeps_an_author_that_is_a_part_of_a_kept_plugin_name — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_refuses_a_person_name_beside_a_plugin_name_part — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_matches_unicode_case_and_non_utf8_text — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::act_lite_language_list_is_for_the_vendored_version — write_fixture and the vendored copy are gone (MP-4)
- removed crates/zygo-plugins/tests/builtin.rs::write_fixture_copies_the_wasm_like_each_file_and_writes_no_record — write_fixture and the vendored copy are gone (MP-4)
- renamed crates/zygo-plugins/tests/trust.rs::render_approved_fails_on_a_record_with_no_wasm_and_write_fixture_writes_the_wasm_and_no_record -> render_approved_fails_on_a_record_with_no_wasm — the write_fixture part is removed (MP-4)
