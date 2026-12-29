#![cfg(unix)]

use serde_json::json;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;
use zygo_core::{
    hook::{HookInput, HookOutput},
    paths::Paths,
    session_dir::SessionDir,
    Agent,
};
use zygo_workspace::handoff::{self, Outcome, RESUME_PROMPT};

struct Flow {
    temp: tempfile::TempDir,
    dir: SessionDir,
    log: std::path::PathBuf,
    mux: zygo_workspace::mux::Mux,
}

impl Flow {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let dir = SessionDir::new(temp.path().join("session"));
        dir.create().unwrap();
        dir.set_handoff_main("old").unwrap();
        zygo_core::handoff::publish(&dir, Some(1), true).unwrap();
        let script = temp.path().join("tmux");
        let log = temp.path().join("calls");
        std::fs::write(&script, format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\n", log.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mux = zygo_workspace::mux::open(script, None);
        Self { temp, dir, log, mux }
    }

    fn clear_unconfirmed(&self, old: &str, nonce: &str) {
        let mut file = tempfile::NamedTempFile::new_in(&self.dir.root).unwrap();
        write!(file, "# Session handoff\n\nsession_id: {old}\n\nnonce: {nonce}\n\n").unwrap();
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
        zygo_core::handoff::publish_file(&self.dir, old, nonce, file).unwrap();
        let code = zygo_core::handoff::authorize(&self.dir, old, nonce).unwrap().unwrap();
        assert_eq!(zygo_core::handoff::request(&self.dir, old, &code).unwrap(), "pending");
        assert_eq!(zygo_core::handoff::stopped(&self.dir, old).unwrap().as_deref(), Some(nonce));
        assert!(handoff::reserve(&self.dir, old, nonce).unwrap());
        assert_eq!(handoff::send_with(&self.dir, old, nonce, &self.mux, "%1", || true), Outcome::Sent);
    }

    fn clear(&self, old: &str, nonce: &str, new: &str) {
        self.clear_unconfirmed(old, nonce);
        assert_eq!(handoff::confirm(&self.dir, new).unwrap().as_deref(), Some(nonce));
        self.dir.set_handoff_main(new).unwrap();
    }

    fn prompt(&self, id: &str, text: &str, worker: bool) -> HookOutput {
        let mut payload = json!({"hook_event_name":"UserPromptSubmit", "session_id":id, "prompt":text});
        if worker {
            payload["agent_id"] = json!("worker");
        }
        let input = HookInput::parse(Agent::DEFAULT, payload.to_string().as_bytes()).unwrap();
        let env = |key: &str| (key == "ZYGO_SESSION_DIR").then(|| self.dir.root.clone().into_os_string());
        zygo_hooks::prompt::run_in_env(&input, None, Duration::from_secs(1), &Paths::from_env(), &env).unwrap()
    }
}

#[test]
fn scheduled_job_error_records_owned_manual_recovery() {
    let f = Flow::new();
    assert!(handoff::reserve(&f.dir, "old", "writer").unwrap());
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_zygo"))
        .env_clear()
        .arg("handoff-send")
        .arg(&f.dir.root)
        .arg("old")
        .arg("writer")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let state = std::fs::read_to_string(f.dir.root.join("handoff-attempt.json")).unwrap();
    assert!(state.contains("manual"));
    assert!(state.contains("unsent text"));
    assert!(!handoff::reserved(&f.dir.root));
}

#[test]
fn missing_clear_startup_records_manual_without_more_keys() {
    let f = Flow::new();
    f.clear_unconfirmed("old", "writer");
    assert!(handoff::clear_pending(&f.dir, "old", "writer").unwrap());
    handoff::clear_timeout(&f.dir, "old", "writer").unwrap();
    assert!(!handoff::reserved(&f.dir.root));
    assert_eq!(handoff::confirm(&f.dir, "new").unwrap(), None);
    let state = std::fs::read_to_string(f.dir.root.join("handoff-attempt.json")).unwrap();
    assert!(state.contains("clear_enter"));
    assert!(state.contains("unsent text"));
    assert!(state.contains("handoff.md"));
    assert!(!std::fs::read_to_string(&f.log).unwrap().contains(RESUME_PROMPT));
}

#[test]
fn confirmed_but_unpublished_successor_times_out_without_input() {
    let f = Flow::new();
    f.clear_unconfirmed("old", "writer");
    assert_eq!(handoff::confirm(&f.dir, "new").unwrap().as_deref(), Some("writer"));
    assert!(handoff::clear_pending(&f.dir, "old", "writer").unwrap());
    handoff::clear_timeout(&f.dir, "old", "writer").unwrap();
    assert!(!handoff::reserved(&f.dir.root));
    let state = std::fs::read_to_string(f.dir.root.join("handoff-attempt.json")).unwrap();
    assert!(state.contains("manual"));
    assert!(state.contains("clear_enter"));
    assert!(state.contains("handoff.md"));
    assert!(state.contains("unsent text"));
    f.dir.set_handoff_main("new").unwrap();
    assert_eq!(handoff::send_resume_with(&f.dir, "old", "new", "writer", &f.mux, "%1", || true), Outcome::Manual);
    assert!(!std::fs::read_to_string(&f.log).unwrap().contains(RESUME_PROMPT));
}

#[test]
fn confirmed_startup_schedules_real_worker_that_fails_closed() {
    let f = Flow::new();
    f.clear_unconfirmed("old", "writer");
    assert_eq!(handoff::confirm(&f.dir, "new").unwrap().as_deref(), Some("writer"));
    let payload = json!({"hook_event_name":"SessionStart", "source":"clear", "session_id":"new"});
    let input = HookInput::parse(Agent::DEFAULT, payload.to_string().as_bytes()).unwrap();
    zygo_hooks::handoff::on_start(&input, &f.dir).unwrap();
    assert!(!handoff::clear_pending(&f.dir, "old", "writer").unwrap());
    handoff::clear_timeout(&f.dir, "old", "writer").unwrap();
    assert!(handoff::reserved(&f.dir.root));
    let job = std::fs::read_dir(&f.dir.root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.file_name().unwrap().to_string_lossy().starts_with("handoff-job-"))
        .unwrap();
    std::fs::write(&job, json!({"id":"new", "nonce":"writer", "hook_pid":2147483647, "resume":true}).to_string()).unwrap();
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_zygo"))
        .env_clear()
        .arg("handoff-send")
        .arg(&f.dir.root)
        .arg("new")
        .arg("writer")
        .status()
        .unwrap();
    assert!(status.success());
    assert!(!handoff::reserved(&f.dir.root));
    let state = std::fs::read_to_string(f.dir.root.join("handoff-attempt.json")).unwrap();
    assert!(state.contains("manual"));
    assert!(!std::fs::read_to_string(&f.log).unwrap().contains(RESUME_PROMPT));
}

#[test]
fn frozen_successor_file_survives_completion_and_second_cycle() {
    let f = Flow::new();
    f.clear("old", "writer", "new");
    let path = zygo_core::handoff::confirmed_snapshot(&f.dir, "new").unwrap().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(handoff::send_resume_with(&f.dir, "old", "new", "writer", &f.mux, "%1", || true), Outcome::Sent);
    assert_eq!(f.prompt("new", RESUME_PROMPT, false), HookOutput::None);
    assert!(!handoff::reserved(&f.dir.root));
    f.clear("new", "writer2", "newer");
    let next = zygo_core::handoff::confirmed_snapshot(&f.dir, "newer").unwrap().unwrap();
    assert_ne!(next, path);
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    assert!(std::fs::read_to_string(next).unwrap().contains("nonce: writer2"));
}

#[test]
fn successor_submission_completes_and_allows_a_second_cycle() {
    let f = Flow::new();
    for (old, nonce, new) in [("old", "writer", "new"), ("new", "writer2", "newer")] {
        f.clear(old, nonce, new);
        assert_eq!(f.prompt(new, RESUME_PROMPT, false), HookOutput::None);
        assert!(handoff::reserved(&f.dir.root));
        assert_eq!(handoff::send_resume_with(&f.dir, old, new, nonce, &f.mux, "%1", || true), Outcome::Sent);
        assert_eq!(f.prompt(old, RESUME_PROMPT, false), HookOutput::None);
        assert_eq!(f.prompt(new, "unsafe input", false), HookOutput::None);
        assert_eq!(f.prompt(new, RESUME_PROMPT, true), HookOutput::None);
        assert!(handoff::reserved(&f.dir.root));
        assert_eq!(f.prompt(new, RESUME_PROMPT, false), HookOutput::None);
        assert!(!handoff::reserved(&f.dir.root));
        assert_eq!(f.prompt(new, RESUME_PROMPT, false), HookOutput::None);
        assert_eq!(handoff::send_resume_with(&f.dir, old, new, nonce, &f.mux, "%1", || true), Outcome::Manual);
    }
    let calls = std::fs::read_to_string(&f.log).unwrap();
    assert_eq!(calls.matches(RESUME_PROMPT).count(), 2);
    assert!(!calls.contains("private-content"));
    let _ = &f.temp;
}

#[test]
fn missing_submission_times_out_without_replay() {
    let f = Flow::new();
    f.clear("old", "writer", "new");
    assert_eq!(handoff::send_resume_with(&f.dir, "old", "new", "writer", &f.mux, "%1", || true), Outcome::Sent);
    assert!(handoff::submission_pending(&f.dir, "new", "writer").unwrap());
    assert_eq!(f.prompt("old", RESUME_PROMPT, false), HookOutput::None);
    assert!(handoff::submission_pending(&f.dir, "new", "writer").unwrap());
    handoff::submission_timeout(&f.dir, "new", "writer").unwrap();
    assert!(!handoff::reserved(&f.dir.root));
    let state = std::fs::read_to_string(f.dir.root.join("handoff-attempt.json")).unwrap();
    assert!(state.contains("resume_enter"));
    assert!(state.contains("unsent text"));
    assert!(state.contains("handoff.md"));
    assert_eq!(f.prompt("new", RESUME_PROMPT, false), HookOutput::None);
    assert_eq!(handoff::send_resume_with(&f.dir, "old", "new", "writer", &f.mux, "%1", || true), Outcome::Manual);
    assert_eq!(std::fs::read_to_string(&f.log).unwrap().matches(RESUME_PROMPT).count(), 1);
}

#[test]
fn completed_submission_wins_over_timeout() {
    let f = Flow::new();
    f.clear("old", "writer", "new");
    assert_eq!(handoff::send_resume_with(&f.dir, "old", "new", "writer", &f.mux, "%1", || true), Outcome::Sent);
    assert_eq!(f.prompt("new", RESUME_PROMPT, false), HookOutput::None);
    handoff::submission_timeout(&f.dir, "new", "writer").unwrap();
    let state = std::fs::read_to_string(f.dir.root.join("handoff-attempt.json")).unwrap();
    assert!(state.contains("complete"));
}

#[test]
fn revoked_consent_prevents_successor_input() {
    let f = Flow::new();
    f.clear("old", "writer", "new");
    zygo_core::handoff::publish(&f.dir, Some(1), false).unwrap();
    assert_eq!(handoff::send_resume_with(&f.dir, "old", "new", "writer", &f.mux, "%1", || true), Outcome::Manual);
    assert!(!std::fs::read_to_string(&f.log).unwrap().contains(RESUME_PROMPT));
    assert!(!handoff::reserved(&f.dir.root));
    let state = std::fs::read_to_string(f.dir.root.join("handoff-attempt.json")).unwrap();
    assert!(state.contains("clear_enter"));
    assert!(state.contains("handoff.md"));
    assert!(state.contains("unsent text"));
    zygo_core::handoff::publish(&f.dir, Some(1), true).unwrap();
    assert_eq!(handoff::send_resume_with(&f.dir, "old", "new", "writer", &f.mux, "%1", || true), Outcome::Manual);
}
