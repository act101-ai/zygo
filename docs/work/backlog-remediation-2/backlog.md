# Backlog

Found during backlog-remediation-2 and not fixed in it.

- Codex `auth.json` through a symbolic link: the lock files and the recovery file stay beside the link, not the target, so two accounts whose links share one target do not exclude each other. [crates/zygo-proxy/src/kind/codex.rs:61]
