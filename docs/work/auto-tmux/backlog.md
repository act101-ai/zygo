# Backlog: auto-tmux

- medium: `--continue` and the resume picker give a new name, not the earlier one: the session text and the status line get the name before the first hook records the agent session id [crates/zygo-hooks/src/workspace.rs:565]
- low: after a crash of the launcher, the environment file of a launch (mode 0600) can stay until the next wrapped launch [crates/zygo/src/cmd/auto_tmux.rs]
- low: a folder name that ends with `;` makes the wrapped launch fall back with a tmux error that does not name the cause; `up` has `check_separators` [crates/zygo/src/cmd/auto_tmux.rs]
- low: a wrapped launch takes no `op.lock`, so one at the same moment as `zygo up` can leave the phase `building` until the next repair [crates/zygo/src/cmd/auto_tmux.rs]
- low: when the release of the environment file fails, the workspace stays `up` with a window that ends itself [crates/zygo/src/cmd/auto_tmux.rs]
- low: with a team server, each launch reads the team config one more time before the tmux decision [crates/zygo/src/cmd/auto_tmux.rs]
- low: the lock of a folder session is taken with no time limit [crates/zygo/src/cmd/auto_tmux.rs]
- low: `plugin_parity` compares text, not behaviour, for the grouped-session code [crates/zygo-workspace/tests/plugin_parity.rs]
- low: `zygo up` prints "restored the saved layout of loadout " with no name for a workspace that a wrapped launch made [crates/zygo-workspace/src/up.rs]
- low: repair kills the whole tmux session group, also a session that the user put in the group [crates/zygo-workspace/src/repair.rs:180]
- low: `zygo restore` of a named session has no test of its own; tmux 3.2, the minimum version, is not tested for grouped views [crates/zygo/src/cmd/restore/mod.rs]
- low: three ignored tests fail: two because login mode does not work in Claude Code's bare mode, one on a bad `--agents` value [crates/zygo/tests/workspace_member.rs:579]
