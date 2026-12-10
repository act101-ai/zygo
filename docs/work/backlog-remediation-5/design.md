# Backlog remediation 5 design

## 1. Purpose and scope

This program fixes a third batch of defects from the global backlog `docs/backlog.md`. It is the first of a few remediation passes on the branch `backlog-remediation-5`, which starts at the merge of PR #416 (`3aa4e5f7`).

Source of scope, from the operator:

- 2026-12-09: "create a new branch from merged main where we'll do another few remediation passes".
- 2026-12-09: "yes, plan the first remediation pass", to the question "do I plan the first pass now, with about 25 🥟 from the backlog, as before?". The lead picked 16 items, 25 🥟 (D2).

The items are the open lines of backlog-remediation-3 and -4, plugin and config defects, test defects and doc defects. A source is cited by its line in `docs/backlog.md` at `3aa4e5f7` (for example `L154`) and its backlog tag. The evidence comes from read-only code checks of 2026-12-09 at `3aa4e5f7`.

## 2. Out of scope and closures

- **Closed as not a defect (D3).** L108 `[plugin-host:122]`: `run-PH2.sh`, `run-PH3.sh` and `run-PH4.sh` use `${TMPDIR:-/tmp}`. None of them starts an agent (they run `git`, `cargo` and `python3`), so the PS-3 rule of L170 (an agent reads each parent `CLAUDE.md` under HOME) does not apply. The delivery removes the line.
- **Closed as by design (D4).** L110 `[plugin-host:154]`: `the_plugins_built_on_1_0_0_load_unchanged` (`crates/zygo-plugin-host/tests/rights.rs:768-775`) fails with "run sh scripts/build-plugins.sh" when no build exists. `default_set_home` (`crates/zygo/tests/common/mod.rs:18-19`) fails the same way. CI builds the plugins first for the crate (`scripts/ci/scope.py:239`, `DEFAULT_SET_CRATES`). A skip would hide the coverage. The delivery removes the line.
- **Later passes.** These checked lines stay in the backlog for a later pass: L59 (17 lock sites), L68 (in-process git hygiene), L75, L86 (PA7), L92 (an `Off` fault kind), L126 (`run-until` bounds), L130, L171 (PP1 pattern, a live fixture), L180, L65, L71.
- **`zygo restore`.** It is the High line of `docs/backlog.md`, for a program of its own.
- Every other backlog line.

## 3. Items

Each item gives the source, the defect with its evidence, and a testable outcome. Each node contract cites its item.

### 3.1 F1 `verbs.log` rolls under a lock, on write, through one shared append helper

Sources: L154 `[backlog-remediation-4:E1]`, L155 `[backlog-remediation-4:E1]`, L159 `[backlog-remediation-4:review]`.

- `rotate_log` (`crates/zygo/src/cmd/plugin_verbs.rs:159-166`) runs `symlink_metadata`, then `rename`, with no lock. It runs at `:121`, after the store lock is dropped (`crates/zygo-launch/src/plugin_host.rs:119`). Two verbs that start together can both roll and lose `verbs.log.1`.
- The roll runs only when the plugins open. `zygo mcp` opens them once (`crates/zygo/src/cmd/mcp.rs:39`), and `FileLog` (`crates/zygo-plugin-host/src/session.rs:45-65`) never checks the size. A long `zygo mcp` run outside a session grows the file past 1 MiB.
- `FileLog` (`session.rs:47-65`) copies the open flags, the `is_file` check and the newline rule of `SessionDir::append_log` (`crates/zygo-core/src/session_dir.rs:120-135`).

**Outcome (D5).** One helper in `zygo-core`, `append_line`, appends a log line by the rules of `append_log`; `SessionDir::append_log` and `FileLog` both call it. Before a line is written, a `FileLog` whose file is over 1 MiB renames it to `<file>.1`. The size check and the rename run under an exclusive `zygo_core::file_lock::FileLock` on `<file>.lock`. A writer that cannot take the lock at once writes its line without the roll. `plugin_verbs.rs` keeps no roll of its own. A symlink at the log path is still refused.

### 3.2 F2 The scratch-session failure paths of a plugin verb are tested

Source: L118 `[phase11:3]`. Two tests cover the success path (`crates/zygo/tests/plugin_verbs.rs:338-373`). No test covers the failure branches of `open_with` (`crates/zygo/src/cmd/plugin_verbs.rs:110-118`): an empty set, and a failed `set.save` that prints "zygo plugins off".

**Outcome.** A test makes `set.save` fail outside a session. It asserts the printed message, and that no scratch folder stays under `<cache_dir>/plugin-calls/`.

### 3.3 F3 `zygo config check` refuses a repeated built-in subscription entry under `[serve]`

Source: L156 `[backlog-remediation-4:E7]`. `server_token` (`crates/zygo-config/src/check.rs:349-357`) calls `serve_faults`, which passes `|_| false` as the file test (`:367-369`); an entry equal to the built-in one passes (`:381-383`). `zygo config check` passes only the merged config (`crates/zygo/src/cmd/config.rs:334`). The server uses `serve_faults_in`, which reads the layer origins (`check.rs:373-375`; `crates/zygo-proxy/src/serve.rs:116`). The comment at `serve.rs:107-113` says the two must agree.

**Outcome (D6).** With a `[serve]` token, `zygo config check` refuses a config file that sets a subscription provider entry or route, also when it equals the built-in one, with the text and path of the server refusal (`subscription providers are local only`). The check and the server use the same origin test.

### 3.4 F4 A third-party plugin tool is counted under its own label

Source: L157 `[backlog-remediation-4:review]`. `ToolCalls::record` (`crates/zygo-mcp/src/server.rs:117`) takes `tool_row_module(tool).or(label)`. `tool_row_module` (`crates/zygo-core/src/module/mod.rs:554-556`) returns the `PLUGIN_TOOLS` row (`:541-550`: `compact`, `mail_send` and others) before the label. A third-party plugin tool named `compact` is counted under the first-party module.

**Outcome (D7).** The `PLUGIN_TOOLS` row applies only when the calling plugin is the first-party plugin that owns the tool. A third-party plugin tool named `compact` writes its `tool_calls` row under its plugin label. A first-party tool keeps its module.

### 3.5 F5 The repository-file warning lists `[plugin]`

Source: L90 `[plugin-host:12]`. The repository file keeps `[plugin]` (`crates/zygo-config/src/repo_file.rs:48`). The warning text (`crates/zygo-config/src/layers.rs:614`) lists `[guards], [navigation], [limits], [work]` only. Tests pin the text in `crates/zygo/tests/guard_hook.rs:494`, `crates/zygo-config/tests/mail_sync_config.rs:21`, `crates/zygo-config/tests/update_clients.rs:15` and `crates/zygo-config/tests/config_layers.rs`.

**Outcome.** The warning lists `[plugin]` with the other kept tables. Each pinned string changes with it.

### 3.6 F6 A tmux call cut by the hook budget names the limit it used

Source: L122 `[phase11:12]`. `MuxError::TimedOut` prints "tmux timed out after 2 s" (`plugins/zygo-workspace/src/mux/mod.rs:512`, `BOUND` at `:466`). The plugin cuts each call to the time left of the hook call (`plugins/zygo-workspace/src/mux/tmux.rs:73`, `:118`; `bound`, `plugins/zygo-workspace/src/mail/wake.rs:56-58`; budget 3500 ms, `:32`). So a call cut at 0.4 s still says 2 s. `plugins/zygo-workspace/src/admin.rs:347` compares a message with `MuxError::TimedOut.to_string()`.

**Outcome.** `TimedOut` carries the limit of the call. Its text names that limit. A call cut by a short budget names the short limit. The compare at `admin.rs:347` still matches a time-out. The crate copy `crates/zygo-workspace` has no budget cut; it keeps its text.

### 3.7 F7 The forget probe draws no `created` token

Source: L121 `[phase11:8]`. The forget probe is `Workspace::new(id)` (`plugins/zygo-workspace/src/admin.rs:884`; the same line is at `crates/zygo-workspace/src/admin.rs:885`). `Workspace::new` draws a random `created` token (`crates/zygo-workspace/src/state.rs:414`). The probe is never written, and no reader uses its `created`.

**Outcome.** In both copies, the forget probe has `created: None`. A unit test asserts it.

### 3.8 F8 A test keeps `EXTERNAL` equal to the marketplace head

Source: L124 `[phase11:14]`. `EXTERNAL` (`crates/zygo-config/src/pin_parse.rs:15`) is `["act-lite"]`, a hard-coded copy. The external entries are in `marketplace/marketplace.head.json`. `build.rs` includes `pin_parse.rs` by path, so the constant stays.

**Outcome.** A test in `crates/zygo-config/tests/pin.rs` reads `marketplace/marketplace.head.json` and asserts that `EXTERNAL` equals the names of its external entries that are default-on in `crates/zygo-config/data/marketplace.toml`.

### 3.9 F9 A repeated `--enable` of `zygo marketplace add` is refused

Source: L134 `[phase11:31]`. `parse_add` (`crates/zygo/src/cmd/marketplace.rs:55-79`) takes a comma list in one `--enable`. A second `--enable` overwrites the first with no error (`:65-70`).

**Outcome (D8).** A second `--enable` gives a usage error that names the comma form. `--enable a,b` works as now.

### 3.10 F10 The launcher uses the checked `wasm_path`

Source: L119 `[phase11:4]`. `wasm_path` (`crates/zygo-plugins/src/check.rs:1267`) is `pub(crate)`. It refuses `..`, `.` and backslashes. The launcher builds `format!("zygo/{wasm}")` without that check (`crates/zygo-launch/src/plugin_host.rs:159`).

**Outcome.** `wasm_path` is public, and the launcher calls it. A manifest `wasm` of `../x` is refused at copy time with the check's text.

### 3.11 F11 The hook tests of `cli_surface` and `slash_parity` prove the git ceiling

Sources: L146, L147 `[backlog-remediation-3:C2]`.

- `run_ws` (`crates/zygo/tests/cli_surface.rs:344-346`) and the call at `:581` use `common::scratch_home`, which sets no `GIT_CEILING_DIRECTORIES` and no `current_dir`. The child runs in `crates/zygo`, inside this repository.
- In `crates/zygo/tests/slash_parity.rs`, every arm home runs `git init` at its root (`:184-191`), so the ceiling at `:106` cannot change a result.

**Outcome.** Both `cli_surface` sites set the ceiling. `slash_parity` gets one arm whose home is not a repository and lies inside an outer repository; with the ceiling it gives the `NO_WORK` text (`:364`), and without it the test fails.

### 3.12 F12 The `leaderless` tests assert what `subagent_stop` does

Source: L140 `[crates/zygo-hooks/tests/bg_tasks.rs:461]`. `subagent_stop` removes the whole `bg/<agent>` folder (`crates/zygo-hooks/src/bg.rs:244`). The two `assert!(!p.exists())` lines (`crates/zygo-hooks/tests/bg_tasks.rs:453`, `:462`) test a file inside that folder, so they always pass.

**Outcome.** Each test asserts that the `bg/<agent>` folder is gone. The assertion fails when `bg.rs:244` is removed.

### 3.13 F13 The team status-line test sends a valid session request

Source: L83 `[phase6:46]`. The ignored test `crates/zygo-hooks/tests/statusline_team.rs:301` sends `"passthrough": false`. The route allows only `agent, agent_version, profile, mode, repo, work` (`crates/zygo-proxy/src/routes.rs:128`), and `mode` is required (`crates/zygo-proxy/src/session.rs:178`). The body has no `mode`.

**Outcome.** The test body has no `passthrough` and has `"mode": "key"`. A test in `crates/zygo-proxy/tests/` that is not ignored asserts that a body with `passthrough` gets 400 and a body with `mode` gets 200.

### 3.14 F14 The resume test gives the driver its session id without an event

Source: L158 `[backlog-remediation-4:review]`. The resume test sends `session.created` only so that the driver learns its `sessionID` (`crates/zygo/tests/workspace_session.rs:361`; the driver, `crates/zygo/tests/common/e2e.rs:622-629`). That event also activates the member and sends a prompt.

**Outcome.** The driver takes the session id from an environment value of the test. The resume test sends an empty event list and still passes.

### 3.15 F15 The unknown-model error names the `[1m]` order

Source: L82 `[phase6:23]`. `resolve.rs` strips `[1m]` only as a suffix of the whole name (`crates/zygo-proxy/src/resolve.rs:53`). `lead[1m]@anthropic` gives `zygo_unknown_model` with "unknown model name" (`:63`), which names no order.

**Outcome (D9).** When the name holds `[1m]` before the `@`, the error text names the accepted form `<model>@<provider>[1m]`. The error code stays `zygo_unknown_model`.

### 3.16 F16 Doc and comment defects

Sources and fixes, one line each:

- L148: delete the unused `use rusqlite::Transaction;` (`crates/zygo-usage/src/module_metrics.rs:6`). The module doc at `:2` is correct and stays.
- L149: `crates/zygo/tests/update_bounds.rs:2` names the `SERIAL` lock, not `--test-threads=1`.
- L150: rewrap the long doc line, now at `crates/zygo/src/cmd/verbs.rs:405`.
- L141: the Changes rows at `docs/specs/2026-12-07-zygo-marketplace-design.md:397` and `:398` have 3 cells each, as the header.
- L142 (D10): the doc of `reap` (`crates/zygo-hooks/src/bg.rs:454`) states that each leaderless record adds one `ps` run to the bound.
- L114: the `QIDS` comment of `scripts/check-premises.sh` (`:28-29`) gives the PQ2 result `pass`, and PQ2 leaves the `facts recorded` allowance (`:383`, `:412`).
- L132: `docs/live-checks.md:715` no longer calls `L.2n` a note or "the work of node EN-7".
- L136: the Rights cells of zygo-work and zygo-mail in PH§6.1 (`docs/specs/2026-12-03-plugin-host-design.md:105`, `:108`) list the rights of their `zygo/plugin.toml`, in the words of PH§6.6.

**Outcome.** Each fix is in place. `sh scripts/check-premises.sh` passes, and `zygo-usage` builds with no `unused_imports` warning.
