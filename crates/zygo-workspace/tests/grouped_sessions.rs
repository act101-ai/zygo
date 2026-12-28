//! Auto-tmux node N2: grouped-session multiplexer operations, D4 server selection, and group-aware `down`, `ls` and
//! `snapshot` (auto-tmux design §4.2, §4.3).
//!
//! Every tmux test uses a `PrivateServer` (its own socket); no call reaches the default tmux server. The stand-in
//! tests need no tmux. The default server is selected by `socket: None` and is never called.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use tempfile::TempDir;
use zygo_config::{Config, Loadout};
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_workspace::down::{self, DownOpts, DownTarget, ProcIdentity};
use zygo_workspace::identity::workspace_id;
use zygo_workspace::mux::testing::{require_tmux, PrivateServer};
use zygo_workspace::mux::{self, grouped_view_name, Multiplexer, MuxError};
use zygo_workspace::state::{MemberRecord, Phase, Store, Workspace};
use zygo_workspace::up::{self, AutoTmuxServer, UpOpts};
use zygo_workspace::{admin, repair, snapshot};

const ID: &str = "0123456789abcdef";
const S5: Duration = Duration::from_secs(5);

/// An executable `#!/bin/sh` file at `path`. A child process writes it, so this process never holds it open for
/// writing: a test thread that forks at that time would keep that descriptor, and an exec of the file would then fail
/// with "Text file busy".
fn script(path: &Path, body: &str) -> PathBuf {
    let mut c = Command::new("/bin/sh").args(["-c", r#"cat > "$1" && chmod 755 "$1""#, "sh"]).arg(path).stdin(Stdio::piped()).spawn().unwrap();
    std::io::Write::write_all(&mut c.stdin.take().unwrap(), format!("#!/bin/sh\n{body}\n").as_bytes()).unwrap();
    assert!(c.wait().unwrap().success(), "cannot write {}", path.display());
    path.to_path_buf()
}

fn paths(p: &Path) -> Paths {
    Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    }
}

/// The state of workspace `app` (session `zygo-app`) on `socket`, in phase `up`.
fn state(p: &Paths, root: &Path, socket: &Path) -> Store {
    let store = Store::open(p, ID);
    store
        .update(S5, &mut |ws| {
            ws.name = "app".into();
            ws.tmux_session = "zygo-app".into();
            ws.common_dir = root.join(".git");
            ws.main_root = root.to_path_buf();
            ws.loadout = "solo".into();
            ws.tmux_socket = Some(socket.to_path_buf());
            ws.phase = Phase::Up;
            Ok(())
        })
        .unwrap();
    store
}

fn phase(store: &Store) -> Phase {
    store.read().unwrap().unwrap().phase
}

// ---- stand-in tmux ----

/// `<dir>/tmux`: logs each call; `list-sessions` prints `<dir>/rows`; `kill-session -t <x>` succeeds, or prints the
/// line of `<dir>/err-<x>` and fails.
fn stand_in(dir: &Path, rows: &[&str]) -> PathBuf {
    fs::write(dir.join("rows"), rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    let d = dir.display();
    script(
        &dir.join("tmux"),
        &format!(
            "printf '%s\\n' \"$*\" >> '{d}/log'\n\
             for a in \"$@\"; do case \"$a\" in list-sessions) cat '{d}/rows'; exit 0;; esac; t=$a; done\n\
             if [ -e '{d}/err-'\"$t\" ]; then cat '{d}/err-'\"$t\" >&2; exit 1; fi\nexit 0"
        ),
    )
}

/// The targets of the `kill-session` calls, in order.
fn kills(dir: &Path) -> Vec<String> {
    let log = fs::read_to_string(dir.join("log")).unwrap_or_default();
    log.lines().filter(|l| l.contains(" kill-session ")).map(|l| l.rsplit(' ').next().unwrap().to_string()).collect()
}

const ROWS: [&str; 6] =
    ["$0|zygo-app|zygo-app", "$1|zygo-app|zygo-view-one", "$2|zygo-app|zygo-view-two", "$3||zygo-ap", "$4|zygo-apps|zygo-apps", "$5|zygo-apps|a|b"];

#[test] // the views go first and the base last, by id; a session whose name is a prefix or an extension stays
fn kill_session_group_kills_the_views_before_the_base() {
    let t = TempDir::new().unwrap();
    let m = mux::open(stand_in(t.path(), &ROWS), None);
    assert_eq!(m.group_views("zygo-app").unwrap(), ["zygo-view-one", "zygo-view-two"]);
    m.kill_session_group("zygo-app").unwrap();
    assert_eq!(kills(t.path())[..3], ["$1", "$2", "=zygo-app:"]);
    assert!(kills(t.path()).iter().all(|k| !["$3", "$4", "$5"].contains(&k.as_str())), "{:?}", kills(t.path()));
}

#[test] // a group whose name is not the base's name is found through the base's row
fn kill_session_group_follows_the_group_of_the_base() {
    let t = TempDir::new().unwrap();
    let m = mux::open(stand_in(t.path(), &["$0|x\\|y|zygo-app", "$1|x\\|y|other", "$2||zygo-b"]), None);
    assert_eq!(m.group_views("zygo-app").unwrap(), ["other"]);
}

#[test] // a failed kill of one view does not stop the other kills, and the error is returned; a gone view is no error
fn kill_session_group_goes_on_after_a_failed_kill() {
    let t = TempDir::new().unwrap();
    let m = mux::open(stand_in(t.path(), &ROWS), None);
    fs::write(t.path().join("err-$1"), "server exploded\n").unwrap();
    fs::write(t.path().join("err-$2"), "can't find session: $2\n").unwrap();
    assert_eq!(m.kill_session_group("zygo-app"), Err(MuxError::Failed { message: "server exploded".into() }));
    assert_eq!(kills(t.path())[..3], ["$1", "$2", "=zygo-app:"]);
}

#[test] // nothing to kill is `Gone`, as for `kill_session`; a refused name spawns nothing
fn kill_session_group_on_nothing_is_gone() {
    let t = TempDir::new().unwrap();
    let m = mux::open(stand_in(t.path(), &[]), None);
    fs::write(t.path().join("err-=zygo-app:"), "can't find session: zygo-app\n").unwrap();
    assert!(m.kill_session_group("zygo-app").unwrap_err().is_gone());
    fs::remove_file(t.path().join("log")).unwrap();
    assert!(m.kill_session_group("app").is_err());
    assert!(!t.path().join("log").exists());
}

#[test] // `ls` asks for the clients of the whole group, with the session's own count for an ungrouped session
fn ls_counts_the_clients_of_the_session_group() {
    let t = TempDir::new().unwrap();
    let sock = t.path().join("sock");
    fs::create_dir(&sock).unwrap();
    fs::set_permissions(&sock, fs::Permissions::from_mode(0o700)).unwrap();
    let p = paths(t.path());
    state(&p, t.path(), &sock.join("s"));
    let d = t.path().display();
    let tmux = script(
        &t.path().join("tmux"),
        &format!(
            "case \" $* \" in *' -V '*) echo 'tmux 3.4';; *' show-options '*) echo {ID};;\n\
             *' display-message '*) echo \"$*\" >> '{d}/log'; echo 2;; esac"
        ),
    );
    assert_eq!(admin::list(&p, &tmux)[0].clients, Some(2));
    let log = fs::read_to_string(t.path().join("log")).unwrap();
    assert!(log.contains("#{?session_grouped,#{session_group_attached},#{session_attached}}"), "{log}");
}

#[test]
fn grouped_view_names_are_fresh_session_names() {
    let (a, b) = (grouped_view_name(), grouped_view_name());
    assert_ne!(a, b);
    let rest = a.strip_prefix("zygo-view-").expect("the prefix");
    assert!(zygo_workspace::identity::valid_name(rest), "{a}");
}

// ---- D4 server selection ----

fn select(ws: Option<&Workspace>, config: &Config, runtime: Option<&Path>, systemd: bool) -> Result<AutoTmuxServer, up::Exit> {
    up::select_auto_tmux_server(ws, config, ID, runtime, systemd.then(|| Path::new("/bin/systemd-run")))
}

fn sliced_config() -> Config {
    let mut c = Config::default();
    c.workspace.default_loadout = "s".into();
    c.loadout.insert("s".into(), Loadout { slice: Some("capped.slice".into()), window: Vec::new() });
    c
}

fn saved(socket: Option<&Path>, loadout: &str, slice: Option<&str>) -> Workspace {
    let mut w = Workspace::new(ID);
    w.name = "app".into();
    w.loadout = loadout.into();
    w.tmux_socket = socket.map(Path::to_path_buf);
    w.slice = slice.map(String::from);
    w
}

#[test] // no saved socket and no slice: the default server, also with no state
fn selection_is_the_default_server_without_a_socket_or_a_slice() {
    let want = AutoTmuxServer { socket: None, slice: None, start_wrapper: Vec::new() };
    assert_eq!(select(None, &Config::default(), None, false).unwrap(), want);
    assert_eq!(select(Some(&saved(None, "", None)), &Config::default(), None, false).unwrap(), want);
    // a workspace that `up` built with no slice does not take the slice of the default loadout
    assert_eq!(select(Some(&saved(None, "solo", None)), &sliced_config(), None, false).unwrap(), want);
}

#[test] // a saved socket wins over a configured slice; its folder is made as `up` makes it
fn selection_takes_the_saved_socket_first() {
    let t = TempDir::new().unwrap();
    let sock = t.path().join("gone/s");
    let got = select(Some(&saved(Some(&sock), "solo", None)), &sliced_config(), Some(t.path()), true).unwrap();
    assert_eq!((got.socket, got.slice), (Some(sock.clone()), None));
    assert_eq!(fs::metadata(sock.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
}

#[test] // a configured slice gives the own socket and the start wrapper; a stored slice does the same
fn selection_takes_the_own_socket_for_a_slice() {
    let t = TempDir::new().unwrap();
    let own = up::own_socket(t.path(), ID);
    let got = select(None, &sliced_config(), Some(t.path()), true).unwrap();
    assert_eq!((got.socket.as_deref(), got.slice.as_deref()), (Some(own.as_path()), Some("capped.slice")));
    assert!(got.start_wrapper.iter().any(|a| a == "--slice=capped.slice"), "{:?}", got.start_wrapper);
    let got = select(Some(&saved(None, "s", Some("capped.slice"))), &Config::default(), Some(t.path()), true).unwrap();
    assert_eq!(got.socket, Some(own));
}

#[test] // the checks of `up` refuse before any tmux call: the slice value, systemd-run, the runtime folder, AU54, AU62
fn selection_refuses_as_up_does() {
    let t = TempDir::new().unwrap();
    assert_eq!(select(None, &sliced_config(), Some(t.path()), false).unwrap_err().code, 2);
    assert_eq!(select(None, &sliced_config(), None, true).unwrap_err().code, 1);
    assert_eq!(select(Some(&saved(None, "s", Some("a b"))), &Config::default(), Some(t.path()), true).unwrap_err().code, 2);
    let quote = t.path().join("a'b/s");
    assert_eq!(select(Some(&saved(Some(&quote), "solo", None)), &Config::default(), None, false).unwrap_err().code, 2);
    fs::set_permissions(t.path(), fs::Permissions::from_mode(0o755)).unwrap();
    let open = t.path().join("s");
    assert_eq!(select(Some(&saved(Some(&open), "solo", None)), &Config::default(), None, false).unwrap_err().code, 1);
}

// ---- the real tmux ----

fn srv() -> Option<PrivateServer> {
    require_tmux()?;
    Some(PrivateServer::start())
}

fn session(s: &PrivateServer, name: &str) {
    s.run(&["new-session", "-d", "-s", name, "--", "sleep", "60"]).unwrap();
}

fn view(s: &PrivateServer, base: &str, name: &str) {
    s.run(&["new-session", "-d", "-t", &format!("={base}"), "-s", name]).unwrap();
}

fn sessions(s: &PrivateServer) -> Vec<String> {
    s.run(&["list-sessions", "-F", "#{session_name}"]).map(|o| o.lines().map(String::from).collect()).unwrap_or_default()
}

fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
    let t0 = Instant::now();
    while !ok() {
        assert!(t0.elapsed() < S5, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A control-mode client attached to `session`, which tmux counts as attached; no terminal is needed.
struct Client(Child);

impl Client {
    fn attach(s: &PrivateServer, session: &str) -> Client {
        let child = Command::new(s.program())
            .arg("-S")
            .arg(s.socket())
            .args(["-f", "/dev/null", "-C", "attach-session", "-t", &format!("={session}:")])
            .env_remove("TMUX")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        Client(child)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test] // one command sequence: the view joins the group at the window, lives while attached, and dies with the client
fn attach_grouped_attaches_a_view_that_dies_with_the_terminal() {
    let Some(s) = srv() else { return };
    session(&s, "zygo-app");
    s.run(&["set-option", "-t", "=zygo-app:", "@zygo-ws", ID]).unwrap();
    s.run(&["new-window", "-d", "-t", "=zygo-app:", "--", "sleep", "60"]).unwrap();
    // A global `on` must not reach the view (tmux before 3.8 can crash); the attach and the option are one sequence.
    s.run(&["set-option", "-t", "=zygo-app:", "destroy-unattached", "off"]).unwrap();
    s.run(&["set-option", "-g", "destroy-unattached", "on"]).unwrap();
    // The client of `attach_grouped` has no terminal here: a control-mode client reads its input from a fifo.
    let dir = TempDir::new().unwrap();
    let fifo = dir.path().join("in");
    assert!(Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    let _input = fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(&fifo).unwrap();
    let control = script(
        &dir.path().join("tmux"),
        &format!(
            "for a in \"$@\"; do [ \"$a\" = has-session ] && exec '{w}' -C \"$@\" < '{f}' > /dev/null; done\nexec '{w}' \"$@\"",
            w = s.wrapper().display(),
            f = fifo.display()
        ),
    );
    // What the view must take from the base (a window made in it is a workspace window).
    s.run(&["set-environment", "-t", "=zygo-app:", "ZYGO_WORKSPACE", ID]).unwrap();
    s.run(&["set-environment", "-r", "-t", "=zygo-app:", "ZYGO_PANE"]).unwrap();
    s.run(&["set-hook", "-t", "=zygo-app:", "after-new-window", "run-shell -b \"true 'a b' ## ;\""]).unwrap();
    s.run(&["set-option", "-g", "detach-on-destroy", "off"]).unwrap();
    let m = mux::open(control, None);
    let attach = std::thread::spawn(move || m.attach_grouped("zygo-app", "zygo-view-t", 1));
    let show = |target: &str, format: &str| s.run(&["display-message", "-p", "-t", target, format]).unwrap_or_default();
    wait_for("the view on window 1", || show("=zygo-view-t:", "#{window_index}|#{session_group}|#{session_attached}") == "1|zygo-app|1");
    assert_eq!(s.run(&["show-options", "-qv", "-t", "=zygo-view-t:", "destroy-unattached"]).unwrap(), "off");
    assert_eq!(s.run(&["show-options", "-qv", "-t", "=zygo-view-t:", "@zygo-ws"]).unwrap(), ID);
    assert_eq!(s.run(&["show-options", "-qv", "-t", "=zygo-app:", "destroy-unattached"]).unwrap(), "off");
    assert_eq!(show("=zygo-app:", "#{window_index}"), "0", "the base keeps its own current window");
    assert_eq!(s.run(&["show-options", "-qv", "-t", "=zygo-view-t:", "detach-on-destroy"]).unwrap(), "on");
    let env = |session: &str, name: &str| s.run(&["show-environment", "-t", session, name]).unwrap_or_default();
    assert_eq!(env("=zygo-view-t:", "ZYGO_WORKSPACE"), format!("ZYGO_WORKSPACE={ID}"));
    assert_eq!(env("=zygo-view-t:", "ZYGO_PANE"), "-ZYGO_PANE");
    let hooks = |session: &str| {
        s.run(&["show-hooks", "-t", session]).unwrap().lines().filter(|l| l.starts_with("after-new-window")).collect::<Vec<_>>().join("\n")
    };
    assert_eq!(hooks("=zygo-view-t:"), hooks("=zygo-app:"));
    // The detached client answers late and other clients come and go before it does: the server must live on.
    let client: i32 = s.run(&["list-clients", "-t", "=zygo-view-t", "-F", "#{client_pid}"]).unwrap().parse().unwrap();
    // SAFETY: `kill` takes plain integers; the client runs until the detach below.
    unsafe { libc::kill(client, libc::SIGSTOP) };
    s.run(&["detach-client", "-s", "=zygo-view-t"]).unwrap();
    let after = (0..3).map(|_| sessions(&s).contains(&"zygo-app".to_string())).collect::<Vec<_>>();
    // SAFETY: as above; the stopped client cannot have ended.
    unsafe { libc::kill(client, libc::SIGCONT) };
    assert_eq!(after, [true; 3], "the server ended at the detach");
    assert_eq!(attach.join().unwrap(), Ok(0));
    wait_for("the view is destroyed", || sessions(&s) == ["zygo-app"]);
}

#[test] // no base gives `Gone` and makes no session; a stale group with the base's name is refused
fn attach_grouped_refuses_a_missing_base_and_a_stale_group() {
    let Some(s) = srv() else { return };
    session(&s, "zygo-apps");
    let m = s.tmux();
    assert!(m.attach_grouped("zygo-app", "zygo-view-t", 0).unwrap_err().is_gone());
    assert_eq!(sessions(&s), ["zygo-apps"]);
    session(&s, "zygo-app");
    view(&s, "zygo-app", "zygo-view-old");
    s.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
    session(&s, "zygo-app");
    let err = m.attach_grouped("zygo-app", "zygo-view-t", 0).unwrap_err();
    assert!(err.to_string().contains("still run"), "{err}");
    assert_eq!(sessions(&s), ["zygo-app", "zygo-apps", "zygo-view-old"]);
}

#[test] // the whole group goes, also when only views are left; sessions with a common prefix stay
fn kill_session_group_on_the_real_server() {
    let Some(s) = srv() else { return };
    for name in ["zygo-app", "zygo-apps", "zygo-ap"] {
        session(&s, name);
    }
    view(&s, "zygo-app", "zygo-view-a");
    view(&s, "zygo-app", "zygo-view-b");
    view(&s, "zygo-apps", "zygo-view-s");
    let m = s.tmux();
    m.kill_session_group("zygo-app").unwrap();
    assert_eq!(sessions(&s), ["zygo-ap", "zygo-apps", "zygo-view-s"]);
    s.run(&["kill-session", "-t", "=zygo-apps:"]).unwrap();
    assert_eq!(m.group_views("zygo-apps").unwrap(), ["zygo-view-s"]);
    m.kill_session_group("zygo-apps").unwrap();
    assert_eq!(sessions(&s), ["zygo-ap"]);
    assert!(m.kill_session_group("zygo-app").unwrap_err().is_gone());
}

#[test] // a process in a pane of the group kills the group: each session is gone, the pane's own base last
fn kill_session_group_from_inside_a_pane_of_the_group() {
    let Some(s) = srv() else { return };
    session(&s, "zygo-app");
    view(&s, "zygo-app", "zygo-view-a");
    s.run(&["set-hook", "-g", "session-closed", "run-shell true"]).unwrap();
    let t = TempDir::new().unwrap();
    let log = t.path().join("log");
    let logging = script(&t.path().join("tmux"), &format!("echo \"$*\" >> '{}'\nexec '{}' \"$@\"", log.display(), s.wrapper().display()));
    mux::open(logging, None).kill_session_group("zygo-app").unwrap();
    let log = fs::read_to_string(log).unwrap();
    let kills: Vec<&str> = log.lines().filter(|l| l.contains("kill-session")).collect();
    assert!(kills.len() == 2 && kills[1].ends_with("=zygo-app:"), "{kills:?}");
    assert!(sessions(&s).is_empty());
}

fn ident(_: &str) -> Option<ProcIdentity> {
    Some(ProcIdentity { mnt_ns: "mnt:[1]".into(), pid_ns: "pid:[1]".into(), comm: Some("tmux: server".into()) })
}

fn down_opts(t: &Path, s: &PrivateServer) -> DownOpts {
    DownOpts {
        target: DownTarget::Name("app".into()),
        now: false,
        timeout: None,
        wait: false,
        cwd: t.to_path_buf(),
        zygo: script(&t.join("zygo"), "exit 0"),
        tmux: s.wrapper().to_path_buf(),
        tmux_env: None,
        tmux_pane: None,
        zygo_session: None,
        proc_probe: ident,
        paths: paths(t),
        config: Config::default(),
    }
}

fn run_down(o: &DownOpts) -> (i32, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = down::run(o, &mut out, &mut err);
    (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
}

/// `zygo-app` of workspace `ID` with one view that carries the workspace id, and the state.
fn workspace(s: &PrivateServer, t: &Path) -> Store {
    session(s, "zygo-app");
    s.run(&["set-option", "-t", "=zygo-app:", "@zygo-ws", ID]).unwrap();
    view(s, "zygo-app", "zygo-view-a");
    s.run(&["set-option", "-t", "=zygo-view-a:", "@zygo-ws", ID]).unwrap();
    state(&paths(t), t, s.socket())
}

#[test] // `down` stops the views with the base
fn down_kills_the_grouped_views() {
    let Some(s) = srv() else { return };
    let t = TempDir::new().unwrap();
    let store = workspace(&s, t.path());
    session(&s, "zygo-apps");
    let (code, out, err) = run_down(&down_opts(t.path(), &s));
    assert_eq!((code, out.as_str()), (0, "zygo: app is down (0 agents saved)\n"), "{err}");
    assert_eq!(sessions(&s), ["zygo-apps"]);
    assert_eq!(phase(&store), Phase::Down);
}

#[test] // base gone, views alive: nothing can drain them, so only `--now` stops them
fn down_with_only_views_left_needs_now() {
    let Some(s) = srv() else { return };
    let t = TempDir::new().unwrap();
    let store = workspace(&s, t.path());
    s.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
    let mut o = down_opts(t.path(), &s);
    let (code, _, err) = run_down(&o);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("grouped views still run its panes"), "{err}");
    assert_eq!((sessions(&s), phase(&store)), (vec!["zygo-view-a".to_string()], Phase::Up));
    o.now = true;
    let (code, out, err) = run_down(&o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is down (0 agents saved)\n"), "{err}");
    assert!(sessions(&s).is_empty());
    assert_eq!(phase(&store), Phase::Down);
}

#[test] // base gone and the group is not this workspace's: nothing is killed
fn down_leaves_a_group_that_it_does_not_own() {
    let Some(s) = srv() else { return };
    let t = TempDir::new().unwrap();
    session(&s, "zygo-app");
    view(&s, "zygo-app", "mine");
    s.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
    state(&paths(t.path()), t.path(), s.socket());
    let mut o = down_opts(t.path(), &s);
    o.now = true;
    let (code, out, err) = run_down(&o);
    assert_eq!((code, out.as_str()), (0, "zygo: app is not running\n"), "err: {err}");
    assert_eq!(sessions(&s), ["mine"]);
}

#[test] // `$TMUX_PANE` of a shared window counts as inside the workspace, also when tmux answers with the view's name
fn down_from_a_view_pane_detaches() {
    let t = TempDir::new().unwrap();
    let sock = t.path().join("sock");
    fs::create_dir(&sock).unwrap();
    fs::set_permissions(&sock, fs::Permissions::from_mode(0o700)).unwrap();
    state(&paths(t.path()), t.path(), &sock.join("s"));
    let tmux = script(
        &t.path().join("tmux"),
        "case \" $* \" in *' -V '*) echo 'tmux 3.4';; *'#{session_name}'*) echo 'zygo-view-a|zygo-app';; *' list-sessions '*) echo 4242;; esac",
    );
    let out = Command::new("git").current_dir(t.path()).args(["init", "-q"]).status().unwrap();
    assert!(out.success());
    let o = DownOpts {
        target: DownTarget::Session(Some(ID.into())),
        now: false,
        timeout: None,
        wait: false,
        cwd: t.path().to_path_buf(),
        zygo: script(&t.path().join("zygo"), "exit 0"),
        tmux,
        tmux_env: Some(format!("{},1,0", sock.join("s").display()).into()),
        tmux_pane: Some("%3".into()),
        zygo_session: None,
        proc_probe: ident,
        paths: paths(t.path()),
        config: Config::default(),
    };
    let (code, out, err) = run_down(&o);
    assert_eq!((code, out.as_str()), (0, "zygo: down started; end your turn\n"), "{err}");
}

#[test] // the real `ls`: two terminals on two views count as two clients of the workspace
fn ls_counts_two_views_on_the_real_server() {
    let Some(s) = srv() else { return };
    let t = TempDir::new().unwrap();
    workspace(&s, t.path());
    view(&s, "zygo-app", "zygo-view-b");
    let clients = || admin::list(&paths(t.path()), s.wrapper())[0].clients;
    assert_eq!(clients(), Some(0));
    let _a = Client::attach(&s, "zygo-view-a");
    let _b = Client::attach(&s, "zygo-view-b");
    wait_for("two clients", || clients() == Some(2));
}

#[test] // the snapshot of the base has the windows that a view made
fn snapshot_of_the_base_has_the_windows_of_the_group() {
    let Some(s) = srv() else { return };
    let t = TempDir::new().unwrap();
    let store = workspace(&s, t.path());
    s.run(&["new-window", "-d", "-t", "=zygo-view-a:", "--", "sleep", "60"]).unwrap();
    snapshot::run(&paths(t.path()), &s.tmux(), ID, None, true, S5).unwrap();
    let windows: Vec<u32> = store.read().unwrap().unwrap().windows.iter().map(|w| w.index).collect();
    assert_eq!(windows, [0, 1]);
}

#[test] // the hooks of a new session: the first window that `new_session` held closes with its command again
fn install_workspace_hooks_sets_up_the_session() {
    let Some(s) = srv() else { return };
    session(&s, "zygo-app");
    s.run(&["set-option", "-w", "-t", "=zygo-app:0", "remain-on-exit", "on"]).unwrap();
    let m = s.tmux();
    up::install_workspace_hooks(&m, "zygo-app", Path::new("/x/zygo"), ID, 0, true).unwrap();
    assert_eq!(s.run(&["show-options", "-w", "-qv", "-t", "=zygo-app:0", "remain-on-exit"]).unwrap(), "off");
    assert_eq!(s.run(&["show-options", "-qv", "-t", "=zygo-app:", "destroy-unattached"]).unwrap(), "off");
    assert_eq!(s.run(&["show-environment", "-t", "=zygo-app:", "ZYGO_WORKSPACE"]).unwrap(), format!("ZYGO_WORKSPACE={ID}"));
    for event in ["after-new-window", "after-kill-pane"] {
        let hooks = s.run(&["show-hooks", "-t", "=zygo-app:", event]).unwrap();
        assert!(hooks.contains(event) && hooks.contains("ws snapshot"), "{hooks}");
    }
    let next = m
        .new_window(&mux::NewWindow { session: "zygo-app", name: None, start_dir: Path::new("/"), argv: &["sleep".into(), "60".into()], hold: false })
        .unwrap();
    up::install_window_hooks(&m, "zygo-app", Path::new("/x/zygo"), ID, next).unwrap();
    let hooks = s.run(&["show-hooks", "-w", "-t", &format!("=zygo-app:{next}"), "pane-exited"]).unwrap();
    assert!(hooks.contains("ws snapshot"), "{hooks}");
}

// ---- repair of a dead phase (W§8.1 step 5) ----

/// The phases that a dead `up` or `down` leaves.
const DEAD: [Phase; 3] = [Phase::Stopping, Phase::Draining, Phase::Building];

/// The base `zygo-app` of workspace `id` with one grouped view and a session of another name.
fn base_and_view(s: &PrivateServer, id: &str) {
    session(s, "zygo-app");
    session(s, "other");
    s.run(&["set-option", "-t", "=zygo-app:", "@zygo-ws", id]).unwrap();
    view(s, "zygo-app", "zygo-view-a");
    s.run(&["set-option", "-t", "=zygo-view-a:", "@zygo-ws", id]).unwrap();
}

fn set_phase(store: &Store, phase: Phase) {
    store
        .update(S5, &mut |ws| {
            ws.phase = phase;
            Ok(())
        })
        .unwrap();
}

/// [`base_and_view`] of workspace `ID` and a state in `dead`.
fn dead(t: &Path, s: &PrivateServer, dead: Phase) -> Store {
    base_and_view(s, ID);
    let store = state(&paths(t), t, s.socket());
    set_phase(&store, dead);
    store
}

/// A member of the state whose launcher is live while the returned lock is held.
fn live_member(t: &Path, store: &Store) -> fs::File {
    let dir = paths(t).sessions_dir.join("01LIVE");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("token"), "t").unwrap();
    let lock = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join("pid")).unwrap();
    fs4::FileExt::try_lock(&lock).unwrap();
    store
        .update(S5, &mut |ws| {
            let mut m = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
            m.zygo_session = Some("01LIVE".into());
            m.clean_stop = true;
            ws.members.insert("kaaaaaaaa".into(), m);
            Ok(())
        })
        .unwrap();
    lock
}

fn repair_dead(store: &Store, s: &PrivateServer) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    repair::repair(store, &s.tmux(), Path::new("/x/zygo"), &mut out, &mut err).unwrap();
}

#[test] // a view keeps the windows of the base alive, so the whole group goes
fn repair_of_stopping_kills_the_grouped_views_with_the_base() {
    let Some(s) = srv() else { return };
    let t = TempDir::new().unwrap();
    let store = dead(t.path(), &s, Phase::Stopping);
    repair_dead(&store, &s);
    assert_eq!(sessions(&s), ["other"]);
    assert_eq!(phase(&store), Phase::Down);
}

#[test] // the base is gone, an owned view still holds the panes and no agent is live
fn repair_of_a_dead_phase_kills_the_owned_views_of_a_gone_base() {
    for from in DEAD {
        let Some(s) = srv() else { return };
        let t = TempDir::new().unwrap();
        let store = dead(t.path(), &s, from);
        s.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
        repair_dead(&store, &s);
        assert_eq!(sessions(&s), ["other"], "{from:?}");
        assert_eq!(phase(&store), Phase::Down, "{from:?}");
    }
}

#[test] // an agent that still runs in a view is not killed and not recorded as down; `down` then handles the views
fn repair_of_a_dead_phase_keeps_a_live_member_of_a_gone_base() {
    for from in DEAD {
        let Some(s) = srv() else { return };
        let t = TempDir::new().unwrap();
        let store = dead(t.path(), &s, from);
        s.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
        let _live = live_member(t.path(), &store);
        repair_dead(&store, &s);
        assert_eq!(sessions(&s), ["other", "zygo-view-a"], "{from:?}");
        assert_eq!(phase(&store), Phase::Up, "{from:?}");
        assert!(!store.read().unwrap().unwrap().members["kaaaaaaaa"].clean_stop, "{from:?}");
    }
}

#[test] // `down --now` stops the live agent of a gone base, after an earlier repair or with its own
fn down_now_stops_the_views_after_a_repair_of_a_gone_base() {
    for from in DEAD {
        for repaired_before in [true, false] {
            let Some(s) = srv() else { return };
            let t = TempDir::new().unwrap();
            let store = dead(t.path(), &s, from);
            s.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
            let _live = live_member(t.path(), &store);
            if repaired_before {
                repair_dead(&store, &s);
                assert_eq!(phase(&store), Phase::Up);
            }
            let mut o = down_opts(t.path(), &s);
            o.now = true;
            let (code, out, err) = run_down(&o);
            assert_eq!((code, out.as_str()), (0, "zygo: app is down (0 agents saved)\n"), "{from:?} {repaired_before}: {err}");
            assert_eq!(sessions(&s), ["other"], "{from:?} {repaired_before}");
            assert_eq!(phase(&store), Phase::Down, "{from:?} {repaired_before}");
        }
    }
}

/// A repository `app` whose base `zygo-app` is gone while the view `zygo-view-a` of the workspace still runs; the
/// state has `phase`. Returns the repository, its workspace id and the store.
fn gone_base(t: &TempDir, s: &PrivateServer, phase: Phase) -> (PathBuf, String, Store) {
    let repo = t.path().canonicalize().unwrap().join("app");
    fs::create_dir(&repo).unwrap();
    let git = Command::new("git").args(["init", "-q", "-b", "main"]).current_dir(&repo).env("GIT_CONFIG_GLOBAL", "/dev/null").status();
    assert!(git.unwrap().success());
    let id = workspace_id(&repo.join(".git"));
    base_and_view(s, &id);
    let store = Store::open(&paths(t.path()), &id);
    store
        .update(S5, &mut |ws| {
            ws.name = "app".into();
            ws.tmux_session = "zygo-app".into();
            ws.common_dir = repo.join(".git");
            ws.main_root = repo.clone();
            ws.loadout = "solo".into();
            ws.tmux_socket = Some(s.socket().to_path_buf());
            ws.phase = phase;
            Ok(())
        })
        .unwrap();
    s.run(&["kill-session", "-t", "=zygo-app:"]).unwrap();
    (repo, id, store)
}

/// `zygo up --no-attach` in `repo`: the exit code and stderr.
fn run_up(t: &Path, s: &PrivateServer, repo: &Path) -> (i32, String) {
    let o = UpOpts {
        name: None,
        loadout: None,
        reset: false,
        no_attach: true,
        cwd: repo.to_path_buf(),
        zygo: script(&t.join("zygo"), "exec sleep 30"),
        tmux: s.wrapper().to_path_buf(),
        tmux_env: None,
        zygo_session: None,
        vars: [("PATH".into(), std::env::var_os("PATH").unwrap_or_default())].into(),
        paths: paths(t),
        config: Config::default(),
        default_loadout_set: false,
        git: None,
        runtime_dir: None,
        systemd_run: None,
        proc_dir: None,
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = up::testing::run_with(&o, &mut out, &mut err);
    (code, String::from_utf8(err).unwrap())
}

const GONE_VIEWS: &str =
    "zygo: app: tmux session zygo-app is gone but grouped views still run its panes; close those terminals or run zygo down --now -- app\n";

#[test] // `up` and `attach` with the base gone and a live agent in a view: one line, no new session, the pane stays
fn up_after_a_repair_of_a_gone_base_refuses_and_keeps_the_live_agent() {
    for from in DEAD.into_iter().chain([Phase::Up]) {
        let Some(s) = srv() else { return };
        let t = TempDir::new().unwrap();
        let (repo, _, store) = gone_base(&t, &s, from);
        let _live = live_member(t.path(), &store);
        let pane = || s.run(&["list-panes", "-t", "=zygo-view-a:", "-F", "#{pane_pid}|#{pane_dead}"]).unwrap();
        let before = pane();
        assert_eq!(run_up(t.path(), &s, &repo), (1, GONE_VIEWS.to_string()), "{from:?}");
        assert_eq!(sessions(&s), ["other", "zygo-view-a"], "{from:?}");
        assert_eq!(pane(), before, "{from:?}");
        let ws = store.read().unwrap().unwrap();
        assert_eq!((ws.phase, ws.members.len()), (Phase::Up, 1), "{from:?}");
        // The attach verb says the same.
        let exe = std::env::current_exe().unwrap();
        let o = Command::new(exe)
            .args(["--exact", "attach_in_a_child", "--nocapture", "--include-ignored"])
            .env("ZYGO_TEST_ATTACH", t.path())
            .env("ZYGO_TEST_TMUX", s.wrapper())
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&o.stderr).contains(GONE_VIEWS), "{from:?}: {}", String::from_utf8_lossy(&o.stderr));
    }
}

/// The body of an `attach` whose stderr the parent test reads: `attach` prints to the process streams.
#[test]
#[ignore = "run by up_after_a_repair_of_a_gone_base_refuses_and_keeps_the_live_agent"]
fn attach_in_a_child() {
    let Some(t) = std::env::var_os("ZYGO_TEST_ATTACH").map(PathBuf::from) else { return };
    let tmux = PathBuf::from(std::env::var_os("ZYGO_TEST_TMUX").unwrap());
    assert_eq!(up::attach(&paths(&t), &tmux, None, Some("app"), &t), 1);
}

#[test] // no live agent and phase `up`: the views of this workspace go before the new base; another's view stays
fn up_replaces_a_gone_base_and_kills_only_the_views_that_it_owns() {
    let Some(s) = srv() else { return };
    let t = TempDir::new().unwrap();
    let (repo, _, store) = gone_base(&t, &s, Phase::Up);
    view(&s, "zygo-view-a", "zygo-view-b");
    s.run(&["set-option", "-t", "=zygo-view-b:", "@zygo-ws", "fedcba9876543210"]).unwrap();
    let (code, err) = run_up(t.path(), &s, &repo);
    assert_eq!(code, 0, "{err}");
    assert_eq!(sessions(&s), ["other", "zygo-app", "zygo-view-b"], "{err}");
    assert_eq!(phase(&store), Phase::Up);
}

#[test] // the same, with no view of another: the new base takes a grouped attach again
fn up_after_leftover_views_leaves_a_base_that_takes_a_view() {
    let Some(s) = srv() else { return };
    let t = TempDir::new().unwrap();
    let (repo, _, _) = gone_base(&t, &s, Phase::Up);
    let (code, err) = run_up(t.path(), &s, &repo);
    assert_eq!(code, 0, "{err}");
    assert_eq!(sessions(&s), ["other", "zygo-app"], "{err}");
}

#[test] // D15: a new key for a pane is one write; a write that fails leaves the pane with its earlier key
fn a_new_identity_key_that_cannot_be_written_leaves_the_earlier_key() {
    let Some(s) = srv() else { return };
    let t = TempDir::new().unwrap();
    session(&s, "zygo-app");
    let store = state(&paths(t.path()), t.path(), s.socket());
    let pane = s.run(&["list-panes", "-t", "=zygo-app:", "-F", "#{pane_id}"]).unwrap().trim().to_string();
    s.run(&["set-option", "-p", "-t", &pane, "@zygo-pane", "kaaaaaaaa"]).unwrap();
    let on_pane = || s.run(&["display-message", "-p", "-t", &pane, "#{@zygo-pane}"]).unwrap().trim().to_string();
    // A state that the new records take over the 1 MiB limit.
    let pad = |n: usize| {
        store
            .update(S5, &mut |ws| {
                let mut m = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
                m.extra.insert("pad".into(), serde_json::Value::from("x".repeat(n)));
                ws.members.insert("kaaaaaaaa".into(), m);
                Ok(())
            })
            .unwrap();
        fs::metadata(store.dir().join("workspace.json")).unwrap().len() as usize
    };
    let base = pad(0);
    pad(1024 * 1024 - 20 - base);
    let before = fs::read(store.dir().join("workspace.json")).unwrap();
    let kind: Agent = "claude-code".parse().unwrap();
    assert!(snapshot::new_identity_key(&store, &s.tmux(), &pane, "kaaaaaaaa", kind, Some("elena")).is_err());
    assert_eq!((on_pane().as_str(), fs::read(store.dir().join("workspace.json")).unwrap() == before), ("kaaaaaaaa", true));
    pad(0);
    let key = snapshot::new_identity_key(&store, &s.tmux(), &pane, "kaaaaaaaa", kind, Some("elena")).unwrap();
    assert_eq!(on_pane(), key);
    let ws = store.read().unwrap().unwrap();
    assert_eq!((ws.members[&key].name.as_deref(), ws.members.len()), (Some("elena"), 2));
}
