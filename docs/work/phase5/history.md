# Phase 5 Work Graph — History

Closed node rows and Log entries moved from graph.md, verbatim. Append-only.

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| LQ-1 | Lead edit base: `lead-edit-base.json`, and the guard takes the base from the count | — | DONE | judgment | P5-41; #337, 1dc64877; Acceptance 4 and 10 `lead_base_` tests passed, 0 failed |
| EN-1 | Enlistment base: `Store::live_direct`, the sweep as a function, the tests of E§11 steps 1 to 3 | — | DONE | implementation | P5-40; #339, f98131ed; Acceptance 3, 23 and 4 `enlist_` tests passed, 0 failed |
| WS-1 | Pane line: `zygo ws run` says that the pane is now a shell of a workspace | — | DONE | implementation | P5-42; #338, dfb7e487; `cargo test -p zygo --locked` 0 failed, 6 `pane_line_` tests |

## Log

| Date | Event |
|------|-------|
