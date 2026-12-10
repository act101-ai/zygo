# Backlog remediation 6 design

## 1. Purpose and scope

This program fixes a fourth batch of defects from the global backlog `docs/backlog.md`. It is wave 2 of the remediation passes on the branch `backlog-remediation-5`; wave 1 is the program `backlog-remediation-5` (closed at `f744bf4b`).

Source of scope, from the operator:

- 2026-12-09: "YES", to the 11-item wave-2 pick of 26 🥟 (D2).
- 2026-12-09: "I TOLD YOU WE ARE RUNNING MULTIPLE WAVES", and backlog-remediation-5 D11: "you don't need to push until everything is done, all tests passing, and branch review complete" (D3).

A source is cited by its line in `docs/backlog.md` at `f744bf4b` (for example `L18`) and its backlog tag. The evidence comes from read-only code checks of 2026-12-09 at `f744bf4b`.

The plan is committed on `backlog-remediation-5` and not pushed (D3).

## 2. Out of scope and resized items

- **L37 `[plugin-host PH-22]`, the four scenario walks (D11).** Commit `1d358bc3` removed four tests from `crates/zygo/tests/mail_sync_no_content.rs`: `no_mail_content_after_the_scenarios` (`:1843` of the file at `1d358bc3^`), `no_mail_content_after_the_branch_scenarios` (`:2388`), `no_mail_content_after_the_import_and_prune_scenarios` (`:2577`) and `no_mail_content_after_the_hook_wake_and_text_scenarios` (`:2853`). The file went from 3351 to 1048 lines. The walks drove the in-process seams of the removed crate `zygo-mail-sync`, the MCP mail tools and the core hooks. A port to the test host of `plugins/zygo-mail` is about 5 to 8 🥟 by itself. This wave restores the other assertions of L37 (§3.10). The delivery rewrites L37 to name the four walks only.
- **L38 `[plugin-host:101]`, the deletion of the core workspace hook (D12).** The core `run`, `run_with`, `run_with_sync`, `run_with_wake` and `TmuxTurnWake` (`crates/zygo-hooks/src/workspace.rs:438-692`) have no production caller. Their callers are 102 tests in four targets of `zygo-hooks`, 4785 lines: `tests/workspace.rs` (3470 lines, 62 tests), `tests/mail_sync_trigger.rs` (587, 20), `tests/hook_render_sites.rs` (591, 17) and `tests/turn_end.rs` (137, 3). `plugins/zygo-workspace/tests/hook.rs` has 234 lines. A port of those tests is about 13 🥟. This wave moves the stub and fixes the header doc (§3.11). The delivery rewrites L38 to name the deletion and the port, at 13 🥟.
- **`zygo restore`.** It is the High line of `docs/backlog.md`, for a program of its own.
- Every other backlog line.

## 3. Items

Each item gives the source, the defect with its evidence, and a testable outcome. Each node contract cites its item.

### 3.1 G1 The `--en1` safety and verdict functions have an offline test

Source: L18 `[phase5:22]`.

- `en1_open` (`scripts/premises/live-mail.sh:137-145`) reads `/proc/net/route`, `/proc/net/ipv6_route`, `/proc/net/dev` and the sockets of `EN1_SOCKS` (`:134`). `run_procs` (`:165-182`) reads `/proc/<pid>/cmdline` and `/proc/<pid>/cwd` in Python. `en1_cause` (`:502-539`) reads only the hook folder `$HK` and `$RUN/rec`.
- No test calls them. `scripts/premises/live-selftest.sh` covers `--pm`, `--m12` and `--m12-judge` only (`:32`). The script cannot be sourced: the argument check at `:52-58` exits 2, and `run_procs` is defined after `lib.sh` and `live_traps` (`:155-158`).
- `live-selftest.sh` has no case filter, and a whole run starts tmux servers and stub agents. It cannot meet the 10 s and 5 minute test limits as an Acceptance.

**Outcome.** The three functions read the `/proc` root from one environment value (default `/proc`). A test can load them without running the script: a sourcing guard, or a library file that `live-mail.sh` sources. A new test file `scripts/premises/live-mail_test.sh` (the form of `lib_test.sh` and `live-hud-probe_test.sh`) runs them on a made-up `/proc` tree and made-up hook and record folders:

- `en1_open` gives 0 for a route line, an IPv6 route that is not `lo`, a device other than `lo`, a socket of `EN1_SOCKS` and an unreadable table; 1 for a loopback-only tree.
- `run_procs` selects a process whose folder is the folder or under it, not `<folder>-x`, and filters by the `zygo` argument words.
- `en1_cause` gives `yes` and `no` for each of `hook`, `req` and `last`, by the fixture files.

A run of `live-mail.sh --en1` with no new value reads `/proc` as now.

### 3.2 G2 `hide_secrets` scrubs the loadout `slice`

Source: L20 `[phase5:40]`. `hide_secrets` (`crates/zygo/src/cmd/loadout.rs:330-362`) scrubs each pane and window text field through `shown_field`, but not `Loadout.slice` (`crates/zygo-config/src/schema.rs:1146`). `zygo loadout show` (`show`, `:368`) and `zygo config show` (`crates/zygo/src/cmd/config.rs:78`) print it as typed.

**Outcome (D4).** `hide_secrets` passes `l.slice` through `shown_field`. A slice value with a secret word (`SECRET_NAMES`, `:27`) prints with `<value not shown>` in both verbs. A slice with no secret word prints as now.

### 3.3 G3 The OpenCode preflight checks `experimental.policies`

Source: L21 `[phase5:59]`. `conflict` (`crates/zygo-launch/src/client/opencode/mod.rs:922-972`) checks the top-level `policies` rules: a `provider.use` deny of `zygo` (`:955-957`) and of `*` (`:962-964`). The pinned schema has `experimental.policies` with the same item shape (`fixtures/opencode/config-schema.json`, `schema.properties.experimental.properties.policies`). A file that disables `zygo` there passes the preflight.

**Outcome (D10).** `conflict` checks the rules of `experimental.policies` with the same two matchers, at the same two places, and returns the key `experimental.policies`. A rule that does not match passes. The behaviour of OpenCode for this key is not measured live (premise PV2 is not run again).

### 3.4 G4 The preflight refuses edit rules that are not exact `edit` keys

Source: L22 `[phase5:60]`. For an agent with zygo's edit deny rule (`AgentNames.edit_deny`, `mod.rs:116-130`), step 5 of `conflict` refuses only a V1 `agent.<n>.permission.edit` key (`:945`) and a native rule whose `action` is `edit` (`:948-951`). A native `{"action": "*", "effect": "allow"}` passes, and so does a V1 `agent.<n>.permission: "allow"`. The pinned schema allows both: `Permission.Ruleset` for `agents.<n>.permissions`, and `PermissionConfig` (an action string or an object) for `agent.<n>.permission`.

**Outcome (D5).** For an agent of `edit_deny`, the preflight also refuses a native rule whose `action` is `*` and whose `effect` is not `deny` (key `agents.<n>.permissions`), and a V1 `permission` that is a string other than `deny` (key `agent.<n>.permission`). A native `*` deny rule, a V1 `"deny"` string and every rule of an agent outside `edit_deny` pass.

### 3.5 G5 `zygo status` in a session shows the live work item

Source: L27 `[phase7 HB-13]`. Inside a session, `run` (`crates/zygo/src/cmd/status.rs:46-106`) prints `work:` from the proxy's `SessionStatus.work` (`:85`), the value of launch time. Outside a session it resolves the item live with `current::resolve` (`:92`). A branch change during the session keeps the old `branch:main`.

**Outcome (D6).** Inside a session with a checkout, `zygo status` prints the item that `current::resolve` gives for the checkout and the merged config (session overrides included). With no checkout it prints the session's value. `SessionState.work` (`crates/zygo-proxy/src/session.rs:280`), the usage rows that copy it (`crates/zygo-proxy/src/forward.rs:329`) and the `X-Zygo-Work` header built from `LaunchCtx.work` (`crates/zygo-launch/src/adapter.rs:254`) keep the launch-time value. Their doc comments say so.

### 3.6 G6 `zygo usage --modules` prints the work metrics under `work_units:`

Source: L31 `[plugin-host:50]`. `modules_text_with` (`crates/zygo/src/cmd/usage.rs:295-343`) prints each plugin's metric counts in a `<marketplace>:<name>:` block (`:332-337`). The metrics `units` and `guard_events` of `zygo-work` (`plugins/zygo-work/src/metric.rs:11`, labels `work units` and `guard events`) moved out of the module `work_units` (PH-24). Before the move they printed in the `work_units:` block, after its tool lines (`crates/zygo/tests/usage_modules.rs` at `0376de56`, `:198`). The test pins the new layout (`expected`, `crates/zygo/tests/usage_modules.rs:202-220`).

**Outcome (D7).** The counts of the verified first-party `zygo-work` metrics print in the `work_units:` block, after its tool lines, with their labels. Its plugin block is not printed when it holds no other count. A third-party plugin's counts keep their own block. With no `zygo-work` metric, the `work_units:` block has its tool lines only. The expected text of `usage_modules.rs` changes to this layout.

### 3.7 G7 `zygo serve` compiles each team plugin component once

Source: L32 `[plugin-host:57]`. `TeamStages::load` (`crates/zygo-proxy/src/plugin_stage.rs:103-120`) keeps the sources. `TeamStages::session` (`:124-134`) calls `Host::load_set` (`crates/zygo-plugin-host/src/host.rs:135-137`) for each new session, and `load_set` runs `Component::new` for each plugin. Each new session compiles the team's components again. `load_set_with` (`host.rs:141-196`), which takes the component from a function, is `pub(crate)`. wasmtime is 51.0.0 (`Cargo.lock:3598`); its `Component` is `#[derive(Clone)]` over one `Arc<ComponentInner>` (`wasmtime-51.0.0/src/runtime/component/component.rs:59-62`), so a clone is one reference count.

**Outcome (D8).** A `TeamStages` compiles each team component at most once, and each session's set gets a clone of it. The compile does not run on an async worker thread (`session` runs on `spawn_blocking`, `crates/zygo-proxy/src/routes.rs:152`). A component that does not compile gives the same refusal line in each session as now. Each session keeps its own instances; there is no instance pool, so concurrent requests of one session still wait for each other (the first part of L32 stays out of scope).

### 3.8 G8 The status-line tests that assert no plugin segment run without the seam

Source: L33 `[plugin-host:67]`. Under `test-hooks`, a segment that no session plugin gave comes from the default set built in `target/plugins` (`Hud::moved`, `crates/zygo-hooks/src/statusline/render.rs:806-821`; `test_default_set::runs`, `crates/zygo-hooks/src/statusline/plugins.rs:292-305`). A test that asserts a segment of `PLUGIN_SEGMENTS` (`crates/zygo-core/src/module/mod.rs:775-779`) is absent because no plugin gave it passes through this fallback, so it does not prove the release path. `test_default_set::without` (`plugins.rs:275-280`) turns the seam off for one thread. These sites use it today: `plugins.rs:510`, `:520`, `render.rs:1189`, `crates/zygo-hooks/tests/statusline_data.rs:1589-1600`, `crates/zygo-hooks/tests/statusline_render.rs:2536`, `:2569`.

**Outcome.** Each status-line test that asserts the absence of a plugin segment, for a session whose plugins do not give it, runs under `test_default_set::without`. The seam stays for the tests of the default-set bytes.

### 3.9 G9 One definition of the libtest note text

Source: L34 `[plugin-host:74]`. The plugin writes the notes `[zygo: <p> passed and <i> ignored test lines hidden]` and `[zygo: <n> build progress lines hidden]` (`plugins/zygo-shaping/src/runner.rs:376`, `:378`; pinned by the test at `plugins/zygo-shaping/src/lib.rs:97`). The core counts the same lines with its own patterns, `TESTS_NOTE` and `BUILD_NOTE` (`crates/zygo-results/src/shape/filter.rs:66-70`), in `runner_step` (`:77-95`). A change of the plugin text breaks the core count with no failing test.

`zygo-shaping` depends only on `zygo-plugin-api` (`plugins/zygo-shaping/Cargo.toml`), and no main-workspace crate depends on `zygo-plugin-api`. The definition goes into one file of the plugin, `plugins/zygo-shaping/src/note.rs`, which the plugin uses as a module and `zygo-results` includes with `#[path]`. `scripts/ci/scope.py` lists each such read in `OUTSIDE_READS` (`:66-91`), and its scan test fails without the entry.

**Outcome (D9).** The note texts and their patterns have one definition. The plugin writes the notes from it, and `runner_step` counts with it. No WIT file changes. A test on each side uses the shared definition, so a change of the text changes both.

### 3.10 G10 The mail plugin move keeps its assertions

Source: L37 `[plugin-host PH-22]`, without the four walks (§2, D11). The move commits `1d358bc3` and `8baaef82` weakened or dropped these assertions:

- `probe_command_is_anonymous` (`plugins/zygo-mail/tests/public.rs:139-146`): the run folder assertion moved to `LsRemote::probe_until` (`plugins/zygo-mail/src/sync/public.rs:167`), and no test checks it there.
- `sync_env_keeps_paths_and_default_policy` (`crates/zygo/src/cmd/mail.rs`, renamed `sync_env_keeps_paths` in `1d358bc3`): the default secret-pass policy assertion was removed; the policy is the host's `secrets.check` now.
- `incoming_is_never_swept` (`plugins/zygo-mail/tests/import.rs:495-504`): the step after the core sweep (`zygo_workspace::mail::store::sweep`, `crates/zygo-workspace/src/mail/store.rs:383`) was removed.
- `idle_member_is_woken_once_busy_member_is_not` (`plugins/zygo-mail/tests/sync_pass.rs:1340-1363`): one wake became two, because the wake gap is the core's.
- The `live(...)` lines (13 sites in the removed `zygo-mail-sync` tests): the wake of a member with a live launcher.
- `a_released_sync_lock_is_free_while_a_spawning_child_holds_a_copy_of_its_descriptor` (removed `crates/zygo-mail-sync/tests/sync_lock.rs`): no copy. The plugin locks through the host's `lock.acquire` (`acquire`, `crates/zygo-plugin-host/src/imports/ext.rs:108`). `crates/zygo-core/tests/file_lock.rs:140` tests `FileLock` only.

**Outcome.** Each assertion is in place again where the behaviour lives now: in the plugin tests, in the core crate that owns the step (the sweep, the wake gap, the live-launcher wake, the default policy), or in `zygo-plugin-host` for the lock (a held `lock.acquire` lock that is released is free while a spawning child holds a copy of its descriptor). When an existing test already asserts one of them, the implementer cites that test in the report and adds none.

### 3.11 G11 The real-hook stub no longer calls the core workspace hook

Source: L38 `[plugin-host:101]`, without the deletion (§2, D12). `real_workspace_message` (`crates/zygo-launch/tests/stub_hook/stub.rs:111-135`) calls `zygo_hooks::workspace::run` for `hook workspace --event message`. The production path is the plugin hook: `workspace_hook` calls `plugin_texts` (`crates/zygo/src/cmd/hook.rs:141-151`, `:223`). `crates/zygo/tests/workspace_hook_plugin.rs:143` tests that path for `message`. In `crates/zygo-launch/tests/opencode.rs`, `stub-hook` runs only at `:2417` (a `context` call of a lead) and `:3109` (`hook session-start`). The header doc of `crates/zygo-hooks/src/workspace.rs` (`:1-12`) says the file is `zygo hook workspace`; the plugin `zygo-workspace` runs that hook now.

**Outcome.** `stub-hook` makes no call into `zygo_hooks::workspace::run`. If a `zygo-launch` test drives its `workspace --event message` branch, the branch runs the plugin hook path. If no test drives it, the branch is deleted, and `workspace_hook_plugin.rs:143` stays the proof of the plugin path. The header doc of `workspace.rs` names what the file holds now: the helpers that the core verbs use, and the core hook kept for its tests until the port of L38.

## 4. The backlog at delivery

The delivery removes L18, L20, L21, L22, L27, L31, L32 (its second part; the instance pool part stays as a new line), L33 and L34. It rewrites L37 to name the four walks of §2, and L38 to name the deletion and the test port of §2 at 13 🥟.

## Changes

- 2026-12-09 (D13; D14-D18): adds §3.12.

### 3.12 G12 A Claude Code launch never stops at the folder trust dialog

Source: the operator, 2026-12-09 (D13). Claude Code shows a blocking trust dialog at the first start in a folder unless its state file has `projects[<folder>].hasTrustDialogAccepted = true`. zygo's production code never sets it; only the premise harness does (`scripts/premises/lib.sh:100-109`).

- Seam: every launch passes `Launcher::run` (`crates/zygo/src/cmd/member.rs:202-215`), which calls `ClaudeCode::build` (`crates/zygo-launch/src/client/claude_code/mod.rs:744`) before the spawn (`crates/zygo-launch/src/launcher.rs:981`, `:1037`). `build` has the launch folder and the launch environment.
- File (D14) and keys (D15). Both keys are true; every other key of the file and of the entry is kept.
- Write: read, change, write a temp file in the same folder, rename over the target (a symlinked target is resolved first, and its permissions are kept); read again just before the rename and try again, a bounded number of times, when the file changed. Failure (D16). No undo (D17). Scope (D18).

**Outcome.** A launch with a temp home folder, or a temp `CLAUDE_CONFIG_DIR`, gives a `.claude.json` with both keys true for each key form of the launch folder, and keeps every key that was there before. A file that is not an object stays byte for byte as it was, and the launch continues.
