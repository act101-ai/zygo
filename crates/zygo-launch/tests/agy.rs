#[path = "stub_agent/harness.rs"]
mod harness;

use std::{collections::BTreeMap, path::PathBuf, sync::Arc};
use zygo_core::{paths::Paths, session_dir::SessionDir, session_view::SessionView, Agent, Transport};
use zygo_launch::{env::Env, LaunchCtx, PluginValue};

#[test]
fn agy_callbacks_native_evidence_keeps_unverified_events_distinct() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!("../../../fixtures/agy/callbacks.json")).unwrap();
    assert_eq!(fixture["version"], "1.6.1");
    let calls = fixture["headless_round_four"]["observed_calls"].as_array().unwrap();
    assert_eq!(calls.len(), 2);
    for call in calls {
        assert_eq!(call["method"], "tools/call");
        assert_eq!(call["conversation"], call["conversation_metadata"]);
        assert_eq!(call["conversation"], call["root_conversation_metadata"]);
        assert_eq!(call["reply_text"], call["client_tool_output"]);
    }
    assert_ne!(calls[0]["conversation"], calls[1]["conversation"]);
    assert!(fixture["tool_result_callback"].as_str().unwrap().starts_with("Not observed"));
    assert!(fixture["lifecycle_callback"].as_str().unwrap().starts_with("Not observed"));
}

#[test]
fn agy_mail_unverified_behaviors_are_not_mapped() {
    use zygo_core::{client::TurnEnd, hook::HookReply};

    let evidence: serde_json::Value = serde_json::from_str(include_str!("../../../fixtures/agy/mail.json")).unwrap();
    assert_eq!(evidence["version"], "1.6.1");
    assert_eq!(evidence["observations"]["idle_wake_available"], false);
    assert_eq!(evidence["observations"]["turn_end_wiring"], "Unavailable");
    assert!(evidence["idle_wake"].as_str().unwrap().starts_with("Not verified"));

    let obs = &evidence["observations"];
    let send = &obs["b_to_a_send"];
    assert_eq!(send["tool"], "mail_send");
    assert_eq!(send["to"], "member-a");
    assert_eq!(send["is_error"], false);
    assert_eq!(send["delivered_to_new"], true);

    let reply = &obs["a_read_and_reply"];
    assert_eq!(reply["distinct_conversation"], true);
    assert_ne!(send["conversation"], reply["conversation"]);
    assert_eq!(reply["read_tool"], "mail_read");
    assert_eq!(reply["read_from"], "member-b");
    assert_eq!(reply["reply_tool"], "mail_send");
    assert_eq!(reply["reply_to"], "member-b");
    assert_eq!(reply["delivered_to_new"], true);

    let turn = &obs["turn_boundary_replay"];
    assert_eq!(turn["same_conversation"], true);
    assert_eq!(turn["same_run"], true);
    assert_eq!(turn["first_stop"]["fullyIdle"], true);
    assert_eq!(turn["first_stop"]["continuationActive"], false);
    assert_eq!(turn["first_stop"]["terminationReason"], "NO_TOOL_CALL");
    assert_eq!(turn["first_stop"]["decision"], "continue");
    assert_eq!(turn["consumed_tool"], "mail_read");
    assert_eq!(turn["consumed_from"], "member-a");
    assert_eq!(turn["mail_new_after"], 0);
    assert_eq!(turn["mail_cur_after"], 1);
    assert_eq!(turn["final_stop"]["continuationActive"], true);
    assert!(turn["final_stop"]["decision"].is_null());

    let rejected = &obs["wrong_member_rejection"];
    assert_ne!(rejected["presented_conversation"], reply["conversation"]);
    for entry in rejected["mcp_rejected"].as_array().unwrap() {
        assert_eq!(entry["code"], -32602);
        assert!(entry["message"].as_str().unwrap().contains("AGY identity rejected"));
    }

    let spec = "agy".parse::<Agent>().unwrap().spec();
    assert_eq!(spec.turn_end, TurnEnd::Unavailable);
    assert_eq!(
        (spec.hook_output)(&HookReply::Block { reason: turn["first_stop"]["reason"].as_str().unwrap(), suppress_prompt: false }),
        serde_json::json!({"decision": "continue", "reason": turn["first_stop"]["reason"]})
    );
    assert_eq!((spec.hook_output)(&HookReply::Deny { reason: "x" }), serde_json::json!({"decision": "deny", "reason": "x"}));

    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), "mail");
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::from("zygo"));
    let child = adapter.build(&ctx).unwrap();
    let settings: serde_json::Value = serde_json::from_slice(&std::fs::read(&child.args[1]).unwrap()).unwrap();
    assert_eq!(settings.as_object().unwrap().len(), 1);
    assert!(settings.get("statusLine").is_some());
    assert!(!settings.to_string().contains("token"));
    assert!(!settings.to_string().contains("127.0.0.1"));
}

#[test]
fn agy_add_dir_bundle_contains_core_mcp_hooks_and_delivered_plugins() {
    use std::time::{Duration, Instant};
    use zygo_plugins::select::PluginId;
    use zygo_plugins::snapshot::{Delivered, DeliveredPlugin};
    use zygo_plugins::store;

    let root = tempfile::tempdir().unwrap();
    let mut ctx = context(root.path(), "bundle");
    ctx.yolo = true;
    let deadline = Instant::now() + Duration::from_secs(60);

    let put = |mk: &str, name: &str, version: &str, files: &[(&str, &str)]| {
        let src = tempfile::tempdir().unwrap();
        let manifest = format!(r#"{{"name":"{name}","version":"{version}"}}"#);
        let mut all: Vec<(&str, String)> = files.iter().map(|(r, c)| (*r, c.to_string())).collect();
        all.push((".claude-plugin/plugin.json", manifest));
        for (rel, text) in &all {
            let p = rel.split('/').fold(src.path().to_path_buf(), |p, s| p.join(s));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let copied: Vec<String> = all.iter().map(|(r, _)| r.to_string()).collect();
        let staged = store::stage(&ctx.paths.plugin_store, mk, src.path(), &copied, &Default::default(), deadline).unwrap();
        store::swap_in(&ctx.paths.plugin_store, &staged).unwrap();
        DeliveredPlugin {
            id: PluginId { marketplace: mk.into(), plugin: name.into() },
            dir: store::entry_dir(&ctx.paths.plugin_store, &staged.entry),
            entry: staged.entry,
        }
    };

    // 1. Client plugin zygo:zygo folds its skills into the core `zygo` plugin dir (no duplicate "name": "zygo").
    let core_p = put(
        "zygo",
        "zygo",
        "1.3.1",
        &[
            ("skills/cli/SKILL.md", "---\nname: cli\ndescription: CLI skill\n---\nBody.\n"),
            ("commands/ignored.md", "---\ndescription: Skip\n---\nIgnored.\n"),
        ],
    );
    // 2. External/content plugin with skill, command (converted to skill), rule, and .mcp.json.
    let ext_p = put(
        "team",
        "demo",
        "2.0.0",
        &[
            ("skills/help/SKILL.md", "---\nname: help\ndescription: Help skill\n---\nHelp.\n"),
            ("commands/check.md", "---\ndescription: Check cmd\n---\nRun check.\n"),
            ("scripts/run.sh", "#!/bin/sh\necho ok\n"),
            (".mcp.json", r#"{"mcpServers":{"svc":{"url":"https://example.invalid/mcp"}}}"#),
        ],
    );
    let delivered = Delivered {
        plugins: vec![core_p, ext_p],
        lines: vec![],
        details: vec![],
        choice: None,
        lock: store::lock_until(&ctx.paths.plugin_store, false, deadline).unwrap().unwrap(),
    };
    ctx.plugins = PluginValue::new(delivered);

    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::from("/usr/local/bin/zygo"));
    let child = adapter.build(&ctx).unwrap();
    assert_eq!(child.args[0], "--settings");
    assert_eq!(child.args[2], "--add-dir");
    assert!(child.args.contains(&"--dangerously-skip-permissions".to_string()));

    let plugins_dir = PathBuf::from(&child.args[3]).join(".agents/plugins");
    assert!(!plugins_dir.join("zygo-plugin-zygo-zygo").exists(), "zygo:zygo must fold into core zygo plugin");

    let core = plugins_dir.join("zygo");
    let core_manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(core.join("plugin.json")).unwrap()).unwrap();
    assert_eq!(core_manifest["name"], "zygo");
    assert!(core_manifest["version"].as_str().is_some());
    assert!(core.join("skills/zygo-cli/SKILL.md").exists());
    assert!(!core.join("skills/zygo-ignored/SKILL.md").exists());

    let core_mcp: serde_json::Value = serde_json::from_slice(&std::fs::read(core.join("mcp_config.json")).unwrap()).unwrap();
    assert_eq!(core_mcp["mcpServers"]["zygo"]["command"], "/usr/local/bin/zygo");
    assert_eq!(core_mcp["mcpServers"]["zygo"]["args"], serde_json::json!(["mcp", "--agent", "agy"]));
    assert_eq!(core_mcp["mcpServers"]["zygo"]["env"]["ZYGO_AGENT"], "agy");
    assert_eq!(core_mcp["mcpServers"]["zygo"]["env"]["ZYGO_SESSION_DIR"], zygo_core::paths::plain(&ctx.session_dir.root).to_string_lossy().as_ref());

    let core_hooks: serde_json::Value = serde_json::from_slice(&std::fs::read(core.join("hooks.json")).unwrap()).unwrap();
    for event in ["SessionStart", "PreInvocation", "PreToolUse", "PostToolUse", "Stop"] {
        assert!(core_hooks["zygo"].get(event).is_some(), "missing hook {event}");
    }

    let demo = plugins_dir.join("zygo-plugin-team-demo");
    let demo_manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(demo.join("plugin.json")).unwrap()).unwrap();
    assert_eq!(demo_manifest["name"], "demo");
    assert_eq!(demo_manifest["version"], "2.0.0");
    assert!(demo.join("skills/demo-help/SKILL.md").exists());
    assert!(demo.join("skills/demo-check/SKILL.md").exists());
    assert!(demo.join("scripts/run.sh").exists());
    let demo_mcp: serde_json::Value = serde_json::from_slice(&std::fs::read(demo.join("mcp_config.json")).unwrap()).unwrap();
    assert_eq!(demo_mcp["mcpServers"]["demo-svc"]["url"], "https://example.invalid/mcp");
}

#[test]
fn agy_env_denylist_strips_secrets_and_gateway_key() {
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), "env");
    let agent: Agent = "agy".parse().unwrap();
    assert!(agent.spec().env_deny.contains(&"AGY_LLM_GATEWAY_API_KEY"));
    let parent = Env(vec![
        ("PATH".into(), "/usr/bin".into()),
        ("ANTHROPIC_API_KEY".into(), "secret-1".into()),
        ("AGY_LLM_GATEWAY_API_KEY".into(), "secret-2".into()),
    ]);
    let (rows, _) = zygo_launch::env::child_env(&parent, &ctx.cfg, agent.spec(), &[]);
    let keys: Vec<_> = rows.0.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
    assert!(keys.contains(&"PATH".to_string()), "{keys:?}");
    assert!(!keys.contains(&"ANTHROPIC_API_KEY".to_string()), "{keys:?}");
    assert!(!keys.contains(&"AGY_LLM_GATEWAY_API_KEY".to_string()), "{keys:?}");
}

#[test]
fn agy_flags_match_help_fixture() {
    let help = include_str!("../../../fixtures/agy/help.txt");
    let spec = "agy".parse::<Agent>().unwrap().spec();
    for flag in spec.arg_flags {
        for name in flag.names {
            assert!(
                help.lines().any(|line| {
                    let trimmed = line.trim_start();
                    trimmed == *name || trimmed.starts_with(&format!("{name} "))
                }),
                "flag {name} missing from fixtures/agy/help.txt"
            );
        }
    }
    for built in ["--settings", "--add-dir", "--dangerously-skip-permissions", "--conversation"] {
        assert!(
            help.lines().any(|line| {
                let trimmed = line.trim_start();
                trimmed == built || trimmed.starts_with(&format!("{built} "))
            }),
            "built flag {built} missing from fixtures/agy/help.txt"
        );
    }
}

#[test]
fn agy_callbacks_status_mapping_uses_observed_native_schema() {
    let evidence: serde_json::Value = serde_json::from_str(include_str!("../../../fixtures/agy/callbacks.json")).unwrap();
    assert_eq!(evidence["interactive_round_five"]["status_callback"]["observed"], true);
    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), "status");
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::from("zygo"));
    let child = adapter.build(&ctx).unwrap();
    let settings: serde_json::Value = serde_json::from_slice(&std::fs::read(&child.args[1]).unwrap()).unwrap();
    let status = &settings["statusLine"];
    assert_eq!(status["type"], "command");
    assert_eq!(status["enabled"], true);
    let command = status["command"].as_str().unwrap();
    assert!(command.contains(ctx.session_dir.root.to_str().unwrap()));
    assert!(command.contains("ZYGO_AGENT=agy"));
    assert!(command.ends_with(" hook statusline"));
    assert_eq!(settings.as_object().unwrap().len(), 1);
    assert!(evidence["tool_result_callback"].as_str().unwrap().starts_with("Not observed"));
    assert!(evidence["lifecycle_callback"].as_str().unwrap().starts_with("Not observed"));
}

fn context(root: &std::path::Path, name: &str) -> LaunchCtx {
    let paths = Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("sessions"),
        marketplaces_dir: root.join("markets"),
        plugin_store: root.join("plugins"),
        approvals_file: root.join("approvals"),
        usage_db: root.join("usage"),
    };
    let mut builtin = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    builtin.remove("marketplace");
    let cfg = Arc::new(zygo_config::load_with_builtin(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }, builtin).unwrap());
    let session_dir = SessionDir::new(paths.sessions_dir.join(name));
    session_dir.create().unwrap();
    let config = zygo_proxy::session::SessionConfig {
        main_role: cfg.config.main_role.clone(),
        roles: cfg.config.role.clone(),
        custom_roles: BTreeMap::new(),
        models: vec![],
        guards: cfg.config.guards.clone(),
    };
    LaunchCtx {
        agent: "agy".parse::<Agent>().unwrap(),
        program: PathBuf::from("agy"),
        agent_version: "1.6.1".into(),
        cfg,
        profile: None,
        session: name.into(),
        session_dir,
        transport: Transport::LocalOnly,
        proxy: None,
        role_effort: Default::default(),
        config,
        view: SessionView::default(),
        effective_role: None,
        repo: None,
        work: None,
        plugins: PluginValue::none(),
        args: vec!["--model".into(), "native".into()],
        yolo: false,
        compact: None,
        cwd: root.into(),
        repo_root: None,
        env: Env::default(),
        paths,
    }
}

fn recording_launch(rig: &harness::Rig, tweak: impl FnOnce(&mut zygo_launch::LaunchOpts)) -> harness::Run {
    std::fs::copy(env!("CARGO_BIN_EXE_stub-agent"), rig.bin.join(format!("agy{}", std::env::consts::EXE_SUFFIX))).unwrap();
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), rig.zygo.clone());
    harness::launch(rig, adapter.as_ref(), "1.6.1", |opts| {
        tweak(opts);
    })
}

#[test]
fn agy_launch_recording_fresh_and_resume() {
    use zygo_launch::launcher::AgentSession;

    let rig = harness::rig();
    let fresh = recording_launch(&rig, |opts| opts.args = vec!["--model".into(), "native".into()]);
    assert_eq!(fresh.code, 0, "{}", fresh.stderr);
    assert!(fresh.outcome.spawned);
    assert_eq!(fresh.cap.argv[0], "--settings");
    assert_eq!(fresh.cap.argv[2], "--add-dir");
    assert_eq!(&fresh.cap.argv[4..], ["--model", "native"]);
    assert_eq!(fresh.cap.settings["statusLine"]["enabled"], true);
    assert!(!fresh.cap.settings.to_string().contains("token"));
    assert!(!fresh.cap.settings.to_string().contains("127.0.0.1"));
    #[cfg(unix)]
    assert_eq!(fresh.cap.settings_mode, Some(0o600));
    assert!(!fresh.cap.env.contains_key("ANTHROPIC_BASE_URL"));
    assert!(!fresh.cap.env.contains_key("ANTHROPIC_AUTH_TOKEN"));
    let first_settings = PathBuf::from(&fresh.cap.argv[1]);
    assert!(!fresh.cap.session.contains_key("agy-identity"));
    assert!(!fresh.cap.session.contains_key("token"));
    assert!(!fresh.cap.session.contains_key("url"));

    let id = "11111111-1111-4111-8111-111111111111";
    let resumed = recording_launch(&rig, |opts| {
        opts.agent_session = Some(AgentSession::Resume(id.into()));
        opts.args = vec!["--model".into(), "native".into()];
    });
    assert_eq!(resumed.code, 0, "{}", resumed.stderr);
    assert!(resumed.outcome.spawned);
    assert_eq!(resumed.cap.argv[0], "--settings");
    assert_eq!(resumed.cap.argv[2], "--add-dir");
    assert_eq!(&resumed.cap.argv[4..], ["--conversation", id, "--model", "native"]);
    let resumed_settings = PathBuf::from(&resumed.cap.argv[1]);
    assert_ne!(first_settings, resumed_settings);
    assert_eq!(resumed.cap.session.get("agy-identity").map(String::as_str), Some(id));
    assert_ne!(fresh.cap.settings["statusLine"]["command"], resumed.cap.settings["statusLine"]["command"]);
}

#[test]
fn agy_launch_recording_refuses_proxy_and_server() {
    for (server, expected) in
        [(false, "zygo: agy uses the proxy only with a profile; add --profile <name>"), (true, "zygo: --server conflicts with local-only transport")]
    {
        let rig = harness::rig();
        let run = recording_launch(&rig, |opts| {
            if server {
                opts.server = Some("http://127.0.0.1:1".into());
            } else {
                opts.transport = Some(Transport::Proxy);
            }
        });
        assert_eq!(run.code, 2, "{}", run.stderr);
        assert!(run.stderr.contains(expected), "expected {expected:?} in {:?}", run.stderr);
        assert!(!run.outcome.spawned);
        assert!(run.cap.argv.is_empty());
    }
}

#[test]
fn agy_launch_recording_simultaneous_sessions() {
    use std::time::Duration;

    let rigs = [harness::rig(), harness::rig()];
    let controls: Vec<_> = rigs.iter().map(|rig| rig.root.join("control")).collect();
    let threads: Vec<_> = rigs
        .into_iter()
        .zip(controls.iter().cloned())
        .map(|(rig, control)| {
            std::thread::spawn(move || {
                recording_launch(&rig, |opts| {
                    opts.env.0.push(("ZYGO_STUB_CONTROL".into(), control.into_os_string()));
                })
            })
        })
        .collect();
    let started: Vec<_> = controls.iter().map(|c| harness::stub_started(c, Duration::from_secs(3))).collect();
    for control in &controls {
        harness::stub_control(control, "exit 0").unwrap();
    }
    let runs: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert!(started.iter().all(Option::is_some), "both children must be running at once");
    for run in &runs {
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert!(run.outcome.spawned);
    }
    assert_ne!(runs[0].cap.argv[1], runs[1].cap.argv[1]);
    assert_ne!(runs[0].cap.env.get("ZYGO_SESSION"), runs[1].cap.env.get("ZYGO_SESSION"));
    assert_ne!(runs[0].cap.settings["statusLine"]["command"], runs[1].cap.settings["statusLine"]["command"]);
}

#[test]
fn agy_launch_builds_private_independent_settings() {
    let root = tempfile::tempdir().unwrap();
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::from("zygo"));
    let a = context(root.path(), "a");
    let b = context(root.path(), "b");
    let one = adapter.build(&a).unwrap();
    let two = adapter.build(&b).unwrap();
    assert_ne!(one.args[1], two.args[1]);
    assert_eq!(one.args[2], "--add-dir");
    assert_eq!(&one.args[4..], ["--model", "native"]);
    let content = std::fs::read(&one.args[1]).unwrap();
    let settings: serde_json::Value = serde_json::from_slice(&content).unwrap();
    assert_eq!(settings["statusLine"]["type"], "command");
    assert_eq!(settings["statusLine"]["enabled"], true);
    let command = settings["statusLine"]["command"].as_str().unwrap();
    assert!(command.contains(a.session_dir.root.to_str().unwrap()));
    let other: serde_json::Value = serde_json::from_slice(&std::fs::read(&two.args[1]).unwrap()).unwrap();
    assert_ne!(settings["statusLine"]["command"], other["statusLine"]["command"]);
    assert!(!String::from_utf8(content).unwrap().contains("token"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&one.args[1]).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[cfg(unix)]
#[test]
fn agy_launch_callback_runs_with_its_private_destination() {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use std::process::{Command, Stdio};

    let root = tempfile::tempdir().unwrap();
    let recorder = root.path().join("recorder");
    std::fs::write(&recorder, "#!/bin/sh\nprintf '%s\\n%s\\n' \"$ZYGO_SESSION_DIR\" \"$ZYGO_AGENT\"\ncat\n").unwrap();
    std::fs::set_permissions(&recorder, std::fs::Permissions::from_mode(0o700)).unwrap();
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), recorder);
    for name in ["a", "b"] {
        let ctx = context(root.path(), name);
        let child = adapter.build(&ctx).unwrap();
        let settings: serde_json::Value = serde_json::from_slice(&std::fs::read(&child.args[1]).unwrap()).unwrap();
        let command = settings["statusLine"]["command"].as_str().unwrap();
        let mut process = Command::new("sh").arg("-c").arg(command).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        process.stdin.take().unwrap().write_all(b"callback payload").unwrap();
        let output = process.wait_with_output().unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), format!("{}\nagy\ncallback payload", ctx.session_dir.root.display()));
    }
}

#[test]
fn agy_launch_identity_binds_once() {
    let root = tempfile::tempdir().unwrap();
    let sd = context(root.path(), "identity").session_dir;
    let a = "11111111-1111-4111-8111-111111111111";
    let b = "22222222-2222-4222-8222-222222222222";
    assert_eq!(sd.agy_identity(), None);
    assert!(!sd.bind_agy_identity("", "").unwrap());
    assert!(!sd.bind_agy_identity(a, b).unwrap());
    assert!(sd.bind_agy_identity(a, a).unwrap());
    assert!(sd.bind_agy_identity(a, a).unwrap());
    assert!(!sd.bind_agy_identity(b, b).unwrap());
    assert_eq!(sd.agy_identity().as_deref(), Some(a));
}

#[test]
fn agy_launch_identity_concurrent_binding() {
    let root = tempfile::tempdir().unwrap();
    let sd = context(root.path(), "race").session_dir;
    let ids = ["11111111-1111-4111-8111-111111111111", "22222222-2222-4222-8222-222222222222"];
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let threads: Vec<_> = ids
        .into_iter()
        .map(|id| {
            let sd = sd.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                sd.bind_agy_identity(id, id).unwrap()
            })
        })
        .collect();
    assert_eq!(threads.into_iter().map(|t| t.join().unwrap()).filter(|won| *won).count(), 1);
}

#[test]
fn agy_launch_rejects_inconsistent_proxy_state_and_allows_proxy_with_connection() {
    let root = tempfile::tempdir().unwrap();
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::from("zygo"));
    let mut ctx = context(root.path(), "a");
    ctx.transport = Transport::Proxy;
    assert!(adapter.refusal(&ctx).is_some());
    assert!(adapter.build(&ctx).is_err());
    assert!(!ctx.session_dir.settings_json().exists());

    ctx.transport = Transport::LocalOnly;
    ctx.proxy = Some(zygo_launch::adapter::ProxyConnection {
        url: "http://127.0.0.1:4321/".parse().unwrap(),
        token: "fake-token".into(),
        mode: zygo_proxy::session::LaunchMode::Key,
    });
    assert!(adapter.refusal(&ctx).is_some());
    assert!(adapter.build(&ctx).is_err());

    ctx.transport = Transport::Proxy;
    assert!(adapter.refusal(&ctx).is_none());
    let child = adapter.build(&ctx).unwrap();
    assert!(child.args.contains(&"--no-server".to_string()));
    assert!(child.env.iter().any(|(k, v)| k == "AGY_LLM_GATEWAY_URL" && v == "http://127.0.0.1:4321/genai"));
    assert!(child.env.iter().any(|(k, v)| k == "AGY_LLM_GATEWAY_API_KEY" && v == "fake-token"));
}

#[test]
fn agy_launch_merges_explicit_settings_and_replaces_status_line() {
    let root = tempfile::tempdir().unwrap();
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::from("zygo"));
    let settings = root.path().join("native.json");
    std::fs::write(&settings, r#"{"notifications":false,"statusLine":{"command":"foreign"}}"#).unwrap();
    let mut ctx = context(root.path(), "a");
    ctx.args = vec!["--settings".into(), settings.to_string_lossy().into_owned(), "--model".into(), "native".into()];
    let child = adapter.build(&ctx).unwrap();
    assert_eq!(child.args[2], "--add-dir");
    assert_eq!(&child.args[4..], ["--model", "native"]);
    let merged: serde_json::Value = serde_json::from_slice(&std::fs::read(&child.args[1]).unwrap()).unwrap();
    assert_eq!(merged["notifications"], false);
    assert_eq!(merged["statusLine"]["enabled"], true);
    assert!(merged["statusLine"]["command"].as_str().unwrap().contains("hook statusline"));
    assert_eq!(std::fs::read_to_string(settings).unwrap(), r#"{"notifications":false,"statusLine":{"command":"foreign"}}"#);
}

#[test]
fn agy_launch_registers_native_client() {
    assert!("agy".parse::<zygo_core::client::Agent>().is_ok());
}

#[test]
fn agy_launch_uses_native_resume_without_preassignment() {
    let agent = "agy".parse::<zygo_core::client::Agent>().unwrap();
    let adapter = zygo_launch::client::adapter_for(agent, std::path::PathBuf::from("zygo"));
    assert_eq!(adapter.program(), "agy");
    assert!(adapter.preassign_args("fresh").is_empty());
    assert_eq!(adapter.resume_args("native-id"), vec!["--conversation", "native-id"]);
    assert!(adapter.has_session_arg(&["--conversation".into(), "native-id".into()]));
}

#[test]
fn agy_launch_resolves_transport_before_server_contact() {
    use std::sync::Mutex;
    use zygo_launch::{LaunchOpts, Launcher};

    for (config, flag, pane, session, server, expected) in [
        ("", None, None, None, None, 13),
        ("[user]\ntransport = 'proxy'\n", None, None, None, None, 13),
        ("[user]\ntransport = 'proxy'\n", Some(Transport::LocalOnly), None, None, None, 13),
        ("", Some(Transport::Proxy), None, None, None, 2),
        ("", None, Some(Transport::Proxy), Some(Transport::LocalOnly), None, 13),
        ("", Some(Transport::LocalOnly), None, Some(Transport::Proxy), None, 2),
        ("", None, None, None, Some("http://127.0.0.1:1"), 2),
    ] {
        let root = tempfile::tempdir().unwrap();
        let ctx = context(root.path(), "setup");
        std::fs::write(&ctx.paths.config_file, config).unwrap();
        let mut opts = LaunchOpts::new(Env(vec![("PATH".into(), root.path().as_os_str().into())]), root.path().into(), ctx.paths.clone());
        let mut builtin = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
        builtin.remove("marketplace");
        opts.builtin = Some(builtin);
        opts.transport = flag;
        opts.pane_transport = pane;
        opts.transport_override = session;
        opts.server = server.map(str::to_owned);
        let stderr = Arc::new(Mutex::new(Vec::new()));
        opts.stderr = Some(stderr.clone());
        let agent = "agy".parse().unwrap();
        let outcome = Launcher::run(zygo_launch::client::adapter_for(agent, PathBuf::from("zygo")).as_ref(), opts);
        assert_eq!(outcome.code, expected, "{}", String::from_utf8_lossy(&stderr.lock().unwrap()));
        assert!(!outcome.spawned);
        assert_eq!(std::fs::read_dir(&ctx.paths.sessions_dir).unwrap().count(), 1);
    }
}

fn agy_style_fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("../../../fixtures/agy/style.json")).unwrap()
}

fn write_agy_style(dir: &zygo_core::session_dir::SessionDir, native_name: &str, body: &str) {
    zygo_launch::client::agy::write_session_style(dir, native_name, body).unwrap();
}

fn transcript_entry(source: &str, kind: &str, content: &str) -> String {
    serde_json::json!({"source": source, "type": kind, "status": "DONE", "content": content}).to_string()
}

fn pre_invocation_payload(conv: &str, root: &str, transcript: &std::path::Path) -> serde_json::Value {
    serde_json::json!({
        "hookEventName": "PreInvocation",
        "conversationId": conv,
        "rootConversationId": root,
        "transcriptPath": transcript.to_string_lossy(),
        "initialNumSteps": 1,
        "invocationNum": 0
    })
}

fn count_active_style_steps(transcript: &str, marker: &str) -> usize {
    let mut count = 0;
    for line in transcript.lines() {
        let Ok(entry) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        if entry["type"] == "CHECKPOINT" {
            count = 0;
        } else if entry["source"] == "SYSTEM_SDK"
            && entry["type"] == "SYSTEM_MESSAGE"
            && entry["content"].as_str().is_some_and(|c| c.contains(marker))
        {
            count += 1;
        }
    }
    count
}

#[test]
fn agy_style_hook_output_matches_verified_native_wire_format() {
    use zygo_core::hook::HookReply;

    let evidence = agy_style_fixture();
    assert_eq!(evidence["version"], "1.6.1");
    let expected = &evidence["wire_contract"]["accepted_output_shape"];
    assert_eq!(expected, &serde_json::json!({"injectSteps": [{"systemMessage": {"systemMessage": "<style-text>"}}]}));

    let spec = "agy".parse::<Agent>().unwrap().spec();
    let got = (spec.hook_output)(&HookReply::Context { event: "PreInvocation", text: "<style-text>" });
    assert_eq!(&got, expected);
}

#[test]
fn agy_style_startup_injects_once_and_preserves_instructions() {
    let evidence = agy_style_fixture();
    let obs = &evidence["observations"]["startup"];
    assert_eq!(obs["injected"], true);
    assert_eq!(obs["model_reported_active_markers"], 1);
    assert_eq!(obs["project_marker_visible"], true);
    assert_eq!(obs["coding_instructions_active"], true);

    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), "style-startup");
    write_agy_style(&ctx.session_dir, "zygo:concise", "STYLE_MK_A4_R1: concise bullet style");
    let tx = root.path().join("transcript.jsonl");
    std::fs::write(&tx, format!("{}\n", transcript_entry("USER_EXPLICIT", "USER_INPUT", "hello"))).unwrap();

    let conv = "11111111-1111-4111-8111-111111111111";
    let reply = zygo_launch::client::agy::pre_invocation_style_reply(&ctx.session_dir, &pre_invocation_payload(conv, conv, &tx))
        .expect("startup main invocation must inject selected style");
    let text = reply["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().expect("native injectSteps systemMessage shape");
    assert!(text.contains("STYLE_MK_A4_R1: concise bullet style"));
}

#[test]
fn agy_style_resume_skips_active_copy_without_duplicating() {
    let evidence = agy_style_fixture();
    let obs = &evidence["observations"]["resume"];
    assert_eq!(obs["injected"], false);
    assert_eq!(obs["model_reported_active_markers"], 1);
    assert_eq!(obs["transcript_system_sdk_total"], 1);
    assert_eq!(obs["project_marker_visible"], true);
    assert_eq!(obs["coding_instructions_active"], true);

    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), "style-resume");
    let body = "STYLE_MK_A4_R1: concise bullet style";
    write_agy_style(&ctx.session_dir, "zygo:concise", body);
    let tx = root.path().join("transcript.jsonl");
    let conv = "11111111-1111-4111-8111-111111111111";

    let first = zygo_launch::client::agy::pre_invocation_style_reply(&ctx.session_dir, &pre_invocation_payload(conv, conv, &tx))
        .expect("first invocation injects");
    let injected_text = first["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap();
    let transcript = format!(
        "{}\n{}\n",
        transcript_entry("USER_EXPLICIT", "USER_INPUT", "turn 1"),
        transcript_entry("SYSTEM_SDK", "SYSTEM_MESSAGE", injected_text)
    );
    std::fs::write(&tx, &transcript).unwrap();

    let resumed = zygo_launch::client::agy::pre_invocation_style_reply(&ctx.session_dir, &pre_invocation_payload(conv, conv, &tx));
    assert!(resumed.is_none(), "resume with active style must not inject a second copy");
    let marker = zygo_launch::client::agy::style_marker("zygo:concise", body);
    assert_eq!(count_active_style_steps(&transcript, &marker), 1);
}

#[test]
fn agy_style_compaction_checkpoint_restores_dropped_style() {
    let evidence = agy_style_fixture();
    assert_eq!(evidence["observations"]["compaction_without_restore"]["model_reported_active_system_messages"], 0);
    assert_eq!(evidence["observations"]["compaction_without_restore"]["transcript_system_sdk_after_checkpoint"], 0);
    assert_eq!(evidence["observations"]["compaction_with_restore"]["injected_after_checkpoint"], true);
    assert_eq!(evidence["observations"]["compaction_with_restore"]["model_reported_active_markers"], 1);
    assert_eq!(evidence["observations"]["post_compaction_next_turn"]["injected"], false);
    assert_eq!(evidence["observations"]["post_compaction_next_turn"]["model_reported_active_markers"], 1);

    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), "style-compact");
    let body = "STYLE_MK_A4_R1: concise bullet style";
    write_agy_style(&ctx.session_dir, "zygo:concise", body);
    let tx = root.path().join("transcript.jsonl");
    let conv = "11111111-1111-4111-8111-111111111111";

    let first = zygo_launch::client::agy::pre_invocation_style_reply(&ctx.session_dir, &pre_invocation_payload(conv, conv, &tx)).unwrap();
    let injected_text = first["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap();
    let marker = zygo_launch::client::agy::style_marker("zygo:concise", body);

    // Even when the marker appears inside CHECKPOINT historical summary text, it is not an active SYSTEM_SDK step.
    let after_compact = format!(
        "{}\n{}\n{}\n",
        transcript_entry("SYSTEM_SDK", "SYSTEM_MESSAGE", injected_text),
        transcript_entry("SYSTEM", "CHECKPOINT", &format!("# Resuming from a compaction\n{injected_text}")),
        transcript_entry("USER_EXPLICIT", "USER_INPUT", "continue after compact")
    );
    std::fs::write(&tx, &after_compact).unwrap();
    assert_eq!(count_active_style_steps(&after_compact, &marker), 0);

    let restored = zygo_launch::client::agy::pre_invocation_style_reply(&ctx.session_dir, &pre_invocation_payload(conv, conv, &tx))
        .expect("compaction checkpoint must restore dropped style");
    let restored_text = restored["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap();
    let after_restore = format!("{after_compact}{}\n", transcript_entry("SYSTEM_SDK", "SYSTEM_MESSAGE", restored_text));
    std::fs::write(&tx, &after_restore).unwrap();
    assert_eq!(count_active_style_steps(&after_restore, &marker), 1);

    let next_turn = zygo_launch::client::agy::pre_invocation_style_reply(&ctx.session_dir, &pre_invocation_payload(conv, conv, &tx));
    assert!(next_turn.is_none(), "post-compaction turn with restored copy must not duplicate");
}

#[test]
fn agy_style_duplicate_control_and_style_switch() {
    let evidence = agy_style_fixture();
    let dup = &evidence["observations"]["duplicate_control"];
    assert_eq!(dup["turn_1"]["model_reported_active_markers"], 1);
    assert_eq!(dup["turn_2"]["model_reported_active_markers"], 2);

    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), "style-switch");
    let tx = root.path().join("transcript.jsonl");
    let conv = "11111111-1111-4111-8111-111111111111";

    write_agy_style(&ctx.session_dir, "zygo:one", "style one body");
    let first = zygo_launch::client::agy::pre_invocation_style_reply(&ctx.session_dir, &pre_invocation_payload(conv, conv, &tx)).unwrap();
    let first_text = first["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap();
    std::fs::write(&tx, format!("{}\n", transcript_entry("SYSTEM_SDK", "SYSTEM_MESSAGE", first_text))).unwrap();

    // Non-SDK SYSTEM_MESSAGE or USER_INPUT containing the new marker must not suppress injection.
    write_agy_style(&ctx.session_dir, "zygo:two", "style two body");
    let second_marker = zygo_launch::client::agy::style_marker("zygo:two", "style two body");
    std::fs::write(
        &tx,
        format!(
            "{}\n{}\n{}\n",
            transcript_entry("SYSTEM_SDK", "SYSTEM_MESSAGE", first_text),
            transcript_entry("USER_EXPLICIT", "USER_INPUT", &second_marker),
            transcript_entry("SYSTEM", "SYSTEM_MESSAGE", &second_marker),
        ),
    )
    .unwrap();

    let switched = zygo_launch::client::agy::pre_invocation_style_reply(&ctx.session_dir, &pre_invocation_payload(conv, conv, &tx))
        .expect("switching style must inject the new style marker");
    assert!(switched["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap().contains(&second_marker));
}

#[test]
fn agy_style_none_emits_zero_markers_and_clears_stale_file() {
    let evidence = agy_style_fixture();
    let obs = &evidence["observations"]["none"];
    assert_eq!(obs["injected"], false);
    assert_eq!(obs["model_reported_active_markers"], 0);
    assert_eq!(obs["transcript_system_sdk_after_checkpoint"], 0);
    assert_eq!(obs["project_marker_visible"], true);
    assert_eq!(obs["coding_instructions_active"], true);

    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), "style-none");
    write_agy_style(&ctx.session_dir, "zygo:stale", "stale style");
    let style_file = ctx.session_dir.root.join("agy-style.json");
    assert!(style_file.exists());

    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::from("zygo"));
    let _child = adapter.build(&ctx).unwrap();
    assert!(!style_file.exists(), "none style build must remove any stale agy-style.json");

    let tx = root.path().join("transcript.jsonl");
    let conv = "11111111-1111-4111-8111-111111111111";
    assert!(zygo_launch::client::agy::pre_invocation_style_reply(&ctx.session_dir, &pre_invocation_payload(conv, conv, &tx)).is_none());
}

#[test]
fn agy_style_child_subagent_receives_zero_markers() {
    let evidence = agy_style_fixture();
    let obs = &evidence["observations"]["child_context"];
    assert_eq!(obs["child_is_main"], false);
    assert_eq!(obs["child_injected"], false);
    assert_eq!(obs["child_reported_markers"], 0);
    assert_eq!(obs["child_reported_token"], "NONE");
    assert_eq!(obs["child_project_marker_visible"], true);

    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), "style-child");
    write_agy_style(&ctx.session_dir, "zygo:concise", "STYLE_MK_A4_R1: concise bullet style");
    let tx = root.path().join("child-transcript.jsonl");
    let parent = "11111111-1111-4111-8111-111111111111";
    let child = "22222222-2222-4222-8222-222222222222";
    assert!(
        zygo_launch::client::agy::pre_invocation_style_reply(&ctx.session_dir, &pre_invocation_payload(child, parent, &tx)).is_none(),
        "child subagent must receive zero style markers"
    );
    assert!(
        zygo_launch::client::agy::pre_invocation_style_reply(&ctx.session_dir, &pre_invocation_payload("", parent, &tx)).is_none(),
        "empty conversationId must receive zero style markers"
    );
    assert!(
        zygo_launch::client::agy::pre_invocation_style_reply(&ctx.session_dir, &pre_invocation_payload(parent, "", &tx)).is_none(),
        "empty rootConversationId must receive zero style markers"
    );
}

#[test]
fn agy_style_delivery_resolves_approved_style_and_diagnostics() {
    use zygo_launch::adapter::PluginRequest;
    use zygo_plugins::select::{Selection, StyleRequest};

    let root = tempfile::tempdir().unwrap();
    let ctx = context(root.path(), "style-deliver");
    let adapter = zygo_launch::client::adapter_for("agy".parse().unwrap(), PathBuf::from("zygo"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);

    let off = adapter.deliver_plugins(&PluginRequest {
        paths: &ctx.paths,
        session_dir: &ctx.session_dir,
        selection: &Selection { output_style: StyleRequest::Off, ..Selection::default() },
        search: None,
        deadline,
        work_size: None,
    });
    assert!(off.value.get::<zygo_plugins::snapshot::Delivered>().is_some_and(|d| d.plugins.is_empty()));
    assert!(off.value.resolved_style().is_none());
    assert!(off.lines.is_empty());
    assert!(!off.navigation);
    assert!(off.navigation_plugin.is_none());

    let missing = adapter.deliver_plugins(&PluginRequest {
        paths: &ctx.paths,
        session_dir: &ctx.session_dir,
        selection: &Selection {
            output_style: StyleRequest::Named { text: "zygo:missing-style".into(), key: "output_style".into() },
            ..Selection::default()
        },
        search: None,
        deadline,
        work_size: None,
    });
    assert!(missing.value.get::<zygo_plugins::snapshot::Delivered>().is_some_and(|d| d.plugins.is_empty()));
    assert!(missing.value.resolved_style().is_none());
    assert!(!missing.navigation);
    assert!(missing.navigation_plugin.is_none());
    assert_eq!(missing.lines.len(), 1);
    assert!(missing.lines[0].contains("not delivered"), "{:?}", missing.lines);
}

#[test]
fn agy_launch_default_profile_starts_native_with_no_profile_line() {
    for (config, flag) in [
        ("[user]\ndefault_profile = \"work\"\n[profile.work]\nprompt = \"w\"\n", None),
        ("[user]\ndefault_profile = \"work\"\n[profile.work]\ntransport = \"proxy\"\n", None),
        ("[user]\ndefault_profile = \"work\"\n[profile.work]\ntransport = \"proxy\"\n", Some("none")),
    ] {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, config).unwrap();
        let run = recording_launch(&rig, |opts| {
            opts.profile = flag.map(str::to_owned);
        });
        assert_eq!(run.code, 0, "config={config:?} flag={flag:?} stderr={}", run.stderr);
        assert!(run.outcome.spawned, "config={config:?} flag={flag:?}");
        assert!(!run.stderr.to_ascii_lowercase().contains("profile"), "unexpected profile line: {}", run.stderr);
        assert!(!run.cap.env.contains_key("ZYGO_URL"));
        assert!(!run.cap.env.contains_key("ANTHROPIC_BASE_URL"));
        assert!(!run.cap.env.keys().any(|k| k.starts_with("AGY_LLM_GATEWAY_")));
    }
}

#[test]
fn agy_launch_removes_inherited_zygo_gateway_family_and_logs_names() {
    for headers in [r#"{"X-Zygo-Session":"01OLD","X-Other":"v"}"#, "X-Other: v\nx-zygo-session: 01OLD"] {
        let rig = harness::rig();
        let run = recording_launch(&rig, |opts| {
            opts.env.0.extend([
                ("AGY_OTHER".into(), "keep".into()),
                ("AGY_LLM_GATEWAY_URL".into(), "http://127.0.0.1:9999/genai".into()),
                ("AGY_LLM_GATEWAY_API_KEY".into(), "old-token".into()),
                ("AGY_LLM_GATEWAY_HEADERS".into(), headers.into()),
                ("AGY_LLM_GATEWAY_MODELS".into(), "lead".into()),
                ("AGY_LLM_GATEWAY_TIER_FLASH".into(), "code".into()),
            ]);
        });
        assert_eq!(run.code, 0, "headers={headers:?} stderr={}", run.stderr);
        assert!(run.outcome.spawned);
        assert_eq!(run.cap.env.get("AGY_OTHER").map(String::as_str), Some("keep"));
        assert!(
            !run.cap.env.keys().any(|k| k.starts_with("AGY_LLM_GATEWAY_")),
            "headers={headers:?} kept gateway vars: {:?}",
            run.cap.env.keys().filter(|k| k.starts_with("AGY_LLM_GATEWAY_")).collect::<Vec<_>>()
        );
        let removed_line = run
            .cap
            .session
            .get("session.log")
            .and_then(|log| log.lines().find(|l| l.starts_with("env: removed ")))
            .expect("session.log must record removed env names");
        for name in
            ["AGY_LLM_GATEWAY_API_KEY", "AGY_LLM_GATEWAY_HEADERS", "AGY_LLM_GATEWAY_MODELS", "AGY_LLM_GATEWAY_TIER_FLASH", "AGY_LLM_GATEWAY_URL"]
        {
            assert!(removed_line.contains(name), "missing {name} in {removed_line:?}");
        }
    }
}

#[test]
fn agy_launch_keeps_inherited_foreign_gateway_family() {
    let rig = harness::rig();
    let run = recording_launch(&rig, |opts| {
        opts.env.0.extend([
            ("AGY_LLM_GATEWAY_URL".into(), "https://gateway.example.invalid".into()),
            ("AGY_LLM_GATEWAY_API_KEY".into(), "user-key".into()),
            ("AGY_LLM_GATEWAY_HEADERS".into(), r#"{"X-Corp-Tenant":"acme"}"#.into()),
        ]);
    });
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.outcome.spawned);
    assert_eq!(run.cap.env.get("AGY_LLM_GATEWAY_URL").map(String::as_str), Some("https://gateway.example.invalid"));
    assert_eq!(run.cap.env.get("AGY_LLM_GATEWAY_API_KEY").map(String::as_str), Some("user-key"));
    assert_eq!(run.cap.env.get("AGY_LLM_GATEWAY_HEADERS").map(String::as_str), Some(r#"{"X-Corp-Tenant":"acme"}"#));
    assert!(!run.cap.session.get("session.log").is_some_and(|log| log.contains("AGY_LLM_GATEWAY_")));
}

fn proxy_config(extra: &str) -> String {
    format!(
        r#"[provider.mock]
kind = "api-key"
base_url = "https://mock.invalid"
dialects = ["anthropic"]
key = "env:MOCK_TEST_KEY"

[provider.missing-key]
kind = "api-key"
base_url = "https://mock.invalid"
dialects = ["anthropic"]
key = "env:MISSING_TEST_KEY"

[provider.claude-sub]
kind = "claude"
base_url = "https://api.anthropic.com"
dialects = ["anthropic"]

[[model]]
id = "mock-lead"
[[model.route]]
provider = "mock"
upstream_model = "up-lead"

[[model]]
id = "mock-read"
[[model.route]]
provider = "mock"
upstream_model = "up-read"

[[model]]
id = "mock-code"
[[model.route]]
provider = "mock"
upstream_model = "up-code"

[[model]]
id = "mock-missing"
[[model.route]]
provider = "missing-key"
upstream_model = "up-missing"

[[model]]
id = "claude-only"
[[model.route]]
provider = "claude-sub"
upstream_model = "up-claude"

{extra}
"#
    )
}

fn assert_no_deprecated_lines(stderr: &str) {
    for old in ["profile validation unavailable", "requires local-only transport", "local-only transport only"] {
        assert!(!stderr.contains(old), "found deprecated phrase {old:?} in {stderr:?}");
    }
}

#[test]
fn agy_proxy_mode_env_args_and_start_message() {
    let config = proxy_config(
        r#"[profile.work]
overrides = { lead = "mock-lead", read = "mock-read", code = "mock-missing" }"#,
    );
    let rig = harness::rig();
    std::fs::write(&rig.paths.config_file, &config).unwrap();
    let run = recording_launch(&rig, |opts| {
        opts.profile = Some("work".into());
        opts.env.0.extend([
            ("MOCK_TEST_KEY".into(), "sk-made-up-test-key".into()),
            ("AGY_LLM_GATEWAY_MODELS".into(), "gemini-2.5-pro".into()),
            ("AGY_LLM_GATEWAY_WIRE_PROTOCOL".into(), "openai".into()),
            ("AGY_LLM_GATEWAY_EXTRA_MODELS".into(), "extra".into()),
            ("AGY_LLM_GATEWAY_CA_CERT".into(), "/tmp/ca.pem".into()),
            ("AGY_LLM_GATEWAY_CLIENT_CERT".into(), "/tmp/c.pem".into()),
            ("AGY_LLM_GATEWAY_CLIENT_KEY".into(), "/tmp/k.pem".into()),
            ("AGY_LLM_GATEWAY_PROXY_URL".into(), "http://old.invalid".into()),
            ("GEMINI_API_KEY".into(), "fake-gemini".into()),
            ("GOOGLE_API_KEY".into(), "fake-google".into()),
            ("GOOGLE_GEMINI_BASE_URL".into(), "http://gemini.invalid".into()),
            ("AGY_ADC_AUTH".into(), "1".into()),
            ("HTTPS_PROXY".into(), "http://user-proxy.invalid:3128".into()),
            ("HTTP_PROXY".into(), "http://user-proxy.invalid:3128".into()),
            ("ALL_PROXY".into(), "socks5://user-proxy.invalid:1080".into()),
        ]);
    });
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.outcome.spawned);
    assert_no_deprecated_lines(&run.stderr);
    assert!(run.stderr.contains("zygo: agy uses profile work through the zygo proxy"), "{}", run.stderr);
    assert!(run.cap.argv.contains(&"--no-server".to_string()), "{:?}", run.cap.argv);
    let model_pos = run.cap.argv.iter().position(|a| a == "--model").expect("missing --model");
    assert_eq!(run.cap.argv.get(model_pos + 1).map(String::as_str), Some("lead"));

    let url = run.cap.env.get("AGY_LLM_GATEWAY_URL").expect("AGY_LLM_GATEWAY_URL");
    assert!(url.starts_with("http://127.0.0.1:") && url.ends_with("/genai"), "{url}");
    let key = run.cap.env.get("AGY_LLM_GATEWAY_API_KEY").expect("AGY_LLM_GATEWAY_API_KEY");
    assert!(!key.is_empty());
    assert_eq!(run.cap.session.get("token").map(String::as_str), Some(key.as_str()));
    let headers: serde_json::Value = serde_json::from_str(run.cap.env.get("AGY_LLM_GATEWAY_HEADERS").expect("HEADERS")).unwrap();
    assert_eq!(headers["X-Zygo-Session"].as_str(), run.cap.env.get("ZYGO_SESSION").map(String::as_str));
    assert_eq!(headers["X-Zygo-Agent-Version"], "1.6.1");

    assert_eq!(run.cap.env.get("AGY_LLM_GATEWAY_TIER_FLASH_LITE").map(String::as_str), Some("read"));
    assert_eq!(run.cap.env.get("AGY_LLM_GATEWAY_TIER_FLASH").map(String::as_str), Some("lead"), "unusable code tier falls back to main role");
    assert_eq!(run.cap.env.get("AGY_LLM_GATEWAY_TIER_PRO").map(String::as_str), Some("lead"));

    for forbidden in [
        "AGY_LLM_GATEWAY_MODELS",
        "AGY_LLM_GATEWAY_WIRE_PROTOCOL",
        "AGY_LLM_GATEWAY_EXTRA_MODELS",
        "AGY_LLM_GATEWAY_CA_CERT",
        "AGY_LLM_GATEWAY_CLIENT_CERT",
        "AGY_LLM_GATEWAY_CLIENT_KEY",
        "AGY_LLM_GATEWAY_PROXY_URL",
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
        "GOOGLE_GEMINI_BASE_URL",
        "AGY_ADC_AUTH",
    ] {
        assert!(!run.cap.env.contains_key(forbidden), "{forbidden} leaked into child env");
    }
    assert_eq!(run.cap.env.get("HTTPS_PROXY").map(String::as_str), Some("http://user-proxy.invalid:3128"));
    assert_eq!(run.cap.env.get("HTTP_PROXY").map(String::as_str), Some("http://user-proxy.invalid:3128"));
    assert_eq!(run.cap.env.get("ALL_PROXY").map(String::as_str), Some("socks5://user-proxy.invalid:1080"));

    // Explicit --model is kept and not duplicated.
    let rig2 = harness::rig();
    std::fs::write(&rig2.paths.config_file, &config).unwrap();
    let run2 = recording_launch(&rig2, |opts| {
        opts.profile = Some("work".into());
        opts.args = vec!["--model".into(), "read".into()];
        opts.env.0.push(("MOCK_TEST_KEY".into(), "sk-made-up-test-key".into()));
    });
    assert_eq!(run2.code, 0, "{}", run2.stderr);
    assert_eq!(run2.cap.argv.iter().filter(|a| a.as_str() == "--model").count(), 1, "{:?}", run2.cap.argv);
    let pos2 = run2.cap.argv.iter().position(|a| a == "--model").unwrap();
    assert_eq!(run2.cap.argv.get(pos2 + 1).map(String::as_str), Some("read"));
}

#[test]
fn agy_proxy_mode_proof_passes_and_fails() {
    let config = proxy_config(
        r#"[profile.work]
overrides = { lead = "mock-lead", read = "mock-read", code = "mock-code" }"#,
    );
    let proof_failed =
        "zygo: agy did not use the zygo gateway; agy was not started. Look for a gateway in admin_settings.json and in ~/.gemini/config/config.json";

    // Skip reading model list -> proof fails, exit 1, agy not started.
    let rig = harness::rig();
    std::fs::write(&rig.paths.config_file, &config).unwrap();
    let run = recording_launch(&rig, |opts| {
        opts.profile = Some("work".into());
        opts.env.0.extend([("MOCK_TEST_KEY".into(), "sk-made-up".into()), ("ZYGO_STUB_SKIP_MODELS_READ".into(), "1".into())]);
    });
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(!run.outcome.spawned);
    assert!(run.cap.argv.is_empty());
    assert!(run.stderr.contains(proof_failed), "{}", run.stderr);
    assert!(!run.stderr.contains("through the zygo proxy"), "{}", run.stderr);

    // Wrong User-Agent (no auth_method=gateway) -> proof fails.
    let rig = harness::rig();
    std::fs::write(&rig.paths.config_file, &config).unwrap();
    let run = recording_launch(&rig, |opts| {
        opts.profile = Some("work".into());
        opts.env.0.extend([("MOCK_TEST_KEY".into(), "sk-made-up".into()), ("ZYGO_STUB_MODELS_USER_AGENT".into(), "curl/8.0".into())]);
    });
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(!run.outcome.spawned);
    assert!(run.stderr.contains(proof_failed), "{}", run.stderr);

    // Non-zero exit code of `agy models` is ignored when gateway read succeeded.
    let rig = harness::rig();
    std::fs::write(&rig.paths.config_file, &config).unwrap();
    let run = recording_launch(&rig, |opts| {
        opts.profile = Some("work".into());
        opts.env.0.extend([("MOCK_TEST_KEY".into(), "sk-made-up".into()), ("ZYGO_STUB_MODELS_EXIT".into(), "3".into())]);
    });
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.outcome.spawned);
}

#[test]
fn agy_proxy_mode_refuses_when_shared_server_running() {
    let config = proxy_config(
        r#"[profile.work]
overrides = { lead = "mock-lead", read = "mock-read", code = "mock-code" }"#,
    );
    let rig = harness::rig();
    std::fs::write(&rig.paths.config_file, &config).unwrap();
    let run = recording_launch(&rig, |opts| {
        opts.profile = Some("work".into());
        opts.env.0.extend([("MOCK_TEST_KEY".into(), "sk-made-up".into()), ("ZYGO_STUB_SERVER_STATUS".into(), "Status: running\n".into())]);
    });
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(!run.outcome.spawned);
    assert!(run.cap.argv.is_empty());
    assert!(run.stderr.contains("shared agy server is running"), "{}", run.stderr);

    let rig = harness::rig();
    std::fs::write(&rig.paths.config_file, &config).unwrap();
    let run = recording_launch(&rig, |opts| {
        opts.profile = Some("work".into());
        opts.env.0.extend([("MOCK_TEST_KEY".into(), "sk-made-up".into()), ("ZYGO_STUB_SERVER_STATUS".into(), "Status: inactive\n".into())]);
    });
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.outcome.spawned);
}

#[test]
fn agy_proxy_mode_stop_lines_and_no_fallback() {
    let base = proxy_config(
        r#"[profile.work]
overrides = { lead = "mock-lead", read = "mock-read", code = "mock-code" }
[profile.bad]
overrides = { nope = "mock-lead" }
[profile.pinned]
overrides = { lead = "claude-only@claude-sub" }
[profile.unusable]
overrides = { lead = "claude-only" }
[profile.no-key]
overrides = { lead = "mock-missing" }"#,
    );
    let with_server = format!("{base}\n[server]\nurl = \"https://team.example.invalid\"\n");
    let cases: &[(&str, &str, Option<&str>, Option<Transport>, Option<&str>, Vec<&str>, &str)] = &[
        (
            &base,
            "proxy flag without profile",
            None,
            Some(Transport::Proxy),
            None,
            vec![],
            "zygo: agy uses the proxy only with a profile; add --profile <name>",
        ),
        (&base, "missing profile", Some("missing"), None, None, vec![], "zygo: profile missing: not found; agy was not started"),
        (&base, "invalid profile", Some("bad"), None, None, vec![], "zygo: profile bad:"),
        (&base, "pinned to claude provider", Some("pinned"), None, None, vec![], "lead is pinned to claude-sub, which needs Claude Code"),
        (
            &base,
            "main role unpinned claude only",
            Some("unusable"),
            None,
            None,
            vec![],
            "zygo: profile unusable gives agy no usable provider for lead; agy was not started",
        ),
        (
            &base,
            "main role missing key",
            Some("no-key"),
            None,
            None,
            vec![],
            "zygo: profile no-key gives agy no usable provider for lead; agy was not started",
        ),
        (
            &base,
            "--server flag with profile",
            Some("work"),
            None,
            Some("https://team.example.invalid"),
            vec![],
            "zygo: agy with a profile uses the local proxy only; remove --server",
        ),
        (
            &with_server,
            "[server] url with profile",
            Some("work"),
            None,
            None,
            vec![],
            "zygo: agy with a profile uses the local proxy only; remove --server",
        ),
        (
            &base,
            "agy --server arg",
            Some("work"),
            None,
            None,
            vec!["--server", "http://127.0.0.1:9999"],
            "zygo: agy --server is not available with a profile",
        ),
        (
            &base,
            "agy --server= arg",
            Some("work"),
            None,
            None,
            vec!["--server=http://127.0.0.1:9999"],
            "zygo: agy --server is not available with a profile",
        ),
    ];
    for (config, label, profile, flag, server, args, expected) in cases {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, config).unwrap();
        let run = recording_launch(&rig, |opts| {
            opts.profile = profile.map(str::to_owned);
            opts.transport = *flag;
            opts.server = server.map(str::to_owned);
            opts.args = args.iter().map(|s| (*s).to_string()).collect();
            opts.env.0.push(("MOCK_TEST_KEY".into(), "sk-made-up".into()));
        });
        assert_eq!(run.code, 2, "{label}: {}", run.stderr);
        assert!(!run.outcome.spawned, "{label}");
        assert!(run.cap.argv.is_empty(), "{label}");
        assert!(run.stderr.contains(expected), "{label}: expected {expected:?} in {:?}", run.stderr);
        assert_no_deprecated_lines(&run.stderr);
        assert!(!run.stderr.contains("launching without"), "{label}: {}", run.stderr);
    }

    // Unrecorded resume arguments in proxy mode stop with exit 2 (AP§9.2).
    for args in [
        vec!["--conversation", "11111111-1111-4111-8111-111111111111"],
        vec!["--conversation=11111111-1111-4111-8111-111111111111"],
        vec!["-r", "11111111-1111-4111-8111-111111111111"],
        vec!["--resume", "11111111-1111-4111-8111-111111111111"],
        vec!["--continue"],
        vec!["-c"],
    ] {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, &base).unwrap();
        let run = recording_launch(&rig, |opts| {
            opts.profile = Some("work".into());
            opts.args = args.iter().map(|s| (*s).to_string()).collect();
            opts.env.0.push(("MOCK_TEST_KEY".into(), "sk-made-up".into()));
        });
        assert_eq!(run.code, 2, "args={args:?}: {}", run.stderr);
        assert!(!run.outcome.spawned, "args={args:?}");
        assert!(run.cap.argv.is_empty(), "args={args:?}");
    }
}

#[test]
fn agy_resume_enforces_every_ap9_2_row_at_launch() {
    use zygo_core::resume_transport::{normalize_store_path, Key, ResumeTransportStore};

    let config = proxy_config(
        r#"[profile.work]
overrides = { lead = "mock-lead", read = "mock-read", code = "mock-code" }
[profile.other]
overrides = { lead = "mock-lead", read = "mock-read", code = "mock-code" }"#,
    );
    let proxy_id = "11111111-1111-4111-8111-111111111111";
    let native_id = "22222222-2222-4222-8222-222222222222";
    let style_id = "33333333-3333-4333-8333-333333333333";

    let seed_proxy = |rig: &harness::Rig, id: &str, profile: Option<&str>| {
        let store = ResumeTransportStore::at(&rig.paths);
        let hist = normalize_store_path(rig.user.join(".gemini/antigravity-cli")).unwrap();
        let key = Key::new("agy", &hist, id).unwrap();
        if let Some(p) = profile {
            store.record_proxy_mode(&key, Some(p.into())).unwrap();
        } else {
            let legacy = serde_json::json!([{"key": {"client": "agy", "store": hist, "id": id}, "transport": "proxy", "generation": 1}]);
            std::fs::create_dir_all(rig.paths.state_dir().join("resume-transport")).unwrap();
            std::fs::write(rig.paths.state_dir().join("resume-transport/store.json"), serde_json::to_vec(&legacy).unwrap()).unwrap();
        }
    };

    // Row 1: Proxy mode, --conversation/-r/--resume <id>, entry proxy -> starts (another profile permitted).
    for (profile, args) in [
        ("work", vec!["--conversation", proxy_id]),
        ("other", vec!["--conversation", proxy_id]),
        ("other", vec!["-r", proxy_id]),
        ("other", vec!["--resume", proxy_id]),
        ("other", vec!["--resume=11111111-1111-4111-8111-111111111111"]),
    ] {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, &config).unwrap();
        seed_proxy(&rig, proxy_id, Some("work"));
        let run = recording_launch(&rig, |opts| {
            opts.profile = Some(profile.into());
            opts.args = args.iter().map(|s| (*s).to_string()).collect();
            opts.env.0.push(("MOCK_TEST_KEY".into(), "sk-made-up".into()));
        });
        assert_eq!(run.code, 0, "profile={profile} args={args:?}: {}", run.stderr);
        assert!(run.outcome.spawned, "profile={profile} args={args:?}");
        // Mode record must survive resuming without hooks running.
        let store = ResumeTransportStore::at(&rig.paths);
        let hist = normalize_store_path(rig.user.join(".gemini/antigravity-cli")).unwrap();
        let key = Key::new("agy", &hist, proxy_id).unwrap();
        assert_eq!(store.get(&key).unwrap(), Some(Transport::Proxy));
        assert_eq!(store.get_profile(&key).unwrap().as_deref(), Some("work"));
    }

    // Row 2: Proxy mode, --conversation/-r/--resume <id>, no entry -> exit 2 with exact AP§10 line.
    let expected_native_in_proxy =
        format!("zygo: conversation {native_id} was made without a profile; resume it without --profile, or start a new conversation");
    for args in [
        vec!["--conversation", native_id],
        vec!["--conversation=22222222-2222-4222-8222-222222222222"],
        vec!["-r", native_id],
        vec!["--resume", native_id],
    ] {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, &config).unwrap();
        let run = recording_launch(&rig, |opts| {
            opts.profile = Some("work".into());
            opts.args = args.iter().map(|s| (*s).to_string()).collect();
            opts.env.0.push(("MOCK_TEST_KEY".into(), "sk-made-up".into()));
        });
        assert_eq!(run.code, 2, "args={args:?}: {}", run.stderr);
        assert!(!run.outcome.spawned);
        assert!(run.stderr.contains(&expected_native_in_proxy), "got: {}", run.stderr);
    }

    // Row 3: Native mode, --conversation/-r/--resume <id>, entry proxy -> exit 2 naming the profile.
    let expected_proxy_in_native = format!("zygo: conversation {proxy_id} was made with profile work; add --profile work");
    for args in [vec!["--conversation", proxy_id], vec!["-r", proxy_id], vec!["--resume", proxy_id]] {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, &config).unwrap();
        seed_proxy(&rig, proxy_id, Some("work"));
        let run = recording_launch(&rig, |opts| {
            opts.args = args.iter().map(|s| (*s).to_string()).collect();
        });
        assert_eq!(run.code, 2, "args={args:?}: {}", run.stderr);
        assert!(!run.outcome.spawned);
        assert!(run.stderr.contains(&expected_proxy_in_native), "got: {}", run.stderr);
    }

    // Row 3 (legacy entry without profile name): fails gracefully with exit 2.
    {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, &config).unwrap();
        seed_proxy(&rig, proxy_id, None);
        let run = recording_launch(&rig, |opts| {
            opts.args = vec!["--conversation".into(), proxy_id.into()];
        });
        assert_eq!(run.code, 2, "{}", run.stderr);
        assert!(!run.outcome.spawned);
        assert!(run.stderr.contains(&format!("zygo: conversation {proxy_id} was made with a profile; add --profile <name>")), "{}", run.stderr);
    }

    // Row 4: Native mode, --conversation <id>, no entry -> starts as today.
    {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, &config).unwrap();
        seed_proxy(&rig, proxy_id, Some("work"));
        let run = recording_launch(&rig, |opts| {
            opts.args = vec!["--conversation".into(), native_id.into()];
        });
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert!(run.outcome.spawned);
    }

    // Row 5: Proxy mode, --continue / -c -> exit 2 naming --conversation <id>.
    for arg in ["--continue", "-c"] {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, &config).unwrap();
        let run = recording_launch(&rig, |opts| {
            opts.profile = Some("work".into());
            opts.args = vec![arg.into()];
            opts.env.0.push(("MOCK_TEST_KEY".into(), "sk-made-up".into()));
        });
        assert_eq!(run.code, 2, "arg={arg}: {}", run.stderr);
        assert!(!run.outcome.spawned);
        assert!(run.stderr.contains("zygo: name the conversation: --conversation <id>"), "{}", run.stderr);
    }

    // Row 6: Native mode, --continue / -c, folder has a proxy entry -> exit 2 naming --conversation <id>.
    for arg in ["--continue", "-c"] {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, &config).unwrap();
        seed_proxy(&rig, proxy_id, Some("work"));
        let run = recording_launch(&rig, |opts| {
            opts.args = vec![arg.into()];
        });
        assert_eq!(run.code, 2, "arg={arg}: {}", run.stderr);
        assert!(!run.outcome.spawned);
        assert!(run.stderr.contains("zygo: name the conversation: --conversation <id>"), "{}", run.stderr);
    }

    // Row 7: Native mode, --continue / -c, folder has no proxy entry (even with style-only entry) -> starts.
    for arg in ["--continue", "-c"] {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, &config).unwrap();
        let store = ResumeTransportStore::at(&rig.paths);
        let hist = normalize_store_path(rig.home.join(".gemini/antigravity-cli")).unwrap();
        let key = Key::new("agy", &hist, style_id).unwrap();
        let g = store.reserve_generation().unwrap();
        store.save_choices_preserving_transport(&key, Some("none".into()), Default::default(), None, g).unwrap();
        let run = recording_launch(&rig, |opts| {
            opts.args = vec![arg.into()];
        });
        assert_eq!(run.code, 0, "arg={arg}: {}", run.stderr);
        assert!(run.outcome.spawned);
    }
}

#[test]
fn agy_launch_profile_local_only_and_precedence_layers() {
    let config = proxy_config(
        r#"[user]
transport = "proxy"
default_profile = "work"
[server]
url = "https://team.example.invalid"
[profile.work]
overrides = { lead = "mock-lead", read = "mock-read", code = "mock-code" }
[profile.native]
transport = "local-only"
prompt = "stay native""#,
    );
    // Plain launch: user.transport, user.default_profile, and [server] url do not affect native agy.
    let rig = harness::rig();
    std::fs::write(&rig.paths.config_file, &config).unwrap();
    let run = recording_launch(&rig, |_| {});
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.outcome.spawned);
    assert!(!run.cap.env.contains_key("AGY_LLM_GATEWAY_URL"));
    assert!(!run.stderr.to_ascii_lowercase().contains("profile"), "{}", run.stderr);

    // Explicit profile with transport = "local-only" stays native (no proxy, no gateway env).
    let rig = harness::rig();
    std::fs::write(&rig.paths.config_file, &config).unwrap();
    let run = recording_launch(&rig, |opts| {
        opts.profile = Some("native".into());
    });
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.outcome.spawned);
    assert!(!run.cap.env.contains_key("AGY_LLM_GATEWAY_URL"));
    assert!(!run.cap.argv.contains(&"--no-server".to_string()));
    assert!(!run.stderr.contains("through the zygo proxy"), "{}", run.stderr);

    // Pane transport = "local-only" overrides explicit profile default proxy.
    let rig = harness::rig();
    std::fs::write(&rig.paths.config_file, &config).unwrap();
    let run = recording_launch(&rig, |opts| {
        opts.profile = Some("work".into());
        opts.pane_transport = Some(Transport::LocalOnly);
        opts.env.0.push(("MOCK_TEST_KEY".into(), "sk-made-up".into()));
    });
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.outcome.spawned);
    assert!(!run.cap.env.contains_key("AGY_LLM_GATEWAY_URL"));

    // Flag transport = "local-only" overrides pane proxy.
    let rig = harness::rig();
    std::fs::write(&rig.paths.config_file, &config).unwrap();
    let run = recording_launch(&rig, |opts| {
        opts.profile = Some("work".into());
        opts.pane_transport = Some(Transport::Proxy);
        opts.transport = Some(Transport::LocalOnly);
        opts.env.0.push(("MOCK_TEST_KEY".into(), "sk-made-up".into()));
    });
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.outcome.spawned);
    assert!(!run.cap.env.contains_key("AGY_LLM_GATEWAY_URL"));

    // Pane transport = "proxy" without explicit profile stops exit 2.
    let rig = harness::rig();
    std::fs::write(&rig.paths.config_file, &config).unwrap();
    let run = recording_launch(&rig, |opts| {
        opts.pane_transport = Some(Transport::Proxy);
    });
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert!(run.stderr.contains("zygo: agy uses the proxy only with a profile; add --profile <name>"), "{}", run.stderr);

    // Tier flash falls back when disabled.
    let disabled_cfg = proxy_config(
        r#"[profile.work]
disabled = ["code", "read"]
overrides = { lead = "mock-lead" }"#,
    );
    let rig = harness::rig();
    std::fs::write(&rig.paths.config_file, &disabled_cfg).unwrap();
    let run = recording_launch(&rig, |opts| {
        opts.profile = Some("work".into());
        opts.env.0.push(("MOCK_TEST_KEY".into(), "sk-made-up".into()));
    });
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.cap.env.get("AGY_LLM_GATEWAY_TIER_FLASH_LITE").map(String::as_str), Some("lead"));
    assert_eq!(run.cap.env.get("AGY_LLM_GATEWAY_TIER_FLASH").map(String::as_str), Some("lead"));
    assert_eq!(run.cap.env.get("AGY_LLM_GATEWAY_TIER_PRO").map(String::as_str), Some("lead"));
}

#[test]
fn agy_resume_last_wins_attached_short_and_value_flag_skipping() {
    use zygo_core::resume_transport::{normalize_store_path, Key, ResumeTransportStore};

    let config = proxy_config(
        r#"[profile.work]
overrides = { lead = "mock-lead", read = "mock-read", code = "mock-code" }"#,
    );
    let proxy_id = "11111111-1111-4111-8111-111111111111";
    let native_id = "22222222-2222-4222-8222-222222222222";

    let seed_proxy = |rig: &harness::Rig, id: &str| {
        let store = ResumeTransportStore::at(&rig.paths);
        let hist = normalize_store_path(rig.user.join(".gemini/antigravity-cli")).unwrap();
        let key = Key::new("agy", &hist, id).unwrap();
        store.record_proxy_mode(&key, Some("work".into())).unwrap();
    };

    // Last resume flag wins: proxy_id followed by native_id is refused in proxy mode.
    for args in [
        vec!["--conversation", proxy_id, "--conversation", native_id],
        vec!["--conversation", proxy_id, "-r22222222-2222-4222-8222-222222222222"],
        vec!["--conversation", proxy_id, "-r=22222222-2222-4222-8222-222222222222"],
        vec!["--conversation", proxy_id, "--continue"],
        vec!["--conversation", proxy_id, "-c"],
        vec!["--conversation", proxy_id, "-r="],
        vec!["--conversation", proxy_id, "--conversation"],
    ] {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, &config).unwrap();
        seed_proxy(&rig, proxy_id);
        let run = recording_launch(&rig, |opts| {
            opts.profile = Some("work".into());
            opts.args = args.iter().map(|s| (*s).to_string()).collect();
            opts.env.0.push(("MOCK_TEST_KEY".into(), "sk-made-up".into()));
        });
        assert_eq!(run.code, 2, "args={args:?}: {}", run.stderr);
        assert!(!run.outcome.spawned, "args={args:?}");
    }

    // Last resume flag wins: native_id or --continue followed by attached -r<proxy_id> or -r=<proxy_id> succeeds in proxy mode.
    for args in [
        vec!["--conversation", native_id, "-r11111111-1111-4111-8111-111111111111"],
        vec!["--continue", "-r=11111111-1111-4111-8111-111111111111"],
        vec!["-c", "--conversation", proxy_id],
    ] {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, &config).unwrap();
        seed_proxy(&rig, proxy_id);
        let run = recording_launch(&rig, |opts| {
            opts.profile = Some("work".into());
            opts.args = args.iter().map(|s| (*s).to_string()).collect();
            opts.env.0.push(("MOCK_TEST_KEY".into(), "sk-made-up".into()));
        });
        assert_eq!(run.code, 0, "args={args:?}: {}", run.stderr);
        assert!(run.outcome.spawned, "args={args:?}");
    }

    // Values of value-taking flags must not be misread as --continue, -c, --server, or --model.
    for args in [vec!["--prompt", "--continue"], vec!["--prompt", "-c"], vec!["--prompt", "--server"], vec!["--prompt", "--model"]] {
        let rig = harness::rig();
        std::fs::write(&rig.paths.config_file, &config).unwrap();
        let run = recording_launch(&rig, |opts| {
            opts.profile = Some("work".into());
            opts.args = args.iter().map(|s| (*s).to_string()).collect();
            opts.env.0.push(("MOCK_TEST_KEY".into(), "sk-made-up".into()));
        });
        assert_eq!(run.code, 0, "args={args:?}: {}", run.stderr);
        assert!(run.outcome.spawned, "args={args:?}");
        // In particular, `--prompt --model` must still inject `--model <main_role>`.
        if args == ["--prompt", "--model"] {
            assert!(run.cap.argv.windows(2).any(|w| w == ["--model", "lead"]), "missing injected --model lead: {:?}", run.cap.argv);
            assert!(run.cap.argv.windows(2).any(|w| w == ["--prompt", "--model"]), "{:?}", run.cap.argv);
        }
    }
}
