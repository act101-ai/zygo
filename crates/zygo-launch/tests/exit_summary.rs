//! Integration tests for session exit summary and resume command output in `Launcher::run`.

#[path = "stub_agent/harness.rs"]
mod harness;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use harness::*;
use zygo_core::restore_record::RestoreStore;
use zygo_core::Agent;
use zygo_launch::env::Env;
use zygo_launch::launcher::AgentSession;
use zygo_launch::{AgentAdapter, ChildSpec, LaunchCtx, PluginDelivery, PluginRequest, Preflight, ResumeCtx, Resumed};
use zygo_proxy::session::SessionConfig;
use zygo_usage::{RequestRow, Store, TrimRow};

fn write_profile_config(rig: &Rig) {
    let cfg = r#"
[[model]]
id = "test-env"
[[model.route]]
provider = "p-env"
upstream_model = "up-env"
[provider.p-env]
base_url = "https://example.invalid"
dialects = ["anthropic"]
key = "env:MYPROVIDER_KEY"

[profile.fast]
description = "Fast profile"
compact = "200k"
"#;
    std::fs::write(&rig.paths.config_file, cfg).unwrap();
}

#[test]
fn tty_launch_prints_usage_summary_and_full_resume_command() {
    let rig = rig();
    write_profile_config(&rig);
    let usage_db = rig.paths.usage_db.clone();
    let seen_session = Arc::new(Mutex::new(String::new()));
    let seen_slot = seen_session.clone();

    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        o.profile = Some("fast".into());
        o.yolo = true;
        o.agent_session = Some(AgentSession::Preassign("pre-123".into()));
        o.args = vec!["--model".into(), "lead".into(), "initial prompt".into()];
        o.env.0.push(("NO_COLOR".into(), "1".into()));
        o.env.0.push(("ZYGO_NERD_FONT".into(), "0".into()));
        o.env.0.push(("MYPROVIDER_KEY".into(), "secret".into()));
        o.on_session = Some(Box::new(move |_sd, session, _prog, _member, _env| {
            *seen_slot.lock().unwrap() = session.to_string();
            let store = Store::open(&usage_db).unwrap();
            store
                .insert_request(&RequestRow {
                    ts: 1_700_000_000,
                    session: session.to_string(),
                    agent: "claude-code".into(),
                    route: "direct".into(),
                    model: "claude-sonnet".into(),
                    provider: "anthropic".into(),
                    status: 200,
                    input_tokens: 1_500,
                    output_tokens: 250,
                    cache_read_tokens: 8_000,
                    estimated_usd: 0.0125,
                    ..Default::default()
                })
                .unwrap();
            store
                .insert_trim(&TrimRow {
                    ts: 1_700_000_001,
                    session: session.to_string(),
                    tool: "bash".into(),
                    kind: "stdout".into(),
                    stored_bytes: 16_000,
                    view_bytes: 4_000,
                    ..Default::default()
                })
                .unwrap();
            Ok(())
        }));
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    let sid = seen_session.lock().unwrap().clone();
    assert!(!r.stderr.contains('\x1b'), "{}", r.stderr);
    assert!(r.stderr.contains("zygo  claude · profile fast · "), "{}", r.stderr);
    assert!(r.stderr.contains(&format!(" · {sid}")), "{}", r.stderr);
    assert!(r.stderr.contains("  usage    1 request · 1k in, 250 out · 8k cache (84%) · $0.0125"), "{}", r.stderr);
    assert!(r.stderr.contains("  models   claude-sonnet (1)"), "{}", r.stderr);
    assert!(r.stderr.contains("  savings  3k tokens kept out"), "{}", r.stderr);
    assert!(r.stderr.contains("  resume   zygo claude --profile fast --yolo -- --resume=pre-123 --model lead"), "{}", r.stderr);
}

#[test]
fn closed_gate_suppresses_summary_on_non_tty_print_mode_and_no_spawn() {
    let rig = rig();

    // 1. Not a TTY -> no summary
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(false);
        o.agent_session = Some(AgentSession::Preassign("s-1".into()));
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(!r.stderr.contains("  usage"), "{}", r.stderr);
    assert!(!r.stderr.contains("  resume"), "{}", r.stderr);

    // 2. Print mode (-p) -> no summary even on a TTY
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        o.args = vec!["-p".into(), "say hi".into()];
        o.agent_session = Some(AgentSession::Preassign("s-2".into()));
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(!r.stderr.contains("  usage"), "{}", r.stderr);
    assert!(!r.stderr.contains("  resume"), "{}", r.stderr);

    // 3. No spawn (preflight failure) -> no summary even on a TTY
    let empty_bin = rig.root.join("empty-bin");
    std::fs::create_dir_all(&empty_bin).unwrap();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        o.env.0.retain(|(k, _)| k != "PATH");
        o.env.0.push(("PATH".into(), empty_bin.into_os_string()));
    });
    assert_eq!(r.code, 13, "{}", r.stderr);
    assert!(!r.stderr.contains("  usage"), "{}", r.stderr);
    assert!(!r.stderr.contains("  resume"), "{}", r.stderr);
}

#[test]
fn restore_record_captured_agent_session_appears_in_resume_even_after_clean_delete() {
    let rig = rig();
    let ctl = rig.root.join("ctl-restore");
    let seen_session = Arc::new(Mutex::new(String::new()));
    let seen_slot = seen_session.clone();

    let r = std::thread::scope(|s| {
        let ctl_thread = ctl.clone();
        let paths_thread = rig.paths.clone();
        let slot_thread = seen_session.clone();
        let handle = s.spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let sid = slot_thread.lock().unwrap().clone();
                if !sid.is_empty() && RestoreStore::at(&paths_thread).get(&sid).is_some() {
                    RestoreStore::at(&paths_thread).set_agent_session(&sid, "captured-oc-77").unwrap();
                    break;
                }
                assert!(Instant::now() < deadline, "timed out waiting for restore record");
                std::thread::sleep(Duration::from_millis(10));
            }
            stub_control(&ctl_thread, "exit 0").unwrap();
        });

        let run = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |o| {
            o.top = Some(None);
            o.stderr_tty = Some(true);
            o.restore = true;
            o.env.0.push(("NO_COLOR".into(), "1".into()));
            o.env.0.push(("ZYGO_STUB_CONTROL".into(), ctl.clone().into_os_string()));
            o.on_session = Some(Box::new(move |_sd, session, _prog, _member, _env| {
                *seen_slot.lock().unwrap() = session.to_string();
                Ok(())
            }));
        });
        handle.join().unwrap();
        run
    });

    assert_eq!(r.code, 0, "{}", r.stderr);
    // Clean exit deleted the restore record on disk...
    assert!(RestoreStore::at(&rig.paths).list().is_empty());
    // ...yet the resume command still displays the captured agent session id.
    assert!(r.stderr.contains("  resume   zygo opencode -- --session=captured-oc-77"), "{}", r.stderr);
}

struct KeepArgsAdapter<'a>(&'a dyn AgentAdapter);

impl AgentAdapter for KeepArgsAdapter<'_> {
    fn agent(&self) -> Agent {
        self.0.agent()
    }
    fn program(&self) -> &str {
        self.0.program()
    }
    fn install_hint(&self) -> &str {
        self.0.install_hint()
    }
    fn picked_model(&self, args: &[String]) -> Option<String> {
        self.0.picked_model(args)
    }
    fn picked_role(&self, args: &[String], cfg: &SessionConfig) -> Option<String> {
        self.0.picked_role(args, cfg)
    }
    fn picked_pin(&self, args: &[String]) -> Option<String> {
        self.0.picked_pin(args)
    }
    fn build(&self, ctx: &LaunchCtx) -> anyhow::Result<ChildSpec> {
        self.0.build(ctx)
    }
    fn preflight(&self, ctx: &LaunchCtx) -> Result<(), Preflight> {
        self.0.preflight(ctx)
    }
    fn after_preflight(&self, ctx: &LaunchCtx) -> Vec<String> {
        self.0.after_preflight(ctx)
    }
    fn refusal(&self, ctx: &LaunchCtx) -> Option<String> {
        self.0.refusal(ctx)
    }
    fn has_session_arg(&self, args: &[String]) -> bool {
        self.0.has_session_arg(args)
    }
    fn preassign_args(&self, id: &str) -> Vec<String> {
        self.0.preassign_args(id)
    }
    fn resume_args(&self, _id: &str) -> Vec<String> {
        vec![]
    }
    fn deliver_plugins(&self, req: &PluginRequest<'_>) -> PluginDelivery {
        self.0.deliver_plugins(req)
    }
    fn env_rows(&self, parent: &Env, cfg: &zygo_config::Merged, set: &[(String, String)]) -> (Env, Vec<String>) {
        self.0.env_rows(parent, cfg, set)
    }
    fn end_guard(&self, cfg: &SessionConfig, env: &Env, cache: &Path, log: Box<dyn Fn(&str, bool)>) -> Option<Box<dyn std::any::Any>> {
        self.0.end_guard(cfg, env, cache, log)
    }
    fn prepare_resume(&self, r: &mut ResumeCtx<'_>) -> Resumed {
        self.0.prepare_resume(r)
    }
}

#[test]
fn keep_args_adapter_wrapper_still_emits_resume_flag_in_exit_summary() {
    let rig = rig();
    let real = claude(&rig);
    let wrapped = KeepArgsAdapter(&real);

    let r = launch(&rig, &wrapped, CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        o.env.0.push(("NO_COLOR".into(), "1".into()));
        o.agent_session = Some(AgentSession::Resume("ses-direct-123".into()));
        o.args = vec!["--resume=ses-direct-123".into(), "--model".into(), "opus".into()];
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(r.stderr.contains("  resume   zygo claude -- --resume=ses-direct-123 --model opus"), "{}", r.stderr);
}

#[test]
fn colored_tty_launch_renders_brand_stripe_and_no_color_disables_ansi() {
    let rig = rig();

    let colored = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        o.env.0.retain(|(k, _)| k != "NO_COLOR");
        o.env.0.push(("ZYGO_NERD_FONT".into(), "1".into()));
        o.agent_session = Some(AgentSession::Preassign("color-1".into()));
    });
    assert_eq!(colored.code, 0, "{}", colored.stderr);
    assert!(colored.stderr.contains("\x1b[31m▌\x1b[33m▌\x1b[36m▌\x1b[0m"), "{}", colored.stderr);
    assert!(colored.stderr.contains("\x1b[36mzygo claude -- --resume=color-1\x1b[0m"), "{}", colored.stderr);

    let plain = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        o.env.0.push(("NO_COLOR".into(), "1".into()));
        o.agent_session = Some(AgentSession::Preassign("color-2".into()));
    });
    assert_eq!(plain.code, 0, "{}", plain.stderr);
    assert!(!plain.stderr.contains('\x1b'), "{}", plain.stderr);
    assert!(plain.stderr.contains("  resume   zygo claude -- --resume=color-2"), "{}", plain.stderr);
}

#[test]
fn summary_prints_before_pending_update_notice_so_update_remains_last() {
    let rig = rig();
    std::fs::create_dir_all(&rig.paths.cache_dir).unwrap();
    let body = serde_json::json!({ "checked_at": 1, "latest": "9.9.9", "skip": null });
    std::fs::write(rig.paths.cache_dir.join("update.json"), body.to_string()).unwrap();

    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        o.newer = Some(|_, _| true);
        o.env.0.push(("NO_COLOR".into(), "1".into()));
        o.env.0.push(("ZYGO_NERD_FONT".into(), "0".into()));
        o.agent_session = Some(AgentSession::Preassign("upd-1".into()));
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    let lines: Vec<&str> = r.stderr.lines().collect();
    let summary_idx = lines.iter().position(|l| l.starts_with("zygo  claude")).expect("summary header");
    let resume_idx = lines.iter().position(|l| l.starts_with("  resume   ")).expect("resume line");
    let update_line = format!("zygo 9.9.9 is available (you have {}); run zygo update", env!("CARGO_PKG_VERSION"));
    let update_idx = lines.iter().position(|l| *l == update_line).expect("update notice");
    assert!(summary_idx < resume_idx && resume_idx < update_idx, "{}", r.stderr);
    assert_eq!(lines.last().copied(), Some(update_line.as_str()), "{}", r.stderr);
}
