# Phase 9 Work Graph

<!-- work-graph -->

**Goal:** Remediate the ten lines of the phase-8 backlog for release v0.8.3.
**Authority:** the operator's approval "approve" (2026-12-08) of the 10-item list and the three author's calls, and "you have the con. execute the new batch" (2026-12-08); `docs/work/phase8/backlog.md`; `docs/specs/2026-12-03-plugin-host-design.md`; `docs/specs/2026-11-20-workspaces-design.md`; `docs/specs/2026-11-29-ci-result-cascade-design.md`
**Run:** parallel=3 · worktrees=.worktrees/phase9/ · disk-per-node=—

## Global constraints

- Each Acceptance command runs one crate and one test target; no full-suite or package-wide run — "each Acceptance command scoped to one crate and one test target, ≤10 s per test" (2026-12-08)
- Tests and CI cover only the blast radius of the change — "Scope tests and CI to the blast radius of the change." (2026-12-08)
- At most 5 minutes of testing per node, and each test finishes in 10 s or less — "At most 5 minutes of testing per work item, 10 seconds per test, and 25 minutes per PR CI run." (2026-12-08)
- In CI, no test runs twice — `docs/specs/2026-11-29-ci-result-cascade-design.md`
- Format: `cargo fmt --all --check` passes — `CLAUDE.md`
- Each plugin text that reaches a terminal passes the scrub of module text — `docs/specs/2026-12-03-plugin-host-design.md`
- The three author's calls are approved: a non-first-party `role-guard` or `work` hook is dropped with one warning line; on non-unix `SessionView::load` refuses a link; `user_sets` answers "not set" for a credential key and `server.token` — "approve" (2026-12-08)
- The release is v0.8.3: an odd patch number for the project's own changes — `CLAUDE.md`

## Verification floor

- Rust: `cargo fmt --all --check`, then the Acceptance command of each node, one crate and one target each
- Docs: `sh scripts/check-premises.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| J1 | Only the first-party `zygo-work` supplies the `role-guard` and `work` hooks; another plugin's hook of that name is dropped with one warning line (review M2) · 5 🥟 | — | DONE | judgment | f8332cb9; acceptance pass |
| J2 | The `warn` lines of the `work` hook pass the scrub of module text before stderr (review M3) · 2 🥟 | J1 | DONE | implementation | 635749cb; acceptance pass |
| J3 | `drain::hooks_off` stops its `settings.json` read at a size cap (H2 report) · 1 🥟 | — | DONE | implementation | f24918f3; acceptance pass |
| J4 | The test `run_until_gives_the_output_read_so_far_when_a_child_holds_the_pipe` cannot fail with ETXTBSY (PR #409 CI) · 2 🥟 | — | DONE | implementation | e22c2c38; acceptance pass |
| J5 | On non-unix, `SessionView::load` refuses a linked `view.json`; the 1 MiB cap stays (review L3) · 2 🥟 | — | DONE | implementation | db70f92f; acceptance pass |
| J6 | The doctor preview fail line holds no panic payload, the panic guard swaps no process-wide hook per call, and `plugin_segments` runs under the guard (review L4, H9 report) · 3 🥟 | — | DONE | judgment | 605e8ab8; acceptance pass |
| J7 | A plugin gets no provider `key` ref or `account` through a declared section, and `user_sets` answers "not set" for a credential key and `server.token` (review L5) · 3 🥟 | J4 | DONE | judgment | 460ae08b; acceptance pass |
| J8 | A refused `zygo marketplace add` removes no old cache and no stale probe (H3 report) · 1 🥟 | — | DONE | mechanical | 5d5bf164; acceptance pass |
| J9 | A test shows that `run_code` escapes control sequences in plugin verb stdout and stderr (H4 report) · 1 🥟 | — | DONE | mechanical | 47a166b0; acceptance pass |
| J10 | `loadout show` does not follow a link when it decides whether a content value names a file (H2 report) · 1 🥟 | — | DONE | mechanical | b78995b6; acceptance pass |
| J11 | The threshold segment shows the compaction level with no arrow glyph (operator, 2026-12-08) · 1 🥟 | — | DONE | implementation | 858e838b; acceptance pass |
| J12 | On an aligned line 2, the space before the work-graph glyph moves to after it (operator, 2026-12-08) · 1 🥟 | J11 | DONE | implementation | de0050f2; acceptance pass |
| J13 | A lead edit under `docs/work/` or `docs/specs/` is permitted and not counted during an execute run (operator, 2026-12-08) · 2 🥟 | — | DONE | implementation | 8746d539; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-08 | Graph created from the operator's approval of the 10-item phase-8 backlog list. |
| 2026-12-08 | J1 attempt 1 (e2c75e2d): first_party_hooks drops other plugins' role-guard and work hooks; gap: at load the first plugin to give a hook name keeps it (host.rs:149-152), so an earlier plugin's role-guard refuses zygo-work's hook and no guard runs |
| 2026-12-08 | J2 attempt 1: keep failed: acceptance exit 101 |
| 2026-12-08 | J2 attempt 1: keep failed at guards.rs:120 because the node checkout has no plugin build (target/plugins); not a code defect. Attempt 2: keep with ZYGO_PLUGINS_DIR=<repo>/target/plugins |
| 2026-12-08 | J11 attempt 1 (9ae0b828): glyph removed; tests outside the contract still expect it (statusline_render.rs, golden file, usage_doctor.rs NERD_GLYPHS); contract widened (D11) |
| 2026-12-08 | completion review: 0b651819; 8 findings fixed (groups a, b, c); floor passed |
