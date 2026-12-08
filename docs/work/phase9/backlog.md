# Phase 9 backlog

Lines found during the phase-9 run (2026-12-08). Each names its evidence.

## High

- Workspace hook override: the `workspace` hook takes any plugin's reply, and a reply that starts with `\n` stops it (`crates/zygo/src/cmd/hook.rs:140`, `:157-159`): the M2 pattern that J1 closed for `role-guard` and `work`.

## Medium

- `CREDENTIAL_SECTIONS` names `marketplace` (`crates/zygo-plugin-host/src/manifest.rs:81`), but the config key is `marketplaces`, a list (`crates/zygo-config/src/schema.rs:43`): the entry guards no real section (J7 report).
- Dropped-hook lines (J1) reach the sink unscrubbed in `run_in` (`crates/zygo-work/src/hooks.rs`), and each hook call repeats them (J1, J2 reports).

- Hard-linked planning path in the live guard (review fix A): the wasm `zygo-work` guard cannot read a link count, because `probe.stat` gives `kind`, `uid`, `mode`, `dev` and `ino` only (`crates/zygo-plugin-host/wit/host.wit:195-201`), so a planning path hard-linked to a counted file is still exempt there; the core copy refuses it (`sole_link`, `crates/zygo-work/src/lead_edit.rs`). Needs a link-count field in the WIT record.

## Low

- Per-call panic-hook swap, the race J6 removed from doctor, is still in `crates/zygo-core/src/hook.rs:91-94` and `crates/zygo/src/cmd/mail.rs:627` (J6 report).
- ETXTBSY helper pattern (J4) is still in `crates/zygo-plugin-host/tests/rights.rs:271-277` (J4 report).
- Plugin format drift: `cargo fmt --manifest-path plugins/Cargo.toml --all --check` fails on `plugins/zygo-hud/src/lib.rs` (quota code) and `plugins/zygo-work/tests/tool.rs`; CI checks only the main workspace (J11 report).
- `NotebookEdit` of a planning path still gets "this tool has no measure": step 6 runs before step 9a (`crates/zygo-work/src/lead_edit.rs`, J13 report).
- `marketplace add`: no test covers the cleanup at the changed-built-in-source refusal (`crates/zygo-plugins/src/marketplace.rs`, J8 report).
- Possible flaky test: `outside_a_repository_is_permitted_with_no_limit` (`crates/zygo-hooks/tests/lead_edit.rs:313`) failed once under machine load and passed alone (review fix A report).
