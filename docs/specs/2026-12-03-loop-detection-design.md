# zygo: loop detection (P6-4) — design

**Status:** proposed 2026-12-03 (D1)
**Date:** 2026-12-03
**Ledger:** `docs/work/loop-detection/decisions.md` (rows `D<n>`)
**Frame:** the Phase 6 design `docs/specs/2026-12-03-phase-6-design.md` (`P6§n`): P6§5 and the decisions P6-D4 and P6-D9. This document expands P6§5 and replaces it as the authority for P6-4 (D2).
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`), `docs/specs/2026-12-01-feature-modules-design.md` (`FM§n`), `docs/specs/2026-11-25-client-model-design.md` (`K§n`). `L§n` is a section of this document; `PLn` are its premises.

Each decision cites its ledger row. Rows `By operator` are the operator's decisions; rows `By author` are recommendations for the gate. Code references are `file:line` at commit `5c2f1ef6` (`design/auth-providers`, 2026-12-03).

This document does not plan work nodes. A later planning step adds them to `docs/work/phase6/graph.md`.

---

## 1. Intent

An agent can repeat a failing attempt with no progress: the same test fails, the agent reads the same file, and the test runs again. Today zygo records a `repeat` fact (§13.3) and a `repeat` guard at `monitor` only (§13.4, `crates/zygo-work/src/guards.rs:220`). That fact counts any repeated call among the last 256 calls. It does not see the outcome, it does not see progress other than an edit tool, and it tells nobody.

Loop detection replaces that fact with a detector that sees outcomes and progress. At `notify`, the default, the looping agent gets the evidence. At `enforce`, zygo refuses the next identical attempt before it runs, and a different action still runs. P6-3 (continuation at Stop) reads an active `enforce` episode to ask the lead to redirect, escalate or hand back.

## 2. Goals

- **L-G1.** A failing attempt that repeats with no progress produces one event per episode, at the threshold of 4 in 8 (D3).
- **L-G2.** A retry after real progress produces no event: an edit, a change of the checkout, or a passing check.
- **L-G3.** At `enforce`, the next identical attempt is refused before it runs, even when the agent never reaches Stop. A different attempt runs.
- **L-G4.** The lead and each subagent have their own detector (D5).
- **L-G5.** No raw tool input or output enters the work log or the detector state. Only hashes and a safe name are kept.
- **L-G6.** When attribution or evidence is missing, the detector observes and does not refuse.

## 3. Non-goals

- A verdict on the node. The lead or the graph controller owns it and may mark the node `BLOCKED`. The detector never changes the graph.
- A HUD segment, mail or other separate alert for the operator (D4).
- New OpenCode adapter work (D6).
- Waits and status polls as loop evidence (P6§5).
- A configurable threshold (D13).
- Model review of an attempt. The detector compares hashes only.

## 4. Terms

- **Attempt:** one tool call of one agent, identified by its attempt fingerprint (L§5.3).
- **Outcome:** whether the call failed, and its outcome fingerprint (L§5.3).
- **Failing attempt:** an attempt whose outcome is failed.
- **Eligible call:** a call that is not a wait, a status poll or a background command (L§5.4).
- **Scope:** one agent (`main` or the subagent's `agent_id`) and its open unit attempt (`unit`, `round`), or no unit (L§5.2).
- **Observation window:** the last 8 eligible calls of one scope since the last progress (L§5.5).
- **Loop key:** the triple (attempt fingerprint, outcome fingerprint, tree fingerprint) of a failing attempt.
- **Episode:** the period from the event for one loop key to the next progress or scope change (L§5.6).
- **Tree fingerprint:** a hash of the state of the checkout that holds the call's working directory (L§5.5).

## 5. Behaviour

### 5.1 The guard (D7)

The detector is the existing `repeat` guard. It keeps the `[guards] repeat` key of `.zygo.toml` (§13.5), which `crates/zygo-work/src/policy.rs:28` already lists.

- Its row in `GUARDS` changes from `LevelRule::Fixed(Level::Monitor)` to `LevelRule::Policy` (`crates/zygo-work/src/guards.rs:220`).
- Its default level is `notify`. `min_level` applies as for every policy guard.
- It gets a `pre_tool` check, for the refusal at `enforce` (L§5.8).
- The old `repeat` fact (same tool and input hash among the last 256 calls, no edit since; `crates/zygo-work/src/hooks.rs:421-439`) goes away. The `repeat` line now marks the start of an episode (L§5.9).
- §13.4 row `repeat` changes from "`monitor` only in v1" to this design.

The levels act as §13.4 says:

| Level | Effect |
|---|---|
| `monitor` | Record the event in the work log. |
| `notify` (default) | Record, and give the agent the evidence once per episode. |
| `enforce` | Record, give the evidence, and refuse the next identical attempt of the episode before it runs. |

### 5.2 Scope (D5, D10)

- Each agent has its own detector: `main` for the lead, the `agent_id` for a subagent (`crates/zygo-work/src/hooks.rs:151-158`). A subagent's loop never counts against the lead.
- The detector watches every subagent, including a subagent whose type does not start with `zygo-`. Such a subagent records no unit (§13.3); its scope is the agent with no unit.
- A new unit attempt resets the scope: a `work_begin` with a different `(unit, round)` clears the window and ends the episode.
- An agent with no open unit has one scope for the session.

### 5.3 Fingerprints (D8, D9)

All fingerprints are 16 hex of SHA-256, as `call_hash` (`crates/zygo-work/src/hooks.rs:314-316`).

**Attempt fingerprint.** The tool name and the normalized input:

- Object keys in sorted order (`canon`, `hooks.rs:301-311`).
- For `Bash`: the key `description` is removed (Claude Code's free text for the operator, which changes without a change of meaning). The `command` keeps every character except that each run of whitespace outside quotes becomes one space, and leading and trailing whitespace go. `timeout` stays.
- No other normalization. Paths, arguments, flags and values stay, so a meaningful difference makes a different attempt (P6§5).

**Outcome fingerprint.** It is known only at `PostToolUse` and `PostToolUseFailure`:

- **Failed:** the event is `PostToolUseFailure`, or `tool_response.interrupted` is `true` (as today, `hooks.rs:448`).
- **Exit status:** for a failed `Bash` call, the number in the first line `Exit code <n>` of the `error` field (premise PO1, `fixtures/claude-code/hooks/PostToolUseFailure-Bash-output-main.json`). Absent otherwise.
- **Result fingerprint:** a hash of the result text (`error` for a failure, `tool_response` as JSON for a success). Before the hash, each run of ASCII digits becomes `0`. Timings, process ids and timestamps then do not make a new outcome.
- The outcome fingerprint is the hash of (failed, exit status, result fingerprint).

A retry whose exit status or masked result changes is a different loop key. It does not add to the earlier key's count.

### 5.4 Eligible calls (D11)

Every `PostToolUse` and `PostToolUseFailure` call is eligible, except these:

- A `Bash` call with `run_in_background: true`. Its result is not observed (`hooks.rs:446`).
- A `Bash` call whose every segment's program is `sleep` or `wait`, or that is `gh run watch`, `gh run view`, `gh pr checks` or `gh pr view`. The segment parser is `guards::segments` and `program_words` (`crates/zygo-work/src/guards.rs:326`, `:661`).
- A call of a client tool that reads a background task's output or waits for one. The pinned Claude Code names come from premise PL2.
- A call of zygo's own `mail_list` or `mail_read`.

An excluded call is invisible to the detector. It takes no slot in the window and is never progress.

An uninformative read is eligible. A failing check that alternates with the same read therefore counts (P6§5).

### 5.5 Progress and the observation window (D12)

Each scope keeps its last 8 eligible calls since the last progress. Progress clears the window and ends the episode. Progress is one of these:

1. **Edit:** a successful `Edit`, `Write` or `NotebookEdit` whose repository root (the existing `edit` line, `hooks.rs:449-456`) is the window's root. The window's root is the repository of the working directory of the window's first entry. An edit outside a repository, or in another repository, is not progress.
2. **Change of the checkout:** the tree fingerprint differs from the one of the previous failed call in the window, for the same root. This covers an edit through `Bash` (`sed -i`, a heredoc), a commit and a checkout.
3. **Passing check:** a `check: passed` line (§13.3) for the open unit.

The tree fingerprint is computed at `PostToolUseFailure` of an eligible call only, and again at `PreToolUse` when a call matches an `enforce` episode (L§5.8). It hashes, for the repository of the call's working directory:

- `git rev-parse HEAD`;
- the output of `git diff HEAD --no-ext-diff --binary`, hashed as it streams;
- for each path of `git ls-files --others --exclude-standard -z`: the path, the size and the modification time.

The git calls share one 2 s bound, as the reads of §13.5. A call outside a repository, a timeout or a git error gives no tree fingerprint. An entry with no tree fingerprint still counts toward the event, but it is incomplete evidence (L§5.10).

### 5.6 Threshold and episode (D3, D13)

- **Event:** a failing loop key occurs 4 times among the 8 entries of the window (P6-D9, accepted as D3). The event fires at the `PostToolUse` or `PostToolUseFailure` of the fourth occurrence.
- **Example:** a failing test alternates with the same read. The fourth failure is the seventh eligible call, so the event fires there.
- The threshold is two constants, `LOOP_COUNT = 4` and `LOOP_WINDOW = 8`, not config.
- **Episode:** the event starts an episode for its loop key. The episode ends at progress (L§5.5) or at a scope change (L§5.2).
- **One event per episode:** later occurrences of the key in the same episode write no line and print nothing. Only the count in the detector state goes up.
- A different loop key can start its own episode in the same window. Each episode has its own event.
- After an episode ends, the same key can start a new episode only from a fresh window.

### 5.7 Delivery (D4, D14)

The notice uses the existing guard delivery (§13.4): hook context to the agent that made the call, and a `guard` line in that agent's work log. There is no separate alert.

- The `work` hook prints the notice at the `PostToolUse` or `PostToolUseFailure` of the event, as `HookReply::Context`. The `work` hook prints nothing today (`hooks.rs:515`). Premise PL1 confirms that Claude Code shows this context next to the `trim` hook's output.
- `monitor` prints nothing.

**Safe name.** A notice names the attempt only by a safe name:

- A `Bash` command that matches the unit's check (`check_dir`, `hooks.rs:660`): "the acceptance check of `<unit>`".
- Another `Bash` command: its first program word, and the next word when that word has letters, digits, `-` and `_` only. For example `cargo test`.
- Another tool: the tool name.
- A name over 64 bytes, or with a character outside `[A-Za-z0-9._:/ -]`, becomes the tool name. A name never holds a path argument, an option value or output.

**Texts.**

| Level | Text |
|---|---|
| `notify` | `zygo: <name> failed <n> times in your last <m> calls with no change to the checkout. Change the approach, or report the blocker.` |
| `enforce` | The `notify` text, then ` zygo will refuse the same call until the checkout changes.` |
| `enforce`, refusal | `zygo: refused: <name> failed <n> times with no change to the checkout. Run a different action, or report the blocker.` |

`<n>` is the count of the key in the episode. `<m>` is the count of eligible calls in the window. As every guard text, these texts are shown to the model and never stored (§13.4).

### 5.8 Refusal at `enforce` (D15)

The `repeat` row's `pre_tool` runs on every `PreToolUse`, in `order::GUARDS` order:

1. Read the agent's detector state (L§5.9). No active episode in the current scope: permit.
2. Compute the attempt fingerprint of the call. It differs from the episode's: permit.
3. Compute the tree fingerprint. It differs from the episode's: the checkout changed, so end the episode and permit. The next `PostToolUse` records the call normally.
4. The level in force is `enforce`, and the conditions of L§5.10 hold: refuse with the refusal text. Otherwise permit.

- A refusal writes no new `guard` line. It adds 1 to the episode's `denied` count in the detector state.
- A refused call has no `PostToolUse`, so it takes no slot in the window.
- The level is read at each hook. A level change by a session override acts on the next call.

### 5.9 State and the work log (D16)

**Detector state:** `$ZYGO_SESSION_DIR/work/<agent>.loop.json`, read and written under the agent's log lock (`log::lock`). It holds:

- the scope: `unit` and `round`, or none;
- the window root;
- up to 8 entries: attempt fingerprint, outcome fingerprint, failed, tree fingerprint or none, safe name;
- the episodes in the window: loop key, safe name, count `n`, level at the event, `denied`, start time.

No raw input, output, path or command text is stored. A state file that cannot be read or parsed is replaced by an empty state.

**Work log (§13.3):**

- The `call` and `failed` lines stay as they are.
- The `repeat` line marks an episode's event: `{"t":"repeat","tool":"<safe name>","n":4}`. The `n` field has a serde default, so an old line still reads.
- The `guard` line is written once per episode, at the level in force: `{"t":"guard","guard":"repeat","level":"notify"}`. It counts in `guard_events` as every guard line (§14).
- A full log (`overflow`) stops detection for that agent, as the old `repeat` guard did (§13.3). The detector fails open.

### 5.10 Missing attribution or evidence (D6, D15)

zygo refuses only when all of these hold. Otherwise the event acts at `notify` and the call runs.

- The client attributes each call to its agent. Claude Code does. OpenCode does not (conformance A-19.1 partial).
- Each of the episode's counted entries has a tree fingerprint, and the `PreToolUse` tree fingerprint is known.
- The agent's log has no `overflow` line, and the detector state was read without error.

As every guard, the detector never fails a tool on its own error (C6).

### 5.11 Interface to P6-3 (D17)

`zygo-work` exports one read: `loop_episode(work_dir, agent) -> Option<Episode>`. The `Episode` holds the safe name, `n`, `denied` and the level at the event.

- P6-3 reads the lead's (`main`) episode on Stop. An episode at `enforce` is the "active enforce event" of P6§5.
- No episode, or a state that cannot be read, is the absent loop signal. P6-3 can ship first on that basis (P6§1).

### 5.12 Clients (D6)

| Client | First release | Conformance |
|---|---|---|
| Claude Code | `monitor`, `notify` and `enforce`, built and tested | A-19.6 and A-19.7 full |
| OpenCode | The same detector through the existing plugin. `enforce` acts as `notify` (L§5.10). No new OpenCode work. | A-19.6 as its plugin delivers context, A-19.7 missing: partial |
| Antigravity | No change | A-19.6 and A-19.7 missing, as A-19.2 |

New criteria of capability A-19 in `docs/conformance/capabilities.toml`:

- **A-19.6** "A failing attempt that repeats 4 times in 8 calls with no progress gives one notice to the agent that made it."
- **A-19.7** "At `enforce`, the next identical attempt is refused before it runs, and a different attempt runs."

## 6. Seams

- **Detector core:** a new module `crates/zygo-work/src/loop_detect.rs` with pure functions: fingerprints, the eligibility test, the window update, the episode rule and the safe name. Unit tests drive each one with no file system.
- **Hooks:** `post_tool_with` (`hooks.rs:442`) calls the core and returns the notice. `guards.rs` gives the `repeat` row its `pre_tool` and `LevelRule::Policy`.
- **Tree fingerprint:** one function with an injected git runner. Tests use a temp repository, and a fake runner for the timeout.
- **Integration:** a new test target `crates/zygo-work/tests/loop_detect.rs` feeds hook payload sequences through `post_tool_with` and `guards::run_with`. The payload shapes come from `fixtures/claude-code/hooks/`.
- **Binary:** `crates/zygo/tests/guard_hook.rs` gets one end-to-end refusal through `zygo hook guard`.
- **Conformance:** the two criteria, their test links, and the Antigravity assessment rows. `docs/conformance.md` and `docs/conformance.json` are written again with `ZYGO_WRITE_CONFORMANCE=1`.
- **Base spec:** §13.3 (`repeat` line) and §13.4 (`repeat` row) get dated notes that point here.

## 7. Premises

Each premise is a live run on the pinned Claude Code, with its record in `fixtures/claude-code/` and a row in `docs/premises.md`.

- **PL1. Context after a tool call.** The `work` hook's `additionalContext` on `PostToolUse` and on `PostToolUseFailure` reaches the model, also when the `trim` hook prints output for the same call. Pass: both texts appear in the next request. Fail: the notice moves to the `PreToolUse` of the next call as `HookReply::Context`; a new ledger row records it.
- **PL2. Wait and poll tools.** The names of the pinned Claude Code tools that read a background task's output or wait for one. Pass: the names are recorded from the request's tool list, and the built-in list of L§5.4 matches them.

Any premise outcome that changes this design is a new ledger row.

## 8. Alternatives rejected

- **A new guard key `loop` beside `repeat`.** Two guards would watch one concern. The `repeat` key already exists, and its old fact is the weaker form of this one.
- **Edit tools as the only progress.** An agent that edits through `Bash` would get a false event and a false refusal. The tree fingerprint covers it.
- **A tree fingerprint at every call.** Two to three git calls per tool call cost too much. The detector computes it only for failed calls and for a call that matches an `enforce` episode.
- **The raw result hash as the outcome.** Test output holds timings, so each run would be a new outcome and no loop would be found. The digit mask removes that noise.
- **The outcome without the result, only the exit status.** Two different failures with the same exit code would join into one false loop.
- **A configurable threshold.** P6-D9 sets 4 in 8, and the acceptance traces test it. A constant is cheap to change in a later release.
- **Refusal of every call of the episode's tool.** P6§5 requires that a different action still runs.

## 9. Acceptance

The two traces of P6§5 are fixtures in `fixtures/loop/` (hook payload sequences in the shapes of `fixtures/claude-code/hooks/`):

- **Quiet trace:** a test fails four times with an `Edit` in the same repository between each run. Result at each level: no event, no `repeat` line, no notice.
- **Loop trace:** a failing test alternates with the same `Read`, four times. Result: one event at the fourth failure, one `repeat` line and one `guard` line. At `enforce`: the fifth identical test call is refused at `PreToolUse` with no Stop in the trace, and a different command runs.

Commands:

- `cargo test -p zygo-work --test loop_detect` → pass. Beyond the two traces, it covers:
  - output with changed timings still counts;
  - a changed exit status does not count;
  - an edit through `Bash` ends the episode, and the next identical call runs;
  - a passing check ends the episode;
  - waits, polls and background commands are invisible;
  - the lead and a subagent keep separate windows;
  - a new unit attempt resets the scope;
  - a fifth and sixth occurrence at `notify` print nothing;
  - `overflow` fails open;
  - no attribution, or a missing tree fingerprint, gives a notice and no refusal;
  - no raw input or output in the log or the state file.
- `cargo test -p zygo-work` → pass: the `repeat` row and the policy default `notify`.
- `cargo test -p zygo --test guard_hook` → pass: one refusal through the binary.
- `cargo test -p zygo-core --test conformance` → pass, with A-19.6 and A-19.7 in the tree.
- `cargo test -p zygo-scan --test forbidden_content` → pass.
- PL1 and PL2 records exist in `fixtures/claude-code/`, and `docs/premises.md` has their rows.

P6-D9 requires the threshold check against these traces before `enforce` is used in a live run. The traces are tests, so a green `loop_detect` run is that check.
