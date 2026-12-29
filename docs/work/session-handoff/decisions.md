# Decisions

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-28 | The design and the graph as pushed | author | — | proposed |
| D2 | 2026-12-28 | Provide a manual handoff skill and an automatic handoff for autonomous work. Write a prompt for the next agent to a private file in the zygo session directory. | operator | The operator reports that compaction and heavy use of subagents do not restore quality in a long conversation. | approved 2026-12-28 "only a hard handoff does." |
| D3 | 2026-12-28 | At a configurable model call count, ask the lead to finish the current task and write the handoff. Resume the same duties in a fresh conversation. | operator | The operator wants an autonomous session to pass work on without waiting for a human. | approved 2026-12-28 "one turn = one llm api call and everything it produces" |
| D4 | 2026-12-28 | Clear Claude Code in place by typing /clear in the existing pane. Prove the command and resume prompt live before building the automation. | operator | The operator chose a typed clear over a launcher restart. The existing live checks cover plain text input and the clear event separately. | approved 2026-12-28 "yes" |
| D5 | 2026-12-28 | Do not nest tmux. Reuse the current client when inside tmux and test that behavior. | operator | The operator requires a test from inside tmux as well as a handoff in the existing pane. | approved 2026-12-28 "if we're in a tmux session, we attach, not nest." |
| D6 | 2026-12-28 | Leave handoff off by default. A positive threshold counts successful lead calls only. Compaction keeps the count; a fresh conversation resets it. | author | Worker and helper calls have separate histories. This measures the conversation that needs replacement, at the cost of excluding unclassified traffic. | proposed |
| D7 | 2026-12-28 | If the lead stops after the threshold without a handoff, give one reminder at Stop. Do not block repeated stops or clear an unprepared conversation. | author | The final call may use no tools, so a tool hook alone can miss it. One extra turn costs a model call but avoids an endless loop. | proposed |
