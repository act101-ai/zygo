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
        let mut opts =
            LaunchOpts::new(Env(vec![("HOME".into(), root.path().into()), ("PATH".into(), root.path().into())]), root.path().into(), paths.clone());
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
fn agy_hook_native_turn_replay_with_unread_mail() {
    use std::collections::BTreeMap;
    use zygo_core::plugin_set::ActiveSet;
    use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
    use zygo_workspace::state::{MemberRecord, MemberState, Phase, Store};

    let home = tempfile::tempdir().unwrap();
    let paths = common::home_paths(home.path());
    zygo_plugins::testing::install_default_set(&paths).unwrap();
    let dir = SessionDir::new(paths.sessions_dir.join("01JTESTSESSIONAAAAAAAAAAAA"));
    dir.create().unwrap();
    let ws_id = "0123456789abcdef";
    let pane = "kaaaaaaaa";
    let agent = "agy".parse().unwrap();
    let workspace = ViewWorkspace { member: Member { ws_id: ws_id.into(), pane: pane.into(), ..Default::default() }, ..Default::default() };
    SessionView { session: "01JTESTSESSIONAAAAAAAAAAAA".into(), agent, workspace: Some(workspace), mail: true, ..Default::default() }
        .save(&dir)
        .unwrap();
    ActiveSet::save(&zygo_plugins::testing::default_set_active(&paths, &[]).unwrap(), &dir).unwrap();
    let mut member = MemberRecord::new(agent);
    member.state = MemberState::Running;
    Store::open(&paths, ws_id)
        .update(Duration::from_secs(5), &mut |w| {
            w.name = "app".into();
            w.tmux_session = "zygo-app".into();
            w.common_dir = home.path().join("app/.git");
            w.main_root = home.path().join("app");
            w.loadout = "solo".into();
            w.phase = Phase::Up;
            w.members = BTreeMap::from([(pane.into(), member.clone())]);
            Ok(())
        })
        .unwrap();
    let new = zygo_workspace::mail::mail_dir(&paths, ws_id).join(pane).join("new");
    std::fs::create_dir_all(&new).unwrap();
    std::fs::write(new.join("01J00000000000000000000000.json"), "{}").unwrap();
    let state = home.path().join(".local/state/zygo/workspaces");
    std::fs::create_dir_all(state.parent().unwrap()).unwrap();
    std::fs::rename(paths.workspaces_dir(), state).unwrap();
    let id = "11111111-1111-4111-8111-111111111111";
    let prompt = serde_json::json!({"conversationId": id, "rootConversationId": id});
    let stop = serde_json::json!({"conversationId": id, "rootConversationId": id, "fullyIdle": true, "continuationActive": false, "terminationReason": "NO_TOOL_CALL"});
    let run = |event: &str, payload: &serde_json::Value| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
        common::scratch_home(&mut cmd, home.path());
        let mut child = cmd
            .args(["hook", "workspace", "--event", event, "--agent", "agy"])
            .env("ZYGO_SESSION_DIR", &dir.root)
            .env("ZYGO_WORKSPACE", ws_id)
            .current_dir(home.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(payload.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        out.stdout
    };
    let expected_prompt = serde_json::json!({
        "injectSteps": [{"systemMessage": {"systemMessage": "zygo: 1 new messages; read them with mail_read"}}]
    });
    let prompt_out: serde_json::Value = serde_json::from_slice(&run("prompt", &prompt)).unwrap();
    assert_eq!(prompt_out, expected_prompt);
    assert!(zygo_workspace::activity::read(&dir).unwrap().busy);
    let output: serde_json::Value = serde_json::from_slice(&run("stop", &stop)).unwrap();
    assert_eq!(output, serde_json::json!({"decision":"continue", "reason":"zygo: 1 new messages; read them with mail_read"}));
    assert!(zygo_workspace::activity::read(&dir).unwrap().busy);
    let prompt_out: serde_json::Value = serde_json::from_slice(&run("prompt", &prompt)).unwrap();
    assert_eq!(prompt_out, expected_prompt);
    assert!(run("stop", &stop).is_empty());
    assert!(!zygo_workspace::activity::read(&dir).unwrap().busy);
}

#[test]
fn agy_hook_registration_and_identity_guard() {
    let root = tempfile::tempdir().unwrap();
    let paths = common::home_paths(root.path());
    let agent = root.path().join("agy");
    std::fs::write(
        &agent,
        "#!/bin/sh\nif [ \"$1\" = --version ]; then printf '1.6.1\\n'; exit 0; fi\nprintf '%s' \"$ZYGO_SESSION_DIR\" > \"$HOME/session\"\n/bin/cp \"$ZYGO_SESSION_DIR/agy/.agents/plugins/zygo/hooks.json\" \"$HOME/hooks.json\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut opts =
        LaunchOpts::new(Env(vec![("HOME".into(), root.path().into()), ("PATH".into(), root.path().into())]), root.path().into(), paths.clone());
    let mut builtin = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    builtin.remove("marketplace");
    opts.builtin = Some(builtin);
    let stderr = Arc::new(Mutex::new(Vec::new()));
    opts.stderr = Some(stderr.clone());
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::from(env!("CARGO_BIN_EXE_zygo")));
    let outcome = Launcher::run(adapter.as_ref(), opts);
    assert_eq!(outcome.code, 0, "{}", String::from_utf8_lossy(&stderr.lock().unwrap()));

    let session = PathBuf::from(std::fs::read_to_string(root.path().join("session")).unwrap());
    let hooks_path = root.path().join("hooks.json");
    let config: serde_json::Value = serde_json::from_slice(&std::fs::read(&hooks_path).unwrap()).unwrap();
    let group = &config["zygo"];
    assert_eq!(group["enabled"], true);
    assert_eq!(group["PostToolUse"][0]["matcher"], ".*");
    assert_eq!(group["PreToolUse"][0]["matcher"], ".*");
    for (hook, tail) in [
        (&group["SessionStart"][0], "hook session-start --agent agy"),
        (&group["PreInvocation"][0], "hook workspace --event prompt --agent agy"),
        (&group["PreToolUse"][0]["hooks"][0], "hook guard --agent agy"),
        (&group["PostToolUse"][0]["hooks"][0], "hook workspace --event tool-end --agent agy"),
        (&group["Stop"][0], "hook workspace --event stop --agent agy"),
    ] {
        assert_eq!(hook["type"], "command");
        assert_eq!(hook["timeout"], 5);
        let command = hook["command"].as_str().unwrap();
        assert!(command.ends_with(tail), "command: {command}; expected suffix: {tail}");
    }

    for (hook, event) in [(&group["PreInvocation"][0], "prompt"), (&group["Stop"][0], "stop"), (&group["PostToolUse"][0]["hooks"][0], "tool-end")] {
        let command = hook["command"].as_str().unwrap();
        let fresh_session = root.path().join(format!("guard-{event}"));
        std::fs::create_dir(&fresh_session).unwrap();
        let sd = SessionDir::new(fresh_session.clone());
        let rewritten = command.replace(&session.to_string_lossy().into_owned(), &fresh_session.to_string_lossy());
        let run = |payload: serde_json::Value| {
            let mut child = Command::new("/bin/sh")
                .arg("-c")
                .arg(&rewritten)
                .env("HOME", root.path())
                .env_remove("ZYGO_WORKSPACE")
                .current_dir(root.path())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(payload.to_string().as_bytes()).unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "{event}: {}", String::from_utf8_lossy(&out.stderr));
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
            assert_eq!(std::fs::read_dir(&fresh_session).unwrap().count(), 0);
        }
        let out = run(serde_json::json!({"conversationId": a, "rootConversationId": a}));
        assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(sd.agy_identity().as_deref(), Some(a));
        let before = std::fs::read_dir(&fresh_session).unwrap().count();
        let out = run(serde_json::json!({"conversationId": b, "rootConversationId": b}));
        assert!(out.stdout.is_empty() && out.stderr.is_empty());
        assert_eq!(sd.agy_identity().as_deref(), Some(a));
        assert_eq!(std::fs::read_dir(&fresh_session).unwrap().count(), before);
    }
}

#[test]
fn agy_hook_style_pre_invocation_lifecycle() {
    let root = tempfile::tempdir().unwrap();
    let session = root.path().join("session");
    std::fs::create_dir(&session).unwrap();
    let sd = SessionDir::new(session.clone());
    let tx = root.path().join("transcript.jsonl");
    let main_id = "11111111-1111-4111-8111-111111111111";
    let child_id = "22222222-2222-4222-8222-222222222222";
    let body = "STYLE_MK_A4_R1: concise bullet style";
    let marker = zygo_launch::client::agy::style_marker("zygo:concise", body);

    let run = |conv: &str, root_conv: &str| {
        let payload = serde_json::json!({
            "hookEventName": "PreInvocation",
            "conversationId": conv,
            "rootConversationId": root_conv,
            "transcriptPath": tx.to_string_lossy(),
            "initialNumSteps": 1,
            "invocationNum": 0
        });
        let mut child = Command::new(env!("CARGO_BIN_EXE_zygo"))
            .args(["hook", "workspace", "--event", "prompt", "--agent", "agy"])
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
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
        out.stdout
    };

    // Absent agy-style.json (`none`): emits zero output.
    assert!(run(main_id, main_id).is_empty());

    // Selected style startup: emits injectSteps with systemMessage.
    zygo_launch::client::agy::write_session_style(&sd, "zygo:concise", body).unwrap();
    let out = run(main_id, main_id);
    let reply: serde_json::Value = serde_json::from_slice(&out).expect("startup must emit injectSteps JSON");
    let injected = reply["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap();
    assert!(injected.contains(&marker) && injected.contains(body), "{reply}");

    // Child subagent: emits zero output.
    assert!(run(child_id, main_id).is_empty());

    // Resume / duplicate: active SYSTEM_SDK SYSTEM_MESSAGE suppresses re-injection.
    let active_tx = format!(
        "{}\n{}\n",
        serde_json::json!({"source": "USER_EXPLICIT", "type": "USER_INPUT", "status": "DONE", "content": "hi"}),
        serde_json::json!({"source": "SYSTEM_SDK", "type": "SYSTEM_MESSAGE", "status": "DONE", "content": injected})
    );
    std::fs::write(&tx, &active_tx).unwrap();
    assert!(run(main_id, main_id).is_empty());

    // Compaction CHECKPOINT drops earlier active copy: restores once, then skips again.
    let after_compact = format!(
        "{active_tx}{}\n",
        serde_json::json!({"source": "SYSTEM", "type": "CHECKPOINT", "status": "DONE", "content": format!("summary {marker}")})
    );
    std::fs::write(&tx, &after_compact).unwrap();
    let restored: serde_json::Value = serde_json::from_slice(&run(main_id, main_id)).expect("post-CHECKPOINT must restore");
    let restored_text = restored["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap();
    assert!(restored_text.contains(&marker));
    std::fs::write(
        &tx,
        format!(
            "{after_compact}{}\n",
            serde_json::json!({"source": "SYSTEM_SDK", "type": "SYSTEM_MESSAGE", "status": "DONE", "content": restored_text})
        ),
    )
    .unwrap();
    assert!(run(main_id, main_id).is_empty());
}

#[test]
fn agy_mail_override_saves_closes_restore_and_reloads_on_resume() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let config = root.join("config.toml");
    std::fs::write(&config, "").unwrap();
    let id = "11111111-1111-4111-8111-111111111111";
    let zygo = env!("CARGO_BIN_EXE_zygo");
    let script = format!(
        "#!/bin/sh\nset -e\nif [ \"$1\" = --version ]; then printf '1.6.1\\n'; exit 0; fi\n\
         cp \"$ZYGO_SESSION_DIR/view.json\" '{root}/view-'\"$STEP\"\n\
         if [ \"$STEP\" = first ]; then\n\
           '{zygo}' output-style none >/dev/null\n\
         else\n\
           cp \"$ZYGO_SESSION_DIR/overrides.json\" '{root}/resumed-overrides.json'\n\
         fi\n",
        root = root.display(),
        zygo = zygo,
    );
    let agy_bin = bin.join("agy");
    std::fs::write(&agy_bin, script).unwrap();
    std::fs::set_permissions(&agy_bin, std::fs::Permissions::from_mode(0o755)).unwrap();

    for step in ["first", "resume"] {
        let out = Command::new(zygo)
            .args(["agy", "--", "--conversation", id])
            .env_clear()
            .current_dir(root)
            .env("HOME", root)
            .env("ZYGO_CONFIG", &config)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("XDG_CONFIG_HOME", root.join(".config"))
            .env("XDG_DATA_HOME", root.join(".local/share"))
            .env("XDG_CACHE_HOME", root.join(".cache"))
            .env("XDG_STATE_HOME", root.join(".local/state"))
            .env("STEP", step)
            .output()
            .unwrap();
        let combined = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{step}: {combined}");
        assert!(!combined.contains("missing agent session or native store"), "{step}: {combined}");
        assert!(!combined.contains("cannot save session overrides"), "{step}: {combined}");
    }

    let first_view: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("view-first")).unwrap()).unwrap();
    let restore_store = zygo_core::restore_record::RestoreStore::new(root.join(".local/state/zygo/restore"));
    assert_eq!(restore_store.get(first_view["session"].as_str().unwrap()), None, "clean exit must close restore record");

    let resumed: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("resumed-overrides.json")).unwrap()).unwrap();
    assert_eq!(resumed["output_style"], "none", "explicit resume must reload saved AGY override");
}

#[test]
fn zygo_agy_with_profile_starts_through_proxy_and_stops_on_bad_cases() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let config = root.join("config.toml");
    std::fs::write(
        &config,
        r#"[user]
default_profile = "work"
transport = "proxy"

[provider.mock]
kind = "api-key"
base_url = "https://mock.invalid"
dialects = ["anthropic"]
key = "env:MOCK_TEST_KEY"

[[model]]
id = "mock-lead"
[[model.route]]
provider = "mock"
upstream_model = "up-lead"

[profile.work]
overrides = { lead = "mock-lead" }
"#,
    )
    .unwrap();
    let zygo = env!("CARGO_BIN_EXE_zygo");
    let stub = bin.join("agy");
    let script = format!(
        r#"#!/bin/sh
set -e
if [ "$1" = --version ]; then printf '1.6.2\n'; exit 0; fi
if [ "$1" = server ] && [ "$2" = status ]; then exit 1; fi
if [ "$1" = models ]; then
  if [ -n "${{AGY_LLM_GATEWAY_URL:-}}" ]; then
    python3 -c 'import json, os, urllib.request
url = os.environ["AGY_LLM_GATEWAY_URL"].rstrip("/") + "/v1beta/models?pageSize=1000"
headers = {{"User-Agent": "antigravity/1.6.2 auth_method=gateway", "Authorization": "Bearer " + os.environ["AGY_LLM_GATEWAY_API_KEY"]}}
headers.update(json.loads(os.environ.get("AGY_LLM_GATEWAY_HEADERS", "{{}}")))
req = urllib.request.Request(url, headers=headers)
with urllib.request.urlopen(req, timeout=5) as resp:
    resp.read()
'
  fi
  exit 0
fi
printf '%s\n' "$@" > '{root}/argv.txt'
printf 'URL=%s\nKEY=%s\nHEADERS=%s\n' "${{AGY_LLM_GATEWAY_URL:-}}" "${{AGY_LLM_GATEWAY_API_KEY:-}}" "${{AGY_LLM_GATEWAY_HEADERS:-}}" > '{root}/env.txt'
"#,
        root = root.display()
    );
    std::fs::write(&stub, script).unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();

    let run = |args: &[&str]| {
        Command::new(zygo)
            .args(args)
            .env_clear()
            .current_dir(root)
            .env("HOME", root)
            .env("ZYGO_CONFIG", &config)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("XDG_CONFIG_HOME", root.join(".config"))
            .env("XDG_DATA_HOME", root.join(".local/share"))
            .env("XDG_CACHE_HOME", root.join(".cache"))
            .env("XDG_STATE_HOME", root.join(".local/state"))
            .env("MOCK_TEST_KEY", "sk-made-up-test-key")
            .output()
            .unwrap()
    };

    // Plain `zygo agy` stays native despite user.default_profile and user.transport.
    let native = run(&["agy"]);
    assert!(native.status.success(), "{}", String::from_utf8_lossy(&native.stderr));
    let native_err = String::from_utf8_lossy(&native.stderr);
    assert!(!native_err.to_ascii_lowercase().contains("profile"), "{native_err}");
    let native_env = std::fs::read_to_string(root.join("env.txt")).unwrap();
    assert!(native_env.contains("URL=\n"), "{native_env}");

    // `zygo agy --profile work` starts through proxy after proof.
    let proxied = run(&["agy", "--profile", "work"]);
    assert!(proxied.status.success(), "{}", String::from_utf8_lossy(&proxied.stderr));
    let proxied_err = String::from_utf8_lossy(&proxied.stderr);
    assert!(proxied_err.contains("zygo: agy uses profile work through the zygo proxy"), "{proxied_err}");
    let argv = std::fs::read_to_string(root.join("argv.txt")).unwrap();
    assert!(argv.lines().any(|l| l == "--no-server"), "{argv}");
    let proxied_env = std::fs::read_to_string(root.join("env.txt")).unwrap();
    assert!(proxied_env.contains("URL=http://127.0.0.1:") && proxied_env.contains("/genai\n"), "{proxied_env}");

    // Missing profile stops exit 2.
    let missing = run(&["agy", "--profile", "missing"]);
    assert_eq!(missing.status.code(), Some(2), "{}", String::from_utf8_lossy(&missing.stderr));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("zygo: profile missing: not found; agy was not started"));

    // Proxy flag without explicit profile stops exit 2.
    let no_prof = run(&["agy", "--transport", "proxy"]);
    assert_eq!(no_prof.status.code(), Some(2), "{}", String::from_utf8_lossy(&no_prof.stderr));
    assert!(String::from_utf8_lossy(&no_prof.stderr).contains("zygo: agy uses the proxy only with a profile; add --profile <name>"));

    // Resume of an unrecorded conversation in proxy mode stops exit 2 with AP§10 line.
    let resume = run(&["agy", "--profile", "work", "--", "--conversation", "11111111-1111-4111-8111-111111111111"]);
    assert_eq!(resume.status.code(), Some(2), "{}", String::from_utf8_lossy(&resume.stderr));
    assert!(
        String::from_utf8_lossy(&resume.stderr).contains(
            "zygo: conversation 11111111-1111-4111-8111-111111111111 was made without a profile; resume it without --profile, or start a new conversation"
        ),
        "{}",
        String::from_utf8_lossy(&resume.stderr)
    );
}

#[test]
fn agy_proxy_hook_records_mode_and_enforces_resume_across_modes() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let config = root.join("config.toml");
    std::fs::write(
        &config,
        r#"[provider.mock]
kind = "api-key"
base_url = "https://mock.invalid"
dialects = ["anthropic"]
key = "env:MOCK_TEST_KEY"

[[model]]
id = "mock-lead"
[[model.route]]
provider = "mock"
upstream_model = "up-lead"

[profile.work]
overrides = { lead = "mock-lead" }

[profile.alt]
overrides = { lead = "mock-lead" }
"#,
    )
    .unwrap();
    let conv_id = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let native_id = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    let zygo = env!("CARGO_BIN_EXE_zygo");
    let stub = bin.join("agy");
    let script = format!(
        r#"#!/bin/sh
set -e
if [ "$1" = --version ]; then printf '1.6.2\n'; exit 0; fi
if [ "$1" = server ] && [ "$2" = status ]; then exit 1; fi
if [ "$1" = models ]; then
  if [ -n "${{AGY_LLM_GATEWAY_URL:-}}" ]; then
    python3 -c 'import json, os, urllib.request
url = os.environ["AGY_LLM_GATEWAY_URL"].rstrip("/") + "/v1beta/models?pageSize=1000"
headers = {{"User-Agent": "antigravity/1.6.2 auth_method=gateway", "Authorization": "Bearer " + os.environ["AGY_LLM_GATEWAY_API_KEY"]}}
headers.update(json.loads(os.environ.get("AGY_LLM_GATEWAY_HEADERS", "{{}}")))
req = urllib.request.Request(url, headers=headers)
with urllib.request.urlopen(req, timeout=5) as resp:
    resp.read()
'
  fi
  exit 0
fi
if [ "${{EMIT_HOOK:-no}}" = yes ]; then
  printf '{{"conversationId":"{conv_id}","rootConversationId":"{conv_id}"}}' | '{zygo}' hook workspace --event prompt --agent agy >/dev/null
fi
"#
    );
    std::fs::write(&stub, script).unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();

    let run = |args: &[&str], emit_hook: bool| {
        Command::new(zygo)
            .args(args)
            .env_clear()
            .current_dir(root)
            .env("HOME", root)
            .env("ZYGO_CONFIG", &config)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("XDG_CONFIG_HOME", root.join(".config"))
            .env("XDG_DATA_HOME", root.join(".local/share"))
            .env("XDG_CACHE_HOME", root.join(".cache"))
            .env("XDG_STATE_HOME", root.join(".local/state"))
            .env("MOCK_TEST_KEY", "sk-made-up-test-key")
            .env("EMIT_HOOK", if emit_hook { "yes" } else { "no" })
            .output()
            .unwrap()
    };

    // 1. Proxy session starts and hook records conv_id with profile `work`.
    let out = run(&["agy", "--profile", "work"], true);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let store = zygo_core::resume_transport::ResumeTransportStore::new(root.join(".local/state/zygo/resume-transport"));
    let hist = zygo_core::resume_transport::normalize_store_path(root.join(".gemini/antigravity-cli")).unwrap();
    let key = zygo_core::resume_transport::Key::new("agy", &hist, conv_id).unwrap();
    assert_eq!(store.get(&key).unwrap(), Some(zygo_core::Transport::Proxy));
    assert_eq!(store.get_profile(&key).unwrap().as_deref(), Some("work"));

    // 2. Native resume of conv_id fails exit 2 naming profile `work`.
    let out = run(&["agy", "--", "--conversation", conv_id], false);
    assert_eq!(out.status.code(), Some(2), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(&format!("zygo: conversation {conv_id} was made with profile work; add --profile work")),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 3. Native --continue fails exit 2 because history folder has a proxy entry.
    let out = run(&["agy", "--", "--continue"], false);
    assert_eq!(out.status.code(), Some(2), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("zygo: name the conversation: --conversation <id>"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 4. Native resume of unrecorded native_id starts cleanly.
    let out = run(&["agy", "--", "--conversation", native_id], false);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    // 5. Proxy resume of conv_id with another profile `alt` succeeds (and mode record stays Proxy).
    let out = run(&["agy", "--profile", "alt", "--", "--conversation", conv_id], false);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(store.get(&key).unwrap(), Some(zygo_core::Transport::Proxy));
    assert_eq!(store.get_profile(&key).unwrap().as_deref(), Some("work"));

    // 6. Proxy resume of unrecorded native_id fails exit 2.
    let out = run(&["agy", "--profile", "work", "--", "--conversation", native_id], false);
    assert_eq!(out.status.code(), Some(2), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(&format!(
            "zygo: conversation {native_id} was made without a profile; resume it without --profile, or start a new conversation"
        )),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
