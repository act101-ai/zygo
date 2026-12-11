//! Integration tests for 1.0 CLI usability features: `init`, `completions`, `models`, `gc`,
//! `plugins check`, `ls`/`list` aliases, and `--json` / `--strict` flags.

use std::path::Path;
use std::process::Command;

use serde_json::Value;
use tempfile::TempDir;

fn zygo(home: &Path, args: &[&str]) -> (i32, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    for (k, _) in std::env::vars_os() {
        if k.to_str().is_some_and(|k| k.starts_with("GIT_") || k.starts_with("ZYGO_")) {
            cmd.env_remove(k);
        }
    }
    let out = cmd
        .args(args)
        .current_dir(home)
        .env("HOME", home)
        .env("LOCALAPPDATA", home)
        .env("APPDATA", home)
        .env("ZYGO_CONFIG", home.join("config.toml"))
        .env("GIT_CEILING_DIRECTORIES", home.parent().unwrap())
        .output()
        .unwrap();
    (out.status.code().unwrap(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn completions_generates_scripts_for_all_supported_shells() {
    let d = TempDir::new().unwrap();
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let (code, out, err) = zygo(d.path(), &["completions", shell]);
        assert_eq!(code, 0, "{shell}: {err}");
        assert!(out.contains("zygo"), "{shell}: output did not mention zygo");
        assert!(out.len() > 200, "{shell}: output unexpectedly short: {}", out.len());
    }
}

#[test]
fn models_prints_human_and_json_catalog() {
    let d = TempDir::new().unwrap();
    std::fs::write(d.path().join("config.toml"), "").unwrap();

    let (code, out, err) = zygo(d.path(), &["models"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("Roles:") && out.contains("Catalog models:"), "{out}");

    let (code, out, err) = zygo(d.path(), &["models", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: Value = serde_json::from_str(&out).expect("models --json is valid JSON");
    assert!(v["roles"].is_object() && v["models"].is_array(), "{v}");
    assert!(!v["models"].as_array().unwrap().is_empty());

    let (code, _, err) = zygo(d.path(), &["models", "--profile", "no-such-profile"]);
    assert_eq!(code, 2, "{err}");
}

#[test]
fn init_writes_starter_config_and_does_not_overwrite_existing() {
    let d = TempDir::new().unwrap();
    let cfg = d.path().join("config.toml");
    assert!(!cfg.exists());

    let (code, out, err) = zygo(d.path(), &["init", "--non-interactive", "--yes"]);
    assert_eq!(code, 0, "{err}");
    assert!(cfg.is_file(), "config was not written: {out}");
    let contents = std::fs::read_to_string(&cfg).unwrap();
    assert!(contents.contains("[statusline]") && contents.contains("[workspace]"), "{contents}");

    // Second run must not overwrite existing user config.
    std::fs::write(&cfg, "# custom user marker\n").unwrap();
    let (code, out, err) = zygo(d.path(), &["init", "--non-interactive", "--yes"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("already exists"), "{out}");
    assert_eq!(std::fs::read_to_string(&cfg).unwrap(), "# custom user marker\n");
}

#[test]
fn gc_dry_run_and_apply_json_output() {
    let d = TempDir::new().unwrap();
    std::fs::write(d.path().join("config.toml"), "").unwrap();
    let cwasm_dir = d.path().join(".cache/zygo/plugins");
    std::fs::create_dir_all(&cwasm_dir).unwrap();
    let stale = cwasm_dir.join("deadbeef-stale.cwasm");
    std::fs::write(&stale, vec![0u8; 64]).unwrap();

    let (code, out, err) = zygo(d.path(), &["gc", "--dry-run", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: Value = serde_json::from_str(&out).expect("gc --dry-run --json is valid JSON");
    assert_eq!(v["dry_run"], true);
    assert_eq!(v["cwasm"]["files"], 1);
    assert!(stale.is_file(), "dry-run must not delete files");

    let (code, out, err) = zygo(d.path(), &["gc", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: Value = serde_json::from_str(&out).expect("gc --json is valid JSON");
    assert_eq!(v["dry_run"], false);
    assert_eq!(v["cwasm"]["files"], 1);
    assert!(!stale.exists(), "gc should remove stale cwasm file");
}

#[test]
fn json_flags_and_list_aliases_work_across_core_commands() {
    let d = TempDir::new().unwrap();
    std::fs::write(d.path().join("config.toml"), "").unwrap();

    for args in [&["status", "--json"][..], &["usage", "--json"], &["config", "show", "--json"], &["restore", "--json"], &["doctor", "--json"]] {
        let (code, out, err) = zygo(d.path(), args);
        assert_eq!(code, 0, "{args:?}: {err}");
        let _: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{args:?}: invalid JSON ({e}): {out}"));
    }

    for alias_args in [&["profile", "ls"][..], &["marketplace", "ls"], &["plugins", "ls"]] {
        let (code, _, err) = zygo(d.path(), alias_args);
        assert_eq!(code, 0, "{alias_args:?}: {err}");
    }
}

#[test]
fn invalid_config_exits_with_code_11_for_verbs() {
    let d = TempDir::new().unwrap();
    std::fs::write(d.path().join("config.toml"), "not = [valid toml").unwrap();
    let (code, _, err) = zygo(d.path(), &["status"]);
    assert_eq!(code, 11, "expected ConfigInvalid (11), got {code}: {err}");
}
