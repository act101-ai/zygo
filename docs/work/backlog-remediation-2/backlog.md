# Backlog

Found during backlog-remediation-2 and not fixed in it.

- Codex `auth.json` through a symbolic link: the lock files and the recovery file stay beside the link, not the target, so two accounts whose links share one target do not exclude each other. [crates/zygo-proxy/src/kind/codex.rs:61]
- The two `leaderless` tests assert `!p.exists()` on the `.pgid` record, but `subagent_stop` deletes the whole `bg/<agent>` folder, so that assertion proves nothing. [crates/zygo-hooks/tests/bg_tasks.rs:461]
- Other `zygo hook` binary tests in `crates/zygo/tests/` that use a bare temp folder as `$HOME` may read a stray `/tmp/.git` as a broken repository; C1 fixed only `work_hook.rs` with `GIT_CEILING_DIRECTORIES`. [crates/zygo/tests/work_hook.rs:90]
- The 2026-12-08 row of the Changes table has 5 cells in a 3-column table. [docs/specs/2026-12-07-zygo-marketplace-design.md:397]
- The `BAD_PROGRAM` reason text still says "expected a program name" and does not name the path form `docs/<dir>/<program>`. [crates/zygo-core/src/statusline.rs:47]
- The plugin copy `program_value` of the program rule has no test of its own, and the `BAD_PROGRAM` refusal of `plan_status` lists only the bare-name rule. [plugins/zygo-work/src/plan_report.rs:36]
