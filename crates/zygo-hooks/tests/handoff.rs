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
fn manual_recovery_is_reported_in_next_main_hook() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    dir.set_handoff_main("main").unwrap();
    let path = dir.root.join("handoff-attempt.json");
    std::fs::write(&path, r#"{"old_id":"main","nonce":"writer","last_confirmed_step":"text","phase":"manual","manual_action":"private-content"}"#)
        .unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let hook = input(json!({"hook_event_name":"PreToolUse", "session_id":"main", "tool_name":"Read", "tool_input":{"file_path":"/tmp/example"}}));
    let HookOutput::Json(reply) = zygo_hooks::handoff::on_event(&hook, &dir).unwrap() else { panic!("missing manual notice") };
    let notice = reply.to_string();
    assert!(notice.contains("unsent text"));
    assert!(notice.contains("handoff.md"));
    assert!(notice.contains("manually"));
    assert!(!notice.contains("private-content"));
}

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

#[test]
fn confirm_without_transfer_returns_none() {
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    assert_eq!(zygo_core::handoff::confirmed(&dir, "new").unwrap(), None);
}

#[cfg(unix)]
struct ConfirmFixture {
    _temp: tempfile::TempDir,
    paths: zygo_core::paths::Paths,
    dir: SessionDir,
    view: SessionView,
    _live: zygo_core::file_lock::FileLock,
}

#[cfg(unix)]
impl ConfirmFixture {
    fn new() -> Self {
        use std::os::unix::fs::PermissionsExt;
        use zygo_core::session_view::{Member, ViewWorkspace};
        use zygo_workspace::state::{MemberRecord, Phase, Store};
        let temp = tempfile::tempdir().unwrap();
        let mut paths = zygo_core::paths::Paths::from_env();
        paths.sessions_dir = temp.path().join("sessions");
        paths.data_dir = temp.path().join("data");
        paths.cache_dir = temp.path().join("cache");
        let dir = SessionDir::new(paths.sessions_dir.join("01SESSION"));
        dir.create().unwrap();
        std::fs::write(dir.root.join("token"), "token").unwrap();
        let pid = std::fs::File::create(dir.root.join("pid")).unwrap();
        let live = zygo_core::file_lock::FileLock::lock(pid, zygo_core::file_lock::Mode::Exclusive).unwrap();
        let view = SessionView {
            session: "01SESSION".into(),
            agent: Agent::DEFAULT,
            main_role: "lead".into(),
            workspace: Some(ViewWorkspace {
                member: Member { ws_id: "0123456789abcdef".into(), pane: "kaaaaaaaa".into(), ..Default::default() },
                ..Default::default()
            }),
            ..Default::default()
        };
        view.save(&dir).unwrap();
        let store = Store::open(&paths, "0123456789abcdef");
        store
            .update(Duration::from_secs(1), &mut |ws| {
                ws.name = "app".into();
                ws.tmux_session = "zygo-app".into();
                ws.common_dir = temp.path().join("app/.git");
                ws.main_root = temp.path().join("app");
                ws.loadout = "solo".into();
                ws.phase = Phase::Up;
                let mut member = MemberRecord::new(Agent::DEFAULT);
                member.zygo_session = Some("01SESSION".into());
                member.agent_session = Some("old".into());
                ws.members.insert("kaaaaaaaa".into(), member);
                Ok(())
            })
            .unwrap();
        dir.set_handoff_main("old").unwrap();
        zygo_core::handoff::publish(&dir, Some(1), true).unwrap();
        let mut file = tempfile::NamedTempFile::new_in(&dir.root).unwrap();
        write!(file, "# Session handoff\n\nsession_id: old\n\nnonce: writer\n\n").unwrap();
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
            write!(file, "## {key}\n\nprivate-content\n\n").unwrap();
        }
        zygo_core::handoff::publish_file(&dir, "old", "writer", file).unwrap();
        let code = zygo_core::handoff::authorize(&dir, "old", "writer").unwrap().unwrap();
        assert_eq!(zygo_core::handoff::request(&dir, "old", &code).unwrap(), "pending");
        assert_eq!(zygo_core::handoff::stopped(&dir, "old").unwrap().as_deref(), Some("writer"));
        assert!(zygo_workspace::handoff::reserve(&dir, "old", "writer").unwrap());
        let attempt = dir.root.join("handoff-attempt.json");
        std::fs::write(&attempt, r#"{"old_id":"old","nonce":"writer","last_confirmed_step":"clear_enter","phase":"clear_enter"}"#).unwrap();
        std::fs::set_permissions(&attempt, std::fs::Permissions::from_mode(0o600)).unwrap();
        Self { _temp: temp, paths, dir, view, _live: live }
    }

    fn workspace_start(&self, payload: &Value) -> String {
        let mut out = Vec::new();
        zygo_hooks::workspace::session_start_with_sync(
            payload,
            &self.dir,
            &self.view,
            &self.paths,
            std::path::Path::new("/missing"),
            &mut out,
            "base",
            None,
            None,
        )
        .unwrap();
        String::from_utf8(out).unwrap()
    }

    fn main_start(&self, payload: &Value) -> String {
        let mut out = Vec::new();
        let result =
            zygo_hooks::session_start::run_member(&input(payload.clone()), &self.dir, &self.paths, std::path::Path::new("/missing"), &mut out)
                .unwrap();
        format!("{}{}", String::from_utf8(out).unwrap(), result.to_stdout())
    }
}

#[cfg(unix)]
#[test]
fn successor_receives_frozen_generation_after_canonical_replacement() {
    use std::os::unix::fs::PermissionsExt;
    let f = ConfirmFixture::new();
    let original = std::fs::read(f.dir.root.join("handoff.md")).unwrap();
    let payload = json!({"hook_event_name":"SessionStart", "source":"clear", "session_id":"new"});
    let output = f.workspace_start(&payload);
    let json: Value = serde_json::from_str(&output).unwrap();
    let context = json.pointer("/hookSpecificOutput/additionalContext").unwrap().as_str().unwrap();
    let path = context.lines().find_map(|line| line.strip_prefix("Session handoff file: ")).unwrap();
    let path = std::path::PathBuf::from(path);
    assert_ne!(path, f.dir.root.join("handoff.md"));
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
    assert!(!context.contains("private-content"));
    assert!(!f.workspace_start(&payload).contains("Session handoff file:"));
    f.dir.set_handoff_main("new").unwrap();
    let mut writer = tempfile::NamedTempFile::new_in(&f.dir.root).unwrap();
    write!(writer, "# Session handoff\n\nsession_id: new\n\nnonce: worker\n\n").unwrap();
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
        write!(writer, "## {key}\n\nsubstituted\n\n").unwrap();
    }
    zygo_core::handoff::publish_file(&f.dir, "new", "worker", writer).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_ne!(std::fs::read(f.dir.root.join("handoff.md")).unwrap(), original);
    let expired = ConfirmFixture::new();
    std::fs::write(expired.dir.root.join("handoff-owner"), r#"{"old_id":"old","nonce":"writer","expiry":1}"#).unwrap();
    assert!(!expired.workspace_start(&payload).contains("Session handoff file:"));
}

#[cfg(unix)]
#[test]
fn confirm_clear_once_in_both_callback_orders() {
    for workspace_first in [true, false] {
        let f = ConfirmFixture::new();
        let payload = json!({"hook_event_name":"SessionStart", "source":"clear", "session_id":"new"});
        let (first, second) = if workspace_first {
            (f.workspace_start(&payload), f.main_start(&payload))
        } else {
            (f.main_start(&payload), f.workspace_start(&payload))
        };
        assert!(first.contains("handoff.md"), "{first}");
        assert!(!first.contains("private-content"));
        assert!(!second.contains("handoff.md"), "{second}");
        assert_eq!(zygo_core::handoff::confirmed(&f.dir, "new").unwrap().as_deref(), Some("writer"));
        assert_eq!(zygo_core::handoff::confirmed(&f.dir, "old").unwrap(), None);
        let state = zygo_workspace::state::Store::open(&f.paths, "0123456789abcdef").read().unwrap().unwrap();
        assert_eq!(state.members["kaaaaaaaa"].agent_session.as_deref(), Some("new"));
    }
}

#[cfg(unix)]
#[test]
fn resume_sends_fixed_prompt_once_after_confirmation() {
    use std::os::unix::fs::PermissionsExt;
    let f = ConfirmFixture::new();
    let payload = json!({"hook_event_name":"SessionStart", "source":"clear", "session_id":"new"});
    f.workspace_start(&payload);
    f.main_start(&payload);
    let script = f._temp.path().join("tmux");
    let log = f._temp.path().join("calls");
    std::fs::write(&script, format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\n", log.display())).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mux = zygo_workspace::mux::open(script, None);
    use zygo_workspace::handoff::{send_resume_with, Outcome};
    assert_eq!(send_resume_with(&f.dir, "old", "new", "writer", &mux, "%1", || true), Outcome::Sent);
    assert_eq!(send_resume_with(&f.dir, "old", "new", "writer", &mux, "%1", || true), Outcome::Manual);
    assert_eq!(std::fs::read_to_string(log).unwrap(), "-u send-keys -t %1 -l -- Read the zygo handoff file named at session start. Check the current state and continue the operator's work.\n-u send-keys -t %1 Enter\n");
}

#[cfg(unix)]
#[test]
fn confirm_rejects_wrong_events_stale_owner_and_swapped_file() {
    let f = ConfirmFixture::new();
    for payload in [
        json!({"source":"startup","session_id":"new"}),
        json!({"source":"compact","session_id":"new"}),
        json!({"source":"clear","session_id":"old"}),
        json!({"source":"clear","session_id":"new","agent_id":"worker"}),
    ] {
        assert!(!f.workspace_start(&payload).contains("handoff.md"));
    }
    zygo_workspace::handoff::release(&f.dir, "old", "writer");
    assert!(!f.workspace_start(&json!({"source":"clear","session_id":"new"})).contains("handoff.md"));
    assert!(zygo_workspace::handoff::reserve(&f.dir, "old", "writer").unwrap());
    std::fs::write(f.dir.root.join("handoff.md"), "swapped").unwrap();
    assert!(!f.workspace_start(&json!({"source":"clear","session_id":"new"})).contains("handoff.md"));
    assert_eq!(zygo_core::handoff::confirmed(&f.dir, "new").unwrap(), None);
}

#[cfg(unix)]
#[test]
fn confirm_rejects_expiry_stale_conversation_and_revoked_consent() {
    for reason in ["expiry", "stale", "already-current", "wrong-member", "consent"] {
        let f = ConfirmFixture::new();
        match reason {
            "expiry" => std::fs::write(f.dir.root.join("handoff-owner"), r#"{"old_id":"old","nonce":"writer","expiry":1}"#).unwrap(),
            "stale" => f.dir.set_handoff_main("unrelated").unwrap(),
            "already-current" => f.dir.set_handoff_main("new").unwrap(),
            "wrong-member" => {
                zygo_workspace::state::Store::open(&f.paths, "0123456789abcdef")
                    .update(Duration::from_secs(1), &mut |ws| {
                        ws.members.get_mut("kaaaaaaaa").unwrap().zygo_session = Some("01OTHER".into());
                        Ok(())
                    })
                    .unwrap();
            }
            _ => zygo_core::handoff::publish(&f.dir, Some(1), false).unwrap(),
        }
        let payload = json!({"hook_event_name":"SessionStart", "source":"clear", "session_id":"new"});
        assert!(!f.main_start(&payload).contains("handoff.md"), "{reason}");
        assert_eq!(zygo_core::handoff::confirmed(&f.dir, "new").unwrap(), None);
    }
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
