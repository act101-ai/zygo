# UP-8 — The client update notice and the ungraded notice on each surface; A-22.2 and A-22.3 graded

**Spec:** docs/specs/2026-11-25-client-model-design.md K§6.5.4 ("Notice"; "Ungraded notice, with no network"), K§6.5.5 (the columns "client update (flag on)" and "ungraded"; the rule for two pending updates), K§6.2.2 (A-22.2, A-22.3), K§9 (P4-11: `status.rs`, `doctor.rs`, statusline: the client and ungraded lines); acceptance items 48 (the notice on the HUD and in `zygo status`), 49, 51, 52 (A-22.2 cites the PU row) of K§11; docs/specs/2026-11-30-status-line-design.md SL§12 row "K§6.5.5"; roadmap row P5-32, with the Codex parts left out (roadmap "Deferred")
**Files:** `crates/zygo-hooks/src/statusline/data.rs`, `crates/zygo-hooks/src/statusline/render.rs`, `crates/zygo-hooks/src/statusline/width.rs`, `crates/zygo-hooks/tests/statusline_render.rs`, `crates/zygo/src/cmd/status.rs`, `crates/zygo/src/cmd/doctor.rs`, `crates/zygo-launch/src/launcher.rs`, `crates/zygo-launch/tests/launcher.rs`, `crates/zygo/tests/update.rs`, `docs/conformance/claude-code.toml`, `docs/conformance/opencode.toml`, `docs/conformance.md`, `docs/conformance.json`
**Consumes:** `ClientSpec.announces_own_updates` (UP-7), `ClientSpec.release_source` (UP-7), `announce_client_updates` (UP-7), `read_client` (UP-1), `SessionView.agent_version` (UP-3), `update` (UP-3), `update_line` (UP-4), `exit_update_line` (UP-4), `A22` (UP-4), `PU1` (UP-5), `PU2` (UP-6), `update` (SL-1), `newer` (UP-1)
**Produces:** —
**Acceptance:** `cargo test -p zygo-hooks -p zygo -p zygo-launch -p zygo-core --locked -- client_update_ ungraded_ exit_client_line_ conformance_tree` → tests named `client_update_…` run in `zygo-hooks` and in `zygo`, tests named `ungraded_…` in `zygo`, tests named `exit_client_line_…` in `zygo-launch`, and `conformance_tree` in `zygo-core` (0 tests of a group is a fail), and all pass: item 48 (the HUD and `zygo status` show `<client> <new> available (zygo graded <pinned>)` with the flag on, and nothing with the flag off); item 49 (a zygo update and a client update both pending); item 51 (`<client> <running> ungraded` from a session view with a client version newer than the pin, with no request to the fixture server); the exit line `<client> <new> is available (zygo graded <pinned>)` when stderr is a TTY; each value is escaped; `conformance_tree` passes with A-22.2 and A-22.3 graded in the two grade files, and A-22.2 cites the PU row of its client (item 52)
**Premises:** the style `verbose` of the HUD (SL§12 row "K§6.5.5"): the graph order puts this node after SL-15 (lead decision D9, 2026-12-01), so the style does not exist (SL-2 removed it) → the HUD shows `update <new>` when a zygo update is pending, else the client notice, the ungraded notice is in `zygo status` and `zygo doctor` only, and items 49 and 51 test that; no verbose form of K§6.5.5 is built. The segment registry of SL-1 holds the entry `update` (the declared line 1 id `update` of the module `base`, in the Produces line of SL-1): the client notice is the text of that entry when no zygo update is pending, and the node adds no entry. The PU records, for each client: a Results row (`verified` or `failed`) → A-22.2 is `met` and cites the row, and A-22.3 is `met` when exactly one party gives the notice (the client with the fact `true`; zygo with the flag on and a release source); the row `PU<n>` of `docs/live-checks.md` with `not run:` → A-22.2 and A-22.3 of that client are `not-met` with that reason. Each version compare of this node (a client `latest` against the running client version; the running client version against the pin) is `newer` of UP-1, which each surface gets as UP-3 and UP-4 pass it; no crate gets a new dependency

## Plan

Parent: a7a0cde9b4fa4bee0519ba97419d79fefa5f8d5f
Plan: `UP-8-plan.md` (steps S0-S13, test code §2a, data §2b, commands C1-C16, revert proofs RP1-RP9); decision D91.

Deviations from the plan text:
- `exit_client_notice` (`crates/zygo-launch/src/launcher.rs`): the plan code read the state before it checked the client version (`exit_client_line(client.spec, &state(), client.running.as_deref()?, &newer)` evaluates `state()` first), so the case "no client version" read the state once and the plan's lib test failed at "a closed gate reads no state". The code now takes `running` before the gate check: `let (newer, running) = (newer?, client.running.as_deref()?);`. The test is as the plan wrote it.
- S10: `cargo fmt --all --check` ran one time and gave 2 layout diffs (the `update` worker closure in `data.rs`, the `render::{…}` import of `statusline_render.rs`); both are fixed by hand to the exact text of the check output; the check did not run again.
- S11: no second run of the Acceptance commands (the brief: each command one time). C3, C4, C6, C7, C11, C12, C13, C14 green and C16 ran on the code of the commit; after them only the two layout fixes of S10 changed code.

## Test runs

All with `env -u ZYGO_SESSION_DIR -u ZYGO_AGENT -u ZYGO_WORK TMPDIR=/home/kagemartin/.cache/zygo-test-tmp CARGO_TARGET_DIR=<phase-5>/target` and `--manifest-path <UP-8>/Cargo.toml --locked`, one at a time. Wall time (`time`) includes the build. The stable harness gives no time for each test; "test time" is the target time that libtest prints.

| Step | Command | Result | Test time | Wall |
|---|---|---|---|---|
| C1 | `-p zygo-core --test core_basics session_view_` | 7 passed, 2 ignored | 0.02 s | 2.6 s |
| C2 | `-p zygo-core --test update_state` | 14 passed | 0.02 s | 0.5 s |
| C3 (red) | `-p zygo-hooks --test statusline_render -- client_update_ update_segment_ segreg_` | no compile (as expected): no `ClientUpdate` in `statusline::render`; `HudData` has no field `client_update` | - | 19.5 s |
| C4 (red) | `-p zygo-hooks --test statusline_data -- client_update_ update_segment_data_` | no compile (as expected): no `ClientUpdate`; no field `client_update` | - | 1.3 s |
| C7 (red) | `-p zygo --test update -- client_update_line_ ungraded_line_ update_line_` | no compile (as expected): no `client_update_line`, `ungraded_line` in `cmd::status` | - | 22.7 s |
| C11 (red) | `-p zygo-launch --lib -- exit_client_line_ exit_update_line_` | no compile (as expected): no `exit_client_notice`, `ClientExit` | - | 20.5 s |
| C12 (red) | `-p zygo-launch --test launcher -- exit_client_line_ client_update_ exit_update_line_ slverb_` | no compile (as expected): no `exit_client_line` | - | 2.3 s |
| C13 (red) | `-p zygo-core --test conformance check_update_notice_grades_cite_the_pu_row_of_their_client` | 1 failed (as expected): `claude-code: A-22.2`, `NotMet` against `Met` | 0.75 s | 4.0 s |
| C3 | as above | 11 passed (4 new `client_update_segment_`, 5 `update_segment_`, 2 `segreg_`; the plan said 3 `segreg_`) | 0.00 s | 5.5 s |
| C4 | as above | 10 passed (4 new, 6 old) | 0.08 s | 1.8 s |
| C5 | `-p zygo-hooks --lib -- statusline::data statusline::render statusline::preview` | 23 passed | 0.02 s | 2.4 s |
| C6 | `-p zygo --lib -- cmd::status:: cmd::doctor::` | 21 passed | 0.34 s | 12.1 s |
| C7 | as above | 8 passed (5 new, 3 old) | 0.00 s | 1.9 s |
| C8 | `-p zygo --test statusline_cmd update_segment_` | 0 passed, 1 ignored: the one match `update_segment_hook_uses_the_semver_compare` is a timing test (`#[ignore]`); not run | 0.00 s | 1.1 s |
| C9 | `-p zygo --test doctor_table doctortable_run_prints_the_lines_of_all_checks` | 1 passed | 0.07 s | 1.3 s |
| C10 | `-p zygo --test plan_cmd -- planlines_status oc2_planstatus_status` | 9 passed | 0.19 s | 1.5 s |
| C11 | as above | 2 passed, 1 failed: `exit_client_line_only_with_the_flag_on_a_tty_after_a_spawn`, "a closed gate reads no state" (2 reads, not 1); the code fix of "Deviations" | 0.00 s | 6.6 s |
| C11 (after the fix) | as above | 3 passed | 0.00 s | 1.9 s |
| C12 | as above | 9 passed, 1 ignored (`exit_update_line_printed_after_the_child_exits`, timing). Target time 10.88 s: one test is near or over the 10 s limit; no time for each test; backlog line | 10.88 s | 13.3 s |
| C13 | as above (after the grade data) | 1 passed | 1.04 s | 1.2 s |
| C14 (red) | `-p zygo-core --test conformance conformance_tree` | 1 failed (as expected): `item 10`, `docs/conformance.md` and `docs/conformance.json` differ | 4.01 s | 4.1 s |
| C15 | `ZYGO_WRITE_CONFORMANCE=1` … `conformance_tree` | 1 passed; `git diff -- docs/conformance.md` has only the lines of plan §4 | 3.76 s | 3.9 s |
| C14 | as above | 1 passed | 3.80 s | 3.9 s |
| C16 | `-p zygo-core --test client client_update_` | 1 passed | 0.00 s | 0.5 s |
| fmt | `cargo fmt --all --check` | exit 1: 2 layout diffs, fixed by hand (not a test) | - | - |
| TE 1 | `sh scripts/check-test-edits.sh a7a0cde9… docs/work/phase5/nodes/UP-8.md` (at `9e1db491`) | exit 1: `fixture crates/zygo-launch/src/launcher.rs` (the file is read by `include_str!` in `toggle_sites.rs`; not in plan §6); the 8 literal entries matched | - | 9.2 s |
| TE 2 | same (at `f8f33c29`, with the fixture entry) | `ok (404 units)` | - | 4.3 s |

## Revert proofs

Each on the committed tree (`f09f4113`), one command each with the prefix of `## Test runs`; the file was restored with `git checkout -- <file>` after each. No rerun after a restore: `git status --short` was empty after RP9.

| Proof | Change | Command | Result | Test time | Wall |
|---|---|---|---|---|---|
| RP1 | `render.rs` `update()`: the arm `(_, Some(c))` first | `-p zygo-hooks --test statusline_render client_update_segment_with_a_zygo_update` | 1 failed: the line ends with `Claude Code 2.2.0 available (zygo graded 2.1.332)`, not `update 0.5.0` | 0.00 s | 2.5 s |
| RP2 | `data.rs` `collect`: `c.pending(running, &\|l, r\| newer(r, l))` | `-p zygo-hooks --test statusline_data client_update_data_` | 3 failed (the plan said 2): `flag_on_and_a_newer_latest_gives_the_notice` (`None`), `equal_newer_or_unknown_running_version_gives_nothing` (`2.3.0` gives a notice), and also `zygo_update_wins_and_no_ungraded_text` (it checks `client_update.is_some()`; `2.2.0` is older than `2.1.400` under the reversed compare) | 0.04 s | 1.8 s |
| RP3 | `data.rs` `collect`: `v.announce_client_updates &&` removed | same | 1 failed: `flag_off_gives_nothing` (`Some(ClientUpdate { … })`) | 0.06 s | 1.7 s |
| RP4 | `status.rs` `client_lines`: the `if view.announce_client_updates` condition removed | `-p zygo --lib client_update_zygo_status_prints_the_line_with_the_flag_on_only` | 1 failed: `off` holds `update: Claude Code 2.2.0 available (zygo graded 2.1.332)` | 0.09 s | 5.8 s |
| RP5 | `status.rs` `ungraded_line`: `newer(spec.min_version, running)` | `-p zygo --test update ungraded_line_` | 2 failed: `2.1.400` gives `None`; `2.1.0` gives a line | 0.00 s | 2.1 s |
| RP6 | `doctor.rs` `session_client_lines`: `return Vec::new();` first | `-p zygo --lib ungraded_zygo_doctor_` | 1 failed: `[]` against `["client: Claude Code 2.1.400 ungraded"]` | 0.00 s | 3.4 s |
| RP7 | `launcher.rs` `exit_client_notice`: `\|\| !client.announce` removed | `-p zygo-launch --lib exit_client_line_` | 1 failed at `"flag off"`: the line is given | 0.00 s | 2.0 s |
| RP8 | `launcher.rs` `exit_client_line`: `zygo_core::esc(new)` is `new` | `-p zygo-launch --test launcher exit_client_line_escapes` | 1 failed: the text holds `\u{1b}` | 0.00 s | 1.8 s |
| RP9 | `launcher.rs` view write: `announce_client_updates: false` | `-p zygo-launch --test launcher client_update_view_holds` | 1 failed: `false` against `true` for `[update.clients.claude-code] announce = true` | 0.40 s | 2.2 s |

## Test logic edits

- literals crates/zygo-hooks/tests/statusline_render.rs: +"  C\\u{1b}[31m 2.2.0\\n available (zygo graded 1\\u{202e})" x1, +"  update 0.5.0" x1, +"1\u{202e}" x1, +"2.1.332" x1, +"2.2.0" x1, +"2.2.0\n" x1, +"C\u{1b}[31m" x1, +"Claude Code" x1, +"available" x1, +"{both:?}" x2, +"{line:?}" x2, +"{without}  Claude Code 2.2.0 available (zygo graded 2.1.332)" x1, +"{}  \x1b[33mClaude Code 2.2.0 available (zygo graded 2.1.332)\x1b[0m" x1, +'\n' x1, +'\u{202e}' x1, +'\x1b' x1, +-1 x1 — UP-8: the client notice of segment 16 (K§6.5.5; K§11 items 46, 48, 49): text, zygo update wins, escape, first removed
- literals crates/zygo-hooks/tests/statusline_data.rs: +"  Claude Code 2.2.0 available (zygo graded 2.1.332)" x1, +"  update 0.5.0" x1, +"0.4.5" x1, +"0.5.0" x1, +"2.1.332" x4, +"2.1.400" x3, +"2.2.0" x2, +"2.3.0" x1, +"Claude Code" x1, +"S1" x3, +"available" x2, +"ungraded" x1, +"update-clients.json" x1, +"{d:?}" x1, +"{line}" x2, +"{running}" x1, +"{}" x2, +br#"{"claude-code":{"checked_at":1,"latest":"2.2.0"}}"# x1, +br#"{"latest":"0.5.0"}"# x1 — UP-8: `collect` gives the client notice with the view's flag on only (K§11 items 48, 49, 51)
- literals crates/zygo/src/cmd/status.rs: +"127.0.0.1:0" x1, +"2.1.0" x1, +"2.1.332" x4, +"2.1.400" x1, +"2.2.0" x2, +"9999.0.0" x1, +"C1" x4, +"C2" x2, +"CARGO_PKG_VERSION" x1, +"available" x1, +"checked_at" x1, +"claude-code" x1, +"client: Claude Code 2.1.400 ungraded" x1, +"latest" x1, +"the fixture server saw a request" x1, +"ungraded" x1, +"update-clients.json" x1, +"update: Claude Code 2.2.0 available (zygo graded 2.1.332)" x2, +"update: zygo 9999.0.0 is available (you have {}); run zygo update" x1, +"{off}" x1, +"{on}" x1, +"{out}" x2, +"{running}: {out}" x1, +0 x5, +1 x1, +2 x1 — UP-8: the client update and ungraded lines of `zygo status` (K§11 items 48, 49, 51)
- literals crates/zygo/src/cmd/doctor.rs: +"2.1.400" x1, +"S1" x1, +"ZYGO_SESSION_DIR" x1, +"client: Claude Code 2.1.400 ungraded" x1, +"s" x2 — UP-8: the ungraded line of `zygo doctor` from the view of `ZYGO_SESSION_DIR` (K§11 item 51)
- literals crates/zygo/tests/update.rs: +"" x1, +"2.1.0" x2, +"2.1.332" x4, +"2.1.400" x1, +"2.2.0" x1, +"2.4.3" x1, +"2.5.0" x1, +"9.9.9" x1, +"client: Claude Code 2.1.400 ungraded" x1, +"client: OpenCode 2.5.0 ungraded" x1, +"opencode" x2, +"update: Claude Code 2.2.0 available (zygo graded 2.1.332)" x1, +"x.y.z" x2, +"{latest:?}" x1, +"{running:?}" x1, +1 x1 — UP-8: `client_update_line` and `ungraded_line` (K§6.5.4 "Notice", "Ungraded notice"; A-22.3)
- literals crates/zygo-launch/src/launcher.rs: +"2.1.332" x1, +"2.2.0" x1, +"Claude Code 2.2.0 is available (zygo graded 2.1.332)" x1, +"SIGTERM or SIGHUP received" x1, +"a closed gate reads no state" x1, +"an open gate reads the state once" x1, +"flag off" x1, +"no client version" x1, +"no compare" x1, +"no spawn" x1, +"not a tty" x1, +"open" x1, +"{why}" x1, +0 x1, +1 x4 — UP-8: the gate of the client exit line (K§6.5.5, D91)
- literals crates/zygo-launch/tests/launcher.rs: +"" x1, +"2.1.0" x1, +"2.1.332" x6, +"2.2.0" x1, +"2.2.0\\u{1b}[31m" x1, +"2.2.0\u{1b}[31m" x1, +"2.4.3" x1, +"9.9.9" x1, +"Claude Code 2.2.0 is available (zygo graded 2.1.332)" x1, +"[update.clients.claude-code]\nannounce = true\n" x1, +"dump" x1, +"equal" x1, +"no latest" x1, +"no release source" x1, +"older" x1, +"opencode" x1, +"the compare says newer" x1, +"view.json was written" x1, +"{config:?}" x1, +"{err}" x1, +"{l}" x2, +'\u{1b}' x1, +1 x1, +2 x1 — UP-8: the client exit line text and the view flag (K§6.5.5, D91)
- literals crates/zygo-core/tests/conformance.rs: +"../.." x1, +"A-22." x1, +"A-22.2" x1, +"A-22.3" x1, +"CARGO_MANIFEST_DIR" x1, +"claude-code" x1, +"opencode" x1, +"premise:docs/premises.md#PU1" x1, +"premise:docs/premises.md#PU2" x1, +"{client}: {id}" x2, +"{client}: {id}: no {row}" x1, +"{client}: {id}: {}: {:?}" x1 — UP-8: A-22.2 and A-22.3 cite the PU row of their client (K§11 item 52)
- fixture crates/zygo-launch/src/launcher.rs — UP-8 (D91 b, f): `crates/zygo-launch/tests/toggle_sites.rs` reads this file with `include_str!` (`togglekeys_view_write_names_no_toggle_key`); the view write gets the field `announce_client_updates` (not a toggle key), and the file gets `exit_client_line`, `ClientExit`, `exit_client_notice`, the client exit call and one lib test (not in plan §6)
