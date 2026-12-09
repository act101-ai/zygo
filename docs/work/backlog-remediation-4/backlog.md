# Backlog

- E1 (`crates/zygo/src/cmd/plugin_verbs.rs`, the `verbs.log` roll): no lock; two verbs started at the same time can both roll, and lose `verbs.log.1` or put lines in the wrong file. [backlog-remediation-4:E1]
- E1 (`crates/zygo-plugin-host/src/session.rs` `FileLog`): it copies the rules of `SessionDir::append_log` (`crates/zygo-core/src/session_dir.rs:120-135`); one shared helper would keep them in step. [backlog-remediation-4:E1]
- Plan (`crates/zygo-work/src/plan_report.rs:64`): the core copy of the `plan_status` program reason states only the bare-name rule, as the plugin copy did before E11. [backlog-remediation-4:plan]
- E7 (`crates/zygo-config/src/check.rs:349`, `server_token` row): `zygo config check` does not refuse a repeated built-in subscription entry or route with a `[serve]` token; only the server start and reload refuse it. [backlog-remediation-4:E7]
- Review M2 (`crates/zygo-mcp/src/server.rs:116`, `ToolCalls::record`): the `PLUGIN_TOOLS` row wins over the plugin label, so a third-party plugin tool named `compact` or `mail_send` is counted under the first-party module; use the row only when the label is the owning first-party plugin. [backlog-remediation-4:review]
- Review L4 (`crates/zygo/tests/workspace_session.rs:361`): the resume test sends `session.created` only to give the driver its `sessionID`; that event also activates the member and sends a prompt. Give the driver the context session id another way and keep the event list empty. [backlog-remediation-4:review]
- Review L6 (`crates/zygo/src/cmd/plugin_verbs.rs:121`): `verbs.log` rolls only when the plugins open; a long `zygo mcp` run outside a session can grow it far past 1 MiB. [backlog-remediation-4:review]
