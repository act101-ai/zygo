# Quota HUD Work Graph

<!-- work-graph -->

**Goal:** Build the seven-day quota HUD (P6-6) of the quota HUD design: for a main role of kind `claude` or `codex`, line 1 shows the gauge `7d <bar> <L>% left · resets in <time>` in place of the spend; kind `api-key`, an unknown kind or no valid quota data shows the spend, as before.
**Authority:** the quota HUD design `docs/specs/2026-12-03-quota-hud-design.md` (Q§n, premises PQn), approved 2026-12-06, with its ledger `docs/work/quota-hud/decisions.md` (rows Dn; D13 to D19 are the amendment of 2026-12-06); base `docs/specs/2026-11-18-zygo-design.md` (§n); HUD `docs/specs/2026-11-21-statusline-hud-design.md` (H§n); status line `docs/specs/2026-11-30-status-line-design.md` (SL§n); auth providers `docs/specs/2026-12-03-auth-providers-design.md` (A§n); plugin host `docs/specs/2026-12-03-plugin-host-design.md` (PH§n); client model `docs/specs/2026-11-25-client-model-design.md` (K§n); Phase 6 frame `docs/specs/2026-12-03-phase-6-design.md` (P6§7); sizing `docs/sizing.md`.
**Run:** parallel=3 · worktrees=.worktrees/quota-hud/ · disk-per-node=—

To continue in any session: "resume the work in `docs/work/quota-hud/graph.md`".

The 🥟 size of each node is at the end of its Node cell and on the `**Size:**` line of its contract (`docs/sizing.md`). The program is 9 nodes and 30 🥟.

## Global constraints

Project rules:

- Size each work item in 🥟 — `CLAUDE.md` "Work graphs"; `docs/sizing.md`.
- When the graph is complete, the delivery pull request deletes `graph.md`, `history.md` and `nodes/`; `decisions.md` stays; `backlog.md` stays only with open lines — `CLAUDE.md` "Work graphs".
- Each Acceptance command is scoped to one crate and one test target or name filter, or is one script of `scripts/accept/`; no workspace-wide run in a node; each test takes at most 10 seconds — operator's standing instructions, "Scope tests and CI to blast radius" and "Maximum 10 seconds per test" (2026-12-06); `scripts/accept/FM-32.sh` is the precedent of an acceptance script.
- No CI test runs a real `claude` or `codex` program, and no CI test reads a real login — `docs/specs/2026-11-25-client-model-design.md` K§4 K-C5.
- No CI test measures wall-clock time; the clock of a test is injected (`HudData.now`, the `now` of `collect`) — `docs/specs/2026-11-25-client-model-design.md` K§4 K-C6.

Quota HUD (prefix QH); spec: `docs/specs/2026-12-03-quota-hud-design.md` (Q§n):

- The line 1 segment text comes from the plugin `zygo-hud` (`plugins/zygo-hud/src/lib.rs`); the frame keeps the declarations (`HUD_SEGMENTS`, `crates/zygo-core/src/module/statusline.rs`), the layout, the drop rule and the coupled rules (`SEGMENTS`, `crates/zygo-hooks/src/statusline/render.rs`). The declaration table and `plugins/zygo-hud/zygo/plugin.toml` stay equal — plugin host design `docs/specs/2026-12-03-plugin-host-design.md` PH§6.13 (PH D31); `crates/zygo-core/tests/moved_modules.rs`.
- A test that renders line 1 needs the built plugin: `sh scripts/build-plugins.sh zygo-hud` first (`statusline::plugins::test_default_set`); an acceptance script of this graph builds it — `CLAUDE.md` "Architecture" (`plugins/`: no `.wasm` file is committed); `.github/workflows/ci.yml` (plugin build before its tests).
- No polling, no local estimate, no added request and no added file; the proxy reads the Codex headers only on responses that it serves, and never stops or slows a request because of the quota — Q§3, Q-G6 (D16).
- The seven-day window only: no five-hour bar, no Codex window of another length than 10080 minutes — Q§3 (D14).
- `spend` keeps its text, its place in the default layout and its drop rank; `spend` and `quota` never show together; `compose` sets the exclusion, not the drop rule of `fit` — Q§3, Q§5.1 (D13, D17).
- Only the main role's kind and quota count; the kind is `main_provider_kind` of the status reply — Q§5.3 (D15, D18).
- The payload of `zygo hook statusline` never reaches `statusline.json` — `docs/specs/2026-11-21-statusline-hud-design.md` H AU4; `docs/specs/2026-12-03-quota-hud-design.md` Q§5.3.
- No change to the context bar, its colors or its slots; no status surface for OpenCode; no quota in `zygo status` — `docs/specs/2026-12-03-quota-hud-design.md` Q§3.
- A segment call of a plugin has 50 ms — `docs/specs/2026-12-03-plugin-host-design.md` PH§6.2 (PH D13).
- Only QH-1, QH-2 and QH-9 use the operator's Claude and Codex logins; no node runs `claude login` or `codex login` — `docs/specs/2026-12-03-quota-hud-design.md` Q§7; `docs/specs/2026-12-03-auth-providers-design.md` A§7 (A D4).
- Each premise run has its record in `fixtures/` and a row in `docs/premises.md`; an outcome that changes the design is a new ledger row before the node that depends on it starts — `docs/specs/2026-12-03-quota-hud-design.md` Q§7.
- A `file:line` of Q§6 that the tree no longer holds is corrected in the node contract (line "Corrections to Q§6"), not in the spec — planning brief of 2026-12-06.

## Verification floor

- Rust tests, each crate that a node changes: `cargo test --locked --no-fail-fast -p <crate>` (CI, one call for each planned crate) — `CLAUDE.md` "Commands"
- Plugin `zygo-hud`: `sh scripts/build-plugins.sh zygo-hud && cargo test --manifest-path plugins/Cargo.toml --locked --no-fail-fast -p zygo-hud` (CI unit `plugin-zygo-hud`) — `.github/workflows/ci.yml`
- Format: `cargo fmt --all --check` — `CLAUDE.md` "Commands"
- Scan of every file: `cargo test -p zygo-scan --test forbidden_content` — `CLAUDE.md` "Architecture"
- Premises: `sh scripts/check-premises.sh` → exit 0 — `CLAUDE.md` "Commands"
- Conformance: `cargo test -p zygo-core --test conformance` — `CLAUDE.md` "Commands"
- CI scripts: `python3 -m unittest discover -s scripts/ci -p '*_test.py'` — `CLAUDE.md` "Commands"

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| QH-1 | Premise PQ1: the Claude Code payload holds `rate_limits.seven_day` through the zygo proxy; the HUD dump records `rate_limits` (3 🥟; a fail reshapes QH-5, or adds a proxy fix node) | — | DONE | judgment | 9f3f8792; acceptance pass |
| QH-2 | Premise PQ2: the facts of the Codex `x-codex-primary-*` and `x-codex-secondary-*` headers: types, ranges, window minutes (3 🥟; a fail reshapes QH-4, or cancels the `codex` source of QH-4, QH-5, QH-6) | QH-1 | DONE | judgment | 77a351a0; acceptance pass |
| QH-3 | Declarations and order: segments `quota` and `quota.reset` with their slots in `HUD_SEGMENTS` and the `zygo-hud` manifest, the `spend` group of `LINE_1`, the two drop ranks, two `SEGMENTS` rows (2 🥟) | — | DONE | implementation | 3cc8f3da; acceptance pass |
| QH-4 | Proxy, `codex` kind: read the rate-limit headers of each served Codex response, keep the 10080-minute window in the session, `SessionStatus.quota_used_percent` and `quota_resets_at` (5 🥟; PQ2 can reshape) | — | DONE | judgment | e5a60cb8; acceptance pass |
| QH-5 | HUD data: `HudData.quota` from the payload (main kind `claude`) or the status fields (main kind `codex`), the validity rules, the spend cleared when the quota is set, the quota in the plugin payload (5 🥟; PQ1, PQ2 can reshape) | QH-1, QH-3, QH-4 | DONE | judgment | 67e89802; acceptance pass |
| QH-6 | HUD render: the plugin `zygo-hud` draws `quota` (draining 5-cell bar, three levels, `<L>% left`) and `quota.reset` (`· resets in <time>`); the frame couples `quota.reset` to `quota`; stale dims the `codex` gauge only (5 🥟) | QH-3, QH-5 | DONE | implementation | 68d2ccdd; acceptance pass |
| QH-7 | Preview: the `zygo doctor` sample shows the quota block with main kind `claude`; `spend` is listed as not shown (2 🥟) | QH-6 | DONE | implementation | ccbc8d49; acceptance pass |
| QH-8 | Conformance A-9.12 (D19 text, grades, evidence), `docs/conformance.md` and `.json` written again; dated notes in SL§6.1, SL§6.3, SL§6.4, H§6.2 and P6§7 (2 🥟) | QH-7 | DONE | implementation | 8201ab29; acceptance pass |
| QH-9 | Live acceptance: the gauge in one session with main kind `claude` and one with main kind `codex`; the `codex` quota through the proxy completes PQ2 (3 🥟; a fail adds a fix node) | QH-2, QH-7 | DONE | judgment | 8302c439; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-06 | Graph created from the approved quota HUD design (Q§1 to Q§9, D1 to D19); 9 nodes, 30 🥟. The Q§ header names `docs/work/phase6/graph.md`; that graph is complete and deleted (62daef0e), so the program has its own graph here. |
| 2026-12-06 | Q§6 references checked against `phase-7` at 64864d67; each stale one is corrected in its node contract. |
| 2026-12-06 | Format corrected for `check`: Consumes hold node items only (existing code moved to Seams); QH-5 depends on QH-1 and QH-3 (shared `data.rs`, `render.rs`); ledger States in the tool's form; constraint citations name the spec files. |
| 2026-12-06 | QH-3 attempt 1: keep with the shared CARGO_TARGET_DIR; the test read target/plugins of the main checkout (CARGO_MANIFEST_DIR of a reused build), not the node's; retry with ZYGO_PLUGINS_DIR set to the node checkout |
| 2026-12-06 | QH-3 attempt 2: ZYGO_PLUGINS_DIR did not help; zygo-core segments() came from the shared target's reused build. Acceptance passes with the node's own target dir; keep without CARGO_TARGET_DIR |
| 2026-12-06 | completion review: 70d65f5f |
| 2026-12-06 | Gate 2 approved 2026-12-06 "yes"; the 7 low backlog lines stay open; delivery waits for the phase-7 PR |
