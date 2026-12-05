//! WS-4: the key `slice` of a loadout through the binary (workspace slice design WS§6.3, acceptance item 7):
//! `zygo config check` prints `config ok` or the error `loadout.<name>.slice`, and `zygo loadout show` prints the key.
//! `zygo loadout` is a workspace verb (OP5: exit 2 on Windows), so its test is `cfg(unix)`.

mod common;

use std::path::Path;
use std::process::{Command, Output, Stdio};

const RULE: &str = "must be a slice unit name, for example \"capped.slice\"";

/// `zygo <args>` with `<home>/config.toml` = `config`, run in `cwd` (the form of `zygo_at` in `loadout_secrets.rs`).
fn zygo_at(home: &Path, cwd: &Path, config: &str, args: &[&str]) -> Output {
    std::fs::write(home.join("config.toml"), config).unwrap();
    zygo_plugins::testing::install_default_set(&common::home_paths(home)).unwrap();
    Command::new(env!("CARGO_BIN_EXE_zygo"))
        .args(args)
        .env("HOME", home)
        .env("LOCALAPPDATA", home)
        .env("APPDATA", home)
        .env("ZYGO_CONFIG", home.join("config.toml"))
        .env_remove("ZYGO_SESSION_DIR")
        .env_remove("ZYGO_AGENT")
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_CEILING_DIRECTORIES", home)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn team(slice: Option<&str>) -> String {
    let key = slice.map(|s| format!("slice = {}\n", toml::Value::String(s.into()))).unwrap_or_default();
    format!("[loadout.team]\n{key}[[loadout.team.window]]\n[[loadout.team.window.pane]]\nkind = \"shell\"\n")
}

#[test]
fn slice_config_check_good_values_print_config_ok() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path();
    for v in ["capped.slice", "a-b.slice"] {
        let o = zygo_at(home, home, &team(Some(v)), &["config", "check"]);
        assert_eq!((o.status.code(), out(&o).as_str()), (Some(0), "config ok\n"), "{v:?}: {}", err(&o));
    }
}

#[test]
fn slice_config_check_bad_values_print_the_error_with_the_path() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path();
    let long = format!("{}.slice", "a".repeat(74));
    for v in ["a b", "-x.slice", "a-.slice", "a--b.slice", "x", long.as_str()] {
        let o = zygo_at(home, home, &team(Some(v)), &["config", "check"]);
        let expected = format!("error: loadout.team.slice: {RULE}\n");
        assert_eq!((o.status.code(), out(&o)), (Some(11), expected), "{v:?}: {}", err(&o));
        // The message holds no user text: only the rule.
        assert!(!out(&o).replace(RULE, "").contains(v) && !err(&o).contains(v), "{v:?}");
    }
}

#[cfg(unix)]
#[test]
fn slice_loadout_show_prints_the_key() {
    let t = tempfile::tempdir().unwrap();
    let home = t.path();
    let o = zygo_at(home, home, &team(Some("capped.slice")), &["loadout", "show", "team"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let text = out(&o);
    let lines: Vec<&str> = text.lines().collect();
    let at = lines.iter().position(|l| *l == "[loadout.team]").unwrap_or_else(|| panic!("{text}"));
    assert_eq!(lines.get(at + 1), Some(&"slice = \"capped.slice\""), "{text}");
    let shown: toml::Table = text.parse().unwrap();
    assert_eq!(shown["loadout"]["team"]["slice"].as_str(), Some("capped.slice"), "{text}");
    let o = zygo_at(home, home, &team(None), &["loadout", "show", "team"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert!(!out(&o).contains("slice"), "{}", out(&o));
}
