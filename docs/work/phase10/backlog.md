# Phase 10 backlog

Lines found during the phase-10 run (2026-12-08). Each names its evidence.

## Low

- Hook panic payload (K5 report): `guarded` passes the panic payload to `error_line`, which prints `zygo hook: <payload>` (`crates/zygo-core/src/hook.rs`), against C3 ("a location, never the payload").
- Link-count window (phase-10 review L4, known limit): `sole_link` reads the link count before the client writes, so a hard link made between the check and the write is not seen (`crates/zygo-work/src/lead_edit.rs:401-411`, `plugins/zygo-work/src/lead.rs:431-433`); on systems that are not unix the path alone decides, as the spec says.
