//! L3: one test per stub behavior of the W§18 preamble. No process-environment change.
#[path = "../../zygo/tests/common/mod.rs"]
mod common;
#[path = "stub_agent/harness.rs"]
mod harness;

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};
use tempfile::TempDir;

const ID: &str = "11111111-1111-4111-8111-111111111111";
const BOUND: Duration = Duration::from_secs(10);

struct Stub {
    child: Child,
    out: PathBuf,
    ctl: PathBuf,
    t: TempDir,
}
impl Drop for Stub {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts `stub-agent` directly in `t`: capture `t/out`, control `t/ctl`, cwd `t/work`, session dir `t/sd` with `token` = `tok-1`.
fn spawn_in(t: TempDir, args: &[&str], control: bool, url: &str) -> Stub {
    let d = |n: &str| {
        let p = t.path().join(n);
        std::fs::create_dir_all(&p).unwrap();
        p
    };
    let (out, ctl, work, sd) = (d("out"), d("ctl"), d("work"), d("sd"));
    std::fs::write(sd.join("token"), "tok-1\n").unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_stub-agent"));
    c.args(args)
        .current_dir(&work)
        .stdin(Stdio::null())
        .env("ZYGO_STUB_OUT", &out)
        .env("ZYGO_STUB_SHELL", harness::shell())
        .env("ZYGO_SESSION", "s-1")
        .env("ZYGO_SESSION_DIR", &sd)
        .env("ZYGO_URL", url)
        .env_remove("ZYGO_STUB_EXIT")
        .env_remove("ZYGO_STUB_CONTROL")
        .env_remove("OPENCODE_CONFIG_DIR")
        .env_remove("ANTHROPIC_MODEL");
    if control {
        c.env("ZYGO_STUB_CONTROL", &ctl);
    }
    #[cfg(unix)] // a test run with SIGINT ignored (a background job) must not give the stub an ignored signal
    unsafe {
        use std::os::unix::process::CommandExt;
        c.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            Ok(())
        });
    }
    Stub { child: c.spawn().unwrap(), out, ctl, t }
}
fn spawn(args: &[&str]) -> Stub {
    spawn_in(tempfile::tempdir().unwrap(), args, true, "")
}

/// Polls every 10 ms until `ctl/done` has `n` lines; panics after `BOUND`.
fn wait_done(ctl: &Path, n: usize) -> Vec<String> {
    let end = Instant::now() + BOUND;
    loop {
        let l: Vec<String> = std::fs::read_to_string(ctl.join("done")).unwrap_or_default().lines().map(String::from).collect();
        if l.len() >= n {
            return l;
        }
        assert!(Instant::now() < end, "done has {l:?}, want {n} lines");
        std::thread::sleep(Duration::from_millis(10));
    }
}
/// Polls `try_wait` every 10 ms; panics after `BOUND`.
fn wait_exit(child: &mut Child) -> ExitStatus {
    let end = Instant::now() + BOUND;
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s;
        }
        assert!(Instant::now() < end, "the stub did not exit");
        std::thread::sleep(Duration::from_millis(10));
    }
}
/// The JSON lines of a file; empty when the file is missing.
fn jsonl(p: &Path) -> Vec<Value> {
    std::fs::read_to_string(p).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn exit_step_ends_the_stub_with_that_code() {
    let t = tempfile::tempdir().unwrap();
    harness::stub_control(&t.path().join("ctl"), "exit 7").unwrap(); // written before the start
    let mut s = spawn_in(t, &[], true, "");
    let pid = s.child.id();
    assert_eq!(wait_exit(&mut s.child).code(), Some(7));
    assert_eq!(wait_done(&s.ctl, 2), [format!("start {pid}"), "exit 7".to_string()]);
    // a second process on the same directory does not run the finished step again
    let t = std::mem::replace(&mut s.t, tempfile::tempdir().unwrap());
    let mut s2 = spawn_in(t, &[], true, "");
    assert_eq!(wait_done(&s2.ctl, 3)[2], format!("start {}", s2.child.id()));
    harness::stub_control(&s2.ctl, "exit 0").unwrap();
    assert_eq!(wait_exit(&mut s2.child).code(), Some(0));
    assert_eq!(wait_done(&s2.ctl, 4)[3], "exit 0");
}

#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn stub_stays_alive_until_a_signal() {
    #[cfg(unix)]
    let sigs = [libc::SIGTERM, libc::SIGINT];
    #[cfg(not(unix))]
    let sigs = [0];
    for sig in sigs {
        let mut s = spawn(&[]);
        wait_done(&s.ctl, 1);
        harness::stub_control(&s.ctl, "hook Stop").unwrap(); // alive: it still serves a step after the start
        wait_done(&s.ctl, 2);
        assert!(s.child.try_wait().unwrap().is_none());
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            assert_eq!(unsafe { libc::kill(s.child.id() as i32, sig) }, 0);
            let st = wait_exit(&mut s.child);
            assert_eq!((st.signal(), st.code()), (Some(sig), None)); // death by the signal, not an exit code (AU73)
        }
        #[cfg(not(unix))]
        {
            let _ = sig;
            s.child.kill().unwrap();
            assert!(!wait_exit(&mut s.child).success());
        }
    }
}

#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn a_step_that_cannot_run_exits_2() {
    for step in ["jump", "hook SessionStart", "hook Stop [1]", "exit x", "request 5"] {
        // `request`: ZYGO_URL is empty
        let mut s = spawn(&[]);
        harness::stub_control(&s.ctl, step).unwrap();
        assert_eq!(wait_exit(&mut s.child).code(), Some(2), "{step}");
        assert_eq!(wait_done(&s.ctl, 1).len(), 1, "{step}"); // only the start line
    }
}

#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn session_argument_is_recorded() {
    for flag in ["--session-id", "--resume", "-s", "--session"] {
        let mut s = spawn_in(tempfile::tempdir().unwrap(), &["--model", "x", flag, ID], false, "");
        assert_eq!(wait_exit(&mut s.child).code(), Some(0));
        let v: Value = serde_json::from_slice(&std::fs::read(s.out.join("session-arg.json")).unwrap()).unwrap();
        assert_eq!(v, json!({"flag": flag, "id": ID}));
    }
    let mut s = spawn_in(tempfile::tempdir().unwrap(), &["--model", "x"], false, "");
    assert_eq!(wait_exit(&mut s.child).code(), Some(0));
    assert!(!s.out.join("session-arg.json").exists());
}

/// The `session-arg.json` record of a capture-mode stub started with `args`: `(flag, id)`, or `None` when it is not written.
fn recorded(args: &[&str]) -> Option<(String, String)> {
    let mut s = spawn_in(tempfile::tempdir().unwrap(), args, false, "");
    assert_eq!(wait_exit(&mut s.child).code(), Some(0), "{args:?}");
    let v: Value = serde_json::from_slice(&std::fs::read(s.out.join("session-arg.json")).ok()?).unwrap();
    Some((v["flag"].as_str().unwrap().to_string(), v["id"].as_str().unwrap().to_string()))
}
fn pair(flag: &str, id: &str) -> Option<(String, String)> {
    Some((flag.to_string(), id.to_string()))
}

#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn session_argument_after_double_dash_is_a_prompt_word() {
    // FIX-13 round 2 R1, as the launcher's has_session_arg
    for args in [&["--", "--resume=x"][..], &["--", "--resume", "x"], &["--model", "x", "--", "--session-id=U1"]] {
        assert_eq!(recorded(args), None, "{args:?}");
    }
    assert_eq!(recorded(&["--resume=U1", "--", "--session-id=U2"]), pair("--resume", "U1"));
    let t = tempfile::tempdir().unwrap();
    let set = settings(t.path());
    let s = spawn_in(t, &["--settings", set.as_str(), "--", "--resume=x"], true, "");
    wait_done(&s.ctl, 1);
    let own = format!("00000000-0000-4000-8000-{:012x}", s.child.id());
    let h = jsonl(&s.out.join("hooks.jsonl"));
    assert_eq!(h.len(), 1);
    assert_cat(&h[0], "SessionStart", &input(&s, "SessionStart", &own, json!({"source": "startup"})));
}

#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn split_session_flag_followed_by_a_flag_has_no_id() {
    // FIX-13 round 2 R2
    assert_eq!(recorded(&["--resume", "--model", "x"]), None);
    assert_eq!(recorded(&["-s", "-m", "x"]), None);
    assert_eq!(recorded(&["--resume", "--model", "x", "--session-id", "U2"]), pair("--session-id", "U2"));
}

#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn one_token_session_argument_filters() {
    // FIX-13 D1, D2; round 2 R3
    assert_eq!(recorded(&["--session-id=", "--session-id=U2"]), pair("--session-id", "U2")); // an empty = value is no id
    assert_eq!(recorded(&["-s=x"]), None); // -s has no = form
    assert_eq!(recorded(&["--resume=a=b"]), pair("--resume", "a=b")); // the id is the text after the first =
    assert_eq!(recorded(&["--model", "x", "--resume"]), None); // a trailing split flag has no next token
    assert_eq!(recorded(&["--session=ses_1"]), pair("--session", "ses_1")); // OpenCode's one-token resume (AU3)
    assert_eq!(recorded(&["--session=-x"]), pair("--session", "-x"));
    assert_eq!(recorded(&["--session="]), None);
}

/// `cat` prints the hook's stdin, so `out` in `hooks.jsonl` is what the hook process received.
fn settings(dir: &Path) -> String {
    let cat = json!([{"hooks": [{"type": "command", "command": "cat"}]}]);
    let mut hooks = serde_json::Map::new();
    for e in ["SessionStart", "UserPromptSubmit", "Stop", "StopFailure", "SubagentStart", "SubagentStop"] {
        hooks.insert(e.into(), cat.clone());
    }
    hooks.insert(
        "PreToolUse".into(),
        json!([
            {"matcher": "Edit|Write", "hooks": [{"type": "command", "command": "echo no"}]},
            {"matcher": "Agent", "hooks": [{"type": "command", "command": "cat"}]},
            {"matcher": "*", "hooks": [{"type": "command", "command": "echo star"}]},
        ]),
    );
    let p = dir.join("settings.json");
    std::fs::write(&p, json!({"hooks": hooks}).to_string()).unwrap();
    p.to_string_lossy().into_owned()
}
/// The input the stub must send: the common keys plus `extra`.
fn input(s: &Stub, event: &str, id: &str, extra: Value) -> Value {
    let mut v = json!({"session_id": id, "transcript_path": s.out.join("transcript.jsonl").to_string_lossy(),
        "cwd": std::fs::read_to_string(s.out.join("cwd.txt")).unwrap(), "hook_event_name": event});
    v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    v
}
/// One `cat` call: the record holds `want`, and the hook process received exactly `want`.
fn assert_cat(line: &Value, event: &str, want: &Value) {
    assert_eq!((&line["event"], &line["command"], &line["code"], &line["input"]), (&json!(event), &json!("cat"), &json!(0), want));
    assert_eq!(&serde_json::from_str::<Value>(line["out"].as_str().unwrap()).unwrap(), want);
}

#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn session_start_hook_gets_the_session_id() {
    for (args, source) in [(vec!["--session-id", ID], "startup"), (vec!["--resume", ID], "resume"), (vec![], "startup")] {
        let t = tempfile::tempdir().unwrap();
        let set = settings(t.path());
        let mut a = args.clone();
        a.extend(["--settings", set.as_str()]);
        let s = spawn_in(t, &a, true, "");
        wait_done(&s.ctl, 1); // `start` is written after the SessionStart hooks
        let own = format!("00000000-0000-4000-8000-{:012x}", s.child.id());
        let id = if args.is_empty() { own.as_str() } else { ID };
        let h = jsonl(&s.out.join("hooks.jsonl"));
        assert_eq!(h.len(), 1);
        assert_cat(&h[0], "SessionStart", &input(&s, "SessionStart", id, json!({"source": source})));
    }
}

/// Through the real launcher and the settings that `ClaudeCode` generates: the `zygo` of the rig is a stub copy that prints its argv.
#[test]
fn launched_member_calls_the_generated_session_start_hook_and_returns_the_exit_step() {
    use harness::*;
    let rig = rig();
    let ctl = rig.root.join("ctl");
    stub_control(&ctl, "exit 7").unwrap();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.args = vec!["--session-id".into(), ID.into()];
        o.env.0.push(("ZYGO_STUB_CONTROL".into(), ctl.clone().into_os_string()));
        o.env.0.push(("ZYGO_STUB_SHELL".into(), shell().into_os_string()));
    });
    assert_eq!(r.code, 7, "{}", r.stderr);
    assert_eq!(r.cap.session_arg, Some(("--session-id".to_string(), ID.to_string())));
    assert!(r.cap.shell.is_empty()); // control mode: no shell.json
    let h = jsonl(&rig.root.join("out/hooks.jsonl"));
    assert_eq!(h.len(), 1);
    assert_eq!((&h[0]["event"], &h[0]["out"], &h[0]["code"]), (&json!("SessionStart"), &json!("hook session-start"), &json!(0)));
    assert_eq!(h[0]["command"], format!("{} hook session-start", spec_quote(&rig.zygo)));
    assert_eq!((&h[0]["input"]["session_id"], &h[0]["input"]["source"]), (&json!(ID), &json!("startup")));
}

/// Sends `hook <event>` and then `step2`; returns the stub and the hook records after the SessionStart one.
fn emit(event: &str, step2: &str) -> (Stub, Vec<Value>) {
    let t = tempfile::tempdir().unwrap();
    let set = settings(t.path());
    let s = spawn_in(t, &["--session-id", ID, "--settings", set.as_str()], true, "");
    harness::stub_control(&s.ctl, &format!("hook {event}")).unwrap();
    harness::stub_control(&s.ctl, step2).unwrap();
    let done = wait_done(&s.ctl, 3); // each line is written after its hooks returned
    assert_eq!(done[1..], [format!("hook {event}"), step2.to_string()]);
    let h = jsonl(&s.out.join("hooks.jsonl"))[1..].to_vec();
    (s, h)
}
fn sub() -> Value {
    json!({"agent_id": "stub-sub-1", "agent_type": "claude"})
}
fn stop() -> Value {
    json!({"stop_hook_active": false, "background_tasks": []})
}
fn merged(a: Value, b: Value) -> Value {
    let mut a = a;
    a.as_object_mut().unwrap().extend(b.as_object().unwrap().clone());
    a
}

#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn user_prompt_submit_hook_on_request() {
    let (s, h) = emit("UserPromptSubmit", r#"hook UserPromptSubmit {"prompt":"/zygo:status"}"#);
    assert_eq!(h.len(), 2);
    assert_cat(&h[0], "UserPromptSubmit", &input(&s, "UserPromptSubmit", ID, json!({"prompt": "stub prompt"})));
    assert_cat(&h[1], "UserPromptSubmit", &input(&s, "UserPromptSubmit", ID, json!({"prompt": "/zygo:status"})));
}
#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn pre_tool_use_agent_hook_on_request() {
    let agent = json!({"tool_name": "Agent", "tool_use_id": "toolu_stub",
        "tool_input": {"description": "stub", "prompt": "stub", "subagent_type": "claude", "run_in_background": false}});
    let (s, h) = emit("PreToolUse", r#"hook PreToolUse {"tool_name":"Write"}"#);
    // `Agent`: the `Agent` entry and the `*` entry, in settings order; `Write`: the `Edit|Write` entry and the `*` entry
    assert_eq!(h.len(), 4);
    assert_cat(&h[0], "PreToolUse", &input(&s, "PreToolUse", ID, agent));
    assert_eq!((&h[1]["command"], &h[1]["out"]), (&json!("echo star"), &json!("star")));
    assert_eq!((&h[2]["command"], &h[2]["out"]), (&json!("echo no"), &json!("no")));
    assert_eq!((&h[3]["command"], &h[3]["input"]["tool_name"]), (&json!("echo star"), &json!("Write")));
}
#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn stop_hook_on_request() {
    let (s, h) = emit("Stop", r#"hook Stop {"agent_id":"a1","background_tasks":[{"id":"t1"}]}"#);
    assert_eq!(h.len(), 2);
    assert_cat(&h[0], "Stop", &input(&s, "Stop", ID, stop()));
    assert_cat(&h[1], "Stop", &input(&s, "Stop", ID, json!({"stop_hook_active": false, "agent_id": "a1", "background_tasks": [{"id": "t1"}]})));
}
#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn stop_failure_hook_on_request() {
    let (s, h) = emit("StopFailure", "hook StopFailure {}");
    assert_eq!(h.len(), 2);
    assert_cat(&h[0], "StopFailure", &input(&s, "StopFailure", ID, json!({})));
    assert_cat(&h[1], "StopFailure", &input(&s, "StopFailure", ID, json!({})));
}
#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn subagent_start_hook_on_request() {
    let (s, h) = emit("SubagentStart", r#"hook SubagentStart {"agent_id":"a2","agent_type":"zygo-code"}"#);
    assert_eq!(h.len(), 2);
    assert_cat(&h[0], "SubagentStart", &input(&s, "SubagentStart", ID, sub()));
    assert_cat(&h[1], "SubagentStart", &input(&s, "SubagentStart", ID, json!({"agent_id": "a2", "agent_type": "zygo-code"})));
}
#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn subagent_stop_hook_on_request() {
    let (s, h) = emit("SubagentStop", r#"hook SubagentStop {"agent_id":"a2"}"#);
    assert_eq!(h.len(), 2);
    assert_cat(&h[0], "SubagentStop", &input(&s, "SubagentStop", ID, merged(sub(), stop())));
    assert_cat(&h[1], "SubagentStop", &input(&s, "SubagentStop", ID, merged(merged(sub(), stop()), json!({"agent_id": "a2"}))));
}

#[test]
#[ignore = "timing: 10 s test bound on the stub-agent process"]
fn model_request_goes_to_the_proxy_and_stays_open() {
    use std::io::{Read, Write};
    use std::sync::mpsc::channel;
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", l.local_addr().unwrap()); // `ZYGO_URL` ends with `/`, as `Url::to_string` gives it
    let (req_tx, req_rx) = channel::<String>();
    let (go_tx, go_rx) = channel::<()>();
    let server = std::thread::spawn(move || {
        let (mut c, _) = l.accept().unwrap();
        let (mut buf, mut b) = (Vec::new(), [0u8; 4096]);
        let text = loop {
            // headers, then `content-length` body bytes
            let n = c.read(&mut b).unwrap();
            assert!(n > 0, "the stub closed the request early");
            buf.extend_from_slice(&b[..n]);
            let t = String::from_utf8_lossy(&buf).into_owned();
            if let Some((head, body)) = t.split_once("\r\n\r\n") {
                let len: usize = head.lines().find_map(|h| h.strip_prefix("content-length: ")).unwrap().parse().unwrap();
                if body.len() >= len {
                    break t;
                }
            }
        };
        // The reply starts (the status is with the stub) and is held: the stream does not end until the test releases it.
        c.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n").unwrap();
        c.flush().unwrap();
        req_tx.send(text).unwrap(); // the event: the request is here and its reply is held
        go_rx.recv().unwrap();
        c.write_all(b"data: {}\n\n").unwrap();
    });
    let mut s = spawn_in(tempfile::tempdir().unwrap(), &[], true, &url);
    let start = format!("start {}", s.child.id());
    harness::stub_control(&s.ctl, "request 20000").unwrap();
    // Bounded wait for the held state. All that the stub wrote before it sent the request is on disk now.
    let req = req_rx.recv_timeout(BOUND).unwrap();
    let open = |s: &mut Stub| {
        assert_eq!(wait_done(&s.ctl, 1), std::slice::from_ref(&start), "the request step is finished while its reply is held");
        assert!(jsonl(&s.out.join("requests.jsonl")).is_empty());
        assert!(s.child.try_wait().unwrap().is_none(), "the stub ended while its reply is held");
    };
    open(&mut s);
    let (head, body) = req.split_once("\r\n\r\n").unwrap();
    let lines: Vec<&str> = head.split("\r\n").collect();
    assert_eq!(lines[0], "POST /anthropic/v1/messages HTTP/1.1");
    for h in ["content-type: application/json", "anthropic-version: 2023-06-01", "x-zygo-session: s-1", "x-api-key: tok-1", "connection: close"] {
        assert!(lines.contains(&h), "{h} not in {lines:?}");
    }
    assert_eq!(
        serde_json::from_str::<Value>(body).unwrap(),
        json!({"model": "lead", "max_tokens": 1, "stream": true, "messages": [{"role": "user", "content": "stub hold 20000"}]})
    );
    open(&mut s); // still open at the last moment before the release
    go_tx.send(()).unwrap();
    assert_eq!(wait_done(&s.ctl, 2)[1], "request 20000");
    assert_eq!(jsonl(&s.out.join("requests.jsonl")), [json!({"hold_ms": 20000, "status": 200})]);
    server.join().unwrap();
}

#[test]
fn common_stub_agent_is_the_built_binary() {
    let built = Path::new(env!("CARGO_BIN_EXE_stub-agent")).canonicalize().unwrap();
    assert_eq!(common::stub_agent().canonicalize().unwrap(), built);
    assert_eq!(common::stub_agent_in(built.parent().unwrap()).unwrap().canonicalize().unwrap(), built);
}
#[test]
fn common_stub_agent_names_the_build_command_when_missing() {
    let t = tempfile::tempdir().unwrap();
    let e = common::stub_agent_in(t.path()).unwrap_err();
    assert!(e.contains("cargo build -p zygo-launch --bin stub-agent"), "{e}");
    assert!(e.contains(&t.path().join(format!("stub-agent{}", std::env::consts::EXE_SUFFIX)).display().to_string()), "{e}");
}
// ---- Automatic enlistment at the launcher (E§11 steps 4 and 5; E§5.2-E§5.5, E§7.2, E§8) ----
//
// The launch gets the checkout in `LaunchOpts.enlist_at`, as the direct start of `zygo claude` gives it: the rig
// folder `work` with the common dir `work/.git`. No git call, no tmux call and no real agent: the agent is the stub.

mod enlisted {
    use super::harness::{self, Rig, CLAUDE_VERSION};
    use serde_json::{json, Value};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};
    use zygo_core::session_view::Member;
    use zygo_launch::launcher::NotMember;
    use zygo_launch::LaunchOpts;
    use zygo_workspace::enlist::{name_candidates, Found};
    use zygo_workspace::identity::{valid_pane_key, workspace_id};
    use zygo_workspace::mail::{mail_dir, store as mail_store};
    use zygo_workspace::state::{Launch, MemberRecord, MemberState, Phase, Store, Workspace};

    const ID: &str = "11111111-1111-4111-8111-111111111111";
    /// A zygo session with no session folder: its launcher is not live.
    const DEAD: &str = "01JCCCCCCCCCCCCCCCCCCCCCCC";
    const KEY: &str = "kaaaaaaaa";
    const NOT_IN: &str = "zygo: this session is not in the workspace: ";
    const START_BOUND: Duration = Duration::from_secs(30);

    fn common_dir(rig: &Rig) -> PathBuf {
        rig.cwd.join(".git")
    }

    fn ws_id(rig: &Rig) -> String {
        workspace_id(&common_dir(rig))
    }

    fn store(rig: &Rig) -> Store {
        Store::open(&rig.paths, &ws_id(rig))
    }

    fn kind() -> zygo_core::Agent {
        "claude-code".parse().unwrap()
    }

    /// The options of a direct start, as `launch_hand` sets them: `state_seen` as the direct start reads it.
    fn direct(rig: &Rig, o: &mut LaunchOpts) {
        let state_seen = !matches!(store(rig).read(), Ok(None));
        o.enlist = true;
        o.enlist_at = Some(Found { top: rig.cwd.clone(), common_dir: common_dir(rig), main_root: rig.cwd.clone(), state_seen });
    }

    /// A direct start of Claude Code with the capture stub.
    fn launch(rig: &Rig, tweak: impl FnOnce(&mut LaunchOpts)) -> harness::Run {
        harness::launch(rig, &harness::claude(rig), CLAUDE_VERSION, |o| {
            direct(rig, o);
            tweak(o);
        })
    }

    /// A direct start with the control stub of `rig/ctl/<name>`: `during` runs while the agent runs (after its start
    /// line), then the stub exits 0, also when `during` panics (its panic comes after the launch returned). Panics with
    /// the launch lines when the stub did not start.
    fn running<T>(rig: &Rig, name: &str, tweak: impl FnOnce(&mut LaunchOpts) + Send, during: impl FnOnce() -> T) -> (harness::Run, T) {
        let ctl = rig.root.join("ctl").join(name);
        std::thread::scope(|s| {
            let ctl2 = ctl.clone();
            let h = s.spawn(move || {
                launch(rig, |o| {
                    o.env.0.push(("ZYGO_STUB_CONTROL".into(), ctl2.into_os_string()));
                    o.env.0.push(("ZYGO_STUB_SHELL".into(), harness::shell().into_os_string()));
                    tweak(o);
                })
            });
            let started = harness::stub_started(&ctl, START_BOUND).is_some();
            let t = started.then(|| std::panic::catch_unwind(std::panic::AssertUnwindSafe(during)));
            harness::stub_control(&ctl, "exit 0").unwrap();
            let r = h.join().unwrap();
            assert!(started, "the stub did not start: {}", r.stderr);
            match t {
                Some(Ok(v)) => (r, v),
                Some(Err(p)) => std::panic::resume_unwind(p),
                None => unreachable!(),
            }
        })
    }

    /// The JSON file `name` of the stub capture folder while the stub runs.
    fn captured(rig: &Rig, name: &str) -> Value {
        serde_json::from_slice(&std::fs::read(rig.root.join("out").join(name)).unwrap()).unwrap()
    }

    fn view(r: &harness::Run) -> Value {
        serde_json::from_str(&r.cap.session["view.json"]).unwrap()
    }

    /// One write of the state of the rig: a workspace `app` in `phase`, then `members`.
    fn seed(rig: &Rig, phase: Phase, members: &[(&str, MemberRecord)]) -> Workspace {
        let (cd, root, sock) = (common_dir(rig), rig.cwd.clone(), rig.root.join("tmux/s"));
        store(rig)
            .update(Duration::from_secs(5), &mut |w| {
                w.name = "app".into();
                w.tmux_session = "zygo-app".into();
                w.common_dir = cd.clone();
                w.main_root = root.clone();
                w.loadout = "solo".into();
                w.phase = phase;
                if phase == Phase::Up {
                    w.tmux_socket = Some(sock.clone());
                }
                for (k, m) in members {
                    w.members.insert((*k).into(), m.clone());
                }
                Ok(())
            })
            .unwrap()
    }

    /// The first derived name of the workspace named `ws_name`.
    fn derived(rig: &Rig, ws_name: &str) -> String {
        name_candidates(ws_name, &ws_id(rig)).remove(0)
    }

    /// The record of a direct member with a derived name of the seeded state `app`, whose launcher is not live (a stale
    /// record), in `state`.
    fn stale(rig: &Rig, state: MemberState) -> MemberRecord {
        let mut r = MemberRecord::new(kind());
        r.direct = true;
        r.name = Some(derived(rig, "app"));
        r.name_derived = true;
        r.state = state;
        r.zygo_session = Some(DEAD.into());
        r.agent_session = Some("c-1".into());
        r
    }

    /// One unread message to the member name `to`, from the operator.
    fn mail_to(rig: &Rig, to: &str) {
        let ws = store(rig).read().unwrap().unwrap();
        let d = zygo_workspace::mail::Delivery::begin(&zygo_workspace::state::Store::open(&rig.paths, &ws.id), zygo_workspace::mail::MAIL_LOCK_WAIT)
            .unwrap();
        let sender = zygo_workspace::mail::names::sender(d.workspace(), None);
        let targets = zygo_workspace::mail::names::resolve(d.workspace(), to, None).unwrap();
        let ids: Vec<String> = targets
            .into_iter()
            .map(|t| {
                let label = t.name.unwrap_or_else(|| t.key.clone());
                let m = zygo_workspace::mail::Message::new(&sender, &label, "hello", "the body", SystemTime::now()).unwrap();
                d.deliver(&t.key, &label, &m, zygo_config::MailConfig::default().max_unread).unwrap();
                m.id
            })
            .collect();
        assert_eq!(ids.len(), 1);
    }

    fn unread(rig: &Rig, key: &str) -> usize {
        mail_store::unread(&mail_dir(&rig.paths, &ws_id(rig)), key).unwrap()
    }

    fn retained_unread(rig: &Rig) -> usize {
        let retained = mail_dir(&rig.paths, &ws_id(rig)).join("retained");
        if !retained.exists() {
            return 0;
        }
        std::fs::read_dir(retained).unwrap().map(|owner| std::fs::read_dir(owner.unwrap().path()).unwrap().count()).sum()
    }

    fn state_bytes(rig: &Rig) -> Vec<u8> {
        std::fs::read(store(rig).dir().join("workspace.json")).unwrap()
    }

    // -- Step 4: the member of the direct start, on the structure of `main` (`LaunchOpts.enlist`, `enlist::join_at`) --

    #[test] // E§5.4 items 1 and 2: the view has the marker and the agent gets ZYGO_WORKSPACE and ZYGO_PANE of the member
    fn enlist_set_member_gives_the_view_and_the_environment_the_new_member() {
        let rig = harness::rig();
        let r = launch(&rig, |_| {});
        assert_eq!(r.code, 0, "{}", r.stderr);
        let key = r.cap.env.get("ZYGO_PANE").cloned().unwrap_or_default();
        assert!(valid_pane_key(&key), "{key:?}");
        assert_eq!(r.cap.env.get("ZYGO_WORKSPACE"), Some(&ws_id(&rig)));
        assert_eq!(view(&r)["workspace"]["member"], json!({"ws_id": ws_id(&rig), "pane": key, "name": derived(&rig, "work"), "direct": true}));
        // E§5.4 item 3: the member hooks.
        assert!(r.cap.settings.to_string().contains("workspace --event"), "{}", r.cap.settings);
    }

    #[test] // E§6: the member of the direct start is no error: no line that a plain launch does not print
    fn enlist_set_member_writes_no_error_line() {
        let rig = harness::rig();
        let plain = harness::launch(&rig, &harness::claude(&rig), CLAUDE_VERSION, |_| {});
        let r = launch(&rig, |_| {});
        assert_eq!((r.code, plain.code), (0, 0), "{}", r.stderr);
        assert!(r.cap.env.contains_key("ZYGO_PANE"));
        assert_eq!(r.stderr, plain.stderr);
    }

    #[test] // AU34: a `NotMember` callback still makes the launch a v1 launch
    fn enlist_not_member_still_drops_the_member() {
        let rig = harness::rig();
        let r = harness::launch(&rig, &harness::claude(&rig), CLAUDE_VERSION, |o| {
            o.member = Some(Member { ws_id: ws_id(&rig), pane: KEY.into(), name: Some("lead".into()), ..Default::default() });
            o.on_session = Some(Box::new(|_, _, _, _, _| Err(anyhow::Error::new(NotMember("not saved".into())))));
        });
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert!(!r.cap.env.contains_key("ZYGO_PANE") && !r.cap.env.contains_key("ZYGO_WORKSPACE"), "{:?}", r.cap.env);
        assert!(view(&r)["workspace"].is_null());
        assert!(!store(&rig).dir().exists());
    }

    // -- Step 5: the direct start --

    #[test] // E§5.2: no state: the write makes it, phase down, no tmux session, `auto_enlisted`
    fn enlist_first_start_makes_a_down_state_with_auto_enlisted() {
        let rig = harness::rig();
        assert!(!store(&rig).dir().exists());
        let (r, ws) = running(&rig, "a", |_| {}, || store(&rig).read().unwrap().unwrap());
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert_eq!((ws.name.as_str(), ws.tmux_session.as_str(), ws.phase, ws.tmux_socket.clone()), ("work", "zygo-work", Phase::Down, None));
        assert_eq!((ws.common_dir.clone(), ws.main_root.clone(), ws.auto_enlisted), (common_dir(&rig), rig.cwd.clone(), true));
        assert!(ws.panes.is_empty() && ws.windows.is_empty() && ws.loadout.is_empty());
        assert_eq!(ws.members.len(), 1);
        assert!(ws.members.values().all(|m| m.direct && m.state == MemberState::Running));
        // The end removes the record; the state stays.
        let after = store(&rig).read().unwrap().unwrap();
        assert!(after.members.is_empty() && after.auto_enlisted);
    }

    #[test] // E§5.2: a state that reads is used as it is, in each phase
    fn enlist_start_keeps_an_existing_state_and_its_phase() {
        let rig = harness::rig();
        for (phase, next) in [(Phase::Up, 1), (Phase::Down, 2)] {
            let mut before = seed(&rig, phase, &[]);
            let r = launch(&rig, |_| {});
            assert_eq!(r.code, 0, "{}", r.stderr);
            assert_eq!(r.cap.env.get("ZYGO_WORKSPACE"), Some(&ws_id(&rig)), "{phase:?}");
            let name = name_candidates("app", &ws_id(&rig)).remove(next - 1);
            assert_eq!(view(&r)["workspace"]["member"]["name"], json!(name));
            let mut after = store(&rig).read().unwrap().unwrap();
            // Only the name counter moved.
            assert_eq!(after.name_next, next as u64);
            before.name_next = next as u64;
            after.name_next = next as u64;
            assert_eq!(after, before, "{phase:?}");
            assert!(!after.auto_enlisted);
        }
    }

    #[test] // E§5.5, E AU12: the record holds `launch = { kind, events_off }`, `pending`, `config_dir` and `program`
    fn enlist_direct_record_holds_kind_and_events_off_only() {
        let rig = harness::rig();
        let cfg_env = kind().spec().config_dir_env.unwrap();
        let (r, (ws, env)) = running(
            &rig,
            "a",
            |o| {
                o.args = vec!["--bare".into(), "--model".into(), "x".into()];
                o.env.0.push((cfg_env.into(), "cfg".into()));
                // A§5.4: an `anthropic` key keeps the launch in key mode, where `--bare` is no refusal.
                o.env.0.push(("ANTHROPIC_API_KEY".into(), ["stub", "key"].join("-").into()));
            },
            || (store(&rig).read().unwrap().unwrap(), captured(&rig, "env.json")),
        );
        assert_eq!(r.code, 0, "{}", r.stderr);
        let m = &ws.members[env["ZYGO_PANE"].as_str().unwrap()];
        let session = env["ZYGO_SESSION"].as_str().unwrap();
        assert_eq!(m.launch, Launch { events_off: true, ..Launch::new(kind()) });
        assert!(m.launch.args.is_empty());
        let p = m.pending.clone().unwrap();
        assert_eq!((p.zygo_session.as_str(), p.agent_session.clone(), m.zygo_session.as_deref()), (session, None, Some(session)));
        assert_eq!((m.config_dir.clone(), m.program.clone()), (Some(rig.cwd.join("cfg")), Some(rig.bin.join("claude"))));
        assert_eq!((m.state, m.direct, m.name_derived, m.name.as_deref()), (MemberState::Running, true, true, Some(derived(&rig, "work").as_str())));
        assert!(m.dropped_flags.is_empty() && m.overrides.is_none() && m.launch.definition.is_none());
        // With no events-off flag: `events_off` is absent.
        let (_, ws) = running(&rig, "b", |_| {}, || store(&rig).read().unwrap().unwrap());
        assert!(ws.members.values().all(|m| m.launch == Launch::new(kind())));
    }

    #[test] // E§5.4: no pre-assigned session id; the arguments stay as typed
    fn enlist_direct_arguments_are_as_typed() {
        let rig = harness::rig();
        let r = launch(&rig, |o| o.args = vec!["--model".into(), "x".into()]);
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert!(r.cap.env.contains_key("ZYGO_PANE"));
        assert_eq!(r.cap.session_arg, None);
        assert!(r.cap.argv.windows(2).any(|w| w == ["--model", "x"]), "{:?}", r.cap.argv);
        let r = launch(&rig, |o| o.args = vec!["--resume".into(), ID.into()]);
        assert_eq!(r.cap.session_arg, Some(("--resume".to_string(), ID.to_string())));
        assert_eq!(r.cap.argv.iter().filter(|a| ["--resume", "--session-id"].contains(&a.as_str())).count(), 1, "{:?}", r.cap.argv);
    }

    /// The entries of `dir` whose name starts with `snapshot`.
    fn snapshot_files(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("snapshot"))
            .collect()
    }

    #[test] // E§5.4: no results link (AU16) and no snapshot
    fn enlist_direct_start_makes_no_results_link_and_no_snapshot() {
        let rig = harness::rig();
        let (r, (sd, key, snaps)) = running(
            &rig,
            "a",
            |_| {},
            || {
                let env = captured(&rig, "env.json");
                (
                    PathBuf::from(env["ZYGO_SESSION_DIR"].as_str().unwrap()),
                    env["ZYGO_PANE"].as_str().unwrap().to_string(),
                    snapshot_files(store(&rig).dir()),
                )
            },
        );
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert!(!std::fs::symlink_metadata(sd.join("results")).is_ok_and(|m| m.file_type().is_symlink()));
        assert!(!rig.paths.workspace_cache_dir().join(ws_id(&rig)).join("results").join(&key).exists());
        assert_eq!(snaps, Vec::<String>::new());
        assert_eq!(snapshot_files(store(&rig).dir()), Vec::<String>::new());
    }

    #[test] // A new session cannot access a stale session's retained mail.
    fn enlist_start_takes_no_mailbox_of_a_stale_record() {
        let rig = harness::rig();
        seed(&rig, Phase::Down, &[(KEY, stale(&rig, MemberState::Running))]);
        mail_to(&rig, &derived(&rig, "app"));
        let (r, (ws, new_unread)) = running(
            &rig,
            "a",
            |_| {},
            || {
                let ws = store(&rig).read().unwrap().unwrap();
                let key = captured(&rig, "env.json")["ZYGO_PANE"].as_str().unwrap().to_string();
                (ws, unread(&rig, &key))
            },
        );
        assert_eq!(r.code, 0, "{}", r.stderr);
        let key = r.cap.env.get("ZYGO_PANE").cloned().unwrap();
        assert_ne!(key, KEY);
        let m = &ws.members[&key];
        let second = name_candidates("app", &ws_id(&rig)).remove(1);
        assert_eq!((m.agent_session.clone(), m.state, m.name.as_deref()), (None, MemberState::Running, Some(second.as_str())));
        assert_eq!(m.zygo_session.as_deref(), r.cap.env.get("ZYGO_SESSION").map(String::as_str));
        // Retirement closes the address and retains unread mail for the old session, not its replacement.
        assert!(!ws.members.contains_key(KEY));
        assert_eq!(new_unread, 0);
        assert_eq!(unread(&rig, KEY), 0);
        assert_eq!(retained_unread(&rig), 1);
    }

    #[test] // E§5.3: an explicit name that is held stops the launch; nothing starts and nothing is written
    fn enlist_held_explicit_name_stops_the_launch() {
        let rig = harness::rig();
        let mut pane = MemberRecord::new(kind());
        pane.name = Some("elena".into());
        pane.state = MemberState::Running;
        seed(&rig, Phase::Down, &[(KEY, pane)]);
        let before = state_bytes(&rig);
        let r = launch(&rig, |o| o.enlist_name = Some("elena".into()));
        assert_eq!(r.code, 1, "{}", r.stderr);
        assert!(r.stderr.ends_with(&format!("zygo: name elena belongs to pane {KEY}; nothing started\n")), "{}", r.stderr);
        assert!(!r.outcome.spawned && r.cap.argv.is_empty());
        assert_eq!(state_bytes(&rig), before);
    }

    #[test] // E§5.5: at the exit with no unread mail, the record and then the maildir go
    fn enlist_exit_with_no_unread_mail_removes_the_record_and_the_maildir() {
        let rig = harness::rig();
        let (r, key) = running(
            &rig,
            "a",
            |_| {},
            || {
                let key = captured(&rig, "env.json")["ZYGO_PANE"].as_str().unwrap().to_string();
                for d in ["new", "cur", "tmp"] {
                    std::fs::create_dir_all(mail_dir(&rig.paths, &ws_id(&rig)).join(&key).join(d)).unwrap();
                }
                key
            },
        );
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert!(!store(&rig).read().unwrap().unwrap().members.contains_key(&key));
        assert!(!mail_dir(&rig.paths, &ws_id(&rig)).join(&key).exists());
    }

    #[test] // Exit closes the active mailbox and retains unread mail privately.
    fn enlist_exit_with_unread_mail_retains_it_privately() {
        let rig = harness::rig();
        seed(&rig, Phase::Down, &[]);
        let (r, key) = running(
            &rig,
            "a",
            |_| {},
            || {
                let env = captured(&rig, "env.json");
                let key = env["ZYGO_PANE"].as_str().unwrap().to_string();
                mail_to(&rig, &derived(&rig, "app"));
                assert_eq!(unread(&rig, &key), 1);
                key
            },
        );
        assert_eq!(r.code, 0, "{}", r.stderr);
        // The session identity design replaces ended active mailboxes with private retention.
        assert!(!store(&rig).read().unwrap().unwrap().members.contains_key(&key));
        assert_eq!(unread(&rig, &key), 0);
        assert_eq!(retained_unread(&rig), 1);
    }

    #[test] // A failed launch removes its new record and keeps retired mail.
    fn enlist_agent_not_spawned_keeps_retired_mail() {
        let rig = harness::rig();
        seed(&rig, Phase::Down, &[(KEY, stale(&rig, MemberState::Running))]);
        mail_to(&rig, &derived(&rig, "app"));
        zygo_workspace::mail::retire(&store(&rig), KEY, DEAD).unwrap();
        let mut old = store(&rig).read().unwrap().unwrap().members[KEY].clone();
        old.state = MemberState::Ended;
        seed(&rig, Phase::Down, &[(KEY, old.clone())]);
        assert_eq!(unread(&rig, KEY), 0);
        assert_eq!(retained_unread(&rig), 1);
        // The managed settings turn hooks off: the preflight stops the launch before the spawn (exit 2).
        std::fs::write(rig.root.join("managed-settings.json"), r#"{"disableAllHooks": true}"#).unwrap();
        let r = launch(&rig, |o| o.enlist_name = Some(derived(&rig, "app")));
        assert_eq!(r.code, 2, "{}", r.stderr);
        assert!(!r.outcome.spawned);
        // The stale record is swept, not taken over; rollback removes the new record.
        assert!(store(&rig).read().unwrap().unwrap().members.is_empty());
        assert_eq!(unread(&rig, KEY), 0);
        assert_eq!(retained_unread(&rig), 1);
        // A new record goes; use another workspace so the retained mail stays intact.
        let rig = harness::rig();
        std::fs::write(rig.root.join("managed-settings.json"), r#"{"disableAllHooks": true}"#).unwrap();
        let r = launch(&rig, |_| {});
        assert_eq!(r.code, 2, "{}", r.stderr);
        assert!(store(&rig).read().unwrap().unwrap().members.is_empty());
    }

    #[test] // W-C9 (E§5.4, E§8): a start whose own session argument a pane record holds is a plain launch with the line
    fn enlist_w_c9_conflict_is_a_plain_launch_with_the_line() {
        let rig = harness::rig();
        let mut pane = MemberRecord::new(kind());
        pane.state = MemberState::Running;
        pane.agent_session = Some(ID.into());
        seed(&rig, Phase::Down, &[(KEY, pane)]);
        let before = state_bytes(&rig);
        let r = launch(&rig, |o| o.args = vec!["--resume".into(), ID.into()]);
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert!(r.stderr.contains(&format!("{NOT_IN}agent session {ID} belongs to pane {KEY}\n")), "{}", r.stderr);
        assert!(!r.cap.env.contains_key("ZYGO_PANE") && view(&r)["workspace"].is_null());
        assert_eq!(r.cap.session_arg, Some(("--resume".to_string(), ID.to_string())));
        assert_eq!(state_bytes(&rig), before);
    }

    #[test] // E§5.2, E§8: a state that cannot be read is a plain launch with the read error; it is not changed
    fn enlist_unreadable_state_is_a_plain_launch_with_the_line() {
        let rig = harness::rig();
        std::fs::create_dir_all(store(&rig).dir()).unwrap();
        std::fs::write(store(&rig).dir().join("workspace.json"), "not json").unwrap();
        let why = store(&rig).read().unwrap_err().to_string();
        let r = launch(&rig, |_| {});
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert!(r.stderr.contains(&format!("{NOT_IN}{}\n", zygo_core::esc(&why))), "{}", r.stderr);
        assert!(!r.cap.env.contains_key("ZYGO_PANE"));
        assert_eq!(state_bytes(&rig), b"not json");
    }

    /// A team server on 127.0.0.1:0 with one token (as `team_server` of `repo_profile.rs`): the handle and the token.
    fn team_server(root: &Path) -> (zygo_proxy::serve::ServeHandle, String) {
        let (token, hash) = zygo_proxy::team::new_token();
        let dir = root.join("server");
        let config_file = dir.join("config.toml");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&config_file, format!("[serve]\ntokens = [{{ label = \"t\", sha256 = \"{hash}\" }}]\n")).unwrap();
        let paths = zygo_core::paths::Paths {
            config_file: config_file.clone(),
            cache_dir: dir.join("cache"),
            data_dir: dir.join("data"),
            sessions_dir: dir.join("cache/sessions"),
            marketplaces_dir: dir.join("cache/marketplaces"),
            plugin_store: dir.join("data/plugins"),
            approvals_file: dir.join("data/approvals.toml"),
            usage_db: dir.join("data/usage.db"),
        };
        let ctx = zygo_config::LoadContext { paths, repo: None, team: None };
        let h = zygo_proxy::serve::start(zygo_proxy::serve::ServeOpts {
            listen: "127.0.0.1:0".into(),
            tls: None,
            config_file,
            load: std::sync::Arc::new(move || Ok(zygo_config::load_with_builtin(&ctx, harness::builtin())?)),
            report: std::sync::Arc::new(|_: &str| {}),
            pid_file: None,
            signals: false,
            start: zygo_proxy::server::StartOpts { usage_db: Some(dir.join("data/usage.db")), ..Default::default() },
        })
        .unwrap();
        (h, token)
    }

    #[test] // D-h: the team write comes before the enlistment, so a launch that stops at it leaves no `running` record
    fn enlist_a_failed_team_write_leaves_no_running_direct_record() {
        let rig = harness::rig();
        let (h, token) = team_server(&rig.root);
        // `[server] token` names the variable of the token (§6.2).
        std::fs::write(&rig.paths.config_file, "[server]\ntoken = \"env:ZYGO_TEAM_TOKEN\"\n").unwrap();
        let r = launch(&rig, |o| {
            o.server = Some(h.url().to_string());
            o.env.0.push(("ZYGO_TEAM_TOKEN".into(), token.clone().into()));
            // The callback runs before the team write: a folder in the place of the team file makes that write fail.
            o.on_session = Some(Box::new(|sd, _, _, _, _| Ok(std::fs::create_dir(sd.root.join(zygo_launch::serve_client::TEAM_FILE))?)));
        });
        h.shutdown();
        assert_eq!(r.code, 1, "{}", r.stderr);
        assert!(r.stderr.contains("zygo: cannot write the team config: "), "{}", r.stderr);
        assert!(!r.outcome.spawned);
        let running = store(&rig).read().unwrap().map_or(0, |ws| ws.members.values().filter(|m| m.state == MemberState::Running).count());
        assert_eq!(running, 0);
    }

    #[test] // E§7.2: a launch that makes a state whose name has a `sync` key prints the notice; one that finds it does not
    fn enlist_new_state_with_a_sync_key_prints_the_sync_notice() {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, "[mail]\nhost = \"a\"\n[mail.workspace.work]\nsync = \"zygo/mail\"\n").unwrap();
        let notice = "zygo: mail sync of work starts after you run zygo mail sync here one time\n";
        let r = launch(&rig, |_| {});
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert_eq!(r.stderr.matches(notice).count(), 1, "{}", r.stderr);
        let r = launch(&rig, |_| {});
        assert!(!r.stderr.contains(notice), "{}", r.stderr);
        // No `sync` key for the name: no notice.
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, "[mail.workspace.other]\nsync = \"zygo/mail\"\n").unwrap();
        let r = launch(&rig, |_| {});
        assert!(!r.stderr.contains("mail sync of"), "{}", r.stderr);
    }
}

#[test]
fn both_stub_control_helpers_write_the_same_steps_file() {
    let t = tempfile::tempdir().unwrap();
    let (a, b) = (t.path().join("a/ctl"), t.path().join("b/ctl")); // the helper makes the directory
    for step in ["hook Stop", "exit 3"] {
        harness::stub_control(&a, step).unwrap();
        common::stub_control(&b, step).unwrap();
    }
    assert_eq!(std::fs::read_to_string(a.join("steps")).unwrap(), "hook Stop\nexit 3\n");
    assert_eq!(std::fs::read(a.join("steps")).unwrap(), std::fs::read(b.join("steps")).unwrap());
}
