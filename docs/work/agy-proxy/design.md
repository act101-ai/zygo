# Proxy mode of `zygo agy`

The design is `docs/specs/2026-12-22-agy-proxy-design.md` (`AP§n`), approved by the operator on 2026-12-22. This file holds only later changes.

## Changes

- **D9 (2026-12-22, operator):** When `thinkingBudget` is absent and `thinkingLevel` is `LOW` / `MEDIUM` / `HIGH` (`AP-P5`), map to `thinking.budget_tokens` `2048` / `8192` / `16384` (clamped to model facts) and `output_config.effort` when `facts.effort_levels` is non-empty (`NONE` turns thinking off). Drop `temperature` and `top_p` whenever thinking is enabled.
