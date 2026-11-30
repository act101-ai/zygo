# zygo: lead quick edit — design

**Status:** proposed 2026-11-30; the rule is the operator's decision of 2026-11-30, the items marked **(author)** wait for the operator's approval
**Date:** 2026-11-30
**Release:** roadmap row P5-39 (`docs/roadmap/phase-5.md`, track L). The row goes to `main` when it is done and ships in a 0.4.x patch release **(operator)**.
**Base specs:** `docs/specs/2026-11-18-zygo-design.md` (`§n`; C6, §6.1, §6.4, §6.5, §8.3, §8.6, §8.7, §13.5). Also cited: `docs/specs/2026-11-25-client-model-design.md` (`K§n`), `docs/specs/2026-11-20-workspaces-design.md` (`AUn`). `L§n` is a section of this document.

Each decision has a mark. **(operator)**: the operator made the decision. **(author)**: the author made it; the operator can change it. Code references are `file:line` at commit `97164e56` (`main`, 2026-11-30).

---

## 1. Intent

The lead plans and dispatches `zygo-<role>` subagents. Today the lead guard refuses each file edit by the lead (§8.3). Each edit then needs a subagent with a new context, a brief and a report. Measured cost on 2026-11-30 **(operator)**: a change of one line in a docs file cost approximately 53,000 subagent tokens and 7 minutes; a correction of two lines cost approximately 71,000 tokens.

The decision **(operator)**: the guard permits a file edit by the lead while the lead's change that is not committed stays inside a small limit. Above the limit the guard refuses and names `zygo-code`.

## 2. Goals

1. The lead makes a small edit with the standard edit tools of the client.
2. zygo measures the limit on the working tree, not on each call. The lead cannot chain calls to go above the limit. A commit sets the count to zero.
3. One rule and one implementation for Claude Code and OpenCode.
4. The guard decides before the edit is applied, in a bounded time.

## 3. Non-goals

- No new MCP tool and no `zygo-edit` role **(operator)**. A role keeps the cost of the handoff. A model cannot reliably decide what a "coding task" is; a line count is mechanical.
- No path rule. The limit applies to all paths, code included **(operator)**.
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
- **Target**: the file that the call writes.
- **Line**: a run of bytes that ends with `\n`, or the last run of a file when it is not empty and has no `\n`. `""` has 0 lines; `"a"`, `"a\n"` have 1; `"a\nb"` has 2.
- **Count**: a pair, changed lines and changed files, of one repository checkout against its `HEAD` (L§6.2).
- **Limit**: the pair `lead_edit_lines`, `lead_edit_files` (L§6.7).
- **Measured tools**: `Edit` and `Write`. **Tools with no measure**: `NotebookEdit`, `patch`, `multiedit`, `apply_patch` (names compared without case, as today, `crates/zygo-hooks/src/role_guard.rs:17`).

## 6. Decided approach

### 6.1 Where the rule runs

The rule is in the hook `role-guard` (`guard_in`, `crates/zygo-hooks/src/role_guard.rs:16-28`). The hook gives no output (the call passes to the client's own permission rule) when one of these is true:

1. The tool is not a measured tool and not a tool with no measure.
2. The input has an `agent_id` key: the call is in a subagent (§8.3). Subagents keep today's behaviour: the `writes` flag of the role and nothing else.
3. The session view is readable and its `effective_role` is not its `main_role` (a direct model id, or a different role picked at launch).

In each other case the call is a lead call. With no session directory or no readable view, the call is a lead call and the limit is the built-in default.

The rule is the same in a plain `zygo claude` or `zygo opencode` session, in a workspace member pane, in passthrough and with a team server (the hook is local). Two leads that work in one checkout share one count, because the count is the state of the checkout.

The `writes = false` of the `lead` role (`crates/zygo-config/data/roles.toml:7`) does not change. It applies only when `lead` is not `main_role` and is thus a subagent (`crates/zygo-launch/src/client/opencode/mod.rs:83-89`). The rule applies to the role that is `main_role`, whatever its name.

### 6.2 The count

The repository is found from the target, not from the launch directory. `dir` is the nearest ancestor directory of the target that exists, made canonical. The guard makes these calls in this order, each through the pinned runner with the one deadline of L§6.5:

| # | Call | Use |
|---|---|---|
| G1 | `git -C <dir> rev-parse --path-format=absolute --show-toplevel` | `top`, made canonical. `rel` is the target path below `top`. |
| G2 | `git -C <top> check-ignore -q -- <rel>` | exit 0: git ignores the target. Exit 1: it does not. |
| G3 | `git -C <top> diff HEAD --numstat -z --no-renames --no-ext-diff --no-textconv --ignore-submodules=all` | one row for each tracked file that differs from `HEAD`, staged or not staged. |
| G4 | `git -C <top> ls-files --others --exclude-standard -z` | the files that are not tracked and not ignored. |

Rules of the count:

- **Tracked file.** Each G3 row is one file. Its lines are added plus removed. A deleted file is one file, and each of its lines is a removed line.
- **Rename.** `--no-renames`: a rename is one deleted file and one new file, with all the lines of each. The result is the same for `git mv` and for `mv`.
- **Binary file.** A G3 row `-\t-` is one file and 0 lines. A file with a NUL byte in its first 8000 bytes is binary.
- **New file.** Each G4 entry that does not end in `/` is one file. Its lines are all the lines of its content. The guard reads at most 8 MiB of each such file.
- **Nested repository.** A G4 entry that ends in `/` is a different repository and is not counted.
- **Submodule.** A changed submodule pointer is not counted. A target in a submodule is measured in the submodule, because G1 gives its top.
- **Ignored file.** A file that `.gitignore` matches is not counted. An edit to such a target is refused (L§6.4), because no later count can see it.
- **"Since the last commit"** is "against `HEAD` of the checkout that holds the target". A worktree has its own `HEAD` and its own count. The branch makes no difference: the rule is the same on the default branch and with a detached `HEAD`. A change that a subagent or the user left in that checkout is part of the count.

### 6.3 The edit call

The guard computes the size of the call from the tool input and the present file. It does not apply the call. `C` is the content of the target now (empty when the file does not exist). `W` is the content after the call.

- **`Write`**: `W` is `tool_input.content`.
- **`Edit`**: the keys are `file_path`, `old_string` or `oldString`, `new_string`, `replace_all` or `replaceAll` (OpenCode's `filePath` and `newString` are already mapped, `crates/zygo-core/src/client/opencode.rs:245`). When `old_string` is not empty and is in `C`: `W` is `C` with the first occurrence replaced, or each occurrence when `replace_all` is true.
- **`Edit`, text not found** (or `old_string` empty): the client can refuse the call or apply it by a rule of its own. Without `replace_all`, the size is `lines(old_string) + lines(new_string)` and the call counts as a change. With `replace_all`, there is no size (L§6.4).
- A relative `file_path` is joined to the `cwd` of the hook input (Claude Code sends it; the OpenCode plugin adds it, `crates/zygo-launch/src/client/opencode/opencode-plugin.js:30`).

The size of the call is `D = changed_lines(C, W)`, a function of zygo with no git call:

- Lines are compared as bytes, with the line end.
- `changed_lines = lines(C) + lines(W) - 2 × LCS`, where LCS is the length of the longest common subsequence of the two line lists. The function first removes the common lines at the start and at the end. When the product of the two remaining line numbers is more than 16,000,000, the result is the sum of the two remaining line numbers.
- When `C` or `W` is binary, the result is 0.

The total that the guard compares with the limit:

- `lines = lines of the count + D`.
- `files = files of the count`, plus 1 when the target is not in the count and the call changes it (`W` is not `C`, or the file does not exist).

`D` is added to the count of the present state. Thus the total can be higher than the count that git gives after the edit, when the call changes lines that the lead changed before. It is never lower for the same line-diff. The next call measures the state again, so the difference does not grow.

### 6.4 Decision

The guard does these steps in order. Each refusal first appends the `guard` line of today (`Guard::Lead`, level `enforce`, `crates/zygo-hooks/src/role_guard.rs:22-25`). A permit writes nothing and gives no output.

1. `lead_edit_lines` or `lead_edit_files` is 0: refuse with T0. No git call.
2. A tool with no measure: refuse with T3, reason `this tool has no measure`.
3. No `file_path` string, or `Write` without a `content` string, or `Edit` without `old_string` and `new_string` strings, or a relative path with no `cwd`: T3, `the tool input is not complete`.
4. The target is a symbolic link: T3, `the file is a symbolic link`. The target exists and is not a regular file, cannot be read, or is larger than 8 MiB; or `W` is larger than 8 MiB: T3, `the file cannot be read`.
5. `Edit` with `replace_all` whose text is not in `C`: T3, `the edit cannot be computed`.
6. G1 says "not a repository", or the target is not below `top`: T3, `the file is not in a git work tree`.
7. G2 exit 0: T3, `git ignores the file`.
8. A git call that does not run, fails or passes the deadline: T3, `git <call>: <why>`. `<call>` is `rev-parse`, `check-ignore`, `diff` or `ls-files`. `<why>` is the text of `RunError::reason` (`crates/zygo-work/src/repo.rs:35-43`): `tool not found`, `timed out`, `failed`. A repository with no commit gives `git diff: failed`.
9. `files` is more than `lead_edit_files`: refuse with T2. The guard does not read the files of G4 for this result.
10. `lines` is more than `lead_edit_lines`: refuse with T1.
11. Else: permit.

**Fail closed (author).** Each case without a count is a refusal, which is today's behaviour: the cost is one handoff. A permit without a count would remove the limit when git is slow or absent. Two cases stay open, as today: an error of the hook itself (C6: no output, so the edit passes) and a failed write of the `guard` line (`lead_log_write_error_prints_no_deny`).

### 6.5 Time bound

One deadline for the four git calls and the file reads: 5 s from the start of `guard_in` **(author)**. The existing bound for the git calls of one operation is 2 s (`BOUND`, `crates/zygo-work/src/repo.rs:14`). The guard gets a longer bound for three reasons: a 2 s bound gave `git ls-tree: timed out` on Windows CI on 2026-11-30 (reported; that text and bound are at `crates/zygo-config/src/repo_def/read.rs:345` and `:11`); the guard runs only on an edit call of the lead; a timeout costs a handoff. 5 s is below the 10 s of the OpenCode plugin (`opencode-plugin.js:13-16`).

Before each git call the guard checks the deadline. A passed deadline gives `timed out` and starts no git process. At the deadline the runner stops the child (`run_bounded_err`, `repo.rs:53`).

### 6.6 Refusal texts

`{l}`, `{f}` are the totals of L§6.3; `{L}`, `{F}` are the limit. `TAIL` is the second sentence of today's text (`role_guard.rs:9`).

- `TAIL`: `Delegate this change to the zygo-code subagent with the files, the change and how to check it.`
- **T0** (today's text, not changed): `zygo: the lead does not edit files. ` + `TAIL`
- **T1**: `zygo: this edit is above the lead edit limit: the change that is not committed would be {l} changed lines (limit {L}). ` + `TAIL`
- **T2**: `zygo: this edit is above the lead edit limit: the change that is not committed would be in {f} files (limit {F}). ` + `TAIL`
- **T3**: `zygo: the lead edit limit cannot be measured ({reason}). ` + `TAIL`

No text tells the lead to commit. The lead prompt says that the count is the change that is not committed (L§6.8).

### 6.7 Config

Two keys in `[limits]` (`LimitsConfig`, `crates/zygo-config/src/schema.rs:602`):

```toml
[limits]
lead_edit_lines = 40   # 0-1000
lead_edit_files = 5    # 0-50
```

- Type `u32`. Defaults 40 and 5 **(operator)**. A value out of range is a config error of `check.rs`, as `limits.max_members` (`crates/zygo-config/src/check.rs:176`): `must be 0-1000`, `must be 0-50`.
- `0` is a limit of zero: each lead edit is refused with T0, and OpenCode gets the `permission.edit = "deny"` of today (L§6.9). It is today's behaviour.
- **Layers (author).** The built-in, team and user layers set the keys as any other key (§6.1). The repository file `.zygo.toml` can lower a key and cannot raise it: a value that is higher than the value of the layers below is removed at load with one stderr line, `.zygo.toml: limits.lead_edit_lines ignored; the repository file can only lower it` (the same for `lead_edit_files`). The filter is at the place of the `max_members` filter (`crates/zygo-config/src/layers.rs:528-532`, `crates/zygo-config/src/repo_file.rs:360-362`). Reason: zygo reads `.zygo.toml` with no approval, and a cloned repository must not loosen a guard on the user's machine. A profile cannot set the keys (`ProfileConfig`, `schema.rs:383`). There is no launch flag and no session override.
- The launcher writes the two merged values to the session view (`SessionView`, `crates/zygo-core/src/session_view.rs:7`; written at `crates/zygo-launch/src/launcher.rs:684-705`) as `lead_edit_lines` and `lead_edit_files`, each with a serde default equal to the built-in default. The hook reads the view. It does not load the config.

### 6.8 Session text

**Lead prompt** (`roles.toml:6`, §6.5). The sentence `You do not edit files; zygo refuses the edit.` is replaced. The new prompt:

> You are the lead of this session: the elephant of the elephant-goldfish model. You hold the context and the judgment; every task runs in a goldfish, an `zygo-<role>` subagent with a fresh context, on the cheapest role that does it well. Plan the work, write each subagent's brief (the files, the change, how to check it), dispatch it, and check what it returns against its brief. You make a small edit yourself: zygo permits a file edit while the change that is not committed stays inside the lead edit limit, and refuses it above the limit; `zygo-code` then makes the change. Read directly the lines that you edit, or one file that you must see as it is; use `zygo-read` for a summary, an extraction or a question across files, not to pass a file back. Running a check to confirm a subagent's report is yours.

**`read` role** (`roles.toml:41-42`, §6.4, §6.5). Description: `Does read-only work: a summary, an extraction or a question across files.` Prompt: `You do read-only work: find, trace, summarize, classify, extract, reformat. Answer with what you found and where; do not change files.`

**Legend** (`capabilities`, `crates/zygo-hooks/src/session_text.rs:117-119`, §8.6 item 6). When `code` is enabled, the view's `effective_role` is its `main_role` and the two limits are not 0, the clause is:

`` `mechanical` inside the lead edit limit (changed lines {L}, files {F}, not committed) is yours and above it is `zygo-code`; `implementation` is `zygo-code` ``

In each other case the clause is today's: `` `mechanical` and `implementation` are `zygo-code` ``. The `lookup` clause does not change.

### 6.9 OpenCode

Today the client refuses the lead's edit before zygo sees the call: the launcher writes `permission.edit = "deny"` for the agent of `main_role` (`crates/zygo-launch/src/client/opencode/mod.rs:78-79`, `:166-167`), and the plugin runs only `guard` (`opencode-plugin.js:180`). An OpenCode hook input has no `agent_id` key. On OpenCode 1.x **(author)**:

1. **Launch.** When the two limits are not 0, `agent_names` does not put the agent of `main_role` in `edit_deny`. zygo writes no `permission` key for that agent, so the user's own OpenCode permission applies (`allow` by default; an `ask` of the user stays). zygo does not write `allow`, because that would replace the user's `ask`. Roles with `writes = false` keep their `deny`.
2. **Who is the lead.** A session is a subagent session when the plugin saw a `session.*` event whose `info.parentID` is not null (the `kind` map, `opencode-plugin.js:132-134`). Each other session is the lead's, a session of unknown kind included (the rule of AU27, `opencode-plugin.js:176`). The plugin fills `kind` for each session, not only for a workspace member; the other parts of `step` stay member-only (`opencode-plugin.js:160`).
3. **Hook.** In `tool.execute.before`, before the `guard` call: when `input.tool` is `edit`, `write`, `patch`, `multiedit` or `apply_patch` and the session is not a known child, the plugin runs `role-guard` with `{ input, output }` and throws the reason of a `deny`. A thrown text reaches the model as the tool error (`fixtures/opencode/live/oc-throw.json`). An empty answer (zygo failed or passed the 10 s) permits, as a failed hook does on Claude Code (C6).
4. **Rust side.** `normalize` gives `Edit` and `Write` with `file_path` and `new_string` (`crates/zygo-core/src/client/opencode.rs:230-252`); the fixtures are `fixtures/opencode/live/tool.execute.before-edit.json` and `-write.json`. The other three tools are tools with no measure. The hook is the one of L§6.1; rule 3 of L§6.1 makes it permit when the session is not on `main_role`.
5. **Fallback.** If premise LQ1 or LQ2 (L§12) fails on the pinned version, OpenCode keeps `permission.edit = "deny"` for the lead, items 1 to 3 are not built, and criterion A-15.3 is `not-met` for OpenCode with that reason.

P5-35 (the V2 plugin) must carry items 2 and 3 into its `execute.before` hook with the same tool list and the same `role-guard` call.

### 6.10 Not enforced

- **Shell edits.** `Bash` is not in the `role-guard` matcher (`crates/zygo-launch/src/client/claude_code/mod.rs:509`). The guard does not see `sed -i`, a heredoc or `git apply`, and does not refuse them (the known limit of §8.3). The count is the state of the checkout, so the next lead call with an edit tool counts what the shell command changed. A lead that edits only with shell commands is never refused.
- **MCP tools that write** (a refactoring tool of a plugin): the same.
- **Commits.** A lead that commits often keeps its count low. This is accepted **(operator)**: each commit is in the history with its `Zygo-Session` trailer, and a reviewer sees it.
- **Ignored files and files outside a repository** are refused, not measured.

## 7. Decisions

| Id | Decision | Mark | Reason | Alternatives rejected |
|---|---|---|---|---|
| L-D0 | The guard permits a lead edit inside a limit measured on the change that is not committed; above it, it refuses and names `zygo-code`. Defaults 40 lines, 5 files. All paths. Standard edit tools, the existing guard, both clients | operator | the cost measured on 2026-11-30 | an MCP tool; a `zygo-edit` role; a path rule; a limit for each call |
| L-D1 | The count is `git diff HEAD --numstat` plus the files that are not tracked and not ignored, in the checkout that holds the target (L§6.2) | author | staged and unstaged changes are one count; a new file made by `Write` must count; the target can be outside the launch directory | the launch directory's repository (wrong count for a target in a different worktree); `git status` (no line numbers) |
| L-D2 | A rename is a deletion plus a new file; a binary file is 1 file and 0 lines; submodule pointers and ignored files are not counted | author | one result for `mv` and `git mv`; git gives no lines for a binary file | rename detection (`mv` and `git mv` then differ) |
| L-D3 | Total = present count + `changed_lines(C, W)`, computed by zygo with no git call (L§6.3) | author | no new dependency, no temporary file, no `HEAD` blob read, no line-end filter problem (`C` and `W` are both working-tree text); the difference is on the safe side and does not grow | an exact total from the `HEAD` blob (a smudge filter can start a program; CRLF conversion); `git diff --no-index` with a temporary file (one more process, config-dependent conversion) |
| L-D4 | Each case without a count is a refusal (L§6.4) | author | it is today's behaviour; a permit would remove the limit when git is slow | permit; a per-call limit outside a repository (calls can be chained) |
| L-D5 | `NotebookEdit`, `patch`, `multiedit`, `apply_patch` are refused for the lead | author | zygo would have to copy each tool's own rule to compute `W` | an estimate from the input size |
| L-D6 | One 5 s deadline; a deadline check before each git call (L§6.5) | author | Windows evidence; the call is rare; a timeout costs a handoff | the 2 s `BOUND`; no bound |
| L-D7 | Keys `limits.lead_edit_lines` (0-1000) and `limits.lead_edit_files` (0-50); `0` refuses each edit; `.zygo.toml` can only lower them (L§6.7) | author | `.zygo.toml` is read with no approval; a team can still close the quick edit for a repository | `.zygo.toml` cannot set them (no repository can tighten); the lower value of all layers (the user could not raise the default) |
| L-D8 | The hook reads the limit from the session view | author | hooks read launch values from the view today (`trim_threshold_bytes`); no config load on each edit | a config load in the hook |
| L-D9 | Two over-limit texts; the file check is first and does not read new files (L§6.4, L§6.6) | author | bounds the reads to `lead_edit_files` files of 8 MiB | one text with both numbers (needs each new file read) |
| L-D10 | The legend states the limit numbers; the lead prompt does not (L§6.8) | author | the prompt is fixed data; the legend is built from the view | numbers in the prompt (wrong after a config change) |
| L-D11 | `writes = false` of `lead` stays; `zygo-read` loses "mechanical" | author | the flag applies only to `lead` as a subagent; `mechanical` is now the lead's or `zygo-code`'s | `writes = true` (a `zygo-lead` subagent would get edit tools) |
| L-D12 | OpenCode 1.x: no `permission.edit` key for the lead; the plugin runs `role-guard` for the edit tools of each session that is not a known child; fallback to today's `deny` (L§6.9) | author | zygo must see the call to count; parentage is the existing main-loop test of the plugin | `permission.edit = "allow"` (replaces a user's `ask`); the model id of the session (an agent with no model takes the lead's model; the title request uses a different model in the lead's session) |
| L-D13 | Shell edits are not refused and are counted by the next edit-tool call | author | the count is a state; a `Bash` matcher would put git calls on each shell command | parse shell commands for writes |

## 8. Alternatives rejected

See the last column of L§7. Two more:

- **Count only the lead's own edits** (a ledger of permitted calls in the session directory). Rejected: it is a per-call measure, a commit could not reset it without a hook on git, and a shell edit would be outside it.
- **Refuse on the default branch.** Rejected: the lead can commit on any branch with `Bash` today; a branch rule belongs to the repository's protection, not to this guard.

## 9. Implementation outline

Test-first, in this order. Each step names its check.

1. `crates/zygo-work/src/lead_edit.rs` (new; `pub mod` in `lib.rs`): `lines`, `changed_lines`, the count (G1 to G4 through `git_cmd` and `run_bounded_out`, `repo.rs:446`, `:240`, because G2 needs the exit status and G3, G4 give bytes, which `git_run` does not return, `repo.rs:456-465`), the decision of L§6.4 as a function of (tool name, tool input, `cwd`, limit, deadline) that returns permit, over-lines, over-files or no-count with its reason. Check: `cargo test -p zygo-work --test lead_edit`.
2. `crates/zygo-config`: the two keys in `LimitsConfig`, the range check in `check.rs`, the lower-only filter in `layers.rs` and `repo_file.rs`. Check: `cargo test -p zygo-config`.
3. `crates/zygo-core/src/session_view.rs` and `crates/zygo-launch/src/launcher.rs`: the two view fields. Check: `cargo test -p zygo-core -p zygo-launch`.
4. `crates/zygo-hooks/src/role_guard.rs`: L§6.1, L§6.4, L§6.6. Check: `cargo test -p zygo-hooks --test lead_edit --test hooks_basic --test hook_render_sites`.
5. `crates/zygo-config/data/roles.toml`, `crates/zygo-hooks/src/session_text.rs`, and §6.4, §6.5 of the base spec in the same commit (`prompts_equal_spec_6_5_verbatim`, `crates/zygo-config/tests/builtin.rs:137`). Check: `cargo test -p zygo-config --test builtin`, `cargo test -p zygo-hooks --test session_text`.
6. Premises LQ1 to LQ3 (L§12), then `crates/zygo-launch/src/client/opencode/mod.rs` and `opencode-plugin.js` (L§6.9), or the fallback. Check: `cargo test -p zygo-launch --test opencode`.
7. `crates/zygo/tests/guard_hook.rs`: the end-to-end tests of L§10.4. Docs of L§11. Check: `cargo test --workspace --locked --no-fail-fast`, `sh scripts/check-premises.sh`, `sh scripts/check-conformance.sh`.

## 10. Tests

Each git test makes a repository in a temporary directory with a pinned identity and one commit. Tests of L§10.1 and L§10.2 give the deadline as an argument (one hour, or a passed one), so no test waits on the 5 s bound.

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
| `count_passed_deadline_is_timed_out` | a passed deadline gives `git rev-parse: timed out` and starts no process |
| `count_no_commit_is_diff_failed` | a repository with no commit gives `git diff: failed` |

### 10.2 `crates/zygo-hooks/tests/lead_edit.rs` (decision; view with limits 40 and 5 unless stated)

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
| `no_count_cases_refuse_with_reason` | one case each: outside a repository, ignored target, symbolic link, incomplete input, `NotebookEdit`, `apply_patch`; each gives T3 with its reason of L§6.4 |
| `zero_limit_refuses_with_todays_text` | `lead_edit_lines = 0`, then `lead_edit_files = 0`: T0, and no git process (a `PATH` with no git) |
| `view_limits_override_the_default` | a view with 2 and 1: a 3-line write gives T1 with `limit 2` |
| `subagent_and_other_tools_get_no_output` | an input with `agent_id` (also `null`), `Bash`, `Read`: no output, no log line |
| `other_effective_role_gets_no_output` | a view whose `effective_role` is `code`, or none: no output |
| `refusal_appends_one_guard_line_permit_none` | T1, T2, T3 each append one `lead`/`enforce` line to `main`; a permit appends none |
| `opencode_input_is_measured` | `fixtures/opencode/live/tool.execute.before-edit.json` and `-write.json`, with the path set to the test repository, parsed as OpenCode: permit inside the limit, T1 above; the refusal is in the client's shape |

Changed tests: `lead_main_edit_write_notebook_denied` and the `lead_log_*` tests of `crates/zygo-hooks/tests/hooks_basic.rs`, and `role_guard_deny_bytes` of `hook_render_sites.rs`, use a view with a limit of 0 (T0 bytes do not change) or expect T3 `the file is not in a git work tree` for the fixture path `/repo/new-main.txt`.

### 10.3 Config, session text, launch

| Test (file) | Asserts |
|---|---|
| `lead_edit_defaults_and_range` (`crates/zygo-config/tests/config_layers.rs`) | defaults 40 and 5; 1001 and 51 are config errors; user config replaces the default up and down |
| `repo_file_lowers_but_does_not_raise_lead_edit` (same) | `.zygo.toml` 10 gives 10; 400 gives the lower layers' value and the one stderr line; a bad higher value does not make the file invalid |
| `view_carries_lead_edit_limits` (`crates/zygo-launch/tests/launcher.rs`) | the view holds the merged values; a `view.json` without the fields reads 40 and 5 |
| `legend_states_the_lead_edit_limit` (`crates/zygo-hooks/tests/session_text.rs`) | the new clause with the view's numbers; today's clause when a limit is 0, when `effective_role` is not `main_role`, and no clause when `code` is disabled |
| `prompts_equal_spec_6_5_verbatim` (exists) | the new `lead` and `read` prompts are in §6.5 |
| `lead_guard_and_default_agent_follow_main_role` (`crates/zygo-launch/tests/opencode.rs:546`, changed) | no `permission` key for the main agent when the limits are not 0; `deny` when one is 0; `writes = false` roles keep `deny` |
| `plugin_runs_role_guard_for_the_lead_edit_tools` (same, under node as `plugin_behaves_under_node`, `:911`) | `edit`, `write`, `patch`, `multiedit`, `apply_patch` of a session that is not a known child run `role-guard` before `guard`, with no `ZYGO_WORKSPACE`; a known child and `bash` do not; a `deny` throws its reason; an empty answer does not throw |
| `role_guard_follows_the_effective_role` (`crates/zygo-launch/tests/claude_code.rs:422`) | not changed: the matcher and the registration stay |

### 10.4 `crates/zygo/tests/guard_hook.rs` (the binary)

| Test | Asserts |
|---|---|
| `role_guard_permits_a_small_edit_and_refuses_a_large_one` | `zygo hook role-guard` with the real 5 s bound, for `--agent claude-code` and `--agent opencode`: exit 0 and empty stdout inside the limit; exit 0 and the T1 deny in the client's shape above it |

## 11. Docs that change (in the build pull request)

- Base spec: G3 (§2) and the "Lead / elephant" and "Capability word" rows of §5; §6.1 layer 4 (the lower-only rule); §6.4 (`read` description; the comment on `writes`); §6.5 (`lead`, `read`); §8.3 (the rule, the texts, the OpenCode line, the known limit); §8.6 item 6; §8.7 (agents, plugin); §9; §13.5 (`[limits]`); §20 #3; one change-log row for each.
- `docs/conformance/capabilities.toml`: A-15 `standard` and A-15.1 become "a file edit of the main loop above the lead edit limit is refused"; new A-15.3 "a file edit of the main loop inside the limit passes, and zygo measures it before the edit". `docs/conformance/claude-code.toml` and `opencode.toml`: evidence of A-15.1 and A-15.3 from the tests of L§10; `docs/conformance.md` and `.json` generated again.
- `docs/premises.md`: rows LQ1 to LQ3.
- `README.md`, `CLAUDE.md`, `docs/passthrough.md`: no change; none states the old rule (`docs/passthrough.md:31` is about the `/model` switch and stays true).

## 12. Premises not confirmed

Each is verified on the pinned OpenCode (`docs/premises.md`) before step 6 of L§9. A failed LQ1 or LQ2 selects the fallback of L§6.9 item 5.

| Id | Premise |
|---|---|
| LQ1 | With no `permission.edit` key for the main agent, an `edit` and a `write` of the main agent call `tool.execute.before` with the shapes of the fixtures, and a throw there stops the edit. |
| LQ2 | In a session that is not a workspace member, the `session.created` event of a subagent session, with `info.parentID`, reaches the plugin before the first `tool.execute.before` of that session. |
| LQ3 | The names of the tools that `permission.edit` covers on the pinned version. A name that is not in the list of L§6.9 item 3 is added to the list and to the tools with no measure. |

## 13. Risks

- **A lead that commits to reset the count.** Accepted (L§6.10).
- **A subagent or the user leaves a change in the lead's checkout.** It counts, and the lead can be refused for a change that is not its own. The text T1 or T2 gives the total, and the lead delegates or the change is committed.
- **OpenCode after a restart.** A subagent session that the plugin did not see as a child (a session resumed in a new OpenCode process) counts as the lead's, and its edits get the lead's limit. The result is a refusal, not a free edit.
- **OpenCode with no plugin.** If the plugin does not load, the lead's edits are not limited on OpenCode. Today's `deny` does not have this risk. A limit of 0 keeps today's `deny`.
- **Latency.** Four git processes on each lead edit. In a large repository with many files that are not tracked, G4 can pass the bound; the result is a refusal with `git ls-files: timed out`.
- **The count of zygo and of git can differ** by the rule of L§6.3. The refusal text gives zygo's number.

## Change log

- 2026-11-30: first version (author), from the operator's decision of 2026-11-30.
