//! D70: a Claude Code subagent cannot finish with background tasks still running (session text design T§19). The
//! rewrite of a subagent's background `Bash` call, the block at its first stop, and the kill at its second stop.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use zygo_core::hook::{HookInput, HookOutput, HookReply};
use zygo_core::session_dir::SessionDir;
use zygo_core::Agent;
use zygo_hooks::bg;

const ZYGO: &str = "/opt/zygo bin/zygo";

fn agent() -> Agent {
    "claude-code".parse().unwrap()
}

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../fixtures/claude-code/hooks/{name}.json"));
    serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn input(v: &Value) -> HookInput {
    HookInput::parse(agent(), v.to_string().as_bytes()).unwrap()
}

/// `PreToolUse-Bash-sub.json` with the command `cmd` and `run_in_background: bg`.
fn bash_sub(cmd: &str, bg: Option<bool>) -> Value {
    let mut v = fixture("PreToolUse-Bash-sub");
    v["tool_input"]["command"] = json!(cmd);
    v["tool_input"]["description"] = json!("run it");
    if let Some(b) = bg {
        v["tool_input"]["run_in_background"] = json!(b);
    }
    v
}

fn session() -> (tempfile::TempDir, SessionDir) {
    let d = tempfile::tempdir().unwrap();
    let sd = SessionDir::new(d.path().to_path_buf());
    (d, sd)
}

fn updated(out: &HookOutput) -> Option<Value> {
    match out {
        HookOutput::Json(v) => v["hookSpecificOutput"].get("updatedInput").cloned(),
        _ => None,
    }
}

const TRICKY: &str = "printf '%s\\n' \"a'b\" '$HOME' \"$((1+2))\" \\\n  && echo `echo x` ; cat <<'EOF'\nline $1 \"q\" 'z'\nEOF\n";

#[cfg(unix)]
#[test] // D70 item 1: a subagent's background call is rewritten; the original command follows the mark line unchanged
fn bg_subagent_background_bash_is_rewritten_byte_identical() {
    let (_d, sd) = session();
    let v = bash_sub(TRICKY, Some(true));
    let out = bg::pre_tool(HookOutput::None, &input(&v), &sd, Path::new(ZYGO));
    let u = updated(&out).expect("updatedInput");
    let cmd = u["command"].as_str().unwrap();
    let mark = sd.root.join("bg").join("a590dc80aeb0c1e6b").join("toolu_p3_sub_00_bash.pgid");
    let line = format!("'/opt/zygo bin/zygo' bg-mark '{}'\n", mark.display());
    assert_eq!(cmd, format!("{line}{TRICKY}"));
    // The other fields of the input stay as they are.
    assert_eq!(u["run_in_background"], json!(true));
    assert_eq!(u["description"], json!("run it"));
    assert_eq!(out_event(&out), "PreToolUse");
    // The record names the command as it runs and the original.
    let rec: Value = serde_json::from_slice(&std::fs::read(sd.root.join("bg/a590dc80aeb0c1e6b/toolu_p3_sub_00_bash.json")).unwrap()).unwrap();
    assert_eq!(rec, json!({"command": cmd, "original": TRICKY}));
}

fn out_event(out: &HookOutput) -> String {
    match out {
        HookOutput::Json(v) => v["hookSpecificOutput"]["hookEventName"].as_str().unwrap_or_default().to_string(),
        _ => String::new(),
    }
}

#[test] // D70 item 1: the lead's calls are not touched, and nothing is recorded
fn bg_lead_calls_are_unchanged() {
    let (_d, sd) = session();
    for run_in_background in [Some(true), Some(false), None] {
        let mut lead = bash_sub("sleep 9", run_in_background);
        lead.as_object_mut().unwrap().remove("agent_id");
        lead.as_object_mut().unwrap().remove("agent_type");
        let out = bg::pre_tool(HookOutput::None, &input(&lead), &sd, Path::new(ZYGO));
        assert!(matches!(out, HookOutput::None), "{lead}");
    }
    assert!(!sd.root.join("bg").exists());
    // Another tool with the field is not touched either.
    let mut read = bash_sub("x", Some(true));
    read["tool_name"] = json!("Read");
    assert!(matches!(bg::pre_tool(HookOutput::None, &input(&read), &sd, Path::new(ZYGO)), HookOutput::None));
}

#[cfg(unix)]
#[test] // [plugin-host:163]: a subagent's foreground call gets the record and the rewrite too, byte for byte
fn bg_subagent_foreground_bash_is_recorded_and_rewritten() {
    for run_in_background in [Some(false), None] {
        let (_d, sd) = session();
        let out = bg::pre_tool(HookOutput::None, &input(&bash_sub(TRICKY, run_in_background)), &sd, Path::new(ZYGO));
        let u = updated(&out).expect("updatedInput");
        let mark = sd.root.join("bg/a590dc80aeb0c1e6b/toolu_p3_sub_00_bash.pgid");
        let want = format!("'/opt/zygo bin/zygo' bg-mark '{}'\n{TRICKY}", mark.display());
        assert_eq!(u["command"], json!(want));
        assert!(sd.root.join("bg/a590dc80aeb0c1e6b/toolu_p3_sub_00_bash.json").is_file());
    }
}

/// `SubagentStop-sub-shell.json` (the BG-PERM record of a call that Claude Code moved to the background by itself)
/// with the command of its one `shell` entry set to `command`.
fn stop_with_shell(command: &str) -> Value {
    let mut v = fixture("SubagentStop-sub-shell");
    let list = v["background_tasks"].as_array_mut().unwrap();
    let shell = list.iter_mut().find(|t| t["type"] == "shell").expect("a shell entry");
    shell["command"] = json!(command);
    // The id of the agent of `PreToolUse-Bash-sub.json`, whose records the test made.
    v["agent_id"] = json!("a590dc80aeb0c1e6b");
    v
}

#[test] // [plugin-host:163]: a foreground call that Claude Code moved to the background blocks the first stop
fn bg_moved_foreground_call_blocks_the_first_stop() {
    let (_d, sd) = session();
    let original = "perl -e \"sleep 40\"";
    let mut v = bash_sub(original, Some(false));
    v["tool_use_id"] = json!("toolu_fg1");
    let out = bg::pre_tool(HookOutput::None, &input(&v), &sd, Path::new(ZYGO));
    // Windows gives no rewrite: the record holds the original.
    let listed = updated(&out).map_or_else(|| original.to_string(), |u| u["command"].as_str().unwrap().to_string());
    let stop = stop_with_shell(&listed);
    let reason = block_reason(&bg::subagent_stop(&input(&stop), &sd, Duration::from_millis(100))).expect("block");
    assert!(reason.contains(&format!("({original})")), "{reason}");
    assert!(sd.root.join("bg/a590dc80aeb0c1e6b").exists());
}

#[test] // D70 item 1: a call that a guard denies is not rewritten and not recorded
fn bg_denied_call_is_not_rewritten() {
    let (_d, sd) = session();
    let deny = HookOutput::Json((agent().spec().hook_output)(&HookReply::Deny { reason: "no" }));
    let out = bg::pre_tool(deny.clone(), &input(&bash_sub("sleep 9", Some(true))), &sd, Path::new(ZYGO));
    assert_eq!(out, deny);
    assert!(!sd.root.join("bg").exists());
}

#[cfg(unix)]
#[test] // D70 item 1: a guard's context text and the rewrite are one reply
fn bg_rewrite_merges_with_guard_context() {
    let (_d, sd) = session();
    let ctx = HookOutput::Json((agent().spec().hook_output)(&HookReply::Context { event: "PreToolUse", text: "note" }));
    let out = bg::pre_tool(ctx, &input(&bash_sub("sleep 9", Some(true))), &sd, Path::new(ZYGO));
    let HookOutput::Json(v) = &out else { panic!("{out:?}") };
    assert_eq!(v["hookSpecificOutput"]["additionalContext"], json!("note"));
    assert!(v["hookSpecificOutput"]["updatedInput"]["command"].as_str().unwrap().ends_with("\nsleep 9"));
}

#[test] // D70: an agent id that fails the agent-name rule gives no rewrite and no record
fn bg_bad_agent_id_is_ignored() {
    let (_d, sd) = session();
    let mut v = bash_sub("sleep 9", Some(true));
    v["agent_id"] = json!("../x");
    assert!(matches!(bg::pre_tool(HookOutput::None, &input(&v), &sd, Path::new(ZYGO)), HookOutput::None));
    assert!(!sd.root.join("bg").exists());
}

/// Claude Code's prefix rule `Bash(<prefix>:*)` as BG-PERM records it (`fixtures/claude-code/bg/perm.json`): in the rule,
/// `\`, `(` and `)` of the prefix carry a backslash; a part of a command matches when it equals the prefix or starts
/// with the prefix and a space.
fn rule_matches(rule: &str, part: &str) -> bool {
    let inner = rule.strip_prefix("Bash(").and_then(|r| r.strip_suffix(":*)")).expect("a Bash prefix rule");
    let mut prefix = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        prefix.push(if c == '\\' { chars.next().expect("an escaped character") } else { c });
    }
    part == prefix || part.starts_with(&format!("{prefix} "))
}

#[test] // [plugin-host:165]: the session rule matches the mark line of each rewritten call, and no other command
fn bg_mark_rule_matches_the_mark_line() {
    for zygo in ["/opt/zygo bin/zygo", "/usr/local/bin/zygo", "/o'p/zy(g)o\\x", "C:/Program Files/zygo.exe"] {
        let rule = bg::mark_rule(Path::new(zygo));
        let mark = Path::new("/s/bg/a590dc80aeb0c1e6b/toolu_1.pgid");
        let cmd = bg::rewritten_command(Path::new(zygo), mark, "echo hi\nls");
        let first = cmd.lines().next().unwrap();
        assert!(rule_matches(&rule, first), "{rule} does not match {first}");
        // The part that follows the mark line is not matched by it.
        assert!(!rule_matches(&rule, "echo hi"), "{rule}");
        assert!(!rule_matches(&rule, &format!("{} bg-markx", bg::sh_quote(zygo))), "{rule}");
        assert!(!rule_matches(&rule, &format!("{zygo} bg-mark x")), "{rule}");
    }
    assert_eq!(bg::mark_rule(Path::new("/o/zygo")), "Bash('/o/zygo' bg-mark:*)");
}

#[test] // [plugin-host:165]: BG-PERM, the live record: with the session rule, a rewritten call has the decision of its original
fn bg_perm_record_shows_the_rule_restores_the_decision() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/claude-code/bg/perm.json");
    let rows: Vec<Value> = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    let decision = |case: &str| rows.iter().find(|r| r["case"] == case).unwrap_or_else(|| panic!("{case}"))["decision"].as_str().unwrap().to_string();
    for set in ["allow", "none", "deny"] {
        // The quoted forms of `mark_rule` (a path with a space too): the decision of the original.
        for form in ["qs", "q"] {
            assert_eq!(decision(&format!("{set}-rw-{form}")), decision(&format!("{set}-orig")), "{set} {form}");
        }
    }
    assert_eq!(decision("allow-rw-qp"), decision("allow-orig"));
    // Without the rule the mark part is asked for (the defect of [plugin-host:165]).
    assert_eq!(decision("allow-rw-norule"), "asked");
}

/// A `SubagentStop` payload of the agent of `PreToolUse-Bash-sub.json` with `tasks` and `active`.
fn stop(tasks: Value, active: bool) -> Value {
    let mut v = fixture("SubagentStop-sub");
    v["background_tasks"] = tasks;
    v["stop_hook_active"] = json!(active);
    v
}

fn block_reason(out: &HookOutput) -> Option<String> {
    match out {
        HookOutput::Json(v) if v["decision"] == "block" => v["reason"].as_str().map(str::to_string),
        _ => None,
    }
}

/// The record of one rewritten call of the subagent, and the command as Claude Code lists it.
fn recorded(sd: &SessionDir, cmd: &str) -> String {
    let mut v = bash_sub(cmd, Some(true));
    v["tool_use_id"] = json!(format!("toolu_{}", cmd.len()));
    let out = bg::pre_tool(HookOutput::None, &input(&v), sd, Path::new(ZYGO));
    match updated(&out) {
        Some(u) => u["command"].as_str().unwrap().to_string(),
        // Windows: no rewrite; the record holds the original.
        None => cmd.to_string(),
    }
}

const REASON_END: &str = "Stop each background task with your task-stop tool before you finish. A run you must wait for runs in the foreground.";

#[test] // D70 item 2: the first stop with a running background task of this subagent is blocked, naming the task
fn bg_first_stop_blocks_and_names_each_task() {
    let (_d, sd) = session();
    let listed = recorded(&sd, "npm run dev");
    let tasks = json!([
        {"id": "b1x2", "type": "shell", "status": "running", "description": "dev server", "command": listed},
        // The subagent itself and the lead's shell are not its tasks.
        {"id": "a590dc80aeb0c1e6b", "type": "subagent", "status": "running", "description": "sub", "agent_type": "claude"},
        {"id": "lead1", "type": "shell", "status": "running", "description": "lead's", "command": "sleep 100"},
    ]);
    let out = bg::subagent_stop(&input(&stop(tasks, false)), &sd, Duration::from_millis(100));
    let reason = block_reason(&out).expect("block");
    assert_eq!(reason, format!("zygo: this subagent still has background tasks running:\n- b1x2: dev server (npm run dev)\n{REASON_END}"));
    // The records stay for the second stop.
    assert!(sd.root.join("bg/a590dc80aeb0c1e6b").exists());
}

#[test] // D70 item 2: Claude Code cuts a long command at 1000 characters and adds `… [+N chars]`; the task still counts
fn bg_first_stop_matches_a_cut_command() {
    let (_d, sd) = session();
    let long = format!("echo {}", "x".repeat(1200));
    let listed = recorded(&sd, &long);
    let cut: String = listed.chars().take(1000).collect();
    let shown = format!("{cut}\u{2026} [+{} chars]", listed.chars().count() - 1000);
    let tasks = json!([{"id": "b9", "type": "shell", "status": "running", "description": "long", "command": shown}]);
    let reason = block_reason(&bg::subagent_stop(&input(&stop(tasks, false)), &sd, Duration::from_millis(100))).expect("block");
    assert!(reason.starts_with("zygo: this subagent still has background tasks running:\n- b9: long (echo xxx"), "{reason}");
    assert!(reason.ends_with(REASON_END), "{reason}");
}

#[test] // D70 item 2: no task of this subagent: the stop passes, and the records are removed
fn bg_stop_without_own_tasks_passes_and_cleans() {
    let (_d, sd) = session();
    recorded(&sd, "sleep 1");
    let tasks = json!([{"id": "lead1", "type": "shell", "status": "running", "description": "lead's", "command": "sleep 100"}]);
    let out = bg::subagent_stop(&input(&stop(tasks, false)), &sd, Duration::from_millis(100));
    assert!(matches!(out, HookOutput::None), "{out:?}");
    assert!(!sd.root.join("bg/a590dc80aeb0c1e6b").exists());
    // The fixture as captured (empty list) passes too.
    let out = bg::subagent_stop(&input(&fixture("SubagentStop-sub")), &sd, Duration::from_millis(100));
    assert!(matches!(out, HookOutput::None));
}

#[test] // D70 item 3: the second stop passes even with the task still listed, and the records are removed
fn bg_second_stop_passes_and_cleans() {
    let (_d, sd) = session();
    let listed = recorded(&sd, "npm run dev");
    let tasks = json!([{"id": "b1x2", "type": "shell", "status": "running", "description": "dev", "command": listed}]);
    let out = bg::subagent_stop(&input(&stop(tasks, true)), &sd, Duration::from_millis(100));
    assert!(matches!(out, HookOutput::None), "{out:?}");
    assert!(!sd.root.join("bg/a590dc80aeb0c1e6b").exists());
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};
    use std::time::Instant;

    /// A new session (`setsid`) that runs `sh -c 'sleep 30 & sleep 30'`: a process group of a shell and two sleeps.
    fn group() -> Child {
        let mut c = Command::new("sh");
        c.args(["-c", "sleep 30 & sleep 30"]);
        // SAFETY: `setsid` is async-signal-safe; the closure runs between fork and exec.
        unsafe {
            c.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
        c.spawn().unwrap()
    }

    fn group_alive(pg: i32) -> bool {
        // SAFETY: plain integers.
        unsafe { libc::kill(-pg, 0) == 0 }
    }

    /// The child reaped by a thread, so a dead shell leaves no zombie in the group.
    fn reap_in_background(mut c: Child) {
        std::thread::spawn(move || {
            let _ = c.wait();
        });
    }

    fn mark_path(sd: &SessionDir, name: &str) -> PathBuf {
        sd.root.join("bg").join("a590dc80aeb0c1e6b").join(format!("{name}.pgid"))
    }

    #[test] // D70 item 3: at the second stop the recorded process group dies, and the records go
    fn bg_second_stop_kills_the_recorded_group() {
        let (_d, sd) = session();
        let listed = recorded(&sd, "sleep 30 & sleep 30");
        let c = group();
        let pg = c.id() as i32;
        reap_in_background(c);
        bg::write_mark(&mark_path(&sd, "toolu_19"), pg).unwrap();
        // Wait for the shell to start its sleeps.
        std::thread::sleep(Duration::from_millis(100));
        assert!(group_alive(pg));
        let tasks = json!([{"id": "b1", "type": "shell", "status": "running", "description": "sleeps", "command": listed}]);
        // First stop: blocked, nothing killed.
        let first = bg::subagent_stop(&input(&stop(tasks.clone(), false)), &sd, Duration::from_secs(2));
        assert!(block_reason(&first).is_some());
        assert!(group_alive(pg));
        // Second stop: passes; the group is gone.
        let t = Instant::now();
        let second = bg::subagent_stop(&input(&stop(tasks, true)), &sd, Duration::from_secs(2));
        assert!(matches!(second, HookOutput::None), "{second:?}");
        let deadline = Instant::now() + Duration::from_secs(3);
        while group_alive(pg) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!group_alive(pg), "the group outlived the second stop");
        assert!(t.elapsed() < Duration::from_secs(4));
        assert!(!sd.root.join("bg/a590dc80aeb0c1e6b").exists());
    }

    #[test] // D70 item 3: a group that ignores SIGTERM gets SIGKILL after the grace
    fn bg_term_ignoring_group_gets_killed() {
        let (_d, sd) = session();
        let mut c = Command::new("sh");
        c.args(["-c", "trap '' TERM; sleep 30 & trap '' TERM; sleep 30"]);
        // SAFETY: as in `group`.
        unsafe {
            c.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
        let c = c.spawn().unwrap();
        let pg = c.id() as i32;
        reap_in_background(c);
        bg::write_mark(&mark_path(&sd, "t1"), pg).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let out = bg::subagent_stop(&input(&stop(json!([]), true)), &sd, Duration::from_millis(300));
        assert!(matches!(out, HookOutput::None));
        let deadline = Instant::now() + Duration::from_secs(3);
        while group_alive(pg) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!group_alive(pg));
    }

    #[test] // D70 item 3: a record whose leader is now another process (a reused id) is not killed
    fn bg_reused_leader_is_not_killed() {
        let (_d, sd) = session();
        let c = group();
        let pg = c.id() as i32;
        let p = mark_path(&sd, "t2");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        // A start token that the live leader does not have.
        std::fs::write(&p, format!("{pg} not-its-start\n")).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let out = bg::subagent_stop(&input(&stop(json!([]), true)), &sd, Duration::from_millis(100));
        assert!(matches!(out, HookOutput::None));
        assert!(group_alive(pg), "a group whose leader does not match the record was killed");
        assert!(!p.exists());
        // SAFETY: plain integers; the test's own group.
        unsafe { libc::kill(-pg, libc::SIGKILL) };
        reap_in_background(c);
    }

    /// A new session whose leader starts a `sleep 30` and ends after 0.3 s.
    fn leaving_group() -> Child {
        let mut c = Command::new("sh");
        c.args(["-c", "sleep 30 & sleep 0.3"]);
        // SAFETY: as in `group`.
        unsafe {
            c.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
        c.spawn().unwrap()
    }

    fn wait_dead(pg: i32) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while group_alive(pg) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test] // [plugin-host:164]: a first stop with no running task kills a recorded group that a finished command left
    fn bg_first_stop_without_tasks_kills_a_left_child() {
        let (_d, sd) = session();
        recorded(&sd, "sleep 30 & exit");
        let mut c = leaving_group();
        let pg = c.id() as i32;
        // The leader lives when the record is written, and is gone when the stop comes.
        bg::write_mark(&mark_path(&sd, "toolu_15"), pg).unwrap();
        c.wait().unwrap();
        assert!(group_alive(pg), "the child must outlive its leader");
        let out = bg::subagent_stop(&input(&stop(json!([]), false)), &sd, Duration::from_secs(2));
        assert!(matches!(out, HookOutput::None), "{out:?}");
        wait_dead(pg);
        assert!(!group_alive(pg), "a first stop with no task left the child alive");
        assert!(!sd.root.join("bg/a590dc80aeb0c1e6b").exists());
    }

    /// A record of the leaderless group of `c`, with the file time set to `at`.
    fn leaderless_record(sd: &SessionDir, name: &str, mut c: Child, at: std::time::SystemTime) -> (i32, PathBuf) {
        let pg = c.id() as i32;
        let p = mark_path(sd, name);
        bg::write_mark(&p, pg).unwrap();
        c.wait().unwrap();
        assert!(group_alive(pg), "the child must outlive its leader");
        std::fs::File::options().write(true).open(&p).unwrap().set_modified(at).unwrap();
        (pg, p)
    }

    #[test] // [phase11:40]: a leaderless group with a member that started before its record is killed
    fn leaderless_group_with_an_older_member_is_killed() {
        let (_d, sd) = session();
        let (pg, p) = leaderless_record(&sd, "l1", leaving_group(), std::time::SystemTime::now() + Duration::from_secs(60));
        bg::subagent_stop(&input(&stop(json!([]), true)), &sd, Duration::from_secs(2));
        wait_dead(pg);
        assert!(!group_alive(pg), "a group with a member older than its record stayed alive");
        assert!(!p.exists());
        assert!(!sd.root.join("bg/a590dc80aeb0c1e6b").exists());
    }

    #[test] // [phase11:40]: a leaderless group whose members all started after its record may be another program's: kept, record removed
    fn leaderless_group_with_only_newer_members_is_not_killed() {
        let (_d, sd) = session();
        let (pg, p) = leaderless_record(&sd, "l2", leaving_group(), std::time::SystemTime::now() - Duration::from_secs(3600));
        bg::subagent_stop(&input(&stop(json!([]), true)), &sd, Duration::from_millis(300));
        assert!(group_alive(pg), "a group with no member older than its record was killed");
        assert!(!p.exists());
        assert!(!sd.root.join("bg/a590dc80aeb0c1e6b").exists());
        // SAFETY: plain integers; the test's own group.
        unsafe { libc::kill(-pg, libc::SIGKILL) };
    }

    /// The `PostToolUse` input of the `Bash` call `id`: the subagent's (`sub`) or the lead's.
    fn post_bash(id: &str, sub: bool) -> HookInput {
        let mut v = fixture(if sub { "PostToolUse-Bash-sub" } else { "PostToolUse-Bash-main" });
        v["tool_use_id"] = json!(id);
        input(&v)
    }

    fn members_file(p: &Path) -> PathBuf {
        p.with_extension("members")
    }

    /// A leaderless group of a call that ended: the record is old, the call-end function ran.
    fn ended_call(sd: &SessionDir, name: &str) -> (i32, PathBuf) {
        let (pg, p) = leaderless_record(sd, name, leaving_group(), std::time::SystemTime::now() - Duration::from_secs(3600));
        bg::post_tool(&post_bash(name, true), sd);
        (pg, p)
    }

    fn stop_and_check(sd: &SessionDir, pg: i32, killed: bool, why: &str) {
        bg::subagent_stop(&input(&stop(json!([]), true)), sd, Duration::from_millis(300));
        if killed {
            wait_dead(pg);
        }
        assert_eq!(!group_alive(pg), killed, "{why}");
        if !killed {
            // SAFETY: plain integers; the test's own group.
            unsafe { libc::kill(-pg, libc::SIGKILL) };
        }
    }

    #[test] // D6: a leaderless group whose members all started after the record is killed when call end recorded a live member
    fn leaderless_group_with_a_recorded_member_is_killed() {
        let (_d, sd) = session();
        let (pg, p) = ended_call(&sd, "m1");
        let text = std::fs::read_to_string(members_file(&p)).expect("the members file");
        assert_eq!(text.lines().count(), 1, "{text}");
        assert_eq!(std::fs::metadata(members_file(&p)).unwrap().permissions().mode() & 0o777, 0o600);
        stop_and_check(&sd, pg, true, "a group with a recorded live member stayed alive");
        assert!(!sd.root.join("bg/a590dc80aeb0c1e6b").exists());
    }

    #[test] // D6: a recorded member that died proves nothing
    fn leaderless_group_with_a_dead_recorded_member_is_not_killed() {
        let (_d, sd) = session();
        let (pg, p) = leaderless_record(&sd, "m2", leaving_group(), std::time::SystemTime::now() - Duration::from_secs(3600));
        let mut dead = Command::new("true").spawn().unwrap();
        let dpid = dead.id() as i32;
        let token = bg::start_token(dpid).unwrap();
        dead.wait().unwrap();
        std::fs::write(members_file(&p), format!("{dpid} {token}\n")).unwrap();
        stop_and_check(&sd, pg, false, "a dead recorded member killed the group");
    }

    #[test] // D6: a member with another start token is a reused id
    fn leaderless_group_with_a_member_of_another_start_is_not_killed() {
        let (_d, sd) = session();
        let (pg, p) = ended_call(&sd, "m3");
        let text = std::fs::read_to_string(members_file(&p)).unwrap();
        let pid = text.split_whitespace().next().unwrap();
        std::fs::write(members_file(&p), format!("{pid} 1\n")).unwrap();
        stop_and_check(&sd, pg, false, "a member with another start token killed the group");
    }

    #[test] // D6: a recorded member that left the group (live, same token, other group) proves nothing
    fn leaderless_group_with_a_member_that_left_is_not_killed() {
        let (_d, sd) = session();
        let (pg, p) = leaderless_record(&sd, "m4", leaving_group(), std::time::SystemTime::now() - Duration::from_secs(3600));
        let me = std::process::id() as i32;
        std::fs::write(members_file(&p), format!("{me} {}\n", bg::start_token(me).unwrap())).unwrap();
        stop_and_check(&sd, pg, false, "a member of another group killed the group");
    }

    #[test] // D6: a malformed members file proves nothing
    fn leaderless_group_with_a_bad_members_file_is_not_killed() {
        let (_d, sd) = session();
        let (pg, p) = leaderless_record(&sd, "m5", leaving_group(), std::time::SystemTime::now() - Duration::from_secs(3600));
        std::fs::write(members_file(&p), "junk\nx y\n\n0 1\n").unwrap();
        stop_and_check(&sd, pg, false, "a malformed members file killed the group");
    }

    #[test] // D6: call end records nothing for a lead call, a call with no record, a bad call id, or a group with no live member
    fn call_end_records_nothing_without_a_live_member_of_a_subagent_call() {
        let (_d, sd) = session();
        let (pg, p) = leaderless_record(&sd, "m6", leaving_group(), std::time::SystemTime::now() - Duration::from_secs(3600));
        bg::post_tool(&post_bash("m6", false), &sd);
        assert!(!members_file(&p).exists(), "a lead call recorded members");
        bg::post_tool(&post_bash("other", true), &sd);
        bg::post_tool(&post_bash("../m6", true), &sd);
        let dir = p.parent().unwrap();
        assert_eq!(std::fs::read_dir(dir).unwrap().count(), 1, "a call with no record or a bad id wrote a file");
        // SAFETY: plain integers; the test's own group.
        unsafe { libc::kill(-pg, libc::SIGKILL) };
        wait_dead(pg);
        bg::post_tool(&post_bash("m6", true), &sd);
        assert!(!members_file(&p).exists(), "a group with no live member recorded members");
    }

    /// `ps -o lstart= -p <pid>` as the mark shell and the hook read it (C locale, UTC).
    fn lstart(pid: i32) -> String {
        let o = Command::new("ps").env("LC_ALL", "C").env("TZ", "UTC").args(["-o", "lstart=", "-p", &pid.to_string()]).output().unwrap();
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    }

    #[test] // [plugin-host:166]: a start token with spaces (the `ps -o lstart=` form) names its live leader; a wrong date does not
    fn bg_lstart_token_round_trips() {
        let (_d, sd) = session();
        let c = group();
        let pg = c.id() as i32;
        reap_in_background(c);
        let token = lstart(pg);
        assert!(token.contains(' '), "{token}");
        let p = mark_path(&sd, "t4");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, format!("{pg} Mon Jan  1 00:00:00 2001\n")).unwrap();
        bg::subagent_stop(&input(&stop(json!([]), true)), &sd, Duration::from_millis(100));
        assert!(group_alive(pg), "a wrong start date killed the group");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, format!("{pg} {token}\n")).unwrap();
        bg::subagent_stop(&input(&stop(json!([]), true)), &sd, Duration::from_millis(500));
        wait_dead(pg);
        assert!(!group_alive(pg), "the live leader of the record was not found");
    }

    /// The record `<name>.json` of a call, in the folder of `mark_path`; the mark file is `<name>.pgid`.
    fn call_record(sd: &SessionDir, name: &str) -> PathBuf {
        let p = mark_path(sd, name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p.with_extension("json"), "{}").unwrap();
        p
    }

    #[test] // [plugin-host:165]: `mark` writes only `<session>/bg/<agent>/<u>.pgid` for a call that has a record
    fn bg_mark_writes_only_below_the_agent_folder() {
        let (d, sd) = session();
        let c = group();
        let pg = c.id() as i32;
        reap_in_background(c);
        // Outside the folder of a record, or with a part that is not a name, or with `..`: nothing.
        let elsewhere = d.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("x.json"), "{}").unwrap();
        let bad_agent = sd.root.join("bg").join("a b");
        std::fs::create_dir_all(&bad_agent).unwrap();
        std::fs::write(bad_agent.join("x.json"), "{}").unwrap();
        let dotdot = sd.root.join("bg/a590dc80aeb0c1e6b/../a590dc80aeb0c1e6b");
        std::fs::create_dir_all(dotdot.clone()).unwrap();
        std::fs::write(dotdot.join("x.json"), "{}").unwrap();
        let no_record = mark_path(&sd, "norecord");
        for f in [
            elsewhere.join("x.pgid"),
            bad_agent.join("x.pgid"),
            dotdot.join("x.pgid"),
            no_record.clone(),
            d.path().join("x.pgid"),
            elsewhere.join("x.txt"),
        ] {
            bg::mark_group(&f, pg);
            assert!(!f.exists(), "{} was written", f.display());
        }
        // No folder is made.
        let missing = sd.root.join("bg/zzz/y.pgid");
        bg::mark_group(&missing, pg);
        assert!(!missing.parent().unwrap().exists());
        // The folder of a record: written once, never over a file that exists.
        let ok = call_record(&sd, "u1");
        bg::mark_group(&ok, pg);
        let text = std::fs::read_to_string(&ok).unwrap();
        assert!(text.starts_with(&format!("{pg} ")), "{text}");
        std::fs::write(&ok, "kept\n").unwrap();
        bg::mark_group(&ok, pg);
        assert_eq!(std::fs::read_to_string(&ok).unwrap(), "kept\n");
        // A link in the place of the file is not followed.
        let link = mark_path(&sd, "u2");
        std::fs::write(link.with_extension("json"), "{}").unwrap();
        let target = d.path().join("target");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        bg::mark_group(&link, pg);
        assert!(!target.exists());
        // SAFETY: plain integers; the test's own group.
        unsafe { libc::kill(-pg, libc::SIGKILL) };
    }

    #[test] // D70 item 1: `mark` records nothing in a process group that does not lead its own session
    fn bg_mark_refuses_a_group_that_is_not_a_session() {
        let (_d, sd) = session();
        let p = mark_path(&sd, "t3");
        // The test process is not a session leader's group under cargo test.
        // SAFETY: plain calls.
        let (pg, sid) = unsafe { (libc::getpgid(0), libc::getsid(0)) };
        if pg == sid {
            return;
        }
        bg::mark(&p);
        assert!(!p.exists());
    }
}
