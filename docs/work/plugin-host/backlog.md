# Plugin Host Work Graph — Backlog

Open nodes waiting for a slot in graph.md. Never resume from this file.

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|

## Found

- PH-6 (low): `crates/zygo-config/src/layers.rs:566` repository-file warning lists `[guards], [navigation], [limits], [work]` without `[plugin]`; four tests pin the text (`crates/zygo/tests/guard_hook.rs`, `crates/zygo/tests/mail_sync_no_content.rs`).
