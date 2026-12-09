# Backlog

Found during backlog-remediation-2 and not fixed in it.

- Codex `auth.json` through a symbolic link: the lock files and the recovery file stay beside the link, not the target, so two accounts whose links share one target do not exclude each other. [crates/zygo-proxy/src/kind/codex.rs:61]
- The two `leaderless` tests assert `!p.exists()` on the `.pgid` record, but `subagent_stop` deletes the whole `bg/<agent>` folder, so that assertion proves nothing. [crates/zygo-hooks/tests/bg_tasks.rs:461]
