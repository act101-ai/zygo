# ML-5 — The OpenCode member test runs the plugin workspace hook, and the dead core hook is gone

**Spec:** design.md §3.9; plugin host design PH§6.3 row "Hook", PH-23 (`docs/specs/2026-12-03-plugin-host-design.md`); workspaces design W§9.1
**Files:** `crates/zygo-launch/tests/stub_hook/stub.rs`, `crates/zygo-launch/tests/opencode.rs`, `crates/zygo-hooks/src/workspace.rs`, `crates/zygo-hooks/tests/workspace.rs`, `crates/zygo-hooks/tests/turn_end.rs`, `crates/zygo-hooks/tests/mail_sync_trigger.rs`, `crates/zygo-hooks/tests/hook_render_sites.rs`, `plugins/zygo-workspace/tests/hook.rs`
**Consumes:** —
**Produces:** —
**Seams:** the `stub-hook` binary of `zygo-launch` (`crates/zygo-launch/Cargo.toml:50-54`) as the OpenCode tests call it (`crates/zygo-launch/tests/opencode.rs:2409`)
**Acceptance:** `cargo test -p zygo-launch --test opencode oc2_member` → all tests pass

`[plugin-host:101]`. The `message` event of `stub-hook` runs the core library `zygo_hooks::workspace::run` (`crates/zygo-launch/tests/stub_hook/stub.rs:111-121`). Production runs the plugin hook `workspace` of `zygo-workspace` (`crates/zygo/src/cmd/hook.rs:128-144`). So the OpenCode member tests (`opencode.rs:2873`, `:2989`, `:3027`) test code that no session runs. The core `run`, `run_with`, `run_with_sync`, `run_with_wake`, `TurnWake`, `TmuxTurnWake` and `turn_wake_with` (`crates/zygo-hooks/src/workspace.rs:429-560`) have no caller outside tests. The callers are `crates/zygo-hooks/tests/workspace.rs`, `turn_end.rs:99`, `mail_sync_trigger.rs:148`, `hook_render_sites.rs:310` and `stub.rs`. The header doc (`workspace.rs:1-12`) still names this file as the `zygo hook workspace` code.

Required: the `message` reply of `stub-hook` comes from the plugin hook `workspace` of the built `zygo-workspace`, called as `zygo hook workspace` calls it (the session's `plugins.json`, the plugin host). The core functions with no production caller are removed. Each behaviour that only a removed core test covered gets a test of the plugin hook, or the report names the plugin test that already covers it. The parts of `crates/zygo-hooks/src/workspace.rs` that production still calls (for example `check_folder` from `session_start.rs`, `mark_busy` from `prompt.rs`, `session_start`) stay, and the header doc describes what the file now holds.
