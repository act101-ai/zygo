# Fragment HC — host contract (`docs/specs/2026-11-30-host-contract-design.md`)

Roadmap rows P5-15, P5-25, P5-27, P5-29. Thirteen nodes. No row is done on `main` (checked 2026-12-01 on branch `docs/phase-5-work-graph`: `crates/zygo-core/src/module/` and `crates/zygo-core/src/registry.rs` do not exist; no new golden file of HC§6.10 exists; `SCHEMA` has no `tool_calls`; `crates/zygo-core/tests/module_boundary.rs` does not exist).

## Rows

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| HC-1 | `tools/list` golden files for each client and each session kind (18 files), with the session kind helper | — | TODO | implementation | P5-29 |
| HC-2 | Claude Code hook wiring golden files: member, work units off, not lead, with the launch kind helper | — | TODO | implementation | P5-29 |
| HC-3 | Golden files of the embedded plugin files | — | TODO | implementation | P5-29 |
| HC-4 | Golden files of the verb list: `zygo help` and `zygo --help` | — | TODO | implementation | P5-29 |
| HC-5 | Shared table check `zygo_core::registry::table_faults`; the adapter table and the shim table call it | — | TODO | mechanical | P5-25 |
| HC-6 | Module data registry: `Module`, `ModuleSpec`, six descriptors, `order::TOOLS`, `order::VERBS`, `module::tools`, uniqueness, `compile_fail` blocks | HC-5 | TODO | judgment | P5-15 |
| HC-7 | The gate: `Toggles` and `HostCtx` (`supported`, `active`, `listed`), proven against the goldens of HC-1 and HC-2 | HC-6, HC-1, HC-2 | TODO | judgment | P5-15 |
| HC-8 | Three tool-name sites read `module::tools`; descriptor fact `ClientSpec.mcp_tool` and `tools::SERVER` | HC-6, HC-2 | TODO | implementation | P5-29 |
| HC-9 | Module boundary scanner, exception list, shared scan helper, pinned `Module` doc blocks | HC-8 | TODO | implementation | P5-29 |
| HC-10 | Usage store table `tool_calls`: schema, insert, prune, read of the call figures | — | TODO | implementation | P5-27 |
| HC-11 | MCP server writes one `tool_calls` row for each call of a declared tool | HC-10, HC-6, ?P5-12, ?P5-28 | TODO | judgment | P5-27 |
| HC-12 | Metric contribution: four `MetricDecl` rows, behavior table `METRICS`, `Store::module_report` | HC-10, HC-6, ?P5-28 | TODO | implementation | P5-27 |
| HC-13 | Report `zygo usage --modules`; base-spec text for §10.7 and §14 | HC-12, HC-11, ?P5-10, ?P5-18, ?P5-28 | TODO | implementation | P5-27 |

Why each cross edge is real:

- HC-11 `?P5-12`: HC-D19; the two rows change `crates/zygo/src/cmd/mcp.rs` and the path from `build` to `serve`. `?P5-28`: FM§14 third risk (a stored module id must not change after the first row is written).
- HC-12 `?P5-28`: the two rows change `crates/zygo-core/src/module/results.rs` and `work_units.rs`; P5-28 is the last row of the feature module spec that changes the descriptor files.
- HC-13 `?P5-10`: it reads `defs(false)` of `zygo_mcp::tools::TOOLS`. `?P5-18`: it reads `text` of `zygo_hooks::session_text::SENTENCES`. `?P5-28`: FM§13 item 34 (no block for `statusline`, `workspace`, `lead_edit`) needs the ten modules.

## Cross-prefix needs

| Name | Signature that HC expects | Consuming node | Row that must produce it |
|---|---|---|---|
| `zygo_mcp::tools::TOOLS` | `pub const TOOLS: &[ToolGroup]`, with `ToolGroup { names: &'static [&'static str], make: fn(&McpCtx) -> Vec<Box<dyn Tool>>, defs: fn(direct: bool) -> Vec<ToolDef> }` (FM§6.2) | HC-13 | P5-10 |
| `zygo_hooks::session_text::SENTENCES` | `pub const SENTENCES: &[Sentence]`, with `Sentence { name: &'static str, text: &'static str, also: Option<fn(&SessionView) -> bool> }` (FM§6.8) | HC-13 | P5-18 |
| the ten modules in `Module::ALL` | `Module::ALL: [Module; Module::COUNT]` with `Module::COUNT` = 10 (FM§6.1) | HC-11, HC-12, HC-13 (order only; no new name) | P5-28 |
| the tool path after the migration | `zygo_mcp::tools::build(ctx: &McpCtx) -> anyhow::Result<Vec<Box<dyn Tool>>>` keeps its signature; `serve` and `serve_stdio` keep theirs (FM§6.4) | HC-11 | P5-12 |

Names that HC produces and that the other planners are expected to consume (the exact text is in the Produces line of the node):

| For | Names | Node |
|---|---|---|
| each behavior table test, each closed registry test | `zygo_core::registry::table_faults`, `zygo_core::registry::Words` | HC-5 |
| each seam and each descriptor change | `Module`, `Module::ALL`, `Module::COUNT`, `Module::spec`, `Module::as_str`, `ModuleSpec`, `Decl`, `HookDecl`, `MetricDecl`, `Unit`, `Gate`, `Clients`, `Need`, `Listed`, `Toggle`, `ToggleKey`, `ViewUse`, `Contribution`, `declared`, `owner`, `spec_faults`, `order::TOOLS`, `order::VERBS`, `tools::COMPACT`, `tools::WORK_BEGIN`, `tools::WORK_VERDICT` | HC-6 |
| each seam that applies a gate or reads a toggle | `Toggles::new`, `Toggles::on`, `HostCtx::new`, `HostCtx::agent`, `HostCtx::toggles`, `HostCtx::supported`, `HostCtx::active`, `HostCtx::listed`, `HostCtx::listed_names` | HC-7 |
| P5-13, P5-16 | `ClientSpec.mcp_tool`, `tools::SERVER` | HC-8 |
| P5-13 and each row that adds a tool name | `module_boundary::tree_passes_with_the_list`, `module_boundary::LIST`, `module_boundary::ALLOWED` | HC-9 |
| P5-10, P5-12 (the `tools/list` no-change proof) | `session_kinds::KINDS`, `session_kinds::make`, `session_kinds::golden_names`, `tools_list_matches_the_goldens` | HC-1 |
| P5-16 (the wiring no-change proof) | `wiring_kinds::Launch`, `wiring_kinds::KINDS`, `wiring_kinds::view`, `wiring_kinds::hook_names`, `wiring_goldens_match` | HC-2 |
| P5-17 (the command file and verb list no-change proof) | `embedded_files_match_the_goldens`; `verb_help_matches_the_golden`, `cli_help_matches_the_golden` | HC-3; HC-4 |
| a module that declares a metric | `MetricDecl`, `Unit` (HC-6); `module_metrics::Metric`, `MetricFn`, `MetricValue`, `MetricResult`, `ModuleReport`, `METRICS`, `Store::module_report` | HC-12 |

The order lists that HC does not make (HC§6.4: each is made by the row that fills its kind): `order::SENTENCES` (P5-18), `order::GUARDS` (P5-21), `order::DOCTOR` and `order::CONFIG` (P5-20), the segment order (P5-1, P5-3). Each such row changes `crates/zygo-core/src/module/order.rs`, which HC-6 creates.

## Shared files

Between HC nodes (each pair has a dependency path):

- `crates/zygo-core/src/lib.rs`: HC-5, HC-6.
- `crates/zygo-core/src/module/mod.rs`: HC-6, HC-7, HC-8.
- `crates/zygo-core/src/module/order.rs` and the six descriptor files: HC-6, HC-7 (only on the premise outcome "the declaration is wrong"); `results.rs` and `work_units.rs` also HC-12.
- `crates/zygo-launch/tests/claude_code.rs`: HC-2 only (HC-7 and HC-8 read it and do not change it).
- `crates/zygo-usage/src/store.rs`, `query.rs`: HC-10; `savings.rs`, `lib.rs`, `module_metrics.rs`: HC-12.

Files that another prefix is expected to change:

- `crates/zygo-core/src/module/mod.rs`, `order.rs` and each descriptor file `crates/zygo-core/src/module/<id>.rs`: each row of the feature module spec that fills a kind (P5-10, P5-16 to P5-21), P5-28 (the division of `base`), P5-1 (segments), P5-7 (`plan_status`).
- `crates/zygo-core/src/lib.rs`: any row that adds a module to `zygo-core`.
- `crates/zygo-core/src/client/mod.rs`, `claude_code.rs`, `opencode.rs`, `crates/zygo-core/tests/client_tools.rs`: HC-8 adds `mcp_tool`; P5-16 adds it only when HC-8 did not (FM§6.12). The OpenCode 2 rows (P5-33 to P5-38) can change the OpenCode descriptor.
- `crates/zygo-launch/src/client/claude_code/mod.rs`: HC-8 (the two matchers, `:525-526`); P5-16 (`WIRING`); P5-13.
- `crates/zygo-proxy/src/window.rs`: HC-8 (`compact_tool`, `:105-107`); P5-13 (`responses_compact_tool`).
- `crates/zygo-launch/src/client/mod.rs`, `crates/zygo/src/cmd/client/mod.rs`: HC-5; a row that adds a client table row.
- `crates/zygo-mcp/src/server.rs`, `crates/zygo/src/cmd/mcp.rs`: HC-11; P5-12.
- `crates/zygo/src/cmd/usage.rs`, `crates/zygo/tests/usage_doctor.rs`: HC-13; a status line row that changes the usage output, if one exists.
- `crates/zygo-core/tests/conformance/model.rs`, `docs/conformance/`: HC-9 (`NOT_GRADE_FILES`, the new list); P5-14 and P5-30 (criteria and grades).
- `crates/zygo-core/tests/client_boundary.rs`, `agent_doc_pairs.rs`: HC-9; a row that adds a client.
- `scripts/ci/scope.py`, `scripts/ci/scope_test.py`: HC-9; any row that adds a CI input.
- `docs/specs/2026-11-18-zygo-design.md`: HC-13 (§10.7, §14, the change table); each other prefix with a base-spec change.
- `CLAUDE.md`: HC-6 (the crate list names the module registry); each other prefix that changes the crate list or the commands.

## Review focus

- A toggle source that the rules do not reach is read anyway (a config load in a hook process, a view read with `ViewUse::No`). HC-7, HC§6.3 (item 9, the counting closure).
- `ViewUse::Both` (`mail`): a view value of true with no config value, or with a config value of false, must give off. HC-7, HC§6.3; pinned today by `crates/zygo-mcp/tests/mail_tools.rs:146-148`.
- `Listed::WhenSupported` (`trim`): listed with `results` off, and not active. A gate that makes `trim` `WhenActive` removes the hook from the wiring and a session override can then not turn it on. HC-7, HC§6.3; HC-2 (`settings.json` holds `trim` in each kind).
- `Need::PaneMember` against `Need::Member`: a direct member gets the mail tools and not `workspace_down`. HC-1 (kind `direct`), HC-7, HC§6.3.
- `Need::Lead`: the effective role against the main role of the view, also when `effective_role` is `None`. HC-2 (`not-lead`), HC-7, HC§6.3.
- A view that exists and cannot be read: `Need::View` is not supported, and the toggle takes the config value. HC-7, HC§6.13.
- `also` of the module gate and `also` of the declaration gate both count; an `also` that names no module or names its own module is a fault. HC-6 (item 11), HC-7, HC§6.2 rule 5.
- A golden test that passes on a missing file, on an extra file, or on a filter that matches no test. HC-1 to HC-4, HC§11 items 1 and 3.
- A golden that holds a machine value (a temp path, the binary path, a version) and fails on another machine. HC-1 to HC-4, HC§10.
- `table_faults` texts for the adapter table must not change by one byte; the order is declared names first, then rows. HC-5, HC§6.7 rule 3.
- A `tool_calls` write that delays or changes the reply, or that prints a line, when the database is busy, has no table or is not a database. HC-11, HC§6.9, HC-C6.
- A `tool_calls` row for an unknown tool, a tool that is not listed, or with no session id; an argument of the call in a column. HC-11, HC§6.9, HC-C3.
- A stored `module` or `tool` name printed by the report (another zygo version or a person wrote the row); a negative or very large `latency_ms`. HC-13 and HC-10, HC§6.13 hostile input (1).
- The report makes a file or a table when no database exists (`open_read_only`). HC-13, HC§6.9 (item 24).
- The two `results` figures differ from `zygo usage` for one filter, most likely with requests that have no price and when the config does not load. HC-12, HC-13, HC§6.9 (item 23).
- A test that measures elapsed time (the latency, the busy bound). HC-10 to HC-13, HC-C5 (item 26).
- The scanner: a literal under `#[cfg(test)]` and a literal with other text pass; a raw string and a byte string with a whole name fail; the exception list refuses an absolute path, a `..` part, an unknown key, an empty reason and a reason over 300 characters. HC-9, HC§6.11, HC§6.13 hostile input (2).
- The move of the scan code changes a result of `client_boundary` with no failed test (a rule that only one scanner had). HC-9, HC§6.11 (item 18).
- A node of P5-15 that changes a seam (`build_with`, `TABLE`, `VERBS`) or a file of the no-change set. HC-6, HC-7, HC§11 item 13.

## Global constraints

- No change for the user: tool names, `tools/list`, replies, hook wiring, session text, HUD bytes, verbs (HC-C1).
- A hook never breaks the agent and always exits 0 (HC-C2, C6).
- The usage store holds metadata only: no body, no prompt, no tool input (HC-C3, §14, O-C2).
- Each new stored field is additive; `SCHEMA_VERSION` (`crates/zygo-usage/src/store.rs:68`) stays 1 (HC-C4, O-C8).
- No CI test measures elapsed time or has a deadline (HC-C5, O-C6).
- A write to a busy usage database from a hook or from the MCP server waits at most `HOOK_DB_BOUND` (`crates/zygo-usage/src/store.rs:72`) (HC-C6, O-C10).
- Provider names and prices never leave the server; nothing leaves the machine (HC-C7).
- The crates form no cycle: `zygo-core` depends on no zygo crate and gets no new dependency; `zygo-launch` does not depend on `zygo-mcp`; `zygo-usage` gets no new dependency (HC-C8, HC§6.1, HC§6.9).
- No module names a client; a module reads a fact of the client descriptor (HC-C9).
- A node that is not a row of the user changes no golden file, no expected value and no test function of the no-change set (HC§6.10, "The rule for a migration row"); a golden is written only with `ZYGO_BLESS=1` (HC§6.12).
- `Agent`, `ClientSpec`, `AgentAdapter`, `ADAPTERS`, `adapter_for`, `SHIMS` and `shim_for` keep their names and their signatures (HC§6.7).
- Each node: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures (HC§11, first paragraph).

## Coverage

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

## Author's calls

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

## Not done / doubts

- HC§11 item 21 says that the tests of `crates/zygo/tests/usage_doctor.rs` are not changed. HC§9 says that `USAGE` (`crates/zygo/src/cmd/usage.rs:17`) gets `[--modules]`. `usage_doctor.rs:507` pins the full usage text. The two cannot both hold. HC-13 changes that one literal. The other choice is to leave `USAGE` as it is.
- `features_ok` (`crates/zygo-config/src/profile.rs:160`) is private. Item 8 names it. The test of HC-6 goes through the public `validate` (`:64`); I did not confirm that `validate` can be called with a profile that holds only one `[features]` key.
- HC§6.2 gives no named constant for a module (as `Agent::DEFAULT` is for a client). Code outside `zygo_core::module` gets a `Module` from `Module::ALL`, from `owner`, or from `FromStr` with the id text. Ids are not scanned (HC-D14), so this passes the boundary check; the feature module planner can need a different form.
- I did not confirm that a new field of `ClientSpec` (`mcp_tool`) needs no entry in the conformance files or in a test that lists the descriptor fields; HC-8 has a premise for it.
- I did not confirm how the mail tools and the read-back writer find their config and database in a test (`Paths::from_env` at `crates/zygo-mcp/src/tools/results.rs:53`); HC-1 has a premise for it. If a kind needs the process environment, the 18 goldens are made in one test function.
- I did not confirm that P5-12 changes `crates/zygo-mcp/src/server.rs` or `crates/zygo/src/cmd/mcp.rs`; the edge `HC-11 → ?P5-12` also rests on HC-D19.
- The planner prefixes of the other parts are not known to me. The fragment names the other work by roadmap row; the node files use `(?FM)` for two names of the feature module spec (HC-13).
- `scripts/ci/scope.py` `conformance_reads` reads `docs/conformance/*.toml` at run time; I did not run it with a second exception list. HC-9 has a premise for it.
- Line numbers in HC§6.11 were checked on this branch: the eleven `compact` sites and the three registry sites are at the cited lines. A whole-value literal `"compact"` is also in `crates/zygo/src/cmd/status.rs:158` and `:228`, in `crates/zygo/src/cmd/statusline.rs:109-158`, in `crates/zygo/src/cmd/mod.rs:684-686`, in `crates/zygo/src/cmd/help.rs:128-151` and in `crates/zygo-hooks/src/prompt.rs:212-256`; each is in a `#[cfg(test)]` module, which the scanner does not flag. I did not run a scanner, so "exactly eleven" is from a text search only.
- No acceptance command was run: the nodes build nothing yet.
