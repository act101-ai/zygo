# Backlog remediation 4 design

## 1. Purpose and scope

This program fixes a second batch of defects from the global backlog `docs/backlog.md`. It runs on the branch of backlog-remediation-3, before the release.

Source of scope, from the operator:

- 2026-12-09: "we've got time, let's do another round in the same branch before releasing. pick another ~25 🥟 off the backlog". The lead picked 13 items (D2).

The items are plugin-host defects, two refusals that are too weak, two refusal texts, and three test defects. A source line is cited by its backlog tag (for example `[plugin-host:36]`). The evidence comes from read-only code checks of 2026-12-09 at HEAD `ab0996d9`.

## 2. Out of scope and closures

- **Closed as by design (D3).** `[plugin-host:38]`: a verb outside a session loads no team layer. `local_merged` (`crates/zygo/src/cmd/plugin_verbs.rs:174-177`) states it: built-in, user and repository layers, no team layer (no network). The delivery removes the line.
- **Closed as deliberate (D4).** `[phase11:11]`: the host `cgroup` ignores its `proc` argument. Decision D8 of backlog-remediation-3 keeps it (review R5, `crates/zygo-plugin-host/src/imports/members.rs:218-220`). The delivery removes the line.
- **The other parts of `[phase5:218]`-`[phase5:222]`.** Only parts (4) `[phase5:221]` and (5) `[phase5:222]` are in scope. Part (1) `[phase5:218]` stays in the backlog. Parts (2) and (3) were closed by backlog-remediation-3.
- **The PH5 record.** §3.13 removes the cause of the 40 ms delay. The PH5 premise record is not measured again.
- **The core copy of the `plan_status` reason.** `crates/zygo-work/src/plan_report.rs:64` holds the same text as the plugin copy of §3.11. It is not changed here.
- **`zygo restore`.** It is the High line of `docs/backlog.md`, for a program of its own.
- Every other backlog line.

## 3. Items

Each item gives the source, the defect with its evidence, and a testable outcome. Each node contract cites its item.

### 3.1 E1 A plugin verb outside a session keeps its log lines

Source: PH-10 `[plugin-host:36]`. Outside a session, `open_with` (`crates/zygo/src/cmd/plugin_verbs.rs:105-121`) makes a scratch session folder `<cache_dir>/plugin-calls/<pid>-<nanos>` (`scratch_dir`, `:150-172`). `Scratch` removes it on drop (`:36-43`). The host writes its log lines to the session log of that folder (`SessionLog`, `crates/zygo-plugin-host/src/session.rs:34-41`, `SessionDir::append_log`, `crates/zygo-core/src/session_dir.rs:116-135`). So each log line of a verb run is lost.

The fault rows are not lost. `UsageFaults` writes them to the usage store at `paths.usage_db` (`session.rs:214-215`), with the scratch folder name as the session. The three-fault rule counts per session (plugin host design PH§6.5), so it counts per verb run. This stays (D5).

**Outcome (D5).** Outside a session, each log line of the plugin host goes to the file `<cache_dir>/plugin-calls/verbs.log`, with the rules of `append_log`. The file stays after the run. When the file is over 1 MiB at the start of a run, the run renames it to `verbs.log.1` first. The scratch folder is still removed at the end.

### 3.2 E2 Multi-line plugin hook text keeps its lines

Source: PH-11 `[plugin-host:40]`. A plugin hook reply passes `contract_keys`, which sends each string through `scrub` (`crates/zygo-plugin-host/src/hook_reply.rs:11-13`, `:25-32`). `scrub` calls `esc` (`crates/zygo-core/src/text.rs:4-20`), which escapes `\n` and `\t`. The plain text of the member `message` event also passes `esc` (`crates/zygo/src/cmd/hook.rs:170-171`). So a multi-line `additionalContext` becomes one line. `esc_lines` (`text.rs:22-34`) keeps `\n` and `\t` and escapes every other control character.

**Outcome (D6).** Each string of a plugin hook reply, and the plain `message` text, passes `esc_lines`. A reply `additionalContext` of two lines gives two lines in the hook output. `\r`, ESC and the bidi characters stay escaped.

### 3.3 E3 Step 2 records a change only when dedup changed the text

Source: PH-20 `[plugin-host:73]`. In `run_with` (`crates/zygo-results/src/shape/mod.rs:71-79`), any `dedup` reply sets the text, pushes `Step::RepeatedLinesCounted` and sets `Shaper::Dedup`. A reply equal to its input changes nothing, but the step and the shaper are recorded. `Shaped.steps` holds only "the steps that changed the text" (`:33`).

**Outcome.** A `dedup` reply equal to the text it got adds no step and does not set the shaper. A reply that differs gives the step and `Shaper::Dedup`, as now.

### 3.4 E4 The `w18_74` crash note reaches the OpenCode member

Sources: Floor part (5) `[phase5:222]`, Live `[phase5:62]`. `w18_74_an_opencode_member_commits_at_load_and_gets_the_note` (`crates/zygo/tests/workspace_session.rs:330-364`) fails at `:362`: no `CRASH` note in `system`. It fails alone too, so load is not the cause.

The code read finds a likely cause in the test driver. The driver's `session.context` event has no `sessionID` (`NODE_DRIVER`, `crates/zygo/tests/common/e2e.rs:626-628`). The plugin passes `event.sessionID` to `zygo hook session-start` (`crates/zygo-launch/src/client/opencode/opencode-plugin.js:291-299`). OpenCode shows the note only to the agent session that its inputs are bound to (`crates/zygo-hooks/src/workspace.rs:1096-1103`). The note is bound to `ses_e2a`, so a call with no session id gets no note. The real OpenCode context event has `sessionID` (`crates/zygo-launch/tests/opencode.rs:1322-1323`, from the fixture).

**Outcome.** The cause is found and fixed where it is: in the test driver, or in the production code. `w18_74` passes with `--include-ignored` (D7). When the cause is in production code, a fast test at the seam of the cause fails before the fix and passes after it.

### 3.5 E5 `zygo ws forget` stops when the state read under `lock` fails

Source: EN-7 review 2 L2 `[phase5:29]`. `forget_run` reads the state under `op.lock` (`crates/zygo-workspace/src/admin.rs:707-717`). `remove` reads it again under `lock` (`:921-928`). That second read uses `if let Ok(Some(ws))`, so an error is ignored and the rename (`:931`) follows. A newer zygo that joins between the two reads can write a `Newer` state. The forget then moves that state and its mail to the tombstone and deletes them. The test hook `forget_before_state` (`:929`; tests `crates/zygo-workspace/tests/admin.rs:1075-1104`) fires after the second read. The `before_rename` callback (`admin.rs:728`) runs before it.

**Outcome (D8).** When the read under `lock` gives `Newer`, the forget refuses with the line of a newer state. When it gives another error and the read under `op.lock` was readable, the forget refuses with `zygo: cannot forget <label>: <error>`. In both cases nothing is deleted. When the read under `op.lock` was already not readable, the forget goes on as now.

### 3.6 E6 The approval prompt uses `approval_text`

Source: PH-5 `[plugin-host:30]`. `approve_one` (`crates/zygo/src/cmd/plugins.rs:207`) builds the listing with `report.render().trim_end()`. `approve::approval_text` (`crates/zygo-plugins/src/approve.rs:43-45`) is the text of the approval step, and its test is `crates/zygo-plugins/tests/zygo_part.rs:255-260`. Today the two texts are equal, so the output does not change. A later change to `approval_text` would not reach the prompt.

**Outcome.** `approve_one` gets the listing from `approve::approval_text`. A test shows that the prompt holds each line of `approval_text` of the stored copy.

### 3.7 E7 A server refuses a repeated built-in subscription entry

Source: AP-12 `[phase6:63]`. `serve_faults` (`crates/zygo-config/src/check.rs:367-376`) skips a subscription provider entry that equals the built-in one, and a route that the built-in model holds (`:377-384`). It reads only the merged `Config`, which has no layer origin. So a config file that repeats `[provider.claude] kind = "claude"` is not refused. The server then drops the entry (`without_subscriptions`, `crates/zygo-proxy/src/serve.rs:122-133`). The merge keeps an origin for each provider table and each route (`Merged::source_of`, `crates/zygo-config/src/layers.rs:807-813`; the route key `model.<id>.route.<provider>`, `layers.rs:202-214`). The server check is `checked` (`serve.rs:113-120`).

**Outcome (D9).** A subscription provider entry or route that a config file sets is a serve fault, also when it equals the built-in one. The fault has the path `provider.<name>` or `model[i].route[j].provider` and the text `SUBSCRIPTION_LOCAL_ONLY`. A config with no such file entry gives no fault, as now.

### 3.8 E8 A call of a plugin tool with no registry row gets a `tool_calls` row

Source: PH-9 `[plugin-host:44]`. `ToolCalls::record` (`crates/zygo-mcp/src/server.rs:111-126`) writes no row when `tool_row_module` gives `None` (`:115`). `tool_row_module` (`crates/zygo-core/src/module/mod.rs:552-556`) knows only the registry and `PLUGIN_TOOLS`. The MCP server lists each plugin tool with its plugin label (`crates/zygo-mcp/src/tools/plugin.rs:80-98`). So a call of a tool of another plugin is not counted, with no message.

**Outcome (D10).** A call of a listed plugin tool that has no registry row writes a `tool_calls` row. Its `module` is the plugin label `<marketplace>:<name>`. A call of a registry tool writes the row it writes now.

### 3.9 E9 `--standalone` with any off value is refused

Source: OP-2 `[phase11:21]`. `refusal` (`crates/zygo-launch/src/client/opencode/mod.rs:670-678`) refuses only `--no-standalone`, `--standalone=false` and `--standalone false`, the three forms that OC-PARSE P11 measured. `--standalone=0` and other values pass, and OpenCode may then use the shared service.

**Outcome (D11).** Before `--`, `--standalone=<value>` is refused for each value that is not `true`. `--no-standalone` and `--standalone false` stay refused. `--standalone` and `--standalone=true` are accepted.

### 3.10 E10 The status-line `program` reason names the path form

Source: backlog-remediation-2 `[crates/zygo-core/src/statusline.rs:47]`. `BAD_PROGRAM` (`crates/zygo-core/src/statusline.rs:47`) says "expected a program name" and gives only the name rule. `check_program` (`:339-345`) also accepts the path form `docs/<dir>/<program>[/graph.md]`.

**Outcome (D12).** The `BAD_PROGRAM` reason names both forms: a program name and the path `docs/<dir>/<program>[/graph.md]`.

### 3.11 E11 The `plan_status` program refusal names the path form

Source: backlog-remediation-2 `[plugins/zygo-work/src/plan_report.rs:36]`. The plugin `BAD_PROGRAM` (`plugins/zygo-work/src/plan_report.rs:36`) states only the bare-name rule. `program_value` (`:46-69`) also accepts the path form, and `store` refuses with that text (`:121-125`).

**Outcome (D12).** The refusal of `plan_status` names both forms: a program name and the path `docs/<dir>/<program>[/graph.md]`.

### 3.12 E12 `shaping_latency` measures only where its budget applies

Source: Floor part (4) `[phase5:221]`. The target `crates/zygo-hooks/tests/shaping_latency.rs` measures the O§8.5 budget (`docs/specs/2026-11-24-output-shaping-design.md` §8.5). O§8.5 sets the budget for a release build and runs each case 200 times (`RUNS`, `shaping_latency.rs:22`). The target header states the release run (`:1`). Each test is ignored, and CI does not run ignored tests (`.github/workflows/ci.yml:145`). The floor ran it in a debug build: the p95 limits failed, and `shaping_steps_on_4_mib_p95_within_100_ms` took 892 s.

The 10 s limit and O§8.5 conflict. About 20 cases (`fixtures/shaping/`) run 200 times each. At the 100 ms budget of 4 MiB, one case can take 20 s.

**Outcome (D13).** In a debug build, each budget test measures nothing and gives one stderr line that names the release command. In a release build, the budget of O§8.5 applies unchanged, with 200 runs for each case. The target is exempt from the 10 s per-test limit (D13). When the operator replaces D13, the replacing row sets the run count or the test split, and this outcome changes under `## Changes`.

### 3.13 E13 The premise mock upstream sends with no Nagle delay

Source: PH-19 `[plugin-host:71]`. `Handler` (`scripts/premises/mock_upstream.py:220-231`) writes the head and the body in separate writes on a kept-alive connection. No accepted socket sets `TCP_NODELAY`. So each request after the first on a connection waits about 40 ms for a delayed ACK.

**Outcome.** Each accepted connection has `TCP_NODELAY`. A test in `scripts/premises/mock_upstream_test.py` shows that the second request on one connection does not wait for the delayed ACK.
