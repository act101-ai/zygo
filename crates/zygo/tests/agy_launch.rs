#![cfg(unix)]

mod common;

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zygo_core::session_dir::SessionDir;
use zygo_launch::env::Env;
use zygo_launch::launcher::AgentSession;
use zygo_launch::{LaunchOpts, Launcher};

#[test]
fn agy_mcp_without_a_live_session_is_refused() {
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["mcp", "--agent", "agy"])
        .env_remove("ZYGO_SESSION_DIR")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("live AGY session"));
}

#[test]
fn agy_launch_callback_guard() {
    let root = tempfile::tempdir().unwrap();
    let paths = common::home_paths(root.path());
    let agent = root.path().join("agy");
    std::fs::write(&agent, "#!/bin/sh\nif [ \"$1\" = --version ]; then printf '1.6.1\\n'; exit 0; fi\nprintf '%s' \"$ZYGO_SESSION_DIR\" > \"$HOME/session\"\n/bin/cp \"$2\" \"$HOME/settings\"\nwhile [ ! -e \"$HOME/stop\" ]; do /bin/sleep 0.01; done\n").unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let a = "11111111-1111-4111-8111-111111111111";
    let b = "22222222-2222-4222-8222-222222222222";
    for expected in [None, Some(a)] {
        for name in ["session", "settings", "stop"] {
            let _ = std::fs::remove_file(root.path().join(name));
        }
        let mut opts = LaunchOpts::new(
            Env(vec![("HOME".into(), root.path().into()), ("PATH".into(), root.path().into()), ("ZYGO_PREVIEW_CLIENT".into(), "agy".into())]),
            root.path().into(),
            paths.clone(),
        );
        let mut builtin = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
        builtin.remove("marketplace");
        opts.builtin = Some(builtin);
        opts.agent_session = expected.map(|id| AgentSession::Resume(id.into()));
        let stderr = Arc::new(Mutex::new(Vec::new()));
        opts.stderr = Some(stderr.clone());
        std::thread::scope(|scope| {
            let launch = scope.spawn(|| {
                let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::from(env!("CARGO_BIN_EXE_zygo")));
                Launcher::run(adapter.as_ref(), opts)
            });
            let result = std::panic::catch_unwind(|| {
                let deadline = Instant::now() + Duration::from_secs(3);
                while !root.path().join("settings").exists() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(10));
                }
                let sd = SessionDir::new(PathBuf::from(std::fs::read_to_string(root.path().join("session")).unwrap()));
                let settings: serde_json::Value = serde_json::from_slice(&std::fs::read(root.path().join("settings")).unwrap()).unwrap();
                let command = settings["statusLine"]["command"].as_str().unwrap();
                let callback = |session: Option<&str>, conversation: Option<&str>| {
                    let payload = serde_json::json!({"session_id": session, "conversation_id": conversation});
                    let mut child = Command::new("sh")
                        .arg("-c")
                        .arg(command)
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped())
                        .spawn()
                        .unwrap();
                    child.stdin.take().unwrap().write_all(payload.to_string().as_bytes()).unwrap();
                    let output = child.wait_with_output().unwrap();
                    assert!(output.status.success());
                    output
                };
                assert_eq!(sd.agy_identity().as_deref(), expected);
                let rejected = callback(None, None);
                assert!(rejected.stdout.is_empty() && rejected.stderr.is_empty());
                assert_eq!(sd.agy_identity().as_deref(), expected);
                let rejected = callback(Some(a), Some(b));
                assert!(rejected.stdout.is_empty() && rejected.stderr.is_empty());
                assert_eq!(sd.agy_identity().as_deref(), expected);
                if expected.is_some() {
                    let rejected = callback(Some(b), Some(b));
                    assert!(rejected.stdout.is_empty() && rejected.stderr.is_empty());
                    assert_eq!(sd.agy_identity().as_deref(), expected);
                }
                let accepted = callback(Some(a), Some(a));
                assert_eq!(
                    sd.agy_identity().as_deref(),
                    Some(a),
                    "command: {command}; stdout: {}; stderr: {}",
                    String::from_utf8_lossy(&accepted.stdout),
                    String::from_utf8_lossy(&accepted.stderr)
                );
                let rejected = callback(Some(b), Some(b));
                assert!(rejected.stdout.is_empty() && rejected.stderr.is_empty());
                assert_eq!(sd.agy_identity().as_deref(), Some(a));
                let requests = [
                    serde_json::json!({"jsonrpc":"2.0", "id":1, "method":"tools/list"}),
                    serde_json::json!({"jsonrpc":"2.0", "id":2, "method":"tools/call", "params":{"name":"result_view", "arguments":{"id":"missing"}}}),
                    serde_json::json!({"jsonrpc":"2.0", "id":3, "method":"tools/call", "params":{"name":"result_view", "arguments":{"id":"missing"}, "_meta":{"antigravity.google/conversation_id":b, "antigravity.google/root_conversation_id":b}}}),
                    serde_json::json!({"jsonrpc":"2.0", "id":4, "method":"tools/call", "params":{"name":"result_view", "arguments":{"id":"missing"}, "_meta":{"antigravity.google/conversation_id":a, "antigravity.google/root_conversation_id":a}}}),
                ];
                let mut child = Command::new(env!("CARGO_BIN_EXE_zygo"))
                    .args(["mcp", "--agent", "agy"])
                    .env("ZYGO_SESSION_DIR", &sd.root)
                    .env("HOME", root.path())
                    .current_dir(root.path())
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                let mut stdin = child.stdin.take().unwrap();
                for request in requests {
                    writeln!(stdin, "{request}").unwrap();
                }
                drop(stdin);
                let output = child.wait_with_output().unwrap();
                assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
                let replies: Vec<serde_json::Value> =
                    output.stdout.split(|b| *b == b'\n').filter(|s| !s.is_empty()).map(|s| serde_json::from_slice(s).unwrap()).collect();
                assert!(replies[0]["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "result_view"));
                assert!(replies[1]["error"]["message"].as_str().unwrap().contains("identity rejected"));
                assert!(replies[2]["error"]["message"].as_str().unwrap().contains("identity rejected"));
                assert_eq!(replies[3]["id"], 4);
                assert_ne!(replies[3]["error"]["message"], "Invalid params: AGY identity rejected");
            });
            std::fs::write(root.path().join("stop"), "").unwrap();
            let outcome = launch.join().unwrap();
            assert_eq!(outcome.code, 0, "{}", String::from_utf8_lossy(&stderr.lock().unwrap()));
            if let Err(error) = result {
                std::panic::resume_unwind(error);
            }
        });
    }
}

#[test]
fn agy_hook_registration_and_identity_guard() {
    let config: serde_json::Value = serde_json::from_str(include_str!("../../../.agents/hooks.json")).unwrap();
    let group = &config["zygo"];
    assert_eq!(group["enabled"], true);
    assert_eq!(group["PostToolUse"][0]["matcher"], ".*");
    for (hook, event) in [(&group["PreInvocation"][0], "prompt"), (&group["Stop"][0], "stop"), (&group["PostToolUse"][0]["hooks"][0], "tool-end")] {
        assert_eq!(hook["type"], "command");
        assert_eq!(hook["timeout"], 2);
        let command = hook["command"].as_str().unwrap();
        assert_eq!(command, format!("zygo hook workspace --event {event} --agent agy"));
        let root = tempfile::tempdir().unwrap();
        let bin = root.path().join("bin");
        let session = root.path().join("session");
        std::fs::create_dir(&bin).unwrap();
        std::fs::create_dir(&session).unwrap();
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_zygo"), bin.join("zygo")).unwrap();
        let sd = SessionDir::new(session.clone());
        let run = |payload: serde_json::Value| {
            let mut child = Command::new("/bin/sh")
                .arg("-c")
                .arg(command)
                .env("PATH", &bin)
                .env("HOME", root.path())
                .env("ZYGO_SESSION_DIR", &session)
                .env_remove("ZYGO_WORKSPACE")
                .current_dir(root.path())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(payload.to_string().as_bytes()).unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success());
            out
        };
        let a = "11111111-1111-4111-8111-111111111111";
        let b = "22222222-2222-4222-8222-222222222222";
        for payload in [
            serde_json::json!({"conversationId": null, "rootConversationId": null}),
            serde_json::json!({"conversationId": a, "rootConversationId": b}),
            serde_json::json!({"session_id": a, "conversation_id": a}),
        ] {
            let out = run(payload);
            assert!(out.stdout.is_empty() && out.stderr.is_empty());
            assert_eq!(std::fs::read_dir(&session).unwrap().count(), 0);
        }
        let out = run(serde_json::json!({"conversationId": a, "rootConversationId": a}));
        assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(sd.agy_identity().as_deref(), Some(a));
        let before = std::fs::read_dir(&session).unwrap().count();
        let out = run(serde_json::json!({"conversationId": b, "rootConversationId": b}));
        assert!(out.stdout.is_empty() && out.stderr.is_empty());
        assert_eq!(sd.agy_identity().as_deref(), Some(a));
        assert_eq!(std::fs::read_dir(&session).unwrap().count(), before);
    }
}
