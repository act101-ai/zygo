# ML-4 — `zygo workspace` shows each member's name, and the live check LC_EN measures it

**Spec:** design.md §3.9; auto-enlistment design E§11 step 10, E§12, E§5.8 (`docs/specs/2026-11-30-auto-enlistment-design.md`); workspace mail design M§6 (`docs/specs/2026-11-22-workspace-mail-design.md`); workspaces design W§12
**Files:** `plugins/zygo-workspace/src/admin.rs`, `plugins/zygo-workspace/tests/status.rs` (new), `scripts/premises/live-mail.sh`, `fixtures/claude-code/mail/en1.txt`, `docs/premises.md`
**Consumes:** —
**Produces:** —
**Seams:** `zygo_workspace::admin::status(paths, cwd, zygo_workspace)` (the `zygo workspace` verb, `plugins/zygo-workspace/src/verb.rs:129-137`); `sh scripts/premises/live-mail.sh --en1`
**Acceptance:** `cargo test --manifest-path plugins/Cargo.toml -p zygo-workspace --test status` → all tests pass
**Premises:** LC_EN and EN1 live run (`sh scripts/premises/live-mail.sh --en1`, Linux with `unshare`, a logged-in Claude Code): all LC_EN and EN1 sub-checks pass → record the result in `fixtures/claude-code/mail/en1.txt` and `docs/premises.md`, and close `[phase5:21]`; a sub-check fails → record the failed line, keep `[phase5:21]` open with the result, and report it to the lead; cannot run (no Linux namespace, no login, no network to the model) → record "not run" with the reason, keep `[phase5:21]` open, and the node is done on its acceptance only.

`[phase5:21]`. The 2026-12-08 run failed 1 of 5. Cause 1: `live-mail.sh --en1` does not install the default plugin set. The script has no plugin build, sync or install step (no `build-plugins` or `plugins sync` in `scripts/premises/live-mail.sh`), and the `zygo workspace` verb is a plugin verb (`plugins/zygo-workspace/src/verb.rs:129-137`). Cause 2: the member line has no member name. `status` writes `<key> <kind> <state> <session>[ direct][ unread n]` (`plugins/zygo-workspace/src/admin.rs:452-466`) and never reads `MemberRecord::valid_name` (`plugins/zygo-workspace/src/state.rs:463-465`). The script records the name only as a note (`live-mail.sh:611-612`, `L.2n`).

Required: the line of each member that has a valid name holds that name. A member with no name, or a name that fails `valid_member_name`, shows no name. The other fields of the line keep their meaning. The `--en1` run installs the default plugin set before the first `zygo` launch of the run, inside its isolated namespace. The member name in the output of `zygo workspace` is a measured sub-check of LC_EN, not a note.
