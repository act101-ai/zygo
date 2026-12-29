# Decisions

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-28 | The design and the graph as pushed | author | — | proposed |
| D2 | 2026-12-28 | Provide a manual handoff skill and an automatic handoff for autonomous work. Write a prompt for the next agent to a private file in the zygo session directory. | operator | The operator reports that compaction and heavy use of subagents do not restore quality in a long conversation. | approved 2026-12-28 "only a hard handoff does." |
| D3 | 2026-12-28 | At a configurable model call count, ask the lead to finish the current task and write the handoff. Resume the same duties in a fresh conversation. | operator | The operator wants an autonomous session to pass work on without waiting for a human. | approved 2026-12-28 "one turn = one llm api call and everything it produces" |
