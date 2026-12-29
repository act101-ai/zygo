# Session handoff and compaction recovery Work Graph

<!-- work-graph -->

**Goal:** Give a fresh Claude Code lead the current duties through a private prompt, and address reported compaction and provider failure symptoms.
**Authority:** design.md, decisions.md, CLAUDE.md, docs/sizing.md
**Run:** parallel=3 · worktrees=.worktrees/session-handoff/ · disk-per-node=—
**Workflows:** Scoped configuration and precedence checks, crate-specific verification and work sizing — CLAUDE.md, docs/sizing.md.

## Global constraints

- Prove the real Stop → /clear → successor action from outside and inside tmux before handoff implementation. Reuse the client. Neither a skipped case nor simulated terminal evidence proves this — design.md §Acceptance, D4, D5.
- Use `/act101-skills:handoff` and the private session file only. Context grants no authority. Keep manual use independent of tmux and the threshold — design.md §What crosses the boundary, D2.
- Default off. Count successful main calls once, retain across compaction, reset on a fresh conversation. One Stop reminder at most. No input on the count or file alone — design.md §When to hand off, D3, D6, D7.
- Only a managed Claude Code pane with a positive count explicitly set on its loadout pane, `--handoff` launch flag or `zygo handoff` runtime command is opted in to autonomous input. Inherited positive counts allow reminders and a manual file only. Preserve provenance on resume; off revokes consent even during transfer. Uncertain state means preserve the file, explain the last confirmed step and remaining action, never resend blindly — design.md §How the transfer works, D8, D9.

- Apply D10–D12 and design.md §Compaction and provider outcomes, §Stream liveness and §Manual recovery to the C nodes. H1 does not block C work.

## Verification floor

- Formatting: `cargo fmt --all --check` and `cargo fmt --manifest-path plugins/Cargo.toml --all --check`.
- Installed skill and verb coexistence: `cargo test -p zygo-plugins --test handoff_skill`.
- Real hook decisions and transfer ordering: `cargo test -p zygo-hooks --test handoff`.
- Live evidence belongs to the first slice, not to an unattended rerun. Each other slice uses its own named test target. Zero cases do not demonstrate behavior.

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| C1 | Limit translated compaction effort | — | DONE | judgment | 636bb3421; acceptance pass |
| C2 | Record final provider and transport failures | C1 | DONE | judgment | 006fa74d7; acceptance pass |
| C3 | Classify failed live and collected streams once | C2 | DONE | judgment | e353ad46c; acceptance pass |
| C4 | Ping silent translated Messages streams | C3 | DONE | judgment | b45ffc2f1; acceptance pass |
| C5 | Document manual recovery without editing history | — | DONE | judgment | 6fc310aac; acceptance pass |
| H1 | Prove clear and successor action outside and inside tmux | — | DONE | judgment | 5aff51bb9; acceptance pass |
| H2 | Install and use a private manual prompt | H1 | DONE | judgment | 8301ce5e9; acceptance pass |
| H3 | Count successful main requests per conversation | H1, C4 | DONE | judgment | b6d962d7d; acceptance pass |
| H4 | Resolve and validate the threshold at every layer | H1 | DONE | judgment | 27e480934; acceptance pass |
| H5 | Launch and resume with the winning setting | H4 | DONE | judgment | 121947e69; acceptance pass |
| H6 | Override the live setting without masking the skill | H2, H5 | DONE | judgment | 171a0b963; acceptance pass |
| H7 | Notify the lead and remind once at Stop | H3, H6 | DONE | judgment | ec743ac21; acceptance pass |
| H8 | Arm one fresh prompt and finish the prepared turn | H7 | DONE | judgment | b903c06b3; acceptance pass |
| H9 | Send clear safely after Stop | H8 | DONE | judgment | a4d5bd7db; acceptance pass |
| H10 | Confirm the new conversation and update restore | H9 | DONE | judgment | 6f1c562eb; acceptance pass |
| H11 | Submit once and match the successor prompt | H10 | DONE | judgment | 68f4bb5a0; acceptance pass |

## Log

| Date | Event |
|------|-------|
| 2026-12-28 | Add compaction and recovery work: 44; revised total 164. D10–D12 approved. |
| 2026-12-28 | Draft from design.md and D2–D8. Spec estimate above 20, split per docs/sizing.md. Planned: proof 13, manual 8, counting and settings 37, notices and readiness 21, transfer 41; total 120. No live result claimed. |
| 2026-12-28 | H1 attempt 1: isolated probe in both modes stopped after attach before SessionStart. Probe omitted dummy-key approval and workspace trust and did not check attach. Reuse isolated startup from lib.sh, verify client and drive the complete sequence. |
| 2026-12-28 | H1 attempt 2: both clients attached but failed pane identity before SessionStart (0.61s). Attach is not proof of agent readiness. Launch directly and compare stable process identity after startup hook return and prompt readiness. |
| 2026-12-28 | H1 attempt 3: direct launch and delayed identity check still stopped after client attach in both modes (9.15s). Without CLAUDE_CONFIG_DIR the disposable approval file was in the wrong location. Explicitly select the isolated config dir and report sanitized startup states. |
| 2026-12-28 | H1 attempt 4: both reached resume submission return but no classified successor (9.68s). Mock joined reminder blocks with prompt and always sent JSON. Match exact user block, verify path in request, honor streaming and restrict tool access to scratch files. |
| 2026-12-28 | H1 attempt 5: outside passed, inside verified successor action then exited 1 after pass (1.13s). Success printed before cleanup; possible scratch teardown race. Wait for pane exit, report sanitized errors, print success only after cleanup. |
| 2026-12-28 | H4 attempt 1: repository input was removed before resolution. Triage confirmed the user-key filter must retain handoff; added repo_file.rs to the file list. Keep inherited values non-authorizing. |
| 2026-12-28 | H5 attempt 1: keep failed: acceptance exit 101 |
| 2026-12-28 | H5 attempt 1: shared build output replaced zygo_core with a module from another checkout; no handoff export. Triage confirmed unconditional export. Use an isolated build and retain winning source during a single resolution. |
| 2026-12-28 | H5 attempt 2: keep failed: acceptance exit 101 |
| 2026-12-29 | H5 attempt 2: isolated launch found plain CLI tests wrongly expected managed-pane consent and external sync delayed fixtures. Isolate launch like transport_resume, test consent only in managed cases, revoke on membership failure and report the missing workspace assertion. |
| 2026-12-29 | H6 attempt 1: excluded generated plugin command; prompt hook still intercepted the manual skill before registry lookup. Exclude the exact skill in the shared consumption check (D15) and prove resume and failure behavior. |
| 2026-12-29 | H8 attempt 1: the recorded main id and writer nonce do not establish who requested handoff. Bind a fresh one-use nonce to the exact main PreToolUse call and file under the session lock; reject worker authorization and keep manual use when unverified (D16). |
| 2026-12-29 | H8 attempt 2: one-use authorization accepted an old prompt when transfer state was missing. Require a matching locked publication from the private writer (D18), prevent replacement while pending or stopped, and verify concurrency and restart. |
| 2026-12-29 | H9 attempt 1: Stop discarded the nonce and prepared cannot verify a claimed generation. Carry the claim to the deferred job and use a narrow locked core check (D19) before input. Keep delivery progress in a separate workspace record. |
| 2026-12-29 | H10 attempt 1: sent_clear alone does not verify expiry and owner. Check both under the workspace attempt lock and commit successor inside that boundary (D20), preserving the previous main identifier across callback order. |
| 2026-12-29 | completion review: 368f23755 |
