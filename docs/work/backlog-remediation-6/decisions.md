# Decisions

The decisions of the backlog-remediation-6 program: a fourth batch from `docs/backlog.md`, wave 2 on the branch `backlog-remediation-5`.

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-09 | The design and the graph as pushed: `design.md`, `graph.md` and `nodes/`. | author | The operator approves the graph at Gate 1. The plan is committed on `backlog-remediation-5` and not pushed (D3; backlog-remediation-5 D11). | proposed |
| D2 | 2026-12-09 | Scope: the 11 items of design.md §3 (G1-G11), 26 🥟, from docs/backlog.md L18, L20, L21, L22, L27, L31, L32, L33, L34, L37 and L38. | operator | The operator said "YES" on 2026-12-09 to the 11-item wave-2 pick of 26 🥟. | approved 2026-12-09 "YES (2026-12-09, to the 11-item wave-2 pick)" |
| D3 | 2026-12-09 | No push of backlog-remediation-5 until every wave is done, all tests pass and the branch review is complete. Each work-graph command runs with --no-push. | operator | backlog-remediation-5 D11: "you don't need to push until everything is done, all tests passing, and branch review complete"; 2026-12-09: "I TOLD YOU WE ARE RUNNING MULTIPLE WAVES". | approved 2026-12-09 "you don't need to push until everything is done, all tests passing, and branch review complete (2026-12-09, backlog-remediation-5 D11); I TOLD YOU WE ARE RUNNING MULTIPLE WAVES (2026-12-09)" |
| D4 | 2026-12-09 | G2 (L20): zygo loadout show and zygo config show print the loadout slice through shown_field; a slice value with a secret word prints <value not shown>. | author | A slice is free text that can hold a key; the other loadout text fields already pass the scrub (loadout.rs:330-362). A user who reads a slice back sees the hidden form. | proposed |
