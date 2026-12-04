# Plugin Host Work Graph — Backlog

Open nodes waiting for a slot in graph.md. Never resume from this file.

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| PH-27 | Documents: the base-spec changes of PH§12, `CLAUDE.md` crate list, `docs/conformance.md` (5 🥟) | PH-26 | TODO | implementation | — |

## Found

- PH-6 (low): `crates/zygo-config/src/layers.rs:566` repository-file warning lists `[guards], [navigation], [limits], [work]` without `[plugin]`; four tests pin the text (`crates/zygo/tests/guard_hook.rs`, `crates/zygo/tests/mail_sync_no_content.rs`).
