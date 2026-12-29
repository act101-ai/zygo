---
name: handoff
description: Prepare a private manual handoff for the next lead.
disable-model-invocation: true
---

# Manual handoff

Preserve the work, not the conversation. This skill works without the zygo tools server, a turn count, or tmux. Do not clear the session or send keys.

Collect the current state from the operator's instructions and durable evidence. Do not include secrets or the transcript. Distinguish instructions and permissions from assumptions. Do not add authority. For each item with nothing to report, state that explicitly. Include evidence references rather than copied tool output. Separate checks that passed, failed, and were not run.

Send one UTF-8 JSON object on standard input to `zygo handoff-file`. Use these string fields: `goal`, `done`, `constraints`, `permissions`, `decisions`, `assumptions`, `repository`, `branch`, `changes`, `checks`, `duties`, `blockers`, `questions`, `next_action`, and `graph_reentry`. In `graph_reentry`, name the program, skill and reentry point when a work graph is in use. State that a clear ends the current execution run and that the successor must reenter the skill and verify saved state. If no graph is in use, say so.

The command derives the current main session identity and writes the complete file privately under `ZYGO_SESSION_DIR`; it returns JSON with `path`, `session_id`, and `nonce`. Do not supply an identity or nonce. If the session directory is missing or unsafe, or the command fails, report that the handoff could not be saved. Do not write to the checkout or a shared temporary path as a fallback.

On success, report the returned path. Tell the operator to verify the file, use `/clear` manually, read the file in the new conversation, verify the workspace, duties and saved state, then continue with the next action. Alternatively, the operator can give the file to a separate agent. Creating the file does not itself clear or resume a session.
