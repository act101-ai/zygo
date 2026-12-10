# Backlog

Findings of backlog-remediation-5 that the program does not fix. The delivery moves the open lines into `docs/backlog.md`.

- With no `[serve]` token, `zygo config check` passes a config file that repeats a built-in subscription entry or route; the server refuses it (`serve_faults_in` with or without a token) [crates/zygo-proxy/src/serve.rs:116]
- Unused import `esc_lines` gives a compiler warning [crates/zygo/src/cmd/hook.rs:14]
- F1: no test covers a link or FIFO at `verbs.log.lock` or `verbs.log.1`; a link at the lock path stops the roll for good with no message [crates/zygo-plugin-host/src/session.rs:65]
- F16: the zygo-mail Rights cell of PH§6.1 lacks `right config mail`, and `right inherit_env zygo tmux` and `right zygo_verbs mail` are not the approval words (`right exec <p> (full environment)`, `right exec zygo <verb>`); the zygo-workspace cell (`:106`) is not checked against its manifest [docs/specs/2026-12-03-plugin-host-design.md:108]
- F11: the new test sits between the `/// W§9.3 step 1, OP11` doc line and `NOT_IN_SAME`, so the line documents the test [crates/zygo/tests/slash_parity.rs:25]
- F7: the forget probe still draws the random `created` token in `Workspace::new` and then clears it; no reader is affected [crates/zygo-workspace/src/admin.rs:885]
- F10: `copy_part` is public only for a test; its "caller holds the store lock" rule is not enforced [crates/zygo-launch/src/plugin_host.rs:153]
- F3: the test does not run the `zygo config check` call site and has no case for a route equal to the built-in one [crates/zygo-config/tests/check_table.rs:220]
- F16: no case of `scripts/test-check-premises.sh` shows that a PQ2 row with result `facts recorded` now fails [scripts/check-premises.sh:383]
- F15: `nope[1m]@anthropic` (unknown base model) and `lead[1m][1m]` (no provider) still get the reorder hint [crates/zygo-proxy/src/resolve.rs:63]
- F6: the time-out compare in `admin.rs` is a prefix match on message text, because `SessionAnswer::Error` holds only a string [plugins/zygo-workspace/src/admin.rs:347]
- F8: the test treats a head entry as external when its `source` is a JSON object; no file states that rule [crates/zygo-config/tests/pin.rs:123]
