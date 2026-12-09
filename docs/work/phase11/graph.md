# Phase 11 Work Graph

<!-- work-graph -->

**Goal:** Fix the phase 11 batch of backlog defects, deliver act-lite through its own marketplace, and ship release v0.9.1.
**Authority:** design.md; decisions.md; `docs/specs/2026-12-03-plugin-host-design.md`; `docs/specs/2026-12-01-plugin-sources-design.md`; `docs/specs/2026-12-07-zygo-marketplace-design.md`; `docs/specs/2026-11-30-opencode-2-design.md`; `docs/specs/2026-11-24-session-text-design.md`; `docs/specs/2026-12-03-auth-providers-design.md`; `docs/specs/2026-11-29-ci-result-cascade-design.md`
**Run:** parallel=3 · worktrees=.worktrees/phase11/ · disk-per-node=—

## Global constraints

- Each Acceptance command runs one crate and one test target, or one script test file — "Scope tests and CI to the blast radius of the change." (2026-12-08)
- No full-suite, package-wide, repeated or exploratory test run — "No full-suite, package-wide, repeated or exploratory test runs." (2026-12-08)
- Each test finishes in 10 s or less; testing takes at most 5 minutes per node — "At most 5 minutes of testing per work item, 10 seconds per test, and 25 minutes per PR CI run." (2026-12-08)
- In CI, no test runs twice — `docs/specs/2026-11-29-ci-result-cascade-design.md`
- Format: `cargo fmt --all --check` and `cargo fmt --manifest-path plugins/Cargo.toml --all --check` pass — `CLAUDE.md`
- A new user setting follows the configuration scope rule — `CLAUDE.md`
- A plugin sync or update never breaks a running session's plugin set — D4
- The batch ships as release v0.9.1 — D3

## Verification floor

- Rust: `cargo fmt --all --check`; `cargo fmt --manifest-path plugins/Cargo.toml --all --check`; then the Acceptance command of each node, one crate and one target each
- Docs: `sh scripts/check-premises.sh`
- CI scripts: `python3 -m unittest discover -s scripts/ci -p '*_test.py'`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| ST-1 | A running session keeps loading its launch plugins after a sync restages them, and a store writer cannot change what it loads · 5 🥟 | — | DONE | implementation | 5a4bda0f; acceptance pass |
| TR-1 | Only the build's own pin pre-approves plugin code, the built-in `zygo` source cannot be replaced, and the 0.6.6 rewrite keeps navigation · 5 🥟 | — | DONE | implementation | db7f3c0b; acceptance pass |
| CI-1 | CI builds the release binary without test features on Linux, macOS and Windows, and a crate change outside zygo-workspace's closure no longer runs the zygo-workspace tests · 3 🥟 | — | DONE | implementation | 4ee5e203; acceptance pass |
| OP-1 | The OpenCode command-path parser agrees with the recorded OpenCode 2.4.3 readings, and the readings are recorded · 3 🥟 | — | DONE | implementation | 3006e98c; acceptance pass |
| ML-1 | The mail plugin refuses a bad workspace record and tells a new workspace from a forgotten one · 5 🥟 | — | DONE | implementation | 36cbe697; acceptance pass |
| ML-2 | The workspace hook gives its reply within its limit and reports each refused input · 3 🥟 | — | DONE | implementation | fd766337; acceptance pass |
| ML-3 | `zygo up` reads cgroups through the host and tells a tmux error from a server outside its slice · 2 🥟 | — | DONE | implementation | 724b74cc; acceptance pass |
| MP-3 | A release pin with no act-lite block builds, and the pin tool writes a pin for a tree that has no act-lite folder · 1 🥟 | — | DONE | mechanical | 1a193feb; acceptance pass |
| PX-1 | The launch mode and the status line choose the route that stage 5 serves under `require_zdr`, and a missing key gives `zygo_provider_key_missing` · 3 🥟 | — | DONE | implementation | 57eb9c71; acceptance pass |
| HH-1 | Every plugin session runs git through the one hardened builder, and `git-ext` set-env passes no variable that makes git run or load other code · 3 🥟 | ST-1 | DONE | implementation | 9e9bfaca; acceptance pass |
| HH-2 | A plugin call waits no longer than its time left, makes the tmux socket folder only at an absolute path, and never changes zygo's process umask · 3 🥟 | HH-1 | DONE | implementation | 3aece7fa; acceptance pass |
| US-1 | The usage store reports with bad or missing rows, prunes the plugin tables and counts plugin faults with no usage.db · 5 🥟 | HH-2 | DONE | implementation | 2c4ff88b; acceptance pass |
| LM-1 | A zygo session's `/model` leaves the operator's default model as it was, the PA5 run cleans up, and the `behavesAs` result is a premise record · 5 🥟 | HH-1 | DONE | judgment | 2604e12e; acceptance pass |
| OP-2 | An OpenCode launch never reaches the shared service, never doubles `--auto`, sends a pinned pick to the proxy, and runs `acp` · 5 🥟 | OP-1 | DONE | implementation | 6b5049d5; acceptance pass |
| BG-1 | Every shell group that a subagent's Bash call leaves running blocks the first stop and dies at the stop that passes, on Linux and macOS · 5 🥟 | OP-2 | DONE | judgment | fc4a8cc3; acceptance pass |
| BG-2 | A Claude Code session allows the bg-mark line, so a rewritten Bash call keeps the permission decision of its original · 2 🥟 | BG-1, LM-1, TR-1 | DONE | implementation | e66a3ebf; acceptance pass |
| ML-4 | `zygo workspace` shows each member's name, and the live check LC_EN measures it · 2 🥟 | LM-1 | DONE | implementation | ea185e4d; acceptance pass |
| ML-5 | The OpenCode member test runs the plugin workspace hook, and the dead core hook is gone · 5 🥟 | ML-2 | DROPPED(deferred to docs/backlog.md: D101) | judgment | — |
| ML-6 | The moved mail sync tests assert again what the old tests asserted, or the report proves why not · 3 🥟 | ML-1 | DROPPED(deferred to docs/backlog.md: D101) | judgment | — |
| ML-7 | The no-mail-content walks of S§19 #24 run again against the plugin sync · 5 🥟 | ML-6 | DROPPED(deferred to docs/backlog.md: D101) | implementation | — |
| MP-1 | A marketplace entry of the form `git-subdir` syncs a plugin from a folder of a GitHub repository, and a moved marketplace pin resolves each external plugin again · 3 🥟 | HH-1, TR-1, ML-4 | DONE | implementation | 55487403; acceptance pass |
| MP-2 | `zygo:act-lite` from the folder `plugin` of `act101-ai/act-lite` is delivered at each version with no question, and no other plugin or source gets that approval · 2 🥟 | MP-1 | DONE | judgment | 07b56497; acceptance pass |
| MP-4 | The vendoring tool of act-lite is gone, and no test of `zygo-plugins` reads the vendored copy · 1 🥟 | MP-3, TR-1, CI-1 | DONE | mechanical | 7531b0d5; acceptance pass |
| MP-5 | The zygo marketplace tree lists act-lite as an external entry of `act101-ai/act-lite`, and the zygo repository holds no act-lite copy · 2 🥟 | MP-1, MP-2, MP-4, ST-1 | IN-PROGRESS | implementation | wt .worktrees/phase11/MP-5; attempts=0 |
| DR-1 | Each `zygo doctor` line and each launch notice tells the truth about the session · 8 🥟 | ST-1, MP-2 | IN-PROGRESS | judgment | wt .worktrees/phase11/DR-1; attempts=0 |
| SP-1 | Each spec, user doc and module comment named by the phase 11 spec-gap lines states the code as built · 3 🥟 | CI-1, MP-5, DR-1, BG-2, US-1, SL-1 | TODO | mechanical | — |
| AL-1 | A `main` of act-lite that zygo's plugin check refuses cannot merge · 1 🥟 | — | DONE | implementation | 8c6fbd77; acceptance pass |
| SL-1 | The status line and `zygo plan` find the plan of a git worktree · 2 🥟 | — | DONE | implementation | bb9400bd; acceptance pass |
| RL-1 | The workspace builds as version 0.9.1, and the global backlog holds no line that phase 11 closed · 1 🥟 | SP-1, ML-1, ML-2, ML-3, PX-1, AL-1, SL-1 | TODO | mechanical | — |

## Log

| Date | Event |
|------|-------|
| 2026-12-08 | Graph created from design.md and the operator's phase 11 scope. |
