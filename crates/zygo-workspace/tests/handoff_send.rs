use zygo_core::session_dir::SessionDir;
use zygo_workspace::handoff::sent_clear;

#[test]
fn sender_requires_checked_proxy_idle_without_changing_mail() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::{Duration, SystemTime};
    use zygo_workspace::mail::wake::{ready_at, sender_ready_at, Ready};

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("token"), "t").unwrap();
    std::fs::write(dir.path().join("activity.json"), r#"{"version":1,"busy":false}"#).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    std::fs::write(dir.path().join("url"), format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let server = std::thread::spawn(move || {
        for mut stream in listener.incoming().take(2).flatten() {
            let mut byte = [0];
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
                request.push(byte[0]);
            }
            let body = serde_json::to_string(&zygo_proxy::client::SessionStatus::default()).unwrap();
            write!(stream, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", body.len(), body).unwrap();
        }
    });
    let now = SystemTime::now();
    assert_eq!(ready_at(dir.path(), now, Duration::from_secs(2)), Ready::Idle);
    assert_eq!(sender_ready_at(dir.path(), now, Duration::from_secs(2)), Ready::Busy);
    server.join().unwrap();
}

#[cfg(unix)]
fn claimed(dir: &SessionDir) {
    use std::io::Write;
    dir.set_handoff_main("main").unwrap();
    zygo_core::handoff::publish(dir, Some(1), true).unwrap();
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
    zygo_core::handoff::publish_file(dir, "main", "writer", file).unwrap();
    let code = zygo_core::handoff::authorize(dir, "main", "writer").unwrap().unwrap();
    assert_eq!(zygo_core::handoff::request(dir, "main", &code).unwrap(), "pending");
    assert_eq!(zygo_core::handoff::stopped(dir, "main").unwrap().as_deref(), Some("writer"));
}

#[cfg(unix)]
#[test]
fn manual_timeout_delivers_recovery_notice() {
    use std::os::unix::fs::PermissionsExt;
    use zygo_workspace::handoff::{clear_timeout, notice_manual_with, reserve};
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    dir.set_handoff_main("main").unwrap();
    let path = dir.root.join("handoff-attempt.json");
    std::fs::write(&path, r#"{"old_id":"main","nonce":"writer","last_confirmed_step":"clear_enter","phase":"clear_enter"}"#).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(reserve(&dir, "main", "writer").unwrap());
    clear_timeout(&dir, "main", "writer").unwrap();
    let script = temp.path().join("tmux");
    let log = temp.path().join("notice");
    std::fs::write(&script, format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n", log.display())).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(notice_manual_with(&dir, "main", "writer", |notice| {
        zygo_workspace::handoff::display_manual_notice(&script, std::path::Path::new("/socket"), "%1", notice)
    })
    .unwrap());
    let displayed = std::fs::read_to_string(log).unwrap();
    assert!(displayed.contains("display-message\n-l\n"));
    assert!(!displayed.contains("send-keys"));
    assert!(displayed.contains("clear_enter"));
    assert!(displayed.contains("successor"));
    assert!(displayed.contains("unsent text"));
    assert!(displayed.contains("handoff.md"));
}

#[cfg(unix)]
#[test]
fn manual_notice_uses_literal_display_not_terminal_input() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let script = temp.path().join("tmux");
    let log = temp.path().join("calls");
    std::fs::write(&script, format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n", log.display())).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(zygo_workspace::handoff::display_manual_notice(&script, std::path::Path::new("/socket"), "%1", "notice #{danger}"));
    let args = std::fs::read_to_string(log).unwrap();
    assert!(args.contains("display-message\n-l\n"));
    assert!(args.contains("notice #{danger}"));
    assert!(!args.contains("send-keys"));
}

#[cfg(unix)]
#[test]
fn manual_notice_is_visible_without_terminal_input_or_file_contents() {
    use std::os::unix::fs::PermissionsExt;
    use zygo_workspace::handoff::notice_manual_with;
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    let path = dir.root.join("handoff-attempt.json");
    std::fs::write(&path, r#"{"old_id":"main","nonce":"writer","last_confirmed_step":"text","phase":"manual","manual_action":"private-content"}"#)
        .unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let mut displayed = Vec::new();
    assert!(notice_manual_with(&dir, "main", "writer", |notice| {
        displayed.push(notice.to_owned());
        true
    })
    .unwrap());
    assert_eq!(displayed.len(), 1);
    let notice = &displayed[0];
    assert!(notice.contains("text"));
    assert!(notice.contains("unsent"));
    assert!(notice.contains("manually"));
    assert!(notice.contains("handoff.md"));
    assert!(!notice.contains("private-content"));
    assert!(!notice_manual_with(&dir, "main", "wrong", |_| panic!("wrong generation")).unwrap());
}

#[cfg(unix)]
#[test]
fn distinct_manual_generation_records_its_own_recovery() {
    use std::os::unix::fs::PermissionsExt;
    use zygo_workspace::handoff::{manual, reserve, Step};
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    let path = dir.root.join("handoff-attempt.json");
    std::fs::write(&path, r#"{"old_id":"previous","nonce":"previous-nonce","last_confirmed_step":"text","phase":"manual","manual_action":"old"}"#)
        .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(reserve(&dir, "main", "writer").unwrap());
    manual(&dir, "main", "writer", Step::Clear).unwrap();
    let state: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(state["old_id"], "main");
    assert_eq!(state["nonce"], "writer");
    assert_eq!(state["last_confirmed_step"], "none");
}

#[cfg(unix)]
#[test]
fn distinct_generation_after_manual_can_send_and_cannot_replay() {
    use std::os::unix::fs::PermissionsExt;
    use zygo_workspace::{
        handoff::{send_with, Outcome},
        mux,
    };
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    claimed(&dir);
    let state = dir.root.join("handoff-attempt.json");
    std::fs::write(
        &state,
        r#"{"old_id":"previous","nonce":"previous-nonce","last_confirmed_step":"text","phase":"manual","manual_action":"inspect"}"#,
    )
    .unwrap();
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o600)).unwrap();
    let script = temp.path().join("tmux");
    let log = temp.path().join("calls");
    std::fs::write(&script, format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\n", log.display())).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mux = mux::open(script, None);
    assert_eq!(send_with(&dir, "main", "writer", &mux, "%1", || true), Outcome::Sent);
    assert_eq!(send_with(&dir, "main", "writer", &mux, "%1", || true), Outcome::Manual);
    assert_eq!(std::fs::read_to_string(log).unwrap().lines().count(), 2);
}

#[cfg(unix)]
#[test]
fn sender_records_exact_keys_and_refuses_duplicate() {
    use std::os::unix::fs::PermissionsExt;
    use zygo_workspace::{
        handoff::{send_with, Outcome},
        mux,
    };
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    claimed(&dir);
    let script = temp.path().join("tmux");
    let log = temp.path().join("calls");
    std::fs::write(&script, format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\n", log.display())).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mux = mux::open(script, None);
    assert_eq!(send_with(&dir, "main", "writer", &mux, "%1", || true), Outcome::Sent);
    assert!(sent_clear(&dir, "main", "writer").unwrap());
    assert_eq!(send_with(&dir, "main", "writer", &mux, "%1", || true), Outcome::Manual);
    assert_eq!(std::fs::read_to_string(log).unwrap(), "-u send-keys -t %1 -l -- /clear\n-u send-keys -t %1 Enter\n");
}

#[cfg(unix)]
#[test]
fn sender_stops_after_consent_is_revoked() {
    use std::os::unix::fs::PermissionsExt;
    use zygo_workspace::{
        handoff::{send_with, Outcome},
        mux,
    };
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    claimed(&dir);
    let script = temp.path().join("tmux");
    let log = temp.path().join("calls");
    std::fs::write(&script, format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\n", log.display())).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mux = mux::open(script, None);
    let mut calls = 0;
    assert_eq!(
        send_with(&dir, "main", "writer", &mux, "%1", || {
            calls += 1;
            if calls == 2 {
                zygo_core::handoff::publish(&dir, Some(1), false).unwrap();
                false
            } else {
                true
            }
        }),
        Outcome::Manual
    );
    assert!(!sent_clear(&dir, "main", "writer").unwrap());
    assert_eq!(std::fs::read_to_string(log).unwrap(), "-u send-keys -t %1 -l -- /clear\n");
}

#[test]
fn no_transfer_has_not_sent_clear() {
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    assert!(!sent_clear(&dir, "conversation", "nonce").unwrap());
}

#[cfg(unix)]
#[test]
fn confirmation_requires_private_matching_record() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    let path = dir.root.join("handoff-attempt.json");
    std::fs::write(&path, r#"{"old_id":"conversation","nonce":"nonce","last_confirmed_step":"clear_enter"}"#).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(sent_clear(&dir, "conversation", "nonce").unwrap());
    assert!(!sent_clear(&dir, "other", "nonce").unwrap());
    assert!(!sent_clear(&dir, "conversation", "other").unwrap());
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(sent_clear(&dir, "conversation", "nonce").is_err());
}

#[cfg(unix)]
#[test]
fn reservation_requires_matching_release() {
    use zygo_workspace::handoff::{release, reserve, reserved};
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    assert!(!reserved(&dir.root));
    assert!(reserve(&dir, "main\nother", "nonce").unwrap());
    assert!(reserved(&dir.root));
    assert!(!reserve(&dir, "other", "nonce").unwrap());
    release(&dir, "main", "nonce");
    assert!(reserved(&dir.root));
    release(&dir, "main\nother", "nonce");
    assert!(!reserved(&dir.root));
}

#[cfg(unix)]
#[test]
fn readiness_refusal_records_private_manual_recovery_without_keys() {
    use std::os::unix::fs::PermissionsExt;
    use zygo_workspace::{
        handoff::{send_with, Outcome},
        mux,
    };
    for reason in ["missing status", "workers", "wrong identity", "busy prompt"] {
        let temp = tempfile::tempdir().unwrap();
        let dir = SessionDir::new(temp.path().join("session"));
        dir.create().unwrap();
        claimed(&dir);
        let script = temp.path().join("tmux");
        let log = temp.path().join("calls");
        std::fs::write(&script, format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\n", log.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mux = mux::open(script, None);
        let mut operations = Vec::new();
        assert_eq!(
            send_with(&dir, "main", "wrong", &mux, "%1", || {
                operations.push("ready");
                false
            }),
            Outcome::Manual
        );
        assert!(!dir.root.join("handoff-attempt.json").exists());
        assert!(operations.is_empty());
        assert_eq!(
            send_with(&dir, "main", "writer", &mux, "%1", || {
                operations.push(reason);
                false
            }),
            Outcome::Manual
        );
        assert_eq!(operations, [reason]);
        assert!(!log.exists());
        let path = dir.root.join("handoff-attempt.json");
        let state: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(state["last_confirmed_step"], "none");
        assert_eq!(state["phase"], "manual");
        assert!(state["manual_action"].as_str().unwrap().contains("handoff.md"));
        assert_eq!(std::fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
        assert_eq!(send_with(&dir, "main", "writer", &mux, "%1", || true), Outcome::Manual);
        assert!(!log.exists());
    }
}

#[cfg(unix)]
#[test]
fn failed_keys_are_recorded_and_never_replayed() {
    use std::os::unix::fs::PermissionsExt;
    use zygo_workspace::{
        handoff::{send_with, Outcome},
        mux,
    };
    for (failure, expected_step, expected_log) in
        [("literal", "none", "-u send-keys -t %1 -l -- /clear\n"), ("enter", "text", "-u send-keys -t %1 -l -- /clear\n-u send-keys -t %1 Enter\n")]
    {
        let temp = tempfile::tempdir().unwrap();
        let dir = SessionDir::new(temp.path().join("session"));
        dir.create().unwrap();
        claimed(&dir);
        let script = temp.path().join("tmux");
        let log = temp.path().join("calls");
        let fail_pattern = if failure == "literal" { "*--*" } else { "*Enter*" };
        std::fs::write(&script, format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\ncase \"$*\" in {}) exit 1;; esac\n", log.display(), fail_pattern))
            .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mux = mux::open(script, None);
        assert_eq!(send_with(&dir, "main", "writer", &mux, "%1", || true), Outcome::Manual);
        let state: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.root.join("handoff-attempt.json")).unwrap()).unwrap();
        assert_eq!(state["last_confirmed_step"], expected_step);
        assert!(state["manual_action"].as_str().unwrap().contains("handoff.md"));
        assert_eq!(send_with(&dir, "main", "writer", &mux, "%1", || true), Outcome::Manual);
        assert_eq!(std::fs::read_to_string(log).unwrap(), expected_log);
    }
}
