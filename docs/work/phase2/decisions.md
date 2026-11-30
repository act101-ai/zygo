# Decisions

This file was extracted from `graph.md` when the graph was closed; it holds the operator decisions that the graph header recorded.
The full graph, the node files and the Log are in git history at commit `bf3726bda9a8454c27f1051d81a17de31b9798f4`.

| ID | Date | Decision | By | Reason | State |
|----|------|----------|----|--------|-------|
| OD-1 | 2026-11-21 | `docs/specs/2026-11-21-statusline-hud-design.md` (H§n), `docs/specs/2026-11-21-auto-update-design.md`, `docs/specs/2026-11-20-workspaces-design.md` (W§n), each approved by the operator 2026-11-21 | operator | — | approved 2026-11-21 recorded in the graph header |
| OD-2 | — | no per-node review rounds and no separate plan review (operator: no review loops, see Log line 109) | operator | — | approved (no date in the line) recorded in the graph header |
| OD-3 | 2026-11-23 | At completion, after merging origin/main (keep the operator's README.md edits), check README.md against the shipped phase 2 behaviour and the specs; fix mistakes and add missing user-facing information (operator, 2026-11-23) | operator | — | approved 2026-11-23 recorded in the graph header |
| OD-4 | 2026-11-21 | tmux-dependent tests run when tmux 3.2 or later is on `PATH` and skip with a printed reason otherwise; on Windows they are `cfg(unix)`-gated; no CI install step; gate helper in W3, used by later nodes — operator, 2026-11-21 | operator | — | approved 2026-11-21 recorded in the graph header |
