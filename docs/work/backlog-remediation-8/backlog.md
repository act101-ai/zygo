# Backlog

Findings of backlog-remediation-8 that the program does not fix.

- The plugin zygo-workspace holds its own copy of the mail sync gate; fold it into zygo-mail. [plugins/zygo-workspace/src/hook.rs:698]
- The core wake (`wake`, `deferred_command`, `settle`, `after_send_with`, `Clocked`) has no production caller after M1; only tests/mail_wake.rs calls it, and the plugin wake is a second copy. Remove the core copy and its tests. [crates/zygo-workspace/src/mail/wake.rs:130]
- A fault in the background sync child prints one stderr line and exits 1; the old rule was exit 101 and no output (S§8.3), and its test was deleted. [crates/zygo/src/cmd/plugin_verbs.rs:224]
- `probe.idle` needs only the `probe` right: any plugin with it can ask whether any session is idle, and each call makes a status request to that session's proxy. [crates/zygo-plugin-host/src/imports/mod.rs:287]
- `pool_high_water` is public in every build (the P1 contract gated it on test-support); no test asserts that a fifth concurrent request waits for a free instance. [crates/zygo-plugin-host/src/host.rs:487]
- `concurrent = true` gives a pool for every point, not only stages; the check accepts the key on a plugin with no stage. [crates/zygo-plugin-host/src/host.rs:272]
- The L2 contract says 1.1 to 1.5 `ok`; the script records 1.4 and 1.5 as notes by design, and the fixture records zygo 0.9.5. [fixtures/claude-code/mail/en1.txt:1]
- Some §19 scenarios have no walk because the binary has no seam: #3, #5, #14 (crash seams), #16, #17 (push between push and prune), #18 (clock), #22 (gap, failed start), #13 at full size. [crates/zygo/tests/mail_sync_no_content.rs:1]
- The unused import `esc_lines` warns on each build. [crates/zygo/src/cmd/hook.rs:14]
