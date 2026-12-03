## Codex passthrough assessment

On 2026-12-03 the operator declined the Codex adapter for Phase 6. The assessment covered direct ChatGPT subscription passthrough, the only Codex mode under consideration. It used the 27 capabilities in the rubric at commit `c442e7cf`.

| Projected scenario | Total | Core | Standard | Extra | Release bar |
|---|---:|---:|---:|---:|---|
| Direct subscription under the existing rubric | **65%** | 75% | 48% | 71% | Below bar |
| With the two Claude passthrough authentication carve-outs extended to Codex | **68%** | 81% | 48% | 71% | Below bar |
| With shell result replacement under the existing rubric | **66%** | 75% | 52% | 71% | Below bar |

The baseline credits 48 of 82 applicable criteria. Tier scores average the fractions for their capabilities. The overall score weights core, standard and extra 3:2:1 and rounds down at the end. These are projections for an adapter that delivers the listed capabilities.

- **Core, 12/20.** Credits isolated session config, local MCP, session context, environment hygiene, version reporting and adapter tests. Direct traffic misses all four transport and four request-attribution criteria. The authentication scenario credits A-1.2 and A-1.3. A-1.1, A-1.4 and all of A-2 still miss the bar.
- **Standard, 22/43.** Credits local mapping of built-in subagents, result lookup tools, skill delivery, role prompts, worker editing, a launch-time soft compaction window, tool logging and denial, work tools, resume, turn signals and workspace mail. The main gaps are role-based model selection and profiles, automatic result replacement, lead edit limits, per-worker attribution and claim checks, and role tool restrictions. The shell replacement scenario adds A-7.1, A-7.5, A-7.6 and A-7.7. Web-fetch shaping is treated as inapplicable (A-7.4).
- **Extra, 14/19.** Credits eight status criteria via the CLI fallback and tooling, static compaction instructions, update notices, slash verbs and the workspace stop tool. Misses session savings, custom HUD layout, model-triggered compaction and live open-unit text at compaction. A-9.6 is inapplicable because the projection uses the CLI fallback. The rubric has no rows for the proposed seven-day quota bar or execute-phase continuation judge.

The Linux probe on Codex CLI 0.173.0 used the operator's existing ChatGPT sign-in, an isolated configuration, and a synthetic stdio MCP tool. A Stop hook continued the same thread with the tool result still in context. A second CLI process resumed by thread ID and recovered the continuation reply. The session recorded a 10,080-minute rate-limit window with percentage used and reset time. The probe used hook-trust bypass for its own isolated hook. Repository hook coexistence, quota rendering, result replacement and adapter integration remained unverified.
