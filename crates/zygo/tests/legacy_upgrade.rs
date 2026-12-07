//! MK§11 items 1, 10 and 11: the binary on a config, an approvals file and a store of zygo 0.6.6 (the fixtures of
//! `crates/zygo-plugins/tests/fixtures/upgrade-0.6.6/`): the one command that rewrites the user config, the offline
//! launch of a store that holds only `act101` entries, and the `zygo:` ids that the launch, `zygo plugins list` and
//! `zygo doctor` show for a config with legacy ids. No network: the `git` of each run fails, as with no route to a host.
#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;
use zygo_core::Agent;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../zygo-plugins/tests/fixtures/upgrade-0.6.6");

fn fixture(name: &str) -> String {
    std::fs::read_to_string(Path::new(FIXTURES).join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// A home with the 0.6.6 fixtures: `cfg/config.toml` (the user config), `data/approvals.toml` and a stub `claude`.
struct Rig {
    home: TempDir,
}

impl Rig {
    fn new(config: &str) -> Rig {
        let home = TempDir::new().unwrap();
        let r = Rig { home };
        std::fs::create_dir_all(r.config().parent().unwrap()).unwrap();
        std::fs::write(r.config(), config).unwrap();
        let bin = r.home.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        std::fs::copy(common::stub_agent(), bin.join("claude")).unwrap();
        std::fs::create_dir(r.home.path().join("repo")).unwrap();
        // No network: `git-bin/git` fails each call as git does with no route to the host, so a sync of any
        // marketplace fails and no run reaches a server.
        let git_bin = r.home.path().join("git-bin");
        std::fs::create_dir(&git_bin).unwrap();
        let git = git_bin.join("git");
        std::fs::write(&git, "#!/bin/sh\necho 'fatal: unable to access: Could not resolve host' >&2\nexit 128\n").unwrap();
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
        r
    }

    fn config(&self) -> PathBuf {
        self.home.path().join("cfg/config.toml")
    }

    fn data(&self) -> PathBuf {
        self.home.path().join(".local/share/zygo")
    }

    fn zygo(&self, args: &[&str]) -> Command {
        let h = self.home.path();
        let mut c = Command::new(env!("CARGO_BIN_EXE_zygo"));
        c.args(args)
            .env_clear()
            .env("HOME", h)
            .env("APPDATA", h)
            .env("LOCALAPPDATA", h)
            .env("ZYGO_CONFIG", self.config())
            .env("PATH", std::env::join_paths([h.join("bin"), h.join("git-bin")]).unwrap())
            .env("ZYGO_NO_UPDATE_CHECK", "1")
            .env("ZYGO_STUB_OUT", h.join("out"))
            .env("ZYGO_STUB_VERSION", zygo_config::builtin::min_agent_version("claude-code".parse::<Agent>().unwrap()).to_string())
            .env("GIT_CEILING_DIRECTORIES", h.parent().unwrap_or(h))
            .current_dir(h.join("repo"))
            .stdin(Stdio::null());
        c
    }

    fn run(&self, args: &[&str]) -> (Output, String, String) {
        let o = self.zygo(args).output().unwrap();
        let (out, err) = (String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned());
        (o, out, err)
    }

    /// Makes the folder of the user config read-only: no command can write there (the migration fails, one line).
    fn freeze_config(&self) {
        std::fs::set_permissions(self.config().parent().unwrap(), std::fs::Permissions::from_mode(0o555)).unwrap();
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(self.home.path().join("cfg"), std::fs::Permissions::from_mode(0o755));
    }
}

/// The files under `dir` (relative, sorted) with their sizes.
fn files(dir: &Path) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| (e.path().strip_prefix(dir).unwrap().display().to_string(), e.metadata().unwrap().len()))
        .collect();
    v.sort();
    v
}

#[test]
fn mk_upgrade_1_one_command_rewrites_the_user_config_and_a_second_command_changes_nothing() {
    let rig = Rig::new(&fixture("config.toml"));
    let (o, out, err) = rig.run(&["plugins", "list"]);
    assert!(o.status.success(), "{err}");
    assert!(!err.contains("migration"), "{err}");
    let text = std::fs::read_to_string(rig.config()).unwrap();
    assert!(!text.contains("act101:"), "{text}");
    assert!(text.contains("\"zygo:zygo-hud\", # the status bar"), "{text}");
    assert!(out.contains("zygo:zygo-hud") && !out.contains("act101:zygo-hud"), "{out}");
    let before = (text, std::fs::metadata(rig.config()).unwrap().modified().unwrap());
    let (o, _, err) = rig.run(&["plugins", "list"]);
    assert!(o.status.success(), "{err}");
    assert_eq!((std::fs::read_to_string(rig.config()).unwrap(), std::fs::metadata(rig.config()).unwrap().modified().unwrap()), before);
}

#[test]
fn mk_upgrade_1_the_approvals_file_gets_its_twin_rows_in_that_command() {
    let rig = Rig::new(&fixture("config.toml"));
    std::fs::create_dir_all(rig.data()).unwrap();
    let old = fixture("approvals.toml");
    std::fs::write(rig.data().join("approvals.toml"), &old).unwrap();
    let (o, _, err) = rig.run(&["plugins", "list"]);
    assert!(o.status.success(), "{err}");
    let t = std::fs::read_to_string(rig.data().join("approvals.toml")).unwrap();
    assert!(t.starts_with(&old), "{t}");
    assert_eq!(t.matches("marketplace = \"zygo\"").count(), 2, "{t}");
}

/// A store of zygo 0.6.6 that holds `act101` entries only: the manifest and one plugin folder with a file.
fn act101_store(rig: &Rig) -> PathBuf {
    let store = rig.data().join("plugins");
    let dir = store.join("act101/zygo-hud/1.0.0");
    std::fs::create_dir_all(dir.join(".claude-plugin")).unwrap();
    std::fs::write(dir.join(".claude-plugin/plugin.json"), r#"{"name":"zygo-hud","version":"1.0.0"}"#).unwrap();
    std::fs::write(
        store.join("manifest.json"),
        r#"{"marketplaces":{"act101":{"source":"github:act101-ai/act101"}},"plugins":[{"marketplace":"act101","plugin":"zygo-hud","version":"1.0.0","dir":"act101/zygo-hud/1.0.0","commit":"dc754c2dcdddf73c11dde5999c5231aff55d32d5"}]}"#,
    )
    .unwrap();
    store
}

#[test]
fn mk_upgrade_10_a_store_with_only_act101_entries_and_no_network_runs_the_core_and_removes_no_file() {
    let rig = Rig::new(&fixture("config.toml"));
    let store = act101_store(&rig);
    let before = files(&store);
    assert!(before.len() >= 2, "{before:?}");
    let (o, _, err) = rig.run(&["claude"]);
    assert_eq!(o.status.code(), Some(0), "{err}");
    assert!(rig.home.path().join("out").exists(), "the agent did not start: {err}");
    let missing: Vec<&str> = err.lines().filter(|l| l.starts_with("plugins missing (offline): ")).collect();
    assert_eq!(missing.len(), 1, "{err}");
    for name in ["zygo:zygo-hud", "zygo:act-lite", "zygo:zygo-work"] {
        assert!(missing[0].contains(name), "{}", missing[0]);
    }
    assert!(!missing[0].contains("act101:"), "{}", missing[0]);
    let after = files(&store);
    for f in &before {
        assert!(after.contains(f), "{f:?} was removed: {after:?}");
    }
}

#[test]
fn mk_upgrade_11_the_launch_the_plugin_list_and_the_doctor_show_zygo_ids_for_a_legacy_config() {
    let rig = Rig::new(&fixture("config.toml"));
    // The folder of the config is read-only: the rewrite fails with one line, so the alias alone gives the selection.
    rig.freeze_config();
    let legacy = std::fs::read_to_string(rig.config()).unwrap();
    let (o, list, err) = rig.run(&["plugins", "list"]);
    assert!(o.status.success(), "{err}");
    assert_eq!(err.lines().filter(|l| l.starts_with("zygo: plugin id migration: ")).count(), 1, "{err}");
    assert!(list.contains("zygo:zygo-hud (not synced)") && list.contains("zygo:zygo-work (not synced)"), "{list}");
    assert!(!list.contains("act101:zygo-mail") && !list.contains("zygo:zygo-mail"), "the disabled plugin is not selected: {list}");
    assert!(list.lines().filter(|l| !l.starts_with(' ')).all(|l| !l.starts_with("act101:")), "{list}");
    let (o, doctor, err) = rig.run(&["doctor"]);
    assert!(o.status.success() || o.status.code().is_some(), "{err}");
    assert!(doctor.contains("plugin zygo:zygo-hud: not in store"), "{doctor}");
    assert!(!doctor.contains("plugin act101:"), "{doctor}");
    let (o, _, err) = rig.run(&["claude"]);
    assert_eq!(o.status.code(), Some(0), "{err}");
    let missing = err.lines().find(|l| l.starts_with("plugins missing (offline): ")).unwrap_or_else(|| panic!("{err}"));
    assert!(missing.contains("zygo:zygo-hud") && missing.contains("zygo:zygo-work") && !missing.contains("act101:"), "{missing}");
    assert!(!missing.contains("zygo:zygo-mail"), "{missing}");
    assert_eq!(std::fs::read_to_string(rig.config()).unwrap(), legacy, "a frozen config is not written");
}
