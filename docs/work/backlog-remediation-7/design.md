# Backlog remediation 7 design

## 1. Purpose and scope

This program fixes six large defects from the global backlog `docs/backlog.md`. It is wave 3 of the remediation passes on the branch `backlog-remediation-5`; wave 2 is the program `backlog-remediation-6` (closed at `b7324a98`).

Source of scope, from the operator:

- 2026-12-09: "we've been doing a lot of small fixes. let's tackle the big stuff this wave", then "not new features. big issues," (D2).
- 2026-12-09: "yes", to the 7-item pick of about 29 🥟; then "yes", to cut PH-22 after the recon measured 42 🥟 (D2).
- 2026-12-09, backlog-remediation-5 D11 and backlog-remediation-6 D3: no push until every wave is done, all tests pass and the branch review is complete (D3).

A source is cited by its backlog tag. The evidence comes from read-only code checks of 2026-12-09 at `b7324a98`.

## 2. Goals and non-goals

Goals: the six items of §3, each with a test that fails before the fix.

Non-goals:

- **PH-22 `[plugin-host:92]`, the four lost mail scenario walks.** The recon measured 13 🥟 (three crates, two cargo workspaces, crash and race paths). It restores test coverage and fixes no defect that a user sees. It stays in the backlog at 13 🥟 (D2).
- New features: `zygo restore`, the PH-15 instance pool, the PH-21 mail move.
- The live premise runs that these fixes would also deserve (two real Claude Code sessions on one config folder; background timing in a real Claude Code). Each gets a backlog line.

## 3. Items

### 3.1 H1 The plugin workspace hook carries the tests of the dead core hook (PH-23)

Source: `[plugin-host:101]`. 8 🥟 (the backlog said 13; only the tests that drive the dead dispatch move).

Defect. Production runs the plugin hook of `zygo-workspace` (from `zygo hook workspace`). The core dispatch of the workspace hook (`run`, `run_with`, `run_with_sync`, `run_with_wake`, the turn-wake trait and its tmux type, the `DRAINING` and `STOPPING` texts, and about 20 private helpers reached only from them) has no production caller. About 58 of the 102 tests of the four `zygo-hooks` targets drive that dead dispatch; the plugin hook has 8 tests. So the tests prove code that does not run, and the code that runs is thinly tested.

Behaviour after the fix:

- Each dispatch rule that a core test proves is proved against the plugin hook: busy state and tool count, turn start, the `pre-tool` deny while draining or stopping, the stop and drain blocks, mail on `stop`, `prompt`, `message`, `message-seen` and `mail-wake`, the sync child (gap, last start, spawn), enlisted and direct members, and the turn-end wake.
- The rules that only the dispatcher sees (the `/zygo:` consume rule, `--event` check, reply JSON, refusals) are proved through the `zygo` binary.
- The dead core items are deleted. The core helpers with production callers stay, with their tests (the session start, prompt busy mark, snapshot child and note tests, and the render tests of role guard, trim, pre-compact, claims and verdict).
- Mail read error (D4): the plugin keeps its behaviour (one error line, exit 0, and a session-log line), and a plugin test pins it.

Seams: the plugin hook's `run` with its `Inputs` (clock, spawner, turn wake); a recording turn wake and a fake multiplexer in a shared test module of the plugin tests; the `zygo` binary with the built default set for the dispatcher rules.

### 3.2 H2 Overlapping Claude Code sessions keep the user's default model

Source: `[phase11:23]`, and the killed-launcher part of `[phase11:27]`. 8 🥟.

Defect. Each launch keeps the `model` value of Claude Code's user settings in memory at start and restores it at exit when the value is then a role name. A second session that starts while the first has run `/model lead` keeps `lead` as its start value. The first session restores the original; the second session later sees `lead` equal to its kept value and writes nothing. The user's default model stays `lead` for every later plain `claude` run. A killed launcher restores nothing, and the next launch keeps the role name the same way.

Behaviour after the fix (D5):

- One record per config folder, in zygo's cache folder (not in Claude Code's folder), keyed by the settings path. It holds the original value and the live launchers of that folder, each with its process start token.
- At start, under a file lock: create the record when absent, with the current value as the original, unless the current value is a role name and no record exists (then the original is unknown and nothing is restored later; one warning line); add this launcher.
- At exit, under the lock: remove this launcher and every dead one. The last live launcher restores the original, and only when the current value is a role name.
- A record whose launchers are all dead is taken over by the next start: its original is still the original.

Seams: the guard's start and restore with a temp config folder and a temp cache folder, in both exit orders; a dead launcher entry.

### 3.3 H3 A late-started background process group is killed at stop

Source: `[crates/zygo-hooks/src/bg.rs:419]` (backlog-remediation-2 D9 and review finding 3). 5 🥟.

Defect. At stop, zygo kills a background group whose leader is gone only when a live member started at most 2 s after the mark line. A group whose members all started later (`sleep 5 && server &`) survives the stop. The 2 s rule exists because a group id can be reused by another program once the whole group ends, and a member started before the mark proves the group is ours.

Behaviour after the fix (D6, replaces backlog-remediation-2 D11 for this rule):

- When a Bash call ends, zygo adds to its record each live member of the group, with its process id and start token.
- At stop, a group whose leader is gone is killed when a member recorded at call end is still alive, with the same start token, in the same group, or when the 2 s rule holds as today.
- Safety: a live process keeps its id, start time and group, so while a recorded member lives the group id cannot be reused. The residual is a group id freed and reused inside the same Bash call.

Seams: the stop hook with a record and a live group, as the existing leaderless-record tests do (the record time set in the past; no sleep); the call-end hook that writes the members.

### 3.4 H4 The gpt-5.6 routes price long prompts with the long-context tier

Source: `[phase7:HB-8]`. 2 🥟.

Defect. The built-in catalog rows of `gpt-5.6-sol`, `gpt-5.6-terra` and `gpt-5.6-luna` have no `long_context` tier, so a prompt above 272,000 input tokens is priced at the base rate and under-reported.

Behaviour after the fix (D7). The `openai` route of each row gets the tier `above = 272000`, with the long-context rates of the Standard table of the vendor price page (https://developers.openai.com/api/docs/pricing, read 2026-12-09; USD per 1M tokens; `cache_write` is the 30-minute rate, as the base rows use):

| Model | input | output | cache_read | cache_write |
|---|---|---|---|---|
| gpt-5.6-sol | 10.00 | 45.00 | 1.00 | 12.50 |
| gpt-5.6-terra | 4.00 | 18.00 | 0.40 | 5.00 |
| gpt-5.6-luna | 0.40 | 1.80 | 0.04 | 0.50 |

The catalog comment cites the price page; `verified_on` is 2026-12-09. The phase 7 rule holds: a tier only where a vendor page states it.

Seam: the catalog price tests, with a literal cost case at 272,000 and 272,001 input tokens.

### 3.5 H5 Two processes that open a new usage store at once both succeed

Source: `[phase11:24]`. 3 🥟.

Defect. The bounded create of the usage store checks that the file exists, creates it, then writes the schema and the version in separate statements. A second process that opens the file between the create and the version write reads version 0 and fails with "schema version 0 is not 1".

Behaviour after the fix (D8). Each bounded create takes a SQLite `BEGIN IMMEDIATE` write lock (under the existing bounded busy wait) after it sets the journal mode, reads the version again inside the lock, writes the schema and the version when it is 0, and commits. A second opener waits for the lock, then reads version 1. The wait keeps its existing bound; no retry loop is added.

Seams: an empty store file (as a create leaves it) gives a usable store; a raw connection that holds a write lock for a short time, then releases, does not make the open fail.

### 3.6 H6 A not-run PU1 rerun keeps its evidence, and the UP-5 check compares the row

Source: UP-5 `[phase5:38]`. 3 🥟.

Defect. The PU1 premise script deletes the update fixtures before it checks the verdict. A not-run verdict (exit 4, which the sweep accepts) leaves no fixtures, while the PU1 row of the premises file still says `verified` and names them. The UP-5 acceptance check compares only the verdict word with the row; a new npm version in the summary does not show.

Behaviour after the fix (D9):

- The PU1 script deletes and rewrites the fixtures only after a verdict that is not `not-run`. A not-run rerun keeps the old record, which stays valid for its recorded version.
- The UP-5 check also compares the client and npm versions of the summary with the PU1 row's evidence text, and fails with a line that names the row when they differ.

Seams: the offline verdict path of the premise library tests; a copied tree with an edited row, as the premise checker tests do.

## 4. Alternatives rejected

- H2: restore only when the current value is zygo's — not enough when the kept value is itself a role name. Refuse a second launch on one config folder — it blocks the `zygo up` layout.
- H3: widen or remove the 2 s bound — it can kill another program's group. Rewrite the record time at call end — a member started during the call would count as older.
- H5: build the store in a temp file and rename it — a rename over a live database is unsafe. Retry while the version is 0 — the bounded open's contract has no retry loop. A zygo file lock — works, but SQLite already serializes writers.
- H1: move the 44 helper tests too — they test code that stays in production.

## 5. Acceptance

Each node has one command that a test run decides. The floor is the floor of `graph.md`.

## 6. The backlog at delivery

The delivery removes PH-23 `[plugin-host:101]`, `[phase11:23]`, `[bg.rs:419]`, HB-8 `[phase7:HB-8]`, `[phase11:24]` and UP-5 `[phase5:38]`. It rewrites `[phase11:27]` to its residual: while a session runs, a plain `claude` in the same config folder sees the role name (H2 closes the killed-launcher part). It rewrites PH-22 `[plugin-host:92]` to 13 🥟. It adds a line for each live premise of §2.

## Changes
