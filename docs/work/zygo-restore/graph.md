# zygo-restore Work Graph

<!-- work-graph -->

**Goal:** After a crash, `zygo restore` brings back each interrupted direct session in its agent session, account and folder, in tmux; `zygo session find` names the session behind a process or a folder.
**Authority:** design.md; decisions.md; `docs/specs/2026-12-01-workspace-slice-design.md`
**Run:** parallel=3 · worktrees=.worktrees/zygo-restore/ · disk-per-node=—

## Global constraints

- Each Acceptance command runs one crate and one test target, with a name filter; no full-suite or package-wide run — `CLAUDE.md` (user, Testing)
- Each test finishes in 10 s or less — `CLAUDE.md` (user, Testing)
- Format: `cargo fmt --all --check` passes — `CLAUDE.md`
- `restore.terminal` follows the configuration scope rule at the team, user and repository layers and the `--terminal` flag only — `CLAUDE.md` (configuration scope rule); D11
- The restore record covers direct sessions only; a workspace pane writes none — D10
- Restore never checks out a branch — D12
- A record expires 30 days after its last write — D6

## Verification floor

- Rust: `cargo fmt --all --check`, then `cargo test --locked --no-fail-fast -p <crate>` for each changed crate: `zygo-core`, `zygo-launch`, `zygo-hooks`, `zygo-workspace`, `zygo-config`, `zygo`
- Docs: `sh scripts/check-premises.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| R1 | Restore record store in `zygo-core`: write, set agent id, close, list, expire, discard, under `Paths::state_dir()` · 3 🥟 | — | DONE | implementation | dc3e6bcd; acceptance pass |
| R2 | The launcher writes a record at a direct launch, stores the ending, and deletes the record only at a clean ending (D4) · 5 🥟 | R1 | DONE | judgment | 9e43ea11; acceptance pass |
| R3 | A direct Claude Code launch pre-assigns `--session-id`; the record holds the id; a user session argument is kept (D5) · 2 🥟 | R2 | DONE | implementation | cfc8fdc0; acceptance pass |
| R4 | OpenCode `session.created` writes the agent session id into the restore record of a direct session · 2 🥟 | R1 | DONE | implementation | 334dde14; acceptance pass |
| R5 | `zygo down` closes the restore record of each session it stops · 1 🥟 | R1 | DONE | mechanical | 0e8898b2; acceptance pass |
| R6 | Setting `[restore] terminal` at team, user and repository layers, with `zygo config check` refusals (D11) · 2 🥟 | — | DONE | implementation | a84e58bc; acceptance pass |
| R7 | Terminal command builders for each `restore.terminal` value and the resolver with the `--terminal` flag · 2 🥟 | R6 | DONE | implementation | 7c6a846e; acceptance pass |
| R8 | `zygo restore`: list, `--discard`, `--all`, `<session>...`; liveness, expiry, resume in tmux `zygo-<name>`, terminal open or attach lines, Windows print · 8 🥟 | R1, R3, R4, R7 | DONE | judgment | 0a2c0ef7; acceptance pass |
| R9 | `zygo session find <pid \| folder>`: folder lookup everywhere, pid lookup on Linux (D8) · 3 🥟 | R1, R8 | DONE | implementation | 16f2e4e6; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-10 | Graph created from design.md. |
| 2026-12-10 | R2 attempt 1: SIGHUP test re-runs the test binary as a child (restore_sighup_child), because the signal handler is process-wide; restore=true set by R3 in member.rs |
| 2026-12-10 | R4 attempt 1: record_agent_session in workspace::session_start; dead for direct sessions (run_member returns at session_start.rs:578 when workspace is None) and OpenCode id is input.sessionID |
| 2026-12-10 | R8 attempt 1 (482f3121): restore closes the old record at tmux window creation, not when the resumed launch writes its own; team layer of restore.terminal not read (D11) |
| 2026-12-10 | completion review: 25334793 (9 findings fixed; floor: fmt, cargo check all targets, scoped restore tests, check-premises; per-crate package runs left to CI by the user's testing limit) |
