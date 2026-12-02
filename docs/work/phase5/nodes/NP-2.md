# NP-2 — The navigation plugin choice at delivery: never both, the choice line at launch and in `zygo plugins list`

**Spec:** docs/specs/2026-12-01-navigation-plugin-choice-design.md NP§6.1, NP§6.2, NP§6.4, NP§6.5, NP§6.6, NP§12 (the rows §15.2, §15.3, §15.9, O11, item 40a, `docs/install.md`, `README.md`); NP-C1, NP-C2, NP-C4, NP-D1 to NP-D7, NP-D10, NP-D11; acceptance items 7 to 16, and the part of item 17 for these rows; roadmap row P5-44
**Files:** `crates/zygo-plugins/src/snapshot.rs`, `crates/zygo-plugins/src/select.rs`, `crates/zygo-launch/src/adapter.rs`, `crates/zygo/src/cmd/plugins.rs`, `crates/zygo-plugins/tests/builtin.rs`, `crates/zygo-plugins/tests/snapshot.rs`, `crates/zygo-launch/tests/plugin_delivery.rs`, `crates/zygo-launch/tests/plugin_delivery_store.rs`, `crates/zygo-launch/tests/opencode.rs` (one `choice: None`; D33), `docs/specs/2026-11-18-zygo-design.md`, `docs/specs/2026-12-01-navigation-plugin-choice-design.md` (the dated note of line B′ at NP§6.2; D33), `docs/install.md`, `README.md`
**Consumes:** `NAV_PLUGINS` (NP-1), `navigation_plugin` (NP-1)
**Produces:** `zygo_plugins::snapshot::delivered_in(paths: &Paths, sel: &Selection, search_path: Option<&OsStr>, deadline: Instant) -> anyhow::Result<Delivered>`
**Acceptance:** `cargo test --locked -p zygo-plugins -p zygo-launch -p zygo np_choice` → the three crates build (the crate `zygo` calls `delivered_in` at `crates/zygo/src/cmd/plugins.rs:73`; it can have zero tests with this name), and in `zygo-plugins` and `zygo-launch` ten or more tests whose name holds `np_choice` run (one or more for each of the acceptance items 7 to 16 of NP§13; the changed test of item 11 is `np_choice_enabling_act101_needs_its_own_approval`) and all pass; a run of zero tests is a failure
**Premises:** the result of NP-1 for premise NP-P1: NP§6.3 was built for act101 → the tests of items 7 to 9 also assert the navigation plugin name; NP-1 built no act101 part → the same tests assert the delivered plugin set and the lines only, and NP§6.1 is built as written. The per-node test-edit check (`sh scripts/check-test-edits.sh <parent> docs/work/phase5/nodes/NP-2.md`) for the change of `enabling_act101_needs_its_own_approval` (`crates/zygo-plugins/tests/builtin.rs:954-971`): it reports the change → the change is the one that NP§9 and base-spec item 40a name; record it in the node report and continue; it reports no change → continue; the executor cannot run the check → continue, and say so in the node report

## Plan

Parent: 0b17eb4c307dd0b8ac409c39528032b643a66a4c (`git merge-base HEAD origin/phase-5` at the start of execution; the planner's parent was 878516e85ac12345ba2bd8233e2a5961e5502200, and the one commit between them is D33, docs only)

Lead decisions (D33): D-a, D-b (line B′), D-c, D-d (`zygo plugins sync` gets the `PATH` argument only), D-e (only the base-spec rows of NP§12) are accepted.

### Premise results (planner, 2026-12-01, against the live code at the parent)

- **NP-P1 (result of NP-1): NP§6.3 was built for act101.** Evidence at the parent:
  - `crates/zygo-plugins/src/select.rs:23`: `pub const NAV_PLUGINS: [(&str, &str); 2] = [("act101", "act101"), ("act101", "act-lite")];`
  - `crates/zygo-launch/src/adapter.rs:144`: `PluginDelivery::navigation_plugin: Option<&'static str>`. `:150-151`: the helper `navigation_plugin` gives the first `NAV_PLUGINS` entry that is delivered with its MCP server. `:161` (snapshot form) and `:168-172` (converted form) use it.
  - `crates/zygo-launch/src/launcher.rs:708`: the act-lite version check runs only for `Some("act-lite")`. `:760`: the view gets `navigation_plugin`.
  - `crates/zygo-core/src/session_view.rs:28`; `crates/zygo-hooks/src/session_text.rs:41` (the sentence with the name); `crates/zygo-work/src/hooks.rs:287` (`NAV_SERVERS` with `act101`).
  - Base spec rows §8.6 item 7, §10.5, §15.4, O12 and item 19a carry the mark *(changed 2026-12-01, navigation plugin choice design)*, and the NP-1 change-log row is at `docs/specs/2026-11-18-zygo-design.md:1225`. The graph row of NP-1 is DONE (#356, af0a8bec).
  - The test `np_nav_act101_store_names_act101` (`crates/zygo-launch/tests/plugin_delivery_store.rs`) passes at the parent.
  - **Branch of the Premises line:** the tests of items 7 to 9 also assert the navigation plugin name (`PluginDelivery::navigation_plugin`). Each client form is covered, so these assertions go in `crates/zygo-launch/tests/plugin_delivery_store.rs`.
- **The callers of `delivered_in`.** Each one is in the Files line:
  - `crates/zygo-launch/src/adapter.rs:167` (`converted_delivery`) gets `req.search`.
  - `crates/zygo/src/cmd/plugins.rs:73` (`zygo plugins sync`) gets `std::env::var_os("PATH").as_deref()`, as `:62` does.
  - `crates/zygo-plugins/tests/snapshot.rs:263`, `:412`, `:450`, `:455`, `:625` get `None`. `:602` is the signature assertion in `contract_signatures_exist` and becomes `fn(&Paths, &Sel, Option<&OsStr>, Instant) -> anyhow::Result<Delivered>`.
  - `crates/zygo-launch/tests/plugin_delivery.rs:103` gets `None`.
  - A search of the repository (`crates/`, `tools/`, `scripts/`) found no other caller. `docs/work/phase5/nodes/PS-1.md` consumes the new signature.
- **The callers of `deliver_from`** (`pub(crate)`): `snapshot.rs:89` (the private `deliver`, which `snapshot_in` and `delivered_in` call) and `select.rs:334` (`list`). Both callers have a `PATH` already: `snapshot_in` has `search_path`, and `list` has `search_path`.
- **A file outside the Files line (see D-a).** `crates/zygo-launch/tests/opencode.rs:1638-1645` (`fn delivered`) builds a `Delivered` struct literal. The new field of `Delivered` (NP§6.2) breaks it at compile time.
- **A test of NP-1 that NP-2 must change (see D-c).** `np_nav_both_delivered_names_act101_first` (`plugin_delivery_store.rs`, the last test) asserts that `act101:act101` **and** `act101:act-lite` are both delivered. After NP§6.1 that assertion fails.
- **`serde_json` `preserve_order`** is on in `zygo-plugins` (`crates/zygo-plugins/Cargo.toml:13`). Thus `filter_mcp(...).missing` keeps the order of the file, and "the first MCP server whose command is not found" (NP§6.2) is the first missing entry in that order.
- **`zygo plugins sync`** (`plugins.rs:73`) prints only `Delivered.details`. It does not print the choice line (see D-d).
- **Helpers.** `crates/zygo-plugins/tests/common/mod.rs` is not in the Files line. Each new helper goes in the test file that uses it (`snapshot.rs`, `builtin.rs`). The helpers that exist are `stored_multi`, `approve`, `snap`, `merged`, `mp`, `exe`, `FORGED`/`FORGED_ESC` (`snapshot.rs:565`), `world`, `bin` and `load_pinned` (`builtin.rs`).
- **Semantic conflicts with nodes merged recently on `phase-5`:**
  - HC-6/HC-7 (module registry, `crates/zygo-core/src/module/`): the registry names only the verb `plugins` (`base.rs:45`, `order.rs:29`). It has no delivery, navigation or act101 data, so there is no conflict.
  - LQ-2 (c231629c) changed `crates/zygo-plugins/tests/snapshot.rs` (the embedded verb list) and added a §17.1 change-log row to the base spec. Both changes are in the parent. NP-2 adds new tests at the end of `snapshot.rs` and appends its change-log row after the LQ-2 row. There is no overlap.
  - EN-3 changed `launcher.rs`, which is not an NP-2 file.
  - Open nodes that wait for NP-2: OC-2 (base spec), PS-1 (consumes the `delivered_in` signature) and PS-2. NP-2 must keep the signature exactly as the Produces line gives it.

## Report

- **Premise NP-P1 (executor, 2026-12-01, at 0b17eb4c):** the result of NP-1 holds. `NAV_PLUGINS` is at `crates/zygo-plugins/src/select.rs:23`, `PluginDelivery::navigation_plugin` and its helper at `crates/zygo-launch/src/adapter.rs:144`, `:150`. Branch: the tests of items 7 to 9 also assert the navigation plugin name (`plugin_delivery_store.rs`).
- **The per-node test-edit check:** see `## Test logic edits`. It reported the rename of `enabling_act101_needs_its_own_approval`; the change is the one that NP§9 and base-spec item 40a name.
- **Test changes that the check does not see:** the signature type in `contract_signatures_exist` (`snapshot.rs`) gets `Option<&OsStr>`; each `delivered_in` call of the parent's tests (`zygo-plugins/tests/snapshot.rs`, `zygo-launch/tests/plugin_delivery.rs`) gets `None` before the deadline, with no expected value changed; `crates/zygo-launch/tests/opencode.rs` gets `choice: None` in its `Delivered` literal (D33). D-c (D33): the NP-1 test `np_nav_both_delivered_names_act101_first` keeps its name; its first assertion changes from "holds `act101:act101` and `act101:act-lite`" to "holds `act101:act101` and not `act101:act-lite`" (NP§6.1); its `navigation` and `navigation_plugin` assertions do not change.
- **Map of NP§13 items 7 to 16:**
  - 7: `np_choice_both_available_gives_act101_and_line_a`, `np_choice_each_client_gets_act101_and_line_a`
  - 8: `np_choice_without_act_lite_program_gives_act101_and_no_missing_line`, `np_choice_each_client_without_act_lite_program_gets_act101`
  - 9: `np_choice_without_act_gives_act_lite_and_line_b`, `np_choice_each_client_without_act_gets_act_lite_and_line_b`
  - 10: `np_choice_without_either_program_gives_act_lite_with_no_server`, `np_choice_each_client_without_either_program_has_no_navigation`
  - 11: `np_choice_act101_not_approved_gives_act_lite_and_no_choice_line`, `np_choice_enabling_act101_needs_its_own_approval`
  - 12: `np_choice_only_one_navigation_plugin_is_as_today`
  - 13: `np_choice_profile_chooses`
  - 14: `np_choice_line_b_escapes_the_command`
  - 15: `np_choice_plugins_list_prints_line_a_once`
  - 16: `np_choice_required_act_lite_is_left_out`
  - NP§6.1 table rows 6 and 7: `np_choice_act101_store_copy_changed_gives_act_lite_and_no_choice_line`, `np_choice_act_lite_not_a_candidate_gives_act101_and_no_choice_line`. Line B′ (D33): `np_choice_act101_without_a_server_is_left_out`.
- **Revert proofs** (each change made, the named test failed, the change undone): no call of the choice rule; line A not pushed; the text of line B changed; no `esc` of the command; no server read as available (line B′); `deliver_from` given no `PATH`; `converted_delivery` given `None` in place of `req.search`; `list` without the choice line; a choice line with one candidate; the rule skipped for a required act-lite.
- **`zygo plugins sync`** (D-d): gets the launch `PATH` argument only; it prints no choice line.

