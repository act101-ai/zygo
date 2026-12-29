#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use zygo_core::session_dir::SessionDir;

fn command(root: &Path, config: &str, args: &[&str]) -> Output {
    let config_path = root.join("config.toml");
    std::fs::write(&config_path, config).unwrap();
    Command::new(env!("CARGO_BIN_EXE_zygo"))
        .env_clear()
        .env("HOME", root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env("ZYGO_CONFIG", config_path)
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
        "#!/bin/sh\nif [ \"$1\" = --version ]; then printf '2.0.0\\n'; exit 0; fi\ncp -R \"$ZYGO_SESSION_DIR\" \"$HOME/captured\"\n",
    )
    .unwrap();
    std::fs::set_permissions(agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::create_dir(root.join("claude-account")).unwrap();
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
        ("[profile.chosen]\nhandoff = '23'\n", Some("31"), Some(31), true),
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
