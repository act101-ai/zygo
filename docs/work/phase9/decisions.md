# Decisions

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| D1 | 2026-12-08 | The design and the graph as pushed | author | — | proposed |
| D2 | 2026-12-08 | J1: a hook role-guard or work of a plugin that is not first-party is dropped with one warning line; it is not a hard error. | author | Operator-approved author's call (list item 1); a hard error would let any plugin break each hook call. | proposed |
| D3 | 2026-12-08 | J1: a reply that starts with \n from the first-party zygo-work stays its fault path (one stderr line, exit 0, rule C6); J1 closes the override by any other plugin. | author | C6 (crates/zygo-core/src/hook.rs:88): a hook never breaks the agent; after J1 only zygo-work can send that reply. | proposed |
| D4 | 2026-12-08 | J5: on a system that is not unix, SessionView::load checks symlink_metadata and refuses a link; the 1 MiB cap applies on each system. | author | Operator-approved author's call (list item 5). | proposed |
| D5 | 2026-12-08 | J7: user_sets answers not set for each key under CREDENTIAL_SECTIONS and for server.token. The catalog half has no defect on main (catalog names no section; model is an array, which section_of refuses; provider key and account are serde skip): J7 adds regression tests for it. | author | Operator-approved author's call (list item 7); evidence schema.rs:21-22, :139-140, session.rs:186-188. | proposed |
| D6 | 2026-12-08 | Link-following reads split into J3 (drain.rs size cap; the link part is open_nofollow already, drain.rs:27) and J10 (loadout.rs:245 refuses a link; it reads no content, so no cap). 1 🥟 each; total 21 🥟. | author | Two crates need two Acceptance commands; node ids allow no letter suffix. | proposed |
