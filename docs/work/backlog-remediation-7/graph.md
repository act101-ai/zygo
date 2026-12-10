# Backlog Remediation 7 Work Graph

<!-- work-graph -->

**Goal:** Fix six large defects from `docs/backlog.md` (the dead core workspace hook and its tests, the overlapping-session model default, the late-started background group, the gpt-5.6 long-prompt prices, the concurrent usage store create, and the PU1 rerun evidence), as wave 3 on `backlog-remediation-5` (29 🥟).
**Authority:** design.md; decisions.md
**Run:** parallel=3 · worktrees=.worktrees/backlog-remediation-7/ · disk-per-node=—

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
- Plugins: `cargo test --manifest-path plugins/Cargo.toml -p zygo-workspace --test hook`
- H1 binary rules: `sh scripts/build-plugins.sh` (the default set), then `cargo test -p zygo --test workspace_hook_plugin`
- H7 kept core targets: `cargo test -p zygo-hooks --test mail_sync_trigger`; `cargo test -p zygo-hooks --test hook_render_sites`
- H3 settings goldens: `cargo test -p zygo-launch --test claude_code`
- CI scope: `python3 -m unittest discover -s scripts/ci -p 'scope_test.py'`
- Docs: `sh scripts/check-premises.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| H1 | The plugin workspace hook proves each dispatch rule of the core hook, and the binary proves the dispatcher rules (PH-23, part 1) · 5 🥟 | — | DONE | judgment | f9bf9931; acceptance pass |
| H7 | The dead core workspace dispatch and the core tests that drove only it are deleted (PH-23, part 2) · 3 🥟 | H1 | DONE | implementation | cf0a6a3f; acceptance pass |
| H2 | Overlapping Claude Code sessions on one config folder keep the user's default model · 8 🥟 | H3 | DONE | judgment | 492beded; acceptance pass |
| H3 | A leaderless background group with a member recorded at Bash call end is killed at stop · 5 🥟 | — | DONE | judgment | 29a6e85b; acceptance pass |
| H4 | The gpt-5.6 openai routes price prompts above 272,000 input tokens with the long-context tier · 2 🥟 | — | DONE | mechanical | 1c7b7d51; acceptance pass |
| H5 | Two processes that open a new usage store at once both get a usable store · 3 🥟 | — | DONE | implementation | 4ea40bf0; acceptance pass |
| H6 | A not-run PU1 rerun keeps its fixtures, and the UP-5 check compares the summary versions with the PU1 row · 3 🥟 | — | DONE | implementation | c6e62531; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-09 | Graph created from design.md. |
| 2026-12-09 | Review: 3 important, 5 nits; fix pass merged (659d0346, 978f0e65, 65d371d6, c679a3e8, 5dfbf424, 0e87b876); floor passes on 7ed02f9a. |
