use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    Arc,
};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use zygo_core::hook::{HookInput, HookOutput};
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;

#[cfg(unix)]
#[test]
fn main_handoff_rewrite_and_single_stop_claim() {
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    dir.set_handoff_main("main").unwrap();
    zygo_core::handoff::publish(&dir, Some(1), true).unwrap();
    let mut file = tempfile::NamedTempFile::new_in(&dir.root).unwrap();
    write!(file, "# Session handoff\n\nsession_id: main\n\nnonce: writer\n\n").unwrap();
    for key in [
        "goal",
        "done",
        "constraints",
        "permissions",
        "decisions",
        "assumptions",
        "repository",
        "branch",
        "changes",
        "checks",
        "duties",
        "blockers",
        "questions",
        "next_action",
        "graph_reentry",
    ] {
        write!(file, "## {key}\n\nvalue\n\n").unwrap();
    }
    zygo_core::handoff::publish_file(&dir, "main", "writer", file).unwrap();
    let worker = input(
        json!({"hook_event_name":"PreToolUse", "session_id":"main", "agent_id":"worker", "tool_name":"mcp__zygo__handoff", "tool_input":{"session_id":"main","nonce":"writer"}}),
    );
    assert_eq!(zygo_hooks::handoff::on_event(&worker, &dir).unwrap(), HookOutput::None);
    let main = input(
        json!({"hook_event_name":"PreToolUse", "session_id":"main", "tool_name":"mcp__zygo__handoff", "tool_input":{"session_id":"main","nonce":"writer"}}),
    );
    let HookOutput::Json(reply) = zygo_hooks::handoff::on_event(&main, &dir).unwrap() else { panic!("missing rewrite") };
    let code = reply["hookSpecificOutput"]["updatedInput"]["nonce"].as_str().unwrap();
    assert_ne!(code, "writer");
    assert_eq!(zygo_core::handoff::request(&dir, "main", code).unwrap(), "pending");
    assert_eq!(
        zygo_hooks::handoff::on_event(&input(json!({"hook_event_name":"Stop","session_id":"main","agent_id":"worker"})), &dir).unwrap(),
        HookOutput::None
    );
    assert_eq!(zygo_hooks::handoff::on_event(&input(json!({"hook_event_name":"Stop","session_id":"main"})), &dir).unwrap(), HookOutput::None);
    assert_eq!(zygo_core::handoff::stopped(&dir, "main").unwrap(), None);
    assert!(zygo_core::handoff::claimed(&dir, "main", "writer").unwrap());
    assert!(!zygo_core::handoff::claimed(&dir, "main", "wrong").unwrap());
    assert!(!zygo_core::handoff::claimed(&dir, "other", "writer").unwrap());
    zygo_core::handoff::publish(&dir, Some(1), false).unwrap();
    assert!(!zygo_core::handoff::claimed(&dir, "main", "writer").unwrap());
    zygo_core::handoff::publish(&dir, Some(1), true).unwrap();
    std::fs::write(dir.root.join("handoff.md"), "changed").unwrap();
    assert!(!zygo_core::handoff::claimed(&dir, "main", "writer").unwrap());
}

fn input(value: Value) -> HookInput {
    HookInput::parse(Agent::DEFAULT, value.to_string().as_bytes()).unwrap()
}

fn startup(i: &HookInput, dir: &SessionDir) -> anyhow::Result<HookOutput> {
    let mut paths = zygo_core::paths::Paths::from_env();
    paths.data_dir = dir.root.join("data");
    paths.cache_dir = dir.root.join("cache");
    zygo_hooks::session_start::run_member(i, dir, &paths, std::path::Path::new(""), &mut Vec::new())
}

fn callback(i: &HookInput, dir: &SessionDir) -> anyhow::Result<HookOutput> {
    let input = HookInput {
        agent: i.agent,
        event: i.event.clone(),
        tool_name: i.tool_name.clone(),
        tool_input: i.tool_input.clone(),
        has_agent_id: i.has_agent_id,
        agent_id: i.agent_id.clone(),
        cli_event: Some("handoff".into()),
        raw: i.raw.clone(),
    };
    zygo_hooks::session_start::run_member(&input, dir, &zygo_core::paths::Paths::from_env(), std::path::Path::new(""), &mut Vec::new())
}

struct Status {
    turns: Arc<AtomicU64>,
    starts: Arc<AtomicUsize>,
    done: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Status {
    fn start(dir: &SessionDir) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        std::fs::write(dir.url(), format!("http://{}", listener.local_addr().unwrap())).unwrap();
        dir.write_token("test-token").unwrap();
        let turns = Arc::new(AtomicU64::new(0));
        let starts = Arc::new(AtomicUsize::new(0));
        let done = Arc::new(AtomicBool::new(false));
        let (t, s, d) = (turns.clone(), starts.clone(), done.clone());
        let thread = thread::spawn(move || {
            while !d.load(Ordering::SeqCst) {
                let Ok((mut stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                };
                stream.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
                let mut buf = [0; 8192];
                let n = stream.read(&mut buf).unwrap();
                let request = String::from_utf8_lossy(&buf[..n]);
                let body = if request.starts_with("POST ") {
                    s.fetch_add(1, Ordering::SeqCst);
                    t.store(0, Ordering::SeqCst);
                    "{}".to_string()
                } else {
                    format!("{{\"handoff_turns\":{}}}", t.load(Ordering::SeqCst))
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
            }
        });
        Self { turns, starts, done, thread: Some(thread) }
    }
}

impl Drop for Status {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
        self.thread.take().unwrap().join().unwrap();
    }
}

#[test]
fn threshold_missing_status_does_not_intervene() {
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    dir.set_handoff_main("main").unwrap();
    zygo_core::handoff::set_threshold(&dir, Some(1)).unwrap();
    let input = input(json!({"hook_event_name":"PreToolUse","session_id":"main"}));
    assert!(matches!(callback(&input, &dir).unwrap(), HookOutput::None));
}

#[test]
fn threshold_events_and_concurrent_stop() {
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    let status = Status::start(&dir);
    SessionView::default().save(&dir).unwrap();
    let start = input(json!({"hook_event_name":"SessionStart","session_id":"main","source":"startup"}));
    startup(&start, &dir).unwrap();
    assert_eq!(status.starts.load(Ordering::SeqCst), 1);
    let tool = input(json!({"hook_event_name":"PreToolUse","session_id":"main"}));
    let stop = input(json!({"hook_event_name":"Stop","session_id":"main"}));
    zygo_core::handoff::set_threshold(&dir, Some(2)).unwrap();
    status.turns.store(1, Ordering::SeqCst);
    assert!(matches!(callback(&tool, &dir).unwrap(), HookOutput::None));
    status.turns.store(2, Ordering::SeqCst);
    let text = callback(&tool, &dir).unwrap().to_stdout();
    for word in ["current task", "workers", "no new task", "handoff", "end the turn"] {
        assert!(text.contains(word), "{text}");
    }
    let worker = input(json!({"hook_event_name":"PreToolUse","session_id":"main","agent_id":"worker"}));
    assert!(matches!(callback(&worker, &dir).unwrap(), HookOutput::None));
    let wrong = input(json!({"hook_event_name":"PreToolUse","session_id":"other"}));
    assert!(matches!(callback(&wrong, &dir).unwrap(), HookOutput::None));
    let mut other = input(json!({"hook_event_name":"PreToolUse","session_id":"main"}));
    other.agent = "opencode".parse().unwrap();
    assert!(matches!(callback(&other, &dir).unwrap(), HookOutput::None));
    zygo_core::handoff::set_threshold(&dir, None).unwrap();
    assert!(matches!(callback(&tool, &dir).unwrap(), HookOutput::None));
    zygo_core::handoff::set_threshold(&dir, Some(1)).unwrap();
    let active = input(json!({"hook_event_name":"Stop","session_id":"main","stop_hook_active":true}));
    assert!(matches!(callback(&active, &dir).unwrap(), HookOutput::None));
    std::fs::write(dir.root.join("handoff.md"), "# Session handoff\n\nsession_id: main\n\nnonce: saved\n").unwrap();
    let results = thread::scope(|s| {
        (0..8)
            .map(|_| s.spawn(|| callback(&stop, &dir).unwrap().to_stdout()))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(results.iter().filter(|s| !s.is_empty()).count(), 1);
    assert!(matches!(callback(&stop, &dir).unwrap(), HookOutput::None));
    let compact = input(json!({"hook_event_name":"SessionStart","session_id":"main","source":"compact"}));
    startup(&compact, &dir).unwrap();
    let worker_start = input(json!({"hook_event_name":"SessionStart","session_id":"worker","agent_id":"worker","source":"startup"}));
    zygo_hooks::handoff::on_start(&worker_start, &dir).unwrap();
    assert_eq!(status.starts.load(Ordering::SeqCst), 1);
    zygo_work::run::start_run(&dir.root, "execute-work", None).unwrap();
    let clear = input(json!({"hook_event_name":"SessionStart","session_id":"next","source":"clear"}));
    startup(&clear, &dir).unwrap();
    assert!(!zygo_work::run::in_run(&dir.root));
    assert_eq!(status.starts.load(Ordering::SeqCst), 2);
    assert_eq!(status.turns.load(Ordering::SeqCst), 0);
    status.turns.store(1, Ordering::SeqCst);
    assert_eq!(zygo_core::handoff::current(&dir).unwrap().as_deref(), Some("next"));
    let next = input(json!({"hook_event_name":"Stop","session_id":"next"}));
    assert!(!callback(&next, &dir).unwrap().to_stdout().is_empty());
}
