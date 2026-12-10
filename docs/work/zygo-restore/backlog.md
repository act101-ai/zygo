# zygo-restore backlog

- The `.zygo.toml` ignored-section warning does not list `[restore]` among the sections the repository file may set; eight test files pin the text. [crates/zygo-config/src/layers.rs:614]
- `record_agent_session` reads every restore record (`RestoreStore::list`) on each OpenCode request; a `set_agent_session_if_none` that reads one file would cut that. [crates/zygo-core/src/restore_record.rs]
- An OpenCode session whose model is outside `zygo/` calls no `session-start` hook, so its record gets no agent id and restores as a new session (D5). [crates/zygo-launch/src/client/opencode/opencode-plugin.js:295]
- `esc_lines` is an unused import (compiler warning); it predates this program (commit 19768f4a). [crates/zygo/src/cmd/hook.rs:14]
- Konsole `--new-tab` and gnome-terminal `--tab` calls made in fast order can open a window, not a tab, when the first instance is not up yet. [crates/zygo/src/cmd/restore/terminal.rs]
