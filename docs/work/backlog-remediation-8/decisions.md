# Decisions

The decisions of the backlog-remediation-8 program: the five Medium backlog items and the release of v0.9.7.

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-10 | The design and the graph as pushed: `design.md`, `graph.md` and `nodes/`. | author | The operator approves the design at the gate and the graph at Gate 1. | proposed |
| D2 | 2026-12-10 | Scope: the five Medium items of `docs/backlog.md` (PH-15 instance pool, PH-21 mail core remainder, PH-21 wake by exec, PH-22 mail scenario walks, phase11 LC_EN/EN1) and the release of v0.9.7. | operator | The operator picked the Medium list after the zygo-restore delivery. | approved 2026-12-10 "you're going to complete these 5 and release v0.9.7. write the specification" |
| D3 | 2026-12-10 | The live check LC_EN/EN1 runs a test-support build (the test-only marketplace `zygo-default-set`) in the network-less namespace; the release workflow refuses a binary that holds the seam name. | operator | Interview Question 1. A runtime seam would give first-party rights to any source. | approved 2026-12-10 "A" |
| D4 | 2026-12-10 | Instance pool: opt-in by the manifest key `concurrent = true`; at most 4 instances per plugin and session; every other plugin keeps one instance. | operator | Interview Question 2. A default pool would split the in-memory state of existing plugins. | approved 2026-12-10 "A" |
| D5 | 2026-12-10 | Mail moves fully into the plugin `zygo-mail`: the plugin owns the verb `zygo mail` (the core parser drops it), `watch`, the wake and the MCP tool texts; the core copies of the texts, the remote-address list and the sync gate are removed. | author | PH-21 names the duplicates as the defect; a thin core keeps them. | approved 2026-12-10 "yes" |
| D6 | 2026-12-10 | The wake's idle check is one new host call `probe.idle(session, timeout)` (a minor step of the host interface version), implemented by the host with the core idle rules that `zygo down` uses; the hidden verb `zygo mail wake` is removed. | author | One copy of the idle rules; a port into the plugin would make two that can drift. | approved 2026-12-10 "yes" |
| D7 | 2026-12-10 | The MCP server instance pool is out of scope; it gets a backlog line. | author | PH-15 covers the proxy stage only. | approved 2026-12-10 "yes" |
| D8 | 2026-12-10 | probe.idle returns idle, quiet (milliseconds left in the quiet window), busy or an error: the three answers of today's wake check, so the wake keeps its quiet-window wait. | author | The design text named only ready and busy; dropping quiet would change when the wake types keys (crates/zygo-workspace/src/mail/wake.rs:40-44). | proposed |
