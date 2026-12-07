# HB-9 — `zygo usage --modules` counts foreign `tool_calls` rows with NULL or non-text names and never exits 1 on them

**Size:** 1 🥟
**Capability:** implementation
**Spec:** design.md §2 item 8; HC§6.13 (1) (`docs/specs/2026-11-30-host-contract-design.md`)
**Files:** `crates/zygo-usage/src/query.rs`, `crates/zygo-usage/tests/tool_calls.rs`
**Consumes:** —
**Produces:** `TOOL_CALL_STATS_SQL` (`crates/zygo-usage/src/query.rs:221`): the CTE `c` selects `CASE WHEN typeof(module) = 'text' THEN module ELSE '' END` and the same for `tool`; `failed` is `COALESCE(SUM(ok = 0), 0)`; `tool_call_stats_in(tx, f) -> Result<Vec<ToolCallStats>>` keeps its signature, and the empty name reaches the `other` group of the caller.
**Seams:** `tool_call_stats_in` on a store whose `tool_calls` table has a foreign shape (`crates/zygo-usage/tests/tool_calls.rs`).
**Acceptance:** `cargo test --locked -p zygo-usage --test tool_calls` → exit 0; the new tests show that a NULL `module`, a NULL `tool`, an integer `module`, a blob `tool` and a group whose every `ok` is NULL each give a counted value with no error.
**Premises:** —
