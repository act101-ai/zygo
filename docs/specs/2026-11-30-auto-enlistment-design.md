# zygo: automatic workspace enlistment — design

**Status:** the rule (E OP1) is the operator's decision; each author's call waits for the operator's approval
**Date:** 2026-11-30
**Item:** P5-40 (`docs/roadmap/phase-5.md`)
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`), `docs/specs/2026-11-20-workspaces-design.md` (`W§n`, decisions `OPn`/`AUn`, constraints `W-Cn`), `docs/specs/2026-11-22-workspace-mail-design.md` (`M§n`, `M-Cn`, `M-Gn`), `docs/specs/2026-11-24-mail-sync-design.md` (`S§n`, `S-Cn`, `S-Gn`), `docs/specs/2026-11-24-session-runtime-design.md` (`T§n`), `docs/specs/2026-11-21-statusline-hud-design.md` (`H§n`, `H AUn`), `docs/specs/2026-11-24-workspace-definition-design.md` (`R§n`). `E§n` is a section of this document. `E OPn` and `E AUn` are its decisions.

Each decision has a mark. **(operator)**: the operator made the decision. Only E OP1 has this mark. **(author)**: the author of this document made the decision; the operator can change it. Code references are `file:line` at commit `31bdba57` (`main`).

---

## 1. Intent

The operator gave this rule on the first day of the workspace work, and gave it again on 2026-11-30:

> **Workspace enlistment is automatic, by repository.** A zygo session (`zygo claude`, `zygo opencode`) that starts in a git repository is a member of that repository's workspace. It needs no `zygo up`, no tmux and no pane. It has a mailbox. It can send and read workspace mail. The mail sync applies to it as to each member.

The specs on `main` recorded the opposite, and marked the opposite as the operator's decision. That mark was wrong. This document corrects the record and gives the design of the correction.

## 2. The fault

| Place | Wrong text | Effect |
|---|---|---|
| W-C6 | "`zygo claude` and `zygo opencode` outside a workspace stay a clean v1 launch (operator, OP9)" | A session outside the workspace tmux session is no member. |
| OP9 (W§6.2, and the row OP9 of §18.1) | "Only `zygo up` creates or restores a workspace" | A repository has no workspace until a person runs `zygo up`. |
| AU9, W§8.4 | A hand start joins only in a pane of the workspace tmux session | No tmux: no member. |
| M§6, M§7, M§8, M§8a | Names, the wake and the mail tools are written for a pane | A session outside tmux has no mailbox. |
| S§8.1, S§10 | The hooks that start the sync are member hooks | A session outside tmux never syncs mail. |
| T§2.1, T§5 | "Session outside a workspace (W-C6)" | The case covers each session outside tmux. |

Observed with zygo 0.4.1: a session that `zygo claude` started in a linked worktree, outside tmux, had no workspace marker in `view.json`. `zygo workspace` and `zygo mail ls` answered `no workspace for this session or folder`. No other agent could reach the session by mail. `zygo ls` showed no workspace for the repository, because no person ran `zygo up` there.

## 3. Terms

| Term | Meaning |
|---|---|
| Member | The W§5 term, made wider: a pane member or a direct member. |
| Pane member | A member whose key is the key of a pane of the workspace session. `zygo up` makes it, or a hand start in a pane of the workspace session (W§8.4). This is the only kind of member before this design. |
| Direct member | A member with no pane: a zygo session in the repository that is not a pane member. Its record has `direct = true`. |
| Enlistment | The step of a launch that finds the workspace of the current folder, makes its state when there is none, and writes the member record. |
| Stale record | The record of a direct member whose launcher is not live (W§5 "Live launcher"). |
| Enlisted state | A workspace state that a launch made, and that no `zygo up` and no `zygo mail sync` by a person has confirmed (`auto_enlisted = true`). |

"Plain launch" in this document is a launch with no membership: the v1 launch of W-C6 before this design.

## 4. Decisions

| Id | Decision | Mark |
|---|---|---|
| E OP1 | Workspace enlistment is automatic, by repository. A zygo session (`zygo claude`, `zygo opencode`) that starts in a git repository is a member of that repository's workspace. It needs no `zygo up`, no tmux and no pane. It has a mailbox, it can send and read workspace mail, and the mail sync applies to it as to each member. *(Changed 2026-12-23, operator: on unix an interactive launch outside tmux starts in tmux by default and is a pane member; enlistment with no tmux is the opt-out and fallback path. auto-tmux design, `docs/work/auto-tmux/design.md`, D2.)* | operator |
| E AU1 | Two kinds of member: pane member and direct member (E§3). The W§8.4 checks run first and do not change. A launch that they make a pane member is a pane member as today. A launch that they refuse (AU94, W-C9; exit 1) stays refused. Each other launch on unix gets the enlistment of E§5. A launch with `ZYGO_SESSION` set (a launch from an agent's tool) is enlisted too: it has no pane of its own, so it is a direct member. *(Changed 2026-12-23: an interactive launch outside tmux first wraps into `zygo-<name>`, and its inner launch passes the W§8.4 checks as a pane member. A launch is a direct member when it does not wrap: `auto_tmux = false` or `--no-tmux`, a print, run or non-terminal launch, `ZYGO_SESSION` set, a tmux session that is not the workspace's, or a tmux that is missing, older than 3.2 or holds a foreign `zygo-<name>`.)* | author |
| E AU2 | The workspace of a launch is the workspace of the git common dir of the current folder (OP2), found by `find_checkout` (`crates/zygo-workspace/src/up.rs:421`) with a bound of 5 s. `ZYGO_WORKSPACE` of the environment is not read for this. | author |
| E AU3 | A launch makes the workspace state when there is none: id, name (AU2), `common_dir`, `main_root`, `tmux_session = zygo-<name>`, no `tmux_socket`, `phase = down`, no window, no pane, `auto_enlisted = true`. It makes no tmux call and reads no repository file. The state and the member record are one write, in the launcher callback (AU34). *(Changed 2026-12-23: this row holds for a direct launch only. A launch that wraps makes the state with the `tmux_socket` of its server and `phase = up`, and makes tmux calls; it adds only its own window and no loadout pane. auto-tmux design, `docs/work/auto-tmux/design.md`, D2, D8.)* | author |
| E AU4 | The key of a direct member has the pane-key form (`^k[a-z2-7]{8}$`, from `new_pane_key`, `identity.rs:86`). It is in `members{}` and never in `panes[]`. Reason: each reader of a member key (mail folders, `ZYGO_PANE`, the HUD, AU84) then works with no change. | author |
| E AU5 | The name of a direct member: `--name <n>` when given; else the earlier name of the agent session that the launch resumes (E§5.3); else zygo derives `<workspace>-<word>` from the workspace name and a word of the theme of that workspace. A derived name is never the bare workspace name. A new session gets a name that no earlier session of the workspace had: a counter in `workspace.json` moves through the candidates. A `--name` that is held is refused. A direct member always has a name. *(Changed 2026-12-23, operator, D14 of `docs/work/auto-tmux/decisions.md`: before, the name came from the folder name of the checkout.)* *(Changed 2026-12-23, operator, D15: before, a new session took the first free word, and with it the name, key and mailbox of a stale record.)* | operator (D14, D15); author |
| E AU6 | A direct member record lives as long as its session. At agent exit the record and its maildir are removed when it has no unread mail. With unread mail the record stays as `ended` until `[mail] keep` ends the mail; only a resume of that agent session, or a `--name` with its name, gets the mail. The name of an agent session stays in the identity list of `workspace.json` also after its record goes (E§5.3). A stale record is removed by the sweep of E§5.6. | operator (D15); author |
| E AU7 | `up` never makes a pane for a direct member and never resumes one. `down` never drains, saves or signals one. The phase of a workspace is the state of its tmux session only; a direct member can run in each phase. | author |
| E AU8 | "Live launcher" in AU19, AU74, AU75, AU87, `zygo ls`, `zygo attach` and the repair counts pane members only. `zygo ws forget` counts both kinds. | author |
| E AU9 | Mail delivery to a direct member is by the hooks only: the M§7.1 Stop block (Claude Code) and the M§7.2 line (both clients). zygo has no wake for an idle direct member. The sender is told (E§5.7). | author |
| E AU10 | A Claude Code direct member is told to start `zygo mail watch` as a background command when it must get mail while idle. This uses a feature of the client, not of zygo; premise EN1 (E§12) checks it. | author |
| E AU11 | A launch never fails because of enlistment. When enlistment cannot be done, the launch goes on as a plain launch and prints one line (E§8). Exception: a launch with `--name` asks for a named member or nothing, as today (M§6). | author |
| E AU12 | The record of a direct member holds no argument of the launch: `launch` holds `kind` and `events_off` only (W-C7). | author |
| E AU13 | The mail sync of an enlisted state stays off until a person confirms the workspace: `zygo up`, or `zygo mail sync` from a terminal (E§7.2). Reason: S-G6. | author |
| E AU14 | A derived name is not published in the mail sync registry (S§7.3). Reason: S§7.1; zygo does not publish a name that the operator did not choose. | author |
| E AU15 | Outside a git repository there is no workspace: no state, no marker, no member hook, no mail tool. Native Windows has no enlistment (OP5). | author |

## 5. Design

### 5.1 Where the launch decides

*(Added 2026-12-23.)* Before these steps, `maybe_wrap` (`crates/zygo/src/cmd/auto_tmux.rs`) decides whether the launch starts in tmux (auto-tmux design, `docs/work/auto-tmux/design.md` §4.1). When it does, this process only attaches the terminal, and the steps below run in the tmux window, where step 2 makes the launch a pane member. When it does not, the steps run here, as follows.

`launch_hand` (`crates/zygo/src/cmd/member.rs:1054-1087`) decides. Order:

1. The `--name` grammar check, as today (`member.rs:1061-1066`).
2. `hand_start` (`member.rs:951-1050`), with no change: the W§8.4 checks.
   - `HandStart::Member`: a pane member. No change.
   - `HandStart::Refused`: exit 1. No change.
   - `HandStart::V1` or `HandStart::V1Said`: go to step 3. Today these run a plain launch (`member.rs:1076`).
3. `direct_start` (new). It finds the checkout (E AU2).
   - A checkout: the launch is a direct member. It runs through the member wrapper `run_wrapped` (`member.rs:93`) with `MemberCtx.direct = true`.
   - No checkout because the folder is in no git repository (`find_checkout` exit code 2): a plain launch, with no line (E AU15).
   - Each other failure: a plain launch with the line of E§8.

On a system that is not unix, step 3 is a plain launch (OP5, `member.rs:958`).

`ws run` does not change: it passes `LaunchOpts.member` itself (AU102).

### 5.2 The state of an enlisted workspace

`direct_start` reads the state of the id before the launch.

- A state that reads: it is used as it is, in each phase.
- No state: `direct_start` computes the name by AU2 (`identity::slug`, `identity.rs:26`, of the folder name of the main worktree; `identity::unique_name`, `identity.rs:46`, against the names of all states), and gives it to the callback.
- A state that cannot be read (it does not parse, it fails AU84, it is from a newer zygo, it is larger than 1 MiB, or its folder is a link): a plain launch with the line of E§8. A launch never renames, repairs or removes a state.

The callback makes the state in the same locked write that writes the member record (`Store::update`, `state.rs:622`, bound 5 s as for launchers), when the state is still not there. The new state:

| Field | Value |
|---|---|
| `version`, `id` | As `Workspace::new` (`state.rs:355`). |
| `name` | AU2. |
| `common_dir`, `main_root` | From `find_checkout`. |
| `tmux_session` | `zygo-<name>`. |
| `tmux_socket` | Absent. |
| `phase`, `phase_since` | `down`, the time of the write. |
| `loadout`, `windows[]`, `panes[]` | Empty. |
| `auto_enlisted` | `true` (new field, E§6). |

Such a state already has a defined meaning for `up`: "a state with no pane" takes the loadout plan (W§8.1 step 7).

### 5.3 The name

The name is the mail address of the member (M§6), so a direct member needs one.

- **Explicit.** `--name <n>` on `zygo claude` or `zygo opencode`. It is now accepted outside a pane. No config key gives a name to a direct member.
- **Derived** (operator, 2026-12-23, D14 of `docs/work/auto-tmux/decisions.md`). The name is `<workspace>-<word>`. `<workspace>` is the member slug of the workspace name of the state; the folder of the checkout is not read. Member slug: lower-case the name; change each character outside `[a-z0-9-]` to `-`; collapse each run of `-` to one; trim `-` at both ends; when the first character is not a letter, put `w-` before it; an empty result is `session`; cut to 32 characters and trim a `-` at the end.
- **Words.** zygo holds the word tables (`crates/zygo-workspace/src/names.rs`): the themes colors, animals, foods, birds, trees and nature, each with at least 100 words of `[a-z]`, at most 10 characters, none twice in its theme. The theme of a workspace is chosen from the workspace id only (the first 8 bytes of its SHA-256, modulo the number of themes). The order of the words is by the SHA-256 of `<id>/<word>`. So one workspace gives the same names in each launch and on each host with that id. A change of a table changes later names only; a record keeps its name.

Candidates, in order: `<workspace>-<word>` for each word in its order, then `<workspace>-<word>-2` to `<workspace>-<word>-99` in the same order. The workspace part is cut so that the whole is at most 32 characters, with no `-` at its end; the word is never cut. A candidate that is equal to the workspace name is left out. Each candidate passes `valid_member_name` (`crates/zygo-core/src/ids.rs:29`). **Counter.** `workspace.json` holds `name_next` (absent means 0), an index into the candidates. A new session takes the first candidate at or after it that no record, saved pane, set-aside pane or identity entry holds, and stores the index after it, in the same locked write that makes the record or reserves the pane's name. After the last candidate it starts at 0 again and still passes over held names. So a later session gets another word, also when the earlier record is swept, and two launches at the same time get two names. A launch that fails after the reservation can waste a word. Direct and wrapped launches share the counter. Only `zygo ws forget` loses it.

**A new session is a new identity.** With no `--name` it never takes the name, the key or the mailbox of an earlier record. The unread mail of an ended session stays with its record until `[mail] keep` ends it.

**A resumed session is the same identity.** `workspace.json` holds `identities`: for an agent kind and agent session id, the name, `name_derived`, the member key and the time of the last use; at most 500, the oldest goes first. Each state write records a named member whose agent session id is known: a committed id, or one that zygo assigned. A derived name never replaces the name that a session has there; `--name` and `zygo name` do. A launch whose own session argument is in the list (`claude --resume`, `-r`; `opencode --session`; `agy --conversation`; also through `zygo restore`):

- takes the listed name and key, so the mailbox, when the key is free;
- when the key is not free (an open pane, a saved pane or another record has it), takes the name with another key, and the unread mail moves to it under `mail/lock`, one rename for each message;
- when another session's record or saved pane has the name, takes a new derived name and prints `zygo: the name <n> of this session is in use; it gets a new name`.

The refusal of W-C9 and AU94 for a session that is live does not change. `--name` wins over the list. A fork (`--fork-session`, `--fork`) is a new identity. **Limit:** `--continue` and the resume picker name no session at launch, so they get a new name: the session is told its name before the first hook reports the agent session id.

"Held", for a `--name` value: a record of another key has this name, and that record is a pane member record or the record of a direct member whose launcher is live.

- A `--name` value that no record has: the launch takes it, with a new key.
- A `--name` value that a stale record has: the launch takes the name **and the key** of that record. Its mailbox goes to the new session. The record is made new (`MemberRecord::new`, with `direct`, the name and `name_derived`), so no field of the old session stays.
- An explicit name that is held: the launch stops (exit 1, nothing started). The line for a pane member is today's `zygo: name <n> belongs to pane <key>; nothing started`. The line for a direct member is `zygo: name <n> belongs to a running session (<key>); nothing started`.
- No candidate is free: the member has no name, and others reach it by its key (the M§8a no-name clause). A state of at most 1 MiB cannot hold that many records, so this does not occur in use.

The choice is made under `lock`, in the callback, in one pure function. The key and the name that it gives can differ from the marker that the launch passed. Thus the callback returns them to the launcher with a new callback result, `SetMember` (E§6), and the launcher builds the view, the settings and the environment from that member.

Examples, for a workspace `zygo` with the id `0123456789abcdef` (theme colors): the first session is `zygo-yellow`, the second is `zygo-violet`, the third is `zygo-charcoal`, also when the earlier ones ended. The main checkout and each linked worktree use the same list. A resume of the first session is `zygo-yellow` again.

### 5.4 The launch of a direct member

A direct member is launched as a plain launch, with these additions only:

1. The session view has the marker (`view.workspace.member`, AU58) with `ws_id`, `pane` (the key), `name` and `direct = true`.
2. The child environment has `ZYGO_WORKSPACE` and `ZYGO_PANE` (`launcher.rs:747-751`).
3. The member hooks of W§9.1 are registered (`crates/zygo-launch/src/client/claude_code/mod.rs:515`; the OpenCode plugin by its marker gate).
4. `[features] mail` has its member default: on (M§8).
5. The member record is written by the callback and by the exit write (E§5.5).

A direct member does **not** get these parts of a pane member:

- No pre-assigned session id (W§8.3): the arguments stay as typed.
- No results link (AU16): results stay in the session folder, as in a plain launch.
- No definition root and no pin (R§7.4): the profile of the repository resolves at the current folder, as in a plain launch.
- No resume note (W§9.4), no saved overrides at start (OP12), no exit lines (W§8.2 step 7).
- No snapshot child: not from the wrapper (`member.rs:380`) and not from the hook (`workspace.rs:838-846`).
- No tmux call, in the launch, in a hook or in a wake (W-C3).

W-C9 holds. A direct start whose own session argument is the `agent_session` of a record of another key, in a state other than `ended`, and that is not a stale record, is not enlisted: it goes on as a plain launch with the line of E§8. Reason: today such a start outside tmux is a plain launch, and "resume it by hand" (W§7.5) must keep its meaning.

### 5.5 The record: state and end

| Time | Write |
|---|---|
| Callback (the proxy session exists) | Under `lock`: the name choice (E§5.3); the record with `direct = true`, `name`, `name_derived`, state `running`, `launch = { kind, events_off }`, `pending` (this zygo session), `config_dir`, `program`. |
| `SessionStart` (Claude Code), `session` (OpenCode) | The hook commits `pending` and records `agent_session`, as for a pane member (AU60, AU92). It starts no snapshot. |
| Agent exit, the agent was spawned | Under `mail/lock` held exclusive (2 s bound), then `lock`: when `new/` of the key holds no message, remove the record and then the maildir; else set state `ended` and commit as `record_exit` does (`member.rs:538`). A `mail/lock` that is not taken: set `ended`; the sweep removes the record later. |
| Agent exit, the agent was not spawned | The undo of a hand start (`undo_start`, `member.rs:510`): the record that the key had before comes back, or no record. |
| Launcher crash | No write. The record stays `running` with a launcher that is not live: a stale record. |

A direct member never has the state `resumable`.

The run time (T§2): the member rule applies. The record is new at each start, so the figure is the time since this start.

### 5.6 The sweep of stale records

The sweep removes each stale record that has no message in `new/`, or whose messages in `new/` are all older than `[mail] keep` (the age is the ULID time of the file name; no file is opened). It sets `ended` on each other stale record. It never changes a pane member record or a record whose launcher is live.

Lock order: `mail/lock` exclusive first (2 s bound; M§5), then `lock`. Under both: the check, the record removal, then the removal of `mail/<key>/`. A delivery holds `mail/lock` shared from its record read to its last link (M§5), so no message lands between the check and the removal. A `mail/lock` that is not taken skips the sweep, with no line.

The sweep runs:

1. in `direct_start`, before the launch;
2. in the repair step of `up` and `down` (W§8.1 step 5), where the maildir prune of M§5 runs today;
3. at the exit of a direct member, for its own record (E§5.5).

A person removes a record at any time with `zygo ws forget-pane <key>`, which refuses a live launcher as today (`admin.rs:1069-1077`).

### 5.7 Mail

| Case | Direct member, Claude Code | Direct member, OpenCode 1.x |
|---|---|---|
| Mailbox, `mail_send`, `mail_read`, `mail_list`, `zygo mail …` with `ZYGO_PANE` | Yes | Yes |
| Mail comes during a turn | The Stop block of M§7.1: the member reads before its turn ends | No Stop block (as a pane member). No turn-end wake, because that wake types into a pane. The M§7.2 line comes at the next user message |
| New prompt, or start of the main loop | The M§7.2 line with the unread count | The M§7.2 line at the user message (`chat.message`) |
| Idle | No wake by zygo | No wake by zygo |
| Status line | The member name and the unread count (M§9a) | No HUD (H§3) |

The Stop block and the M§7.2 line need no tmux: the hooks read `mail/<key>/new/` only (`workspace.rs:249-258`, `:608-620`). The Stop block is skipped only in phase `draining` or `stopping` (`workspace.rs:612`), so that `down` does not wait for mail. `down` does not wait for a direct member (E AU7), so a direct member gets the Stop block in each phase.

**The wake.** zygo has one wake mechanism: `send-keys` into the pane of the member, on the tmux server of the workspace (M§7.3). A direct member has no pane, so it has no wake. `wake` (`crates/zygo-workspace/src/mail/wake.rs:134`) returns `Outcome::NoPane` (`wake.rs:59`) for a direct record before the idle probe, the wake lock and each tmux call. It writes no `errors.log` line and queues no retry. The OpenCode turn-end schedule (`workspace.rs:360-372`) and the `mail-wake` event (`workspace.rs:392`) do nothing for a direct member.

**What the sender is told.** The send report marks each target that is a direct member, from the record read under `mail/lock`:

- `zygo mail send`: `sent <id> to <label> (no pane: zygo cannot wake it; it reads at its turn end or its next prompt)`.
- `mail_send`: each such entry of `sent` has `"wake": "none"`. An entry of a pane member has no `wake` field, as today.

**What the member is told.** In M§8a item 8, a direct member gets another tail in place of "zygo tells you when mail arrives: before your turn ends, at your next prompt, or with a wake line. Do not poll or wait for mail: end your turn, and you will be woken.":

- Claude Code: `zygo tells you when mail arrives before your turn ends and at your next prompt. This session has no workspace pane, so zygo cannot wake you while you are idle. To get mail while you are idle, start zygo mail watch --timeout 12h as a background command before you end your turn; it ends when mail arrives.`
- OpenCode: `zygo tells you about new mail at your next prompt only. This session has no workspace pane, so zygo cannot wake you. Before you end a long turn, look with mail_list.`

A direct member with no name (E AU5: only when each derived name is held) gets the clause of M§8a item 1 as a pane member does: `you have no mail name; others reach you by pane <key>`, with its member key in place of `<key>`, as built (`crates/zygo-hooks/src/mail.rs`; E§9 row 28). The tail after the member list is the direct tail above.

The tool descriptions of `mail_send`, `mail_read` and `mail_list` end with `Do not poll in a loop.` for a direct member, in place of `Do not poll; zygo wakes you when mail arrives.` (`crates/zygo-mcp/src/tools/mail.rs:26`). The MCP server takes `direct` from the marker.

**The watch (E AU10).** `zygo mail watch` exists (M§8, M-G5). It blocks until a file is in `new/`, with no poll in the model, and with `ZYGO_PANE` set it watches the member's own mailbox. Claude Code starts the agent again when a background command ends. Thus a Claude Code direct member that keeps a watch in the background is woken by its client. Premise EN1 (E§12) checks this on the pinned Claude Code version. When EN1 fails, the Claude Code tail is: `zygo tells you when mail arrives before your turn ends and at your next prompt. This session has no workspace pane, so zygo cannot wake you while you are idle.`

A direct member whose agent sends no member events (`launch.events_off`, AU26) gets no delivery from a hook. Its mail waits for `zygo mail read`.

### 5.8 The verbs

| Verb | With direct members |
|---|---|
| `zygo up` | It does not see them as live launchers (E AU8), so a live direct member never gives `unreachable` (AU87). An enlisted state has no pane, so `up` takes the loadout plan (W§8.1 step 7). `up` keeps each direct record in each plan; `--reset` removes the pane member records only. `up` makes no pane for a direct member, resumes none, and prints no detached line for one (W§7.5). Its step 8 write sets `auto_enlisted = false`. A loadout pane name that a direct record has: `up` exits 1 before step 8 with `zygo: loadout pane name <n> is the name of session <key> of this workspace; rename it with zygo ws name <key> <new name>, or end that session, or run zygo ws forget-pane <key> when it has ended`. |
| `zygo down`, `down --all`, `/zygo:down`, `workspace_down` | They act on pane members only. A direct member is not drained (W§9.3 step 5), not saved (step 8), and gets no SIGTERM (step 10). Its hooks give no dispatch block and no prompt block (W§9.2). With no tmux session, `down` reports `zygo: <name> is not running`, as today. When direct members are live at the end, `down` prints `zygo: <name>: <n> sessions outside tmux keep running`. A direct member can run `/zygo:down`; it stops the pane members, not itself. |
| The present design for a hand-started pane member | `down` drains it, saves it and sends SIGTERM to its launcher (W§9.3 steps 5, 8, 10), and `up` resumes it. This does not change. `down` thus stops a hand-started **pane** member, and never stops a session that the operator started outside the workspace tmux session. |
| `zygo ls` | A workspace has a row as soon as its state exists. The state column uses pane members only (E AU8), so an enlisted workspace shows `down`. `agents <running>/<saved>/<detached>` counts pane members only. A new column follows it: `direct <n>`, the direct members whose launcher is live. `unread` counts all records. |
| `zygo workspace` | One line per member as today. A direct member has ` direct` after the agent session, before `unread`: `<key> <kind> <state> <agent session id or -> direct[ unread <n>]`. Its state word is `running` when its launcher is live, else `ended`. |
| `zygo attach` | No change. With no tmux session: `zygo: <name> is down; run zygo up -- <name>`. |
| Snapshot | A snapshot never has a direct member in `panes[]`. It keeps the record, and no new pane gets its key (`snapshot.rs:382`, `:825` already count member keys as taken). |
| Resume | `up` never resumes a direct member. A person resumes it with the client's own flag (`zygo claude --resume <id>`) in the folder; it is a new direct member with the same derived name. |
| `zygo ws forget` | Refuses while a direct member is live: `zygo: <name> has <n> running sessions outside tmux (<key>, …); end them first` (exit 1). |
| `zygo ws forget-pane <key>`, `zygo ws name <key> <name>` | They work on a direct record. `ws name` sets `name_derived = false`. |
| HUD | The phase segment (H AU25) is hidden for a direct member: the phase is the state of the tmux session, which does not hold it. The member name and the mail segments show. |

`[limits] max_members` (R§9.4) and the config-directory pool (R§9.5) are for loadout members; a direct member is in neither. A direct member has no job (R§9.3).

## 6. State and view changes

| Place | Change |
|---|---|
| `workspace.json` | `auto_enlisted`: `true` in a state that a launch made; absent means `false`. `up` step 8 and `zygo mail sync` from a terminal remove it. |
| `members.<key>` | `direct`: `true` for a direct member; absent means `false`. `name_derived`: `true` when zygo derived the name; absent means `false`. |
| `view.json` | `workspace.member.direct`: `true` for a direct member; absent means `false` (`crates/zygo-core/src/session_view.rs:141-152`). |
| Launcher callback | A new result `SetMember(Member)`, beside `NotMember` (`launcher.rs:90-102`): the launcher puts that member in place of `LaunchOpts.member` before it builds the view, the settings and the environment (`launcher.rs:559-567`). It is not logged as an error. |

`version` stays 1. An older zygo keeps fields that it does not know (AU78). `members{}` keys keep the AU84 check (`state.rs:500`).

## 7. Security and trust

### 7.1 M-C6: a cloned repository cannot send mail

- Enlistment sends nothing. Mail is sent only by `mail_send` or `zygo mail send`.
- Enlistment reads no file of the repository. It runs only the git calls of `find_checkout`, which `up` runs today. W-C5 holds: no workspace file is read, and no agent is started through a workspace.
- A name comes from `--name` (the operator), or from the workspace name (the folder name of the main worktree on this machine, E§5.2) and a word of zygo. No file content of the repository gives a name. Accepted limit: the folder of a submodule is set by its superproject, so a superproject can choose the workspace part of a derived name of a session that starts in that submodule's own workspace. The name is a valid member name, never a reserved name, and never a name that is held.
- A direct member has the mail tools, as each member. Its mail reaches only the members of its own workspace.
- W-C7 holds: the record holds no argument (E AU12).

### 7.2 S-G6: the opt-in of the mail sync

The opt-in is `[mail.workspace.<name>] sync` in user config, by workspace **name** (S§11). The name comes from the folder name of the main worktree, and the first state with a name keeps it (AU2). Before this design, a state existed only after `zygo up`. Now a launch makes it. Without a guard, `zygo claude` in a clone whose folder has the name of a configured workspace could start a sync with the remote of that clone.

**Guard (E AU13).** While `auto_enlisted` is `true`:

- No hook, no tool and no watch starts a sync child, and no pass runs for the workspace.
- A send to a remote address is refused with `zygo: mail sync of <name> waits for the operator; run zygo mail sync or zygo up in a terminal`.
- `zygo mail ls` shows the sync line `mail sync: off until the operator runs zygo mail sync or zygo up for this workspace`.
- `zygo mail sync` with `ZYGO_SESSION` set (an agent runs it) refuses with the line above (exit 1).
- `zygo mail sync` with no `ZYGO_SESSION` removes `auto_enlisted` and then runs. `zygo up` removes it in step 8.

When a launch makes a state whose name has a `sync` key in user config, it prints `zygo: mail sync of <name> starts after you run zygo mail sync here one time`.

S-C6 and S-C7 hold: only user config turns sync on, and the opt-in stays the operator's consent for one workspace.

**Registry (E AU14).** The own registry (`own_names`, `crates/zygo-mail-sync/src/sync.rs:1047-1052`) leaves out each record with `name_derived = true`. Mail to such a name from another machine is still delivered when the sender knows the name.

## 8. Failure handling

The line of a launch that is not enlisted is `zygo: this session is not in the workspace: <reason>`. The launch then goes on as a plain launch (E AU11). With `--name`, the launch stops instead (exit 1) with the same line and `; nothing started`.

| Case | Behavior |
|---|---|
| The folder is in no git repository | A plain launch, no line. With `--name`: `zygo: --name needs a git repository; nothing started` (exit 1). This line takes the place of `zygo: --name needs a pane of a workspace; nothing started` (`member.rs:69`). |
| git is not found, a git call fails or passes 5 s | The line, with the reason of `find_checkout`. |
| The state cannot be read | The line, with the read error (E§5.2). |
| `lock` is not taken in 5 s, or the write fails | The line: `could not write the member record: <error>`. |
| W-C9 (E§5.4) | The line: `agent session <id> belongs to pane <other key>`. |
| The state went away during the launch (`zygo ws forget`) | The line: `no workspace state for <id>`. The callback makes no state again for a launch that read one before. |
| A hook cannot read the state or `mail/` | C6: no block, no line in the context (M§10). |
| The exit write fails | One line, `zygo: could not save the exit record of session <key>: <error>`; the sweep handles the record later. |

## 9. Places in the code that assume a pane

Each place is at commit `31bdba57`. "Change" names the E§ rule that the build applies.

| # | File and line | What it assumes | Change |
|---|---|---|---|
| 1 | `crates/zygo/src/cmd/member.rs:961-965` | No `TMUX`, no `TMUX_PANE` or no `ZYGO_WORKSPACE`: not a member (`HandStart::V1`) | E§5.1 step 3 |
| 2 | `crates/zygo/src/cmd/member.rs:958` | `ZYGO_SESSION` set: not a member | E AU1 |
| 3 | `crates/zygo/src/cmd/member.rs:1019` | A member key comes only from a tmux pane (`snapshot::assign_key`) | E AU4 |
| 4 | `crates/zygo/src/cmd/member.rs:69`, `:1071-1075` | `--name` needs a pane of a workspace | E§5.3, E§8 |
| 5 | `crates/zygo/src/cmd/member.rs:1076` | `V1` and `V1Said` run `Launcher::run` with no member | E§5.1 |
| 6 | `crates/zygo/src/cmd/member.rs:99-105`, `:380`, `:409` | Each member gets the definition root, the pre-assign, the snapshot at exit and the results link | E§5.4 |
| 7 | `crates/zygo-launch/src/launcher.rs:559-567`, `:679`, `:747-751` | The member of a launch is fixed before the callback; the callback can only drop it | E§6 `SetMember` |
| 8 | `crates/zygo-core/src/session_view.rs:141-152` | The marker names a pane | E§6 `direct` |
| 9 | `crates/zygo-workspace/src/state.rs:723-733` | `live_launcher` counts each record: a live record with no tmux session is `unreachable` | E AU8 |
| 10 | `crates/zygo-workspace/src/up.rs:1480-1483`, `:2098` | The same, in `up` step 6 and in `attach` | E AU8 |
| 11 | `crates/zygo-workspace/src/up.rs:1546-1548` | `--reset` clears all member records | E§5.8 |
| 12 | `crates/zygo-workspace/src/up.rs:1842-1849` | A record with no pane is a detached member | E§5.8 |
| 13 | `crates/zygo-workspace/src/snapshot.rs:822-825` | A member starts only in phase `up` or `draining`, with a key from a pane | E AU7 (no change for pane members) |
| 14 | `crates/zygo-workspace/src/down.rs:1113-1116` | A gone session with a live record is `unreachable` | E AU8 |
| 15 | `crates/zygo-workspace/src/down.rs:1239-1244` | The drain reads each member record | E§5.8 |
| 16 | `crates/zygo-workspace/src/down.rs:1369-1376`, `:1359`, `:907-918` | The save and the SIGTERM go to each record whose launcher is live | E§5.8 |
| 17 | `crates/zygo-workspace/src/repair.rs:56-61`, `:131` | The repair counts each live record | E AU8 |
| 18 | `crates/zygo-workspace/src/admin.rs:293` | `zygo ls`: a live record with no session is `unreachable` | E AU8 |
| 19 | `crates/zygo-workspace/src/admin.rs:373-387` | `agents`: a record with no pane is detached | E§5.8 |
| 20 | `crates/zygo-workspace/src/admin.rs:441-451` | `zygo workspace` has no word for a member with no pane | E§5.8 |
| 21 | `crates/zygo-workspace/src/admin.rs:804`, `:860` | `ws forget` asks tmux and `live_launcher` only | E§5.8 |
| 22 | `crates/zygo-workspace/src/admin.rs:39`, `:433-438`; `crates/zygo/src/cmd/mail.rs:36`, `:574-592` | `no workspace for this session or folder` when no `zygo up` made a state | E AU3 (the state now exists; the code does not change) |
| 23 | `crates/zygo-workspace/src/mail/wake.rs:134-194` | The wake finds a pane with `@zygo-pane` and types into it | E§5.7 |
| 24 | `crates/zygo-workspace/src/mail/wake.rs:205-214`, `:382` | The deferral and the wake use `ws.tmux_socket`; with none they would ask tmux's default server | E§5.7 (no call for a direct member) |
| 25 | `crates/zygo-hooks/src/workspace.rs:336-338`, `:360-372`, `:392`, `:443-455` | The OpenCode turn-end wake and the `mail-wake` job need the workspace tmux server | E§5.7 |
| 26 | `crates/zygo-hooks/src/workspace.rs:584`, `:736-742` | The prompt block and the dispatch block apply to each member during `draining` and `stopping` | E§5.8 |
| 27 | `crates/zygo-hooks/src/workspace.rs:838-846` | Each session commit starts a snapshot child | E§5.4 |
| 28 | `crates/zygo-hooks/src/mail.rs:57-61` | Item 8 promises a wake; the no-name clause says "by pane" | E§5.7 |
| 29 | `crates/zygo-mcp/src/tools/mail.rs:26` | The tool text promises a wake | E§5.7 |
| 30 | `crates/zygo-mcp/src/tools/mail.rs:277-284`; `crates/zygo/src/cmd/mail.rs:274-280` | The send report has no wake result | E§5.7 |
| 31 | `crates/zygo-hooks/src/statusline/phase.rs:98-109` | The phase segment shows for each member | E§5.8 |
| 32 | `crates/zygo-mail-sync/src/sync.rs:356`, `:1047-1052`; `crates/zygo-hooks/src/workspace.rs:716-726` | Each state can sync; each valid name is published | E§7.2 |

Places that already work for a direct member, with no change: the mail store and name resolution by member key (`mail/mod.rs:251-271`, `mail/names.rs:16-45`); the Stop block and the M§7.2 line (`workspace.rs:608-620`); the MCP mail gate by the marker and `[features] mail` (`tools/mail.rs:95-102`); the member hooks by the marker (`client/claude_code/mod.rs:515`); the HUD name and mail segments (`statusline/mail.rs:31`, `statusline/data.rs:551`); the plan choice of `up` for a state with no pane (W§8.1 step 7); the key sets of the snapshot (`snapshot.rs:382`, `:825`).

## 10. Both clients

| Part | Claude Code | OpenCode 1.x |
|---|---|---|
| Enlistment, state, record, name, sweep | Yes | Yes |
| `mail_send`, `mail_read`, `mail_list` | Yes | Yes |
| Mail during a turn | Read before the turn ends (Stop block) | **Cannot.** Named at the next user message |
| Mail at a prompt or a start | Yes | Yes |
| Idle wake by zygo | **No** (no pane) | **No** (no pane) |
| Idle wake by the client | With a background `zygo mail watch` (EN1) | **None in this design.** No input of OpenCode 1.x that starts a turn from outside is known; this design did not test one |
| HUD name and unread count | Yes | No HUD (H§3) |
| Mail sync from the member hooks | Yes (`session`, `prompt`, `stop`, `tool-end`) | Yes, for the events that the plugin sends |

OpenCode 2.x is the work of P5-33 to P5-38. This design adds nothing to it.

## 11. Build outline

One row, P5-40. Each step is test-first: write the named tests, see them fail, then write the code. Each test name starts with `enlist_`, so the check command of a step runs only its tests. Put each test in the test module, or the crate `tests/` file, that holds the tests of that source file today. Tests use stub agents and an injected clock; no test runs a real `claude`, `opencode` or `tmux`, and none waits on the wall clock (S-C9).

After the last step: `cargo test --workspace --locked --no-fail-fast` and `cargo test -p zygo-scan --test forbidden_content`, with zero failures.

### Step 1: state fields and the live rule

Files: `crates/zygo-workspace/src/state.rs`.

- `Workspace.auto_enlisted: bool`, `MemberRecord.direct: bool`, `MemberRecord.name_derived: bool`; each `#[serde(default)]` and not written when `false`.
- `Store::live_launcher` (`:723`) passes over a record with `direct`.
- `Store::live_direct(&Workspace) -> Vec<String>`: the keys of the direct records whose launcher is live, in key order.

Tests: `enlist_state_fields_default_false_in_an_old_file`, `enlist_state_fields_round_trip_and_are_absent_when_false`, `enlist_live_launcher_skips_direct_records`, `enlist_live_direct_lists_live_direct_records`.

Check: `cargo test -p zygo-workspace enlist_`

### Step 2: the view marker

Files: `crates/zygo-core/src/session_view.rs`.

- `Member.direct: bool`, `#[serde(default)]`, not written when `false`.

Tests: `enlist_marker_direct_defaults_false`, `enlist_marker_direct_round_trips`, `enlist_marker_without_direct_is_written_as_before`.

Check: `cargo test -p zygo-core enlist_`

### Step 3: the enlistment library

Files: new `crates/zygo-workspace/src/enlist.rs`; `crates/zygo-workspace/src/lib.rs`.

- `member_slug(folder: &str) -> String` (E§5.3).
- `choose(ws, live, explicit, base, fresh_key) -> Result<Choice, NameHeld>`: the pure name and key choice of E§5.3. `Choice { key, name: Option<String>, name_derived, reused }`. `NameHeld { key, direct }`.
- `new_state(id, name, common_dir, main_root, now) -> Workspace` (E§5.2).
- `sweep(store, sessions_dir, keep, now, bound) -> Vec<String>` (E§5.6); it returns the removed keys.

Tests: `enlist_slug_table` (`Phase-5`→`phase-5`, `my repo`→`my-repo`, `2026-plan`→`w-2026-plan`, `---`→`session`, a name of 40 characters is cut to 32 with no `-` at the end), `enlist_choose_takes_the_free_base`, `enlist_choose_passes_over_a_reserved_name` (`zygo`→`zygo-2`), `enlist_choose_passes_over_a_pane_member_name`, `enlist_choose_passes_over_a_live_direct_name`, `enlist_choose_takes_the_key_of_a_stale_record`, `enlist_choose_refuses_a_held_explicit_name`, `enlist_choose_explicit_name_takes_a_stale_record`, `enlist_choose_gives_no_name_after_99`, `enlist_new_state_is_down_with_no_tmux_field_and_passes_the_read_check`, `enlist_sweep_removes_a_stale_record_with_no_unread_mail`, `enlist_sweep_keeps_a_stale_record_with_unread_mail_as_ended`, `enlist_sweep_removes_a_stale_record_whose_unread_mail_is_older_than_keep`, `enlist_sweep_does_not_change_pane_members_or_live_direct_members`, `enlist_sweep_does_nothing_while_mail_lock_is_held`.

Check: `cargo test -p zygo-workspace enlist_`

### Step 4: `SetMember` in the launcher

Files: `crates/zygo-launch/src/launcher.rs`.

- `pub struct SetMember(pub Member)`, an error type as `NotMember` (`:90-102`). At `:559-567`: a callback error that is `SetMember` puts its member in `opts.member`, writes no log line, and the launch goes on.

Tests (with the stub agent, `crates/zygo-launch/tests/`): `enlist_set_member_gives_the_view_and_the_environment_the_new_member`, `enlist_set_member_writes_no_error_line`, `enlist_not_member_still_drops_the_member`.

Check: `cargo test -p zygo-launch enlist_`

### Step 5: the direct start

Files: `crates/zygo/src/cmd/member.rs`.

- `MemberCtx.direct: bool`; `direct_start(...)` (E§5.1 step 3, E§5.2; it runs the sweep first); `launch_hand` calls it for `V1` and `V1Said`.
- `Callback`: for a direct member, one `Store::update` that makes the state when it is not there, runs `enlist::choose`, checks W-C9, writes the record (E§5.5), and returns `SetMember`.
- `run_wrapped`: for a direct member, the "not" list of E§5.4, and the exit write of E§5.5.
- The lines of E§5.3, E§7.2 (the sync notice) and E§8.

Tests: `enlist_start_outside_tmux_in_a_repository_is_a_direct_member`, `enlist_start_in_a_pane_of_another_tmux_session_is_a_direct_member`, `enlist_start_with_zygo_session_set_is_a_direct_member`, `enlist_linked_worktree_joins_the_workspace_of_the_main_checkout`, `enlist_first_start_makes_a_down_state_with_auto_enlisted`, `enlist_start_keeps_an_existing_state_and_its_phase`, `enlist_start_outside_git_is_a_plain_launch_with_no_state`, `enlist_name_outside_git_is_refused`, `enlist_pane_member_start_is_as_before`, `enlist_refused_hand_start_is_as_before`, `enlist_direct_record_holds_kind_and_events_off_only`, `enlist_direct_arguments_are_as_typed`, `enlist_direct_start_makes_no_results_link_and_no_snapshot`, `enlist_two_starts_in_one_folder_get_two_names_and_two_keys`, `enlist_start_takes_the_mailbox_of_a_stale_record_with_the_name`, `enlist_held_explicit_name_stops_the_launch`, `enlist_exit_with_no_unread_mail_removes_the_record_and_the_maildir`, `enlist_exit_with_unread_mail_keeps_the_record_as_ended`, `enlist_agent_not_spawned_puts_the_previous_record_back`, `enlist_w_c9_conflict_is_a_plain_launch_with_the_line`, `enlist_unreadable_state_is_a_plain_launch_with_the_line`, `enlist_new_state_with_a_sync_key_prints_the_sync_notice`.

Check: `cargo test -p zygo enlist_`

### Step 6: the hooks, the session text and the HUD

Files: `crates/zygo-hooks/src/workspace.rs`, `crates/zygo-hooks/src/mail.rs`, `crates/zygo-hooks/src/statusline/phase.rs`.

- A direct member: no dispatch block (`:736-742`), no prompt block (`:584`), no snapshot child (`:838-846`), no turn-end schedule (`:360-372`), nothing in `mail-wake` (`:392`). The Stop block in each phase.
- Item 8: the tails of E§5.7, by `direct` and by the client.
- The phase segment is hidden for a marker with `direct`.

Tests: `enlist_stop_blocks_for_unread_mail_with_no_tmux_session`, `enlist_stop_blocks_for_a_direct_member_in_phase_draining`, `enlist_prompt_and_session_start_give_the_unread_line`, `enlist_direct_member_gets_no_dispatch_block_in_draining`, `enlist_direct_member_gets_no_prompt_block_in_stopping`, `enlist_session_commit_of_a_direct_member_starts_no_snapshot`, `enlist_opencode_turn_end_schedules_no_wake_for_a_direct_member`, `enlist_mail_wake_event_does_nothing_for_a_direct_member`, `enlist_item_8_for_a_direct_claude_code_member`, `enlist_item_8_for_a_direct_opencode_member`, `enlist_item_8_for_a_pane_member_is_as_before`, `enlist_hud_hides_the_phase_and_shows_name_and_mail_for_a_direct_member`.

Check: `cargo test -p zygo-hooks enlist_`

### Step 7: the wake and the send report

Files: `crates/zygo-workspace/src/mail/wake.rs`, `crates/zygo-workspace/src/mail/mod.rs`, `crates/zygo/src/cmd/mail.rs`, `crates/zygo-mcp/src/tools/mail.rs`.

- `wake` returns `NoPane` for a direct record, right after the record lookup (`wake.rs:142-144`).
- Each entry of the send report has `direct`, from the read under `mail/lock`.
- The CLI line and the `"wake": "none"` field (E§5.7). The tool text for a direct member.

Tests: `enlist_wake_of_a_direct_member_is_no_pane_with_no_tmux_call_and_no_log_line`, `enlist_after_send_queues_no_retry_for_a_direct_member`, `enlist_cli_send_line_says_no_wake_for_a_direct_member`, `enlist_cli_send_line_for_a_pane_member_is_as_before`, `enlist_mail_send_tool_gives_wake_none_for_a_direct_member`, `enlist_mail_tools_are_listed_for_a_direct_member`, `enlist_mail_tool_text_for_a_direct_member_promises_no_wake`.

Check: `cargo test -p zygo-workspace enlist_ && cargo test -p zygo-mcp enlist_ && cargo test -p zygo enlist_`

### Step 8: the verbs

Files: `crates/zygo-workspace/src/up.rs`, `crates/zygo-workspace/src/down.rs`, `crates/zygo-workspace/src/repair.rs`, `crates/zygo-workspace/src/admin.rs`.

- `up`: keep direct records (`:1546-1548` and the restore plan); the name check before step 8; `auto_enlisted = false` in step 8; no detached line (`:1842-1849`); the sweep in the repair step.
- `down`: pass over direct records in the drain (`:1239`), the save (`:1372`) and the stop (`:1359`); the "keep running" line; the sweep in the repair step.
- `repair`: `:131` counts pane members only.
- `admin`: `agents` (`:373`), the `direct <n>` column of `ls`, the `direct` word of `status` (`:441-451`), the refusal of `forget` (`:804`, `:860`).

Tests: `enlist_up_builds_the_loadout_on_an_enlisted_state_and_keeps_direct_records`, `enlist_up_with_a_live_direct_member_is_not_unreachable`, `enlist_up_reset_keeps_direct_records`, `enlist_up_restore_keeps_direct_records_and_makes_no_pane_for_them`, `enlist_up_refuses_a_loadout_name_that_a_direct_record_has`, `enlist_up_removes_auto_enlisted`, `enlist_up_prints_no_detached_line_for_a_direct_record`, `enlist_down_does_not_drain_save_or_signal_a_direct_member`, `enlist_down_with_no_tmux_session_and_a_live_direct_member_says_not_running`, `enlist_down_prints_the_outside_tmux_line`, `enlist_down_still_stops_a_hand_started_pane_member`, `enlist_repair_of_stopping_passes_over_a_live_direct_member`, `enlist_snapshot_keeps_direct_records_and_gives_no_pane_their_key`, `enlist_ls_row_of_an_enlisted_workspace`, `enlist_workspace_status_marks_a_direct_member`, `enlist_attach_to_an_enlisted_workspace_says_down`, `enlist_forget_refuses_while_a_direct_member_is_live`, `enlist_forget_pane_removes_an_ended_direct_record`.

Check: `cargo test -p zygo-workspace enlist_`

### Step 9: the mail sync guard and the registry

Files: `crates/zygo-config/src/schema.rs` (`SyncOff`, `:769`), `crates/zygo-workspace/src/state.rs`, `crates/zygo-mail-sync/src/sync.rs`, `crates/zygo-hooks/src/workspace.rs`, `crates/zygo-hooks/src/mail.rs`, `crates/zygo-mcp/src/tools/mail.rs`, `crates/zygo/src/cmd/mail.rs`.

- `SyncOff::Unconfirmed`, with the lines of E§7.2.
- One function, `sync_for_workspace(cfg, &Workspace)`, in `zygo-workspace`: `Unconfirmed` when `auto_enlisted`, else `zygo_config::sync_for(cfg, &ws.name)`. Each of the nine callers of `sync_for` uses it: `sync.rs:356`; `workspace.rs:724`; `zygo-hooks/src/mail.rs:109`; `tools/mail.rs:174`, `:190`; `cmd/mail.rs:232`, `:346`, `:633`, `:668`.
- `zygo mail sync`: with no `ZYGO_SESSION`, remove `auto_enlisted` under `lock` before the pass; with `ZYGO_SESSION`, the refusal.
- `own_names` (`sync.rs:1047`) leaves out a record with `name_derived`.

Tests: `enlist_sync_for_workspace_is_unconfirmed_for_an_enlisted_state`, `enlist_hook_starts_no_sync_child_for_an_enlisted_state`, `enlist_pass_does_not_run_for_an_enlisted_state`, `enlist_remote_send_is_refused_for_an_enlisted_state`, `enlist_mail_ls_shows_the_waiting_sync_line`, `enlist_mail_sync_from_a_terminal_confirms_and_runs`, `enlist_mail_sync_from_an_agent_is_refused_for_an_enlisted_state`, `enlist_hook_starts_the_sync_child_for_a_direct_member_of_a_confirmed_state`, `enlist_registry_leaves_out_a_derived_name`, `enlist_registry_keeps_an_explicit_name_of_a_direct_member`.

Check: `cargo test -p zygo-mail-sync enlist_ && cargo test -p zygo-hooks enlist_ && cargo test -p zygo-mcp enlist_ && cargo test -p zygo enlist_`

### Step 10: the premise and the live check

Files: `scripts/premises/live-mail.sh`, `docs/premises.md`, `docs/live-checks.md`.

- EN1 (E§12), on the pinned Claude Code version. When EN1 fails, the Claude Code tail of E§5.7 is the short one, and `enlist_item_8_for_a_direct_claude_code_member` changes with it.
- Live check: in a linked worktree, outside tmux, `zygo claude`; then, from a second terminal in the main checkout, `zygo workspace`, `zygo mail ls`, `zygo mail send <name>`; the first session reads the mail at its turn end.

Check: `sh scripts/check-premises.sh` and `sh scripts/premises/live-mail.sh`

## 12. Premise the build verifies

| Id | Premise | When it fails |
|---|---|---|
| EN1 | On the pinned Claude Code version, a command that the agent started in the background and that ends while the agent is idle starts a new turn of the agent, with no key from a person. `zygo mail watch` is such a command: it ends with exit 0 when a message is in `new/`. | The watch sentence leaves the Claude Code tail (E§5.7). An idle Claude Code direct member then gets mail only at its next prompt. |

## 13. Acceptance

1. A session that `zygo claude` starts in a git repository, outside tmux, with no state for the repository: the state exists after the start, in phase `down`; `view.json` has the marker with `direct`; `zygo workspace` in the folder names the member; `zygo ls` has the row.
2. The same for `zygo opencode`.
3. A session in a linked worktree and a session in the main checkout are members of one workspace, with two names.
4. A second session sends mail to the first by name. The first, in a turn (Claude Code), is blocked at its Stop and reads the mail. The first, at a prompt, gets the unread line.
5. The send to a direct member reports that zygo cannot wake it. No tmux call is made.
6. `zygo down` in a workspace with pane members and one live direct member stops the pane members, and the direct member runs on with no signal and no change of its record. `zygo up` after it resumes the pane members and makes no pane for the direct member.
7. `zygo up` in an enlisted workspace builds the loadout, and the direct member stays a member.
8. At the exit of a direct member with no unread mail, its record and its maildir are gone. With unread mail, a resume of that session reads it; a new session does not.
9. A session that starts outside a git repository has no marker, and no state is made.
10. With `[mail.workspace.<name>] sync` set and an enlisted state, no sync runs until `zygo mail sync` or `zygo up` by a person. After it, the hooks of a direct member start the sync child.
11. No workspace file of a repository is read by enlistment, and a state holds no argument of a direct member.
12. Each pane member test of the workspace, mail and mail sync suites passes with no change of its expected text, except the `--name` line of E§8.

## 14. Alternatives rejected

- **A key form of its own for a direct member (for example `s` plus 8 characters).** Each AU84 check, the mail folder rule, the reserved-name rule of M§6, the HUD key check (M§9a) and `ZYGO_PANE` would change. The pane-key form with `direct = true` changes none of them.
- **A hidden tmux session per direct member, so that the wake works.** It breaks the rule ("no tmux") and W-G6 in spirit: zygo would start a long-lived process that the operator did not ask for.
- **A wake by `send-keys` into the operator's own tmux pane, when the direct member runs in one.** zygo would type into a pane of a session that is not its own (W-C3), with no `@zygo-pane` mark to prove what the pane runs. It also does nothing for a session outside tmux, which is the observed case.
- **A wake file or socket that the client reads.** No such input is known in Claude Code or OpenCode 1.x, and the code has none.
- **Keep each direct record after the session ends (as a pane member record).** Each headless run and each short session would leave a record and a maildir for ever. The rule of E AU6 keeps a record only while it holds unread mail.
- **Remove the record at exit also with unread mail.** Mail that came during the last turn would be lost with no word to the sender.
- **No name for a direct member; mail by key only.** The key is random and new at each start. The operator's observed fault is "another agent could not reach it by mail".
- **A name from the agent kind and a number (`claude-1`).** It says nothing about the work, and the next start in the same worktree would get another name by chance.
- **`down` stops direct members too.** `up` has no pane to bring them back to, and the operator started them in a terminal of the operator's own. The brief forbids it.
- **A state `version` 2.** Each older zygo would refuse each state (AU29). The new fields are additive and an older zygo keeps them (AU78).
- **Enlistment in `zygo hook` or in the proxy.** Membership is decided once, in the cmd layer, before the view is written (AU58, AU102).
- **The sync opt-in by workspace id.** It closes the name risk of E§7.2 with no flag, but it changes the config that operators have written (S§11).

## 15. What would change these calls

- The operator wants `down` to stop direct members: E AU7 changes; a direct member then needs a saved launch and a resume rule.
- The operator wants no automatic sync guard: E AU13 goes, and S-G6 is then "by name, first state".
- A client gets an input that starts a turn from outside (OpenCode 2.x, P5-35): the wake of E§5.7 gets a second mechanism.
- EN1 fails: E AU10 goes (E§12).
- The operator wants direct records kept across sessions: E AU6 changes to the pane member rule, with a limit on the number of records.

## 16. Open risks

1. **EN1 is not verified.** The idle wake of a Claude Code direct member rests on a client feature.
2. **OpenCode 1.x direct member.** Mail that comes during a turn or while idle is named only at the next user message.
3. **Each launch in a repository now runs the member hooks** and one git lookup, and writes the state two times (start, exit). Many headless launches at one time in one repository contend for `lock` (5 s bound); a launch that does not get it is a plain launch with a line.
4. **`up` can stop on a name** that a direct member has (E§5.8). The line tells the operator what to do.
5. **The sync guard is a new step for the operator** who uses direct members only: one `zygo mail sync` per workspace.
6. **Each repository where a zygo session ran keeps a state**, also with no member. `zygo ls` lists it. `zygo ws forget <name>` removes it.
7. **A direct member can run `/zygo:down`** and stop the pane members of its workspace.
8. **A superproject can choose the derived name** of a session in a submodule (E§7.1).
9. **Native Windows has no enlistment** (OP5). E OP1 and OP5 are both the operator's; this design keeps OP5.
10. **An older zygo binary on the same machine** does not know `direct`: its `down` would treat a direct record as a pane member. A machine has one zygo binary in normal use.
11. **A hand resume of a conversation that a pane record holds** is a plain launch (E§5.4), so that session has no mailbox.

## Change log

| Date | Section | Decided by | Reason |
|---|---|---|---|
| 2026-11-30 | all | operator (E OP1); author's calls for the rest | First version. The earlier specs recorded the operator's decision wrongly (E§2). |
| 2026-12-01 | 11 step 3 | lead (work graph phase5, node EN-1) | The code has `enlist::member_slug`, `enlist::name_candidates`, `enlist::sweep`, `enlist::join_within` (`join` with the bound of `mail/lock` given) and `enlist::LOCK_WAIT` (5 s, the bound of `lock` of the join write, E§5.2). `sweep` has the signature of step 3 and does not read `sessions_dir`: the store holds the sessions directory. The code has no `choose` and no `new_state`: the name choice and the new state are inside `enlist::join` (pull request #324). The 15 tests of step 3 state their behavior through `join` and `sweep`; six tests of pull request #324 got their E§11 names in this node. |
| 2026-12-01 | 11 steps 4, 5 | lead (work graph phase5, node EN-3) | The code keeps the structure of pull request #324: no `SetMember`, no `MemberCtx.direct` and no callback write. `direct_start` in `crates/zygo/src/cmd/member.rs` runs one `find_checkout` (5 s) for `V1` and `V1Said` (also with `--name`) and gives the checkout to the launcher in `LaunchOpts.enlist_at` (`enlist::Found`, with `state_seen`); the launcher calls `enlist::join_at` (no git call), which makes the state, sweeps, checks W-C9, chooses the name and writes the record of E§5.5 in one write. The record has `pending` and also the committed `zygo_session`. After the agent ends the launcher calls `enlist::leave`; when the agent was not spawned, `enlist::undo`. `join` and `join_within` stay as wrappers. The three step 4 tests state their behavior on this form. The launcher-level step 5 tests are in `crates/zygo-launch/tests/stub_member.rs`; the CLI-level ones in `crates/zygo/tests/auto_enlist.rs`; the two pane tests in `crates/zygo/tests/workspace_member.rs`. |
| 2026-12-08 | 5.7 | phase 11 node SP-1 (`[phase5:31]`) | A direct member with no name (only after 99 held names) gets the clause `you have no mail name; others reach you by pane <key>` with its member key, as built (E§9 row 28). |
| 2026-12-23 | E OP1, E AU1, E AU3, E§5.1 | operator (auto-tmux design D2); author's calls for the rest | An interactive launch outside tmux starts in tmux by default on unix. Direct enlistment stays as the opt-out and fallback path. |
| 2026-12-23 | E AU5, E§5.3, E§5.7, E§7.1 | operator (D14 of `docs/work/auto-tmux/decisions.md`); author's calls for the tables and the second form | A derived name is `<workspace>-<word>`, the words from one theme for each workspace, never the bare workspace name. The build outline (E§11 step 3) shows the first version of the name tests. |
| 2026-12-23 | E AU5, E AU6, E§5.3 | operator (D15 of `docs/work/auto-tmux/decisions.md`); author's calls for the list and its limit | A new session is a new name, mailbox and identity; a resumed session gets its earlier name and mailbox back. |
