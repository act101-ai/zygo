# Decisions

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-26 | The design and the graph as pushed | author | — | approved 2026-12-26 "yes" |
| D2 | 2026-12-26 | Remove the agent from active delivery on exit. Keep unread mail for that same session only. | operator | An agent may never return. A new agent with the same name must not get its mail. | approved 2026-12-26 "yes" |
| D3 | 2026-12-26 | Show the short agent name and workspace at session start. Keep the full identity and let --name <slug> set the agent name. The author chooses mail routing. | operator | Agents need to know their address before they send messages. | approved 2026-12-26 "yes to short form/start message, but you decide optimal routing strategy" |
| D4 | 2026-12-26 | Proxy --worktree when supported and provide the equivalent otherwise. Reuse existing Git worktrees in .worktrees and .claude/worktrees. Zygo creates in .worktrees. | operator | A second checkout would separate the agent from existing work. | approved 2026-12-26 "yes to worktree reuse if exist (have to look in .worktrees, .claude/worktrees, we should create in .worktrees)" |
| D5 | 2026-12-26 | Proxy --resume and accept an agent name as well as a client session identifier. | operator | The operator can resume the same agent by the name shown at start. | approved 2026-12-26 "yes" |
| D6 | 2026-12-26 | Implement inter-workspace mail and teach it in the command help. | operator | The mail command must deliver to the workspace it describes. | approved 2026-12-26 "zygo mail --help should instruct on inter-workspace mail, and inter-workspace mail should work" |
| D7 | 2026-12-26 | Keep the Zygo exit message visible after the automatic tmux window closes. | operator | The window closes before the operator can read the message. | approved 2026-12-26 "zygo exit message prints inside tmux so is not visible" |
| D8 | 2026-12-26 | For an unnamed worktree, generate <adjective>-<slug> from the agent slug. For example, zygo-cobra can get smiling-cobra. | operator | Keep the agent slug visible in the checkout name. | approved 2026-12-26 "if no worktree is named we can name it <adjective>-<slug> so if we have agent zygo-cobra, it might create worktree smiling-cobra" |
| D9 | 2026-12-26 | Choose generated worktree adjectives only from a list of positive, motivating words. | operator | Keep generated names encouraging. | approved 2026-12-26 "all positive and motivating descriptors of course" |
