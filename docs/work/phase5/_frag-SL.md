# Fragment SL — status line, two lines (`docs/specs/2026-11-30-status-line-design.md`)

Roadmap rows P5-1 to P5-9. Eighteen nodes. No row is done on `main` (checked 2026-12-01 on branch `docs/phase-5-work-graph`: `enum Seg`, `COMPACT` and `Style` are in `crates/zygo-hooks/src/statusline/render.rs:18`, `:442`, `:471`; no file holds `plan_status`, `plan-status`, `LINE_1` or `SegDecl`; `git log main` has no commit for a row P5-1 to P5-9).

## Rows

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| SL-1 | Segment registry: `SegDecl`, the four order lists, the table `SEGMENTS`, 22 line 1 entries; no output change | HC-6, HC-7, UP-3, UP-4 | TODO | judgment | P5-1 |
| SL-2 | Two lines: line 1 and the line 2 slot with its head; the compact/verbose style is removed; base-spec text | SL-1, HC-3, HC-4, HC-9 | TODO | judgment | P5-2 |
| SL-3 | Settings path: the `statusline` object in user config, `view.json` and `overrides.json`; the key `line2` | SL-2 | TODO | judgment | P5-2 |
| SL-4 | Premise PS2: the row count changes between refreshes; the live script part; the latch only on "false" | SL-3 | TODO | implementation | P5-2 |
| SL-5 | Line 1 layout config: `line1`, `drop`, the derived drop order, the checks in three places | SL-4 | TODO | implementation | P5-3 |
| SL-6 | Icon set key and colors by slot for both lines; the color value grammar | SL-5 | TODO | judgment | P5-4 |
| SL-7 | Verb `zygo statusline`: five forms, `reset`, `--save`, the print form; the layers | SL-6, SL-13 | TODO | implementation | P5-5 |
| SL-8 | Status line preview in `zygo doctor` | SL-7, SL-14 | TODO | implementation | P5-5 |
| SL-9 | Plan reader in `zygo-work`: bounded read of `graph.md` and `history.md`, the derived values, the plan selection | — | TODO | judgment | P5-6 |
| SL-10 | The hook collects the plan: `common_dir` in the git part of the cache, the 200 ms budget, no process | SL-9, SL-6 | TODO | judgment | P5-6 |
| SL-11 | Plan report store: `plan-status.json`, write rules, secret result, read rules, the 4 h end, the age | SL-9 | TODO | judgment | P5-7 |
| SL-12 | MCP tool `plan_status` as a module contribution; the `status` event of the `work` hook; the Claude Code matcher | SL-11, SL-2, ?P5-10, HC-1, HC-2, HC-8 | TODO | judgment | P5-7 |
| SL-13 | Verb `zygo plan`: show, `report`, `clear`; the `plan:` and `report:` lines | SL-12, SL-9 | TODO | implementation | P5-7 |
| SL-14 | Line 2 content and width: nine plan segments, `LINE_2`, the sentence and its age, four golden files | SL-6, SL-10, SL-11, SL-13 | TODO | implementation | P5-8 |
| SL-15 | Premise PS1: the four glyphs of line 2 have a width of 1 cell; the probe part; a plain word only on "false" | SL-14 | TODO | implementation | P5-8 |
| SL-16 | The plan lines of `zygo status` | SL-13, UP-4 | TODO | implementation | P5-9 |
| SL-17 | OpenCode: the lead check for `plan_status` in the V2 plugin; the report in `zygo status` | SL-12, SL-16, OC-10 | TODO | implementation | P5-9 |
| SL-18 | Conformance: criteria A-9.8 to A-9.10 and their grades; §8.1 and K§6.2.2 text | SL-7, SL-14, SL-16, SL-17 | TODO | mechanical | P5-9 |

Why each edge that the roadmap does not name is real:

- SL-1 `UP-4`: row P5-31 is UP-1 to UP-4; SL-2 changes `docs/conformance/claude-code.toml`, `docs/conformance.md` and `docs/conformance.json`, which UP-4 changes.
- SL-2 `HC-3`, `HC-4`, `HC-9`: it changes the stored command file and `SKILL.md` copy of HC-3, `verb-help.txt` of HC-4 and the exception list of HC-9 (SL§9, the no-change set row P5-2).
- SL-5 `SL-4`, SL-6 `SL-5`, SL-10 `SL-6`: file order only (`render.rs`, `data.rs`, `schema.rs`, `check.rs`, `launcher.rs`, `crates/zygo-core/src/statusline.rs`). The roadmap lets P5-4 start after P5-1 and P5-6 start with nothing; the shared files do not.
- SL-7 `SL-13`: file order (`crates/zygo-core/src/verbs.rs`, `crates/zygo/src/cmd/verbs.rs`, `slash_parity.rs`, `cli_surface.rs`, the stored files of HC-3 and HC-4).
- SL-8 `SL-14`: the preview prints line 2 with content for each segment (SL§6.5).
- SL-12 `SL-2`: file order (`crates/zygo-core/src/module/mod.rs`, `order.rs` with SL-1; the conformance files on one premise outcome). `HC-1`, `HC-2`: it writes their golden files again. `HC-8`: `mcp_tool`, `SERVER`.
- SL-13 `SL-12`: `session_secret`; and `order.rs`.
- SL-14 `SL-6`: the slots of line 2 and `Settings::color`. `SL-13`: file order (`base.rs`, `order.rs`).
- SL-17 `OC-10`: OC-7, OC-8 and OC-10 change `crates/zygo-launch/tests/opencode.rs`; OC-10 is the last. The plugin itself needs OC-6 only.
- SL-17 `SL-16`: `crates/zygo/tests/plan_cmd.rs`.

## Cross-prefix needs

| Name | Signature that SL expects | Consuming node | Row that must produce it |
|---|---|---|---|
| `zygo_core::module::ToolDecl` | `pub struct ToolDecl { pub name: &'static str, pub gate: Gate, pub before: Option<HookCall>, pub listed: &'static str }` (FM§6.2; `listed` can be absent until P5-14) | SL-12 | P5-10 |
| `zygo_core::module::HookCall` | `pub struct HookCall { pub hook: &'static str, pub event: &'static str }` (FM§6.2) | SL-12 | P5-10 |
| `zygo_mcp::tools::ToolGroup` | `pub struct ToolGroup { pub names: &'static [&'static str], pub make: fn(&McpCtx) -> Vec<Box<dyn Tool>>, pub defs: fn(direct: bool) -> Vec<ToolDef> }` (FM§6.2) | SL-12 | P5-10 |
| `zygo_mcp::tools::TOOLS` | `pub const TOOLS: &[ToolGroup]`, with a `table_faults` test against the declared tool names (FM§6.2) | SL-12 | P5-10 |

Names of other prefixes that SL consumes with their real ids: HC-5 (`table_faults`, `Words`), HC-6 (`Module`, `ModuleSpec`, `Decl`, `Gate`, `Need`, `Listed`, `declared`, `Contribution`, `order::TOOLS`, `order::VERBS`, `tools::WORK_VERDICT`), HC-7 (`HostCtx::listed_names`), HC-8 (`mcp_tool`, `SERVER`), HC-1 (`golden_names`, `tools_list_matches_the_goldens`), HC-2 (`wiring_goldens_match`, `hook_names`), HC-3 (`embedded_files_match_the_goldens`), HC-4 (`verb_help_matches_the_golden`, `cli_help_matches_the_golden`), HC-9 (`tree_passes_with_the_list`, `LIST`), UP-3 (`update`), UP-4 (`update_line`), OC-5 (`run`, `kind`, `v2_run`, `ClientSpec.status_line`).

Names that SL produces for the other planners (the exact text is in the Produces line of the node):

| For | Names | Node |
|---|---|---|
| P5-28 (the segments move to the modules `statusline`, `plan`, `results`, `mail`), P5-30 (`SegDecl.capability`) | `SegDecl`, `Line`, `Slot`, `ModuleSpec.segments`, `segments`, `segment`, `order::LINE_1`, `order::LINE_1_DROPS`, `order::LINE_2`, `order::LINE_2_DROPS`, `order::segment_faults`, `render::SegRow`, `render::SEGMENTS` | SL-1 (line 2 values: SL-14) |
| P5-12, P5-13, P5-16 (the tool name, the tool-bound wiring entry) | `tools::PLAN_STATUS`, the `ToolDecl` of `plan_status` with `before` `work`/`status`, `zygo_mcp::tools::plan::tools`, `defs`, `STATUS_LEAD_ONLY`, the event `status` of `zygo hook work` | SL-12 |
| P5-17 (verb registry) | `VERB_SPECS` entries `statusline` and `plan`; `zygo::cmd::plan::run`, `zygo::cmd::statusline::run` | SL-7, SL-13 |
| P5-20 (doctor checks `icons`, `preview`; config check `statusline`) | `preview::lines`, `StatuslineConfig::settings`, `zygo_core::statusline::Fault` | SL-8, SL-3 |
| P5-16 (the OpenCode wiring table) | the `execute.before` row for `zygo_plan_status` | SL-17 |
| P5-14 (criterion A-9.11) | `tools::PLAN_STATUS`; the `tools/list` golden files with `plan_status` | SL-12 |

## Shared files

Changed by two or more SL nodes (each pair has a dependency path):

- `crates/zygo-hooks/src/statusline/render.rs`: SL-1, SL-2, SL-3, SL-4, SL-5, SL-6, SL-10, SL-14, SL-15. `data.rs`: SL-2, SL-4, SL-10, SL-14. `mod.rs`: SL-2, SL-3, SL-8.
- `crates/zygo-hooks/tests/statusline_render.rs`: SL-1, SL-2, SL-3, SL-5, SL-6, SL-14, SL-15. `statusline_data.rs`: SL-2, SL-4, SL-10. `statusline_plan.rs`: SL-10, SL-14. The `line2-*.ansi` golden files: SL-14, SL-15.
- `crates/zygo-core/src/module/mod.rs`: SL-1, SL-12. `order.rs`: SL-1, SL-12, SL-13, SL-14. `base.rs`: SL-1, SL-13, SL-14. `crates/zygo-core/tests/module_segments.rs`: SL-1, SL-14.
- `crates/zygo-core/src/statusline.rs`, `crates/zygo-core/tests/statusline_settings.rs`: SL-3, SL-5, SL-6. `overrides.rs` is SL-3 only; `session_view.rs`: SL-2, SL-3. `crates/zygo-core/src/verbs.rs`: SL-2, SL-7, SL-13.
- `crates/zygo-config/src/schema.rs`, `check.rs`: SL-2, SL-3, SL-5, SL-6. `crates/zygo-config/tests/config_layers.rs`: SL-2, SL-3, SL-5, SL-6, SL-7.
- `crates/zygo-launch/src/launcher.rs`: SL-2, SL-3, SL-5, SL-6. `crates/zygo-launch/tests/launcher.rs`: SL-2, SL-3, SL-5, SL-6, SL-7.
- `crates/zygo/src/cmd/hook.rs`: SL-2, SL-3, SL-6. `statusline.rs`, `help.rs`: SL-2, SL-7. `verbs.rs`: SL-2, SL-7, SL-13. `doctor.rs`: SL-6, SL-8.
- `crates/zygo/tests/statusline_cmd.rs`: SL-2, SL-3, SL-7. `slash_parity.rs`, `cli_surface.rs`, `crates/zygo-plugins/tests/snapshot.rs`, `crates/zygo-plugins/embedded/skills/zygo-cli/SKILL.md`, the stored files of HC-3, `verb-help.txt`: SL-2, SL-7, SL-13. `crates/zygo/tests/plan_cmd.rs`: SL-13, SL-16, SL-17.
- `crates/zygo-work/src/lib.rs`: SL-9, SL-11.
- `docs/premises.md`, `docs/live-checks.md`: SL-4, SL-15.
- `docs/conformance/claude-code.toml`, `docs/conformance.md`, `docs/conformance.json`: SL-2, SL-12 (one premise outcome), SL-18. `capabilities.toml`, `opencode.toml`: SL-12 (one premise outcome), SL-18.
- `docs/specs/2026-11-18-zygo-design.md`: SL-2, SL-12, SL-13, SL-18. `docs/specs/2026-11-21-statusline-hud-design.md`: SL-1, SL-2, SL-10. `docs/specs/2026-11-25-client-model-design.md`: SL-2, SL-18.

Files that another prefix also changes (the integrator must give each pair a path):

- `crates/zygo-core/src/module/mod.rs`, `order.rs`, `base.rs`, `results.rs`, `mail.rs`, `work_units.rs`: HC-6, HC-7, HC-8, HC-12; each FM row that fills a kind; P5-28.
- `crates/zygo-hooks/src/statusline/render.rs`, `data.rs`, `crates/zygo-hooks/tests/statusline_render.rs`, `statusline_data.rs`: UP-3 (before SL-1), UP-8 (no path to an SL node yet: UP-8 changes the HUD notice of a client update; it must be before SL-1, or after SL-15 and then use the registry and the one text form).
- `crates/zygo-core/src/session_view.rs`: UP-3. `crates/zygo-launch/src/launcher.rs`, `crates/zygo-launch/tests/launcher.rs`: UP-3, UP-4, UP-8, OC-9, the EN nodes.
- `crates/zygo/src/cmd/status.rs`: UP-4, UP-8 (SL-16). `crates/zygo/src/cmd/doctor.rs`, `crates/zygo/tests/usage_doctor.rs`: UP-4, UP-8, OC-9, HC-13, P5-20 (SL-6, SL-8).
- `crates/zygo-config/src/schema.rs`, `check.rs`: UP-7; P5-20.
- `crates/zygo-core/src/verbs.rs`, `crates/zygo/src/cmd/verbs.rs`, `crates/zygo/src/cmd/mod.rs`, `crates/zygo/tests/cli_surface.rs`, `slash_parity.rs`, the stored files of HC-3 and HC-4: P5-17 and each row that adds a verb.
- `crates/zygo-mcp/src/tools/mod.rs`, `crates/zygo-mcp/tests/mcp_server.rs`, the `tools_list` golden files: HC-1, P5-10, P5-12, each row that adds a tool.
- `crates/zygo-launch/src/client/claude_code/mod.rs`, the `settings*.json` fixtures, `crates/zygo-launch/tests/stub_launch.rs`: HC-2, HC-8, P5-16, the OC nodes (`stub_launch.rs`).
- `crates/zygo-work/src/hooks.rs`: P5-16, P5-28 (the `work` hook).
- `crates/zygo-launch/src/client/opencode/opencode-plugin.js`, `crates/zygo-launch/tests/opencode.rs`: OC-5 to OC-10; P5-16.
- `docs/conformance/capabilities.toml`, `claude-code.toml`, `opencode.toml`, `docs/conformance.md`, `docs/conformance.json`: UP-4, UP-8, OC-9, OC-10, P5-14, P5-30. `docs/conformance.md` and `.json` are generated: each node that changes a grade writes them again.
- `docs/conformance/module-boundary-exceptions.toml`: HC-9 (SL-2 removes four entries).
- `docs/premises.md`, `docs/live-checks.md`: UP-5, UP-6, OC-9, OC-10, OC-11.
- `scripts/premises/live-hud.sh`, `live-hud-probe.sh`: no other prefix found.
- `docs/specs/2026-11-18-zygo-design.md`, `docs/specs/2026-11-21-statusline-hud-design.md`, `docs/specs/2026-11-25-client-model-design.md`, `docs/specs/2026-11-22-workspace-mail-design.md`, `docs/specs/2026-11-24-session-runtime-design.md`, `docs/specs/2026-11-30-host-contract-design.md`, `docs/specs/2026-11-30-opencode-2-design.md`: UP-3 (H spec), UP-4, HC-13, OC nodes, FM rows.
- Not changed by SL: `crates/zygo-hooks/src/session_text.rs`, `crates/zygo-launch/src/adapter.rs`.

## Review focus

- A golden byte of line 1 changes with no config (`compact-*.ansi`, `example-*.ansi`), most likely at the split of `Marker` into `stale` and `marker`, at the move of colors to slot defaults (`172/yellow` must give `33` in 16-color mode), and at the derived drop order. SL-1, SL-5, SL-6; SL§6.1 rule 1, SL§6.4, SL-G1.
- An order-list test that passes when a name is absent (the optional segments are not in `LINE_1`, so the general test of HC§6.4 does not fit). SL-1; SL§6.1 (item 2).
- One bad key or one bad JSON type in `overrides.json` makes all overrides the default (today's rule, `crates/zygo-core/src/overrides.rs:38`), or the copy in a member record is parsed with the strict type. SL-3; SL§6.2 (item 6).
- A bad layout or color reaches the render from an older `view.json` or a hand edit; the hook prints to stderr on each refresh. SL-5, SL-6; SL-D6 rule 4 (items 11, 14).
- A user color value reaches the terminal as it is: an escape character, a `;`, a third word. SL-6; SL§6.4, H-C6 (item 14).
- A stale proxy-derived segment keeps a custom color. SL-6; SL§6.1 rule 8 (item 15).
- `ZYGO_NERD_FONT=0` with `icons = "nerd"`: the variable wins. SL-6; SL-D7 (item 12).
- A layout with `bar` and no `ctx`; a layout that leaves out a pinned segment; an id in `drop` that the layout does not hold. SL-5; SL§6.3, SL§6.1 rule 6 (items 9, 10).
- A session `line1` that adds `git` over a config `line1`, with no `drop` in a layer: `git` must be removed at its rank. SL-5; SL§6.5 (item 11a).
- `reset` against the color `default`; `--save` outside a session; a `reset --save` that leaves an empty table. SL-7; SL§6.5 (item 16).
- The preview holds an escape character when doctor's output is not a terminal. SL-8; SL§6.5 (item 19).
- The plan read waits or reads too much: a FIFO, a symbolic link, a file above 1 MiB, 65 program folders, a folder named `..x`, a program name with `/`. SL-9, SL-10; SL§6.6 (items 21, 23a).
- The plan read starts a git process in the hook, or takes the root from the session checkout and not from the main worktree. SL-10; SL§6.6 (items 22, 23).
- An id two times across `graph.md` and `history.md`; a dependency on a history row; a `|` in a code span; a dependency that names no row. SL-9; SL§6.6 (items 20, 21).
- A test that measures elapsed time for the 200 ms budget, the 4 h end or the age. SL-9, SL-10, SL-11; HC-C5 (the clock and `until` are arguments).
- A report file written by hand (the agent has a shell): 300 bytes of text, `"program": "../x"`, a control character, 5 KiB. SL-11; SL§6.7 "Read" (item 25a).
- A refused report changes or removes the stored report; the secret check that cannot run stores the text. SL-11, SL-12; SL§6.7 "Secret pass" (item 25).
- A subagent calls `plan_status`: the hook refuses before it reads `work_units`; the tool is not listed with `work_units` off, and the verb and line 2 still work. SL-12, SL-13; SL§6.7 (items 26, 27, 28).
- The sentence or the program holds an escape character or the window number is in a line 2 text. SL-14, SL-13, SL-16; H-C4, H-C6 (item 33).
- The width steps of line 2: the sentence is cut to 20 cells before a segment goes; a sentence of 10 cells is not cut; below 8 cells the sentence and the age go together. SL-14; SL§6.8 (item 30).
- A report with no graph, a graph with no report, total 0, a report whose program has no graph. SL-14, SL-13; SL-D10, SL-D14 (items 22, 31).
- `zygo status` with no plan and no report must be byte for byte the output of today. SL-16; SL§6.9 (item 36).
- The OpenCode step runs for a top session or for another tool, or it stops `guard`. SL-17; SL§6.9, V§6.4.5 (item 37).

## Global constraints

- H-C1 to H-C6 hold on both lines: the 3 s deadline of the whole hook run, C6 (the hook never breaks the agent and exits 0), escaping, no window number in what the agent can read (SL-C1).
- A segment's render code is a pure function of the data that the hook collected: no file read, no process, no network (SL-C2, HC§6.5).
- The usage store holds no free text and the workspace state holds no content; the report is in neither (SL-C3; §14 "Never"; W-C7).
- The hook loads no config (SL-C4, H§8).
- A row that changes a file of the no-change set names the file; only the files of the table of SL§9 change, each by the row named (SL-C5, HC-C1, SL§9).
- With no config, line 1 is today's compact row, byte for byte; the four `compact-*.ansi` files and the two `example-*.ansi` files never change (SL-G1; SL§13 item 1).
- The logo and the stripe are fixed and first; no config moves, hides or colors them (SL§3; operator).
- No network call from the status line; no pull request count (SL§3; §3).
- The hook writes nothing to stderr for a bad value (SL-D6).
- No CI test measures elapsed time (HC-C5); each new time rule takes its clock as an argument.
- `zygo-core` gets no new dependency and depends on no zygo crate (HC-C8): `crates/zygo-core/src/statusline.rs` uses `serde_json` only.
- A golden file is written only with `ZYGO_BLESS=1` (HC§6.12).
- Each node: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures (`CLAUDE.md`, "Commands").

## Coverage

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
| PS1 | SL-15 |
| PS2 | SL-4 |
| PS3 | SL-17 |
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

## Author's calls

- The shared checks and the settings type are in `zygo-core` (`crates/zygo-core/src/statusline.rs`), because `zygo-config` (the config check) cannot depend on `zygo-hooks` (SL§10 leaves the crate open).
- The `[statusline]` keys `line1`, `drop`, `icons`, `line2`, `colors` are raw `toml::Value` in `StatuslineConfig`, so a config with a bad value loads and the launch continues (SL-D6 rule 2 needs this).
- `Overrides.statusline` and `SessionView.statusline` are raw `serde_json::Value`; one reader, `Settings::read`, applies the rules.
- Item 6 and the key `line2` are their own node (SL-3), apart from the removal of the style (SL-2).
- The verb refusals of items 11 and 14 are tested in SL-7, where the verb forms are built; SL-5 and SL-6 test the other three places.
- The preview (item 19) is its own node and waits for line 2 (SL-14), because it prints line 2 with content; the roadmap lets P5-5 wait for P5-3 and P5-4 only.
- PS1 and PS2 are their own nodes. When the executor cannot run a live part, the default is the spec as written, and the result is a row `not run` in `docs/live-checks.md`.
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

## Not done / doubts

- **`plan_status` owner.** SL-D11 puts the tool in `work_units`; FM-D2 moves the tool, the verb and the line 2 segments to a module `plan` at P5-28. The contracts of SL-12, SL-13 and SL-14 use `work_units.rs` and `base.rs` and give the other place as a premise outcome. The integrator must set the order of P5-28 against SL-12, SL-13, SL-14.
- **A-9.11.** FM§6.14 gives criterion A-9.11 "with P5-7". SL-12 adds it only when `ToolDecl.listed` exists and the criterion does not; else it is of row P5-14. Not verified which FM node owns it (no FM node file existed).
- **The FM names.** `ToolDecl`, `HookCall`, `ToolGroup`, `TOOLS` are from FM§6.2; no FM node file existed when this fragment was written, so the `(?FM)` names are not checked against a Produces line.
- **UP-8** changes `render.rs`, `data.rs`, `width.rs`, `status.rs` and `doctor.rs` after P5-32. No SL node depends on it and it depends on no SL node. SL§12 (K§6.5.5) removes the verbose text of the update notice in P5-2; when UP-8 runs after SL-2 it must build one text form and a registry entry.
- **`width.rs`.** UP-3 lists `crates/zygo-hooks/src/statusline/width.rs`. No SL node lists it; if the line 2 cut needs a new width helper, SL-14 must add the file.
- **`plugin-v2.golden`** (SL§9, row P5-9) is in no OC node contract and does not exist. SL-17 has a premise for both cases.
- **The step count of V§6.4.5.** SL§12 says "the four steps becomes five"; V§6.4.5 has five steps now. SL-17 adds one step to what it finds.
- **The conformance evidence of SL-2.** `docs/conformance/claude-code.toml:265` names `run_time_segment_op13_verbose_bytes`. SL§9 does not list the grade file in the row P5-2; SL-2 changes it, because the conformance test needs each evidence test to exist. Not run: if the test fails on a missing evidence name.
- **The stored files of HC-3 and HC-4.** They do not exist yet. Whether the stored embedded files hold the `statusline` command file and `SKILL.md` is from the HC-3 title only; SL-2, SL-7 and SL-13 have a premise for both cases.
- **The member record copy** (item 6). `crates/zygo-workspace/src/state.rs:141-143` keeps the copy as a raw JSON value. Which test file holds the mirror tests was not verified; SL-3 lists `crates/zygo/tests/workspace_member.rs`, and `crates/zygo/tests/session_verbs.rs` (`mf::record`, `:304`) can be the right file.
- **The item 23 process count.** The contract gives a stub `git` first on `PATH`; `collect` can find git by another rule (`hud_git_with` takes a `git` path). The executor decides the seam.
- **`python3 work_graph.py ready`** prints the schedule, not the ready set of `WG:542-547`. SL-9 gives the fixture rule that makes the two equal; not run.
- **Live runs.** PS1 and PS2 need the pinned Claude Code with a stored login and tmux. The scripts are "run by hand only" (`scripts/premises/live-hud.sh:3`). The contracts give the default for an executor that cannot run them.
- **Row length.** Each row of "Rows" is below 600 characters (longest: SL-12).
- No acceptance command of a node was run: the nodes build the tests that the commands name.
