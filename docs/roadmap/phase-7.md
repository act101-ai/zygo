# zygo phase 7 roadmap

**Status:** started 2026-12-03. Items only; no spec of its own yet. Each item came out of the Phase 6 scope on 2026-12-03.
**Base specs:** `docs/specs/2026-12-03-phase-6-design.md` (`P6§n`), `docs/specs/2026-12-03-auth-providers-design.md` (`A§n`).

## Intent

The operator's decision (2026-12-03) **(operator)**: "let's put swarm on phase-7-roadmap"; the `grok` kind: "phase-7-roadmap"; dependency docs: "phase-7-roadmap".

Sizes are relative, in 🥟 (1 🥟 = the status line change of 2026-12-03: profile before model, member name only with workspace peers). They are rough and come from the spec text.

## Items

| ID | Item | Source | 🥟 | Depends on |
|---|---|---|---|---|
| P7-1 | Swarm: `zygo swarm <program>`, one Claude Code pane per scheduled node, one graph writer, handback, drain and restore, shared prompt prefix. Its panes launch on the provider model of the auth design (A§5.4), not on `--passthrough`. | P6§6, P6-D5, P6-D6 | 20 | P6-3, P6-4, the auth core (Phase 6) |
| P7-2 | The `grok` provider kind and the built-in `xai` provider; premise PA6 first; PA6 can drop the kind. | A§5.6a, D32, D33 | 3 | the auth core (Phase 6) |
| P7-3 | Dependency docs: offline, caller-aware Rust dependency lookup; Node and Python later. | P6§3, P6-D2 | 6 | — |

Total: 29 🥟.
