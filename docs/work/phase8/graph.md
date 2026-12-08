# Phase 8 Work Graph

<!-- work-graph -->

**Goal:** Harden zygo against nine open phase-7 backlog defects, cut the CI `test` job time, and clean the phase-7 backlog.
**Authority:** the operator's approval of the phase-8 scope ("yes", 2026-12-08, hardening iteration of about 20 🥟); `docs/work/phase7/backlog.md`; `docs/specs/2026-11-29-ci-result-cascade-design.md`; `docs/specs/2026-12-01-workspace-slice-design.md`; `docs/specs/2026-11-20-workspaces-design.md`; `docs/specs/2026-12-03-plugin-host-design.md`
**Run:** parallel=3 · worktrees=.worktrees/phase8/ · disk-per-node=—

## Global constraints

- Each Acceptance command runs one crate and one test target, or one script test file; no full-suite or package-wide run — "each Acceptance command scoped to one crate and one test target, ≤10 s per test" (2026-12-08)
- Each test finishes in 10 s or less — "≤10 s per test" (2026-12-08)
- In CI, no test runs twice — `docs/specs/2026-11-29-ci-result-cascade-design.md`
- Format: `cargo fmt --all --check` passes — `CLAUDE.md`
- Node H1 runs first; the other nodes are independent unless their Files overlap — "node 10 first; others independent unless files overlap" (2026-12-08)
- PH-3 is out of scope — "Out of scope: PH-3 (needs a live premise first)" (2026-12-08)

## Verification floor

- Rust: `cargo fmt --all --check`, then the Acceptance command of each node, one crate and one target each
- Docs: `sh scripts/check-premises.sh`
- CI scripts: `python3 -m unittest discover -s scripts/ci -p 'scope_test.py' -k shard`
- Premise scripts: `sh scripts/premises/ver_test.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| H1 | Phase-7 backlog cleanup and docs sweep: fixed, obsolete and duplicate lines gone; CLAUDE.md names the plugin proxy stage; workspace.rs comments name the V2 `message` hook · 1 🥟 | — | DONE | mechanical | ae3f4090; acceptance pass |
| H2 | `SessionView::load` refuses a linked or oversized `view.json` (SL-8 L4) · 2 🥟 | H1 | DONE | implementation | c6cb7f8d; acceptance pass |
| H3 | `zygo marketplace add --ref` refuses a ref below the built-in pin (fix3) · 2 🥟 | H1 | DONE | implementation | c7882afc; acceptance pass |
| H4 | Plugin verb stdout and stderr reach the terminal with control sequences escaped (PH-10) · 2 🥟 | H1 | DONE | implementation | 37fc961e; acceptance pass |
| H5 | Plugin hook replies of the `work` and `role-guard` seams keep only contract keys and pass the module-text scrub (PH-24) · 3 🥟 | H1 | DONE | judgment | 7de5b325; acceptance pass |
| H6 | `CREDENTIAL_SECTIONS` names the real credential sections; `server.token` never reaches a plugin (review R11) · 2 🥟 | H1 | DONE | judgment | 2beca1ad; acceptance pass |
| H7 | Premise version parse reads `opencode v2.4.3` as `2.4.3` (OC-11, MK-4) · 1 🥟 | H1 | DONE | mechanical | f0e5b06d; acceptance pass |
| H8 | The cgroup check accepts the slice only below the user manager (WS-6 L6) · 2 🥟 | H1 | DONE | implementation | 46ea1989; acceptance pass |
| H9 | A render panic in the doctor preview gives one fail line; the rest of `zygo doctor` runs (SL-8 L1) · 2 🥟 | H1 | DONE | implementation | 2594af4f; acceptance pass |
| H10 | The CI `test` job spreads the planned crates over parallel jobs; each crate runs once · 3 🥟 | H1 | DONE | judgment | 8a4624e1; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-07 | Graph created from the operator's phase-8 scope approval and docs/work/phase7/backlog.md. |
| 2026-12-07 | completion review: 7b1c5a3a |
