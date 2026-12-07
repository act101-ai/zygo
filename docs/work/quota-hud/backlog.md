# Backlog

- low: `Hud::fit` in `crates/zygo-hooks/src/statusline/render.rs` is dead code since the line 2 alignment (`fit_runs`); the build warns.
- low: `plugins/target/` is not in `.gitignore`; `cargo test --manifest-path plugins/Cargo.toml` (QH-6 script) creates it.
- low: the PQ2 date in `fixtures/codex-login/pq2-rate-limits.json` and its `docs/premises.md` row reads 2026-12-07; check it against the run time.
- low: the `QIDS` comment in `scripts/check-premises.sh` still names the PQ2 result `facts recorded`; the record is now `pass`, and the PQ2 `facts recorded` allowance is unused.
- low: in `CLAUDE.md`, the configuration scope rule sits between "Configuration layers" and the `fixtures/` and `tests/` bullets, which then read as part of the rule.
- low: SessionStart can wait up to about 6 s on git: `with_live_work_item` and `resolve_unit` each resolve the checkout under their own 2 s bound, besides `lead_edit_at_start`.
- low: after the Codex `resets_at` passes, the gauge keeps the old used percent until the next Codex response (Q§5.3 as written).
