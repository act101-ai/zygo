# WS-1 — Pane line: `zygo ws run` says that the pane is now a shell of a workspace

**Spec:** docs/specs/2026-12-01-workspace-slice-design.md WS§6.1, WS§6.5 (hostile input 5), WS§9 (rows 1 and 3), WS§10 (second item), WS§12 (row "W§8.2 step 8, AU15, AU17"), WS-G1, WS-D1, WS-D2; acceptance items 1, 2, 3, 4, 17; roadmap row P5-42
**Files:** `crates/zygo/src/cmd/ws.rs`, `crates/zygo/src/cmd/member.rs`, `crates/zygo/tests/workspace_run.rs`, `crates/zygo/tests/workspace_member.rs`, `docs/specs/2026-11-20-workspaces-design.md`
**Consumes:** —
**Produces:** —
**Acceptance:** `cargo test -p zygo --locked` → zero failures in the crate; at least 4 tests named `pane_line_…` run (0 tests is a fail) and all pass: one or more for each of the items 1, 2, 3 and 4 of WS§13; the target `workspace_run` is in the same run and has zero failures with `au59_a_settings_argument_keeps_membership` changed as WS§9 row 3 says
**Premises:** —

## Plan
