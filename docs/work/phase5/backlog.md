# Phase 5 Work Graph — Backlog

Open nodes waiting for a slot in graph.md. Never resume from this file.

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| SL-2 | Two lines: line 1 and the line 2 slot with its head; the compact/verbose style is removed; base-spec text | FM-11, FM-2, FM-12, SL-1, FM-7, FM-16, OC-7 | TODO | judgment | P5-2 |
| FM-10 | OpenCode adapter lists `CALLED` and `NOT_CALLED`, checked against the V2 plugin text | OC-7 | TODO | implementation | P5-16 |
| FM-23 | Module `statusline`: hook, verb, doctor check, config check and line 1 segments leave `base` | SL-1, FM-9, FM-13, FM-15, FM-16 | TODO | implementation | P5-28 |
| OC-8 | OpenCode 2 command line: flag tables, the TUI pick, `--yolo`, resume, `events_off` | SL-2, FM-10 | TODO | implementation | P5-36 |
| WS-5 | A workspace with a slice: own socket, checks before a write, server start through `systemd-run` | OC-8 | TODO | judgment | P5-43 |
| SL-3 | Settings path: the `statusline` object in user config, `view.json` and `overrides.json`; the key `line2` | OC-8 | TODO | judgment | P5-2 |
| SL-12 | MCP tool `plan_status` as a module contribution; the `status` event of the `work` hook; the Claude Code matcher | SL-11, FM-28, FM-5, FM-23, OC-8 | TODO | judgment | P5-7 |
| WS-6 | The cgroup check of a workspace with a slice: after the start, and at each `up` on a live session | WS-5 | TODO | judgment | P5-43 |
| SL-4 | Premise PS2: the row count changes between refreshes; the live script part; the latch only on "false" | UP-5, SL-3 | TODO | implementation | P5-2 |
| FM-24 | Module `workspace`: hook, verbs, doctor checks and config checks leave `base` | SL-12 | TODO | implementation | P5-28 |
| OC-9 | Minimum version 2.4.3: `refuse_below`, the end of the 2.x refusal, the doctor line | SL-12, SL-4 | TODO | judgment | P5-38 |
| SL-13 | Verb `zygo plan`: show, `report`, `clear`; the `plan:` and `report:` lines | FM-24 | TODO | judgment | P5-7 |
| OC-10 | OpenCode 2 evidence: fixtures and scripts renamed, grades again, `docs/premises.md` rows again | SL-13, OC-9 | TODO | implementation | P5-38 |
| SL-5 | Line 1 layout config: `line1`, `drop`, the derived drop order, the checks in three places | OC-9 | TODO | judgment | P5-3 |
| SL-16 | The plan lines of `zygo status` | SL-13 | TODO | implementation | P5-9 |
| FM-25 | Module `lead_edit`: `role-guard` hook, guard `lead`, verb and config check leave `base` | FM-17, SL-13 | TODO | implementation | P5-28 |
| OC-11 | Live run of `zygo opencode` on OpenCode 2.4.3 or later, with its record | OC-10 | TODO | implementation | P5-38 |
| UP-6 | Premise PU2: OpenCode 2.x under a zygo launch announces its own updates; its release source | OC-10 | TODO | implementation | P5-32 |
| SL-6 | Icon set key and colors by slot for both lines; the color value grammar | SL-5 | TODO | judgment | P5-4 |
| SL-17 | OpenCode: the lead check for `plan_status` in the V2 plugin; the report in `zygo status` | SL-16, OC-10 | TODO | implementation | P5-9 |
| UP-7 | Client update facts, the flag `[update.clients.<id>] announce`, the release sources, the client check | UP-6, SL-6 | TODO | judgment | P5-32 |
| SL-7 | Verb `zygo statusline`: five forms, `reset`, `--save`, the print form; the layers | OC-10, SL-6 | TODO | implementation | P5-5 |
| SL-10 | The hook collects the plan: `common_dir` in the git part of the cache, the 200 ms budget, no process | SL-6 | TODO | judgment | P5-6 |
| PS-1 | External plugin sources: the GitHub object form and each refused form with its line, the recorded pin, the source cache, the check of the tree, approval of each file; `zygo marketplace add` and `update`; base-spec §15.1, §15.3, §15.7, §15.8, A20, item 39a | UP-7 | TODO | judgment | P5-45 |
| SL-14 | Line 2 content and width: nine plan segments, `LINE_2`, the sentence and its age, four golden files | FM-25, SL-10 | TODO | judgment | P5-8 |
| PS-2 | The `output-styles/` part: store copy, the `output-style` code item, the style list, the Claude Code snapshot with no forced style, the fields `styles:` and `source:` of `zygo plugins list`; base-spec §15.1, §15.3, §15.7 | PS-1, SL-7 | TODO | implementation | P5-45 |
| SL-8 | Status line preview in `zygo doctor` | SL-7, SL-14 | TODO | implementation | P5-5 |
| SL-15 | Premise PS1: the four glyphs of line 2 have a width of 1 cell; the probe part; a plain word only on "false" | UP-6, SL-14 | TODO | implementation | P5-8 |
| FM-26 | Module `plan`: tool `plan_status`, verb `plan` and the nine line 2 segments; `Module::ALL` has the ten modules | SL-14 | TODO | judgment | P5-28 |
| SL-18 | Conformance: criteria A-9.8 to A-9.10 and their grades; §8.1 and K§6.2.2 text | SL-17, PS-2, SL-14 | TODO | mechanical | P5-9 |
| FM-30 | Close of the feature migration: the ten modules against the table of FM§6.1; no toggle read by a field | FM-27, FM-29, FM-14, FM-26 | TODO | implementation | P5-28 |
| HC-11 | MCP server writes one `tool_calls` row for each call of a declared tool | HC-10, FM-30 | TODO | judgment | P5-27 |
| HC-12 | Metric contribution: four `MetricDecl` rows, behavior table `METRICS`, `Store::module_report` | HC-10, FM-30 | TODO | implementation | P5-27 |
| UP-8 | The client update notice and the ungraded notice on each surface; A-22.2 and A-22.3 graded | SL-8, SL-15, SL-18 | TODO | implementation | P5-32 |
| PS-3 | Output style selection: `[plugins] output_style` and the profile key, the default style of `act101:structured-dialog` (on by default by one constant of the selection; one approval), the style name of PS-D10 (short and long form) in one file, premise PP1, `outputStyle` of the session, the not-applied lines for both clients, `zygo doctor`, `zygo config check`, criterion A-11.3; base-spec §11.1, §15.2, §15.3, item 40b; `docs/install.md` | UP-8 | TODO | implementation | P5-45 |
| HC-13 | Report `zygo usage --modules`; base-spec text for §10.7 and §14 | PS-3, HC-11, HC-12 | TODO | implementation | P5-27 |
| FM-22 | Multiplexer factory: `mux::open` and the alias `Mux` are the one construction site | WS-6, PS-3 | TODO | implementation | P5-26 |
| FM-31 | Conformance for each contribution kind: capability A-23, the check of each `capability` and `listed` id, `SegDecl.capability` | PS-3, HC-12 | TODO | implementation | P5-30 |
| FM-32 | Base-spec text follows the code: each change of FM§12 | FM-18, FM-22, FM-31, HC-13 | TODO | mechanical | P5-10 to P5-14, P5-16 to P5-24, P5-26, P5-28, P5-30 |
| PS-4 | Approval at a launch and the source approval: an interactive launch asks and writes the record of `zygo plugins approve`; the field `source` of the approval row for `act101:structured-dialog` (its later versions from the same source need no new answer); the gate, `zygo plugins list`, `zygo doctor`; base-spec §15.3, §15.7, item 40c; `docs/install.md` (D22) | FM-32 | TODO | judgment | P5-45 |
| REL-1 | Release 0.5.1: version, tag, release notes that name issue #28, the comment and the close of the issue; then the roadmap rows marked done and the graph files deleted | EN-6, OC-11, FM-6, FM-8, FM-19, FM-20, FM-21, PS-4 | TODO | judgment | P5-42, P5-43; roadmap "Plan of work" items 9, 10 |

## Findings

- low (HC-4 review): `crates/zygo/tests/help_golden.rs` checks the version with a substring test on the whole text; a line-anchored check finds the version only where clap prints it.
- low (WS-3): the Produces and Premises lines of `docs/work/phase5/nodes/WS-3.md` still give the old PW19 row form.
- low (OC-1 plan): D11 puts the record of a premise that was not run in `docs/live-checks.md`; OC-1 records it in `fixtures/opencode-v2/result.json` only (Files line).
- low (SL-9 plan): the `work-graph` source in `sources.rs` does not move to the new plan reader; `sources.rs` is not on the SL-9 Files line.
- low (SL-9 review): `crates/zygo-work/src/plan.rs` reads a graph with merge conflict markers as a short table and gives wrong counts; SL§6.6 says the reader does not do the other checks of `work_graph.py`, so a change needs a spec row.
- low (SL-9 review): `plan.rs` and `work_graph.py` disagree on a lone `\r`, U+0085, U+2028, `\x0b` line break and on a `\x1c`-`\x1f` trim.
- low (OC-1 review): `probe-server-socket` with a password count above 1 gives `fails` in `v2_probe.py`, but `oc2_check` sees only yes/no.
- low (OC-1 review): `oc2_check` does not apply the not-run conditions of PV1, PV2 and PV5.
- low (OC-1 review): the PV7 marker is found by text in Rust and by whole line in Python; the per-path note text is checked only in Python.
- low (OC-1 run): premise PV6 did not run, because an OpenCode service listens on port 49374 on the run machine and `acp` has no `--standalone` flag.
- low (HC-10 plan): a `tool_calls` table of another shape, made by another program, makes the index creation and each later `Store::open` fail; `readbacks` has the same risk.
- low (FM-18 review): `crates/zygo-hooks/src/statusline/render.rs` matches on the source names `"github"` and `"work-graph"` outside `SOURCES`; no test links the two.
- low (EN-6 review): no test of the `zygo mail watch` guard for an enlisted state (`cmd/mail.rs` `watch_sync_step`).
- (low, fix PR #352 triage) Tests that hold a lock through a plain `File` with `fs4` `try_lock` and then `drop` it (`crates/zygo-workspace/tests/`: `enlist.rs:558-575`, `activity.rs`, `mail_lifecycle.rs`, `admin.rs`, `up.rs`, `state.rs`, `snapshot.rs`) can leave the `flock` held while a parallel test child holds a copy of the descriptor; safe today only because the next lock attempt has a bound that is not zero. Use `zygo_core::file_lock::FileLock`.
- (low, EN-2 plan) Run the live check LC_EN again after EN-7, so that the member name in `zygo workspace` is measured and not only a note.
- (medium, EN-2 plan and review round 2) `live-mail.sh --en1` has no offline self-test: `scripts/live-selftest.sh` is outside the Files line of EN-2. The safety and verdict functions `en1_open` (namespace gate), `run_procs` (path boundary of the sweep) and `en1_cause` (the cause of 1.3) read only `/proc` and files, so stub-based tests can cover them.
- (low, EN-7 plan Q8) Audit doubt F15: `/zygo:down` from a direct member has no test and no decided behavior.
- (low, NP-1 review L4) Base-spec item 19a has no single full-launch test (only `act101:act101` selected, a stub `act` on `PATH`, session text names act101); each step has its own test, and the launcher test uses a substitute adapter.
- (low, EN-7 run) Three ignored `up_all` tests (`up_all_selects_and_skips`, `up_all_skip_lines`, `up_all_two_states_one_name`) fail on the lead machine with "skipped: not a git repository", also at the EN-7 parent and with the default TMPDIR; CI does not run them.
- (low, EN-7 review L2) `up`: a join between `direct_name_clash` (state read without `lock`, `up.rs:1522-1531`) and the step 8 write (`:1563`) can take a name that a fresh loadout pane also gets; the race was in `main` before EN-7.
- (low, EN-7 review L3) A failed `up` clears `auto_enlisted` (`up.rs:1573`; the undo does not restore it), and an `up` run by an agent (`opts.zygo_session` set) also clears it; E AU13 says only "a person ran `zygo up`", so an agent of a direct member can confirm the mail sync. Spec gap.
- (low, EN-7 review 2 L1) No test runs `up --reset` with a kept direct record; the L1 test checks `taken_keys` only, so a return of `loadout_plan` (`up.rs:1180`) to the old inline set passes. Needs a seam for `new_pane_key`.
- (low, EN-7 review 2 L2) `ws forget` continues when the second state read under `lock` fails (`admin.rs:924`); a newer zygo that joins between the two reads and writes a `Newer` state can lose its state and mail. Needs two zygo versions on one host.
- (low, EN-7 review 2 L3) The T2 test (`tests/down.rs:2793`) does not tell "launcher not live" from "state ended"; a count of `Running` direct records also passes. The two differ only when the sweep is skipped.
- (low, SL-11 review L4) `plan_report` "one line" refuses `char::is_control` only (D-a); U+2028 and U+2029 (Zl, Zp) pass store and load. Check that the H-C6 escape on print (SL-12 or the render node) handles them.
- (low, EN-4 plan D-d) Item 8 no-name clause says "others reach you by pane", which is wrong for a direct member (E§9 row 28); the spec gives no direct-member text. Spec gap.
- (low, EN-3 review L2) CI does not test the link from `launch_hand` to the launcher (`member.rs:1145-1158`: `opts.enlist`, `opts.enlist_at`, the `V1Said` arm), except the `--name` stop; only the ignored `auto_enlist.rs` tests find a break there.
- (low, UP-1 plan D-a) The start check does not prompt at or below `skip` (K§12 "U"), but `update_state` `pending` hides only the version equal to `skip`; when the release source goes back below the skipped version but stays above the running one, the HUD shows an update and the start check does not prompt. Spec gap.
- HC-7 review L3 (2026-12-01): the HostCtx goldens in `crates/zygo-mcp/tests/module_tools.rs` write the same value in config and view and have no overrides, so they cannot find a wrong source order or a `Both` value with no config value; only the unit tests in `module_gate.rs` cover this. Add a golden kind whose config and view differ.
- HC-7 review note for HC-8 (2026-12-01): today the mail gate is `view.mail && features.mail`, and `features.mail` includes the default. The HC-8 process entry must give the merged config value, or `mail` changes when no config layer sets the key.
- FM-8 review L2 (2026-12-01): `crates/zygo/tests/module_registry.rs` has no planted test for the hook table "more than one row" text (`hook <name>: <n> rows in the hook table`); only `zygo-core/src/registry.rs` tests that text, with other words.
- UP-1 review L6 (2026-12-01): in `zygo update` start check, a skip (`s`) whose `write_zygo` times out on the lock is lost with no message; the prompt comes again after 24 h. K§6.5.3 permits it; consider a line to the user.
- UP-5 review L5 (2026-12-01): a rerun of `scripts/premises/run-all.sh` rewrites `fixtures/claude-code/update/` (new npm version) but not the PU1 row in `docs/premises.md`; a `none` rerun deletes the evidence the row names. `UP-5.sh` does not compare the row with `summary.txt`.
- UP-5 note for UP-7 (2026-12-01): Claude Code 2.1.332 asks `downloads.claude.ai` for its update; the release source of K§6.5.4 is npm `latest`. npm can be ahead of the channel the client serves, so zygo can name a version the client does not offer.
- WS-4 plan D-b (2026-12-01, rejected for WS-4): `hide_secrets` does not clean `loadout.<name>.slice`; a bad value can hold user text that `loadout show` and `config show` print. No spec asks for it; decide with WS-5.
- WS-4 plan D-f (2026-12-01): `README.md:109` lists the loadout keys without `slice`; add it in WS-5 (or REL-1 if WS-5 is dropped), when the key takes effect.
- HC-8 plan D-a/D-e (2026-12-01): the HC-7 notes above (the `mail` gate needs the merged config value; goldens with config and view equal) belong to FM-5 (`with_host`, `build_from`) and to the node that builds the launcher `Toggles`: for each known key the config closure gives `Some(<merged features value>)`, never `None`, and a golden kind has config and view that differ.
- HC-8 plan D-c (2026-12-01): the `mcpServers` key `"zygo"` in `crates/zygo-launch/src/claude_code/mod.rs:661` and the OpenCode adapter should read `tools::SERVER`, with a test that ties the two adapters together (FM-6 or P5-13).
- NP-2 review note (2026-12-01, from NP-1): the two client forms find the navigation plugin by different tests: Claude Code needs one or more servers kept (`crates/zygo-launch/src/adapter.rs:161`), OpenCode needs no missing command (`:168-171`). An act101 with two servers and one command missing gives different results. NP§10 allows it; the pinned plugin has one server.
- WS-4 review L1 (2026-12-01): `slice_key_absent_is_not_serialized` (`crates/zygo-config/tests/loadout_slice.rs:44-46`) cannot fail: toml always skips a `None` field, so removing `skip_serializing_if` on `Loadout.slice` still passes. Matters only if `Loadout` is written to JSON.
- WS-4 review L2 (2026-12-01, for WS-5): doc comments at `crates/zygo-workspace/src/loadout.rs:108-110` and `state.rs:37-41` and the W§7.2 state row say `up` checks and writes `slice`; WS-5 must do it, and `up --reset` with a loadout that has no slice must clear a stale `Workspace.slice`.
- UP-2 plan D-g (2026-12-01, for UP-7): the 64 KiB body limit of K§6.7 for a release-source GET is not built; the 2 s limit bounds the body today.
- UP-3 plan D-b (2026-12-01, for UP-1): `update_state` opens `update.json` with a plain `File::open`, which blocks on a FIFO; open with `O_NONBLOCK` and refuse a file that is not regular.
- UP-2 review L1 (2026-12-01, for UP-7): panes that `zygo up` starts in the same second tick at the same offset; when the throttle expires each makes a GET. Add jitter to the first tick, or read `checked_at` again under the lock before the GET.
- UP-2 review L3 (2026-12-01): no test asserts that `member::launch` reaches `update_check::spawn` on the v1, member and `ws run` paths; add a test-hooks seam.
- FM-11 review L1 (2026-12-01): `verbs::PLAIN` holds `name`, `args`, `summary` and `scope`, so a row `VerbSpec { name: "x", ..PLAIN }` compiles with an empty summary; put only the four slash fields in the default.
- FM-11 review L3 (2026-12-01): no `verbspec_` test guards the prompt hook against a new verb-name list; check `verb_names_in` of `run_with` and allow only `lead-edit` and `help`.
- FM-27 review L3 (2026-12-01): the `trimtoggle_` source test sees only the `.results` field-access form; a destructuring read (`let Overrides { results, .. } = ov;`) passes it.
- OC-2 plan D-c (2026-12-01, for OC-10): the OC-2 schema test reads `fixtures/opencode/config-schema.json`; when OC-10 deletes `fixtures/opencode/`, move this file and its reader.
- OC-2 review L1 (2026-12-01, for OC-9): `docs/premises.md` row POC2 names the deleted `user_disabled` and an inline `disabled_providers`; `docs/conformance/opencode.toml` A-1.3 reason names `enabled_providers`. Rewrite both texts for the `policies` rules.
- OC-2 review L2 (2026-12-01, for OC-3): `tests/opencode.rs` asserts `Ok(())` for a user `disabled_providers` that names `zygo`; with the V§6.2.3 preflight it must expect `Err(Preflight { key: "disabled_providers" })`.
- OC-3 plan D-f (2026-12-01): the older OpenCode preflight tests and the end-to-end launches read the host's real `/etc/opencode` (and the macOS system path); a developer machine with that file can fail them. Route every test through `preflight_in` with a temp root, or give the launcher a test-hooks root.
- FM-12 review L2 (2026-12-01): `helpnow_help_rs_has_no_verb_name_branch` checks only `name ==` and `match name`; `matches!(name, "compact")`, `.eq("…")`, `if let "…" = name` and `match verb` pass it. Check for any `match` or verb-name literal outside the test module of `help.rs`.
- FM-12 review note (2026-12-01): FM§6.7 asks for a test that calls `table_faults` with the declared verb names and the names of `VERB_SPECS`; no node has built it yet. Find its owner node (FM-3 or later) or add it.
- FM-3 review L1 (2026-12-01): the check-gate rule in `spec_faults` (`module/mod.rs:672-684`) examines only the declaration gate. A doctor or config check in a module with a toggle (e.g. `mail`) gives no fault, but stops when the toggle is off (HC-C1). Make it a fault when the module is not `Toggle::Always` or its gate is not open.
- FM-3 review L3 (2026-12-01): the `before` check accepts any declared hook in any module; it does not check `event` or that the hook's module stays on with the tool's module. Check it when SL-12 adds `plan_status` with `work`/`status`.
- OC-3 review L3 (2026-12-01): the preflight does not check `experimental.policies` (pinned schema `properties.experimental.properties.policies`). Measure it in premise PV2 and refuse it in the two rules when it disables `zygo`.
- OC-3 review L4 (2026-12-01): edit rules that are not exact `edit` keys pass the preflight: a native `{"action":"*","effect":"allow"}` and a V1 `agent.<n>.permission: "allow"`. Measure how OpenCode merges the rule arrays, then refuse them or note the limit in V§6.2.3.
- Flaky test (2026-12-01, seen in the FM-29 lead acceptance run, load average about 50): `crates/zygo/tests/definition_hooks.rs` `unix::h0_the_log_predicate_and_the_tripwire_see_a_definition_read` failed at `:1222` (no `OUTPUT` line in `o.git` of the `zygo doctor` run); it passed when run alone at the same commit. FM-29 does not touch that path. Find why the output capture of the `bin/git` wrapper can miss a line under load.
- Ignored tmux e2e test (2026-12-01, seen by the OC-4 implementer): `crates/zygo/tests/workspace_session.rs:362` `w18_74_an_opencode_member_commits_at_load_and_gets_the_note` fails: the crash note is not in the system text. It fails the same way at `f3edec44` (before OC-4). Find the cause.
- FM-13 CI round 1 (2026-12-01): FM-13 removed the `"compact"` literal site in `crates/zygo/src/cmd/mod.rs` (`run`), so `module_boundary.rs`, `module-boundary-exceptions.toml` and the `scope_test.py` count now give nine sites. The HC design spec (HC§6.11) may still list ten sites with `cmd/mod.rs`; correct the spec text (with FM-32 or alone).
- OC-5 (D49, 2026-12-01): the ignored e2e test `w18_74` in `crates/zygo/tests/common/e2e.rs` (`node_plugin`) imports the removed 1.x `ZygoPlugin`; OC-6 moves it to the V2 plugin. Until OC-6, criteria WA-1.1, WA-2.1, WA-2.5, WA-3.2 and WA-3.4 have no plugin test (other evidence stays), and the plugin has no member events and no mail line.
- FM-17 review (2026-12-01): with no session view and no override, the `work_units` gate in `crates/zygo-work/src/guards.rs` loads the config a second time, after `run_with` already loaded it. The result is the same; pass the loaded config to save the read.
- FM-5 (D50, 2026-12-01): FM§6.4 step 1 reads as if the `results` and `work_units` closure rows use `Toggles::on`; D50(a) keeps `ctx.features.toggle`. Add a spec note. Also the doc comment at `crates/zygo-mcp/src/tools/compact.rs:7` is slightly old after FM-5.
- FM-5 (D50, 2026-12-01): the gated MCP rows now read the session view a second time. For an `McpCtx` literal whose `features` differ from the saved view, the `compact` row can change; no test covers that case (see the open golden-kind line).
- OC-5 (D49 e, 2026-12-01): `normalize` keeps the 1.x alias `bash` → `Bash` (with `tool_response`) because `crates/zygo-hooks/tests/shaping_off.rs` (and its golden) and `crates/zygo/tests/definition_hooks.rs` read the 1.x fixtures through it. Remove the alias when OC-9 or OC-10 removes the 1.x fixtures. Also `crates/zygo/tests/workspace_session.rs:343-360` (ignored) uses the 1.x plugin; OC-6 moves it with `w18_74`.
- FM-5 (2026-12-01): `scripts/check-test-edits.sh` has no entry type for a test edit that changes logic but not literals (FM-5 `crates/zygo-mcp/tests/module_tools.rs`, written as prose under `## Plan`); decide whether such an edit needs a recorded entry.
- OC-5 (2026-12-01): OC-5 changed spec text that `scripts/check-premises.sh` and `crates/zygo-config/tests/builtin.rs` read, but no test reads the new spec notes, so a later change to those notes has no guard.
- UP-4: `read_zygo` (`crates/zygo-core/src/update_state.rs:101`) opens `update.json` with no deadline; a FIFO at that path blocks `zygo status`, `zygo doctor` and the launcher exit line. The HUD reads it in a worker with a deadline. Give it the same bound (D52 o).
- OC-6: `session.deleted` has no V2 evidence: not in `fixtures/opencode-v2/events.json`, and the probe saw no such event. Check it live (D51 r).
- OC-6: a prompt sent during a turn (`delivery: "steer"`) can get the mail line in the middle of the turn (D51 u).
- OC-6 for OC-9: WA-2.2 can become `met` now that PV5 holds (D51 u).
- SL-1 for FM-23: FM-23 moves the `base` segments to the `statusline` module, but its Files line does not list `crates/zygo-core/tests/module_segments.rs`, which checks the module id of each entry (D53).
- OC-6 (D51 n, 2026-12-02): the comments of `crates/zygo-hooks/src/workspace.rs:513,604,642` still name the 1.x `chat.message` hook; the V2 plugin sends `message` from its prompt hook `ctx.session.hook("prompt")` (V§6.4.8). Correct the comments; no code change.
- OC-6 (D51 q1, q2, 2026-12-02): OC-6 did not move the ignored e2e test `w18_74` (`crates/zygo/tests/common/e2e.rs` `node_plugin`, `crates/zygo/tests/workspace_session.rs`) to the V2 plugin, and did not add the `oc2_member_` test names to the evidence of WA-1.1, WA-2.1, WA-2.5, WA-3.2, WA-3.4 in `docs/conformance/opencode.toml` (WA-3.1 reason still says "the V2 turn signals come in OC-6"). Both are open for OC-9 or OC-10.
- OC-7 for OC-8: until the 2.x flag tables replace the 1.x tables, `-c run x` reads as a TUI launch (the 1.x tables take `run` as the value of `-c`), and `--yolo mini` gives `--auto mini --standalone` (D55 l).
- OC-7: `session --standalone list` (and the same form for `auth` and `machine`) was never checked against a real OpenCode 2.x. Check it live.
- OC-7: the OpenCode 2 spec conflicts on the first token of a resumed TUI launch: `--session=<id>` (V§6.3.4) or `--standalone` (V§6.1.2). OC-7 puts `--standalone` first (D55 e). Correct the spec text.
- OC-7: the OpenCode 2 spec gives no `<sub>` text for a refusal when `--service` has no subcommand; OC-7 writes `--service` (D55 f). Add it to the spec.
- OC-7 for OC-9: PV6 is `not-run`, so `acp` stays refused until a clean premise run (D55 i).
- FM-7 for FM-32: the `listed` check gives its faults item 11; K§6.2.5 lists items 1 to 10. Add item 11 to the base-spec text (D56 b).
- FM-7 for FM-31: FM-31's contract also names the `listed` id check; FM-31 reuses the FM-7 check in `crates/zygo-core/tests/conformance/model.rs` and does not add a second one (D56 d).
- FM-7 for SL-12: after FM-7, a new tool fails `check_listed_…` until its criterion rows are in the registry and both grade files; SL-12's rewritten tools/list goldens must agree with the grades (D56 p).
- FM-15 for FM-23: the `zygo doctor` update line (UP-4) has no declared doctor check; FM-15 prints it as the last line of the `mail-twin` row. If the `workspace` module gets a toggle, turning it off would also remove the update line. Declare an `update` check (D57 b).
- FM-15 for SL-8: the doctor report has 9 checks, not the "first ten" of FM§6.9, because `preview` does not exist yet; SL-8 changes the test that pins the 9 names when it adds `preview` (D57 c).
- OC-7: `crates/zygo-launch/tests/serve_client.rs` `team_and_session_tokens_stay_where_the_spec_puts_them` took 18.6 s at OC-7 (the stub agent inside it took 0.00 s), over the 10 s test rule, and it has no `#[ignore]`. Find the slow step (a guess: `files_with` reads the copied test binary) and fix it or mark it.
- OC-7: the module comment of `crates/zygo-core/src/client/mod.rs` says the per-client files are private; `opencode` is `pub` since OC-7 (D55 a). Correct the comment.
