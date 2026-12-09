# Backlog Remediation 2 Work Graph

<!-- work-graph -->

**Goal:** Fix a batch of safety, user-visible and test defects from `docs/backlog.md`, and add the path form of the status-line program pick (27 🥟).
**Authority:** design.md; decisions.md; `docs/specs/2026-11-30-status-line-design.md`
**Run:** parallel=3 · worktrees=.worktrees/backlog-remediation-2/ · disk-per-node=—

## Global constraints

- Each Acceptance command runs one crate and one test target — "Scope tests and CI to the blast radius of the change." (2026-12-08)
- No full-suite, package-wide, repeated or exploratory test run — "No full-suite, package-wide, repeated or exploratory test runs." (2026-12-08)
- Each test finishes in 10 s or less; testing takes at most 5 minutes per node — "At most 5 minutes of testing per work item, 10 seconds per test, and 25 minutes per PR CI run." (2026-12-08)
- In CI, no test runs twice — `CLAUDE.md`
- Format: `cargo fmt --all --check` and `cargo fmt --manifest-path plugins/Cargo.toml --all --check` pass — `CLAUDE.md`
- A user setting follows the configuration scope rule — `CLAUDE.md`
- The delivery removes the backlog lines that the program closed — `CLAUDE.md`

## Verification floor

- Rust: `cargo fmt --all --check`; `cargo fmt --manifest-path plugins/Cargo.toml --all --check`; then the Acceptance command of each node, one crate and one target each
- Docs: `sh scripts/check-premises.sh`

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| A1 | A provider account name that is a path, a device name or ends in `.` is refused by `config check`, and `zygo auth add` refuses a case-only twin · 2 🥟 | — | DONE | implementation | 14d5a81f; acceptance pass |
| A2 | A `github:` marketplace source with `.` or `..` as the owner or the repo is refused · 1 🥟 | — | DONE | implementation | ff403ee4; acceptance pass |
| A6 | A Codex token refresh through a symbolic link at `auth.json` writes the link target and keeps the link · 1 🥟 | — | DONE | judgment | 4efefea8; acceptance pass |
| A7 | A process group whose leader is gone is killed only when a live member proves it is the group the Bash call left · 2 🥟 | — | DONE | judgment | 70ef9f05; acceptance pass |
| B1 | A user `[provider.claude.flags]` table with no `kind` keeps the built-in `claude` kind and its route · 2 🥟 | — | DONE | implementation | 7d406963; acceptance pass |
| B2 | A request whose served candidates lack their key gets `zygo_provider_key_missing`, also when another candidate is skipped by `require_zdr` or a refused URL · 1 🥟 | — | DONE | implementation | 09747322; acceptance pass |
| B3 | A non-streaming Codex client gets the collected answer of a stream larger than `COPY_MAX` · 2 🥟 | A6 | DONE | judgment | 0a54559e; acceptance pass |
| B4 | A status-line poll reads a `keychain:` key from the OS key store at most once in 60 seconds · 2 🥟 | — | DONE | implementation | 87f5d8c8; acceptance pass |
| B5 | A launch whose default style plugin has two or more styles prints one warning line with the doctor's reason · 1 🥟 | — | DONE | implementation | 2fc101b3; acceptance pass |
| B6 | A failed team read in the plugin migration prints one warning line · 1 🥟 | — | DONE | implementation | 4fd2dfa8; acceptance pass |
| B7 | Each hook call of the workspace plugin gets its own wait, also in a reused plugin instance · 1 🥟 | — | DONE | implementation | a41d0f34; acceptance pass |
| C1 | The three binary tests of `work_hook` pass · 1 🥟 | — | DONE | implementation | c3255ade; acceptance pass |
| C2 | `bg_hook` passes with `TMPDIR=/tmp` on the operator's machine · 1 🥟 | — | DONE | implementation | 05c3bd35; acceptance pass |
| C3 | The signal tests of `zygo-launch` pass in a parallel run · 1 🥟 | — | DONE | mechanical | e0fb4902; acceptance pass |
| C4 | No test copies a test binary into the temp folder · 2 🥟 | — | DONE | implementation | f52fd4c9; acceptance pass |
| C5 | The ignore file, the install guide, the WIT comment and the marketplace spec match the code · 1 🥟 | — | DONE | mechanical | db32f390; acceptance pass |
| S1 | `zygo statusline program docs/sdlc/foo` shows the `docs/sdlc/foo` graph when `docs/work/foo` also exists, at each config layer · 3 🥟 | — | DONE | implementation | 1bc50835; acceptance pass |
| S2 | A `plan_status` report with `program: docs/sdlc/foo` shows that graph, and the tool description names the path form · 2 🥟 | S1 | DONE | implementation | e8f0fec4; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-09 | Graph created from design.md. |
| 2026-12-09 | work branch history rewritten to drop 1,464 committed build files under plugins/target/ (review finding 1); node commit hashes in Refs are the pre-rewrite ids |
| 2026-12-09 | completion review: 8d6ff685 |
