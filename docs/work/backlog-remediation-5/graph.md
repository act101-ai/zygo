# Backlog Remediation 5 Work Graph

<!-- work-graph -->

**Goal:** Fix a third batch of log, config, plugin, test and doc defects from `docs/backlog.md` (25 🥟).
**Authority:** design.md; decisions.md
**Run:** parallel=3 · worktrees=.worktrees/backlog-remediation-5/ · disk-per-node=—

## Global constraints

- Each Acceptance command runs one crate and one test target — "Scope tests and CI to the blast radius of the change." (2026-12-09)
- No full-suite, package-wide, repeated or exploratory test run — "No full-suite, package-wide, repeated or exploratory test runs." (2026-12-09)
- Each test finishes in 10 s or less; testing takes at most 5 minutes per node; `scripts/test-check-premises.sh` is exempt — "At most 5 minutes of testing per work item, 10 seconds per test, and 25 minutes per PR CI run." (2026-12-09); `CLAUDE.md`
- In CI, no test runs twice — `CLAUDE.md`
- Format: `cargo fmt --all --check` and `cargo fmt --manifest-path plugins/Cargo.toml --all --check` pass — `CLAUDE.md`
- The delivery removes the backlog lines that the program closed — `CLAUDE.md`
- No push until every pass is done, all tests pass and the branch review is complete; each work-graph command runs with `--no-push` — "you don't need to push until everything is done, all tests passing, and branch review complete" (2026-12-09); D11

## Verification floor

- Rust: `cargo fmt --all --check`; `cargo fmt --manifest-path plugins/Cargo.toml --all --check`; then the Acceptance command of each node, one crate and one target each
- Docs: `sh scripts/check-premises.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| F1 | `verbs.log` rolls on write under a lock, through one shared append helper · 5 🥟 | — | DONE | implementation | 61a0dc7d; acceptance pass |
| F2 | The scratch-session failure paths of a plugin verb are tested · 1 🥟 | F1 | DONE | implementation | 653cb136; acceptance pass |
| F3 | `zygo config check` refuses a repeated built-in subscription entry under `[serve]` · 2 🥟 | — | DONE | implementation | 1b0cc1b3; acceptance pass |
| F4 | A third-party plugin tool is counted under its own label · 2 🥟 | — | DONE | implementation | a3fb00cf; acceptance pass |
| F5 | The repository-file warning lists `[plugin]` · 1 🥟 | — | DONE | mechanical | 16653bca; acceptance pass |
| F6 | A tmux call cut by the hook budget names the limit it used · 2 🥟 | — | DONE | implementation | 6215e31b; acceptance pass |
| F7 | The forget probe draws no `created` token · 1 🥟 | F6 | DONE | mechanical | f0cbfecb; acceptance pass |
| F8 | A test keeps `EXTERNAL` equal to the marketplace head · 1 🥟 | — | DONE | mechanical | da6798e2; acceptance pass |
| F9 | A repeated `--enable` of `zygo marketplace add` is refused · 1 🥟 | — | DONE | mechanical | 354970eb; acceptance pass |
| F10 | The launcher uses the checked `wasm_path` · 1 🥟 | — | DONE | implementation | 58997396; acceptance pass |
| F11 | The hook tests of `cli_surface` and `slash_parity` prove the git ceiling · 2 🥟 | — | DONE | implementation | f58193cb; acceptance pass |
| F12 | The `leaderless` tests assert that the agent's `bg` folder is gone · 1 🥟 | — | DONE | mechanical | a73c4d4a; acceptance pass |
| F13 | The team status-line test sends a valid session request · 1 🥟 | — | DONE | implementation | d208baf6; acceptance pass |
| F14 | The resume test gives the driver its session id without an event · 1 🥟 | — | DONE | implementation | 7149e9aa; acceptance pass |
| F15 | The unknown-model error names the `[1m]` order · 1 🥟 | — | DONE | mechanical | 31922d12; acceptance pass |
| F16 | Doc and comment defects of design.md §3.16 · 2 🥟 | — | DONE | mechanical | cbfb29a0; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-09 | Graph created from design.md. |
| 2026-12-09 | completion review: adf367dd; 1 high + 2 medium fixed (61724439, 0668d2e5, adf367dd); 9 low to backlog.md; floor passed on adf367dd |
