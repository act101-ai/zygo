# Phase 5 work graph: decisions

This file is the record that stays after the graph closes (`CLAUDE.md` "Work graphs"). It holds the decisions that made `docs/work/phase5/graph.md`, the edges that the integrator added, the coverage of the specs, the author's calls of the planners, and the doubts that are open.

Seven planners wrote the 103 node contracts, one planner for each fragment: HC (host contract), OC (OpenCode 2), WS (prefixes WS, UP, EN, LQ, REL), SL (status line), FM (feature modules), NP (navigation plugin choice), PS (plugin sources). One integrator joined them on 2026-12-01.

## 1. Decisions of the lead and of the operator

D1 to D18: lead, 2026-12-01. D19, D20, D21 and D22: operator, 2026-12-01; in D21 the calls 2 to 8 are the lead's, and in D22 the calls 6 to 11.

- **D1 (lead, 2026-12-01).** The program directory is `docs/work/phase5/`. The goal: build all open Phase 5 rows for release 0.5.1. The authority: the specs that the fragments name (host contract, OpenCode 2, status line, feature modules, workspace slice, client model K§6.5, auto-enlistment, lead quick edit L§6.11, navigation plugin choice, plugin sources) and the roadmap.
- **D2 (lead, 2026-12-01).** Run line: `parallel=3 · worktrees=.worktrees/phase5/ · disk-per-node=—`. `.worktrees/` is ignored at `.gitignore:2`.
- **D3 (lead, 2026-12-01).** Workflows, each from `docs/roadmap/phase-5.md` "Plan of work": the review gate per node of up to 3 rounds with the P3-8 disposition rule (item 3); each node in its own pull request into the rendezvous branch `phase-5`, merged by the lead after its gate and green CI (item 4); `phase-5` reaches `main` only on the operator's word (item 4); the pull requests of WS nodes hold `Refs #28` and no closing keyword (item 9); the release is 0.5.1 and closes issue #28 (items 9, 10).
- **D4 (lead, 2026-12-01).** Each roadmap row id that a planner wrote as a placeholder in a Depends cell, and each prefix placeholder in a Consumes line, is resolved to a node id (the rows below are the placeholders). `P5-10` → FM-4; `P5-12` → FM-5; `P5-18` → FM-14; `P5-28` → FM-30; `P5-35` → OC-6 (the whole plugin) or OC-5 (wiring and tool hooks only); a working `zygo opencode` → OC-9; `P5-38` → OC-9 or OC-10; `P5-31` → the UP node that produces the consumed name; `P5-44` → NP-2, or NP-1 when only its names are consumed; `P5-1` → SL-1; `P5-8` → SL-14; `P5-40` → the last EN node; `P5-41` → LQ-2; `P5-42` and `P5-43` → the WS node that changes the shared file. A consumed name that no node produces is corrected in the producer or in the consumer.
- **D5 (lead, 2026-12-01).** `plan_status`: the tool contract (FM-4) is before SL-12; `plan_status` is born as a module contribution; FM-5 does not migrate it. SL-12 consumes `ToolDecl`, `HookCall`, `ToolGroup` and `TOOLS` from the FM nodes that produce them. SL-D11 puts `plan_status` in `work_units` first, and FM-26 (module `plan`) moves it at P5-28; thus FM-26 depends on SL-12, SL-13 and SL-14.
- **D6 (lead, 2026-12-01).** The `nav` sentence: NP-1 is before FM-14. `Sentence` keeps `text` (a constant, the act-lite wording) and gets `text_for`. HC-13 consumes `text`. FM§6.8 got the field and one change-log line.
- **D7 (lead, 2026-12-01).** `plugin-v2.golden` (HC§6.10): OC-6 owns it. FM-10 and SL-17 consume it from OC-6.
- **D8 (lead, 2026-12-01).** Base-spec text: FM-32 is the one node for the FM§12 text. For the other prefixes the choice of the planner stays, and each pair of nodes that change one spec file has a dependency path: where no natural path exists, one chain for each shared spec file, in graph order.
- **D9 (lead, 2026-12-01).** UP-3 and UP-8 against the verbose style, which SL-2 removes: UP-1 to UP-4 are before SL-1. UP-8 is before SL-1, or, when that makes SL-1 wait for the OpenCode chain, UP-8 is after SL-15 with a path to each SL node that changes the same file; the order with fewer blocked nodes is chosen.
- **D10 (lead, 2026-12-01).** The status line premises have the ids `SL-PS1`, `SL-PS2`, `SL-PS3` in the contracts, because `PS1` is in use in `docs/premises.md`. The status line spec got one change-log line. The premise ids of the new specs were checked for the same collision.
- **D11 (lead, 2026-12-01).** A premise that the executor cannot measure: `scripts/check-premises.sh` accepts only `verified` or `failed` with an evidence file. A premise that was not run gets no Results row in `docs/premises.md`; the node writes one line in `docs/live-checks.md` (`not run`, the reason, the default applied).
- **D12 (lead, 2026-12-01).** PW18 with the outcome `failed`: WS-5 and WS-6 become `DROPPED(PW18 failed)` with the evidence, WS-3 removes `WS-6` from the Depends cell of FM-22, and REL-1 makes the release with issue #28 open (its premise 2). This replaces the first form of D12 (`BLOCKED(PW18 failed)`, and REL-1 cannot start): audit F3, lead, 2026-12-01, section 6. No contract says that the executor stops, asks or waits for the operator. REL-1 keeps its premise form (`phase-5` is merged to `main` → release; not merged → the node stays `TODO`).
- **D13 (lead, 2026-12-01).** REL-1 depends on every other node. REL-1 also marks the roadmap rows done and deletes `graph.md`, `history.md`, `backlog.md` and `nodes/` (`CLAUDE.md` "Work graphs"); `decisions.md` stays.
- **D14 (lead, 2026-12-01).** Acceptance is one command. A contract that joined commands gets one `cargo test` call with `-p` flags and a filter, or, when that is not possible, a small script `scripts/accept/<id>.sh` that the node adds.
- **D15 (lead, 2026-12-01).** HC§11 item 21 against HC§9 (the `USAGE` text): HC-13 changes the one literal in `usage_doctor.rs`. The host contract spec got one change-log line.
- **D16 (lead, 2026-12-01).** P5-41 for OpenCode: no node. `LQ` is for Claude Code only, as the roadmap row says.
- **D17 (lead, 2026-12-01).** An edge stays only for a consumed name or a shared file. FM-18 to FM-21 have no edge to HC-5. Where a planner left a shared file with no direction, the direction that blocks the fewest nodes and that respects the consumed names is chosen; short chains for each file, not one global chain.
- **D18 (lead, 2026-12-01).** Capability comes from the fragments. A node that changes an interface that three or more other nodes consume, or that carries a security or data-loss risk, is `judgment`.
- **D19 (operator, 2026-12-01).** The rename of the marketplace `act101-marketplace` to `act101` in the repositories `act101-ai/act101` and `act101-admin/act` is rolled back. The "Note to PS-D10" of the plugin sources spec is removed, and one line is in its place. PS-3 does not change `scripts/premises/live-doctor.sh` and has no premise about the new name. PS-D10 (the short style name `act101:structured-dialog` in the zygo config) stays.
- **D20 (operator, 2026-12-01).** Navigation: act101 and act-lite are the two special plugins of one navigation slot and are equivalent inside zygo. By default zygo configures act101 when it is found, else it delivers act-lite and configures that. A profile can name one of them or neither. act101 only has more tools. The navigation plugin choice spec (NP§6.1) already states this; no node changes.
- **D21 (operator, 2026-12-01).** "structured-dialog is critical to all of this." zygo delivers the output style structured-dialog and selects it by default in a Claude Code session; a profile can still set `output_style = "none"`; the plugin still needs one approval before its first delivery. The calls that give the decision its limits (call 1 is the operator's decision in the lead's words; calls 2 to 8 are the lead's, 2026-12-01):
  1. (operator) With no `output_style` key in any layer, a Claude Code launch selects `act101:structured-dialog`, when that plugin is delivered. The plugin `act101:structured-dialog` is on by default. PS-D9 is the operator's decision for the default; its other parts stay.
  2. (lead) The approval does not change: the files of the plugin are delivered only after `zygo plugins approve`. zygo never approves for the user. Before the approval: no style, and the launch prints the approval line of today for that plugin. *(D22 changes this call: an interactive launch asks, and the approval of this plugin at a terminal holds for its later versions from the same source.)*
  3. (lead) `"none"` is valid in a profile as before, and now also at `[plugins] output_style`. `zygo plugins disable act101:structured-dialog` also turns the default off: the plugin is not delivered, the default selects nothing, and no line is printed for it.
  4. (lead) An explicit key that names another style wins over the default.
  5. (lead) A failure on the default path never stops the launch: no style, and the plugin line of today. A line about the style itself is printed only when a key names the style; the default path adds no style line.
  6. (lead) OpenCode: no change for an explicit key (one line, not applied). On the default path OpenCode prints no line about the style.
  7. (lead) The mechanism is as small as possible: one special case for this plugin, no general feature for an external plugin in `default_on`. The author of the spec chose the mechanism (PS-D14).
  8. (lead) The first launch on a machine where no sync ran follows the path of a default plugin of the built-in marketplace of today.
- **D22 (operator, 2026-12-01).** The approval at a launch, and the stored approval of a default plugin. Calls 1 to 5 are the operator's decision; calls 6 to 11 are the lead's, 2026-12-01:
  1. (operator) There is no feature with three answers (no, one time, always). The question has the answers yes and no.
  2. (operator) An interactive launch asks for the approval of a plugin that needs it, in a dialog in the terminal. "Yes" writes the same approval record as `zygo plugins approve`: one mechanism, one record, two entry points.
  3. (operator) For a plugin that is on by default (today only `act101:structured-dialog`, D21), one approval holds for the later versions of that plugin from that source also: the user answers one time for each plugin and source, not one time for each code version.
  4. (operator) Each other plugin keeps the rule of today: an approval is for one code version.
  5. (operator) With no interactive terminal, zygo asks nothing and prints the exact command that approves the plugin, `zygo plugins approve <marketplace>:<plugin>` with the real id, so that a person or a script log can copy it.
  6. (lead) The dialog appears only when stdin and stderr are a terminal. With no terminal the behavior of today applies: the approval line, and no delivery. No time limit that needs a test with a wall clock.
  7. (lead) "No" changes nothing in the store: the plugin is not delivered in this launch, and the question comes again at the next launch. `zygo plugins disable` stops the question, as today.
  8. (lead) The record of call 3 is tied to the plugin id and to its source, the repository URL. A changed source needs a new approval.
  9. (lead) Neither zygo nor an installer writes that record; only the answer of a person does. `--yes` in a script stays outside.
  10. (lead) `zygo plugins list` and `zygo doctor` show the state of call 3 with the smallest change: one word or one line.
  11. (lead) The smallest mechanism: when the approval store of today can hold the record with one more field, that is the mechanism; no new file and no new verb.
- **D23 (lead, 2026-12-01, in execution).** WS-3 also changes `scripts/ci/scope.py`: its test `pw18_record_is_in_the_premises_document` reads `docs/premises.md`, `docs/live-checks.md` and `fixtures/tmux/pw18.txt` from `zygo-workspace`, and `test_table_covers_every_outside_read` (`scripts/ci/scope_test.py`) fails for a read that `ALONE_READS` does not give to the crate. The file is added to the Files line of WS-3. OC-1 changes the same file, so OC-1 now depends on WS-3 (an edge for a shared file, D17).
- **D24 (lead, 2026-12-01, in execution).** FM-20 adds one provided, `#[doc(hidden)]` method `type_name` to the `Stage` trait of `zygo-proxy` (default `std::any::type_name::<Self>()`), which the contract does not name: the test of "made by the rows in table order" must know the concrete type of an `Arc<dyn Stage>`, and a count of stages alone does not find a row that makes the wrong stage. No implementer of `Stage` changes. The file `docs/work/phase5/decisions.md` is added to the work of FM-20.
- **D25 (lead, 2026-12-01, in execution).** FM-21 makes `Drops` of `zygo-proxy` `translate` `pub` (it was `pub(crate)`); its fields and methods stay private and its derives (`Debug`, `Default`) do not change. Reason: the contract names `RequestFn`, `Translator` and `TRANSLATORS` as public paths, and a `pub` `RequestFn` that names a `pub(crate)` `Drops` gives two `private_interfaces` warnings; no lint exception is wanted. Effect: code outside the crate can call the `request` function of a row with `Drops::default()`, but it cannot read the adjustment codes.
- **D26 (lead, 2026-12-01, in execution).** LQ-2 adds `crates/zygo/tests/definition_hooks.rs` to its Files line: the file holds the verb count 19 as a fixed number at two places, and the new verb `lead-edit` makes it 20. Reason: without the change the node's Acceptance fails. Effect: only the two counts change; the node file gets a "Test logic edits" section for them.
- **D27 (lead, 2026-12-01, in execution).** LQ-2 review H1: the agent can run `zygo hook prompt` from its shell with a forged `/zygo:lead-edit reset` prompt, and the reset succeeds. Accepted as a known limit, not closed: the lead edit limit is not a safety barrier (L§1, operator), and the agent can also write `lead-edit-base.json` in the session directory from its shell. LQ-2 corrects the L§6.11 "Who can reset" sentence and adds the limit to the known-limits list of the L spec. Also accepted: `/zygo:lead-edit -- reset` resets, because `--` is dropped for each verb; L§6.11 says so.
- **D28 (lead, 2026-12-01, in execution).** EN-3 D-b: the `zygo` test harness `PATH` has no `git`, so the new E§8 "git not found" line breaks 6 existing tests that start outside a pane. EN-3 links `git` into the harness `bin` in `crates/zygo/tests/common/workspace.rs` (added to its Files line), as a real host has git. Reason: tests 3 to 6 test other rules (verb gate, v1 launch) and must not depend on a missing git. Effect: only the D-a test and `member_name_outside_a_workspace_pane_exits_1_and_starts_nothing` change their expected output, with Test logic edits entries; "git not found" keeps its own test through `enlist_at`.
- **D29 (lead, 2026-12-01, in execution).** LQ-2 adds the zygo-core module registry files (`crates/zygo-core/src/module/`, `crates/zygo-core/tests/module.rs`) to its Files line. Reason: HC-6 (#360) merged the registry and its pin tests while LQ-2 ran; the new verb `lead-edit` must be in the registry and `order::VERBS`, or CI fails. Effect: one verb entry and the matching literal rows.
- **D30 (lead, 2026-12-01, in execution).** HC-7 adds `#[doc(hidden)] pub fn HostCtx::active_with_module_gate` to `zygo-core` `module`, outside its Produces line, as D24 does for FM-20. Reason: no descriptor has an `also` in its module gate, and the Acceptance needs that case tested in the target `module_gate`. Effect: one hidden public function for tests; it is not part of the documented API.
- **D31 (lead, 2026-12-01, in execution).** UP-1 adds `#[doc(hidden)] pub fn write_zygo_within` and `write_client_within` to `zygo_core::update_state`, outside its Produces line, as D24 and D30. Reason: the tests must set the lock wait without a clock and without a cargo feature (a feature changes `Cargo.toml`, which the Acceptance forbids). UP-1 also keeps the start-check skip rule of K§12 "U" (no prompt at or below `skip`), while `pending` hides only the version equal to `skip`, as the contract says.
- **D32 (lead, 2026-12-01, in execution).** UP-5 adds `scripts/premises/lib_test.sh` to its Files line: the `run-all.sh` cases use a fixed list of stubs, so the node adds the `PU1` stub and changes the run count from 13 to 14. `run-PU1.sh` also runs Claude Code once with no zygo launch; when no run shows a release request, the record is the D11 "not run" form with the defaults `announces_own_updates: true` and `release_source: none`, not `failed`.
- **D33 (lead, 2026-12-01, in execution).** NP-2 adds `crates/zygo-launch/tests/opencode.rs` to its Files line for one `choice: None` in a `Delivered` literal. When act101 passes the delivery checks but has no MCP server or a `.mcp.json` that cannot be read, NP-2 prints line B′ `plugin act101:act101: left out, no MCP server; act101:act-lite is the navigation plugin` (a dated note at NP§6.2). The NP-1 test `np_nav_both_delivered_names_act101_first` keeps its name and now asserts act101 and not act-lite; the node report records this edit.
- **D34 (lead, 2026-12-01, in execution).** UP-1 makes `zygo_core::update_state::LOCK_WAIT` public (outside its Produces line): the start check of `zygo update` gives the write after its GET only `min(LOCK_WAIT, time left of the 2 s limit)`, so the 2 s limit of the auto-update design holds (review round 1, M2).
- **D35 (lead, 2026-12-01, in execution).** UP-2: the one call site is a private helper `member::launch` that the v1 launch and the member launch both call; only it spawns the background check. The release check (`Http`, `fetch`, `build`, `client_builder`, `latest`, `parsed`) moves to `zygo_launch::update_check`, with `Http`, `latest`, `parsed` and `enabled` as `#[doc(hidden)] pub` (outside the Produces line). Under `test-hooks` no thread starts when the launch environment has no `ZYGO_RELEASE_BASE`. The thread blocks SIGINT, SIGQUIT, SIGTERM and SIGHUP (unix). The first tick runs 60 s after `spawn`.
- **D36 (lead, 2026-12-01, in execution).** UP-3 adds `crates/zygo-hooks/tests/statusline_phase.rs`, `statusline_mail.rs` and `statusline_team.rs` to its Files line: `statusline::collect` gets a last parameter `newer: &dyn Fn(&str, &str) -> bool`, and these 5 calls pass `&|_, _| false` (no literal changes). The hook reads `update.json` on a `worker("update")` thread limited by `work_end`. Segment 16 is a new last group (compact, after the marker; verbose, row 1), color 33, escaped and not cut, first in `COMPACT_DROPS` and `ROW_1_DROPS`; `width.rs` does not change. `zygo_version` is `env!("CARGO_PKG_VERSION")` in `zygo-launch`; the integration test checks `agent_version == None` and a unit test of `known_version` covers `Some`. The field is `HudData.update`, for the zygo update only.
- **D37 (lead, 2026-12-01, in execution).** FM-11 adds `crates/zygo/src/cmd/down.rs` and `crates/zygo/src/cmd/mail.rs` to its Files line: their usage errors read `slash_args` from the verb's `VERB_SPECS` row, with the same bytes. `lead-edit` gets `shell_fallback: false`, as the field definition says (its timeout reply names no shell command); the Acceptance reads "false for `down`, `workspace` and `lead-edit` only". The `verb == "lead-edit"` timeout branch in `prompt.rs` stays.
- **D38 (lead, 2026-12-01, in execution).** UP-3 adds `crates/zygo/tests/statusline_cmd.rs` to its Files line for one end-to-end test of the real compare that `cmd/hook.rs` passes (review round 1, L3). The update read waits at most `work_end.min(now + TRIM_CAP)` (L4).
- **D39 (lead, 2026-12-01, in execution).** OC-2: `build` gets `quick_edit` from `ctx.view.lead_quick_edit()`, and one rule `main_edit_denied(ctx, quick_edit)` serves the inline config and `agent_names`; until OC-5 turns quick edit on for OpenCode, the lead keeps today's edit deny. Tests named as evidence in `docs/conformance/opencode.toml` keep their names (only their contents change), so the conformance files and `premises.md` do not change. Lead-deny assertions in `stub_launch.rs` check against the session's quick-edit value. The schema test keeps reading `fixtures/opencode/config-schema.json` (OC-10 moves it). `agents.title` stays out of the preflight agent names (OC-3). Base spec §8.7 bullet 2 drops the `disabled_providers` copy and keeps the config file list for OC-3.
- **D40 (lead, 2026-12-01, in execution).** FM-1: `toggle` gives `None` and `set_toggle` gives `false` for a bool field that is not a registry key (`navigation`, `shape`, `redaction*`); the widened check is a private test helper, not public API; `Toggles::on` calls `SessionView::toggle` and `Overrides::toggle`, and the private key matches in `gate.rs` go; one commit.
- **D41 (lead, 2026-12-01, in execution).** FM-12: the `now` functions of `results` and `units` read through `Toggles` with the config source `|k| m.config.features.toggle(k)` on the merged config (which already holds the session overrides that `Merged::with_overrides` accepted, layer 7) and no separate overrides or view source. Reason: a separate `Overrides::load` source would bypass the team-key refusal of `with_overrides` and change the `now:` value when the team config sets the key. The output is the same as today; no PF3 entry.
- **D42 (lead, 2026-12-01, in execution).** FM-3 changes two parts of `crates/zygo-core/tests/module.rs` beyond the constructions that its Acceptance permits: the helper `names(&[Decl])` takes the new declaration types, and the four asserts that sentences, doctor checks, config checks and guards are empty go (FM-3 declares them); `module_decl` proves the new values, and the node's Test logic edits entry records both. The `before` check of `spec_faults` uses the hooks of its `specs` argument, with fault texts in the form of the `also` texts; only the declaration gate of a check is examined; each verb in `base.rs` gets capability `A-23`; only `HookCall` derives `PartialEq`/`Eq`; one commit. `order::DOCTOR` has 11 names (no `preview`), and `ModuleSpec.segments` stays `&[Decl]` until SL-1.
- **D43 (lead, 2026-12-01, in execution).** OC-3: a test gives the system root through `#[doc(hidden)] pub fn OpenCode::preflight_in(ctx, system_root)`; a launch calls it with `/`. The preflight refuses V1 `agent.title.model`; `title` stays out of the agent names (D39). It refuses each `policies` rule that denies `*` or `zygo`, also when the same file allows `zygo`, and no glob pattern. It reads the user's `OPENCODE_CONFIG_DIR` now (before OC-4). It reads no managed config on any platform, and §8.7 says so; only Linux and macOS have system paths. Older tests and end-to-end launches still read the host's `/etc/opencode`; a doc comment states this. `premise.rs` gets the schema test of the preflight keys.
- **D44 (lead, 2026-12-01, in execution).** FM-12 adds `crates/zygo-core/tests/module_boundary.rs`, `docs/conformance/module-boundary-exceptions.toml` and a dated note at HC§6.11 of `docs/specs/2026-11-30-host-contract-design.md` to its Files line: its item 16 removes the `"compact"` literal of `help.rs` item `value`, so the `help.rs` entry goes from the exception list and the scan expects ten sites.
- **D45 (lead, 2026-12-01, in execution).** FM-28 (plan D-a to D-f): `units_on` reads the `work_units` toggle through `Toggles` with three sources: the override read directly from `overrides.json`, the view (`SessionView::load(..).ok()`, loaded lazily in a `OnceCell` on the first call), the config (`Features::toggle`), then the key default `true`. FM-28 does not take the D41 form (overrides through the merged config): `units_on` reads `overrides.json` directly today, and the D41 form would change three cases (an override with a view present, an override on a team-locked key, an override when the config does not load); the node keeps each value of today. The module is found by `owner(Contribution::Hook, "work")` with `is_none_or` (no owner gives on, as today's last step); a test makes sure the owner exists. The 36-case test uses a literal table. The old line numbers in the node are corrected in the PR text only. One commit.
- **D46 (lead, 2026-12-01, in execution).** FM-4 (plan D-a to D-g): `TOOLS` has one group row for each feature whose tools share state, five rows in `order::TOOLS` order (compact, results, work, workspace_down, mail); `make` makes the session's tools with today's own checks, `defs(direct)` gives the definitions with no session. Each tool has one private `*_def` function that both `Tool::def` and `defs` use; texts and schemas move without change. `workspace_down::defs(true)` gives the same definition as `defs(false)` (no second gate). `table_faults` words: `entry: "tool"`, `table: "TOOLS"`, `set: "the module registry"`. A test checks that the rows follow `order::TOOLS`. Premise P2 does not hold (`ToolDef` derives `PartialEq`), but `preserve_order` makes a key move invisible to `==`, so the make-against-defs test compares the JSON strings and also the values. A test checks that only the mail description end differs between `defs(false)` and `defs(true)`. `tools/list` stays byte-equal: the goldens do not change.
- **D47 (lead, 2026-12-01, in execution).** FM-9 (plan D-a to D-i): (a) The walk is the private `fn wire(z: &str, host: &HostCtx, member: bool, tools: &[(Module, &ToolDecl)]) -> Value`; the gate of a `WIRING` row comes from `gate_of(Contribution::Hook, hook)` (a row whose hook is not declared writes no entry; the `table_faults` test finds it); `hooks` gives `tools` from the registry (each name of `order::TOOLS` with `gate_of(Contribution::Tool, ..)` and `tool_decl`). (b) `hooks` builds `HostCtx::new(agent, true, Toggles::new(config, view, overrides))` with the gate view: a clone of `ctx.view` whose `effective_role` is `ctx.effective_role` and whose `main_role` is `ctx.config.main_role`; the config source is `ctx.cfg.config.features.toggle`, the overrides source gives `None`. Reason: today's `role-guard` condition reads the launch context (`mod.rs:515`), and `role_guard_follows_the_effective_role` (`claude_code.rs:425-441`, not in the Files line) changes only `ctx.effective_role`; a team-server launch can have a `grant` main role that is not the local one. The override source stays empty because today's wiring reads only the view. (c) `WIRING` groups its rows by event in today's key order (Stop, StopFailure, SessionEnd, PostToolUseFailure, SubagentStop, PreToolUse, PostToolUse, SessionStart, UserPromptSubmit, SubagentStart, PreCompact); the walk adds an event key at its first written entry, so an event with no entry has no key. `Stop` and `StopFailure` are two rows. The FM§6.6 table lists events in another order; the code is the authority (HC-C1), and the PR records it. (d) The tool-bound entries go directly after the row of `TOOL_CALLS_AFTER`, also when that row writes no entry; a test makes sure that exactly one `PreToolUse` row names it. (e) `member` (for `When`) is `ctx.view.workspace.is_some()`. (f) `settings` does not change: `statusLine` in each mode, `apiKeyHelper` when not passthrough; `OWN_KEY` is read only by the table test. (g) `table_faults` words: `entry: "hook"`, `table: "WIRING"`, `set: "the module registry"`; the rows are the distinct hook names of `WIRING` in first-seen order, then `OWN_KEY`, then the names of `NOT_CALLED`. (h) The `wiring_…` tests that need the private items are unit tests of `claude_code/mod.rs`; they read no file. The target `wiring_table` ties the tool-bound entries of the four stored settings files to the declarations through `HostCtx`, and its source test also refuses the identifiers `WORK_BEGIN`, `WORK_VERDICT` and `COMPACT` in `mod.rs`. (i) One commit; no golden changes.
- **D48 (lead, 2026-12-01, in execution).** FM-17 (plan D-a to D-j): (a) `PreTool<'a>` has private fields (tool, input, agent, `has_agent_id`, `cwd`, command, segments, open unit, edit path, `nav_lines`, and `&HookCtx` for the session, session folder and temp roots); `Segment` stays private. (b) The open unit is read only when the call has a policy, as today; `nav_lines` is 0 without one. (c) `guard_tool` walks `order::GUARDS` and finds each row by name. It skips a row with no `pre_tool`. It skips a `Policy` row when the call has no policy before it reads the gate (steps 1 and 2 of FM§6.10 are pure filters joined by "and", so the result is the same and the no-policy path reads no toggle source). It skips a row that `gate_of` and `HostCtx::active` do not accept. (d) The `HostCtx` of the hook is made in `guard_tool` with the three sources of `units_on` (D45): `Overrides::load` directly, the view `SessionView::load(..).ok()` in a `OnceCell`, and the config `(ctx.config)(&cwd)` loaded at most one time; agent `input.agent`, session folder `true`. (e) PF3 does not hold: the gate of `output` (`Need::View`, the `results` toggle override then view, `also: ["work_units"]`) gives the result of `store_on` and of the `units_on` gate of today for each view and override, so `store_on` is removed. (f) The navigation guard reads `view.navigation` only (`guards.rs:100`), not `navigation_plugin`; its `pre_tool` keeps the code of today. (g) `Guard::ALL` is in `order::GUARDS` order; a test in the form of `all_has_every_step` proves the exhaustive match; the order of the enum declaration does not change. (h) `Guard::name` and `Policy::level` read the row through `pub(crate) fn row(Guard) -> &'static GuardRow`; `Guard::CONFIGURED` and `zygo_config::GUARDS` do not change. (i) The source test for `store_on` reads `crates/zygo-work/src` only, not `crates/*/src`: `store_on` was a private item of `zygo-work`, and a walk of `crates/` would make `crates` an alone input of zygo-work (all its tests on each crate change, and about 15 expected sets in `scope_test.py`). The test for `guard_tool` finds no `Guard::` in its body. (j) No test file of the no-change set changes; no change to `scope.py`, `scope_test.py` or the two boundary exception lists. Amendment (FM-17 review): (d) the override source loads lazily through a `OnceCell`, so the no-policy path reads no file; (k) a `pre_tool` caller that gives a policy goes through the gates for scope, navigation and trailers, and output also needs `work_units` (FM§6.10); no caller outside `guards.rs` exists, so no behavior changes.
- **D49 (lead, 2026-12-01, in execution).** OC-5 plan D-a to D-m. (a) `v2_run` runs the plugin under node with a stub `@opencode/plugin` package and a stub `ctx`; the plugin text does not change for the test; when node does not start, the test panics, it does not skip. (b) Two named constants: `CALL_MS` (call timer; the driver sets a 60 s fail-safe) and `KIND_MS` (K2/K3 window; only the window tests set it short, through `V2_KIND_MS`). (c) K2 and K3 end by time stamps pruned on read; no timers. (d) Each hook with a `sessionID` records the first sight for K3. (e) `normalize` maps `shell` to `Bash` with `tool_response`; the `bash` alias stays until the 1.x fixtures go (removing it breaks `shaping_off.rs` and `definition_hooks.rs`, outside the Files line); it adds `oldString` and `replaceAll`, and maps `path` to `file_path` for `edit` and `write` only (PV3 `fails` branch). (f) Payload `cwd` is `ctx.location.directory`. (g) Payloads follow V§6.4.2; no `prompt` hook, no `title` hook. (h) The 1.x plugin tests go; still-valid evidence tests keep their names; the two member evidence tests go, their names leave WA-1.1, WA-2.1, WA-2.5, WA-3.2 and WA-3.4 in `docs/conformance/opencode.toml`, and `docs/conformance.md` and `docs/conformance.json` are written again; no grade changes; these three files join the Files line by graph rule (graph.md line 76). If a criterion keeps no counted item, the implementer stops and reports. (i) `lead_quick_edit` becomes `true`; a test that needs "off" uses a limit of 0. (j) The ignored e2e test `w18_74` (`node_plugin` imports the removed `ZygoPlugin`) and the member events and mail line go to OC-6 through the backlog; `phase-5` does not reach `main` before OC-9. (k) L§12 records LQ2 and LQ3. (l) zygo-hooks tests use inline payloads; `scripts/ci/scope.py` does not change. (m) The item 14 test runs the fixture `shell` event through the plugin, then `normalize`.
- **D50 (lead, 2026-12-01, in execution).** FM-5 (plan D-a to D-g): (a) The two closure rows are the rows whose owner module id is `results` or `work_units`; they read their toggle as `ctx.features.toggle(key)`, not `Toggles::on` (the rule of today; keeps `mail_tools.rs` `child_build` passing); their `Need` values are not applied. This departs from the letter of FM§6.4 step 1; the spec note goes to the backlog. (b) `with_host` makes `HostCtx::new(ctx.agent, ctx.session_dir.is_some(), Toggles::new(..))`: config source `ctx.features.toggle`, view source `SessionView::load(..).ok()`, overrides source `Overrides::load`, each loaded in a `OnceCell` at first use; `with_host` writes no warning. (c) A gated row's name is listed when `gate_of` gives its gate and `listed` accepts it; a name with no declaration is not listed; a row with no listed name does not call `make`. (d) One stable sort by position in `order::TOOLS`; names not in the list follow, in row order. (e) A tool from `make` whose name is not of its row gives the error ``zygo mcp: the row `<first>` made the tool `<name>`, which is not a name of the row``; the duplicate check runs after the sort, with today's text. (f) The source test reads `crates/zygo-mcp/src/tools/mod.rs` and checks the bodies of `build_with`, `build_from` and each private function. (g) In `module_tools.rs` only `hostgate_tools_equal_the_goldens` changes (one Test logic edits entry); no golden, descriptor, no-change test, `scope.py`, `scope_test.py` or exception list changes; one commit. (h) Acceptance evidence under the operator test limit is the scoped subset: `cargo test --locked -p zygo-mcp --lib --test tool_build --test module_tools --test tools_list_golden --test client_tools --test mcp_server --test mail_tools --test readbacks --test work_verdict --test tool_table` and `cargo test --locked -p zygo --test mcp_stdio`. Amendment (FM-5 review): (i) through `with_host` the `compact` row reads `Toggles::on(compact_tool)`, whose view value comes first (`ViewUse::Replaces`), not `ctx.features.compact_tool`; in production `McpCtx::resolve_with` copies `view.compact_tool` into `features`, so the list is the same; only a hand-built `McpCtx` whose view differs from `features` sees a change (the backlog line on the second view read covers it).
- **D51 (lead, 2026-12-02, in execution).** OC-6 (plan `OC-6-plan.md`, D-a to D-q): (a) `ws` is one ordered chain and the only `run("workspace")` site. (b) `setup` sends `session {}` with no wait. (c) A session first seen in an event gets its kind by K3; activation counts top sessions only; a K1 change computes the main session again. (d) A main-session change is sent only when it is new; a deleted main session moves to the next one. (e) Turn set: `execution.started` adds a session of any kind; the end events (`session.execution.succeeded`, and the PV5 events `session.execution.interrupted` and `session.execution.failed`) and `deleted` remove it (text corrected from the OC-6 review L4; V§6.4.4). (f) Hold: one hold for each child end, keyed by the parent, ended at the parent's next start; one `HOLD_MS = 10000` timer from the time the turn set becomes empty. This is the 10 s window of V§6.4.3, a spec timer, not a new one; D49 (c) does not forbid it; it runs on the driver's fake clock in tests. (g) Busy/idle signals use the main session id, or `{}` with none; a signal clears the counted calls. (h) Step 1 is an awaited `pre-tool` with `tool_name` `Agent`; a deny throws and the call is not counted; step 2 is a queued `pre-tool` with the OpenCode tool name, for sessions that are not children. (i) `tool-end` goes before `trim`. (j) The prompt hook is always registered; for a top session: await `message`, then one `ctx.session.synthetic({ sessionID, text, description: "zygo mail" })`, then queue `message-seen`. (k) The golden is the generated text for `/opt/zygo/bin/zygo`, written with `ZYGO_BLESS=1`. (l) The test edits of plan step 9, recorded under "Test logic edits". (m) The text `tool.execute.before` stays where it is a V2 key. (n) One hook test with inline payloads; the stale `chat.message` comments go to the backlog. (o) No change to `stub_member.rs`. (p) Spec notes at AU27 (with limit 4), W§9.1, W§18 item 90, AU104 and M§7.2. (q) Nothing outside the Files line: (q1) the w18_74 test stays a backlog line; (q2) no conformance change (V§6.6: grades change in OC-9 and OC-10; no evidence test is renamed; this also keeps OC-6 clear of the UP-4 conformance edits); (q3) no change to the FX-33 section of `docs/live-checks.md`. (r) `session.deleted` has no V2 evidence (not in `fixtures/opencode-v2/events.json`); the handler stays as V§6.4 says; the live check goes to the backlog. (s) Tests check the order inside one chain only, never one total order across processes; each stub call in hang mode ends with `advance(10000)` before the script ends. (t) The acceptance runs at target level (plan test commands), under the operator test rule; the workspace-wide checks run in the full floor at graph completion. (u) R7 (late child prompt becomes main) is the known V§6.4.3 limit; R8 (mail line during a steered prompt) and R10 (WA-2.2 can be `met` now that PV5 holds; for OC-9) go to the backlog.
- **D52 (lead, 2026-12-02, in execution).** UP-4 (plan `UP-4-plan.md`): (a) The line of `zygo status` and `zygo doctor` is `update: zygo <new> is available (you have <cur>); run zygo update`; each value goes through `esc`; it is the last line. (b) The running version of `zygo status` is the session view's `zygo_version` inside a session, else `CARGO_PKG_VERSION`; `zygo doctor` uses `CARGO_PKG_VERSION`. (c) The line also shows in `/zygo:status`, the in-session surface of OpenCode. (d) The exit line prints only when the child was spawned, `finish` is done, stderr is a TTY and the launcher did not receive SIGTERM or SIGHUP; the state is read at exit. (e) `LaunchOpts.newer: Option<fn(&str, &str) -> bool>`, `None` by default; `member::launch` sets it. (f) The TTY seam is `#[cfg(feature = "test-hooks")] LaunchOpts.stderr_tty: Option<bool>`; the gate is the private pure function `exit_notice`; `ZYGO_TEST_ASSUME_TTY` is not used again. (g) The doctor line has no test of its own. (h) The wiring after a spawn has one `#[ignore]` test (timing; the launch tests that spawn the stub child are ignored), run once locally. (i) The A-22 standard text is in the plan file. (j) The cell URLs are the same as for A-9. (k) A-22.1 evidence: Claude Code, the UP-3 segment tests; OpenCode, `update_line_a_newer_latest_gives_the_line` and `exit_update_line_text`; A-22.2 and A-22.3 are `not-met` (P5-32, UP-8, grades them). (l) The V§6.6 line "grades and `version` change only in OC-9 and OC-10" applies to the capabilities that `opencode.toml` grades now; A-22 is a new capability that P5-31 adds for each client, so UP-4 adds its OpenCode rows; no existing grade and no `version` changes. (m) `pending` keeps the contract rule (hides only `latest == skip`); the start check rule is not changed. (n) The acceptance runs at target level (plan A1, A2), under the operator test rule; the workspace-wide checks run in the full floor at graph completion. (o) `read_zygo` with no deadline (a FIFO at `update.json` blocks) is outside the Files line: backlog. Amended from the UP-4 review: (p) the launcher reads `update.json` only after each other exit-gate condition passes (review M1); (q) the OpenCode A-22.1 evidence also cites `crates/zygo/src/cmd/status.rs::update_line_zygo_status_prints_it_when_pending`, the end-to-end test of `zygo status` (review L3); (r) the exit gate reads `signals::received()`, not `marks.received`, because the guard that copies the flag drops after the exit line (review confirmed); (s) no CI test shows the exit line after a spawn (review L2); (h) accepts it.
- **D53 (lead, 2026-12-02, in execution).** SL-1 (plan `SL-1-plan.md`): (a) `SegDecl`, `Line` and `Slot` are in `zygo_core::module` (`mod.rs`); `SegDecl` is added to the `Declared` types, so `declared`, `owner`, `gate_of` and `spec_faults` read segments with no new code path; `SegDecl` has no `capability` field (FM-31 adds it). (b) `SegRow` has the public field `name` and a private render field; `Hud` stays private; `SEGMENTS` has 22 rows in the order of `segments()`; if a `const` table cannot name the private `Hud` type, the implementer picks a type alias or another form that keeps `name` and `SEGMENTS` public. (c) The render removes a segment for width only when the id is in the drop list and `segment(id).pinned` is false (a registry lookup at each drop step; the cost is small); the coupled rules stay in the rows (`name` reads `gone("worktree")`, `bar` and `percent` read `gone("ctx")`, verbose `model` reads `gone("effort")`). (d) The compact render uses `order::LINE_1` and `LINE_1_DROPS` without the ids that `LINE_1` does not hold (SL§6.3 default rule); these are the 14 ids of today's `COMPACT_DROPS` in the same order. (e) `segment_faults` gives the faults of the four rules in rule order, each `<list>: <id>: <reason>`, list names `LINE_1`, `LINE_1_DROPS`, `LINE_2`, `LINE_2_DROPS`; groups are flattened for the "two times" rule; rule 1 also refuses a name declared for the other line. (f) `Seg::Marker` becomes the rows `stale` and `marker` from one private `marker()`; verbose `ROW_2` ends with the group `["stale", "marker"]`, `ROW_2_DROPS` has `stale` at the marker's place; the verbose rows and drop lists stay private id constants until SL-2. (g) The `effort` row renders nothing in this node; the verbose ` · effort` stays inside `model`. (h) The premise P2 fails in part: `crates/zygo-core/tests/module.rs:148` and `:268` assert empty segments and stop the Acceptance; SL-1 changes that file (the two asserts go, as D42 for FM-3); `module_segments` proves the 22 entries. (i) The HUD spec does not change (P4 holds: UP-3 wrote row 16 and the drop place); the node file says so; the HC spec gets the three SL§12 rows (HC§6.2, HC§6.3, HC§6.4) and one change-log line. (j) The item 3 test sets `HudData.update` directly (amended from the SL-1 review L3: a test through `collect` depends on the 1 s `TRIM_CAP` of the worker, so on wall time; UP-3's data tests cover the read of `update.json`). (k) No golden file under `crates/zygo-hooks/tests/golden/` changes. (l) The acceptance runs at target level (plan commands 1–7), under the operator test rule; `forbidden_content` and the workspace-wide checks run in the full floor at graph completion. (m) The node merges into `phase-5` locally; no pull request.
- **D54 (lead, 2026-12-02, in execution).** FM-2 (plan `FM-2-plan.md`): (a) Each site walks `Module::ALL` and keeps the `Toggle::Key` rows by flag; no new public item: a private `profile_key` in `profile.rs`, one `pub(crate) fn profile_keys` in `zygo-proxy/src/session.rs` that `team.rs` also uses, and a loop in the launcher. (b) `features_ok` arms: `"redaction"` (unchanged), then `k if profile_key(k)` (bool check), then `not a feature key`; the texts and the `redaction.secrets` check do not change. (c) `team.rs` `profile_features` writes the keys in `Module::ALL` order (today's order); the bool filter and `redaction.content` stay by hand. (d) `session.rs` `profile_features` sets each profile key through `Features::set_toggle`; its `bool` result is not read; `redaction.content` stays by hand. Because `create_session` runs `validate` first, the `toggle_sites` session test cannot prove the flag filter (plan R1): one unit test in `session.rs` `mod tests` calls `profile_features` directly and proves it; it runs in `--lib -- session::tests`. (e) The launcher drops the four toggle fields from the `SessionView` literal and sets each key whose `view` is not `No` through `SessionView::set_toggle` from `Features::toggle`; the other fields stay by hand; the `#[allow(clippy::needless_update)]` goes, because the struct update is then needed. The view write is at `launcher.rs:773-776`, not the contract's `:737-740` (moved by UP-3 and UP-4). (f) The tests use public entries only: `validate`; `TeamConfigReply::from_merged` on a loaded temp config; `ProxyHandle::create_session` and `session().features()`; a launch with a stub adapter whose `refusal` reads the view and stops with exit 2 before `build`. Each launch test stays under 10 s: one test function per key class, not 5 launches in one test (plan R4). (g) The session-override part of item 9 in `zygo-launch` is `Overrides::set_toggle` with a `save`/`load` round trip on a temp session folder; no launcher code reads overrides; the `results on|off` and `units on|off` verbs stay for FM-30. (h) The source tests read their own crate's file with `include_str!`, cut one body by a marker that occurs once, and refuse a string literal equal to a registry key, `.<key>` not followed by an identifier character or `.`, and `<key>:` not followed by `:`; each target has its own copy of the scanner; the field-name rule lets `x.results.y` pass (needed for the `[results]` section). (i) Each test asserts that both values of its flag occur among the keys. (j) The test value of each key is `!default`; one key changes in each case and the others are checked at their default. (k) Four `fixture` entries in `## Test logic edits`, as FM-5 and FM-17; no existing test file and no golden changes. (l) Acceptance by the plan's target-level runs in place of the package-wide command, under the operator test rule; `forbidden_content` and the workspace-wide checks run in the full floor at graph completion. (m) The node merges into `phase-5` locally; no pull request. Amended from the FM-2 review (no High, no Medium): (n) a skipped view write of `mail`, `results` or `work_units` is caught by the test of another key class, which checks each other key at its default (review L1); (o) the No-class test cannot prove the `view != No` filter, because `SessionView` has no field for a `No` key (review L2; a limit, not a fault); (p) the source scanners check one body and do not catch a key list moved out of it, a field read followed by `.`, or a shorthand field init, and their `<key>:` rule also matches comments (review L3, L4); the behaviour tests catch a list that differs from the registry; accepted.
- **D55 (lead, 2026-12-02, in execution).** OC-7 (plan `OC-7-plan.md`, full item text in plan §6): (a) The descriptor uses the filtered `subcommand`, as the contract says. Premise P7 fails: two tests in `crates/zygo-workspace/tests/args.rs` (`opencode_subcommand_follows_the_opencode_1_19_6_parser`, `filter_and_opencode_subcommand_share_one_value_rule`) stop the Acceptance; OC-7 changes them (`attach` → `serve`; a bare word gives `None`) and records them as test logic edits. Premise P8 fails: the one line `pub mod opencode;` in `crates/zygo-core/src/client/mod.rs:16` changes. Premise P9 fails: `crates/zygo-launch/tests/serve_client.rs` `team_and_session_tokens_stay_where_the_spec_puts_them` gives the test binary `serve` as its first token, so it gets no `--standalone`. These three files join the node (a defect that stops the Acceptance is fixed in the node). (b) Today's walk becomes the private `walk`; `events_off` keeps `walk` until OC-8. (c) `SUBCOMMANDS` has the 19 root-help names; `STANDALONE` has the root and the 14 spec paths, no more; `session list` and `session export` get the flag after `session`, as the plan says. (d) `command_path` gives a second word only for a two-word path in `STANDALONE`. (e) zygo writes `--standalone --auto`; on a resume `--standalone` comes before `--session=<id>` (V§6.1.2 read over V§6.3.4); a user's own `--standalone` before `--` means zygo adds none; a launch that starts with `--` is a TUI launch. (f) `refusal` reads only the tokens before `--`; `<sub>` is the subcommand, or `--service` with no subcommand. (g) The checks run in the spec's table order; refusals also apply in passthrough. (h) See (a), P9. (i) `acp` is refused by PV6 `fails` (`PV6_HOLDS = false`; PV6 is `not-run`). (j) All three probes hold, so §8.7 gets no record; §8.2 steps 1 and 5 get notes. (k) The help comparison test for `SUBCOMMANDS` and `STANDALONE` is in OC-7. (l) The 1.x flag tables and `NO_AUTO` stay until OC-8; the interim effects R5 (`-c run x` reads as a TUI launch) and R6 (`--yolo mini` gives `--auto mini --standalone`) go to the backlog for OC-8. (m) No grade, `version`, golden or conformance change (V§6.6). (n) The acceptance runs at target level (plan A1–A4, B2, C2, D2, E, F), under the operator test rule; the workspace-wide checks run in the full floor at graph completion. (o) The node merges into `phase-5` locally; no pull request. Amended from the OC-7 review (no High): (p) M1 (a 2.x root boolean before `service`, `pair` or `acp` hides it from the refusal) and M2 (the R6 text was wrong: `--yolo <name>` gives `--standalone --auto <name>` for each 2.x name not in `NO_AUTO`) are effects of the 1.x tables that (l) keeps until OC-8; they do not stop the OC-7 Acceptance, no user is exposed while 2.x is refused (V-C6), and the backlog line for OC-8 now states both; (q) the `--standalone=false` and `--no-standalone` forms go to the spec owner (backlog); (r) the 18.6 s `serve_client` test is slow from code older than OC-7 (a 337 MB scan); the `serve` token makes the child run only `stub_child`, as before; backlog; (s) the base-spec §8.2 step 1 note is made exact: the check runs after steps 2, 2a and 3, before `build`.
- **D56 (lead, 2026-12-02, in execution).** FM-7 (plan `FM-7-plan.md`, full item text in plan §6): (a) The check is in `crates/zygo-core/tests/conformance/model.rs`: `Listing { tool, listed, client, accepted }`, `listing(module_gate, decl)` (one row for each client of `Agent::ALL`), `tool_listings()` (`Module::ALL`, then declaration order) and `listed_faults(reg, grades, listings)`; `accepted` is true when the `clients` of the module gate and of the tool gate accept `Agent::spec()`; the test matches `Clients` itself (exhaustive, no wildcard), not `HostCtx::supported`, which also reads the needs; no new public item in `zygo-core` src. The test repeats the client rule of `HostCtx::supported` (`gate.rs:166-169`); accepted. (b) The faults have item 11; one fault for each tool and client whose grade differs from `accepted` or that has no grade; one fault for each tool whose `listed` is not a criterion id of the registry (a capability id is refused too), and then no grade fault for that tool. K§6.2.5 lists items 1 to 10; the base-spec text for item 11 is FM-32's (FM§12): backlog. (c) The check is not part of `check()` or `tree_check`; it runs in seven new `check_listed_…` tests; no existing test, helper, `conformance_tree` or generator code changes. (d) The `capability` id check of the other kinds stays with FM-31, which reuses the `listed` id check of (b): backlog. (e) The evidence of each `met` grade of a `listed` criterion is `test:crates/zygo-mcp/tests/tools_list_golden.rs::tools_list_matches_the_goldens`; `check_listed_grades_follow_the_tool_gates` asserts it. (f) Claude Code A-17.1 gets that evidence item appended; its status and its two items stay (plan R2 option A). (g) `check_listed_grades_match_the_tools_list_goldens` reads `crates/zygo-mcp/tests/golden/tools_list/<client>/*.json` directly: a grade is `met` exactly when the tool is in at least one golden of the client. (h) Registry: A-7.8, A-19.5, WA-3.5 after the last criterion of their capability; WA-4 ("Workspace stop tool", tier extra, FM§6.14 standard text, criterion WA-4.1) after WA-3; texts verbatim from FM§6.14. (i) All four new criteria are `met` for both clients; A-17.1 stays met (Claude Code) and not-met (OpenCode). The V§6.6 line, as D52 (l) reads it, also lets a node add the OpenCode grade of a new criterion in a capability that `opencode.toml` grades now, because check item 2 needs a grade for each registry criterion; no existing OpenCode grade, reason, evidence or `version` changes; OC-10 keeps these rows when it grades again. (j) WA-4 cell URLs are those of A-17. (k) No gate, golden, descriptor, spec or Cargo file changes. (l) `## Test logic edits` holds the `literals` lines for `conformance.rs` and `model.rs`. (m) Acceptance: `cargo test --locked -p zygo-core --test conformance` is one target; it runs once after the write run; `forbidden_content` and the workspace-wide checks run in the full floor at graph completion. (n) The node merges into `phase-5` locally; no pull request. (o) The scores in `docs/conformance.md` change and WA-4 is a new row; no cell grade or tier changes. (p) After FM-7 a new tool fails `check_listed_…` until its criterion rows are in the registry and both grade files; SL-12 must keep its goldens and grades in step: backlog.
- **D57 (lead, 2026-12-02, in execution).** FM-15 (plan `FM-15-plan.md`): (a) `DoctorCtx<'a>` has the public fields `env: &Env`, `merged: &Merged`, `cwd: Option<PathBuf>` and `git: &dyn GitRunner`; the paths come from `env.paths`, and `ZYGO_WORKSPACE` is read through `env.env` (the same value in production). (b) The UP-4 update line (no declared check, `base.rs:106-118`) is the last line of the `mail-twin` row, as the premise rule P2b says, and prints with or without a current folder; the missing `update` declaration goes to FM-23 (backlog). (c) `in_report` is true for 9 rows: `order::DOCTOR` has 11 names and `preview` does not exist yet (SL-8 adds it); a test pins the 9 names; SL-8 changes that test (backlog). (d) `report` and `run` share one private function that walks the table; its gate works like the gate of `check_with` (FM-16): toggles from the merged config only, `Agent::DEFAULT`, no session folder. (e) Each row function moves today's code without change; the public functions keep their signatures. (f) `run` uses `current_dir().ok()` as `cwd`; `report` uses `cwd: None`. (g) The exit rules do not change. (h) The new file `crates/zygo/tests/doctor_table.rs` has 8 `doctortable_` tests; the CLI test that records today's output is `#[cfg(unix)]` and sets its own `PATH` and cache folder, so it does not depend on the runner's `git` or home. (i) No existing test, golden or fixture changes; the CLI test passes before and after the change. (j) Acceptance by target-level runs T1 to T8, under the operator test rule; the package-wide checks run in the full floor at graph completion. (k) The node merges into `phase-5` locally; no pull request.
- **D58 (lead, 2026-12-02, in execution).** FM-10 (plan `FM-10-plan.md`, full item text in plan §5): (a) `CALLED` and `NOT_CALLED` are private constants with `cfg_attr(not(test), allow(dead_code))`, as D47 (f). (b) `CALLED` is in the plugin's call order; its doc comment names the `opencode.rs` runtime test that sees each call. (c) The `table_faults` words are `hook` / `CALLED and NOT_CALLED` / `the module registry`. (d) The call pattern is `run("<name>"` for each hook, `workspace` included, read from `PLUGIN`; a bare `"prompt"` text is not a call. (e) The `CALLED` test also requires one `spawn(` and that the set of `run(` names equals `CALLED`; it checks presence, not count, so a second `run("work"` (SL-17) keeps it true. (f) `NOT_CALLED` reasons: `token`, the token is a `{file:…}` reference; `statusline`, the descriptor has `status_line: false`; `prompt`, the `/zygo:<verb>` commands reach OpenCode as `commands` of the inline config. Premise P9 fails: FM§6.6 gives `prompt` the reason "no prompt hook", which is false for V2 (the plugin uses the prompt hook point for the mail line); the code uses the true reason, and FM-32 corrects the FM§6.6 text and its line references (backlog). (g) No new test for "no toggle check": the unchanged plugin and golden prove it. (h) One `literals` entry in `## Test logic edits`, written before the one check run. (i) The acceptance runs at target level (plan C1, C2, A2), under the operator test rule; the package-wide checks run in the full floor at graph completion. (j) The node file Parent line is `git merge-base HEAD phase-5`. (k) The node merges into `phase-5` locally; no pull request. (l) No golden, conformance, grade or base-spec change. (m) The text test cannot see whether a call's condition can hold (`role-guard`, `session-start`, `workspace`); the named runtime tests and the review are the control. (n) A later node that adds a call of a `NOT_CALLED` hook makes these tests fail and must change `opencode/mod.rs` too (backlog). (o) Amended in execution: `crates/zygo-launch/tests/opencode.rs` `normalize_maps_tool_and_argument_names` fails on `phase-5` since OC-5: its expected value keeps `oldString`, but `map_args` renames it to `old_string` since OC-5 (D49 e); OC-5 ran filtered targets only, so no run saw it. It stops the FM-10 Acceptance (`opencode.rs` passes), so FM-10 corrects that one expected value and records it as a test logic edit. (p) Correction of (f) from the FM-10 review H1 (my error: I took the plan's reason without a check): the `prompt` reason is "OpenCode gets no `/zygo:<verb>` commands, only the `zygo-cli` skill (base spec §15.5); the plugin's prompt hook point gives the session id only, for the mail line and `ws("prompt")`, and never sends the prompt text to `zygo hook prompt`". The `/zygo:<verb>` commands do not reach OpenCode as `commands` of the inline config: `install_embedded_claiming` keeps only `skills/`, and `opencode/mod.rs:258-259` copies marketplace plugin commands only. (q) The text tests accept the limits of D58 (e) (review L1, L2: a call through `spawnSync(` or `execFile(`, or `run (` with a space, is not seen; a `run(` in a comment is read as a call); the reason test checks only that each reason is not empty (review L3); the review is the control.
- **D59 (lead, 2026-12-02, in execution).** SL-2 (plan `SL-2-plan.md`; items (a)–(v) as plan §6, with these decisions): (w) Premise P4: five files outside the Files line read the style. Three stop the Acceptance and change in SL-2: `crates/zygo/src/cmd/up.rs` (its test input), `crates/zygo-core/tests/module_boundary.rs` (`SITES` 9 → 5) and `scripts/ci/scope_test.py:1334` (count 9 → 5). The other two also change in SL-2, so that `zygo --help` does not show the removed `[compact|verbose]`: `crates/zygo/src/cmd/mod.rs:342` (the clap doc) and `crates/zygo/tests/golden/help/cli-help.txt:27` (plan D59 l, blessed once). (x) Until SL-7, every argument of `zygo statusline` gives exit 2 and the "removed" line (plan (j)); no new scanner exception. (y) `twoline_collect_reads_zygo_test_line2` goes through `collect`, so it depends on the worker caps: it is `#[ignore = "timing: collect runs workers with wall-time caps"]`, and the unit test through `Hud` covers line 2 in CI (as D53 j). (z) SL§6.2 "Not written" is read strictly: a re-saved view drops an old `statusline_style` key from `extra`; one line and one test. (aa) `git`, `effort`, `mode` and `percent` show nowhere until SL-5; the unit tests through `Hud::seg` cover their text. (bb) The `ZYGO_TEST_LINE2` seam is fixed for a session and cannot switch line 2 between refreshes as the live SL-PS2 run needs: backlog. (cc) The HC spec text at `host-contract-design.md:477-481` lists the style sites: backlog. (dd) The test-edit check runs once; if its output gives `literals` deltas, they are copied into the node file and the check runs one more time to confirm (a check, not a test). (ee) The removed `verbose-*.ansi` goldens go by `git rm`; the six `compact-*`/`example-*` goldens do not change (`git diff --exit-code <Parent>` on them); each blessed byte is asserted by a test before the one bless run. (ff) The node merges into `phase-5` locally; no pull request. Amended from the SL-2 review (no High): (gg) `crates/zygo-config/tests/check_table.rs` changes too (expected values only: `WARNINGS = ["statusline", "provider-flags"]`): its input keeps `style = "plain"`, which is now a Warning, so the old values stop the Acceptance (review L1). (hh) Spec text that names settings the code does not have yet (`[statusline] line1`, `drop`, `icons`, `line2`, `colors`; `zygo statusline` changes; the view object `statusline`; line 2 width fit) gets a marker naming the roadmap row that builds it (review M1). (ii) Operator rows OP12 and OP13 and the decision row K-D41 keep their original text; the SL-2 consequence goes into a dated note under each (review M2, L7). (jj) The stored and embedded `SKILL.md` text does not claim a setting can be changed before SL-7 (review L6). (kk) Accepted: the weaker `"compact --save"` unit test (CLI and slash tests cover `compact`, L2); the ignored `collect` test (L3); the model-switch bar assert (L4); the launcher stderr half (L5).
- **D60 (lead, 2026-12-02, in execution).** FM-23 (plan `FM-23-plan.md`): (a) The kind is `Statusline`, the id `statusline`, at index 6 after `mail`; `Module::COUNT` is 7. (b) `statusline.rs` holds `Toggle::Always` and: the hook `statusline` (no stdin, 3 s, A-9), the verb `statusline` (A-23), the doctor check `icons`, the config check `statusline`, and the 19 segments in today's order; `seg` and `slot` move with them; each gate stays `OPEN`. (c) `preview` is not declared; SL-8 adds it after `icons`; SL-8's Files line lacks `module/statusline.rs` and `order.rs`: backlog. (d) The `update` doctor check is not in the FM-23 contract and does not stop its Acceptance: the backlog line stays, addressed to FM-24 and the FM spec owner. (e) Premise P4 fails: `crates/zygo-core/tests/module_segments.rs` stops the Acceptance (order and owner); it changes in FM-23 (`TABLE` in the new order, owner `statusline`); the SL-1 backlog line closes. (f) `crates/zygo-hooks/src/statusline/render.rs` changes too: the `SEGMENTS` rows follow the new `segments()` order (`statusline_render.rs:1547` checks it); the render finds rows by name, so the output does not change. SL-2 also edits `SEGMENTS`: the node that merges second resolves the conflict on its own branch and keeps the rows in `segments()` order. (g) Premise P5 fails: four existing `module.rs` tests change (item 5, `module_id_text_debug_and_parse`, `module_declarations_match_rule_4`, `module_declared_and_owner`), plus the new `module_statusline_owns_its_row`; this departs from the letter of the Acceptance, as D42 did. (h) In `module_decl.rs` only the expected owner changes; the test name `decl_doctor_and_config_checks_are_of_base_with_the_open_gate` stays. `module_gate.rs` does not change. (i) In `mod.rs`, doc-test block 1 and two unit tests change; the 8 pinned blocks do not. (j) The declared order changes (the moved names come last); no production code reads that order. (k) No golden, fixture, conformance file, order list, spec or CI script changes; 5 test-logic-edit entries, written before the one check run. (l) Acceptance by T1 to T18 at target level, under the operator test rule; the workspace-wide checks and `forbidden_content` run in the full floor at graph completion. (m) The node merges into `phase-5` locally; no pull request. (n) FM§13 item 34 second sentence cannot be tested until P5-27 (`zygo usage --modules`).
- **D61 (lead, 2026-12-02, in execution).** OC-8 (plan `OC-8-plan.md`; items (a)–(r) as plan §6, with these decisions and changes): (s) Plan R1, option A: premise P11 fails; `crates/zygo/src/cmd/member.rs` (two unit tests that run in CI, expected values only) and the three conformance files (WA-1.2 evidence name only, graph rule) join the node; the ignored e2e test `crates/zygo/tests/workspace_member.rs:622` goes to the backlog. (t) Plan R2, changes (c): the root walk that finds the subcommand (and so the refusal) treats every flag of `COMMAND_BOOLEANS` as a boolean too, so `--fork service` and `--thinking pair` are refused; a command boolean before a subcommand is not a valid 2.x root form, so reading it as a boolean changes no valid launch. A failing test for `--fork service` comes first. (u) Plan R4, changes (f): the 1.x rows that carry a secret (`-p/--password`, `-u/--username`, `--token`) stay as Remove rows, so a secret flag typed with 2.x is not saved with its value (W-C7); the other 1.x rows not in the 2.x help go. (v) Plan R9, changes (h): `place_auto` follows V§6.3.3 and puts `--auto` first; the 1.x "after --" skip goes; a test shows the new placement. (w) Plan R3, R7, R8 (2.4.3 parser rules not measured: boolean values, unknown-flag values, short clusters; an `agents.<name>` entry with only `model`; `-m<v>` clusters and a value-less `--model` in a TUI launch): backlog for a live check. (x) The test-edit check runs once; if the precomputed `literals` miss, one confirming run (a check, not a test). (y) The implementer may reuse built dependencies with `CARGO_TARGET_DIR=/home/kagemartin/Work/zygo/.claude/worktrees/phase-5/target`, as FM-23 did. Amended from the OC-8 review (no High): (z) the save filter keeps a `true` or `false` that follows a Keep boolean row (`--auto`, `--thinking`, `--print-logs`, `--replay`), so `--auto false` is not saved as `--auto` (review M1); the tests that pin the old result change. (aa) `--attach` (a URL that can hold user info) and `--env` (`KEY=VALUE`) stay as 1.x Remove rows with the secret rows of (u) (W-C7; review M2); the tests that pin their values as kept change. Path and text flags (`--dir`, `--cwd`, `--path`, `--description`, `--query`, `--params`) are not credentials and stay unlisted. (bb) Proof runs for (t) and (v): one run with the walk on `GLOBAL_BOOLEANS` shows the `--fork service` and `--thinking pair` rows fail; one run with the 1.x `place_auto` shows the `--yolo` test fail (review M3). (cc) An unknown flag, or a 2.x flag with a value that is not a root flag, still takes the next word, so `--pure service start` or `-m service` gets no refusal; safe only if OpenCode 2 reads it the same way; live check in the backlog (review L1). `--yolo` with a typed `--auto` gives `--auto` twice (L4): backlog. L2 and L3 accepted.
- **D62 (lead, 2026-12-02, in execution).** WS-5 (plan `WS-5-plan.md`; items (a)–(q) as plan §8, with these decisions): (r) Plan R2: the `up_slice` tests use the WS-2 tmux stand-in seam (WS-2 plan D-e) and are not `#[ignore]`; the 2 s bound is a safety limit of the stand-in call, not a measured time; the 82 ignored `up.rs` stand-in tests keep their state. (s) The `forbidden_content` scan is not run in the node; it runs in the full floor at graph completion with the package-wide checks (not in a pull request CI per node: the node merges into `phase-5` locally, no pull request). (t) Plan R4: a new slice workspace is checked on the `$TMUX` server (plan step 6); the spec says nothing on the own socket here: backlog for the spec owner. (u) Plan R8: the slice error line is printed in each of the three branches of the start-failure arm; one test for each branch. (v) Plan R5 (a changed or missing `XDG_RUNTIME_DIR` changes the own socket or refuses a restore) is accepted as WS§6 says. (w) `README.md:109` and `hide_secrets` stay in the backlog (plan R6, R7); the L2 line (`--reset` clears a stale slice) closes with WS-5.
- **D63 (lead, 2026-12-02, in execution).** SL-3 (plan `SL-3-plan.md`): (a) `Settings` and `Fault` are in `zygo_core::statusline` (`serde_json` only, HC-C8); `Settings` and `Fault` derive `Debug`, `Clone`, `PartialEq`, `Eq` (`Settings` also `Default`); the file has no unit tests and no doc-test block; its tests are the new target `crates/zygo-core/tests/statusline_settings.rs`. (b) Fixed reason texts, which never hold the value: `expected an object` (key `""`), `expected a boolean`, `not a JSON value`; the launcher line and the `config check` message use them as they are. (c) A `line2` that is JSON `null` is a bad value (one fault), not an unset key. (d) A key that `read` does not know (`icons`, `line1`, `drop`, `colors` before their rows; any other) is ignored with no fault in all four places of SL-D6; so `config check` is silent on `[statusline] icons = 7` until SL-5/SL-6. (e) Only `Overrides.statusline` becomes lenient (`Option<serde_json::Value>`); the other fields keep today's rule (`{"results":"no"}` makes the file the default, `overrides.rs:38`; its unit test does not change). (f) `SessionView.statusline: Option<serde_json::Value>`, `#[serde(default, skip_serializing_if = "Option::is_none")]`; any JSON value loads; the hook reads it through `Settings::read`. (g) `StatuslineConfig` drops `Eq`; `line2: Option<toml::Value>`; `settings()` converts each set key by a private recursive converter (a datetime or a non-finite float, alone or inside an array or table, is the fault `not a JSON value`), then calls `Settings::read` on one object; faults in key order. (h) Premise P3 partly holds: the typed loader makes a datetime a string (`typed.rs:146`), so from user config a date gives `expected a boolean`; the datetime fault is tested with a direct `StatuslineConfig` value, and `nan` through the loader. (i) `config check` row `statusline`: the `style` warning first, then one Error per fault, path `statusline.<key>`. (j) The launcher prints one line `zygo: [statusline] <key> ignored: <reason>` for each fault before the view write, and writes `statusline` only when `Settings` is not empty. (k) The hook reads `overrides.json` (`Overrides::load`) and `view.json` (`SessionView::load`) in `hook.rs`, outside the `collect` workers, by their own non-waiting rules; `zygo_hooks::statusline::settings` is pure and silent. (l) `render(d, env, settings)`: `line2 == Some(false)` gives line 1 only; line 1 bytes do not change. (m) Each hooks test file that calls `render` gets a local two-argument wrapper with `Settings::default()` (input only, no literal change): `statusline_render.rs` (Files line) and, outside the Files line, `statusline_data.rs`, `statusline_phase.rs`, `statusline_model_switch.rs`, `statusline_team.rs`. (n) Files outside the Files line: the four files of (m); `crates/zygo-config/tests/module_toggles.rs:242` (`Some("compact".into())`, the field type); `crates/zygo/tests/session_verbs.rs` takes the member-copy test in place of `crates/zygo/tests/workspace_member.rs` (it has the mirror fixture and a non-timing CLI mirror path; `workspace_member.rs` has 54 of 57 tests ignored for tmux); and the docs (base spec §6.1, HUD spec AU1 and H§8 rows, change logs). (o) The binary test of item 34 (`hook_statusline_takes_line2_from_the_overrides_then_the_view`) is `#[ignore = "timing: the 3 s statusline hook bound in the zygo binary"]` and has no `slset_` prefix; it runs once locally; in CI item 34 is the hooks test through `settings` and `render`. (p) The zygo binary tests run green once at the end; their red is the red of the same assertion in the cheaper crate (core `Overrides::parse`; `config_layers` check error). (q) No golden file changes or is added; conformance does not change. (r) The SL-2 markers for `line2`, the view object and the hook read are removed; the verb markers (row P5-5) stay. (s) The acceptance runs as the target-level commands C1-C15 of the plan, not the package-wide command. (t) The six test-edit entries are written before the one check run. Lead decisions: (u) Plan R1: the implementer reuses built dependencies with `CARGO_TARGET_DIR=/home/kagemartin/Work/zygo/.claude/worktrees/phase-5/target` (D61 y). (v) Plan R2, R3: the files of (m) and (n) stop the Acceptance (they do not compile, or they hold the only non-timing mirror fixture) and join the node, input changes only. (w) Plan R4: a bad `line2` in the server's user config stops `zygo serve`, as every `config check` error does today (`serve.rs:110`); accepted; backlog for the spec owner. (x) Plan R5, R7, R10, R11: accepted as the plan states. (y) Plan R6: accepted (SL-D6); backlog. (z) `forbidden_content` (plan C16) is not run in the node; it runs in the full floor at graph completion. (aa) The node file Parent and the test-edit check use `git merge-base HEAD phase-5`; the test-edit check runs once; if the precomputed `literals` miss, one confirming run (a check, not a test). (bb) Backlog lines 137, 142 and 143 stay (no new scope). (cc) A conflict with SL-12 in `docs/work/phase5` files is resolved at merge by keeping both sides. (dd) The node merges into `phase-5` locally; no pull request.
- **D64 (lead, 2026-12-02, in execution).** SL-12 (plan `SL-12-plan.md`): (a) Premise P2 fails in part: `build_from` (`crates/zygo-mcp/src/tools/mod.rs:61-76`) takes each `work_units` row as the `work` closure row, so a second `work_units` row lists nothing. The `work_units` closure arm applies only to the row that holds `tools::WORK_BEGIN` (the letter of FM§6.4 step 3: "the row of `work_begin` and `work_verdict`"); the `plan_status` row takes the gated arm. This amends D50 (a). Rejected: "the first `work_units` row" (depends on the table order and on `work.take()`), a new `ToolGroup` field (it breaks the `ToolGroup` literals of `tool_build.rs`). (b) `session_secret` loads at each call, not at `make`: `hooks::session_config(paths, Some(sd), <view repo_root>)`; no config: `CouldNotRun`; `features.redaction.secrets` off: `Clear` with no pass; `zygo_redact::compile(&redaction)` fails: `CouldNotRun`; `redact` on a one-string array with a fresh cache and `DeadlinePolicy::default()`: a count above 0 or `Blocked` is `Finding`, `Timeout` is `CouldNotRun`. The act-lite store values are not used (premise P7, contract choice; risk R3). (c) Each refusal is a tool error `plan_status: <reason>` (`isError: true`), also a shape error (a missing or non-string `text`, a non-string `program`, a `round` that is not a JSON integer, an unknown key); no JSON-RPC -32602 (SL§6.7 "A refusal is a tool error"). (d) The schema holds types only: `text` string (required), `program` string, `round` integer, `additionalProperties: false`; no length, pattern or range keys, so no client refuses a call before zygo does. (e) `round` is read with `as_i64`; `null` is not absent but a refusal. (f) The clock is the `now` closure; production gives Unix seconds; no test reads the clock. (g) `plan::tools` gives no tool without a session folder; this is a precondition of the constructor, not a gate (the `Need::SessionDir` gate keeps `make` from being called then; FM§6.4 "a new tool has no check of its own"). (h) `STATUS_LEAD_ONLY` is the SL§6.7 text exactly, with no `zygo: ` prefix; the `status` branch is directly after the `verdict` branch of `run_with`, before the read of `work_units`; `zygo-work` holds no `"plan_status"` literal. (i) Premise P6 fails: four files outside the Files line stop the Acceptance and change by expected values only: `crates/zygo-mcp/tests/tools_list_golden.rs` (`NAMES`), `crates/zygo-mcp/tests/tool_table.rs` (row groups), `crates/zygo-core/tests/module_decl.rs` (two tests), `crates/zygo/tests/definition_hooks.rs` (h4: the session list, a valid `plan_status` argument, the `noted` reply); each is named in the merge record (SL§9 row P5-7, SL-C5). (j) Premise P11 holds in part: the bless of `wiring_goldens_match` writes `settings-member.json` and `settings-not-lead.json`; `settings.json` and `settings-passthrough.json` (compared through `fixture`) get the one entry by hand; `settings-units-off.json` has no diff. (k) A-9.11 goes after A-9.7 in `capabilities.toml` (FM§6.14 text); `met` for both clients with the `tools/list` golden test as evidence (D56 e); the OpenCode grade follows D56 (i); no other grade or `version` changes. (l) Base spec: §13.3 gets the `plan_status` bullet with a dated note and one change-log row; the §8.1 A-9.11 text stays for FM-32 (D56 b); the verb `plan` (§17) stays for SL-13. (m) Acceptance at target level (plan C1 to C16) under the operator test rule; the package-wide run, `forbidden_content` and the workspace floor run at graph completion. (n) One bless run for each golden set, one conformance write run and one plain run. (o) The test-edit check runs once; if the precomputed `literals` miss, one confirming run (a check, not a test). (p) Revert proofs: the `status` branch after `units_on`; `build_from` without the (a) guard; `session_secret` always `Clear`. (q) Backlog: the FM-7 line for SL-12 closes; the FM-10 line stays; the FM-3 review L3 line stays with "SL-12: holds for `plan_status`; check again at FM-26"; the SL-11 review L4 line stays for SL-13 or the render node. (r) No Cargo file changes. (s) The node merges into `phase-5` locally; no pull request. Lead decisions: (t) Plan R1 and R2: (a) and (i) are approved. (u) Plan R3, R4, R7, R10, R13, R14: accepted for this node; each is a backlog line. (v) Plan R5: all refusals are tool errors, as SL§6.7 says. (w) Plan R6: `settings.json` and `settings-passthrough.json` are fixtures read through `fixture`, not goldens that the bless writes; the hand edit is one entry in each, named in `## Test logic edits`. (x) Plan R15: C11 and C15 run one time each and each test is timed; a test over 10 s is reported and gets a backlog line (as `serve_client.rs`); it is not rerun. (y) The node file Parent and the test-edit check use `git merge-base HEAD phase-5`. (z) The implementer reuses built dependencies with `CARGO_TARGET_DIR=/home/kagemartin/Work/zygo/.claude/worktrees/phase-5/target` (D61 y).
- **D65 (lead, 2026-12-02, in execution).** WS-6 (plan `WS-6-plan.md`): (a) Premise PW18 holds (`docs/premises.md:108` `verified`; `fixtures/tmux/pw18.txt:8-10`); the node is built. PW19 was not run (`docs/live-checks.md:744`): no change; the check reads the server and the first pane. (b) `Tmux::server_pid(&self) -> Result<String, MuxError>` is `list-sessions -F '#{pid}'` through `Tmux::call`, first line; `down::guard` uses it in place of its private `server_pid` (the same command, program, socket, `-u`, `LC_ALL=C`, bound and error text). (c) A process is in the slice when its `<proc_dir>/<pid>/cgroup` (default `/proc`) is at most 65 536 bytes, is UTF-8, and has a line whose third `:` field has a `/` part equal to the slice; a pid that is not 1 to 10 ASCII digits, a read that fails, a larger file or no such part fails the check. (d) Item 7: for a slice only, after the AU62 check of the socket that step 9 reads and before its write, the server and the first pane (`=zygo-<name>:<first window>`, `#{pane_pid}`); a failure uses the AU62 `refuse` path (kill the session, undo `tmux_socket` and `slice`) and exits 1 with the WS§6.3 item 7 line, with the read socket; the loadout line stays before it. (e) Item 8: for a state with `slice`, in the step 6 `Exists` arm after `owner_check` and the `--reset`/`--loadout` refusal, before `release_all`; a stored value that fails `valid_slice` is the exit 2 line of WS§6.3; else the server and the stored pane with the lowest window and index (`=zygo-<name>:<w>.<i>`); no stored pane or a failed check exits 1 with the item 8 line; nothing is killed or written. (f) A workspace with no slice reads no pid and no cgroup file. (g) Tests: 16 `slice_cgroup_…` tests in `up_slice.rs`, not ignored, on the WS-2 D-e stand-in seam (D62 r) with three new stand-in answers (`list-sessions`, `#{pane_pid}`, `list-panes`) and cgroup files under a `proc_dir` of the test; the WS-5 `fx` gets a `proc_dir` with good files, and no existing literal is edited; the one `literals` entry of `up_slice.rs` is precomputed, D61 (x). (h) The node Acceptance is package-wide; the node runs the target-level commands T-green and T-files of the plan; `forbidden_content` and the package runs go to the full floor at graph completion. (i) The base spec changes W§8.1 steps 6 and 9, with one change-log row. (j) Commits carry `Refs #28`, no closing keyword. Lead decisions: (k) Plan R1, R2, R3, R5, R7: as the plan recommends (item 8 after `owner_check` and the `--reset` refusal, before `release_all`; the stored pane with the lowest window and index, none is a fail; the item 7 line after the loadout line; the stand-in extended in `up_slice.rs` only; a bad stored slice at item 8 is exit 2). (l) Plan R4: no `--include-ignored` run; the `down` target runs as it is; the shared `server_pid` is covered by an `up_slice` test and by the unchanged command. (m) Plan R8: the three revert proofs run; the implementer reports the test time of each command; a pass of the 5-minute test limit is reported plainly. (n) Plan R9: the old line numbers in the WS spec go to the backlog. (o) The node file Parent and the test-edit check use `git merge-base HEAD phase-5`; one run, one confirming run if the precomputed `literals` miss (D61 x). (p) The implementer uses `CARGO_TARGET_DIR=/home/kagemartin/Work/zygo/.claude/worktrees/phase-5/target` while no other node builds there (backlog: shared target). (q) The node merges into `phase-5` locally; no pull request.
- **D66 (lead, 2026-12-02, in execution).** FM-24 (plan `FM-24-plan.md`): (a) Premise P1 fails: `plan` is not in `Module::ALL` (`mod.rs:199`). So the kind `Workspace`, with the id `workspace`, goes at index 7, directly after `statusline`, and `Module::COUNT` is 8. FM-26 puts `plan` between them. The `FromStr` error text lists the eight ids in that order. (b) `crates/zygo-core/src/module/workspace.rs` holds `Toggle::Always` and the open module gate, with: the hook `workspace` (`Need::Member`, stdin, no deadline, WA-2); the verbs `down`, `ls` and `workspace` (A-23); the doctor checks `tmux`, `workspace-files` and `mail-twin`; the config checks `limits-members`, `mail` and `loadouts`. Each gate is the gate of today. `base.rs` keeps the rest; its `lead_edit` contributions wait for FM-25. (c) Premise P5 fails: four existing `module.rs` tests change (item 5, `module_id_text_debug_and_parse`, `module_declarations_match_rule_4`, `module_declared_and_owner`), and the new `module_workspace_owns_its_row` is added. The new test compares the 9 kinds with the FM§6.1 row. It proves that `base` and `mail` hold none of them, that the hook keeps `Need::Member`, and that the checks `mail` and `mail-twin` have the open gate with no `also` (FM-D16). This departs from the letter of the Acceptance, as D42 and D60 (g) did. (d) In `mod.rs`, doc-test block 1 and two unit tests change. The 8 pinned blocks do not change. (e) In `module_decl.rs`, only the expected owner of the 6 moved checks changes, and the test name stays. `module_gate.rs` does not change (P3b). (f) Premise P2 holds. The `slice` rule is a part of `loadouts` (`check.rs:392-417`), and the workspace lines are a part of `workspace-files`. No other check moves. (g) No file outside the Files line changes. `workspace` has no segment, so `segments()` keeps its order. The order of `declared(..)` for hooks, verbs, doctor checks and config checks changes (the moved names come last). No production code reads that order. (h) The backlog line "FM-15 for FM-23" (declare an `update` doctor check) is not in the FM-24 contract and does not stop its Acceptance. `workspace` is `Always` (FM§6.3), so the condition of the line does not occur. The line stays, addressed to the FM spec owner only (FM§6.1 has no `update` row). (i) Item 33: `crates/zygo-hooks/src/workspace.rs` does not change. The two `view.mail` reads are now at `:256` and `:1093`; the spec text says `:1085` because of earlier line drift. (j) No golden, fixture, conformance file, order list, spec or CI script changes. `## Test logic edits` holds the 4 entries of the plan, written before the one check run. (k) The Acceptance is the target-level runs C1 to C11 under the operator test rule. The workspace-wide checks and `forbidden_content` run in the full floor at graph completion. FM§13 item 34, second sentence, waits for P5-27. (l) Revert proofs: `mail-twin` back in `base`; the check `mail` with `also: ["mail"]`; the hook `workspace` with the open gate. (m) The node merges into `phase-5` locally, with no pull request. The parent and the test-edit check use `git merge-base HEAD phase-5`. Lead decisions: (n) Plan risk 1: accepted, as D60 (g). (o) Plan risk 2: the three-arm `match` in `module_decl.rs`. (p) Plan risk 3: run C1 to C11 and the three revert proofs; the implementer uses `CARGO_TARGET_DIR=/home/kagemartin/.cache/zygo-test-tmp/target-SL-3` (its own target while WS-6 builds in the shared one; backlog: shared target). (q) Plan risk 5: the test name stays (no `renamed` entry). (r) Plan risk 6: the implementer recounts the `literals` entries if the test text differs from the plan; one confirming test-edit run if they miss (D61 x). (s) Plan risk 8: the kind name is `Workspace`. (t) Plan risks 4, 7, 9: no action in this node. Amendment (lead, at the FM-24 report): (u) Premise not foreseen: `crates/zygo-core/tests/module_gate.rs` `hostgate_listed_names_keeps_declared_order` was red at the parent: SL-12 made `plan_status` a `work_units` tool, and the filter `!n.starts_with("work_")` keeps it. SL-12 did not run `module_gate` (D64 C1 named `module`, `module_decl`, `module_boundary` only); the defect stops the FM-24 Acceptance, so it is fixed in FM-24 (the filter also leaves out `plan_status`; one `literals` entry). FM-26 moves `plan_status` to the module `plan` and checks this filter again.
- **D67 (lead, 2026-12-02, in execution).** SL-4 (plan SL-4-plan.md): (a) The seam `ZYGO_TEST_LINE2_EVERY` (feature `test-hooks`) is `Seams.line2_every`, a whole number of 2 or more. Any other value, or an empty one, is ignored with no message, and `ZYGO_TEST_LINE2` then gives content on each run as SL-2 built it. With a value, run k of the hook in one session directory (k from 1) has the content when `k % n == 0`. The count is the file `statusline.line2-runs` of the session directory (`LINE2_RUNS_FILE`), written by `write_atomic` only when both seams are set. It is not atomic between overlapping runs (accepted; a test seam). `pub fn line2_seam(env, session_dir)` is the testable form; `collect` takes one count step for each run. `Seams.test_line2` and its unit test do not change. (b) Premise P7 of the contract fails: `scripts/check-premises.sh:190-192` accepts `SL-PS2`, so the row id is `SL-PS2` (D10), not `PSL2`. P6: `PS1` is at `docs/premises.md:97`. (c) `live-hud.sh` gets the part SL-PS2 on the mock upstream with a temporary `HOME` (as C7; no stored login), `refreshInterval` 2 s, `ZYGO_TEST_LINE2=ps2-line`, `ZYGO_TEST_LINE2_EVERY=2`, 30 s of plain samples every 0.2 s with the count. The analyzer `ps2` judges only stable samples (the count is the same for 0.6 s before and 0.2 s after) and gives the classes `shown`, `lost`, `left`, `doubled`, `misplaced`, `none`. `none` ("not observed") is not the outcome "false". The selfcheck gets five S8 cases. (d) PH2 (session b) and C7 get two rows from `ZYGO_TEST_LINE2`, in place of the removed `verbose` style. The fixture name `p-hud-1-verbose-200.txt` stays. (e) The live run: option (a): `live-hud.sh --only SL-PS2` runs only the new part on the mock upstream with a temporary `HOME` and a stub key, one run by the implementer, recorded as plan step 9; the fixture `fixtures/claude-code/hud/p-hud-1-sl-ps2.json` (outside the Files line, the evidence path `check-premises.sh` requires) joins the node. The full form of `live-hud.sh` (sessions a to d on the owner's stored login; it rewrites every `p-hud-1-*` fixture) is not run. (f) The latch (plan step 2.F) is built only on a `lost`, `left`, `doubled` or `misplaced` outcome. (g) The acceptance runs as the target-level commands C1-C8 (C9, C10 only for "false"), under the operator test rule. `forbidden_content` and the package-wide form run in the full floor at graph completion. (h) The test-edit entries of plan §6 are written before the one check run. (i) The backlog line "SL-2 for the SL-PS2 live run" (`backlog.md:132`) is closed by (a). (j) The node merges into `phase-5` locally; no pull request. Lead decisions: (k) Plan R2: the row id is `SL-PS2`. (l) Plan R3, R4, R6, R7: accepted as the plan recommends (a lost count step between overlapping runs; "not observed" is recorded as not run, not `failed`; the fixture name stays; a not-run result goes to `docs/live-checks.md` under D11). (m) Plan R5: on outcome "false", one extra cache write when the latch first becomes true; no separate file. (n) The live run uses no real credential of the owner; if the mock-upstream form cannot run, the result is `not run` with the reason, and (e) falls back to the contract default (SL§6.2 as written, no latch, one `not run` row). (o) The node file Parent and the test-edit check use `git merge-base HEAD phase-5`; one run, one confirming run if the precomputed entries miss (D61 x).
- **D68 (lead, 2026-12-02, in execution).** SL-13 (plan `SL-13-plan.md`): (a) All seven premises hold. P1: `run_verb` removes `--save` and the first `--` before the handler (`cmd/mod.rs:436-462`). The handler refuses `ctx.save` with the usage line. A `--` follows the shared rule (FM§6.7). P4: the git budget is a private `Duration::from_secs(2)` in `plan.rs`, as `status.rs:24` (`repo::BOUND` is `pub(crate)`, `repo.rs:14`). (b) The verb `plan` comes directly after `work` in `SPECS`, `order::VERBS`, the `base` declarations, `VERBS` (rows 10–20 numbered again) and the `Cmd` enum. Its args are `[report <text>|clear]`, its scope is session, and it uses `PLAIN`. Summary: `The plan lines; report <text> stores the status sentence; clear removes it`. Clap doc: `The plan lines and the lead's report: [report <text>|clear]`. (c) `zygo::cmd::plan` gives `lines`, `current` and `run` as in Produces, and `verb` (calls `run`; the `VERBS` handler, so that the handler regex of `definition_hooks.rs:82` holds). (d) Arguments, in this order: A parse error is exit 2 with the usage line: an unknown `--` argument, a flag with no value, a flag given two times, a `--round` that is not a whole number, flags with no `report`, any word after `clear`, any first word other than `report` or `clear`, or `--save`. Then `report` and `clear` outside a session exit 2 with `zygo plan: not in a zygo session`. Then `store`. Its refusal lines are the tool lines exactly and exit 1. The two secret refusals come from `session_secret(&ctx.paths, dir)`. `report` with no words gives `plan_status: the text is empty`. (e) Lines: The `plan:` parts are program with `done/total` (only the program when total is 0), `running`, `blocked`, `next` and `round`, joined by `; `. An empty part is left out. A report with no graph gives `plan: round <n>`, or no `plan:` line. `report: <text> (<age>)`. Id lists show 3 ids and `+<n>`. Each line goes through `zygo_core::esc`. No cut: the cut is for the width of line 2 (SL-14). (f) Selection: `current` uses rules 1–3 of SL-D10 in a session (report program, `ZYGO_WORK`) and rule 3 only outside a session. The root is `Checkout.main_root` of the process folder (the slash form too, as `status`). The plan read has `plan::BUDGET`. (g) Premise test for "escape character": C0, C1 and DEL are refused by `store` and `load` (`plan_report.rs:76`), so the tests use U+2028 and U+202E. This closes the verb part of backlog lines 66 and 148. The render part stays for SL-14. (h) Three files outside the Files line stop the Acceptance and change by expected values only: `zygo-core/tests/verb_spec.rs`, `zygo-core/tests/module.rs` and `zygo/tests/definition_hooks.rs` (`20` → `21`, as LQ-2). (i) The SL-9 fixture is copied inline into `plan_cmd.rs`. There is no cross-crate read, so `scripts/ci/scope.py` does not change. (j) The slash show form test is `#[ignore = "timing: the 4.5 s prompt hook deadline in the zygo binary"]` and runs once (C5). `report` and `clear` in slash form are not ignored. (k) `slash_parity.rs` gets 7 `SAME` rows and the `Effect` field `plan` (the stored text, without `at`). (l) Goldens: one bless run for each of HC-3 and HC-4, then one plain run. Conformance does not change. (m) The base spec gets the §17 and §17.1 rows and one change-log row. (n) The Acceptance runs as the target-level commands C1–C8 under the operator test rule. `forbidden_content` and the package-wide runs are in the full floor at graph completion. (o) Revert proofs RP1–RP3. (p) The node file Parent and the test-edit check use `git merge-base HEAD phase-5`. There is one run, and one confirming run if the precomputed entries miss (D61 x). (q) The implementer uses `CARGO_TARGET_DIR=/home/kagemartin/Work/zygo/.claude/worktrees/phase-5/target` (no other node builds there now). (r) The node merges into `phase-5` locally. No pull request. Lead decisions: (s) Plan R1-R8, R10-R12: as the plan recommends (`plan` after `work`; exit 1 for a store refusal, exit 2 for usage and "not in a session"; `raw_args: false` and `--save` refused; the SL-9 fixture inline; `plan: fx` with no count at total 0; a `verb` function; U+2028 and U+202E in the tests; the slash show test ignored for timing, one run; the texts of plan §2; the process folder; a local 2 s constant). (t) Plan R9: `definition_hooks` `h1` runs one time and is timed; a test over 10 s is reported and gets a backlog line; no rerun.
- **D69 (lead, 2026-12-02, in execution).** OC-9 (plan `OC-9-plan.md`): (a) Premise P5 fails: conformance check item 7 also reads the `docs/live-checks.md` header (`crates/zygo-core/tests/conformance/model.rs:1236-1239`); `docs/live-checks.md:6` becomes `OpenCode: 2.4.3 or later` and joins the node (header line only; rows stay for OC-10). (b) Premise P6 fails: `crates/zygo-config/tests/client_spec.rs` (`:16` expected value; new test `oc2_version_below_refusal_reads_refuse_below`) and `crates/zygo-core/tests/conformance.rs` (`:826` expected value) join the node; `crates/zygo-launch/src/launcher.rs` gets a `fixture` test-edit entry (`toggle_sites.rs:160`). (c) `refuse_below` uses plain semver order: a prerelease of 2.0.0 is below it and is refused, as a prerelease of a minimum is (`docs/premises.md:3`). (d) The `max_version` refusal and doctor line stay, each with one test on a cloned descriptor; no client sets `max_version`. (e) The refusal line is `zygo: {name} {v} is not supported; zygo supports {name} {min_version} or later`; the doctor arm for `below_refusal` comes before the below-minimum arm. (f) `docs/conformance/opencode.toml` changes `version` only; grades, A-15.3, WA-2.2 and the reasons that name 1.18.16 are OC-10's; `docs/conformance.json` is written again (one write run, one plain run). (g) `docs/premises.md` changes `:3` and `:6` only. `scripts/check-premises.sh`, `scripts/test-check-premises.sh` and `scripts/premises/ver_test.sh` fail on the 14 OpenCode rows at 1.18.16 until OC-10 records them again; backlog line for OC-10 (it names `ver_test.sh`, which is not in the OC-10 Files line). (h) No live run: the contract has no premise; the D61 w and cc live checks go to OC-11 as a backlog line. (i) The backlog lines for OC-9 at `backlog.md:89`, `:111`, `:113` go to OC-10 (grades, rows, evidence); `:105` stays for OC-10; `:120` holds. (j) The acceptance runs at target level (plan C1-C13, W, R1-R5) under the operator test rule; `forbidden_content` and the package-wide form run in the full floor at graph completion. (k) Revert proofs P1-P3 of the plan. (l) The node file Parent and the test-edit check use `git merge-base HEAD phase-5`; one run, one confirming run if the precomputed entries miss (D61 x). (m) The node merges into `phase-5` locally; no pull request. (n) Plan R7, option A: `README.md:147` gets the new OpenCode requirement and joins the node. Lead decisions: (o) Plan R1-R6, R8: option A each (check-premises fails between OC-9 and OC-10, owned by OC-10's Acceptance, backlog line; the three files join; `max_version` refusal and doctor line kept with tests; a 2.0.0 prerelease is refused; the D61 w and cc live checks go to OC-11; backlog lines 89, 111, 113 go to OC-10; the 1.19.6 launch test is not ignored: the 2 s bound is a safety limit of the stub probe, not a measured time, as D62 r). (p) The implementer uses `CARGO_TARGET_DIR=/home/kagemartin/.cache/zygo-test-tmp/target-SL-3` (its own target while SL-13 builds in the shared one).
- **D70 (lead, 2026-12-02, in execution).** SL-5 (plan `SL-5-plan.md`): (a) Premise P1 holds: `render.rs:813-815` uses `LINE_1` and `LINE_1_DROPS` filtered by `LINE_1`, which gives the 14 ids of the SL§6.3 example; the test `layout_default_values_give_todays_line_1_at_each_width` proves it at widths 1 to 200, and `h14_20_…` keeps today's bytes. (b) Premise P2 fails: SL-PS2 is `verified` (`docs/premises.md:111`, D67 f), so no latch exists; nothing is kept and line 2 does not change. (c) `Settings` gets `line1`, `drop` (before `line2`); `check_line1`, `check_drop`, `layout`, `drop_order` are in `zygo_core::statusline`; `read` checks the two keys with them; one fault for each key; faults in key order `line1`, `drop`, `line2`. (d) Reason texts: `expected a list of groups`, `expected a list of segment ids`, `expected a segment id`, `expected at least one group`, `empty group`, `two times in the list`, `pinned; a pinned segment is never removed`, and `unknown segment "<id>"` with the id through `esc` (the one reason that holds the value; the module doc says so). Indexes start at 0. An empty `drop` is valid. (e) `StatuslineConfig` gets `line1` and `drop` as `Option<toml::Value>`; the fault order uses the key before the first `[`. `check.rs` and `launcher.rs` do not change (their code path carries the new keys), so `check_table` and `toggle_sites` do not run and no `fixture` entry is needed for `launcher.rs`. (f) The render takes `layout()` and `drop_order()`, filters the drop order to the ids of the layout, and `name` is hidden only while `worktree` is in the layout and not dropped (SL§6.1 rule 6); `bar` and `percent` keep `gone("ctx")`. `Hud::new` takes the layout; the two unit-test call sites pass `LINE_1`. (g) One new golden `layout-custom.ansi` (OP13 data, layout `CUSTOM` of plan §3.4), written once from the bytes that `layout_custom()` asserts; the six old goldens do not change (`git diff --exit-code`). (h) No file outside the Files line stops the Acceptance (plan §4.1). (i) The Acceptance runs as C1-C5 of the plan at target level under the operator test rule; `forbidden_content` and the package-wide form run in the full floor at graph completion. (j) Revert proofs RP1-RP3. (k) `## Test logic edits` holds the 5 entries of plan §6, written before the one check run; one confirming run if a precomputed entry misses (D61 x). (l) The node file Parent and the test-edit check use `git merge-base HEAD phase-5`. (m) Backlog: the D63 y line (`backlog.md:148`) closes for `line1` and `drop` and stays for `icons` and `colors` (SL-6); the D59 aa line closes (the optional segments show through a `line1` that holds them). (n) The node merges into `phase-5` locally; no pull request. Lead decisions: (o) Plan R1-R12: option A each (the reason texts of (d); the id in `unknown segment` through `esc`, not cut; the four P5-3 spec markers outside the Files line change in SL-5, as SL-3 did; the `name` rule of (f); no binary stderr test; an empty `drop` is valid; a line-2 id gets `unknown segment`, backlog for SL-14; the golden bytes checked against the rules before the one write; one confirming test-edit run; `launcher.rs` and `check.rs` unchanged; the verb refusal stays for SL-7). (p) The implementer uses `CARGO_TARGET_DIR=/home/kagemartin/.cache/zygo-test-tmp/target-SL-4` (its own target among the parallel nodes).
- **D71 (lead, 2026-12-02, in execution).** OC-10 (plan `OC-10-plan.md`): (a) Premises Pr1 and Pr4 hold. Pr2 applies to SP1 only: no 2.x fixture; the run needs private repositories and the owner's credentials. SP1 keeps `verified` and `fixtures/mail-sync/sp1.txt`; its OpenCode part leaves the Agent and Version cells (R1 A), and `docs/live-checks.md` gets row SP1 `not run: no 2.x fixture of SP1 …`. Pr3 applies to PV6: live-checks row with its reason and the default branch `fails`. (b) No live run in OC-10. The ported `live-opencode.sh` runs in OC-11. (c) Files outside the Files line join the node: `crates/zygo-core/tests/client_args.rs` `crates/zygo-launch/tests/stub_launch.rs` `crates/zygo-hooks/tests/shaping_fixtures.rs` `scripts/premises/opencode/mcp_probe_v2.py` `scripts/premises/opencode/zygo-probe-v2/index.js` `scripts/premises/ver_test.sh` the unit-test literal at `crates/zygo-launch/src/client/opencode/mod.rs:1035` and the line comment at `crates/zygo-core/src/client/opencode.rs:374`. (d) `fixtures/opencode/config-schema.json` stays at its path, and the OC-2 readers do not change (backlog line 84 closed, R7 A). (e) The 10 evidence paths of `fixtures/opencode/result.json` are edited by hand to `fixtures/opencode/v-premises/`; no other byte changes (R8 A). (f) The rows of `PR` §4 item 2 are recorded again from the P5-33 fixtures: OpenCode 2.4.3, date 2026-11-30. They are `verified`, except POC2 and Q7 (`failed`). PV1-PV5, PV7 and PV8 get Results rows (R2 A). (g) Grades: A-15.3 and WA-2.2 become `met`. WA-1.1, WA-2.1, WA-2.5, WA-3.2, WA-3.4 get `oc2_member_` evidence. A-7.1 evidence moves to `oc2_plugin_normalize_maps_the_shell_payload_of_the_fixture`. The reasons that name 1.x are written again. No grade falls. Backlog lines 85, 107 and 109 are done. (h) The `bash` alias of `normalize` stays. Backlog line 101 stays, addressed to OC-11 (R3 B). (i) The OpenCode parts of `live-mail.sh`, `live-shaping.sh`, `live-workspace.sh` and `run-smoke.sh` are removed; `run-opencode.sh` (`OC2_PARTS=all`, the default of `run-all.sh`) is the 2.x source of their rows (R4 A). (j) Two 1.x `normalize_*_fixture` tests are removed (R13 A). (k) `docs/live-checks.md` gets one Method line on the removed 1.x fixtures (R11 A). (l) The acceptance runs at target level (plan C1-C13) under the operator test rule. `test-check-premises.sh` and `ver_test.sh` run in the full floor at graph completion (R6 B). `forbidden_content` and the package-wide form also run there. (m) The test-edit check uses `git merge-base HEAD phase-5`: one run, and one confirming run if the precomputed entries miss (D61 x). (n) Revert proofs P1-P3. (o) The node merges into `phase-5` locally; no pull request. Lead decisions: (p) Plan R1, R2, R5, R7-R10, R13: as the plan recommends (the SP1 row loses its OpenCode part and gets a live-checks row; rows for PV1-PV5, PV7, PV8; the live-opencode port runs in OC-11; `config-schema.json` kept; the hand edit of `fixtures/opencode/result.json`; the help-word list checked against the code before the one check run; the shape-off goldens as planned). (q) Plan R6: `scripts/test-check-premises.sh` and `ver_test.sh` take many minutes and pass the operator test limit; they run in the full floor at graph completion, not in the node. (r) Plan R12: `ver_test.sh` case K29 already fails before OC-10; it is corrected in this node (the file joins). (s) Plan R14: a conflict with SL-16, FM-25 or SL-5 is resolved at merge on the node branch. (t) The implementer uses `CARGO_TARGET_DIR=/home/kagemartin/.cache/zygo-test-tmp/target-OC-10` (its own, cold; other nodes build in parallel).
- **D72 (lead, 2026-12-02, in execution).** SL-16 (plan `SL-16-plan.md`): (a) The premises hold. P1: the update line of UP-4 is the last push of `status::run` (`status.rs:99`), so the plan lines go after it and are the last lines. P2: `plan::current` returns Options with no error (`plan.rs:120-132`). The budget-past case is proved by `planverb_git_budget_past_gives_the_report_lines_only` (`plan.rs:205`). The SL-16 test is the no-root case, because `current_with` is private to a file outside the Files line. (b) `status::run` gets two lines after `:99`: `super::plan::current(ctx, repo, now)` and `lines.extend(super::plan::lines(…))`. The signature is kept. Escaping is done only in `plan::lines`. `hide` does not change the plan lines. (c) The root is from the `repo` that `run` gets (`repo_top()` in `verb`). Thus `plan::current` runs one more `repo::checkout` within its 2 s budget; this is accepted (plan R1). (d) The 10 tests `planlines_…` are in `plan_cmd.rs`. They call `zygo::cmd::status::run` directly (with a `VerbCtx` of the scratch home; the user config `[work] sources = []` makes `work: none` with no git wait) and the binary. A session folder with no url file is the unreachable session. (e) `planlines_slash_status_fixture_matches_the_command` is `#[ignore = "timing: the 4.5 s prompt hook deadline in the zygo binary"]` and runs once (C3). The slash test outside a repository is not ignored. (f) No file outside the Files line changes. `slash_parity.rs` is not changed; its status test `status_and_help_differ_only_in_the_window_inside_the_agent_shell` runs once (C5). `definition_hooks` p2, p5 and h1 run once (C6). (g) No golden, conformance or `scope.py` change. (h) The Acceptance runs as the target-level commands C1-C6. `forbidden_content` and the package-wide runs are in the full floor at graph completion. (i) Revert proofs RP1-RP3. (j) The test-edit check runs once with `git merge-base HEAD phase-5`, with the precomputed `literals` entry for `plan_cmd.rs`, and one confirming run if it misses (D61 x). (k) The node merges into `phase-5` locally; no pull request. (l) Lead decisions: plan risks R1-R6 as the plan recommends (one more git checkout within its budget is accepted; the ignored `SAME` table and `session_change` loop tests are not run; h1 runs once and is timed, a test over 10 s is reported with a backlog line and no rerun (D68 t); the given TMPDIR; no retry under load; the `sources` fallback if the config refuses `[]`). (m) The implementer uses `CARGO_TARGET_DIR=/home/kagemartin/Work/zygo/.claude/worktrees/phase-5/target` (its own target among the parallel nodes). Amendment (lead, at the SL-16 review): (n) Review M1: `/zygo:status` runs two `repo::checkout` calls in series (in `status::verb` and in `plan::current`), each with a 2 s budget, plus `plan::select`, none cut to the slash verb time left; with slow git the status passes the 4.5 s prompt hook deadline and the user loses the whole status. This is a defect the node adds to its own Acceptance item (the slash form), so it is fixed in SL-16: `crates/zygo/src/cmd/plan.rs` joins the node for one change, the plan git deadline cut to the time left as `lead_edit.rs:41` and `verbs.rs:232` do.
- **D73 (lead, 2026-12-02, in execution).** FM-25 (plan `FM-25-plan.md`): (a) `plan` is not in `Module::ALL` (`mod.rs:200`), so the kind `LeadEdit`, id `lead_edit`, goes last at index 8, and `Module::COUNT` is 9; FM-26 puts `plan` before `workspace`. The `FromStr` text lists the nine ids in that order. (b) `crates/zygo-core/src/module/lead_edit.rs` holds `Toggle::Always` and the open module gate, with the hook `role-guard` (`Need::Lead`, stdin, 5 s, A-15), the verb `lead-edit` (A-23), the config check `limits-lead-edit` (open gate) and the guard `lead` (`Need::Lead`, A-15). Each gate is the gate of today; the gate reads no client fact (premise P2 holds: `lead_quick_edit` is read from the session view). `base.rs` loses `LEAD` and the `Need` import; its header names `plan` (FM-26) as the one contribution that waits. (c) Premise P1 holds: P5-41 is done (LQ-1, LQ-2), so the verb moves. Premise P5 fails: four `module.rs` tests change (item 5, `module_id_text_debug_and_parse`, `module_declarations_match_rule_4`, `module_declared_and_owner`), and `module_lead_edit_owns_its_row` is added; it compares the 9 kinds with the FM§6.1 row, proves that `base` holds none of them, and that the hook and the guard keep `Need::Lead` and the verb A-23. This departs from the letter of the Acceptance, as D42, D60 (g) and D66 (c) did. (d) In `mod.rs`, doc-test block 1 and two unit tests change; the 8 pinned blocks do not. (e) In `module_decl.rs` only the expected owner of the guard `lead` and of the check `limits-lead-edit` changes (one new `match` arm; the test names stay). `module_gate.rs` does not change (P3b). (f) No file outside the Files line changes. The declared order changes (the moved names come last); no production code reads it. (g) No golden, fixture, conformance file, order list, spec or CI script changes. `## Test logic edits` holds the 4 entries of the plan, written before the one check run. (h) The Acceptance is the target-level runs C1 to C10 under the operator test rule; the workspace-wide checks and `forbidden_content` run in the full floor at graph completion. FM§13 item 34, second sentence, waits for P5-27. (i) Revert proofs: `limits-lead-edit` back in `base`; the hook `role-guard` with the open gate; the guard `lead` with the open gate. (j) The node merges into `phase-5` locally, with no pull request; the parent and the test-edit check use `git merge-base HEAD phase-5`. Lead decisions: (k) Plan risks 1, 2, 4-7: as the plan recommends (the four `module.rs` tests, as D60 g and D66 c; the `base.rs` header names `plan` (FM-26); C9 and C10 run one time each; the test name stays (D66 q); a missed entry is corrected with one confirming run (D61 x); the kind `LeadEdit`). (l) Plan risk 3: run C1-C10 and R1-R3; the implementer uses `CARGO_TARGET_DIR=/home/kagemartin/.cache/zygo-test-tmp/target-SL-3` (its own target; other nodes build in parallel). (m) Plan risk 8: no action.

## 2. How the integrator applied the decisions

- **D4.** `P5-31` → UP-4 (FM-7: the A-22 registry and grade files). `P5-38` → OC-9 (UP-6 consumes `min_version`). `P5-35` → OC-6 (FM-10 consumes `ws`). `P5-44` → NP-1 (FM-14, FM-28) and NP-2 (PS-2). `P5-40` → EN-7, and `P5-42`, `P5-43` → WS-6 (FM-22). `P5-7` → SL-12, SL-13; `P5-8` → SL-14 (FM-26). `P5-33` → no node (the row is done). Produces lines corrected so that a consumed name resolves: FM-4 (`ToolGroup`), FM-14 (`Sentence`), NP-1 (`NAV_PLUGINS`), FM-9 (`WIRING`, as a behavior), OC-6 (`PLUGIN_V2_GOLDEN`).
- **D5.** Fixed order: FM-3, FM-4, FM-5, FM-7, FM-9 → SL-12 → SL-13 → SL-14 → FM-26. SL-12 also depends on FM-5 (the tool is listed through `TOOLS` with no `if` in `build_with`), on FM-7 (the `listed` check exists, and SL-12 adds criterion `A-9.11`) and on FM-9 (the `PreToolUse` entry comes from the declaration; SL-12 does not change `claude_code/mod.rs`, and the file left its Files line). The two-outcome premises of SL-12, SL-13, SL-14, FM-3, FM-5, FM-7, FM-9 and FM-26 on this point have the fixed order.
- **D9.** UP-8 needs OC-9 through UP-7 and UP-6 (`min_version`). UP-8 before SL-1 makes SL-1, all SL nodes and the FM nodes after them wait for UP-5 to UP-8. The chosen order is UP-8 after SL-15: UP-8 has few dependents (PS-3, FM-22, FM-31 and the nodes after them). UP-8 builds no verbose form. UP-3 is before SL-1 and builds the two forms of K§6.5.5; SL-2 removes the verbose form.
- **D10.** Only `PS1` collides. The ids of the other new premises (`PW18`, `PW19`, `EN1`, `PU1`, `PU2`, `PV1` to `PV8`, `PF1` to `PF3`, `NP-P1`, `PP1`, `PP2`) are not in `docs/premises.md`.
- **D11.** The record of a premise that was not run is one row in the Results table of `docs/live-checks.md` (that table has the cell `not run: <reason>` today). Changed contracts: EN-2, EN-4, UP-5, UP-6, UP-7, UP-8, WS-3, WS-5, WS-6, OC-10, PS-3. SL-4 and SL-15 had this form. PS-3 adds the id `PP1` to the id list of `scripts/check-premises.sh` only when the row exists.
- **D13, not applied as written.** A row is at most 600 characters, and 102 ids are longer. REL-1 depends on each node that has no dependent; each other node is then an ancestor of REL-1, which a script confirmed. The deletion and the roadmap rows are step (h) of REL-1, a closing pull request into `main` after the release, because REL-1 starts only after `phase-5` is on `main`.
- **D14.** One `cargo test` call: EN-1, EN-3, EN-6, LQ-1, LQ-2, UP-1, UP-2, UP-3, UP-4, UP-7, UP-8, WS-1, WS-2, WS-4, WS-5, WS-6, PS-2 (after the audit of 2026-12-01: WS-1 and WS-2 joined their commands into one call, F7; EN-5, EN-7 and PS-1 have a script). Where a call names whole crates in place of single targets, it runs more tests than the planner's commands, not fewer. Eleven scripts: `scripts/accept/EN-2.sh`, `EN-5.sh`, `EN-7.sh`, `NP-1.sh`, `UP-5.sh`, `UP-6.sh`, `WS-3.sh`, `PS-1.sh`, `PS-3.sh`, `FM-32.sh`, `REL-1.sh`; each joins `sh scripts/check-premises.sh`, `gh` calls or a second `cargo test` call with other checks. Six are of the integrator; five are of the audit of 2026-12-01: `EN-5.sh` (the filtered command does not run the golden test of HC-1, F1), `EN-7.sh` (the filtered command and the whole suite of the crate, F7; the first form left the whole suite to the CI of the pull request), `NP-1.sh` (F9), `PS-1.sh` (`--include-ignored` for the target `sync_external` only, F5), `FM-32.sh` (one `grep -q -F` for each row of FM§12, F8). No script file exists before its node adds it; each is in the Files line of its node. `cargo test -p a -p b --test x --test y` was run on this repository with two packages that each have one of the two targets: cargo accepts it.
- **D17, D8.** The method: the nodes are put in graph order (dependency depth first, then the prefix order LQ, EN, NP, WS, HC, OC, UP, PS, SL, FM); for each shared file, each node that changes it depends on the node before it in that order, when no path exists. The table of section 3 gives each such edge. Generated files (`docs/conformance.md`, `docs/conformance.json`) stay in the Files lines, because a node that changes a registry or grade file must write them again.
- **D18.** Raised to `judgment` for three or more consumers of the produced interface: HC-1, HC-2, HC-3, HC-4, HC-5, HC-8, HC-10, OC-1, OC-2, OC-9, UP-3, SL-5, SL-13, SL-14, FM-1, FM-4, FM-7. Raised for a security risk: LQ-1 and LQ-2 (the lead guard and its reset), WS-4 (a config value that becomes an argument of `systemd-run`), UP-7 (an answer from the network that is not trusted).
- **D19.** The spec change is made. PS-3: the file `scripts/premises/live-doctor.sh`, the Spec clause and the premise about the marketplace name are removed. The coverage line and the doubt of the PS fragment on this point are not in this file.

- **D20.** No change of a node or of a spec: NP§6.1 and NP-D1 to NP-D3 state the decision, and NP-1 and NP-2 build it.

- **D21.** The plugin sources spec is changed (its change-log line of 2026-12-01 names the decision): PS-D9 is the operator's decision for the default; PS-D14 (author) is the mechanism; PS-D15 holds the lead's calls 2 to 6 and 8; PS-D16 (author) holds what `zygo doctor`, `zygo plugins list` and the installers do. PS-3 owns all of it: its Spec, Files, Produces, Acceptance and Premises lines are changed, and the acceptance items 28 to 35 of the spec are new. PS-1 and PS-2 build nothing new; the Spec line of PS-1 names the two normal paths of PS§6.10. The non-goal of the built-in `default_on` (PS§3) moved from PS-1 to PS-3 in the coverage table. New files in the Files line of PS-3: `crates/zygo-plugins/tests/builtin.rs` (shared with NP-2), `crates/zygo-plugins/tests/sync.rs` and `crates/zygo-plugins/tests/marketplace.rs` (shared with PS-1 and with nodes before it), `crates/zygo/tests/slash_parity.rs` (shared with LQ-2, SL-2, SL-7, SL-13, SL-16, FM-11, FM-13 and FM-31). The validator finds a dependency path for each pair with the edges that exist (PS-3 is late in each chain, and FM-31 depends on PS-3), so no edge is added and no edge is turned; the file `slash_parity.rs` is added to the row FM-31 / PS-3 of section 3. The acceptance script of PS-3 gets a third command, `sh scripts/pin-builtin-marketplace.sh --check`, which shows that the built-in approval data did not change. The graph header has one more global constraint for PS, and the review focus lines 80 and 85 are written again. The spec row PP1 of PS§11 and acceptance item 22 now follow D11; the doubt on this point is removed from section 7.

- **D22.** The plugin sources spec is changed (its change-log line of 2026-12-01 names the decision): the new section PS§6.11 holds the rules; PS-D17 and PS-D18 are the operator's decisions, PS-D19 holds the lead's calls 6 to 11, and PS-D20 holds the author's calls. The spec text that the decision made false is corrected: PS-G4, PS-C2 ("A launch never prompts"), PS§6.4, PS§6.6, PS§6.8, PS§6.9, PS§6.10, PS-D15 (a), PS§12 and PS§14; PS§13 gets the items 36 to 46. What the code of today does (read at commit `a07a8439`): the launch asks no question about a plugin (`crates/zygo-launch/src/launcher.rs:678-690`); the launch has one question, the update question, with its own limits (`crates/zygo/src/cmd/update.rs:288-308`), and the plugin question keeps those limits; the approval line of today holds the complete command with the real id (`crates/zygo-plugins/src/snapshot.rs:116-119`), so it does not change; the approval row has three fields, and its reader accepts a key that it does not know (`crates/zygo-plugins/src/approve.rs:26-31`), so one more field holds the record. The work is one new node, **PS-4**, not a part of PS-3: PS-3 is the largest contract of the fragment already, and PS-4 changes other files (`approve.rs`, `plugins.rs`, `launcher.rs`) and has its own trust rule for a reviewer. PS-4 depends on FM-32: FM-32 is the last node of the base-spec chain, and it is after PS-3 (`snapshot.rs`, `select.rs`, `docs/install.md`, `tests/claude_code.rs`), FM-22 (`doctor.rs`), UP-8 (`launcher.rs`, `tests/launcher.rs`), SL-13 (`cmd/mod.rs`) and PS-2 (`plugins.rs`), so one edge gives a path for each shared file. PS-4 is a leaf, so REL-1 depends on it, in place of FM-32 (the row of REL-1 holds the nodes that have no dependent). The graph has 104 nodes; the row of PS-4 is in `backlog.md` (`graph.md` holds 25 open rows). The acceptance of PS-4 is one script, `scripts/accept/PS-4.sh`, the twelfth script of D14. The graph header: the PS constraint on PS-C2 and the constraint "zygo never approves" are written again, one constraint on the source approval is new, review focus line 80 names the launch that is not interactive, and the lines 130 to 134 are new. PS-1, PS-2 and PS-3 have no change of a contract: their tests have no terminal, so each of their acceptance items holds as written (PS§13, first paragraph). In PS§12, the rows that PS-3 builds are true before and after PS-4; the rows with the mark PS§6.11 are of PS-4. `docs/roadmap/phase-5.md` row P5-45 has no change. In the same change, three corrections of the lead: the Acceptance and the step (h) of REL-1 follow its premise 4 (a release run that failed or was cancelled: the script reads no release notes and no issue state); Workflows item (2) of the graph names the exception of REL-1; PS§12 criterion A-11.3 says the grade when PP1 is not run.

## 3. Edges that the integrator added or turned

An edge that is implied by another edge is not in the node table (the table holds the transitive reduction), so a row of the first table can be absent from a Depends cell and still hold through a path.

Order decisions of the integrator (not from one file chain alone):

| Later node | Earlier node | Reason |
|---|---|---|
| EN-3 | WS-1 | Turned: the WS planner had WS-1 after EN-3 (shared `crates/zygo/src/cmd/member.rs`, `crates/zygo/tests/workspace_member.rs`; no name consumed). WS-1 is small and is in the Next line; the direct start waits for the pane line. |
| NP-1 | EN-1 | Shared `crates/zygo-core/src/session_view.rs`. Only one can be first, and EN is before NP in the work order. After the audit of 2026-12-01 the Next line names EN-1 and not NP-1, because NP-1 is not ready at the start. |
| UP-1 | HC-6 | Shared `crates/zygo-core/src/lib.rs` (one `pub mod` line each; HC-5 and HC-6 change it too). The module registry is before the update state, so that HC-6 and its dependents do not wait for UP-1. |
| SL-1 | FM-3 | Shared files of `crates/zygo-core/src/module/`. The declaration types are before the segment registry, so the FM nodes do not wait for the update notices. |
| SL-12 | FM-5, FM-7, FM-9 | D5: see section 2. |
| SL-13 | FM-13 | The verb registry of P5-17 is before the verb `plan` (the premise of SL-13); shared `crates/zygo-core/src/verbs.rs`, `crates/zygo/src/cmd/mod.rs`. |
| FM-26 | SL-12, SL-13, SL-14 | D5: the module `plan` takes the tool, the verb and the nine segments. |
| UP-8 | SL-15 | D9: see section 2. |
| UP-7 | SL-6 | Shared `crates/zygo-config/src/check.rs`, `schema.rs`. UP-7 waits for OC-9 through UP-6; it is after the status line config nodes, so that it does not hold them. |
| OC-9 | SL-4 | Shared `docs/premises.md`. SL-4 is before OC-9, so that SL-5 and the nodes after it do not wait for a second OpenCode node. |
| WS-5 | OC-8 | Shared `docs/specs/2026-11-20-workspaces-design.md`. WS-5 and WS-6 can become `DROPPED(PW18 failed)` (audit F3); they are last in the chain of that file, so that no OpenCode node depends on them. |
| FM-22 | UP-7, UP-8, SL-7, SL-8, PS-3 | Shared `crates/zygo/src/cmd/member.rs`, `doctor.rs`, `verbs.rs`. FM-22 depends on WS-6 (the FM planner's edge). FM-22 is last in each of these chains. After audit F3 a failed PW18 blocks no node: WS-5 and WS-6 are `DROPPED`, WS-3 removes `WS-6` from the Depends cell of FM-22, and FM-22, FM-32 and REL-1 go on. |
| PS-1 | OC-10 | Shared base spec. The plugin sources chain (P5-45; the roadmap gives it no feature dependency) is late in the chain of each shared file, so that it blocks few nodes; before this choice PS-3 was before FM-2, FM-7, FM-9, FM-15, FM-16 and OC-5. |
| PS-3 | SL-8, SL-15, SL-18 | The same reason: shared `doctor.rs`, `usage_doctor.rs`, `docs/premises.md`, the conformance files, the base spec. |
| HC-11, HC-12, HC-13 | FM-30; HC-11 also FM-5; HC-13 also FM-4, FM-14 | D4: the HC planner's edges to `P5-28`, `P5-12`, `P5-10`, `P5-18`. |
| FM-10, SL-17 | OC-6 | D7: `PLUGIN_V2_GOLDEN`. |
| FM-14, FM-28 | NP-1 | D6, D4. |
| LQ-2 | HC-3, HC-4 | Audit F1 (2026-12-01): the entry `lead-edit` of `VERB_SPECS` makes a command file (`crates/zygo-plugins/src/embedded.rs:33`) and a line of `zygo help` (`crates/zygo/src/cmd/help.rs:86`), and its `Cmd` variant makes a line of `zygo --help`. LQ-2 lists the stored files of HC-3 and HC-4 that change and consumes the three golden tests, as SL-13 does. FM-11 gets its path to HC-4 through LQ-2. The edges FM-11 → HC-3, FM-12 → HC-4 and FM-13 → HC-4 are now implied by a path through LQ-2; they stay in the node table. |
| EN-5 | HC-1 | Audit F1 (2026-12-01): EN-5 changes the mail tool descriptions for a direct member (`crates/zygo-mcp/src/tools/mail.rs:29`, `NO_WAKE`). EN-5 lists the two `direct.json` files of HC-1 and consumes `tools_list_matches_the_goldens`. |

The sweep of audit F1 (2026-12-01) over all 103 nodes: each node that changes `VERB_SPECS`, a tool description, an embedded plugin file or the output of `zygo help` or `zygo --help` was compared with the HC node that stores the golden file. Two nodes had no path and no stored file in the Files line: LQ-2 and EN-5 (the two rows above). SL-2, SL-7, SL-12 and SL-13 had the path and the files. FM-4, FM-5, FM-11, FM-12, FM-13 and the module nodes FM-23 to FM-26 have the path and change no stored file (their contracts say so). NP-1, NP-2, PS-1, PS-2, PS-3, EN-6 and WS-1 change none of the four sources.

One chain for each shared file, in graph order (D8, D17). Each line is an edge that is in the node table and that no planner gave:

| Later node | Earlier node | Shared files |
|---|---|---|
| LQ-2 | NP-1 | `docs/specs/2026-11-18-zygo-design.md` |
| EN-3 | NP-1 | `crates/zygo-launch/src/launcher.rs` |
| EN-4 | NP-1 | `crates/zygo-hooks/tests/session_text.rs` |
| NP-1 | EN-1 | `crates/zygo-core/src/session_view.rs` |
| NP-2 | LQ-2 | `crates/zygo-plugins/tests/snapshot.rs`, `docs/specs/2026-11-18-zygo-design.md` |
| HC-8 | HC-7 | `crates/zygo-core/src/module/mod.rs` |
| HC-9 | OC-1 | `scripts/ci/scope.py`, `scripts/ci/scope_test.py` |
| HC-13 | PS-3 | `crates/zygo/tests/usage_doctor.rs`, `docs/specs/2026-11-18-zygo-design.md` |
| OC-2 | NP-2 | `docs/specs/2026-11-18-zygo-design.md` |
| OC-4 | HC-8 | `crates/zygo-core/src/client/opencode.rs` |
| OC-5 | EN-4 | `crates/zygo-hooks/tests/session_text.rs` |
| OC-5 | WS-4 | `docs/specs/2026-11-20-workspaces-design.md` |
| OC-6 | EN-3 | `crates/zygo-launch/tests/stub_member.rs` |
| OC-7 | UP-4 | `docs/specs/2026-11-18-zygo-design.md` |
| OC-8 | SL-2 | `crates/zygo-launch/src/launcher.rs`, `docs/specs/2026-11-18-zygo-design.md` |
| OC-8 | FM-10 | `crates/zygo-launch/src/client/opencode/mod.rs` |
| OC-9 | SL-12 | `crates/zygo-launch/tests/stub_launch.rs`, `docs/conformance.json`, `docs/conformance.md`, `docs/conformance/opencode.toml` |
| OC-10 | SL-13 | `crates/zygo/tests/cli_surface.rs`, `docs/specs/2026-11-18-zygo-design.md` |
| UP-2 | EN-3 | `crates/zygo/src/cmd/member.rs` |
| UP-4 | OC-5 | `docs/specs/2026-11-18-zygo-design.md` |
| UP-6 | OC-10 | `docs/live-checks.md`, `docs/premises.md`, `fixtures/opencode/update/summary.txt`, `scripts/premises/run-all.sh` |
| UP-8 | SL-8 | `crates/zygo/src/cmd/doctor.rs` |
| UP-8 | SL-18 | `docs/conformance.json`, `docs/conformance.md`, `docs/conformance/claude-code.toml`, `docs/conformance/opencode.toml` |
| PS-1 | UP-7 | `docs/specs/2026-11-18-zygo-design.md` |
| PS-2 | SL-7 | `crates/zygo-plugins/tests/snapshot.rs` |
| PS-3 | UP-8 | `crates/zygo/src/cmd/doctor.rs`, `docs/conformance.json`, `docs/conformance.md`, `docs/conformance/claude-code.toml`, `docs/conformance/opencode.toml` |
| SL-2 | OC-7 | `docs/specs/2026-11-18-zygo-design.md` |
| SL-2 | FM-2 | `crates/zygo-launch/src/launcher.rs` |
| SL-2 | FM-7 | `docs/conformance.json`, `docs/conformance.md`, `docs/conformance/claude-code.toml` |
| SL-2 | FM-11 | `crates/zygo-core/src/verbs.rs` |
| SL-2 | FM-12 | `crates/zygo/src/cmd/help.rs`, `crates/zygo/src/cmd/verbs.rs` |
| SL-2 | FM-16 | `crates/zygo-config/src/check.rs` |
| SL-3 | OC-8 | `crates/zygo-launch/src/launcher.rs` |
| SL-4 | UP-5 | `docs/live-checks.md`, `docs/premises.md` |
| SL-5 | OC-9 | `crates/zygo-launch/src/launcher.rs` |
| SL-7 | OC-10 | `crates/zygo/tests/cli_surface.rs` |
| SL-12 | OC-8 | `crates/zygo-launch/tests/stub_launch.rs`, `docs/specs/2026-11-18-zygo-design.md` |
| SL-12 | FM-23 | `crates/zygo-core/src/module/mod.rs`, `crates/zygo-core/tests/module.rs` |
| SL-12 | FM-28 | `crates/zygo-work/src/hooks.rs` |
| SL-13 | FM-24 | `crates/zygo-core/src/module/base.rs` |
| SL-14 | FM-25 | `crates/zygo-core/src/module/base.rs` |
| SL-15 | UP-6 | `docs/live-checks.md`, `docs/premises.md` |
| SL-18 | PS-2 | `docs/specs/2026-11-18-zygo-design.md` |
| FM-1 | UP-3 | `crates/zygo-core/src/session_view.rs` |
| FM-2 | UP-4 | `crates/zygo-launch/src/launcher.rs` |
| FM-4 | EN-5 | `crates/zygo-mcp/src/tools/mail.rs` |
| FM-10 | OC-7 | `crates/zygo-launch/src/client/opencode/mod.rs` |
| FM-15 | UP-4 | `crates/zygo/src/cmd/doctor.rs` |
| FM-16 | WS-4 | `crates/zygo-config/src/check.rs` |
| FM-24 | SL-12 | `crates/zygo-core/src/module/mod.rs`, `crates/zygo-core/tests/module.rs` |
| FM-25 | SL-13 | `crates/zygo-core/src/module/base.rs` |
| FM-31 | HC-12 | `crates/zygo-core/src/module/results.rs`, `crates/zygo-core/src/module/work_units.rs` |
| FM-31 | PS-3 | `docs/conformance.json`, `docs/conformance.md`, `docs/conformance/capabilities.toml`, `docs/conformance/claude-code.toml`, `docs/conformance/opencode.toml`, `crates/zygo/tests/slash_parity.rs` (D21) |
| FM-32 | HC-13 | `docs/specs/2026-11-18-zygo-design.md` |

Audit F11 (lead's call, 2026-12-01): the edges UP-1 → HC-6 (one `pub mod` line in `crates/zygo-core/src/lib.rs`) and WS-5 → OC-8 (the shared file `docs/specs/2026-11-20-workspaces-design.md`) were to be removed when the validator permits a graph without them. It does not: without UP-1 → HC-6 the validator reports `HC-5 and UP-1 both change crates/zygo-core/src/lib.rs but neither depends on the other` and the same for HC-6; without WS-5 → OC-8 it reports the same defect for `docs/specs/2026-11-20-workspaces-design.md` and the pairs of OC-5, OC-6 and OC-8 with WS-5 and WS-6. The two edges stay, and the two contracts get no rebase premise.

Edges between two prefixes in the node table (REL-1 not counted): 88 (85 before audit F1, which added LQ-2 → HC-3, LQ-2 → HC-4 and EN-5 → HC-1).

## 4. Roadmap rows and their nodes

| Row | Nodes | State at the creation of the graph |
|---|---|---|
| P5-1 | SL-1 | open |
| P5-2 | SL-2, SL-3, SL-4 | open |
| P5-3 | SL-5 | open |
| P5-4 | SL-6 | open |
| P5-5 | SL-7, SL-8 | open |
| P5-6 | SL-9, SL-10 | open |
| P5-7 | SL-11, SL-12, SL-13 | open |
| P5-8 | SL-14, SL-15 | open |
| P5-9 | SL-16, SL-17, SL-18 | open |
| P5-10 | FM-3, FM-4, FM-32 | open |
| P5-11 | FM-1, FM-2, FM-32 | open |
| P5-12 | FM-5, FM-32 | open |
| P5-13 | FM-6, FM-32 | open |
| P5-14 | FM-7, FM-32 | open |
| P5-15 | HC-6, HC-7 | open |
| P5-16 | FM-3, FM-8, FM-9, FM-10, FM-32 | open |
| P5-17 | FM-3, FM-11, FM-12, FM-13, FM-32 | open |
| P5-18 | FM-3, FM-14, FM-32 | open |
| P5-19 | FM-1, FM-2, FM-32 | open |
| P5-20 | FM-3, FM-15, FM-16, FM-32 | open |
| P5-21 | FM-3, FM-17, FM-32 | open |
| P5-22 | FM-18, FM-32 | open |
| P5-23 | FM-19, FM-32 | open |
| P5-24 | FM-20, FM-21, FM-32 | open |
| P5-25 | HC-5 | open |
| P5-26 | FM-22, FM-32 | open |
| P5-27 | HC-10, HC-11, HC-12, HC-13 | open |
| P5-28 | FM-12, FM-23, FM-24, FM-25, FM-26, FM-27, FM-28, FM-29, FM-30, FM-32 | open |
| P5-29 | HC-1, HC-2, HC-3, HC-4, HC-8, HC-9 | open |
| P5-30 | FM-31, FM-32 | open |
| P5-31 | UP-1, UP-2, UP-3, UP-4 | open |
| P5-32 | UP-5, UP-6, UP-7, UP-8 | open |
| P5-33 | — | done on `main`: commit `222f2218` (the OpenCode 2 premise run). No node; OC-1 holds the follow-up |
| P5-34 | OC-1, OC-4, OC-7 | open |
| P5-35 | OC-1, OC-5, OC-6 | open |
| P5-36 | OC-8 | open |
| P5-37 | OC-1, OC-2, OC-3 | open |
| P5-38 | OC-9, OC-10, OC-11 | open |
| P5-39 | — | done on `main`: pull request #318 (Claude Code). No node |
| P5-40 | EN-1, EN-2, EN-3, EN-4, EN-5, EN-6, EN-7 | done in part on `main`: pull request #324 (merge `7005e382`); the EN nodes build the rest |
| P5-41 | LQ-1, LQ-2 | open |
| P5-42 | WS-1, WS-2, REL-1 | open |
| P5-43 | WS-3, WS-4, WS-5, WS-6, REL-1 | open |
| P5-44 | NP-1, NP-2 | open |
| P5-45 | PS-1, PS-2, PS-3, PS-4 | open |

## 5. Coverage

From each spec section, acceptance item, premise and base-spec change to the node that covers it. The tables are those of the planners, with the node ids of the graph.

### Workspace slice, update notices, enlistment, lead edit reset, release (prefixes WS, UP, EN, LQ, REL)

Workspace slice spec:

| Spec item | Node |
|---|---|
| WS§1 (intent, triage) | WS-1, WS-2, WS-3 (table row 3) |
| WS-G1 | WS-1 |
| WS-G2 | WS-2 |
| WS-G3 | WS-4, WS-5 |
| WS-G4 | WS-6 |
| WS§3 non-goals; WS§8 rejected alternatives | WS-4 (the adopt verb in W:598; no slice in a repository file), WS-5, WS-6; no node builds a non-goal |
| WS-C1, WS-C2 | WS-5 |
| WS-C3 | WS-2 |
| WS-C4 | WS-3, WS-5, WS-6 |
| WS-C5 | WS-4 |
| WS§6.1 | WS-1 |
| WS§6.2 | WS-2 (the two lines), WS-5 (the `slice` part) |
| WS§6.3 "The key" | WS-4 |
| WS§6.3 "The state" | WS-4 (the field), WS-5 (the step 8 write) |
| WS§6.3 "The server" items 1 to 6, 9, 10; "Nested slices" | WS-5 |
| WS§6.3 "The server" items 7, 8 | WS-6 |
| WS§6.4 | WS-4, WS-5 |
| WS§6.5 | WS-1 (5), WS-4 (1), WS-5 (1, 2, 4, 5; normal path; failure of `systemd-run`), WS-6 (3; failure of the check; two actors; the repair and the live session) |
| WS-D1, WS-D2 | WS-1 |
| WS-D3 | WS-2 |
| WS-D4, WS-D5, WS-D6, WS-D11 | WS-4 |
| WS-D7, WS-D8 | WS-5 |
| WS-D9 | WS-6 |
| WS-D10 | WS-4 (the field), WS-5 (the restore) |
| WS§9 (files) | each WS node, by its **Files** line |
| WS§10 (left to the builder) | WS-4 (the value function), WS-1 (the exit class), WS-5 and WS-6 (helpers, test doubles, the seam), WS-2 (the list of changed tests) |
| PW18, PW19 | WS-3 (measurement and record), WS-5 and WS-6 (the action for each outcome) |
| WS§12 row "W§8.2 step 8, AU15, AU17" | WS-1 |
| WS§12 row "W§8.1 steps 5 to 9, step 13" | WS-2 (the loadout line), WS-5 (checks, stored `slice`, own socket, wrapper), WS-6 (the two cgroup checks) |
| WS§12 row "AU62" | WS-5 |
| WS§12 rows "W§7", "W§11", "W:598" | WS-4 |
| WS§13 items 1 to 4 | WS-1 |
| WS§13 items 5, 6 | WS-2 |
| WS§13 items 7, 8 | WS-4 |
| WS§13 items 9, 11, 12, 13, 14 | WS-5 |
| WS§13 items 10, 10a | WS-6 |
| WS§13 item 15 | WS-5 (the tmux arguments), WS-6 (no cgroup read) |
| WS§13 item 16 | WS-3 |
| WS§13 item 17 | WS-1 to WS-6 (global constraint) |
| WS§13 item 18 | REL-1 |
| WS§14 risks | WS-5 (1, 2, 4), WS-6 (2, 3), WS-2 (5) |
| Roadmap "Plan of work" item 9 | WS-1 to WS-6 (`Refs #28`), REL-1 |
| Roadmap "Plan of work" item 10; item 4 (the merge of `phase-5`) | REL-1 (the merge itself is a premise, not a step) |

Update notices (K§6.5):

| Spec item | Node |
|---|---|
| K§6.5.1 (what exists) | UP-1 (the start check keeps its behavior) |
| K§6.5.2 | UP-2; "Start check unchanged": UP-1, UP-4 |
| K§6.5.3, K-D36 | UP-1 |
| K§6.5.4 "Fact", K-D40 | UP-5, UP-6 (measurement), UP-7 (descriptor) |
| K§6.5.4 "Flag", K-D38; "Release source"; "Check" | UP-7 |
| K§6.5.4 "Notice"; "Ungraded notice" | UP-8 |
| K§6.5.5, zygo update column | UP-3 (HUD), UP-4 (`zygo status`, exit line) |
| K§6.5.5, client update and ungraded columns | UP-8 |
| K§6.5.5 "Codex" | not built (roadmap "Deferred") |
| K§6.5.6; K§12 row "§3" | UP-7 |
| K§6.6 rows of the update files and the running versions | UP-1, UP-3 |
| K§6.7 bullets of the update files and the release sources | UP-1, UP-3, UP-7 |
| K§6.8 flow 5 | UP-2, UP-3, UP-4 |
| K§6.2.2 A-22, K-D42; K§12 row "§8.1" | UP-4 (A-22, A-22.1), UP-8 (A-22.2, A-22.3) |
| K§12 rows "H§6.2, H§6.7", "U" | UP-3, UP-1 |
| K§10 (call site, field names, npm package names) | UP-2, UP-3, UP-5, UP-6 |
| K§11 items 39, 42, 43, 44 | UP-2 |
| K§11 items 40, 41 | UP-1 |
| K§11 items 45, 46 | UP-3 |
| K§11 item 47 | UP-4 |
| K§11 item 48 | UP-7 (the GET), UP-8 (the notice) |
| K§11 items 49, 51 | UP-8 |
| K§11 item 50 | UP-7 |
| K§11 item 52 | UP-5 (the `grep`, PU1), UP-6 (PU2), UP-8 (A-22.2 cites the rows); the Codex part: not built |
| K-D52 (the split) | UP-1 to UP-4 against UP-5 to UP-8 |
| SL§6.1 rule 2, SL§12 row "K§6.5.5" | the premise of UP-3 and UP-8; the registry entry: row P5-1 (status line planner) |

Enlistment (the parts that pull request #324 did not build) and the lead edit reset:

| Spec item | Node |
|---|---|
| E§11 steps 1, 2, 3 | EN-1 |
| E§11 steps 4, 5 | EN-3 |
| E§11 step 6 | EN-4 |
| E§11 step 7 | EN-5 |
| E§11 step 8 | EN-7 |
| E§11 step 9 | EN-6 |
| E§11 step 10; E§12 EN1 | EN-2 (measurement), EN-4 (the action) |
| E§13 items 1, 2, 9, 11 | EN-3 |
| E§13 items 3, 8 | EN-1 |
| E§13 item 4 | EN-4, EN-5 |
| E§13 item 5 | EN-5 |
| E§13 items 6, 7 | EN-7 |
| E§13 item 10 | EN-6 |
| E§13 item 12 | each EN node |
| L§6.11 "What the guard does with the base"; items 2, 4, 8 | LQ-1 |
| L§6.11 the command, the replies, "Who can reset", "Scope", "OpenCode"; items 1, 3, 5, 6, 7; §17.1 | LQ-2 |
| L-D14 | LQ-1, LQ-2 |

### Navigation plugin choice (prefix NP)

| Spec part | Node |
|---|---|
| NP§5 terms, `NAV_PLUGINS` | NP-1 |
| NP§6.1 the choice at delivery (each case of its table) | NP-2 |
| NP§6.2 the choice line (launch, `zygo plugins list`; `zygo doctor` no change) | NP-2 |
| NP§6.3 navigation with the delivered plugin | NP-1 |
| NP§6.4 a profile chooses | NP-2 |
| NP§6.5 the installers (no change; nothing to build) | NP-2 |
| NP§6.6 flows and hostile input | NP-2 (inputs 1 and 2), NP-1 (input 3) |
| NP-C1, NP-C2 | NP-2 |
| NP-C3 | NP-1 |
| NP-C4 | NP-1, NP-2 |
| Premise NP-P1 | NP-1 |
| NP§12: §8.6 item 7, §10.5 (four rows), §15.4, O12, new item 19a | NP-1 |
| NP§12: §15.2, §15.3, §15.9, O11, item 40a, `docs/install.md`, `README.md` | NP-2 |
| NP§13 items 1 to 6 | NP-1 |
| NP§13 items 7 to 16 | NP-2 |
| NP§13 item 17 | NP-1 and NP-2, each for its rows of NP§12 |

### Host contract (prefix HC)

| Spec part | Node |
|---|---|
| HC§1 to HC§5 (intent, goals, non-goals, constraints, terms) | no work of their own; HC-G1 HC-6; HC-G2 HC-7; HC-G3 HC-5, HC-6; HC-G4 HC-6, HC-5; HC-G5 HC-1 to HC-4; HC-G6 HC-12, HC-13; HC-C1 to HC-C9 in "Global constraints" |
| HC§6.1 lower layer and crate layout | HC-6 |
| HC§6.1 the form of a behavior table and its `table_faults` test | HC-5 (the check); HC-12 (`METRICS`); each other table: the rows of the feature module spec and the status line spec |
| HC§6.2 the types, rules 1 to 5, the three tables | HC-6 |
| HC§6.3 the gate, the table of gate use, `Toggles`, the process entries | HC-7 |
| HC§6.4 `order::TOOLS`, `order::VERBS` | HC-6 |
| HC§6.4 the other order lists | not HC: P5-18, P5-21, P5-20, P5-1, P5-3, P5-16 (HC§6.4 last sentence) |
| HC§6.5 deadlines (`HookDecl.deadline`; no host stop) | HC-6 |
| HC§6.5 the write of the host to the usage store | HC-11 |
| HC§6.6 a contribution to a seam (`also`) | HC-6 (the rule 5 test), HC-7 (the gate) |
| HC§6.7 rule 1 | HC-6 |
| HC§6.7 rules 2 and 3 (`table_faults`) | HC-5 |
| HC§6.7 rule 4 | HC-8, HC-9 |
| HC§6.8 closed registries | not HC: P5-22, P5-23, P5-24, P5-26; HC-5 gives `table_faults` |
| HC§6.9 what is recorded (the table) | HC-10 |
| HC§6.9 what is recorded (the writer); what is not recorded | HC-11 |
| HC§6.9 the metric contribution; saving | HC-12 |
| HC§6.9 overhead figure 1 | HC-10 (the read), HC-13 (the line) |
| HC§6.9 overhead figure 2; the report | HC-13 |
| HC§6.10 `tools/list` goldens | HC-1 |
| HC§6.10 Claude Code hook wiring goldens | HC-2 |
| HC§6.10 embedded plugin file goldens | HC-3 |
| HC§6.10 verb list goldens | HC-4 |
| HC§6.10 the tests that exist and are in the set | no work; each node keeps them (Global constraints) |
| HC§6.10 the OpenCode plugin golden `plugin-v2.golden` | not HC: P5-35 |
| HC§6.10 the rule for a migration row | not HC: the migration rows; in "Global constraints" |
| HC§6.11 the compiler (opaque `Module`, four `compile_fail` blocks) | HC-6; the pin in `agent_doc_pairs.rs` HC-9 |
| HC§6.11 the scanner, the exception list, the eleven sites | HC-9 |
| HC§6.11 the three sites that read the registry | HC-8 |
| HC§6.12 owners of state | HC-6 (list), HC-7 (toggle), HC-11 (rows), HC-9 (exception list), HC-1 to HC-4 (goldens) |
| HC§6.13 flows; hostile input (1), (2), (3) | HC-11 (flows); HC-10 and HC-13 (1); HC-9 (2); HC-13 (3) |
| HC§7 decisions HC-D1 to HC-D20 | HC-D1, D2, D3, D6, D7, D11: HC-6; D4, D5, D8, D9, D20: HC-7 (D5 values in HC-6); D10: not HC; D12: HC-5; D13: HC-1 to HC-4; D14: HC-9; D15, D16: HC-10, HC-11; D17, D18: HC-12, HC-13; D19: the Depends of HC-11 to HC-13 |
| HC§9 files | each file is in the Files line of the node of its row; `crates/zygo-usage/src/query.rs`, the helper modules and the new test files are added (Author's calls) |
| HC§10 left to the builder | no node; the premises of HC-1 to HC-4 (mask, stub directories), HC-9 (helper), HC-10 (median), HC-13 (plural) |
| HC§11 item 1 | HC-1 |
| HC§11 item 2 | HC-2 (settings files), HC-3 (`embedded_golden`), HC-4 (`help_golden`) |
| HC§11 items 3, 4 | HC-1, HC-2, HC-3, HC-4 |
| HC§11 item 5 | HC-6 |
| HC§11 item 6 | HC-7 |
| HC§11 items 7, 8 | HC-6 |
| HC§11 items 9, 10 | HC-7 |
| HC§11 items 11, 12 | HC-6 |
| HC§11 item 13 | HC-6, HC-7 |
| HC§11 item 14 | HC-5 |
| HC§11 items 15, 16 | HC-9 |
| HC§11 item 17 | HC-8 |
| HC§11 item 18 | HC-9 |
| HC§11 item 19 | HC-10 |
| HC§11 item 20 | HC-11 |
| HC§11 items 21, 22 | HC-13 |
| HC§11 item 23 | HC-12 (the values), HC-13 (the three printed forms) |
| HC§11 item 24 | HC-13 |
| HC§11 item 25 | HC-10 |
| HC§11 item 26 | HC-10, HC-11, HC-12, HC-13 |
| HC§12 base-spec change §14 | HC-13 |
| HC§12 base-spec change §10.7 | HC-13 |
| HC§12 K§6.1.1 is not changed | no work |
| HC§13 risks | first: HC-6, HC-7 (items 6 to 8); second: HC-7 (HC-D20); third: not HC (P5-28); fourth: HC-9 |
| Premises | the spec has no premises section; each node has the execution premises of its own work |
| FM§6.5 item 1 (`mcp_tool`, `tools::SERVER`), FM§13 item 10 | HC-8 |
| FM-D17, FM§12 (the change to HC§6.9), FM§13 item 34 | HC-13 |

### OpenCode 2 (prefix OC)

| Spec item | Node |
|---|---|
| V-G1 | OC-2 to OC-9; shown by OC-11 |
| V-G2 | OC-2 to OC-9 (V§12 rows below) |
| V-G3 | OC-2 (no edit rule), OC-5 (the rule in the plugin) |
| V-G4 | OC-4 |
| V-G5 | OC-9 |
| V-C1 to V-C6 | each node ("Global constraints"); V-C1 OC-1; V-C6 OC-9 |
| V§6.1.1, V§6.1.2, V§6.1.3, V§6.1.6 | OC-7 |
| V§6.1.4, V§6.1.5 | OC-4 |
| V§6.2.1 | OC-2; rows `plugins` and `skills`: OC-4 |
| V§6.2.2 | OC-2; the descriptor field: OC-5 |
| V§6.2.3 | OC-3 |
| V§6.3.1 to V§6.3.5 | OC-8 |
| V§6.4.1 | OC-5; the place of the file: OC-4 |
| V§6.4.2, V§6.4.3, V§6.4.6, V§6.4.7 | OC-5 |
| V§6.4.4, V§6.4.8 | OC-6 |
| V§6.4.5 | OC-5 (before 3 to 5, after 2 and 3); OC-6 (before 1 and 2, after 1, the order) |
| V§6.4.9 | OC-4 |
| V§6.5 bullets 1 to 4 | OC-9 |
| V§6.5 bullets 5 to 7 | OC-9 (`version`, header); OC-10 (the rest) |
| V§6.6 | the Depends column; "Global constraints" |
| V-D1, V-D15 | OC-9 |
| V-D2 | OC-2, OC-5 |
| V-D3, V-D4 | OC-7 |
| V-D5 | OC-4 |
| V-D6, V-D8 | OC-2 |
| V-D7 | OC-3 |
| V-D9, V-D10 | OC-8 |
| V-D11, V-D14 | OC-5 |
| V-D12, V-D13 | OC-6 |
| V-D16 | the Depends column |
| V§11 probes (config dir, server socket, inline paths) | OC-1 (run); OC-7 (item 8) |
| PV1 | OC-1 (run); OC-3, OC-4 (branches) |
| PV2, PV7 | OC-1 (run); OC-3 |
| PV3, PV4 | OC-1 (run); OC-5 |
| PV5, PV8 | OC-1 (run); OC-6 |
| PV6 | OC-1 (run); OC-7 |
| V§12: §8.2 steps 1 and 5 | OC-7 |
| V§12: §8.3; §17 N65; AU3, AU30; W§8.2 step 7; AU27 limits 2 and 8 | OC-8 |
| V§12: §8.7 bullet 1 | OC-3 (preflight), OC-4 (delivery) |
| V§12: §8.7 bullet 2 | OC-2; the POC2 note: OC-3, OC-10 |
| V§12: §8.7 bullets 3 and 4, N33; §8.1 note N2 | OC-2 |
| V§12: §8.7 bullet 5 | OC-4 (path), OC-5 (hook names) |
| V§12: §15.3 | OC-4 |
| V§12: AU27, W§9.1 | OC-5 (session kind), OC-6 (V§6.4.4, limit 4) |
| V§12: M§7.2 | OC-6 |
| V§12: T§7.1, T§10; O§7.2, O§7.8, O§7.12 | OC-5 |
| V§12: K§6.1.2 | OC-4 (`env_set`), OC-5 (`lead_quick_edit`), OC-9 (`refuse_below`) |
| V§12: L§6.8, L§6.9, L§12 | OC-5 |
| V§12: `docs/premises.md:3` | OC-9 |
| Acceptance 1, 2 | OC-2 (the keys `plugins`, `skills` of item 1: OC-4) |
| Acceptance 3, 3a | OC-3 |
| Acceptance 4, 5, 8 | OC-7 |
| Acceptance 6, 7 | OC-4 |
| Acceptance 9, 10, 11, 12 | OC-8 |
| Acceptance 13, 16, 16a | OC-5 and OC-6 (the split is in each **Spec** line) |
| Acceptance 14, 15 | OC-5 |
| Acceptance 17, 18 | OC-9 |
| Acceptance 19 | OC-9 (version), OC-10 (A-15.3) |
| Acceptance 20 | OC-10 |
| Acceptance 21 | OC-11 |
| L§6.9 input 1 | OC-2 |
| L§6.9 inputs 2 to 6 (LQ2 = PV4, LQ3 = PV3) | OC-5 |
| V§14 risks | OC-7 (new subcommand), OC-11 (synthetic mail in the TUI); the others are accepted limits with no node |
| Roadmap row P5-33 | done on `main` (`222f2218`); no node |

### Plugin sources and output styles (prefix PS)

| Spec part | Node |
|---|---|
| PS§1 intent; PS-G1, PS-G4 | PS-1 |
| PS§1 the operator's second decision (the default style) | PS-3 |
| PS-G2 | PS-2 |
| PS-G3 | PS-3 |
| PS§3 non-goals (nothing to build; each one is kept by the node of its part) | PS-1 (source forms), PS-2 (`outputStyles`), PS-3 (no verb, no repository key, OpenCode; no change of the built-in `default_on` data, no pre-approval, no second default style) |
| PS-C1, PS-C2, PS-C3, PS-C5, PS-C6 | PS-1 |
| PS-C4 | PS-2, PS-3 |
| PS§5 terms: relative source, external source, external plugin, external pin, source cache | PS-1 |
| PS§5 terms: style file, style, forced style | PS-2 |
| PS§5 terms: style name, default style plugin, style request; PS-D10 | PS-3 |
| PS§6.1 the source forms | PS-1 |
| PS§6.2 the external pin | PS-1 |
| PS§6.3 fetch, check and store | PS-1 |
| PS§6.4 trust: `external-file` | PS-1 |
| PS§6.4 trust: `output-style` | PS-2 |
| PS§6.5 the `output-styles/` part and its delivery | PS-2 |
| PS§6.6 the selection: the keys, the style request, the default style plugin (on by default, the one approval, off), the cases | PS-3 |
| PS§6.7 OpenCode | PS-3 (the line, the criterion); PS-2 (no style file in the session) |
| PS§6.8 `zygo plugins sync`, `enable`, `approve`, `zygo marketplace add`, `update`, the `external` and `skipped` lines of `zygo plugin check` | PS-1 |
| PS§6.8 `zygo plugins list` fields `styles:` and `source:`; the `output-style` items of `zygo plugin check` | PS-2 |
| PS§6.8 `zygo plugins list` mark ` (selected)`, the status of the default style plugin and the not-applied line; `zygo doctor` (also the line for the default); `zygo config check` (`"none"` at the two paths) | PS-3 |
| PS§6.9 owners of state | PS-1 (rows 1 to 4), PS-3 (rows 5 to 8) |
| PS§6.10 flows and hostile input | PS-1 (the fetch and the store of each flow; inputs 1 to 4, 7), PS-2 (input 5), PS-3 (the flows of the default style: normal path, first launch, no network, no entry, update, turned off; inputs 6, 7) |
| PS-D1, PS-D3, PS-D4, PS-D5, PS-D6, PS-D8, PS-D12 | PS-1 |
| PS-D2, PS-D7 | PS-2 |
| PS-D9 | PS-2 (a forced style is not delivered), PS-3 (the keys, the default style of the operator's decision D21, `outputStyle`) |
| PS-D10, PS-D11, PS-D14, PS-D15, PS-D16 | PS-3 |
| PS-D13 | PS-2 (no `outputStyles` key), PS-3 (no repository key, no verb) |
| PS§8 alternatives (nothing to build) | PS-1 (items 1 to 5, 7), PS-2 (items 6, 8), PS-3 (items 9 to 17) |
| PS§10 left to the builder | PS-1 (items 1, 2), PS-2 (item 4), PS-3 (items 3, 5) |
| Premise PP1 | PS-3 |
| Premise PP2 | PS-3 |
| PS§12: §15.1 "Layout" sentence 2, §15.1 "Pin", §15.3 first bullet, note N30 "skipped-source", §15.7 `:809` (external plugin) and `:810`, §15.8 `add` and `update`, A20, item 38 (external plugin), new item 39a | PS-1 |
| PS§12: §15.1 "Layout" sentence 3, §15.3 "Claude Code", §15.3 `zygo plugins list` row format, §15.7 `:809` (`output-styles/`), item 38 (`output-styles/`) | PS-2 |
| PS§12: §15.2 new bullet and the order, §15.7 "Pre-approved", §15.9, A8, §15.3 "OpenCode", the `zygo doctor` sentence, note N30 "not-applied output style", §11.1 shape, new item 40b, criterion A-11.3 with `docs/conformance.md` and `docs/conformance.json`, `docs/install.md` | PS-3 |
| PS§13 items 1, 3 to 11 | PS-1 |
| PS§13 item 2 | PS-1 (the store, the record, the source cache), PS-2 (the `source:` field of `zygo plugins list`) |
| PS§13 items 12 to 15, 24 | PS-2 |
| PS§13 items 16 to 23, 25 to 35 | PS-3 |
| PS§1 the operator's third decision (D22); PS-G5; the exception of PS-G4; PS-C2 (the question of an interactive launch); PS§3 non-goals of a third answer, of a time limit, of a source approval for another plugin and of a verb that removes an approval; PS§5 terms: version approval, source URL, source approval, interactive launch | PS-4 |
| PS§6.11 the approval at a launch and the source approval; PS-D17, PS-D18, PS-D19, PS-D20 | PS-4 |
| PS§6.4 the consequence of a moved pin; PS§6.6 "One approval, by a person" and "Off" (the question); PS§6.8 the value `approved (source)`, the rows `zygo plugins enable`, `approve` and `zygo marketplace update` for a source approval, the source approval line of `zygo doctor`; PS§6.9 row 9; PS§6.10 the question in the flows of the default, hostile input 8 and 9 | PS-4 |
| PS§8 items 18 to 27; PS§10 items 6 and 7; PS§14 risks 12 to 17 | PS-4 |
| PS§12 rows with the mark PS§6.11: §15.7 `:811`, the field `code:` of §15.3 `:785`, new item 40c, `docs/install.md` | PS-4 |
| PS§13 items 36 to 46 | PS-4 |
| PS§13 "all items" (format, workspace tests, forbidden content) | PS-1, PS-2, PS-3, PS-4 |
| PS§14 risks | PS-1 (risks 2 to 5), PS-2 (risk 6), PS-3 (risks 1, 7, 9, 10, 11); risk 8 is for the integrator |

### Status line (prefix SL)

| Spec part | Node |
|---|---|
| SL§1, SL§2 (SL-G1 to SL-G6), SL§3, SL§4 (SL-C1 to SL-C5), SL§5 | no work of their own; SL-G1 SL-1, SL-2, SL-5, SL-6; SL-G2 SL-1; SL-G3 SL-5, SL-6, SL-7; SL-G4 SL-9, SL-10, SL-11, SL-12, SL-14; SL-G5 SL-2, SL-14; SL-G6 SL-13, SL-16, SL-17; the constraints in "Global constraints" |
| SL§6.1 the declaration, the order lists and their test, the 22 entries, rules 1, 2, 4, 6, 7, 8, "P5-1 changes no output" | SL-1 (rule 6 in a layout: SL-5; rule 8 with a custom color: SL-6) |
| SL§6.1 rules 3 and 5 (one text form; `effort` alone) | SL-2 |
| SL§6.1 `LINE_2`, `LINE_2_DROPS` values | SL-14 |
| SL§6.2 output rule, line 1 gaps, line 2 head, the style table except the `overrides.json` row | SL-2 |
| SL§6.2 the `overrides.json` row; `line2 = false` | SL-3 |
| SL§6.3 | SL-5 (the verb place of SL-D6: SL-7) |
| SL§6.4 | SL-6 (the verb place of SL-D6: SL-7) |
| SL§6.5 "From config to the hook", "Session form" | SL-3 (`line2`), SL-5 (`line1`, `drop`), SL-6 (`icons`, `colors`), SL-7 (the verb as the one writer) |
| SL§6.5 "Layers", "The verb", the replies | SL-7 |
| SL§6.5 "Preview in `zygo doctor`" | SL-8 |
| SL§6.6 the reader, the selection, the bounds, the derived values, the malformed cases | SL-9 |
| SL§6.6 the hook part (`common_dir`, no process, the budget in `collect`) | SL-10 |
| SL§6.7 storage, secret results, read, end, age | SL-11 |
| SL§6.7 the tool, lead only on Claude Code, modules | SL-12 |
| SL§6.7 the verb, outside a session | SL-13 |
| SL§6.7 lead only on OpenCode | SL-17 |
| SL§6.8 | SL-14 |
| SL§6.9 Claude Code | SL-14 (no wiring change) |
| SL§6.9 `zygo status` | SL-16 (`zygo plan` prints the same lines: SL-13) |
| SL§6.9 OpenCode | SL-17 (the verb `zygo statusline` in an OpenCode session: SL-7) |
| SL§6.9 Conformance | SL-18 |
| SL§6.10 | the Depends column of "Rows" |
| SL-D1 | SL-1, SL-2; SL-D2 SL-1; SL-D3 SL-2; SL-D4, SL-D5 SL-5; SL-D6 SL-3, SL-5, SL-6, SL-7; SL-D7, SL-D8 SL-6; SL-D9 SL-7; SL-D10 SL-9, SL-10; SL-D11 SL-12; SL-D12 SL-13; SL-D13 SL-11; SL-D14 SL-9, SL-14; SL-D15 SL-2, SL-3; SL-D16 SL-14 |
| SL§8 (rejected alternatives) | no work; each is a "must not" of the node of its subject (SL-5, SL-6, SL-9, SL-11, SL-13, SL-14) |
| SL§9 file table | the Files line of each node; the no-change set rows: P5-2 SL-2; P5-5 SL-7, SL-8; P5-7 SL-12, SL-13; P5-9 SL-17 |
| SL§10 | SL-1 (row type), SL-3 (crate of the checks: `zygo-core`), SL-8 (sample data), SL-9 (parser use by the source), SL-12 (secret pass), SL-5 and SL-14 (golden names) |
| SL-PS1 | SL-15 |
| SL-PS2 | SL-4 |
| SL-PS3 | SL-17 |
| SL§12 rows marked P5-1 (H§6.2 segment 16, H§6.7 `update` first, HC§6.2, HC§6.3, HC§6.4) | SL-1 |
| SL§12 rows with no row named (H OP4, H§3, H§10; H OP7, H AU1, H§8; H OP10, H OP11, H AU8; H AU2; H AU7, H AU13, H§6.2; H AU9, H§6.7; H§6.4; H§14; §6.1, §17, §17.1 `zygo statusline`; K§6.5.5; M§9a; T§2.4) | SL-2 |
| SL§12 §17, §17.1 the verb `plan` (P5-7) | SL-13 |
| SL§12 §13.3 `plan_status` (P5-7) | SL-12 |
| SL§12 H§7.7 `common_dir` (P5-6) | SL-10 |
| SL§12 §8.1 A-9 row, K§6.2.2 (P5-9) | SL-18 |
| SL§12 V§6.4.5, V§13 item 13 (P5-9) | SL-17 |
| Acceptance item 1 | SL-1 (first sentence), SL-2 (second sentence) |
| Items 2, 3 | SL-1 |
| Items 4, 5 | SL-2 |
| Item 6 | SL-3 |
| Item 7 | SL-4 |
| Items 8, 9, 10, 11a | SL-5 |
| Item 11 | SL-5 (three places), SL-7 (the verb) |
| Items 12, 13, 15 | SL-6 |
| Item 14 | SL-6 (three places), SL-7 (the verb) |
| Items 16, 17, 18 | SL-7 |
| Item 19 | SL-8 |
| Items 20, 21 | SL-9 |
| Item 22 | SL-9 (the rules), SL-10 (the linked worktree in the hook), SL-13 (the linked worktree in the verb) |
| Item 23 | SL-10 |
| Item 23a | SL-9 (the reader), SL-10 (line 1 whole, the deadline) |
| Item 24, 25 | SL-11 (the store), SL-12 (the tool), SL-13 (the verb) |
| Item 25a | SL-11 |
| Items 26, 27 | SL-12 |
| Item 28 | SL-13 |
| Items 29, 30, 31, 33 | SL-14 |
| Item 32 | SL-11 (the age texts), SL-14 (the color) |
| Item 34 | SL-3 (the key), SL-14 (with a plan and a report) |
| Item 35 | SL-15 |
| Item 36 | SL-13 (`zygo plan`), SL-16 (`zygo status`) |
| Item 37 | SL-17 |
| Item 38 | SL-18 |
| SL§14 risks | SL-14 (first, second), SL-9 (third), SL-7 (fourth) |

### Feature modules (prefix FM)

| Spec part | Node |
|---|---|
| FM§1, FM§2 (FM-G1 to FM-G5) | no work of their own; FM-G1: FM-5, FM-9, FM-13, FM-14, FM-15, FM-16, FM-17, FM-30; FM-G2: FM-23 to FM-26, FM-30; FM-G3: FM-18 to FM-22; FM-G4: FM-7, FM-31; FM-G5: each migration node, FM-30 |
| FM§3 non-goals, FM§4 (FM-C1 to FM-C5) | "Global constraints" |
| FM§5 terms | no work |
| FM§6.1 the order of `Module::ALL`, the table | FM-23, FM-24, FM-25, FM-26; the proof FM-30 |
| FM§6.1 note "`plan`" (FM-D2) | FM-26 |
| FM§6.1 note "`mail` and the `[mail]` table" (FM-D16) | FM-24 (owner), FM-16 (the violations with `mail` off) |
| FM§6.1 notes on the `guard` hook, the verb `guards`, the pre-compact text | FM-3 (declared in `base`), FM-30 (the table) |
| FM§6.1 note on a row that is not built | premises of FM-23, FM-25, FM-26, FM-30 |
| FM§6.1 note on the report of HC§6.9 (FM-D17) | HC-13 (the code); FM-32 (the text of HC§6.9) |
| FM§6.1 item 1 (four descriptor files) | FM-23 to FM-26 |
| FM§6.1 item 2, `trim.rs:333` | FM-27 |
| FM§6.1 item 2, `trim.rs:369` and `units_on` | FM-28 |
| FM§6.1 item 2, `store_on` | FM-17 |
| FM§6.1 item 2, `with_overrides` | FM-29 |
| FM§6.1 item 2, `help.rs:60-67` | FM-12 |
| FM§6.1 item 2, the two `view.mail` reads; item 3 (proxy sites) | no change; pinned by FM-30 |
| FM§6.2 the declaration (`ToolDecl`, `HookCall`) | FM-3 |
| FM§6.2 what the declaration does not hold; the behavior table | FM-4 |
| FM§6.2 the record of what each tool touches | no work (a record) |
| FM§6.3 enable and disable; the layer table | FM-2 (the tests of item 9) |
| FM§6.3 the six functions; the rule for a new key; the widened test | FM-1 |
| FM§6.3 the four sites | FM-2 |
| FM§6.4 | FM-5 |
| FM§6.5 item 1 | HC-8 |
| FM§6.5 item 2 | FM-9 |
| FM§6.5 items 3, 5 | FM-6 |
| FM§6.5 item 4 | no change; stated in FM-6 |
| FM§6.6 the hook table; FM-D7 | FM-8 |
| FM§6.6 the wiring of Claude Code | FM-9 |
| FM§6.6 the wiring of OpenCode | FM-10 |
| FM§6.7 the declaration | FM-3 (type and values), FM-13 (the table check) |
| FM§6.7 the verb data; the slash form and the command files | FM-11 |
| FM§6.7 the behavior table (`now`) | FM-12 |
| FM§6.7 the command line | FM-13 |
| FM§6.8 | FM-3 (`SentenceDecl`, `order::SENTENCES`), FM-14 |
| FM§6.9 doctor | FM-3 (`order::DOCTOR`, item 23), FM-15 |
| FM§6.9 config check | FM-3 (`order::CONFIG`, item 23), FM-16 |
| FM§6.10 | FM-3 (`GuardDecl`, `order::GUARDS`), FM-17 |
| FM§6.11.1 | FM-18 |
| FM§6.11.2 | FM-19 |
| FM§6.11.3 | FM-20 |
| FM§6.11.4 | FM-21 |
| FM§6.11.5 | FM-22 |
| FM§6.12 the order of the rows | the Depends column; the three edges that are left out are named under "Rows" |
| FM§6.13 the no-change set; the one more permitted edit | "Global constraints"; FM-22; the text in HC§6.10: FM-32 |
| FM§6.14 tools | FM-3 (`listed` values), FM-7 |
| FM§6.14 the other kinds | FM-3 (`capability` values), FM-31 |
| FM§6.15 owners of state | each row in the node of its table: FM-3, FM-4, FM-1, FM-9, FM-10, FM-11, FM-17, FM-22 |
| FM§6.16 flows and hostile input | FM-5 (normal path, a failure partway), FM-8 (a hook with no row), FM-1 and FM-2 (hostile input), FM-14 and FM-17 (each other entry) |
| FM-D1, FM-D2 | FM-23 to FM-26 |
| FM-D3, FM-D5 | FM-3 |
| FM-D4 | FM-4 |
| FM-D6 | FM-1, FM-2 |
| FM-D7 | FM-8 |
| FM-D8 | FM-9, FM-10 |
| FM-D9 | FM-11, FM-12, FM-13 |
| FM-D10 | FM-14 |
| FM-D11 | FM-17 |
| FM-D12 | FM-18 |
| FM-D13 | FM-21 |
| FM-D14 | FM-22 |
| FM-D15 | FM-3, FM-7, FM-31 |
| FM-D16 | FM-24, FM-16 |
| FM-D17 | HC-13; FM-32 |
| FM-D18 | FM-5 |
| FM§8 alternatives | no work |
| FM§9 files | each file is in the Files line of the node of its row; `CLAUDE.md` and `docs/specs/`: FM-32 |
| FM§10 left to the builder | no node; premises of FM-10 (the pattern), FM-13 (the dispatch), FM-17, FM-15, FM-20 (the struct fields), FM-19, FM-21 (the function types); "if P5-11 and P5-19 are one node": two nodes, FM-1 and FM-2 |
| Premise PF1 | FM-10 |
| Premise PF2 | FM-7 |
| Premise PF3 | FM-12, FM-17, FM-27, FM-28, FM-29; listed by FM-30 |
| FM§12 HC§6.2, HC-G2 and HC§6.3, HC§6.9, HC§6.10, HC§11 items 5 and 8 | FM-32 |
| FM§12 SL§6.1, SL§6.7, SL§6.8, SL-D11 | FM-32 |
| FM§12 K§6.1.2 concern 5; K§6.2.2 and §8.1 | FM-32 |
| FM§12 §13.2, §15.4, §17.1, W§13 | FM-32 |
| FM§12 roadmap P5-10, P5-22, P5-28 | done on the branch (`docs/roadmap/phase-5.md:228`, `:240`, `:246`); no node |
| FM§13 first paragraph | "Global constraints"; each node |
| FM§13 item 1, 2 | FM-4 |
| FM§13 item 3 | FM-3 |
| FM§13 items 4, 5, 6 | FM-5 |
| FM§13 item 7 | FM-1 |
| FM§13 items 8, 9 | FM-2 |
| FM§13 item 10 | HC-8 (FM-6 has a premise for it) |
| FM§13 item 11 | FM-6 |
| FM§13 item 12 | FM-9 |
| FM§13 item 13 | FM-8 (`TABLE`), FM-9 (Claude Code), FM-10 (OpenCode) |
| FM§13 item 14 | FM-10 |
| FM§13 item 15 | FM-9 |
| FM§13 item 16 | FM-11 (the five constants, `run_verb`, `embedded::files`), FM-12 (`help.rs`) |
| FM§13 item 17 | FM-11, FM-12, FM-13 |
| FM§13 item 18 | FM-13 |
| FM§13 item 19 | FM-14 |
| FM§13 item 20 | FM-14 (the table), FM-3 (the order list) |
| FM§13 item 21 | FM-15 |
| FM§13 item 22 | FM-16 |
| FM§13 item 23 | FM-3 |
| FM§13 items 24, 25 | FM-17 |
| FM§13 item 26 | FM-18 |
| FM§13 item 27 | FM-19 |
| FM§13 item 28 | FM-20 (stages), FM-21 (translators) |
| FM§13 item 29 | FM-22 |
| FM§13 item 30 | FM-7 (the tool criteria, WA-4), FM-31 (A-23) |
| FM§13 item 31 | FM-7 (the `listed` check), FM-31 (the id check) |
| FM§13 item 32 | FM-23 to FM-26 (each module), FM-30 (the whole table) |
| FM§13 item 33 | FM-12, FM-17, FM-27, FM-28, FM-29 (each site), FM-24 (`view.mail`), FM-30 (the one test over all sites) |
| FM§13 item 34 | FM-30 (the no-change set); HC-13 (no block for `statusline`, `workspace`, `lead_edit`) |
| FM§14 risks | first: the chain FM-3, FM-23 to FM-26, FM-31; second: FM-5; third: "Review focus"; fourth: FM-26, FM-30 and the edges of HC-11 to HC-13; fifth: FM-10; sixth: FM-18 |

## 6. Author's calls

Each choice that a planner made and that a spec did not fix. The prefix names the planner.

### WS

- WS: six nodes. The measurement of PW18 is its own node (WS-3), because row P5-43 measures it first and its result decides the argument list of WS-5.
- WS: the key and the state field (WS-4) are apart from the server start (WS-5), and the cgroup checks (WS-6) are apart from the start; a reviewer can reject the check and approve the start.
- WS-2 produces `loadout_line(…, slice)` with the `slice` parameter from the start, so WS-5 adds the `slice` part with no change of the signature.
- WS-4: the value check is `zygo_config::check::valid_slice`, with the text in `SLICE_RULE` (WS§10 leaves the name and the crate open; `zygo-workspace` depends on `zygo-config`).
- WS-5: the search for `systemd-run` is `find_systemd_run` in `crates/zygo/src/cmd/up.rs`, not in `cmd/mod.rs` (WS§9 names both files): `mod.rs` is a file that many nodes change.
- WS-5: `UpOpts` gets a third field, `proc_dir`, as the test seam of the cgroup read (WS§10 permits "a path that a test replaces"); WS-5 adds it with the two fields of WS§6.3 item 1, so each `UpOpts` literal changes one time.
- WS-6: the shared read of the server process id is `Tmux::server_pid`.
- WS-3, outcome "PW18 failed" (lead's call of audit F3, 2026-12-01; it replaces the earlier call "a PW18 failure blocks the release"): WS§11 (`docs/specs/2026-12-01-workspace-slice-design.md:222`) gives no other form to build ("the row stops and reports. No workspace starts outside its slice"), so WS-5 and WS-6 build nothing. WS-3 sets WS-5 and WS-6 to `DROPPED(PW18 failed)` with the evidence `fixtures/tmux/pw18.txt`, removes `WS-6` from the Depends cell of FM-22 (a `DROPPED` dependency never becomes `DONE`, and FM-22 depends on WS-6 only for shared files), and moves a dropped row that is in `backlog.md` to `history.md`. FM-22 and FM-32 go on, and REL-1 premise 2 applies: the release is made, steps (f) and (g) do not run, and issue #28 stays open. No node stays `BLOCKED` with no action.
- REL-1 (audit F3, 2026-12-01): with a `DROPPED` WS node the commit of step (h) adds the line `Issue #28 stays open: …` to section 7 of this file, and the acceptance script reads the line here, because `graph.md` and its Log are deleted in that step; the script then does not demand that issue #28 is `CLOSED`. Premise 4 has an action for each outcome of the release run: `failure` → correct the cause, move nothing that is published, run the release workflow again; `in progress` → `gh run watch`; `cancelled` → start it again; no `gh` access → the check is reported as not run, and the node closes on the pushed tag and the merged pull request. Premises 1, 3 and 5 keep their meaning (the merge of `phase-5` into `main` and the approval of a pull request into `main` are the operator's by `CLAUDE.md`, a project rule): the node is not ready until the check gives exit 0 or "approved", and the executor works on the other ready nodes. The graph header names REL-1 as the one node that delivers into `main`.
- WS-3, outcome "the executor cannot run the check": WS-5 builds the form of WS§6.3 item 6 as written, because the run-time check of item 7 refuses each start outside the slice.
- Premise records: a premise that was not measured gets a plain line under `## Method` of `docs/premises.md`, not a Results row, because `scripts/check-premises.sh` accepts only `verified` or `failed` with an evidence file in a Results row. The same form for PW18, PW19, EN1, PU1, PU2. **Superseded by D11 (lead, 2026-12-01): the record is one row in the Results table of `docs/live-checks.md`.**
- PW18 and PW19 are not added to the `WIDS` list of `scripts/check-premises.sh`: that list needs a W§17 row in the workspaces spec, and the two premises are in WS§11.
- UP: eight nodes; P5-31 is UP-1 to UP-4, P5-32 is UP-5 to UP-8. The names `Zygo`, `ClientResult`, `read_zygo`, `write_zygo`, `read_client`, `write_client`, `Check`, `tick`, `spawn`, `tick_client`, `ReleaseSource`, `UpdateClient`, `announce_client_updates`, `zygo_version`, `agent_version` are the author's (K§10 leaves them open).
- UP-1 (audit F6, 2026-12-01): `zygo-core` gets no new dependency (`docs/specs/2026-11-30-host-contract-design.md:94`), and the update check needs the full semver order (the start check has it, `crates/zygo/src/cmd/update.rs:70-101`). The compare stays in the crate `zygo`, which has `semver` (`crates/zygo/Cargo.toml:30`): UP-1 produces `zygo::cmd::update::newer`. `zygo_core::update_state` holds each version as text; `Zygo::pending` takes the compare function as a parameter. `crates/zygo-core/Cargo.toml` and `Cargo.lock` left the Files line of UP-1. The rule of K§6.7 "a version that is not semver is an empty state" holds through `newer`, which gives `false` for such a text; its test moved from the target `update_state` to the target `update`. The consumers: UP-3 (the HUD; the crate `zygo-hooks` has no `semver`, so `crates/zygo/src/cmd/hook.rs` passes `newer`, and that file is new in the Files line of UP-3), UP-4 (`update_line` calls `newer`; `exit_update_line` gets it as a parameter, and `crates/zygo/src/cmd/member.rs` is new in the Files line of UP-4) and UP-8 (the client compares). UP-2 reads no `pending`, and no SL node reads it; their Consumes lines did not change.
- UP-2: the one call site of the thread is `crates/zygo/src/cmd/member.rs` (the call of `Launcher::run` at `:139`), which `zygo <client>` and `zygo ws run` both pass.
- UP-4 holds A-22 and A-22.1: the criterion needs the status surface or `zygo status` and the exit line, so the last P5-31 node grades it.
- UP-3 and UP-8: the K§6.5.5 verbose forms are built only when the style `verbose` exists at the start of the node; else SL§12 row "K§6.5.5" applies.
- PU1 and PU2: `verified` means "the client announces its own updates under a zygo launch" (fact `true`); `failed` means that it does not (fact `false`). Not measured: the expected value `true` of K§6.5.4, no release source, and A-22.2 and A-22.3 stay `not-met` with the reason.
- UP-6 depends on `OC-9` also (the roadmap row names P5-33 only): a measurement "under a zygo launch" on OpenCode 2.x needs a zygo that starts OpenCode 2.x.
- EN: seven nodes, by the steps of E§11; steps 1 to 3 are one node, steps 4 and 5 are one node, step 10 is before step 6 because the EN1 result decides the Claude Code tail.
- EN-1 and EN-3: the structure of `main` stays (`enlist::join`, `LaunchOpts.enlist`) where it gives the behavior of the spec; the node records the difference from E§11 (`choose`, `new_state`, `SetMember`, `direct_start`) in the change log of the spec. Only `sweep` must become a function, because E§11 step 8 calls it from the repair step.
- EN-2, outcome "EN1 not measured": the Claude Code tail has no watch sentence (the same as "failed").
- EN tests that start the binary and that the project rule on wall-clock tests forces to `#[ignore]` are run with `--include-ignored` in the acceptance command.
- LQ: two nodes: the base and the guard (LQ-1), the verb (LQ-2). The names `BASE_FILE`, `Base`, `read_base`, `write_base`, `checkout_count` and the parameter `session_dir` of `decide` are the author's.
- REL-1: the steps are from the last release (commit `686b4163`, pull request #326, tag `v0.4.5`, `release.yml`). The release notes come from `--generate-notes`; the node adds one line that names issue #28 with `gh release edit`. `gh issue close 28 --comment …` posts the one comment and closes (WS§13 item 18).
- REL-1 has three more premises than the brief names: the approval of the release pull request into `main` (`CLAUDE.md`), the result of the release run, and a dropped WS node.
- Many edges are file-only edges (listed under the table), with the enlistment nodes first, because the roadmap builds P5-40 directly after P5-39.

### NP

- Two nodes, not one: navigation with act101 (NP-1) and the choice (NP-2) are in different crates and a reviewer can reject one and approve the other.
- NP-1 is first: with the choice and no NP-1, a session with both plugins selected loses the sentence and the guard that it has today through act-lite.
- `NAV_PLUGINS` is in `zygo-plugins` (`select.rs`), because `zygo-launch` depends on `zygo-plugins` already (`crates/zygo-launch/src/adapter.rs` calls `snapshot_in`).
- `PluginDelivery.navigation` and `SessionView.navigation` stay; `navigation_plugin` is added beside each. The many test literals that set `navigation` then do not change.
- The test filters `np_nav` and `np_choice` are names for the new tests; the spec does not fix test names.
- NP-2 has the capability `judgment`: `deliver_from` is the one delivery path of both clients. NP-1 is `implementation`.
- `README.md` and `docs/install.md` go to NP-2, because their new text is the "never both" rule.

### HC

- The fixtures of P5-29 are four nodes (one for each seam and crate), not one: each has its own test target and can be rejected alone.
- HC-5 (P5-25) depends on nothing, and HC-6 (P5-15) depends on HC-5. The roadmap column says P5-25 after P5-15. `table_faults` uses nothing of `Module`; the one real edge is the shared `crates/zygo-core/src/lib.rs`. This order gives `table_faults` early to the closed registry rows (P5-22 to P5-26).
- P5-15 is two nodes: the data (HC-6) and the gate functions (HC-7). `Toggles` and `HostCtx` are in a new file `crates/zygo-core/src/module/gate.rs` and are exported from `zygo_core::module`.
- `Toggles` and `HostCtx` have a lifetime parameter (`Toggles<'a>`, `HostCtx<'a>`); HC§6.3 writes `-> Toggles`.
- The constructor `HostCtx::new(agent, session_dir: bool, toggles)` and the readers `HostCtx::agent`, `HostCtx::toggles`: HC§6.3 gives no constructor. The view of the `Need` checks is the view of the view source of `toggles`.
- `HostCtx::listed_names(kind)`, `module::Contribution`, `module::declared(kind)`, `module::owner(kind, name)` and `module::spec_faults(specs)` are added helpers: each table test and each seam needs the declared names of one kind, and the writer of HC-11 needs the module of a tool.
- The helper modules `crates/zygo-mcp/tests/session_kinds/mod.rs` and `crates/zygo-launch/tests/wiring_kinds/mod.rs`: the tests of items 6 and 10 are in new test files (item 13 forbids a change to a file of the no-change set), so the kinds are shared code of two test targets.
- The names of the new test files: `crates/zygo-core/tests/module.rs`, `module_gate.rs`; `crates/zygo/tests/module_registry.rs`; `crates/zygo-config/tests/module_toggles.rs`; `crates/zygo-mcp/tests/module_tools.rs`, `tool_call_rows.rs`; `crates/zygo-launch/tests/module_hooks.rs`; `crates/zygo-usage/tests/tool_calls.rs`, `module_metrics.rs`; `crates/zygo/tests/usage_modules.rs`. The scan helper is `crates/zygo-core/tests/boundary_scan/mod.rs`.
- The test name prefixes `module_` (HC-6) and `hostgate_` (HC-7) exist so that one `cargo test` filter runs the tests of one node in three crates.
- The three new settings goldens are compared by bytes after a render in the form of the stored file; `fixture` of today compares JSON values, and item 3 needs a one-byte proof.
- The three sites of HC§6.11 are a node of their own (HC-8) before the scanner (HC-9). HC-8 also adds `ClientSpec.mcp_tool` and `tools::SERVER` (FM§6.5: "the first row that needs it adds it").
- P5-27 is four nodes: the table (HC-10, no dependency), the writer (HC-11), the metric contribution (HC-12), the report (HC-13).
- `ToolCallRow`, `ToolCallStats`, `tool_call_stats_in` and `Store::tool_call_stats` are in `schema.rs`, `query.rs` and `store.rs`; HC§9 does not name `query.rs`.
- The median of an even count is the lower middle value.
- `serve` keeps its signature and records nothing; the new entry `serve_recorded` takes a `ToolCalls` value with an injected `Clock`. Item 20 says "through `serve`"; the tests of the no-change set call `serve` with four arguments, so its signature stays.
- `MetricValue`, `MetricFn`, `Metric`, `ModuleReport` and `Store::module_report`: HC§6.9 gives the inputs and the result of a metric in words; these are the types.
- Both base-spec changes (§14 and §10.7) are in HC-13, the last node of P5-27, so that only one HC node changes the base spec.
- HC-11 and HC-12 wait for P5-28 (FM§14), which is later than the P5-12 and P5-18 of HC-D19.
- `usage_doctor.rs:507` gets `[--modules]` in HC-13 (see doubts).

### OC

- One premise node (OC-1) runs PV1 to PV8 and the three probes. The spec gives each premise to its row (V§11); one node keeps the live run and the shared `result.json` in one pull request.
- The form of the entries: the key `v_premises` in `result.json`, with `result` and `branch` (OC-1 **Produces**).
- The default branch when a premise cannot run: PV1, PV3, PV4, PV5, PV8 and the probes `holds` (the spec as written); PV2 and PV6 `fails` (the branch that refuses); PV7 the Linux system config paths of `PR` §2 B only. The spec gives no default.
- P5-37 is two nodes (config, preflight); P5-34 is two nodes (delivery, command path with refusals); P5-35 is two nodes (core, member); P5-38 is three nodes (version, evidence, live run).
- The plugin nodes are before the command line nodes (V§10 leaves the order free but V§6.6).
- The inline keys `plugins` and `skills` and the place of the plugin file are in OC-4, not in OC-2 and OC-5, so that the session folder is one node.
- `SUBCOMMANDS`, `STANDALONE` and `command_path` are in `crates/zygo-core/src/client/opencode.rs`, beside the walk `subcommand`.
- `ClientSpec.session_args_after` becomes `&'static [&'static str]` (V§6.3.4 says only that it "holds the two names").
- The names `main_edit_denied`, `PLUGIN_FILE`, `place_standalone`, `tui_pick`, `command_path`, `below_refusal`, `v2_run`, and the JavaScript names `kind`, `pending`, `MEMBER` (`run` and `ws` are the names of the 1.x plugin).
- The system config root of the preflight is a function parameter, not an environment variable (item 3 says only "a test root in place of `/etc`").
- Each node's tests have a name that holds `oc2_<part>`, so that one `cargo test` filter is the acceptance command.
- The `version` line of the grade file and the `docs/premises.md` header change in OC-9 with the descriptor, because the conformance test compares the three (K§6.2.5 item 7).
- Acceptance item 21 is a node (OC-11) with a committed record `fixtures/opencode/live/run-2x.json` and a test that reads it; the spec says "a run by hand, recorded in the pull request". With no binary the record says `not-run` and item 21 stays open.
- A probe entry of V§11 with the result `fails` has no branch in the spec: OC-7 records it in §8.7 and builds V§6.1 as written.

### PS

- Three nodes. A reviewer can reject the trust rules of an external source (PS-1) and approve the style part (PS-2), or approve both and reject the selection (PS-3).
- The order PS-1 → PS-2 → PS-3 comes from the shared files and from item 24, which needs both the external sync and the style part.
- No OpenCode node. OpenCode gets no style; the one line and the criterion are in PS-3.
- The ` · source: ` field of `zygo plugins list` is in PS-2, not PS-1, so that PS-1 does not change `select.rs` and needs no order against P5-44.
- The style request (`StyleRequest`: off, the default, or a style name) is a field of `Selection`, not of the plugin request or of the launch context, so that `launcher.rs` and each test literal of the plugin request do not change.
- (D21) The default style plugin is on by default through one constant in `select.rs` (`DEFAULT_STYLE_PLUGIN`), which `selection` adds to `Selection.default_on` for an `act101` marketplace of the built-in layer. The built-in data `default_on`, the pin script and its writers do not change: the script would stop for an external name, and it would write a pre-approval for it. Each reader of `default_on` (the sync set, the status `default`, `disable`, the `(not synced)` row, the `zygo doctor` plugin lines) then works with no change.
- (D21) The default selection and the default-on set are in PS-3, not in PS-1: PS-1 does not change `select.rs`, and the default has no meaning before the style list (PS-2) and the choice (PS-3) exist.
- (D21) The default request is a value of its own (`StyleRequest::DefaultStyle`), not the short form as a configured text: the default path must print no style line, and only `style_name.rs` builds or parses a style name.
- (D21) `zygo doctor` prints one line for the default (` (default)`), with the reasons of an explicit key: the launch prints no style line on the default path, so one command must say why the default style is not in effect. No line when the plugin is disabled.
- (D21) The installers do not change and do not approve the plugin: `--yes` in a script is an approval that no person gave.
- (D21) The tests of the default use a built-in table of the test with a local source (`load_with_builtin`), and the name filter `default_style_`.
- (D22) One node more, PS-4, after FM-32. It is not a part of PS-3: other files, and a trust rule of its own. Capability `judgment`: the source approval is a wider trust than a digest, and the question is on the path of each launch in a terminal.
- (D22) The launch question keeps the limits of the update question of today (`crates/zygo/src/cmd/update.rs:300-303`): no question in print mode (`-p`, `--print`), with `ZYGO_SESSION` and with `ZYGO_WORKSPACE`. The lead's call 6 gives the terminal test; these three limits are narrower. Reason: the brief of the lead says to keep a rule that the code of today has; `zygo up` starts many panes at one time, and each one would wait with the same question.
- (D22) The source approval is the row of today with the field `source` (the clone URL `https://github.com/<owner>/<repo>.git`), and the row keeps its `digest`. An older zygo then reads a version approval. A row with no `digest` makes the whole file invalid for an older zygo.
- (D22) Only the default style plugin of the built-in layer gets a source approval (the constant `DEFAULT_STYLE_PLUGIN` and its place in `Selection.default_on`), not each id of a `default_on` list: a team marketplace can put an external plugin of any repository into its list. The operator's words are "a plugin that is on by default (today only `act101:structured-dialog`)"; the narrow reading gives the same result today.
- (D22) "The answer of a person" is an answer that came from a terminal (stdin and stderr). `--yes` and an answer through a pipe write a version approval. `zygo plugins approve <id> --yes` is thus the way to approve one version of the default style plugin by intent.
- (D22) A source approval is read only from `approvals.toml`. A team approval and a pre-approval of the binary are never source approvals.
- (D22) The question and the result line name the source URL when the answer writes a source approval, so that the person sees what the answer covers. The question for each other plugin has no change.
- (D22) The words: `code: approved (source)` in `zygo plugins list`; the line `plugin <m>:<p>: each version from <source URL> is approved` in `zygo doctor`.
- (D22) One function, two entry points: `approval` of `crates/zygo/src/cmd/plugins.rs` stays the one place that asks and writes. The launcher is in a crate below the CLI crate, so it gets one optional callback in the launch options and calls it between the sync and the delivery. With no callback a launch works as today.
- (D22) A failure at the question never stops a launch (one line, no row). A stop signal at the question ends the launch with no row.
- (D22) No verb removes an approval: the user removes the row from `approvals.toml` or disables the plugin.
- (D22) A plugin with a version approval of its current digest gets no question; the first later version asks, and that answer writes the source approval.
- (D22) The test name filters of PS-4 are `source_approval_` and `launch_approval_`; the tests use the seam of the update question for the terminal and the answer.
- The OpenCode line comes from `converted_delivery` in `adapter.rs`, not from the OpenCode adapter, so that no PS node needs an order against the OpenCode 2 rows.
- The style name has its own file in `zygo-config` (`style_name.rs`), because `zygo config check` cannot use `zygo-plugins`, and one file holds the two forms of PS-D10.
- The new launch tests go to a new target `crates/zygo-launch/tests/output_style.rs`, not to `opencode.rs`, which the OpenCode 2 rows write again.
- The premise ids are `PP1` and `PP2`; `PS1` is in use in `docs/premises.md`.
- PP1 is measured in PS-3, not in a node of its own: only the selection depends on it.
- Capability: PS-1 is `judgment` (a second origin, the trust rule, the sync path of each launch). PS-2 and PS-3 are `implementation`.
- The test name filters (`external_`, `style_`, `no_style_file_`, `style_name_`, `choose_`, `output_style_`) are names for the new tests; the spec does not fix test names.

### SL

- The shared checks and the settings type are in `zygo-core` (`crates/zygo-core/src/statusline.rs`), because `zygo-config` (the config check) cannot depend on `zygo-hooks` (SL§10 leaves the crate open).
- The `[statusline]` keys `line1`, `drop`, `icons`, `line2`, `colors` are raw `toml::Value` in `StatuslineConfig`, so a config with a bad value loads and the launch continues (SL-D6 rule 2 needs this).
- `Overrides.statusline` and `SessionView.statusline` are raw `serde_json::Value`; one reader, `Settings::read`, applies the rules.
- Item 6 and the key `line2` are their own node (SL-3), apart from the removal of the style (SL-2).
- The verb refusals of items 11 and 14 are tested in SL-7, where the verb forms are built; SL-5 and SL-6 test the other three places.
- The preview (item 19) is its own node and waits for line 2 (SL-14), because it prints line 2 with content; the roadmap lets P5-5 wait for P5-3 and P5-4 only.
- SL-PS1 and SL-PS2 are their own nodes. When the executor cannot run a live part, the default is the spec as written, and the result is a row `not run` in `docs/live-checks.md`.
- The row ids of the premises in `docs/premises.md` are `SL-PS1`, `SL-PS2`, `SL-PS3`, because `PS1` is in use there (line 94).
- `LINE_2` and `LINE_2_DROPS` are empty lists in SL-1; SL-14 gives the nine declarations and the values.
- `LINE_2_DROPS` holds `plan.report` and `plan.age` as its last two names, so that the test of SL§6.1 (each not-pinned segment one time in the drop list) holds.
- Until SL-14, line 2 gets content only from the test seam `ZYGO_TEST_LINE2` (feature `test-hooks`).
- After SL-2 and until SL-7, the verb `statusline` has only the no-argument form and an empty arguments text.
- P5-6 is two nodes: the reader (SL-9, no dependency) and the hook part (SL-10). P5-7 is three nodes: store, tool, verb.
- The tool is in a new file `crates/zygo-mcp/src/tools/plan.rs` (SL§9 names `work.rs`; FM§6.2 gives the tool a row of its own).
- The store gets the secret pass as a function argument, so `zygo-work` gets no dependency on `zygo-redact`; SL-12 builds the function for a session and SL-13 uses the same one.
- The report rules and the reader are in `zygo-work` (`plan.rs`, `plan_report.rs`); `read_capped` is of the reader and the store uses it.
- `HudData` gets `now`, so the render of the age stays a pure function (SL-C2).
- The OpenCode step is directly after the lead rule and before `guard`, and it calls `zygo hook work --event status` so that the refusal text has one source.
- The OpenCode node waits for OC-10, not OC-6, because of `crates/zygo-launch/tests/opencode.rs`.
- The test `zygo statusline` in an OpenCode session is in SL-7, not SL-17, to keep `statusline_cmd.rs` on one path.
- Test name prefixes, one for each node: `segreg_`, `twoline_`, `slset_`, `ps2_`, `layout_`, `slcolor_`, `slverb_`, `preview_`, `planread_`, `planhud_`, `planreport_`, `planstatus_`, `planverb_`, `line2_`, `ps1_`, `planlines_`, `oc2_planstatus_`.

### FM

- All declaration types and declarations of P5-10 and P5-16 to P5-21 are one node (FM-3), before the seams. Reason: each kind changes `mod.rs`, `order.rs` and `base.rs`; with one node for each kind the six seams form one chain. With FM-3, the nodes FM-4, FM-9, FM-13, FM-14, FM-15, FM-16 and FM-17 can run at the same time.
- FM-3 also gives `listed` and `capability` their values (FM§6.14), because the fields are a part of the types; FM-7 and FM-31 add the registry ids and the checks.
- `gate_of` and `tool_decl` are added helpers of FM-3: a seam that applies `active` needs the owner and the gate of one declared name.
- P5-11 and P5-19 are two nodes: the six functions (FM-1), then the four sites (FM-2). FM§10 leaves this to the graph.
- FM-1 changes `gate.rs` so that `Toggles` uses the six functions; thus it waits for HC-7.
- `with_host` and `build_from` (FM-5): a `HostCtx` borrows its sources, so the one function of FM§6.4 step 1 takes a closure; `build_from` takes the table as an argument so that item 6 can plant a row.
- `compact::tools` is new (FM-4): `make` of the `compact` row needs a function, and today the tool is made inline.
- The hook table check is a node of its own (FM-8), and it changes the test of HC-6 in `module_registry.rs`; the verb table check is in a new file (`verb_table.rs`), so that FM-8 and FM-13 share no file.
- P5-17 is three nodes: the data of `VerbSpec` (FM-11), `now` (FM-12), the dispatch with the table check (FM-13). FM-11 and FM-12 share no file.
- The three `now` functions read the toggle through `Toggles` in FM-12, so the site `help.rs:60-67` of P5-28 is closed there and not by a later node.
- The `now` functions are in `crates/zygo/src/cmd/help.rs`.
- P5-20 is two nodes (FM-15, FM-16); P5-24 is two nodes (FM-20, FM-21); P5-23 is one node (one acceptance item, three files of one module).
- No closed registry test uses `table_faults`: the tests of FM§6.11 compare enum variants or a default list. Thus FM-18 to FM-21 depend on nothing.
- FM-22 is last among the nodes that share its files, because it is a sweep over 17 files: it depends on FM-15, FM-12 and the rows of the other prefixes that change the same workspace files.
- P5-28 is eight nodes: one for each new module (FM-23 to FM-26, a chain in the order `statusline`, `workspace`, `lead_edit`, `plan`, because `plan` waits for the status line rows), one for each toggle read site that is not closed by a kind node (FM-27 `results`, FM-28 `work_units`, FM-29 session start), and the close (FM-30).
- FM-30 changes no source file: it holds the test of item 32 over the whole table and the one test of item 33.
- All base-spec text of FM§12 is one node at the end (FM-32), and not in the node that builds each part. Reason: five nodes would change `docs/specs/2026-11-18-zygo-design.md` and four would change the host contract spec, and each such node would need a path to each node of another prefix that changes the same file. FM§12 says "each change is made by the row that builds its part"; the lead can overrule this call.
- FM-32 has `sh scripts/check-premises.sh` as its command, and a checked line for each row of FM§12 in its pull request.
- Test name prefixes (`tooltable_`, `toolbuild_`, `togglekeys_`, `wiring_`, `verbspec_`, `helpnow_`, `verbtable_`, `sentences_`, `doctortable_`, `checktable_`, `guardtable_`, `sourcetable_`, `registry_`, `stages_`, `translators_`, `trimtoggle_`, `unitstoggle_`, `startoverrides_`) and the new test file names are not fixed by the spec.
- The words of each `table_faults` call are left to the node (HC§6.7 fixes the form only).
- `Sentence` gets a field `text_for` only when NP-1 made the `nav` sentence depend on the view (premise of FM-14).
- `SegDecl.capability` is added by FM-31 when the status line rows did not add it.

## 7. Not done, and doubts that are open

From the integrator:

- **D13.** REL-1 does not list each node id (row cap of 600 characters). See section 2.
- **Order-dependent premises.** Only the premises that D5, D6, D7 and D9 name, and those on the same points in FM-3, FM-5, FM-7 and FM-9, were changed to a fixed order. Other contracts keep a premise with two outcomes ("the row P5-n is done" / "is not done"): FM-3 (`preview`, `SegDecl`), FM-12, FM-15, FM-23, FM-30, FM-31, SL-1, SL-2, SL-13 and others. Each outcome is written, so each is correct for the order of the graph; they were not made shorter.
- **Chains through large files.** `docs/specs/2026-11-18-zygo-design.md` is in the Files lines of 22 nodes, and `crates/zygo-launch/src/launcher.rs` of 13 (with PS-4, D22). Each is one chain. The chains join the OpenCode nodes with the status line nodes (for example SL-2 → OC-8 → SL-12 → SL-13 → OC-10). A node that takes long holds nodes of other prefixes. The longest path has 27 nodes (26 without REL-1; PS-4 of D22 is the last before REL-1): EN-1 → NP-1 → LQ-2 → NP-2 → OC-2 → OC-3 → OC-4 → OC-5 → UP-4 → FM-2 → SL-2 → OC-8 → SL-12 → FM-24 → SL-13 → OC-10 → UP-6 → UP-7 → PS-1 → PS-2 → SL-18 → UP-8 → PS-3 → FM-22 → FM-32 → PS-4 → REL-1.
- **A node that moves code under a later node.** The FM planner's doubt holds for the order of the graph: FM-15, FM-16 and FM-23 to FM-25 move doctor checks, config checks and declarations before SL-6, SL-8, SL-13, SL-14, UP-8 and PS-3 change them; the Files lines of the later nodes name the files of today.
- **OC-10 and a premise row with no 2.x fixture.** The contract now keeps the evidence file of that one row, because `scripts/check-premises.sh` needs one row with `verified` or `failed` for each id of its list. This is against "the fixture root holds the OpenCode 2.4.3 data only" for that one file. P5-33 is done, so the case is not expected.
- **REL-1 with a `DROPPED` WS node.** Premise 2 leaves issue #28 open. After audit F3 the acceptance script does not demand the state `CLOSED` then; it reads the line `Issue #28 stays open` in this section (the commit of step (h) of REL-1 adds it).
- **The live parts of SL-PS1 and SL-PS2.** The live scripts need a stored login. The project rule forbids the owner's login for premise runs. An executor then applies the default (the outcome "cannot run"), and the row goes to `docs/live-checks.md`.
- **Stacked pull requests.** The Phase 4 header had the operator's rule of 2026-11-25 for stacked pull requests. The Phase 5 roadmap (item 4) and `CLAUDE.md` do not name it; D3 gives one pull request for each node. The rule is not in the header.
- **Review focus.** The header holds each line of the seven fragments. The lines were not put in one order of likelihood across the fragments.
- **No acceptance command of a node was run.** The nodes build the tests that the commands name.

From the planners (still true):

- HC: `features_ok` (`crates/zygo-config/src/profile.rs:160`) is private; it was not confirmed that `validate` can be called with a profile that holds one `[features]` key (HC-6; the same for FM-2).
- HC: HC§6.2 gives no named constant for a module; code outside `zygo_core::module` gets a `Module` from `Module::ALL`, `owner` or `FromStr`.
- HC: not confirmed: that the new `ClientSpec` field `mcp_tool` needs no conformance entry (HC-8); how the mail tools find their config and database in a test (HC-1); that `scripts/ci/scope.py` reads a second exception list (HC-9); that the scanner finds exactly the eleven `compact` sites (no scanner was run).
- OC: the test file lists in the Files lines come from V§9 and a text search; a node can find one more test file or one less.
- OC: V§6.6 lets each node change an evidence line of `docs/conformance/opencode.toml`; the file is in the Files lines of OC-9 and OC-10 only.
- OC: it is not known if the executor's machine has OpenCode 2.4.3, `node` and an upstream credential. OC-1 and OC-11 have a `not-run` outcome. V§11 says that a person runs the premise script; the contracts make the executor run it.
- WS: the enlistment spec header says that each author's call waits for the operator's approval; no record of that approval was found. The same holds for L§6.11 (P5-41) beyond the merge of pull request #331.
- WS: `workspace_down` is not listed for a direct member on `main`; E§5.8 says that a direct member can run `/zygo:down`. No EN node changes this.
- WS: E§5.8 changes H AU25, and no EN node lists the HUD spec.
- WS: three tests of `crates/zygo/tests/auto_enlist.rs` and one of `crates/zygo-workspace/tests/down.rs` have `#[ignore = "timing: …"]`, and no workflow runs ignored tests; EN-3 and EN-7 run them with `--include-ignored`.
- WS: PU1, PU2, LC-CC1 and LC-OC1 are named only in the file list K§9; UP-5 and UP-6 define what `verified` and `failed` mean.
- WS: WS-2: the full list of tests whose stderr changes is not known before the line exists.
- WS: REL-1: `cargo check --workspace` as the command that writes the version into `Cargo.lock` comes from the diff of commit `686b4163`, not from a written procedure.
- SL: `width.rs` is in the Files line of UP-3 and UP-8 and of no SL node; SL-14 adds it if the line 2 cut needs a width helper.
- SL: the step count of V§6.4.5 (SL§12 says "four becomes five"; the text has five steps); SL-17 adds one step to what it finds.
- SL: the conformance evidence of SL-2 (`run_time_segment_op13_verbose_bytes`); which file holds the mirror tests of the member record copy (SL-3); the seam of the process count of item 23.
- SL: `work_graph.py ready` prints the ready set of `graph.md` only; SL-9 gives the fixture rule.
- FM: FM-31 adds `SegDecl.capability` when it is absent; FM-32 writes the FM§12 text for HC§6.9 and K§6.1.2.
- FM: source tests (items 4, 8, 11, 16, 19, 24, 26, 27, 28, 33) are tests that read a source file; the exact pattern is left to the node.
- FM: FM-15 `in_report` (FM§6.9 says "the first ten" checks; the code prints nine before `preview`); FM-16: not confirmed that each rule block of `check_with` is one continuous block.
- NP: premise NP-P1 has no repository fixture; NP-1 measures again only when its executor has `act`.
- NP, PS: each spec had the status "proposed" when the graph was made. The operator approved pull request #336 on 2026-12-01, and line 3 of each of the two specs now says so (audit F14).
- Host contract, OpenCode 2, status line and enlistment specs (audit F14): `docs/roadmap/phase-5.md` and the last 30 commits (`git log --oneline -30`) hold no record of the operator's approval of these four texts (commit `ea0c3ab3` records the approval of the feature module spec and of the workspace slice spec only). Their status lines are not changed.
- EN-7 (audit F15, not confirmed): E§5.8 (`docs/specs/2026-11-30-auto-enlistment-design.md:214`, "A direct member can run `/zygo:down`; it stops the pane members, not itself") has no test in EN-7. E§11 step 8 names no test for it, so the acceptance of EN-7 keeps its 18 names. The doubt is open.
- PS: PP1 is not measured by a run; PP2 comes from the keys that zygo writes.
- PS: not traced in the code: the layer rule of `[plugins] output_style` in a team config; how `zygo marketplace update` asks for approvals; how a new spec and its ids are added to `scripts/check-premises.sh`.
- PS (D21): a machine that cannot read the source repository prints `plugins: partial` and can lose up to 5 s at each launch; the entry has no `sha`, so the default style follows the head of the default branch of `act101-ai/structured-dialog` at the first sync of each machine (PS§14 risks 2, 10). The line "each launch prints the `code needs approval` line until the user acts" is closed by D22 for a launch in a terminal, which asks; it stays true for a launch that is not interactive (no terminal, print mode, a workspace pane), until the user approves or disables the plugin (PS§14 risks 9, 14).
- PS (D22): a source approval is trust in the repository `act101-ai/structured-dialog`, not in bytes: after it, each commit that `zygo marketplace update` takes from that repository reaches the system prompt of each Claude Code session of that user with no question (PS§14 risk 12).
- PS (D22): an interactive launch waits for the answer with no time limit, with the proxy started and the session open (PS§14 risk 13).
- PS (D22): no CI test sends a stop signal to a read from a terminal; PS-4 measures it by hand when its executor has a real terminal, else its pull request says `not measured` (PS§14 risk 15; premise 3 of PS-4).
- PS (D22): not traced in the code: how `zygo marketplace update` asks for approvals (the doubt above). The rule "`update` asks nothing for a plugin that a source approval covers" comes from the one test for "approved" that PS-4 builds.
- PS: a full clone of a source repository has only the 5 s bound as a size limit; the base-spec line numbers of PS§12 are those of commit `a07a8439`.

## 8. Audit

The audit of the work graph, 2026-12-01. The lead verified each finding against the code and the specs. One line for each finding: the result, and the correction.

- **F1, confirmed.** A node changed a source of a golden file and had no path to the HC node that stores the file. Correction: the edges LQ-2 → HC-3, LQ-2 → HC-4 and EN-5 → HC-1; the stored files in the Files lines of LQ-2 and EN-5, the golden tests in their Consumes and Acceptance lines, and the `ZYGO_BLESS=1` premise; `scripts/accept/EN-5.sh`. The sweep over all nodes found no other miss (section 3).
- **F2, confirmed.** PS-3, outcome "the executor cannot run Claude Code on the mock upstream", gave no grade for criterion A-11.3. Correction: in that outcome A-11.3 is `not-met` for Claude Code with the reason `PP1 not run: <reason>`, and its cell names no premise row, so check 3 of the conformance test reports no fault.
- **F3, confirmed in part.** REL-1 demanded the state `CLOSED` of issue #28 also with a `DROPPED` WS node, had outcomes of the release run with no action that ends, and a failed PW18 left nodes `BLOCKED`. Correction: REL-1 premises 1 to 5 and its acceptance (section 6, WS); WS-5 and WS-6 become `DROPPED(PW18 failed)`, and WS-3 removes `WS-6` from the Depends cell of FM-22 (D12, section 6); the graph header names REL-1 as the node that delivers into `main`; the sentence "the operator decides the stuck node" left section 7.
- **F4, confirmed.** `zygo_workspace::loadout::Source` exists. Correction: the new enum of WS-2 has the name `zygo_workspace::loadout::PlanSource`. No other node names the enum (WS-4, WS-5, WS-6, FM-16 and FM-22 were read).
- **F5, confirmed.** PS-1 did not run its timing tests. Correction: `scripts/accept/PS-1.sh` runs the target `sync_external` with `-- --include-ignored`, and a test has `#[ignore]` only with the reason `timing: …`.
- **F6, confirmed.** UP-1 could add `semver` to `zygo-core`. Correction: the compare stays in the crate `zygo`; `zygo-core` holds the versions as text (section 6, WS).
- **F7, confirmed.** WS-1, WS-2 and EN-7 had more than one acceptance command. Correction: one `cargo test` call for WS-1 and for WS-2; `scripts/accept/EN-7.sh` (D14, section 2).
- **F8, confirmed.** FM-32 had three checks, and no check read the rows of FM§12. Correction: `scripts/accept/FM-32.sh`, with one `grep -q -F` for each row; the script holds the fixed strings.
- **F9, confirmed for NP-1, NP-2 and four OC nodes; the count class is refuted.** Correction: `scripts/accept/NP-1.sh` also runs `navigation_reads_the_client_tool_names`, the target `plugin_delivery_store`, `sh scripts/check-premises.sh` and the conformance test; NP-2 has `-p zygo`; OC-2, OC-4, OC-5 and OC-11 have `--locked`. The texts "N tests run (0 tests is a fail)" of the other nodes did not change: the executor reads the count from the output.
- **F10, confirmed.** Spec text was against D11. Correction: WS§11 row PW19 and WS§13 item 16 of the workspace slice spec, with one change-log line. PS§11 row PP1 and PS§13 item 22 of the plugin sources spec followed D11 already (its change-log line of 2026-12-01, made with D21), so that spec got no change for this finding.
- **F11, lead's call; not applied.** The validator refuses the graph without the edges UP-1 → HC-6 and WS-5 → OC-8; the edges stay (section 3).
- **F12, confirmed.** Correction: PS-1 consumes `delivered_in` with the signature of NP-2; UP-8 consumes the declared id `update` of SL-1.
- **F13, confirmed.** Correction: EN-5 gives the test the name of E§11, `enlist_mail_tool_text_for_a_direct_member_promises_no_wake`.
- **F14, confirmed for two specs.** Correction: line 3 of the navigation plugin choice spec and of the plugin sources spec names the operator's approval (pull request #336). No record was found for the host contract, OpenCode 2, status line and enlistment specs; one line in section 7.
- **F15, not confirmed.** E§5.8 line 214 has no test in EN-7, and E§11 step 8 names none. EN-7 keeps its 18 names; one doubt line in section 7.

Also changed by the end check of the audit: the Next line of the graph header does not name NP-1, which depends on EN-1 and is not ready at the start.
