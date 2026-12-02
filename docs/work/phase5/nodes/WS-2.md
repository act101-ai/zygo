# WS-2 — Loadout line: `zygo up` names the loadout and its source on stderr

**Spec:** docs/specs/2026-12-01-workspace-slice-design.md WS§6.2 (without the `slice` part, which WS-5 adds), WS§9 (rows 2 and 4), WS§10 (last item), WS§12 (row "W§8.1 steps 5 to 9, step 13": the loadout line only), WS§14 (last risk), WS-G2, WS-C3, WS-D3; acceptance items 5, 6, 17; roadmap row P5-42
**Files:** `crates/zygo-workspace/src/up.rs`, `crates/zygo-workspace/src/loadout.rs`, `crates/zygo-workspace/tests/up.rs`, `crates/zygo-workspace/tests/up_all.rs`, `crates/zygo-workspace/tests/up_definition.rs`, `crates/zygo-workspace/tests/down.rs`, `crates/zygo-workspace/tests/mail_lifecycle.rs`, `crates/zygo-workspace/tests/loadout.rs`, `docs/specs/2026-11-20-workspaces-design.md`
**Consumes:** —
**Produces:** `zygo_workspace::loadout::PlanSource` (a new enum with the variants `Flag`, `DefaultLoadout`, `WorkspaceFiles`, `Fallback`), `zygo_workspace::loadout::PlanSource::word(self) -> &'static str` (gives `--loadout`, `default_loadout`, `workspace files`, `fallback`), `zygo_workspace::loadout::Plan.source: PlanSource`, `zygo_workspace::up::loadout_line(name: &str, loadout: &str, source: Option<PlanSource>, slice: Option<&str>) -> String` (`source` `None`: the restore line; the result has no `\n`; WS-2 calls it with `slice` `None`)
**Acceptance:** `cargo test -p zygo-workspace -p zygo --locked` → zero failures in the two crates; at least 7 tests named `loadout_line_…` run in `zygo-workspace` (0 tests is a fail) and all pass: the four source words of item 5 (the source `workspace files` two times: approved files, and a user `[loadout.repository]`), the unchanged stdout of item 5, the restore line and the attach with no line of item 6, and one line for each workspace of `up --all`
**Premises:** the list of tests whose expected stderr changes (WS§10, last item): a test in a file that **Files** does not list fails after the line is added → the executor changes the expected stderr of that test in this node and names the file in the pull request and in the plan of this node; no such test → no action. The enum `zygo_workspace::loadout::Source` exists (`crates/zygo-workspace/src/loadout.rs:19-27`, with the variants `Builtin`, `User`, `Repository`): it does not change, and the new enum has the name `PlanSource`

## Test logic edits

- literals crates/zygo-workspace/tests/loadout.rs: +"--loadout" x1, +"default_loadout" x1, +"fallback" x1, +"workspace files" x1 — the new test `plan_source_words` (the four source words of WS§6.2); the two changed existing tests are `builtin_solo_is_one_claude_code_pane_in_the_main_worktree` and `repository_default_set_panes_carry_job_pool_and_the_pin`: their `Plan` literals get the new field `source` (`resolve` with no name gives `DefaultLoadout`, with a name `Flag`, so the one shared `solo` value is split; `resolve_repository` gives `WorkspaceFiles`)
- literals crates/zygo-workspace/tests/up.rs: +"(fallback)" x2, +"@D" x1, +"a\u{7}p" x1, +"app" x8, +"bpp" x3, +"bt" x2, +"btmux" x1, +"loadout" x2, +"pair" x6, +"repository" x1, +"restored the saved layout" x1, +"shell" x3, +"so\nlo" x1, +"sock" x2, +"solo" x2, +"up-zygo-{name}" x1, +"x\u{1b}y" x1, +"zygo" x1, +"zygo: a\\u{07}p: restored the saved layout of loadout so\\nlo" x1, +"zygo: app is up\n" x9, +"zygo: app is up\nzygo: bpp is up\n" x1, +"zygo: app: loadout pair (--loadout); zygo loadout show pair prints it\n" x1, +"zygo: app: loadout pair (--loadout); zygo loadout show pair prints it\nzygo: tmux: injected\n" x2, +"zygo: app: loadout pair (default_loadout); zygo loadout show pair prints it\n" x2, +"zygo: app: loadout solo (fallback); zygo loadout show solo prints it" x1, +"zygo: app: loadout solo (fallback); zygo loadout show solo prints it\n" x1, +"zygo: app: loadout x\\u{1b}y (--loadout); zygo loadout show x\\u{1b}y prints it" x1, +"zygo: app: restored the saved layout of loadout solo" x1, +"zygo: app: restored the saved layout of loadout solo\n" x1, +"zygo: app: restored the saved layout of loadout solo\nzygo: tmux: injected\n" x1, +"zygo: up --all reads no repository workspace files; using solo\n" x1, +"zygo: {name}: restored the saved layout of loadout solo\n" x1, +"{SOLO_FALLBACK}{AU54}\n" x1, +"{err}" x24, +"{out}" x1, +'\n' x2, +0 x20, +0o700 x1, +1 x10, +r##"d='@D'\nprintf '%s\036' "$*" >> "$d/tmux.log"\ngone() { echo 'no server running on /tmp/zygo-none/s' >&2; exit 1; }\nskip=; sub=; tgt=; name=; id=; prev=; last=\nfor a in "$@"; do\n  if [ -n "$skip" ]; then\n    case "$prev" in\n      -t) [ -z "$tgt" ] && tgt=$a ;;\n      -s) [ -z "$name" ] && name=$a ;;\n    esac\n    skip=\n  else\n    case "$a" in\n      -V) echo 'tmux 3.4'; exit 0 ;;\n      -S|-t|-F|-s|-c|-x|-y|-n|-e) skip=1 ;;\n      -*) ;;\n      *) [ -z "$sub" ] && sub=$a ;;\n    esac\n  fi\n  [ "$prev" = @zygo-ws ] && id=$a\n  prev=$a; last=$a\ndone\nif [ "$sub" = new-session ]; then s=$name; else s=${tgt#=}; s=${s%%:*}; fi\ncase "$sub" in\n  new-session) printf '%s' "$id" > "$d/ws-$s"; : > "$d/up-$s"; echo 0 ;;\n  has-session) [ -f "$d/up-$s" ] || gone ;;\n  show-options) [ -f "$d/up-$s" ] || gone; cat "$d/ws-$s" ;;\n  display-message)\n    [ -f "$d/up-$s" ] || gone\n    case "$last" in\n      '#{socket_path}') echo "$d/sock/s" ;;\n      '#{pane_id}') echo '%0' ;;\n      *) gone ;;\n    esac ;;\n  split-window) echo '%1' ;;\n  new-window) echo 1 ;;\n  list-panes) gone ;;\n  kill-session) rm -f "$d/up-$s" ;;\nesac\nexit 0"## x1, -"zygo: tmux: injected\n" x5, -"{AU54}\n" x1 — the new section "the loadout line": the build stand-in tmux (WS-2 D-e) and twelve tests `loadout_line_…` (WS§13 items 5 and 6, `up --all` with a restore and with no pane (fallback, default `repository`, default `pair`), `--reset`, the escape; review round 1 M1 and L2); the changed existing tests are the ignored live tests whose full expected stderr after `new-session` now starts with the loadout line (WS§10, last item): `socket_with_a_dollar_kills_the_new_session`, `repair_after_a_failure_after_new_session`, `the_server_of_tmux_env_is_written_before_new_session`, `repair_reports_a_pane_that_died_during_the_hold`, `repair_holds_the_panes_it_creates_and_reports_them` and `stopped_repair` (the helper of `a_repair_that_stops_in_the_middle_releases_every_window` and `a_repair_whose_new_window_fails_releases_that_window`)
- literals crates/zygo-workspace/tests/up_definition.rs: +"@D" x1, +"are not approved on this machine" x1, +"bt" x1, +"btmux" x1, +"repository" x3, +"shell" x1, +"sock" x2, +"zygo: app is up\n" x5, +"zygo: app: loadout repository (--loadout); zygo loadout show repository prints it\n" x1, +"zygo: app: loadout repository (default_loadout); zygo loadout show repository prints it\n" x1, +"zygo: app: loadout repository (workspace files); zygo loadout show repository prints it\n" x1, +"zygo: app: loadout solo (fallback); zygo loadout show solo prints it\n" x1, +"{err}" x11, +0 x5, +0o700 x1, +1 x6, +b"version = 1\n" x5, +r##"d='@D'\nprintf '%s\036' "$*" >> "$d/tmux.log"\ngone() { echo 'no server running on /tmp/zygo-none/s' >&2; exit 1; }\nskip=; sub=; tgt=; name=; id=; prev=; last=\nfor a in "$@"; do\n  if [ -n "$skip" ]; then\n    case "$prev" in\n      -t) [ -z "$tgt" ] && tgt=$a ;;\n      -s) [ -z "$name" ] && name=$a ;;\n    esac\n    skip=\n  else\n    case "$a" in\n      -V) echo 'tmux 3.4'; exit 0 ;;\n      -S|-t|-F|-s|-c|-x|-y|-n|-e) skip=1 ;;\n      -*) ;;\n      *) [ -z "$sub" ] && sub=$a ;;\n    esac\n  fi\n  [ "$prev" = @zygo-ws ] && id=$a\n  prev=$a; last=$a\ndone\nif [ "$sub" = new-session ]; then s=$name; else s=${tgt#=}; s=${s%%:*}; fi\ncase "$sub" in\n  new-session) printf '%s' "$id" > "$d/ws-$s"; : > "$d/up-$s"; echo 0 ;;\n  has-session) [ -f "$d/up-$s" ] || gone ;;\n  show-options) [ -f "$d/up-$s" ] || gone; cat "$d/ws-$s" ;;\n  display-message)\n    [ -f "$d/up-$s" ] || gone\n    case "$last" in\n      '#{socket_path}') echo "$d/sock/s" ;;\n      '#{pane_id}') echo '%0' ;;\n      *) gone ;;\n    esac ;;\n  split-window) echo '%1' ;;\n  new-window) echo 1 ;;\n  list-panes) gone ;;\n  kill-session) rm -f "$d/up-$s" ;;\nesac\nexit 0"## x1 — a copy of the build stand-in and four new tests `loadout_line_…`: the source `workspace files` for approved files and for a user `[loadout.repository]`; a named `repository` keeps `--loadout` or `default_loadout` (WS-2 D-c); `fallback` after workspace files that are not approved (review round 1 M1); no existing test changes

## Plan

Checkout: `/home/kagemartin/Work/zygo/.claude/worktrees/phase-5/.worktrees/phase5/WS-2` (`$C` below), branch `phase-5--WS-2`.
Parent: `765ad42e81634121286280fb6934276ae3d3541d`.
Every test command runs with `TMPDIR=/home/kagemartin/.cache/zygo-test-tmp` (`$T` below). No `cd`; use `--manifest-path`, `git -C` and `env -C`.

### Premises

| # | Premise | Result | Evidence |
|---|---|---|---|
| P1 | The tests whose expected stderr changes are only in the files of the Files line. A test in another file that fails → change it in this node, name it here and in the pull request. | Holds (static read). Step 8 confirms it with a run. | No test outside the Files line compares the full stderr of an `up` that makes a session. `crates/zygo/tests/workspace_restore.rs:1201-1209`, `:1225`, `:1239`, `:1255`, `:1261`, `:1284`, `:1292`, `:1308-1310` compare the full stderr only for refusals before step 9. `crates/zygo/tests/workspace_mail.rs:290` is the stderr of `mail watch`. The other `zygo` crate tests that run `up` check only the exit code or use `contains` / `matches().count()`. In `zygo-workspace`, `tests/admin.rs`, `tests/state.rs`, `tests/pane_kind.rs` call no `up` run (only `up::testing::hook`, `fresh_member`, `loadout_pane`). |
| P2 | `zygo_workspace::loadout::Source` exists with `Builtin`, `User`, `Repository`; it does not change; the new enum is `PlanSource`. | Holds | `crates/zygo-workspace/src/loadout.rs:18-27` (derive at :18, enum at :19-27). Users: `loadout.rs:117-125` (`list`), `crates/zygo/src/cmd/loadout.rs:13`, `:403-405`. |

Spec references, checked against the live code:

- `loadout::Plan`: `loadout.rs:71-78` (spec: `:72-78`). Holds.
- `choose`: `up.rs:1108-1160` (spec: `:1107-1160`; the doc comment is `:1103-1107`). The four source branches: flag or user key `:1115-1121`; `--all` fallback `:1124-1130`; approved files `:1136-1145` (shadowed by a user `[loadout.repository]`: `:1137-1139`); fallback `:1153`, `:1158-1159`. Holds, lines moved by one.
- WS-C3, stdout only `is up` and AU100: `up.rs:4`, `attach_step` `up.rs:1363-1399`, `run_all` `up.rs:2008-2010`. Holds.
- WS-1 (#338, `dfb7e487`) and EN-7 (#358, `86479519`) are in the parent. `taken_keys` is `up.rs:1165-1171`. The keep-running line is in `down.rs:1533`, not in `up.rs`; WS-2 does not touch it.
- Step 9 `new_session`: `up.rs:1723-1741`; `NEW_SERVER` line `:1742-1744`; hook `after_new_session` `:1745`. Live-session return (no line): `up.rs:1490-1516`. Restore or loadout plan choice: `up.rs:1518-1527`. Internal `Plan`: `up.rs:952-968`; `loadout_plan` `:1174-1223`; `restore_plan` `:1226-1237`.

### File overlap with EN-3

None. EN-3 Files: `crates/zygo-launch/src/launcher.rs`, `crates/zygo/src/cmd/member.rs`, `crates/zygo-workspace/src/enlist.rs`, `crates/zygo/tests/auto_enlist.rs`, `crates/zygo-launch/tests/stub_member.rs`, `crates/zygo/tests/workspace_member.rs`, `docs/specs/2026-11-30-auto-enlistment-design.md`. WS-2 touches none of them. (WS-5 shares `up.rs` and the `up*` tests, but WS-5 depends on WS-2 through WS-4.)

### Decisions for the lead

The lead accepted each recommendation (D-a to D-f).

- **D-a. Where the line is printed.** Recommendation: in step 9, directly after `new_session` succeeds and after the `NEW_SERVER` line (`up.rs:1742-1744`), before `fire(..., "after_new_session")`. WS§6.2 says "after the session exists". A later failure of steps 9 to 12 then leaves the line on stderr; the line is still true (that loadout was used). Alternative: print it at the end of step 12, before step 13 (only on success). The tests of `up_definition.rs` (stand-in tmux with a failing `new-session`) do not change with either choice.
- **D-b. How `Plan.source` gets its value.** Recommendation: `plan_of` takes a `source: PlanSource`; `resolve` gives `Flag` for `Some(name)` and `DefaultLoadout` for `None`; `resolve_repository` gives `WorkspaceFiles`; `choose` sets the final value at each return (`Plan { source, ..plan }`). The public signatures of `resolve` and `resolve_repository` do not change. Alternative: a new `source` argument of `resolve` (signature change; only `up.rs` and `tests/loadout.rs` call it).
- **D-c. Source of an explicit `repository`.** `--loadout repository` and `default_loadout = "repository"` (approved files, or a user `[loadout.repository]`) take the source of the choice: `--loadout` or `default_loadout`. `workspace files` only when no name was given (`up.rs:1136-1145`, the shadowed branch included). Recommendation: as written; WS§6.2 says the source is why `choose` took the name.
- **D-d. Escape the workspace name.** WS§6.2 escapes the loadout name and the slice. Recommendation: `esc` the workspace name too, as the pane line of WS-1 does (no change for a valid name).
- **D-e. The CI seam for a full `up`.** Every test of `tests/up.rs` and `tests/up_all.rs` that makes a session is `#[ignore]` (real tmux, or "stand-in tmux under the fixed 2 s tmux bound"). The acceptance needs at least 7 `loadout_line_…` tests that run in CI. Recommendation: a "build stand-in" tmux script (`/bin/sh`, no server) in the test file, as `tests/up_definition.rs` does in CI with its stand-in (0 ignored tests). It answers: `-V` → `tmux 3.4`; `has-session` → "can't find session" until a marker file exists, then 0; `display-message #{pid}` → "no server running"; `new-session -P -F #{window_index}` → `0` and writes the marker; `display-message #{socket_path}` → a path in a 0700 folder of the test; `show-options @zygo-ws` → the id; `split-window` / `new-window` with `-P` → a pane id / window index; `list-panes` → exit 1 (the cwd wait of step 12 then ends at once: `up.rs:1843-1852`, `Err(_) => true`, so no clock and no sleep); every other call → exit 0. The snapshot then fails with "final snapshot not saved", which the tests do not compare in full. No test compares a time. Alternative (fallback, if the full run cannot finish): the stand-in answers only `new-session`, and the `after_new_session` hook stops the run; this covers the source words, the restore line and the attach case (7 tests), but the "stdout unchanged" and `up --all` items then need ignored live tests.
- **D-f. Ignored tests.** The acceptance command does not run the `#[ignore]` tests, but their expected stderr can change. Recommendation: step 8 also runs `--include-ignored` for `up`, `up_all`, `down`, `mail_lifecycle` on the executor machine (tmux 3.8 is at `/usr/bin/tmux`), and each failure that is only the new line is a test logic edit in this node.

### Steps

Each step names its files. All files are on the Files line, except the node file `docs/work/phase5/nodes/WS-2.md` (the "Test logic edits" section and the plan; work-graph bookkeeping).

#### 1. Baseline

Files: none.

```
TMPDIR=$T cargo test --manifest-path $C/Cargo.toml -p zygo-workspace -p zygo --locked --no-fail-fast 2>&1 | grep -E "^test result|FAILED|panicked" > $T/WS-2-base.txt
```

Check: each `test result` line has `0 failed`. Keep the file for step 8.

#### 2. Red: `PlanSource` and `Plan.source` (tests)

Files: `crates/zygo-workspace/tests/loadout.rs`.

- New test `plan_source_words`: `PlanSource::Flag.word() == "--loadout"`, `DefaultLoadout` → `"default_loadout"`, `WorkspaceFiles` → `"workspace files"`, `Fallback` → `"fallback"`.
- Add `source` to the two `Plan` literals: `:57` (`solo`) and `:251` (`repository`, `PlanSource::WorkspaceFiles`). With D-b, `resolve(.., None, ..)` gives `DefaultLoadout` and `resolve(.., Some("solo"), ..)` gives `Flag`: the test at `:57-62` asserts the two plans with their own source (the one shared `solo` value is split). Test logic edit.

Check (fails to compile: red):
```
TMPDIR=$T cargo test --manifest-path $C/Cargo.toml -p zygo-workspace --locked --test loadout
```

#### 3. Green: `PlanSource`

Files: `crates/zygo-workspace/src/loadout.rs`.

- `pub enum PlanSource { Flag, DefaultLoadout, WorkspaceFiles, Fallback }` (`Debug, Clone, Copy, PartialEq, Eq`), with `pub fn word(self) -> &'static str`. Doc: why `choose` took the name, not where the loadout is defined (WS§6.2). `Source` does not change.
- `Plan.source: PlanSource`; `plan_of` takes it (D-b).

Check:
```
TMPDIR=$T cargo test --manifest-path $C/Cargo.toml -p zygo-workspace --locked --test loadout
```
Pass, 0 failed.

#### 4. Red: `loadout_line` text

Files: `crates/zygo-workspace/tests/up.rs` (new section "loadout line", not ignored).

- `loadout_line_gives_the_two_forms`: `loadout_line("app", "solo", Some(PlanSource::Fallback), None)` == `"zygo: app: loadout solo (fallback); zygo loadout show solo prints it"`; `source None` == `"zygo: app: restored the saved layout of loadout solo"`; no `\n` in either.
- `loadout_line_escapes_state_values`: a loadout name and (D-d) a workspace name with a control character are escaped by `zygo_core::esc`.

Check (fails to compile: red):
```
TMPDIR=$T cargo test --manifest-path $C/Cargo.toml -p zygo-workspace --locked --test up loadout_line_
```

#### 5. Green: `loadout_line`

Files: `crates/zygo-workspace/src/up.rs`.

- `pub fn loadout_line(name: &str, loadout: &str, source: Option<PlanSource>, slice: Option<&str>) -> String`. `Some(s)`: `zygo: <name>: loadout <l> (<s.word()>)[, slice <slice>]; zygo loadout show <l> prints it`. `None`: `zygo: <name>: restored the saved layout of loadout <l>[, slice <slice>]`. `esc` on name (D-d), loadout and slice. No `\n`.

Check:
```
TMPDIR=$T cargo test --manifest-path $C/Cargo.toml -p zygo-workspace --locked --test up loadout_line_
```
2 passed.

#### 6. Red: the line in `up` runs (CI tests)

Files: `crates/zygo-workspace/tests/up.rs`, `crates/zygo-workspace/tests/up_definition.rs`. Seam: D-e.

In `tests/up.rs` (build stand-in, a repository from `repo()`, `serial()`):

1. `loadout_line_fallback_on_a_first_up`: `up --no-attach`, no flag: stdout == `"zygo: app is up\n"` (WS-C3, item 5: stdout does not change); stderr has `"zygo: app: loadout solo (fallback); zygo loadout show solo prints it\n"` once; stdout has no `loadout`.
2. `loadout_line_names_the_flag`: `opts.loadout = Some("pair")` → `(--loadout)`.
3. `loadout_line_names_default_loadout`: `default_loadout_set = true`, `config.workspace.default_loadout = "pair"` → `(default_loadout)`.
4. `loadout_line_restore_after_the_server_is_gone`: second `up` after the marker file is removed (session gone, state has panes): stderr has `"zygo: app: restored the saved layout of loadout solo\n"` once and no `(fallback)` (item 6).
5. `loadout_line_not_printed_on_attach`: second `up` while the marker exists (live session, `@zygo-ws` = id): exit 0, stdout `"zygo: app is up\n"`, stderr has no `loadout` (item 6).
6. `loadout_line_once_for_each_workspace_of_up_all`: two restorable workspaces (`down_all` set, session gone) → `up --all`: each has its restore line once, stdout has the two `is up` lines.

In `tests/up_definition.rs` (its `Fx`, with `f.o.tmux` set to a copy of the build stand-in):

7. `loadout_line_workspace_files_from_approved_files`: approved `.zygo/workspace.toml`, no name → `(workspace files)` with loadout `repository`.
8. `loadout_line_workspace_files_for_a_user_repository_loadout`: approved files and a user `[loadout.repository]` (the shadowed branch) → `(workspace files)`.

Check (red: the line is not printed yet):
```
TMPDIR=$T cargo test --manifest-path $C/Cargo.toml -p zygo-workspace --locked --test up --test up_definition loadout_line_
```
The 8 new run tests fail on the stderr assert; tests 1-2 of step 4 pass.

#### 7. Green: print the line

Files: `crates/zygo-workspace/src/up.rs`.

- Internal `Plan` (`up.rs:952`) gets `source: Option<PlanSource>`: `loadout_plan` sets `Some(plan.source)`, `restore_plan` sets `None`.
- `choose` sets the source at each return (D-b, D-c): flag or user key early return (`:1117-1121`) → `Flag` when `opts.loadout` is set, else `DefaultLoadout`; `--all` branch (`:1124-1130`) → `Fallback`; approved files (`:1137-1144`) → `WorkspaceFiles` when no name was given, else the explicit source; `:1153` and `:1159` → `Fallback`.
- In step 9 (D-a): after the `NEW_SERVER` line, `say(err, &loadout_line(&name, &plan.loadout, plan.source, None))`. `up --all` gets one line for each workspace through `up_target`. The live-session return of step 6 prints nothing.
- Module doc `up.rs:1-4`: name the loadout line as a line of `err`.

Check:
```
TMPDIR=$T cargo test --manifest-path $C/Cargo.toml -p zygo-workspace --locked --test up --test up_definition --test loadout
```
0 failed; the 10 `loadout_line_…` tests pass.

#### 8. Tests whose expected stderr changes (P1)

Files: only the tests that fail, expected on the Files line: `tests/up.rs`, `tests/up_all.rs`, `tests/up_definition.rs`, `tests/down.rs`, `tests/mail_lifecycle.rs`. A failing test in another file: change it, and add the file to the plan, the "Test logic edits" section and the pull request (P1 action).

```
TMPDIR=$T cargo test --manifest-path $C/Cargo.toml -p zygo-workspace -p zygo --locked --no-fail-fast 2>&1 | grep -E "^test result|FAILED|panicked"
TMPDIR=$T cargo test --manifest-path $C/Cargo.toml -p zygo-workspace --locked --no-fail-fast --test up --test up_all --test down --test mail_lifecycle -- --include-ignored 2>&1 | grep -E "^test result|FAILED|panicked"
```
Compare with `$T/WS-2-base.txt` (the second command: compare with the same command at the parent, run in a scratch worktree of `765ad42e`, when an ignored test fails for a reason other than the new line). Change only an expected stderr that the new line breaks. Check: both commands give 0 failed (the ignored run: no failure that the line causes; name any other failure in the report).

#### 9. Base spec

Files: `docs/specs/2026-11-20-workspaces-design.md`.

- W§8.1 step 9 (`:375`): one sentence: after the session exists, `up` prints the loadout line of WS§6.2 to stderr (a loadout plan: the loadout and its source; a restore plan: the restore line); stdout does not change (WS-C3). Step 13 (`:379`): no line when `up` only attaches.
- One change-log line (WS-2, WS§12 row "W§8.1 steps 5 to 9, step 13": the loadout line only).

Check:
```
grep -n "loadout line" $C/docs/specs/2026-11-20-workspaces-design.md
```
At least 2 hits (step 9 and the change log).

#### 10. Format, scan, acceptance

Files: none (format fixes only in the files above).

```
cargo fmt --manifest-path $C/Cargo.toml --all --check
TMPDIR=$T cargo test --manifest-path $C/Cargo.toml -p zygo-scan --locked --test forbidden_content
TMPDIR=$T cargo test --manifest-path $C/Cargo.toml -p zygo-workspace -p zygo --locked
TMPDIR=$T cargo test --manifest-path $C/Cargo.toml -p zygo-workspace --locked loadout_line_ 2>&1 | grep -cE "^test .*loadout_line_.* \.\.\. ok$"
```
Check: fmt clean; 0 failed in each `test result`; the count is at least 7 (expected 10) and no `loadout_line_` test is `ignored`.

#### 11. Test logic edits (node file)

Files: `docs/work/phase5/nodes/WS-2.md` (outside the Files line: work-graph bookkeeping).

Commit the code (trailers `Zygo-Session`, `Zygo-Work: WS-2`). Expected existing-test changes: `tests/loadout.rs` (`builtin_solo_is_one_claude_code_pane_in_the_main_worktree`, `repository_…` `Plan` literal at `:251`) and each test of step 8. Run the check on a clean tree, copy its lines into a "## Test logic edits" section (form as in `nodes/WS-1.md:10-14`, with one reason for each file), commit, and run it again:

```
git -C $C status --porcelain
env -C $C sh scripts/check-test-edits.sh 765ad42e81634121286280fb6934276ae3d3541d docs/work/phase5/nodes/WS-2.md
```
Check: `status` empty; the script exits 0.

#### 12. Last check

```
env -C $C python3 -m unittest discover -s scripts/ci -p '*_test.py'
```
Check: `OK`.

### Golden files

None changes. WS-2 changes no `VERB_SPECS`, no help text, no tool description and no embedded plugin file.

### Pull request notes

Body holds `Refs #28` and no closing keyword (D3, WS§13 item 17). Name each test file of step 8 whose expected stderr changed.
