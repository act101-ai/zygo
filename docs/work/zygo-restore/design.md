# zygo restore: design

Program `zygo-restore`. Source: `docs/backlog.md` ## High, `zygo restore` [operator:2026-12-09]. Decisions: `decisions.md` in this folder.

## 1. Intent

On 2026-12-08 at 23:48 the OOM killer killed the desktop compositor. Every terminal closed. Each zygo launcher got a hangup and ran its normal end, which deleted all of its session folder except `results/`. The folder, account, agent session id and branch of each direct session were lost. Only `zygo up` workspaces could restore.

After a crash, an operator must get every interrupted session back with one command, in the agent session it had, under the account it had, in the folder it had.

## 2. Goals

- G1. Each launch writes a durable restore record. Only a clean ending closes it (D4).
- G2. Each direct Claude Code launch gets its agent session id at launch (D5).
- G3. `zygo restore` lists the restorable sessions and resumes them in tmux, one terminal for each tmux session (D3, D9).
- G4. `zygo session find <pid | folder>` names the session behind a process or a folder (D8).
- G5. A record expires 30 days after its last write (D6).

## 3. Non-goals

- Panes of a `zygo up` workspace. The workspace snapshot restores them already (D10).
- A check-out of the recorded branch. Restore prints the branch when the folder is on another branch (D12).
- Process lookup on macOS and Windows. Each gap is one backlog line at delivery (D8).
- Scratchpad lookup (D8).
- Restore of the agent's in-flight tool calls or of background processes. The agent's own resume decides what comes back.

## 4. Behaviour

### 4.1 The restore record

- The launcher writes one record for each direct session at start, in zygo's state folder, outside the session folder. The session folder end does not touch it.
- Fields: zygo session id, agent, agent session id (when known), account (config folder), profile, folder, branch (when in a git repository), the launch arguments, the launcher pid and start token, the start time, and the ending.
- The record exists inside and outside a git repository (D7).
- The agent session id comes in at launch (Claude Code, D5) or at the first `session.created` event (OpenCode). The record is written again when the id arrives.

### 4.2 The ending

- Clean (D4): the agent exited on its own with code 0, and the launcher got no hangup and no kill signal; or `zygo down` ended the session. A clean ending deletes the record.
- Every other ending leaves the record open: a closed terminal, a hangup, a kill, an OOM kill, a reboot, or an agent exit with a non-zero code.
- When the launcher can still write, it stores the ending (the signal or the exit code). A launcher killed with no chance to write leaves no ending; restore shows "unknown".

### 4.3 `zygo restore`

- `zygo restore` lists each restorable record: session, agent, account, folder, branch, age, ending (D9).
- `zygo restore --all` resumes each listed session. `zygo restore <session>...` resumes the named sessions.
- `zygo restore --discard <session>...` deletes the named records (D6).
- A record whose launcher is still alive is not listed (D13).
- Each record older than 30 days is deleted when `zygo restore` runs (D6).
- Resume (D12): zygo runs the recorded launch again in the recorded folder, with the recorded account, profile and arguments, plus the agent's resume flag for the recorded agent session id.
- When the agent no longer has that session, restore says so in one line and deletes the record (D6).
- An OpenCode record with no agent session id starts a new OpenCode session in the same folder and account. Restore says so in one line (D5).
- The record of a resumed session closes when the resumed launch writes its own record.

### 4.4 tmux and the terminal

- Each resumed session is one window in the tmux session `zygo-<name>` on zygo's tmux server (D3). Inside a git repository, `<name>` is the workspace name: the repository folder name. Outside one, it is the folder name (D7).
- When that tmux session exists, restore adds windows to it. Otherwise restore creates it.
- Restore then opens one terminal attached to each tmux session it touched. Tabs where the terminal program supports them, otherwise one window each (D3, D11).
- The terminal program is a setting (D11). With no setting, restore prints one attach command for each tmux session.
- Where tmux is missing (Windows), restore prints one resume command for each session (D14).

### 4.5 `zygo session find`

- `zygo session find <folder>` prints each record and each live session whose folder is that folder or under it: zygo session, agent session id, account, folder, state (live or restorable).
- `zygo session find <pid>` walks from the process up its parents to the first one with `ZYGO_SESSION`, and prints that session. Linux only. On macOS and Windows it prints one line that says it is not supported (D8).

## 5. Interfaces

- Verbs: `zygo restore [--all | <session>... | --discard <session>...] [--terminal <program>]`; `zygo session find <pid | folder>`.
- Setting (D11): `[restore] terminal = "<program>"` at the team, user and repository layers; launch flag `--terminal` on `zygo restore`. Values: `konsole`, `gnome-terminal`, `kitty`, `wezterm`, `iterm2`, `none`. `zygo config check` refuses another value. At run time, a bad value is skipped to the next lower layer with one warning line.
- Launch: a direct Claude Code launch adds `--session-id <uuid>` unless the arguments already carry a session argument (D5). The workspace pane path already does this.

## 6. Test seams

- The ending: one function maps (exit code, signal received, `zygo down`) to clean or restorable. Unit tests cover each row of §4.2.
- The record store: write, update with the agent id, close, list, expire, discard, with an injected clock and a temporary state folder.
- The launcher: a stub agent (the existing stub launch tests) ends with code 0, a non-zero code, and a hangup to the launcher; the test reads the record state after each.
- Pre-assign: the launch arguments of a direct Claude Code launch, with and without a user session argument.
- Restore plan: records plus a liveness probe give the tmux commands and the terminal commands; the test checks the command lines with the tmux fixture and no real terminal.
- Terminal commands: one builder for each terminal program; unit tests compare the argument lists.
- Lookup: a child process with `ZYGO_SESSION` in its parent's environment (Linux); a folder lookup against records in a temporary state folder.
- Config: precedence of each layer for `restore.terminal`, and `zygo config check` refusals.

## 7. Alternatives rejected

- Keep the session folder after a hangup. The session folder holds tokens and the proxy state of a dead session; restore needs only the record. A separate record also survives a manual clean of the cache.
- Reuse the direct member record of the workspace. It exists only inside a git repository, has no folder or branch, and the sweep at the next start deletes it.
- Restore in place, in new terminals with no tmux. The operator chose the tmux workspace model (D3).
- Map a hangup to clean. A hangup is what the 2026-12-08 crash sent (D4).
- No expiry. Claude Code deletes transcripts older than 30 days, so a longer record cannot resume (D6).

## 8. Acceptance

- A1. `cargo test -p zygo-launch` cases for the ending map: code 0 is clean; a hangup, a kill and a non-zero code are restorable.
- A2. A stub launch test: a launcher that gets a hangup leaves an open record; one whose agent exits 0 leaves none.
- A3. A direct Claude Code launch test: the arguments hold `--session-id <uuid>` and the record holds the same id; with a user `--resume`, the arguments are unchanged.
- A4. `zygo restore` tests: the list omits a live launcher and an expired record; `--discard` deletes; `--all` with the tmux fixture creates one window for each record in `zygo-<name>` and prints one attach line for each tmux session.
- A5. Terminal builder tests for each value of `restore.terminal`, and the config precedence tests.
- A6. `zygo session find` tests: a folder lookup and, on Linux, a pid lookup through a parent process.
- A7. The tests of each changed crate pass: `cargo test --locked --no-fail-fast -p <crate>` for each crate the program changes.
