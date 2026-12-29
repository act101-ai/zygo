//! N34: launch tests with a stub agent on every CI OS (§8.1 A-21, §20 #1). No process-environment change.

#[path = "stub_agent/harness.rs"]
mod harness;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use harness::*;
use serde_json::{json, Value};
use zygo_launch::launcher::LaunchOutcome;
use zygo_launch::AgentAdapter as _;

#[test]
fn transport_launch_local_claude_preserves_native_credentials() {
    let rig = rig();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.transport = Some(zygo_core::Transport::LocalOnly);
        o.args = vec!["--settings".into(), r#"{"model":"native-model","apiKeyHelper":"native-helper"}"#.into(), "--print".into(), "hello".into()];
        o.env.0.extend([
            ("ANTHROPIC_API_KEY".into(), "native-test-key".into()),
            ("ANTHROPIC_BASE_URL".into(), "https://native.invalid".into()),
            ("ZYGO_URL".into(), "http://127.0.0.1:1".into()),
        ]);
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(r.cap.env.get("ANTHROPIC_API_KEY").map(String::as_str), Some("native-test-key"));
    assert_eq!(r.cap.env.get("ANTHROPIC_BASE_URL").map(String::as_str), Some("https://native.invalid"));
    assert!(!r.cap.env.contains_key("ZYGO_URL"));
    assert!(!r.cap.session.contains_key("url"));
    assert!(!r.cap.session.contains_key("token"));
    assert_eq!(r.cap.settings["model"], "native-model");
    assert_eq!(r.cap.settings["apiKeyHelper"], "native-helper");
    assert!(r.cap.argv.windows(2).any(|a| a == ["--print", "hello"]));
    assert!(r.cap.mcp["mcpServers"]["zygo"].is_object());
    assert!(!PathBuf::from(&r.cap.env["ZYGO_SESSION_DIR"]).exists());
}

#[test]
fn transport_launch_local_removes_inherited_proxy_endpoint() {
    let rig = rig();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.transport = Some(zygo_core::Transport::LocalOnly);
        o.env.0.extend([
            ("ZYGO_URL".into(), "http://127.0.0.1:4242".into()),
            ("ANTHROPIC_BASE_URL".into(), "http://127.0.0.1:4242/anthropic".into()),
            ("ANTHROPIC_API_KEY".into(), "native-test-key".into()),
        ]);
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(!r.cap.env.contains_key("ANTHROPIC_BASE_URL"));
    assert_eq!(r.cap.env.get("ANTHROPIC_API_KEY").map(String::as_str), Some("native-test-key"));
}

#[test]
fn transport_launch_local_opencode_has_no_proxy() {
    let rig = rig();
    let r = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |o| {
        o.transport = Some(zygo_core::Transport::LocalOnly);
        o.args = vec!["run".into(), "--model".into(), "native/model".into(), "hello".into()];
        o.env.0.extend([
            ("OPENCODE_CONFIG_CONTENT".into(), r#"{"providers":{"native":{"name":"Native"}},"custom":"kept"}"#.into()),
            ("OPENAI_API_KEY".into(), "native-test-key".into()),
        ]);
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(!r.cap.env.contains_key("ZYGO_URL"));
    assert!(!r.cap.session.contains_key("url"));
    assert!(!r.cap.session.contains_key("token"));
    assert_eq!(r.cap.env.get("OPENAI_API_KEY").map(String::as_str), Some("native-test-key"));
    assert!(r.cap.argv.windows(2).any(|a| a == ["--model", "native/model"]));
    assert!(r.cap.argv.iter().any(|a| a == "hello"));
    let cfg: Value = serde_json::from_str(&r.cap.env["OPENCODE_CONFIG_CONTENT"]).unwrap();
    assert_eq!(cfg["providers"]["native"]["name"], "Native");
    assert_eq!(cfg["custom"], "kept");
    assert!(cfg.get("policies").is_none());
    assert!(cfg.get("model").is_none());
    assert!(cfg["mcp"]["servers"]["zygo"].is_object());
    assert!(r.cap.argv.iter().any(|a| a == "--standalone"));
    assert!(!PathBuf::from(&r.cap.env["ZYGO_SESSION_DIR"]).exists());
}

#[test]
fn transport_launch_proxy_grant_refusal_does_not_start_child() {
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};

    let rig = rig();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut end = Instant::now() + Duration::from_secs(3);
        let mut paths = Vec::new();
        while Instant::now() < end {
            let Ok((mut stream, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            stream.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
            let mut request = Vec::new();
            let mut buf = [0; 4096];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buf[..n]);
            }
            let first = String::from_utf8_lossy(&request).lines().next().unwrap().to_owned();
            paths.push(first.clone());
            let (status, body) = if first.contains("/v1/zygo/config") {
                (200, r#"{"model":[]}"#)
            } else if first.contains("/v1/zygo/plugins") {
                (200, r#"{"marketplace":[]}"#)
            } else {
                (403, "")
            };
            write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            if first.starts_with("POST /v1/zygo/sessions ") {
                end = Instant::now() + Duration::from_millis(150);
            }
        }
        paths
    });
    std::fs::write(&rig.paths.config_file, format!("[server]\ntoken = \"{}:{}\"\n", "env", "TEST_TEAM_KEY")).unwrap();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.server = Some(url);
        o.env.0.push(("TEST_TEAM_KEY".into(), "test-team-value".into()));
    });
    let paths = server.join().unwrap();
    assert_eq!(paths.iter().filter(|p| p.starts_with("POST /v1/zygo/sessions ")).count(), 1, "{paths:?}: {}", r.stderr);
    assert_ne!(r.code, 0);
    assert!(!r.outcome.spawned);
    assert!(r.cap.argv.is_empty());
}

#[test]
fn transport_launch_local_rejects_explicit_server() {
    let rig = rig();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.transport = Some(zygo_core::Transport::LocalOnly);
        o.server = Some(format!("http://{}", listener.local_addr().unwrap()));
    });
    assert_ne!(r.code, 0);
    assert!(!r.outcome.spawned, "the client must not start for conflicting choices");
    assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
}

#[test]
fn transport_launch_local_ignores_configured_server_and_uses_distinct_sessions() {
    let rig = rig();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    std::fs::write(&rig.paths.config_file, format!("[server]\nurl = \"http://{}\"\n", listener.local_addr().unwrap())).unwrap();
    let a = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.transport = Some(zygo_core::Transport::LocalOnly));
    let b = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |o| o.transport = Some(zygo_core::Transport::LocalOnly));
    assert_eq!(a.code, 0, "{}", a.stderr);
    assert_eq!(b.code, 0, "{}", b.stderr);
    assert_ne!(a.cap.env["ZYGO_SESSION_DIR"], b.cap.env["ZYGO_SESSION_DIR"]);
    assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
}

#[test]
fn transport_launch_default_proxy_claude_legacy_files() {
    let rig = rig();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, key_mode);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(!r.cap.session["url"].trim().is_empty());
    assert!(!r.cap.session["token"].trim().is_empty());
    assert!(!PathBuf::from(&r.cap.env["ZYGO_SESSION_DIR"]).exists());
}

#[test]
fn transport_launch_default_proxy_opencode_legacy_files() {
    let rig = rig();
    let r = launch(&rig, &opencode(&rig), OPENCODE_VERSION, key_mode);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(!r.cap.session["url"].trim().is_empty());
    assert!(!r.cap.session["token"].trim().is_empty());
    assert!(!PathBuf::from(&r.cap.env["ZYGO_SESSION_DIR"]).exists());
}

const SET: [&str; 12] = [
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "CLAUDE_CODE_SUBAGENT_MODEL",
    "CLAUDE_CODE_GATEWAY_HINT_HEADERS",
    "CLAUDE_CODE_DISABLE_AGENT_VIEW",
    "ANTHROPIC_CUSTOM_HEADERS",
    "DISABLE_LOGIN_COMMAND",
    "DISABLE_LOGOUT_COMMAND",
];

/// A§5.4: an `anthropic` key in the launch environment, so the built-in Claude roles resolve first to the `anthropic`
/// route and the launch is in key mode. The child does not get it (the §8.4 deny list).
fn key_mode(o: &mut zygo_launch::LaunchOpts) {
    o.env.0.push(("ANTHROPIC_API_KEY".into(), ["stub", "key"].join("-").into()));
}

/// A branch work source and a catalog provider whose key variable (`MYPROVIDER_KEY`) is named by no denylist prefix.
const CATALOG_CONFIG: &str = concat!(
    "[work]\nsources = [\"branch\"]\n",
    "[[model]]\nid = \"test-env\"\n[[model.route]]\nprovider = \"p-env\"\nupstream_model = \"up-env\"\n",
    "[provider.p-env]\nbase_url = \"https://example.invalid\"\ndialects = [\"anthropic\"]\nkey = \"env:MYPROVIDER_KEY\"\n"
);

fn assert_no_denied(env: &BTreeMap<String, String>, set: &[&str]) {
    for k in env.keys() {
        let n = if cfg!(windows) { k.to_ascii_uppercase() } else { k.clone() };
        let denied = ["ANTHROPIC_", "OPENAI_", "OPENROUTER_", "CLAUDE_CODE_USE_"].iter().any(|p| n.starts_with(p))
            || n == "CLAUDE_CODE_OAUTH_TOKEN"
            || n == "ZYGO_TEAM_TOKEN";
        assert!(!denied || set.contains(&n.as_str()), "denylisted name reached the agent: {k}");
    }
}

#[test]
#[ignore = "timing: version probe and git lookups must beat the 2 s bound"]
fn claude_code_child_environment_has_the_spec_rows_and_no_denylisted_name() {
    let rig = rig();
    git_repo(&rig.cwd, "main", "https://example.com/acme/widgets.git");
    std::fs::write(&rig.paths.config_file, CATALOG_CONFIG).unwrap();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.env.0.extend(denied_parent()));
    assert_eq!(r.code, 0, "{}", r.stderr);
    let e = &r.cap.env;
    let url = e["ZYGO_URL"].trim_end_matches('/');
    let want = [
        ("ANTHROPIC_BASE_URL", format!("{url}/anthropic")),
        ("ANTHROPIC_MODEL", "lead".into()),
        ("ANTHROPIC_DEFAULT_FABLE_MODEL", "design[1m]".into()),
        ("ANTHROPIC_DEFAULT_OPUS_MODEL", "lead".into()),
        ("ANTHROPIC_DEFAULT_SONNET_MODEL", "code".into()),
        ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "read".into()),
        ("CLAUDE_CODE_SUBAGENT_MODEL", "code".into()),
        ("CLAUDE_CODE_GATEWAY_HINT_HEADERS", "1".into()),
        ("CLAUDE_CODE_DISABLE_AGENT_VIEW", "1".into()),
        ("DISABLE_LOGIN_COMMAND", "1".into()),
        ("DISABLE_LOGOUT_COMMAND", "1".into()),
        (
            "ANTHROPIC_CUSTOM_HEADERS",
            format!(
                "X-Zygo-Session: {}\nX-Zygo-Agent-Version: {CLAUDE_VERSION}\nX-Zygo-Repo: example.com/acme/widgets\nX-Zygo-Work: branch:main",
                e["ZYGO_SESSION"]
            ),
        ),
    ];
    for (k, v) in &want {
        assert_eq!(&e[*k], v, "{k}");
    }
    assert_eq!(e["ZYGO_AGENT"], "claude-code");
    assert_eq!(e["ZYGO_MAIN_ROLE"], "lead");
    assert_eq!(e["ZYGO_REPO"], "example.com/acme/widgets");
    assert_eq!(e["ZYGO_WORK"], "branch:main");
    assert_eq!(e["GH_TOKEN"], "gh-launch-1");
    assert!(!e.contains_key("MYPROVIDER_KEY"), "a catalog provider's key variable is denylisted (§8.4)");
    assert_no_denied(e, &SET);
    assert!(!e.contains_key("CARGO_MANIFEST_DIR"), "only opts.env reaches the agent");
    let leaked: Vec<&str> = r
        .cap
        .session
        .values()
        .map(String::as_str)
        .chain(e.values().map(String::as_str))
        .chain(r.cap.argv.iter().map(String::as_str))
        .chain([r.stderr.as_str()])
        .filter(|t| t.contains("denied-value-"))
        .collect();
    assert!(leaked.is_empty(), "a denylisted value reached {leaked:?}");
    let line = r.cap.session["session.log"].lines().find(|l| l.starts_with("env: removed ")).expect("the session log names the removed names");
    let mut names = vec!["ANTHROPIC_API_KEY", "MYPROVIDER_KEY", "ZYGO_TEAM_TOKEN"];
    if cfg!(windows) {
        names.push("Anthropic_Api_Key");
    }
    for n in names {
        assert!(line.contains(n), "{n} is not in {line}");
    }
}

#[test]
fn non_member_child_has_neither_workspace_name_nor_a_marker() {
    // AU58, AU64, W-C6
    const GONE: [&str; 7] = [
        "CLAUDECODE",
        "CLAUDE_CODE_CHILD_SESSION",
        "CLAUDE_CODE_SESSION_ID",
        "CLAUDE_CODE_BRIDGE_SESSION_ID",
        "CLAUDE_CODE_ENTRYPOINT",
        "ZYGO_WORKSPACE",
        "ZYGO_PANE",
    ];
    let rig = rig();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.env.0.extend(GONE.map(|n| (n.into(), "parent-1".into()))));
    assert_eq!(r.code, 0, "{}", r.stderr);
    for n in GONE {
        assert!(!r.cap.env.contains_key(n), "{n} reached the agent");
    }
    let log = &r.cap.session["session.log"];
    assert!(log.lines().any(|l| l == "env: removed CLAUDECODE, CLAUDE_CODE_BRIDGE_SESSION_ID, CLAUDE_CODE_CHILD_SESSION, CLAUDE_CODE_ENTRYPOINT, CLAUDE_CODE_SESSION_ID, ZYGO_PANE, ZYGO_WORKSPACE"), "{log}");
    let view: Value = serde_json::from_str(&r.cap.session["view.json"]).unwrap();
    assert!(view["workspace"].is_null(), "{view}");
}

#[test]
fn member_launch_saves_the_member_and_the_note_and_sets_both_names() {
    // AU58, AU72
    use zygo_core::session_view::{Member, ResumeNote, SessionView, SubagentRef, ViewWorkspace};
    let rig = rig();
    let member = Member { ws_id: "ws-1".into(), pane: "p-1".into(), ..Default::default() };
    let note = ResumeNote {
        clean_stop: true,
        interrupted: vec![SubagentRef { agent_id: "a-1".into(), agent_type: "zygo-code".into(), ..Default::default() }],
        closed_units: vec!["gh:1".into()],
        agent_session: None,
        ..Default::default()
    };
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.env.0.extend([("ZYGO_WORKSPACE".into(), "old-ws".into()), ("ZYGO_PANE".into(), "old-pane".into())]);
        o.member = Some(member.clone());
        o.resume_note = Some(note.clone());
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!((r.cap.env["ZYGO_WORKSPACE"].as_str(), r.cap.env["ZYGO_PANE"].as_str()), ("ws-1", "p-1"));
    let view: SessionView = serde_json::from_str(&r.cap.session["view.json"]).unwrap();
    assert_eq!(view.workspace, Some(ViewWorkspace { member, resume_note: Some(note), ..Default::default() }));
    // Set, not removed: the session log does not name them.
    assert!(!r.cap.session.get("session.log").is_some_and(|l| l.contains("ZYGO_WORKSPACE") || l.contains("ZYGO_PANE")));
}

/// §8.5 Flags: the line for a user `--settings` value that zygo merges.
const MERGE_WARN: &str = "zygo: your --settings is merged into zygo's settings file; zygo's attribution keys and hooks stay in force";

/// §8.5 Flags (FIX-26 D2): the line for a user `--settings` value that names an entry zygo cannot read as a JSON object;
/// `why` is the error.
fn unreadable(value: &str, why: &str) -> String {
    format!("zygo: your --settings value {} could not be read as a JSON object and was not used: {why}", json!(value))
}

/// §8.5 Flags (FIX-26 D2): the line for a user `--settings` value that is not a JSON object and has no entry at its
/// path (no file found, or on Windows a name the system refuses).
const NO_FILE: &str = "zygo: your --settings value (not shown) is not a JSON object and names no file; it was not used";

/// The commands of the hooks of `event` in the settings file the stub read.
fn hook_commands(settings: &Value, event: &str) -> Vec<String> {
    settings["hooks"][event]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|e| e["hooks"].as_array().into_iter().flatten().filter_map(|h| h["command"].as_str().map(str::to_string)))
        .collect()
}

/// The checks that hold for every launch with a user `--settings` (FIX-21 rounds 2 and 3): the agent gets exactly one
/// `--settings`, zygo's file, with the attribution keys and the guard hook.
fn assert_only_zygos_settings(r: &Run, rig: &Rig) {
    let given: Vec<&String> = r.cap.argv.iter().filter(|a| a.starts_with("--settings")).collect();
    assert_eq!(given, ["--settings"], "{:?}", r.cap.argv);
    assert_eq!(r.cap.settings["attribution"], json!({"commit": "", "pr": "", "sessionUrl": false}), "{}", r.stderr);
    assert_eq!(r.cap.settings["includeCoAuthoredBy"], false);
    assert_eq!(r.cap.settings["autoMemoryEnabled"], json!(false));
    // BG-2: the only permission zygo writes is the allow rule of the bg-mark line.
    assert_eq!(r.cap.settings["permissions"], json!({"allow": [zygo_hooks::bg::mark_rule(&rig.zygo)]}));
    let guard = format!("{} hook guard", spec_quote(&rig.zygo));
    assert!(hook_commands(&r.cap.settings, "PreToolUse").contains(&guard), "{}", r.cap.settings);
}

#[test] // FIX-21 round 3, §8.5 Flags: kills: an unreadable value passed on to the agent, the attribution keys or the guard
        // hook lost, the line missing from stderr; FIX-26: kills: a value with no entry printed, or a file line with no reason
fn unreadable_user_settings_launch_with_only_zygos_file() {
    let rig = rig();
    let bad = rig.cwd.join("bad.json");
    std::fs::write(&bad, "not json").unwrap();
    let missing = rig.cwd.join("missing.json").display().to_string();
    let bad = bad.display().to_string();
    for (value, line) in
        [(missing.as_str(), NO_FILE.to_string()), (bad.as_str(), unreadable(&bad, "syntax error at line 1 column 2")), ("[1]", NO_FILE.to_string())]
    {
        let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.args = vec!["--settings".into(), value.into()]);
        assert_eq!(r.code, 0, "{value}: {}", r.stderr);
        assert!(r.stderr.lines().any(|l| l == line), "{value}: {}", r.stderr);
        assert!(!r.stderr.contains(MERGE_WARN), "{value}: {}", r.stderr);
        assert_only_zygos_settings(&r, &rig);
    }
}

#[test]
fn member_with_readable_user_settings_stays_a_member_and_merges() {
    // AU58, AU59 (FIX-21 round 3)
    use zygo_core::session_view::Member;
    let rig = rig();
    let user = rig.cwd.join("user-settings.json");
    std::fs::write(&user, r#"{"outputStyle": "x"}"#).unwrap();
    for args in [vec!["--settings".to_string(), user.display().to_string()], vec![format!("--settings={}", user.display())]] {
        let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
            o.env.0.extend([("ZYGO_WORKSPACE".into(), "old-ws".into()), ("ZYGO_PANE".into(), "old-pane".into())]);
            o.member = Some(Member { ws_id: "ws-1".into(), pane: "p-1".into(), ..Default::default() });
            o.args = args.clone();
        });
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert!(r.stderr.lines().any(|l| l == MERGE_WARN), "{}", r.stderr);
        assert!(!r.stderr.contains("not saved by the workspace"), "{}", r.stderr);
        assert_eq!((r.cap.env["ZYGO_WORKSPACE"].as_str(), r.cap.env["ZYGO_PANE"].as_str()), ("ws-1", "p-1"));
        let view: Value = serde_json::from_str(&r.cap.session["view.json"]).unwrap();
        assert_eq!(view["workspace"]["member"]["pane"], "p-1", "{view}");
        assert!(hook_commands(&r.cap.settings, "Stop").iter().any(|c| c.ends_with("hook workspace --event stop")), "{}", r.cap.settings);
        assert_eq!(r.cap.settings["outputStyle"], "x");
        assert_only_zygos_settings(&r, &rig);
    }
}

#[test]
fn member_with_unreadable_user_settings_stays_a_member() {
    // AU58, AU59 (FIX-21 round 3)
    use zygo_core::session_view::Member;
    let rig = rig();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.member = Some(Member { ws_id: "ws-1".into(), pane: "p-1".into(), ..Default::default() });
        o.args = vec!["--settings".into(), "missing.json".into()];
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(r.stderr.lines().any(|l| l == NO_FILE), "{}", r.stderr);
    assert!(!r.stderr.contains("not saved by the workspace"), "{}", r.stderr);
    assert_eq!((r.cap.env["ZYGO_WORKSPACE"].as_str(), r.cap.env["ZYGO_PANE"].as_str()), ("ws-1", "p-1"));
    let view: Value = serde_json::from_str(&r.cap.session["view.json"]).unwrap();
    assert_eq!(view["workspace"]["member"]["pane"], "p-1", "{view}");
    assert!(hook_commands(&r.cap.settings, "Stop").iter().any(|c| c.ends_with("hook workspace --event stop")), "{}", r.cap.settings);
    assert_only_zygos_settings(&r, &rig);
}

#[test]
fn member_with_settings_after_double_dash_stays_a_member() {
    // AU58, review minor 1
    use zygo_core::session_view::Member;
    let rig = rig();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.member = Some(Member { ws_id: "ws-1".into(), pane: "p-1".into(), ..Default::default() });
        o.args = vec!["--".into(), "--settings".into(), "x.json".into()];
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(!r.stderr.contains("--settings replaces"), "{}", r.stderr);
    assert_eq!(r.cap.env["ZYGO_WORKSPACE"], "ws-1");
    let view: Value = serde_json::from_str(&r.cap.session["view.json"]).unwrap();
    assert_eq!(view["workspace"]["member"]["pane"], "p-1");
}

#[test]
fn session_callback_gets_the_member_with_or_without_settings() {
    // AU34, AU59 (FIX-21 round 3)
    use std::sync::{Arc, Mutex};
    use zygo_core::session_view::Member;
    let member = Member { ws_id: "ws-1".into(), pane: "p-1".into(), ..Default::default() };
    /// The member given, the arguments, the member the callback gets.
    type Case = (Option<Member>, Vec<String>, Option<Member>);
    let cases: [Case; 4] = [
        (Some(member.clone()), vec!["--settings".into(), "x.json".into()], Some(member.clone())),
        (Some(member.clone()), vec!["--".into(), "--settings".into(), "x.json".into()], Some(member.clone())),
        (Some(member.clone()), vec![], Some(member.clone())),
        (None, vec!["--settings".into(), "x.json".into()], None),
    ];
    for (given, args, want) in cases {
        let rig = rig();
        let seen: Arc<Mutex<Option<Option<Member>>>> = Arc::default();
        let s2 = seen.clone();
        let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
            o.member = given.clone();
            o.args = args.clone();
            o.on_session = Some(Box::new(move |_, _, _, m, _| {
                *s2.lock().unwrap() = Some(m.cloned());
                Ok(())
            }));
        });
        assert_eq!(r.code, 0, "{args:?}: {}", r.stderr);
        assert_eq!(seen.lock().unwrap().take(), Some(want), "{args:?}");
    }
}

#[test]
fn agent_session_args_go_before_the_users_args_and_after_opencode_run() {
    // W§8.3, AU3, L2 round 2 item 8
    use zygo_launch::launcher::AgentSession;
    let s = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let rig = rig();
    let user = s(&["--model", "opus", "--", "--resume", "x"]);
    for (session, first) in [(AgentSession::Preassign("U1".into()), "--session-id=U1"), (AgentSession::Resume("U1".into()), "--resume=U1")] {
        let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
            o.agent_session = Some(session.clone());
            o.args = user.clone();
        });
        assert_eq!(r.code, 0, "{}", r.stderr);
        let mut want = vec![first.to_string()];
        want.extend(user.clone());
        assert!(r.cap.argv.ends_with(&want), "{:?}", r.cap.argv);
        assert_eq!(r.cap.argv.iter().filter(|a| a.starts_with("--session-id") || a.starts_with("--resume")).count(), 2, "{:?}", r.cap.argv);
    }
    let resume = AgentSession::Resume("ses_1".into());
    for (args, want) in [
        // OC-7 (V§6.1.2, D55 (e)): `--standalone` right after `run`, and first for a TUI launch
        (s(&["run", "hello"]), s(&["run", "--standalone", "--session=ses_1", "hello"])),
        // a root value flag takes its word, so `run` is the subcommand (oc-parse P8)
        (s(&["--log-level", "debug", "run", "hi"]), s(&["--log-level", "debug", "run", "--standalone", "--session=ses_1", "hi"])),
        // OC-8 (V§6.3.2): the TUI pick goes into the inline config, not the arguments
        (s(&["--model", "zygo/lead"]), s(&["--standalone", "--session=ses_1"])),
        (s(&["--", "run"]), s(&["--standalone", "--session=ses_1", "--", "run"])),
        // FIX-24 diff review round 3, finding 5: the walk of `subcommand` (the 1.19.6 rule gives an unlisted flag the
        // next token). OC-12: `run` after an unknown flag is the subcommand (oc-parse P7)
        // OP-1 (oc-parse P8): an unknown flag takes no word, so `X` is the directory of a TUI launch and `run` is not the subcommand
        (s(&["--zzunknown", "X", "run", "msg"]), s(&["--standalone", "--session=ses_1", "--zzunknown", "X", "run", "msg"])),
        (s(&["--zzunknown", "run", "msg"]), s(&["--zzunknown", "run", "--standalone", "--session=ses_1", "msg"])),
        (s(&[]), s(&["--standalone", "--session=ses_1"])),
    ] {
        let r = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |o| {
            o.agent_session = Some(resume.clone());
            o.args = args.clone();
        });
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert_eq!(r.cap.argv, want, "{args:?}");
    }
    // OpenCode has no pre-assign: the arguments stay as typed
    let r = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |o| {
        o.agent_session = Some(AgentSession::Preassign("U1".into()));
        o.args = s(&["run", "hello"]);
    });
    assert_eq!(r.cap.argv, s(&["run", "--standalone", "hello"]));
}

#[test]
fn stub_reads_the_one_token_session_args_of_a_claude_code_launch() {
    // AU3, FIX-13
    use zygo_launch::launcher::AgentSession;
    let rig = rig();
    for (session, flag, source) in
        [(AgentSession::Preassign("U1".into()), "--session-id", "startup"), (AgentSession::Resume("U1".into()), "--resume", "resume")]
    {
        let ctl = rig.root.join(format!("ctl{flag}"));
        stub_control(&ctl, "exit 0").unwrap();
        let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
            o.agent_session = Some(session.clone());
            o.env.0.push(("ZYGO_STUB_CONTROL".into(), ctl.clone().into_os_string()));
            o.env.0.push(("ZYGO_STUB_SHELL".into(), shell().into_os_string()));
        });
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert!(r.cap.argv.contains(&format!("{flag}=U1")), "{:?}", r.cap.argv);
        assert_eq!(r.cap.session_arg, Some((flag.to_string(), "U1".to_string())), "{:?}", r.cap.argv);
        let h: Vec<Value> =
            std::fs::read_to_string(rig.root.join("out/hooks.jsonl")).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(h.len(), 1, "{h:?}");
        assert_eq!((&h[0]["event"], &h[0]["input"]["session_id"], &h[0]["input"]["source"]), (&json!("SessionStart"), &json!("U1"), &json!(source)));
    }
}

#[test]
fn session_callback_runs_after_the_session_dir_exists_and_before_the_agent_starts() {
    // AU34
    use std::sync::{Arc, Mutex};
    let rig = rig();
    /// Session directory, session id, program, "the directory is complete", "the agent ran".
    type Seen = (PathBuf, String, PathBuf, bool, bool);
    let seen: Arc<Mutex<Option<Seen>>> = Arc::default();
    let (s2, out) = (seen.clone(), rig.root.join("out"));
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.on_session = Some(Box::new(move |sd, session, program, _member, _env| {
            *s2.lock().unwrap() =
                Some((sd.root.clone(), session.to_string(), program.to_path_buf(), sd.url().is_file(), out.join("argv.json").exists()));
            std::fs::write(sd.root.join("from-callback"), "1")?;
            Ok(())
        }));
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    let (root, session, program, dir_ready, agent_ran) = seen.lock().unwrap().take().expect("the callback ran");
    assert_eq!(session, r.cap.env["ZYGO_SESSION"]);
    assert_eq!(root, rig.paths.sessions_dir.join(&session));
    assert_eq!((program.parent(), program.file_stem()), (Some(rig.bin.as_path()), Some(std::ffi::OsStr::new("claude"))));
    assert!(dir_ready, "the session directory was not complete at the callback");
    assert!(!agent_ran, "the agent ran before the callback");
    assert_eq!(r.cap.session["from-callback"], "1"); // the agent saw the callback's file
}

#[test]
fn a_session_callback_error_is_logged_and_the_launch_goes_on() {
    // AU34, C6
    let rig = rig();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.env.0.push(("ZYGO_STUB_EXIT".into(), "7".into()));
        o.on_session = Some(Box::new(|_, _, _, _, _| Err(anyhow::anyhow!("no results link\nline two"))));
    });
    assert_eq!(
        LaunchOutcome { ran: None, ..r.outcome },
        LaunchOutcome { code: 7, signal: None, spawned: true, received: false, ran: None },
        "{}",
        r.stderr
    );
    assert!(r.outcome.ran.is_some());
    let log = &r.cap.session["session.log"];
    assert!(log.lines().any(|l| l == "session callback: no results link\\nline two"), "{log}");
    assert!(!r.stderr.contains("session callback"), "{}", r.stderr);
}

#[cfg(unix)]
#[test]
fn death_by_signal_sets_signal_and_an_exit_code_does_not() {
    // AU73
    let rig = rig();
    let control = |ctl: &std::path::Path| {
        let ctl = ctl.to_path_buf();
        move |o: &mut zygo_launch::LaunchOpts| o.env.0.push(("ZYGO_STUB_CONTROL".into(), ctl.into_os_string()))
    };
    // A real exit 137: a code, no signal.
    let ctl = rig.root.join("ctl-exit");
    stub_control(&ctl, "exit 137").unwrap();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, control(&ctl));
    assert_eq!(
        LaunchOutcome { ran: None, ..r.outcome },
        LaunchOutcome { code: 137, signal: None, spawned: true, received: false, ran: None },
        "{}",
        r.stderr
    );
    assert!(r.outcome.ran.is_some());
    // SIGKILL to the agent: the same code, and the signal.
    let ctl = rig.root.join("ctl-kill");
    let r = std::thread::scope(|s| {
        let t = s.spawn(|| launch(&rig, &claude(&rig), CLAUDE_VERSION, control(&ctl)));
        let pid = stub_started(&ctl, std::time::Duration::from_secs(60));
        if let Some(pid) = pid {
            assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
        }
        let r = t.join().unwrap();
        assert!(pid.is_some(), "the stub did not start: {}", r.stderr);
        r
    });
    assert_eq!(
        LaunchOutcome { ran: None, ..r.outcome },
        LaunchOutcome { code: 137, signal: Some(libc::SIGKILL), spawned: true, received: false, ran: None },
        "{}",
        r.stderr
    );
    assert!(r.outcome.ran.is_some());
}

#[test]
fn claude_code_flags_settings_agents_and_mcp_match_the_spec() {
    let rig = rig();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        key_mode(o);
        o.yolo = true;
        o.args = vec!["--print".into(), "hello".into()];
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    let sd = PathBuf::from(&r.cap.env["ZYGO_SESSION_DIR"]);
    let a = &r.cap.argv;
    assert_eq!(a[0], "--mcp-config");
    assert_eq!(PathBuf::from(&a[1]), sd.join("mcp.json"));
    assert_eq!(a[2], "--settings");
    assert_eq!(PathBuf::from(&a[3]), sd.join("settings.json"));
    assert_eq!(a[4], "--agents");
    // MK-8: no marketplace plugin is delivered here, so there is no `--plugin-dir`.
    assert_eq!(a[6..], ["--dangerously-skip-permissions", "--print", "hello"]);
    // settings (§8.5)
    let q = spec_quote(&rig.zygo);
    let roles = zygo_config::builtin::defaults().role; // BTreeMap, sorted by name
    let s = &r.cap.settings;
    assert_eq!(s["disableAllHooks"], false);
    assert_eq!(s["attribution"], json!({"commit": "", "pr": "", "sessionUrl": false}));
    assert_eq!(s["includeCoAuthoredBy"], false);
    assert_eq!(s["autoMemoryEnabled"], json!(false));
    // --yolo (operator, 2026-12-06) and the allow rule of the bg-mark line (BG-2)
    assert_eq!(s["permissions"], json!({"denyInsteadOfPrompting": true, "allow": [zygo_hooks::bg::mark_rule(&rig.zygo)]}));
    assert_eq!(s["apiKeyHelper"], format!("{q} hook token"));
    assert_eq!(s["model"], "lead");
    assert_eq!(s["availableModels"], json!(roles.keys().collect::<Vec<_>>()));
    let rows: Vec<Value> = roles.iter().map(|(k, x)| json!({"model": k, "label": k, "description": x.description, "behavesAs": x.model})).collect();
    assert_eq!(s["modelPicker"], json!({"options": rows}));
    assert_eq!(s["statusLine"], json!({"type": "command", "command": format!("{q} hook statusline"), "refreshInterval": 30}));
    let h = |m: Option<&str>, c: &str| {
        let hooks = json!([{"type": "command", "command": format!("{q} hook {c}")}]);
        match m {
            Some(m) => json!({"matcher": m, "hooks": hooks}),
            None => json!({"hooks": hooks}),
        }
    };
    assert_eq!(
        s["hooks"],
        json!({
            "PreToolUse": [h(Some("Skill"), "execute-run"), h(Some("Edit|Write|NotebookEdit|Read|Bash"), "guard"),
                           h(Some("mcp__zygo__work_begin"), "work --event begin"), h(Some("mcp__zygo__work_verdict"), "work --event verdict"),
                           h(Some("mcp__zygo__plan_status"), "work --event status"), h(Some("*"), "session-start --event handoff")],
            "Stop": [h(None, "session-start --event handoff")],
            // D13 of backlog remediation 7: the Bash row of `guard` comes after `trim`.
            "PostToolUse": [h(Some("Bash|Read|Grep|Glob|WebFetch"), "trim"), h(Some("Bash"), "guard"), h(Some("*"), "work")],
            "PostToolUseFailure": [h(Some("*"), "work")],
            "SubagentStop": [h(None, "guard"), h(None, "work")],
            "SubagentStart": [h(None, "session-start")],
            "SessionStart": [h(None, "session-start")], "UserPromptSubmit": [h(None, "prompt")], "PreCompact": [h(None, "pre-compact")]})
    );
    // env mirror: settings.env is exactly the eleven rows and equals the process environment rows
    let env = s["env"].as_object().unwrap();
    assert_eq!(env.keys().map(String::as_str).collect::<BTreeSet<_>>(), SET.into_iter().collect());
    for (k, v) in env {
        assert_eq!(v.as_str().unwrap(), r.cap.env[k], "{k}");
    }
    // agents: one per enabled role except main_role, model = the role, tool restriction by definition
    let agents: Value = serde_json::from_str(&a[5]).unwrap();
    let want: BTreeSet<String> = roles.keys().filter(|k| *k != "lead").map(|k| format!("zygo-{k}")).collect();
    assert_eq!(agents.as_object().unwrap().keys().cloned().collect::<BTreeSet<_>>(), want);
    for (k, x) in &roles {
        if k == "lead" {
            continue;
        }
        let ag = &agents[format!("zygo-{k}")];
        assert_eq!(ag["model"], k.as_str());
        assert!(ag["prompt"].as_str().unwrap().starts_with(&x.prompt), "{k}");
        assert_eq!(ag.get("disallowedTools"), (!x.writes).then(|| json!(["Edit", "Write", "NotebookEdit"])).as_ref(), "{k}");
    }
    // MCP (A-6): the plain path, not a shell string
    assert_eq!(r.cap.mcp, json!({"mcpServers": {"zygo": {"command": rig.zygo.to_string_lossy(), "args": ["mcp", "--agent", "claude-code"]}}}));
    // plugin snapshot (§15.3), MK-8: the binary writes no plugin of its own, so nothing is on disk for `--plugin-dir`
    assert!(r.cap.plugins.is_empty(), "{:?}", r.cap.plugins.keys());
}

/// Runs, through `ZYGO_STUB_SHELL`, every command string in the generated settings. On Linux and macOS the shell is `/bin/sh`
/// (single-quoted path). On Windows it is Git Bash, the shell Claude Code uses on Windows when Git Bash is installed
/// (hooks docs); it proves the double-quoted path with a space and an apostrophe is one word there. It does not prove PowerShell or cmd.
/// No CI job runs this test on Windows (CI runs cargo tests on Linux only); run it by hand on a Windows machine.
#[test]
fn every_command_zygo_writes_for_claude_code_runs_in_the_agents_shell() {
    let rig = rig();
    // Only this test runs the commands, so only this test needs the shell (Git for Windows on a Windows machine; CI runs cargo tests on Linux only).
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        key_mode(o);
        o.env.0.push(("ZYGO_STUB_SHELL".into(), shell().into_os_string()))
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    let q = spec_quote(&rig.zygo);
    let cmds: BTreeSet<String> = [
        "token",
        "statusline",
        "execute-run",
        "guard",
        "work --event begin",
        "work --event verdict",
        "work --event status",
        "trim",
        "work",
        "session-start",
        "session-start --event handoff",
        "prompt",
        "pre-compact",
    ]
    .iter()
    .map(|n| format!("{q} hook {n}"))
    .collect();
    assert_eq!(r.cap.shell.keys().cloned().collect::<BTreeSet<_>>(), cmds);
    for (c, v) in &r.cap.shell {
        assert_eq!(v["code"], 0, "{c}: {v}");
        assert_eq!(v["out"].as_str().unwrap(), c.strip_prefix(&q).unwrap().trim(), "{c}");
    }
    assert_eq!(r.cap.mcp_run["zygo"], "mcp --agent claude-code");
}

#[test]
fn launch_leaves_the_users_own_files_untouched() {
    let rig = rig();
    let put = |p: PathBuf, t: &str| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, t).unwrap();
    };
    put(rig.user.join(".claude/settings.json"), r#"{"theme":"dark"}"#);
    put(rig.cwd.join(".claude/settings.local.json"), r#"{"theme":"dark"}"#);
    put(rig.user.join(".config/opencode/opencode.json"), r#"{"theme":"tokyonight"}"#);
    put(rig.cwd.join(".opencode/opencode.json"), r#"{"theme":"tokyonight"}"#);
    let (user, cwd) = (tree(&rig.user), tree(&rig.cwd));
    // G12 (D13, D16, D17 of backlog remediation 6): the Claude Code launch adds only the state file `.claude.json`, with
    // only the folder trust entries, and the empty zygo lock file of the state file. The user's own files keep their bytes.
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |_| {});
    assert_eq!(r.code, 0, "{}", r.stderr);
    let mut after = tree(&rig.user);
    let state: Value = serde_json::from_slice(&after.remove(".claude.json").expect("the trust state file")).unwrap();
    assert_eq!(after.remove(".claude.json.zygo-lock"), Some(vec![]));
    assert_eq!((after, tree(&rig.cwd)), (user, cwd));
    let projects = state.as_object().filter(|m| m.len() == 1).and_then(|m| m["projects"].as_object()).expect("only `projects`");
    let folder = rig.cwd.canonicalize().unwrap();
    assert!(projects.contains_key(rig.cwd.to_str().unwrap()), "{state}");
    for (k, v) in projects {
        assert_eq!(PathBuf::from(k).canonicalize().unwrap(), folder, "{k}");
        assert_eq!(v, &json!({"hasTrustDialogAccepted": true, "hasCompletedProjectOnboarding": true}), "{k}");
    }
    // The OpenCode launch changes no file (D18 of backlog remediation 6: trust is Claude Code only).
    let (user, cwd) = (tree(&rig.user), tree(&rig.cwd));
    let r = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |_| {});
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!((tree(&rig.user), tree(&rig.cwd)), (user, cwd));
}

#[test]
fn inline_agents_json_with_shell_metacharacters_reaches_the_agent_intact() {
    const NASTY: &str = "say \"hi\" & 100% | <x> ^ !y, a=b; C:\\dir\\sub é";
    const TAIL: &str = "ends with a backslash \\";
    let rig = rig();
    let mine = json!({"mine": {"description": NASTY, "prompt": format!("{NASTY} {TAIL}")}});
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.args = vec!["--agents".into(), mine.to_string()]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(r.cap.argv.iter().filter(|a| *a == "--agents").count(), 1);
    let agents: Value = serde_json::from_str(&r.cap.argv[r.cap.argv.iter().position(|a| a == "--agents").unwrap() + 1]).unwrap();
    assert_eq!(agents["mine"], mine["mine"]);
    assert!(agents.get("zygo-code").is_some());
}

#[test]
fn claude_code_session_token_stays_in_the_token_file_and_in_login_mode_in_settings_and_custom_headers() {
    // Login mode from a pool member's pins (A§5.8).
    for login in [false, true] {
        let rig = rig();
        let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
            key_mode(o);
            o.pool_member = login
        });
        assert_eq!(r.code, 0, "{}", r.stderr);
        let token = r.cap.session["token"].trim().to_string();
        assert!(token.len() > 8);
        let line = format!("X-Zygo-Token: {token}");
        let files: Vec<&String> = r
            .cap
            .session
            .iter()
            .filter(|(k, v)| !(*k == "token" || (login && *k == "settings.json")) && v.contains(&token))
            .map(|(k, _)| k)
            .collect();
        assert!(files.is_empty(), "login {login}: the token is in {files:?}");
        let vars: Vec<&String> =
            r.cap.env.iter().filter(|(k, v)| !(login && *k == "ANTHROPIC_CUSTOM_HEADERS") && v.contains(&token)).map(|(k, _)| k).collect();
        assert!(vars.is_empty(), "login {login}: the token is in {vars:?}");
        assert_eq!(r.cap.env["ANTHROPIC_CUSTOM_HEADERS"].lines().any(|l| l == line), login);
        assert_eq!(r.cap.settings["env"]["ANTHROPIC_CUSTOM_HEADERS"].as_str().unwrap().lines().any(|l| l == line), login);
        assert!(r.cap.argv.iter().all(|a| !a.contains(&token)), "argv");
        assert!(!r.stderr.contains(&token), "stderr");
        assert!(!r.cap.session["session.log"].contains(&token), "session log");
        #[cfg(unix)]
        assert_eq!(r.cap.settings_mode, Some(0o600), "settings.json mode");
    }
}

/// The launch the two OpenCode spec tests share: a git repo, the catalog config, `--yolo run hello` and denied
/// parent variables.
fn opencode_spec_launch(rig: &Rig) -> Run {
    git_repo(&rig.cwd, "main", "https://example.com/acme/widgets.git");
    std::fs::write(&rig.paths.config_file, CATALOG_CONFIG).unwrap();
    launch(rig, &opencode(rig), OPENCODE_VERSION, |o| {
        o.yolo = true;
        o.args = vec!["run".into(), "hello".into()];
        o.env.0.extend(denied_parent());
    })
}

/// No wall-clock dependency: the header values that need the version probe and the git lookups are in
/// `opencode_inline_config_headers_match_the_spec`.
#[test]
fn opencode_child_environment_flags_and_inline_config_match_the_spec() {
    let rig = rig();
    let r = opencode_spec_launch(&rig);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let e = &r.cap.env;
    assert_eq!(r.cap.argv, ["run", "--standalone", "--auto", "hello"]);
    assert_eq!(e["ZYGO_AGENT"], "opencode");
    assert_eq!(e["GH_TOKEN"], "gh-launch-1");
    assert_no_denied(e, &[]); // OpenCode gets no ANTHROPIC_* row: the parent's ANTHROPIC_BASE_URL is removed too
    let sd = PathBuf::from(&e["ZYGO_SESSION_DIR"]);
    assert!(!e.contains_key("OPENCODE_CONFIG_DIR"), "OC-4, V§6.1.4: zygo sets no OPENCODE_CONFIG_DIR");
    let cfg: Value = serde_json::from_str(&e["OPENCODE_CONFIG_CONTENT"]).unwrap();
    // OC-4, V§6.1.4: the session folder by path; the zygo plugin folder is the first `plugins` entry.
    assert_eq!(PathBuf::from(cfg["plugins"][0].as_str().unwrap()), sd.join("opencode").join("plugins").join("zygo"));
    let url = e["ZYGO_URL"].trim_end_matches('/');
    let token = r.cap.session["token"].trim();
    assert_eq!(cfg["model"], "zygo/lead#medium");
    assert_eq!(cfg["providers"]["zygo"]["package"], "aisdk:@ai-sdk/anthropic");
    assert_eq!(cfg["providers"]["zygo"]["settings"]["baseURL"], format!("{url}/anthropic/v1"));
    let key = cfg["providers"]["zygo"]["settings"]["apiKey"].as_str().unwrap();
    if cfg!(windows) {
        assert!(key.starts_with("{file:") && key.ends_with("/token}") && !key.contains('\\'), "{key}");
    } else {
        assert_eq!(key, format!("{{file:{}/token}}", e["ZYGO_SESSION_DIR"]));
    }
    // V§6.2.1: `policies` in place of `enabled_providers` and `disabled_providers`.
    assert_eq!(
        cfg["policies"],
        json!([{"action": "provider.use", "resource": "*", "effect": "deny"}, {"action": "provider.use", "resource": "zygo", "effect": "allow"}])
    );
    assert!(cfg.get("enabled_providers").is_none() && cfg.get("disabled_providers").is_none());
    let roles = zygo_config::builtin::defaults().role;
    assert_eq!(cfg["providers"]["zygo"]["models"].as_object().unwrap().keys().collect::<Vec<_>>(), roles.keys().collect::<Vec<_>>());
    // The lead edits freely: build maps to main_role lead and gets no edit deny rule.
    assert!(cfg["agents"]["build"].get("permissions").is_none());
    assert_eq!(
        cfg["mcp"]["servers"]["zygo"],
        json!({"type": "local", "command": [rig.zygo.to_string_lossy(), "mcp", "--agent", "opencode"], "codemode": false, "protocol": "legacy"})
    );
    // MK-8: the binary writes no client skill; `zygo:zygo` of the marketplace delivers it.
    assert!(r.cap.ocdir.contains_key("plugins/zygo/index.js") && !r.cap.ocdir.contains_key("skills/zygo-zygo-cli/SKILL.md"));
    // C3, A-10.2: the token is only in the `token` file of the session dir
    let leaks: Vec<&String> = r.cap.session.iter().filter(|(k, v)| *k != "token" && v.contains(token)).map(|(k, _)| k).collect();
    assert!(leaks.is_empty(), "{leaks:?}");
    assert!(e.iter().all(|(_, v)| !v.contains(token)), "env");
    assert!(r.cap.argv.iter().all(|a| !a.contains(token)) && !r.stderr.contains(token));
    let hit: Vec<&String> = r.cap.session.iter().chain(e.iter()).filter(|(_, t)| t.contains("denied-value-")).map(|(k, _)| k).collect();
    assert!(hit.is_empty(), "{hit:?}");
}

#[test]
#[ignore = "timing: version probe and git lookups must beat the 2 s bound"]
fn opencode_inline_config_headers_match_the_spec() {
    let rig = rig();
    let r = opencode_spec_launch(&rig);
    assert_eq!(r.code, 0, "{}", r.stderr);
    let e = &r.cap.env;
    let cfg: Value = serde_json::from_str(&e["OPENCODE_CONFIG_CONTENT"]).unwrap();
    assert_eq!(
        cfg["providers"]["zygo"]["headers"],
        json!({"X-Zygo-Session": e["ZYGO_SESSION"], "X-Zygo-Agent-Version": OPENCODE_VERSION, "X-Zygo-Repo": "example.com/acme/widgets", "X-Zygo-Work": "branch:main"})
    );
}

/// Runs on Windows only. No CI job runs it (CI runs cargo tests on Linux only); run it by hand on a Windows machine.
/// Proves: a Claude Code program that is an npm-style `claude.cmd` shim
/// (`cmd.exe` runs the batch file, which forwards `%*`) receives the inline `--agents` JSON with quotes, `%`, `&`, `|`, `<`, `>`, `^`
/// and `!` intact, the raw command line it receives is under cmd.exe's 8191-character limit, and the launcher returns the program's exit code.
#[cfg(windows)]
#[test]
fn windows_cmd_shim_receives_the_inline_agents_json_intact() {
    let rig = rig();
    std::fs::remove_file(rig.bin.join("claude.exe")).unwrap();
    std::fs::copy(&rig.zygo, rig.bin.join("claude-real.exe")).unwrap();
    std::fs::write(rig.bin.join("claude.cmd"), "@echo off\r\n\"%~dp0claude-real.exe\" %*\r\n").unwrap();
    let nasty = "say \"hi\" & 100% | <x> ^ !y, a=b; C:\\dir\\sub é";
    let mine = json!({"mine": {"description": nasty, "prompt": format!("%PATH% {nasty}")}});
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.args = vec!["--agents".into(), mine.to_string()];
        o.env.0.push(("ZYGO_STUB_EXIT".into(), "7".into()));
    });
    let raw = r.cap.cmdline.clone().expect("the stub records its raw command line on Windows");
    let n = raw.encode_utf16().count();
    println!("raw command line received through claude.cmd: {n} UTF-16 units");
    assert_eq!(r.code, 7, "{}\nraw command line ({n} units): {raw}", r.stderr);
    assert!(n < 8191, "raw command line is {n} units, cmd.exe's limit is 8191: {raw}");
    let i = r.cap.argv.iter().position(|a| a == "--agents").unwrap();
    let agents: Value = serde_json::from_str(&r.cap.argv[i + 1]).unwrap_or_else(|e| panic!("{e}; raw command line: {raw}"));
    assert_eq!(agents["mine"], mine["mine"], "raw command line: {raw}");
    assert!(agents.get("zygo-code").is_some());
}

#[test] // OC-9, acceptance item 17 (V§6.5 bullet 2)
fn oc2_version_1_19_6_is_refused_before_any_session_file() {
    let rig = rig();
    let r = launch(&rig, &opencode(&rig), "1.19.6", |_| {});
    assert_eq!(r.code, 1, "{}", r.stderr);
    let want = "zygo: OpenCode 1.19.6 is not supported; zygo supports OpenCode 2.4.3 or later";
    assert!(r.stderr.contains(want), "{}", r.stderr);
    assert!(r.cap.argv.is_empty(), "the agent ran: {:?}", r.cap.argv);
    let sessions = std::fs::read_dir(&rig.paths.sessions_dir).map(|d| d.count()).unwrap_or(0);
    assert_eq!(sessions, 0, "a session directory was written");
}

#[test] // OC-9, acceptance item 17 (V§6.5 bullets 1 and 3): 2.0.0 is below the minimum and starts
fn oc2_version_2_0_0_and_2_4_3_start() {
    let rig = rig();
    for v in ["2.0.0", "2.4.3"] {
        let r = launch(&rig, &opencode(&rig), v, |_| {});
        assert_eq!(r.code, 0, "{v}: {}", r.stderr);
        assert_eq!(r.cap.argv, ["--standalone"], "{v}");
        // The probe read the version: an unknown version (a probe timeout) also starts.
        let cfg: Value = serde_json::from_str(&r.cap.env["OPENCODE_CONFIG_CONTENT"]).unwrap();
        assert_eq!(cfg["providers"]["zygo"]["headers"]["X-Zygo-Agent-Version"], v, "{v}: detected version");
    }
}

#[test]
fn oc2_path_launch_places_standalone() {
    // OpenCode 2 design acceptance item 4 (V§6.1.2)
    let s = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let rig = rig();
    for (args, want) in [
        (&[][..], &["--standalone"][..]),
        (&["./proj"], &["--standalone", "./proj"]),
        (&["run", "x"], &["run", "--standalone", "x"]),
        (&["debug", "config"], &["debug", "config", "--standalone"]),
        (&["upgrade"], &["upgrade"]),
        (&["--standalone", "run", "x"], &["--standalone", "run", "x"]),
    ] {
        let r = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |o| o.args = s(args));
        assert_eq!(r.code, 0, "{args:?}: {}", r.stderr);
        assert_eq!(r.cap.argv, s(want), "{args:?}");
    }
}

#[test] // item 10, V§6.3.2 (backlog L3): the TUI pick reaches the child in the inline config, not in the arguments
fn oc2_cli_tui_pick_reaches_the_child() {
    let s = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let rig = rig();
    let r = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |o| o.args = s(&["-m", "zygo/code", "--agent", "plan"]));
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(r.cap.argv, ["--standalone"]);
    let cfg: Value = serde_json::from_str(&r.cap.env["OPENCODE_CONFIG_CONTENT"]).unwrap();
    assert_eq!(cfg["model"], "zygo/code");
    assert_eq!(cfg["default_agent"], "plan");
    assert_eq!(cfg["agents"]["plan"]["model"], "zygo/code");
}

#[test] // V§6.3.4 (backlog L3): the resume token is first for the TUI and right after `run` and `mini`
fn oc2_cli_resume_token_for_tui_run_and_mini() {
    use zygo_launch::launcher::AgentSession;
    let s = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let rig = rig();
    for (args, want) in [
        (&[][..], &["--standalone", "--session=ses_1"][..]),
        (&["run", "x"], &["run", "--standalone", "--session=ses_1", "x"]),
        (&["mini", "x"], &["mini", "--standalone", "--session=ses_1", "x"]),
        // the TUI pick is removed; the resume token stays
        (&["-m", "zygo/code"], &["--standalone", "--session=ses_1"]),
    ] {
        let r = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |o| {
            o.agent_session = Some(AgentSession::Resume("ses_1".into()));
            o.args = s(args);
        });
        assert_eq!(r.code, 0, "{args:?}: {}", r.stderr);
        assert_eq!(r.cap.argv, s(want), "{args:?}");
    }
}

#[test]
fn oc2_path_refused_launch_exits_2_and_the_agent_does_not_start() {
    // OpenCode 2 design acceptance item 5 (V§6.1.3)
    let s = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let server = "zygo: --server is not supported; zygo starts OpenCode with its own server".to_string();
    let service = |sub: &str| format!("zygo: opencode {sub} manages the shared OpenCode service; run it without zygo");
    let rig = rig();
    for (args, line) in [
        (&["--server", "http://x"][..], server),
        (&["serve", "--service"], service("serve")),
        (&["service"], service("service")),
        (&["pair"], service("pair")),
    ] {
        let r = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |o| o.args = s(args));
        assert_eq!(r.code, 2, "{args:?}: {}", r.stderr);
        assert!(r.stderr.contains(&line), "{args:?}: {}", r.stderr);
        assert!(!r.outcome.spawned, "{args:?}: the agent was spawned");
        assert!(r.cap.argv.is_empty(), "{args:?}: the agent ran: {:?}", r.cap.argv);
    }
}

#[test]
fn oc12_a_word_after_a_non_root_flag_is_refused_and_the_agent_does_not_start() {
    // OC-12 (oc-parse P7; V§6.1.3): a subcommand name after an unknown or non-root flag is the subcommand
    let s = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let service = |sub: &str| format!("zygo: opencode {sub} manages the shared OpenCode service; run it without zygo");
    let rig = rig();
    for (args, sub) in [(&["--pure", "service", "start"][..], "service"), (&["-m", "service", "--help"], "service"), (&["-x", "pair"], "pair")] {
        let r = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |o| o.args = s(args));
        assert_eq!(r.code, 2, "{args:?}: {}", r.stderr);
        assert!(r.stderr.contains(&service(sub)), "{args:?}: {}", r.stderr);
        assert!(!r.outcome.spawned, "{args:?}: the agent was spawned");
        assert!(r.cap.argv.is_empty(), "{args:?}: the agent ran: {:?}", r.cap.argv);
    }
}

#[test]
fn oc2_path_acp_follows_the_pv6_entry() {
    // OpenCode 2 design acceptance item 5, premise PV6: `holds` passes `acp`; `fails` (the default) refuses it
    let result: Value = serde_json::from_str(
        &std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/opencode/result.json")).unwrap(),
    )
    .unwrap();
    let branch = result["v_premises"]["PV6"]["branch"].as_str().unwrap();
    let rig = rig();
    let r = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |o| o.args = vec!["acp".into()]);
    match branch {
        "holds" => {
            assert_eq!(r.code, 0, "{}", r.stderr);
            assert_eq!(r.cap.argv, ["acp"]);
        }
        "fails" => {
            assert_eq!(r.code, 2, "{}", r.stderr);
            assert!(r.stderr.contains("zygo: opencode acp manages the shared OpenCode service; run it without zygo"), "{}", r.stderr);
            assert!(!r.outcome.spawned && r.cap.argv.is_empty(), "the agent ran: {:?}", r.cap.argv);
        }
        b => panic!("PV6 branch {b:?}"),
    }
}

/// The restore records of `rig` (restore design §4.2, D4).
fn restore_records(rig: &Rig) -> Vec<zygo_core::restore_record::RestoreRecord> {
    zygo_core::restore_record::RestoreStore::at(&rig.paths).list()
}

/// A direct launch of the stub with `ZYGO_STUB_CONTROL` set to `ctl`.
fn restore_launch(rig: &Rig, ctl: &std::path::Path) -> Run {
    launch(rig, &claude(rig), CLAUDE_VERSION, |o| {
        o.restore = true;
        o.env.0.push(("ZYGO_STUB_CONTROL".into(), ctl.to_path_buf().into_os_string()));
    })
}

#[test]
fn restore_is_clean_only_for_code_zero_with_no_signal_and_no_received_stop() {
    use zygo_launch::restore::is_clean;
    assert!(is_clean(Some(0), None, false));
    assert!(!is_clean(Some(3), None, false), "a non-zero code");
    assert!(!is_clean(Some(137), Some(9), false), "a signal that ended the agent");
    assert!(!is_clean(Some(0), None, true), "a received hangup or kill");
    assert!(!is_clean(Some(0), Some(1), false), "a signal with code 0");
    assert!(!is_clean(None, None, false), "no code");
}

#[test]
fn restore_exit_zero_leaves_no_record() {
    let rig = rig();
    let ctl = rig.root.join("ctl");
    stub_control(&ctl, "exit 0").unwrap();
    let r = restore_launch(&rig, &ctl);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(restore_records(&rig), vec![]);
}

#[test]
fn restore_exit_three_leaves_a_record_with_the_code() {
    let rig = rig();
    let ctl = rig.root.join("ctl");
    stub_control(&ctl, "exit 3").unwrap();
    let r = restore_launch(&rig, &ctl);
    assert_eq!(r.code, 3, "{}", r.stderr);
    let recs = restore_records(&rig);
    assert_eq!(recs.len(), 1, "{recs:?} {}", r.stderr);
    let rec = &recs[0];
    assert_eq!(rec.ending, Some(zygo_core::restore_record::Ending::Code(3)));
    assert_eq!(rec.agent, "claude-code");
    assert_eq!(rec.folder, rig.cwd);
    assert_eq!(rec.launcher_pid, std::process::id() as i32);
    assert!(rec.launcher_token.is_some() || !cfg!(unix), "{rec:?}");
    assert!(!rec.zygo_session.is_empty());
    assert!(rec.agent_pid.is_some_and(|p| p > 0 && p != std::process::id() as i32), "{rec:?}");
    assert!(rec.agent_token.is_some() || !cfg!(unix), "{rec:?}");
}

#[test]
fn restore_without_the_flag_writes_no_record() {
    let rig = rig();
    let ctl = rig.root.join("ctl");
    stub_control(&ctl, "exit 3").unwrap();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.env.0.push(("ZYGO_STUB_CONTROL".into(), ctl.clone().into_os_string())));
    assert_eq!(r.code, 3, "{}", r.stderr);
    assert_eq!(restore_records(&rig), vec![]);
}

#[test]
fn restore_a_preassigned_session_id_is_in_the_record() {
    use zygo_launch::launcher::AgentSession;
    let rig = rig();
    let ctl = rig.root.join("ctl");
    stub_control(&ctl, "exit 3").unwrap();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.restore = true;
        o.agent_session = Some(AgentSession::Preassign("U1".into()));
        o.env.0.push(("ZYGO_STUB_CONTROL".into(), ctl.clone().into_os_string()));
    });
    assert_eq!(r.code, 3, "{}", r.stderr);
    let recs = restore_records(&rig);
    assert_eq!(recs.len(), 1, "{recs:?}");
    assert_eq!(recs[0].agent_session.as_deref(), Some("U1"));
    assert!(!recs[0].args.iter().any(|a| a.contains("U1") || a.contains("session-id")), "{:?}", recs[0].args);
    let adapter = claude(&rig);
    assert!(!adapter.has_session_arg(&recs[0].args));
    let (resume, _) = zygo_launch::launcher::resume_argv(&adapter, &recs[0].args, "U1");
    assert!(resume.iter().any(|a| a.contains("--resume")), "{resume:?}");
}

#[test]
fn restore_the_launch_flags_are_in_the_record() {
    let rig = rig();
    let ctl = rig.root.join("ctl");
    stub_control(&ctl, "exit 3").unwrap();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.restore = true;
        o.yolo = true;
        o.compact = Some(zygo_proxy::session::WindowArg::Tokens(200_000));
        o.statusline_program = Some("ranch-hub".into());
        o.env.0.push(("ZYGO_STUB_CONTROL".into(), ctl.clone().into_os_string()));
    });
    assert_eq!(r.code, 3, "{}", r.stderr);
    let recs = restore_records(&rig);
    assert_eq!(recs[0].flags, ["--compact", "200000", "--statusline-program", "ranch-hub", "--yolo"], "{recs:?}");
}

/// The launcher half of the SIGHUP test. The parent test runs it in a process of its own: a signal goes to a whole
/// process, and the other tests of this binary start launches (premise of R2: a SIGHUP reaches the process-wide handler,
/// but not safely in a binary with concurrent launches). With no `ZYGO_RESTORE_CHILD` it does nothing.
#[cfg(unix)]
#[test]
fn restore_sighup_child() {
    let Some(dir) = std::env::var_os("ZYGO_RESTORE_CHILD").map(PathBuf::from) else { return };
    let rig = rig();
    let r = restore_launch(&rig, &dir.join("ctl"));
    let out = json!({"code": r.code, "received": r.outcome.received, "signal": r.outcome.signal, "records": restore_records(&rig)});
    std::fs::write(dir.join("result.json"), out.to_string()).unwrap();
}

#[cfg(unix)]
#[test]
fn restore_a_launcher_that_gets_a_sighup_leaves_an_open_record() {
    let dir = tempfile::tempdir().unwrap();
    let ctl = dir.path().join("ctl");
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "restore_sighup_child", "--test-threads=1"])
        .env("ZYGO_RESTORE_CHILD", dir.path())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let started = stub_started(&ctl, std::time::Duration::from_secs(8));
    if started.is_some() {
        assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGHUP) }, 0);
    } else {
        let _ = child.kill();
    }
    let status = child.wait().unwrap();
    assert!(started.is_some(), "the stub did not start");
    assert!(status.success(), "{status:?}");
    let res: Value = serde_json::from_slice(&std::fs::read(dir.path().join("result.json")).unwrap()).unwrap();
    assert_eq!(res["received"], json!(true), "{res}");
    let recs = res["records"].as_array().unwrap();
    assert_eq!(recs.len(), 1, "{res}");
    assert_eq!(recs[0]["ending"], json!({"Signal": libc::SIGHUP}), "{res}");
}
