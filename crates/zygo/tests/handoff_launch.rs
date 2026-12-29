#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use zygo_core::session_dir::SessionDir;
use zygo_core::{paths::Paths, Agent};
use zygo_workspace::state::{MemberRecord, MemberState, Pane, PaneKind, Phase, Store};

fn command(root: &Path, config: &str, args: &[&str]) -> Output {
    let config_path = root.join("config.toml");
    std::fs::write(&config_path, format!("{config}\n[[marketplace]]\nname = 'zygo'\nref = ''\n")).unwrap();
    Command::new(env!("CARGO_BIN_EXE_zygo"))
        .env_clear()
        .env("HOME", root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env("ZYGO_CONFIG", config_path)
        .env("ZYGO_NO_UPDATE_CHECK", "1")
        .env("SHELL", "/bin/true")
        .env("PATH", format!("{}:/usr/bin:/bin", root.join("bin").display()))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap()
}

fn assert_success(out: &Output) {
    assert!(out.status.success(), "stdout: {}\nstderr: {}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

fn stub(root: &Path) {
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let agent = bin.join("claude");
    // Capture the session before the child invokes any startup hook.
    std::fs::write(
        &agent,
        "#!/bin/sh\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\nmkdir -m 700 -p \"$HOME/captured\"\ncp \"$ZYGO_SESSION_DIR/handoff-state.json\" \"$HOME/captured/\"\n",
    )
    .unwrap();
    std::fs::set_permissions(agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::create_dir(root.join("claude-account")).unwrap();
}

fn paths_under(root: &Path) -> Paths {
    let cache_dir = root.join(".cache/zygo");
    let data_dir = root.join(".local/share/zygo");
    Paths {
        config_file: root.join("config.toml"),
        sessions_dir: cache_dir.join("sessions"),
        marketplaces_dir: cache_dir.join("marketplaces"),
        plugin_store: data_dir.join("plugins"),
        approvals_file: data_dir.join("approvals.toml"),
        usage_db: data_dir.join("usage.db"),
        cache_dir,
        data_dir,
    }
}

#[test]
fn strict_check_rejects_invalid_user_profile_and_pane() {
    for section in ["[user]", "[profile.chosen]", "[[loadout.demo.window]]\n[[loadout.demo.window.pane]]\nkind = 'claude'"] {
        for value in ["'0'", "'-1'", "'bad'", "false"] {
            let home = tempfile::tempdir().unwrap();
            let config = format!("{section}\nhandoff = {value}\n");
            let out = command(home.path(), &config, &["config", "check"]);
            assert!(!out.status.success(), "accepted {config}: {}", String::from_utf8_lossy(&out.stdout));
            let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            assert!(text.contains("handoff"), "{text}");
        }
    }
}

#[test]
fn launch_publishes_threshold_and_consent_before_hooks() {
    for (config, flag, expected, consent) in [
        ("", None, None, false),
        ("[user]\nhandoff = '17'\n", None, Some(17), false),
        ("[profile.chosen]\nhandoff = '23'\n", None, Some(23), false),
        ("[profile.chosen]\nhandoff = '23'\n", Some("31"), Some(31), false),
        ("[user]\nhandoff = '17'\n", Some("off"), None, false),
        ("[user]\nhandoff = '17'\n", Some("bad"), Some(17), false),
    ] {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        stub(root);
        let account = root.join("claude-account");
        let mut args = vec!["claude", "--transport", "local-only", "--config-dir", account.to_str().unwrap()];
        if config.contains("[profile.chosen]") {
            args.extend(["--profile", "chosen"]);
        }
        if let Some(flag) = flag {
            args.extend(["--handoff", flag]);
        }
        let out = command(root, config, &args);
        assert_success(&out);
        let sd = SessionDir::new(root.join("captured"));
        assert_eq!(zygo_core::handoff::threshold(&sd).unwrap(), expected, "{config}, {flag:?}");
        assert_eq!(zygo_core::handoff::consent(&sd).unwrap(), consent, "{config}, {flag:?}");
        if flag == Some("bad") {
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(stderr.lines().filter(|line| line.contains("handoff") && line.contains("invalid")).count(), 1, "{stderr}");
        }
    }
}

#[test]
fn workspace_resume_preserves_source_and_runtime_override() {
    use std::os::unix::fs::symlink;
    use std::time::Duration;

    // The saved runtime choice is distinct from both the pane and launch choices.
    for (pane, flag, runtime, legacy, expected, consent) in [
        (None, None, None, true, Some(23), false),
        (Some("29"), None, None, false, Some(29), true),
        (Some("29"), Some("31"), None, false, Some(31), true),
        (Some("bad"), None, None, false, Some(23), false),
        (Some("29"), Some("bad"), None, false, Some(29), true),
        (Some("29"), Some("31"), Some("37"), false, Some(37), true),
        (Some("29"), Some("31"), Some("off"), false, None, false),
    ] {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        stub(root);
        let repo = root.join("repo");
        std::fs::create_dir(&repo).unwrap();
        let paths = paths_under(root);
        std::fs::create_dir_all(paths.data_dir.join("state")).unwrap();
        std::fs::create_dir_all(root.join(".local/state")).unwrap();
        symlink(paths.data_dir.join("state"), root.join(".local/state/zygo")).unwrap();
        let kind: Agent = "claude-code".parse().unwrap();
        let mut member = MemberRecord::new(kind);
        member.state = MemberState::Resumable;
        member.agent_session = Some("12345678-1234-1234-1234-123456789abc".into());
        member.zygo_session = Some("01JAAAAAAAAAAAAAAAAAAAAAAA".into());
        member.config_dir = Some(root.join("claude-account"));
        member.launch.profile = Some("chosen".into());
        member.launch.pane_handoff = pane.map(str::to_owned);
        member.launch.handoff = flag.map(str::to_owned);
        member.handoff = runtime.map(str::to_owned);
        member.overrides = Some(serde_json::json!({"transport":"local-only"}));
        if legacy {
            let mut value = serde_json::to_value(&member).unwrap();
            value.as_object_mut().unwrap().remove("handoff");
            value["launch"].as_object_mut().unwrap().remove("handoff");
            value["launch"].as_object_mut().unwrap().remove("pane_handoff");
            member = serde_json::from_value(value).unwrap();
        }
        Store::open(&paths, "0123456789abcdef")
            .update(Duration::from_secs(5), &mut |w| {
                w.name = "app".into();
                w.tmux_session = "zygo-app".into();
                w.common_dir = repo.join(".git");
                w.main_root = repo.clone();
                w.loadout = "solo".into();
                w.phase = Phase::Up;
                w.panes = vec![Pane { key: "kaaaaaaaa".into(), cwd: repo.clone(), kind: PaneKind::Agent(kind), ..Default::default() }];
                w.members.insert("kaaaaaaaa".into(), member.clone());
                Ok(())
            })
            .unwrap();
        let out = command(root, "[profile.chosen]\nhandoff = '23'\n", &["ws", "run", "--ws-id", "0123456789abcdef", "--pane", "kaaaaaaaa"]);
        assert_success(&out);
        let sd = SessionDir::new(root.join("captured"));
        assert_eq!(zygo_core::handoff::threshold(&sd).unwrap(), expected, "pane={pane:?} flag={flag:?} runtime={runtime:?}");
        assert_eq!(zygo_core::handoff::consent(&sd).unwrap(), consent, "pane={pane:?} flag={flag:?} runtime={runtime:?}");
        if pane == Some("bad") || flag == Some("bad") {
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(stderr.lines().filter(|line| line.contains("handoff") && line.contains("invalid")).count(), 1, "{stderr}");
        }
    }
}

#[test]
fn resume_command_reparses_explicit_count_and_off() {
    use std::collections::BTreeMap;
    use zygo_launch::exit_summary::{build_resume_command, ResumeInput};

    for value in ["41", "off"] {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        stub(root);
        let account = root.join("claude-account");
        let roles = BTreeMap::new();
        let input = ResumeInput {
            profile: None,
            server: None,
            transport: Some(zygo_core::Transport::LocalOnly),
            output_style: None,
            work_size: None,
            role_effort: &roles,
            compact: None,
            handoff: Some(value),
            statusline_program: None,
            learn_capture: None,
            yolo: false,
            config_dir: Some(&account),
            name: None,
            worktree: None,
            tmux: None,
            orig_args: &[],
            cwd: root,
        };
        let line = build_resume_command("claude-code".parse().unwrap(), "12345678-1234-1234-1234-123456789abc", &input);
        let words: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(words[0], "zygo", "{line}");
        let out = command(root, "", &words[1..]);
        assert_success(&out);
        let sd = SessionDir::new(root.join("captured"));
        assert_eq!(zygo_core::handoff::threshold(&sd).unwrap(), if value == "off" { None } else { Some(41) });
        assert!(!zygo_core::handoff::consent(&sd).unwrap());
    }
}
