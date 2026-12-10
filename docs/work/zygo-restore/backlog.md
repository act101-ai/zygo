# zygo-restore backlog

- The `.zygo.toml` ignored-section warning does not list `[restore]` among the sections the repository file may set; eight test files pin the text. [crates/zygo-config/src/layers.rs:614]
- `record_agent_session` reads every restore record (`RestoreStore::list`) on each OpenCode request; a `set_agent_session_if_none` that reads one file would cut that. [crates/zygo-core/src/restore_record.rs]
- An OpenCode session whose model is outside `zygo/` calls no `session-start` hook, so its record gets no agent id and restores as a new session (D5). [crates/zygo-launch/src/client/opencode/opencode-plugin.js:295]
- `esc_lines` is an unused import (compiler warning); it predates this program (commit 19768f4a). [crates/zygo/src/cmd/hook.rs:14]
- Konsole `--new-tab` and gnome-terminal `--tab` calls made in fast order can open a window, not a tab, when the first instance is not up yet. [crates/zygo/src/cmd/restore/terminal.rs]
- `ZYGO_RESTORE_OF` is not on the child-environment denylist, so the resumed agent inherits it; a nested launch would try to close an already closed record. [crates/zygo-launch/src/env.rs]
- No stub-launch test drives the launcher from `ZYGO_RESTORE_OF` to the close of the old record; unit tests cover `close_restored` only. [crates/zygo-launch/tests/stub_launch.rs]
- On macOS (no `XDG_RUNTIME_DIR`), restore uses tmux's default server; a later `zygo up` for a repository with no saved workspace can then hit `not_owned`. [crates/zygo-workspace/src/up.rs:1516]
- A user `--session-id X` in the recorded arguments is kept at resume, and Claude Code may refuse an id that already exists. [crates/zygo/src/cmd/restore/plan.rs]
- `zygo session find <folder>` finds a live session only through its restore record; a live session folder holds no working folder, so a live workspace pane does not match. [crates/zygo/src/cmd/session.rs]
