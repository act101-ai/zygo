# Backlog

- E1 (`crates/zygo/src/cmd/plugin_verbs.rs`, the `verbs.log` roll): no lock; two verbs started at the same time can both roll, and lose `verbs.log.1` or put lines in the wrong file. [backlog-remediation-4:E1]
- E1 (`crates/zygo-plugin-host/src/session.rs` `FileLog`): it copies the rules of `SessionDir::append_log` (`crates/zygo-core/src/session_dir.rs:120-135`); one shared helper would keep them in step. [backlog-remediation-4:E1]
- Plan (`crates/zygo-work/src/plan_report.rs:64`): the core copy of the `plan_status` program reason states only the bare-name rule, as the plugin copy did before E11. [backlog-remediation-4:plan]
- E7 (`crates/zygo-config/src/check.rs:349`, `server_token` row): `zygo config check` does not refuse a repeated built-in subscription entry or route with a `[serve]` token; only the server start and reload refuse it. [backlog-remediation-4:E7]
