# Phase 10 backlog

Lines found during the phase-10 run (2026-12-08). Each names its evidence.

## Low

- Hook panic payload (K5 report): `guarded` passes the panic payload to `error_line`, which prints `zygo hook: <payload>` (`crates/zygo-core/src/hook.rs`), against C3 ("a location, never the payload").
