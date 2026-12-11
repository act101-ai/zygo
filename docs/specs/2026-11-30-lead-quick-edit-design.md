# zygo: lead quick edit — design

**Status:** Withdrawn by the operator 2026-12-10: zygo no longer limits lead edits. L§6.12's execute run (the record, its start and its end) stays in force for status line design SL§6.8 and SL-D10; since 2026-12-10 the core hook `execute-run` starts it on a Skill call. The text below is history. Earlier status: approved 2026-11-30 (operator; pull requests #315 and #316). Built for Claude Code in pull request #318; amended 2026-11-30 after the review of that pull request (change log). The rule, its scope (L-D12) and the rule for files outside a repository (L-D4) are the operator's decisions of 2026-11-30; the items marked **(author)** are the author's, and the operator can change them. Amended 2026-11-30: the reset by the operator (L§6.11, L-D14; roadmap row P5-41). Built for Claude Code in the phase 5 work graph: the base in node LQ-1, the slash command in node LQ-2.
**Date:** 2026-11-30
**Release:** roadmap row P5-39 (`docs/roadmap/phase-5.md`, track L). The row goes to `main` when it is done and ships in a 0.4.x patch release **(operator)**.
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`; C6, §6.1, §6.4, §6.5, §8.3, §8.6, §8.7, §13.5). Also cited: `docs/specs/2026-11-25-client-model-design.md` (`K§n`). `L§n` is a section of this document.

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it. Code references are `file:line` at commit `97164e56` (`main`, 2026-11-30). A later commit that formats the Rust tree moves the line numbers; read each reference at `97164e56`.

---

## 1. Intent

The lead plans and dispatches `zygo-<role>` subagents. Today the lead guard refuses each file edit by the lead (§8.3). Each edit then needs a subagent with a new context, a brief and a report. Measured cost on 2026-11-30 **(operator)**: a change of one line in a docs file cost approximately 53,000 subagent tokens and 7 minutes; a correction of two lines cost approximately 71,000 tokens.

The decision **(operator)**: the guard permits a file edit by the lead while the lead's change that is not committed stays inside a small limit. Above the limit the guard refuses and names `zygo-code`.

The purpose of the guard **(operator)**: it keeps coding work in the subagents. It is not a safety barrier; the permission mode of the client is that barrier.

## 2. Goals

1. The lead makes a small edit with the standard edit tools of the client.
2. zygo measures the limit on the working tree, not on each call. The lead cannot chain calls to go above the limit. A commit sets the count to zero.
3. The lead writes its own material (a scratch file, a plan, notes, an artifact page) outside a repository with no limit **(operator)**.
4. The guard decides before the edit is applied, in a bounded time.
5. This row builds the rule for Claude Code. P5-35 carries it to OpenCode **(operator)**.

## 3. Non-goals

- No new MCP tool and no `zygo-edit` role **(operator)**. A role keeps the cost of the handoff. A model cannot reliably decide what a "coding task" is; a line count is mechanical.
- No path rule inside a repository. The limit applies to all paths there, code included **(operator)**.
- No change for OpenCode in this row **(operator)**: its launcher, its plugin and its behaviour stay (L§6.9).
- No control of shell edits or of MCP tools that write (L§6.10).
- No change for subagents.
- No record of a permitted edit in the usage store or the work log.

## 4. Constraints

- **L-C1** C6: a hook never breaks the agent and always exits 0 (`crates/zygo-core/src/hook.rs:86`).
- **L-C2** The guard changes no file, no index and no git object. Its git calls use the pinned runner (`git_cmd`, `crates/zygo-work/src/repo.rs:446`: `GIT_OPTIONAL_LOCKS=0`, `core.fsmonitor=false`).
- **L-C3** No new dependency. The workspace has no diff crate.
- **L-C4** A refusal text has no control character and no content of a file.

## 5. Terms

- **Lead call**: a tool call of the main loop in a lead session (L§6.1).
- **Target**: the file that the call writes (`file_path`; `notebook_path` for `NotebookEdit`).
- **Line**: a run of bytes that ends with `\n`, or the last run of a file when it is not empty and has no `\n`. `""` has 0 lines; `"a"`, `"a\n"` have 1; `"a\nb"` has 2.
- **Count**: a pair, changed lines and changed files, of one repository checkout against its `HEAD` (L§6.2).
- **Limit**: the pair `lead_edit_lines`, `lead_edit_files` (L§6.7).
- **Outside a repository**: the target is in no git work tree, by the test of L§6.2.
- **Measured tools**: `Edit` and `Write`. **Tool with no measure**: `NotebookEdit`. Names are compared without case, as today (`crates/zygo-hooks/src/role_guard.rs:17`).

## 6. Decided approach

### 6.1 Where the rule runs

The rule is in the hook `role-guard` (`guard_in`, `crates/zygo-hooks/src/role_guard.rs:16-28`), which Claude Code runs for `Edit|Write|NotebookEdit` in a lead session (`crates/zygo-launch/src/client/claude_code/mod.rs:508-510`). The hook gives no output (the call passes to the client's own permission rule) when one of these is true:

1. The tool is not `Edit`, `Write` or `NotebookEdit`.
2. The input has an `agent_id` key: the call is in a subagent (§8.3). Subagents keep today's behaviour: the `writes` flag of the role and nothing else.
3. The session view is readable and its `effective_role` is not its `main_role`.

In each other case the call is a lead call. With no session directory or no readable view, the limit is 0: during an execute run each lead call is refused with T0, as today.

Since L§6.12 the matcher is `Edit|Write|NotebookEdit|Skill`, and the limit applies only during an execute run. Outside an execute run the hook refuses only an edit of zygo's own data (L§6.12).

The rule is the same in a plain `zygo claude` session, in a workspace member pane, in passthrough and with a team server (the hook is local). Two leads that work in one checkout share one count, because the count is the state of the checkout.

The `writes = false` of the `lead` role (`crates/zygo-config/data/roles.toml:7`) does not change. It applies only when `lead` is not `main_role` and is thus a subagent. The rule applies to the role that is `main_role`, whatever its name.

### 6.2 The count

The repository is found from the target, not from the launch directory. `dir` is the nearest ancestor directory of the target that exists, made canonical; a target whose parent directory does not exist yet thus uses a higher directory. The guard makes these calls in this order, each through the pinned runner with the one deadline of L§6.5:

| # | Call | Use |
|---|---|---|
| G1 | `git -C <dir> rev-parse --path-format=absolute --show-toplevel` | `top`, made canonical. `rel` is the target path below `top`. |
| G2 | `git -C <top> check-ignore -q -- <rel>` | exit 0: git ignores the target. Exit 1: it does not. |
| G3 | `git -C <top> diff HEAD --numstat -z --no-renames --no-ext-diff --no-textconv --ignore-submodules=all` | one row for each tracked file that differs from `HEAD`, staged or not staged. |
| G4 | `git -C <top> ls-files --others --exclude-standard -z` | the files that are not tracked and not ignored. |

**Outside a repository: the exact test.** The target is outside a repository when G1 exits with a status that is not 0 and its stderr is one line that holds the message `not a git repository (or any`. The guard makes this test itself. It does not use `git_absent` (`crates/zygo-config/src/repo_file.rs:61`), because the message set of that function is wider (`GIT_ABSENT`, `:46-47`) and it accepts the two-line answer of a mount point. G1 runs with `GIT_DISCOVERY_ACROSS_FILESYSTEM=1`, so the discovery does not stop at a mount point, and a mount point in a work tree is not "outside". Each of the four calls runs without the caller's `GIT_CEILING_DIRECTORIES`, so a ceiling does not hide a repository from the guard, and without each `GIT_TRACE*` variable of the caller, because a trace writes more stderr lines and each target outside a repository would then be a failure. When G1 gives the "outside" answer, the guard looks at `dir` and at each ancestor of it: if one has a `.git` entry, or an entry there that cannot be examined (an error that is not "not found"), the result is a failure (`git rev-parse: failed`), not "outside". A repository whose `.git` folder git cannot read gives that answer, and it is not the lead's own material. The other git calls of zygo keep the variable. A target that has a `..` component is a failure before G1, with the reason `git rev-parse: failed`: for such a path, the nearest ancestor that exists can be outside the repository that the path names. Each other result of G1 that is not a top directory is a failure, not "outside": git not found, a timeout, a different message (a target in a `.git` directory or in a bare repository gives `this operation must be run in a work tree`), a second stderr line, or a `top` that does not hold the target.

Rules of the count:

- **Tracked file.** Each G3 row is one file. Its lines are added plus removed. A deleted file is one file, and each of its lines is a removed line.
- **Rename.** `--no-renames`: a rename is one deleted file and one new file, with all the lines of each. The result is the same for `git mv` and for `mv`.
- **Binary file.** A file with a NUL byte in its first 8000 bytes is binary. A G3 row `-\t-` is one file and 0 lines when the working-tree file is binary by this test of zygo. git also gives `-\t-` for a text file with the attribute `-diff` or `binary`. Thus a `-\t-` row whose working-tree file is text by zygo's test gives no count (`git gives no line count for a text file`); a permit would count each changed line of that file as 0. A `-\t-` row whose file is not there (deleted) or is not a regular file gives no count also, with the same reason: zygo does not read the `HEAD` blob for the test. The guard reads at most the first 8000 bytes of such a file **(lead, 2026-11-30)**.
- **New file.** Each G4 entry that does not end in `/` is one file. Its lines are all the lines of its content. The guard reads at most 8 MiB of each such file. A symbolic link is not followed and is 1 line. A file that is not there at the read (removed after G4) is 0 lines. A file that cannot be read for another reason gives no count (`the file cannot be read`).
- **Nested repository.** A G4 entry that ends in `/` is a different repository and is not counted.
- **Submodule.** A changed submodule pointer is not counted. A target in a submodule is measured in the submodule, because G1 gives its top.
- **A different repository.** A target in the work tree of a repository that is not the launch repository is counted in that repository.
- **Ignored file.** A file that `.gitignore` matches is not counted. An edit to such a target is refused (L§6.4), because no later count can see it.
- **"Since the last commit"** is "against `HEAD` of the checkout that holds the target". A worktree has its own `HEAD` and its own count. The branch makes no difference: the rule is the same on the default branch and with a detached `HEAD`. A change that a subagent or the user left in that checkout is part of the count.

### 6.3 The edit call

The guard computes the size of the call from the tool input and the present file. It does not apply the call. `C` is the content of the target now (empty when the file does not exist). `W` is the content after the call.

- **`Write`**: `W` is `tool_input.content`.
- **`Edit`**: the keys are `file_path`, `old_string`, `new_string`, `replace_all`. When `old_string` is not empty and is in `C`: `W` is `C` with the first occurrence replaced, or each occurrence when `replace_all` is true.
- **`Edit`, text not found** (or `old_string` empty): the client can refuse the call or apply it by a rule of its own. Without `replace_all`, the size is `lines(old_string) + lines(new_string)` and the call counts as a change. With `replace_all`, there is no size (L§6.4).
- A relative target path is joined to the `cwd` of the hook input.

The size of the call is `D = changed_lines(C, W)`, a function of zygo with no git call:

- Lines are compared as bytes, with the line end.
- `changed_lines = lines(C) + lines(W) - 2 × LCS`, where LCS is the length of the longest common subsequence of the two line lists. The function first removes the common lines at the start and at the end. When the product of the two remaining line numbers is more than 16,000,000, the result is the sum of the two remaining line numbers.
- When `C` or `W` is binary, the result is 0.

The total that the guard compares with the limit:

- `lines = lines of the count + D`.
- `files = files of the count`, plus 1 when the target is not in the count and the call changes it (`W` is not `C`, or the file does not exist).

`D` is added to the count of the present state. Thus the total can be higher than the count that git gives after the edit, when the call changes lines that the lead changed before. It is never lower for the same line-diff. The next call measures the state again, so the difference does not grow.

### 6.4 Decision

The guard does these steps in order. Each refusal first appends the `guard` line of today (`Guard::Lead`, level `enforce`, `crates/zygo-hooks/src/role_guard.rs:22-25`). A permit, inside or outside a repository, writes nothing and gives no output.

1. `lead_edit_lines` or `lead_edit_files` is 0: refuse with T0. No git call. A limit of 0 turns the feature off, so it also refuses a target outside a repository. A view value above its range (`lead_edit_lines` above 1000, `lead_edit_files` above 50) is read as 0 (L§6.7).
2. No target path string, or a relative path with no `cwd`: T3, `the tool input is not complete`. The same for a target path that the guard and the client can read as two different files: white space at its start or its end, a `~` at its start, a path separator at its end (the client follows a link there), or a last component `.`.
3. The target is a symbolic link: T3, `the file is a symbolic link`. This is before G1, so that a link outside a repository cannot point into one. The same when a folder of the target path is a symbolic link that does not resolve: the client can make the folder that the link names.
3a. The target has a `..` component, after the join of a relative path to `cwd`: T3, `git rev-parse: failed`. This is before G1 and starts no git process (L§6.2).
3b. The target is zygo's own data: T3, `the file is zygo's own data` **(lead, 2026-11-30)**. This is before G1, so it holds for each of the three tools, also outside a repository. zygo's own data is: the session directory of the session; the zygo cache root, which holds each session directory (`~/.cache/zygo`, as `Paths::from_env` resolves it, `crates/zygo-core/src/paths.rs`); the folder of the default user config file (`~/.config/zygo`); and the config file in use, when `ZYGO_CONFIG` names a file in a different folder (that one file, not its folder). The compare is on resolved paths: on each side, the symbolic links of the nearest ancestor that exists are resolved, so a target through a link into one of these folders is refused too. Reason: the limit and the role are read from the session view, and the limit comes from the config; one lead edit there could switch the guard off.
4. G1 says "outside a repository" (L§6.2): **permit**. No count, no limit, no read of the file. This applies to each of the three tools.
5. A failed G1: T3, `git rev-parse: <why>` (step 10).
6. `NotebookEdit`: **permit** when the target is a planning file (step 9a) with one hard link; else T3, `this tool has no measure`. No step 7 to 9 runs for a notebook.
7. `Write` without a `content` string, or `Edit` without `old_string` and `new_string` strings: T3, `the tool input is not complete`.
8. The target exists and is not a regular file, cannot be read, or is larger than 8 MiB; or `W` is larger than 8 MiB: T3, `the file cannot be read`. `Edit` with `replace_all` whose text is not in `C`: T3, `the edit cannot be computed`.
9. G2 exit 0: T3, `git ignores the file`.
10. A git call that does not run, fails or passes the deadline: T3, `git <call>: <why>`. `<call>` is `rev-parse`, `check-ignore`, `diff` or `ls-files`. `<why>` is the text of `RunError::reason` (`crates/zygo-work/src/repo.rs:35-43`): `tool not found`, `timed out`, `failed`. A repository with no commit gives `git diff: failed`. A G3 row with no numbers for a file that is not binary by zygo's test (L§6.2): T3, `git gives no line count for a text file`. When the deadline passes in work that is not a git call (the replacement of an `Edit`, the read of the new files of the count): T3, `timed out`.
11. `files` is more than `lead_edit_files`: refuse with T2. The guard does not read the files of G4 for this result.
12. The guard reads the new files of the count for their lines. A new file that cannot be read (L§6.2): T3, `the file cannot be read`. `lines` is more than `lead_edit_lines`: refuse with T1.
13. Else: permit.

**The planning exemption and a late link (phase 10, B2).** Step 9a reads the link count in the `PreToolUse` hook, before the client writes. A hard link made between that read and the write is not seen, so one write through a planning path can change a counted file with no measure. The pre-hook cannot close that window. The bound is: (1) the count is the state of the tree (G3 and G4 over the counted files), so the changed counted file is in the count of the next guard call; the change is measured late, not lost; (2) the post-tool step of the plugin hook `work` reads the link count of the written path again (`probe.link-count`). When the path is a planning path with more than one link, it sets `exempt_broken` in the run record (`execute-run.json`). From then on, in this run, step 9a and the planning `NotebookEdit` permit of step 6 do not apply: each edit is counted, so the next call, to any path, gets T1 or T2 when the change is above the limit. Without the flag, a next call to another planning path with one link would be permitted and not counted. The flag ends with the run record. The window allows one unmeasured edit; a lead cannot repeat it, because the next call counts it. The core copy (`crates/zygo-work/src/lead_edit.rs`) has no post-tool step and is not the live guard.

**Outside a repository is permitted (operator).** A file there is the lead's own material. It opens no way around the limit: the count is the state of the tree, so text that is copied into a repository later is counted at the next edit call there.

**Inside a repository, each case without a count is a refusal (author).** That is today's behaviour, and the cost is one handoff. A permit without a count would remove the limit when git is slow or absent. Two cases stay open, as today: an error of the hook itself (C6: no output, so the edit passes) and a failed write of the `guard` line (`lead_log_write_error_prints_no_deny`).

### 6.5 Time bound

One deadline for the four git calls and the file reads: 5 s from the start of `guard_in` **(author)**. The existing bound for the git calls of one operation is 2 s (`BOUND`, `crates/zygo-work/src/repo.rs:14`). The guard gets a longer bound for three reasons: a 2 s bound gave `git ls-tree: timed out` on Windows CI on 2026-11-30 (reported; that text and bound are at `crates/zygo-config/src/repo_def/read.rs:345` and `:11`); the guard runs only on an edit call of the lead; a timeout costs a handoff.

Before each git call the guard checks the deadline. A passed deadline gives `timed out` and starts no git process. At the deadline the runner stops the child (`run_bounded_err`, `repo.rs:53`). The guard also checks the deadline before the read of each new file of the count, and in the scan of an `Edit` for its `old_string`, before the first byte and then at each 64 KiB of the file; a passed deadline there gives the reason `timed out`, with no git call named. The scan is one pass over the file: each byte of the file is read one time, whatever the two texts are, found or not, UTF-8 or not (a Knuth-Morris-Pratt search on bytes; no new dependency, L-C3). The replacement stops when its result is above 8 MiB.

### 6.6 Refusal texts

`{l}`, `{f}` are the totals of L§6.3; `{L}`, `{F}` are the limit. `TAIL` is the second sentence of today's text (`role_guard.rs:9`).

- `DELEGATE`: `Delegate this change to the zygo-code subagent with the files, the change and how to check it.`
- `TAIL` (since L§6.12): `Delegate this change to the zygo-code subagent with the files, the change and how to check it, or ask the operator to reset the count with /zygo:lead-edit reset.`
- `COUNT` (since L§6.12): `The count includes the change in the checkout that is not committed yet, so even a small change goes to zygo-code.`
- **T0** (today's text, not changed): `zygo: the lead does not edit files. ` + `DELEGATE`. A reset does not change a limit of 0, so T0 does not name it.
- **T1**: `zygo: this edit is above the lead edit limit: the change that is not committed would be {l} changed lines (limit {L}). ` + `COUNT` + ` ` + `TAIL`
- **T2**: `zygo: this edit is above the lead edit limit: the change that is not committed would be in {f} files (limit {F}). ` + `COUNT` + ` ` + `TAIL`
- **T3**: `zygo: the lead edit limit cannot be measured ({reason}). ` + `TAIL`

The reasons of T3 are the fixed texts of L§6.4: `the tool input is not complete`, `the file is a symbolic link`, `the file is zygo's own data`, `this tool has no measure`, `the file cannot be read`, `the edit cannot be computed`, `git ignores the file`, `git gives no line count for a text file`, `git <call>: <why>` and `timed out`. There is no "not in a git work tree" reason: that case is a permit. No text tells the lead to commit.

### 6.7 Config

Two keys in `[limits]` (`LimitsConfig`, `crates/zygo-config/src/schema.rs:602`):

```toml
[limits]
lead_edit_lines = 40   # 0-1000
lead_edit_files = 5    # 0-50
```

- Type `u32`. Defaults 40 and 5 **(operator)**. A value out of range is a config error of `check.rs`, as `limits.max_members` (`crates/zygo-config/src/check.rs:176`): `must be 0-1000`, `must be 0-50`.
- `0` in one of the keys turns the feature off: each lead edit is refused with T0, a target outside a repository included. It is today's behaviour.
- **Layers (author).** The built-in, team and user layers set the keys as any other key (§6.1). The repository file `.zygo.toml` can lower a key and cannot raise it: a value that is higher than the value of the layers below is removed at load with one stderr line, `.zygo.toml: limits.lead_edit_lines ignored; the repository file can only lower it` (the same for `lead_edit_files`). The filter is at the place of the `max_members` filter (`crates/zygo-config/src/layers.rs:528-532`, `crates/zygo-config/src/repo_file.rs:360-362`). Reason: zygo reads `.zygo.toml` with no approval, and a cloned repository must not loosen a guard on the user's machine. A profile cannot set the keys (`ProfileConfig`, `schema.rs:383`). There is no launch flag and no session override.
- The launcher writes the two merged values to the session view (`SessionView`, `crates/zygo-core/src/session_view.rs:7`; written at `crates/zygo-launch/src/launcher.rs:684-705`) as `lead_edit_lines` and `lead_edit_files`, each with a serde default equal to the built-in default. The hook reads the view. It does not load the config. The hook and the session text read a view value above its range (`lead_edit_lines` above 1000, `lead_edit_files` above 50) as 0 **(lead, 2026-11-30)**: the launcher writes the values of a checked config, so such a value is not the launcher's, and 0 refuses each lead edit.

### 6.8 Session text

Both clients get the lead prompt and the session text. On OpenCode the lead cannot edit at all in this row (L§6.9). Thus the lead prompt states no edit rule of its own, and a new sentence, built for each client, states the rule **(author)**.

**Lead prompt** (`roles.toml:6`, §6.5). The sentence `You do not edit files; zygo refuses the edit.` is replaced. The new prompt, true on both clients:

> You are the lead of this session: the elephant of the elephant-goldfish model. You hold the context and the judgment; every task runs in a goldfish, an `zygo-<role>` subagent with a fresh context, on the cheapest role that does it well. Plan the work, write each subagent's brief (the files, the change, how to check it), dispatch it, and check what it returns against its brief. zygo limits your file edits: the session text states the rule, and `zygo-code` makes each change that zygo refuses. Read directly the lines that you edit, or one file that you must see as it is; use `zygo-read` for a summary, an extraction or a question across files, not to pass a file back. Running a check to confirm a subagent's report is yours.

**`read` role** (`roles.toml:41-42`, §6.4, §6.5). Description: `Does read-only work: a summary, an extraction or a question across files.` Prompt: `You do read-only work: find, trace, summarize, classify, extract, reformat. Answer with what you found and where; do not change files.`

**Quick edit is on** for a view when all of these are true: the client has the rule (a new field of the client descriptor, `ClientSpec.lead_quick_edit`, `crates/zygo-core/src/client/mod.rs:215`: `true` for Claude Code, and `true` for OpenCode since P5-35, OC-5); the view's `effective_role` is its `main_role`; the two limits are not 0.

**Lead edit sentence** (new item 6a of §8.6, a paragraph of its own after the capabilities, `build`, `crates/zygo-hooks/src/session_text.rs:59`). It is in the text when the view's `effective_role` is its `main_role`, whatever roles are enabled:

- Quick edit on (since L§6.12): `Your file edits: zygo limits them only during an execute run, from the start of the execute-work skill until /clear. During an execute run, in a git repository, zygo permits an edit while the change that is not committed there stays inside the lead edit limit (changed lines {L}, files {F}) and refuses it above the limit; outside a git repository, zygo permits each edit, so write your own notes, plans and scratch files there. Outside an execute run, zygo permits each edit. During an execute run, zygo permits an edit of a file under `docs/work/` or `docs/specs/` and does not count it. ` + `REFUSED_FILE`
- Quick edit off (since L§6.12): `Your file edits: during an execute run, from the start of the execute-work skill until /clear, zygo refuses each one; outside an execute run, zygo permits each one. ` + `REFUSED_FILE`
- `REFUSED_FILE` (L§6.12): `A file that belongs in the repository and that zygo refuses goes to the zygo-code subagent; never put it in a file outside the repository in its place.`

**Capabilities clause** (`capabilities`, `session_text.rs:117-119`, §8.6 item 6). When `code` is enabled and quick edit is on: `` `mechanical` inside the lead edit limit is yours and above it is `zygo-code`; `implementation` is `zygo-code` ``. In each other case the clause is today's: `` `mechanical` and `implementation` are `zygo-code` ``. The `lookup` clause does not change.

On OpenCode before P5-35 the lead thus read the new prompt, `Your file edits: each one is refused.` and today's capabilities clause. Since P5-35 (OC-5) OpenCode reads the two strings of quick edit on, as Claude Code.

### 6.9 OpenCode: not in this row

*(Note 2026-12-01, OC-5: P5-35 did inputs 2 to 6 below. The V2 plugin runs `role-guard` before `guard` in `execute.before` for a top session and the file-edit tools `edit` and `write`; `normalize` maps the PV3 keys; `lead_quick_edit` is `true` for OpenCode; the call timer is 10 s; LQ2 and LQ3: L§12. Input 1 was done in OC-2.)*

**Decision (operator).** OpenCode keeps today's behaviour. The launcher keeps `permission.edit = "deny"` for the agent of `main_role` (`crates/zygo-launch/src/client/opencode/mod.rs:78-79`, `:166-167`). The plugin does not change, and no child-session tracking is added. OpenCode 1.x is dropped in P5-38, so no work goes into its plugin. P5-35 carries the rule into the `execute.before` hook of the V2 plugin.

Why 1.x is hard (the reason, in short):

- The client refuses the lead's edit before zygo sees the call, and the plugin runs only `guard` (`crates/zygo-launch/src/client/opencode/opencode-plugin.js:180`).
- An OpenCode hook input has no `agent_id` key, so the hook cannot separate the lead from a subagent. The plugin knows a child session only from `session.*` events, and only for a workspace member (`opencode-plugin.js:132-134`, `:160`).
- Without the fixed `deny`, a plugin that does not load leaves the lead with no limit.

What P5-35 must carry (inputs for P5-35, not for this row):

1. The launcher writes no `permission.edit` key for the lead when quick edit is on, and does not write `allow` (it would replace a user's `ask`). Roles with `writes = false` keep `deny`.
2. The V2 `execute.before` hook runs `role-guard` for each file-edit tool of a call that is not a subagent's, before `guard`, and refuses with the reason of a `deny`.
3. `role-guard` needs no change for the decision. It needs the OpenCode key names: `normalize` maps `filePath` and `newString` only (`crates/zygo-core/src/client/opencode.rs:245`); `oldString` and `replaceAll` are not mapped. Each OpenCode edit tool that is not `edit` or `write` becomes a tool with no measure.
4. `ClientSpec.lead_quick_edit` becomes `true` for OpenCode, and the two strings of L§6.8 follow with no other change.
5. The 5 s bound of L§6.5 must stay below the timeout of the plugin's hook call (10 s in the 1.x plugin, `opencode-plugin.js:13-16`).
6. Premises LQ2 and LQ3 (L§12).

### 6.10 Not enforced

- **Shell edits.** `Bash` is not in the `role-guard` matcher (`crates/zygo-launch/src/client/claude_code/mod.rs:509`). The guard does not see `sed -i`, a heredoc or `git apply`, and does not refuse them (the known limit of §8.3). The count is the state of the checkout, so the next lead call with an edit tool counts what the shell command changed. A lead that edits only with shell commands is never refused.
- **MCP tools that write** (a refactoring tool of a plugin): the same.
- **Commits.** A lead that commits often keeps its count low. This is accepted **(operator)**: each commit is in the history with its `Zygo-Session` trailer, and a reviewer sees it.
- **Files outside a repository** have no limit **(operator)**, except zygo's own data, which is refused (L§6.4 step 3b). The lead edit sentence of L§6.8 does not name this exception. **Ignored files** in a repository are refused, not measured.

### 6.11 Reset by the operator (P5-41; built)

**Decision (operator, 2026-11-30).** zygo has a slash command that resets the lead edit limit. The design below is the author's.

**The fault.** The count is the state of the checkout against `HEAD` (L§6.2). A change that the user or a subagent left there is in the count (L§13), and only a commit, or the removal of the change, makes the count lower. A user who wants the lead to continue with small edits, and who does not want a commit yet, has no way to say so.

**The command.** `/zygo:lead-edit reset`, typed by the user in the session. It is one more entry of `VERB_SPECS` (`crates/zygo-core/src/verbs.rs:19-49`): name `lead-edit`, description `Start the lead edit count again from the present change`, argument hint `reset`. Its command file has `disable-model-invocation: true`, as each verb has.

**What a reset does.** It makes the present count the base of the checkout:

1. The checkout is the one that holds the `cwd` of the prompt hook input (call G1 of L§6.2).
2. zygo measures the count of that checkout as the guard does (G3, G4), and reads `git -C <top> rev-parse HEAD`.
3. zygo writes `lead-edit-base.json` in the session directory: one JSON object with one entry for each checkout, `"<top>": { "head": "<commit id>", "lines": <n>, "files": <n> }`. A reset replaces the entry of its checkout and keeps the other entries. The write is a new file and a rename.
4. The reply is `lead edit count reset: <n> changed lines in <f> files are not counted until the next commit`.

**What the guard does with the base.** After the count of L§6.2 and before the decision of L§6.4, when `lead-edit-base.json` has an entry for the `top` of the target and `git -C <top> rev-parse HEAD` gives the `head` of the entry, the guard takes the base from the count: `lines = max(0, lines − base lines)` and `files = max(0, files − base files)`. The rest of L§6.4 does not change: `D`, the file of the target, T1 and T2, with the texts as they are.

- An entry with a different `head` is not used: a commit made the count start at `HEAD` again. The guard does not delete it (L-C2).
- No file, a path that is not a regular file, a file above 64 KiB, a file that cannot be read, or text that is not the object above: no base. The count is then the count against `HEAD`, which is the stricter result.
- With no entry for the checkout, the guard makes no added git call. With an entry, the `rev-parse` call is inside the one 5 s deadline of L§6.5; a failure of it is T3 with the reason `git rev-parse: <why>`.
- The base is two numbers, not a copy of the tree. Thus a later removal of an old change makes room for the same number of new lines, and a later edit of a file that was in the count at the reset adds no file. This is accepted: the limit is not a safety barrier (L§1).

**Who can reset.** Only the slash form does the reset (`/zygo:lead-edit -- reset` resets too, because `--` is dropped for each verb). The prompt hook runs for a prompt that the user typed (`crates/zygo-hooks/src/prompt.rs:108-145`), but the model can still forge the prompt hook input from its shell (`zygo hook prompt` with a prompt `/zygo:lead-edit reset` on its standard input), or write `lead-edit-base.json` in the session directory with a shell command. Thus the reset rule, like the limit, is not a safety barrier (L§1) **(lead, D27)**. The command line form `zygo lead-edit reset` is refused in each place, with exit 2 and the line `zygo lead-edit: type /zygo:lead-edit reset in the session`. Reason: no guard stops the lead from running a `zygo` verb in its shell, so a shell form would let the lead reset its own limit. This is one more exception to the one rule of §17.1 (the slash form and the shell form do the same); the parity test gets a row for it.

`lead-edit-base.json` is in the session directory, which is zygo's own data: a lead call with an edit tool there is refused (L§6.4 step 3b). A shell write to the file is not seen, as each shell edit (L§6.10).

**Other replies of the slash form.**

| Case | Reply |
|---|---|
| No argument, or an argument that is not `reset` | `usage: /zygo:lead-edit reset` |
| Quick edit is off for the session (L§6.8) | `lead edit is off for this session; nothing to reset` |
| The `cwd` is not in a git repository | `the directory is not in a git repository; nothing to reset` |
| A git call fails or the count has no result (the cases of T3) | `lead edit count not reset: <reason>`, with the reason of L§6.6; no file is written |
| The verb does not end inside the bound of the prompt hook | `lead-edit did not finish within the hook bound; type it again`. The verb is in `NO_SHELL_FORM` (`crates/zygo-hooks/src/prompt.rs:20`), so the reply names no shell command |

**Scope.** The base lasts until the next commit in that checkout or the end of the session. It is not a config layer: `overrides.json` and `view.json` do not change, and the two limits keep their values. The session text and the refusal texts do not change; no text tells the lead that a reset exists. *(Replaced 2026-12-03 by L§6.12: T1, T2 and T3 name the operator's reset.)*

**OpenCode.** OpenCode has no prompt hook in zygo (§17.1), so it has no reset. The guard part needs no client code: when P5-35 brings the lead rule to OpenCode, `role-guard` reads the same file. A way for an OpenCode user to type the command is not in this row.

**Files.** `crates/zygo-core/src/verbs.rs` (the verb); `crates/zygo/src/cmd/` (a new verb file and its row in `VERBS`, `crates/zygo/src/cmd/verbs.rs:42-62`); `crates/zygo-work/src/lead_edit.rs` (the base: read, write, and the use in the count); `crates/zygo-hooks/src/role_guard.rs` (the guard gives the session directory to the count); `crates/zygo-hooks/src/prompt.rs` (`NO_SHELL_FORM`); `crates/zygo/tests/slash_parity.rs` (the row and the exception); the embedded `zygo-cli` skill (one line: the user types the command; the model does not run it); §17.1 of the base spec (the verb and the exception).

**Acceptance.** Each item is a test.

1. With a count of 60 lines in 6 files and the limits 40 and 5: a lead `Write` of 1 line is refused (T2); after `/zygo:lead-edit reset` the same call is permitted, a `Write` of 40 new lines in one new file is permitted, and one of 41 lines is refused with T1 and the number 41.
2. After the reset and a commit, the base is not used: the count is the count against the new `HEAD`.
3. A reset in one worktree does not change the count of a second worktree of the same session.
4. `lead-edit-base.json` with text that is not JSON, and with an entry of a different `head`: the guard decides as with no file.
5. `zygo lead-edit reset` as a command, with and without `ZYGO_SESSION_DIR`: exit 2, the line above, and no file is written.
6. Each row of the reply table gives its reply; the two "nothing to reset" cases and the failure case write no file.
7. The generated command file of the verb has `disable-model-invocation: true`, and the prompt hook blocks the typed line, so that it does not reach the model.
8. With no `lead-edit-base.json`, the guard starts the same git processes as today (the test counts the calls).

### 6.12 The limit only during an execute run; reset at compact and clear (built)

**Decision (operator, 2026-12-03).** zygo enforces the lead edit limit only during the execution of a work graph. The design below is the author's.

**The fault.** The guard counted each change of the checkout that was not committed, also during planning. A planning lead had 307 lines of a new spec in the checkout. zygo refused its write of one ledger row. The lead then put the row in a scratch file outside the repository, and did not delegate it. The session text caused this: it told the lead to write its own files outside a repository.

**The execute run.** An execute run starts when the main loop (no `agent_id`) starts the `execute-work` skill:

1. A Claude Code `PreToolUse` of the tool `Skill`, whose `tool_input.skill` is `execute-work` or `<plugin>:execute-work` (for example `act101:execute-work`). The `role-guard` matcher is `Edit|Write|NotebookEdit|Skill` (`crates/zygo-launch/src/client/claude_code/mod.rs`). The module registry does not change: it holds no matcher.
2. A typed prompt (`UserPromptSubmit`, hook `prompt`) whose first word is `/execute-work` or `/<plugin>:execute-work`. The hook reads the session directory from `ZYGO_SESSION_DIR`. The prompt passes to the model.

At the start, zygo writes `execute-run.json` in the session directory: `{"skill": "<name>", "started": <Unix seconds>}`. The write is a new file and a rename. The call passes with no output. A subagent's `Skill` call or prompt starts no run.

The run ends at a Claude Code `SessionStart` of the main loop with `source: "clear"`: zygo deletes the record. A compaction keeps it. A new session directory has no record.

**What the guard does.** `role-guard` reads the record (a regular file, at most 64 KiB, the object above).

- During an execute run, L§6.4 applies as before, T0 included.
- Outside an execute run, only an edit of zygo's own data (L§6.4 step 3b) is refused. The guard follows each symbolic link of the path, also a link to nothing, and applies each `..` component. It refuses when the literal path or the followed path is in zygo's own data. A target that steps 2 to 3a refuse during a run (an input that is not complete, a symbolic link, a `..` component) gets the same test. A path that is missing or that does not resolve passes. Each other lead edit passes, also with a limit of 0. No git call.
- The refusal text outside an execute run names no reset, because a reset cannot help: `zygo: this edit is refused: the file is zygo's own data. Delegate this change to the zygo-code subagent with the files, the change and how to check it.`
- No session directory, no record, or a record that cannot be read: no execute run.

**Reset at compact and clear.** At a Claude Code `SessionStart` of the main loop with `source` `compact` or `clear`, zygo resets the count of the checkout of the input `cwd`, as `/zygo:lead-edit reset` does (L§6.11 items 1 to 3; deadline `BOUND`). It does so only when quick edit is on (L§6.8). Each failure is silent: no absolute `cwd`, no repository, a git error, the deadline, a write error. The output of the hook does not change (C6). A `SessionStart` of a subagent does not reset.

**Texts.**

- The lead edit sentence (L§6.8) says that zygo limits lead edits only during an execute run, from the start of the `execute-work` skill until `/clear`. It adds `REFUSED_FILE`: a refused repository file goes to `zygo-code`, never to a file outside the repository.
- T1 and T2 (L§6.6) add `COUNT`: the count includes all change that is not committed in the checkout.
- T1, T2 and T3 end with the new `TAIL`, which names the operator's reset `/zygo:lead-edit reset`. This replaces the L§6.11 sentence "no text tells the lead that a reset exists". T0 does not change, because a reset does not change a limit of 0.

**Status line** *(operator, 2026-12-03)*. Line 2 of the status line HUD (the plan report) shows only during an execute run. The status line hook reads the run record with the rules above. Outside a run, the HUD is line 1 only (status line design SL§6.2, SL§6.8).

**OpenCode.** No trigger starts an execute run on OpenCode: zygo runs no prompt hook there, and the plugin calls `role-guard` only for file-edit tools. Thus an OpenCode lead edit passes, except one of zygo's own data. The live premise run of OC-11 (step c, a T1 refusal) needs an execute run record to pass again.

**Files.** `crates/zygo-work/src/lead_edit.rs` (`RUN_FILE`, `Run`, `is_execute_work`, `start_run`, `in_run`, `end_run`, `decide_outside_run`); `crates/zygo-hooks/src/role_guard.rs`; `crates/zygo-hooks/src/prompt.rs` (`execute_work_skill`); `crates/zygo-hooks/src/session_start.rs` (`lead_edit_at_start`); `crates/zygo-hooks/src/session_text.rs`; `crates/zygo-launch/src/client/claude_code/mod.rs`.

**Acceptance.** Each item is a test (`crates/zygo-hooks/tests/lead_edit.rs`, `crates/zygo/tests/lead_edit_reset.rs`, `crates/zygo/tests/guard_hook.rs`).

1. With no run, a lead edit above the limit, a limit of 0, an ignored file and no session directory pass; an edit of zygo's own data is refused.
2. A main-loop `Skill` call of `execute-work`, `act101:execute-work` or another `<plugin>:execute-work` starts the run; another skill name or a subagent's call does not.
3. A typed `/execute-work` or `/<plugin>:execute-work` starts the run; other prompts and a subagent's prompt do not.
4. A record that is not JSON, or a folder at its path, is no run.
5. `SessionStart` with `source: "clear"` ends the run; `compact`, `startup`, `resume` and a subagent's `clear` keep it.
6. `compact` and `clear` reset the count when quick edit is on; the hook output does not change; each failure is silent.

## 7. Decisions

| Id | Decision | Mark | Reason | Alternatives rejected |
|---|---|---|---|---|
| L-D0 | The guard permits a lead edit inside a limit measured on the change that is not committed; above it, it refuses and names `zygo-code`. Defaults 40 lines, 5 files. All paths of a repository. Standard edit tools, the existing guard. Scope of this row: Claude Code; OpenCode gets the rule by P5-35 (L-D12) | operator | the cost measured on 2026-11-30 | an MCP tool; a `zygo-edit` role; a path rule; a limit for each call |
| L-D1 | The count is `git diff HEAD --numstat` plus the files that are not tracked and not ignored, in the checkout that holds the target (L§6.2). A target in a different repository is counted in that repository | author | staged and unstaged changes are one count; a new file made by `Write` must count; the target can be outside the launch directory | the launch directory's repository (wrong count for a target in a different worktree); `git status` (no line numbers) |
| L-D2 | A rename is a deletion plus a new file; a binary file is 1 file and 0 lines; submodule pointers and ignored files are not counted | author | one result for `mv` and `git mv`; git gives no lines for a binary file | rename detection (`mv` and `git mv` then differ) |
| L-D3 | Total = present count + `changed_lines(C, W)`, computed by zygo with no git call (L§6.3) | author | no new dependency, no temporary file, no `HEAD` blob read, no line-end filter problem (`C` and `W` are both working-tree text); the difference is on the safe side and does not grow | an exact total from the `HEAD` blob (a smudge filter can start a program; CRLF conversion); `git diff --no-index` with a temporary file (one more process, config-dependent conversion) |
| L-D4 | A target outside each git work tree is permitted, with no count, no limit and no log line. "Outside" is only the `not a git repository` result of G1 (L§6.2). A limit of 0 refuses it also | operator (the rule); author (the test, the log line, the 0 case) | the guard keeps coding work in the subagents and is not a safety barrier; such a file is the lead's own material; the count is a state, so text copied into a repository later is counted there | refuse (the first version of this spec); a limit for each call outside a repository |
| L-D4a | Inside a repository, each case without a count is a refusal: an ignored target, no commit, a symbolic link, the size bound, a git timeout or failure (L§6.4) | author; operator confirmed the list | it is today's behaviour; a permit would remove the limit when git is slow | permit |
| L-D5 | `NotebookEdit` in a repository is refused for the lead | author | zygo would have to copy the tool's own rule to compute `W` | an estimate from the input size |
| L-D6 | One 5 s deadline; a deadline check before each git call (L§6.5) | author | Windows evidence; the call is rare; a timeout costs a handoff | the 2 s `BOUND`; no bound |
| L-D7 | Keys `limits.lead_edit_lines` (0-1000) and `limits.lead_edit_files` (0-50); `0` refuses each edit; `.zygo.toml` can only lower them (L§6.7) | author | `.zygo.toml` is read with no approval; a team can still close the quick edit for a repository | `.zygo.toml` cannot set them (no repository can tighten); the lower value of all layers (the user could not raise the default) |
| L-D8 | The hook reads the limit from the session view; no readable view is a limit of 0 | author | hooks read launch values from the view today (`trim_threshold_bytes`); no config load on each edit; a hook with no session keeps today's refusal | a config load in the hook |
| L-D9 | Two over-limit texts; the file check is first and does not read new files (L§6.4, L§6.6) | author | bounds the reads to `lead_edit_files` files of 8 MiB | one text with both numbers (needs each new file read) |
| L-D10 | The lead prompt states no edit rule; a lead edit sentence in the session text, built for each client from the view, states it with the numbers (L§6.8) | author | the prompt is fixed data and both clients read it; on OpenCode the lead cannot edit in this row | numbers and the rule in the prompt (false on OpenCode, wrong after a config change); a prompt for each client (two texts in config data and in §6.5) |
| L-D11 | `writes = false` of `lead` stays; `zygo-read` loses "mechanical" | author | the flag applies only to `lead` as a subagent; `mechanical` is now the lead's or `zygo-code`'s | `writes = true` (a `zygo-lead` subagent would get edit tools) |
| L-D12 | OpenCode is not in this row: its `permission.edit = "deny"` for the lead, its plugin and its behaviour stay. P5-35 carries the rule into the V2 plugin (L§6.9) | operator | OpenCode 1.x is dropped in P5-38; on 1.x zygo does not see the lead's edit, the hook input has no `agent_id`, and the fixed `deny` is the only limit when the plugin does not load | build it in the 1.x plugin with child-session tracking for each session (the first version of this spec) |
| L-D13 | Shell edits are not refused and are counted by the next edit-tool call | author | the count is a state; a `Bash` matcher would put git calls on each shell command | parse shell commands for writes |
| L-D14 | The operator resets the count with the slash command `/zygo:lead-edit reset`: the present count becomes the base of the checkout until the next commit; only the slash form does it (L§6.11) | operator (the command); author (the design) | a change that the user or a subagent left in the checkout stops the lead, and the user does not always want a commit | a shell form (the lead can run it); a session override that raises the limits (the limits are config; a higher limit does not end at the next commit); a copy of the tree as the base (the guard would need git objects, L-C2) |

## 8. Alternatives rejected

See the last column of L§7. Two more:

- **Count only the lead's own edits** (a ledger of permitted calls in the session directory). Rejected: it is a per-call measure, a commit could not reset it without a hook on git, and a shell edit would be outside it.
- **Refuse on the default branch.** Rejected: the lead can commit on any branch with `Bash` today; a branch rule belongs to the repository's protection, not to this guard.

## 9. Implementation outline

Test-first, in this order. Each step names its check.

1. `crates/zygo-work/src/lead_edit.rs` (new; `pub mod` in `lib.rs`): `lines`, `changed_lines`, the count (G1 through `git_cmd` and `run_bounded_err`, with the guard's own test of the stderr, L§6.2; G2 to G4 through `git_cmd` and `run_bounded_out`, `repo.rs:446`, `:240`, because G2 needs the exit status and G3, G4 give bytes, which `git_run` does not return, `repo.rs:456-465`), and the decision of L§6.4 steps 2 to 13 as a function of (tool name, tool input, `cwd`, limit, deadline) that returns permit, over-lines, over-files or no-count with its reason. Check: `cargo test -p zygo-work --test lead_edit`.
2. `crates/zygo-config`: the two keys in `LimitsConfig`, the range check in `check.rs`, the lower-only filter in `layers.rs` and `repo_file.rs`. Check: `cargo test -p zygo-config`.
3. `crates/zygo-core/src/session_view.rs` and `crates/zygo-launch/src/launcher.rs`: the two view fields. `crates/zygo-core/src/client/`: `ClientSpec.lead_quick_edit`, `true` in `claude_code.rs`, `false` in `opencode.rs`. Check: `cargo test -p zygo-core -p zygo-launch`.
4. `crates/zygo-hooks/src/role_guard.rs`: L§6.1, L§6.4, L§6.6. Check: `cargo test -p zygo-hooks --test lead_edit --test hooks_basic --test hook_render_sites`.
5. `crates/zygo-config/data/roles.toml`, `crates/zygo-hooks/src/session_text.rs`, and §6.4, §6.5 of the base spec in the same commit (`prompts_equal_spec_6_5_verbatim`, `crates/zygo-config/tests/builtin.rs:137`). Check: `cargo test -p zygo-config --test builtin`, `cargo test -p zygo-hooks --test session_text`.
6. `crates/zygo/tests/guard_hook.rs`: the end-to-end test of L§10.4. Docs of L§11. Check: `cargo test --workspace --locked --no-fail-fast`, `sh scripts/check-premises.sh`, `sh scripts/check-conformance.sh`.

No file under `crates/zygo-launch/src/client/opencode/` changes.

## 10. Tests

Each git test makes a repository in a temporary directory with a pinned identity and one commit. An "outside" test uses a temporary directory that is in no work tree. Tests of L§10.1 and L§10.2 give the deadline as an argument (one hour, or a passed one), so no test waits on the 5 s bound.

### 10.1 `crates/zygo-work/tests/lead_edit.rs` (count and size)

| Test | Asserts |
|---|---|
| `lines_counts_the_last_line_without_newline` | the four examples of L§5 |
| `changed_lines_of_one_changed_line_is_two` | one line replaced in 10 gives 2; equal contents give 0 |
| `changed_lines_added_and_removed` | 3 lines appended gives 3; 3 removed gives 3; a final `\n` added to the last line gives 2 |
| `changed_lines_crlf_file_one_line_edit_is_two` | a CRLF file with one edited line gives 2 |
| `changed_lines_binary_is_zero` | NUL in the first 8000 bytes of `C` or of `W` gives 0 |
| `changed_lines_large_inputs_use_the_sum` | above the 16,000,000 product the result is the sum |
| `count_clean_tree_is_zero` | 0 lines, 0 files |
| `count_staged_and_unstaged_are_one_count` | one file with a staged change and a later unstaged change is 1 file with the lines against `HEAD` |
| `count_untracked_file_counts_each_line` | a new 7-line file is 1 file, 7 lines; an ignored file is not counted |
| `count_deleted_file_counts_removed_lines` | `rm` of a tracked 6-line file is 1 file, 6 lines |
| `count_rename_is_delete_plus_add` | `git mv` and `mv` of a 4-line file each give 2 files, 8 lines |
| `count_binary_file_is_one_file_no_lines` | a changed tracked binary file is 1 file, 0 lines |
| `count_nested_repository_is_not_counted` | a nested untracked repository adds nothing |
| `count_commit_resets` | after `git commit -a` the count is 0, 0 |
| `count_worktree_has_its_own_head` | a change in a second worktree is not in the count of the first |
| `outside_a_repository_is_its_own_result` | a directory in no work tree gives "outside"; a missing parent directory uses the nearest ancestor that exists and gives the same |
| `git_directory_and_bare_repository_are_failures` | a target in `.git/` and a target in a bare repository give `git rev-parse: failed`, not "outside" |
| `count_passed_deadline_is_timed_out` | a passed deadline gives `git rev-parse: timed out` and starts no process |
| `count_no_commit_is_diff_failed` | a repository with no commit gives `git diff: failed` |

### 10.2 `crates/zygo-hooks/tests/lead_edit.rs` (decision; Claude Code input; view with limits 40 and 5 unless stated)

| Test | Asserts |
|---|---|
| `write_of_40_lines_is_permitted_41_refused` | clean tree: a `Write` of a new 40-line file gives no output; 41 lines gives T1 with `41` and `limit 40` |
| `edit_adds_to_the_present_count` | tree at 38 lines: an `Edit` with `D` 2 passes; with `D` 3 gives T1 with `41` |
| `fifth_file_is_permitted_sixth_refused` | 4 changed files: a `Write` of a new file passes; with 5 it gives T2 with `6` and `limit 5` |
| `edit_of_a_file_in_the_count_adds_no_file` | 5 changed files: an `Edit` of one of them passes |
| `calls_cannot_be_chained` | after a permitted 40-line write is applied, a 1-line `Edit` gives T1 |
| `commit_permits_again` | the same call passes after a commit |
| `shell_change_is_counted_by_the_next_call` | a file changed on disk outside the hook is in the next total |
| `replace_all_counts_each_occurrence` | 3 occurrences on 3 lines give `D` 6 |
| `edit_text_not_found_uses_the_input_size` | `D` is `lines(old) + lines(new)`; with `replace_all` it is T3 `the edit cannot be computed` |
| `outside_a_repository_is_permitted_with_no_limit` | a `Write` of 500 lines, an `Edit` and a `NotebookEdit` with a target in no work tree: no output, no log line; the same for a target whose parent directory does not exist |
| `target_in_a_different_repository_is_counted_there` | `cwd` in repository A, target in repository B: the total is B's; 41 lines in B give T1 while A is clean |
| `no_count_cases_refuse_with_reason` | one case each, in a repository: ignored target, symbolic link (also a link outside a repository), incomplete input, `NotebookEdit`, a target in `.git/`, no commit; each gives T3 with its reason of L§6.4 |
| `zero_limit_refuses_with_todays_text` | `lead_edit_lines = 0`, then `lead_edit_files = 0`: T0 for a target in a repository and for a target outside, and no git process (a `PATH` with no git) |
| `no_view_refuses_with_todays_text` | no session directory, and a session directory with no `view.json`: T0 |
| `view_limits_override_the_default` | a view with 2 and 1: a 3-line write gives T1 with `limit 2` |
| `subagent_and_other_tools_get_no_output` | an input with `agent_id` (also `null`), `Bash`, `Read`: no output, no log line |
| `other_effective_role_gets_no_output` | a view whose `effective_role` is `code`, or none: no output |
| `refusal_appends_one_guard_line_permit_none` | T1, T2, T3 each append one `lead`/`enforce` line to `main`; a permit in a repository appends none |

Tests added after the review of pull request #318:

| Test (file) | Asserts |
|---|---|
| `target_with_a_parent_component_is_a_failure` (`crates/zygo-work/tests/lead_edit.rs`) | a path with `..` gives `git rev-parse: failed`, also when its nearest ancestor that exists is in no work tree |
| `count_new_file_that_cannot_be_read_is_a_failure` (same) | a new file with no read permission gives `the file cannot be read`, not 0 lines |
| `count_new_symbolic_link_is_one_line_and_is_not_followed` (same) | a new link, also a link to nothing, is 1 file and 1 line |
| unit tests in `crates/zygo-work/src/lead_edit.rs` | G1 has `GIT_DISCOVERY_ACROSS_FILESYSTEM=1`, and each call has no `GIT_CEILING_DIRECTORIES`; "outside" is one line with the one message; the replacement is correct for first and each occurrence and for bytes that are not UTF-8; a passed deadline stops the replacement loop and the read of the new files with `timed out`; a result above 8 MiB stops the loop |
| `target_with_a_parent_component_is_refused` (`crates/zygo-hooks/tests/lead_edit.rs`) | an absolute and a relative `..` target that names a file in a repository is refused with T3, for each of the three tools; no permit |
| `check_ignore_failure_is_a_refusal` (same) | an index that git cannot read gives `git check-ignore: failed` |
| `eight_mib_bounds_of_the_target_and_of_the_content` (same) | 8 MiB passes and one byte more gives `the file cannot be read`, for the target, for the content of a `Write` and for the content after an `Edit` |
| `replace_all_of_one_character_in_a_large_file_is_linear` (same) | `replace_all` of a 1-character text with 2,097,152 occurrences in 4 MiB gives T1 inside a generous time bound |
| `new_file_that_cannot_be_read_is_a_refusal` (same) | the hook refuses with `the file cannot be read` |

The helper of `crates/zygo-hooks/tests/lead_edit.rs` calls the guard directly and unwraps its result, so an error of the hook cannot look like a permit.

Tests added after the second review of pull request #318:

| Test (file) | Asserts |
|---|---|
| `path_that_the_client_can_read_differently_is_refused` (`crates/zygo-hooks/tests/lead_edit.rs`) | white space at the start or the end, a `~` at the start, a final separator and a last component `.` give `the tool input is not complete`, for each of the three tools and with `cwd` outside a repository |
| `link_to_a_tracked_file_with_a_final_separator_is_refused` (same) | `<out>/flink/`, with `flink` a link to a tracked file, is refused |
| `link_that_does_not_resolve_in_the_path_is_refused` (same) | `<out>/dangling/f.txt` gives `the file is a symbolic link`; a folder link that resolves is measured where it points |
| `repository_whose_git_folder_cannot_be_read_is_not_outside` (same) | `chmod 000 .git`, and an empty `.git` folder above the target, give `git rev-parse: failed` |
| `absent_text_in_a_large_file_that_is_not_utf8_is_one_pass` (same) | an 8 MiB file with one 0xFF byte and a 64 KiB `old_string` that is not in it ends inside a generous time bound |
| unit tests in `crates/zygo-work/src/lead_edit.rs` | with a clock that the test gives, the scan asks the clock one time for each 64 KiB and stops at the question where the deadline passed, found or not, UTF-8 or not (`replaced_checks_the_deadline_in_the_scan`); the 8 MiB case asks 128 times (`absent_long_text_is_one_pass_over_the_content`); the git calls of the guard drop each `GIT_TRACE*` variable (`guard_git_drops_the_trace_variables`) |

Tests added for the decisions of the lead of 2026-11-30 (zygo's own data, the view range, rows with no line count):

| Test (file) | Asserts |
|---|---|
| `session_directory_is_zygos_own_data` (`crates/zygo-hooks/tests/lead_edit.rs`) | a `Write`, an `Edit` and a `NotebookEdit` with a target in the session directory, also a relative one and a new file below it, give T3 `the file is zygo's own data`, before the "outside" permit and before the count |
| `config_and_cache_folders_are_zygos_own_data` (same) | the same for the config folder, the cache root (also when it does not exist yet) and a config file in a different folder; a file next to them passes |
| `link_into_zygos_own_data_is_refused` (same) | a target through a folder link to the session directory or to the config folder is refused; a protected folder that is given through a link is found |
| `view_value_above_the_range_is_read_as_zero` (same) | a view with 1001 lines or 51 files gives T0 in and outside a repository; 1000 and 50 are a limit |
| `text_file_with_no_line_count_is_a_refusal` (same) | `*.txt -diff` with a changed text file gives T3 `git gives no line count for a text file` |
| `count_text_file_with_no_line_count_is_a_failure` (`crates/zygo-work/tests/lead_edit.rs`) | `-diff` and `binary` on a changed text file, and a deleted file with a `-` row, give no count |
| `count_binary_file_with_an_attribute_is_one_file_no_lines` (same) | a changed file with a NUL byte is 1 file and 0 lines, with and without an attribute |
| `lead_edit_value_above_the_range_reads_as_refused` (`crates/zygo-hooks/tests/session_text.rs`) | the session text says `Your file edits: each one is refused.` for a view value above the range |
| `role_guard_permits_a_small_edit_and_refuses_a_large_one` (exists) | the binary refuses a target in the session directory, in the cache root, in the default config folder and at the `ZYGO_CONFIG` file |

The tests h1 and h2 of `crates/zygo/tests/definition_hooks.rs` (constraint R-C8 of the workspace definition design) run with the default limit. They assert that no hook loads the workspace definition: no line of the tripwire of the definition read, and no read of a definition blob in the log of the fake `git`. The inotify watch of the working-tree `.zygo/` is asserted for each run but `hook role-guard`, whose count opens changed files for their lines.

Existing tests. The fixtures `PreToolUse-Edit-main.json`, `-Write-main.json` and `-NotebookEdit-main.json` have targets below `/repo`, which is outside a repository on a test machine, so with a limit that is not 0 they are permits. The tests keep their T0 bytes by the limit:

- `lead_main_edit_write_notebook_denied` (`crates/zygo-hooks/tests/hooks_basic.rs:49`), `role_guard_deny_bytes` (`hook_render_sites.rs:62`) and `lead_log_no_session_dir_denies_and_writes_nothing` call `guard_in` with no session directory: no change, the limit is 0 (L§6.1).
- The other `lead_log_*` tests use the view of `env_with` (`hooks_basic.rs:14-22`): the helper sets `lead_edit_lines: 0`, and the tests do not change.
- `lead_subagent_gets_no_output` and `lead_log_allowed_actions_append_none`: no change.

### 10.3 Config, session text, launch

| Test (file) | Asserts |
|---|---|
| `lead_edit_defaults_and_range` (`crates/zygo-config/tests/config_layers.rs`) | defaults 40 and 5; 1001 and 51 are config errors; user config replaces the default up and down |
| `repo_file_lowers_but_does_not_raise_lead_edit` (same) | `.zygo.toml` 10 gives 10; 400 gives the lower layers' value and the one stderr line; a bad higher value does not make the file invalid |
| `view_carries_lead_edit_limits` (`crates/zygo-launch/tests/launcher.rs`) | the view holds the merged values; a `view.json` without the fields reads 40 and 5 |
| `lead_edit_sentence_follows_client_and_limit` (`crates/zygo-hooks/tests/session_text.rs`) | Claude Code view, limits 40 and 5: the "on" sentence with `40` and `5`, after the capabilities; a limit of 0, and an OpenCode view: `Your file edits: each one is refused.`; `effective_role` not `main_role`: no sentence; `code` disabled: the sentence stays |
| `capabilities_clause_follows_quick_edit` (same) | the new `mechanical` clause when quick edit is on; today's clause for an OpenCode view, for a limit of 0 and for a different `effective_role`; no clause when `code` is disabled |
| `prompts_equal_spec_6_5_verbatim` (exists) | the new `lead` and `read` prompts are in §6.5 |
| `role_guard_follows_the_effective_role` (`crates/zygo-launch/tests/claude_code.rs:422`) | not changed: the matcher and the registration stay |
| `lead_guard_and_default_agent_follow_main_role` (`crates/zygo-launch/tests/opencode.rs:546`) | not changed: OpenCode keeps `permission.edit = "deny"` for the lead |

### 10.4 `crates/zygo/tests/guard_hook.rs` (the binary)

| Test | Asserts |
|---|---|
| `role_guard_permits_a_small_edit_and_refuses_a_large_one` | `zygo hook role-guard --agent claude-code` with the real 5 s bound: exit 0 and empty stdout inside the limit and for a target outside a repository; exit 0 and the T1 deny JSON above the limit |

## 11. Docs that change (in the build pull request)

- Base spec: G3 (§2) and the "Lead / elephant" and "Capability word" rows of §5; §6.1 layer 4 (the lower-only rule); §6.4 (`read` description; the comment on `writes`); §6.5 (`lead`, `read`); §8.3 (the rule, the texts, the outside-repository rule, the known limit; the OpenCode line stays and names P5-35); §8.6 (item 6, new item 6a); §9; §13.5 (`[limits]`); §20 #3; one change-log row for each. §8.7 does not change.
- `docs/conformance/capabilities.toml`: the A-15 `standard` and A-15.1 become "a file edit of the main loop in a repository, above the lead edit limit, is refused"; new A-15.3 "a file edit of the main loop inside the limit, or outside a repository, passes, and zygo measures it before the edit".
- `docs/conformance/claude-code.toml`: A-15.1 and A-15.3 `met`, with the tests of L§10 as evidence.
- `docs/conformance/opencode.toml`: A-15.1 stays `met` with its evidence (the client refuses each lead edit). A-15.3 is `not-met`, reason: `OpenCode refuses each file edit of the lead through permission.edit = "deny"; the lead edit limit comes with the V2 plugin (P5-35)`. The grade is `not-met` and not `n/a`, because the client can have the capability. `docs/conformance.md` and `.json` are generated again.
- `README.md`, `CLAUDE.md`, `docs/passthrough.md`, `docs/premises.md`: no change; none states the old rule (`docs/passthrough.md:31` is about the `/model` switch and stays true).

## 12. Premises for P5-35, not for this row

This row has no premise that is not confirmed: Claude Code gives `agent_id`, `cwd` and the tool input of the fixtures (`fixtures/claude-code/hooks/PreToolUse-Edit-main.json`, `-Write-main.json`). The premises below are inputs for P5-35. This row does not verify them. LQ1 of the first version (the 1.x `tool.execute.before` with no `permission.edit` key) is removed with the 1.x work.

| Id | Premise (OpenCode 2, for P5-35) |
|---|---|
| LQ2 | The `execute.before` hook can know, before the first edit call of a subagent, that the call is a subagent's and not the lead's. Result (OC-5, PV4 `holds`): yes, by the session kind K1 to K3 of OpenCode 2 design V§6.4.3; the child's `session.created` event comes before its first `execute.before` (`fixtures/opencode-v2/v-premises/pv4-order.txt`). |
| LQ3 | The names and the argument keys of each tool that `permission.edit` covers. Result (OC-5, PV3 `fails`): the tools are `edit` and `write`; the tool schema has `path`, `oldString`, `newString`, `replaceAll` and `content`, and the hook input has `filePath` (`fixtures/opencode-v2/v-premises/pv3-tools.json`); `normalize` maps each of these keys. |

Note (OC-5, review L5): on OpenCode 2 `role-guard` fails open. When the `role-guard` call fails or does not return in the plugin's 10 s timer, the plugin gets an empty reply and the lead's edit goes on to `guard` (main spec §8.7, C6). This is a change from the 1.x launch, where `permission.edit = "deny"` refused each edit of the lead.

## 13. Risks

- **The lead edits files outside a repository with no limit**, the user's home directory included, when the permission mode of the client allows the edit. Accepted **(operator)**: the guard is not a safety barrier, and zygo adds no second barrier.
- **A lead that commits to reset the count.** Accepted (L§6.10).
- **A subagent or the user leaves a change in the lead's checkout.** It counts, and the lead can be refused for a change that is not its own. The text T1 or T2 gives the total, and the lead delegates or the change is committed.
- **Two clients, two behaviours until P5-35.** A lead on OpenCode edits nothing. The session text says so (L§6.8) and the conformance matrix shows it (A-15.3). Closed by OC-5 (2026-12-01): OpenCode has the rule; the A-15.3 grade changes in P5-38.
- **Latency.** Four git processes on each lead edit in a repository, one outside. In a large repository with many files that are not tracked, G4 can pass the bound; the result is a refusal with `git ls-files: timed out`.
- **The count of zygo and of git can differ** by the rule of L§6.3. The refusal text gives zygo's number.
- **The lead resets its own count from its shell** (L§6.11). The shell form `zygo lead-edit` is refused, but the model can forge the prompt hook input (`zygo hook prompt` with `/zygo:lead-edit reset`) or write `lead-edit-base.json` with a shell command. Accepted **(lead, D27)**: the reset rule, like the limit, is not a safety barrier (L§1).

## Change log

- 2026-11-30: first version (author), from the operator's decision of 2026-11-30.
- 2026-11-30: two operator decisions. (A) OpenCode is not in this row; P5-35 carries the rule (L-D0, L-D12, L§6.9; the OpenCode launch and plugin steps, tests and premise LQ1 removed; A-15.3 `not-met` on OpenCode; a lead edit sentence for each client, L-D10). (B) A target outside a repository is permitted with no count (L-D4, L§6.2, L§6.4; the "not in a git work tree" reason removed; L-D4a holds the refusals that stay). Author, with them: no readable view is a limit of 0 (L-D8); the existing lead-guard tests keep T0 by a limit of 0.
- 2026-11-30: status set to approved (pull requests #315 and #316). After the review of the build pull request #318 (author): a target with a `..` component is a failure before G1 (L§6.2, L§6.4 step 3a); G1 runs with `GIT_DISCOVERY_ACROSS_FILESYSTEM=1`, the four calls run without the caller's `GIT_CEILING_DIRECTORIES`, and the guard makes the "outside" test itself with the one message (L§6.2); a new file that cannot be read gives no count (L§6.2, L§6.4 step 8); the deadline is checked in the replacement loop and before each read of a new file, with the new reason `timed out` (L§6.4 step 10, L§6.5, L§6.6); tests added (L§10).
- 2026-11-30: three decisions of the lead on the build pull request #318. (1) zygo's own data is refused before the "outside" permit: the session directory, the cache root, the default config folder and the config file in use, on resolved paths (L§6.4 step 3b); a view value above its range is read as 0 (L§6.4 step 1, L§6.7). (2) A G3 row with no numbers is 1 file and 0 lines only for a file that is binary by zygo's own test; a text file or a deleted file with such a row gives no count (L§6.2, L§6.4 step 10). (3) Constraint R-C8 of the workspace definition design means "no hook loads the workspace definition"; its tests run with the default limit (L§10). New T3 reasons: `the file is zygo's own data`, `git gives no line count for a text file`.
- 2026-11-30: after the second review of pull request #318 (author). The scan of an `Edit` is one pass on bytes with a deadline check at each 64 KiB, found or not (L§6.5). A target path with white space at an end, a `~` at its start, a final separator or a last component `.` is "not complete" (L§6.4 step 2). A folder of the path that is a link to nothing is refused (step 3). A `.git` entry at or above the target's folder makes the "outside" answer of G1 a failure, and the calls of the guard drop each `GIT_TRACE*` variable (L§6.2). The sentence about a new file that cannot be read moved from step 8 to step 12, where the code does the read.
- 2026-11-30: the operator's decision of the same day: a slash command resets the lead edit limit. New section L§6.11 and decision L-D14 (author's design; proposed, roadmap row P5-41).
- 2026-12-01: the author's decision in node LQ-1 of the phase 5 work graph (L§6.11). A path that is not a regular file, or a file above 64 KiB, at `lead-edit-base.json` is no base. Reason: a FIFO or a very large file at that path must not block or load the hook.
- 2026-12-01: node LQ-2 of the phase 5 work graph builds the slash command `/zygo:lead-edit reset` and the refusal of `zygo lead-edit` (L§6.11). Status line and heading of L§6.11: built. The author's details: the verb reads the `cwd` of the hook input; no absolute `cwd` gives `lead edit count not reset: the hook input has no cwd`; the count stops 500 ms before the end of the hook bound, and when that deadline passed after the count, the reply is `lead edit count not reset: timed out` and no file is written; a failed write gives `lead edit count not reset: <error>`.
- 2026-12-01: review round 1 of node LQ-2 (lead, D27). L§6.11 "Who can reset" no longer says that the model cannot start the reset: the model can forge the prompt hook input or write the base file from its shell, so the reset rule is not a safety barrier (L§1); a line in L§13 says the same. `/zygo:lead-edit -- reset` resets, because `--` is dropped for each verb.
- 2026-12-03: the operator's decision of the same day: zygo enforces the lead edit limit only during an execute run, from the start of the `execute-work` skill until `/clear` (new section L§6.12, author's design). `SessionStart` with `source` `compact` or `clear` resets the count. The lead edit sentence (L§6.8) states the run, and sends a refused repository file to `zygo-code`. T1 and T2 state that the count is of the whole checkout. The operator's addition: T1, T2 and T3 name `/zygo:lead-edit reset`; this replaces the L§6.11 sentence "no text tells the lead that a reset exists". The `role-guard` matcher adds `Skill` (L§6.1).
- 2026-12-03: review of the L§6.12 fix (operator's rule). Outside an execute run only a path that resolves into zygo's own data is refused; a link, a `..` path or an input that is not complete passes otherwise. That refusal text names no reset.
- 2026-12-03: the operator's decision of the same day: line 2 of the status line HUD shows only during an execute run (L§6.12 "Status line", status line design SL§6.2, SL§6.8). The status line hook reads the run record. The `zygo statusline` preview keeps line 2 as a sample.
- 2026-12-08: the operator's decision of the same day (phase 9, J13): during an execute run, a lead edit of a file under `docs/work/` or `docs/specs/` is permitted and is not counted. The list is a fixed constant of the guard (`PLANNING`, `crates/zygo-work/src/lead_edit.rs`), not a config setting. A path is under the list when its first two components below the checkout top are `docs` and `work` or `specs` and it has a component after them; `docs/workshop/x.md` is not. The test uses the same normalised target as the count (G1: the canonical `dir`, so a link or a `..` component cannot make a path exempt). L§5: the changed lines and the changed files of such a file are left out of the count (G3 and G4 rows), so they spend neither the line limit nor the file limit. L§6.4: after step 9, a target under the list is permitted (step 9a); steps 10 to 13 leave such files out of `files` and `lines`. A file elsewhere, such as `CLAUDE.md` or `docs/other.md`, is counted as before.
- 2026-12-08: review of J13 (phase 9). The plugin copy `plugins/zygo-work/src/lead.rs`, which the live `role-guard` hook runs, has the same `PLANNING`, `planning`, count filter and step 9a as `crates/zygo-work/src/lead_edit.rs`, so the start base (core count) and the plugin count agree. A planning target that exists must be a file with one hard link (unix, `nlink` 1); a target with more links is counted, because it is also another path. A target that is not there yet is exempt. The component has no link count (`probe.stat` gives none), so there the path alone decides. The lead edit sentence (L§6.8) adds: during an execute run, an edit of a file under `docs/work/` or `docs/specs/` is permitted and not counted.
- 2026-12-08: phase 10, K8: step 6 permits a `NotebookEdit` of a planning path (under `docs/work/` or `docs/specs/`, one hard link) before the refusal `this tool has no measure`, in both copies of `decide_in`; a notebook elsewhere, or under `docs/workshop/`, still gets T3. The component has no link count, so there the path alone decides.
- 2026-12-08: phase 10, K4: the component has the link count (`probe.link-count`, `zygo:host@1.2.0`, PH§6.4). The plugin `sole_link` reads it, so in the component too a planning path with more than one hard link is counted (L§6.4 step 9a), and a `NotebookEdit` of such a path gets T3 (step 6). A target that is not there yet, or a system with no link count, still gives the path alone. This replaces the sentences of the two entries above that say the component has no link count.
- 2026-12-08: phase 10, B2: the planning exemption (step 9a) reads the link count before the write, so a link made after that read is not seen. The post-tool step of the plugin hook `work` reads the count of the written planning path again; when it is above one, the run record gets `exempt_broken` and no planning path is exempt for the rest of the run (L§6.4, "The planning exemption and a late link"). The pre-hook alone cannot close the window; the bound is one unmeasured edit, counted at the next call.
- 2026-12-10: withdrawn by the operator: the lead edits freely at all times. Removed: the edit limit and its count, the keys `[limits] lead_edit_lines` and `lead_edit_files`, the config check `limits-lead-edit`, the verb `lead-edit` (reset), the hook `role-guard`, the guard `lead`, the client fact `lead_quick_edit`, conformance row A-15 and the OpenCode main-agent edit deny. Decisions of the withdrawal:
  - D1 (operator): the refusal of zygo's own data goes with the limit.
  - D2 (lead): the execute run stays (status line line 2, `zygo plan` rule 3, session text RUN_PLAN). The new core hook `execute-run` (matcher `Skill`, gate Need::Lead, module `statusline`, capability A-9) starts a run on a Skill call by the main loop.
  - D3 (lead): the capability clause of the session text says `mechanical` is the lead's and `implementation` is `zygo-code`; it names no edit limit.
  - D4 (lead): old `[limits] lead_edit_*` keys are ignored silently; no migration code.
