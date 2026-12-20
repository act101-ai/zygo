# notional-cost Work Graph

<!-- work-graph -->

**Goal:** Compute and display unified notional and billed cost with HUD-consistent unpriced indicators (`≈`, `$?`, `$X+`) across the session exit summary and `zygo usage`.
**Authority:** design.md
**Run:** parallel=3 · worktrees=.worktrees/notional-cost/ · disk-per-node=—

## Global constraints

- Keep `requests.estimated_usd = 0.0` in SQLite for subscription/passthrough and team rows, and do not add SQLite columns or bump `SCHEMA_VERSION` — design.md §3, D3.
- Report one unified cost figure everywhere (`≈` prefixed in text whenever any subscription/passthrough or team request is included; `$?` / `$X+` when token-bearing requests are unpriced; `$0.0000` for zero token-bearing requests) — design.md §4.2, D2, D4.
- Keep `zygo-usage` free of any dependency on `zygo-config` — design.md §4.4.
- Format all Rust code with `cargo fmt --all --check` — CLAUDE.md.

## Verification floor

- formatting: `cargo fmt --all --check`
- workspace tests: `cargo test --workspace --locked --no-fail-fast`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| N1 | Shared catalog price lookup with built-in fallback and `Prices::row_cost` in `zygo-config` | — | DONE | implementation | 8921d0fa; acceptance pass |
| N2 | `ProxyHandle::shutdown_and_status` final spend handoff in `zygo-proxy` | — | DONE | implementation | 408a1faa; acceptance pass |
| N3 | Unified notional/billed cost rollup and `format_cost` in `zygo-usage` | — | DONE | judgment | 1e4c1c8d; acceptance pass |
| N4 | Live proxy handoff and unified cost rendering in `zygo-launch` exit summary | N1, N2, N3 | DONE | judgment | a8d5e934; acceptance pass |
| N5 | Unified notional cost and JSON fields across `zygo usage` surfaces | N1, N3 | DONE | implementation | 39f56176; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-19 | Graph created from design.md. |
| 2026-12-19 | completion review: b1d420bb |
| 2026-12-19 | medium fixes verified: 229b92c4 |
