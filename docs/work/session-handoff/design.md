# Session handoff

Long conversations lose quality even when the lead delegates most work and compacts the history. Give the lead a fresh Claude Code conversation in the same pane. Keep the work, not the transcript. A person can request a handoff at any point. An autonomous session can request one after a chosen number of model calls.

## What crosses the boundary

The `handoff` skill in `act101-ai/skills` (D17) writes a prompt for the next lead. Use the plugin command `/act101-skills:handoff` (called `/handoff` here). The skill works without a turn threshold or tmux.

Write `handoff.md` privately in the zygo session directory, not in the checkout or a shared temporary directory. Replace the file only when the new prompt is complete. Include:

- The operator's goal, definition of done, constraints, permissions and decisions. Distinguish instructions from the previous lead's assumptions.
- The repository, branch, work in progress, changes to preserve, checks run and their results. Name checks not run. Point to durable evidence instead of copying tool output.
- Any outstanding duties, blockers, pending operator questions and the next concrete action. If the work uses a graph, name the program, skill and point of reentry. A main `SessionStart` with `source: clear` ends the current execution run. The successor must reenter the skill and check the saved state, not assume the run is still active.

Omit secrets and the transcript. The file conveys context, not new authority. A file alone never causes a clear. In manual use, report its path and the instructions to clear and resume. The operator can also give the prompt to a separate agent.

## When to hand off

The proposed `handoff` setting is `off` by default or a positive turn count. Follow the configuration scope rule in `CLAUDE.md` and the precedent of `compact`: team, user, repository, profile, loadout pane, `--handoff`, then `zygo handoff <count|off>` for the running session. The highest set value wins, including after resume. `zygo config check` rejects invalid values; launch warns once for a bad value and uses the next valid layer. Preserve the launch choice in the exit summary's resume command.

The proxy counts successful main-agent model calls in the current conversation. A response with several tool calls counts once. A failed attempt followed by a successful retry counts once. Exclude workers, helper requests, token counts and compaction. Do not assume an unclassified call came from the lead. Expose the count to hooks through session status. Start at zero for a fresh conversation; compaction does not reset the count. Keep usage totals for the whole zygo session separate.

At or above the threshold, the next main-agent tool hook adds a note: **Finish the current task, settle outstanding workers, start no new task, write the handoff and end the turn.** If the lead stops without preparing a handoff, the Stop hook gives one reminder so a final call without tools is covered. Do not force a loop or clear on the count alone.

## How the transfer works

1. **Ready.** The lead calls the `handoff` tool through the Model Context Protocol (MCP) after writing the file, then ends its turn. The tool checks that the file is complete and belongs to this handoff. Record the pending request against the current Claude conversation identifier in the zygo session directory. Repeating the call does not queue another clear.
2. **Clear.** Stop records the end of the lead's turn and schedules the send. After the hook returns, use the mail wake checks for idle activity and proxy requests. Recheck the conversation, workspace, pane ownership and workers before sending. Coordinate with mail delivery and workspace shutdown so they cannot interrupt the transfer. Use the existing pane: `tmux send-keys -l` with literal `/clear`, then a separate `Enter`. Never start nested tmux. When already in tmux, reuse the attached client and switch to the target if needed.
3. **Confirm.** Wait for the main `SessionStart` hook with `source: clear` and a different Claude conversation identifier. Keep the zygo session, pane and workspace identity. Use the existing restore update for the new identifier. Reset the conversation count independently of whether a handoff is pending. A compaction, worker start, ordinary startup or unrelated clear must not deliver an old handoff.
4. **Resume.** For the matching transfer, add the file path to the new conversation's startup context. After the hook returns and the pane is ready, submit a fixed prompt: `Read the zygo handoff file named at session start. Check the current state and continue the operator's work.` Never type file contents into tmux. Match the prompt submission in the new conversation to finish the transfer. Duplicate events must not send another prompt.

**If automation cannot proceed, preserve the prompt.** Idle activity does not prove the input line is empty. Use automatic input only in an opted-in autonomous Claude Code pane that zygo can identify and control. If the pane is missing, input is known to be occupied, or command delivery is uncertain, report the last confirmed step, the file path and the remaining manual action. Do not blindly repeat a send: the text may already be in the input line even if Enter failed. A manual clear with no pending handoff starts an ordinary conversation.

## Alternatives

- **Compaction or more delegation:** neither has restored quality in the reported sessions. Keep both available, but do not treat them as handoffs.
- **Restart the launcher:** this would work without tmux but would require a new child lifecycle and restore handling. A typed clear preserves the running process.
- **Send both lines together or after a fixed delay:** the old conversation can receive the resume prompt. A changed identifier proves that the clear took effect. Startup context alone does not submit a prompt.

## Acceptance

These are proposed checks for implementation, not results. **First prove the terminal behavior live.** The recorded checks in `docs/premises.md` show a new identifier after clear (PW2) and literal text submission to an idle pane (PM2). Neither shows that typing a slash command after Stop clears the conversation and starts the successor. If the live check fails, report the observed behavior before changing the method.

| Proposed scoped command | What must pass |
| --- | --- |
| `cargo test -p zygo-launch --test handoff_live -- --exact live_clear_and_resume_same_pane` | With real Claude Code and a mock provider, record Stop, typed `/clear`, main `SessionStart` with `source: clear` and a new identifier, then one resume prompt and a successor action based on the file. Verify the pane and server stay the same. Start both outside and inside tmux; inside, use the attached client, not a nested one. |
| `cargo test -p zygo-proxy --test handoff_turns` | Mixed lead, worker, helper, unknown and failed requests give the expected count across compaction and clear. |
| `cargo test -p zygo-config --test handoff_config` | Check defaults, precedence, invalid values, runtime overrides, resume and delivery of the effective threshold to the lead. |
| `cargo test -p zygo-plugins --test handoff_skill` | Check that the installed Zygo plugin has no competing skill or command. Check the skill and its writer contract in act101-ai/skills. |
| `cargo test -p zygo-mcp --test handoff` | An incomplete or stale file cannot arm the transfer. Duplicate calls for the same conversation produce a single pending request. |
| `cargo test -p zygo-hooks --test handoff` | Simulate threshold crossings, a stop without tools, active workers, mail and shutdown, wrong panes, partial sends and duplicate events. Verify the order of both sends and manual recovery without a second clear. |

## Compaction and provider outcomes

The reported symptoms for high-effort lead compactions through Codex with a long context are a silent wait of about 300 seconds, a nonstreaming retry, a faster HTTP 200 with zero usage, a local 503 and compaction again on resume. These are user reports, not proven causes. D10 records the final provider or transport outcome once, with bounded, redacted diagnostics and no request content or secrets. A valid zero-usage response and cancellation are not evidence of failure. Preserve the actual HTTP status, including 200 after headers. Classify adjustments separately. Test live and collected routes, including fallback and repeated terminal signals.

D11 caps effort at medium only for translated OpenAI and Codex compactions, without raising lower, disabled or absent effort. Preserve forced Codex fields. Test the final outgoing body, retries, collected replies, unsupported levels, ordinary traffic, unmarked requests and native routes. Do not add reasoning summaries.

## Stream liveness

D11 adds a ping every 15 seconds without visible output on successful translated Anthropic event streams. Visible output resets the deadline; upstream activity that produces no visible output does not. Test both live and collected routes, timer races, cancellation, terminal events and unchanged accounting. Do not send early 200 headers. The collected route receives no pings. A collected Codex retry still waits for completion before headers and can time out.

## Manual recovery

D12 documents recovery without editing history. Synthetic one-million-token usage can persist and cause compaction on resume; changing the threshold does not rewrite history. If responsive, save a private prompt and verify it before `/clear`. If blocked, preserve the original session, start a fresh session without resume and provide verified work context manually. Verify the workspace, outstanding duties and state before continuing. Do not require another successful call in the blocked session or depend on the handoff skill.

## Changes

D17 moves the handoff instructions to `act101-ai/skills` at `plugin/skills/handoff/SKILL.md`. The installed name is `/act101-skills:handoff`. Zygo keeps the private writer, runtime setting and transfer protocol. If the skill is absent, provide manual recovery steps.
