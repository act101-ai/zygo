# Decisions

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-26 | The design and the graph as pushed | author | — | proposed |
| D2 | 2026-12-26 | Remove the agent from active delivery on exit. Keep unread mail for that same session only. | operator | An agent may never return. A new agent with the same name must not get its mail. | approved 2026-12-26 "yes" |
| D3 | 2026-12-26 | Show the short agent name and workspace at session start. Keep the full identity and let --name <slug> set the agent name. The author chooses mail routing. | operator | Agents need to know their address before they send messages. | approved 2026-12-26 "yes to short form/start message, but you decide optimal routing strategy" |
