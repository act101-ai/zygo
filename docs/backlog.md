# Backlog

This is the global backlog of the project. Each program adds the findings that it does not fix, one line each. A batch program takes its lines from here, and its delivery removes the lines that it closed. Before 2026-12-08 this file was `docs/work/phase7/backlog.md`.

Consolidated 2026-12-06 from the docs/work/phase5, phase6, plugin-host and quota-hud backlogs. Each line keeps its original text. The `[source:line]` tag names the old file and the line in it; git history keeps the old files. The classes come from a read-only check against `phase-7` on 2026-12-06. On 2026-12-08 a check against `main` at f87ab1d5 removed 76 lines (the work was done, the item no longer exists, or the line repeated another) and decided each Unsure line by a run or a code read. On 2026-12-08 the operator dropped 73 more lines; each has a row in `docs/work/phase11/decisions.md` (D5 to D77).

## Planned


## High

## Medium

### auto-tmux

- medium: `--continue` and the resume picker give a new name, not the earlier one: the session text and the status line get the name before the first hook records the agent session id [crates/zygo-hooks/src/workspace.rs:565]

### token-hygiene

- medium: zygo config check does not inspect shadowed [learn] capture values across lower-precedence config layers when overridden by a valid higher layer [crates/zygo-config/src/check.rs:466]
- medium: guard_friction records the triggering tool itself as next_category on Level::Notify guards instead of waiting for the following tool call [crates/zygo-work/src/guards.rs:370]
- medium: remaining host child-process String::from_utf8_lossy call sites (repo_file.rs:242, check.rs:387, doctor.rs:188, identity.rs:266, repo_def/read.rs:202) are not yet migrated to decode_console_bytes [crates/zygo-config/src/repo_file.rs:242]
- medium: plugins/zygo-workspace copy of zc::repo_def ignores .zygo/filters.toml in directory scanning and digest hashing (read.rs:288, digest.rs:10) [plugins/zygo-workspace/src/zc/repo_def/read.rs:288]

### verification-gate

- medium: CI does not run the two `#[ignore]` tests against the real ci-verify runtime (`mod real`), so a changed interface shows only as `unknown` results [crates/zygo/tests/verify_cmd.rs:805]

### operator-reports

- medium: the HUD notice `plugins missing: zygo plugins sync` also shows when a synced default-set plugin is refused at load (for example `zygo-work` refused the right `work_units` by a binary built with no marketplace pin); sync does not fix that, and the notice names neither the plugin nor the reason [crates/zygo-hooks/src/statusline/plugins.rs:271]

### backlog-remediation-8

- MCP server (medium): one plugin instance per plugin and session for `zygo mcp`; the proxy stage has an instance pool (PH-15), the MCP server has none (backlog-remediation-8 D7). [docs/work/backlog-remediation-8/decisions.md:13]
- §19 scenario #13 at full size has no walk: a native walk of 1200 messages (four sync passes) took 36–47 s, over the 10 s test limit; the scaled binary walk `no_mail_content_after_import_and_prune_cap` (520 messages) checks it. [plugins/zygo-mail/tests/no_content.rs:1]
- Conformance WA-3.3 (claude-code, opencode) names five wake tests that moved into the plugin zygo-mail; the generator drops them silently, and the evidence rule accepts only paths under `crates/`, so the plugin wake tests cannot be cited. [docs/conformance/claude-code.toml:523]
- Conformance assessments (low): the percentages and scores in `docs/conformance/assessments/pi.md` and `codex-passthrough.md` still include the three standard criteria of A-15 (removed 2026-12-10 with the lead edit limit); the per-criterion credits are not derivable from `docs/conformance/assessment/*.toml`, so recompute them by hand. [docs/conformance/assessments/pi.md:7]
- Host import `work-units.read-file` has no caller since the lead guard removal (2026-12-10); remove it at the next host interface version (the WIT interface is versioned), and then fix the `work_units` right text in `crates/zygo-plugin-host/src/rights.rs:104` (it names `read-file`). [crates/zygo-plugin-host/src/imports/work.rs:92]

## Low

### auto-tmux

- low: after a crash of the launcher, the environment file of a launch (mode 0600) can stay until the next wrapped launch [crates/zygo/src/cmd/auto_tmux.rs]
- low: a folder name that ends with `;` makes the wrapped launch fall back with a tmux error that does not name the cause; `up` has `check_separators` [crates/zygo/src/cmd/auto_tmux.rs]
- low: a wrapped launch takes no `op.lock`, so one at the same moment as `zygo up` can leave the phase `building` until the next repair [crates/zygo/src/cmd/auto_tmux.rs]
- low: when the release of the environment file fails, the workspace stays `up` with a window that ends itself [crates/zygo/src/cmd/auto_tmux.rs]
- low: with a team server, each launch reads the team config one more time before the tmux decision [crates/zygo/src/cmd/auto_tmux.rs]
- low: the lock of a folder session is taken with no time limit [crates/zygo/src/cmd/auto_tmux.rs]
- low: `plugin_parity` compares text, not behaviour, for the grouped-session code [crates/zygo-workspace/tests/plugin_parity.rs]
- low: `zygo up` prints "restored the saved layout of loadout " with no name for a workspace that a wrapped launch made [crates/zygo-workspace/src/up.rs]
- low: repair kills the whole tmux session group, also a session that the user put in the group [crates/zygo-workspace/src/repair.rs:180]
- low: `zygo restore` of a named session has no test of its own; tmux 3.2, the minimum version, is not tested for grouped views [crates/zygo/src/cmd/restore/mod.rs]
- low: three ignored tests fail: two because login mode does not work in Claude Code's bare mode, one on a bad `--agents` value [crates/zygo/tests/workspace_member.rs:579]
- low: when a loadout name moved to a newer session of the pane, a resume of the older session gets a new name, and its unread mail stays under the old key [crates/zygo/src/cmd/member.rs]
- low: only the sweep of a wrapped launch removes ended pane records; `zygo up` and `zygo down` keep them, so they can add up [crates/zygo/src/cmd/auto_tmux.rs]

### notional-cost

- low: `--daily --json` serializes `requests_with_tokens` from `DailyRow`, while default top-level, `by_role_model`, and `--plugins --json` omit it, preventing JSON consumers from distinguishing `$?` from `$0.0000+` when zero-token requests are present [crates/zygo/src/cmd/usage.rs:265]
- low: `list_prices` keeps a duplicate `OnceLock<Catalog>` using `catalog.get(id)` instead of reusing `zygo_config::builtin::catalog()` and `Catalog::route_prices`, causing duplicate allocation and no `upstream_model` lookup for team list prices [crates/zygo-proxy/src/forward.rs:225]
- low: `preview_doctor_in_a_session_renders_the_segments_of_its_plugins` fails under an 80-column controlling `/dev/tty` when `target/plugins` is built because `status_width` prefers `tty_columns()` over `COLUMNS=400` [crates/zygo/tests/usage_doctor.rs:2281, crates/zygo-hooks/src/statusline/width.rs:34]

### agy-proxy

- `crates/zygo-config/src/check.rs:1069`: `p.profile.as_ref().is_some_and(|name| !cfg.profile.contains_key(name))` emits an `"unknown profile"` warning even when `profile = "none"`, though `"none"` means no profile (`crates/zygo-config/src/profile.rs:55`).
- `crates/zygo-proxy/src/forward.rs:438`: `genai_client::request` runs once before candidate fallback using the first non-Claude candidate's `Target`, while `Encoder` uses the actually served candidate's `Target::of(c)`; on fallback, incoming `thoughtSignature` values bound to candidate 1 would be dropped.
- `crates/zygo-core/src/client/antigravity.rs:16`: `refuse_below` is `None` while `min_version` is `"1.6.1"`; AP§8.4 notes that an agy version below the minimum stops a launch in proxy mode.
- `crates/zygo-proxy/tests/genai_route.rs:367`: comment still says `agy` keeps `ClientSpec.dialect = None` until N6 (stale comment after N6).
- `crates/zygo-launch/src/client/agy/mod.rs:608`: `picked_model` still returns `None`, so a CLI `--model <role>@<provider>` flag is not inspected by `launch_mode::decide`.
- `crates/zygo-launch/src/launcher.rs:1035`: launch-time `bind_agy_identity` only inspects `--conversation` / `--conversation=`, not `-r` / `--resume` / `--resume=`.
- `crates/zygo-launch/src/launcher.rs:1320`: `native_resume` for `agy` only inspects `--conversation` / `--conversation=` / `--continue` / `-c`, not `-r` / `--resume` / `--resume=`.
- `crates/zygo/tests/transport_resume.rs`: `transport_next_start_override` does not clear `ZYGO_AGENT` when running `zygo transport` against a minimal session dir without `view.json`.
- `crates/zygo/src/cmd/transport.rs:10`: `zygo transport` silently bypasses refusal when `view.json` is absent or unreadable instead of falling back to `ZYGO_AGENT`.
- `crates/zygo-proxy/src/translate/genai_client.rs:342`: `attempt_body` skips `facts::apply` on `ModelRoute::Genai` for same-dialect `anthropic` upstreams, forwarding `temperature`/`top_p` even when `facts.sampling == false`.
- `docs/conformance/agy.toml:359`: `A-14.1` reason says `"SessionText is Unavailable on agy"`, contradicting `antigravity::SPEC.session_text = SessionText::StartHook`.
- `crates/zygo/src/cmd/hook.rs:430`: `record_agy_proxy_mode` does not resolve relative `HOME` against `cwd` when normalizing `Key.store`.
- `crates/zygo-launch/src/launcher.rs:1030`: `bind_agy_identity` scans past `--`, does not skip value-taking flags, ignores `-r`/`--resume`, and binds earlier `--conversation` flags before the last one.
- `crates/zygo-core/src/client/antigravity.rs:78`: `ARG_FLAGS` does not list `--hub-port`, `-i`, or `--prompt-interactive` from `fixtures/agy/help.txt`.
- `crates/zygo-proxy/src/translate/genai_client.rs:116`: `convert_contents` checks unanswered `functionCall` parts on transition to a new `model` turn, not if `contents` ends on an unanswered `functionCall`.

### token-hygiene

- low: append_private_file and read_jsonl_file omit O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC after lstat [crates/zygo-redact/src/learn.rs:330]
- low: shaper_readback skips learn-state/shaped on size_view in trim.rs while results.rs usage.db fallback only filters shaper == "size" [crates/zygo-hooks/src/trim.rs:195]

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
- (low, UP-1 plan D-a) The start check does not prompt at or below `skip` (K§12 "U"), but `update_state` `pending` hides only the version equal to `skip`; when the release source goes back below the skipped version but stays above the running one, the HUD shows an update and the start check does not prompt. Spec gap. [phase5:33]
- UP-2 review L1 (2026-12-01, for UP-7): panes that `zygo up` starts in the same second tick at the same offset; when the throttle expires each makes a GET. Add jitter to the first tick, or read `checked_at` again under the lock before the GET. [phase5:47]
- OC-3 plan D-f (2026-12-01): the older OpenCode preflight tests and the end-to-end launches read the host's real `/etc/opencode` (and the macOS system path); a developer machine with that file can fail them. Route every test through `preflight_in` with a temp root, or give the launcher a test-hooks root. [phase5:55]
- FM-17 review (2026-12-01): with no session view and no override, the `work_units` gate in `crates/zygo-work/src/guards.rs` loads the config a second time, after `run_with` already loaded it. The result is the same; pass the loaded config to save the read. [phase5:65]
- WS-6 (D65 n): the line references of `docs/specs/2026-12-01-workspace-slice-design.md` are old; for the spec owner. To `up.rs`: item 7 now after `up.rs:1873`, item 8 after `up.rs:1569-1572` [phase5:106].
- SL-13 review L4, SL-16 review L2 and L4: the git (2 s) and plan read (200 ms) budgets of the `plan_cmd` tests: the `plan_cmd.rs` tests 8, 11, 15, 16, 17 and `cmd::plan` unit tests 22 and 24 need git to finish in 2 s and the plan read in 200 ms; under load they can give `plan: none` or a missing part. Option: a time seam for tests. [phase5:118] The `planlines_status_*` tests that expect `FX` depend on the same budgets (D72 l, no retry); the budget-past premise is proved only at the `current_with` level (`plan.rs` `planverb_git_budget_past_gives_the_report_lines_only`). [phase5:120]
- SL-16 review L1: `crates/zygo/tests/plan_cmd.rs` `Place::status`/`Place::ctx` call `status::run` in the test process: git runs without the hygiene of `Place::child` (no `GIT_CEILING_DIRECTORIES`; inherited `GIT_*` and `ZYGO_WORK` kept). With `GIT_DIR` set, or a `TMPDIR` inside a work tree with exactly one open program, the tests fail. Option: run `run` in a child process. [phase5:119]
- OC-11 review L4: the OpenCode TUI footer shortens paths with `…`, so `scrub.py` leaves pieces of the scratch path (`/…/oc11-l…/live-<pid>/oc21/repo`) in the pane fixtures; no personal data, but the scrub does not cover the form. Same for UP-6 (`/…/zygo-te…/pu2/…`). [phase5:134]
- SL-15 review L3: in `scripts/premises/live-hud-probe.sh --only SL-PS1`, an early exit of Claude Code is reported as a 60 s timeout (`not-run`), not the real reason: the `tmux_claude` script (`lib.sh:847`) writes no `prb-exit:` text for `prb_wait`. [phase5:139]
- HC-12 review L2-L4: `module_report` does not set `PRAGMA query_only` (a future writing `MetricFn` would hold the write lock and be rolled back silently); RP3 failed on a UNIQUE constraint, not on the byte compare; the item 23 test takes its expected values from `Store::report` (same `savings_in`), with no hand-computed value. [phase5:160]
- SL-19 (D100 j): HUD OP15 (3) on the SL texts `update <new>` (segment 16, K§6.5.5) and `r<n>` (plan.round, SL§6.8): no approved glyph; the operator names one glyph for each (Nerd and plain), or keeps the text. [phase5:214]
- SL-19 review L3: no live premise checks that the plain glyphs `▣ ◔ ↺ ◷` show as 1 cell in Claude Code; `▣` U+25A3 is East Asian Width Ambiguous. Add them to the PH6 / SL-PS1 probe rows. [phase5:216]
- SL-19 round 1: the new `has_data` pattern of `scripts/premises/live-hud.sh` has no offline test and has not run on a real pane. [phase5:217]
- Floor (ignored tests, fails on origin/main too): (1) `serve_cli` `server_error_text_prints_as_one_line` and `config_reads_the_team_layer` expect one stderr line; `zygo config show` also prints `zygo: workspace files were not read (git not found); not shown`, because the helper starts the binary with no git on PATH. Allow that line or put git on the helper PATH. [phase5:218]
- 41b: the `slice` key of a loadout is not documented (from line 41; README no longer lists the keys) [phase5:41b]

### phase6

- AP-1: PA5 is not tested on macOS (Keychain login) or with the model-row variables (`ANTHROPIC_DEFAULT_*_MODEL`, `CLAUDE_CODE_SUBAGENT_MODEL`). [phase6:9] (2026-12-08: no CI job or record covers macOS.)
- AP-2: `docs/premises.md:7` Codex minimum is `0.172.0`; PA1 to PA3 ran on 0.173.0. [phase6:16] (2026-12-08: the login rows PA1-PA3 and PQ2 ran on 0.173.0 only; raise the minimum or record a 0.172.0 run.)
- AP-10: a shell `CLAUDE_CONFIG_DIR` also wins over the profile field `claude_account`, with no line that says so (`crates/zygo-launch/src/launcher.rs`, `fn claude_account`); the launcher cannot tell it from `--config-dir` (`crates/zygo/src/cmd/client/claude_code.rs`, `set_config_dir`). [phase6:57]
- AP-15: no fixture pins the Claude Code login file name; `zygo auth claude list` uses `.credentials.json` from `docs/live-checks.md` (PR1) and `crates/zygo-workspace/tests/pool.rs:93`. [phase6:60]
- phase7 review (2026-12-07): `scripts/check-premises.sh:33` `AIDS` does not include PA7, and the script accepts no `open` result for PA rows; the PA7 row in `docs/premises.md` is not checked against `fixtures/codex-login/lock/result.json`. [phase7 review 5]

### plugin-host

- PH-8 (low): `query::plugin_sets` (`crates/zygo-usage/src/query.rs:179`) takes no session filter; `zygo usage --plugins --session` regroups the session's rows in `crates/zygo/src/cmd/usage.rs:303`. [plugin-host:18]
- PH-1 (low): an off plugin returns `Absent` with the kind of the fault that turned it off; `FaultKind` has no `Off` kind (`crates/zygo-plugin-host/src/host.rs:292`). [plugin-host:21]
- PH-2 (low): old `.cwasm` files are never deleted after an engine or digest change (`crates/zygo-plugin-host/src/cache.rs:146`). [plugin-host:23]
- PH-3 (low): no test loads a plugin built against an earlier WASI `0.2.x` than wasmtime 51's `0.2.12`. [plugin-host:28]
- PH-7 (low): an existing precompiled file is not rebuilt at launch (`crates/zygo-launch/src/plugin_host.rs:102`); a bad file is compiled again by the process that loads it. [plugin-host:33]
- PH-7 (low): `guard_level` in the session facts is empty (`crates/zygo-plugin-host/src/session.rs:96`); the guard call passes the level. [plugin-host:34]
- PH-10 (low): no slash form for plugin verbs (`crates/zygo/src/cmd/plugin_verbs.rs:196`); plugin verbs skip the start sweeps (`crates/zygo/src/cmd/mod.rs:609`); `zygo help` prints load lines on each call. [plugin-host:39]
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
- fix pass (low): `first_party_fallback` (`crates/zygo/src/cmd/plugin_verbs.rs`) loads the built-in config by pointing the config path at a missing file; the `work_units` refusal text does not name the first-party rule (`crates/zygo-plugin-host/src/imports/work.rs`); `zygo doctor` outside a session now compiles the selected plugins for the preview (`crates/zygo/src/cmd/doctor.rs` `preview()`). [plugin-host:144]

### phase11

- The CI `check` legs on macOS and Windows have no Rust cache; their time on a PR run is not measured yet [.github/workflows/ci.yml] (found in CI-1) [phase11:6]
- OC-PARSE stays `fail`: the live check expects `run -mzygo/code` to give a model, and OpenCode 2.4.3 refuses it (P3) [docs/live-checks.md] (found in OP-1) [phase11:13]
- A TUI launch with `--model zygo/lead run hi` removes the pick and walks again, so the rest becomes a `run` launch with the token first (`--session=ses_1 run --standalone hi`); OpenCode 2.4.3 refuses `--model` at the root [crates/zygo-launch] (found in OP-1) [phase11:16]
- `call_bounds.rs` does not exercise `spawn.run-until` and `git-ext.run-until`, which share the bounded helper [crates/zygo-plugin-host/tests/call_bounds.rs] (found in HH-2) [phase11:19]
- The full `all` part of `run-opencode.sh` was not rerun after the new `session.deleted` delete step; `v2_probe.py` lists `session.deleted` as a 1.x name [scripts/premises/opencode/v2_probe.py:515] (found in OP-2) [phase11:22]
- `zygo plan` in a bare repository has no test: its behaviour depends on `Checkout.main_root` being absent [crates/zygo/src/cmd/plan.rs] (found in SL-1) [phase11:26]
- `/model lead` in a zygo session writes `lead` as the default model; while the session runs, a plain `claude` in the same config folder sees the role name (backlog-remediation-7 H2 closed the killed-launcher part) [fixtures/claude-code/live/pa9/result.json] (found in LM-1) [phase11:27]
- `live-mail.sh --en1` accepts a stale `ZYGO_BIN` that loads the wrong plugin set [scripts/premises/live-mail.sh] (found in ML-4) [phase11:30]
- The session runtime spec still names the verbose row 1 groups, drop order and example bytes that SL§12 removed [docs/specs/2026-11-24-session-runtime-design.md:90] (found in SP-1) [phase11:36]

### backlog-remediation-5

- With no `[serve]` token, `zygo config check` passes a config file that repeats a built-in subscription entry or route; the server refuses it (`serve_faults_in` with or without a token) [crates/zygo-proxy/src/serve.rs:116]
- Unused import `esc_lines` gives a compiler warning [crates/zygo/src/cmd/hook.rs:14]
- F1: no test covers a link or FIFO at `verbs.log.lock` or `verbs.log.1`; a link at the lock path stops the roll for good with no message [crates/zygo-plugin-host/src/session.rs:65]
- F16: the zygo-mail Rights cell of PH§6.1 lacks `right config mail`, and `right inherit_env zygo tmux` and `right zygo_verbs mail` are not the approval words (`right exec <p> (full environment)`, `right exec zygo <verb>`); the zygo-workspace cell (`:106`) is not checked against its manifest [docs/specs/2026-12-03-plugin-host-design.md:108]
- F11: the new test sits between the `/// W§9.3 step 1, OP11` doc line and `NOT_IN_SAME`, so the line documents the test [crates/zygo/tests/slash_parity.rs:25]
- F7: the forget probe still draws the random `created` token in `Workspace::new` and then clears it; no reader is affected [crates/zygo-workspace/src/admin.rs:885]
- F10: `copy_part` is public only for a test; its "caller holds the store lock" rule is not enforced [crates/zygo-launch/src/plugin_host.rs:153]
- F3: the test does not run the `zygo config check` call site and has no case for a route equal to the built-in one [crates/zygo-config/tests/check_table.rs:220]
- F16: no case of `scripts/test-check-premises.sh` shows that a PQ2 row with result `facts recorded` now fails [scripts/check-premises.sh:383]
- F15: `nope[1m]@anthropic` (unknown base model) and `lead[1m][1m]` (no provider) still get the reorder hint [crates/zygo-proxy/src/resolve.rs:63]
- F6: the time-out compare in `admin.rs` is a prefix match on message text, because `SessionAnswer::Error` holds only a string [plugins/zygo-workspace/src/admin.rs:347]
- F8: the test treats a head entry as external when its `source` is a JSON object; no file states that rule [crates/zygo-config/tests/pin.rs:123]

### backlog-remediation-6

- G12 P1: no live premise proves the `.claude.json` key form that Claude Code reads for the trust answer; zygo writes every form (D15). Needs a live premise run in `scripts/premises/`. [backlog-remediation-6:G12]
- G12 P2: a running Claude Code that rewrites `.claude.json` from an old copy after zygo's rename drops zygo's trust entries; the re-read before the rename covers only writes during zygo's write (`crates/zygo-launch/src/client/claude_code/trust.rs`). [backlog-remediation-6:G12]
- G12 P3: the Windows key form of the trust entry (native path, `\\?\` prefix stripped) is not recorded and not tested on Windows. [backlog-remediation-6:G12]
- G12: the atomic rename of `.claude.json` gives the file the owner of the zygo process; a file owned by another user loses its owner (`trust.rs`). [backlog-remediation-6:G12]
- G7: team plugin sessions run with `NoLog`, so a team plugin that does not compile gives no server log line; the refusal is visible only through `SessionStages::refusals()` (`crates/zygo-proxy/src/plugin_stage.rs`). [backlog-remediation-6:G7]
- G10: the step where `SessionOpts` turns a `None` secret policy into the default has no test (`crates/zygo-plugin-host/src/session.rs:317`). [backlog-remediation-6:G10]
- `crates/zygo/src/cmd/hook.rs:14`: unused import `esc_lines` gives a build warning. [backlog-remediation-6:G2]
- Review 4 (low): in a session, `zygo status` calls `current::resolve`, which runs the source lookups (up to 2 s) for a value it only needs `.unit()` of; `resolve_unit` (`crates/zygo-work/src/current.rs:99`) fits. The live value prints the unit form (`branch:feat-x`), the fallback the raw form (`branch:feat/x`) (`crates/zygo/src/cmd/status.rs:86-87`). [backlog-remediation-6:review]
- Review 5 (low): the OpenCode preflight does not refuse a V1 permission object with a `*` key (`{"*": "allow"}`) or a native rule with a glob action other than `*` (`ed*`); both can lift zygo's edit deny (`crates/zygo-launch/src/client/opencode/mod.rs:948-955`). [backlog-remediation-6:review]
- Review 6 (low): `TeamStages` holds one mutex across each compile, so a session with cached components waits on another plugin's compile; a compile `Err` (also one not caused by the bytes) is cached until the next reload (`crates/zygo-proxy/src/plugin_stage.rs:160-170`). [backlog-remediation-6:review]
- Review 8 (low): `EN1_PROC` comes from the caller's environment, so a leftover value points the `--en1` isolation check at a made-up tree (`scripts/premises/live-mail_lib.sh:4`); `live-mail_test.sh` is not run by CI (`.github/workflows/ci.yml:243`). [backlog-remediation-6:review]
- Review 9 (low): the `trust_*` tests do not cover a rename or temp-file failure, the `PWD` key, a missing file in a folder that does not exist yet, or a `zygo up` pane path (`crates/zygo-launch/tests/claude_code.rs`). [backlog-remediation-6:review]

### backlog-remediation-7

- Background timing of the call-end member record (a late-started group killed at stop) is unproven in a real Claude Code run. [crates/zygo-hooks/src/bg.rs:post_tool]
- The overlap guard for the default model (D5) is proved only with a stub agent; two real Claude Code sessions on one config folder were not run (H2 premise P4). Windows keeps the per-session restore (D11), so the overlap defect stays open there. [crates/zygo-launch/src/client/claude_code/model_default.rs]
- For a run_in_background Bash call, PostToolUse likely fires at launch, so the call-end member record adds nothing over the 2 s rule; no fixture shows a background PostToolUse. [crates/zygo-hooks/src/bg.rs:post_tool]
- On a host with no /proc (macOS), `reap` runs `ps` once or twice for each line of a members file; a build that leaves many dead ids makes the SubagentStop hook slow. One `ps -A` snapshot per record would bound it. [crates/zygo-hooks/src/bg.rs:510]
- The trust lock file `<target>.zygo-lock` stays in Claude Code's folder (next to `.claude.json`), while the model-default record keeps zygo state in zygo's cache folder; a lock under `<cache>/trust/` would match that rule. [crates/zygo-launch/src/client/claude_code/trust.rs:124]
- Conformance evidence for the workspace hook rules moved to `plugins/zygo-workspace/tests/hook.rs`, which the evidence rule (under `crates/`) cannot name; Claude Code WA-3.1 now rests on premise PM1 alone, and WA-2.4, WA-3.2, WA-3.4 (both agents) and OpenCode WA-2.1, WA-3.3 lost test rows. Allow plugin test evidence or add `crates/` tests. [docs/conformance/claude-code.toml]

### zygo-restore

- The `.zygo.toml` ignored-section warning does not list `[restore]` among the sections the repository file may set; eight test files pin the text. [crates/zygo-config/src/layers.rs:614]
- `record_agent_session` reads every restore record (`RestoreStore::list`) on each OpenCode request; a `set_agent_session_if_none` that reads one file would cut that. [crates/zygo-core/src/restore_record.rs]
- An OpenCode session whose model is outside `zygo/` calls no `session-start` hook, so its record gets no agent id and restores as a new session (D5). [crates/zygo-launch/src/client/opencode/opencode-plugin.js:295]
- `esc_lines` is an unused import (compiler warning); it predates this program (commit 19768f4a). [crates/zygo/src/cmd/hook.rs:14]
- Konsole `--new-tab` and gnome-terminal `--tab` calls made in fast order can open a window, not a tab, when the first instance is not up yet. [crates/zygo/src/cmd/restore/terminal.rs]
- `ZYGO_RESTORE_OF` is not on the child-environment denylist, so the resumed agent inherits it; a nested launch would try to close an already closed record. [crates/zygo-launch/src/env.rs]
- No stub-launch test drives the launcher from `ZYGO_RESTORE_OF` to the close of the old record; unit tests cover `close_restored` only. [crates/zygo-launch/tests/stub_launch.rs]
- On macOS (no `XDG_RUNTIME_DIR`), restore uses tmux's default server; a later `zygo up` for a repository with no saved workspace can then hit `not_owned`. [crates/zygo-workspace/src/up.rs:1516]
- A user `--session-id X` in the recorded arguments is kept at resume, and Claude Code may refuse an id that already exists. [crates/zygo/src/cmd/restore/plan.rs]
- `zygo session find <folder>` finds a live session only through its restore record; a live session folder holds no working folder, so a live workspace pane does not match. [crates/zygo/src/cmd/session.rs]
- `zygo down` closes the restore record before it sends the signal; if `sigterm` fails, the session keeps running with no record. [crates/zygo-workspace/src/down.rs:896]
- `--name` is not kept in the record's launch flags, because a resume would hit `NameHeld` while the old direct member holds the name. [crates/zygo-launch/src/launcher.rs]
- `--discard` of a record that is being resumed (marked within `RESUMING_SECS`) is refused; it may be too strict for a discard. [crates/zygo/src/cmd/restore/mod.rs]

## Live (moved from Unsure on 2026-12-08)

- (low, EN-2 plan) Run the live check LC_EN again after EN-7, so that the member name in `zygo workspace` is measured and not only a note. [phase5:21] (2026-12-08: run failed 1 of 5: `live-mail.sh --en1` does not install the default plugin set, and the line has no member name (`plugins/zygo-workspace/src/admin.rs:466`).)
- Flaky test (2026-12-01, seen in the FM-29 lead acceptance run, load average about 50): `crates/zygo/tests/definition_hooks.rs` `unix::h0_the_log_predicate_and_the_tripwire_see_a_definition_read` failed at `:1222` (no `OUTPUT` line in `o.git` of the `zygo doctor` run); it passed when run alone at the same commit. FM-29 does not touch that path. Find why the output capture of the `bin/git` wrapper can miss a line under load. [phase5:61] (2026-12-08: passes alone; the cause is not found.)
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
- PH-22 (low): conformance row WA-3.4 lost its import-wake evidence, because evidence must be under `crates/` (`crates/zygo-core/tests/conformance/model.rs:643`). [plugin-host:93]
- PH-22 (low): mail test targets are slow under load: `mail_remote_cli` 240 s, `mail_sync_cli` 120 s; plugin `shared_world` builds a fresh setup on each call. [plugin-host:98]
- PH-23 (low): `workspace_approve.rs` test children inherit the real session's `ZYGO_PANE`, `ZYGO_URL` and others; only some are cleared. [plugin-host:106]
- PH-24 (low): in a session without zygo-work in `plugins.json`, `zygo plan` says "the plugin zygo-work is not loaded"; there is no user-config fallback for this verb. [plugin-host:116]
- PH-26 (low): the pin's name scan skips a person name equal to a part of a kept plugin name (`crates/zygo-plugins/src/builtin.rs` `name_hit`, `RELEASE_ACCOUNT` line 55); tests added outside Files in `crates/zygo-plugins/tests/builtin.rs` from line 393. [plugin-host:127]
- AP-P4 (deferred): capture a real `googleSearch` request from `agy` and verify a reply shape `agy` accepts (AP§14 P4). [docs/specs/2026-12-22-agy-proxy-design.md:413]
- AP-P5 (observed): on `agy` 1.6.2, `--effort none`, `xhigh`, and `max` are rejected for gateway model `"lead"` (`exit 1`); only `low`, `medium`, and `high` emit `thinkingLevel`. [docs/premises.md:155]
- AP-P6 (deferred): `agy` 1.6.2 sends distinct `labels.cascade_id != labels.root_cascade_id` for `invoke_subagent`, but the proxy does not yet emit per-subagent `usage.db` rows (AP§12, AP§14 P6). [docs/specs/2026-12-22-agy-proxy-design.md:415]
- AP-P7 (observed): on `agy` 1.6.2, `inputTokenLimit: 10000, outputTokenLimit: 32000` fails `checkpoint config validation` (`MaxTokenLimit`) and `45000`/`4000` fails `maxMessageTokens must be positive, got 0`; `200000`/`32000` compacts automatically at `190000`. [docs/premises.md:155]
- AP-P8 (unverified): no `:generateContent` call or separate title request was observed in `agy` 1.6.2 print mode (`gateway-title.json` also used `:streamGenerateContent?alt=sse`); non-print functions that use `:generateContent` and untested F15 model names remain unverified (AP§14 P8). [docs/specs/2026-12-22-agy-proxy-design.md:417]

## Closed in the consolidation

- phase5: fixed 20 (23, 25, 35, 53, 54, 57, 63, 64, 66, 74, 76, 88, 89, 94, 95, 98, 130, 172, 189, 203); obsolete 12 (8, 9, 41, 52, 90, 91, 92, 105, 129, 147, 159, 169)
- phase6: fixed 4 (13, 35, 61, 66); obsolete 17 (14, 17, 24, 27, 28, 30, 31, 32, 37, 38, 39, 44, 48, 53, 58, 64, 69)
- plugin-host: fixed 20 (19, 22, 24, 32, 35, 43, 48, 51, 56, 65, 66, 80, 88, 123, 126, 132, 139, 155, 156, 157); obsolete 4 (59, 77, 113, 138)
- quota-hud: fixed 0 (); obsolete 0 ()
- plugin-host:140 (high, R3, the session folder as a read-write root of `zygo-workspace` and `zygo-work`): refuted in the phase7 triage of 2026-12-06; fixed by a37a8e58 (plugin-host fix pass 2). No phase7 node (`docs/work/phase7/design.md` §2 item 1).
