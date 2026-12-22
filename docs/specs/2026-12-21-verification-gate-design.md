# zygo: verification policy approval and the verification guard — design

**Status:** approved by the operator 2026-12-21.
**Date:** 2026-12-21
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`), `docs/specs/2026-11-24-workspace-definition-design.md` (`R§n`), `docs/specs/2026-12-07-zygo-marketplace-design.md` (`MK§n`), `docs/specs/2026-12-01-feature-modules-design.md` (`FM§n`). `VG§n` is a section of this document.
**Source:** the draft "RFC: Native Verification Topology & Reconciliation Support in zygo" (2026-12-21). This design replaces it. VG§13 lists each part of the RFC and its result.
**Related work:** the act-lite program `ci-despaghettify` (repository `act101-ai/act-lite`, `docs/work/ci-despaghettify/design.md`). Its decisions are named here as "act-lite D3", "act-lite D4" and "act-lite D9".

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it. Code references are at commit `c22511cb`.

This document does not plan work nodes. VG§12 lists the files that a planning step cuts into nodes.

---

## 1. Intent

An agent can finish a unit of work and say that the tests passed. The lead needs evidence of this that does not come from the agent's report. The repository needs one place that says which tests a change must pass, and an agent must not be able to make that rule weaker for its own change.

zygo gives three things:

1. an approval of the repository's verification policy, on each machine;
2. the verb `zygo verify`, which runs the verification and records the result itself;
3. a guard that compares this record with the commit that the lead keeps.

## 2. Terms

| Term | Meaning |
|---|---|
| Policy | The file `.zygo/verification.toml`. It maps files to test commands. |
| Policy digest | The SHA-256 of the exact bytes of the policy. act-lite D4 uses the same value. |
| Policy in force | The policy that the operator approved last for this repository on this machine (VG§6.3). |
| Runtime | The Python program of the skill `ci-verify`, `skills/ci-verify/scripts/verification.py`. It selects and runs the tests. |
| Runner | One test command of the policy, with the folders that it covers. |
| Tree | The git object that names the content of all files of a commit. Two commits with the same files have the same tree. |
| Record | The file in which `zygo verify` writes its result (VG§7.4). |
| Receipt | The result file or commit trailer that the runtime can write. zygo does not use it. |
| Keep | The verdict `keep` of the lead for a unit of work, given with the tool `work_verdict` (§13.3). |

## 3. Goals

- **VG-G1** Only the operator puts a policy in force, in the operator's own shell. A commit, a fetch, a moved ref or a working-tree edit does not change the policy in force.
- **VG-G2** The result of a verification is recorded by zygo, not reported by the agent.
- **VG-G3** A keep of a commit whose content was not verified is visible, or refused, as the operator sets.
- **VG-G4** The full function is available with the plugins that zygo delivers **(operator)**.
- **VG-G5** act101 is never assumed, required or reported as missing **(operator)**.
- **VG-G6** Full test logs stay out of the agent's context and can be read back.
- **VG-G7** A repository with no policy sees no change.

## 4. Non-goals

- Automatic rebase and push, and the sorting of parallel changes into classes. Deferred, VG§11 **(operator)**.
- Trust in a receipt. A receipt never replaces a test run (act-lite D3).
- A gate on the remote merge. Branch protection and the CI of the repository do that. An approval exists on one machine only, and remote CI cannot see it.
- A CI runner in zygo. The runtime owns the test selection and the test runs. zygo starts it, limits it and records it.
- Use of the `act101` command `act gate`, or of its results `MERGE`, `REVIEW` and `BLOCK`.
- A defense against a hostile agent that runs as the same OS user (VG§9).
- Verification with the runtime outside a zygo session. CI calls the runtime directly.

## 5. Facts of today

- **F1** The approval of `.zygo/` is one digest of `workspace.toml`, the profiles and `filters.toml` (`crates/zygo-config/src/repo_def/digest.rs`). Any other entry of `.zygo/` is listed as ignored. Thus a repository can add `verification.toml` today with no effect.
- **F2** An approval row holds the repository's workspace ID and the digest. It holds no commit and no content. zygo never removes a row, and each approved digest stays valid (R§7.2).
- **F3** An agent that can run git can point `origin/HEAD` at another branch of `origin` (R§6.1, known limit).
- **F4** The tool `work_verdict` is lead-only and stays in the core. On `keep` it checks the commit `head` with the guard `dispositions`, and it refuses the keep at level `enforce` (`crates/zygo-mcp/src/tools/work.rs`).
- **F5** The guard `claims` checks at the end of a subagent that its acceptance command passed after its last edit. zygo sees the command result itself. This does not name a commit, and it blocks one time only (`plugins/zygo-work/src/hook.rs`).
- **F6** The environment of a session is set at launch. A unit of work starts later, in a subagent of the same process. A unit has an ID, a round, a check command and files. It has no field for its intent.
- **F7** zygo stores the output that a tool call returns. It does not see the output of a test that another program runs and does not print.
- **F8** act-lite is delivered by default. Its plugin holds `bin/act-lite-mcp`, which finds or downloads the act-lite binary and gives it all its arguments. The command `act-lite` need not be on `PATH`.
- **F9** When the user installs act101, zygo leaves the act-lite plugin out (MK§6.6).

## 6. Approval of the policy

### 6.1 The read **(author)**

zygo reads `.zygo/verification.toml` from git objects on the default branch, with the ref rules, the git command and the time budget of R§6.1. The read is separate from the read of the workspace files:

- the policy is **not** part of the workspace digest. Thus a policy change does not cancel the approval of the workspace, and an invalid file of one kind does not stop the other;
- the file must be a regular file of at most 64 KiB;
- zygo checks two things only: the file is valid TOML, and `[meta] schema` is `1`. The runtime owns the rest of the format.

`verification.toml` is no longer in the list of ignored entries.

### 6.2 The store **(author)**

A new array of tables in `approvals.toml`, written with the protocol of R§7.2:

```toml
[[verification]]
id = "3f9a1c0d5e7b2a46"   # the workspace ID
digest = "…"              # the policy digest, 64 hex
commit = "…"              # the commit that held these bytes
```

### 6.3 The policy in force **(author)**

The policy in force is the **last** row for the workspace ID. Older rows have no effect. This is different from the workspace approval, where each approved digest stays valid (F2). Reason: an old workspace definition is harmless when the operator approved it, but an old policy can be a weaker gate.

zygo reads the bytes from the `commit` of the row and compares them with the `digest`. It does not use the default branch for this. Results:

- a moved `origin/HEAD` (F3) does not change the policy in force;
- a new policy on the default branch does not stop the work. The old policy stays in force until the operator approves the new one, and zygo says that an approval is due;
- a policy that was deleted from the default branch stays in force. To withdraw it, the operator deletes the rows of the repository from `approvals.toml`, as in R§7.2;
- when the commit is gone from the repository, or the digest is different, the policy is **unreadable**. zygo then verifies nothing and names the approval command.

To approve older bytes again, the operator approves them again. This adds a new last row.

### 6.4 The verb **(author)**

`zygo workspace approve` stays the one approval verb.

| Command | Effect |
|---|---|
| `zygo workspace approve` | Shows and asks for the workspace files, then for the policy. Two questions, each only when an approval is due. |
| `zygo workspace approve --verification` | The policy only. |
| `zygo workspace approve --yes` | The workspace files only, as today. It prints one line when a policy approval is due. |
| `zygo workspace approve --verification --yes [--digest <hex>]` | The policy only, with no question. `--digest` is the policy digest. |

Reason for the third row: a script that uses `--yes` today must not start to approve a gate that nobody read.

The rules of R§7.1 stay: the verb refuses to run inside an agent session, the listing escapes special characters, and zygo stores the digest of the bytes that it showed. A repository that has only one of the two kinds of files is not an error.

### 6.5 The changes that the verb shows **(author)**

With a policy in force, the verb shows the line difference between the old and the new policy, then the whole new file, then the path of the decision record that `[meta] adr` names.

Above the difference it lists each change that is known to make the gate weaker, or that can make it weaker:

- a new runner, with its commands;
- a runner that was removed, or whose `roots` cover less or more;
- a changed `targeted` or `full` command of a runner, with the old and the new command;
- a changed `count_format` of a runner, or a new or changed `nonempty_tests` (with these, a command that ran no test can count as a pass);
- a new, removed, reduced or widened entry of the `test_mapping` of a runner;
- a changed `argv`, `configuration` or other field of a target, or a removed target;
- a check or a runner that the `checks` or `runners` of a tier no longer list;
- a check that moved from `local` or `integration` to `async`;
- a changed `execution`, `provider` or `kind` of a tier;
- a changed `provider`, `downgrade` or `mode` of `[meta]`;
- a changed value of `[fallbacks]`;
- a new equivalence group, or more `targets` or `scope` in one;
- a new entry of `short_circuit_verdicts`, at any place.

An addition can remove tests. When no runner covers a changed file, the runtime runs the full command of each runner. When a changed file has no mapping, it runs the full command of the runner. A new runner, more `roots` or a new mapping can end these full runs. A new target is not in the list, because it only adds checks.

A part with a shape that zygo does not understand is named as changed in a form that zygo cannot compare.

The list ends with this line: `this list can be incomplete; read the difference`. zygo never says that a change is safe. When the old bytes cannot be read, the verb says so and shows the whole new file.

## 7. `zygo verify`

### 7.1 Use

`zygo verify` runs in the checkout of the unit of work, inside a session. The worker or the lead calls it after the commit. It needs no unit ID, because the record names the content that was tested (VG§7.4). Thus zygo sets no new environment variables (F6).

### 7.2 Steps **(author)**

1. Check the session. Outside a session: exit 2.
2. Find the checkout and read the policy in force (VG§6.3). No policy and no approval: print `no verification policy`, exit 0, write no record. A policy that was never approved, or an unreadable one: exit 3 with the approval command.
3. Read the commit and its tree. Take the lock of the tree (VG§7.4). Check that the working tree is clean, untracked files included. If not: exit 3, `commit your changes first`. Then read the default-branch commit. The base of the run is the merge base of the default-branch commit and the commit to test, because the runtime needs an ancestor of the commit; with several merge bases, the first that git gives. No merge base, or a git failure: exit 3. In a shallow clone with no merge base, the line also says to run `git fetch --unshallow`. When the base is the commit to test, that commit is in the default branch.

   The clean check does not use the index of the user. zygo makes a temporary index with `git read-tree HEAD` and compares the working tree with it, with `core.fsmonitor`, `core.ignoreStat`, `core.untrackedCache` and `core.sparseCheckout` off. It does the same in each checked-out submodule. Thus an edit that `assume-unchanged`, `skip-worktree`, `core.ignoreStat` or an fsmonitor hook hides makes the tree dirty, and so does a file that a sparse checkout leaves out. zygo reads one entry of the output at most, and each git call has a time limit.
4. Find the runtime in the plugins that zygo delivered to this session: the first plugin that holds `skills/ci-verify/scripts/verification.py`. Find `bin/act-lite-mcp` in the delivered act-lite plugin. Give it its own data folder, `act-lite` in the cache folder of zygo (`CLAUDE_PLUGIN_DATA`): the launcher deletes other versions in its data folder, and the caller's value can name the folder of another plugin.
5. Find the changed files two times, from the base to the commit to test. The first list comes from the `git diff` command of the runtime, in its folder and environment. The second list comes from `git diff-tree --ignore-submodules=none --no-renames`, which the git configuration cannot change. The git configuration can hide a path from the first list (for example `diff.ignoreSubmodules` or `submodule.<name>.ignore`), and then the runtime selects too few tests. If the first list misses a path, a `passed` answer becomes `unknown`. The reason says that the git configuration hides changed files.

   Then start the runtime with Python 3.11 or later and an argument list, with no shell, and with `GIT_NO_REPLACE_OBJECTS=1`. Give it the policy commit, the base, the commit to test, `--approve-full` (VG§9), the act-lite path and a folder for the logs. With no delivered act-lite, the act-lite path names a file in the log folder that does not exist. Thus the runtime cannot start an `act-lite` from `PATH`, and it runs the full commands.
6. Read the JSON result. Check that its policy digest and its tree are the values of steps 2 and 3. The runtime can stop early, before it reads the policy and the tree. It then gives `null` for the two values, the result `unknown` and an exit code that is not 0. zygo accepts this answer: the result stays `unknown`, and the reason of the runtime is kept.
7. Read the commit, the tree and the state of the working tree again. A change during the run makes the result `unknown`. When the commit to test is in the default branch (step 3), no file is changed: only an answer with `selection` = `full` can be `passed`, and each other pass becomes `unknown`. A `passed` answer with a failed test is `unknown`.
8. Put each log through the redaction of secrets, then in the result store of the session.
9. Write the record, print the result, exit.

### 7.3 Test selection

The runtime selects the tests. This table is the behavior that zygo depends on.

| Situation | Tests |
|---|---|
| act-lite gives the affected files, and the policy maps them | The mapped tests. |
| act-lite is absent, fails or gives an incomplete result, and `downgrade` is `degrade` | The full command of each runner whose folders hold a changed file. |
| The same, and `downgrade` is `fail-closed` | No test. The result is `unknown`. |
| A changed file has no mapping, but a runner covers it | The full command of that runner. |
| No runner covers a changed file | The full command of each runner. |
| No file is changed | The full command of each runner. |

`[fallbacks]` holds links to headings of the decision record. It selects nothing.

"Full" is thus the smallest declared scope that surely holds the change. It is the whole repository only in the last two rows.

The absence of act-lite is a normal case when the user installed act101 (F9) or turned act-lite off. The result gives the reason for the selection. It names no missing product.

### 7.4 The record **(author)**

One file, `$ZYGO_SESSION_DIR/verify/<tree>.json`, mode 0600, written to a temporary file and renamed:

| Field | Value |
|---|---|
| `result` | `passed`, `failed` or `unknown` |
| `tree`, `commit` | the content and the commit that were tested |
| `policy` | the policy digest |
| `base` | the merge base of the default-branch commit and `commit` |
| `selection`, `reason` | `mapped` or `full`, and why |
| `failed` | at most 50 IDs of runners whose tests failed |
| `logs` | the IDs of the logs in the result store |
| `started_at`, `ended_at` | Unix seconds; shown in local time |

The last run for a tree wins. Thus a failure after a pass removes the pass. `unknown` is never a pass.

The key is the tree, not the commit. A new commit message or a commit trailer keeps the record. A rebase that changes files needs a new run.

zygo writes the record itself, so the run can also be a background command.

One run for one tree. `zygo verify` holds an exclusive lock on `verify/<tree>.lock` for the whole run. A second run for the same tree in the session exits 3 with `another zygo verify runs for this commit`. The system releases the lock of a killed run.

A stopped run. On Unix the runtime starts in its own process group. On SIGINT, SIGTERM or SIGHUP zygo stops the whole group, removes the log folder and exits 3; the record stays `unknown`. A process that leaves the group is not stopped. zygo also stops what is left of the group when the runtime ends. On Windows zygo traps no signal: Ctrl+C reaches the console programs of the run by itself. SIGKILL cannot be trapped. Thus each run holds a lock in its log folder, `verify/run-*`, and at its start a run removes each such folder that no live run holds.

### 7.5 Output and exit codes

The output is one JSON object with `result`, `selection`, `reason`, `failed` and `logs`. The agent reads a log with the tool `result_view` or `result_search`. The output holds no raw log.

| Exit | Meaning |
|---|---|
| 0 | passed, or the repository has no policy |
| 1 | failed |
| 2 | wrong use |
| 3 | not verified: `unknown`, a dirty working tree, no runtime, no Python, or no usable policy |

## 8. The guard `verification`

### 8.1 The check **(author)**

The guard runs in `work_verdict` on `keep`, after `dispositions`. It reads files and git objects. It starts no test.

| State of the repository | Problem |
|---|---|
| No policy on the default branch and no approval | None. The guard does nothing. |
| A policy on the default branch, never approved; also one that is not valid | `the verification policy is not approved` |
| No approval, and the default branch cannot be read | At `enforce`: `the verification policy cannot be read`. At `notify`: none, because a repository with no policy sees no change. |
| The policy in force is unreadable | `the approved verification policy cannot be read` |
| No record for the tree of `head` | `commit <12> is not verified; run zygo verify` |
| The record has another policy digest | `commit <12> was verified with an older policy; run zygo verify` |
| The record is `failed` or `unknown` | `verification of commit <12>: <result>` |
| The record is `passed` with the policy in force | None. |

### 8.2 Levels

| Level | Effect of a problem |
|---|---|
| `monitor` | The check does not run, as for `dispositions`. |
| `notify` (default) | The keep is recorded. The reply ends with `zygo: verification: <problem>`. |
| `enforce` | The keep is not recorded. The tool returns `zygo: keep refused: <problem>`. |

The default is `notify` **(author)**. Reason: act-lite D3 permits advice only in the first step, and enforcement needs an explicit operator approval. To set `enforce` is that approval.

The setting is `[guards] verification`. It uses the existing layers, the existing `min_level` floor and the existing verb `zygo guards verification <level>` (§13.5). A config that does not load gives `enforce`, as for `dispositions`.

### 8.3 With `claims`

`claims` does not change. A brief can name `zygo verify` as the check command of its unit. Then `claims` also asks for it before the subagent ends. The two guards have different jobs: `claims` reminds the worker, `verification` protects the keep.

## 9. Trust

| Threat | Result |
|---|---|
| An agent edits the policy on its branch | No effect. The policy in force comes from the approved commit. |
| An agent moves `origin/HEAD` or a ref | No effect on the policy in force. |
| An agent writes a receipt or a commit trailer | No effect. zygo does not read it. |
| An agent reports a pass that did not occur | The guard finds no record. |
| An agent changes a test so that it always passes | **Not covered.** The review of the change must find it. |
| An agent writes a false record, or removes `ZYGO_SESSION_DIR` and approves a policy | **Not covered.** It has the rights of the same OS user (the known limit of R§7.1). |
| An agent moves the default-branch ref to a middle commit of its branch | **Not covered.** The changed files are those after that commit only, so the selection is narrower. |
| A file that git ignores (`.gitignore`, `.git/info/exclude`, the global exclude file) changes the result of a test | **Not covered.** The clean check does not see it, and the tree does not name it. |
| A clean filter or an attribute of the local git config hides an edit | **Not covered.** The clean check compares through the filters, as git does. |
| A file is edited during the run and the edit is undone before the end | **Not covered.** zygo compares at the start and at the end only. |
| The runtime or a test does not end | **Covered in part.** The runtime gives all runner commands of a run one limit of 300 seconds; at the limit the result is `unknown`. zygo itself sets no limit; stop the run. |

Test commands of the policy run with the rights of the user, and they run code of the commit. This is the same as a test that the agent starts today. The approval listing shows each command before it can run, the full commands too. Thus the approval of the policy is also the approval that the runtime asks for before a full run, and `zygo verify` gives it `--approve-full`.

## 10. Delivery and diagnostics

### 10.1 Skills **(operator: act-lite D9; author: the default)**

The skills repository `act101-ai/engineering-skills` is the one source. The act-lite plugin and the act101 plugin hold a copy of it. The marketplace also lists it as the external plugin `zygo:act101-skills`, in `marketplace/marketplace.head.json`.

`zygo:act101-skills` is **off** by default, because act-lite already brings the skills. A session with both would show each skill twice. The plugin uses the normal approval of a plugin that is not on by default.

A new act-lite plugin version reaches a user with no zygo release (MK§6.2). Thus this design needs no other loader. `zygo verify` finds the runtime by its path in a plugin, not by a plugin name, so each of the three plugins can supply it.

### 10.2 `zygo doctor`

A new check `verification`, after `workspace-files`. It gives no line in a repository with no policy and no approval. Else it gives one line, with the first state that applies:

- `verification: policy not approved; run zygo workspace approve --verification`
- `verification: the approved policy cannot be read; run zygo workspace approve --verification`
- `verification: approved (<digest>); a newer policy waits for approval`
- `verification: approved (<digest>), but it is no longer on the default branch`
- `verification: approved (<digest>)`

A second line comes only for a real fault, and only when a policy is in force: `verification: no loaded plugin holds the ci-verify runtime`, or `verification: Python 3.11 or later not found`, the first that applies. The runtime line comes only when `ZYGO_SESSION_DIR` is set, because outside a session no plugin is loaded. No line names act101.

### 10.3 Later

The status line gets no new segment in this design.

## 11. Deferred: automatic rebase and escalation

The RFC proposes that zygo rebases, verifies and pushes a change that lost a race, with no model call. This is deferred **(operator)**. Reasons:

- act-lite D4 defers automatic git actions;
- `main` of the zygo repository accepts a pull request only, so there is no direct push to try again;
- act-lite gives the impact of a file, not of a symbol. Two changes with no common file can still break each other;
- zygo has no daemon. A rebase in a worktree where an agent works can destroy the work of that agent.

To open this part again, these are necessary: records from real parallel work that show the number of lost races, a comparison with the merge queue of the git host, and a change of act-lite D4.

## 12. Changes

### 12.1 What the runtime must supply

These were requests to the act-lite program, whose nodes "Load trusted topology and validate ADR" (N1) and "Run explicit local checks and inspect receipts" (N3) define the format. They are **agreed**: `engineering-skills` v0.1.2 and act-lite v1.3.19 supply them.

1. The option `--policy-ref <commit>`, separate from `--base-ref`. Reason: the policy in force can be older than the default branch (VG§6.3).
2. The option `--act-lite <path>`. Reason: the command need not be on `PATH` (F8).
3. The option `--log-dir <folder>`: one raw log for each runner.
4. A JSON result with the policy digest, the tree, the result, the selection with its reason, and the IDs of the runners whose tests failed.
5. `[meta] provider` is required. Its values are `act-lite`, `act101` and `none`. The runtime uses act-lite only for `act-lite`; with the other values it has no impact data (VG§7.3). No field needs act101.
6. The selection of VG§7.3.

The interface that `zygo verify` uses (version 1). It is the form of items 1 to 4:

```text
<python> <runtime> verify --repo <top> --policy-ref <commit> --base-ref <commit> --candidate <commit> --log-dir <folder> --approve-full --act-lite <path>
```

stdout is one JSON object of at most 1 MiB, and nothing else:

```json
{"schema":1,"policy_digest":"<64 hex>","tree":"<object id of the candidate tree>","result":"passed|failed|unknown",
 "selection":"mapped|full","reason":"<text>","failed":["<runner id>"],"logs":[{"runner":"<id>","file":"<name in the log folder>"}]}
```

- Each field is required, also `runner` and `file` of each log. `policy_digest` is the SHA-256 of the policy at `--policy-ref`.
- Early stop: when the runtime stops before it reads the policy and the tree, `policy_digest` and `tree` are `null`, `result` is `unknown` and the exit code is not 0. zygo keeps the result `unknown` and keeps the reason. A `null` value with another result makes the result `unknown` with the reason of zygo.
- `--base-ref` is the merge base of the default-branch commit and the candidate. With no changed file (the base is the candidate), the runtime runs the full command of each runner and gives `selection` = `full`.
- A `passed` result with a `failed` list that is not empty is `unknown`.
- The exit code is 0 only with `passed`. A difference between the exit code and `result`, another digest, tree or `schema`, or a text that is not this object makes the result `unknown`.
- A log is a regular file directly in the log folder, not a link, of at most 16 MiB. zygo stores at most 64 logs, redacted.
- zygo keeps at most 1000 bytes of `reason`, 50 entries of `failed` (runner IDs) and 200 bytes of each. It does not read stderr.
- zygo starts Python with `-I`, with the folder of the runtime first on the import path. No `PYTHON*` variable has an effect. The current folder is `<top>`, and it is not on the import path.
- zygo starts the runtime with `GIT_NO_REPLACE_OBJECTS=1`.
- zygo sets no time limit. The runtime limits its test runs: 300 seconds for all runner commands of one run.

### 12.2 Files

| Part | Files |
|---|---|
| Read, store, policy in force | `crates/zygo-config/src/repo_def/`: a new module for the policy; `read.rs` takes the file out of the ignored entries |
| Approval | `crates/zygo/src/cmd/workspace_approve.rs` |
| `zygo verify` | new `crates/zygo/src/cmd/verify.rs`; the record in `crates/zygo-work/src/` |
| Guard | `crates/zygo-config/src/schema.rs`, `crates/zygo-work/src/policy.rs`, `crates/zygo-work/src/guards.rs`, `crates/zygo-core/src/module/order.rs`, `crates/zygo-core/src/module/work_units.rs`, `crates/zygo-mcp/src/tools/work.rs` |
| Doctor | `crates/zygo/src/cmd/doctor.rs`, `crates/zygo-core/src/module/order.rs`, `crates/zygo-core/src/module/workspace.rs` |
| Skills entry | `marketplace/marketplace.head.json`, `marketplace/README.md` |
| Documents | `docs/workspace-files.md`, the guard table of §13.4 |

### 12.3 Order

1. The read, the store, the approval and the doctor check. They need no runtime.
2. `zygo verify`, after the runtime supplies VG§12.1.
3. The guard, because it reads the record of step 2.
4. The marketplace entry, after the skills repository holds the migrated skills. It is independent of steps 1 to 3.

## 13. The parts of the RFC

| RFC part | Result |
|---|---|
| 3.1 Independent skills repository | Changed: one marketplace entry, off by default. |
| 3.1 `ZYGO_GATE_PROVIDER` | Removed: no branch on act101. |
| 3.2 Default-branch read and approval | Changed: a separate digest, and only the last approval is in force. |
| 3.2 Summary of weaker gates | Kept: the row also holds the commit, so the old bytes are available. |
| 3.3 `ZYGO_WORK_UNIT`, `ZYGO_INTENT`, `ZYGO_TOPOLOGY_HASH` | Removed: the environment is set before a unit starts, and a unit has no intent. The record names the tree and the policy digest. |
| 3.3 Exit gate on `.zygo/cache/last-receipt.json` | Changed: the guard reads the record that zygo wrote. |
| 3.3 Logs to the result store | Kept, in `zygo verify`. |
| 3.4 Rebase, push and mail escalation | Deferred, VG§11. |
| 3.5 `zygo doctor` | Kept, with no check of a provider. |
| 3.5 Status line | Later. |

## 14. Acceptance

All cases run with no act101 installed. The runtime is a small test program, except in case 13.

1. A policy change does not change the workspace digest, and the workspace stays approved.
2. After the approval of policy A, then B, policy A is not in force, also when `origin/HEAD` points to a branch that holds A.
3. A new, not approved policy on the default branch: the old policy stays in force, and `zygo doctor` says that a newer policy waits.
4. The approval refuses to run in an agent session. `--yes` alone does not approve a policy.
5. A test command changed to `true` is in the list of weaker changes. The last line of the list is always there.
6. An approved commit that is gone gives "cannot be read", not another policy.
7. `zygo verify` on a dirty working tree exits 3 and writes no record.
8. A commit during the run gives `unknown`.
9. A failure after a pass for the same tree makes the guard report a problem.
10. An amended commit message keeps the record. A changed file does not.
11. A log with a secret is redacted in the result store, and the output holds no raw log.
12. The guard at `monitor`, `notify` and `enforce`, with each row of VG§8.1, and the precedence of each config layer.
13. With the real runtime and the delivered act-lite: a mapped selection. With an act-lite that fails: the full command of the covering runner, and the reason in the result.
14. A repository with no policy: no line in `zygo doctor`, no text in the reply of `work_verdict`.
