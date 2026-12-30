//! Auto-tmux node N3: a hand start seen through a grouped view session, and `zygo ws wrap`, which decides what a tmux
//! window does when its agent exits (auto-tmux design §4.3, §4.4, §4.5).
//!
//! Every tmux test uses the private server of the harness (its own socket); no call reaches the default tmux server,
//! and no child inherits `TMUX` or `TMUX_PANE` of the test process (the harness clears the environment).
#![cfg(unix)]
mod common;

use std::cell::RefCell;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::workspace::{ready_exe, Guarded, Harness, WS_ID};
use zygo::cmd::member::workspace_session_of;
use zygo::cmd::ws::is_clean_exit;
use zygo_core::Agent;
use zygo_launch::launcher::LaunchOutcome;
use zygo_workspace::mail::{mail_dir, store as mail_store, Message};
use zygo_workspace::mux::testing::PrivateServer;
use zygo_workspace::mux::Multiplexer;
use zygo_workspace::state::{MemberRecord, MemberState, Pane, Phase, Window};

const OTHER_ID: &str = "fedcba9876543210";

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

// ---- membership from the display answer ----

/// The answer for `display`, and the sessions whose option was read. `owned` are the sessions that exist, each with
/// its `@zygo-ws`.
fn resolve(display: &str, owned: &[(&str, &str)]) -> (Option<String>, Vec<String>) {
    let asked = RefCell::new(Vec::new());
    let got = workspace_session_of(display, OsStr::new(WS_ID), &|s| {
        asked.borrow_mut().push(s.to_string());
        owned.iter().find(|(n, _)| *n == s).map(|(_, id)| id.to_string())
    });
    (got, asked.into_inner())
}

#[test] // the base is verified, never the view
fn membership_is_verified_on_the_base_session() {
    let owned = [("zygo-app", WS_ID), ("zygo-view-x", WS_ID)];
    for display in ["zygo-app|", "zygo-app|zygo-app", "zygo-view-x|zygo-app", "mine|zygo-app"] {
        assert_eq!(resolve(display, &owned), (Some("zygo-app".into()), vec!["zygo-app".into()]), "{display}");
    }
}

#[test]
fn a_foreign_group_session_or_id_is_not_a_member() {
    let owned = [("zygo-app", OTHER_ID), ("zygo-view-x", WS_ID), ("work", WS_ID)];
    // wrong id on the base, also when the view carries the right one
    assert_eq!(resolve("zygo-view-x|zygo-app", &owned).0, None);
    // a group and a session that are not `zygo-<name>` are never read
    for display in ["work|", "zygo-view-x|work", "zygo-app|zygo-", "|", "", "zygo-app", "zygo-App|"] {
        assert_eq!(resolve(display, &owned), (None, vec![]), "{display}");
    }
    // the base of the view is gone
    assert_eq!(resolve("zygo-view-x|zygo-gone", &owned).0, None);
    assert_eq!(resolve("zygo-app|", &[("zygo-app", "")]).0, None);
}

#[test] // tmux `#{q:...}` writes a `|` of a name as `\|`
fn a_name_that_holds_the_separator_is_not_misread() {
    let owned = [("zygo-app", WS_ID)];
    assert_eq!(resolve(r"a\|b|zygo-app", &owned).0, Some("zygo-app".into()));
    assert_eq!(resolve(r"a\\\|zygo-app|zygo-app", &owned).0, Some("zygo-app".into()));
    // the group `x|zygo-app` and the session `zygo-app|x` are foreign
    for display in [r"y|x\|zygo-app", r"zygo-app\|x|", r"zygo-app\||", "a|b|zygo-app"] {
        assert_eq!(resolve(display, &owned), (None, vec![]), "{display}");
    }
}

// ---- the clean exit rule ----

#[test]
fn only_a_spawned_agent_with_code_0_and_no_signal_is_clean() {
    let out =
        |code, signal, spawned, received| is_clean_exit(&LaunchOutcome { code, signal, spawned, received, ran: spawned.then_some(Duration::ZERO) });
    assert!(out(0, None, true, false));
    assert!(!out(1, None, true, false));
    assert!(!out(0, None, false, false), "not spawned");
    assert!(!out(0, None, true, true), "the launcher got a hangup or a term signal");
    assert!(!out(0, Some(1), true, false));
    assert!(!out(129, Some(1), true, false));
}

// ---- helpers ----

/// Polls `f` every 20 ms until it is true or `bound` is over.
fn until(bound: Duration, mut f: impl FnMut() -> bool) -> bool {
    let t0 = Instant::now();
    loop {
        if f() {
            return true;
        }
        if t0.elapsed() >= bound {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

const BOUND: Duration = Duration::from_secs(8);

/// A `$SHELL` that records its cwd and environment in `root/shell/`; with `stay` it then holds the pane.
fn shell(h: &Harness, stay: bool) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = h.root().join("stay.sh");
    let tail = if stay { "exec sleep 60" } else { "" };
    std::fs::write(
        &p,
        format!("#!/bin/sh\n[ \"$1\" = --version ] && exit 0\nPATH=/usr/bin:/bin\nmkdir -p \"$HOME/shell\"; env > \"$HOME/shell/env\"; pwd > \"$HOME/shell/cwd\"\n{tail}\n"),
    )
    .unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    ready_exe(&p);
    p
}

fn shell_cwd(h: &Harness) -> Option<String> {
    std::fs::read_to_string(h.root().join("shell/cwd")).ok().filter(|s| s.ends_with('\n')).map(|s| s.trim_end().to_string())
}

fn shell_has_workspace(h: &Harness) -> bool {
    std::fs::read_to_string(h.root().join("shell/env")).unwrap().lines().any(|l| l.starts_with("ZYGO_WORKSPACE="))
}

// ---- `ws wrap` without tmux: the window stays on every non-clean end ----

/// `zygo ws wrap <args>` outside tmux, cwd `dir`; gives (exit code, stderr). The test shell exits 0 at once.
fn wrap_outside(h: &Harness, dir: &Path, args: &[&str], extra: &[(&str, &OsStr)]) -> (Option<i32>, String) {
    let sh = shell(h, false);
    let mut all: Vec<(&str, &OsStr)> = vec![("SHELL", sh.as_os_str())];
    all.extend_from_slice(extra);
    let mut words = vec!["ws", "wrap"];
    words.extend_from_slice(args);
    let mut c = h.zygo(&words, &all);
    c.current_dir(dir);
    let o = Guarded::spawn(c).output("ws wrap");
    (o.status.code(), text(&o.stderr))
}

#[test] // bad arguments of the inner verb and a verb that is no client: a shell in the caller's folder
fn a_launch_that_never_starts_drops_to_the_shell() {
    let h = Harness::no_tmux();
    let dir = h.repo();
    for (args, line) in [
        (&["--", "claude", "--no-such-flag"][..], "--no-such-flag"),
        (&["--", "doctor"], "zygo: ws wrap runs claude, agy or opencode, not doctor\n"),
        (&["--", "claude", "--compact", "1"], "zygo claude: bad --compact value"),
    ] {
        let _ = std::fs::remove_dir_all(h.root().join("shell"));
        let (code, err) = wrap_outside(&h, &dir, args, &[]);
        assert_eq!(code, Some(0), "{args:?} {err}");
        assert!(err.contains(line), "{args:?} {err}");
        assert_eq!(shell_cwd(&h).as_deref(), dir.to_str(), "{args:?} {err}");
        assert!(!shell_has_workspace(&h), "{args:?}");
    }
}

#[test] // with `--ws-id` the shell is in the workspace; an invalid id is never put in its environment
fn the_shell_has_the_workspace_of_a_valid_id_only() {
    let h = Harness::no_tmux();
    let dir = h.repo();
    let (_, err) = wrap_outside(&h, &dir, &["--ws-id", WS_ID, "--", "claude", "--no-such-flag"], &[]);
    assert!(shell_has_workspace(&h), "{err}");
    let (_, err) = wrap_outside(&h, &dir, &["--ws-id", "XYZ", "--", "claude"], &[("ZYGO_WORKSPACE", OsStr::new(OTHER_ID))]);
    assert!(err.contains("zygo: invalid workspace id XYZ\n"), "{err}");
    assert!(!shell_has_workspace(&h), "{err}");
}

#[test] // outside tmux a clean exit starts no shell and writes no workspace state
fn a_clean_exit_outside_tmux_starts_no_shell() {
    let h = Harness::no_tmux();
    let dir = h.root().join("folder");
    std::fs::create_dir(&dir).unwrap();
    let (out, env) = h.stub(claude(), "a");
    let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let (code, err) = wrap_outside(&h, &dir, &["--", "claude", "--", "--model", "lead"], &extra);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.join("argv.json").exists(), "{err}");
    assert_eq!(shell_cwd(&h), None, "{err}");
    assert!(!h.paths.data_dir.join("state/workspaces").join(WS_ID).exists());
}

// ---- real tmux ----

fn claude() -> Agent {
    "claude-code".parse().unwrap()
}

fn server(h: &Harness) -> &PrivateServer {
    h.server.as_ref().unwrap()
}

fn tmux(h: &Harness, args: &[&str]) -> String {
    server(h).run(args).unwrap()
}

/// The session `name` of `zygo-<...>` with one idle window; gives the pane id. `owner` sets `@zygo-ws`.
fn session(h: &Harness, name: &str, owner: bool) -> String {
    let pane = tmux(h, &["new-session", "-d", "-P", "-F", "#{pane_id}", "-s", name, "--", "sleep 60"]);
    if owner {
        tmux(h, &["set-option", "-t", &format!("={name}:"), "@zygo-ws", WS_ID]);
    }
    pane
}

fn panes(h: &Harness, session: &str) -> Vec<String> {
    server(h)
        .run(&["list-panes", "-s", "-t", &format!("={session}:"), "-F", "#{pane_id}"])
        .map(|s| s.lines().map(String::from).collect())
        .unwrap_or_default()
}

fn sessions(h: &Harness) -> Vec<String> {
    server(h).run(&["list-sessions", "-F", "#{session_name}"]).map(|s| s.lines().map(String::from).collect()).unwrap_or_default()
}

/// A new window of `session` that runs `zygo <args>` in `dir` as the pane's own command, once `root/<name>.go` exists,
/// with the harness environment, `extra`, and the pane's `TMUX` and `TMUX_PANE`; stderr goes to `root/<name>.err`.
/// Gives the pane id.
fn window(h: &Harness, session: &str, name: &str, dir: &Path, args: &[&str], extra: &[(&str, &OsStr)]) -> String {
    let quote = |s: &OsStr| format!("'{}'", s.to_string_lossy().replace('\'', r"'\''"));
    let mut vars = h.env();
    for (k, v) in extra {
        vars.retain(|(n, _)| n != OsStr::new(k));
        vars.push((OsString::from(k), v.to_os_string()));
    }
    let assigns: Vec<String> = vars.iter().map(|(k, v)| format!("{}={}", k.to_string_lossy(), quote(v))).collect();
    let words: Vec<String> = args.iter().map(|a| quote(OsStr::new(a))).collect();
    let path = h.root().join(format!("{name}.sh"));
    let body = format!(
        "while [ ! -e {} ]; do sleep 0.05; done\ncd {}\nexec env -i {} TMUX=\"$TMUX\" TMUX_PANE=\"$TMUX_PANE\" ${{ZYGO_WORKSPACE:+ZYGO_WORKSPACE=\"$ZYGO_WORKSPACE\"}} {} {} 2>{}\n",
        quote(h.root().join(format!("{name}.go")).as_os_str()),
        quote(dir.as_os_str()),
        assigns.join(" "),
        quote(OsStr::new(env!("CARGO_BIN_EXE_zygo"))),
        words.join(" "),
        quote(h.root().join(format!("{name}.err")).as_os_str()),
    );
    std::fs::write(&path, body).unwrap();
    let command = format!("/bin/sh {}", quote(path.as_os_str()));
    tmux(h, &["new-window", "-d", "-P", "-F", "#{pane_id}", "-t", &format!("={session}:"), "--", &command])
}

fn go(h: &Harness, name: &str) {
    std::fs::write(h.root().join(format!("{name}.go")), "").unwrap();
}

fn err_of(h: &Harness, name: &str) -> String {
    std::fs::read_to_string(h.root().join(format!("{name}.err"))).unwrap_or_default()
}

fn members(h: &Harness) -> Vec<MemberRecord> {
    h.store(WS_ID).read().unwrap().unwrap().members.values().cloned().collect()
}

fn phase(h: &Harness) -> Phase {
    h.store(WS_ID).read().unwrap().unwrap().phase
}

/// The wrap window of the workspace `app`: `ws wrap --ws-id <id> -- claude` with the stub agent that exits `code` and
/// the shell that holds the pane.
fn wrap_window(h: &Harness, code: &str) -> (String, PathBuf) {
    let (out, env) = h.stub(claude(), "a");
    let sh = shell(h, true);
    let mut extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    extra.extend([("SHELL", sh.as_os_str()), ("ZYGO_STUB_EXIT", OsStr::new(code))]);
    (window(h, "zygo-app", "wrap", &h.repo(), &["ws", "wrap", "--ws-id", WS_ID, "--", "claude"], &extra), out)
}

/// Waits for the clean end of `pane`: the pane is gone.
fn closed(h: &Harness, pane: &str) {
    assert!(until(BOUND, || !panes(h, "zygo-app").iter().any(|p| p == pane)), "the window stays: {}", err_of(h, "wrap"));
}

#[test] // the view is the one the product makes: a window of it has the workspace in its environment
fn a_hand_start_in_a_grouped_view_is_a_member() {
    let Some(h) = Harness::new() else { return };
    h.seed(WS_ID, &mut |_| {});
    session(&h, "zygo-app", true);
    let base = zygo_workspace::mux::open(server(&h).wrapper().to_path_buf(), None);
    zygo_workspace::up::install_session_hooks(&base, "zygo-app", Path::new(env!("CARGO_BIN_EXE_zygo")), WS_ID).unwrap();
    let _view = View::attach(&h, "zygo-view-t");
    let (out, env) = h.stub(claude(), "a");
    let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let pane = window(&h, "zygo-view-t", "hand", &h.repo(), &["claude"], &extra);
    assert!(until(BOUND, || tmux(&h, &["show-hooks", "-t", "=zygo-view-t:"]).contains("--event after-new-window")), "the view has the hooks");
    go(&h, "hand");
    assert!(until(BOUND, || out.join("argv.json").exists()), "{}", err_of(&h, "hand"));
    assert!(until(BOUND, || members(&h).iter().any(|m| m.state == MemberState::Ended)), "{}", err_of(&h, "hand"));
    let m = members(&h);
    assert_eq!(m.len(), 1, "{pane} {}", err_of(&h, "hand"));
    assert!(!m[0].direct);
    // The window takes the name through the view too.
    assert!(m[0].name.is_some());
    let shown = tmux(&h, &["list-windows", "-t", "=zygo-app:", "-F", "#{window_name}"]);
    assert!(shown.lines().any(|w| Some(w) == m[0].name.as_deref()), "{shown} {:?}", m[0].name);
}

/// A grouped view that `attach_grouped` made, attached by a control-mode client that reads a fifo.
struct View {
    attach: Option<std::thread::JoinHandle<()>>,
    server: PathBuf,
    name: String,
    _input: std::fs::File,
}

impl View {
    fn attach(h: &Harness, name: &str) -> View {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let fifo = h.root().join("view.in");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).env_clear().env("PATH", "/usr/bin:/bin").status().unwrap().success());
        let input = std::fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(&fifo).unwrap();
        let control = h.root().join("control");
        let wrapper = server(h).wrapper().to_path_buf();
        let body = format!(
            "#!/bin/sh\nfor a in \"$@\"; do [ \"$a\" = new-session ] && exec '{w}' -C \"$@\" < '{f}' > /dev/null; done\nexec '{w}' \"$@\"\n",
            w = wrapper.display(),
            f = fifo.display()
        );
        std::fs::write(&control, body).unwrap();
        std::fs::set_permissions(&control, std::fs::Permissions::from_mode(0o755)).unwrap();
        ready_exe(&control);
        let m = zygo_workspace::mux::open(control, None);
        let (base_window, view) = (0, name.to_string());
        let attach = std::thread::spawn(move || {
            let _ = m.attach_grouped("zygo-app", &view, base_window);
        });
        assert!(until(BOUND, || sessions(h).contains(&name.to_string())), "no view");
        View { attach: Some(attach), server: wrapper, name: name.to_string(), _input: input }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        let _ = std::process::Command::new(&self.server).args(["detach-client", "-s", &format!("={}", self.name)]).status();
        if let Some(t) = self.attach.take() {
            let _ = t.join();
        }
    }
}

#[test] // a group that outlived its base, and a base made again outside the group: no pane member
fn a_view_without_its_base_is_not_a_member() {
    for remade in [false, true] {
        let Some(h) = Harness::new() else { return };
        h.seed(WS_ID, &mut |_| {});
        let pane = session(&h, "zygo-app", true);
        tmux(&h, &["new-session", "-d", "-t", "=zygo-app", "-s", "zygo-view-t"]);
        tmux(&h, &["kill-session", "-t", "=zygo-app:"]);
        if remade {
            session(&h, "zygo-app", true);
        }
        let (out, env) = h.stub(claude(), "a");
        let tmux_env = format!("{},{},0", h.socket().display(), std::process::id());
        let mut extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
        extra.extend([("TMUX", OsStr::new(&tmux_env)), ("TMUX_PANE", OsStr::new(&pane)), ("ZYGO_WORKSPACE", OsStr::new(WS_ID))]);
        let mut c = h.zygo(&["claude"], &extra);
        c.current_dir(h.repo());
        let o = Guarded::spawn(c).output("zygo claude");
        assert!(out.join("argv.json").exists(), "{}", text(&o.stderr));
        assert!(members(&h).iter().all(|m| m.direct), "remade {remade}: {:?}", members(&h));
    }
}

#[test] // clean exit beside another window: this window and its views close; the workspace stays up
fn a_clean_exit_closes_the_window_and_its_views() {
    let Some(h) = Harness::new() else { return };
    h.seed(WS_ID, &mut |_| {});
    let other = session(&h, "zygo-app", true);
    tmux(&h, &["set-option", "-g", "-w", "remain-on-exit", "on"]);
    let (pane, out) = wrap_window(&h, "0");
    for view in ["zygo-view-own", "zygo-view-other", "mine"] {
        tmux(&h, &["new-session", "-d", "-t", "=zygo-app", "-s", view]);
    }
    tmux(&h, &["select-window", "-t", "=zygo-view-own:1"]);
    tmux(&h, &["select-window", "-t", "=zygo-view-other:0"]);
    tmux(&h, &["select-window", "-t", "=mine:1"]);
    go(&h, "wrap");
    closed(&h, &pane);
    assert!(out.join("argv.json").exists(), "{}", err_of(&h, "wrap"));
    assert_eq!(panes(&h, "zygo-app"), [other]);
    let left = sessions(&h);
    assert!(!left.contains(&"zygo-view-own".to_string()), "{left:?}");
    assert!(["zygo-app", "zygo-view-other", "mine"].iter().all(|s| left.contains(&s.to_string())), "{left:?}");
    assert_eq!(members(&h).iter().map(|m| m.state).collect::<Vec<_>>(), [MemberState::Ended]);
    assert_eq!(phase(&h), Phase::Up);
    assert_eq!(shell_cwd(&h), None);
}

#[test] // clean exit of the last pane: the member ends and the workspace is down
fn a_clean_exit_of_the_last_pane_downs_the_workspace() {
    let Some(h) = Harness::new() else { return };
    h.seed(WS_ID, &mut |_| {});
    let first = session(&h, "zygo-app", true);
    let (pane, _) = wrap_window(&h, "0");
    tmux(&h, &["kill-pane", "-t", &first]);
    go(&h, "wrap");
    closed(&h, &pane);
    assert!(until(BOUND, || phase(&h) == Phase::Down), "{}", err_of(&h, "wrap"));
    assert_eq!(members(&h).iter().map(|m| m.state).collect::<Vec<_>>(), [MemberState::Ended]);
}

#[test] // two windows that close at one time: the pane that is already closing does not hold the workspace up
fn a_pane_that_is_closing_does_not_count() {
    let Some(h) = Harness::new() else { return };
    h.seed(WS_ID, &mut |_| {});
    let first = session(&h, "zygo-app", true);
    tmux(&h, &["set-option", "-p", "-t", &first, "@zygo-closing", "1"]);
    let (pane, _) = wrap_window(&h, "0");
    go(&h, "wrap");
    closed(&h, &pane);
    assert!(until(BOUND, || phase(&h) == Phase::Down), "{}", err_of(&h, "wrap"));
}

#[test] // only a phase `up` becomes `down`
fn a_clean_exit_leaves_another_phase() {
    let Some(h) = Harness::new() else { return };
    h.seed(WS_ID, &mut |w| w.phase = Phase::Draining);
    let first = session(&h, "zygo-app", true);
    let (pane, _) = wrap_window(&h, "0");
    tmux(&h, &["kill-pane", "-t", &first]);
    go(&h, "wrap");
    closed(&h, &pane);
    assert!(until(BOUND, || members(&h).iter().all(|m| m.state == MemberState::Ended)));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(phase(&h), Phase::Draining);
}

#[test] // non-zero exit: the pane stays with a shell in the caller's folder and the workspace stays up
fn a_failed_exit_keeps_the_pane_with_a_shell() {
    let Some(h) = Harness::new() else { return };
    h.seed(WS_ID, &mut |_| {});
    let first = session(&h, "zygo-app", true);
    let (pane, out) = wrap_window(&h, "3");
    tmux(&h, &["kill-pane", "-t", &first]);
    go(&h, "wrap");
    assert!(until(BOUND, || shell_cwd(&h).is_some()), "{}", err_of(&h, "wrap"));
    assert!(out.join("argv.json").exists());
    assert_eq!(shell_cwd(&h).as_deref(), h.repo().to_str());
    assert!(shell_has_workspace(&h));
    assert_eq!(panes(&h, "zygo-app"), [pane]);
    assert_eq!(phase(&h), Phase::Up);
}

#[test] // no `--ws-id`: the same window rule, with no workspace state
fn a_folder_session_window_follows_the_same_rule() {
    for (code, stays) in [("0", false), ("3", true)] {
        let Some(h) = Harness::new() else { return };
        let dir = h.root().join("folder");
        std::fs::create_dir(&dir).unwrap();
        let other = session(&h, "zygo-folder", false);
        let (out, env) = h.stub(claude(), "a");
        let sh = shell(&h, true);
        let mut extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
        extra.extend([("SHELL", sh.as_os_str()), ("ZYGO_STUB_EXIT", OsStr::new(code))]);
        let pane = window(&h, "zygo-folder", "wrap", &dir, &["ws", "wrap", "--", "claude"], &extra);
        tmux(&h, &["new-session", "-d", "-t", "=zygo-folder", "-s", "zygo-view-f"]);
        tmux(&h, &["select-window", "-t", "=zygo-view-f:1"]);
        go(&h, "wrap");
        if stays {
            assert!(until(BOUND, || shell_cwd(&h).is_some()), "{}", err_of(&h, "wrap"));
            assert_eq!(shell_cwd(&h).as_deref(), dir.to_str());
            assert!(!shell_has_workspace(&h));
            assert_eq!(panes(&h, "zygo-folder"), [other, pane]);
            assert!(sessions(&h).contains(&"zygo-view-f".to_string()));
        } else {
            assert!(until(BOUND, || panes(&h, "zygo-folder") == [other.clone()]), "{}", err_of(&h, "wrap"));
            assert!(out.join("argv.json").exists());
            assert!(!sessions(&h).contains(&"zygo-view-f".to_string()));
            assert_eq!(shell_cwd(&h), None);
        }
        assert!(!h.paths.data_dir.join("state/workspaces").join(WS_ID).exists());
    }
}

#[test] // a resume by hand in another pane gets the session's earlier name, and its unread mail moves to the pane
fn a_hand_resume_gets_the_listed_name_and_mail() {
    let Some(h) = Harness::new() else { return };
    let session_id = "22222222-2222-4222-8222-222222222222";
    let md = mail_dir(&h.paths, WS_ID);
    h.seed(WS_ID, &mut |ws| {
        let mut m = MemberRecord::new(claude());
        m.state = MemberState::Ended;
        m.name = Some("elena".into());
        m.agent_session = Some(session_id.into());
        ws.members.insert("kaaaaaaab".into(), m);
    });
    zygo_workspace::mail::ensure_mail_root(&md).unwrap();
    let msg = Message::new("cli", "elena", "s", "the body", std::time::SystemTime::now()).unwrap();
    mail_store::deliver(&md, "kaaaaaaab", "elena", &msg, 8).unwrap();
    session(&h, "zygo-app", true);
    tmux(&h, &["set-environment", "-t", "=zygo-app:", "ZYGO_WORKSPACE", WS_ID]);
    let (out, env) = h.stub(claude(), "a");
    let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    window(&h, "zygo-app", "hand", &h.repo(), &["claude", "--", "--resume", session_id], &extra);
    go(&h, "hand");
    assert!(until(BOUND, || out.join("argv.json").exists()), "{}", err_of(&h, "hand"));
    let named = || h.store(WS_ID).read().unwrap().unwrap().members.into_iter().find(|(_, m)| m.name.as_deref() == Some("elena"));
    assert!(until(BOUND, || named().is_some_and(|(k, _)| k != "kaaaaaaab")), "{}", err_of(&h, "hand"));
    let (key, _) = named().unwrap();
    assert!(until(BOUND, || mail_store::unread(&md, &key).unwrap() == 1), "{}", err_of(&h, "hand"));
    assert_eq!(mail_store::unread(&md, "kaaaaaaab").unwrap(), 0);
}

/// A pane of `zygo-app` whose record `kaaaaaaab` is of an ended session `session_id` with the name `name` and one
/// unread message; then `zygo <args>` by hand in it. Returns the pane.
fn hand_in_an_ended_pane(h: &Harness, name: &str, derived: bool, session_id: &str, args: &[&str]) -> (String, PathBuf, Message) {
    let md = mail_dir(&h.paths, WS_ID);
    h.seed(WS_ID, &mut |ws| {
        let mut m = MemberRecord::new(claude());
        m.state = MemberState::Ended;
        m.name = Some(name.into());
        m.name_derived = derived;
        m.agent_session = Some(session_id.into());
        ws.members.insert("kaaaaaaab".into(), m);
        ws.windows = vec![Window { index: 0, ..Window::default() }];
        ws.panes = vec![Pane { key: "kaaaaaaab".into(), ..Pane::default() }];
    });
    zygo_workspace::mail::ensure_mail_root(&md).unwrap();
    let msg = Message::new("cli", name, "s", "the body", std::time::SystemTime::now()).unwrap();
    mail_store::deliver(&md, "kaaaaaaab", name, &msg, 8).unwrap();
    session(h, "zygo-app", true);
    tmux(h, &["set-environment", "-t", "=zygo-app:", "ZYGO_WORKSPACE", WS_ID]);
    let (out, env) = h.stub(claude(), "a");
    let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let pane = window(h, "zygo-app", "hand", &h.repo(), args, &extra);
    tmux(h, &["set-option", "-p", "-t", &pane, "@zygo-pane", "kaaaaaaab"]);
    // The pane stays when the launch ends, so that the test can read its key.
    tmux(h, &["set-option", "-p", "-t", &pane, "remain-on-exit", "on"]);
    go(h, "hand");
    assert!(until(BOUND, || out.join("argv.json").exists()), "{}", err_of(h, "hand"));
    (pane, out, msg)
}

// ---- The name and the window of a hand start (D14, D15) ----

/// A workspace session with `ZYGO_WORKSPACE`, on an up state of `app`.
fn hand_session(h: &Harness) {
    h.seed(WS_ID, &mut |_| {});
    session(h, "zygo-app", true);
    tmux(h, &["set-environment", "-t", "=zygo-app:", "ZYGO_WORKSPACE", WS_ID]);
}

/// A new window that runs `zygo <args>` by hand once [`go`] is called with `name`; the pane stays when the launch ends.
fn waiting_hand_window(h: &Harness, name: &str, args: &[&str]) -> (String, PathBuf) {
    let (out, env) = h.stub(claude(), name);
    let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let pane = window(h, "zygo-app", name, &h.repo(), args, &extra);
    tmux(h, &["set-option", "-p", "-t", &pane, "remain-on-exit", "on"]);
    (pane, out)
}

/// Runs the start of [`waiting_hand_window`] to its end and gives the member record of the pane.
fn run_hand(h: &Harness, name: &str, pane: &str) -> MemberRecord {
    go(h, name);
    let key = || tmux(h, &["display-message", "-p", "-t", pane, "#{@zygo-pane}"]);
    let record = || h.store(WS_ID).read().unwrap().unwrap().members.get(&key()).cloned();
    assert!(until(BOUND, || record().is_some_and(|m| m.state == MemberState::Ended)), "{}", err_of(h, name));
    record().unwrap()
}

/// `#{window_name}` of the window of `pane`, and `@zygo-name` of `pane`.
fn window_and_pane_name(h: &Harness, pane: &str) -> (String, String) {
    let get = |f: &str| tmux(h, &["display-message", "-p", "-t", pane, f]);
    (get("#{window_name}"), get("#{@zygo-name}"))
}

#[test] // D14: a first hand start gets a derived name, and its own automatic window takes it
fn a_first_hand_start_gets_a_derived_name_and_names_its_window() {
    let Some(h) = Harness::new() else { return };
    hand_session(&h);
    let (pane, _) = waiting_hand_window(&h, "a", &["claude"]);
    assert_eq!(tmux(&h, &["display-message", "-p", "-t", &pane, "#{automatic-rename}"]), "1");
    let m = run_hand(&h, "a", &pane);
    let name = m.name.clone().unwrap_or_default();
    assert!(m.name_derived && name.starts_with("app-"), "{m:?}");
    assert_eq!(window_and_pane_name(&h, &pane), (name.clone(), name));
}

#[test] // D15: each new session gets another name; `--name` names the window too
fn two_hand_starts_get_different_names() {
    let Some(h) = Harness::new() else { return };
    hand_session(&h);
    let names: Vec<String> = [("a", &["claude"][..]), ("b", &["claude"]), ("c", &["claude", "--name", "elena"])]
        .into_iter()
        .map(|(start, args)| {
            let (pane, _) = waiting_hand_window(&h, start, args);
            let name = run_hand(&h, start, &pane).name.unwrap_or_default();
            assert_eq!(window_and_pane_name(&h, &pane), (name.clone(), name.clone()));
            name
        })
        .collect();
    assert!(names[0] != names[1] && names[2] == "elena", "{names:?}");
}

#[test] // a window name that the user chose stays; a name that zygo gave the window is replaced
fn a_hand_start_keeps_a_window_name_that_the_user_chose() {
    let Some(h) = Harness::new() else { return };
    hand_session(&h);
    let (pane, _) = waiting_hand_window(&h, "a", &["claude"]);
    tmux(&h, &["rename-window", "-t", &pane, "mine"]);
    let m = run_hand(&h, "a", &pane);
    assert!(m.name_derived && m.name.is_some(), "{m:?}");
    assert_eq!(window_and_pane_name(&h, &pane), ("mine".to_string(), String::new()));
    // The window has the name of an earlier session of this pane.
    let (pane, _) = waiting_hand_window(&h, "b", &["claude"]);
    h.store(WS_ID)
        .update_existing(BOUND, &mut |ws| {
            let mut old = MemberRecord::new(claude());
            old.name = Some("app-old".into());
            ws.members.insert("kaaaaaaab".into(), old);
            Ok(())
        })
        .unwrap();
    tmux(&h, &["rename-window", "-t", &pane, "app-old"]);
    tmux(&h, &["set-option", "-p", "-t", &pane, "@zygo-name", "app-old"]);
    let name = run_hand(&h, "b", &pane).name.unwrap_or_default();
    assert_ne!(name, "app-old");
    assert_eq!(window_and_pane_name(&h, &pane), (name.clone(), name));
}

#[test] // a window with other panes keeps its name
fn a_hand_start_in_a_split_window_does_not_rename_it() {
    let Some(h) = Harness::new() else { return };
    hand_session(&h);
    let (pane, _) = waiting_hand_window(&h, "a", &["claude"]);
    tmux(&h, &["split-window", "-d", "-t", &pane, "--", "sleep 60"]);
    let m = run_hand(&h, "a", &pane);
    let name = m.name.unwrap_or_default();
    assert!(name.starts_with("app-"), "{name}");
    let (window, on_pane) = window_and_pane_name(&h, &pane);
    assert!(window != name && on_pane.is_empty(), "{window} {on_pane}");
}

const EARLIER: &str = "22222222-2222-4222-8222-222222222222";

/// The key on `pane` once a record under it has run and ended.
fn ran_in(h: &Harness, pane: &str) -> String {
    let key = || tmux(h, &["display-message", "-p", "-t", pane, "#{@zygo-pane}"]);
    let ran =
        || h.store(WS_ID).read().unwrap().unwrap().members.get(&key()).is_some_and(|m| m.state == MemberState::Ended && m.zygo_session.is_some());
    assert!(until(BOUND, ran), "{}", err_of(h, "hand"));
    key()
}

#[test] // D15: a new session in the pane of an ended one gets a new key and an empty mailbox; the pane keeps its name
fn a_new_session_in_an_ended_pane_gets_a_new_key_and_keeps_the_pane_name() {
    let Some(h) = Harness::new() else { return };
    let (pane, _, _) = hand_in_an_ended_pane(&h, "elena", false, EARLIER, &["claude"]);
    let key = ran_in(&h, &pane);
    assert_ne!(key, "kaaaaaaab");
    let ws = h.store(WS_ID).read().unwrap().unwrap();
    assert_eq!((ws.members[&key].name.as_deref(), ws.members["kaaaaaaab"].name.as_deref()), (Some("elena"), None));
    assert!(ws.panes.iter().any(|p| p.key == key) && !ws.panes.iter().any(|p| p.key == "kaaaaaaab"), "{:?}", ws.panes);
    let md = mail_dir(&h.paths, WS_ID);
    assert_eq!((mail_store::unread(&md, "kaaaaaaab").unwrap(), mail_store::unread(&md, &key).unwrap()), (1, 0));
}

#[test] // D15: a derived name is the earlier session's own: the new session in the pane gets another one
fn a_new_session_in_an_ended_pane_with_a_derived_name_gets_another_name() {
    let Some(h) = Harness::new() else { return };
    let (pane, _, _) = hand_in_an_ended_pane(&h, "app-earlier", true, EARLIER, &["claude"]);
    let key = ran_in(&h, &pane);
    assert_ne!(key, "kaaaaaaab");
    let ws = h.store(WS_ID).read().unwrap().unwrap();
    assert_eq!(ws.members["kaaaaaaab"].name.as_deref(), Some("app-earlier"));
    assert!(ws.members[&key].name_derived && ws.members[&key].name.as_deref().is_some_and(|n| n != "app-earlier"), "{:?}", ws.members[&key]);
}

#[test] // the resume of the pane's own agent session keeps its key, its name and its mailbox
fn a_resume_in_its_own_pane_keeps_the_key() {
    let Some(h) = Harness::new() else { return };
    let (pane, _, msg) = hand_in_an_ended_pane(&h, "elena", false, EARLIER, &["claude", "--", "--resume", EARLIER]);
    assert_eq!(ran_in(&h, &pane), "kaaaaaaab");
    let ws = h.store(WS_ID).read().unwrap().unwrap();
    assert_eq!((ws.members.len(), ws.members["kaaaaaaab"].name.as_deref()), (1, Some("elena")));
    let md = mail_dir(&h.paths, WS_ID);
    assert_eq!(mail_store::unread(&md, "kaaaaaaab").unwrap(), 0);

    // A different conversation in the same pane cannot restore the retained message.
    let store = h.store(WS_ID);
    let claim = |id: &str| {
        store
            .update_existing(BOUND, &mut |ws| {
                let member = ws.members.get_mut("kaaaaaaab").unwrap();
                member.state = MemberState::Running;
                member.zygo_session = Some("recovery-launch".into());
                member.pending = None;
                member.agent_session = Some(id.into());
                Ok(())
            })
            .unwrap()
            .unwrap();
    };
    claim(OTHER_ID);
    zygo_workspace::mail::restore(&store, "kaaaaaaab", "recovery-launch", claude(), OTHER_ID).unwrap();
    assert_eq!(mail_store::unread(&md, "kaaaaaaab").unwrap(), 0);

    claim(EARLIER);
    zygo_workspace::mail::restore(&store, "kaaaaaaab", "recovery-launch", claude(), EARLIER).unwrap();
    let recovered = mail_store::read(&md, "kaaaaaaab", 8).unwrap();
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].id, msg.id);
    assert_eq!(recovered[0].body, msg.body);
}
