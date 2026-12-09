# Backlog remediation 3 design

## 1. Intent

This program fixes a batch of defects from the global backlog `docs/backlog.md`. It fixes behaviour that users see first, then plugin-host faults and cleanups, then tests that are wrong or fail under load.

Sources of scope, all from the operator:

- 2026-12-09: "review the backlog and pick ~25 🥟 to remediate". The proposal: 16 items.
- 2026-12-09: "let's discuss check premises - that's a unique test that we can have an exception for." The premise-script test leaves the batch (D3).
- 2026-12-09: "yes. also record the decision in the ledger and close the row. set approved."

A source line is cited by its backlog tag (for example `[phase5:135]`), or by its first words when it has no tag. The evidence comes from read-only code checks of 2026-12-09 at HEAD `aec19413`.

## 2. Non-goals

- **Closed before this program (D4).** The code already fixes these lines. The delivery removes them from `docs/backlog.md`:
  - UP-8 review L3 `[phase5:174]`: `crates/zygo-core/src/update_state.rs:93-101` opens with `O_NONBLOCK` and refuses a file that is not regular. A FIFO does not block.
  - review fix `module_metrics.rs` (`metric_rows`): it reads the names through `name_at` (`crates/zygo-usage/src/module_metrics.rs:108-127`), which maps a non-UTF-8 value to `""`.
  - review fix `query.rs` `tool_call_stats_in`: `name_at` (`crates/zygo-usage/src/query.rs:221-230`) merges the non-UTF-8 names into one row.
- **The premise-script test.** `scripts/test-check-premises.sh` is exempt from the 10 s per-test limit (D3). The line `[plugin-host:120]` was removed in the plan commit, and `CLAUDE.md` records the exemption.
- **Scope cuts (D8).**
  - HC-12 review L2 (`PRAGMA query_only` in `module_report`) is not added. Production opens the store read-only (`crates/zygo-usage/src/store.rs:302-309`, used at `crates/zygo/src/cmd/usage.rs:189`), so SQLite refuses a write already. The backlog line `[phase5:160]` stays for its other parts.
  - The host `cgroup` keeps ignoring its `proc` argument: a code comment marks it as deliberate (`crates/zygo-plugin-host/src/imports/members.rs:218-220`, review R5).
  - Floor part (1) of `[phase5:218]` (`serve_cli`) stays in the backlog: the tests are ignored for team-server timeouts, not for the git line.
- **`zygo restore`.** It is the High line of `docs/backlog.md`, for a program of its own.
- Every other backlog line.

## 3. Tasks

Each task gives the defect, its evidence and the outcome. Each node contract cites its task.

### 3.1 A1 Session verbs change nothing when the user-config save fails

Source: SL-7 review L4 `[phase5:135]`. `set_session` (`crates/zygo/src/cmd/verbs.rs:385`) saves the session overrides (`:415`), sends the PATCH to the proxy (`:418`), then saves the user config (`:439`). A user config that loads but cannot take the key gives exit 1 with the session already changed. The verbs `results`, `redaction`, `units`, `statusline` and `guards` call it. The test `user_config_failure_after_the_session_change` (`verbs.rs:776`) pins the old order.

**Outcome.** With `--save`, the user config is saved first. When that save fails, the verb exits 1 and the session overrides, the proxy state and the mirror do not change.

### 3.2 A2 The status line reads `view.json` one time

Source: SL-3 review L5 `[phase5:108]`. `collect` reads the view (`crates/zygo-hooks/src/statusline/data.rs:891`), and `statusline_hud` reads it again for the settings (`crates/zygo/src/cmd/hook.rs:96`). A view change between the reads mixes two versions.

**Outcome.** One status-line run reads `view.json` one time. The settings and the data come from the same view. `HudData` (`crates/zygo-hooks/src/statusline/render.rs:55`) carries the loaded view.

### 3.3 A3 Style names and quoted frontmatter keys

Sources: PS-2 review L4 `[phase5:166]`, PS-2 review L5 `[phase5:167]`.

- The `plugins list` row (`crates/zygo-plugins/src/select.rs:465-469`) escapes a style name with `esc` only. A name that holds ` · source: x` or ` (forced, not delivered)` adds a false field or mark to the row.
- `frontmatter` (`crates/zygo-plugins/src/check.rs:675`) keeps the quotes of a key, so `"name": Fancy` is not found by `style.rs:69`. A value loses its quotes already (`check.rs:669-674`).

**Outcome.** The frontmatter parser removes one pair of matching quotes around a key. The plugin check refuses a style name that holds `·`, `(`, `)` or a control character, with the error of any other bad style file (D5).

### 3.4 A4 A stop after the approval answer writes nothing

Source: PS-4 review L1 `[phase5:204]`. In `approve_one` (`crates/zygo/src/cmd/plugins.rs:197-251`), the one stop check is at `:227`, before the lock wait (`:233`). The writes (`approve_source_in` `:247`, `approve_in` `:251`) follow with no check. The only caller, `approval_term` (`:269`, `:287`), passes `|| false`, so the real stop (`AnswerIo.stop`, `:296-310`) never reaches `approve_one`.

**Outcome.** `approval_term` passes the real stop. `approve_one` checks it after the lock is taken and before the first write. A stop in that window writes no row and gives `Declined`.

### 3.5 A5 A failed Codex answer reaches a non-streaming client as an upstream error

Source: review (low) `codex.rs:463-471` `[phase6:72]`, and backlog-remediation-2 `[crates/zygo-proxy/tests/responses_forward.rs:943]`. `terminal` (`crates/zygo-proxy/src/kind/codex.rs:643-650`) takes only `response.completed` and `response.incomplete`. A `response.failed` end gives `zygo_upstream_bad_response`, "upstream response could not be translated" (`crates/zygo-proxy/src/forward.rs:210-212`, `:1357`). That text is wrong for this case.

**Outcome (D6).** A `response.failed` end gives a 502 with the code `zygo_upstream_failed` and the upstream error message, when the event has one. A `response.completed` with an empty `output` stays a 200 with an empty answer: it is a valid upstream answer. A test drives a non-streaming request to a `codex` provider through the proxy.

### 3.6 A6 Codex refresh cleanup

Sources: AP-14 `[phase6:49]`, AP-14 `[phase6:51]`, AP-17 `[phase6:67]`.

- `Missing::RefreshFailed` (`crates/zygo-proxy/src/kind/mod.rs:106`) is never built. Its arm in `crates/zygo-proxy/src/provider.rs:140` is dead.
- The public `codex::refresh` (`kind/codex.rs:278`, `:295-307`) builds its own runtime and calls `block_on`, so a caller inside a runtime panics. Its one caller is the sync `zygo auth` status (`crates/zygo/src/cmd/auth.rs:952`).
- The stamp `last_refresh` takes the injected `now` (`codex.rs:397-399`). The test `crates/zygo-proxy/tests/codex_refresh.rs:327-330` asserts the injected time.

**Outcome.** The dead variant and its arm are gone. `refresh` called inside a Tokio runtime returns an error and does not panic. `last_refresh` holds the wall-clock time; the injected `now` still decides whether a renewal is due.

### 3.7 A7 An inherited provider `kind` keeps its origin

Source: backlog-remediation-2 `[crates/zygo-config/src/layers.rs:267]`. A kind-less upper `[provider.<name>]` table copies the lower `kind` (`layers.rs:270-272`), then the whole entry is recorded at the upper layer (`:277`). `record` (`:230-239`) drops the origins below it and adds team leaves to `team_keys` (`:238`). `config show` (`source_of`, `:796-799`) then labels the team's fields `# user`.

**Outcome.** After the merge, the inherited `kind` keeps the origin of the layer that set it. A team `kind` stays a team key, and a user `kind` does not become one.

### 3.8 A8 `zygo auth` list and argument order

Sources: review (2026-12-07) `auth.rs:162-165`, AP-5 `[phase6:20]`, fix3 `[plugin-host:160]`. All in `crates/zygo/src/cmd/auth.rs`.

- A provider named `server` prints a line that starts with `server`, and the team-token line (`SERVER`, `:182`; printed at `:163`) prints a second one.
- `run()` (`:104-118`) calls `keys::default_store` (`crates/zygo-config/src/keys.rs:325`, an OS key-store probe) before `run_in` parses the arguments (`:136-146`).
- `codex_list` (`:925-929`) prints the link path of a linked account folder. The Claude list prints the link target (`claude_folder`, `:767-775`, `:798-803`).

**Outcome.** The team-token line starts with `server token` (D7). A bad argument or `--help` is answered before any key-store probe. `codex_list` prints the target of a linked folder, as the Claude list does.

### 3.9 A9 SessionStart resolves the checkout one time

Source: quota-hud `[quota-hud:8]`. `crates/zygo-hooks/src/session_start.rs` resolves the checkout in `lead_edit_at_start` (`checkout_count`, `:55`, on compact or clear), in `with_live_work_item` (`repo::checkout`, `:93`) and in `resolve_unit` (`crates/zygo-work/src/current.rs:101`). Each resolution has its own 2 s bound (`crates/zygo-config/src/repo_file.rs:49`), so a SessionStart can wait about 6 s.

**Outcome.** A SessionStart resolves the checkout one time, under one 2 s bound, and passes the result to the three users. The hook output does not change.

### 3.10 A10 The plugin slice check matches the core rule

Source: phase11 `[phase11:9]`. The plugin `in_slice` (`plugins/zygo-workspace/src/up.rs:1403-1411`) accepts the slice part at any depth. The core uses `slice_below_user_manager` (`crates/zygo-workspace/src/up.rs:1437`), which needs a `user@<digits>.service` part first. `cgroup_ok` (plugin `up.rs:1439`) uses it to accept a live tmux server. The plugin cannot depend on the core crate (wasm32-wasip2 target), so the rule is copied.

**Outcome.** The plugin accepts a slice only below a `user@<digits>.service` part, as the core does.

### 3.11 B1 Instance creation does not count against the call limit

Sources: phase11 `[phase11:20]`, PH-24 `[plugin-host:114]`. In `invoke` (`crates/zygo-plugin-host/src/host.rs:465-484`), `end` (`:469`) and the epoch deadline (`:478`) are set before `instantiate` (`:479-480`). For a hot point (50 ms, `crates/zygo-plugin-host/src/point.rs:41-50`), creating the instance uses the budget. This is the likely cause of the PH-24 flaky hook tests.

**Outcome.** Instance creation runs under its own 2 s bound. The call limit and `end` start after the instance exists. A start function that loops still traps.

### 3.12 B2 `probe.cgroup` refuses a file over 64 KiB

Source: phase11 `[phase11:10]`. `cgroup_in` (`crates/zygo-plugin-host/src/imports/members.rs:227`, `:243`) truncates at `CGROUP_MAX` silently. The core reads `CGROUP_MAX + 1` and refuses (`crates/zygo-workspace/src/up.rs:1427-1429`). The import returns `option<string>` (`crates/zygo-plugin-host/wit/host.wit:226-228`); the WIT does not change.

**Outcome.** A cgroup file over 64 KiB gives `none`, as an unreadable file does.

### 3.13 B3 Usage and MCP cleanup

Sources: HC-11 `[phase5:153]`, HC-12 R4 `[phase5:158]`.

- `zygo_mcp::serve_stdio` (`crates/zygo-mcp/src/server.rs:136`, re-exported at `crates/zygo-mcp/src/lib.rs:5`) has no caller. No plan names it.
- `kept_out` and `spend_avoided` (`crates/zygo-usage/src/module_metrics.rs:46`, `:52`) each run `savings_in` (`crates/zygo-usage/src/savings.rs:198`).

**Outcome.** `serve_stdio` is removed. `module_report` runs `savings_in` one time per report and gives the same rows.

### 3.14 C1 The update bound tests run in their own target

Source: Floor (ignored, host load) `[phase5:224]`. In `crates/zygo/tests/update.rs`, `an_unreachable_server_is_silent_and_bounded` (`:730`), `ws_run_with_a_stalled_server_starts_the_member_at_the_bound` (`:1377`) and `ws_run_other_answers_start_the_member` (`:1401`) are ignored for timing. They fail when other tests of the target load the host.

**Outcome.** The three tests move to a new target `crates/zygo/tests/update_bounds.rs` and run serially, not ignored. Shared helpers go to `crates/zygo/tests/common/`.

### 3.15 C2 Hook tests do not read a git checkout above a temp `HOME`

Source: backlog-remediation-2 `[crates/zygo/tests/work_hook.rs:90]`. These targets start `zygo` with a temp `HOME` and no `GIT_CEILING_DIRECTORIES`, on a path that runs git: `compact_cmd.rs:112`, `slash_parity.rs:100`, `cli_pipe.rs:19` and `:38`, `results_sweep.rs:50`, `cli_surface.rs:775`. Check `session_verbs.rs:114` and `hook_session.rs:47` too. With `TMPDIR` inside a checkout, git finds that checkout.

**Outcome.** Each such command sets `GIT_CEILING_DIRECTORIES` to the parent of the temp `HOME`, as `work_hook.rs:62` does. The targets pass with `TMPDIR` inside a checkout.

### 3.16 C3 Two ignored floor tests match the code

Source: Floor (ignored tests) `[phase5:219]`, `[phase5:220]`.

- `crates/zygo-launch/tests/stub_launch.rs:77` hard-codes `X-Zygo-Agent-Version: 2.1.328`; the pinned version is `CLAUDE_VERSION` (`stub_agent/harness.rs:23`).
- `crates/zygo-workspace/tests/up_all.rs` (`up_all_selects_and_skips` `:327`, `up_all_two_states_one_name` `:422`, `up_all_skip_lines` `:484`): `ws_state` (`:162-163`) makes `.git` an empty folder, so the preflight adds `: not a git repository`.

**Outcome.** The stub test reads `CLAUDE_VERSION`. The `up_all` fixtures make real repositories with `repo()` (`:71-76`). The tests stay ignored for timing, and pass with `--include-ignored`.
