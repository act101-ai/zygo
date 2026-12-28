#[cfg(unix)]
mod common;

use std::process::Command;
use zygo_core::{session_dir::SessionDir, session_view::SessionView, Transport};

#[cfg(unix)]
#[test]
fn local_exit_preserves_known_details_without_usage() {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::{Arc, Mutex};
    use zygo_launch::client::claude_code::ClaudeCode;
    use zygo_launch::env::Env;
    use zygo_launch::launcher::AgentSession;
    use zygo_launch::{LaunchOpts, Launcher};

    let root = tempfile::tempdir().unwrap();
    let paths = common::home_paths(root.path());
    std::fs::write(&paths.config_file, "[profile.fast]\ncompact = \"200k\"\n").unwrap();
    let child = root.path().join("child");
    let record = root.path().join("session");
    std::fs::write(
        &child,
        format!("#!/bin/sh\nif [ \"$1\" = --version ]; then printf '2.1.0\\n'; else printf %s \"$ZYGO_SESSION\" > '{}'; fi\n", record.display()),
    )
    .unwrap();
    std::fs::set_permissions(&child, std::fs::Permissions::from_mode(0o755)).unwrap();
    let adapter = ClaudeCode::new(child.to_str().unwrap(), root.path().join("settings.json"), root.path().join("zygo"));
    let mut opts = LaunchOpts::new(Env(vec![("HOME".into(), root.path().into()), ("NO_COLOR".into(), "1".into())]), root.path().into(), paths);
    let mut builtin = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    builtin.remove("marketplace");
    opts.builtin = Some(builtin);
    opts.top = Some(None);
    opts.stderr_tty = Some(true);
    opts.transport = Some(Transport::LocalOnly);
    opts.profile = Some("fast".into());
    opts.agent_session = Some(AgentSession::Preassign("12345678-1234-1234-1234-123456789abc".into()));
    let output = Arc::new(Mutex::new(Vec::new()));
    opts.stderr = Some(output.clone());
    let result = Launcher::run(&adapter, opts);
    let text = String::from_utf8(output.lock().unwrap().clone()).unwrap();
    assert_eq!(result.code, 0, "{text}");
    let session = std::fs::read_to_string(record).unwrap();
    assert!(text.contains(&format!(" · {session}")), "{text}");
    assert!(text.contains("profile fast · "), "{text}");
    assert!(text.contains("resume   zygo claude --profile fast --transport local-only -- --resume=12345678-1234-1234-1234-123456789abc"), "{text}");
    assert!(!text.contains("usage"), "{text}");
    assert!(!text.contains("0 requests"), "{text}");
}

#[cfg(unix)]
#[test]
fn local_member_replay() {
    use common::workspace::{Guarded, Harness, WS_ID};
    use zygo_workspace::state::{MemberRecord, Pane, PaneKind};

    let h = Harness::no_tmux();
    h.config("[user]\ntransport = \"local-only\"");
    let agent = "claude-code".parse().unwrap();
    let overrides = serde_json::json!({"learn_capture": true, "redaction_content": false});
    let mut member = MemberRecord::new(agent);
    member.overrides = Some(overrides.clone());
    let key = "kaaaaaaaa";
    h.seed(WS_ID, &mut |w| {
        w.panes = vec![Pane { key: key.into(), cwd: h.repo(), kind: PaneKind::Agent(agent), ..Default::default() }];
        w.members.insert(key.into(), member.clone());
    });
    let (out, mut env) = h.stub(agent, "replay");
    let control = h.root().join("control");
    env.push(("ZYGO_STUB_CONTROL", control.clone().into()));
    let extra: Vec<_> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let mut child = Guarded::spawn(h.zygo(&["ws", "run", "--ws-id", WS_ID, "--pane", key], &extra));
    let start = std::time::Instant::now();
    while !control.join("done").exists() && start.elapsed() < std::time::Duration::from_secs(8) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let agent_env: serde_json::Value = serde_json::from_slice(&std::fs::read(out.join("env.json")).unwrap()).unwrap();
    let session = std::path::PathBuf::from(agent_env["ZYGO_SESSION_DIR"].as_str().unwrap());
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(session.join("overrides.json")).unwrap()).unwrap();
    let view = SessionView::load(&SessionDir::new(session.clone())).unwrap();
    let log = std::fs::read_to_string(session.join("session.log")).unwrap_or_default();
    let record = h.store(WS_ID).read().unwrap().unwrap().members[key].clone();
    common::stub_control(&control, "exit 0").unwrap();
    assert!(child.wait("ws run").success());
    assert_eq!(saved, overrides);
    assert_eq!(view.transport, Transport::LocalOnly);
    assert!(view.learn_capture);
    assert!(!log.contains("session settings:"), "{log}");
    assert_eq!(record.overrides.as_ref(), Some(&overrides));
    assert_eq!(record.zygo_session.as_deref(), agent_env["ZYGO_SESSION"].as_str());
}

#[test]
fn local_controls_refuse_proxy_settings_without_writes() {
    let root = tempfile::tempdir().unwrap();
    let session = root.path().join(".cache/zygo/sessions/localtest");
    std::fs::create_dir_all(&session).unwrap();
    SessionView { session: "localtest".into(), transport: Transport::LocalOnly, ..Default::default() }
        .save(&SessionDir::new(session.clone()))
        .unwrap();
    let overrides = session.join("overrides.json");
    std::fs::write(&overrides, b"{}\n").unwrap();
    let config = root.path().join(".config/zygo/config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(&config, b"# unchanged\n").unwrap();
    for args in [vec!["compact", "off"], vec!["redaction", "content", "off", "--save"], vec!["learn", "capture", "off", "--save"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
            .args(&args)
            .env("HOME", root.path())
            .env("XDG_CONFIG_HOME", root.path().join("config"))
            .env("XDG_CACHE_HOME", root.path().join("cache"))
            .env("ZYGO_SESSION", "localtest")
            .env("ZYGO_SESSION_DIR", &session)
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && error.contains("local-only"), "{args:?}: {error}");
        assert_eq!(std::fs::read(&overrides).unwrap(), b"{}\n");
        assert_eq!(std::fs::read(&config).unwrap(), b"# unchanged\n");
    }
}

#[cfg(unix)]
#[test]
fn local_hud_ignores_proxy_cache_and_keeps_local_fields() {
    use std::time::{Duration, Instant};
    use zygo_hooks::statusline::data::collect;
    use zygo_hooks::statusline::render::Outcome;

    let root = tempfile::tempdir().unwrap();
    let paths = common::home_paths(root.path());
    let session = root.path().join("session");
    std::fs::create_dir(&session).unwrap();
    SessionView { session: "local-test".into(), transport: Transport::LocalOnly, profile: Some("fast".into()), ..Default::default() }
        .save(&SessionDir::new(session.clone()))
        .unwrap();
    std::fs::write(session.join("statusline.json"), r#"{"v":2,"outcome":"offline","status":{"at":1,"model":"cached-model","spend_usd":42.0,"main_provider_kind":"codex","quota_used_percent":25.0}}"#).unwrap();
    let env = |key: &str| (key == "ZYGO_WORK").then(|| "local-work".into());
    let data = collect(Box::new(&b"{}"[..]), &session, &paths, &env, Instant::now() + Duration::from_secs(2), &|_, _| false);
    assert!(data.status.is_none());
    assert!(data.quota.is_none());
    assert!(!data.stale);
    assert_eq!(data.outcome, Outcome::Local);
    assert_eq!(data.profile.as_deref(), Some("fast"));
    assert_eq!(data.work.as_deref(), Some("local-work"));
    let cache: serde_json::Value = serde_json::from_slice(&std::fs::read(session.join("statusline.json")).unwrap()).unwrap();
    assert_eq!(cache["retry_at"], 0, "local transport must not fetch status");
}

#[test]
fn local_status_reports_known_state() {
    let root = tempfile::tempdir().unwrap();
    let session = root.path().join("session");
    std::fs::create_dir(&session).unwrap();
    SessionView { session: "local-test".into(), transport: Transport::LocalOnly, ..Default::default() }
        .save(&SessionDir::new(session.clone()))
        .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["status", "--json"])
        .env("HOME", root.path())
        .env("XDG_CONFIG_HOME", root.path().join("config"))
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("ZYGO_SESSION", "local-test")
        .env("ZYGO_SESSION_DIR", &session)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["transport"], "local-only");
    assert_eq!(value["session"], "local-test");
    assert_eq!(value["client"], "claude-code");
    for field in ["spend", "context", "savings", "quota"] {
        assert!(value.get(field).is_none(), "{field}: {value}");
    }
    let text = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .arg("status")
        .env("HOME", root.path())
        .env("XDG_CONFIG_HOME", root.path().join("config"))
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("ZYGO_SESSION", "local-test")
        .env("ZYGO_SESSION_DIR", &session)
        .output()
        .unwrap();
    assert!(text.status.success());
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.contains("transport: local-only"), "{text}");
    assert!(text.contains("session: local-test"), "{text}");
    assert!(!text.contains("unreachable"), "{text}");
}

#[test]
fn local_legacy_proxy_without_endpoint_is_not_local() {
    let root = tempfile::tempdir().unwrap();
    let session = root.path().join("session");
    std::fs::create_dir(&session).unwrap();
    let mut view = serde_json::to_value(SessionView { session: "old".into(), ..Default::default() }).unwrap();
    view.as_object_mut().unwrap().remove("transport");
    std::fs::write(session.join("view.json"), serde_json::to_vec(&view).unwrap()).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(["status", "--json"])
        .env("HOME", root.path())
        .env("XDG_CONFIG_HOME", root.path().join("config"))
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("ZYGO_SESSION", "old")
        .env("ZYGO_SESSION_DIR", &session)
        .output()
        .unwrap();
    assert!(out.status.success());
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["transport"], "proxy");
    assert!(value["session"].as_str().unwrap().contains("unreachable"), "{value}");
}

#[cfg(unix)]
#[test]
fn local_hook_opencode_native_event_replay() {
    use std::io::Write;
    use std::process::Stdio;

    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("view.json"), r#"{"transport":"local-only"}"#).unwrap();
    let script = r#"
import { EventEmitter } from 'node:events';
import { readFileSync, writeFileSync } from 'node:fs';
import assert from 'node:assert/strict';
const calls = [];
globalThis.fakeSpawn = (_program, args) => {
  const child = new EventEmitter();
  child.stdin = new EventEmitter();
  child.stdout = new EventEmitter();
  child.stdout.setEncoding = () => {};
  child.stdin.end = (text) => {
    calls.push({args, payload: JSON.parse(text)});
    queueMicrotask(() => {
      child.stdout.emit('data', args[1] === 'session-start' ? 'context' : '{}');
      child.emit('close', 0);
    });
  };
  return child;
};
let source = readFileSync(0, 'utf8')
  .replace('import { spawn } from "node:child_process";', 'const spawn = globalThis.fakeSpawn;')
  .replace('import { Plugin } from "@opencode/plugin";', 'const Plugin = { define: x => x };')
  .replace('__ZYGO_PATH__', '"zygo"');
const plugin = (await import('data:text/javascript;base64,' + Buffer.from(source).toString('base64'))).default;
const flush = async () => { for (let i = 0; i < 12; i++) await new Promise(setImmediate); };
async function run(local) {
  writeFileSync(process.env.ZYGO_SESSION_DIR + '/view.json', JSON.stringify({transport: local ? 'local-only' : 'proxy'}));
  const hooks = {};
  let deliver;
  const queue = [];
  const ctx = {
    tool: { hook: async (name, fn) => { hooks[name] = fn; } },
    session: { hook: async (name, fn) => { hooks[name] = fn; }, synthetic: async () => {} },
    event: { subscribe: () => ({ async *[Symbol.asyncIterator]() {
      while (true) {
        if (!queue.length) await new Promise(resolve => { deliver = resolve; });
        yield queue.shift();
      }
    } }) },
  };
  const emit = (type, data) => { queue.push({type, data}); if (deliver) { const wake = deliver; deliver = null; wake(); } };
  const stop = await plugin.setup(ctx);
  emit('session.created', {sessionID: 'main'});
  emit('session.created', {sessionID: 'child', parentID: 'main'});
  await flush();
  calls.length = 0;
  for (const [id, provider, model] of [['main', 'native', 'other'], ['child', 'native', 'other'], ['main', 'zygo', 'main'], ['child', 'zygo', 'other']]) {
    await hooks.context({sessionID: id, model: {providerID: provider, id: model}, system: []});
  }
  const contexts = calls.filter(c => c.args[1] === 'session-start');
  assert.equal(contexts.length, local ? 4 : 2);
  assert.deepEqual(contexts.map(c => c.args.includes('subagent')), local ? [false, true, false, true] : [false, true]);
  if (local) {
    calls.length = 0;
    emit('session.execution.started', {sessionID: 'main'});
    await flush();
    const event = {sessionID: 'main', id: 'call', tool: 'shell', input: {command: 'printf x'}, status: 'success', result: {output: {output: 'native result'}}};
    await hooks['execute.before'](event);
    await hooks['execute.after'](event);
    emit('session.execution.succeeded', {sessionID: 'main'});
    await flush();
    const work = calls.find(c => c.args[1] === 'work');
    assert.equal(work.payload.output.output, 'native result');
    const events = calls.filter(c => c.args[1] === 'workspace').map(c => c.args[c.args.indexOf('--event') + 1]);
    assert.deepEqual(events, ['prompt', 'pre-tool', 'tool-end', 'stop']);
  }
  stop();
}
process.env.ZYGO_WORKSPACE = 'workspace';
process.env.ZYGO_MAIN_ROLE = 'main';
await run(true);
await run(false);
"#;
    let mut child = match Command::new("node")
        .args(["--input-type=module", "-e", script])
        .env("ZYGO_SESSION_DIR", root.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => panic!("node: {e}"),
    };
    let plugin = include_str!("../../zygo-launch/src/client/opencode/opencode-plugin.js").replace("__ZYGO_STYLE__", "null");
    child.stdin.take().unwrap().write_all(plugin.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[cfg(unix)]
fn local_mcp_run(h: &common::workspace::Harness, sd: &SessionDir, requests: &[serde_json::Value]) -> Vec<serde_json::Value> {
    local_mcp_run_agent(h, sd, "claude-code", requests)
}

#[cfg(unix)]
fn local_mcp_run_agent(h: &common::workspace::Harness, sd: &SessionDir, agent: &str, requests: &[serde_json::Value]) -> Vec<serde_json::Value> {
    use std::io::Write;
    use std::process::Stdio;
    let mut c = h.zygo(&["mcp", "--agent", agent], &[("ZYGO_SESSION_DIR", sd.root.as_os_str())]);
    c.current_dir(h.repo()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "{}", serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).unwrap();
    writeln!(input, "{}", serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"})).unwrap();
    for request in requests {
        writeln!(input, "{request}").unwrap();
    }
    drop(input);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

#[cfg(unix)]
#[test]
fn local_mcp_result_work_and_toggles() {
    use serde_json::json;
    let h = common::workspace::Harness::no_tmux();
    let sd = SessionDir::new(h.root().join("local-mcp"));
    sd.create().unwrap();
    let mut view = SessionView {
        session: "local-mcp".into(),
        transport: Transport::LocalOnly,
        results: true,
        work_units: true,
        compact_tool: true,
        ..Default::default()
    };
    view.save(&sd).unwrap();
    zygo_plugins::testing::default_set_session(Some(&sd), &["results", "work_units", "compact_tool"]).unwrap();
    let stored = zygo_results::Store::put(&sd.results(), "Bash", None, b"local result text\n").unwrap();
    let requests = [
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"result_view","arguments":{"id":stored.id}}}),
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"work_begin","arguments":{"unit":"test:local","round":1,"check":"true","files":[]}}}),
    ];
    let replies = local_mcp_run(&h, &sd, &requests);
    let list = &replies.iter().find(|r| r["id"] == 2).unwrap()["result"]["tools"];
    let names: Vec<_> = list.as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(names.contains(&"result_view") && names.contains(&"work_begin"), "{names:?}");
    assert!(!names.contains(&"mail_send") && !names.contains(&"workspace_down"), "{names:?}");
    let result = replies.iter().find(|r| r["id"] == 3).unwrap();
    assert_eq!(result["result"]["content"][0]["text"], "local result text");
    let work = replies.iter().find(|r| r["id"] == 4).unwrap();
    assert_ne!(work["result"]["isError"], true, "{work}");
    view.results = false;
    view.work_units = false;
    view.save(&sd).unwrap();
    let replies = local_mcp_run(&h, &sd, &requests[..1]);
    let list = &replies.iter().find(|r| r["id"] == 2).unwrap()["result"]["tools"];
    let names: Vec<_> = list.as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(!names.contains(&"result_view") && !names.contains(&"work_begin"), "{names:?}");
}

#[cfg(unix)]
#[test]
fn local_mail_member_identity() {
    mail_member_identity("claude-code");
}

#[cfg(unix)]
#[test]
fn agy_mail_member_identity() {
    mail_member_identity("agy");
}

#[cfg(unix)]
fn mail_member_identity(agent_name: &str) {
    use common::workspace::{Harness, WS_ID};
    use serde_json::json;
    use zygo_core::session_view::{Member, ViewWorkspace};
    use zygo_workspace::state::{MemberRecord, MemberState, Pane, PaneKind};

    let h = Harness::no_tmux();
    h.config("[features]\nworkspace_tool = true\n");
    let agent = agent_name.parse().unwrap();
    let members = [("kaaaaaaaa", "alice"), ("kbbbbbbbb", "bob")];
    h.seed(WS_ID, &mut |w| {
        w.panes = members
            .iter()
            .map(|(key, name)| Pane {
                key: (*key).into(),
                name: Some((*name).into()),
                cwd: h.repo(),
                kind: PaneKind::Agent(agent),
                ..Default::default()
            })
            .collect();
        for (key, name) in members {
            let mut m = MemberRecord::new(agent);
            m.name = Some(name.into());
            m.zygo_session = Some(name.into());
            m.state = MemberState::Running;
            w.members.insert(key.into(), m);
        }
    });
    let sessions: Vec<_> = members
        .iter()
        .map(|(key, name)| {
            let sd = SessionDir::new(h.root().join(name));
            sd.create().unwrap();
            SessionView {
                session: (*name).into(),
                agent,
                transport: Transport::LocalOnly,
                mail: true,
                workspace: Some(ViewWorkspace {
                    member: Member { ws_id: WS_ID.into(), pane: (*key).into(), name: Some((*name).into()), ..Default::default() },
                    ..Default::default()
                }),
                ..Default::default()
            }
            .save(&sd)
            .unwrap();
            zygo_plugins::testing::default_set_session(Some(&sd), &["mail", "workspace_tool"]).unwrap();
            sd
        })
        .collect();
    let identity = "11111111-1111-4111-8111-111111111111";
    let locks: Vec<_> = if agent_name == "agy" {
        sessions
            .iter()
            .map(|sd| {
                assert!(sd.bind_agy_identity(identity, identity).unwrap());
                let file = std::fs::File::create(sd.root.join(zygo_core::session_dir::PID_FILE)).unwrap();
                file.lock().unwrap();
                file
            })
            .collect()
    } else {
        Vec::new()
    };
    let call = |name: &str, args: serde_json::Value, id: &str| json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":args,"_meta":{"antigravity.google/conversation_id":id,"antigravity.google/root_conversation_id":id}}});
    let mut requests = vec![json!({"jsonrpc":"2.0","id":3,"method":"tools/list"})];
    if agent_name == "agy" {
        let mut wrong = call("mail_send", json!({"to":"bob","subject":"wrong","body":"wrong"}), "22222222-2222-4222-8222-222222222222");
        wrong["id"] = json!(4);
        requests.push(wrong);
    }
    requests.push(call("mail_send", json!({"to":"bob","subject":"hello","body":"local message"}), identity));
    let sent = local_mcp_run_agent(&h, &sessions[0], agent_name, &requests);
    let tools = sent.iter().find(|r| r["id"] == 3).unwrap()["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "mail_send"));
    assert!(tools.iter().any(|t| t["name"] == "workspace_down"));
    if agent_name == "agy" {
        assert!(sent.iter().find(|r| r["id"] == 4).unwrap()["error"]["message"].as_str().unwrap().contains("identity rejected"));
    }
    let text = sent.iter().find(|r| r["id"] == 2).unwrap();
    assert_ne!(text["result"]["isError"], true, "{text}");
    let value: serde_json::Value = serde_json::from_str(text["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(value["sent"][0]["to"], "bob", "{value}");
    let read = local_mcp_run_agent(&h, &sessions[1], agent_name, &[call("mail_read", json!({}), identity)]);
    let text = read.iter().find(|r| r["id"] == 2).unwrap();
    assert_ne!(text["result"]["isError"], true, "{text}");
    let value: serde_json::Value = serde_json::from_str(text["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(value["messages"][0]["from"], "alice", "{value}");
    assert_eq!(value["messages"][0]["body"], "local message", "{value}");
    assert_eq!(value["messages"].as_array().unwrap().len(), 1);
    drop(locks);
}

#[cfg(unix)]
#[test]
fn agy_mail_nonmember() {
    use common::workspace::{Harness, WS_ID};
    use serde_json::json;
    use zygo_workspace::state::{MemberRecord, MemberState, Pane, PaneKind};

    let h = Harness::no_tmux();
    h.config("[features]\nworkspace_tool = true\n");
    let agent = "agy".parse().unwrap();
    h.seed(WS_ID, &mut |w| {
        w.panes = vec![Pane { key: "kbbbbbbbb".into(), name: Some("bob".into()), cwd: h.repo(), kind: PaneKind::Agent(agent), ..Default::default() }];
        let mut member = MemberRecord::new(agent);
        member.name = Some("bob".into());
        member.zygo_session = Some("bob".into());
        member.state = MemberState::Running;
        w.members.insert("kbbbbbbbb".into(), member);
    });
    let identity = "11111111-1111-4111-8111-111111111111";
    let sd = SessionDir::new(h.root().join("outsider"));
    sd.create().unwrap();
    SessionView { session: "outsider".into(), agent: "agy".parse().unwrap(), transport: Transport::LocalOnly, mail: true, ..Default::default() }
        .save(&sd)
        .unwrap();
    zygo_plugins::testing::default_set_session(Some(&sd), &["mail", "workspace_tool"]).unwrap();
    assert!(sd.bind_agy_identity(identity, identity).unwrap());
    let lock = std::fs::File::create(sd.root.join(zygo_core::session_dir::PID_FILE)).unwrap();
    lock.lock().unwrap();
    let call = |name: &str, args: serde_json::Value| json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":args,"_meta":{"antigravity.google/conversation_id":identity,"antigravity.google/root_conversation_id":identity}}});
    let replies = local_mcp_run_agent(
        &h,
        &sd,
        "agy",
        &[call("mail_send", json!({"to":"bob","subject":"outsider","body":"wrong"})), call("mail_read", json!({}))],
    );
    assert!(replies.iter().filter(|r| r["id"] == 2).all(|r| !r["error"].is_null() || r["result"]["isError"] == true), "{replies:?}");
    assert_eq!(replies.iter().filter(|r| r["id"] == 2).count(), 2);
    drop(lock);
}

#[cfg(unix)]
#[test]
fn local_mcp_idle_checks_native_activity_and_proxy_failure() {
    use std::time::{Duration, SystemTime};
    use zygo_workspace::{
        activity::Activity,
        mail::wake::{ready_at, Ready},
    };
    let root = tempfile::tempdir().unwrap();
    let sd = SessionDir::new(root.path().to_path_buf());
    let mut view = SessionView { session: "local".into(), transport: Transport::LocalOnly, ..Default::default() };
    view.save(&sd).unwrap();
    let mut activity = Activity::default();
    let save = |activity: &Activity| std::fs::write(sd.activity_json(), serde_json::to_vec(activity).unwrap()).unwrap();
    save(&activity);
    assert_eq!(ready_at(root.path(), SystemTime::now(), Duration::from_millis(100)), Ready::Idle);
    activity.busy = true;
    save(&activity);
    assert_eq!(ready_at(root.path(), SystemTime::now(), Duration::from_millis(100)), Ready::Busy);
    activity.busy = false;
    activity.tools_running = 1;
    save(&activity);
    assert_eq!(ready_at(root.path(), SystemTime::now(), Duration::from_millis(100)), Ready::Busy);
    activity.tools_running = 0;
    activity.running.insert("child".into(), "worker".into());
    save(&activity);
    assert_eq!(ready_at(root.path(), SystemTime::now(), Duration::from_millis(100)), Ready::Busy);
    activity.running.clear();
    save(&activity);
    view.transport = Transport::Proxy;
    view.save(&sd).unwrap();
    assert_eq!(ready_at(root.path(), SystemTime::now(), Duration::from_millis(100)), Ready::Busy);
}

#[cfg(unix)]
#[test]
fn local_mcp_nonmember_excludes_workspace_tools_when_enabled() {
    use serde_json::json;
    let h = common::workspace::Harness::no_tmux();
    h.config("[features]\nworkspace_tool = true\n");
    let sd = SessionDir::new(h.root().join("nonmember"));
    sd.create().unwrap();
    SessionView { session: "nonmember".into(), transport: Transport::LocalOnly, mail: true, ..Default::default() }.save(&sd).unwrap();
    zygo_plugins::testing::default_set_session(Some(&sd), &["mail", "workspace_tool"]).unwrap();
    let replies = local_mcp_run(&h, &sd, &[json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})]);
    let tools = replies.iter().find(|r| r["id"] == 2).unwrap()["result"]["tools"].as_array().unwrap();
    for name in ["mail_send", "mail_read", "mail_list", "workspace_down"] {
        assert!(!tools.iter().any(|t| t["name"] == name), "{name}: {tools:?}");
    }
}
