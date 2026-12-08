# Phase 10 Work Graph

<!-- work-graph -->

**Goal:** Remediate the twelve lines of the phase-9 and phase-7 backlogs for release v0.8.5.
**Authority:** the operator's approval "yes" (2026-12-08) of the 12-item list (D1); `docs/work/phase9/backlog.md`; `docs/work/phase7/backlog.md`; `docs/specs/2026-12-03-plugin-host-design.md`; `docs/specs/2026-11-30-lead-quick-edit-design.md`; `docs/specs/2026-11-29-ci-result-cascade-design.md`
**Run:** parallel=3 · worktrees=.worktrees/phase10/ · disk-per-node=—

## Global constraints

- Each Acceptance command runs one crate and one test target (K7: one script test module); no full-suite or package-wide run — "each Acceptance command scoped to one crate and one test target, ≤10 s per test" (2026-12-08)
- Tests and CI cover only the blast radius of the change — "Scope tests and CI to the blast radius of the change." (2026-12-08)
- At most 5 minutes of testing per node, and each test finishes in 10 s or less — "At most 5 minutes of testing per work item, 10 seconds per test, and 25 minutes per PR CI run." (2026-12-08)
- No test is `#[ignore]`: a node that adds a test adds one that runs in the Acceptance command — "never an `#[ignore]` test" (2026-12-08)
- In CI, no test runs twice — `docs/specs/2026-11-29-ci-result-cascade-design.md`
- Format: `cargo fmt --all --check` passes — `CLAUDE.md`
- Each plugin text that reaches a terminal passes the scrub of module text — `docs/specs/2026-12-03-plugin-host-design.md`
- The list of 12 items is approved (D1) — "yes" (2026-12-08)
- The release is v0.8.5: an odd patch number for the project's own changes — `CLAUDE.md`

## Verification floor

- Rust: `cargo fmt --all --check`, then the Acceptance command of each node, one crate and one target each
- Plugins (after K7): `cargo fmt --manifest-path plugins/Cargo.toml --all --check`
- Nodes K4 and K8 run the built plugin: `sh scripts/build-plugins.sh zygo-work` first (`ZYGO_PLUGINS_DIR=<repo>/target/plugins` in a node checkout)
- Docs: `sh scripts/check-premises.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| K1 | Only the first-party `zygo-workspace` supplies the hook `workspace`; the hook of another plugin is refused at load and gives the core hook no reply (backlog High) · 2 🥟 | — | DONE | judgment | 903a7b3e; acceptance pass |
| K2 | A test pins each name of `CREDENTIAL_SECTIONS` to a real top-level key of the core config; the backlog claim about `marketplace` has no defect on `main` (backlog Medium) · 1 🥟 | — | DONE | implementation | 54718c6b; acceptance pass |
| K3 | The dropped-hook line passes the scrub of module text at its source (backlog Medium) · 1 🥟 | K1 | DONE | mechanical | 288bf34f; acceptance pass |
| K4 | The wasm `zygo-work` guard reads a link count through a new `probe` function, so a planning path hard-linked to a counted file is counted (backlog Medium) · 5 🥟 (risk: the WIT version rule) | K8 | DONE | judgment | 5d2766df; acceptance pass |
| K5 | `zygo_core::hook::guarded` swaps no process-wide panic hook per call (backlog Low) · 2 🥟 | K1 | DONE | judgment | 18020889; acceptance pass |
| K6 | The script helper of `crates/zygo-plugin-host/tests/rights.rs` writes through a child process, as J4 did in `ext.rs` (backlog Low) · 1 🥟 | — | DONE | mechanical | 49492277; acceptance pass |
| K7 | The plugin workspace passes `cargo fmt --check`, and the `fmt` job of CI checks it (backlog Low) · 2 🥟 | K4 | DONE | implementation | 70ce829f; acceptance pass |
| K8 | A `NotebookEdit` of a planning path is permitted before the refusal "this tool has no measure" (backlog Low) · 2 🥟 | — | DONE | implementation | 576dd8c0; acceptance pass |
| K9 | A test that is not ignored shows that a refused `marketplace add` of a changed built-in source keeps the old cache (backlog Low) · 1 🥟 | — | DONE | mechanical | 57505ba5; acceptance pass |
| K10 | The "outside a repository" tests name a stray `.git` entry above the temp folder as their cause (backlog Low) · 1 🥟 | K4 | DONE | implementation | aaf48544; acceptance pass |
| K11 | A read of `update.json` or `update-clients.json` does not block on a FIFO (phase-7 backlog, UP-3 and UP-4) · 2 🥟 | — | DONE | implementation | 2f973c30; acceptance pass |
| K12 | `files_with` in `serve_client.rs` skips `fx.bin` by path (phase-7 backlog, OC-7) · 1 🥟 | — | DONE | mechanical | 12da44af; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-08 | Graph created from the operator's approval of the 12-item list. |
| 2026-12-08 | completion review: b30893fe; 0 high, 0 medium, 4 low; 3 fixed (6e9714b6), 1 to backlog; floor passed (26 checks) |
