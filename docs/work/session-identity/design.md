# Session identity

## Intent and scope

An agent knows its name before it starts work. The operator can resume it by name in the same checkout. Mail follows the conversation, not the terminal or the name.

This covers Claude Code, OpenCode and agy. Include the wrong initial name on continue and picker selection, and missed or misread agy resume flags (backlog lines 16, 72–73 and 79 at design time). The backlog ranking is advice, not a request to fix unrelated findings. No new clients, changes to native messaging or changes to mail sync between machines.

## Behaviour and interfaces

### Identify the agent

For `zygo-nougat` in `zygo`, inject this line at session start, including on resume:

```text
You are agent Nougat in workspace zygo
```

Use the generated word with its initial capital for display. Keep the full name in existing records and interfaces. `--name <slug>` supplies the agent name, not just the window title. Preserve explicit and loadout names as given. An explicit name wins on resume, as in the [automatic tmux decisions](../auto-tmux/decisions.md) D14–D16.

For mail and resume, select the workspace first. Use the current workspace for a bare name. Match the full name first, then a unique short form, including the spelling shown at start. Only generated names get the derived alias. Resolve mail against active recipients and resume against saved sessions for that client. On ambiguity show matching full names or session identifiers and a retry command. Do not guess. This lookup costs a search of the selected workspace but keeps old addresses working without a second identity store.

### Resume the conversation

`--resume <agent-name-or-native-id>` accepts an agent name or the client's session identifier. Pass a native identifier through even if Zygo has no record. Translate a known agent name to the saved identifier. Use the client's resume form once, not two competing selections. Preserve native pickers, continue and aliases. A fork starts a fresh identity.

Use the actual selection for the first identity text and status line. For a delayed picker or continue, defer the identity line until the selection is known rather than announcing a temporary agent. This costs a later introduction but avoids giving the agent a wrong address.

For agy, launch and identity must agree on `--conversation`, `-r`, `--resume`, supported `=` forms, `-c` and `--continue`. Respect option values and the `--` separator. Use the last effective selection.

### Close and restore the mailbox

On agent exit, remove its active mailbox and stop delivery to it. Retain unread mail privately for the same session only (operator, 2026-12-26, [mailbox decision D2](decisions.md)). Detaching from tmux is not exit. Do not mistake a stale exit notification for the exit of a replacement agent.

Associate unread mail with the workspace, client and session identifier, not the name or pane. The saved association costs a lookup on resume. Restore unread mail even if the active member record is gone. A new session or fork starts empty. No new expiry policy. Mail accepted before exit must not be lost in the transition or delivered to a replacement.

### Address another local workspace

Use the [paired workspace mail design](../../specs/2026-12-08-workspace-pair-mail-design.md) for local pairing, addressing and delivery. A grant from `zygo` to `tools` permits sends in that direction only, for the same operating-system user on one machine. Check permission and repository identity at send and at intake. A reply needs the reverse grant. Bind delivery to the selected agent, not to a later owner of its name. The extra check prevents delivery after permission is withdrawn at the cost of another lookup.

`zygo mail --help` explains setup in the operator's own shell, discovery, sending, reading, replies and removal. Show a working example from `zygo` with a sibling repository `tools` and an active agent `Nougat` there:

```sh
zygo mail pair ../tools
zygo mail pairs
zygo mail send Nougat@ws:tools --subject Review --file review.txt
zygo mail unpair ../tools
```

Explain `pair --both` for replies. Show the workspace in the sender address. Use the same resolution for the command and the agent's `mail_send` tool. The receiving agent gets the usual notification and can read the message. Keep `all` local and `name@host` for machine sync.

### Select the checkout

`--worktree [name]` requests a linked Git checkout. Before creating a named checkout, use Git's registered worktrees for the repository to find it under the main checkout's `.worktrees` and `.claude/worktrees`. Reuse a single match without resetting the branch or files. If both match, show both paths and how to launch from the desired checkout. A directory alone is not proof of a worktree.

For a new unnamed checkout, generate a name in the form `<adjective>-<slug>`, choosing the adjective from a list containing only positive, motivating adjectives: for agent `zygo-cobra`, for example, `smiling-cobra` ([decision D8](decisions.md)). Preserve an explicit name. Pass the name to the client for native creation when its current mode supports it. Otherwise Zygo uses Git to create under `.worktrees` with the same name. This fallback costs a Git operation and gives the same launch option to clients without it. Never create a second checkout when reusing one. Keep the original workspace identity. Save the actual checkout and resume there. If it is missing, report its path instead of silently resuming elsewhere. Do not remove worktrees on exit.

### Return to the caller

After a clean automatic tmux window closes, show the Zygo exit message, including the available resume command, once in the calling terminal. Match the result to that launch, not the shared tmux session. Passing the result back costs one handoff but prevents a different terminal from reporting it. A detach is not a clean exit. Keep errors and the shell visible in a failed pane per the [automatic tmux exit decision](../auto-tmux/decisions.md) D9. Preserve direct launch output and exit status.

### Release the completed work

Operator, 2026-12-26: “make a node to tag the PR for release and launch the release when work is completed”. Prepare the next feature version, 1.6.0, after all six behaviour changes. Identify the release in the pull request title. After review and successful checks, use the pull request's merged commit on `main` for the matching Git tag. Pushing the tag starts `.github/workflows/release.yml`. Verify the run and published release. Do not treat a pull request label or a version change as publication.

## Rejected alternatives

Name-only mail storage exposes mail to a replacement agent. Treating `name@workspace` as local breaks machine sync. Creating a checkout before looking for one can separate the agent from unfinished work. Printing only inside a closing pane loses the exit line.

## Acceptance and test boundaries

Each proposed command selects one test. Check its result and that it ran, not just the command exit code.

| Test | Observable result |
|---|---|
| `names_and_routes` | Capture the first session text for generated and explicit names. Route the displayed and full names to the same agent. Exact names win; ambiguous aliases show choices without sending. |
| `resume_before_first_text` | Controlled clients capture launch arguments and the first identity for name, native identifier, delayed picker, continue, explicit name and fork. Cover agy aliases, repeated flags, values and `--`. |
| `unread_only_on_same_resume` | Read one of two messages, detach, then exit. The inactive address disappears. Reuse the name and receive neither message. Resume the original and recover only its unread message. Exercise exit during delivery and a stale exit after replacement. |
| `paired_cli_and_agent_delivery` | In two local repositories, follow help, send by command and agent tool, verify notification, sender and body at destination. Check reverse refusal, two-way replies, revocation before intake, local broadcast and unchanged sync routing. |
| `worktree_create_reuse_resume` | In a temporary repository check both roots, ambiguity, unchanged local edits, explicit names and generated `<adjective>-<slug>` names from a list containing only positive, motivating adjectives for native and fallback creation, working directory, workspace identity and resume with present and missing checkouts. |
| `exit_in_calling_terminal` | Capture two terminals sharing a workspace. Exit one and detach the other. Only the correct caller sees the exit line after closure. Check a failed launch and direct output separately. |

```sh
cargo test --locked -p zygo --test session_identity names_and_routes -- --exact
cargo test --locked -p zygo --test session_identity resume_before_first_text -- --exact
cargo test --locked -p zygo --test session_identity unread_only_on_same_resume -- --exact
cargo test --locked -p zygo --test session_identity paired_cli_and_agent_delivery -- --exact
cargo test --locked -p zygo --test session_identity worktree_create_reuse_resume -- --exact
cargo test --locked -p zygo --test session_identity exit_in_calling_terminal -- --exact
```
