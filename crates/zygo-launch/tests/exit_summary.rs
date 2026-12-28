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
fn the_resume_command_repeats_each_launch_flag_and_names_the_generated_worktree() {
    let rig = rig();
    for args in [&["init", "-q"][..], &["-c", "user.name=T", "-c", "user.email=t@example.invalid", "commit", "-qm", "i", "--allow-empty"]] {
        assert!(std::process::Command::new("git").args(args).current_dir(&rig.cwd).status().unwrap().success());
    }
    let main = rig.cwd.canonicalize().unwrap();

    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        o.env.0.push(("NO_COLOR".into(), "1".into()));
        o.agent_session = Some(AgentSession::Preassign("wt-1".into()));
        o.enlist_name = Some("maya".into());
        o.enlist_at =
            Some(zygo_workspace::enlist::Found { top: main.clone(), common_dir: main.join(".git"), main_root: main.clone(), state_seen: false });
        o.worktree = Some(String::new());
        o.transport = Some(zygo_core::Transport::Proxy);
        o.output_style = Some("none".into());
        o.work_size = Some("none".into());
        o.role_effort = [("main".into(), zygo_core::RoleEffort::Low)].into();
        o.statusline_program = Some("hub".into());
        o.learn_capture = Some(false);
        o.tmux = Some(false);
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    let name = r.stderr.lines().find_map(|l| l.strip_prefix("zygo: preparing worktree ")).expect("generated name");
    assert!(name.ends_with("-maya"), "{}", r.stderr);
    let row = format!(
        "  resume   zygo claude --transport proxy --output-style none --work-size none --role-effort main=low --statusline-program hub \
         --learn-capture off --name maya --worktree {name} --no-tmux -- --resume=wt-1"
    );
    assert!(r.stderr.lines().any(|l| l == row), "{}", r.stderr);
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
    fn env_rows(&self, parent: &Env, cfg: &zygo_config::Merged, set: &[(String, String)], transport: zygo_core::Transport) -> (Env, Vec<String>) {
        self.0.env_rows(parent, cfg, set, transport)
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

#[test]
fn passthrough_and_mixed_sessions_show_unified_notional_cost_without_mutating_db() {
    // 1. Pure passthrough session priced from custom catalog model (5m cache_write rate).
    let rig = rig();
    let cfg = r#"
[[model]]
id = "custom-pt"
[[model.route]]
provider = "p-api"
upstream_model = "custom-pt"
[model.route.price_usd_per_mtok]
input = 2.0
output = 10.0
cache_read = 0.1
cache_write = 4.0
cache_write_5m = 2.5
[provider.p-api]
base_url = "https://example.invalid"
dialects = ["anthropic"]
key = "env:MYPROVIDER_KEY"
"#;
    std::fs::write(&rig.paths.config_file, cfg).unwrap();
    let usage_db = rig.paths.usage_db.clone();
    let seen = Arc::new(Mutex::new(String::new()));
    let seen_slot = seen.clone();

    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        o.env.0.push(("NO_COLOR".into(), "1".into()));
        o.env.0.push(("ZYGO_NERD_FONT".into(), "0".into()));
        o.on_session = Some(Box::new(move |_sd, session, _prog, _member, _env| {
            *seen_slot.lock().unwrap() = session.to_string();
            let store = Store::open(&usage_db).unwrap();
            store
                .insert_request(&RequestRow {
                    ts: 1_700_000_000,
                    session: session.to_string(),
                    agent: "claude-code".into(),
                    route: "direct".into(),
                    model: "custom-pt".into(),
                    provider: "claude".into(),
                    passthrough: true,
                    status: 200,
                    input_tokens: 10_000,
                    output_tokens: 2_000,
                    cache_read_tokens: 5_000,
                    cache_write_tokens: 4_000,
                    estimated_usd: 0.0,
                    ..Default::default()
                })
                .unwrap();
            Ok(())
        }));
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    // (10000*2 + 2000*10 + 5000*0.1 + 4000*2.5) / 1e6 = 0.0505
    assert!(r.stderr.contains(" · ≈$0.0505\n"), "{}", r.stderr);
    let sid = seen.lock().unwrap().clone();
    let rows = Store::open_read_only(&rig.paths.usage_db).unwrap().requests_for_session(&sid).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].estimated_usd, 0.0);

    // 2. Mixed session: one billed row (0.05) + one passthrough row (0.0505) => unified ≈$0.1005.
    let seen2 = Arc::new(Mutex::new(String::new()));
    let seen2_slot = seen2.clone();
    let usage_db2 = rig.paths.usage_db.clone();
    let r2 = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        o.env.0.push(("NO_COLOR".into(), "1".into()));
        o.env.0.push(("ZYGO_NERD_FONT".into(), "0".into()));
        o.on_session = Some(Box::new(move |_sd, session, _prog, _member, _env| {
            *seen2_slot.lock().unwrap() = session.to_string();
            let store = Store::open(&usage_db2).unwrap();
            store
                .insert_request(&RequestRow {
                    ts: 1_700_000_010,
                    session: session.to_string(),
                    agent: "claude-code".into(),
                    route: "direct".into(),
                    model: "custom-pt".into(),
                    provider: "p-api".into(),
                    passthrough: false,
                    status: 200,
                    input_tokens: 1_000,
                    output_tokens: 500,
                    estimated_usd: 0.05,
                    ..Default::default()
                })
                .unwrap();
            store
                .insert_request(&RequestRow {
                    ts: 1_700_000_011,
                    session: session.to_string(),
                    agent: "claude-code".into(),
                    route: "direct".into(),
                    model: "custom-pt".into(),
                    provider: "claude".into(),
                    passthrough: true,
                    status: 200,
                    input_tokens: 10_000,
                    output_tokens: 2_000,
                    cache_read_tokens: 5_000,
                    cache_write_tokens: 4_000,
                    estimated_usd: 0.0,
                    ..Default::default()
                })
                .unwrap();
            Ok(())
        }));
    });
    assert_eq!(r2.code, 0, "{}", r2.stderr);
    assert!(r2.stderr.contains(" · ≈$0.1005\n"), "{}", r2.stderr);
    let sid2 = seen2.lock().unwrap().clone();
    let rows2 = Store::open_read_only(&rig.paths.usage_db).unwrap().requests_for_session(&sid2).unwrap();
    let pt_row = rows2.iter().find(|row| row.passthrough).unwrap();
    assert_eq!(pt_row.estimated_usd, 0.0);
}

#[test]
fn team_session_falls_back_to_builtin_catalog_when_config_strips_prices() {
    let rig = rig();
    // Override built-in model route with no price_usd_per_mtok (simulating a stripped team catalog).
    let cfg = r#"
[[model]]
id = "claude-sonnet-5-5"
[[model.route]]
provider = "anthropic"
upstream_model = "claude-sonnet-5-5"
"#;
    std::fs::write(&rig.paths.config_file, cfg).unwrap();
    let usage_db = rig.paths.usage_db.clone();
    let seen = Arc::new(Mutex::new(String::new()));
    let seen_slot = seen.clone();

    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        // Supply a builtin table without prices on claude-sonnet-5-5 so merged catalog truly has none.
        let mut b = builtin();
        if let Some(models) = b.get_mut("model").and_then(|v| v.as_array_mut()) {
            for m in models {
                if m.get("id").and_then(|v| v.as_str()) == Some("claude-sonnet-5-5")
                    && let Some(routes) = m.get_mut("route").and_then(|v| v.as_array_mut())
                {
                    for rt in routes {
                        if let Some(tbl) = rt.as_table_mut() {
                            tbl.remove("price_usd_per_mtok");
                        }
                    }
                }
            }
        }
        o.builtin = Some(b);
        o.env.0.push(("NO_COLOR".into(), "1".into()));
        o.env.0.push(("ZYGO_NERD_FONT".into(), "0".into()));
        o.on_session = Some(Box::new(move |_sd, session, _prog, _member, _env| {
            *seen_slot.lock().unwrap() = session.to_string();
            let store = Store::open(&usage_db).unwrap();
            store
                .insert_request(&RequestRow {
                    ts: 1_700_000_000,
                    session: session.to_string(),
                    agent: "claude-code".into(),
                    route: "direct".into(),
                    model: "claude-sonnet-5-5".into(),
                    provider: "anthropic".into(),
                    token_label: Some("alice".into()),
                    status: 200,
                    input_tokens: 10_000,
                    output_tokens: 1_000,
                    cache_read_tokens: 20_000,
                    cache_write_tokens: 2_000,
                    estimated_usd: 0.0,
                    ..Default::default()
                })
                .unwrap();
            Ok(())
        }));
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    // Built-in claude-sonnet-5-5: input=2, output=10, cache_read=0.1, cache_write_5m=2.5
    // (10000*2 + 1000*10 + 20000*0.1 + 2000*2.5) / 1e6 = 0.0370
    assert!(r.stderr.contains(" · ≈$0.0370\n"), "{}", r.stderr);
    let sid = seen.lock().unwrap().clone();
    let rows = Store::open_read_only(&rig.paths.usage_db).unwrap().requests_for_session(&sid).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].estimated_usd, 0.0);
}

#[test]
fn unpriced_partial_and_colored_notional_exit_summaries() {
    let rig = rig();
    let usage_db = rig.paths.usage_db.clone();

    // 1. Unpriced passthrough -> ≈$?
    let r_unpriced = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        o.env.0.push(("NO_COLOR".into(), "1".into()));
        o.env.0.push(("ZYGO_NERD_FONT".into(), "0".into()));
        let db = usage_db.clone();
        o.on_session = Some(Box::new(move |_sd, session, _prog, _member, _env| {
            Store::open(&db)
                .unwrap()
                .insert_request(&RequestRow {
                    ts: 1_700_000_000,
                    session: session.to_string(),
                    agent: "claude-code".into(),
                    route: "direct".into(),
                    model: "unknown-future-model".into(),
                    provider: "claude".into(),
                    passthrough: true,
                    status: 200,
                    input_tokens: 1_000,
                    output_tokens: 200,
                    estimated_usd: 0.0,
                    ..Default::default()
                })
                .unwrap();
            Ok(())
        }));
    });
    assert_eq!(r_unpriced.code, 0, "{}", r_unpriced.stderr);
    assert!(r_unpriced.stderr.contains(" · ≈$?\n"), "{}", r_unpriced.stderr);

    // 2. Partially priced notional (colored ANSI) -> \x1b[2m≈\x1b[0m\x1b[1m$0.0500+\x1b[0m
    let r_partial = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        o.env.0.retain(|(k, _)| k != "NO_COLOR");
        o.env.0.push(("ZYGO_NERD_FONT".into(), "0".into()));
        let db = usage_db.clone();
        o.on_session = Some(Box::new(move |_sd, session, _prog, _member, _env| {
            let store = Store::open(&db).unwrap();
            store
                .insert_request(&RequestRow {
                    ts: 1_700_000_001,
                    session: session.to_string(),
                    agent: "claude-code".into(),
                    route: "direct".into(),
                    model: "claude-sonnet-5-5".into(),
                    provider: "anthropic".into(),
                    passthrough: false,
                    status: 200,
                    input_tokens: 1_000,
                    output_tokens: 100,
                    estimated_usd: 0.05,
                    ..Default::default()
                })
                .unwrap();
            store
                .insert_request(&RequestRow {
                    ts: 1_700_000_002,
                    session: session.to_string(),
                    agent: "claude-code".into(),
                    route: "direct".into(),
                    model: "unknown-future-model".into(),
                    provider: "claude".into(),
                    passthrough: true,
                    status: 200,
                    input_tokens: 500,
                    output_tokens: 50,
                    estimated_usd: 0.0,
                    ..Default::default()
                })
                .unwrap();
            Ok(())
        }));
    });
    assert_eq!(r_partial.code, 0, "{}", r_partial.stderr);
    assert!(r_partial.stderr.contains("\x1b[2m≈\x1b[0m\x1b[1m$0.0500+\x1b[0m"), "{}", r_partial.stderr);
}

#[test]
fn live_local_proxy_request_hands_final_split_spend_to_exit_summary() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    // Minimal loopback mock upstream returning Anthropic JSON with a 5m/1h cache_creation split.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mock_addr = listener.local_addr().unwrap();
    let hit = Arc::new(Mutex::new(false));
    let hit_srv = hit.clone();
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let _ = sock.set_read_timeout(Some(Duration::from_secs(5)));
        let mut req = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match sock.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    req.extend_from_slice(&buf[..n]);
                    if let Some(pos) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&req[..pos]);
                        let cl = headers
                            .lines()
                            .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()))
                            .unwrap_or(0);
                        if req.len() >= pos + 4 + cl {
                            break;
                        }
                    }
                }
            }
        }
        *hit_srv.lock().unwrap() = true;
        let body = serde_json::json!({
            "id": "msg_live_1",
            "type": "message",
            "role": "assistant",
            "content": [{"type": "text", "text": "ok"}],
            "usage": {
                "input_tokens": 1000,
                "output_tokens": 100,
                "cache_read_input_tokens": 500,
                "cache_creation_input_tokens": 1500,
                "cache_creation": {
                    "ephemeral_5m_input_tokens": 1000,
                    "ephemeral_1h_input_tokens": 500
                }
            }
        })
        .to_string();
        let resp = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
        sock.write_all(resp.as_bytes()).unwrap();
        let _ = sock.flush();
    });

    let rig = rig();
    let cfg = format!(
        r#"
main_role = "lead"
[role.lead]
description = "Lead"
model = "live-split-model"

[[model]]
id = "live-split-model"
[[model.route]]
provider = "p-mock"
upstream_model = "live-split-model"
[model.route.price_usd_per_mtok]
input = 4.0
output = 20.0
cache_read = 0.2
cache_write = 8.0
cache_write_5m = 5.0

[provider.p-mock]
base_url = "http://{mock_addr}"
dialects = ["anthropic"]
"#
    );
    std::fs::write(&rig.paths.config_file, cfg).unwrap();

    let seen = Arc::new(Mutex::new(String::new()));
    let seen_slot = seen.clone();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.top = Some(None);
        o.stderr_tty = Some(true);
        o.env.0.push(("NO_COLOR".into(), "1".into()));
        o.env.0.push(("ZYGO_NERD_FONT".into(), "0".into()));
        o.on_session = Some(Box::new(move |sd, session, _prog, _member, _env| {
            *seen_slot.lock().unwrap() = session.to_string();
            let url = std::fs::read_to_string(sd.root.join("url"))?;
            let token = std::fs::read_to_string(sd.root.join("token"))?;
            let rest = url.trim().strip_prefix("http://").expect("http url");
            let authority = rest.split('/').next().unwrap();
            let body = serde_json::json!({
                "model": "live-split-model",
                "max_tokens": 16,
                "messages": [{"role": "user", "content": "hi"}]
            })
            .to_string();
            let http = format!(
                "POST /anthropic/v1/messages HTTP/1.1\r\nhost: {authority}\r\ncontent-type: application/json\r\nanthropic-version: 2023-06-01\r\nx-zygo-session: {session}\r\nx-api-key: {}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                token.trim(),
                body.len()
            );
            let mut stream = std::net::TcpStream::connect(authority)?;
            stream.set_read_timeout(Some(Duration::from_secs(5)))?;
            stream.write_all(http.as_bytes())?;
            stream.flush()?;
            let mut reply = String::new();
            let _ = stream.read_to_string(&mut reply);
            assert!(reply.starts_with("HTTP/1.1 200"), "unexpected proxy reply: {reply}");
            Ok(())
        }));
    });
    server.join().unwrap();
    assert!(*hit.lock().unwrap(), "mock upstream was not hit");
    assert_eq!(r.code, 0, "{}", r.stderr);

    // Exact 5m/1h split: (1000*4 + 100*20 + 500*0.2 + 1000*5 + 500*8) / 1e6 = 0.0151
    assert!(r.stderr.contains("  usage    1 request · 1k in, 100 out · 500 cache (17%), 1k write · $0.0151\n"), "{}", r.stderr);
    let sid = seen.lock().unwrap().clone();
    let rows = Store::open_read_only(&rig.paths.usage_db).unwrap().requests_for_session(&sid).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].cache_write_tokens, 1_500);
}
