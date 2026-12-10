# zygo-restore backlog

- The `.zygo.toml` ignored-section warning does not list `[restore]` among the sections the repository file may set; eight test files pin the text. [crates/zygo-config/src/layers.rs:614]
- `record_agent_session` reads every restore record (`RestoreStore::list`) on each OpenCode request; a `set_agent_session_if_none` that reads one file would cut that. [crates/zygo-core/src/restore_record.rs]
- An OpenCode session whose model is outside `zygo/` calls no `session-start` hook, so its record gets no agent id and restores as a new session (D5). [crates/zygo-launch/src/client/opencode/opencode-plugin.js:295]
