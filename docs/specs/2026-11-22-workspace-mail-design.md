# zygo: workspace mail — design

**Status:** approved by the operator 2026-11-22
**Date:** 2026-11-22
**Release:** after phase 2 (needs the workspace of `docs/specs/2026-11-20-workspaces-design.md`)
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`) and `docs/specs/2026-11-20-workspaces-design.md` (`W§n`, decisions `OPn`/`AUn`). `M§n` is a section of this document.

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it before approval. Code references are `file:line` at commit `2d34269`.

---

## 1. Intent

Phase 2 leaves messages between agents out of scope (W§3: "Messages between agents, and wake of one agent by another"). Elephant-goldfish teams still need them. A lead and its workers in one workspace today send messages with an external script that:

1. writes report files to a folder in the system temp directory, which a reboot deletes;
2. types each message into the target pane with `tmux send-keys` to a tmux pane id (`%N`), which changes at each restore (W§5, "Pane key");
3. cuts the start of a long typed message, so long messages go to a file plus a short typed pointer;
4. makes the lead watch the folder with a bounded poll that it must start again after each timeout.

The operator asked for a durable mailbox in zygo **(operator, 2026-11-22)**. Workspace mail gives each member a durable inbox in the workspace state, addressed by a stable name, delivered by the hooks that phase 2 already registers, with no daemon.

## 2. Goals

- **M-G1** A message survives `zygo down`, `zygo up`, a reboot and a crash of the tmux server.
- **M-G2** A member sends to another member by name. No sender knows a tmux pane id.
- **M-G3** A busy member reads new mail before its turn ends. An idle pane member is woken. zygo has no wake for an idle direct member (auto-enlistment design E AU9); the sender is told.
- **M-G4** No size limit from the terminal: a message body never goes through `send-keys`.
- **M-G5** A watcher (a lead agent under a bounded tool, or a person) blocks until mail arrives, with no poll in the model.
- **M-G6** No daemon (W-G6). tmux stays the only long-lived process.

## 3. Non-goals

- Mail between workspaces or OS users. Mail between machines is the mail sync design (`docs/specs/2026-11-24-mail-sync-design.md`, phase-3 items P3-2 to P3-4): a side branch of the repository's remote **(operator, 2026-11-22)**. *(Note 2026-12-08, operator: the non-goal "Mail between workspaces" is reversed in a narrow form. Mail between workspaces of the same OS user on the same machine, only between workspaces that the operator pairs, is the workspace pair mail design, `docs/specs/2026-12-08-workspace-pair-mail-design.md`. Mail between OS users stays a non-goal.)*
- Network delivery, read receipts, threads, priorities, or an order other than the ULID order.
- A workflow (a fixed lead/worker protocol, merge rules, review steps). Mail is a primitive.
- Triggers and automatic actions on mail, other than the wake of M§7.
- Native Windows (OP5).

## 4. Constraints

- **M-C1** W-C1 to W-C9 apply. C6 applies to each new hook branch: a mail error never breaks the agent.
- **M-C2** Mail is content. It is an exception to W-C7: it lives only under `mail/` (M§5), never in `workspace.json`, never in `activity.json`, a log or a usage row. C3 is not changed: the proxy stores no body; mail is written by the mail tool and the CLI, not by the proxy.
- **M-C3** Every write is atomic (W-C4): write and `fsync` in `tmp/`, then hard-link into `new/` (a link refuses to replace an existing name), `fsync` `new/`, then remove the `tmp/` name.
- **M-C4** Only the OS user that owns the workspace state can read or write mail (dir `0700`, files `0600`, as AU2). This holds for `mail/`. Synced mail also exists in the repository's object store and on the remote (mail sync design S§13 limit 3, S-C7).
- **M-C5** No mail text reaches a tmux argument (W-C8). The wake text is fixed (M§7).
- **M-C6** A cloned repository cannot send mail. Member names come from user config, from approved repository files (workspace definition design R§7), from `--name`, or, for a direct member, from the folder name of its checkout on this machine (auto-enlistment design E§5.3, E§7.1). No file content of a repository gives a name, and enlistment sends no mail. The side branch delivers mail only after the user-config opt-in (mail sync design S-G6).

## 5. Store

**(author)** One maildir per member under the workspace state directory (W§7.1):

```
~/.local/state/zygo/workspaces/<id>/mail/<pane key>/tmp/<ULID>.json
                                                    /new/<ULID>.json
                                                    /cur/<ULID>.json
```

- The folder is keyed by the pane key (W§5), which stays the same after a restore. The name (M§6) maps to the pane key. A direct member (W§5; auto-enlistment design E§3) has a key of the same form and a maildir of the same form. Its record and its maildir are removed at its exit when it has no unread mail, and by the sweep of E§5.6.
- A message file (version 1): `{ "version": 1, "id": <ULID>, "from": <name or "cli">, "to": <name>, "sent_at": <RFC 3339>, "subject": <text, at most 200 bytes>, "body": <text, at most 1 MiB> }`. Fields that a reader does not know are kept (AU78). With mail sync between machines (mail sync design S§6.2), `from` and `to` can hold a full address `<name>@<host>`: `to` is the address of the target and `from` the address of the sender; the file format and its version do not change. The file format and the ULID names are fixed so that phase 3 can carry the same files on a side branch with no change (`docs/roadmap/phase-3.md`, P3-2): a message file is never edited after its link into `new/`, and the move to `cur/` is local read state, not part of the message.
- Send: write `tmp/<ULID>.json` (`0600`) and `fsync` it, hard-link it to `new/<ULID>.json` (a link refuses to replace an existing name), `fsync` `new/`, then remove the `tmp/` name. A send to `all` writes one file per member, sender excluded.
- Read: move `new/<ULID>.json` to `cur/<ULID>.json` the same way (hard-link into `cur/`, then remove the `new/` name), then return it. A link that fails because the file is gone means another reader took it: skip it.
- Retention: the sweep (AU69) deletes `cur/` files older than `[mail] keep = "30d"`. A maildir exists only for a pane key that has a member record. Every path that removes a member record removes `mail/<key>/`: `zygo ws forget-pane <key>`, `zygo up --reset`, and every other path that drops a record. `zygo ws forget` deletes `mail/`: after its mail sync steps (mail sync design S§7.6 steps 1-3) it takes `mail/lock` exclusive and holds it while the state folder is renamed out of the workspace list (W§12), so no delivery is between its record read and its last link while the folder goes. The rename moves the locked file with the folder, so every taker of `mail/lock` (a delivery, a read, a removal, a remote send) checks, right after it gets the lock, that the locked file is still the file at `mail/lock` (the same device and inode, no link followed); a taker that waited for a forget fails the check, releases the lock and finds no workspace, even when a new workspace of the same id has a new `mail/lock` there. A `mail/` that is a link or not a folder is no mail and takes no lock. A forget that cannot take the lock in 2 s refuses with `zygo: cannot forget <name>: mail is busy; try again` (exit 1), and the state stays. A delivery does not create a maildir for a key that has no member record. A delivery takes `mail/lock` shared, reads the member records under it, and holds it until its last link into `new/`; it delivers only to a key that has a record in that read, and `zygo mail send` and `mail_send` resolve `to` on that read and take the labels of their output and the members they wake (M§7.3) from it. This holds for every delivery, also the import and the refused-message notice of the mail sync (mail sync design S§8.5, S§8.6). A remote send of the mail sync (`outbox::send_remote_with`, mail sync design S§8.1 row 1) takes `mail/lock` shared, as a delivery (`Delivery::begin`), from before it makes the first outbox folder until after its link into `mail/outbox/` (FX-28); so `zygo ws forget` counts that file again under the lock and refuses on a higher count, or the send finds no workspace and writes nothing (mail sync design S§7.6 step 4). It refuses as a delivery: `zygo: mail is busy; try again` after 2 s. A removal of `mail/<key>/` takes `mail/lock` exclusive, reads the member records under it, and removes `mail/<key>/` only when the key has no record. A missing `mail/` needs no lock and is not made. Neither waits more than 2 s: a delivery that cannot take the lock is refused with `zygo: mail is busy; try again`; a removal that cannot take it leaves the maildir, prints one line, and the next removal (`forget-pane`, `up`, `repair`) removes it. So that such a maildir does not stay, the repair step of `up` and `down` in phase `up` or `down` also removes every maildir with no record, best effort (`up` runs this step for every saved state, also before it finds a running session): an error or a held lock is ignored, with no line, and leaves it to the next removal. `up` removes the maildirs of the records that it dropped after its `phase = up` write or after its undo write, never before, because the undo puts `plan.forget` records back. A read takes `mail/lock` shared for its listing of `new/` and its moves into `cur/`, so no removal runs between them; it waits at most 2 s and is then refused with `zygo: mail is busy; try again`, and a missing `mail/` needs no lock. A read never makes `mail/` or `mail/<key>/` (only `cur/`, when `new/` has a message) and follows no link at `mail/`, `mail/<key>/`, `new/` or `cur/`: a link there is refused. These checks stop a link that is present when they run; a link that another process of the same user swaps in during the move is not covered (a full fix needs folder-relative `openat`, `linkat` and `unlinkat`).
- Limits: a send that would put more than `[mail] max_unread = 500` files in the target's `new/` is refused with `zygo: <name> has 500 unread messages`.

## 6. Names

**(author)** A loadout pane gets an optional `name` (W§11 schema addition): `^[a-z][a-z0-9-]{0,31}$`, unique in the loadout. `up` copies it into the `panes[]` entry and the member record. A hand-started pane member (AU9) takes `--name <n>` on `zygo claude` / `zygo opencode`. With no `--name` and no name that it keeps (a resumed session, or the pane's own unused name), a new session gets a derived name `<workspace>-<word>`; it has no name, and gets mail by pane key only, when each candidate is held. The window of the pane takes the member name when the pane is alone in it and the window has its automatic name or the earlier `@zygo-name` of the pane. A direct member takes `--name <n>` too, with no pane; with no `--name`, zygo derives its name from the folder name of its checkout (auto-enlistment design E§5.3), so each direct member has a mail address. `all`, `cli`, `zygo` and every name of pane-key form `^k[a-z2-7]{8}$` (W§5) are reserved, so `mail_send`'s `to` (a name or a pane key) is never ambiguous. `zygo` is the sender of the mail sync notice for a refused message (mail sync design S§8.6); like `cli`, it has no inbox. Names are checked at each read, as AU84.

A rename by `zygo ws name <key> <name>` changes the name; mail stays in the pane-key folder.

**Addresses (mail sync design S§5, S§7.2).** An address is `<name>@<host>`: `<name>` is a member name as above, `<host>` is the name of one workspace on the side branch, form `^[a-z0-9][a-z0-9-]{0,31}$`. A `to` value is one of:

- `<name>` or a pane key: a member of this machine. A bare name never means a remote member.
- `<name>@<host>`: with a host of this workspace (mail sync design S§7.5), the same as `<name>`; with another host, a remote member (mail sync design S§8).
- `all`: the members of this machine, as M§5. Not sent to other hosts.

A send to an address whose name is reserved (`cli@<host>`, `zygo@<host>`) is refused: they have no inbox.

## 7. Delivery

### 7.1 Busy member: the Stop hook

**(author)** The `Stop` hook of a member with `[features] mail` on (W§9.1) reads the count of `mail/<own key>/new/`. When it is not zero, the input's `stop_hook_active` is `false` and the workspace phase is not `draining` or `stopping` (`fixtures/claude-code/hooks/Stop-main.json:11`), it prints `{"decision":"block","reason":"zygo: <n> new messages; read them with mail_read"}`, so the agent reads the mail before its turn ends. With `stop_hook_active = true` it prints nothing (no loop; Claude Code also caps consecutive Stop blocks at 8, `fixtures/claude-code/settings-schema.json:1247-1249`). While the phase is `draining` or `stopping` it does not block, so `down` does not wait for unread mail (M§9). `busy` is cleared as in AU43 only when the hook does not block. A member with `[features] mail` off has no mail tools: its `Stop` hook does not read `mail/` and does not block.

### 7.2 New turn: UserPromptSubmit and SessionStart

**(author)** For a member with `[features] mail` on, when `new/` is not empty, the member gets one line, `zygo: <n> new messages; read them with mail_read`, at each prompt and at the start of its main loop:

- Claude Code: the `UserPromptSubmit` hook adds the line as context, and the main-loop `SessionStart` adds the same line after the resume note (W§9.4).
- OpenCode: *(Note 2026-12-02, OC-6, OpenCode 2 design V§6.4.8, V-D13: the V2 plugin has no `chat.message` hook. Its prompt hook `ctx.session.hook("prompt")`, only for a member and a top session, sends `zygo hook workspace --event message` with `{ sessionID }` and waits; for a non-empty reply it calls `ctx.session.synthetic({ sessionID, text: <line>, description: "zygo mail" })` once and then queues `--event message-seen`. A synthetic message is saved in the conversation, is not the user's own text and is outside the system blocks; the hook side, the offered and announced ids and the rest of this paragraph do not change.)* The plugin's `chat.message` hook, for each user message of the main session (the main role's `zygo/` model, not a known child session), calls `zygo hook workspace --event message` after its queued member calls; the hook prints the line only when the message's session is the main session that the plugin's `session` call recorded for the member (`agent_session`, AU104), so a child session never gets it, in whatever order the plugin sees its events. When the hook prints the line, it records the ids in `new/` as offered (`mail-offered.json` in the session folder); the plugin adds the line to that message as one text part with `synthetic: true` and then queues `zygo hook workspace --event message-seen` for the same session, which records the offered ids that are still in `new/` as announced to this launch (`mail-seen.json` in the session folder) and removes `mail-offered.json`. So ids count as announced only after the line reached the plugin: a line that does not reach it (the plugin's 10 s timer, a non-zero exit, a lost output) or a `message-seen` call that fails leaves the ids unannounced, and the next user message gets the line again (a line can come twice, never zero times). The line is then part of the saved user turn, and the first message of a session is its main-loop start. Mail that comes during a turn is delivered at the end of that turn (M§7.3). The session text that the plugin adds to each model request (AU104) holds no mail line, so its `system` blocks stay the same while the unread count changes and stay in the cached prefix (§10.4 of the base design; session text design T§11).

No hook puts mail text into the context. A member with `[features] mail` off gets no line, and its hooks do not read `mail/`.

### 7.3 Idle member: the wake

**(author)** After a send, the sender's process wakes each target member that is idle by the idle rule of AU26 and whose launcher is live (AU74):

1. Read `@zygo-pane` of the target pane and check that it equals the target pane key, and `@zygo-ws` of the session (AU63). A mismatch: no wake.
2. `send-keys -t <pane id> -l "zygo: you have mail; read it with mail_read"`, then `send-keys -t <pane id> Enter` (two calls; the text is fixed, M-C5).
3. When both calls succeeded, record `woken_at` for the pane in `mail/<key>/wake.json` under the wake lock (`mail/<key>/wake.lock`). A wake that fails or is stopped before this step records nothing, so the next wake types the text again: a duplicate, never a lost wake. A `woken_at` that cannot be written after a sent text gives one `errors.log` line, and the wake counts as sent; the next wake inside `wake_gap` then types the text again, in the same direction. A second wake within `[mail] wake_gap = "30s"` sends nothing: the first one already queued a turn.

The idle rule and `wake_gap` use one clock, the time of the wake, for all three AU26 rules.

Retry. A wake can meet a member that is idle by AU26 rules 1 and 2 at a time when it cannot be sent: AU26 rule 3 counts a member as busy for 10 s after its last model request ended (the quiet window: mail sent in those 10 s, or the OpenCode turn-end wake below), and `wake_gap` skips a wake within 30 s of the last sent one, also when the turn that the earlier wake started has already ended and new mail came after it. Such a wake is deferred, not dropped:

- Quiet window: the only failed AU26 rule is the rule 3 time test (`busy` is `false`, the running set is empty, no tool runs, no request is in flight, and `last_request_end` is less than 10 s before the wake time or at most 10 s after it). The rest is the rest of the window.
- Gap: the member is idle by all three AU26 rules (the rule is applied before the gap) and `woken_at` is within `wake_gap` of the wake time. The rest is `woken_at + wake_gap` minus the wake time (0 when `wake.json` cannot be read).

The waker asks the workspace's own tmux server (its `-S` socket, W-C3) for one `run-shell -b` whose shell command is `sleep <s>; printf '%s' '{"try":<n>}' | ZYGO_SESSION_DIR='<session folder>' '<zygo>' hook workspace --agent claude-code --event mail-wake >/dev/null 2>&1`. `<s>` is the rest rounded up to whole seconds, plus 1; `<n>` is the next try: the first wake is try 1, and the retries are 2 to 4. Both paths pass the AU54 path check, and each `#` is doubled (AU55). Before it asks, the waker checks that `<zygo>` is an executable regular file; a sender whose binary was replaced while it ran sees `<path> (deleted)` and uses `<path>` when that is one. A program that is not one gives no job and one `errors.log` line, so a job never fails to start in silence. The waker is the sender's process (it uses its own zygo program), the OpenCode turn-end hook or a `mail-wake` job. tmux runs the command as its own short child, so no zygo process outlives its work and tmux stays the only long-lived process (M-G6).

The `mail-wake` event does nothing in phase `draining`, `stopping` or `down` (`zygo down` cannot cancel a queued job), with no `workspace.json`, or when its session folder is not the member's live one (the member started again in the meantime; that start's M§7.2 line delivers). Else it wakes the member by steps 1-3 (with the idle rule and `wake_gap`) only when there is mail to announce: a Claude Code member when `new/` is not empty; an OpenCode member when `new/` holds an id that this launch has not announced, and it records the ids as announced only when the wake typed its text. So a retry at the end of a gap types nothing when the member's turn has read the mail. A try that again meets the quiet window or the gap defers once more, up to try 4, which is enough for a chain of quiet window, gap and quiet window; a try 4 that meets either writes one `errors.log` line, and then, as after every busy answer, the M§7.1 Stop block, the M§7.2 line or the next OpenCode turn end delivers. A proxy status that cannot be read is busy (AU26) and gives no retry. A deferral that tmux refuses writes one `errors.log` line (M§10, tmux unreachable at wake). Several jobs for one member give at most one sent wake per `wake_gap`: the wake lock and `wake_gap` (step 3) skip the others, and an OpenCode job finds its ids announced.

A busy member is not woken by the sender; M§7.1 delivers to a Claude Code member. A member whose launcher is not live is not woken; M§7.2 delivers at its next start. OpenCode: the wake is the same, and OpenCode has no Stop block, so the end of a turn delivers: the plugin's `stop` call (the turn end of AU27) first clears `busy`, then, when `new/` holds an id that this launch has not announced (by the M§7.2 line or by an earlier wake), the hook schedules try 1 of the wake: one `run-shell -b` of the command above with `sleep 0` and `{"try":1}`. The `mail-wake` job then wakes the member's own pane by steps 1-3 (with the idle rule of AU26, the retry and `wake_gap`); its last request has just ended, so try 1 is nearly always deferred, and a later try sends it. The ids count as announced only when a wake typed its text; a wake that is skipped (busy, no pane, mismatch, not live) or fails announces nothing, so a later turn end tries again. One arrival gives at most one sent wake; a turn with no new mail schedules none; no wake in phase `draining`, `stopping` or `down` (M§9). The wake's prompt then gets the M§7.2 line.

Waits. The OpenCode `stop` call waits at most 1 s for `activity.lock` (AU56) and makes at most one tmux call (the schedule, 2 s bound), so it ends well within the plugin's 10 s timer; it reads no proxy status and takes no wake lock. A `mail-wake` job (a hook run by tmux, under no plugin timer) waits at most 1 s for the proxy status read and 1 s for the wake lock (AU56), and makes at most six tmux calls of 2 s each (five for the wake, one to defer); a lock not taken in that time is a failed wake with one `errors.log` line, and the mail stays unannounced. The sender's process waits for the wake lock (its holder is bounded by the tmux call bounds) and at most 2 s for the status read.

### 7.4 Direct members

**(author; auto-enlistment design E§5.7)** A direct member (W§5) has no pane. M§7.1 and M§7.2 apply to it with no change: they need no tmux, and a session that `zygo claude` or `zygo opencode` started outside tmux gets the Stop block (Claude Code) and the line. M§7.3 does not apply: no wake is typed, no retry is queued and no `errors.log` line is written (the wake result is `NoPane`), and the OpenCode turn-end wake does not run. Thus an idle direct member gets its mail at its next prompt, and an OpenCode direct member gets mail that came during a turn at its next user message. The sender is told: `zygo mail send` prints `sent <id> to <label> (no pane: zygo cannot wake it; it reads at its turn end or its next prompt)`, and `mail_send` gives that entry of `sent` the field `"wake": "none"`. A Claude Code direct member can keep `zygo mail watch` as a background command (M-G5; E AU10).

## 8. Agent tools and CLI

**(author)** MCP tools on the zygo MCP server, added in `crates/zygo-mcp/src/tools/` and gated by `[features] mail` (default on in a workspace member, off otherwise), registered in `build_with` (`crates/zygo-mcp/src/tools/mod.rs:14-35`):

| Tool | Input | Effect |
|---|---|---|
| `mail_send` | `to` (name, pane key, `all`, or `<name>@<host>`, mail sync design S§7.2), `subject`, `body` | M§5 send, then M§7.3 wake; to a remote address: the S§8.6 send-time pass, the outbox write, then the sync child (mail sync design S§8.1). Returns the ids. |
| `mail_read` | `max` (default 10) | M§5 read, oldest first. Returns the messages. |
| `mail_list` | — | Unread count and the subjects of `new/`, without a read; `remote`: the addresses of the member cache (mail sync design S§10.4). |

CLI (W§12 additions):

| Command | Does |
|---|---|
| `zygo mail send <to> [--subject <s>] [--file <path> \| -]` | Send as `cli` (or as the member when `ZYGO_PANE` is set). `<to>` can be `<name>@<host>` (mail sync design S§7.2): to a remote address, the S§8.6 send-time pass, the outbox write, then the sync child (S§8.1). |
| `zygo mail read [--name <n>] [--max <k>]` | Read a member's mail (default: the member of this pane). `<n>` is a member of this machine; `<name>@<this host>` works as `<name>` (S§7.2). |
| `zygo mail ls [<name>]` | Unread counts per member, then the sync line when sync is set for the workspace (S§10.3); or subjects for one member of this machine (S§7.2). |
| `zygo mail watch [<name>] [--timeout <dur>]` | Block until a file lands in `new/`, print one line per message (`<id> <from> <subject>`), exit 0; exit 1 at timeout (default 25m). For a lead under a bounded tool (for example a Monitor tool). It does not move the file. With sync on, it starts the sync child at its start and then each `sync_gap` and does not wait for it; imported mail shows at the next look (S§8.1). `<name>` is a member of this machine (S§7.2). |
| `zygo mail sync [--name <workspace>] [--prune] [--take-host] [--new-identity] [--drop-host <host>] [--yes]` | Sync the workspace's mail with the side branch of its remote (mail sync design S§8.1, S§8.3, S§7.6). |

Slash forms: `/zygo:mail` (list) only, per O14; send and read stay tools, because their text is content.

`mail_list` also returns the current member names, so an agent can find a member that joined after its session started.

### 8a. Instructions to the agent

**(author)** An agent uses mail with no prompt from a person. Three places carry the instructions:

1. **Session text.** For a member with `[features] mail` on, the session text (§8.6) gains item 8, after the mechanics text, built at each main-loop `SessionStart` (so a resume gets the current names):
   > Workspace mail: you are `<name>` in workspace `<workspace name>`. Members: `<name>, <name>, …`. Send with mail_send (to a name, or `all`); read with mail_read; mail_list shows unread mail and the current members. zygo tells you when mail arrives: before your turn ends, at your next prompt, or with a wake line. Do not poll or wait for mail: end your turn, and you will be woken.

   A member with no name gets `you have no mail name; others reach you by pane <key>` in place of the first clause. A direct member (automatic enlistment E§5.7) that has no name gets the same clause, with its member key as `<key>`: it has no pane, and others reach it by that key (E§9 row 28). A direct member has no name only after 99 held names (E AU5). The item is not appended to subagent prompts (unlike item 7): mail is between members, and a subagent reports to its member through its result.

   With mail sync on for the workspace (mail sync design S§11) and a member cache (`mail/sync/members.json`, S§7.3) that is not empty, item 8 gains one clause after the member list, before "Send with": `Other machines: <address>, <address>, …; mail them by the full address.` Each address is `<name>@<host>`, in host order, then names as stored, each address once. At most 64 addresses; when there are more, the last of the 64 is followed by `, and <n> more; mail_list lists all`, where `<n>` is the number of addresses left out. Sync off, a config that does not load, or an empty cache gives no clause. The clause holds addresses only (S§10.4).

   With a job (workspace definition design R§9.3), the member list shows each member's job in brackets, and a member with no job by its name alone: ``Members: `orchestrator (orchestrator), worker-1 (worker), elena` ``. Item 8 then ends with one sentence for the member's own job. The orchestrator: `Your job: orchestrator. Give work to the workers with mail_send, collect their results with mail_read, and check each result against its brief.` A worker: `Your job: worker. Take your work from <orchestrator> by mail, do it through your zygo-<role> subagents, and send the result to <orchestrator> with mail_send.`, where `<orchestrator>` is the orchestrator's name (its pane key when it has none), or `the member that gave you the work` with no orchestrator. A value other than `orchestrator` or `worker` counts as no job, in the member list and for the sentence. No job gives no sentence. With mail off there is no item 8, so no job sentence.
2. **Tool descriptions.** `mail_send`, `mail_read` and `mail_list` each end with the same rule: "Do not poll; zygo wakes you when mail arrives."
3. **Delivery lines** (M§7.1-7.3) name the tool to call: `read them with mail_read`.

A direct member gets another tail in item 8 and another last sentence in the tool descriptions, because zygo cannot wake it (auto-enlistment design E§5.7).

The text holds names and tool names only, no message text (M-C2), and nothing about a context window (C7).

## 9. Interplay with phase 2

- `down` does not wait for unread mail (it is durable). During `stopping`, `mail_send` returns `zygo: workspace is stopping` (AU86).
- When `new/` is not empty, the main-loop `SessionStart` adds the M§7.2 line after the resume note (W§9.4). The resume note adds no second line.
- A detached member (W§7.5) keeps its mail; `up` lists its unread count with the detached line.
- `zygo workspace` and `zygo ls` show unread counts per member.
- A wake never counts as a `UserPromptSubmit` for AU26 until the agent's turn starts.

## 9a. Status line (HUD)

**(operator, 2026-11-22)** Two fixed segments join the HUD of `docs/specs/2026-11-21-statusline-hud-design.md` (`H§n`). Both are pinned segments of the default layout of line 1 (status line design SL§6.1): they are never removed for width. The user can move them or leave them out (SL-D5). Both follow the rules of the workspace phase segment (H AU25): shown only for a workspace member, read fresh on each call, never cached, hidden on any read error, no dependency of the hook on `zygo-workspace`.

| Segment | Text (Nerd / plain) | Shown when | Source | Color | Place | Width |
|---|---|---|---|---|---|---|
| Member name | `<name>` / `<name>` | the member has a name (M§6), and the name is not equal to the worktree segment's name (H AU21) | the member's `name`, written by the launcher into the session view's workspace marker: a new field `name: Option<String>` on `Member` (`crates/zygo-core/src/session_view.rs:103-106`, today `ws_id` and `pane` only), added with `#[serde(default)]` so older views still load | bold default, `1` | first group of the default layout, right after the workspace phase | 32 cells (H AU19) |
| Unread mail | `✉ <n>` in both sets (plain set changed by HUD OP15, 2026-12-02) | `n` ≥ 1 | the store's unread count (M§5): the regular files named `<ULID>.json` (`^[0-9A-HJKMNP-TV-Z]{26}$` before `.json`) in `mail/<pane key>/new/`; a link, a folder or any other name is not counted, and a missing `new/` counts 0. This is the same number `zygo workspace` shows. The pane key from `view.workspace.member.pane` | yellow `33` | first group, after the member name | `99+` above 99 |

- Neither segment is dropped for width (as the phase segment, H AU25).
- The hook validates the pane key (`^k[a-z2-7]{8}$`, WS AU84) before it builds the path, reads the directory with the H§7.7 deadline, takes each entry's type from the directory read (no link is followed), and counts only the regular `<ULID>.json` files, with its own copy of the ULID check (no dependency of the hook on `zygo-workspace`); it never opens a message (M-C2). The status line reaches only the user (H-C4), so the count tells the agent nothing.
- The name passes `zygo_core::esc` (H-C6), although M§6 already limits it to `[a-z0-9-]`.
- Use: an idle pane whose unread count grows shows a failed wake (M§7.3).

HUD changes: two rows in the segment table (H§6.2), the compact group `[logo, workspace phase, member name, mail, work item, worktree]`, the verbose row-1 groups `[workspace phase], [member name, mail], [work item, worktree, ahead/behind], …` (H AU9), and `✉` U+2709 in the Nerd icon set and in the plain set (H§6.5; HUD OP15, 2026-12-02).

## 10. Failure handling

| Case | Behavior |
|---|---|
| Target name unknown | `mail_send` and `zygo mail send` exit 1 / return an error naming the known names. |
| Write fails partway | The file stays in `tmp/`; the sweep deletes `tmp/` files older than 1 h. |
| tmux unreachable at wake | No wake; the message stays in `new/`; M§7.1-7.2 deliver later. One `errors.log` line. |
| Hook cannot read `mail/` | C6: no block, no context line, one stderr line. |
| Pane reused by another program | M§7.3 step 1 refuses the wake. |

## 11. Configuration

User config only (AU10, AU22):

```toml
[mail]
keep = "30d"
max_unread = 500
wake_gap = "30s"

[[loadout.team.window.pane]]
kind = "claude-code"
name = "elena"          # M§6
```

Mail sync between machines adds `[mail] host`, `[mail] sync_gap` and the per-workspace table `[mail.workspace.<name>]` (keys `sync`, `remote`, `host`); their forms and defaults are in `docs/specs/2026-11-24-mail-sync-design.md` S§11.

## 12. Alternatives rejected

- **A supervisor daemon that owns messages and wakes** (an earlier zygo draft): rejected by W-G6 and A2; the hooks and the sender's own process cover delivery.
- **Mail in git for phase 2** (in `main`, or a side branch at once): one machine needs no sync, and a commit on `main` fills history and races between worktrees. The side branch is the phase-3 transport between machines (P3-2), on top of this local store.
- **Typing the message into the pane** (today's script): cuts long text, races with the agent's input, and breaks on restore.
- **Mail inside `workspace.json`**: breaks W-C7 and makes every snapshot write carry content.
- **A poll in the model**: the lead goes idle when a task outruns its poll, and nothing wakes it (the deadlock that motivated phase 2's drain design).

## 13. Acceptance

1. A message sent before `zygo down` is read after `zygo up` and after a reboot (tmux server killed, `up --all`).
2. A send by name reaches the right member after a restore that changed every `%N`.
3. A 1 MiB body arrives byte-equal.
4. A member busy in a turn reads mail sent during the turn before the turn ends (Stop block, once).
5. An idle member is woken within 2 s of a send; a second send within 30 s does not type again.
6. A wake to a pane whose `@zygo-pane` does not match is refused.
7. `zygo mail watch` returns within 1 s of a send and exits 1 at its timeout.
8. No mail text appears in `workspace.json`, `activity.json`, any log or the usage store.
9. A hook with an unreadable `mail/` exits 0 and changes no decision.
10. The HUD shows `✉ 3` for a member with three unread messages, nothing at zero, and `99+` above 99; no message file is opened (M§9a).
11. The HUD shows the member name for a named member outside a worktree, and shows it once when it equals the worktree name.
12. With no prompt about mail, a member started from a loadout sends a message to another member by name when its task needs one, and ends its turn without a poll; the session text of a resumed member lists a member that joined while it was down (M§8a).

## 14. Premises the first build verifies

- **PM1** A Stop block with `stop_hook_active = false` makes Claude Code 2.1.328 run one more turn that can call an MCP tool.
- **PM2** `send-keys -l` text plus a separate `Enter` submits a prompt in an idle Claude Code and in an idle OpenCode.
- **PM3** `UserPromptSubmit` and `SessionStart` context lines reach the model in both agents.

## Change log

| Date | Section | Decided by | Reason |
|---|---|---|---|
| 2026-11-24 | M§6 | author's call | A name of pane-key form is reserved so `mail_send`'s `to` stays unambiguous (ML-1 review). |
| 2026-11-24 | M-C3, M§5 | author's call | link, not rename, so a delivery or read never replaces an existing message (ML-2 review) |
| 2026-11-24 | M§11 | mail sync design S§16 | Gains `host`, `sync_gap` and `[mail.workspace.<name>]` (S§11). |
| 2026-11-25 | M§6 | mail sync design S§16 | Gains the address grammar (S§7.2) and the reserved name `zygo`, the sender of the S§8.6 refused-message notice, which has no inbox. |
| 2026-11-25 | M§5 | mail sync design S§16 | `from` and `to` can hold a full address `<name>@<host>` (S§6.2); the file format and its version do not change. |
| 2026-11-25 | M§9a | author's call | The HUD count is the store's count (regular <ULID>.json files; a missing new/ is 0), so the HUD and zygo workspace agree (ML-14 review; FX-12). |
| 2026-11-25 | M§5 | author's call | Retention states the record/maildir invariant: a send from an older state read recreated mail/<key>/ after forget-pane, and up --reset dropped records but kept their maildirs (ML-14 review; FX-13). |
| 2026-11-25 | M§7.1 | author's call (ML-10 review) | The Stop block is for a member with `[features] mail` on, which has `mail_read`, and it does not block in `draining` or `stopping`, so `down` does not wait for unread mail (M§9). |
| 2026-11-25 | M§7.2 | author's call (ML-10 review) | The prompt and SessionStart lines are for a member with `[features] mail` on, which has `mail_read` (M§8, M§8a). |
| 2026-11-25 | M§9 | author's call (ML-10 review) | The resume-note bullet said the note adds a second unread line; SessionStart gives only the M§7.2 line, after the note. |
| 2026-11-25 | M§3, M-C4, M-C6 | mail sync design S§16 | Mail between machines is now the mail sync design; M-C4 holds for `mail/`, and synced mail is also in the object store and on the remote; M-C6 holds: the side branch delivers only after the user-config opt-in. |
| 2026-11-25 | M§8a | author's call (lead) | Mail sync design S§16 and S§10.4: item 8 gains the "Other machines" clause after the member list, at most 64 addresses (MS-20). |
| 2026-11-26 | M-C6, M§8a | author's call (lead) | Workspace definition design R§14 and R§9.3: member names also come from approved repository files (R§7); item 8 lists each member's job in brackets and ends with the member's job sentence, after the mail tail, so the S§10.4 clause keeps its place (WD-18). M-C6 keeps the S-G6 side-branch sentence from the mail sync design S§16 row. |
| 2026-11-26 | M§8 | mail sync design S§16 | mail_send takes addresses and runs the send-time pass; mail_list returns the remote addresses (S§7.2, S§8.6, S§10.4; MS-19). |
| 2026-11-26 | M§8 | mail sync design S§16 | CLI: `zygo mail sync` is a new verb; send takes addresses; read, ls and watch take local members; ls ends with the sync line; watch starts the sync child (S§7.2, S§8.1, S§10.3; MS-18). |
| 2026-11-26 | M§5 | author's call (lead) | Deliveries and maildir removals take mail/lock (shared/exclusive) and read the member records under it, so a send from an older state read, or one in flight, cannot make mail/<key>/ again after a record removal; up removes dropped maildirs after phase = up or its undo (FX-13). |
| 2026-11-26 | M§5 | author's call (lead) | A read takes mail/lock shared for its list and moves, so a removal cannot run between them, and follows no link at mail/, mail/<key>/, new/ or cur/ (FX-13 review F1, F2). |
| 2026-11-26 | M§5 | author's call (lead) | The repair step in phase up or down and up on a running session also remove maildirs with no record, best effort, so one left by a failed removal does not stay (FX-13 review F3). |
| 2026-11-26 | M§5 | author's call (lead) | zygo mail send and mail_send label and wake from the member records read under mail/lock, not from their older read (FX-13 review F4). |
| 2026-11-26 | M§5 | author's call (lead) | up on a running session has no prune of its own: its repair step already removes maildirs with no record, and a second removal only doubled the lock wait (FX-13 review R1-4). |
| 2026-11-26 | M§5 | author's call (lead) | FX-13 review R1-1 recorded: the link checks of a read stop links present at check time; a link swapped in by another process of the same user during the move is not covered (a full fix needs openat, linkat and unlinkat). |
| 2026-11-26 | M§5 | author's call (FX-24 plan) | zygo ws forget renamed the state folder with no mail/lock, so a delivery between its record read and its link made <id>/mail/<key>/ again (FX-13 P2, d4); forget now holds mail/lock exclusive across the rename, after the S§7.6 steps so no question or git call runs under it. The mail sync deliveries are M§5 deliveries (S§8.5, S§8.6). |
| 2026-11-26 | M§5 | author's call | FX-24 review R2 F3: a taker of mail/lock that waited for a forget got the lock of the file that the rename moved into the tombstone, and could then read and write a new workspace of the same id with no exclusion against its removals; every taker now checks that its locked file is still the file at mail/lock (device and inode, no link followed) and else finds no workspace. |
| 2026-11-27 | M§5 | author's call (FX-28) | A remote send linked its file into mail/outbox/ with no lock, so a send after the count of zygo ws forget and before its rename was deleted with the state folder, in no count the operator saw (mail sync design S§7.6 step 4). The remote send (outbox::send_remote_with) is now a taker of mail/lock, shared, from before its first outbox folder until after its link, and checks that its locked file is still mail/lock as every taker does. |
| 2026-11-28 | M§7.2 | author's call (FX-33) | The OpenCode line was in the session text that the plugin adds to the system blocks of each request, so each change of the unread count changed the cached system text (§10.4 marker on the last system block; T§11); OpenCode now gets the line in the user turn through the plugin's `chat.message` hook (live check FX-33, OpenCode 1.19.6). |
| 2026-11-28 | M§7.2, M§7.3 | author's call (FX-33) | FX-33 review F1: with the OpenCode line only at a user message, mail that came while an OpenCode member was busy was never announced (the sender does not wake a busy member, and OpenCode has no Stop block); the OpenCode turn end now wakes the member's own pane once for ids not yet announced. The `message` line is only for the recorded main session, so a child session's message never gets it whatever the plugin's event order. |
| 2026-11-28 | M§7.2, M§7.3 | author's call (FX-35) | M-F1: AU26 rule 3 counts a member busy for 10 s after its last model request, so the OpenCode turn-end wake and every wake for mail sent in the 10 s after a turn end got Busy, nothing tried again, and the member was never woken (M-G3); such a wake is now deferred by one tmux `run-shell -b` that runs the `mail-wake` hook after the window, and the idle rule uses the wake's clock. Review (FX-35 F1-F4): a wake that met `wake_gap` for an idle member was also lost (a turn of an earlier wake ends inside the gap, mail comes after it), so it is deferred to the end of the gap, up to 4 tries with one `errors.log` line at the last; the waker checks that its zygo program is an executable file (a replaced binary is `<path> (deleted)`) and writes one line when it is not; a job whose session folder is not the live one, or that runs in phase `down` or with no `workspace.json`, does nothing; `woken_at` is written after the text and Enter, and the OpenCode `stop` call only schedules try 1, so its waits stay under the plugin's 10 s timer. M-F2: the `message` line counted as announced before it reached the plugin; it now counts after the plugin's `message-seen` call. M-F3: the hook path waited without bound for `wake.lock` and 2 s for the proxy status; each is now at most 1 s. Rejected: a wake that skips rule 3 after the member's own turn end (misses mail sent by others in the window, weakens AU26), a check after every turn end (a process per turn), a sender that waits or leaves a detached sleeper (blocks the sender; a daemon, W-C2). |
| 2026-11-30 | M-G3, M-C6, M§5, M§6, M§7.4 (new), M§8a | operator (the rule, restated 2026-11-30); author's call for the design (auto-enlistment design E§4) | The earlier text recorded the operator's decision wrongly: it gave a mailbox, a name and mail delivery only to a member in a pane of the workspace tmux session (W-C6, OP9 and AU9 as they were). The operator's rule is that each zygo session in a git repository is a member with a mailbox. A member with no pane (a direct member) now has a name and a maildir, and gets mail by the hooks; it has no wake, and the sender is told. |
| 2026-12-02 | M§7.2 (OpenCode, dated note) | author's call (OpenCode 2 design V§6.4.8, V-D13; node OC-6) | OpenCode 2 has no `chat.message` hook; the V2 plugin gets the line in its prompt hook and adds it as one synthetic message (`description` `zygo mail`), then sends `message-seen`. The hook side does not change. |
| 2026-12-02 | M§9a (first paragraph; table row Member name, column Place) | status line design SL§12 (P5-2), built by SL-2 | HUD OP4 is replaced by SL-D1: line 1 has a layout config. The member name and mail segments are pinned segments of the default layout, and the user can move them or leave them out (SL-D5). |
| 2026-12-02 | M§9a (row Unread mail; the HUD changes paragraph) | operator (HUD OP15); merged by SL-19 | The plain set shows `✉` as the Nerd set does: no label word. |
| 2026-12-08 | M§8a item 1 | phase 11 node SP-1 (`[phase5:31]`) | A direct member with no name gets the no-name clause with its member key, as built (`crates/zygo-hooks/src/mail.rs`; auto-enlistment design E§5.7). |
