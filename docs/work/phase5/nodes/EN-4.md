# EN-4 — A direct member in the hooks: the Stop block in each phase, the item 8 tails for each client, and the HUD phase

**Spec:** docs/specs/2026-11-30-auto-enlistment-design.md E§11 step 6, E§5.7 ("What the member is told"; the Stop block and the prompt line), E§5.8 (row "HUD"; the hook rows), E§9 (the rows of `zygo-hooks`), E§10; acceptance item 4 of E§13; roadmap row P5-40 (the part that pull request #324 did not build)
**Files:** `crates/zygo-hooks/src/workspace.rs`, `crates/zygo-hooks/src/mail.rs`, `crates/zygo-hooks/src/statusline/phase.rs`, `crates/zygo-hooks/tests/stop_block.rs`, `crates/zygo-hooks/tests/session_text.rs`, `crates/zygo-hooks/tests/statusline_phase.rs`, `crates/zygo-hooks/tests/workspace.rs`, `crates/zygo-hooks/tests/turn_end.rs`
**Consumes:** `EN1` (EN-2)
**Produces:** —
**Acceptance:** `cargo test -p zygo-hooks --locked enlist_` → at least 12 tests named `enlist_…` run (0 tests is a fail) and all pass; each test name of E§11 step 6 exists (12 names) and runs with no `--ignored`. The tests show these behaviors that `main` does not have: the Stop block for unread mail of a direct member in the phases `draining` and `stopping`; one item 8 tail for a Claude Code direct member and one for an OpenCode direct member, with the texts of E§5.7; no phase segment on the HUD for a marker with `direct`, with the member name and the mail segments shown
**Premises:** the EN1 record of EN-2: a Results row `verified` → the Claude Code tail is the text of E§5.7 with the sentence about `zygo mail watch --timeout 12h`; a Results row `failed`, or the row `EN1` of `docs/live-checks.md` with `not run:` → the Claude Code tail has no watch sentence (E§12), and `enlist_item_8_for_a_direct_claude_code_member` expects that text (E§11 step 10)

## Test logic edits

- renamed crates/zygo-hooks/tests/session_text.rs::enlist_item_8_of_a_direct_member_promises_no_wake -> enlist_item_8_for_a_direct_claude_code_member — the name of E§11 step 6; the Claude Code tail of E§5.7 (EN1 verified; lead decision D-b)

## Plan
