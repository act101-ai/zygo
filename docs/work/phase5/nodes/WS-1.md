# WS-1 — Pane line: `zygo ws run` says that the pane is now a shell of a workspace

**Spec:** docs/specs/2026-12-01-workspace-slice-design.md WS§6.1, WS§6.5 (hostile input 5), WS§9 (rows 1 and 3), WS§10 (second item), WS§12 (row "W§8.2 step 8, AU15, AU17"), WS-G1, WS-D1, WS-D2; acceptance items 1, 2, 3, 4, 17; roadmap row P5-42
**Files:** `crates/zygo/src/cmd/ws.rs`, `crates/zygo/src/cmd/member.rs`, `crates/zygo/tests/workspace_run.rs`, `crates/zygo/tests/workspace_member.rs`, `docs/specs/2026-11-20-workspaces-design.md`
**Consumes:** —
**Produces:** —
**Acceptance:** `cargo test -p zygo --locked` → zero failures in the crate; at least 4 tests named `pane_line_…` run (0 tests is a fail) and all pass: one or more for each of the items 1, 2, 3 and 4 of WS§13; the target `workspace_run` is in the same run and has zero failures with `au59_a_settings_argument_keeps_membership` changed as WS§9 row 3 says
**Premises:** —

## Test logic edits

- literals crates/zygo/src/cmd/member.rs: +"a\nb\u{1b}[2J" x1, +"app" x7, +"claude-code" x4, +"my-repo" x1, +"opencode" x3, +"zygo-app" x8, +"zygo-my-repo" x1, +"zygo: claude ended; this pane is now a shell in workspace a\\nb\\u{1b}[2J (tmux session zygo-app); tmux commands here go to that server" x1, +"zygo: claude ended; this pane is now a shell in workspace app (tmux session zygo-app); tmux commands here go to that server" x1, +"zygo: opencode ended; this pane is now a shell in workspace my-repo (tmux session zygo-my-repo); tmux commands here go to that server" x1 — the five new unit tests `pane_line_…` of `member::pane_line` (WS§13 items 1 to 4); no existing test changes
- literals crates/zygo/tests/workspace_member.rs: +"ZYGO_PANE" x1, +"ZYGO_WORKSPACE" x1, +"hand start" x1, +"o" x1, +"opencode" x2, +"this pane is now a shell" x1, +"timing: tmux e2e: 2 s tmux calls, 2 s launcher probes and lock waits" x1, +"{}" x2, +0 x1 — the new test `pane_line_is_not_printed_for_a_hand_start` (WS§13 item 4); no existing test changes
- literals crates/zygo/tests/workspace_run.rs: +"1" x1, +"3" x1, +"PATH" x1, +"ZYGO_STUB_CONTROL" x1, +"ZYGO_STUB_EXIT" x2, +"a" x3, +"abc" x1, +"argv.json" x1, +"claude" x4, +"claude-code" x3, +"cwd" x1, +"empty-path" x1, +"env.json" x1, +"exited" x1, +"failed" x1, +"o" x2, +"opencode" x4, +"this pane is now a shell" x1, +"timing: the agent launch has 2 s launcher probes" x3, +"ws run" x1, +"zygo: claude exited 3; agent session {id} is kept by the agent; to resume it: env -u CLAUDE_CONFIG_DIR zygo claude -- --resume='{id}'\n" x1, +"zygo: no workspace with id {WS_ID}\n" x1, +"zygo: pane {KEY} has no member record; started a shell\n" x1, +"zygo: resume of claude session abc failed (exit 1); try: env -u CLAUDE_CONFIG_DIR zygo claude -- --resume='abc'\n" x1, +"zygo: the claude launch failed before the agent started (exit 13)\n" x1, +"zygo: your --settings is merged into zygo's settings file; zygo's attribution keys and hooks stay in force\n" x1, +"zygo: {kind} ended; this pane is now a shell in workspace app (tmux session zygo-app); tmux commands here go to that server\n" x1, +"{au73}{}" x1, +"{err}" x2, +"{failed}{}" x1, +"{merge}{}" x1, +"{}" x10, +0 x4, +1 x1, -"workspace" x1 — the four new tests `pane_line_…` and their two helpers (WS§13 items 1 to 3); the one changed existing test is `au59_a_settings_argument_keeps_membership`, which compares its stderr with the merge line of `--settings` and the pane line in place of "no `workspace` word" (WS§9 row 3)

## Plan

Parent: 59b99282c20ec6d2ab457857c8e75733660d433f

### What the node builds

`zygo ws run` is the program of one pane of a workspace (`run_cmd`, `crates/zygo/src/cmd/ws.rs:308`). It runs the agent in process and then replaces itself with a shell (`exec_shell`, `ws.rs:517`). After this node it prints one line to stderr, the **pane line**, directly before that shell, for each agent that was spawned:

```
zygo: <kind> ended; this pane is now a shell in workspace <name> (tmux session <session>); tmux commands here go to that server
```

- `<kind>`: `member::verb(rec.launch.kind)`, which gives `claude` or `opencode`.
- `<name>`: `ws.name` through `zygo_core::esc`. `<session>`: `ws.tmux_session`, as it is. Both are from the `ws` that `run_cmd` read at step 1.
- Printed with `print_err`, after the exit lines of the member wrapper.
- Printed for `Exit::Ended` and `Exit::Resumable { .. }`. Not printed for `Exit::NotStarted`, for a `--shell` pane, for each path of `run_cmd` that reaches the shell with no launch, and for a hand start.
- One pure function, `member::pane_line`, decides this from the `hand` field of the `MemberCtx` and the exit class. `launch_hand` does not call it and does not call `run_cmd`.

### Consumes and Produces

The contract has no Consumes and no Produces (`—`). The live symbols that the plan uses, as they are in the code now:

- `crates/zygo/src/cmd/member.rs:93` `pub fn run_wrapped(adapter: &dyn AgentAdapter, mut opts: LaunchOpts, m: &MemberCtx) -> LaunchOutcome`
- `member.rs:436` `pub(crate) enum Exit { Resumable { failed_fast: bool }, Ended, NotStarted }`
- `member.rs:448` `pub(crate) fn classify(o: &LaunchOutcome, resumed: bool) -> Exit` (called one time, at `member.rs:141`)
- `member.rs:579` `pub(crate) fn verb(kind: Agent) -> &'static str`
- `member.rs:673` `pub(crate) fn exit_lines(rec: &MemberRecord, o: &LaunchOutcome, exit: Exit, resumed: Option<&str>, kept: Option<&str>, config_dir: Option<&Path>) -> Vec<String>` (no change)
- `ws.rs:422` `fn launch_member(paths: &Paths, store: Store, ws_id: &str, pane: &str, rec: &MemberRecord, env: &[(OsString, OsString)], cwd: &Path, zygo: &Path)` (returns nothing today)
- `crates/zygo/src/cmd/mod.rs:68` `pub fn print_err(text: &str)`
- `crates/zygo-core/src/text.rs:4` `pub fn esc(s: &str) -> String`
- `crates/zygo-workspace/src/state.rs:30,35` `Workspace.name: String`, `Workspace.tmux_session: String`

New symbols of this node (inside the crate only): `member::pane_line`, `member::run_classified`; `launch_member` gets the parameter `ws: &Workspace` and returns `Option<String>`. Also used: `member.rs:60` `pub struct HandJoin { pub own_session: Option<String>, pub name: Option<String>, pub marker: Option<String> }` and `member.rs:52` `MemberCtx.hand: Option<HandJoin>`.

### Facts that decide the tests

- Each test of `workspace_run.rs` and `workspace_member.rs` that starts an agent has `#[ignore = "timing: …"]` (the launcher has 2 s probes; project rule on wall-clock time). `cargo test -p zygo --locked` does not run them. So the tests that the Acceptance command runs are unit tests of `member::pane_line`, which is the one function that decides if a line is printed (items 1 to 4, the hand start included), and one test of `ws run` that starts no agent. The tests that start an agent get the same `#[ignore]` text as the tests next to them, and one local step runs them.
- A state file is refused when `name` is not `^[a-z0-9-]{1,32}$` (`crates/zygo-workspace/src/identity.rs:74`, `state.rs:512`). A name with a control character cannot come to `run_cmd` from a state file. The escape is tested on `pane_line` directly.
- `Harness::seed` writes the workspace name `app` and the tmux session `zygo-app` (`crates/zygo/tests/common/workspace.rs`). The test constants `KEY` and `WS_ID` exist in both test files.
- No new test has a sleep, an elapsed assert or a deadline of its own. The new unit tests start no process.
- A hand start becomes a member only after tmux calls on the server of `$TMUX` (`hand_start`, `member.rs:953`). Each hand start test of `workspace_member.rs` uses the private tmux server of `Harness::new()` and has `#[ignore]`. The test of WS§13 item 4 does the same; it is not a CI test (WS-C4 is about CI tests). No test of the node uses a systemd user manager. The tests of `ws run` use `Harness::no_tmux()`, whose `tmux` is a script that fails each call.

### Steps

**A. The line text (`member.rs`)**

- [x] 1. In `crates/zygo/src/cmd/member.rs`, in `mod tests`, add these five tests after `exit_lines_are_the_spec_texts`:

```rust
#[test]
fn pane_line_names_the_kind_the_workspace_and_the_session() {
    // WS§13 item 1
    assert_eq!(
        pane_line("claude-code".parse::<Agent>().unwrap(), None, Exit::Ended, "app", "zygo-app").as_deref(),
        Some("zygo: claude ended; this pane is now a shell in workspace app (tmux session zygo-app); tmux commands here go to that server")
    );
    assert_eq!(
        pane_line("opencode".parse::<Agent>().unwrap(), None, Exit::Ended, "my-repo", "zygo-my-repo").as_deref(),
        Some("zygo: opencode ended; this pane is now a shell in workspace my-repo (tmux session zygo-my-repo); tmux commands here go to that server")
    );
}

#[test]
fn pane_line_escapes_a_control_character_in_the_name() {
    // WS§13 item 1, WS§6.5 hostile input 5
    assert_eq!(
        pane_line("claude-code".parse::<Agent>().unwrap(), None, Exit::Ended, "a\nb\u{1b}[2J", "zygo-app").as_deref(),
        Some("zygo: claude ended; this pane is now a shell in workspace a\\nb\\u{1b}[2J (tmux session zygo-app); tmux commands here go to that server")
    );
}

#[test]
fn pane_line_is_the_same_for_each_exit_of_a_spawned_agent() {
    // WS§13 item 2, WS-D2: a clean or failed exit, a signal exit, a resume that failed fast
    let k = "opencode".parse::<Agent>().unwrap();
    let ended = pane_line(k, None, Exit::Ended, "app", "zygo-app");
    assert!(ended.is_some());
    assert_eq!(pane_line(k, None, Exit::Resumable { failed_fast: false }, "app", "zygo-app"), ended);
    assert_eq!(pane_line(k, None, Exit::Resumable { failed_fast: true }, "app", "zygo-app"), ended);
}

#[test]
fn pane_line_is_none_for_an_agent_that_was_not_spawned() {
    // WS§13 item 3
    for kind in ["claude-code", "opencode"] {
        assert_eq!(pane_line(kind.parse::<Agent>().unwrap(), None, Exit::NotStarted, "app", "zygo-app"), None);
    }
}

#[test]
fn pane_line_is_none_for_a_hand_start() {
    // WS§13 item 4: a hand-started member has no step 8 (W§8.2)
    let hand = HandJoin { own_session: None, name: None, marker: None };
    let k = "claude-code".parse::<Agent>().unwrap();
    assert!(pane_line(k, None, Exit::Ended, "app", "zygo-app").is_some());
    for exit in [Exit::Ended, Exit::Resumable { failed_fast: false }, Exit::Resumable { failed_fast: true }, Exit::NotStarted] {
        assert_eq!(pane_line(k, Some(&hand), exit, "app", "zygo-app"), None);
    }
}
```

- [x] 2. Run `cargo test -p zygo --locked --lib pane_line`. Pass means: the build fails with `cannot find function pane_line`.
- [x] 3. In `member.rs`, directly after `exit_lines`, add `pub(crate) fn pane_line(kind: Agent, hand: Option<&HandJoin>, exit: Exit, name: &str, session: &str) -> Option<String>`. It is the one decision "print the pane line or not"; each caller prints only what it returns. `hand` is the `hand` field of the `MemberCtx` of the launch: `Some` (a hand start) gives `None`. `Exit::NotStarted` gives `None`. Each other case gives `Some` of the text of "What the node builds", with no newline, `verb(kind)` as `<kind>`, `zygo_core::esc(name)` as `<name>` and `session` as it is. The doc comment names WS§6.1 and W§8.2 step 8.
- [x] 4. Run `cargo test -p zygo --locked --lib pane_line`. Pass means: `5 passed; 0 failed`.
- [x] 5. Commit: `feat(ws): the text of the pane line (WS-1)`, with the trailers `Zygo-Session` and `Zygo-Work: phase5:WS-1`.

**B. `ws run` prints the line (`member.rs`, `ws.rs`, `workspace_run.rs`)**

- [x] 6. In `crates/zygo/tests/workspace_run.rs`, after `opencode_script`, add the two constants and the test that starts no agent:

```rust
/// The words that only the pane line has (WS§6.1).
const PANE_MARK: &str = "this pane is now a shell";
/// The pane line of a member of kind `kind` in the workspace of `Harness::seed`.
fn pane_line_of(kind: &str) -> String {
    format!("zygo: {kind} ended; this pane is now a shell in workspace app (tmux session zygo-app); tmux commands here go to that server\n")
}

#[test]
fn pane_line_is_not_printed_when_ws_run_starts_no_agent() {
    // WS§13 item 3: a missing state, a `--shell` pane, a missing member record
    let h = Harness::no_tmux();
    let o = ws_run(&h, &[], false);
    assert_eq!((o.status.code(), text(&o.stderr)), (Some(0), format!("zygo: no workspace with id {WS_ID}\n")));
    one_pane(&h, &h.repo(), None);
    let o = ws_run(&h, &[], true);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(!text(&o.stderr).contains(PANE_MARK), "{}", text(&o.stderr));
    let o = ws_run(&h, &[], false);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert!(text(&o.stderr).ends_with(&format!("zygo: pane {KEY} has no member record; started a shell\n")), "{}", text(&o.stderr));
    assert!(!text(&o.stderr).contains(PANE_MARK), "{}", text(&o.stderr));
}
```

- [x] 7. In the same file, add the three tests that start an agent. Put them after `au73_an_ended_member_with_a_non_zero_exit_prints_the_resume_command`:

```rust
#[test]
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn pane_line_ends_the_stderr_after_a_clean_exit() {
    // WS§13 item 1
    let h = Harness::no_tmux();
    for (kind, verb) in [("claude-code", "claude"), ("opencode", "opencode")] {
        let kind = kind.parse::<Agent>().unwrap();
        one_pane(&h, &h.repo(), Some(fresh(kind, &[])));
        let (out, env) = h.stub(kind, verb);
        let o = ws_run(&h, &pairs(&env), false);
        assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
        assert!(out.join("env.json").exists()); // the agent ran
        assert!(text(&o.stderr).ends_with(&pane_line_of(verb)), "{}", text(&o.stderr));
        assert_eq!(text(&o.stderr).matches(PANE_MARK).count(), 1);
        assert_eq!(shell_file(&h, "cwd").trim_end(), h.repo().to_str().unwrap()); // the shell follows
    }
}

#[test]
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn pane_line_follows_the_exit_line_and_is_alone_after_a_signal() {
    // WS§13 item 2
    let claude = "claude-code".parse::<Agent>().unwrap();
    // exit 3 with a kept session id: the AU73 line, then the pane line
    let h = Harness::no_tmux();
    one_pane(&h, &h.repo(), Some(fresh(claude, &[])));
    let (_, env) = h.stub(claude, "a");
    let mut extra = pairs(&env);
    extra.push(("ZYGO_STUB_EXIT", OsStr::new("3")));
    let o = ws_run(&h, &extra, false);
    let id = member(&h).agent_session.unwrap();
    let au73 = format!("zygo: claude exited 3; agent session {id} is kept by the agent; to resume it: env -u CLAUDE_CONFIG_DIR zygo claude -- --resume='{id}'\n");
    assert!(text(&o.stderr).ends_with(&format!("{au73}{}", pane_line_of("claude"))), "{}", text(&o.stderr));
    // a resume that failed fast: its line, then the pane line
    let h = Harness::no_tmux();
    one_pane(&h, &h.repo(), Some(resumable(claude, "abc")));
    let (_, env) = h.stub(claude, "a");
    let mut extra = pairs(&env);
    extra.push(("ZYGO_STUB_EXIT", OsStr::new("1")));
    let o = ws_run(&h, &extra, false);
    let failed = "zygo: resume of claude session abc failed (exit 1); try: env -u CLAUDE_CONFIG_DIR zygo claude -- --resume='abc'\n";
    assert!(text(&o.stderr).ends_with(&format!("{failed}{}", pane_line_of("claude"))), "{}", text(&o.stderr));
    // a signal exit: the pane line and no exit line
    let h = Harness::no_tmux();
    let opencode = "opencode".parse::<Agent>().unwrap();
    one_pane(&h, &h.repo(), Some(fresh(opencode, &[])));
    let (_, mut env) = h.stub(opencode, "o");
    let c = ctl(&h, "o");
    env.push(("ZYGO_STUB_CONTROL", c.clone().into()));
    let child = spawn_ws_run(&h, &pairs(&env));
    assert!(started(&c));
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
    let o = child.output("ws run");
    let err = text(&o.stderr);
    assert_eq!(member(&h).state, MemberState::Resumable);
    assert!(err.ends_with(&pane_line_of("opencode")), "{err}");
    assert!(!err.contains("exited") && !err.contains("failed"), "{err}");
}

#[test]
#[ignore = "timing: the agent launch has 2 s launcher probes"]
fn pane_line_is_not_printed_when_the_agent_was_not_spawned() {
    // WS§13 item 3: `Exit::NotStarted`
    let h = Harness::no_tmux();
    let claude = "claude-code".parse::<Agent>().unwrap();
    one_pane(&h, &h.repo(), Some(fresh(claude, &[])));
    let (out, env) = h.stub(claude, "a");
    let empty = h.root().join("empty-path");
    std::fs::create_dir(&empty).unwrap();
    let mut extra = pairs(&env);
    extra.push(("PATH", empty.as_os_str())); // exit 13: no agent program
    let o = ws_run(&h, &extra, false);
    assert!(text(&o.stderr).contains("zygo: the claude launch failed before the agent started (exit 13)\n"), "{}", text(&o.stderr));
    assert!(!text(&o.stderr).contains(PANE_MARK), "{}", text(&o.stderr));
    assert!(!out.join("argv.json").exists());
}
```

- [x] 8. In the same file, in `au59_a_settings_argument_keeps_membership`, replace the last line `assert!(!text(&o.stderr).contains("workspace"), "{}", text(&o.stderr));` with `assert_eq!(text(&o.stderr), pane_line_of("claude"));` (WS§9 row 3). Change no other line of that test.
- [x] 9. Run `cargo test -p zygo --locked --test workspace_run -- --include-ignored pane_line au59_a_settings`. Pass means: `pane_line_is_not_printed_when_ws_run_starts_no_agent` and `pane_line_is_not_printed_when_the_agent_was_not_spawned` pass (they assert only that the line is absent), and `pane_line_ends_the_stderr_after_a_clean_exit`, `pane_line_follows_the_exit_line_and_is_alone_after_a_signal` and `au59_a_settings_argument_keeps_membership` fail on the pane line assert.
- [x] 10. In `member.rs`: rename the function body of `run_wrapped` to `pub(crate) fn run_classified(adapter: &dyn AgentAdapter, mut opts: LaunchOpts, m: &MemberCtx) -> (LaunchOutcome, Exit)`. Its last expression changes from `o` to `(o, exit)`, where `exit` is the value of the one `classify` call (`member.rs:141`). Add `pub fn run_wrapped(adapter: &dyn AgentAdapter, opts: LaunchOpts, m: &MemberCtx) -> LaunchOutcome` again, with the body `run_classified(adapter, opts, m).0`. The doc comment of the member wrapper goes to `run_classified`; `run_wrapped` gets one line that says it is `run_classified` with no exit class. `launch_hand` (`member.rs:1094`) keeps its `run_wrapped` call. No text of `exit_lines` changes.
- [x] 11. In `ws.rs`: change `launch_member` to return `Option<String>`, the pane line of this launch, and give it one more parameter at the end, `ws: &Workspace` (the state that `run_cmd` read). Its two returns that start no agent give `None`: the `Err(text)` arm of `member_launch_opts` (`ws.rs:428-431`) and the `forgotten` return (`ws.rs:447-451`). Its last lines become `let (_, exit) = member::run_classified(adapter.as_ref(), opts, &ctx);` and `member::pane_line(kind, ctx.hand.as_ref(), exit, &ws.name, &ws.tmux_session)`. So the decision reads the `hand` field of the real `MemberCtx` (which `launch_member` sets to `None`) and the exit class of the wrapper. Add to its doc comment: the result is the pane line of WS§6.1, or `None` when there is none.
- [x] 12. In `ws.rs`, in `run_cmd`, replace the two last lines (`ws.rs:399-400`) with:

```rust
// WS§6.1, W§8.2 step 8: the pane line, after the exit lines of step 7 and directly before the shell.
if let Some(line) = launch_member(paths, store, ws_id, pane, &rec, &env, &cwd, &zygo, &ws) {
    print_err(&format!("{line}\n"));
}
exec_shell(env, ws_id, &cwd)
```

  No other `exec_shell` call of `run_cmd` gets a line. Add one sentence about the pane line to the doc comment of `run_cmd`.
- [x] 13. Run `cargo test -p zygo --locked --test workspace_run -- --include-ignored pane_line au59_a_settings au73 pw16_au12 w18_27 au17`. Pass means: `0 failed`. This step runs tests that have `#[ignore]`; it is a local run and is not a CI step.
- [x] 14. Commit: `feat(ws): ws run prints the pane line before the shell (WS-1)`, with the two trailers.

**C. A hand start prints no pane line (`workspace_member.rs`)**

- [x] 15. In `crates/zygo/tests/workspace_member.rs`, after `au9_an_opencode_hand_start_gets_the_member_plugin`, add:

```rust
#[test]
#[ignore = "timing: tmux e2e: 2 s tmux calls, 2 s launcher probes and lock waits"]
fn pane_line_is_not_printed_for_a_hand_start() {
    // WS§13 item 4: a hand-started member has no step 8 (W§8.2)
    let Some(h) = Harness::new() else { return };
    let pane = split_in_workspace(&h, &mut |_| {});
    let (out, env) = h.stub("opencode".parse::<Agent>().unwrap(), "o");
    let o = Guarded::spawn(hand(&h, &pane, &["opencode"], &pairs(&env))).output("hand start");
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let key = pane_key(&h, &pane);
    let e = stub_env(&out);
    assert_eq!((e["ZYGO_WORKSPACE"].as_str(), e["ZYGO_PANE"].as_str()), (Some(WS_ID), Some(key.as_str()))); // a member
    assert_eq!(member(&h, &key).unwrap().state, MemberState::Ended);
    assert!(!text(&o.stderr).contains("this pane is now a shell"), "{}", text(&o.stderr));
}
```

- [x] 16. Run `cargo test -p zygo --locked --test workspace_member -- --include-ignored pane_line`. Pass means: `1 passed; 0 failed` on a machine with `tmux` (with no `tmux` the test returns at its first line). The test passes before and after part B: it keeps a later change from giving a hand start the line. It is a local run and is not a CI step.
- [x] 17. Commit: `test(ws): a hand start prints no pane line (WS-1)`, with the two trailers.

**D. The base spec (`docs/specs/2026-11-20-workspaces-design.md`, WS§12 row "W§8.2 step 8, AU15, AU17")**

- [x] 18. W§8.2 step 8 (line 395): replace the step text with:

  `8. For an agent that was spawned (each exit of step 7 but \`spawned = false\`), print the pane line to stderr, after the lines of step 7: \`zygo: <kind> ended; this pane is now a shell in workspace <name> (tmux session <session>); tmux commands here go to that server\` (workspace slice design WS§6.1; the name is escaped, C6). A shell pane and a path that comes to this step with no launch print no pane line. Then set \`ZYGO_WORKSPACE=<id>\` (AU93). Set the default handling of SIGHUP, SIGTERM, SIGINT and SIGQUIT (AU88); \`exec $SHELL\` (else \`/bin/sh\`) in the cwd.`

- [x] 19. Row AU15 (line 156): after the sentence that ends `in the pane's cwd.`, add: `Before that \`exec\`, for an agent that was spawned, \`ws run\` prints the pane line (W§8.2 step 8; workspace slice design WS§6.1).`
- [x] 20. Row AU17 (line 158): after the sentence that ends `and the pane is a shell from then on.`, add: `For each exit after a spawn (\`ended\` and \`resumable\`), \`ws run\` prints the pane line of W§8.2 step 8 before the shell.`
- [x] 21. Change log (the table at the end of the file): add the last row `| 2026-12-01 | W§8.2 step 8, AU15, AU17 | operator (WS-D1), author's call (WS-D2); node WS-1 | Workspace slice design WS§12: \`ws run\` prints the pane line before the shell, so a person sees that the pane is a shell of a workspace and that \`tmux\` commands there go to the workspace's server (issue #28). |`
- [x] 22. Run `git diff --stat -- docs/specs/2026-11-20-workspaces-design.md`. Pass means: `1 file changed, 4 insertions(+), 3 deletions(-)`. Commit: `docs(specs): the pane line in W§8.2 step 8, AU15 and AU17 (WS-1)`, with the two trailers.

**E. Last checks**

- [x] 23. Run `git diff --name-only origin/phase-5...HEAD`. Pass means: only the five files of the **Files:** line, and this node file.
- [x] 24. Run `cargo fmt --all --check`. Pass means: exit 0 and no output.
- [x] 25. Run `cargo test -p zygo --locked`. Pass means: zero failures in each target; the lib target shows the five `cmd::member::tests::pane_line_…` tests as `ok` (one or more for each of the items 1 to 4); the target `workspace_run` shows `pane_line_is_not_printed_when_ws_run_starts_no_agent ... ok` and `0 failed`.
- [x] 26. Run `cargo test -p zygo-scan --test forbidden_content`. Pass means: `0 failed`.
- [ ] 27. The pull request body holds `Refs #28` and no closing keyword (`Closes`, `Fixes`, `Resolves`) (WS§13 item 17).

### Map of the requirements

| Requirement | Step |
|---|---|
| WS§6.1 text, kind, name, session; WS§13 item 1; WS§6.5 hostile input 5 | 1, 3, 7 (`pane_line_ends_the_stderr_after_a_clean_exit`) |
| WS§6.1 "When", "after an exit line"; WS§13 item 2; WS-D1, WS-D2 | 1, 7 (`pane_line_follows_the_exit_line_and_is_alone_after_a_signal`), 12 |
| WS§6.1 "When not"; WS§13 item 3; review focus 8 | 1 (`…not_spawned`), 6, 7 (`…was_not_spawned`), 11 |
| WS§13 item 4; review focus 8 (hand start) | 1 (`pane_line_is_none_for_a_hand_start`, runs), 3, 11, 15 (end to end, `#[ignore]`) |
| WS§6.1 "Where" (`classify` is called one time) | 10, 11, 12 |
| WS§9 row 1 | 3, 10, 11, 12 |
| WS§9 row 3 (`au59_…`) | 8 |
| WS§10 second item | 10, 11 |
| WS§12 row | 18 to 21 |
| WS§13 item 17 | 27 |
| Acceptance: 4 or more `pane_line_…` tests run | 25 (6 run; 4 more have `#[ignore]`) |
