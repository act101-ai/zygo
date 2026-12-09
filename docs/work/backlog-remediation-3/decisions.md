# Decisions

The decisions of the backlog-remediation-3 program: a batch from `docs/backlog.md`.

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-09 | The design and the graph as pushed: `design.md`, `graph.md` and `nodes/`. | author | The operator approves the graph at Gate 1. | proposed |
| D2 | 2026-12-09 | Scope: the 16 items of design.md §3 (A1-A10, B1-B3, C1-C3). | operator | The operator chose the set from the proposal of 2026-12-09. | approved 2026-12-09 "set approved." |
| D3 | 2026-12-09 | `scripts/test-check-premises.sh` is exempt from the 10 s per-test limit. `CLAUDE.md` records it, and the backlog line `[plugin-host:120]` is closed. | operator | It is the one test of the premise scripts as a whole; it runs in CI only when the inputs of the `premises` unit change. | approved 2026-12-09 "let's discuss check premises - that's a unique test that we can have an exception for." and "yes. also record the decision in the ledger and close the row." |
| D4 | 2026-12-09 | Close with no code change the lines UP-8 review L3 `[phase5:174]`, review fix `module_metrics.rs` (`metric_rows`) and review fix `query.rs` (`tool_call_stats_in`): the code fixes them (design.md §2). The delivery removes them. | author | The code check of 2026-12-09 at `aec19413`: `update_state.rs:93-101`, `module_metrics.rs:108-127`, `query.rs:221-230`. | proposed |
| D5 | 2026-12-09 | The plugin check refuses a style name that holds `·`, `(`, `)` or a control character. Such a plugin fails the check and is not delivered. | author | A style name is an identifier; escaping the row separators would change the row of every name for a case no real style has. | proposed |
| D6 | 2026-12-09 | A non-streaming Codex answer that ends in `response.failed` gives a 502 with the code `zygo_upstream_failed` and the upstream message. A completed answer with an empty `output` stays a 200 with an empty answer. | author | A failure is an upstream error, not a translation fault; an empty completed answer is valid upstream output. | proposed |
| D7 | 2026-12-09 | The team-token line of `zygo auth list` starts with `server token`, so a provider named `server` gives one `server` line. `server` stays a valid provider name. | author | Reserving the name would refuse configs that work today. | proposed |
| D8 | 2026-12-09 | Scope cuts: no `PRAGMA query_only` in `module_report`; the host `cgroup` keeps ignoring its `proc` argument; the `serve_cli` floor part stays in the backlog (design.md §2). | author | Production opens the usage store read-only; the `proc` rule is deliberate (review R5); the `serve_cli` tests are ignored for another cause. | proposed |
