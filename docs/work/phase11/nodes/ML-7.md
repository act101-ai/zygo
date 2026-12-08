# ML-7 — The no-mail-content walks of S§19 #24 run again against the plugin sync

**Spec:** design.md §3.9; mail sync design S-C2, S§6.5, S§19 #24 (`docs/specs/2026-11-24-mail-sync-design.md:619`)
**Files:** `crates/zygo/tests/mail_sync_no_content.rs`, `docs/specs/2026-11-24-mail-sync-design.md`
**Consumes:** —
**Produces:** —
**Seams:** the real `zygo` binary (`zygo mail sync`, `zygo doctor`, `zygo ws forget`, `zygo config check`, `zygo hook trim`) with the built default set, on `file://` remotes; the scanners of `mail_sync_no_content.rs`
**Acceptance:** `cargo test -p zygo --test mail_sync_no_content` → all tests pass, each test in 10 s or less
**Premises:** run time of the walks: each walk runs in 10 s or less → keep one test per walk; a walk takes longer → split it into tests of 10 s or less, each with its own scan; a step of a walk needs an in-process seam that the plugin does not give (S-C9 `run_with_deadline`, the crash points of #14) → drive that step through the plugin test host in `plugins/zygo-mail/tests/` instead, and record the move in the spec text.

`[plugin-host:92]`, part 2 (the walks). Before `1d358bc3`, `crates/zygo/tests/mail_sync_no_content.rs` held four walk tests: `no_mail_content_after_the_scenarios` (:1843), `no_mail_content_after_the_branch_scenarios` (:2388), `no_mail_content_after_the_import_and_prune_scenarios` (:2577) and `no_mail_content_after_the_hook_wake_and_text_scenarios` (:2853). They drove the sync in process through seams of the removed crate. Now the file holds only `scanners_find_a_planted_marker` (`crates/zygo/tests/mail_sync_no_content.rs:703`), and its header says the walks were removed (`:1-4`). The spec still says the walks run (`docs/specs/2026-11-24-mail-sync-design.md:619`, S§19 #24). So no test proves S-C2 after the scenarios.

Required: after the scenarios that S§19 #24 lists, the scan finds no subject, body, address, host name or member name in the places S-C2 names, as the old walks proved. Each walk fails when a scanner cannot read a file it must read. Where a scenario cannot run through the binary or the plugin test host, the spec text of S§19 #24 says so and names the test that covers it instead.
