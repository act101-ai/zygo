# WS-6 — The cgroup check of a workspace with a slice: after the start, and at each `up` on a live session

**Spec:** docs/specs/2026-12-01-workspace-slice-design.md WS§6.3 ("The server" items 7 and 8), WS§6.5 (failure partway: the check after the start; two actors; each other entry: the repair and the live session; hostile input 3), WS§8 (last item), WS§9 (row 7: `down.rs`, the shared read of the server process id), WS§10 (item 3: the cgroup read and its test seam), WS§11 (the "if it does not hold" cells of PW18 and PW19), WS§12 (row "W§8.1 steps 5 to 9, step 13": the two cgroup checks), WS§14 (risks 2 and 3), WS-G4, WS-C4, WS-D9; acceptance items 10, 10a, 15 (no cgroup read), 17; roadmap row P5-43
**Files:** `crates/zygo-workspace/src/up.rs`, `crates/zygo-workspace/src/down.rs`, `crates/zygo-workspace/src/mux/tmux.rs`, `crates/zygo-workspace/tests/up_slice.rs`, `docs/specs/2026-11-20-workspaces-design.md`
**Consumes:** `UpOpts.proc_dir` (WS-5), `with_start_wrapper` (WS-5), `Workspace.slice` (WS-4), `valid_slice` (WS-4), `PW18` (WS-3), `PW19` (WS-3)
**Produces:** `zygo_workspace::mux::tmux::Tmux::server_pid(&self) -> Result<String, MuxError>` (the first line of `list-sessions -F '#{pid}'`; `up` and `down` call it)
**Acceptance:** `cargo test -p zygo-workspace --locked` → zero failures in the crate, and at least 9 tests named `slice_cgroup_…` run in the target `up_slice` (0 tests is a fail), with cgroup files under a `proc_dir` of the test: item 10 for the server and for the first pane (no part `capped.slice`; the part `xcapped.slice`; both have the part; `a-b.slice` under `a.slice`), with exit 1, the line of WS§6.3 item 7, no session, and `tmux_socket` and `slice` as before the `up`; a cgroup file that is absent or larger than 64 KiB, and a process id that is not digits, fail the check; item 10a on a live session and after a repair of the phase `building`, with exit 1, the line of WS§6.3 item 8 and the session alive; a workspace with no slice reads no file under `proc_dir` (item 15); the `down` tests pass with the shared `server_pid`
**Premises:** the PW18 and PW19 records of WS-3: PW18 `verified`, or not run (the row `PW18` of `docs/live-checks.md`) → build the two checks as WS§6.3 items 7 and 8 say; PW18 `failed` → the state of this node is `DROPPED(PW18 failed)` with the evidence `fixtures/tmux/pw18.txt` (set at the close of WS-3), and no part of the node is built; PW19 says that a pane is outside the slice on a tmux version, or PW19 was not run → no change: the check reads the first pane and refuses the start on such a version (WS§11)

## Plan

Parent: e26322f1075d828bb15171585b9a8d6b138e42d2

- Plan: `WS-6-plan.md` (12 steps), with lead decision D65 (items (a)-(q)); D65 overrides the plan where they differ. The Parent is `git merge-base HEAD phase-5` (D65 o).
- Code: `Tmux::server_pid` (the first line of `list-sessions -F '#{pid}'`) replaces the private `server_pid` of `down.rs`; `up.rs` reads `<proc_dir>/<pid>/cgroup` of the server and the first pane: item 7 after the AU62 check of the start (the `refuse` path), item 8 in the step 6 `Exists` arm before `release_all` (D65 k).
- Tests: 16 `slice_cgroup_…` tests in `crates/zygo-workspace/tests/up_slice.rs`, not ignored; the stand-in answers `list-sessions`, `#{pane_pid}` and `list-panes`; `fx` writes good cgroup files under a `proc_dir` of the test.
- Not run: the package-wide Acceptance command, `--include-ignored`, `forbidden_content` (D65 h, l).
- Deviation from the plan: the stand-in loop reads `-s` as an option with a value, so `list-panes -s -t =zygo-app:` lost its target; the new `list-panes` arm takes the session from the text `-t =<session>:` of the call (found by the green run, see Test runs).

## Test runs

Prefix of each cargo command: `TMPDIR=/home/kagemartin/.cache/zygo-test-tmp CARGO_TARGET_DIR=/home/kagemartin/Work/zygo/.claude/worktrees/phase-5/target`. Wall time from `time`; it includes the build.

| # | Command | Counts | Wall | Test run | Longest single test |
|---|---|---|---|---|---|
| 1 | Red: `cargo test -p zygo-workspace --locked --test up_slice` | 30 passed, 12 failed, 0 ignored (16 `slice_cgroup_`: 4 passed as planned (`both_in_the_slice_with_cgroup_v1_lines`, `file_of_64_kib_passes`, `live_session_in_the_slice_goes_on`, `no_slice_reads_no_cgroup`), 12 failed; 26 `slice_start_` passed) | 39.9 s | 17.2 s | not measured one by one; 42 tests under one lock in 17.2 s |
| — | Build, not a test run: `cargo build -p zygo-workspace --locked --tests` | compiled, no warning | 44.8 s | — | — |
| 2 | Green: the same command | 41 passed, 1 failed (`slice_cgroup_live_session_after_a_building_repair_refuses_and_keeps_it`: a stand-in defect, see the deviation), 0 ignored | 20.9 s | 20.6 s | not measured one by one; 42 tests under one lock in 20.6 s (mean 0.5 s) |
| 2a | Rerun after the stand-in fix: `… --test up_slice slice_cgroup_live_session_after_a_building_repair` | 1 passed, 41 filtered out | 6.3 s | 0.56 s | 0.56 s |
| 3 | Changed sources: `cargo test -p zygo-workspace --locked --no-fail-fast --test down --test up --test mux` | `down` 2 passed, 47 ignored; `mux` 21 passed, 37 ignored; `up` 23 passed, 82 ignored; 0 failed | 10.6 s | 6.5 s (`up` 6.42 s) | not measured one by one; `up` 23 tests in 6.42 s |
| RP1 | `… --test up_slice slice_cgroup_xcapped` (proof edit in place) | 0 passed, 1 failed (expected) | 2.1 s | 0.27 s | 0.27 s |
| RP2 | `… --test up_slice slice_cgroup_live_session_outside` (proof edit in place) | 0 passed, 1 failed (expected) | 2.5 s | 0.32 s | 0.32 s |
| RP3 | `… --test up_slice slice_cgroup_file_over` (proof edit in place) | 0 passed, 1 failed (expected) | 2.3 s | 0.27 s | 0.27 s |

- After the green run and the rerun: 42 tests in `up_slice`, 0 failed, 0 ignored: 16 `slice_cgroup_` and 26 `slice_start_`.
- Test command wall time: 84.6 s; with the build of row "—": 129.4 s. Inside the 5-minute limit. No performance test.
- `cargo fmt --all --check`: exit 1 once (one `Exit { … }` line too long), then `cargo fmt --all`, then exit 0.
- Not run: the package-wide Acceptance command, `--include-ignored`, `forbidden_content` (D65 h, l).
- Test-edit check, one run (D65 o): `sh scripts/check-test-edits.sh e26322f1075d828bb15171585b9a8d6b138e42d2 docs/work/phase5/nodes/WS-6.md`: `check-test-edits: ok (390 units)`, exit 0, 9.0 s. The precomputed `literals` entry matched; no confirming run.
- Review round 1 (M1, L1, L3; code commit `251333a3`):
  - New tests: `slice_cgroup_live_session_with_no_stored_pane_refuses_and_keeps_it` (M1, D65 e) and `slice_cgroup_bad_file_text_fails` (L1: a file that is not UTF-8; a line with fewer than 3 `:` fields). L3: one sentence in W§8.1 step 6 (the build hold stays until `down` after a refused item 8 check that follows a repair from `building`).
  - Build, not a test run: `cargo build -p zygo-workspace --locked --test up_slice`: compiled, no warning, 53.4 s.
  - Proof (scratch edit `is_some_and` → `is_none_or` in the item 8 check of `up.rs`): `… --test up_slice slice_cgroup_live_session_with_no_stored_pane`: 0 passed, 1 failed (expected); wall 2 min 1.8 s (build 1 min 59 s, at 3 % CPU: the build waited, it did no test work), test run 2.55 s. Restored with `git checkout --`.
  - `cargo test -p zygo-workspace --locked --test up_slice slice_cgroup_`: 18 passed, 0 failed, 0 ignored, 26 filtered out; wall 31.2 s, test run 28.2 s (18 tests under one lock; mean 1.6 s; not measured one by one). The machine was slower than in the first runs (the same 16 tests ran inside 20.6 s with 26 more before).
  - `cargo fmt --all --check`: exit 0.
  - Test-edit check: the `literals` entry below is recomputed for the two new tests (`+"" x7`, `+0 x27`, `+1 x11`, `+5 x3`, and two new string keys). Confirming run, one time (D65 o, lead instruction): `sh scripts/check-test-edits.sh e26322f1075d828bb15171585b9a8d6b138e42d2 docs/work/phase5/nodes/WS-6.md`: `check-test-edits: ok (390 units)`, exit 0, 14.4 s.
  - Round test time: 30.8 s of test run (2.55 s + 28.2 s); 2 min 33 s wall with the builds (2 min 1.8 s + 31.2 s).

## Test logic edits

- literals crates/zygo-workspace/tests/up_slice.rs: +"" x7, +"#{pane_pid}" x1, +"#{pid}" x1, +"-u list-sessions -F #{pid}" x1, +"../4242" x1, +"0:/user.slice/capped.slice/run-p1.scope\n" x1, +"0::/user.slice/user-1000.slice/user@1000.service/a.slice/a-b.slice/run-p1.scope\n" x1, +"0::/user.slice/user-1000.slice/user@1000.service/a.slice/run-p1.scope\n" x1, +"0::/user.slice/user-1000.slice/user@1000.service/capped.slice/run-p1.scope\n" x1, +"0::/user.slice/user-1000.slice/user@1000.service/other.slice/run-p1.scope\n" x1, +"0::/user.slice/user-1000.slice/user@1000.service/xcapped.slice/run-p1.scope\n" x1, +"0|bash|1|layout|200|50|1|0|%0|0|1|{key}|{}\n" x1, +"12345678901" x1, +"12:cpu,cpuacct:/user.slice\n{IN_SLICE}" x1, +"12a" x3, +"4242" x1, +"4343" x1, +"a-b.slice" x2, +"a\u{1b}b" x1, +"case \"$sub\" in\n" x1, +"cgroup" x2, +"display-message -p -t =zygo-app:0 -- #{pane_pid}" x1, +"display-message -p -t =zygo-app:{}.{} -- #{{pane_pid}}" x1, +"kill-session" x1, +"list-sessions -F #{pid}" x1, +"no-proc" x1, +"pane.pid" x1, +"panes-zygo-app" x1, +"proc" x1, +"s" x1, +"self" x1, +"server.pid" x1, +"sock/s" x1, +"up-zygo-app" x2, +"xs" x1, +"zygo: app: its tmux server is not in slice capped.slice; run zygo down -- app, then zygo up\n" x1, +"zygo: app: loadout team (--loadout), slice capped.slice; zygo loadout show team prints it\n" x1, +"zygo: app: the tmux server is not in slice capped.slice; nothing started; if a tmux server runs already on the socket, stop it: tmux -S '{}' kill-server\n" x1, +"zygo: loadout team: slice a\\u{1b}b: must be a slice unit name, for example \"capped.slice\"; nothing started\n" x1, +"{LOADOUT_LINE}{}" x2, +"{e:?}" x1, +"{err}" x12, +"{log:?}" x5, +"{text}\n" x2, +"{},1,0" x1, +-6 x1, +0 x27, +0o700 x1, +1 x11, +2 x1, +5 x3, +58 x1, +64 x1, +65536 x1, +7 x1, +b"" x1, +b"0::/user.slice/\xff/capped.slice/run-p1.scope\n" x1, +b"9:x:/" x2, +b'\n' x2, +b'a' x2, +r##"if [ "$sub" = display-message ] && [ "$last" = '#{pane_pid}' ]; then\n  [ -f "$d/up-$s" ] || gone\n  if [ -f "$d/pane.pid" ]; then cat "$d/pane.pid"; else echo 4343; fi\n  exit 0\nfi\ncase "$sub" in\n  list-sessions)\n    ls "$d"/up-* >/dev/null 2>&1 || gone\n    if [ -f "$d/server.pid" ]; then cat "$d/server.pid"; else echo 4242; fi\n    echo 1 ;;\n  list-panes)\n    all="$*"; p=${all#*-t =}; p=${p%%:*}\n    if [ -f "$d/panes-$p" ]; then cat "$d/panes-$p"; else gone; fi ;;\n"## x1 — node WS-6: the stand-in answers list-sessions, #{pane_pid} and list-panes; fx writes cgroup files under proc_dir; 18 new slice_cgroup_ tests (16, then 2 of review round 1)

## Revert proofs

Each a scratch edit of `crates/zygo-workspace/src/up.rs` after the code commit, undone with `git checkout --` before the next:
- RP1 (`in_slice`: `path.contains(slice)` in place of a `/` part equal to the slice): `slice_cgroup_xcapped_part_is_not_the_slice` FAILED (exit 0, expected 1); 0 passed, 1 failed.
- RP2 (the item 8 cgroup check in step 6 turned off with `false &&`): `slice_cgroup_live_session_outside_the_slice_refuses_and_keeps_it` FAILED (exit 0, expected 1); 0 passed, 1 failed.
- RP3 (`in_slice`: no size limit, `read_to_end` with no `take` and no length check): `slice_cgroup_file_over_64_kib_fails` FAILED (exit 0, expected 1); 0 passed, 1 failed.
- `git status` clean after RP3.
