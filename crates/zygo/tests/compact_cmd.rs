//! N28 acceptance (§20 #17): the `/zygo:` dispatcher, `compact`, `help`, `status` and the status line, slash and CLI.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_config::{load, LoadContext};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::verbs::VERB_SPECS;
use zygo_core::Agent;
use zygo_proxy::client::{SessionClient, WindowArg};
use zygo_proxy::session::SessionRequest;
use zygo_proxy::{Proxy, ProxyHandle};

mod common;
mod dead_port;
#[cfg(unix)]
mod member_fixture;
#[cfg(unix)]
use member_fixture as mf;

fn home() -> TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("config.toml"), "").unwrap();
    d
}

/// The `Paths` that `Paths::from_env` gives for `HOME=LOCALAPPDATA=APPDATA=home`, `ZYGO_CONFIG=home/config.toml`.
fn paths(home: &Path) -> Paths {
    #[cfg(unix)]
    let (cache_dir, data_dir) = (home.join(".cache/zygo"), home.join(".local/share/zygo"));
    #[cfg(windows)]
    let (cache_dir, data_dir) = (home.join("zygo").join("cache"), home.join("zygo"));
    Paths {
        config_file: home.join("config.toml"),
        sessions_dir: cache_dir.join("sessions"),
        marketplaces_dir: cache_dir.join("marketplaces"),
        plugin_store: data_dir.join("plugins"),
        approvals_file: data_dir.join("approvals.toml"),
        usage_db: data_dir.join("usage.db"),
        cache_dir,
        data_dir,
    }
}

/// A live loopback proxy with one session (work `ENG-42`, soft window 800k); returns the session id and its dir.
fn proxy(home: &Path) -> (ProxyHandle, String, PathBuf) {
    let mut m = load(&LoadContext { paths: paths(home), repo: None, team: None }).unwrap();
    m.config.catalog.0.iter_mut().find(|r| r.id == "claude-opus-5-5").unwrap().soft_context_window = Some(800_000);
    let h = Proxy::start_local(Arc::new(m)).unwrap();
    let g = h
        .create_session(SessionRequest {
            agent: "claude-code".parse::<Agent>().unwrap(),
            agent_version: "2.1.328".into(),
            profile: None,
            passthrough: false,
            repo: None,
            work: Some("ENG-42".into()),
            stored_values: vec![],
            known_plugins: Default::default(),
        })
        .unwrap();
    let dir = paths(home).sessions_dir.join(&g.session);
    let sd = SessionDir::new(dir.clone());
    sd.create().unwrap();
    sd.write_token(&g.token).unwrap();
    std::fs::write(sd.url(), h.url().as_str()).unwrap();
    (h, g.session, dir)
}

/// A session dir `id` whose url is a closed loopback port.
fn dead_session(home: &Path, id: &str) -> PathBuf {
    let dir = paths(home).sessions_dir.join(id);
    let sd = SessionDir::new(dir.clone());
    sd.create().unwrap();
    sd.write_token("t").unwrap();
    std::fs::write(sd.url(), dead_port::closed_url()).unwrap();
    dir
}

/// Session environment of one child: `ZYGO_SESSION`, `ZYGO_SESSION_DIR`, `ZYGO_AGENT`; `None` removes the name.
#[derive(Default, Clone)]
struct Env<'a> {
    session: Option<&'a str>,
    dir: Option<&'a Path>,
    agent: Option<&'a str>,
    /// Sets `ZYGO_TEST_STATUSLINE_BLOCK`: the status line's fetch blocks (feature `test-hooks`).
    block_fetch: bool,
    /// Sets `NO_COLOR=1`; else `NO_COLOR` is removed.
    no_color: bool,
    /// The fixed environment of a status line run: Nerd icons, 256 colors, `COLUMNS=200`, no `ZYGO_WORK`, no
    /// `ZYGO_URL`, and on unix no controlling terminal (so `/dev/tty` gives no width).
    hud: bool,
    /// More variables of the child.
    vars: &'a [(&'a str, &'a str)],
}

fn zygo(home: &Path, args: &[&str], env: &Env, stdin: &[u8]) -> (i32, String, String) {
    let mut child = spawn_zygo(home, args, env);
    common::write_stdin(child.stdin.take().unwrap(), stdin);
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

/// `zygo <args>` in `home` with `env`, all three streams piped; the caller feeds stdin.
fn spawn_zygo(home: &Path, args: &[&str], env: &Env) -> std::process::Child {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    cmd.args(args)
        .current_dir(home)
        .env("HOME", home)
        .env("LOCALAPPDATA", home)
        .env("APPDATA", home)
        .env("ZYGO_CONFIG", home.join("config.toml"));
    for (k, v) in [("ZYGO_SESSION", env.session.map(Path::new)), ("ZYGO_SESSION_DIR", env.dir), ("ZYGO_AGENT", env.agent.map(Path::new))] {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    if env.no_color {
        cmd.env("NO_COLOR", "1");
    } else {
        cmd.env_remove("NO_COLOR");
    }
    if env.block_fetch {
        cmd.env("ZYGO_TEST_STATUSLINE_BLOCK", "1");
    } else {
        cmd.env_remove("ZYGO_TEST_STATUSLINE_BLOCK");
    }
    if env.hud {
        cmd.env("ZYGO_NERD_FONT", "1").env("TERM", "xterm-256color").env("COLUMNS", "200");
        for name in ["COLORTERM", "WT_SESSION", "TERM_PROGRAM", "ZYGO_WORK", "ZYGO_URL"] {
            cmd.env_remove(name);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // SAFETY: `setsid` is async-signal-safe and touches no memory of this process; the child has no
            // controlling terminal after it.
            unsafe {
                cmd.pre_exec(|| {
                    libc::setsid();
                    Ok(())
                });
            }
        }
    }
    cmd.env_remove("ZYGO_WORKSPACE");
    cmd.envs(env.vars.iter().copied());
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
}

/// `zygo hook prompt` with `line` as the prompt; asserts exit 0 and returns stdout.
fn hook_prompt(home: &Path, env: &Env, line: &str) -> String {
    let stdin = json!({ "hook_event_name": "UserPromptSubmit", "prompt": line }).to_string();
    let (code, out, _) = zygo(home, &["hook", "prompt"], env, stdin.as_bytes());
    assert_eq!(code, 0);
    out
}

fn block(text: &str) -> Value {
    json!({
        "decision": "block",
        "reason": format!("zygo: {text}"),
        "hookSpecificOutput": { "hookEventName": "UserPromptSubmit", "suppressOriginalPrompt": true }
    })
}

fn parsed(out: &str) -> Value {
    serde_json::from_str(out).unwrap_or_else(|e| panic!("{e}: {out:?}"))
}

/// The block reason without its `zygo: ` prefix.
fn reason(out: &str) -> String {
    let v = parsed(out);
    v["reason"].as_str().unwrap().strip_prefix("zygo: ").unwrap().to_string()
}

fn compact_of(h: &ProxyHandle, id: &str) -> Option<WindowArg> {
    h.session(id).unwrap().status().compact
}

/// TF-1: a child that exits before it reads stdin closes the pipe; the write then gets `BrokenPipe`, which
/// `write_stdin` ignores. The child is reaped before the write, so the write cannot race the exit.
#[test]
fn stdin_write_to_an_exited_child_is_not_an_error() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_zygo"))
        .arg("--version")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    child.wait().unwrap();
    common::write_stdin(stdin, &vec![b'x'; 1 << 20]);
}

/// TF-1: `write_stdin` ignores `BrokenPipe` and only that error; any other write error panics.
#[test]
#[should_panic(expected = "write to the child's stdin")]
fn stdin_write_error_other_than_broken_pipe_panics() {
    struct Failing;
    impl std::io::Write for Failing {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("not a broken pipe")) // ErrorKind::Other
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    common::write_stdin(Failing, b"x");
}

#[test]
#[ignore = "timing: the 4.5 s slash hook deadline (zygo hook prompt)"]
fn slash_compact_600k_sets_the_override() {
    let d = home();
    let (h, id, dir) = proxy(d.path());
    let env = Env { session: Some(&id), dir: Some(&dir), agent: None, ..Default::default() };
    assert_eq!(parsed(&hook_prompt(d.path(), &env, "/zygo:compact 600k")), block("compact 600k for this session"));
    assert_eq!(compact_of(&h, &id), Some(WindowArg::Tokens(600_000)));
}

#[test]
#[ignore = "timing: the 4.5 s slash hook deadline (zygo hook prompt)"]
fn slash_off_disables_and_on_clears() {
    let d = home();
    let (h, id, dir) = proxy(d.path());
    let env = Env { session: Some(&id), dir: Some(&dir), agent: None, ..Default::default() };
    assert_eq!(parsed(&hook_prompt(d.path(), &env, "/zygo:compact off")), block("compact off for this session"));
    let s = h.session(&id).unwrap().status();
    assert_eq!((s.compact, s.effective_window), (Some(WindowArg::Off), None));
    assert_eq!((s.model.as_deref(), s.context_window, s.threshold), (Some("claude-opus-5-5"), Some(1_000_000), None));
    assert_eq!(parsed(&hook_prompt(d.path(), &env, "/zygo:compact on")), block("compact on for this session"));
    let s = h.session(&id).unwrap().status();
    assert_eq!((s.compact, s.effective_window), (None, Some(800_000)));
    assert_eq!((s.model.as_deref(), s.context_window, s.threshold), (Some("claude-opus-5-5"), Some(1_000_000), Some(800_000)));
}

#[test]
#[ignore = "timing: the 4.5 s slash hook deadline (zygo hook prompt); the 10 s session proxy client timeout in the zygo binary"]
fn cli_and_slash_same_reply_and_effect() {
    let d = home();
    let (h, id, dir) = proxy(d.path());
    let env = Env { session: Some(&id), dir: Some(&dir), agent: None, ..Default::default() };
    for a in ["600k", "off", "on"] {
        assert_eq!(parsed(&hook_prompt(d.path(), &env, &format!("/zygo:compact {a}"))), block(&format!("compact {a} for this session")));
        let slash = compact_of(&h, &id);
        // Reset so that the CLI run must make the change itself.
        SessionClient::from_session_dir(&dir).unwrap().set_compact(WindowArg::Tokens(5_000_000)).unwrap();
        let (code, out, err) = zygo(d.path(), &["compact", a], &env, b"");
        assert_eq!((code, out.as_str(), err.as_str()), (0, format!("compact {a} for this session\n").as_str(), ""));
        assert_eq!(compact_of(&h, &id), slash, "{a}");
    }
    let (code, _, err) = zygo(d.path(), &["compact", "600x"], &env, b"");
    assert_eq!(code, 2);
    let t = reason(&hook_prompt(d.path(), &env, "/zygo:compact 600x"));
    assert!(t.starts_with("compact failed: bad value `600x`"), "{t}");
    assert_eq!(err, format!("{t}\n"));
    // `help` outside a session: same text. Inside one the CLI hides the window value (D6, C7), the slash form shows it.
    let (code, out, _) = zygo(d.path(), &["help", "compact"], &Env::default(), b"");
    assert_eq!(code, 0);
    let t = reason(&hook_prompt(d.path(), &Env::default(), "/zygo:help compact"));
    assert_eq!(out, format!("{t}\n"));
    let t = reason(&hook_prompt(d.path(), &env, "/zygo:help compact"));
    assert!(t.contains("now: on"), "{t}");
}

#[test]
#[ignore = "timing: the 4.5 s slash hook deadline (zygo hook prompt); the 10 s session proxy client timeout in the zygo binary"]
fn cli_in_the_agent_shell_hides_the_window() {
    let d = home();
    let (_h, id, dir) = proxy(d.path());
    SessionClient::from_session_dir(&dir).unwrap().set_compact(WindowArg::Tokens(600_000)).unwrap();
    let env = Env { session: Some(&id), dir: Some(&dir), agent: None, ..Default::default() };
    let (c1, status, _) = zygo(d.path(), &["status"], &env, b"");
    let (c2, help, _) = zygo(d.path(), &["help"], &env, b"");
    assert_eq!((c1, c2), (0, 0));
    assert!(status.lines().any(|l| l == "compact: override set"), "{status}");
    assert!(status.lines().any(|l| l == "context: -"), "{status}");
    assert!(help.contains("(now: override set)"), "{help}");
    for t in [&status, &help] {
        assert!(!t.contains("600k") && !t.contains("800k"), "{t}");
    }
    let status = reason(&hook_prompt(d.path(), &env, "/zygo:status"));
    let help = reason(&hook_prompt(d.path(), &env, "/zygo:help"));
    assert!(status.lines().any(|l| l == "compact: 600k"), "{status}");
    assert!(status.lines().any(|l| l == "context: -/600k"), "{status}");
    assert!(help.contains("(now: 600k)"), "{help}");
}

/// H§14 #18, AU26: `zygo status` and `/zygo:status` of a live session print the trimmed bytes as estimated tokens
/// (92,160 bytes → `23k tok`) and the session spend; outside a session there is no `spend:` line.
#[test]
#[ignore = "timing: the 4.5 s slash hook deadline (zygo hook prompt); the 10 s session proxy client timeout in the zygo binary"]
fn h14_18_status_prints_trimmed_tokens_and_spend() {
    let d = home();
    let (_h, id, dir) = proxy(d.path());
    let env = Env { session: Some(&id), dir: Some(&dir), agent: None, ..Default::default() };
    let both = |want: &str| {
        let (code, cli, err) = zygo(d.path(), &["status"], &env, b"");
        assert_eq!(code, 0, "{err}");
        let slash = reason(&hook_prompt(d.path(), &env, "/zygo:status"));
        for out in [&cli, &slash] {
            assert!(out.trim_end().ends_with(want), "{out}");
            assert!(!out.contains("bytes"), "{out}");
        }
    };
    // No usage store yet: the count is not known. No request yet: `$0.00` (AU15).
    both("\nsavings: cache -, trimmed - tok\nspend: $0.00");
    let store = zygo_usage::Store::open(&paths(d.path()).usage_db).unwrap();
    store.insert_trim(&zygo_usage::TrimRow { session: id.clone(), stored_bytes: 100_000, view_bytes: 7_840, ..Default::default() }).unwrap();
    store.insert_trim(&zygo_usage::TrimRow { session: "other".into(), stored_bytes: 4_000, ..Default::default() }).unwrap();
    both("\nsavings: cache -, trimmed 23k tok\nspend: $0.00");
    let (code, out, _) = zygo(d.path(), &["status"], &Env::default(), b"");
    assert_eq!(code, 0);
    assert!(!out.contains("spend:") && !out.contains("savings:"), "{out}");
}

#[test]
#[ignore = "timing: the 10 s session proxy client timeout in the zygo binary"]
fn cli_with_only_the_session_dir_hides_the_window() {
    let d = home();
    let (_h, _id, dir) = proxy(d.path());
    SessionClient::from_session_dir(&dir).unwrap().set_compact(WindowArg::Tokens(600_000)).unwrap();
    let env = Env { session: None, dir: Some(&dir), agent: None, ..Default::default() };
    let (c1, status, _) = zygo(d.path(), &["status"], &env, b"");
    let (c2, help, _) = zygo(d.path(), &["help"], &env, b"");
    assert_eq!((c1, c2), (0, 0));
    assert!(status.lines().any(|l| l == "compact: override set"), "{status}");
    assert!(help.contains("(now: override set)"), "{help}");
    for t in [&status, &help] {
        assert!(!t.contains("600k") && !t.contains("800k"), "{t}");
    }
}

#[test]
#[ignore = "timing: the 4.5 s slash hook deadline (zygo hook prompt)"]
fn unknown_verb_blocks_with_the_help_text() {
    let d = home();
    let env = Env::default();
    let unknown = reason(&hook_prompt(d.path(), &env, "/zygo:frob x"));
    let help = reason(&hook_prompt(d.path(), &env, "/zygo:help"));
    assert_eq!(unknown, help);
    let lines: Vec<&str> = help.lines().collect();
    assert_eq!(lines.len(), 1 + VERB_SPECS.len(), "{help}");
    for (i, s) in VERB_SPECS.iter().enumerate() {
        assert!(lines[i + 1].starts_with(s.name), "{}", lines[i + 1]);
    }
}

#[test]
fn cli_compact_exit_codes() {
    let d = home();
    let (h, id, dir) = proxy(d.path());
    let env = Env { session: Some(&id), dir: Some(&dir), agent: Some("opencode"), ..Default::default() };
    let (code, _, err) = zygo(d.path(), &["compact", "600k"], &env, b"");
    assert_eq!((code, err.as_str()), (2, "OpenCode reads its window at start; relaunch with zygo opencode --compact <n>\n"));
    assert_eq!(compact_of(&h, &id), None);

    let env = Env { session: Some(&id), dir: Some(&dir), agent: None, ..Default::default() };
    assert_eq!(zygo(d.path(), &["compact", "600x"], &env, b"").0, 2);
    assert_eq!(zygo(d.path(), &["compact", "600k"], &Env::default(), b"").0, 2);
    dead_session(d.path(), "S2");
    let (code, _, err) = zygo(d.path(), &["compact", "600k", "--session", "S2"], &Env::default(), b"");
    assert_eq!(code, 12);
    assert!(err.starts_with("compact failed: zygo proxy unreachable"), "{err}");
    assert_eq!(zygo(d.path(), &["compact", "600k", "--save"], &env, b"").0, 2);
    assert_eq!(compact_of(&h, &id), None);
}

#[test]
#[ignore = "timing: the 4.5 s slash hook deadline (zygo hook prompt)"]
fn slash_failure_blocks_with_compact_failed() {
    let d = home();
    let dir = dead_session(d.path(), "S3");
    let env = Env { session: Some("S3"), dir: Some(&dir), agent: None, ..Default::default() };
    let out = hook_prompt(d.path(), &env, "/zygo:compact 600k");
    let r = parsed(&out)["reason"].as_str().unwrap().to_string();
    assert!(r.starts_with("zygo: compact failed: zygo proxy unreachable"), "{r}");
}

const HUD_LOGO: &str = "\u{1d607}\u{1d606}\u{1d5f4}\u{1d5fc}";
const HUD_MODEL: &str = "\u{f4bc}";
const HUD_CLOCK: &str = "\u{f0150}";

/// The status line HUD of a live session (H§6, H§7): the served model, `ctx -/<window>` before the first request,
/// the threshold mark, tokens and spend from the proxy. The cache is version 2 and holds data, not a line.
#[test]
#[ignore = "timing: the 3 s statusline hook bound with a live proxy"]
fn statusline_hud_with_and_without_override() {
    let d = home();
    let (_h, _id, dir) = proxy(d.path());
    let env = Env { dir: Some(&dir), hud: true, ..Default::default() };
    let (code, out, err) = zygo(d.path(), &["hook", "statusline"], &env, b"{}");
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            0,
            format!(
                "\u{1b}[31m▌\u{1b}[33m▌\u{1b}[36m▌\u{1b}[0m \u{1b}[1;97m{HUD_LOGO}\u{1b}[0m \u{1b}[1;34mENG-42\u{1b}[0m  \u{1b}[35m{HUD_MODEL} opus-5-5\u{1b}[0m  ctx -/\u{1b}[2m1m ⇣800k  ↑0 ↓0\u{1b}[0m  \u{1b}[32m$0.00\u{1b}[0m"
            )
            .as_str(),
            ""
        )
    );
    let cached = std::fs::read_to_string(dir.join("statusline.json")).unwrap();
    let cache: Value = serde_json::from_str(&cached).unwrap();
    assert_eq!((cache["v"].as_u64(), cache["outcome"].as_str()), (Some(2), Some("ok")), "{cached}");
    assert_eq!(cache["status"]["work"].as_str(), Some("ENG-42"), "{cached}");
    assert!(!cached.contains("\"line\""), "{cached}");
    assert!(!dir.join("statusline.lock").exists());
    assert!(!paths(d.path()).usage_db.exists());
    // P-HUD-1: the session log names the width source and the width, once.
    let log = std::fs::read_to_string(dir.join("session.log")).unwrap();
    assert_eq!(log, "statusline: width source COLUMNS, width 200\n");

    std::fs::remove_file(dir.join("statusline.json")).unwrap();
    SessionClient::from_session_dir(&dir).unwrap().set_compact(WindowArg::Tokens(600_000)).unwrap();
    let env = Env { no_color: true, ..env };
    let (code, out, _) = zygo(d.path(), &["hook", "statusline"], &env, b"{}");
    assert_eq!((code, out), (0, format!("{HUD_LOGO} ENG-42  {HUD_MODEL} opus-5-5  ctx -/1m ⇣600k  ↑0 ↓0  $0.00")));
    assert!(!paths(d.path()).usage_db.exists());
    assert_eq!(std::fs::read_to_string(dir.join("session.log")).unwrap(), log, "the width did not change");

    // Bad stdin does not break the HUD (AU24); the cache answers within 30 s.
    for stdin in [&b""[..], b"[]", b"not json", b"{\"cwd\":"] {
        let (code, out, err) = zygo(d.path(), &["hook", "statusline"], &env, stdin);
        assert_eq!((code, out, err), (0, format!("{HUD_LOGO} ENG-42  {HUD_MODEL} opus-5-5  ctx -/1m ⇣600k  ↑0 ↓0  $0.00"), String::new()));
    }
}

/// Without `ZYGO_SESSION_DIR` the hook prints nothing (H§6.8).
#[test]
fn statusline_without_a_session_dir_prints_nothing() {
    let d = home();
    let env = Env { hud: true, ..Default::default() };
    assert_eq!(zygo(d.path(), &["hook", "statusline"], &env, b"{}"), (0, String::new(), String::new()));
}

/// Without `ZYGO_SESSION_DIR` the hook may exit before it reads stdin (H§6.8, AU24, PH11), so a write after its exit
/// gets a broken pipe. The order is fixed with no clock: stdin stays open until the child has exited.
#[test]
fn statusline_without_a_session_dir_exits_before_it_reads_stdin() {
    let d = home();
    let env = Env { hud: true, ..Default::default() };
    let mut child = spawn_zygo(d.path(), &["hook", "statusline"], &env);
    let si = child.stdin.take().unwrap(); // taken first: `wait` closes a stdin it still holds
    assert_eq!(child.wait().unwrap().code(), Some(0));
    common::write_stdin(si, b"{}");
    let out = child.wait_with_output().unwrap();
    assert_eq!((String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap()), (String::new(), String::new()));
}

/// AU1: the style of a session is `statusline` of `overrides.json`, else `statusline_style` of `view.json`. A value
/// other than `compact` or `verbose` in `overrides.json` is ignored.
#[test]
#[ignore = "timing: the 3 s statusline hook bound with a live proxy"]
fn statusline_style_from_the_overrides_then_the_view() {
    let d = home();
    let (_h, id, dir) = proxy(d.path());
    let sd = SessionDir::new(dir.clone());
    let env = Env { dir: Some(&dir), hud: true, no_color: true, ..Default::default() };
    let rows = |want: usize| {
        let (code, out, err) = zygo(d.path(), &["hook", "statusline"], &env, b"{}");
        assert_eq!((code, err.as_str(), out.lines().count()), (0, "", want), "{out}");
        out
    };
    rows(1);
    SessionView { session: id.clone(), statusline_style: "verbose".into(), ..Default::default() }.save(&sd).unwrap();
    let verbose = rows(2);
    // Row 1 ends with the run time (session run time design T§2.4): the session started in this test, so `0m`.
    assert_eq!(
        verbose,
        format!("{HUD_LOGO}  ENG-42   {HUD_MODEL} opus-5-5   local   {HUD_CLOCK} 0m\nz\u{28e}\u{183}o  ctx -/1m ⇣800k   ↑ 0 in  ↓ 0 out   $0.00")
    );
    std::fs::write(sd.overrides_json(), r#"{"statusline":"wide"}"#).unwrap();
    assert_eq!(rows(2), verbose);
    std::fs::write(sd.overrides_json(), r#"{"statusline":"compact"}"#).unwrap();
    rows(1);
    SessionView { session: id, ..Default::default() }.save(&sd).unwrap();
    std::fs::write(sd.overrides_json(), r#"{"statusline":"verbose"}"#).unwrap();
    assert_eq!(rows(2), verbose);
}

/// H§14 #5: `zygo work <item>` in the session changes the repository setting only; the HUD still shows the
/// launch-time item of `ZYGO_WORK`.
#[test]
#[ignore = "timing: the 3 s statusline hook bound with a live proxy; 2 s git lookups of zygo work"]
fn h14_05_hud_keeps_the_launch_time_item_after_zygo_work() {
    let d = home();
    let (_h, id, dir) = proxy(d.path());
    // `zygo work` needs a repository.
    let init = Command::new("git").args(["init", "-q", "-b", "main"]).current_dir(d.path()).output().unwrap();
    assert!(init.status.success(), "{}", String::from_utf8_lossy(&init.stderr));
    let hud = Env { dir: Some(&dir), hud: true, no_color: true, vars: &[("ZYGO_WORK", "github:o/n#123")], ..Default::default() };
    let before = zygo(d.path(), &["hook", "statusline"], &hud, b"{}");
    assert!(before.1.starts_with(&format!("{HUD_LOGO} \u{f408} #123  ")), "{before:?}");
    let session = Env { session: Some(&id), dir: Some(&dir), ..Default::default() };
    let (code, out, err) = zygo(d.path(), &["work", "ENG-9"], &session, b"");
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(zygo(d.path(), &["hook", "statusline"], &hud, b"{}"), before);
    std::fs::remove_file(dir.join("statusline.json")).unwrap();
    assert_eq!(zygo(d.path(), &["hook", "statusline"], &hud, b"{}"), before);
}

/// H§14 #23 on the binary: with the fetch seam and the git seam blocking, the hook ends within its 3 s bound and
/// prints the HUD with `offline`. An old `{at, line}` cache file counts as no cache.
#[test]
#[ignore = "timing: asserts elapsed time against the 3 s hook bound"]
fn statusline_ends_within_the_bound_when_the_workers_block() {
    let d = home();
    let dir = dead_session(d.path(), "S4");
    let env = Env {
        dir: Some(&dir),
        block_fetch: true,
        hud: true,
        no_color: true,
        vars: &[("ZYGO_TEST_GIT_DELAY_MS", "20000")],
        ..Default::default()
    };
    // The bound is 3 s from the start of the hook; 700 ms covers process start and exit.
    let limit = std::time::Duration::from_millis(3700);
    let t = std::time::Instant::now();
    let (code, out, err) = zygo(d.path(), &["hook", "statusline"], &env, b"{}");
    let took = t.elapsed();
    assert_eq!((code, out, err), (0, format!("{HUD_LOGO}  offline"), String::new()));
    assert!(took < limit, "no cache: took {took:?}");
    assert!(took > std::time::Duration::from_millis(2000), "the fetch gets the time to the deadline: took {took:?}");
    // The failed try is in the cache: the next run does not wait.
    let cache: Value = serde_json::from_slice(&std::fs::read(dir.join("statusline.json")).unwrap()).unwrap();
    assert_eq!((cache["v"].as_u64(), cache["outcome"].as_str()), (Some(2), Some("offline")));
    let t = std::time::Instant::now();
    assert_eq!(zygo(d.path(), &["hook", "statusline"], &env, b"{}").1, format!("{HUD_LOGO}  offline"));
    assert!(t.elapsed() < std::time::Duration::from_millis(2000), "backoff: took {:?}", t.elapsed());
    // An old cache file holds a line: it is not printed, and the fetch runs again.
    std::fs::write(dir.join("statusline.json"), r#"{"at":1,"line":"zygo ◇ cached"}"#).unwrap();
    let t = std::time::Instant::now();
    let (code, out, _) = zygo(d.path(), &["hook", "statusline"], &env, b"{}");
    let took = t.elapsed();
    assert_eq!((code, out), (0, format!("{HUD_LOGO}  offline")));
    assert!(took < limit, "old cache: took {took:?}");
}

/// H§14 #30 (C6): a forced panic in the render gives empty stdout, exit 0 and one stderr line.
#[test]
#[ignore = "timing: the 3 s statusline hook bound with a live proxy"]
fn h14_30_render_panic_prints_nothing_and_exits_0() {
    let d = home();
    let (_h, _id, dir) = proxy(d.path());
    let env = Env { dir: Some(&dir), hud: true, vars: &[("ZYGO_TEST_RENDER_PANIC", "1")], ..Default::default() };
    let (code, out, err) = zygo(d.path(), &["hook", "statusline"], &env, b"{}");
    assert_eq!((code, out.as_str()), (0, ""));
    assert_eq!(err, "zygo hook: forced by ZYGO_TEST_RENDER_PANIC\n");
    assert!(!dir.join("statusline.lock").exists());
    // Without the seam the same session prints its HUD.
    let env = Env { dir: Some(&dir), hud: true, ..Default::default() };
    assert!(zygo(d.path(), &["hook", "statusline"], &env, b"{}").1.contains("opus-5-5"));
}

#[test]
#[ignore = "timing: the 4.5 s slash hook deadline (zygo hook prompt)"]
fn trailing_newline_after_args_dispatches() {
    let d = home();
    let (h, id, dir) = proxy(d.path());
    let env = Env { session: Some(&id), dir: Some(&dir), agent: None, ..Default::default() };
    assert_eq!(parsed(&hook_prompt(d.path(), &env, "/zygo:compact 600k\n")), block("compact 600k for this session"));
    assert_eq!(compact_of(&h, &id), Some(WindowArg::Tokens(600_000)));
}

/// AU32, AU105 (b): `zygo compact` and `/zygo:compact` write `member.compact`: `set <tokens>`, `set off` for `off`,
/// `cleared` for `on`.
#[cfg(unix)]
#[test]
#[ignore = "timing: the 4.5 s slash hook deadline (zygo hook prompt); the 10 s session proxy client timeout in the zygo binary"]
fn au105_compact_mirrors_set_and_cleared() {
    let d = home();
    let h = d.path();
    let (_p, id, dir) = proxy(h);
    mf::view(&dir, &id, mf::WS_ID, mf::WS_KEY);
    let store = mf::state(&paths(h), h, &[(mf::WS_KEY, mf::running(&id))], None);
    let env = Env { session: Some(&id), dir: Some(&dir), agent: None, vars: &[("ZYGO_WORKSPACE", "0123456789abcdef")], ..Default::default() };
    for (a, want) in [("600k", json!("set 600000")), ("off", json!("set off")), ("on", json!("cleared"))] {
        assert_eq!(zygo(h, &["compact", a], &env, b""), (0, format!("compact {a} for this session\n"), String::new()), "{a}");
        assert_eq!(serde_json::to_value(mf::record(&store, mf::WS_KEY).compact).unwrap(), want, "{a}");
    }
    assert_eq!(parsed(&hook_prompt(h, &env, "/zygo:compact 300k")), block("compact 300k for this session"));
    assert_eq!(mf::record(&store, mf::WS_KEY).compact, Some(zygo_workspace::state::CompactOverride::Set("300000".into())));
    assert_eq!(mf::record(&store, mf::WS_KEY).overrides, None);
}

/// AU105 (b): `zygo compact --session <id>` outside a session writes the record of that session.
#[cfg(unix)]
#[test]
#[ignore = "timing: the 10 s session proxy client timeout in the zygo binary"]
fn au105_compact_session_flag_writes_that_sessions_record() {
    let d = home();
    let h = d.path();
    let (_p, id, dir) = proxy(h);
    mf::view(&dir, &id, mf::WS_ID, mf::WS_KEY);
    let store = mf::state(&paths(h), h, &[(mf::WS_KEY, mf::running(&id))], None);
    assert_eq!(zygo(h, &["compact", "600k", "--session", &id], &Env::default(), b""), (0, "compact 600k for this session\n".into(), String::new()));
    assert_eq!(mf::record(&store, mf::WS_KEY).compact, Some(zygo_workspace::state::CompactOverride::Set("600000".into())));
}

/// AU105 (b): the record is the one of `<sessions dir>/<id>`, not of `ZYGO_SESSION_DIR`, when the two differ.
#[cfg(unix)]
#[test]
#[ignore = "timing: the 10 s session proxy client timeout in the zygo binary"]
fn au105_compact_uses_the_session_folder_of_its_id() {
    let d = home();
    let h = d.path();
    let (_p, id, dir) = proxy(h);
    mf::view(&dir, &id, mf::WS_ID, mf::WS_KEY);
    let other = h.join("other");
    mf::view(&other, mf::OTHER, mf::WS_ID, mf::OTHER_KEY);
    let store = mf::state(&paths(h), h, &[(mf::WS_KEY, mf::running(&id)), (mf::OTHER_KEY, mf::running(mf::OTHER))], None);
    let env = Env { session: Some(&id), dir: Some(&other), agent: None, ..Default::default() };
    assert_eq!(zygo(h, &["compact", "600k"], &env, b""), (0, "compact 600k for this session\n".into(), String::new()));
    assert_eq!(mf::record(&store, mf::WS_KEY).compact, Some(zygo_workspace::state::CompactOverride::Set("600000".into())));
    assert_eq!(mf::record(&store, mf::OTHER_KEY).compact, None);
}

/// Decision 2026-11-23: a session id that fails the rule of `live_launcher` is refused before any read: `..` and an
/// absolute path, also one that names a reachable-looking session folder.
#[cfg(unix)]
#[test]
fn au105_compact_refuses_an_id_outside_the_sessions_folder() {
    let d = home();
    let h = d.path();
    let elsewhere = mf::dead_session_at(h, "elsewhere");
    mf::view(&elsewhere, "elsewhere", mf::WS_ID, mf::WS_KEY);
    let abs = elsewhere.display().to_string();
    for id in ["..", "../x", abs.as_str()] {
        assert_eq!(
            zygo(h, &["compact", "600k", "--session", id], &Env::default(), b""),
            (2, String::new(), format!("compact failed: invalid session id {id}\n")),
            "{id}"
        );
    }
    assert!(!h.join(".local/state").exists());
}

/// AU105: a compact that the proxy did not take changes no override, so nothing is mirrored.
#[cfg(unix)]
#[test]
fn au105_failed_compact_is_not_mirrored() {
    let d = home();
    let h = d.path();
    let dir = dead_session(h, "S1");
    mf::view(&dir, "S1", mf::WS_ID, mf::WS_KEY);
    let store = mf::state(&paths(h), h, &[(mf::WS_KEY, mf::running("S1"))], None);
    let env = Env { session: Some("S1"), dir: Some(&dir), agent: None, ..Default::default() };
    let (code, _, err) = zygo(h, &["compact", "600k"], &env, b"");
    assert_eq!(code, 12);
    assert!(err.starts_with("compact failed: zygo proxy unreachable"), "{err}");
    assert_eq!(mf::record(&store, mf::WS_KEY).compact, None);
}

/// AU105: with `workspace.json` locked by the test for 2 s, the compact still changes the session and the reply adds
/// `; not saved for the workspace`; exit 0.
#[cfg(unix)]
#[test]
#[ignore = "timing: the verb must meet a lock held for 2 s"]
fn au105_compact_with_locked_state_replies_not_saved() {
    let d = home();
    let h = d.path();
    let (p, id, dir) = proxy(h);
    mf::view(&dir, &id, mf::WS_ID, mf::WS_KEY);
    let store = mf::state(&paths(h), h, &[(mf::WS_KEY, mf::running(&id))], None);
    let t0 = std::time::Instant::now();
    let held = mf::hold(store.dir().join("lock"));
    let env = Env { session: Some(&id), dir: Some(&dir), agent: None, ..Default::default() };
    assert_eq!(zygo(h, &["compact", "600k"], &env, b""), (0, "compact 600k for this session; not saved for the workspace\n".into(), String::new()));
    mf::release_after(held, t0, std::time::Duration::from_secs(2));
    assert_eq!(compact_of(&p, &id), Some(WindowArg::Tokens(600_000)));
    assert_eq!(mf::record(&store, mf::WS_KEY).compact, None);
}

/// W-C6: a session with no marker keeps today's reply and makes no workspace state folder.
#[cfg(unix)]
#[test]
#[ignore = "timing: the 10 s session proxy client timeout in the zygo binary"]
fn au105_compact_outside_a_workspace_keeps_todays_reply() {
    let d = home();
    let h = d.path();
    let (_p, id, dir) = proxy(h);
    let env = Env { session: Some(&id), dir: Some(&dir), agent: None, ..Default::default() };
    assert_eq!(zygo(h, &["compact", "600k"], &env, b""), (0, "compact 600k for this session\n".into(), String::new()));
    assert!(!h.join(".local/state").exists());
}

