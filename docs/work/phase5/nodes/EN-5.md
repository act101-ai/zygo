# EN-5 — Mail to a direct member: the tool text, and the tests of the wake and the send report (E§11 step 7)

**Spec:** docs/specs/2026-11-30-auto-enlistment-design.md E§11 step 7, E§5.7 (the send report; the tool descriptions for a direct member); acceptance items 4 and 5 of E§13; roadmap row P5-40 (the part that pull request #324 did not build)
**Files:** `crates/zygo-mcp/src/tools/mail.rs`, `crates/zygo-mcp/tests/mail_tools.rs`, `crates/zygo-workspace/tests/mail_wake.rs`, `crates/zygo/tests/mail_cli.rs`
**Consumes:** —
**Produces:** —
**Acceptance:** `cargo test -p zygo-workspace -p zygo-mcp -p zygo --locked -- enlist_wake_ enlist_after_send_ enlist_mail_ enlist_cli_send_` → tests named `enlist_wake_…` or `enlist_after_send_…` run in `zygo-workspace`, tests named `enlist_mail_…` in `zygo-mcp` and tests named `enlist_cli_send_…` in `zygo` (0 tests of a group is a fail), and all pass; each test name of E§11 step 7 exists (7 names) and runs with no `--ignored`. The tests show: the descriptions of `mail_send`, `mail_read` and `mail_list` for a direct member end with `Do not poll in a loop.` (E§5.7; `main` has another text, and `enlist_mail_tool_text_of_a_direct_member_promises_no_wake` becomes the test of E§11 with the spec text); `mail_send` gives `"wake": "none"` for a direct member; `after_send` queues no retry; the CLI send line for a direct member and for a pane member
**Premises:** —

## Plan
