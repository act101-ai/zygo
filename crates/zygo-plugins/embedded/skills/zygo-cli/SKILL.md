---
name: zygo-cli
description: How to run the zygo commands that report and change this session. Use it when the user asks about the context window, compaction, savings, work items, marketplaces or plugins.
---

# zygo CLI

Never state or guess the context window. Run `zygo status` and report what it prints.

Run these in the shell. Each prints a short result; report it as it is.

- `zygo status` shows the session: agent, context window, compaction, guards and plugins. Run it before you say anything about limits.
- `zygo compact <tokens|on|off>` sets the compaction window for this session. Run it only when the user asks.
- `zygo usage` shows this session's savings. Add `--session` for the current session only, or `--since <time>` for a period.
- `zygo statusline` shows the status line settings and the source of each; `zygo statusline line1|drop|icons|line2|color|program …` changes one for this session, `… reset` removes it, and `--save` also writes user config. The status line has two lines: line 1 is the HUD; line 2 shows only when it has content. Run it only when the user asks.
- `zygo work [<id>|clear]` shows, sets or clears the current work item of the repository.
- `zygo plan` prints the plan lines: the progress of the work graph and the lead's report. `zygo plan report <text> [--program <p>] [--round <n>]` stores the report of this session, and `zygo plan clear` removes it.
- `zygo marketplace [list|add|update|remove ...]` manages plugin marketplaces. `add` and `update` can ask the user to approve plugin code; leave that to the user.
- `zygo plugins [list|enable|disable|approve <marketplace>:<plugin>]` lists plugins or changes which are selected. `zygo plugins approve` asks the user to approve code. Never run it with `--yes` for the user. Changes apply at the next launch.
- `/zygo:lead-edit reset` starts the lead edit count again from the present change. Only the user types it in the session; do not run `zygo lead-edit`, which zygo refuses.

If a command fails, show its message to the user.
