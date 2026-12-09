# Backlog

Found during backlog-remediation-2 and not fixed in it.

- Codex `auth.json` through a symbolic link: the lock files and the recovery file stay beside the link, not the target, so two accounts whose links share one target do not exclude each other. [crates/zygo-proxy/src/kind/codex.rs:61]
- The two `leaderless` tests assert `!p.exists()` on the `.pgid` record, but `subagent_stop` deletes the whole `bg/<agent>` folder, so that assertion proves nothing. [crates/zygo-hooks/tests/bg_tasks.rs:461]
- Other `zygo hook` binary tests in `crates/zygo/tests/` that use a bare temp folder as `$HOME` may read a stray `/tmp/.git` as a broken repository; C1 fixed only `work_hook.rs` with `GIT_CEILING_DIRECTORIES`. [crates/zygo/tests/work_hook.rs:90]
- The 2026-12-08 row of the Changes table has 5 cells in a 3-column table. [docs/specs/2026-12-07-zygo-marketplace-design.md:397]
- The `BAD_PROGRAM` reason text still says "expected a program name" and does not name the path form `docs/<dir>/<program>`. [crates/zygo-core/src/statusline.rs:47]
- The plugin copy `program_value` of the program rule has no test of its own, and the `BAD_PROGRAM` refusal of `plan_status` lists only the bare-name rule. [plugins/zygo-work/src/plan_report.rs:36]
- A leaderless process group whose members all started more than 2 s after the mark line is not killed (D9, review finding 3); a stronger proof, such as a record written again when the Bash call ends, would kill it safely. [crates/zygo-hooks/src/bg.rs:419]
- The `collect` tests drive `Collector` directly; no test sends a non-streaming request to a `codex` provider through the proxy, so the 502 mapping and the rewritten headers are not tested. [crates/zygo-proxy/tests/responses_forward.rs:943]
- A `kind` that a kind-less upper `[provider.<name>]` table inherits is recorded as set by the upper layer, and a team layer adds it to `team_keys`. [crates/zygo-config/src/layers.rs:267]
- `reap` runs `ps -A` once per leaderless record, so the "bounded by `grace` plus `AFTER_KILL`" doc line no longer holds. [crates/zygo-hooks/src/bg.rs:455]
