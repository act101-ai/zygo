# Session identity Work Graph

<!-- work-graph -->

**Goal:** Give each agent a routable identity and return the same conversation, unread mail and checkout on resume, with the exit result visible to its caller.
**Authority:** design.md, decisions.md, ../auto-tmux/decisions.md (D9 and D14–D16), ../../specs/2026-12-08-workspace-pair-mail-design.md (paired mail only), docs/sizing.md
**Run:** parallel=3 · worktrees=.worktrees/session-identity/ · disk-per-node=—
**Workflows:** Scope checks to changed surfaces and size each slice with its tests and premises — CLAUDE.md, docs/sizing.md.

## Global constraints

- Cover Claude Code, OpenCode and agy only. Preserve native messaging and machine sync. Do not add clients or unrelated backlog work — design.md §Intent and scope.
- Use the existing workspace records. Keep explicit names and full addresses. A fork gets a fresh identity; a resume selects the original conversation, not a pane or a name owner — design.md §§Identify the agent, Resume the conversation, Close and restore the mailbox.
- Each product acceptance (N1–N6) runs exactly one named test. Zero, ignored or filtered-out matches do not pass. Use controlled clients and isolated state. No real agents or timing sleeps for paired mail — design.md §Acceptance and test boundaries; 2026-12-08-workspace-pair-mail-design.md §§4, 16.
- Limit testing to 5 minutes per item, 10 seconds per test and 25 minutes for the pull request checks. No full, package-wide, repeated or exploratory test runs — "At most 5 minutes of testing per work item, 10 seconds per test, and 25 minutes per PR CI run." 2026-12-26.

## Verification floor

- Behaviour: use the six exact node acceptance results for their changed surfaces. Check that each named case ran once and passed. Do not start a second suite.
- Rust formatting after the changes: `cargo fmt --all --check` and `cargo fmt --manifest-path plugins/Cargo.toml --all --check` (CLAUDE.md §Commands).

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| N1 | Agents see their name and receive mail under either spelling | — | DONE | judgment | e0731efcd; acceptance pass |
| N2 | All three clients resume the selected identity before first display | N1 | DONE | judgment | 1b8dbb060; acceptance pass |
| N3 | Only the original conversation recovers unread mail | N2 | DONE | judgment | 6790cce0a; acceptance pass |
| N4 | A permitted peer receives mail from the command and agent tool | N3 | DONE | judgment | 3fddfdf74; acceptance pass |
| N5 | Launch and resume in the selected Git checkout | N4 | DONE | judgment | 34a9b7051; acceptance pass |
| N6 | Only the matching terminal reports a clean window exit | N5 | DONE | judgment | cfa3db502; acceptance pass |
| N7 | Prepare the release, mark the pull request and launch publication after merge | N6 | DONE | mechanical | 971d08b76; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-26 | Graph created from design.md. All six slices extend crates/zygo/tests/session_identity.rs. This shared file orders them even where the product paths differ. Sizes: identity 21, mail 33, checkout and return 21; total 75. |
| 2026-12-26 | N1 attempt 1: core routing, command and tool delivery passed but 21.58s exceeded 10s and launch cases were missing; cold plugin compilation. Reuse the populated cache and add controlled clients, automatic tmux and loadouts. |
| 2026-12-26 | N1 attempt 1: keep failed: acceptance exit 101 |
| 2026-12-26 | N1 attempt 1: isolated agy shell lacked env. Supply env in the private bin and overlap independent launches. Local alias routing also changed sync lookup and invalidated the duplicate-name test. Isolate sync and correct the local test. |
| 2026-12-26 | N1 attempt 2: keep failed: acceptance exit 101 |
| 2026-12-26 | N1 attempt 2: loadout renamed the workspace without changing its tmux session. Match the seeded session to the workspace, bound the terminal wait and limit plugin loading. Align long generated aliases with the generator. |
| 2026-12-26 | N1 attempt 3: keep failed: acceptance exit 101 |
| 2026-12-26 | N1 attempt 3: stopped at 10s without a result. Launch fixtures still load unrelated plugins; terminal reader can wait indefinitely. Limit plugin selection and bound waits. Testing budget spent; further checks require operator approval. |
| 2026-12-26 | N2 attempt 1: keep failed: acceptance exit 101 |
| 2026-12-26 | N2 attempt 1: default plugin setup used the executable deadline before controlled clients launched. Use isolated homes without marketplace sync and check first callback output and launch binding. |
| 2026-12-26 | N2 attempt 2: keep failed: acceptance exit 101 |
| 2026-12-26 | N2 attempt 2: workspace validation refused zygo-app after renaming the fixture repo. Derive tmux_session from the final workspace name before saving it. |
| 2026-12-26 | N2 attempt 3: keep failed: acceptance exit 101 |
| 2026-12-26 | N2 attempt 3: all three controlled launches exited 2 before client startup. Separate wrapper options from native --resume and --continue with --. |
| 2026-12-26 | N3 attempt 1: premise failed. Delayed identity confirmation belongs to selection::bind_identity outside the file list. Add selection.rs to restore only after commitment. |
| 2026-12-26 | N3 attempt 1: keep failed: acceptance exit 101 |
| 2026-12-26 | N3 attempt 1: replace three invalid test workspace ids with distinct 16-digit lowercase hex ids and mark both test member factories Running. The store rejected the fixture before mail delivery. |
| 2026-12-26 | N4 attempt 1: no edits or runs; live intake timing unmeasured, not disproved. Host allows bounded zygo mail. Write the missing test first and check deadlines with controlled Git, hooks and plugin execution. |
| 2026-12-26 | N4 red: wrong checkout selected zero; corrected checkout ran one, hit 10s before help. Full marketplace setup was still approving plugins. Use isolated repositories and only mail assets for the command/tool scenario. |
| 2026-12-26 | N4 integration: one failed at session_identity.rs:866 in 0.14s. Pairing precedes workspace creation; align test state paths before pairing, check saved directions first, then verify live grants after seeding valid records. |
| 2026-12-26 | N4 attempt 1: keep failed: acceptance exit 101 |
| 2026-12-26 | N4 attempt 1: integration test used private Store::state_file; use dir().join("workspace.json") and check both stores, errors and usage without hiding read failures. |
| 2026-12-26 | N4 attempt 2: keep failed: acceptance exit 101 |
| 2026-12-26 | N4 attempt 2: plugin rejected the help example in 0.70s. Both peer parsers checked stored lowercase syntax on queries. Check address shape separately and preserve case for generated aliases in the usual resolver. |
| 2026-12-26 | N4 attempt 3: keep failed: acceptance exit 101 |
| 2026-12-26 | N4 attempt 3: host rejected an absolute program path at the first CLI send (0.75s). Request the declared zygo verb; the host pins the running binary. Rights and timeout unchanged. |
| 2026-12-26 | N4 attempt 4: keep failed: acceptance exit 101 |
| 2026-12-26 | N4 attempt 4: CLI, hook and tool succeeded; test wrongly expected two staged messages with limit one. Assert overflow refusal, intake one, then stage behind full inbox. Use positive contention bound and lowercase machine-sync member. |
| 2026-12-26 | N5 attempt 1: use the existing selection callback; bind_identity commits the conversation and clears its marker before a later hook can reject a saved checkout mismatch. Validate inside the same update before commit. |
| 2026-12-26 | N5 attempt 1: keep failed: acceptance exit 101 |
| 2026-12-26 | N5 attempt 1: native checkout created, callback did not store the path. The stub did not mirror the member hook or supplied session id and hid hook errors. Match real input, check the actual id and stderr, request OpenCode run mode, and omit creation flags from restore. |
| 2026-12-26 | N6 attempt 1: keep failed: acceptance exit 124 |
| 2026-12-26 | N6 attempt 1: caller result handoff integrated; 10s expired before diagnostics. Full plugin setup precedes the fixture clock. Isolate the home, synchronize pipe readers and require confirmed pane removal. |
| 2026-12-26 | N6 attempt 2: keep failed: acceptance exit 101 |
| 2026-12-26 | N6 attempt 2: isolated home reached failure pane in 4.62s. A shared file did not prove tmux had rendered the shell. Wait for pane-specific output and verify error, matching resume and shell in order. |
| 2026-12-26 | N6 attempt 3: keep failed: acceptance exit 101 |
| 2026-12-26 | N6 attempt 3: list-panes lost its connection during final server shutdown. Retry only that transient response within the same deadline until the pane or private server is confirmed gone. |
| 2026-12-26 | completion review: 0cc9c4be5044d19195d3aa1d3446e8a07386b20e; fixed 8 high and 2 medium findings. Retained six named acceptance passes; release metadata, six focused repair checks, CLI build and both format checks passed. No publication. |
| 2026-12-26 | completion review: f86fe3119bd2d3ab62af434cf019a4e1496977f2; standalone rollback and deferred-confirmation cases passed (one each). Seven mechanical scope entries reviewed: D10, D12-D17. Both formatting checks passed; no backlog. Release from merged main only. |
