# Backlog Remediation 3 Work Graph

<!-- work-graph -->

**Goal:** Fix a batch of user-visible, plugin-host and test defects from `docs/backlog.md` (23 🥟).
**Authority:** design.md; decisions.md
**Run:** parallel=3 · worktrees=.worktrees/backlog-remediation-3/ · disk-per-node=—

## Global constraints

- Each Acceptance command runs one crate and one test target — "Scope tests and CI to the blast radius of the change." (2026-12-09)
- No full-suite, package-wide, repeated or exploratory test run — "No full-suite, package-wide, repeated or exploratory test runs." (2026-12-09)
- Each test finishes in 10 s or less; testing takes at most 5 minutes per node; `scripts/test-check-premises.sh` is exempt — "At most 5 minutes of testing per work item, 10 seconds per test, and 25 minutes per PR CI run." (2026-12-09); D3
- In CI, no test runs twice — `CLAUDE.md`
- Format: `cargo fmt --all --check` and `cargo fmt --manifest-path plugins/Cargo.toml --all --check` pass — `CLAUDE.md`
- The delivery removes the backlog lines that the program closed — `CLAUDE.md`

## Verification floor

- Rust: `cargo fmt --all --check`; `cargo fmt --manifest-path plugins/Cargo.toml --all --check`; then the Acceptance command of each node, one crate and one target each
- Docs: `sh scripts/check-premises.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| A1 | A session verb with `--save` whose user-config save fails exits 1 and leaves the session unchanged · 1 🥟 | — | DONE | implementation | 874a18f8; acceptance pass |
| A2 | One status-line run reads `view.json` one time, and the settings use that view · 2 🥟 | — | DONE | implementation | 11ee62df; acceptance pass |
| A3 | A quoted frontmatter key is found, and a style name that can fake a row field is refused · 2 🥟 | — | DONE | implementation | 2d25e60e; acceptance pass |
| A4 | A stop after the approval answer and before the write writes no approval row · 1 🥟 | — | DONE | judgment | babf9472; acceptance pass |
| A5 | A non-streaming Codex client gets 502 `zygo_upstream_failed` with the upstream message on `response.failed` · 2 🥟 | — | DONE | implementation | 9aa85acc; acceptance pass |
| A6 | Codex refresh stamps the wall clock, does not panic inside a runtime, and has no dead `RefreshFailed` path · 2 🥟 | A5 | DONE | implementation | 80c68663; acceptance pass |
| A7 | `config show` labels an inherited provider `kind` with the layer that set it · 1 🥟 | — | DONE | implementation | b23fa11a; acceptance pass |
| A8 | `zygo auth`: one line for a provider named `server`, arguments parsed before a key-store probe, linked Codex folders listed by target · 2 🥟 | — | DONE | implementation | d46b56f3; acceptance pass |
| A9 | A SessionStart resolves the git checkout one time and gives the same output · 2 🥟 | — | DONE | judgment | 87183647; acceptance pass |
| A10 | The workspace plugin accepts a tmux server only in a slice below `user@<digits>.service` · 1 🥟 | — | DONE | implementation | e30bdf07; acceptance pass |
| B1 | A hot plugin call gets its full 50 ms after the instance exists · 1 🥟 | — | DONE | judgment | 1c9344a9; acceptance pass |
| B2 | `probe.cgroup` gives `none` for a cgroup file over 64 KiB · 1 🥟 | — | DONE | implementation | aa9e0b12; acceptance pass |
| B3 | `serve_stdio` is gone, and a module report runs the savings query one time · 2 🥟 | — | DONE | implementation | 9fb5dc87; acceptance pass |
| C1 | The three update bound tests run in their own target and are not ignored · 1 🥟 | — | IN-PROGRESS | implementation | wt .worktrees/backlog-remediation-3/C1; attempts=0 |
| C2 | The hook binary tests pass with `TMPDIR` inside a git checkout · 1 🥟 | — | IN-PROGRESS | mechanical | wt .worktrees/backlog-remediation-3/C2; attempts=0 |
| C3 | The ignored `up_all` and stub-launch tests match the code · 1 🥟 | — | IN-PROGRESS | mechanical | wt .worktrees/backlog-remediation-3/C3; attempts=0 |

## Log

| Date | Event |
|------|-------|
| 2026-12-09 | Graph created from design.md. |
