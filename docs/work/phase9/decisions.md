# Decisions

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-08 | The design and the graph as pushed | author | — | proposed |
| D2 | 2026-12-08 | J1: a hook role-guard or work of a plugin that is not first-party is dropped with one warning line; it is not a hard error. | author | Operator-approved author's call (list item 1); a hard error would let any plugin break each hook call. | proposed |
| D3 | 2026-12-08 | J1: a reply that starts with \n from the first-party zygo-work stays its fault path (one stderr line, exit 0, rule C6); J1 closes the override by any other plugin. | author | C6 (crates/zygo-core/src/hook.rs:88): a hook never breaks the agent; after J1 only zygo-work can send that reply. | proposed |
| D4 | 2026-12-08 | J5: on a system that is not unix, SessionView::load checks symlink_metadata and refuses a link; the 1 MiB cap applies on each system. | author | Operator-approved author's call (list item 5). | proposed |
