# SL-8 — The status line preview in `zygo doctor`

**Spec:** status-line-design SL§6.5 ("Preview in `zygo doctor`": the two lines, the sample data, the settings in effect, the width, the icon set and the color mode of doctor's own terminal, the fault line outside a session), SL§10 (the sample data of the preview), SL§9 (the no-change set row P5-5: `crates/zygo/tests/usage_doctor.rs`, the prefix `preview: `); acceptance item 19; roadmap row P5-5
**Files:** `crates/zygo-hooks/src/statusline/preview.rs` (new), `crates/zygo-hooks/src/statusline/mod.rs`, `crates/zygo/src/cmd/doctor.rs`, `crates/zygo/tests/usage_doctor.rs`
**Consumes:** `render` (SL-3), `RenderEnv::from_env` (SL-6), `Settings` (SL-3), `Fault` (SL-3), `in_effect` (SL-7), `Settings::layout` (SL-5), `HudData.plan` (SL-10), `HudData.report` (SL-14), `LINE_2` (SL-1)
**Produces:** `zygo_hooks::statusline::preview::sample() -> HudData` (compiled in; each segment of line 1 that a layout can hold, and each segment of line 2, has content), `zygo_hooks::statusline::preview::lines(env: &RenderEnv, settings: &zygo_core::statusline::Settings) -> [String; 2]` (line 1 and line 2 of `render` for `sample()`), the doctor lines `preview: <line 1>` and `preview: <line 2>` directly after the icon line, the doctor line `statusline: <key> ignored: <reason>` (outside a session, one for each fault of user config, before the preview)
**Acceptance:** `cargo test --locked -p zygo-hooks -p zygo preview_` → zero failures, and tests named `preview_…` run (a missing one is a fail): the two `preview: ` lines with a custom `line1` and one changed color (item 19); with output that is not a terminal, and with `NO_COLOR`, the two lines hold no escape character; in a session, after an edit of user config, the preview follows `view.json` and `overrides.json`; outside a session, a fault in user config gives the `statusline: … ignored: …` line and the preview uses the default for that key; `line2 = false` gives the line `preview: ` for line 1 only; the doctor test that permits no escape character (`crates/zygo/tests/usage_doctor.rs:1016-1031`) passes with the prefix `preview: ` in its permitted lines
**Premises:** the doctor check registry of row P5-20 is done before this node (`order::DOCTOR` exists): yes → the preview is the doctor check `preview` of the module that FM§6.1 gives, at its place in `order::DOCTOR`, and the lines are the same; no → the node adds the lines in `report` after `icon_line` (`crates/zygo/src/cmd/doctor.rs:268`), and row P5-20 moves them. `line2` of the settings in effect is false: doctor prints one preview line. The executor cannot run `cargo test` → the default is that the node is not done.

## Plan
Parent: 90cc1e27635251ea94b78996638bee7eaacc339c

Plan: `SL-8-plan.md` (lead scratch folder), with D82. The Parent is `git merge-base HEAD phase-5` (D82), not the older commit that the plan names. Each plan risk R1-R10 is option A (D82 m): the sample marker is `suspended` and `stale` is false; `pub tty: bool` on `doctor::Env`; the 5 files outside the Files line join the node; no panic guard; C3 one time; the two red runs stay. The build folder is `target-SL-4` (D82 k).

Files outside the Files line (D82 a): `crates/zygo-core/src/module/statusline.rs` (the `Decl` of `preview`), `crates/zygo-core/src/module/order.rs` (`DOCTOR` with `preview` after `icons`), `crates/zygo-core/tests/module.rs`, `crates/zygo-core/tests/module_decl.rs`, `crates/zygo/tests/doctor_table.rs`. `run` of `doctor.rs` sets `tty` in the red step S3 already, because the `Env` literal of `run` does not compile without the field; the row stays absent until S4.

Red C2 differs from the plan in one test: `doctortable_rows_match_the_declared_doctor_checks` passed in the red run, because at S3 `order::DOCTOR` and `DOCTOR_CHECKS` both still lacked `preview` and so agreed. The other red result is as planned.

## Test logic edits

- literals crates/zygo-core/tests/module.rs: +"preview" x1 — FM§6.1: the module `statusline` declares the doctor check `preview` after `icons` (`module_statusline_owns_its_row`); D82 (a)
- literals crates/zygo-core/tests/module_decl.rs: +"preview" x1, -"preview comes with the row that builds it" x1 — FM§6.9: `order::DOCTOR` holds `preview` directly after `icons`, and the doctor check `preview` is of the module `statusline`; the assert that `preview` is absent goes with the row (P5-5); D82 (a)
- literals crates/zygo/tests/doctor_table.rs: +"preview" x1, +10 x1, -9 x1 — FM§6.9 "the first ten": `in_report` is true for ten rows with `preview` after `icons` (D57 c; backlog "FM-15 for SL-8"); D82 (a)
- literals crates/zygo/tests/usage_doctor.rs: +"" x1, +"1" x1, +"38;5;208" x2, +"NO_COLOR" x2, +"S1" x1, +"TERM" x4, +"ZYGO_SESSION_DIR" x1, +"[statusline]\nicons = \"fancy\"\n" x1, +"[statusline]\nline1 = [[\"model\"], [\"ctx\"]]\n[statusline.colors]\nmodel = \"208\"\n" x1, +"[statusline]\nline1 = [[\"tokens\"]]\nline2 = false\nicons = \"fancy\"\n" x1, +"[statusline]\nline2 = false\n" x1, +"ctx" x1, +"icons: " x2, +"line1" x1, +"model" x1, +"preview: " x3, +"preview: {l}" x1, +"repo policy: " x1, +"session" x1, +"statusline: " x1, +"statusline: icons ignored: expected auto, nerd or plain" x1, +"xterm-256color" x4, +"{config}: {l:?}" x1, +"{l:?}" x8, +"{out}" x2, +"{vars:?} {tty}: {l:?}" x1, +"{want:?}" x2, +"{}" x1, +'\u{1b}' x2, +0 x3, +1 x5, +2 x4, +3 x2, +4 x1, +r#"{"statusline":{"colors":{"model":"208"}}}"# x1 — SL§6.5, SL§13 item 19: five new `preview_doctor_` tests and their helpers; the prefix `preview: ` in the permitted lines of `doctor_plugins_echoed_fields_are_escaped` (SL§9 row P5-5); D82 (f)

## Test runs

`$E` = `TMPDIR=/home/kagemartin/.cache/zygo-test-tmp CARGO_TARGET_DIR=/home/kagemartin/.cache/zygo-test-tmp/target-SL-4` (D82 k). Each run is `time $E cargo test …`, one time, in the foreground. Wall time is the shell `time` total and includes the build. Test time is the `finished in` of the harness; the harness gives no time for each test, so the longest single test is at most the test time of its target. No single test is over 10 s.

| Run | Command | Counts | Test time | Wall time | Longest single test |
|---|---|---|---|---|---|
| Red C1 | `$E cargo test --locked -p zygo-hooks --lib -- preview_ statusline::tests::` | 2 passed, 4 failed (the 4 `preview_` tests; `preview_sample_gives_each_segment_content`: `trimmed` has no content in the empty sample) | 0.09 s | 22.3 s | at most 0.09 s |
| C1 | same | 6 passed (4 `preview_`, 2 `statusline::tests`) | 0.13 s | 3.7 s | at most 0.13 s |
| Red C2 | `$E cargo test --locked --no-fail-fast -p zygo --test usage_doctor --test doctor_table --test definition_hooks -- preview_ doctortable_ p2_no_hook_verb_or_mcp_source_names_the_definition_read` | 1 passed; 9 passed, 1 failed (`doctortable_in_report_is_each_row_but_workspace_files_and_mail_twin`); 5 failed (the 5 `preview_doctor_` tests: no `preview: ` line) | 0.65 s + 1.05 s + 0.32 s | 2:24.5 | at most 1.05 s |
| C2 | same | 1 + 10 + 5 passed | 0.11 s + 0.08 s + 0.09 s | 8.5 s | at most 0.11 s |
| C4 | `$E cargo test --locked --no-fail-fast -p zygo-core --test module --test module_decl --test client_boundary --test module_boundary` | 28 + 19 + 15 + 19 = 81 passed | 0.80 s + 0.00 s + 0.74 s + 0.00 s | 5.5 s | at most 0.80 s |
| C5 | `$E cargo test --locked -p zygo --lib cmd::doctor::` | 1 passed | 0.00 s | 6.4 s | 0.00 s |
| C3 | `$E cargo test --locked -p zygo --test usage_doctor doctor_plugins_echoed_fields_are_escaped -- --ignored --exact` | 1 passed | 0.81 s | 1.0 s | 0.81 s |
| fmt | `cargo fmt --all --check` | exit 1: one diff, the place of `use serde_json::json;` in `usage_doctor.rs`; fixed by hand edit as the diff showed; not run again | — | — | — |
