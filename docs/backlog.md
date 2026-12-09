# Backlog

This is the global backlog of the project. Each program adds the findings that it does not fix, one line each. A batch program takes its lines from here, and its delivery removes the lines that it closed. Before 2026-12-08 this file was `docs/work/phase7/backlog.md`.

Consolidated 2026-12-06 from the docs/work/phase5, phase6, plugin-host and quota-hud backlogs. Each line keeps its original text. The `[source:line]` tag names the old file and the line in it; git history keeps the old files. The classes come from a read-only check against `phase-7` on 2026-12-06. On 2026-12-08 a check against `main` at f87ab1d5 removed 76 lines (the work was done, the item no longer exists, or the line repeated another) and decided each Unsure line by a run or a code read. On 2026-12-08 the operator dropped 73 more lines; each has a row in `docs/work/phase11/decisions.md` (D5 to D77).

## Planned


## High

- `zygo restore` (operator, 2026-12-09, after the host OOM of 2026-12-08 23:46): after a crash, zygo keeps no record of the direct sessions that ran (`zygo claude` in a plain terminal): the folders of the sessions from before the crash hold only `results/` (`~/.cache/zygo/sessions/01M9CQDF6FS7N7H1JJ0AA4A0JW`), so the folder, account, agent session id and branch of each session are lost; only `zygo up` workspaces restore (`docs/specs/2026-12-01-workspace-slice-design.md:144`). No verb maps a process or a scratchpad to its session either; finding the session that ran the OOM process took a search of three accounts' transcripts. Needs: a durable session record written at launch and closed at a clean exit, `zygo restore` (list the sessions that did not exit cleanly and resume them), and a process or folder to session lookup. A program of its own, with `define-work`. [operator:2026-12-09]

## Medium

- Status-line program pick (review of PR #408, 2026-12-08): a program name in two folders (`docs/work/foo` and `docs/sdlc/foo`) counts as two open programs, and `zygo statusline program foo` always picks `docs/work/foo` (`crates/zygo-work/src/plan.rs:111`); the `docs/sdlc` one is pickable only through the run record. Decide a qualified pick form (for example `<dir>/<program>`) or one program per name.
### phase5

- (medium, EN-2 plan and review round 2) `live-mail.sh --en1` has no offline self-test: `scripts/live-selftest.sh` is outside the Files line of EN-2. The safety and verdict functions `en1_open` (namespace gate), `run_procs` (path boundary of the sweep) and `en1_cause` (the cause of 1.3) read only `/proc` and files, so stub-based tests can cover them. [phase5:22]
- UP-5 review L5 (2026-12-01): a rerun of `scripts/premises/run-all.sh` rewrites `fixtures/claude-code/update/` (new npm version) but not the PU1 row in `docs/premises.md`; a `none` rerun deletes the evidence the row names. `UP-5.sh` does not compare the row with `summary.txt`. [phase5:38]
- WS-4 plan D-b (2026-12-01, rejected for WS-4): `hide_secrets` does not clean `loadout.<name>.slice`; a bad value can hold user text that `loadout show` and `config show` print. No spec asks for it; decide with WS-5. [phase5:40]
- OC-3 review L3 (2026-12-01): the preflight does not check `experimental.policies` (pinned schema `properties.experimental.properties.policies`). Measure it in premise PV2 and refuse it in the two rules when it disables `zygo`. [phase5:59]
- OC-3 review L4 (2026-12-01): edit rules that are not exact `edit` keys pass the preflight: a native `{"action":"*","effect":"allow"}` and a V1 `agent.<n>.permission: "allow"`. Measure how OpenCode merges the rule arrays, then refuse them or note the limit in V§6.2.3. [phase5:60]
- SL-3 review L5 (D63 k): `view.json` is read twice in each statusline hook run (`data.rs:718` in `collect`, then `hook.rs:58`); the second read uses `WRITE_RESERVE` time, and a view change between the reads mixes two versions. Option: return the view that `collect` loaded. [phase5:108]
- SL-7 review L4: `set_session` writes `overrides.json` before the user config (`crates/zygo/src/cmd/verbs.rs:407`, `:431`); a user config that loads but cannot take the key (for example `[statusline] colors = "red"`, then `color ctx red --save`) gives exit 1 with the session changed. Same order as the other verbs; no data is lost. Option: check the user config write first. [phase5:135]
- PS-4 review L1: `crates/zygo/src/cmd/plugins.rs` `approve_one`: a stop signal after the answer `y` and before the row write still gives a row, then exit 130. Check `stop()` again just before the write, or record the window in the PS§14 risk 15 note. [phase5:204]

### phase6

- AP-13: a streamed answer over `COPY_MAX` to a non-streaming client gives `upstream_too_large` (`crates/zygo-proxy/src/forward.rs`, the collect block of `run`). [phase6:43]
- AP-11: each status request runs the provider-key check, so a `keychain:` key is read from the OS key store on every status line poll (`crates/zygo-proxy/src/session.rs`, `main_provider`). [phase6:47]
- HB-8 (2026-12-06): the gpt-5.6 Sol, Terra and Luna pages state 2x input and 1.5x output above 272K input tokens but no cache rate; `LongContextPrices` needs `cache_read` and `cache_write`, so these rows have no `long_context` tier and long prompts are under-reported. Decide the cache rule (or an optional cache field) with the vendor text. [phase7:HB-8]
- HB-13 investigation (2026-12-06): `zygo status` and the `X-Zygo-Work` header show `branch:main` while the repository is on `phase-7`; the header value is fixed at launch and is not the live work item. [phase7]

### plugin-host

- PH-10 (medium): a plugin verb outside a session runs in a scratch session folder removed at the end (`crates/zygo/src/cmd/plugin_verbs.rs:114`); faults are not kept across runs and the log lines are lost. [plugin-host:36]
- PH-10 (medium): outside a session the verb path loads no team layer (`crates/zygo/src/cmd/plugin_verbs.rs:137`); team marketplaces are not selected for `zygo <verb>` and `zygo help`. [plugin-host:38]
- PH-11 (medium): plugin hook text passes `zygo_core::esc` (`crates/zygo/src/cmd/hook.rs:95`), which escapes newlines; a multi-line `additionalContext` from a moved module (PH-20 to PH-24) becomes one line and may break the no-change set. [plugin-host:40]
- PH-14 (medium): plugin metrics print under `<marketplace>:<name>:` (`crates/zygo/src/cmd/usage.rs:353`); when PH-24 moves `units` and `guard_events`, the `work_units:` block of `--modules` changes unless PH-24 maps a plugin metric to its module block. [plugin-host:50]
- PH-15 (medium): one plugin instance per plugin and session (`crates/zygo-proxy/src/plugin_stage.rs:171`, `:205`): concurrent requests of one session wait for each other; serve compiles team components again for each new session with no precompiled cache (`:131`). [plugin-host:57]
- PH-18 (medium): in `test-hooks` builds the status line frame loads `zygo-hud` from `target/plugins` when no plugin gives the segments; the no-change set passes through this fallback. Review whether the set still proves the release path. [plugin-host:67]
- PH-20 (medium): the core shaping step 2 records "repeated lines counted" even when a plugin `dedup` reply equals its input; another marketplace's `zygo-shaping` could give such a reply (`crates/zygo-results/src/shape/mod.rs`, step-2 block near line 75). [plugin-host:73]
- PH-20 (medium): the core names the libtest steps by counting the plugin's `[zygo: … hidden]` note lines (`crates/zygo-results/src/shape/filter.rs`, `runner_step`), so the core depends on the plugin's note text. [plugin-host:74]
- PH-21 (medium): parts of mail stay in the core for PH-22 or PH-23 to move: sends to `<name>@<host>`, the `remote` field of `mail_list`, the sync line of `ls`, `watch`, `sync`, the workspace lookup and CLI parsing, and the tool texts with no plugin session; the mail row stays in `TOOLS` as a shim (`crates/zygo-mcp/src/tools/mod.rs`, `shimmed()`). [plugin-host:81]
- PH-21 (medium): the wake after a send runs the hidden verb `zygo mail wake` by exec, because no host import gives the idle probe (`plugins/zygo-mail/`). [plugin-host:82]
- PH-22 (medium): moved tests changed assertions: public `probe_command_is_anonymous` (current_dir assert removed), `sync_env_keeps_paths_and_default_policy` (policy assert removed), `incoming_is_never_swept`, `idle_member_is_woken_once_busy_member_is_not` (two wakes), the `live(...)` lines; four `mail_sync_no_content` tests and `a_released_sync_lock_is_free_while_a_spawning_child_holds_a_copy_of_its_descriptor` were removed. [plugin-host:92]
- PH-23 (medium): `crates/zygo-launch/tests/stub_hook/stub.rs:111-121` still runs the core library `zygo_hooks::workspace`, not the plugin; the core `run`, `run_with*` and `TmuxTurnWake` in `crates/zygo-hooks/src/workspace.rs` have no production caller; its header doc (line 1) is stale. [plugin-host:101]
- fix pass 2 (medium): `crates/zygo/tests/work_hook.rs` `binary_records_begin_call_and_stop`, `binary_unparseable_begin_json_is_one_stderr_line` and `binary_denies_work_verdict_inside_a_subagent` fail on plugin-host: the tests write no `plugins.json`, and `run_in` (`crates/zygo-work/src/hooks.rs:217`) returns early with none, so no plugin runs. [plugin-host:146]

### phase11

- LC_EN/EN1 cannot pass in the live namespace: only the pinned `zygo` marketplace gives first-party rights, and no seam lets a local marketplace stand in [crates/zygo-plugin-host/src/first_party.rs] (found in ML-4; keeps [phase5:21] open) [phase11:28]

## Low

### phase5

- low (SL-9 plan): the `work-graph` source in `sources.rs` does not move to the new plan reader; `sources.rs` is not on the SL-9 Files line. [phase5:10]
- low (SL-9 review): `crates/zygo-work/src/plan.rs` reads a graph with merge conflict markers as a short table and gives wrong counts; SL§6.6 says the reader does not do the other checks of `work_graph.py`, so a change needs a spec row. [phase5:11]
- low (SL-9 review): `plan.rs` and `work_graph.py` disagree on a lone `\r`, U+0085, U+2028, `\x0b` line break and on a `\x1c`-`\x1f` trim. [phase5:12]
- low (OC-1 review): `probe-server-socket` with a password count above 1 gives `fails` in `v2_probe.py`, but `oc2_check` sees only yes/no. [phase5:13]
- low (OC-1 review): `oc2_check` does not apply the not-run conditions of PV1, PV2 and PV5. [phase5:14]
- low (OC-1 review): the PV7 marker is found by text in Rust and by whole line in Python; the per-path note text is checked only in Python. [phase5:15]
- low (HC-10 plan): a `tool_calls` table of another shape, made by another program, makes the index creation and each later `Store::open` fail; `readbacks` has the same risk. [phase5:17]
- (low, fix PR #352 triage) Tests that hold a lock through a plain `File` with `fs4` `try_lock` and then `drop` it (`crates/zygo-workspace/tests/`: `enlist.rs:558-575`, `activity.rs`, `mail_lifecycle.rs`, `admin.rs`, `up.rs`, `state.rs`, `snapshot.rs`) can leave the `flock` held while a parallel test child holds a copy of the descriptor; safe today only because the next lock attempt has a bound that is not zero. Use `zygo_core::file_lock::FileLock`. [phase5:20]
- (low, EN-7 review L2) `up`: a join between `direct_name_clash` (state read without `lock`, `up.rs:1522-1531`) and the step 8 write (`:1563`) can take a name that a fresh loadout pane also gets; the race was in `main` before EN-7. [phase5:26]
- (low, EN-7 review L3) A failed `up` clears `auto_enlisted` (`up.rs:1573`; the undo does not restore it), and an `up` run by an agent (`opts.zygo_session` set) also clears it; E AU13 says only "a person ran `zygo up`", so an agent of a direct member can confirm the mail sync. Spec gap. [phase5:27]
- (low, EN-7 review 2 L2) `ws forget` continues when the second state read under `lock` fails (`admin.rs:924`); a newer zygo that joins between the two reads and writes a `Newer` state can lose its state and mail. Needs two zygo versions on one host. [phase5:29]
- (low, UP-1 plan D-a) The start check does not prompt at or below `skip` (K§12 "U"), but `update_state` `pending` hides only the version equal to `skip`; when the release source goes back below the skipped version but stays above the running one, the HUD shows an update and the start check does not prompt. Spec gap. [phase5:33]
- UP-2 review L1 (2026-12-01, for UP-7): panes that `zygo up` starts in the same second tick at the same offset; when the throttle expires each makes a GET. Add jitter to the first tick, or read `checked_at` again under the lock before the GET. [phase5:47]
- OC-3 plan D-f (2026-12-01): the older OpenCode preflight tests and the end-to-end launches read the host's real `/etc/opencode` (and the macOS system path); a developer machine with that file can fail them. Route every test through `preflight_in` with a temp root, or give the launcher a test-hooks root. [phase5:55]
- FM-17 review (2026-12-01): with no session view and no override, the `work_units` gate in `crates/zygo-work/src/guards.rs` loads the config a second time, after `run_with` already loaded it. The result is the same; pass the loaded config to save the read. [phase5:65]
- WS-6 (D65 n): the line references of `docs/specs/2026-12-01-workspace-slice-design.md` are old; for the spec owner. To `up.rs`: item 7 now after `up.rs:1873`, item 8 after `up.rs:1569-1572` [phase5:106].
- SL-13 review L4, SL-16 review L2 and L4: the git (2 s) and plan read (200 ms) budgets of the `plan_cmd` tests: the `plan_cmd.rs` tests 8, 11, 15, 16, 17 and `cmd::plan` unit tests 22 and 24 need git to finish in 2 s and the plan read in 200 ms; under load they can give `plan: none` or a missing part. Option: a time seam for tests. [phase5:118] The `planlines_status_*` tests that expect `FX` depend on the same budgets (D72 l, no retry); the budget-past premise is proved only at the `current_with` level (`plan.rs` `planverb_git_budget_past_gives_the_report_lines_only`). [phase5:120]
- SL-16 review L1: `crates/zygo/tests/plan_cmd.rs` `Place::status`/`Place::ctx` call `status::run` in the test process: git runs without the hygiene of `Place::child` (no `GIT_CEILING_DIRECTORIES`; inherited `GIT_*` and `ZYGO_WORK` kept). With `GIT_DIR` set, or a `TMPDIR` inside a work tree with exactly one open program, the tests fail. Option: run `run` in a child process. [phase5:119]
- OC-11 review L4: the OpenCode TUI footer shortens paths with `…`, so `scrub.py` leaves pieces of the scratch path (`/…/oc11-l…/live-<pid>/oc21/repo`) in the pane fixtures; no personal data, but the scrub does not cover the form. Same for UP-6 (`/…/zygo-te…/pu2/…`). [phase5:134]
- SL-15 review L3: in `scripts/premises/live-hud-probe.sh --only SL-PS1`, an early exit of Claude Code is reported as a 60 s timeout (`not-run`), not the real reason: the `tmux_claude` script (`lib.sh:847`) writes no `prb-exit:` text for `prb_wait`. [phase5:139]
- HC-11 (D87 x, R13): `zygo_mcp::serve_stdio` has no caller after HC-11 (`zygo mcp` uses `serve_recorded`); remove it when no plan names it. [phase5:153]
- HC-12 (R4): `kept_out` and `spend_avoided` each run `savings_in`, so the rates function runs two times for each carrying request in one report. [phase5:158]
- HC-12 review L2-L4: `module_report` does not set `PRAGMA query_only` (a future writing `MetricFn` would hold the write lock and be rolled back silently); RP3 failed on a UNIQUE constraint, not on the byte compare; the item 23 test takes its expected values from `Store::report` (same `savings_in`), with no hand-computed value. [phase5:160]
- PS-2 review L4: the `plugins list` row (`crates/zygo-plugins/src/select.rs:357-360`) escapes the style name with `esc` only; a `name` that holds ` · source: ...` or ` (forced, not delivered)` puts a false field or mark into the row. [phase5:166]
- PS-2 review L5: `style::frontmatter` (`crates/zygo-plugins/src/style.rs:48`) does not remove quotes around a key; `"name": Fancy` gives zygo the file-name style name, not `Fancy`; PS-3 selection by name then does not match. [phase5:167]
- UP-8 review L3: `zygo status` (`client_lines`) and the exit line (`exit_client_notice`) read `update-clients.json` before they check `spec.release_source`; OpenCode with `announce = true` opens the file and prints nothing; a FIFO at that path blocks both (the HUD checks first, `data.rs`). [phase5:174]
- SL-19 (D100 j): HUD OP15 (3) on the SL texts `update <new>` (segment 16, K§6.5.5) and `r<n>` (plan.round, SL§6.8): no approved glyph; the operator names one glyph for each (Nerd and plain), or keeps the text. [phase5:214]
- SL-19 review L3: no live premise checks that the plain glyphs `▣ ◔ ↺ ◷` show as 1 cell in Claude Code; `▣` U+25A3 is East Asian Width Ambiguous. Add them to the PH6 / SL-PS1 probe rows. [phase5:216]
- SL-19 round 1: the new `has_data` pattern of `scripts/premises/live-hud.sh` has no offline test and has not run on a real pane. [phase5:217]
- Floor (ignored tests, fails on origin/main too): (1) `serve_cli` `server_error_text_prints_as_one_line` and `config_reads_the_team_layer` expect one stderr line; `zygo config show` also prints `zygo: workspace files were not read (git not found); not shown`, because the helper starts the binary with no git on PATH. Allow that line or put git on the helper PATH. [phase5:218] (2) `stub_launch` `claude_code_child_environment_has_the_spec_rows_and_no_denylisted_name` hard-codes `X-Zygo-Agent-Version: 2.1.328`; the pinned minimum is 2.1.332. Use `CLAUDE_VERSION`. [phase5:219] (3) `up_all` `up_all_two_states_one_name`, `up_all_skip_lines`, `up_all_selects_and_skips`: the fixture makes plain folders, so `preflight` (`git worktree list` on `common_dir`) adds `: not a git repository` to each skip. Make `common_dir` a real repository or a missing one. [phase5:220] (4) `shaping_latency` p95 limits (5 ms on 64 KiB, 100 ms on 4 MiB) fail in the debug build on this host; the values are equal on main. Run them in release or set debug limits. `shaping_steps_on_4_mib_p95_within_100_ms` took 892 s in the floor run. [phase5:221] (5) `workspace_session` `w18_74_an_opencode_member_commits_at_load_and_gets_the_note` fails at `:362` (no `CRASH` note in `system`). [phase5:222]
- Floor (ignored, host load): `update` `ws_run_with_a_stalled_server_starts_the_member_at_the_bound` took 5.30 s in the full floor run and passed alone on phase-5 and main. In the floor rerun at 31ce9e02 (5 targets in one run) it took 12.73 s (`:1396`), and `start::an_unreachable_server_is_silent_and_bounded` took 3.26 s (`:744`, limit 2.5 s); both passed alone, serially, in 4.47 s. Option: give the 2 s bound tests their own serial target. [phase5:224] (2026-12-08: `ws_run_with_a_stalled_server_starts_the_member_at_the_bound` failed 1 of 4 runs alone (bound at `crates/zygo/tests/update.rs:1396`).)
- 41b: the `slice` key of a loadout is not documented (from line 41; README no longer lists the keys) [phase5:41b]

### phase6

- AP-1: PA5 is not tested on macOS (Keychain login) or with the model-row variables (`ANTHROPIC_DEFAULT_*_MODEL`, `CLAUDE_CODE_SUBAGENT_MODEL`). [phase6:9] (2026-12-08: no CI job or record covers macOS.)
- AP-2: `docs/premises.md:7` Codex minimum is `0.172.0`; PA1 to PA3 ran on 0.173.0. [phase6:16] (2026-12-08: the login rows PA1-PA3 and PQ2 ran on 0.173.0 only; raise the minimum or record a 0.172.0 run.)
- AP-5: `zygo auth` `run()` probes the OS key store before it parses arguments. [phase6:20]
- AP-4 (low), Review (low): only `<model>@<provider>[1m]` is accepted; `<model>[1m]@<provider>` gives `zygo_unknown_model`, and no error message names the accepted order `<model>@<provider>[1m]`. [phase6:23]
- AP-11: the ignored test `crates/zygo-hooks/tests/statusline_team.rs:301` sends `"passthrough": false` in its session request; since AP-7 the proxy answers `400 unknown field 'passthrough'`. [phase6:46]
- AP-14: `Missing::RefreshFailed` is never returned; its handling in `crates/zygo-proxy/src/provider.rs:132` is dead code (`crates/zygo-proxy/src/kind/mod.rs:106`). The refresh runs in the attempt loop (`crates/zygo-proxy/src/forward.rs:354`), not at stage 5. [phase6:49]
- AP-14: the public `codex::refresh` builds its own runtime and panics when called from async code (`crates/zygo-proxy/src/kind/codex.rs:217`); the proxy uses `renew`. [phase6:51]
- AP-10: a shell `CLAUDE_CONFIG_DIR` also wins over the profile field `claude_account`, with no line that says so (`crates/zygo-launch/src/launcher.rs`, `fn claude_account`); the launcher cannot tell it from `--config-dir` (`crates/zygo/src/cmd/client/claude_code.rs`, `set_config_dir`). [phase6:57]
- AP-15: `config check` refuses only an empty provider `account` (`crates/zygo-config/src/check.rs:231-235`); `account = "../x"` passes; `zygo auth` refuses it, the proxy accepts any single path part. [phase6:59]
- AP-15: no fixture pins the Claude Code login file name; `zygo auth claude list` uses `.credentials.json` from `docs/live-checks.md` (PR1) and `crates/zygo-workspace/tests/pool.rs:93`. [phase6:60]
- AP-12 (D2): a config file that repeats a built-in subscription entry unchanged (`[provider.claude] kind = "claude"`) is not refused by `serve_faults`: the merged `Config` holds no layer origin for `ProviderDef` and `Route` (`crates/zygo-config/src/check.rs`, `serve_faults`). The server still removes the entry. [phase6:63]
- AP-17: `codex::refresh` writes `last_refresh` from its `now` argument; with an injected clock the written time is later than the real time (`crates/zygo-proxy/src/kind/codex.rs`, `renew`). [phase6:67]
- Review (low): the codex `collect` keeps only `response` of `response.completed`; an empty `output` there, or a `response.failed` end, gives an empty answer or a plain 502; no live collected request is recorded (`crates/zygo-proxy/src/kind/codex.rs:463-471`). [phase6:72]
- Review (low): the codex refresh `rename` replaces a symbolic link at `auth.json` with a regular file; the link target keeps the spent refresh token (`crates/zygo-proxy/src/kind/codex.rs:337-363`). [phase6:73]
- Review (low): `valid_account_name` (`crates/zygo-core/src/paths.rs`) accepts Windows device names (`CON`, `NUL`, `aux`), names that end in `.`, and names that differ only in case. [phase6:75]
- phase7 review (2026-12-07): `scripts/check-premises.sh:33` `AIDS` does not include PA7, and the script accepts no `open` result for PA rows; the PA7 row in `docs/premises.md` is not checked against `fixtures/codex-login/lock/result.json`. [phase7 review 5]
- MK-2 (2026-12-07): `crates/zygo-launch/src/signals.rs:228` `nested_installs_restore_and_ignored_stays_ignored` fails under parallel test runs and passes alone (shared process signal state).
- MK-2 (2026-12-07): the `nav_bin` test helper copies the test binary into `TMPDIR`; with `/tmp` a nearly full tmpfs, many tests fail with "No space left on device". Make the copy smaller or reuse one copy per run.
- review (2026-12-07): `crates/zygo/src/cmd/auth.rs:162-165`: with a provider named `server`, `zygo auth list` prints two lines that start with `server` (the provider and the `[server] token`).
- review (2026-12-07): `crates/zygo-plugins/src/embedded.rs:12`: `is_reserved` checks the marketplace name only; a team-layer `[[marketplace]] name = "zygo"` with another source delivers its `zygo:zygo` (the source guard at `layers.rs:333-339` covers the user layer only).
- review (2026-12-07): `crates/zygo-plugins/src/builtin.rs:169`: `pinned_digest` still accepts a D29 `<wasm>.pin` record in place of a `.wasm` file; MK-2 deleted those records.
- review (2026-12-07): `scripts/publish-marketplace.sh:57`: `StrictHostKeyChecking=accept-new` trusts the first GitHub host key; pin the published GitHub host keys before the deploy-key push.
- review fix (2026-12-07): `crates/zygo-usage/src/module_metrics.rs` (`metric_rows`) reads `session`, `module` and `tool` as `String`; a non-UTF-8 value fails the read, as `tool_call_stats_in` did before the fix pass.
- review fix (2026-12-07): `crates/zygo-usage/src/query.rs` `tool_call_stats_in`: several different non-UTF-8 names give several `("","")` rows, not one merged `other` row.

### plugin-host

- PH-6 (low): `crates/zygo-config/src/layers.rs:566` repository-file warning lists `[guards], [navigation], [limits], [work]` without `[plugin]`; four tests pin the text (`crates/zygo/tests/guard_hook.rs`, `crates/zygo/tests/mail_sync_no_content.rs`). [plugin-host:12]
- PH-8 (low): `query::plugin_sets` (`crates/zygo-usage/src/query.rs:179`) takes no session filter; `zygo usage --plugins --session` regroups the session's rows in `crates/zygo/src/cmd/usage.rs:303`. [plugin-host:18]
- PH-1 (low): an off plugin returns `Absent` with the kind of the fault that turned it off; `FaultKind` has no `Off` kind (`crates/zygo-plugin-host/src/host.rs:292`). [plugin-host:21]
- PH-2 (low): old `.cwasm` files are never deleted after an engine or digest change (`crates/zygo-plugin-host/src/cache.rs:146`). [plugin-host:23]
- PH-3 (low): no test loads a plugin built against an earlier WASI `0.2.x` than wasmtime 51's `0.2.12`. [plugin-host:28]
- PH-5 (low): `crates/zygo/src/cmd/plugins.rs:203` builds approval text from `report.render()`, not `approve::approval_text`. [plugin-host:30]
- PH-7 (low): an existing precompiled file is not rebuilt at launch (`crates/zygo-launch/src/plugin_host.rs:102`); a bad file is compiled again by the process that loads it. [plugin-host:33]
- PH-7 (low): `guard_level` in the session facts is empty (`crates/zygo-plugin-host/src/session.rs:96`); the guard call passes the level. [plugin-host:34]
- PH-10 (low): no slash form for plugin verbs (`crates/zygo/src/cmd/plugin_verbs.rs:196`); plugin verbs skip the start sweeps (`crates/zygo/src/cmd/mod.rs:609`); `zygo help` prints load lines on each call. [plugin-host:39]
- PH-9 (low): calls of a new plugin tool name get no `tool_calls` row (`crates/zygo-mcp/src/server.rs:115`); only registry-declared names are recorded. [plugin-host:44]
- PH-12 (low): no total time limit for all plugin segments of one HUD render; `Session::open` compiles again if the precompiled file is missing. [plugin-host:49]
- PH-14 (low): the engine starts on each `PreToolUse` in any session with plugins, even with no plugin guard (`crates/zygo-work/src/guards.rs:126`); empty notify/deny text records an event and an empty line (`:164`); the plugin toggle rule repeats `toggle_on` of `crates/zygo/src/cmd/hook.rs:154` and reads live config where PH-11 reads launch values (`:135`). [plugin-host:53]
- PH-13 (low): `trims.shaper` records a plugin filter's name, not a `Shaper` value (`crates/zygo-hooks/src/trim.rs:284`); PH-20 may need to map it. A long filter name in the marker can leave no room for the kind view (`crates/zygo-results/src/shape/mod.rs:87`). [plugin-host:54]
- PH-13 (low): every eligible Bash output opens the plugin session when `plugins.json` lists plugins, even with no filter plugin (`crates/zygo-hooks/src/trim.rs:206`). [plugin-host:55]
- PH-15 (low): `on-response` runs only in line mode (`crates/zygo-proxy/src/plugin_stage.rs:198`); server plugin logs are dropped (`:95`); a refused request change is not a fault; the serve join error reuses `provider::unavailable()` text. [plugin-host:58]
- PH-21 (low): WASI gives no file modes and no O_NOFOLLOW; the plugin checks metadata before each open (`plugins/zygo-mail/src/store.rs`, `mail.rs:86`), a small race inside the user's folders. [plugin-host:83]
- PH-22 (low): `watch` stays in the core and `shimmed()` stays (`crates/zygo-mcp/src/tools/mod.rs`). [plugin-host:95]
- PH-22 (low): mail sync git output is read whole with an 8 MiB cap (`git-ext.run-until`), not streamed. [plugin-host:96]
- PH-23 (low): a plugin verb must not run while the caller holds `stdin().lock()`; the hang was fixed by keeping `approve` in the core, with no general guard. [plugin-host:107]
- PH-24 (low): `zygo usage` reports `units` and `guard_events` as a zygo-work plugin block, not a `work_units` module block; `module_report` counts a bad `guard_events` blob as 0, where it failed before. [plugin-host:117]
- PH-25 (low): `run-PH3.sh` and `run-PH4.sh` use `${TMPDIR:-/tmp}` for scratch builds, as `run-PH2.sh` does. [plugin-host:122]
- fix pass (low): `first_party_fallback` (`crates/zygo/src/cmd/plugin_verbs.rs`) loads the built-in config by pointing the config path at a missing file; the `work_units` refusal text does not name the first-party rule (`crates/zygo-plugin-host/src/imports/work.rs`); `zygo doctor` outside a session now compiles the selected plugins for the preview (`crates/zygo/src/cmd/doctor.rs` `preview()`). [plugin-host:144]
- floor (low): `rights` `the_plugins_built_on_1_0_0_load_unchanged` needs `sh scripts/build-plugins.sh` first; with no build it fails with no skip. [plugin-host:154]

### quota-hud

- low: `plugins/target/` is not in `.gitignore`; `cargo test --manifest-path plugins/Cargo.toml` (QH-6 script) creates it. [quota-hud:4]
- low: the `QIDS` comment in `scripts/check-premises.sh` still names the PQ2 result `facts recorded`; the record is now `pass`, and the PQ2 `facts recorded` allowance is unused. [quota-hud:6]
- low: SessionStart can wait up to about 6 s on git: `with_live_work_item` and `resolve_unit` each resolve the checkout under their own 2 s bound, besides `lead_edit_at_start`. [quota-hud:8]

### phase11

- The `zygo plugins` verb path that makes the scratch session copy has no test of its own [crates/zygo/src/cmd/plugin_verbs.rs] (found in ST-1) [phase11:3]
- `plugin_host.rs` rebuilds the manifest `wasm` path because the check crate's `wasm_path` is `pub(crate)`; one shared accessor would remove the copy [crates/zygo-launch/src/plugin_host.rs] (found in ST-1) [phase11:4]
- A failed team read in `migrate::run` returns `Ok` with no warning line, so a lasting team-server outage hides the skipped migration [crates/zygo-plugins/src/migrate.rs] (found in TR-1) [phase11:5]
- The CI `check` legs on macOS and Windows have no Rust cache; their time on a PR run is not measured yet [.github/workflows/ci.yml] (found in CI-1) [phase11:6]
- `plugins/target/` (the build output of the plugin workspace) is not in `.gitignore`, so a node checkout that builds the plugins is dirty at `keep` [.gitignore:1] (found in ML-1) [phase11:7]
- `admin.rs` builds a forget probe with `Workspace::new`, which now draws a random `created` token that is never written [plugins/zygo-workspace/src/admin.rs:882] (found in ML-1) [phase11:8]
- The plugin `in_slice` accepts the slice part at any depth; the core accepts it only below a `user@<digits>.service` part (D4 rule, commit 1b6c9be9) [plugins/zygo-workspace/src/up.rs:1400] (found in ML-3) [phase11:9]
- The host `probe.cgroup` truncates a file over 64 KiB and does not refuse it, unlike the build-machine form [crates/zygo-plugin-host/src/imports/members.rs:243] (found in ML-3) [phase11:10]
- The host `cgroup` ignores its `proc` argument and reads `/proc`, so `UpOpts.proc_dir` has no effect in the component [crates/zygo-plugin-host/src/imports/members.rs:221] (found in ML-3) [phase11:11]
- A tmux call cut by the workspace hook budget still prints "tmux timed out after 2 s" [plugins/zygo-workspace/src/mux/mod.rs:512] (found in ML-2) [phase11:12]
- OC-PARSE stays `fail`: the live check expects `run -mzygo/code` to give a model, and OpenCode 2.4.3 refuses it (P3) [docs/live-checks.md] (found in OP-1) [phase11:13]
- `EXTERNAL` in the pin parser is a hard-coded list that duplicates the external source of `marketplace.toml` and can drift from it [crates/zygo-config/src/pin_parse.rs] (found in MP-3) [phase11:14]
- A user `[provider.claude.flags]` table with no `kind` replaces the built-in `claude` kind, so the provider loads as `ApiKey` and its route is dropped [crates/zygo-config] (found in PX-1) [phase11:15]
- A TUI launch with `--model zygo/lead run hi` removes the pick and walks again, so the rest becomes a `run` launch with the token first (`--session=ses_1 run --standalone hi`); OpenCode 2.4.3 refuses `--model` at the root [crates/zygo-launch] (found in OP-1) [phase11:16]
- The doc comment of `git-ext.run` still says set-env takes any `GIT_*` key; HH-1 made it an allow-list [crates/zygo-plugin-host/wit/host.wit:371] (found in HH-1) [phase11:17]
- `CLAUDE.md` (the `marketplace/` line), `docs/specs/2026-11-18-zygo-design.md`, `docs/specs/2026-12-07-zygo-marketplace-design.md` and `marketplace/act-lite.pin` still name the removed `scripts/vendor-act-lite.sh` [CLAUDE.md] (found in MP-4) [phase11:18]
- `call_bounds.rs` does not exercise `spawn.run-until` and `git-ext.run-until`, which share the bounded helper [crates/zygo-plugin-host/tests/call_bounds.rs] (found in HH-2) [phase11:19]
- The call end is taken at the start of `invoke`, so instance creation counts against the call limit [crates/zygo-plugin-host/src/host.rs:468] (found in HH-2) [phase11:20]
- `--standalone=0` and other off values beyond the three measured forms are not refused (OC-PARSE P11 measured three) [crates/zygo-launch/src/client/opencode/mod.rs] (found in OP-2) [phase11:21]
- The full `all` part of `run-opencode.sh` was not rerun after the new `session.deleted` delete step; `v2_probe.py` lists `session.deleted` as a 1.x name [scripts/premises/opencode/v2_probe.py:515] (found in OP-2) [phase11:22]
- Overlapping Claude Code sessions on one config folder (a `zygo up` layout) can leave a role name as the default model: B keeps the value that A set; one shared keep record per config folder would close it [crates/zygo-launch/src/client/claude_code/mod.rs] (found in LM-1 design) [phase11:23]
- `open_bounded_create`: a process that opens the file while another still makes its schema reads `user_version` 0 and errors; the fault counts only locally [crates/zygo-usage/src/store.rs] (found in US-1) [phase11:24]
- `crates/zygo/tests/bg_hook.rs` fails when `TMPDIR` is `/tmp` on the lead machine (`zygo hook: .zygo.toml not read (git rev-parse: failed)`); it passes with `TMPDIR=/dev/shm` [crates/zygo/tests/bg_hook.rs:35] (found in BG-1) [phase11:25]
- `zygo plan` in a bare repository has no test: its behaviour depends on `Checkout.main_root` being absent [crates/zygo/src/cmd/plan.rs] (found in SL-1) [phase11:26]
- `/model lead` in a zygo session writes `lead` as the default model although `lead` is already the main role [fixtures/claude-code/live/pa9/result.json] (found in LM-1) [phase11:27]
- `docs/live-checks.md` still calls `L.2n` a note and "the work of node EN-7" [docs/live-checks.md:715] (found in ML-4) [phase11:29]
- `live-mail.sh --en1` accepts a stale `ZYGO_BIN` that loads the wrong plugin set [scripts/premises/live-mail.sh] (found in ML-4) [phase11:30]
- `zygo marketplace add` takes only one `--enable` [crates/zygo/src/cmd/mod.rs:526] (found in ML-4) [phase11:31]
- `clone_url` accepts `.` and `..` as an owner or repo name (`github:o/..`) [crates/zygo-plugins/src/sync.rs] (found in MP-1) [phase11:32]
- The marketplace design, phase 7 decisions and docs/backlog.md still describe the act-lite copy and its pin, removed by MP-5 [docs/specs/2026-12-07-zygo-marketplace-design.md] (found in MP-5) [phase11:33]
- A default style plugin with 2 or more styles: the launch applies none silently, doctor prints a fault [crates/zygo-plugins/src/style.rs] (found in DR-1) [phase11:34]
- `docs/install.md` still names the default style plugin `act101:structured-dialog`, not `zygo:structured-dialog` [docs/install.md:53] (found in SP-1) [phase11:35]
- The session runtime spec still names the verbose row 1 groups, drop order and example bytes that SL§12 removed [docs/specs/2026-11-24-session-runtime-design.md:90] (found in SP-1) [phase11:36]
- PH§6.1 default-set Rights column is wrong for zygo-work (git, probe, work_units) and zygo-mail (exec, fs, env) [docs/specs/2026-12-03-plugin-host-design.md] (found in SP-1) [phase11:37]
- Review F5 (low): the hook-call wait end `CALL_END` is never cleared, so a later call in a reused plugin instance gets a zero wait [plugins/zygo-workspace/src/mail/wake.rs:35] (found in the phase 11 completion review) [phase11:38]
- Review F6 (low): candidates skipped for `require_zdr` or a refused base URL count as enabled but never as missing, so a missing key gives `zygo_provider_unavailable` [crates/zygo-proxy/src/provider.rs:93] (found in the phase 11 completion review) [phase11:39]
- Review F7 (low): every subagent Bash call now leaves a `.pgid` record, and `target` kills a group whose leader is gone with no start-token check [crates/zygo-hooks/src/bg.rs] (found in the phase 11 completion review) [phase11:40]

## Live (moved from Unsure on 2026-12-08)

- (low, EN-2 plan) Run the live check LC_EN again after EN-7, so that the member name in `zygo workspace` is measured and not only a note. [phase5:21] (2026-12-08: run failed 1 of 5: `live-mail.sh --en1` does not install the default plugin set, and the line has no member name (`plugins/zygo-workspace/src/admin.rs:466`).)
- Flaky test (2026-12-01, seen in the FM-29 lead acceptance run, load average about 50): `crates/zygo/tests/definition_hooks.rs` `unix::h0_the_log_predicate_and_the_tripwire_see_a_definition_read` failed at `:1222` (no `OUTPUT` line in `o.git` of the `zygo doctor` run); it passed when run alone at the same commit. FM-29 does not touch that path. Find why the output capture of the `bin/git` wrapper can miss a line under load. [phase5:61] (2026-12-08: passes alone; the cause is not found.)
- Ignored tmux e2e test (2026-12-01, seen by the OC-4 implementer): `crates/zygo/tests/workspace_session.rs:362` `w18_74_an_opencode_member_commits_at_load_and_gets_the_note` fails: the crash note is not in the system text. It fails the same way at `f3edec44` (before OC-4). Find the cause. [phase5:62] (2026-12-08: fails alone at `crates/zygo/tests/workspace_session.rs:362`: a real defect, not load.)
- OC-5 (D49 e, 2026-12-01): `normalize` keeps the 1.x alias `bash` → `Bash` (with `tool_response`) because `crates/zygo-hooks/tests/shaping_off.rs` (and its golden) and `crates/zygo/tests/definition_hooks.rs` read the 1.x fixtures through it. Remove the alias when OC-9 or OC-10 removes the 1.x fixtures. Also `crates/zygo/tests/workspace_session.rs:343-360` (ignored) uses the 1.x plugin; OC-6 moves it with `w18_74`. [phase5:68]
- FM-5 (2026-12-01): `scripts/check-test-edits.sh` has no entry type for a test edit that changes logic but not literals (FM-5 `crates/zygo-mcp/tests/module_tools.rs`, written as prose under `## Plan`); decide whether such an edit needs a recorded entry. [phase5:69]
- OC-5 (2026-12-01): OC-5 changed spec text that `scripts/check-premises.sh` and `crates/zygo-config/tests/builtin.rs` read, but no test reads the new spec notes, so a later change to those notes has no guard. [phase5:70]
- OC-6: a prompt sent during a turn (`delivery: "steer"`) can get the mail line in the middle of the turn (D51 u). [phase5:73] (2026-12-08: confirmed live on 2.4.3: the synthetic line goes before the second prompt, in the same execution.)
- OC-11 (D75 aa 3): step a of OC2-LIVE proves `zygo status` only in a shell that has `ZYGO_SESSION_DIR`; a second shell without the session environment prints no `session:` line. Check what the contract means by a second shell, and measure it. [phase5:133] (2026-12-08: `env -u ZYGO_SESSION_DIR zygo status` prints no session line.)
- PS-3: premise scripts default `TMPDIR` to a folder under HOME (`<test-tmp>` in briefs); Claude Code then reads each parent-folder `CLAUDE.md` of the owner; `run-PP1.sh` now refuses it; other premise scripts and briefs should use a scratch folder outside HOME. [phase5:185]
- PS-3: the PP1 name pattern of `run-PP1.sh` also matches after an escaped `\n` in JSON (`npp1-plugin:pp1-style` in `fixtures/claude-code/pp1/summary.txt`); start the pattern at a word boundary. [phase5:186]
- Completion review H1 follow-up: `check-premises.sh` and `forbidden_content` did not find the local home path in `docs/work/phase5/decisions.md` (the name scan is skipped when `N2_FORBIDDEN_NAMES` is unset). Make the local scan cover `docs/work/`. [phase5:209]
- AP-3 (for AP-4, AP-17): a user layer cannot remove a built-in route; routes merge by (model, provider), so a user `[[model]]` with a built-in id keeps the built-in `anthropic` route first and the user's routes follow as fallbacks (`crates/zygo-config/src/layers.rs:369`). The only control is to replace or disable `[provider.anthropic]`. [phase6:11]
- AP-3: a user `[[model]]` that replaces a built-in model whole loses the built-in `[model.facts]` (behaviour before this program). [phase6:12]
- AP-9: the resume command printed for a pool member (`crates/zygo/src/cmd/client/claude_code.rs:150`) runs on the config's roles; no flag expresses the pins. `ws run` applies them. [phase6:54]
- AP-15: `zygo auth <claude provider> rm` refuses the directory that `CLAUDE_CONFIG_DIR` names, so in a session started with `claude_account = "work"`, `rm work` is refused (`crates/zygo/src/cmd/auth.rs:405`). [phase6:62]
- PH-4 (low): the serve sync route (`crates/zygo-proxy/src/routes.rs:191`) copies the server's `plugin_set` id to the client, whose `plugin_sets` has no rows for it; `query::plugin_sets` shows the id with no plugin list. [plugin-host:15]
- PH-5 (low): tests in `crates/zygo-plugins/tests/snapshot.rs:833` copy the 397 MB test binary to the temp folder; they fail when `/tmp` is nearly full. [plugin-host:31]
- PH-19 (low): the PH5 mock adds about 40 ms per request after the first on a connection; both arms have it, so the absolute PH5 times are not real-world latency. [plugin-host:71] (2026-12-08: `scripts/premises/mock_upstream.py` never sets `TCP_NODELAY` on the accepted sockets.)
- PH-22 (low): conformance row WA-3.4 lost its import-wake evidence, because evidence must be under `crates/` (`crates/zygo-core/tests/conformance/model.rs:643`). [plugin-host:93]
- PH-22 (low): mail test targets are slow under load: `mail_remote_cli` 240 s, `mail_sync_cli` 120 s; plugin `shared_world` builds a fresh setup on each call. [plugin-host:98]
- PH-23 (low): `workspace_approve.rs` test children inherit the real session's `ZYGO_PANE`, `ZYGO_URL` and others; only some are cleared. [plugin-host:106]
- PH-24 (medium): flaky under parallel load after a plugin rebuild: `crates/zygo-hooks/tests/hook_render_sites.rs` `work::claims_*` and `crates/zygo-work/tests/collection.rs:1495` gave no hook output; pass on rerun. [plugin-host:114] (2026-12-08: the 50 ms limit of a hot point is wall-clock time (`Epoch::Ticker`) and includes the instance creation.)
- PH-24 (low): in a session without zygo-work in `plugins.json`, `zygo plan` and `zygo lead-edit` say "the plugin zygo-work is not loaded"; there is no user-config fallback for these verbs. [plugin-host:116]
- PH-25 (low): `scripts/test-check-premises.sh` takes about 3 min per run and has no option to run one case; above the 10 s per-test limit. [plugin-host:120]
- PH-26 (low): the pin's name scan skips a person name equal to a part of a kept plugin name (`crates/zygo-plugins/src/builtin.rs` `name_hit`, `RELEASE_ACCOUNT` line 55); tests added outside Files in `crates/zygo-plugins/tests/builtin.rs` from line 393. [plugin-host:127]
- fix3 (low): `codex_list` (`crates/zygo/src/cmd/auth.rs:823`) does not resolve linked account folders as Claude `list` now does. [plugin-host:160]

## Closed in the consolidation

- phase5: fixed 20 (23, 25, 35, 53, 54, 57, 63, 64, 66, 74, 76, 88, 89, 94, 95, 98, 130, 172, 189, 203); obsolete 12 (8, 9, 41, 52, 90, 91, 92, 105, 129, 147, 159, 169)
- phase6: fixed 4 (13, 35, 61, 66); obsolete 17 (14, 17, 24, 27, 28, 30, 31, 32, 37, 38, 39, 44, 48, 53, 58, 64, 69)
- plugin-host: fixed 20 (19, 22, 24, 32, 35, 43, 48, 51, 56, 65, 66, 80, 88, 123, 126, 132, 139, 155, 156, 157); obsolete 4 (59, 77, 113, 138)
- quota-hud: fixed 0 (); obsolete 0 ()
- plugin-host:140 (high, R3, the session folder as a read-write root of `zygo-workspace` and `zygo-work`): refuted in the phase7 triage of 2026-12-06; fixed by a37a8e58 (plugin-host fix pass 2). No phase7 node (`docs/work/phase7/design.md` §2 item 1).
