# Backlog

- A1 (`set_session`, `crates/zygo/src/cmd/verbs.rs`, the `restore` path): with `--save`, a `redaction content` PATCH that the proxy refuses rolls the session overrides back, but the user config, now written first, stays written. [backlog-remediation-3:A1]
- C2 (`crates/zygo/tests/cli_surface.rs:345`, `:581`): `zygo hook workspace` and `hook session-start` run with a temp `HOME` and no `GIT_CEILING_DIRECTORIES`; the contract named only `:775`. [backlog-remediation-3:C2]
- C2 (`crates/zygo/tests/slash_parity.rs`): no test fails without the `GIT_CEILING_DIRECTORIES` fix, so the fix has no proof. [backlog-remediation-3:C2]
