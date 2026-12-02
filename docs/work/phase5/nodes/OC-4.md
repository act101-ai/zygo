# OC-4 — Session folder by path: no `OPENCODE_CONFIG_DIR`, inline `plugins` and `skills`, the §15 plugin file

**Spec:** docs/specs/2026-11-30-opencode-2-design.md V§6.1.4, V§6.1.5, V§6.2.1 (rows `plugins`, `skills`), V§6.4.1 (the place `plugins/zygo/index.js` only), V§6.4.9, V-D5, V-G4, V-C2, V-C3, V§11 (PV1), V§12 (§8.7 bullet 1: `OPENCODE_CONFIG_CONTENT` only and the session folder by path; §8.7 bullet 5: the plugin path; §15.3; K§6.1.2: `env_set`); acceptance items 1 (the keys `plugins` and `skills`), 6 and 7; roadmap row P5-34
**Files:** `crates/zygo-launch/src/client/opencode/mod.rs`, `crates/zygo-core/src/client/opencode.rs`, `crates/zygo-launch/tests/opencode.rs`, `crates/zygo-launch/tests/client_env.rs`, `crates/zygo-launch/tests/plugin_delivery.rs`, `crates/zygo-launch/tests/plugin_delivery_store.rs`, `crates/zygo-launch/tests/stub_launch.rs`, `crates/zygo-core/tests/client.rs`, `docs/specs/2026-11-18-zygo-design.md`, `docs/specs/2026-11-25-client-model-design.md`
**Consumes:** `v_premises` (OC-1), `inline_config` (OC-2)
**Produces:** `zygo_launch::client::opencode::PLUGIN_FILE: &str` = `"plugins/zygo/index.js"` (private; the place of the zygo plugin in the session folder); the session folder layout `<zygo session dir>/opencode/plugins/zygo/index.js` (the zygo plugin, `__ZYGO_PATH__` replaced), `<zygo session dir>/opencode/plugins/plugin-<plugin>/index.js` (a byte copy of the store part `opencode/plugin.js`), `<zygo session dir>/opencode/skills/<plugin>-<skill>/`, `<zygo session dir>/opencode/plugin-root/<plugin>/`; the inline keys `plugins: [<absolute folder path>, ...]` (the zygo plugin folder first) and `skills: [<absolute folder path>, ...]`; `ClientSpec.env_set` for OpenCode = `&["OPENCODE_CONFIG_CONTENT"]` (with `OPENCODE_CONFIG_DIR` added when the PV1 branch is `fails`); the child environment of `build`: `OPENCODE_CONFIG_CONTENT` only
**Acceptance:** `cargo test --locked -p zygo-launch -p zygo-core oc2_folder` → at least one test for each of the acceptance items 6 and 7 runs and all pass: the child environment has `OPENCODE_CONFIG_CONTENT` and no `OPENCODE_CONFIG_DIR` from zygo, a user's own `OPENCODE_CONFIG_DIR` reaches the child without change, `plugins/zygo/index.js` exists, no `plugins/zygo.js` exists, and the inline lists hold the absolute paths
**Premises:** the `PV1` entry of `result.json` (OC-1): `branch` `holds` → V§6.1.4 as written, and the tests of items 6 and 7 are the first form of each item; `branch` `fails` → zygo sets `OPENCODE_CONFIG_DIR` to the session folder and delivers skills in its `skills/` folder, the inline `skills` list is absent, plugins stay in the `plugins` list, `env_set` holds the two names, §8.7 states the limit, V-G4 is recorded as not met in §8.7, and the tests are the "When PV1 failed" form of items 6 and 7

## Plan

Parent: f3edec444eeffcfce3cd791b811e63416f10ff83
Checkout: `.worktrees/phase5/OC-4`, branch `phase-5--OC-4`. PV1 `branch` is `holds` (`fixtures/opencode-v2/result.json`;
`v-premises/pv1-skill.json`: the inline skill is named in the main request), so the first form of V§6.1.4 and of items 6
and 7. Steps: (1) red tests `oc2_folder_*` in `zygo-launch/tests/opencode.rs` and `zygo-core/tests/client.rs`;
(2) `build` writes `plugins/zygo/index.js` (`PLUGIN_FILE`), a §15 plugin file to `plugins/plugin-<plugin>/index.js`,
collects the absolute folder paths into the inline `plugins` (zygo first) and `skills` lists, and sets
`OPENCODE_CONFIG_CONTENT` only; `env_set` = `["OPENCODE_CONFIG_CONTENT"]`; (3) the tests and the stub that read the
session folder through `OPENCODE_CONFIG_DIR` read `<ZYGO_SESSION_DIR>/opencode`; (4) base spec §8.7 bullets 1, 2, 5,
§15.3, §20 item 40 and K§6.1.2 row 11.

## Revert proofs

- `oc2_folder_env_set_is_the_inline_config_only`: `env_set` with `OPENCODE_CONFIG_DIR` again (the parent's descriptor)
  → fails, left `["OPENCODE_CONFIG_CONTENT", "OPENCODE_CONFIG_DIR"]`.
- `oc2_folder_build_sets_the_inline_config_only`: the `OPENCODE_CONFIG_DIR` row back in `build` → fails, the same left.
- `oc2_folder_the_user_config_dir_reaches_the_child_unchanged`: (a) the `OPENCODE_CONFIG_DIR` row back in `build` →
  fails, the child has zygo's value; (b) a write of `opencode.json` into the folder of the launch environment's
  `OPENCODE_CONFIG_DIR` in the launcher, before the child starts → fails, "V-C2: zygo wrote into the user's folder".
- `oc2_folder_plugins_and_skills_are_named_by_absolute_path`: (a) `PLUGIN_FILE` = `plugins/zygo.js` → fails,
  `plugins/zygo/index.js` is missing; (b) no `d.skills.push` in `install_skills` → fails, left `{}` against the two
  skill folders.

## Test logic edits

- literals crates/zygo-core/tests/client.rs: +"OPENCODE_CONFIG_CONTENT" x1, +"opencode" x1 — new test oc2_folder_env_set_is_the_inline_config_only (V§6.1.4, K§6.1.2)
- literals crates/zygo-launch/tests/client_env.rs: -"OPENCODE_CONFIG_DIR" x1 — OpenCode env_set loses OPENCODE_CONFIG_DIR (V§6.1.4, PV1 holds)
- literals crates/zygo-launch/tests/opencode.rs: +"" x1, +"OPENCODE_CONFIG_CONTENT" x2, +"OPENCODE_CONFIG_DIR" x3, +"PV1 branch: the OC-4 tests need the first form" x1, +"PV1" x1, +"V-C2: zygo wrote into the user's folder ({after}): {left:?}" x1, +"ZYGO_SESSION_DIR" x1, +"__ZYGO_PATH__" x1, +"a skills list" x1, +"branch" x1, +"env.json" x2, +"export default {}\n" x1, +"holds" x1, +"no variable" x1, +"opencode" x2, +"opencode/plugins/zygo/index.js" x2, +"plugins" x3, +"plugins/plugin-acme" x1, +"plugins/plugin-acme/index.js" x2, +"plugins/zygo" x2, +"plugins/zygo/index.js" x2, +"rel/oc" x1, +"result.json" x1, +"skills" x4, +"skills/acme-review" x1, +"skills/zygo-zygo-cli" x2, +"skills/{}" x1, +"the child ran" x1, +"user-opencode" x1, +"v_premises" x1, +"{:?}" x1, +"{err}" x2, +"{skills:?}" x2, +"{v:?}" x1, +"{}" x1, +'/' x1, +0 x2, +r#""/opt/zy go/zygo""# x1, -"opencode/plugins/zygo.js" x2 — new oc2_folder tests (V§13 items 1, 6, 7); env_rows_and_args asserts no OPENCODE_CONFIG_DIR; stub_child walks <ZYGO_SESSION_DIR>/opencode; the plugin paths move to plugins/zygo/index.js and plugins/plugin-<plugin>/index.js (V§6.4.1, V§6.4.9); the user-config-dir test asserts the user folder stays empty (V-C2, review round 1 L1)
- literals crates/zygo-launch/tests/premise.rs: +"OPENCODE_CONFIG_CONTENT" x1, +"OPENCODE_CONFIG_DIR" x1, -"{n}" x1 — the child env has OPENCODE_CONFIG_CONTENT and no OPENCODE_CONFIG_DIR of zygo; both names stay in the binary (V§6.1.4)
- literals crates/zygo-launch/tests/stub_agent/stub.rs: +"OPENCODE_CONFIG_CONTENT" x1, +"ZYGO_SESSION_DIR" x1, +"opencode" x1, -"OPENCODE_CONFIG_DIR" x1 — the stub captures the session folder <ZYGO_SESSION_DIR>/opencode, as zygo no longer names it in OPENCODE_CONFIG_DIR (V§6.1.4)
- literals crates/zygo-launch/tests/stub_launch.rs: +"OC-4, V§6.1.4: zygo sets no OPENCODE_CONFIG_DIR" x1, +"plugins" x2, +"plugins/zygo/index.js" x1, +"zygo" x1, +0 x1, -"plugins/zygo.js" x1 — no OPENCODE_CONFIG_DIR from zygo; the zygo plugin folder is the first plugins entry; the plugin path is plugins/zygo/index.js (V§6.1.4, V§6.4.1)
- literals crates/zygo-workspace/tests/env.rs: -"OPENCODE_CONFIG_DIR" x1 — REMOVE_INSIDE_AGENT follows the OpenCode env_set, which loses OPENCODE_CONFIG_DIR (V§6.1.4, AU64)
- literals crates/zygo/tests/common/e2e.rs: +"ZYGO_SESSION_DIR" x1, +"no ZYGO_SESSION_DIR in {env}" x1, +"opencode/plugins/zygo/index.js" x1, -"OPENCODE_CONFIG_DIR" x1, -"no OPENCODE_CONFIG_DIR in {env}" x1, -"plugins/zygo.js" x1 — node_plugin finds the plugin at <ZYGO_SESSION_DIR>/opencode/plugins/zygo/index.js (V§6.1.4, V§6.4.1)
- literals crates/zygo/tests/workspace_member.rs: +"plugins/zygo/index.js" x1, -"plugins/zygo.js" x1 — the member plugin path is plugins/zygo/index.js (V§6.4.1)
