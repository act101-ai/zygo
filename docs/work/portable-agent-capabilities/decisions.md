# Decisions

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-20 | The design and the graph as pushed | author | — | proposed |
| D2 | 2026-12-20 | One portable capabilities program. Local-only launch is available for all supported clients, including the new Antigravity client; existing proxied clients keep proxy mode by default. | operator | Separate local tools and session delivery from the model request path without removing the existing mode. | approved 2026-12-20 "yes, all supported agents." |
| D3 | 2026-12-20 | Deliver release 1.3.0 by pushing tag v1.3.0 on the merged main commit; include the release instruction in the work graph. | operator | The operator wants the program to trigger the actual release, not stop at a branch or merge. | approved 2026-12-20 "the graph should include the instruction to deliver this with a v1.3.0 tag so it releases." |
| D4 | 2026-12-20 | Repository configuration selects plugins from configured marketplaces only; it cannot register marketplaces. Existing plugin approvals still apply. | operator | Deliver repository-specific skills without giving repository files the authority to add executable sources. | approved 2026-12-20 "selection only" |
| D5 | 2026-12-20 | Work sizing definitions are opt-in per repository with no default; zygo explicitly selects dumplings. Other projects can select dumplings or their own definition. | operator | Turn the shared dumpling convention into an intentional, documented choice without requiring estimates everywhere. | approved 2026-12-20 "yes" |
| D6 | 2026-12-20 | Resolve transport using locally available team and user configuration before contacting any server; a remote team response cannot select the transport for that start. | author | A remote selection would need a server contact even when the selected mode requires zero server contacts. Local team and profile choices remain supported. | proposed |
