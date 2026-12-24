# Decisions

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-23 | The design and the graph as pushed | author | — | proposed |
| D2 | 2026-12-23 | Interactive zygo claude, zygo agy, and zygo opencode launches outside tmux auto-wrap into tmux by default on Unix so sessions survive terminal closes and crashes, reversing W§14 and E AU3. | operator | Session survival across terminal closes and compositor crashes is the primary goal of auto-enlistment. | approved 2026-12-23 "auto-enlistment in tmux was exactly my request on 11-30. workspace membership without tmux meant nothing until we added mail. this needs a fix. the whole point was so that my sessions would be safe. that was literally the #1 reason for this tool" |
| D3 | 2026-12-23 | Multiple terminals in the same repository share one zygo-<name> workspace tmux session as pane members, each attaching through an ephemeral grouped view session (destroy-unattached on) pointed at its own window. | operator | Independent per-tab views without fighting over focus or terminal size, while keeping one workspace session per repository. | approved 2026-12-23 "A" |
| D4 | 2026-12-23 | Auto-wrapped sessions use tmux's default server unless the workspace has a saved tmux_socket or configured systemd slice. | operator | Matches zygo up without a slice so plain tmux ls and tmux attach see sessions directly. | approved 2026-12-23 "A" |
