# OC-2 — Native inline config: `providers`, `policies`, `agents`, `mcp.servers`, `commands`, and the edit deny rule

**Spec:** docs/specs/2026-11-30-opencode-2-design.md V§6.2.1 (each row but `plugins` and `skills`), V§6.2.2, V-D2, V-D6, V-D8, V§12 (§8.7 bullets 2, 3 and 4, N33, §8.1 note N2), L§6.9 input 1; acceptance items 1 (but the keys `plugins` and `skills`) and 2; roadmap row P5-37
**Files:** `crates/zygo-launch/src/client/opencode/mod.rs`, `crates/zygo-launch/tests/opencode.rs`, `crates/zygo-launch/tests/premise.rs`, `crates/zygo-launch/tests/stub_launch.rs`, `docs/specs/2026-11-18-zygo-design.md`
**Consumes:** —
**Produces:** `zygo_launch::client::opencode::inline_config(ctx: &LaunchCtx, zygo: &str, d: &Delivery, key: &str) -> serde_json::Value` (private; the native shape; the parameter `disabled` is removed, and `user_disabled` and `legacy_toml` with it); `zygo_launch::client::opencode::main_edit_denied(ctx: &LaunchCtx, quick_edit: bool) -> bool` (private; `true` when the built-in agent of `main_role` gets the deny rule); the native key names that later nodes read: `providers.zygo`, `policies`, `agents.<name>.model`, `agents.<name>.permissions`, `agents.title.model`, `mcp.servers.<name>`, `commands.<name>`, `default_agent`, `model`
**Acceptance:** `cargo test --locked -p zygo-launch --test opencode oc2_config` → at least one test for each of the acceptance items 1 and 2 runs and all pass: each key of the V§6.2.1 table has its value (read against `fixtures/opencode-v2/inline-config-native.json`), none of the eight V1 keys is present, and the deny rule follows V§6.2.2 for quick edit on, for the limit 0 and for a role with `writes = false`
**Premises:** —

## Plan
