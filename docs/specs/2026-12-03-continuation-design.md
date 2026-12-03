# zygo: continuation at Stop (P6-3) — design

**Status:** proposed 2026-12-03 (D1)
**Date:** 2026-12-03
**Ledger:** `docs/work/continuation/decisions.md` (rows `D<n>`)
**Frame:** the Phase 6 design `docs/specs/2026-12-03-phase-6-design.md` (`P6§n`): P6§4 and the decision P6-D3. This document expands P6§4 and replaces it as the authority for P6-3. It changes P6§4 in two places: the nudge limit (D6) and the worker panes (D7).
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`), `docs/specs/2026-12-01-feature-modules-design.md` (`FM§n`), `docs/specs/2026-11-25-client-model-design.md` (`K§n`), `docs/specs/2026-11-22-workspace-mail-design.md` (`M§n`), loop detection `docs/specs/2026-12-03-loop-detection-design.md` (`L§n`). `C§n` is a section of this document; `PCn` are its premises.

Each decision cites its ledger row. Rows `By operator` are the operator's decisions; rows `By author` are recommendations for the gate. Code references are `file:line` at commit `5c2f1ef6` (`design/auth-providers`, 2026-12-03). `execute-work` references (`EW§n`) are to act101's skill, as the test copy `fixtures/act101-marketplace/tree/plugin-act-lite/skills/execute-work/SKILL.md` holds it.

This document does not plan work nodes. A later planning step adds them to `docs/work/phase6/graph.md`.

---

## 1. Intent

The operator starts a work graph and comes back later to useful progress. Today the lead often stops when a next step is clear: a node's check failed, a node passed and waits for its keep, or a new node became ready. The operator must then type "continue".

Continuation at Stop removes that idle time. When the lead tries to stop during a run, zygo reads the graph and the recorded check results. When a next step is clear, zygo blocks the stop once and names the step. When the operator talks to the lead, the run pauses, and the lead resumes it only when the dialog is over.

## 2. Goals

- **C-G1.** A run starts only when the lead starts or resumes `execute-work` on a graph. The operator types no extra command (D2, D5).
- **C-G2.** At a main-loop Stop of an active run, zygo gives one of four results: Fix, Continue, Redirect or Allow (C§5.5).
- **C-G3.** zygo nudges a node again only when the node's state changed since its last nudge (D6).
- **C-G4.** Each operator prompt pauses the run. Only the lead's next run start clears the pause (D3, D4).
- **C-G5.** One Stop gets at most one block, also when workspace mail waits (P6§4).
- **C-G6.** The Stop path runs no model. Each reason comes from graph state and recorded check fields only (P6-D3).
- **C-G7.** A check result counts only when the tree of its checkout has not changed since the check ran (P6§4).

## 3. Non-goals

- Nudges in worker panes. They move to Phase 7 with swarm (P7-1) (D7).
- New OpenCode work (D9).
- Running a check on the Stop path. The lead or its implementer runs checks (P6§4).
- A verdict on a node. The lead owns it and may mark a node `BLOCKED` (P6§5).
- An operator command that starts, pauses or ends a run (D2).
- A status-line segment or mail for the run.

## 4. Terms

- **Run:** one execution of one graph, bound to one lead session and one repository (C§5.1).
- **Active run:** a run that is not paused and not ended.
- **Run start:** a call of the zygo tool `run_start` by the lead (C§5.2).
- **Pause:** the run state after an operator prompt (C§5.3).
- **Nudge:** a Stop block that names a next step.
- **Node state:** the pair (node, step key) that a nudge names (C§5.6).
- **Outcome:** one recorded run of a node's acceptance check: node, passed or failed, exit status, checkout root, tree fingerprint (C§5.4).
- **Applicable outcome:** the latest outcome of a node whose tree fingerprint equals the current tree fingerprint of its root.
- **Tree fingerprint:** the hash of a checkout's state that loop detection defines (L§5.5).
- **Worker:** a subagent with an open, not stopped work unit `<program>:<node id>[:<part>]` (§13.3).

## 5. Behaviour

### 5.1 The run record (D2, D10)

zygo keeps one run record for each session: `$ZYGO_SESSION_DIR/work/run.json`. It is read and written under its own lock, `work/run.lock`, as the work log locks (`log::lock`).

The record holds:

- `program`: the graph's folder name in `docs/work/` (`plan::program_name`, `crates/zygo-work/src/plan.rs:41`);
- `root`: the main checkout root of the repository (`plan::root_of`, `plan.rs:48`);
- `state`: `active`, `paused` or `ended`;
- `started`: the time of the first run start;
- `nudges`: for each node id, the step key of its last nudge (C§5.6);
- `loop_nudged`: the start time of the last loop episode that got a Redirect, or none (C§5.5);
- `checks`: for each `IN-PROGRESS` node, its acceptance command (C§5.4), with the size and modification time of `graph.md` when it was read;
- `outcomes`: the last 32 outcomes, oldest first (C§5.4).

The record stores no tool output and no prompt text. A record that cannot be read or parsed counts as no run: zygo allows every stop and records no outcome. The next run start writes a new record.

### 5.2 Run start (D2, D5, D8, D11)

**The tool.** zygo adds one MCP tool, `run_start`, to the module `work_units` (FM§6.1). Its only argument is `program`, a program name. As `work_begin` (`crates/zygo-core/src/module/work_units.rs:11-13`), the hook `work` with the event `run` runs before the tool, because only the hook sees `agent_id` and `cwd`. The tool's reply is the hook's result.

**Gate.** The tool needs a session folder (`TOOL` of `work_units.rs:8`), and its client must block a Stop: the client fact `turn_end == TurnEnd::StopBlock` (`crates/zygo-core/src/client/claude_code.rs:70`). OpenCode has `TurnEnd::Wake` (`crates/zygo-core/src/client/opencode.rs:66`), so the tool is not listed there (D9). The criterion that lists it is A-19.8 (C§5.9).

**The hook's checks.** The hook refuses the call, and changes no record, in each of these cases:

| Case | Reply |
|---|---|
| The call has an `agent_id`: a subagent made it | `run_start: only the lead session starts a run.` |
| `program` is not a program name | `run_start: \`program\` must be 1 to 48 of [A-Za-z0-9._-], the first not \`.\`.` |
| `<root>/docs/work/<program>/graph.md` is missing or malformed (`plan::read`, `plan.rs:276`) | `run_start: no valid work graph at docs/work/<program>/graph.md.` |
| The graph has no open row | `run_start: the graph <program> is complete.` |
| The session is a workspace member in phase `draining` or `stopping` | `run_start: the workspace is stopping; no run starts.` |

**Effect.** Otherwise the hook writes the record:

- No record, an `ended` record, or a record of another `program` or `root`: a new record, `active`, with empty `nudges`, `outcomes` and `checks`.
- A `paused` or `active` record of the same `program` and `root`: the state becomes `active`. `nudges` and `outcomes` stay, so a restart does not repeat a nudge for an unchanged state.

The reply is `run_start: run <program> active: <n> in progress, <m> ready.`

**A planning or standalone session** never calls the tool, because only `execute-work` calls it (D5). So no extra rule is needed for those sessions (P6§4).

**The act101 change (D5, D8).** act101's `execute-work` skill gets this text, in the same pattern as its `work_begin` and `compact` steps:

- In EW§5.1, after step 3: "If the session offers a tool named `run_start`, call it with `program` set to the program. If the tool is absent, skip this step."
- In EW§2 or EW§6: "During a run, each operator message pauses zygo's continuation. When the operator's dialog is over, and the operator has not asked you to wait, call `run_start` again before you continue the graph. Do not call it while the operator is still in a dialog with you."

zygo and act101 release this change in step. Outside zygo, the skill finds no tool and runs as today (D8). When act101 releases it, `scripts/premises/run-all.sh` refreshes the test copy in `fixtures/act101-marketplace/`.

### 5.3 Pause (D3, D4)

- Each `UserPromptSubmit` of the main loop pauses an `active` run: its state becomes `paused`.
- These prompts do not pause:
  - a `/zygo:` line that `zygo hook prompt` consumes (`prompt::consumes`, as `crates/zygo-hooks/src/workspace.rs:566`);
  - a prompt that Claude Code makes for the end of a background task, which starts with `<task-notification>` (premise PC1). A worker's end and a `zygo mail watch` end are such prompts (premise EN1, `docs/premises.md`).
- A Stop of a `paused` run is allowed. zygo writes nothing.
- Only a run start clears the pause (C§5.2). The lead judges from the context when the operator's dialog is over (D4).
- An Esc with no prompt after it sends no hook (premise PW7 7.2). The run stays as it was. The operator's next prompt pauses it.

### 5.4 Outcomes (D12)

The `work` hook records an outcome at `PostToolUse` and `PostToolUseFailure` (`post_tool_with`, `crates/zygo-work/src/hooks.rs:441`). It does so only when all of these hold:

- The session has a run record that is `active` or `paused`.
- The call is a `Bash` call, not run in the background.
- The command runs a node's acceptance check, in one of two ways:
  1. **The agent's unit:** the agent's open unit is `<program>:<id>` or `<program>:<id>:<part>` of the run's program, and `check_dir(command, unit.check)` matches (`hooks.rs:660`). The node is `<id>`.
  2. **The node's contract:** `check_dir(command, cmd)` matches, where `cmd` is the acceptance command of an `IN-PROGRESS` node in `checks`. This covers the lead's own check runs, such as the keep check on the merged tree (EW§5.5 step 2).

**The acceptance command** of a node is the first code span of the `**Acceptance:**` line of `<root>/docs/work/<program>/nodes/<id>.md`. The hook reads it again only when the size or the modification time of `graph.md` changed since `checks` was written. A node file that is missing, over 64 KiB, or has no such line gives no command for that node.

**The outcome** holds:

- `node`: the node id;
- `passed`: `true` for `PostToolUse` that was not interrupted, `false` otherwise (as `hooks.rs:449`);
- `exit`: for a failure, the number of the first line `Exit code <n>` of `error`, as L§5.3; else `0` when passed, or none;
- `root`: the repository root of the check's directory (`repo_root`, with the `cd` directory of `check_dir`);
- `tree`: the tree fingerprint of `root` after the call (L§5.5). With no fingerprint (a timeout, a git error), zygo records no outcome.

**Shared code with P6-4.** The tree fingerprint and the `Exit code` parse are the functions of L§5.3 and L§5.5. The item that is built first builds them.

### 5.5 The Stop decision (D6, D13, D14)

zygo decides at each `Stop` of the main loop: a `Stop` input with no `agent_id`. A `StopFailure` (an API error) is always allowed. A subagent's `SubagentStop` is not part of this item.

The rules apply in order. The first rule that gives a result decides.

1. **No active run.** No record, or a `paused` or `ended` record: Allow.
2. **Drain.** The session is a workspace member in phase `draining` or `stopping` (`crates/zygo-hooks/src/workspace.rs:625`): Allow.
3. **Mail first.** The workspace mail block applies to this stop (M§7.1: a member, unread mail, `stop_hook_active` is `false`, and the phase rule): the mail block is the response, and the continuation gives nothing (C§5.7).
4. **The graph.** `plan::read` of the run's graph, with a 1 s bound. Malformed, missing or over its bound: Allow.
5. **Complete.** The graph has no open row: the record becomes `ended`, and the stop is allowed.
6. **Loop.** `loop_episode(work_dir, "main")` (L§5.11) gives an episode at `enforce`, and its start time is not `loop_nudged`: **Redirect**. zygo writes the start time to `loop_nudged`.
7. **In-progress nodes.** For each `IN-PROGRESS` row of `graph.md`, in table order:
   - **A worker runs for it:** a subagent work unit `<program>:<id>[:<part>]` is open and not stopped (the work logs of the session, `crates/zygo-work/src/join.rs`). Skip this node.
   - **Applicable outcome, passed:** **Continue**, step key `keep:<outcome id>`.
   - **Applicable outcome, failed:** **Fix**, step key `fix:<outcome id>`.
   - **No applicable outcome:** **Fix**, step key `fix:none:<tree>`, where `<tree>` is the tree fingerprint of the node's checkout. The checkout is the path in the row's Refs cell (as `sources.rs:164` reads it). With no checkout path, or no fingerprint, skip this node.
   - The `<outcome id>` is the first 16 hex of SHA-256 of (`passed`, `exit`, `root`, `tree`).
8. **A ready node.** The first node of `Plan.ready` (`plan.rs:36`) that the graph's scheduling permits:
   - the count of `IN-PROGRESS` rows is below `parallel` of the header's `**Run:**` line (1 when the line is missing or unreadable);
   - its `**Files:**` paths do not overlap the `**Files:**` paths of an `IN-PROGRESS` node (a path that ends in `/` covers what is under it).
   
   Such a node gives **Continue**, step key `start`.
9. **Otherwise:** Allow. This covers blocked nodes, nodes that wait for a worker, nodes that wait for the operator, and a graph whose next step zygo cannot find.

**One nudge per state (D6).** Before a Fix or Continue blocks, zygo compares its step key with `nudges[node]`:

- The same key: the state has not changed since the last nudge. zygo allows the stop and goes to no later rule.
- A different key or none: zygo writes the key to `nudges[node]` and blocks.

So "start B, B fails, fix, B passes" gives four nudges with four different keys: `start`, `fix:none:…`, `fix:<id of the failure>`, `keep:<id of the pass>`. A second stop with no change gets no nudge.

`stop_hook_active` does not decide a continuation, because it names no node (P6§4). Only the record decides.

**A failure of zygo** (a lock error, an I/O error, a panic) allows the stop and prints nothing. The continuation never keeps the lead in a turn on its own error.

### 5.6 The texts (D13)

zygo builds each text from vetted fields only: the program and node ids (`plan.rs` id rule), the exit status, and the acceptance command. The command is shown only when it is at most 200 bytes, has no line break, and the redaction check finds no secret in it. Otherwise the text says "the node's acceptance check".

| Result | Text |
|---|---|
| Fix, failed | `zygo: run <program>: the acceptance check of <id> failed (exit <n>) on the current tree: <cmd>. Fix it and run the check again (execute-work 5.2), or hand the node back.` |
| Fix, no result | `zygo: run <program>: <id> has no acceptance result for the current tree. Run its check alone: <cmd> (execute-work 5.2 step 4).` |
| Continue, keep | `zygo: run <program>: the acceptance check of <id> passed on the current tree. Keep the node (execute-work 5.5) and record the verdict.` |
| Continue, start | `zygo: run <program>: <id> is ready. Start it (execute-work 5.2: plan it if it is TODO, then step 2). Its check: <cmd>.` |
| Redirect | `zygo: run <program>: <safe name> failed <n> times with no change to the checkout. Change the approach, ask the operator, or hand the node back as BLOCKED.` |

`(exit <n>)` is left out when `exit` is none. `<safe name>` and `<n>` come from the episode (L§5.7). Each text ends with a fixed sentence: ` If the operator asked you to stop, stop.` As every guard text, the texts are shown to the model and not stored.

The block uses the client's Stop output: `HookReply::Block { reason, suppress_prompt: false }`, rendered by `hook_output` (K§6.1.2), as `stop_block_for` (`crates/zygo-hooks/src/mail.rs:150`). The lead stays in its conversation.

### 5.7 Hook wiring and one response per Stop (D14)

Claude Code runs every `Stop` hook of a session. Two hooks that each block would give two responses. So zygo decides the Stop in one process:

- **A workspace member.** The `workspace` hook's stop path (`crates/zygo-hooks/src/workspace.rs:618-640`) runs the mail rule first, as today. When the mail block does not apply, it calls `continuation::stop` of `zygo-work`. When that blocks, it returns the block and does not clear `busy`, as the mail block does today. Else it clears `busy` as today.
- **Not a member.** A new wiring row runs the `work` hook on `Stop` for a session that is not a member: `Wire { when: When::NotMember, ..row("Stop", None, "work", "--event stop") }` in `crates/zygo-launch/src/client/claude_code/mod.rs:750`. It calls the same `continuation::stop`.
- **Pause.** A new row `row("UserPromptSubmit", None, "work", "--event prompt")` runs `continuation::prompt` for every session. It writes the pause and prints nothing.

The settings goldens and the wiring table test change with these rows (FM§6.6).

### 5.8 What ends a run

- The graph is complete at a Stop (C§5.5 rule 5).
- A run start for another program replaces the run (C§5.2).
- The session ends. The record is in the session folder and is not read by another session.

A pause does not end the run. Nothing else ends it.

### 5.9 Clients and conformance (D9)

| Client | First release | Conformance |
|---|---|---|
| Claude Code | `run_start`, the pause, the outcomes and the Stop decision, built and tested | A-19.8 and A-19.9 full |
| OpenCode | No change. `run_start` is not listed (C§5.2 gate), so no run starts. | A-19.8 and A-19.9 missing |
| Antigravity | No change | A-19.8 and A-19.9 missing |

New criteria of capability A-19 in `docs/conformance/capabilities.toml`:

- **A-19.8** "The lead starts a continuation run with `run_start`; a subagent cannot start one."
- **A-19.9** "During an active run, a main-loop Stop with a clear next step is blocked once per node state; an operator prompt pauses the run."

## 6. Seams

- **Decision core:** a new module `crates/zygo-work/src/continuation.rs`. Pure functions: the Stop rules of C§5.5 over a `Plan`, the node rows, the outcomes, the open worker units, the loop episode and the current tree fingerprints; the step keys; the texts. Unit tests drive each one with no file system.
- **Graph reader:** `plan.rs` gives the Refs cell and the header's `parallel` value. Node files give `**Acceptance:**` and `**Files:**`. One reader with the bounds of SL§6.6.
- **Record:** `run.json` read and write under `run.lock`, in the same module.
- **Hooks:** `post_tool_with` records outcomes. The `work` hook gets the events `run`, `stop` and `prompt`. The `workspace` hook's stop path calls `continuation::stop`.
- **Tool:** `crates/zygo-mcp/src/tools/work.rs` gets `run_start` beside `work_begin`; `crates/zygo-core/src/module/work_units.rs` declares it with the new client gate.
- **Clock and git:** injected, as the P6-4 tree fingerprint. No test measures wall-clock time (K-C6).
- **Integration:** a new test target `crates/zygo-work/tests/continuation.rs` feeds hook payload sequences through the `work` hook entry points. Small graphs live in `fixtures/continuation/`. Payload shapes come from `fixtures/claude-code/hooks/`.
- **Member path:** `crates/zygo-hooks` tests the mail-first rule and the `busy` rule.
- **Conformance:** the two criteria and their test links. `docs/conformance.md` and `docs/conformance.json` are written again with `ZYGO_WRITE_CONFORMANCE=1`.
- **Base spec:** §13.3 (the `work` hook events) gets a dated note that points here.

## 7. Premises

Each premise is a live run on the pinned Claude Code, with its record in `fixtures/claude-code/` and a row in `docs/premises.md`.

- **PC1. Task-notification prompts.** The prompt of a `UserPromptSubmit` that Claude Code makes for the end of a background task (a background subagent, a background `Bash`) starts with `<task-notification>`, and an operator's prompt never does. The EN1 record (`fixtures/claude-code/mail/en1.txt`) shows such a prompt for a background `Bash`. Pass: the record shows the prefix for a background subagent too. Fail: a new ledger row picks another test.
- **PC2. A continued Stop.** A `Stop` block makes the lead run one more turn in the same conversation, and that turn sends no `UserPromptSubmit`. PM1 shows the turn (`fixtures/claude-code/mail/pm1.txt`). Pass: the record also shows no `UserPromptSubmit` input between the block and the next `Stop`. Fail: C§5.3 must not pause on that input; a new ledger row records how it is told apart.

Any premise outcome that changes this design is a new ledger row.

## 8. Alternatives rejected

- **An operator command that starts a run.** The operator would give the same instruction twice (D2).
- **Only Esc pauses.** The operator chose that each prompt pauses, and the lead resumes (D4).
- **zygo's own guidance, or a hook on the skill load, to start a run.** The operator chose that act101's skill calls the tool (D5).
- **`work_begin` with the program as the run start.** EW§5.3 also uses `Unit: <program>` for controller chores, so a chore would start a run. A restart after a dialog would also open a new unit.
- **One nudge per node per run.** The normal start, fail, fix and pass cycle would stall after the first nudge (D6).
- **`stop_hook_active` to stop a second nudge.** It names no node, so a new node could not get its own nudge (P6§4).
- **A second `Stop` hook beside the `workspace` hook.** Two hooks could both block one stop, and the member's `busy` mark would clear while the lead works on.
- **Running the check on the Stop path.** It is slow, and P6§4 leaves checks to the lead.

## 9. Acceptance

The acceptance graph of P6§4 and the extra traces are fixtures in `fixtures/continuation/`: small graphs with node files, and hook payload sequences in the shapes of `fixtures/claude-code/hooks/`. Each trace runs against a temp repository.

- **A makes B ready:** B depends on A. The lead keeps A, sets it `DONE`, and stops. Result: Continue, start B. The lead starts B with no prompt, and B gets no second assignment.

Commands:

- `cargo test -p zygo-work --test continuation` → pass. Beyond the A-to-B trace, it covers:
  - a stale result: a passed check, then an edit in the node's checkout, then a stop gives Fix with no result;
  - a repeated stop with no progress: the second stop is allowed;
  - a new node after progress: after A is kept, B gets its own nudge;
  - the start, fail, fix and pass cycle gives four nudges with no prompt;
  - a stop outside a run is allowed and writes nothing;
  - a member in `draining` with unread mail: one response, and it is not a continuation;
  - a member with unread mail in an active run: the mail block only;
  - an operator prompt pauses; a `<task-notification>` prompt and a consumed `/zygo:` line do not;
  - a stop of a paused run is allowed; `run_start` clears the pause and keeps the nudge record;
  - `run_start` from a subagent is refused and writes no record;
  - a node with an open worker unit is skipped;
  - `parallel` and overlapping `**Files:**` stop a ready node from being named;
  - an `enforce` loop episode gives one Redirect, and the next stop of the same episode is allowed;
  - a complete graph ends the run;
  - a malformed graph, an unreadable record or a git timeout allows the stop;
  - no tool output or prompt text in `run.json`.
- `cargo test -p zygo-hooks` with the name filter `continuation_` → pass: the member stop path.
- `cargo test -p zygo-launch` with the name filter `wiring` → pass: the new rows and the settings goldens.
- `cargo test -p zygo-mcp --test work_verdict` with the name filter `run_start` → pass: the tool's listing and gate.
- `cargo test -p zygo-core --test conformance` → pass, with A-19.8 and A-19.9 in the tree.
- `cargo test -p zygo-scan --test forbidden_content` → pass.
- PC1 and PC2 records exist in `fixtures/claude-code/`, and `docs/premises.md` has their rows.
- act101's `execute-work` has the text of C§5.2, in a release that the pinned marketplace fixture holds.
