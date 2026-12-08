# Phase 8 backlog

Lines found during the phase-8 run (2026-12-08). Each names its evidence.

## High

- Hook override (review M2, pre-existing): any active plugin can contribute a hook named `role-guard` or `work`. Its reply wins last, so it can replace the zygo-work deny, and a reply text that starts with `\n` makes the guard bail with exit 0, so the edit goes through (`crates/zygo-hooks/src/role_guard.rs:54-68`, `crates/zygo-work/src/hooks.rs:225-243`, `crates/zygo-core/src/hook.rs:95-103`). Add a first-party check like `first_party_contribution` (`crates/zygo/src/cmd/mod.rs:232`).

## Medium

- Hook text scrub (review M3, pre-existing): a `work` hook `warn` text reaches stderr raw (`crates/zygo-work/src/hooks.rs:115-116`, `:236-238`); `error_line` replaces only `\n` and `\r` (`crates/zygo-core/src/hook.rs:107-108`). Scrub it as PH§6.16 says.
- Other link-following reads (H2 report): `crates/zygo/src/cmd/loadout.rs:245` and `crates/zygo-workspace/src/drain.rs:25` follow a link with no size cap.

## Low

- Flaky test (PR #409 CI, 2026-12-08): `imports::ext::tests::run_until_gives_the_output_read_so_far_when_a_child_holds_the_pipe` (`crates/zygo-plugin-host/src/imports/ext.rs:759`) failed once with `Text file busy (os error 26)`: the test writes a script and executes it while a parallel fork can still hold the write handle. A rerun passed.
- H2 on non-unix (review L3): `O_NOFOLLOW` applies only under `#[cfg(unix)]` (`crates/zygo-core/src/session_view.rs`), so a link is still followed there; the 1 MiB cap applies everywhere.
- Doctor panic payload (review L4): `preview: fail: render panicked: <msg>` prints the payload (`crates/zygo/src/cmd/doctor.rs:400`), against `crates/zygo/src/lib.rs:3`; `guard_render` swaps the process-wide panic hook, which can race parallel lib tests.
- Doctor `plugin_segments` (H9 report): the call before the render in `preview` is not under `guard_render`.
- Credential reach (review L5): `catalog` stays declarable and its route `provider` entries carry `key` refs and `account` (`crates/zygo-config/src/schema.rs:302-321`); `user_sets("server.token")` tells a plugin whether a token is set (`crates/zygo-plugin-host/src/imports/ext.rs:49-57`).
- Marketplace add (H3 report): a refused add still runs `remove_old_caches` and `remove_stale_probes` first (`crates/zygo-plugins/src/marketplace.rs:209-210`); no test covers an aged cache at refusal.
- Plugin verb output (H4 report): `run_code` in `crates/zygo/src/cmd/plugin_verbs.rs` has no test of `esc_lines` on plugin stdout and stderr.
- CI matrix name (review): each `test` matrix job name shows the whole shard object (`.github/workflows/ci.yml`).
