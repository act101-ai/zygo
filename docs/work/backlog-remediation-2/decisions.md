# Decisions

The decisions of the backlog-remediation-2 program: a batch from `docs/backlog.md` and the path form of the status-line program pick.

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-09 | The design and the graph as pushed: `design.md`, `graph.md` and `nodes/`. | author | The operator approves the graph at Gate 1. | proposed |
| D2 | 2026-12-09 | Scope: the items of design.md §3, from the list of 17 items (25 🥟) plus the status-line program pick. | operator | The operator chose the list and added the pick. | approved 2026-12-08 "let's add this: The status-line program pick"; 2026-12-09 "yes" |
| D3 | 2026-12-08 | A status-line program pick takes the path form `docs/<dir>/<program>`, with the grammar of the run record. | operator | A name in two graph folders could be picked only in `docs/work`. | approved 2026-12-08 "A" |
| D4 | 2026-12-08 | The `program` of the `plan_status` report takes the path form too. | operator | Rule 1 (the report) wins over rule 2 (the pick), so a bare report would hide a path pick. | approved 2026-12-08 "yes" |
| D5 | 2026-12-09 | Drop A3, A4 and A5 from the batch: the code already fixes them (design.md §2). The delivery removes their backlog lines. | author | The code check of 2026-12-09 at 5fdba180, confirmed by the author at `layers.rs:333`, `publish-marketplace.sh:57-63` and `builtin.rs`. | proposed |
| D6 | 2026-12-09 | `zygo auth <provider> add` refuses a name equal to an existing account folder of that provider under ASCII case folding. | author | Two such folders are one folder on macOS and Windows file systems. | proposed |
| D7 | 2026-12-09 | Scope cut: the line 2 "open programs" warning does not change; it carries a count, not names. | author | Naming the path form would pass program names through `Outcome::Ambiguous` and the hook's `Selection`; the pick works without it. | proposed |
| D8 | 2026-12-09 | `zygo restore` is not in this program: it is a High line of `docs/backlog.md` for a program of its own. | operator | It needs a new durable session record and its own design. | approved 2026-12-09 "put it in the backlog as high" |
| D9 | 2026-12-09 | A process group whose leader is gone is killed only when a live member started no later than the `.pgid` record; else the record is removed and nothing is killed. | author | A group id in use cannot be used again while any member lives; with no such member the group may be another program's. | proposed |
| D10 | 2026-12-09 | The status path reads a provider key from the key store at most once in 60 seconds per key reference, and uses the last result between reads. Stage 5 reads as today. | author | Each status-line poll reads the OS key store today. 60 s bounds the delay of a key change in the status display. | proposed |
