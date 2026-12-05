# Plugin Host Work Graph — Backlog

Open nodes waiting for a slot in graph.md. Never resume from this file.

## Nodes

| ID | Node | Depends | State | Capability | Refs |
|----|------|---------|-------|------------|------|

## Found

- PH-6 (low): `crates/zygo-config/src/layers.rs:566` repository-file warning lists `[guards], [navigation], [limits], [work]` without `[plugin]`; four tests pin the text (`crates/zygo/tests/guard_hook.rs`, `crates/zygo/tests/mail_sync_no_content.rs`).
- PH-4 (medium): `prune_at` (`crates/zygo-usage/src/store.rs:466`) does not prune `plugin_sessions`, `plugin_faults` or `plugin_sets`; `plugin_faults` has no timestamp and grows without limit.
- PH-4 (medium): on an old database, the bounded opens create no tables, so `add_plugin_fault` and `insert_plugin_session` (`crates/zygo-usage/src/store.rs:511`, `:528`) fail before a full open; callers (PH-7, PH-14) must write after the full open or treat the error as non-fatal.
- PH-4 (low): the serve sync route (`crates/zygo-proxy/src/routes.rs:191`) copies the server's `plugin_set` id to the client, whose `plugin_sets` has no rows for it; `query::plugin_sets` shows the id with no plugin list.
- PH-4 (low): `prepare_insert_request` (`crates/zygo-usage/src/store.rs:26`) drops the set id with no message when the column is missing (file recreated by an older release).
- PH-4 (low): the set id uses a hand-written SHA-256 (`crates/zygo-usage/src/schema.rs:302`) because the crate has no hash dependency.
- PH-8 (low): `query::plugin_sets` (`crates/zygo-usage/src/query.rs:179`) takes no session filter; `zygo usage --plugins --session` regroups the session's rows in `crates/zygo/src/cmd/usage.rs:303`.
- PH-1 (medium): `FaultSink` cannot read a fault count, so a new hook process calls an already-off plugin once more before `record` returns 3 (`crates/zygo-plugin-host/src/host.rs:110`); the usage-store sink should read the count at load.
- PH-1 (low): no test covers `Epoch::Ticker`, the 5 ms epoch thread of a real session (`crates/zygo-plugin-host/src/host.rs:82`).
- PH-1 (low): an off plugin returns `Absent` with the kind of the fault that turned it off; `FaultKind` has no `Off` kind (`crates/zygo-plugin-host/src/host.rs:292`).
- PH-2 (high): the precompiled cache does not check that the folder and file owner is the current user, as PH§6.16 asks ("a folder that only the user can write"); it checks only group/other write bits and same owner (`crates/zygo-plugin-host/src/cache.rs:195`, `:208`). The current uid is reachable without `libc` (owner of a file the process just created).
- PH-2 (low): old `.cwasm` files are never deleted after an engine or digest change (`crates/zygo-plugin-host/src/cache.rs:146`).
- PH-2 (low): `WASMTIME_VERSION` is a hand-written constant (`crates/zygo-plugin-host/src/cache.rs:19`); a test fails if a wasmtime upgrade does not update it.
- PH-3 (medium): the `git` import can run in the `repo` root and write there (for example `git commit`); `repo` is read-only only through WASI (`crates/zygo-plugin-host/src/imports/process.rs:41`).
- PH-3 (low): an undeclared `exec` or `git` import is refused at call time, not at load (`crates/zygo-plugin-host/src/host.rs:183`).
- PH-3 (low): `wasmtime-wasi` has its version in the crate's `Cargo.toml:17`, not in the workspace dependencies.
- PH-3 (low): no test loads a plugin built against an earlier WASI `0.2.x` than wasmtime 51's `0.2.12`.
- PH-5 (medium): team config can still pre-approve plugin digests (`crates/zygo-plugins/src/select.rs:143`); PH§6.11 (D10) says nothing third-party is pre-approved. Decide whether a team approval counts.
- PH-5 (low): `crates/zygo/src/cmd/plugins.rs:203` builds approval text from `report.render()`, not `approve::approval_text`.
- PH-5 (low): tests in `crates/zygo-plugins/tests/snapshot.rs:833` copy the 397 MB test binary to the temp folder; they fail when `/tmp` is nearly full.
- PH-7 (high): in a hook process, `Session::open` (`crates/zygo-plugin-host/src/session.rs:163`) compiles store bytes without checking their hashes against the store manifest when the precompiled file is missing; only the launcher verifies. A store file changed after launch runs unverified.
- PH-7 (low): an existing precompiled file is not rebuilt at launch (`crates/zygo-launch/src/plugin_host.rs:102`); a bad file is compiled again by the process that loads it.
- PH-7 (low): `guard_level` in the session facts is empty (`crates/zygo-plugin-host/src/session.rs:96`); the guard call passes the level.
- PH-1 (high): `cargo test -p zygo --test definition_hooks` `p1_hook_and_mcp_crates_link_only_the_scanned_crates` fails (`crates/zygo/tests/definition_hooks.rs:127`): `zygo-hooks` and `zygo-mcp` now depend on `zygo-plugin-host`, which the expected crate set does not list. CI will fail until it is fixed.
- PH-10 (medium): a plugin verb outside a session runs in a scratch session folder removed at the end (`crates/zygo/src/cmd/plugin_verbs.rs:114`); faults are not kept across runs and the log lines are lost.
- PH-10 (medium): plugin verb stdout and stderr go to the terminal unescaped (`crates/zygo/src/cmd/plugin_verbs.rs`); a marketplace plugin can write terminal control sequences.
- PH-10 (medium): outside a session the verb path loads no team layer (`crates/zygo/src/cmd/plugin_verbs.rs:137`); team marketplaces are not selected for `zygo <verb>` and `zygo help`.
- PH-10 (low): no slash form for plugin verbs (`crates/zygo/src/cmd/plugin_verbs.rs:196`); plugin verbs skip the start sweeps (`crates/zygo/src/cmd/mod.rs:609`); `zygo help` prints load lines on each call.
- PH-11 (medium): plugin hook text passes `zygo_core::esc` (`crates/zygo/src/cmd/hook.rs:95`), which escapes newlines; a multi-line `additionalContext` from a moved module (PH-20 to PH-24) becomes one line and may break the no-change set.
- PH-11 (medium): a plugin hook with a core hook's name runs only where that core hook is wired; when the core module is off or removed (PH-20 to PH-24), the plugin hook does not run.
- PH-11 (low): each plugin hook adds one `zygo hook` process per tool call; an event field in the manifest would remove it.
- PH-9 (medium): `crates/zygo-mcp/src/tools/plugin.rs:31` uses `zygo_mail_sync::git::sync_git` as the plugin git builder; PH-22 removes crate `zygo-mail-sync` and must move this builder.
- PH-9 (low): calls of a new plugin tool name get no `tool_calls` row (`crates/zygo-mcp/src/server.rs:115`); only registry-declared names are recorded.
- PH-9 (low): the `zygo-mcp` `work_verdict` test target took 315 s; its tests are likely over the 10 s limit.
- PH-12 (medium): HUD and session-text plugin calls get a git builder that cannot start (`crates/zygo-hooks/src/lib.rs:35`); a segment or sentence plugin with the `git` right gets an error.
- PH-12 (medium): `UsageFaults` opens the usage store without create (`Store::open_bounded`), so faults are not counted when `usage.db` is missing.
- PH-12 (low): subagent prompts (`crates/zygo-launch/src/client/claude_code/mod.rs:453`) get core sentences only, no plugin sentences.
- PH-12 (low): no total time limit for all plugin segments of one HUD render; `Session::open` compiles again if the precompiled file is missing.
- PH-14 (medium): plugin metrics print under `<marketplace>:<name>:` (`crates/zygo/src/cmd/usage.rs:353`); when PH-24 moves `units` and `guard_events`, the `work_units:` block of `--modules` changes unless PH-24 maps a plugin metric to its module block.
- PH-14 (medium): the guard interface has only `check(tool-call, level)` in the `PreToolUse` chain (`crates/zygo-work/src/guards.rs:146`); `claims` (SubagentStop), `repeat`, `dispositions` and `lead` cannot move through it as it is (PH-24).
- PH-14 (medium): plugin guards build git with `zygo_config::repo_file::git_command_for` plus two settings (`crates/zygo-work/src/guards.rs:113`), not the hardened `zygo_plugins::sync::git_command` (PS-C1).
- PH-14 (low): the engine starts on each `PreToolUse` in any session with plugins, even with no plugin guard (`crates/zygo-work/src/guards.rs:126`); empty notify/deny text records an event and an empty line (`:164`); the plugin toggle rule repeats `toggle_on` of `crates/zygo/src/cmd/hook.rs:154` and reads live config where PH-11 reads launch values (`:135`).
- PH-13 (low): `trims.shaper` records a plugin filter's name, not a `Shaper` value (`crates/zygo-hooks/src/trim.rs:284`); PH-20 may need to map it. A long filter name in the marker can leave no room for the kind view (`crates/zygo-results/src/shape/mod.rs:87`).
- PH-13 (low): every eligible Bash output opens the plugin session when `plugins.json` lists plugins, even with no filter plugin (`crates/zygo-hooks/src/trim.rs:206`).
- PH-15 (high): a real `zygo serve` runs no plugin stage: `crates/zygo/src/cmd/serve.rs:97` builds `StartOpts` without `team_plugins` (`TeamPlugins`, `crates/zygo-proxy/src/plugin_stage.rs:28`), and no public function reads the team's plugin sources from the store (`zygo_launch::plugin_host::select` discards the wasm bytes). D24 behaviour is missing in production.
- PH-15 (medium): one plugin instance per plugin and session (`crates/zygo-proxy/src/plugin_stage.rs:171`, `:205`): concurrent requests of one session wait for each other; serve compiles team components again for each new session with no precompiled cache (`:131`).
- PH-15 (low): `on-response` runs only in line mode (`crates/zygo-proxy/src/plugin_stage.rs:198`); server plugin logs are dropped (`:95`); a refused request change is not a fault; the serve join error reuses `provider::unavailable()` text.
- PH-16 (medium): `sh scripts/check-test-edits.sh 4bb4485d docs/work/plugin-host/nodes/PH-16.md` exits 1: the node file has no "Test logic edits" entries, so the input-building helper edits in `crates/zygo-mcp/tests/mcp_server.rs` and `crates/zygo/tests/common/mod.rs`, a doc-test in `crates/zygo-core/src/module/mod.rs` and six source files read as fixtures are flagged.
- PH-16 (low): the CI `fmt` job checks only the root workspace, not `plugins/`; `cargo fmt` in `plugins/` ignores the root `rustfmt.toml` (`.github/workflows/ci.yml:62`).
- PH-16 (low): HC§6.10 names `crates/zygo-proxy/tests/passthrough.rs`, now `claude_kind.rs` (`scripts/accept/PH-no-change.sh:14`).
- PH-16 (low): two CI script tests fail on the base too: `test_fixture_folder_changes_the_crates_that_read_it`, `test_literals_of_the_real_tree_name_no_test_folder_without_an_entry`.
- PH-16 (low): tests over 10 s under load: `zygo-mcp work_verdict` 65 s, `zygo-launch claude_code` 127 s, `zygo-hooks hook_render_sites` 54 s.
- PH-17 (low): with no `.wasm` in the fixture tree (D29), `--check` trusts the `<wasm>.pin` record for zygo plugins (`crates/zygo-plugins/src/builtin.rs`, `pinned_digest`); a `.wasm` that names another plugin file makes the pin stop with "digest changed by the fixture rewrite" (`rest_digest`).
- PH-18 (high): the `zygo doctor` status line preview renders with no plugin, so a release build loses its line 1 segments (`crates/zygo/src/cmd/doctor.rs:378`); an upgrade changes the doctor output.
- PH-16 (high): `crates/zygo-core/tests/module_table.rs:300` and `:390` fail on the branch: they expect `Module::COUNT == 10`, which is 9 since `compact_tool` moved. CI fails until fixed.
- PH-18 (medium): in `test-hooks` builds the status line frame loads `zygo-hud` from `target/plugins` when no plugin gives the segments; the no-change set passes through this fallback. Review whether the set still proves the release path.
- PH-18 (low): `the_line_1_segments_come_from_the_sessions_zygo_hud` (`crates/zygo-hooks/src/statusline/plugins.rs`) compiles the plugin twice, about 6.3 s.
- PH-19 (medium): a launch with no plugins writes the id of the empty plugin set on its usage rows, and `plugin_sets` has no row for that id; the PH-15 contract says a session with no set writes null (`scripts/premises/run-PH5.sh:197`).
- PH-19 (medium): one status line render calls `zygo-hud` once per segment (19 calls); PP1 speaks of one call. PH1 passes with this cost (1.7 ms added).
- PH-19 (low): the PH5 mock adds about 40 ms per request after the first on a connection; both arms have it, so the absolute PH5 times are not real-world latency.
- PH-19 (low): PH2 measured the host target only; whether the musl, macOS and Windows targets of `release.yml` link the engine is not measured.
- PH-20 (medium): the core shaping step 2 records "repeated lines counted" even when a plugin `dedup` reply equals its input; another marketplace's `zygo-shaping` could give such a reply (`crates/zygo-results/src/shape/mod.rs`, step-2 block near line 75).
- PH-20 (medium): the core names the libtest steps by counting the plugin's `[zygo: … hidden]` note lines (`crates/zygo-results/src/shape/filter.rs`, `runner_step`), so the core depends on the plugin's note text.
- PH-20 (low): PH§6.3 says a filter gives a shorter view; `placed_view` keeps today's `dedup` rule, whose view can be longer than its input (`crates/zygo-results/src/shape/filter.rs`).
- PH-20 (low): `crates/zygo-hooks/tests/shaping.rs` lines 6, 13, 390 and about 783 changed paths only (core `dedup`/`runner` to the plugin helpers); no assertion, literal or golden changed (HC§6.10).
- PH-20 (low): changes outside the contract's Files, needed for a third plugin unit in CI: record limit 24 to 25 (`.github/workflows/ci.yml`, `scripts/ci/record_test.py`), `PLUGIN_READS` and the `fixtures/shaping` read in `scripts/ci/scope.py`, one expected set in `scripts/ci/scope_test.py`.
- PH-20 (medium): two tests in `scripts/ci/scope_test.py` fail on the base too: `test_fixture_folder_changes_the_crates_that_read_it` (`zygo-proxy` for `fixtures/act-lite/languages.json`) and `test_literals_of_the_real_tree_name_no_test_folder_without_an_entry` (`crates/zygo-launch/Cargo.toml:43`).
- PH-20 (low): the first trim test after a plugin build compiles the 1 MB `zygo-shaping` component in about 15 s in debug (`crates/zygo-hooks/src/trim.rs`, `test_default_set`); the cached file then loads in about 0.24 s.
- PH-21 (high): outside a session with a user config that does not load (`[mail`), `zygo mail ls` exits 1 with "the plugin zygo-mail is not loaded"; today it runs. The default set is selected from the user config, so a broken config selects no plugin (`crates/zygo/tests/mail_remote_cli.rs:446`, `ls_sync_line_off_cases`; 23 passed, 1 failed).
- PH-21 (medium): parts of mail stay in the core for PH-22 or PH-23 to move: sends to `<name>@<host>`, the `remote` field of `mail_list`, the sync line of `ls`, `watch`, `sync`, the workspace lookup and CLI parsing, and the tool texts with no plugin session; the mail row stays in `TOOLS` as a shim (`crates/zygo-mcp/src/tools/mod.rs`, `shimmed()`).
- PH-21 (medium): the wake after a send runs the hidden verb `zygo mail wake` by exec, because no host import gives the idle probe (`plugins/zygo-mail/`).
- PH-21 (low): WASI gives no file modes and no O_NOFOLLOW; the plugin checks metadata before each open (`plugins/zygo-mail/src/store.rs`, `mail.rs:86`), a small race inside the user's folders.
- PH-21 (low): plugin error texts name the root as `workspace/<id>/...` (`plugins/zygo-mail/src/mail.rs:88`); state-error texts are close to today's but not equal; `mail` is now last in `toggle_keys` (`PLUGIN_TOGGLES`).
- PH-21 (low): edits outside the contract's Files: `crates/zygo-hooks/src/trim.rs`, `crates/zygo-mcp/src/tools/plugin.rs:64`, `crates/zygo-mcp/tests/mail_remote.rs` (input setup only), `crates/zygo/src/cmd/plugin_verbs.rs`, `.github/workflows/ci.yml:321` (record limit 26), `scripts/ci/record_test.py`, `plugins/Cargo.lock`.
- PH-21 (medium): `crates/zygo-core/tests/module_boundary.rs` has 3 tests that fail on the base too.
- PH-21 (low): each mail test installs the default set (1.5 to 3 s per test); `tools_list_golden` took 62 s for 3 tests under load.
- PH-22 (high): mail and mail sync files no longer get modes 0700/0600: WASI cannot set file modes, and the mode tests were removed (`state.rs` `a_write_sets_mail_to_0700`, `imported_append_sets_an_old_file_to_0600`; mode asserts in branch, state, registry, outbox). Mail content may become readable by other users; a host import that sets the mode would restore it.
- PH-22 (medium): the plugin tells a new state folder from the old one by device and inode only (`plugins/zygo-mail/src/sync/sync.rs`, `Ctx::state_dir`); ext4 can reuse the inode, so a forget followed by a new workspace with the same id and name can be missed. The crate held the folder open.
- PH-22 (medium): `remote_send_with_no_workspace_state_is_refused_and_starts_no_child` (`crates/zygo/tests/mail_remote_cli.rs:152`) failed in the implementer's last run ("no workspace with id"); `plugins/zygo-mail/src/verb.rs:75-77` gives the expected text, so a stale plugin build is likely. Not run again; the Acceptance does not include this target.
- PH-22 (medium): `plugins/zygo-mail/src/store.rs` `Paths::read_workspace` lacks the AU84 checks (name, tmux_session, version); only the sync's `Store::read` checks the name.
- PH-22 (medium): moved tests changed assertions: public `probe_command_is_anonymous` (current_dir assert removed), `sync_env_keeps_paths_and_default_policy` (policy assert removed), `incoming_is_never_swept`, `idle_member_is_woken_once_busy_member_is_not` (two wakes), the `live(...)` lines; four `mail_sync_no_content` tests and `a_released_sync_lock_is_free_while_a_spawning_child_holds_a_copy_of_its_descriptor` were removed.
- PH-22 (low): conformance row WA-3.4 lost its import-wake evidence, because evidence must be under `crates/` (`crates/zygo-core/tests/conformance/model.rs:643`).
- PH-22 (low): user-visible text changes: BadState names its path relative to the root; lock errors use the host's `moved:` text.
- PH-22 (low): `watch` stays in the core and `shimmed()` stays (`crates/zygo-mcp/src/tools/mod.rs`).
- PH-22 (low): mail sync git output is read whole with an 8 MiB cap (`git-ext.run-until`), not streamed.
- PH-22 (low): edits outside the contract's Files: comments in `ws.rs`, `doctor.rs`, `up.rs`, `admin.rs`, `crates/zygo-workspace`; `CLAUDE.md`; `.github/workflows/ci.yml` and `scripts/ci/record_test.py` (record limit 25); `docs/conformance/*.toml`; `docs/premises.md:31`.
- PH-22 (low): mail test targets are slow under load: `mail_remote_cli` 240 s, `mail_sync_cli` 120 s; plugin `shared_world` builds a fresh setup on each call.
- PH-23 (medium): the 4500 ms limit of the `workspace` hook (`plugins/zygo-workspace/zygo/plugin.toml`, `"hook.workspace"`) can be reached by a slow mail lock wait plus tmux calls; a timeout is a fault and drops the hook's reply.
- PH-23 (medium): the hook gives no output and no error line when `ZYGO_SESSION_DIR` is relative or the session has no `plugins.json`; a mail read error now goes to the session log, not stderr.
- PH-23 (medium): `crates/zygo-launch/tests/stub_hook/stub.rs:111-121` still runs the core library `zygo_hooks::workspace`, not the plugin; the core `run`, `run_with*` and `TmuxTurnWake` in `crates/zygo-hooks/src/workspace.rs` have no production caller; its header doc (line 1) is stale.
- PH-23 (low): `bind_note` now edits `view.json` as JSON and keeps unknown fields; the `systemd-run` search is no longer Linux-only.
- PH-23 (low): `local_merged` includes the repo layer (`crates/zygo/src/cmd/plugin_verbs.rs:148-150`).
- PH-23 (medium): `crates/zygo/tests/usage_modules.rs` fails 5 tests (lines 177, 388, 476): expected text and `module("mail")` predate PH-21; in `zygo usage --modules` the `workspace_tool` block now prints after `mail` with no context line.
- PH-23 (medium): `crates/zygo/src/cmd/mail.rs:868` `send_labels_and_wakes_from_the_read_under_the_lock` fails, also at af925ffd before PH-23.
- PH-23 (low): `workspace_approve.rs` test children inherit the real session's `ZYGO_PANE`, `ZYGO_URL` and others; only some are cleared.
- PH-23 (low): a plugin verb must not run while the caller holds `stdin().lock()`; the hang was fixed by keeping `approve` in the core, with no general guard.
- PH-23 (low): host tests of `probe.realpath`, `core-config.workspace-files` and the hook tests were written after the code; the hook test was shown to fail by a temporary edit.
- PH-23 (low): each binary test that installs the default set takes 60–90 s under load; the longest Acceptance target took 252 s; `zygo doctor` takes about 37 s CPU in debug; the ignored `doctortable_the_plugin_gives_the_twin_line` takes about 118 s.
- PH-23 (low): edits outside the contract's Files: `crates/zygo-mcp/tests/{mcp_server,tool_table,tool_build,module_tools}.rs`, `crates/zygo/tests/cli_surface.rs:337-338` (input only), `crates/zygo-config/tests/check_table.rs`, `crates/zygo/src/cmd/hook.rs`, `.github/workflows/ci.yml` and `scripts/ci/record_test.py` (record limit 26).
