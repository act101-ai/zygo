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

#[test] // D70 item 1: the lead's calls and foreground calls are not touched, and nothing is recorded
fn bg_lead_and_foreground_calls_are_unchanged() {
    let (_d, sd) = session();
    let mut lead = bash_sub("sleep 9", Some(true));
    lead.as_object_mut().unwrap().remove("agent_id");
    lead.as_object_mut().unwrap().remove("agent_type");
    for v in [lead, bash_sub("sleep 9", Some(false)), bash_sub("sleep 9", None)] {
        let out = bg::pre_tool(HookOutput::None, &input(&v), &sd, Path::new(ZYGO));
        assert!(matches!(out, HookOutput::None), "{v}");
    }
    assert!(!sd.root.join("bg").exists());
    // Another tool with the field is not touched either.
    let mut read = bash_sub("x", Some(true));
    read["tool_name"] = json!("Read");
    assert!(matches!(bg::pre_tool(HookOutput::None, &input(&read), &sd, Path::new(ZYGO)), HookOutput::None));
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
