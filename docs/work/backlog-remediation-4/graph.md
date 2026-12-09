# Backlog Remediation 4 Work Graph

<!-- work-graph -->

**Goal:** Fix a second batch of plugin-host, refusal, text and test defects from `docs/backlog.md` (24 🥟).
**Authority:** design.md; decisions.md
**Run:** parallel=3 · worktrees=.worktrees/backlog-remediation-4/ · disk-per-node=—

## Global constraints

- Each Acceptance command runs one crate and one test target — "Scope tests and CI to the blast radius of the change." (2026-12-09)
- No full-suite, package-wide, repeated or exploratory test run — "No full-suite, package-wide, repeated or exploratory test runs." (2026-12-09)
- Each test finishes in 10 s or less; testing takes at most 5 minutes per node; `scripts/test-check-premises.sh` is exempt — "At most 5 minutes of testing per work item, 10 seconds per test, and 25 minutes per PR CI run." (2026-12-09); `CLAUDE.md`
- In CI, no test runs twice — `CLAUDE.md`
- Format: `cargo fmt --all --check` and `cargo fmt --manifest-path plugins/Cargo.toml --all --check` pass — `CLAUDE.md`
- The delivery removes the backlog lines that the program closed — `CLAUDE.md`

## Verification floor

- Rust: `cargo fmt --all --check`; `cargo fmt --manifest-path plugins/Cargo.toml --all --check`; then the Acceptance command of each node, one crate and one target each
- Docs: `sh scripts/check-premises.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| E1 | A plugin verb outside a session writes its log lines to `verbs.log`, which stays after the run · 3 🥟 | — | DONE | implementation | e560c36c; acceptance pass |
| E2 | A multi-line plugin hook text keeps its lines, and other control characters stay escaped · 2 🥟 | — | DONE | implementation | d43e9eb9; acceptance pass |
| E3 | A `dedup` reply equal to its input records no step 2 · 1 🥟 | — | DONE | mechanical | c5c12ee8; acceptance pass |
| E4 | The OpenCode member of `w18_74` gets the crash note, with the cause fixed where it is · 3 🥟 | — | DONE | judgment | 928ba827; acceptance pass |
| E5 | `zygo ws forget` deletes nothing when the state read under `lock` fails · 3 🥟 | — | DONE | judgment | 8f44e434; acceptance pass |
| E6 | The approval prompt shows `approve::approval_text` · 1 🥟 | — | DONE | mechanical | b55a0457; acceptance pass |
| E7 | A server refuses a config file that repeats a built-in subscription entry or route · 3 🥟 | — | DONE | judgment | 7de4796b; acceptance pass |
| E8 | A call of a plugin tool with no registry row writes a `tool_calls` row under the plugin label · 2 🥟 | — | DONE | implementation | 61ddf69e; acceptance pass |
| E9 | `--standalone=<value>` with a value that is not `true` is refused · 1 🥟 | — | DONE | mechanical | 440f43a5; acceptance pass |
| E10 | The status-line `program` reason names the path form · 1 🥟 | — | IN-PROGRESS | mechanical | wt .worktrees/backlog-remediation-4/E10; attempts=0 |
| E11 | The `plan_status` program refusal names the path form · 1 🥟 | — | DONE | mechanical | 1ed61ef1; acceptance pass |
| E12 | `shaping_latency` measures nothing in a debug build and keeps the O§8.5 budget in release · 2 🥟 | — | IN-PROGRESS | implementation | wt .worktrees/backlog-remediation-4/E12; attempts=0 |
| E13 | The premise mock upstream sets `TCP_NODELAY` on each connection · 1 🥟 | — | IN-PROGRESS | mechanical | wt .worktrees/backlog-remediation-4/E13; attempts=0 |

## Log

| Date | Event |
|------|-------|
| 2026-12-09 | Graph created from design.md. |
