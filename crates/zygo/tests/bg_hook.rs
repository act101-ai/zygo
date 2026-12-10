//! D70 through the binary (session text design T§19): `zygo hook guard` rewrites a subagent's background `Bash` call,
//! the rewritten command runs the original byte for byte and records its process group with `zygo bg-mark`, the first
//! `SubagentStop` is blocked and the second one kills the group.
#![cfg(unix)]

mod common;

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const AGENT: &str = "a590dc80aeb0c1e6b";

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/claude-code/hooks").join(name);
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

/// `zygo hook guard` with `payload` on stdin in the session folder `<home>/s`: its stdout.
fn guard(home: &Path, payload: &Value) -> String {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    cmd.args(["hook", "guard"])
        .env("HOME", home)
        .env("ZYGO_CONFIG", home.join("config.toml"))
        .env("ZYGO_SESSION_DIR", home.join("s"))
        .env("ZYGO_AGENT", "claude-code")
        // The home is a temp folder: no `.git` entry above it (for example `/tmp/.git`) may count as a checkout.
        .env("GIT_CEILING_DIRECTORIES", home.parent().unwrap())
        .current_dir(home);
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    common::write_stdin(child.stdin.take().unwrap(), payload.to_string().as_bytes());
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn home() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("config.toml"), "").unwrap();
    std::fs::create_dir(d.path().join("s")).unwrap();
    d
}

fn pre_tool(home: &Path, cmd: &str, bg: bool) -> Value {
    let mut v = fixture("PreToolUse-Bash-sub.json");
    v["cwd"] = json!(home);
    v["tool_input"] = json!({"command": cmd, "description": "d", "run_in_background": bg});
    v
}

fn updated_command(out: &str) -> Option<String> {
    let v: Value = serde_json::from_str(out).ok()?;
    v["hookSpecificOutput"]["updatedInput"]["command"].as_str().map(str::to_string)
}

/// `sh -c <cmd>` in a new session, as Claude Code starts its `Bash` shell (detached).
fn detached(cmd: &str) -> Command {
    let mut c = Command::new("sh");
    c.args(["-c", cmd]);
    // SAFETY: `setsid` is async-signal-safe; the closure runs between fork and exec.
    unsafe {
        c.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
    }
    c
}

const TRICKY: &str =
    "printf '%s|' \"a'b\" '$HOME' \"$((1+2))\" \"back\\\\slash\" \\\n  `echo tick`\ncat <<'EOF'\nline $1 \"q\" 'z'\nEOF\nprintf 'end\\n'";

#[test] // D70 item 1: the rewritten command prints what the original prints, and records its group
fn bg_rewritten_command_runs_the_original_byte_identical() {
    let h = home();
    let out = guard(h.path(), &pre_tool(h.path(), TRICKY, true));
    let cmd = updated_command(&out).expect("updatedInput");
    assert!(cmd.ends_with(&format!("\n{TRICKY}")), "{cmd}");
    let want = detached(TRICKY).output().unwrap();
    let got = detached(&cmd).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&got.stdout), String::from_utf8_lossy(&want.stdout));
    assert!(got.stderr.is_empty(), "{}", String::from_utf8_lossy(&got.stderr));
    let mark = h.path().join("s/bg").join(AGENT).join("toolu_p3_sub_00_bash.pgid");
    let text = std::fs::read_to_string(&mark).expect("the mark line wrote the group");
    assert!(text.split_whitespace().next().unwrap().parse::<i32>().unwrap() > 1, "{text}");
    // Not in its own session: the mark line records nothing, and the command still runs.
    std::fs::remove_file(&mark).unwrap();
    let plain = Command::new("sh").args(["-c", &cmd]).output().unwrap();
    assert_eq!(plain.stdout, want.stdout);
    // SAFETY: plain calls.
    if unsafe { libc::getpgid(0) != libc::getsid(0) } {
        assert!(!mark.exists());
    }
}

#[test] // D70 item 1: the lead's calls are not rewritten; a subagent's foreground call is ([plugin-host:163])
fn bg_lead_calls_pass_unchanged_and_foreground_calls_are_rewritten() {
    let h = home();
    for bg in [true, false] {
        let mut lead = pre_tool(h.path(), "sleep 1", bg);
        lead.as_object_mut().unwrap().remove("agent_id");
        lead.as_object_mut().unwrap().remove("agent_type");
        assert_eq!(updated_command(&guard(h.path(), &lead)), None);
    }
    assert!(!h.path().join("s/bg").exists());
    let cmd = updated_command(&guard(h.path(), &pre_tool(h.path(), "sleep 1", false))).expect("a foreground call is rewritten");
    assert!(cmd.ends_with("\nsleep 1"), "{cmd}");
    assert!(h.path().join("s/bg").join(AGENT).join("toolu_p3_sub_00_bash.json").is_file());
}

fn group_alive(pg: i32) -> bool {
    // SAFETY: plain integers.
    unsafe { libc::kill(-pg, 0) == 0 }
}

#[test] // D70 items 2 and 3: block at the first stop, kill at the second, records removed
fn bg_first_stop_blocks_second_stop_kills() {
    let h = home();
    let original = "sleep 30 & sleep 30";
    let cmd = updated_command(&guard(h.path(), &pre_tool(h.path(), original, true))).unwrap();
    let mut child = detached(&cmd).stdout(Stdio::null()).spawn().unwrap();
    let pg = child.id() as i32;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    let mark = h.path().join("s/bg").join(AGENT).join("toolu_p3_sub_00_bash.pgid");
    let end = Instant::now() + Duration::from_secs(5);
    while !mark.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(mark.exists());
    let mut stop = fixture("SubagentStop-sub.json");
    stop["cwd"] = json!(h.path());
    stop["background_tasks"] = json!([
        {"id": "bsh1", "type": "shell", "status": "running", "description": "two sleeps", "command": cmd},
        {"id": "lead9", "type": "shell", "status": "running", "description": "lead", "command": "sleep 99"},
    ]);
    let first: Value = serde_json::from_str(&guard(h.path(), &stop)).unwrap();
    assert_eq!(first["decision"], "block");
    assert_eq!(
        first["reason"],
        "zygo: this subagent still has background tasks running:\n- bsh1: two sleeps (sleep 30 & sleep 30)\nStop each background task with your task-stop tool before you finish. A run you must wait for runs in the foreground."
    );
    assert!(group_alive(pg));
    stop["stop_hook_active"] = json!(true);
    let t = Instant::now();
    assert_eq!(guard(h.path(), &stop), "");
    let end = Instant::now() + Duration::from_secs(3);
    while group_alive(pg) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!group_alive(pg), "the group outlived the second stop");
    assert!(t.elapsed() < Duration::from_secs(5));
    assert!(!h.path().join("s/bg").join(AGENT).exists());
}

#[test] // D6 of backlog remediation 7: `zygo hook guard` routes `PostToolUse` to the call-end record of the members
fn bg_post_tool_use_records_the_members_and_prints_nothing() {
    let h = home();
    let mut leader = detached("sleep 30").stdout(Stdio::null()).spawn().unwrap();
    let pg = leader.id() as i32;
    let dir = h.path().join("s/bg").join(AGENT);
    std::fs::create_dir_all(&dir).unwrap();
    // Only the group id of the record counts for the call-end record; the start token is read when the group is reaped.
    std::fs::write(dir.join("toolu_p3_sub_00_bash.pgid"), format!("{pg} x\n")).unwrap();
    let mut post = fixture("PostToolUse-Bash-sub.json");
    post["cwd"] = json!(h.path());
    let out = guard(h.path(), &post);
    let members = std::fs::read_to_string(dir.join("toolu_p3_sub_00_bash.members"));
    let _ = leader.kill();
    let _ = leader.wait();
    assert_eq!(out, "");
    let text = members.expect("the members file");
    assert!(text.lines().any(|l| l.split_whitespace().next() == Some(&pg.to_string())), "{text}");
}
