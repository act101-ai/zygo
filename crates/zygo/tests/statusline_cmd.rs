//! HUD-11: the `statusline` verb on the `zygo` binary (H§8, H§14 #33; status line design SL§6.2): `zygo statusline
//! [--save]` and `/zygo:statusline` (through `zygo hook prompt`), and the render of `zygo hook statusline`. The
//! compact and verbose styles are removed (SL-2): an argument gives exit 2 and the line of SL§6.2.
//!
//! Operator decision (2026-11-21): an OpenCode session has the same verb with the same behavior as a Claude Code
//! session, so no form is refused for `ZYGO_AGENT=opencode`.

mod common;

use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;

const REMOVED: &str = "zygo statusline: the compact and verbose styles are removed; type zygo statusline for the settings\n";

/// A home directory with a user config, and a session `S1` that has no proxy (the HUD shows `offline`).
struct Fx {
    home: TempDir,
    dir: PathBuf,
}

/// `view`: the launcher wrote a `view.json`; `false` writes none.
fn fx(config: &str, view: bool) -> Fx {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("config.toml"), config).unwrap();
    std::fs::write(home.path().join(".gitconfig"), "").unwrap();
    let dir = home.path().join("sessions").join("S1");
    let sd = SessionDir::new(dir.clone());
    sd.create().unwrap();
    if view {
        SessionView { session: "S1".into(), ..Default::default() }.save(&sd).unwrap();
    }
    Fx { home, dir }
}

/// Where a run is: in the session `S1` or outside a session; and the agent name of `ZYGO_AGENT`.
#[derive(Clone, Copy)]
struct At {
    session: bool,
    agent: Option<&'static str>,
}

const IN: At = At { session: true, agent: None };
const OUT: At = At { session: false, agent: None };
const IN_OPENCODE: At = At { session: true, agent: Some("opencode") };
const OUT_OPENCODE: At = At { session: false, agent: Some("opencode") };

impl Fx {
    fn run(&self, args: &[&str], at: At, stdin: &[u8]) -> (i32, String, String) {
        self.run_env(args, at, stdin, &[])
    }

    /// `run` with the extra environment variables `vars`.
    fn run_env(&self, args: &[&str], at: At, stdin: &[u8], vars: &[(&str, &str)]) -> (i32, String, String) {
        let home = self.home.path();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
        for (k, _) in std::env::vars_os() {
            if k.to_str().is_some_and(|k| k.starts_with("GIT_") || k.starts_with("ZYGO_")) {
                cmd.env_remove(k);
            }
        }
        common::scratch_home(&mut cmd, home);
        cmd.args(args)
            .current_dir(home)
            .env("GIT_CONFIG_GLOBAL", home.join(".gitconfig"))
            .env("NO_COLOR", "1")
            .env("ZYGO_NERD_FONT", "0")
            .env("COLUMNS", "200");
        if at.session {
            cmd.env("ZYGO_SESSION", "S1").env("ZYGO_SESSION_DIR", &self.dir);
        }
        if let Some(agent) = at.agent {
            cmd.env("ZYGO_AGENT", agent);
        }
        for (k, v) in vars {
            cmd.env(k, v);
        }
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        common::write_stdin(child.stdin.take().unwrap(), stdin);
        let out = child.wait_with_output().unwrap();
        (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
    }

    /// `zygo <line>`: (exit code, stdout, stderr).
    fn cli(&self, line: &str, at: At) -> (i32, String, String) {
        self.run(&line.split_whitespace().collect::<Vec<_>>(), at, b"")
    }

    /// `/zygo:<line>` through `zygo hook prompt`: the reply. The hook blocks the prompt, so the model never sees it.
    fn slash(&self, line: &str, at: At) -> String {
        let stdin = json!({ "hook_event_name": "UserPromptSubmit", "prompt": format!("/zygo:{line}") }).to_string();
        let (code, out, err) = self.run(&["hook", "prompt"], at, stdin.as_bytes());
        assert_eq!(code, 0, "{line}: {err}");
        let v: Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{line}: {e}: {out:?}"));
        assert_eq!(v["decision"], "block", "{line}: {out}");
        let reason = v["reason"].as_str().unwrap_or_else(|| panic!("{line}: {out}"));
        reason.strip_prefix("zygo: ").unwrap_or_else(|| panic!("{line}: {reason}")).to_string()
    }

    fn overrides(&self) -> Option<String> {
        std::fs::read_to_string(self.dir.join("overrides.json")).ok()
    }

    fn config(&self) -> String {
        std::fs::read_to_string(self.home.path().join("config.toml")).unwrap()
    }
}

fn ok(r: (i32, String, String)) -> String {
    assert_eq!(r.0, 0, "stderr: {}", r.2);
    assert_eq!(r.2, "", "stderr of a run that exits 0");
    r.1
}

/// SL§6.2, SL§13 item 5: `zygo statusline compact` and `zygo statusline verbose` give exit 2 and the line of SL§6.2,
/// in a session and outside one, with and without `--save`, and write nothing.
#[test]
fn twoline_cli_compact_and_verbose_exit_2() {
    let f = fx("", true);
    for at in [IN, OUT] {
        for line in ["statusline compact", "statusline verbose", "statusline verbose --save"] {
            assert_eq!(f.cli(line, at), (2, String::new(), REMOVED.to_string()), "{line}");
        }
    }
    assert_eq!(f.overrides(), None);
    assert_eq!(f.config(), "");
}

/// SL§6.2, D59 (k): `zygo help` shows `statusline default`; `zygo help statusline` shows the empty arguments text.
#[test]
fn twoline_cli_help_shows_statusline_default() {
    let f = fx("", true);
    let help = ok(f.cli("help", OUT));
    assert!(help.lines().any(|l| l == "statusline — Status line settings (now: default)"), "{help}");
    assert_eq!(ok(f.cli("help statusline", OUT)), "statusline\nStatus line settings\nscope: session, --save\nnow: default\n");
}

/// H§14 #33: `zygo help` lists `statusline`; `help statusline` shows its scope and the current value.
#[test]
#[ignore = "timing: the 4.5 s prompt hook deadline in the zygo binary"]
fn help_lists_statusline() {
    let f = fx("", true);
    let help = ok(f.cli("help", OUT));
    assert!(help.lines().any(|l| l == "statusline — Status line settings (now: default)"), "{help}");
    assert_eq!(ok(f.cli("help statusline", OUT)), "statusline\nStatus line settings\nscope: session, --save\nnow: default\n");
    for at in [IN, OUT] {
        assert_eq!(ok(f.cli("help statusline", at)).lines().last(), Some("now: default"));
    }
    assert!(f.slash("help", IN).lines().any(|l| l == "statusline — Status line settings (now: default)"));
    let top = ok(f.cli("--help", OUT));
    assert!(top.lines().any(|l| l.split_whitespace().next() == Some("statusline")), "{top}");
    let own = ok(f.cli("statusline --help", OUT));
    assert!(own.contains("--save"), "{own}");
}

/// H§14 #33: the embedded plugin has `commands/statusline.md`, and the skill names the verb.
#[test]
fn embedded_plugin_has_the_command_and_the_skill_names_it() {
    let files = zygo_plugins::embedded::files();
    let text = |name: &str| {
        let (_, b) = files.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{name} missing"));
        String::from_utf8(b.clone()).unwrap()
    };
    let t = text("commands/statusline.md");
    assert!(t.contains("description: \"Status line settings\""), "{t}");
    assert!(!t.contains("argument-hint"), "{t}");
    assert!(t.contains("zygo statusline $ARGUMENTS"), "{t}");
    let skill = text("skills/zygo-cli/SKILL.md");
    assert!(skill.contains("`zygo statusline` shows the status line settings"), "{skill}");
    assert!(!skill.contains("[compact|verbose]"), "{skill}");
}

/// Operator decision: an OpenCode session has the same verb and the same behavior as a Claude Code session.
#[test]
fn opencode_session_behaves_as_a_claude_code_session() {
    let f = fx("", true);
    assert_eq!(ok(f.cli("statusline", IN_OPENCODE)), "statusline default\n");
    assert_eq!(ok(f.cli("statusline", OUT_OPENCODE)), "statusline default\n");
    assert_eq!(f.cli("statusline verbose", IN_OPENCODE), (2, String::new(), REMOVED.to_string()));
    assert_eq!(f.cli("statusline compact --save", IN_OPENCODE), (2, String::new(), REMOVED.to_string()));
    assert_eq!(f.cli("statusline verbose", OUT_OPENCODE), (2, String::new(), REMOVED.to_string()));
    assert_eq!(f.cli("statusline wide", IN_OPENCODE), (2, String::new(), REMOVED.to_string()));
    assert_eq!(f.overrides(), None);
    assert_eq!(f.config(), "");
}

/// A user config that does not load changes nothing: an argument gives the line of SL§6.2 before any read, and the
/// read form needs no config.
#[test]
fn broken_user_config_stops_a_change_before_any_write() {
    let f = fx("[statusline\n", true);
    assert_eq!(f.cli("statusline verbose", IN), (2, String::new(), REMOVED.to_string()));
    assert_eq!(f.overrides(), None);
    assert_eq!(f.config(), "[statusline\n");
    assert_eq!(ok(f.cli("statusline", IN)), "statusline default\n");
}

/// UP-3 (K§6.5.5; D38): `zygo hook statusline` gives `collect` the semver compare of `zygo update`. A plain release
/// newer than the view's version shows; a pre-release of the view's own version is older by semver precedence and
/// does not show (a compare by number parts only would call it newer or equal, not older).
#[test]
#[ignore = "timing: the 3 s statusline hook bound in the zygo binary"]
fn update_segment_hook_uses_the_semver_compare() {
    for (latest, running, shown) in [("0.5.0", "0.4.5", true), ("0.5.0-rc.1", "0.5.0", false)] {
        let f = fx("", false);
        let sd = SessionDir::new(f.dir.clone());
        SessionView { session: "S1".into(), zygo_version: Some(running.into()), ..Default::default() }.save(&sd).unwrap();
        let home = f.home.path();
        let cache = if cfg!(windows) { home.join("zygo").join("cache") } else { home.join(".cache/zygo") };
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("update.json"), json!({ "latest": latest }).to_string()).unwrap();
        let (code, out, err) = f.run(&["hook", "statusline"], IN, b"{}");
        assert_eq!((code, err.as_str()), (0, ""), "{latest} vs {running}");
        assert_eq!(out.contains(&format!("update {latest}")), shown, "{latest} vs {running}: {out:?}");
        assert!(out.contains("zygo"), "no HUD: {out:?}");
    }
}

/// SL-D6 rule 1 (SL-3): `line2 = "no"` gives the `config check` error with the path `statusline.line2`.
#[test]
fn slset_config_check_gives_the_statusline_line2_error() {
    let f = fx("[statusline]\nline2 = \"no\"\n", false);
    let (code, out, _) = f.cli("config check", OUT);
    assert_eq!(code, zygo_core::exit::ExitCode::ConfigInvalid as i32, "{out}");
    assert!(out.lines().any(|l| l == "error: statusline.line2: expected a boolean"), "{out}");
}

/// SL§13 item 34 through the binary (SL-3): `line2` false in `view.json` gives one line; `line2` true in
/// `overrides.json` over it gives two; no stderr line.
#[test]
#[ignore = "timing: the 3 s statusline hook bound in the zygo binary"]
fn hook_statusline_takes_line2_from_the_overrides_then_the_view() {
    let f = fx("", false);
    let sd = SessionDir::new(f.dir.clone());
    SessionView { session: "S1".into(), statusline: Some(json!({ "line2": false })), ..Default::default() }.save(&sd).unwrap();
    for (overrides, lines) in [(None, 1), (Some(json!({ "statusline": { "line2": true } })), 2)] {
        if let Some(o) = overrides {
            std::fs::write(sd.overrides_json(), o.to_string()).unwrap();
        }
        let (code, out, err) = f.run_env(&["hook", "statusline"], IN, b"{}", &[("ZYGO_TEST_LINE2", "plan x")]);
        assert_eq!((code, err.as_str(), out.lines().count()), (0, "", lines), "{out:?}");
    }
}
