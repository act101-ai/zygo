# Backlog Remediation 6 Work Graph

<!-- work-graph -->

**Goal:** Fix a fourth batch of script, loadout, preflight, status, usage, plugin-host, status-line, shaping and mail test defects from `docs/backlog.md`, and set Claude Code's folder trust before each launch, as wave 2 on `backlog-remediation-5` (29 🥟).
**Authority:** design.md; decisions.md
**Run:** parallel=3 · worktrees=.worktrees/backlog-remediation-6/ · disk-per-node=—

## Global constraints

- Each Acceptance command runs one crate and one test target — "Scope tests and CI to the blast radius of the change." (2026-12-09)
- No full-suite, package-wide, repeated or exploratory test run — "No full-suite, package-wide, repeated or exploratory test runs." (2026-12-09)
- Each test finishes in 10 s or less; testing takes at most 5 minutes per node; `scripts/test-check-premises.sh` is exempt — "At most 5 minutes of testing per work item, 10 seconds per test, and 25 minutes per PR CI run." (2026-12-09); `CLAUDE.md`
- In CI, no test runs twice — `CLAUDE.md`
- Format: `cargo fmt --all --check` and `cargo fmt --manifest-path plugins/Cargo.toml --all --check` pass — `CLAUDE.md`
- The delivery removes the backlog lines that the program closed — `CLAUDE.md`
- No push until every wave is done, all tests pass and the branch review is complete; each work-graph command runs with `--no-push` — "you don't need to push until everything is done, all tests passing, and branch review complete" (2026-12-09); "I TOLD YOU WE ARE RUNNING MULTIPLE WAVES" (2026-12-09); D3

## Verification floor

- Rust: `cargo fmt --all --check`; `cargo fmt --manifest-path plugins/Cargo.toml --all --check`; then the Acceptance command of each node, one crate and one target each
- CI scope: `python3 -m unittest discover -s scripts/ci -p 'scope_test.py'`
- Docs: `sh scripts/check-premises.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| G1 | The `--en1` safety and verdict functions of `live-mail.sh` have an offline test · 2 🥟 | — | DONE | implementation | 86a48e49; acceptance pass |
| G2 | `hide_secrets` scrubs the loadout `slice` · 1 🥟 | — | DONE | mechanical | dae8edb0; acceptance pass |
| G3 | The OpenCode preflight checks `experimental.policies` · 2 🥟 | — | DONE | implementation | 63ada956; acceptance pass |
| G4 | The preflight refuses edit rules that are not exact `edit` keys · 2 🥟 | G3 | DONE | implementation | de23370d; acceptance pass |
| G5 | `zygo status` in a session shows the live work item · 2 🥟 | — | DONE | implementation | 1ae398c7; acceptance pass |
| G6 | `zygo usage --modules` prints the work metrics under `work_units:` · 2 🥟 | — | DONE | implementation | ac90339d; acceptance pass |
| G7 | `zygo serve` compiles each team plugin component once · 3 🥟 | — | DONE | judgment | 6229de00; acceptance pass |
| G8 | The status-line tests that assert no plugin segment run without the seam · 2 🥟 | — | DROPPED(premise: audit found no absence test outside `without`; sites already under it: plugins.rs:510, :520, render.rs:1189, statusline_data.rs:1589-1600, statusline_render.rs:2536, :2569; L33 closes) | judgment | attempts=1 |
| G9 | One definition of the libtest note text · 2 🥟 | — | DONE | implementation | 4fc20af3; acceptance pass |
| G10 | The mail plugin move keeps its assertions · 5 🥟 | — | DONE | judgment | c9165506; acceptance pass |
| G11 | The real-hook stub no longer calls the core workspace hook · 3 🥟 | G4 | DONE | judgment | fa0f649e; acceptance pass |
| G12 | A Claude Code launch never stops at the folder trust dialog · 3 🥟 | — | DONE | judgment | 43abdcb0; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-09 | Graph created from design.md. |
| 2026-12-09 | G12 added: Claude Code trust dialog (D13-D18). |
| 2026-12-09 | G8 DROPPED by its contract premise: audit of 7 targets and 2 unit-test modules found no absence test outside test_default_set::without; L33 closes as done. |
| 2026-12-09 | completion review: be4ee983; 3 medium + finding 7 fixed (f755fa73, 5a1ba655, 74d40b5f, fix(G6)); 5 low to backlog.md; floor passed on be4ee983. |
