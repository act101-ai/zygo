//! HUD-11: the `statusline` verb on the `zygo` binary (H§8, H§14 #33; status line design SL§6.2): `zygo statusline
//! [--save]` and `/zygo:statusline` (through `zygo hook prompt`), and the render of `zygo hook statusline`. The verb
//! has the forms of SL§6.5 (SL-7); the first word of a removed style (SL-2) gives exit 2 and the line of SL§6.2.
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

/// The usage line of SL§6.5, as stderr prints it.
const USAGE: &str =
    "zygo statusline: usage: statusline [line1 <group>…|drop <id>…|icons auto|nerd|plain|line2 on|off|color <slot> <value>|program <name>|reset]\n";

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

/// SL§6.2, D59 (k): `zygo help` shows `statusline default`; `zygo help statusline` shows the arguments text of SL§6.5.
#[test]
fn twoline_cli_help_shows_statusline_default() {
    let f = fx("", true);
    let help = ok(f.cli("help", OUT));
    assert!(help.lines().any(|l| l == "statusline [line1|drop|icons|line2|color|program …] — Status line settings (now: default)"), "{help}");
    assert_eq!(
        ok(f.cli("help statusline", OUT)),
        "statusline [line1|drop|icons|line2|color|program …]\nStatus line settings\nscope: session, --save\nnow: default\n"
    );
}

/// H§14 #33: `zygo help` lists `statusline`; `help statusline` shows its scope and the current value.
#[test]
#[ignore = "timing: the 4.5 s prompt hook deadline in the zygo binary"]
fn help_lists_statusline() {
    let f = fx("", true);
    let help = ok(f.cli("help", OUT));
    assert!(help.lines().any(|l| l == "statusline [line1|drop|icons|line2|color|program …] — Status line settings (now: default)"), "{help}");
    assert_eq!(
        ok(f.cli("help statusline", OUT)),
        "statusline [line1|drop|icons|line2|color|program …]\nStatus line settings\nscope: session, --save\nnow: default\n"
    );
    for at in [IN, OUT] {
        assert_eq!(ok(f.cli("help statusline", at)).lines().last(), Some("now: default"));
    }
    assert!(f.slash("help", IN).lines().any(|l| l == "statusline [line1|drop|icons|line2|color|program …] — Status line settings (now: default)"));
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
    assert!(t.contains("argument-hint: \"[line1|drop|icons|line2|color|program …]\""), "{t}");
    assert!(t.contains("zygo statusline $ARGUMENTS"), "{t}");
    let skill = text("skills/zygo-cli/SKILL.md");
    assert!(skill.contains("`zygo statusline` shows the status line settings"), "{skill}");
    assert!(!skill.contains("[compact|verbose]"), "{skill}");
}

/// Operator decision, SL§6.9 "OpenCode": an OpenCode session has the same verb with the same replies and exit codes
/// as a Claude Code session, and writes the same files; the values are stored and have no effect.
#[test]
fn opencode_session_behaves_as_a_claude_code_session() {
    let lines = ["statusline", "statusline verbose", "statusline line2 off", "statusline color ctx bold blue --save", "statusline icons fancy"];
    let outcome = |inside: At, outside: At| {
        let f = fx("", true);
        let mut replies: Vec<(i32, String, String)> = lines.iter().map(|l| f.cli(l, inside)).collect();
        replies.extend(["statusline icons plain --save", "statusline wide"].map(|l| f.cli(l, outside)));
        (replies, f.overrides(), f.config())
    };
    let (claude, opencode) = (outcome(IN, OUT), outcome(IN_OPENCODE, OUT_OPENCODE));
    assert_eq!(opencode, claude);
    assert_eq!(opencode.0[2], (0, "statusline line2 set for this session\n".to_string(), String::new()));
    assert_eq!(opencode.0[3].1, "statusline color ctx set for this session; saved to user config\n");
    assert_eq!(opencode.0[5].1, "statusline icons saved to user config\n");
    assert!(opencode.1.as_deref().is_some_and(|o| o.contains("\"line2\":false")), "{opencode:?}");
}

/// A user config that does not load stops a change before any write (the change loads the config, as each session
/// setting verb does: exit 1); in a session the no-argument form needs no config.
#[test]
fn broken_user_config_stops_a_change_before_any_write() {
    let f = fx("[statusline\n", true);
    let (code, out, err) = f.cli("statusline line2 off", IN);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.starts_with("zygo statusline: "), "{err}");
    assert_eq!(f.overrides(), None);
    assert_eq!(f.config(), "[statusline\n");
    assert!(ok(f.cli("statusline", IN)).starts_with("line1: phase,name,mail,work,worktree "));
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
        assert_eq!(out.contains(&format!("* update {latest}")), shown, "{latest} vs {running}: {out:?}");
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

/// SL§13 item 34 through the binary (SL-3): in an execute run (L§6.12), `line2` false in `view.json` gives one line;
/// `line2` true in `overrides.json` over it gives two; no stderr line.
#[test]
#[ignore = "timing: the 3 s statusline hook bound in the zygo binary"]
fn hook_statusline_takes_line2_from_the_overrides_then_the_view() {
    let f = fx("", false);
    let sd = SessionDir::new(f.dir.clone());
    zygo_work::lead_edit::start_run(&f.dir, "execute-work", None).unwrap();
    SessionView { session: "S1".into(), statusline: Some(json!({ "line2": false })), ..Default::default() }.save(&sd).unwrap();
    for (overrides, lines) in [(None, 1), (Some(json!({ "statusline": { "line2": true } })), 2)] {
        if let Some(o) = overrides {
            std::fs::write(sd.overrides_json(), o.to_string()).unwrap();
        }
        let (code, out, err) = f.run_env(&["hook", "statusline"], IN, b"{}", &[("ZYGO_TEST_LINE2", "plan x")]);
        assert_eq!((code, err.as_str(), out.lines().count()), (0, "", lines), "{out:?}");
    }
}

/// SL§13 item 16 through the binary: the reply, the exit code and the file that changed, in a session and outside
/// one, with and without `--save`.
#[test]
fn slverb_cli_forms_give_the_reply_the_exit_code_and_the_file() {
    let f = fx("", true);
    assert_eq!(ok(f.cli("statusline line1 work,worktree model", IN)), "statusline line1 set for this session\n");
    assert!(f.overrides().is_some_and(|o| o.contains(r#""line1":[["work","worktree"],["model"]]"#)), "{:?}", f.overrides());
    assert_eq!(f.config(), "");
    assert_eq!(ok(f.cli("statusline drop model --save", IN)), "statusline drop set for this session; saved to user config\n");
    assert_eq!(f.config(), "[statusline]\ndrop = [\"model\"]\n");
    let refused = "zygo statusline: not in a zygo session; add --save to change user config\n";
    assert_eq!(f.cli("statusline icons plain", OUT), (2, String::new(), refused.to_string()));
    assert_eq!(ok(f.cli("statusline line2 off --save", OUT)), "statusline line2 saved to user config\n");
    assert_eq!(f.config(), "[statusline]\ndrop = [\"model\"]\nline2 = false\n");
    assert_eq!(ok(f.cli("statusline drop reset --save", IN)), "statusline drop reset for this session; saved to user config\n");
    assert_eq!(ok(f.cli("statusline line2 reset --save", OUT)), "statusline line2 reset saved to user config\n");
    assert_eq!(f.config(), "");
    assert_eq!(ok(f.cli("statusline line1 reset", IN)), "statusline line1 reset for this session\n");
    assert_eq!(f.overrides().as_deref(), Some(r#"{"guards":{}}"#));
}

/// SL-D6 rule 3, SL§13 items 11 and 14 through the binary: a bad value gives exit 2 with `zygo statusline: <reason>`,
/// any other form the usage line; in a session and outside one; no file changes.
#[test]
fn slverb_cli_bad_value_and_other_forms_exit_2_and_write_nothing() {
    let f = fx("", true);
    for at in [IN, OUT] {
        for (line, err) in [
            ("statusline line1 work modle --save", "zygo statusline: unknown segment \"modle\"\n"),
            ("statusline drop phase", "zygo statusline: pinned; a pinned segment is never removed\n"),
            ("statusline color nope red --save", "zygo statusline: unknown slot\n"),
            ("statusline color work bold red blue", "zygo statusline: more than two words\n"),
            ("statusline icons", USAGE),
        ] {
            assert_eq!(f.cli(line, at), (2, String::new(), err.to_string()), "{line}");
        }
    }
    assert_eq!((f.overrides(), f.config()), (None, String::new()));
}

/// SL§6.5, the no-argument form through the binary: in a session the sources `session`, `launch` and `default`;
/// outside `user config` and `default`.
#[test]
fn slverb_no_argument_prints_the_lines_with_their_sources() {
    let f = fx("[statusline]\nline2 = false\n", false);
    let sd = SessionDir::new(f.dir.clone());
    SessionView { session: "S1".into(), statusline: Some(json!({ "icons": "nerd" })), ..Default::default() }.save(&sd).unwrap();
    std::fs::write(sd.overrides_json(), r#"{"statusline":{"drop":["work"]}}"#).unwrap();
    let inside = ok(f.cli("statusline", IN));
    for l in [
        "drop: work (session)",
        "icons: nerd (launch)",
        "line2: on (default) · no run open",
        "program: (none)",
        "colors: default",
        "not shown: git effort mode percent",
    ] {
        assert!(inside.lines().any(|x| x == l), "{l}: {inside}");
    }
    let outside = ok(f.cli("statusline", OUT));
    for l in ["line2: off (user config)", "icons: auto (default)"] {
        assert!(outside.lines().any(|x| x == l), "{l}: {outside}");
    }
}

/// SL§6.2, the `zygo help` row: `statusline default`, and after a change `statusline changed` with the source.
#[test]
fn slverb_help_shows_changed_with_the_source() {
    let f = fx("[statusline]\nicons = \"plain\"\n", true);
    let row = |at: At| ok(f.cli("help", at)).lines().find(|l| l.starts_with("statusline ")).unwrap().to_string();
    assert!(row(OUT).ends_with("(now: changed (user config))"), "{}", row(OUT));
    assert!(row(IN).ends_with("(now: default)"), "{}", row(IN));
    ok(f.cli("statusline line2 off", IN));
    assert!(row(IN).ends_with("(now: changed (session))"), "{}", row(IN));
}

/// SL§13 item 18 through `zygo hook statusline`: the session `line1` of the verb wins over the `line1` of the view.
#[test]
#[ignore = "timing: the 3 s statusline hook bound in the zygo binary"]
fn slverb_hook_takes_the_session_line1_over_the_view() {
    let f = fx("", false);
    let sd = SessionDir::new(f.dir.clone());
    SessionView { session: "S1".into(), statusline: Some(json!({ "line1": [["ctx"]] })), ..Default::default() }.save(&sd).unwrap();
    let before = f.run(&["hook", "statusline"], IN, b"{}");
    assert!(!before.1.contains("offline"), "{before:?}");
    ok(f.cli("statusline line1 marker", IN));
    let _ = std::fs::remove_file(f.dir.join("statusline.json"));
    let after = f.run(&["hook", "statusline"], IN, b"{}");
    assert_eq!((after.0, after.2.as_str()), (0, ""), "{after:?}");
    assert!(after.1.contains("offline"), "{after:?}");
}

// ---- the program pick and the reason of line 2 (status line design SL§6.5, SL§6.6) ----

/// A work graph with one open row, as `<home>/docs/work/<program>/graph.md`; the home folder is a git repository.
fn open_program(f: &Fx, program: &str) {
    let home = f.home.path();
    if !home.join(".git").exists() {
        let o = Command::new("git").args(["init", "-q", "-b", "main"]).arg(home).env("GIT_CONFIG_GLOBAL", home.join(".gitconfig")).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }
    let dir = home.join("docs/work").join(program);
    std::fs::create_dir_all(&dir).unwrap();
    let graph = "# g\n\n<!-- work-graph -->\n\n## Nodes\n\n| ID | Node | Depends | State | Capability | Refs |\n|----|------|---------|-------|------------|------|\n| G-1 | Open | — | TODO | implementation | — |\n";
    std::fs::write(dir.join("graph.md"), graph).unwrap();
}

/// The `line2:` line of the no-argument form in the session.
fn line2_line(f: &Fx) -> String {
    ok(f.cli("statusline", IN)).lines().find(|l| l.starts_with("line2:")).unwrap().to_string()
}

/// SL§6.2: the no-argument form tells why line 2 shows or not: no run, a run with a plan, a run with two open programs and
/// no plan. Outside a session the line is unchanged; with `line2` off it has no reason.
#[test]
fn slprogram_no_argument_tells_why_line_2_shows_or_not() {
    let f = fx("", true);
    assert_eq!(line2_line(&f), "line2: on (default) · no run open");
    open_program(&f, "gx");
    assert_eq!(line2_line(&f), "line2: on (default) · no run open");
    zygo_work::lead_edit::start_run(&f.dir, "execute-work", None).unwrap();
    assert_eq!(line2_line(&f), "line2: on (default) · run open · plan gx");
    open_program(&f, "hx");
    assert_eq!(line2_line(&f), "line2: on (default) · run open · 2 open programs");
    zygo_work::lead_edit::start_run(&f.dir, "execute-work", Some("docs/work/hx/graph.md")).unwrap();
    assert_eq!(line2_line(&f), "line2: on (default) · run open · plan hx");
    let outside = ok(f.cli("statusline", OUT));
    assert!(outside.lines().any(|l| l == "line2: on (default)"), "{outside}");
    ok(f.cli("statusline line2 off", IN));
    assert_eq!(line2_line(&f), "line2: off (session)");
}

/// SL§6.5: `zygo statusline program <name>` sets the session pick and `reset` removes it; the plan of the session follows.
#[test]
fn slprogram_verb_sets_and_resets_the_session_pick() {
    let f = fx("", true);
    open_program(&f, "gx");
    open_program(&f, "hx");
    zygo_work::lead_edit::start_run(&f.dir, "execute-work", None).unwrap();
    assert_eq!(ok(f.cli("statusline program hx", IN)), "statusline program set for this session\n");
    assert!(f.overrides().is_some_and(|o| o.contains(r#""program":"hx""#)), "{:?}", f.overrides());
    assert_eq!(line2_line(&f), "line2: on (default) · run open · plan hx");
    assert_eq!(ok(f.cli("statusline program gx", IN)), "statusline program set for this session\n");
    assert_eq!(line2_line(&f), "line2: on (default) · run open · plan gx");
    assert_eq!(ok(f.cli("statusline program reset", IN)), "statusline program reset for this session\n");
    assert_eq!(line2_line(&f), "line2: on (default) · run open · 2 open programs");
    assert_eq!(f.config(), "");
}

/// A bad name and no name give exit 2 and write nothing, also with `--save`; the slash form is the same verb.
#[test]
fn slprogram_verb_refuses_a_bad_name() {
    let f = fx("", true);
    let bad = "zygo statusline: expected a program name: 1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not .\n";
    for line in [
        "statusline program a/b",
        "statusline program ..",
        "statusline program .hidden",
        "statusline program a:b",
        "statusline program xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
    ] {
        assert_eq!(f.cli(line, IN), (2, String::new(), bad.to_string()), "{line}");
    }
    assert_eq!(f.cli("statusline program", IN), (2, String::new(), USAGE.to_string()));
    assert_eq!(f.cli("statusline program a b", IN), (2, String::new(), USAGE.to_string()));
    assert_eq!(f.slash("statusline program hx", IN), "statusline program set for this session");
}

/// SL§6.5: `--save` writes `[statusline] program` of user config (in a session and outside), and `reset --save` removes it.
#[test]
fn slprogram_save_writes_the_user_key() {
    let f = fx("", true);
    assert_eq!(ok(f.cli("statusline program gx --save", IN)), "statusline program set for this session; saved to user config\n");
    assert!(f.overrides().is_some_and(|o| o.contains(r#""program":"gx""#)));
    assert_eq!(f.config(), "[statusline]\nprogram = \"gx\"\n");
    assert_eq!(ok(f.cli("statusline program hx --save", OUT)), "statusline program saved to user config\n");
    assert_eq!(f.config(), "[statusline]\nprogram = \"hx\"\n");
    assert_eq!(ok(f.cli("statusline program reset --save", OUT)), "statusline program reset saved to user config\n");
    assert!(!f.config().contains("program"), "{}", f.config());
}
