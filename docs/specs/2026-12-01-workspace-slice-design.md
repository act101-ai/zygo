# zygo: workspace pane line and loadout slice — design

**Status:** proposed 2026-12-01; approved by the operator 2026-12-01 (pull request merged)
**Date:** 2026-12-01
**Release:** roadmap rows P5-42 and P5-43 (`docs/roadmap/phase-5.md`). The rows go to the rendezvous branch `phase-5` (roadmap, "Plan of work" item 4).
**Base specs:** `docs/specs/2026-11-20-workspaces-design.md` (`W§n`; W-C3, OP5, AU15, AU17, AU62, AU73, AU93, AU100, W§8.1, W§8.2, W§11). `WS§n` is a section of this document.
**Source:** issue #28 of the repository, and its triage (WS§1).

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it. Code references are `file:line` at commit `9cacdc69` (`main`, 2026-12-01).

---

## 1. Intent

Issue #28 reports an incident and gives causes that the reporter assumed. The triage (2026-12-01) read the code and ran the tmux commands on a private socket. Its results:

| Symptom | Cause | Evidence |
|---|---|---|
| A workspace pane looked like a bare terminal after the agent ended. | The pane becomes a shell by the spec (AU15, W§8.2 step 8). A clean exit and a signal exit print nothing (`exit_lines`, `crates/zygo/src/cmd/member.rs:673-703`). zygo sets no pane title. | code and spec |
| A script's `tmux new-session` in that shell made its session on the workspace's tmux server. | tmux sets `TMUX` in each pane, and a tmux client with no `-S` and no `-L` uses the socket of `TMUX`. zygo keeps `TMUX` on purpose: a hand start reads it (`crates/zygo/src/cmd/member.rs:963`, AU93). | test: the same occurred on a private named socket |
| The panes of the script ran outside the slice that `systemd-run --scope --slice=…` named. | tmux starts each pane from the **server**, in the slice of the server. `systemd-run` held only the tmux client, which ends immediately. | the triage run reported the cgroup paths, and a control in which a server that was started inside a slice kept each pane in that slice; that experiment has no record in the repository. The record of premise PW18 (`fixtures/tmux/pw18.txt`) shows only the case that the design builds: a server that `systemd-run` starts in the slice, with its panes in the slice |
| `tmux attach` gave `sessions should be nested with care`. | The attach ran in a pane of the server that it contacted. | test: the exact message |

What the triage refuted:

- **A zygo-owned socket for each workspace does not prevent the capture.** `TMUX` holds the socket path, so a plain `tmux` in a pane joins the server on a named socket too.
- **`zygo up` gives no passthrough because of the loadout `solo`, and nothing more.** `zygo loadout show`, `zygo loadout list` and the `config check` warning `unknown profile` exist (`crates/zygo/src/cmd/loadout.rs:354-470`, `crates/zygo-config/src/check.rs:335-337`). A `solo` pane applies the user's default profile (`crates/zygo-config/src/profile.rs:29-32`). Passthrough drops a profile in each launch (`crates/zygo-launch/src/launcher.rs:412-417`). What is missing: `zygo up` does not say which loadout it used.
- **A session that zygo did not make is not "a silent v1 launch".** In a git repository, `zygo claude` there is a direct member of the repository's workspace (W-C6, OP9).

The operator's need **(operator, 2026-12-01)**: a layout of several agents under a resource limit, defined in a loadout. Today the limit needs an external launcher, and that launcher was the place of the incident.

## 2. Goals

- **WS-G1** A person who looks at a pane after its agent ended sees that the pane is a shell of a workspace, and that `tmux` commands there go to the workspace's server.
- **WS-G2** `zygo up` says which loadout it used.
- **WS-G3** A loadout can name a systemd slice. Each process of each pane of that workspace then runs in the slice.
- **WS-G4** `zygo up` never starts a workspace with a slice outside its slice, and never attaches to one, with no message.

## 3. Non-goals

- A verb that adopts a tmux session that zygo did not make **(operator, 2026-12-01)**. Automatic enlistment covers an agent in such a session.
- A zygo-owned socket for a workspace with no slice (WS§1; AU62 and the rejected alternative of W:613 stay).
- The removal of `TMUX` from the shell of a pane (it breaks AU93).
- Resource limits in zygo's config. The user owns the slice unit and its limits.
- A slice for one pane or one window.
- A slice in a repository workspace file (`.zygo/workspace.toml`).
- Platforms with no systemd user manager.
- A change to passthrough or to profiles.

## 4. Constraints

- **WS-C1** W-C3: zygo sets tmux options and hooks only on its own sessions.
- **WS-C2** AU62: each tmux call for a workspace passes `-S <tmux_socket>`; the socket and its folder are private.
- **WS-C3** `zygo up` writes only `zygo: <name> is up` and the AU100 line to stdout (`crates/zygo-workspace/src/up.rs:4`). A script can read stdout.
- **WS-C4** No CI test needs a systemd user manager or a tmux server of the machine.
- **WS-C5** The state file keeps fields that a zygo does not know (AU78, `crates/zygo-workspace/src/state.rs:64-65`). A new field is additive.

## 5. Terms

- **Pane line**: the line of WS§6.1.
- **Loadout line**: the line of WS§6.2.
- **Slice**: a systemd slice unit of the user manager (for example `capped.slice`).
- **Own socket**: a tmux socket path that zygo chooses for one workspace (WS§6.3).

## 6. Decided approach

### 6.1 The pane line (P5-42)

**Decision (operator, 2026-12-01).** Before the pane becomes a shell, `zygo ws run` prints:

```
zygo: <kind> ended; this pane is now a shell in workspace <name> (tmux session <session>); tmux commands here go to that server
```

The details **(author)**:

- `<kind>` is `claude` or `opencode` (`verb(rec.launch.kind)`, as the exit lines use). `<name>` is the workspace name and `<session>` is `tmux_session`, both from the state that `run_cmd` read (`crates/zygo/src/cmd/ws.rs:343`). The name goes through `zygo_core::esc`.
- The line goes to stderr with `print_err`, as the exit lines do.
- **When.** For each exit of an agent that was spawned: a clean exit, an exit with a code that is not 0, a signal exit, and a resume that failed fast (`Exit::Ended` and `Exit::Resumable`, `member.rs:434-445`). When an exit line of W§8.2 step 7 is printed too, the pane line is after it. The operator named the clean exit and the signal exit; the other exits have the same pane, so they get the line too.
- **When not.** `Exit::NotStarted` (its own line says that the launch failed); a shell pane (`--shell`); each path of `run_cmd` that opens the shell with no launch (`ws.rs:346-397`); a hand-started member, which has no step 8 (W:397).
- **Where.** `launch_member` (`ws.rs:422`) discards the outcome of the launch today. It gives `run_cmd` the exit class that the member wrapper computed (`classify` is not called a second time), or "no launch" for its two returns that start no agent (`ws.rs:428-431`, `:447-451`). `run_cmd` prints the pane line directly before the last `exec_shell` (`ws.rs:400`). The texts of `exit_lines` do not change.

### 6.2 The loadout line (P5-42) **(author)**

When `zygo up` makes the tmux session of a workspace (W§8.1 step 9), it prints one line to stderr, after the session exists:

| Case | Line |
|---|---|
| A loadout was applied (a new workspace, or `--reset`) | `zygo: <name>: loadout <loadout> (<source>)[, slice <slice>]; zygo loadout show <loadout> prints it` |
| A saved layout was restored | `zygo: <name>: restored the saved layout of loadout <loadout>[, slice <slice>]` |

- `<source>` says why `choose` took the name (`crates/zygo-workspace/src/up.rs:1107-1160`), not where the loadout is defined. It is one of: `--loadout` (the flag); `default_loadout` (the user key, `:1114`); `workspace files` (the name `repository`, because the default branch has approved workspace files, `:1136-1144`; also when a user `[loadout.repository]` takes the place of the files); `fallback` (the name `solo`, each other branch, `:1124-1127`, `:1152-1158`). `loadout::Plan` gets a field for it (`crates/zygo-workspace/src/loadout.rs:72-78`).
- The loadout name and the slice go through `zygo_core::esc`: the restore line prints values of the state file.
- The `slice` part is present when the workspace has a slice (WS§6.3).
- No line when `up` only attaches to a live session.
- `up --all` prints the line for each workspace that it starts.
- Stdout does not change (WS-C3).

### 6.3 The slice of a loadout (P5-43)

**Decision (operator, 2026-12-01).** A loadout can name a slice. The design below is the author's.

**The key.**

```toml
[loadout.team]
slice = "capped.slice"
[[loadout.team.window]]
...
```

- `Loadout` gets `slice: Option<String>` (`crates/zygo-config/src/schema.rs:888-892`). It is a key of the loadout, not of a pane: a slice applies to a tmux server (WS§1).
- Loadouts are user config only (W:528). The repository workspace file refuses each key that it does not list (`crates/zygo-config/src/repo_def/shape.rs:92-110`); it does not list `slice`.
- **The value.** One or more parts of `[A-Za-z0-9_]`, joined by one `-`, then `.slice`; 64 characters at most. Thus no `-` is first, last or double. `zygo config check` gives the error `loadout.<name>.slice`: `must be a slice unit name, for example "capped.slice"` for each other value. `zygo up` checks the value by the same function (item 3 below); a bad value is exit 2 with `zygo: loadout <name>: slice <value>: must be a slice unit name, for example "capped.slice"; nothing started`.
- zygo gives the slice no limit. The user makes the slice unit with its limits (for example `~/.config/systemd/user/capped.slice`). The limits apply to the slice, not to the scope of one process (WS§1).

**The state.** `workspace.json` gets the optional field `slice` (WS-C5). `up` writes it with `loadout`, in the same write (W§8.1 step 8; `up.rs:1562-1566`), when it applies a loadout: the slice of the loadout, or no field. A restore uses the stored value and does not read the config, as it does for the layout (W:281).

**The server.** A workspace with a slice has a tmux server of its own, which zygo starts inside the slice. The step numbers are those of W§8.1 and of `build` (`crates/zygo-workspace/src/up.rs:1405`).

1. **The inputs.** The library reads no environment (`up.rs:3`). `UpOpts` (`up.rs:73-90`) gets two fields that the binary fills: `runtime_dir: Option<PathBuf>` (the value of `XDG_RUNTIME_DIR`) and `systemd_run: Option<PathBuf>`. The binary finds `systemd-run` as it finds tmux (`find_tmux`, `crates/zygo/src/cmd/mod.rs:110-113`): by its name in the absolute entries of `PATH`. On a platform that is not Linux it gives `None` with no search.
2. **The slice of this `up`.** When `up` applies a loadout (`use_loadout`, `up.rs:1505`), it is the slice of the loadout. Else it is the `slice` of the state.
3. **The checks before a write.** They run directly after step 7 gives the plan (`up.rs:1514`), before the rename of a bad state file, before the `--reset drops` lines and before the step 8 write. Each one applies only when this `up` has a slice. In this order:
   - the value check of "The key" (exit 2);
   - `systemd_run` is `None`: exit 2 with `zygo: <name>: slice <slice> needs systemd-run, which is not found; nothing started`;
   - `runtime_dir` is `None`, is not absolute, is not a folder that exists, or the own socket path is longer than 100 bytes: exit 1 with `zygo: <name>: slice <slice> needs a runtime folder (XDG_RUNTIME_DIR) for the tmux socket; nothing started`;
   - the checks that each socket path gets: `check_path` (AU54; exit 2 with its line) and `socket_is_private(<own socket>, true)` (AU62; exit 1 with its line). The second makes the folder `zygo` with mode 0700.
4. **The own socket** is `<runtime_dir>/zygo/tmux-<workspace id>.sock`.
5. **The socket in the state (step 8).** The rule of today stays for an `up` with no slice: a saved socket is never replaced and never removed (`up.rs:1631-1634`). Thus a workspace that had a slice keeps its own socket after a `--reset` to a loadout with no slice; its server then starts on that socket with no wrapper. For an `up` with a slice, the step 8 write sets `tmux_socket` to the own socket, also when another socket was saved, and the AU62 check of the `$TMUX` socket (`up.rs:1546-1550`) is not made, because that socket is not used. The undo (`up.rs:1650-1668`) puts `tmux_socket` and `slice` back to the values that they had before the step 8 write; the flag `stored_socket` becomes the value from before. `loadout` is not put back, as today.
6. **The start (step 9).** `Tmux` gets a wrapper for the start of a server: an argument list that goes before the tmux program, set on the value that step 9 makes (`mux9`, `up.rs:1683`) and on no other value. `Tmux::new_session` (`crates/zygo-workspace/src/mux/tmux.rs:337-361`) then starts the first item of the list with the rest of the list, then the tmux program, `-S`, the socket and the arguments of today. `NewSession` and the trait `Multiplexer` do not change. `new_session` is the only call that can start a server (`up.rs:1710`). For an `up` with a slice the list is:

   ```
   <systemd-run> --user --scope --quiet --expand-environment=no --slice=<slice> --
   ```

   and `TMUX` and `TMUX_PANE` are removed from the environment of that call. `--expand-environment=no` is necessary: with `--scope`, `systemd-run` expands `${NAME}` in the arguments by default, and the tmux arguments hold the path of the main worktree and the argument list of the pane. The option exists from systemd 254; with an older systemd the start fails with the line below. A failure of this call is printed as `zygo: <name>: cannot start the tmux server in slice <slice>: <text>`, not as a tmux error (`up.rs:1713`), and the start is undone as for each failed start.
7. **The check after the start (WS-G4).** `up` reads the process id of the server (`list-sessions -F '#{pid}'`, as `Tmux::server_pid` does, `crates/zygo-workspace/src/mux/tmux.rs:226-233`; `up` and `down` call it) and the process id of the first pane (`display-message -p -t <first pane> '#{pane_pid}'`). It reads `/proc/<pid>/cgroup` of each. A process is in the slice when a line of its file has a path with a part that equals `<slice>` after a part `user@<uid>.service` (the slice is below the user manager; D4 of `docs/work/phase8/decisions.md`). When one of the two is not in the slice, or a read fails, `up` kills the session and undoes the start, as it does when the AU62 check fails after the start (`refuse`, `crates/zygo-workspace/src/up.rs:1954-1957`; the slice check, `:1964-1976`), and exits 1 with:

   ```
   zygo: <name>: the tmux server is not in slice <slice>; nothing started; if a tmux server runs already on the socket, stop it: tmux -S '<socket>' kill-server
   ```

8. **A live session (steps 5 and 6).** Each `up` of a workspace whose state has a `slice` makes the check of item 7 also when it finds a live session of the workspace: after the repair of step 5 and before the attach of step 6 (`crates/zygo-workspace/src/up.rs:1647-1662`). When the check fails, `up` starts nothing, kills nothing, and exits 1 with `zygo: <name>: its tmux server is not in slice <slice>; run zygo down -- <name>, then zygo up`. This covers an `up` that ended between the start and the check, a build that the repair completes (`crates/zygo-workspace/src/repair.rs:174-283`), and a server that an older zygo started with no wrapper from a state that holds `slice`.
9. **A restore** (the server is gone, the state exists) uses the same step 9 with the stored slice.
10. **A slice that changed in the config** has no effect on a workspace until `--reset`, as for each loadout key.

**Nested slices.** A name `a-b.slice` is a child of `a.slice` in systemd, and the limits of both apply. The value rule permits it.

### 6.4 Owners of state

| State | Owner | Readers |
|---|---|---|
| `slice` of a loadout | user config | `up` (when it applies a loadout), `config check`, `loadout show` |
| `slice` of a workspace | `workspace.json`, written by `up` step 8 | `up` (restore), the loadout line |
| `tmux_socket` | `workspace.json`, as today | each tmux call |
| The own socket file | the tmux server | tmux clients |
| The limits of a slice | the user's slice unit | systemd |

### 6.5 Flows and hostile input

- **Normal path.** `zygo up --loadout team`: the plan has a slice; step 8 writes `slice` and the own socket; step 9 starts the server through `systemd-run`; the check passes; the loadout line is printed; the attach follows.
- **A failure partway.** `systemd-run` fails or is not found: `new_session` fails, or the search fails before it; nothing is started and the state is undone as for each failed start. The check after the start fails: the session is killed and the start is undone.
- **Two actors.** Two `up` calls for one workspace: the workspace lock of today applies. A person makes a session on the own server while the workspace runs: it is in the slice; after `zygo down` it keeps the server, and the next `up` joins that server, which is in the slice, so the check passes.
- **Each other entry.** `up --all`, a restore and `--reset` use step 9. An `up` that the repair completes, and an `up` on a live session, get the check of item 8. A hand start, `zygo attach`, `zygo down`, `zygo ws forget`, the snapshot and the mail wake start no server; each makes its tmux client from the saved `tmux_socket`, so each works on the own socket with no change.
- **Hostile input.** (1) The `slice` value: only the characters of WS§6.3, checked by `up` itself; it goes to `systemd-run` as one argument, not through a shell. The other arguments of the call are those of tmux; `--expand-environment=no` stops their expansion by `systemd-run`. (2) `XDG_RUNTIME_DIR`: must be absolute and must exist; a path with a character that AU54 refuses gives the AU54 line; the AU62 check refuses a folder that is not the user's or not 0700. (3) `/proc/<pid>/cgroup`: read up to 64 KiB; the pid is digits only, else the check fails. (4) The stored `slice` of a state file that a person edited: checked by the same function before use; a bad value is the exit 2 line of WS§6.3. (5) The workspace name in a printed line goes through `esc`.

## 7. Decisions

| Id | Decision | By |
|---|---|---|
| WS-D1 | The pane line, with its text, for a clean exit and a signal exit | operator, 2026-12-01 |
| WS-D2 | The pane line is printed for each exit of a spawned agent, after an exit line; not for a shell pane and not for a hand start | author |
| WS-D3 | `zygo up` names the loadout and its source on stderr; stdout does not change | author (the operator left it to the author) |
| WS-D4 | A loadout can name a slice | operator, 2026-12-01 |
| WS-D5 | No adopt verb | operator, 2026-12-01 |
| WS-D6 | The slice is a key of the loadout; the value is a slice unit name; zygo sets no limit | author |
| WS-D7 | A workspace with a slice has its own tmux server on a socket under `XDG_RUNTIME_DIR`; a workspace with no slice keeps the server choice of AU62, and a saved socket is never removed | author |
| WS-D8 | The server is started through `systemd-run --user --scope --slice`, with no expansion of the arguments; only `new_session` of the step 9 value gets the wrapper | author |
| WS-D9 | `up` checks the cgroup of the server and of the first pane: after the start (it undoes the start), and at each `up` on a live session (it refuses) | author |
| WS-D10 | The slice is stored in the state; a restore uses the stored value | author |
| WS-D11 | No slice in a repository workspace file | author |

## 8. Alternatives considered and rejected

- **A zygo-owned socket for each workspace** (issue #28, suggestion 2). The test refuted its purpose (WS§1). It also ends `switch-client` for each `up` inside tmux, and W:613 rejected the label form.
- **`TMUX` removed from the shell of a pane.** A `zygo claude` in that shell then is not a pane member (AU93), and a plain `tmux` there goes to the user's default server.
- **`zygo ws adopt <session>`.** The operator decided against it. A workspace has one session with the name `zygo-<name>` (`workspace_of`, `member.rs:725-729`), and windows that a person makes inside it are pane members already (AU9).
- **Each pane command through `systemd-run`.** Not tested. A shell pane, a window that a person adds, and a process that a pane starts through tmux would be outside the slice.
- **Limit keys in the loadout** (for example a memory maximum). systemd owns the limits and their names; a slice unit gives all of them.
- **The loadout name in the stdout line.** A script can read `zygo: <name> is up` (WS-C3).
- **The pane line for a shell pane.** A shell pane is a shell from its start, by the loadout that the user wrote.
- **A pane title or a tmux status option set by zygo.** It changes how the user's tmux looks; the line gives the same fact with no such change.
- **No check after the start.** A server that runs already on the socket then gives a workspace outside its slice with no message, which is the incident again.

## 9. Files to create or change

| File | Row | Why |
|---|---|---|
| `crates/zygo/src/cmd/ws.rs`, `member.rs` | P5-42 | the pane line; `launch_member` gives the exit class |
| `crates/zygo-workspace/src/up.rs`, `loadout.rs` | P5-42 | the loadout line; the source in `Plan` |
| `crates/zygo/tests/workspace_run.rs` | P5-42 | new tests; the test `au59_a_settings_argument_keeps_membership` (`:478-489`) compares its stderr with the merge line of the user `--settings` (base spec §8.5) and then the pane line, and no other line, in place of "no `workspace` word" |
| `crates/zygo-workspace/tests/up.rs` and the other tests that compare the stderr of an `up` that makes a session (for example `a_gone_session_at_the_step_6_release_gives_no_line`, `attach_paths`) | P5-42 | the expected stderr gets the loadout line |
| `crates/zygo-config/src/schema.rs`, `check.rs`; `crates/zygo-workspace/src/loadout.rs`; `crates/zygo-config/src/repo_def/loadout.rs`; `crates/zygo/src/cmd/loadout.rs` | P5-43 | the key, its check, `loadout show`; each struct literal of `Loadout` (nine at the commit of this document) |
| `crates/zygo-workspace/src/state.rs` | P5-43 | the field `slice` |
| `crates/zygo-workspace/src/up.rs`, `down.rs`, `mux/tmux.rs` | P5-43 | the own socket, the wrapper, the two checks, the shared read of the server process id |
| `crates/zygo/src/cmd/mod.rs`, `up.rs`; each test that makes an `UpOpts` | P5-43 | the search for `systemd-run`; the two new fields of `UpOpts` |
| `docs/specs/2026-11-20-workspaces-design.md` | both | the changes of WS§12 |
| `docs/premises.md` | P5-43 | the record of premise PW18 |

## 10. Left to the builder

- The name of the function that checks a slice value, and the crate that holds it (both `zygo-config` and `zygo-workspace` call it).
- How `launch_member` gives the exit class to `run_cmd`.
- The private helpers for the own socket path and the cgroup read; the test seam for the cgroup read (a function or a path that a test replaces).
- The test doubles: a script as `systemd-run` and a script as the tmux program, which record their arguments and start no server. The tests of WS§13 items 9 to 14 do not use `PrivateServer` (its wrapper passes a `-S` of its own, `crates/zygo-workspace/src/mux/mod.rs:123-124`). They give `runtime_dir` a folder of the test.
- The list of the `up` tests whose expected stderr changes: each test that fails after the loadout line is added.

## 11. Premises

| Id | Premise | Confirmed by | If it does not hold |
|---|---|---|---|
| PW18 | A tmux server that `systemd-run --user --scope --slice=<slice> -- tmux -S <socket> new-session -d …` starts is in the slice, and so is each pane of it, also a pane that a later client makes. The call gives tmux's stdout and returns inside the bound of a tmux call. | The Results row `PW18` of `docs/premises.md` (`verified`): the test with `#[ignore]` of `crates/zygo-workspace/tests/slice_premise.rs`, measured on 2026-12-01 with tmux 3.8 and systemd 262. The record is `fixtures/tmux/pw18.txt`. It holds the form of WS§6.3 item 6 (with `--quiet` and `--expand-environment=no`), the `-S` form, the stdout of `new-session -P`, the cgroup of the server, of the first pane and of a pane of a later client, and the time of the call. The measured call is smaller than the call of zygo; the record names each difference. | When an option changes the output or is refused, the row uses the form that the measurement proves (for example with no `--quiet`, when the unit line goes to stderr only) and records it. When no form puts the server and the first pane in the slice, the check of WS§6.3 item 7 refuses each start; the row stops and reports. No workspace starts outside its slice. |
| PW19 | With tmux 3.2 (the minimum of zygo), which has no systemd integration of its own, a pane is a child of the server and stays in the cgroup of the server. | Not run on tmux 3.2: the machine of the measurement has no tmux 3.2 program. The same `#[ignore]` test measured the panes on tmux 3.8 (row PW18). `docs/premises.md` has no row PW19, and the Results table of `docs/live-checks.md` has one row `PW19` with `not run: <reason>` and the default applied (decision D11 of `docs/work/phase5/decisions.md`). To run: the PW18 test with `ZYGO_PW18_TMUX=<a tmux 3.2 program>`. | The check of item 7 reads the first pane too, so a pane outside the slice refuses the start on that tmux version. The premise record says for which tmux versions the panes were measured. |

## 12. Base-spec changes

| Spec | Change |
|---|---|
| W§8.2 step 8, AU15, AU17 | The pane line before the shell (WS§6.1) |
| W§8.1 steps 5 to 9, step 13 | The checks before a write; the stored `slice`; the own socket; the wrapper; the two cgroup checks; the loadout line |
| AU62 | "At creation, `up` uses the server of `$TMUX` when set" does not apply to a workspace with a slice |
| W§7 (the state fields, W:281) | The field `slice` |
| W§11 | The key `slice` of a loadout and its `config check` rule |
| W:598 (rejected alternatives) | The adopt verb, with the operator's decision |

## 13. Acceptance

Each item is a test or a command. All items: `cargo fmt --all --check` passes; `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content` have zero failures.

**P5-42.**

1. A stub agent that exits 0 in a pane: the stderr of `zygo ws run` ends with the pane line, with the kind, the workspace name and the tmux session; a name with a control character is escaped.
2. A stub agent that exits 3 with a kept session id: the exit line of AU73, then the pane line. A signal exit: the pane line alone.
3. `Exit::NotStarted`, a `--shell` pane, a missing state and a missing member record: no pane line.
4. A hand-started member that exits 0 prints no pane line.
5. A first `zygo up --no-attach`: stdout is `zygo: <name> is up`; stderr holds `zygo: <name>: loadout solo (fallback); zygo loadout show solo prints it`. With `--loadout x`: the source `--loadout`. With the user key `default_loadout`: the source `default_loadout`. With approved workspace files, and with a user `[loadout.repository]` in their place: the source `workspace files`.
6. A second `up` after the server is gone: the `restored the saved layout of loadout` line. An `up` that attaches to a live session: no loadout line.

**P5-43.**

7. `zygo config check` with `slice = "capped.slice"` and with `"a-b.slice"`: `config ok`. With `slice = "a b"`, `"-x.slice"`, `"a-.slice"`, `"a--b.slice"`, `"x"` and a value of 80 characters: the error of WS§6.3 with the path `loadout.<name>.slice`. `zygo loadout show` prints the key.
8. A repository workspace file with a `slice` key is refused as today (`not allowed in a repository file`).
9. `up` with a slice loadout and a script as `systemd-run` that records its arguments and then runs them: the recorded list is `--user --scope --quiet --expand-environment=no --slice=capped.slice --`, then the tmux program, `-S`, the own socket, and the `new-session` arguments of today; the environment of the call has no `TMUX` and no `TMUX_PANE`; the state holds `slice` and the own socket.
10. The same with a cgroup read that gives, for the server or for the first pane, a path with no part `capped.slice` after the part `user@<uid>.service` (also a path with the part `xcapped.slice`, and `/system.slice/capped.slice/…`): exit 1, the line of WS§6.3 item 7, no session, and `tmux_socket` and `slice` of the state as before the `up`. With a path that has the part for both: exit 0. For `slice = "a-b.slice"`, the path `/…/user@<uid>.service/a.slice/a-b.slice/…` passes.
10a. An `up` on a live session of a workspace whose state has `slice`, with a cgroup read that has no such part: exit 1 with the line of item 8; the session is alive after it. The same after a repair of a state in the phase `building`.
11. `systemd_run` is `None`: exit 2 with its line. `runtime_dir` is `None`, is relative, or does not exist: exit 1 with its line. In each case the state file is as before the `up` (no rename of a bad file, no write), and no `--reset drops` line is printed. A failing `systemd-run` script: the line `cannot start the tmux server in slice`, and the start is undone.
12. A restore of a workspace whose state holds `slice`: the start goes through the wrapper again, with a config that has no such loadout.
13. `--reset` from a slice loadout to a loadout with no slice: the state has no `slice`, `tmux_socket` is still the own socket, and the start has no wrapper. `--reset` from no slice, with a saved socket, to a slice: `tmux_socket` is the own socket; when the start then fails, the undo puts the saved socket back.
14. A state file with a `slice` value that the check refuses: exit 2 with the line of WS§6.3; nothing is started.
15. A workspace with no slice: the arguments of each tmux call equal those of today (the tests of `crates/zygo-workspace/tests/up.rs` pass with no change but the loadout line and the two new fields of `UpOpts`), and no cgroup is read.
16. The `#[ignore]` test of PW18 exists, and `docs/premises.md` holds its result. When the measurement was not run, `docs/premises.md` holds no row PW18, and the Results table of `docs/live-checks.md` holds one row `PW18` with `not run: <reason>` and the default applied (decision D11 of `docs/work/phase5/decisions.md`).

**Issue #28 (operator, 2026-12-01).**

17. The pull request of each of the two rows holds `Refs #28` in its body, and no closing keyword: a row merges before the release.
18. The release that holds both rows closes issue #28. The release step posts one comment on the issue that names the version and this document, then closes the issue (`gh issue close 28 --comment …`). The release notes of that version name the issue. The roadmap holds this step ("Plan of work").

## 14. Risks

- **A slice with no unit file has no limit.** systemd makes a slice that does not exist, with default values. zygo cannot know which limits the user wants, so it does not check them. The loadout line names the slice, and `systemctl --user status <slice>` shows its limits.
- **An `up` of an older zygo does not know the slice.** It keeps the field (WS-C5) and starts the server with no wrapper. The next `up` of a zygo with this design refuses the attach (item 8). Until then the workspace runs outside its slice.
- **The CI cannot start a server in a slice.** The tests use a script in place of `systemd-run` and a replaced cgroup read (WS-C4). The live proof is the `#[ignore]` test of PW18.
- **A workspace with a slice is always on another server than the user's tmux.** Inside tmux, `zygo up` then prints the attach line of AU100 and does not switch the client. This is the cost of a server inside the slice.
- **The loadout line changes the stderr of each `up` that makes a session.** A script that compares stderr with an empty text changes. Stdout does not change.

## Change log

- 2026-12-01: first text.
- 2026-12-01, after the one audit (10 findings, each confirmed against the code or the experiment record): the check also at each `up` on a live session (the repair path and an older zygo); premise PW18 is not confirmed by a record, and the row measures it first; the place of the new checks in the step order, and the socket rule (a saved socket is replaced only for a slice, never removed; the undo puts it back); `--expand-environment=no` and the error line of the start; the wrapper on the `Tmux` value in place of a field of `NewSession`; the first pane in the cgroup check; the source words of the loadout line; the value rule; the file list.
- 2026-12-01: WS§11 row PW19 and acceptance item 16 follow the rule of the work graph for a premise that was not run (decision D11 of `docs/work/phase5/decisions.md`): no row in `docs/premises.md`, and one row in the Results table of `docs/live-checks.md`. The text said that the premise stays "not confirmed" in `docs/premises.md`, and that `docs/premises.md` holds the result in each case.
- 2026-12-01, WS§9 row 3 (author's call, node WS-1): the stderr of `au59_a_settings_argument_keeps_membership` is the `--settings` merge line and then the pane line. The text said "the pane line alone", but the launcher prints the merge line first.
- 2026-12-01, WS§11 rows PW18 and PW19 and WS§1 table row 3 (author's call, node WS-3): premise PW18 is measured (tmux 3.8, systemd 262; `fixtures/tmux/pw18.txt`; Results row `PW18` of `docs/premises.md`), and the form of WS§6.3 item 6 holds as written. PW19 was not run on tmux 3.2 (row `PW19` of `docs/live-checks.md`, with `not run: <reason>`). WS§1 table row 3 says that the triage experiment has no record in the repository, and that the PW18 record shows only a server that `systemd-run` starts in the slice. The text said that PW18 is not confirmed by a record, and that the Result of row PW19 is `not run: panes measured on tmux <versions, or none>`.
- 2026-12-07, WS§6.3 item 7 and acceptance item 10 (decision D4 of `docs/work/phase8/decisions.md`, node H8): a process is in the slice only when the slice part comes after the part `user@<uid>.service` of the cgroup path. The text accepted a part that equals the slice at any level, so a process in a system-manager `capped.slice` passed although zygo starts with `systemd-run --user`.
- 2026-12-08, WS§6.3 items 7 and 8 (phase 11, node SP-1, `[phase5:112]`): the cites name the present code: `Tmux::server_pid` (`mux/tmux.rs:226-233`), the kill and undo of `refuse` and the slice check (`up.rs:1954-1957`, `:1964-1976`), and the live-session check (`up.rs:1647-1662`). No behaviour changes.
