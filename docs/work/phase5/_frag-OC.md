# Fragment OC — OpenCode 2 (roadmap rows P5-33 to P5-38)

Authority: `docs/specs/2026-11-30-opencode-2-design.md` (`V§n`, `V-Dn`, `PVn`). Row P5-33 is done on `main` (commit `222f2218`, "premises: OpenCode 2.x premise run (P5-33)"): it has no node. The premises PV1 to PV8 and the three probes of V§11 are not yet in the premise script; node OC-1 runs them.

## Rows

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|
| OC-1 | OpenCode 2 premise run: PV1 to PV8 and the three probes of V§11, recorded in `fixtures/opencode-v2/result.json` | — | TODO | implementation | P5-34, P5-35, P5-37 |
| OC-2 | Native inline config (`providers`, `policies`, `agents`, `mcp.servers`, `commands`) and the edit deny rule | OC-1 | TODO | implementation | P5-37 |
| OC-3 | Preflight for OpenCode 2: the files, each rule in the two shapes, the provider disable | OC-2 | TODO | judgment | P5-37 |
| OC-4 | Session folder by path: no `OPENCODE_CONFIG_DIR`, inline `plugins` and `skills`, the §15 plugin file | OC-3 | TODO | implementation | P5-34 |
| OC-5 | V2 plugin, part 1: form, the call to zygo, session kind, tool hooks with the lead rule, session text, compaction | OC-4 | TODO | judgment | P5-35 |
| OC-6 | V2 plugin, part 2: the workspace member (main session, turn set, hold, signals, tool events, mail line) | OC-5 | TODO | judgment | P5-35 |
| OC-7 | The one command path rule, `--standalone`, and the launch refusals | OC-6 | TODO | judgment | P5-34 |
| OC-8 | OpenCode 2 command line: flag tables, the TUI pick, `--yolo`, resume, `events_off` | OC-7 | TODO | implementation | P5-36 |
| OC-9 | Minimum version 2.4.3: `refuse_below`, the end of the 2.x refusal, the doctor line | OC-8 | TODO | implementation | P5-38 |
| OC-10 | OpenCode 2 evidence: fixtures and scripts renamed, grades again, `docs/premises.md` rows again | OC-9 | TODO | implementation | P5-38 |
| OC-11 | Live run of `zygo opencode` on OpenCode 2.4.3 or later, with its record | OC-10 | TODO | implementation | P5-38 |

The chain is linear because each node from OC-2 to OC-10 changes `crates/zygo-launch/tests/opencode.rs` or `crates/zygo-launch/src/client/opencode/mod.rs` or `crates/zygo-core/src/client/opencode.rs` (see "Shared files"). The order follows V§6.6 (P5-37 before P5-34) and V-C6 (P5-38 last). The plugin (P5-35) is before the command line nodes so that the rows P5-9 and P5-16 of the other planners can start early.

For the other planners: a row that depends on `?P5-35` depends on OC-6 (the whole plugin) or on OC-5 (the wiring file and the tool hooks only). A row that depends on `?P5-33` has no open dependency. A row that needs a working `zygo opencode` on the branch depends on OC-9 (V§6.6: between OC-2 and OC-9 OpenCode works with neither version on `phase-5`).

## Cross-prefix needs

None. No OC node consumes a name of another prefix. The lead rule that OC-5 calls (`zygo hook role-guard`, `crates/zygo/src/cmd/hook.rs:27`; `ClientSpec.lead_quick_edit`, `crates/zygo-core/src/client/mod.rs:239`) is on `main` (P5-39, pull request #318).

Names that other prefixes can consume from OC:

| Name | Signature | Node | Likely consumer |
|---|---|---|---|
| `opencode-plugin.js` wiring table | `export default Plugin.define({ id: "zygo", async setup(ctx) })`; hook point → `zygo hook` names, as OC-5 and OC-6 **Produces** give them | OC-5, OC-6 | P5-16 (hook registry), P5-9 |
| `run` | `run(name: string, payload: object, extra?: string[]) -> Promise<string>` (JavaScript, in the plugin) | OC-5 | P5-16 |
| `ws` | `ws(event: string, payload: object) -> Promise<string>` (JavaScript, in the plugin) | OC-6 | P5-16 |
| `v2_run` | `v2_run(fx: &Fx, script: &str, env: &[(&str, &str)]) -> NodeRun` (test driver in `crates/zygo-launch/tests/opencode.rs`) | OC-5 | each node that tests a plugin change |
| `ClientSpec.status_line` | `bool`, stays `false` for OpenCode; OC adds no status surface (V§3) | OC-5 | P5-9 |
| `PLUGIN_FILE` | `&str` = `"plugins/zygo/index.js"` in the session folder `<zygo session dir>/opencode/` | OC-4 | P5-16 |
| `refuse_below` | `ClientSpec.refuse_below: Option<&'static str>` | OC-9 | P5-32, each node that adds a descriptor |

## Shared files

Changed by two or more OC nodes (each pair has a dependency path: the chain is linear):

- `crates/zygo-launch/src/client/opencode/mod.rs`: OC-2, OC-3, OC-4, OC-7, OC-8, OC-10
- `crates/zygo-core/src/client/opencode.rs`: OC-4, OC-5, OC-7, OC-8, OC-9, OC-10
- `crates/zygo-launch/src/client/opencode/opencode-plugin.js`: OC-5, OC-6
- `crates/zygo-launch/tests/opencode.rs`: OC-2 to OC-8, OC-10
- `crates/zygo-launch/tests/premise.rs`: OC-1, OC-2, OC-3, OC-5, OC-6, OC-7, OC-10, OC-11
- `crates/zygo-launch/tests/stub_launch.rs`: OC-2, OC-4, OC-7, OC-8, OC-9
- `crates/zygo-core/tests/client.rs`, `client_args.rs`: OC-4, OC-5, OC-7, OC-8, OC-9
- `fixtures/opencode-v2/` (OC-1; renamed by OC-10), `scripts/premises/run-opencode-v2.sh` (OC-1, OC-10), `scripts/premises/live-opencode.sh` (OC-10, OC-11)
- `docs/specs/2026-11-18-zygo-design.md`: OC-2, OC-3, OC-4, OC-5, OC-7, OC-8, OC-10
- `docs/specs/2026-11-20-workspaces-design.md`: OC-5, OC-6, OC-8
- `docs/specs/2026-11-25-client-model-design.md`: OC-4, OC-5, OC-9
- `docs/conformance/opencode.toml`, `docs/conformance.md`, `docs/conformance.json`, `docs/premises.md`: OC-9, OC-10 (and each node that changes the name of an evidence test, V§6.6; see "Not done / doubts")

Files that another prefix probably also changes:

- `crates/zygo-core/src/client/mod.rs` (`ClientSpec` fields: OC-8 `session_args_after`, OC-9 `refuse_below`) and `crates/zygo-core/src/client/claude_code.rs`
- `crates/zygo-launch/src/client/opencode/opencode-plugin.js` and `crates/zygo-launch/src/client/opencode/mod.rs` (P5-16 hook registry, P5-9 status surface, P5-40 enlistment)
- `crates/zygo-launch/src/launcher.rs` (OC-8, OC-9), `crates/zygo/src/cmd/doctor.rs` (OC-9), `crates/zygo-workspace/src/args.rs` (OC-8)
- `docs/specs/2026-11-18-zygo-design.md` and the other base specs; `docs/premises.md`; `docs/conformance/opencode.toml`, `docs/conformance.md`, `docs/conformance.json`
- `scripts/check-premises.sh`, `scripts/ci/scope.py`, `scripts/premises/run-all.sh`, `CLAUDE.md` (OC-10)
- `crates/zygo-hooks/tests/session_text.rs`, `subagent_text.rs`, `shaping_*.rs`, `workspace.rs` (OC-5, OC-6, OC-10)

## Review focus

- A directory argument as the first token (`zygo opencode ./proj`) is a TUI launch, not a subcommand; one rule for `--standalone`, the refusals, `--auto`, the pick and the session tokens. OC-7 (rule), OC-8 (users); V§6.1.2.
- `--server=<v>` and `--service` after a subcommand, and before `--` only; a token after `--` is not a flag. OC-7; V§6.1.3.
- The session token is in no argument and no environment row, also in the native `providers.zygo.settings.apiKey` form. OC-2, OC-4; V-C3.
- A user's own `OPENCODE_CONFIG_DIR` reaches the child without change, and zygo writes no file in it. OC-4; V§6.1.4, V-C2.
- Each preflight rule in the two shapes; the key in the line is the key as the file has it; an allow list without `zygo` gets one result in its two forms. OC-3; V§6.2.3.
- The built-in agent of `main_role` gets no `edit` rule and no `allow` rule when quick edit is on. OC-2; V§6.2.2, L§6.9 input 1.
- `execute.after` gives a string for each tool and each `status` (`shell`, an MCP tool, `subagent`, a result with no text), else `normalize` gives no `tool_name`. OC-5; V§6.4.2.
- A `subagent` call that `guard` refuses does not enter `pending`; a call with `status` `error` leaves it; a K3 kind ends after 10 s. OC-5; V§6.4.3, item 16a.
- `role-guard` runs for a top session only, before `guard`, and not with an empty `ZYGO_MAIN_ROLE`; a top session first seen while `pending` is not empty is a child for at most 10 s. OC-5; V§6.4.5, V§6.4.3.
- A child that ends while its parent's turn runs, and a child that ends after its parent: the member stays busy (the hold). OC-6; V§6.4.4.
- A zygo that is absent, fails or does not return: the plugin's 10 s timer, and the member chain keeps its order. OC-5, OC-6; V§6.4.2.
- The mail line: one `ctx.session.synthetic` call, then `message-seen`; no call for a child session or for a session that is not a member. OC-6; V§6.4.8.
- A TUI model pick sets `model` and `agents.<default_agent>.model`; `run` and `mini` keep the tokens. OC-8; V§6.3.2.
- A flag of the help files that is not in the table is removed from saved arguments. OC-8; V§6.3.1, W-C7.
- OpenCode `1.19.6` is refused before any session file; `2.0.0` to `2.4.2` and an unknown version start. OC-9; V§6.5.
- A premise entry with `result` `not-run`: each later node builds the default branch and its test agrees with the entry. OC-1 and each consumer; V§11.

## Global constraints

- No test runs a real `opencode`; only `scripts/premises/run-opencode-v2.sh` (after OC-10: `run-opencode.sh`) runs it, isolated. V-C1.
- zygo writes no file of the user's own OpenCode config. V-C2.
- The session token is in no argument and no environment row. V-C3.
- A client name literal stays inside the three client folders. V-C4 (K§6.1.4).
- zygo starts no process that outlives the launch. V-C5.
- Each node is delivered into `phase-5`; the refusal of OpenCode 2.0 and later stays until OC-9; `phase-5` does not go to `main` between OC-2 and OC-9. V-C6, V§6.6.
- A node that changes the name of a test that `docs/conformance/opencode.toml` names as evidence, or removes it, changes the evidence line in the same pull request; grades and `version` change only in OC-9 and OC-10. V§6.6.
- A node that writes a test again reads `fixtures/opencode-v2/`; the 1.x fixtures stay until OC-10. V§6.6.
- `cargo test --workspace --locked --no-fail-fast`, `cargo fmt --all --check` and `sh scripts/check-premises.sh` have zero failures after each node. V§13.
- Each base-spec change of V§12 is made in the pull request of the node that builds it. V§12.
- Not built: OpenCode 1.x support, a status line for OpenCode, a subagent identity in the proxy, the `compact` tool for OpenCode, Code Mode for zygo tools. V§3.

## Coverage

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

## Author's calls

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

## Not done / doubts

- The test file lists in **Files** come from V§9 and from a text search for the client name; I did not open each test to confirm that it pins 1.x behaviour. A node can find that one listed test file needs no change, or that one more does (for example `crates/zygo-launch/tests/serve_client.rs`, `crates/zygo/tests/workspace_*.rs`).
- V§6.6 lets each node change an evidence line of `docs/conformance/opencode.toml`. The file is in **Files** of OC-9 and OC-10 only. The chain is linear, so no overlap rule breaks, but the integrator can add the file (and `docs/conformance.md`, `docs/conformance.json`) to OC-2 to OC-8.
- `scripts/ci/scope.py` names `fixtures/opencode` as an input (lines 128, 175). I did not confirm that the match covers `fixtures/opencode-v2`; OC-1 has the file in **Files** for that case.
- The quick-edit state of a launch: `lead_quick_edit()` exists on the view (`crates/zygo-hooks/src/session_text.rs:38`); I did not confirm how `LaunchCtx` reaches it. OC-2 tests the "on" state through `main_edit_denied(ctx, quick_edit)`, because the descriptor field becomes `true` only in OC-5.
- Whether the executor's machine has OpenCode 2.4.3, `node` and an upstream credential is not known. OC-1 and OC-11 have a `not-run` outcome; the plugin tests of OC-5 and OC-6 need `node` (as the 1.x plugin tests do today).
- V§11 "How a premise is verified" says that a person runs the script. The contracts make the executor run it, with the `not-run` default.
- The launcher brief asked for a P5-33 node. The row is done; its **Premises** content (each V§11 outcome and the "no binary or no network" default) is in OC-1.
- P5-41 (lead edit reset) says "OpenCode has no prompt hook". The V2 plugin of OC-6 registers `ctx.session.hook("prompt")`. No OC node builds the reset for OpenCode; the owner of P5-41 can read OC-6 **Produces**.
