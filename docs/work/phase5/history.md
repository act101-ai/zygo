# Phase 5 Work Graph — History

Closed node rows and Log entries moved from graph.md, verbatim. Append-only.

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| LQ-1 | Lead edit base: `lead-edit-base.json`, and the guard takes the base from the count | — | DONE | judgment | P5-41; #337, 1dc64877; Acceptance 4 and 10 `lead_base_` tests passed, 0 failed |
| EN-1 | Enlistment base: `Store::live_direct`, the sweep as a function, the tests of E§11 steps 1 to 3 | — | DONE | implementation | P5-40; #339, f98131ed; Acceptance 3, 23 and 4 `enlist_` tests passed, 0 failed |
| WS-1 | Pane line: `zygo ws run` says that the pane is now a shell of a workspace | — | DONE | implementation | P5-42; #338, dfb7e487; `cargo test -p zygo --locked` 0 failed, 6 `pane_line_` tests |
| WS-3 | Premises PW18 and PW19: measurement of a tmux server started through `systemd-run`, and its record | — | DONE | implementation | P5-43; #341, bb25f50d; PW18 verified (`fixtures/tmux/pw18.txt`), PW19 not run; `sh scripts/accept/WS-3.sh` exit 0 |
| HC-1 | `tools/list` golden files for each client and each session kind (18 files), with the session kind helper | — | DONE | judgment | P5-29; #340, a424e0f6; Acceptance 3 passed, 0 failed |
| HC-2 | Claude Code hook wiring golden files: member, work units off, not lead, with the launch kind helper | — | DONE | judgment | P5-29; #342, f74577ae; Acceptance 70 passed, 0 failed, 2 ignored |
| HC-3 | Golden files of the embedded plugin files | — | DONE | judgment | P5-29; #343, f2061e51; Acceptance 3 passed, 0 failed |
| HC-4 | Golden files of the verb list: `zygo help` and `zygo --help` | — | DONE | judgment | P5-29; #344, a55c53fa; Acceptance 4 passed, 0 failed |
| HC-5 | Shared table check `zygo_core::registry::table_faults`; the adapter table and the shim table call it | — | DONE | judgment | P5-25; #345, 6d15c58b; Acceptance 4+4+2 passed, 0 failed |
| OC-1 | OpenCode 2 premise run: PV1 to PV8 and the three probes of V§11, recorded in `fixtures/opencode-v2/result.json` | WS-3 | DONE | judgment | P5-34, P5-35, P5-37; #348, d82c9b9a; Acceptance 2 passed, 0 failed |
| SL-9 | Plan reader in `zygo-work`: bounded read of `graph.md` and `history.md`, the derived values, the plan selection | — | DONE | judgment | P5-6; #347, 5fe1d2b6; Acceptance 44 passed, 0 failed |
| EN-5 | Mail to a direct member: the tool text, the tests of the wake and the send report (E§11 step 7) | HC-1 | DONE | implementation | P5-40; #346, b3ac0f2e; Acceptance exit 0 (7 named tests and the golden test) |
| EN-6 | The mail sync guard of an enlisted state: the remote-send line, the tests of E§11 step 9 | — | DONE | implementation | P5-40; #350, b79dbdc7; Acceptance 19 passed, 0 failed |
| HC-10 | Usage store table `tool_calls`: schema, insert, prune, read of the call figures | — | DONE | judgment | P5-27; #351, 8b96bdaa; Acceptance 22 passed, 0 failed |
| FM-18 | Work-item source registry `SOURCES` | — | DONE | mechanical | P5-22; #349, 490d11e3; Acceptance 5 + 30 passed, 0 failed |
| FM-19 | Shaper names and runner registry: `SHAPERS`, `Shaper::ALL`, `RUNNERS` | — | DONE | implementation | P5-23; #353, c493c2b9; Acceptance 830 passed, 0 failed |
| FM-20 | Proxy stage registry `STAGES`, with the stage order test | — | DONE | judgment | P5-24; #354, c70766c4; Acceptance 678 passed, 0 failed |
| FM-21 | Dialect translator registry `TRANSLATORS` | — | DONE | implementation | P5-24; #355, 90d79486; Acceptance 678 passed, 0 failed |
| NP-1 | Navigation follows the delivered navigation plugin: `NAV_PLUGINS`, `navigation_plugin` in the delivery and in the view, the sentence with the plugin name, the navigation call of an `act101` server; base-spec §8.6, §10.5, §15.4, O12, item 19a | EN-1 | DONE | implementation | P5-44; #356, af0a8bec; Acceptance scripts/accept/NP-1.sh exit 0 |
| EN-2 | Premise EN1 and the live check of enlistment: measurement and records | WS-3 | DONE | implementation | P5-40; #357, af5fc4ff; Acceptance scripts/accept/EN-2.sh ok |
| EN-7 | The verbs with direct members: `up`, `down`, repair sweep, `ls`, `workspace`, `forget`, `ws name` (E§11 step 8) | EN-1 | DONE | judgment | P5-40; #358, 86479519; Acceptance scripts/accept/EN-7.sh exit 0 |
| HC-6 | Module data registry: `Module`, `ModuleSpec`, six descriptors, `order::TOOLS`, `order::VERBS`, `module::tools`, uniqueness, `compile_fail` blocks | HC-5 | DONE | judgment | P5-15; #360, 4f37b45c; Acceptance 26 passed, doc tests 11 plain and 9 compile_fail |
| SL-11 | Plan report store: `plan-status.json`, write rules, secret result, read rules, the 4 h end, the age | SL-9 | DONE | judgment | P5-7; #359, ce412fac; Acceptance 33 passed |
| LQ-2 | The slash command `/zygo:lead-edit reset`, and the refusal of its shell form | LQ-1, NP-1, HC-3, HC-4 | DONE | judgment | P5-41; #362, 22fa6926; Acceptance 1326 passed, 0 failed |
| EN-3 | The direct start: the missing rules and lines of E§5.1, E§5.4, E§5.5, E§7.2, E§8; the tests of E§11 steps 4 and 5 | NP-1, WS-1 | DONE | judgment | P5-40; #363, bc5b1157; Acceptance 42 passed, 0 failed |
| EN-4 | A direct member in the hooks: Stop block in each phase, item 8 tails for each client, HUD phase | NP-1, EN-2 | DONE | implementation | P5-40; #361, 280d08e8; Acceptance 15 passed |
| WS-2 | Loadout line: `zygo up` names the loadout and its source on stderr | WS-1, EN-7 | DONE | implementation | P5-42; #365, cf25680e; Acceptance 0 failed, 16 loadout_line_ tests |
| HC-7 | The gate: `Toggles` and `HostCtx` (`supported`, `active`, `listed`), proven against the goldens of HC-1 and HC-2 | HC-1, HC-2, HC-6 | DONE | judgment | P5-15; #364, c930e776; Acceptance 31 passed, 0 failed |
| UP-1 | `zygo_core::update_state`: the one owner of `update.json`, `update-clients.json`, `update.lock` | HC-6 | DONE | judgment | P5-31; #367, 9c6ad82b; Acceptance update_state 14 passed, update 20 passed, 0 failed |
| UP-5 | Premise PU1: Claude Code under a zygo launch announces its own updates; its release source | EN-2 | DONE | implementation | P5-32; #368, b33b609d; Acceptance UP-5: ok; PU1 verified |
| FM-8 | The hook table `TABLE` is checked with `table_faults` | HC-6 | DONE | mechanical | P5-16; #366, 5a514773; Acceptance all pass, 0 failed |
| NP-2 | The choice at delivery in `deliver_from`: never both navigation plugins, choice lines A and B at launch and in `zygo plugins list`, the `PATH` parameter of `delivered_in`; base-spec §15.2, §15.3, §15.9, O11, item 40a; `docs/install.md`, `README.md` | LQ-2 | DONE | judgment | P5-44; #369, d9d548a9; Acceptance 18 np_choice passed, 0 failed |
| WS-4 | The key `slice` of a loadout, its value rule, the state field `slice` | WS-2 | DONE | judgment | P5-43; #371, 0d72ecd2; Acceptance 0 failed; loadout_slice 9 and 3, slice_key_ 7 |
| HC-8 | Three tool-name sites read `module::tools`; descriptor fact `ClientSpec.mcp_tool` and `tools::SERVER` | HC-7 | DONE | judgment | P5-29; #370, 60649d83; Acceptance 0 failed |
| UP-2 | The background check of zygo's own releases: one thread in the launcher process | EN-3, UP-1 | DONE | judgment | P5-31; #372, 31c2fb1d; Acceptance update_check 10 passed, update 20 passed, 0 failed |
| UP-3 | HUD segment 16 for a zygo update, and the running versions in the session view | EN-3, UP-1 | DONE | judgment | P5-31; #373, 0c776013; Acceptance 13 update_segment_ and 3 view_versions_ passed, 0 failed |
| FM-11 | `VerbSpec` holds the slash data (`slash_args`, `slash_body`, `shell_fallback`, `raw_args`); the side lists are removed | HC-3, LQ-2 | DONE | implementation | P5-17; #374, d222cecd; Acceptance 0 failed, 8 verbspec_ passed |
| FM-27 | Feature `results`: the trim hook reads the toggle through `Toggles` | HC-7 | DONE | implementation | P5-28; #375, 401b3ed5; Acceptance 1382 passed, 0 failed; trim_toggle 10 passed |
| HC-9 | Module boundary scanner, exception list, shared scan helper, pinned `Module` doc blocks | OC-1, HC-8 | DONE | implementation | P5-29; #376, 6287ca88; Acceptance module_boundary 15, client_boundary 28, conformance 126, agent_doc_pairs 16 passed |
| OC-2 | Native inline config (`providers`, `policies`, `agents`, `mcp.servers`, `commands`) and the edit deny rule | OC-1, NP-2 | DONE | judgment | P5-37; #379, 861ed15a; Acceptance 11 oc2_config passed, 0 failed |
| FM-1 | A toggle is read and written by its key: `toggle` and `set_toggle` of `Features`, `SessionView`, `Overrides`; the widened toggle test | HC-7, UP-3 | DONE | judgment | P5-19, P5-11; #377, 8ba92394; Acceptance 0 failed, module_toggles 11 passed |
| FM-6 | The Responses parse of `compact` reads the constant of the registry | HC-8 | DONE | mechanical | P5-13; #378, c38c42cc; Acceptance 684 passed, 0 failed |
| FM-3 | Declaration types and declarations of each kind in `zygo_core::module`: `ToolDecl`, `HookCall`, `VerbDecl`, `SentenceDecl`, `GuardDecl`, `HookDecl.capability`, four order lists, `gate_of`, `tool_decl` | HC-8, FM-1 | DONE | judgment | P5-10, P5-16, P5-17, P5-18, P5-20, P5-21; #380, cacb3d63; Acceptance 5575 passed |
| FM-12 | `Verb.now`: the `now:` text of `zygo help` comes from the verb row, with the toggle read through `Toggles` | HC-4, LQ-2, FM-1 | DONE | implementation | P5-17, P5-28; #381, f5e40344; Acceptance 822 passed, 0 failed |
| OC-3 | Preflight for OpenCode 2: the files, each rule in the two shapes, the provider disable | OC-2 | DONE | judgment | P5-37; #382, d47c8189; Acceptance 25 oc2_preflight passed, 0 failed |
| FM-28 | Feature `work_units`: `units_on` reads the toggle through `Toggles` with its three sources | FM-1 | DONE | judgment | P5-28; #383, 8dd93808; Acceptance 1940 passed, 0 failed |
| FM-29 | Session-start hook applies the overrides of each session key in a loop over the registry | FM-1 | DONE | implementation | P5-28; #385, 50765ce8; Acceptance 0 failed |
| OC-4 | Session folder by path: no `OPENCODE_CONFIG_DIR`, inline `plugins` and `skills`, the §15 plugin file | HC-8, OC-3 | DONE | implementation | P5-34; #384, 7eb24cd0; Acceptance 8 oc2_folder passed, 0 failed |
| FM-4 | Tool behavior table `TOOLS`: group rows with `make` and `defs` | EN-5, FM-3 | DONE | judgment | P5-10; #386, 4fbdb759; Acceptance 128 passed, 0 failed |
| FM-9 | Claude Code hook wiring: `WIRING`, `OWN_KEY`, tool-bound entries from `ToolDecl.before` | FM-3 | DONE | judgment | P5-16; #388, 46a78810; Acceptance zygo-launch 0 failed |
| FM-13 | The command line finds a verb by its name; `table_faults` for the declared verbs against `VERB_SPECS` | HC-4, FM-11, FM-3 | DONE | implementation | P5-17; #387, 43980ec7; Acceptance zygo 0 failed |
| FM-14 | Mechanics sentences table `SENTENCES`; `mechanics` walks `order::SENTENCES` | FM-3 | DONE | implementation | P5-18; #389, bb8c05c4; Acceptance 955 passed, 0 failed |
| FM-16 | Config checks table `CONFIG_CHECKS` | WS-4, FM-3 | DONE | implementation | P5-20; #390, 44b15a65; Acceptance -p zygo-config 373 passed, 0 failed; CI test pass |
| FM-17 | Guard registry: `GUARDS`, `Guard::ALL`, the chain of `guard_tool` walks `order::GUARDS`; `store_on` removed | FM-3 | DONE | judgment | P5-21; kept c48efaba; Acceptance scoped: guard_table 11, guards 77, policy 6, lead_edit 39, module_boundary 15, client_boundary 28 passed; full run not in budget |
| OC-5 | V2 plugin, part 1: form, the call to zygo, session kind, tool hooks with the lead rule, session text, compaction | EN-4, WS-4, OC-4 | DONE | judgment | P5-35; kept 285ccae6; Acceptance oc2_plugin 34 passed, then after review fix opencode oc2_plugin 29 passed, plugin_text 1 passed, conformance_tree 1 passed |
| FM-5 | `build_with` lists the tools through the gate and `TOOLS`; `with_host`, `build_from` | FM-4 | DONE | judgment | P5-12; kept 56399de9; Acceptance scoped: tool_build 9, tool_table 7, mail_tools 21, module_tools 2, mcp_server 43, tools_list_golden 3, work_verdict 18, readbacks 8, client_tools 1, lib 6, zygo mcp_stdio 4 passed |
| OC-6 | V2 plugin, part 2: the workspace member (main session, turn set, hold, signals, tool events, mail line) | EN-3, OC-5 | DONE | judgment | P5-35; kept a3fb2148; Acceptance target-level command 1 97 passed, premise oc2_ 5 passed, hooks 3 passed (D51 t) |
| SL-1 | Segment registry: `SegDecl`, the four order lists, the table `SEGMENTS`, 22 line 1 entries; no output change | UP-4, FM-3 | DONE | judgment | P5-1; kept 79d3c7f9; Acceptance target-level 7 commands passed, no golden change (D53 l, k) |
| FM-2 | The four sites with a hand-written list of toggle keys read the registry: `features_ok`, the two `profile_features`, the view write of the launcher | FM-1, UP-4 | DONE | implementation | P5-11, P5-19; kept ad8090d5; Acceptance target-level 12 commands passed (D54 l) |
| OC-7 | The one command path rule, `--standalone`, and the launch refusals | UP-4, OC-6 | DONE | judgment | P5-34; kept a619f3b5; Acceptance target-level A1-A4, B2, C2, D2, E, F passed (D55 n) |
| FM-7 | Tool conformance: criteria A-7.8, A-19.5, WA-3.5, capability WA-4, grades, the `listed` check | HC-9, UP-4, FM-3 | DONE | judgment | P5-14; kept 30a35eec; Acceptance conformance target 135 passed (D56 m) |
| FM-15 | Doctor checks table `DOCTOR_CHECKS` | UP-4, FM-3 | DONE | implementation | P5-20; kept f20fbf9e; Acceptance target-level T1-T8 passed, doctor_table 10 passed (D57 j) |
| FM-10 | OpenCode adapter lists `CALLED` and `NOT_CALLED`, checked against the V2 plugin text | OC-7 | DONE | implementation | P5-16; kept b1448c46; Acceptance target-level C1, C2, A2 (150 passed) (D58 i) |
| SL-2 | Two lines: line 1 and the line 2 slot with its head; the compact/verbose style is removed; base-spec text | FM-11, FM-2, FM-12, SL-1, FM-7, FM-16, OC-7 | DONE | judgment | P5-2; kept 527d71bc; Acceptance target-level plan commands passed, six line-1 goldens unchanged (D59) |
| FM-23 | Module `statusline`: hook, verb, doctor check, config check and line 1 segments leave `base` | SL-1, FM-9, FM-13, FM-15, FM-16 | DONE | implementation | P5-28; kept 35ee055e; Acceptance target-level T1-T18 passed (D60 l) |
| UP-4 | The zygo update line of `zygo status`, the launcher exit line, capability A-22 with A-22.1 graded | UP-2, UP-3, OC-5 | DONE | implementation | P5-31; kept 8ced37f2; Acceptance target-level A1 12 passed, A2 passed (D52 n) |
| OC-8 | OpenCode 2 command line: flag tables, the TUI pick, `--yolo`, resume, `events_off` | SL-2, FM-10 | DONE | implementation | P5-36; kept cf004626; Acceptance target-level F1-F7 passed (D61 q) |
| WS-5 | A workspace with a slice: own socket, checks before a write, server start through `systemd-run` | OC-8 | DONE | judgment | P5-43; kept eda36839; Acceptance target-level T-green, T-files and review round 1 run passed (D62) |
| SL-3 | Settings path: the `statusline` object in user config, `view.json` and `overrides.json`; the key `line2` | OC-8 | DONE | judgment | P5-2; kept eb376990; Acceptance target-level C1-C15 and review round 1 runs passed (D63 s) |
| SL-12 | MCP tool `plan_status` as a module contribution; the `status` event of the `work` hook; the Claude Code matcher | SL-11, FM-28, FM-5, FM-23, OC-8 | DONE | judgment | P5-7; kept 49f94562; Acceptance target-level C1-C16 and review round 1 run passed (D64 m) |
| WS-6 | The cgroup check of a workspace with a slice: after the start, and at each `up` on a live session | WS-5 | DONE | judgment | P5-43; kept 5bdf1394; Acceptance target-level up_slice, down/up/mux and review round 1 runs passed (D65 h) |
| FM-24 | Module `workspace`: hook, verbs, doctor checks and config checks leave `base` | SL-12 | DONE | implementation | P5-28; kept 3a1df515; Acceptance target-level C1-C11 and review round 1 run passed (D66 k) |
| SL-4 | Premise PS2: the row count changes between refreshes; the live script part; the latch only on "false" | UP-5, SL-3 | DONE | implementation | P5-2; kept 455f21ba; Acceptance target-level C1-C8, live SL-PS2 verified, review round 1 runs passed (D67 g) |
| SL-13 | Verb `zygo plan`: show, `report`, `clear`; the `plan:` and `report:` lines | FM-24 | DONE | judgment | P5-7; kept a8650299; Acceptance target-level C1-C8 and review round 1 runs passed (D68 n) |
| SL-5 | Line 1 layout config: `line1`, `drop`, the derived drop order, the checks in three places | OC-9 | DONE | judgment | P5-3; kept 0aa14b76; Acceptance target-level C1-C5 and review round 1 passed (D70 i) |
| OC-10 | OpenCode 2 evidence: fixtures and scripts renamed, grades again, `docs/premises.md` rows again | SL-13, OC-9 | DONE | implementation | P5-38; kept 79b9c72d; Acceptance target-level C1-C13 and review round 1 passed (D71) |
| SL-6 | Icon set key and colors by slot for both lines; the color value grammar | SL-5 | DONE | judgment | P5-4; kept 898b9fdb; Acceptance target-level C1-C7 and review round 1 passed (D74 j) |
| OC-11 | Live run of `zygo opencode` on OpenCode 2.4.3 or later, with its record | OC-10 | DONE | implementation | P5-38; kept ad85253a; Acceptance live run 2, T1-T4 and review round 1 passed (D75 k, aa) |
| UP-6 | Premise PU2: OpenCode 2.x under a zygo launch announces its own updates; its release source | OC-10 | DONE | implementation | P5-32; kept d3e691cb; Acceptance live run 3 verified, T1-T5 and review round 1 passed (D76 v) |
| SL-17 | OpenCode: the lead check for `plan_status` in the V2 plugin; the report in `zygo status` | SL-16, OC-10 | DONE | implementation | P5-9; kept e87001fe; Acceptance target-level C1-C8 and review round 1 passed (D77 h) |

## Log

| Date | Event |
|------|-------|
