//! Node WS-5: a workspace with a slice: its own socket, the checks before a write and the server start through
//! `systemd-run` (workspace slice design WS§6.3, WS§6.5; base spec W§8.1 steps 7 to 9).
//!
//! CI tests (WS-C4, WS§10): a stand-in tmux script and a stand-in `systemd-run` script; no `PrivateServer`, no tmux
//! server, no sleep and no clock. The tmux stand-in is the build stand-in of WS-2 (`tests/up.rs`, WS-2 plan D-e) with
//! two changes: `#{socket_path}` prints the `-S` value of the call, and `new-session` writes its environment. The `systemd-run` stand-in records its argument list
//! and its environment, drops its options up to `--` and runs the rest. Every test takes `serial()`, so no test writes
//! a script while another test forks (ETXTBSY).
#![cfg(unix)]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use tempfile::TempDir;
use zygo_config::{Config, Loadout, LoadoutPane, LoadoutWindow};
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_workspace::identity::workspace_id;
use zygo_workspace::mux::tmux::Tmux;
use zygo_workspace::mux::{Multiplexer, NewSession};
use zygo_workspace::state::{MemberRecord, MemberState, Phase, Store, Workspace};
use zygo_workspace::up::{self, UpOpts};

const SLICE: &str = "capped.slice";
const OTHER_ID: &str = "fedcba9876543210";
const AU54: &str = "zygo: the zygo path or tmux socket path holds a quote, a backslash, a $ or a control character; workspaces cannot use it";
const NO_SYSTEMD_RUN: &str = "zygo: app: slice capped.slice needs systemd-run, which is not found; nothing started";
const NO_RUNTIME: &str = "zygo: app: slice capped.slice needs a runtime folder (XDG_RUNTIME_DIR) for the tmux socket; nothing started";
const START_FAILED: &str = "zygo: app: cannot start the tmux server in slice capped.slice: ";
const SR_FAILURE: &str = "Failed to start transient scope unit: x";

static SERIAL: Mutex<()> = Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- helpers ----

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

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn canon(p: &Path) -> PathBuf {
    p.canonicalize().unwrap()
}

/// `<parent>/<name>`: a repository on `main` with one commit; returns the canonical path.
fn repo(parent: &Path, name: &str) -> PathBuf {
    fs::create_dir_all(parent).unwrap();
    git(parent, &["init", "-q", "-b", "main", name]);
    git(&parent.join(name), &["commit", "-q", "--allow-empty", "-m", "a"]);
    canon(&parent.join(name))
}

/// An executable `#!/bin/sh` program `<dir>/<name>`.
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let f = dir.join(name);
    fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
    f
}

/// A new folder with mode `mode`.
fn folder(p: &Path, mode: u32) -> PathBuf {
    fs::create_dir_all(p).unwrap();
    fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
    p.to_path_buf()
}

/// The build stand-in of WS-2 (`tests/up.rs` `BUILD_BODY`): a tmux with no server that answers each call of a full
/// `up`. Two changes: `#{socket_path}` prints the `-S` value of the call (`@D/sock/s` when the call has none), so
/// step 9 stores the socket that it asked; `new-session` writes its environment to `@D/tmux.env`.
const BUILD_BODY: &str = r##"d='@D'
printf '%s\036' "$*" >> "$d/tmux.log"
gone() { echo 'no server running on /tmp/zygo-none/s' >&2; exit 1; }
skip=; sub=; tgt=; name=; id=; prev=; last=; sock=
for a in "$@"; do
  if [ -n "$skip" ]; then
    case "$prev" in
      -t) [ -z "$tgt" ] && tgt=$a ;;
      -s) [ -z "$name" ] && name=$a ;;
      -S) [ -z "$sock" ] && sock=$a ;;
    esac
    skip=
  else
    case "$a" in
      -V) echo 'tmux 3.4'; exit 0 ;;
      -S|-t|-F|-s|-c|-x|-y|-n|-e) skip=1 ;;
      -*) ;;
      *) [ -z "$sub" ] && sub=$a ;;
    esac
  fi
  [ "$prev" = @zygo-ws ] && id=$a
  prev=$a; last=$a
done
if [ "$sub" = new-session ]; then s=$name; else s=${tgt#=}; s=${s%%:*}; fi
case "$sub" in
  new-session) env > "$d/tmux.env"; printf '%s' "$id" > "$d/ws-$s"; : > "$d/up-$s"; echo 0 ;;
  has-session) [ -f "$d/up-$s" ] || gone ;;
  show-options) [ -f "$d/up-$s" ] || gone; cat "$d/ws-$s" ;;
  display-message)
    [ -f "$d/up-$s" ] || gone
    case "$last" in
      '#{socket_path}') if [ -n "$sock" ]; then echo "$sock"; else echo "$d/sock/s"; fi ;;
      '#{pane_id}') echo '%0' ;;
      *) gone ;;
    esac ;;
  split-window) echo '%1' ;;
  new-window) echo 1 ;;
  list-panes) gone ;;
  kill-session) rm -f "$d/up-$s" ;;
esac
exit 0"##;

/// The `systemd-run` stand-in: records `$0` and its arguments (each item ends with `\037`, the record with `\036`) in
/// `@D/sr.log` and its environment in `@D/sr.env`, drops its options up to `--`, then runs `@TAIL`.
const SR_BODY: &str = r##"d='@D'
printf '%s\037' "$0" "$@" >> "$d/sr.log"
printf '\036' >> "$d/sr.log"
env > "$d/sr.env"
while [ $# -gt 0 ]; do a=$1; shift; [ "$a" = -- ] && break; done
@TAIL"##;

/// The tail of a `systemd-run` that starts its command.
const SR_GOOD: &str = r#"exec "$@""#;
/// The tail of a `systemd-run` that fails before its command runs.
const SR_FAILS: &str = "echo 'Failed to start transient scope unit: x' >&2\nexit 1";
/// The tail of a `systemd-run` that runs its command (the session is made, ours) and then fails.
const SR_FAILS_AFTER: &str = "\"$@\" >/dev/null\necho 'Failed to start transient scope unit: x' >&2\nexit 1";

/// The test folder `t` of one test: a repository `app`, the stand-ins and a 0700 runtime folder.
struct Fx {
    _td: TempDir,
    t: PathBuf,
    repo: PathBuf,
    o: UpOpts,
}

impl Fx {
    /// The folder of the tmux stand-in (its log and its session files).
    fn bt(&self) -> PathBuf {
        self.t.join("bt")
    }

    /// The folder of the `systemd-run` stand-in.
    fn sr(&self) -> PathBuf {
        self.t.join("sr")
    }

    fn id(&self) -> String {
        workspace_id(&canon(&self.repo.join(".git")))
    }

    fn store(&self) -> Store {
        Store::open(&self.o.paths, &self.id())
    }

    fn state(&self) -> Workspace {
        self.store().read().unwrap().expect("a state")
    }

    fn state_file(&self) -> PathBuf {
        self.store().dir().join("workspace.json")
    }

    fn raw(&self) -> Option<Vec<u8>> {
        fs::read(self.state_file()).ok()
    }

    /// The own socket of the workspace in runtime folder `rt` (WS§6.3 item 4).
    fn own(&self, rt: &Path) -> PathBuf {
        rt.join("zygo").join(format!("tmux-{}.sock", self.id()))
    }

    /// Rewrites the `systemd-run` stand-in with `tail`.
    fn systemd_run(&self, tail: &str) {
        let body = SR_BODY.replace("@D", &self.sr().display().to_string()).replace("@TAIL", tail);
        script(&self.sr(), "systemd-run", &body);
    }

    /// The records of the `systemd-run` stand-in: `$0`, then each argument.
    fn sr_log(&self) -> Vec<Vec<String>> {
        let s = fs::read_to_string(self.sr().join("sr.log")).unwrap_or_default();
        s.split('\u{1e}').filter(|r| !r.is_empty()).map(|r| r.split('\u{1f}').filter(|a| !a.is_empty()).map(String::from).collect()).collect()
    }

    fn sr_env(&self) -> Vec<String> {
        fs::read_to_string(self.sr().join("sr.env")).unwrap_or_default().lines().map(String::from).collect()
    }

    /// The calls of the tmux stand-in, each as `$*`.
    fn tmux_log(&self) -> Vec<String> {
        let s = fs::read_to_string(self.bt().join("tmux.log")).unwrap_or_default();
        s.split('\u{1e}').filter(|l| !l.is_empty()).map(str::to_string).collect()
    }

    fn new_sessions(&self) -> Vec<String> {
        self.tmux_log().into_iter().filter(|l| l.contains("new-session")).collect()
    }

    /// The session `zygo-app` of the tmux stand-in is gone (the server stopped).
    fn session_gone(&self) {
        fs::remove_file(self.bt().join("up-zygo-app")).unwrap();
    }

    fn run(&self) -> (i32, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = up::testing::run_with(&self.o, &mut out, &mut err);
        (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }
}

/// The config with loadout `team` (one shell pane) and its `slice`.
fn team(slice: Option<&str>) -> Config {
    let mut c = Config::default();
    let window = vec![LoadoutWindow { name: None, layout: None, pane: vec![LoadoutPane { kind: "shell".into(), ..LoadoutPane::default() }] }];
    c.loadout.insert("team".into(), Loadout { slice: slice.map(String::from), window });
    c
}

/// An `up --no-attach --loadout team` of repository `app` with loadout slice `slice`, the stand-ins (a good
/// `systemd-run`) and the 0700 runtime folder `<t>/rt`.
fn fx(slice: Option<&str>) -> Fx {
    let td = TempDir::new().unwrap();
    let t = canon(td.path());
    let repo = repo(&t, "app");
    let bt = t.join("bt");
    folder(&bt.join("sock"), 0o700);
    let tmux = script(&bt, "btmux", &BUILD_BODY.replace("@D", &bt.display().to_string()));
    let rt = folder(&t.join("rt"), 0o700);
    let mut vars = BTreeMap::new();
    vars.insert(OsString::from("PATH"), std::env::var_os("PATH").unwrap_or_default());
    vars.insert(OsString::from("HOME"), t.join("home").into_os_string());
    let o = UpOpts {
        name: None,
        loadout: Some("team".into()),
        reset: false,
        no_attach: true,
        cwd: repo.clone(),
        zygo: t.join("zygo"),
        tmux,
        tmux_env: None,
        zygo_session: None,
        vars,
        paths: paths(&t),
        config: team(slice),
        default_loadout_set: false,
        git: None,
        runtime_dir: Some(rt),
        systemd_run: Some(t.join("sr").join("systemd-run")),
        proc_dir: None,
    };
    let f = Fx { _td: td, t, repo, o };
    f.systemd_run(SR_GOOD);
    f
}

fn rt(f: &Fx) -> PathBuf {
    f.t.join("rt")
}

fn count(text: &str, line: &str) -> usize {
    text.matches(line).count()
}

const UP: &str = "zygo: app is up\n";

// ---- the start (WS§6.3 items 4 to 6, 9) ----

#[test] // item 9: the server starts through `systemd-run` with the wrapper, then tmux, `-S <own socket>`, `-u` and the
        // `new-session` arguments of today
fn slice_start_goes_through_systemd_run_with_the_recorded_arguments() {
    let _g = serial();
    let f = fx(Some(SLICE));
    let (code, out, err) = f.run();
    assert_eq!((code, out.as_str()), (0, UP), "{err}");
    let log = f.sr_log();
    assert_eq!(log.len(), 1, "{log:?}");
    let r = &log[0];
    let own = f.own(&rt(&f));
    let head: Vec<String> = vec![
        f.o.systemd_run.as_ref().unwrap().display().to_string(),
        "--user".into(),
        "--scope".into(),
        "--quiet".into(),
        "--expand-environment=no".into(),
        format!("--slice={SLICE}"),
        "--".into(),
        f.o.tmux.display().to_string(),
        "-S".into(),
        own.display().to_string(),
        "-u".into(),
        "new-session".into(),
        "-d".into(),
        "-P".into(),
        "-F".into(),
        "#{window_index}".into(),
        "-s".into(),
        "zygo-app".into(),
        "-c".into(),
        f.repo.display().to_string(),
        "-e".into(),
        format!("ZYGO_WORKSPACE={}", f.id()),
        "-x".into(),
        "200".into(),
        "-y".into(),
        "50".into(),
        "--".into(),
    ];
    assert_eq!(&r[..head.len()], &head[..], "{r:?}");
    // tmux got the rest of the list unchanged: the tmux stand-in's record of the call is the list after the program.
    let calls = f.new_sessions();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0], r[8..].join(" "));
}

#[test] // PW18 (D62 (a)): the options before the tmux program are the `form:` line of `fixtures/tmux/pw18.txt`
fn slice_start_wrapper_is_the_pw18_form() {
    let _g = serial();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/tmux/pw18.txt");
    let text = fs::read_to_string(fixture).unwrap();
    let form = text.lines().find_map(|l| l.strip_prefix("form: ")).expect("a form: line");
    let f = fx(Some(SLICE));
    assert_eq!(f.run().0, 0);
    let sr = f.o.systemd_run.as_ref().unwrap().display().to_string();
    let want: Vec<String> = form.split_whitespace().map(|w| w.replace("<systemd-run>", &sr).replace("<slice>", SLICE)).collect();
    let r = &f.sr_log()[0];
    assert_eq!(&r[..want.len()], &want[..]);
    assert_eq!(r[want.len()], f.o.tmux.display().to_string());
}

#[test] // item 6: `TMUX` and `TMUX_PANE` are not in the environment of the start; the rest is
fn slice_start_environment_has_no_tmux_and_no_tmux_pane() {
    let _g = serial();
    let mut f = fx(Some(SLICE));
    let xs = folder(&f.t.join("xs"), 0o700);
    let tmux_env = format!("{},1,0", xs.join("s").display());
    f.o.tmux_env = Some(tmux_env.clone().into());
    f.o.vars.insert("TMUX".into(), tmux_env.into());
    f.o.vars.insert("TMUX_PANE".into(), "%3".into());
    let (code, _, err) = f.run();
    assert_eq!(code, 0, "{err}");
    let env = f.sr_env();
    assert!(env.iter().any(|l| l.starts_with("PATH=")), "{env:?}");
    assert!(!env.iter().any(|l| l.starts_with("TMUX=") || l.starts_with("TMUX_PANE=")), "{env:?}");
}

#[test] // WS§6.3 "The state", item 5: the state holds `slice` and the own socket
fn slice_start_state_holds_slice_and_the_own_socket() {
    let _g = serial();
    let f = fx(Some(SLICE));
    assert_eq!(f.run().0, 0);
    let ws = f.state();
    assert_eq!(ws.slice.as_deref(), Some(SLICE));
    assert_eq!(ws.tmux_socket, Some(f.own(&rt(&f))));
    assert_eq!(ws.phase, Phase::Up);
}

#[test] // WS§6.2: the loadout line names the slice; stdout has only the `is up` line
fn slice_start_loadout_line_names_the_slice() {
    let _g = serial();
    let f = fx(Some(SLICE));
    let (code, out, err) = f.run();
    assert_eq!((code, out.as_str()), (0, UP), "{err}");
    assert_eq!(count(&err, "zygo: app: loadout team (--loadout), slice capped.slice; zygo loadout show team prints it\n"), 1, "{err}");
}

#[test] // WS§6.2: the restore line names the stored slice
fn slice_start_restore_line_names_the_slice() {
    let _g = serial();
    let f = fx(Some(SLICE));
    assert_eq!(f.run().0, 0);
    f.session_gone();
    let (code, out, err) = f.run();
    assert_eq!((code, out.as_str()), (0, UP), "{err}");
    assert_eq!(count(&err, "zygo: app: restored the saved layout of loadout team, slice capped.slice\n"), 1, "{err}");
}

#[test] // item 12 (WS§6.3 items 2 and 9): a restore starts through `systemd-run` with the stored slice, also when the
        // config has no loadout of that name
fn slice_start_restore_uses_the_stored_slice_with_no_loadout_in_the_config() {
    let _g = serial();
    let mut f = fx(Some(SLICE));
    assert_eq!(f.run().0, 0);
    f.session_gone();
    f.o.config = Config::default();
    f.o.loadout = None;
    let (code, _, err) = f.run();
    assert_eq!(code, 0, "{err}");
    let log = f.sr_log();
    assert_eq!(log.len(), 2, "{log:?}");
    assert_eq!(log[1][5], format!("--slice={SLICE}"));
    assert_eq!(f.state().slice.as_deref(), Some(SLICE));
}

// ---- the checks before a write (WS§6.3 item 3, item 11) ----

#[test] // item 11: no `systemd-run`: exit 2, its line, the state as before, no start
fn slice_start_refuses_a_missing_systemd_run() {
    let _g = serial();
    let mut f = fx(Some(SLICE));
    assert_eq!(f.run().0, 0);
    f.session_gone();
    let before = f.raw();
    f.o.loadout = None;
    f.o.systemd_run = None;
    let (code, out, err) = f.run();
    assert_eq!((code, out.as_str(), err.as_str()), (2, "", &*format!("{NO_SYSTEMD_RUN}\n")));
    assert_eq!(f.raw(), before);
    assert_eq!(f.new_sessions().len(), 1);
}

/// A first `up` with runtime folder `rt` is refused with the runtime line, exit 1, and writes no state.
fn refused_for_runtime(rt: Option<PathBuf>) {
    let mut f = fx(Some(SLICE));
    f.o.runtime_dir = rt;
    let (code, out, err) = f.run();
    assert_eq!((code, out.as_str(), err.as_str()), (1, "", &*format!("{NO_RUNTIME}\n")));
    assert_eq!(f.raw(), None);
    assert!(f.new_sessions().is_empty());
    assert!(f.sr_log().is_empty());
}

#[test] // item 11: no `XDG_RUNTIME_DIR`
fn slice_start_refuses_no_runtime_dir() {
    let _g = serial();
    refused_for_runtime(None);
}

#[test] // item 11: a relative `XDG_RUNTIME_DIR` (an empty value is relative too)
fn slice_start_refuses_a_relative_runtime_dir() {
    let _g = serial();
    refused_for_runtime(Some(PathBuf::from("rt")));
    refused_for_runtime(Some(PathBuf::new()));
}

#[test] // item 11: an `XDG_RUNTIME_DIR` that does not exist, or is not a folder
fn slice_start_refuses_a_runtime_dir_that_does_not_exist() {
    let _g = serial();
    refused_for_runtime(Some(PathBuf::from("/nonexistent/zygo-ws5-rt")));
    refused_for_runtime(Some(PathBuf::from("/dev/null")));
}

#[test] // WS§6.3 item 3: an own socket path of 101 bytes is refused; one of 100 bytes passes
fn slice_start_refuses_an_own_socket_path_over_100_bytes() {
    let _g = serial();
    let mut f = fx(Some(SLICE));
    let fixed = f.own(Path::new("")).as_os_str().len();
    let base = f.t.as_os_str().len() + 1;
    assert!(base + fixed + 1 < 100, "the test folder {} is too long for this test", f.t.display());
    // The runtime folder `<t>/<c…>` whose own socket path `<t>/<c…>/zygo/tmux-<id>.sock` has `len` bytes.
    let rt_of = |len: usize, c: &str| folder(&f.t.join(c.repeat(len - fixed - base - 1)), 0o700);
    let long = rt_of(101, "l");
    assert_eq!(f.own(&long).as_os_str().len(), 101);
    f.o.runtime_dir = Some(long);
    let (code, _, err) = f.run();
    assert_eq!((code, err.as_str()), (1, &*format!("{NO_RUNTIME}\n")));
    assert_eq!(f.raw(), None);
    let exact = rt_of(100, "e");
    assert_eq!(f.own(&exact).as_os_str().len(), 100);
    f.o.runtime_dir = Some(exact.clone());
    let (code, _, err) = f.run();
    assert_eq!(code, 0, "{err}");
    assert_eq!(f.state().tmux_socket, Some(f.own(&exact)));
}

#[test] // WS§6.3 "The value": a bad loadout value: exit 2, its line, no state
fn slice_start_refuses_a_bad_loadout_value() {
    let _g = serial();
    let f = fx(Some("a b"));
    let (code, out, err) = f.run();
    let line = "zygo: loadout team: slice a b: must be a slice unit name, for example \"capped.slice\"; nothing started\n";
    assert_eq!((code, out.as_str(), err.as_str()), (2, "", line));
    assert_eq!(f.raw(), None);
    assert!(f.new_sessions().is_empty());
}

#[test] // item 11, WS§6.3 item 3: a refusal comes before the rename of a bad state file and before the `--reset drops` lines
fn slice_start_refusal_keeps_a_bad_state_file_and_prints_no_reset_drops() {
    let _g = serial();
    // An invalid `workspace.json` and `--reset`.
    let mut f = fx(Some(SLICE));
    fs::create_dir_all(f.store().dir()).unwrap();
    fs::write(f.state_file(), b"{ not json").unwrap();
    f.o.reset = true;
    f.o.systemd_run = None;
    let (code, _, err) = f.run();
    assert_eq!((code, err.as_str()), (2, &*format!("{NO_SYSTEMD_RUN}\n")));
    assert_eq!(f.raw().as_deref(), Some(&b"{ not json"[..]));
    assert!(!f.store().dir().join("workspace.json.bad").exists());
    // A valid state with a running member that has an agent session, and `--reset`.
    let mut f = fx(Some(SLICE));
    assert_eq!(f.run().0, 0);
    f.session_gone();
    f.store()
        .update(std::time::Duration::from_secs(5), &mut |c| {
            let mut m = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
            m.state = MemberState::Running;
            m.agent_session = Some("s01".into());
            c.members.insert("kaaaaaaaa".into(), m);
            c.phase = Phase::Down;
            Ok(())
        })
        .unwrap();
    let before = f.raw();
    f.o.reset = true;
    f.o.systemd_run = None;
    let (code, _, err) = f.run();
    assert_eq!((code, err.as_str()), (2, &*format!("{NO_SYSTEMD_RUN}\n")));
    assert_eq!(f.raw(), before);
    // Control: with `systemd-run` the same `--reset` prints the line.
    f.o.systemd_run = Some(f.sr().join("systemd-run"));
    let (code, _, err) = f.run();
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("zygo: --reset drops claude-code agent session s01 (pane kaaaaaaaa)"), "{err}");
}

#[test] // item 14, hostile input 4: a bad stored value: exit 2, the value escaped, the state as before, no start
fn slice_start_refuses_a_bad_stored_value() {
    let _g = serial();
    let mut f = fx(Some(SLICE));
    assert_eq!(f.run().0, 0);
    f.session_gone();
    f.store()
        .update(std::time::Duration::from_secs(5), &mut |c| {
            c.slice = Some("a\u{1b}b".into());
            Ok(())
        })
        .unwrap();
    let before = f.raw();
    f.o.loadout = None;
    let (code, out, err) = f.run();
    let line = "zygo: loadout team: slice a\\u{1b}b: must be a slice unit name, for example \"capped.slice\"; nothing started\n";
    assert_eq!((code, out.as_str(), err.as_str()), (2, "", line));
    assert_eq!(f.raw(), before);
    assert_eq!(f.new_sessions().len(), 1);
}

#[test] // hostile input 2: an own socket path that AU54 refuses: exit 2 with the AU54 line
fn slice_start_refuses_an_own_socket_path_that_au54_refuses() {
    let _g = serial();
    let mut f = fx(Some(SLICE));
    f.o.runtime_dir = Some(folder(&f.t.join("r$t"), 0o700));
    let (code, _, err) = f.run();
    assert_eq!((code, err.as_str()), (2, &*format!("{AU54}\n")));
    assert_eq!(f.raw(), None);
}

#[test] // WS§6.3 item 3: a folder `zygo` in the runtime folder that is not 0700: exit 1 with the AU62 line
fn slice_start_refuses_a_shared_zygo_folder() {
    let _g = serial();
    let f = fx(Some(SLICE));
    folder(&rt(&f).join("zygo"), 0o755);
    let (code, _, err) = f.run();
    let own = f.own(&rt(&f));
    let line =
        format!("zygo: tmux socket {} is not private: the socket and its folder must be yours and the folder must have mode 0700\n", own.display());
    assert_eq!((code, err.as_str()), (1, line.as_str()));
    assert_eq!(f.raw(), None);
}

#[test] // WS§6.3 item 3: the check makes the folder `zygo` with mode 0700
fn slice_start_makes_the_zygo_folder_0700() {
    let _g = serial();
    let f = fx(Some(SLICE));
    assert_eq!(f.run().0, 0);
    let mode = fs::metadata(rt(&f).join("zygo")).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

// ---- step 8: the socket rule and the AU62 check of `$TMUX` (WS§6.3 item 5, item 13) ----

#[test] // item 5: a slice `up` does not check the `$TMUX` socket, which it does not use; an `up` with no slice does
fn slice_start_skips_the_au62_check_of_the_tmux_socket() {
    let _g = serial();
    let mut f = fx(None);
    let open = folder(&f.t.join("open"), 0o755);
    f.o.tmux_env = Some(format!("{},1,0", open.join("s").display()).into());
    let (code, _, err) = f.run();
    let au62 = format!(
        "zygo: tmux socket {} is not private: the socket and its folder must be yours and the folder must have mode 0700\n",
        open.join("s").display()
    );
    assert_eq!((code, err.as_str()), (1, au62.as_str()), "control");
    f.o.config = team(Some(SLICE));
    let (code, _, err) = f.run();
    assert_eq!(code, 0, "{err}");
    assert_eq!(f.state().tmux_socket, Some(f.own(&rt(&f))));
}

#[test] // item 13a, backlog WS-4 review L2: `--reset` to a loadout with no slice clears `slice` and keeps the own socket
fn slice_start_reset_to_no_slice_clears_the_field_and_keeps_the_socket() {
    let _g = serial();
    let mut f = fx(Some(SLICE));
    assert_eq!(f.run().0, 0);
    f.session_gone();
    f.o.config = team(None);
    f.o.reset = true;
    let (code, _, err) = f.run();
    assert_eq!(code, 0, "{err}");
    let ws = f.state();
    let own = f.own(&rt(&f));
    assert_eq!(ws.slice, None);
    assert_eq!(ws.tmux_socket, Some(own.clone()));
    assert_eq!(f.sr_log().len(), 1);
    let calls = f.new_sessions();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[1].starts_with(&format!("-S {} -u new-session ", own.display())), "{}", calls[1]);
    assert!(err.contains("zygo: app: loadout team (--loadout); zygo loadout show team prints it\n"), "{err}");
}

#[test] // item 13b: `--reset` to a slice replaces a saved socket; the undo of a failed start puts it back and clears
        // `slice`
fn slice_start_reset_to_a_slice_replaces_the_saved_socket_and_the_undo_puts_it_back() {
    let _g = serial();
    let mut f = fx(None);
    let xs = folder(&f.t.join("xs"), 0o700);
    let x = xs.join("s");
    f.o.tmux_env = Some(format!("{},1,0", x.display()).into());
    assert_eq!(f.run().0, 0);
    assert_eq!(f.state().tmux_socket, Some(x.clone()));
    f.session_gone();
    f.o.config = team(Some(SLICE));
    f.o.reset = true;
    f.systemd_run(SR_FAILS);
    let (code, _, err) = f.run();
    assert_eq!(code, 1, "{err}");
    let ws = f.state();
    assert_eq!(ws.tmux_socket, Some(x));
    assert_eq!(ws.slice, None);
    assert_eq!(ws.phase, Phase::Down);
    f.systemd_run(SR_GOOD);
    let (code, _, err) = f.run();
    assert_eq!(code, 0, "{err}");
    let ws = f.state();
    assert_eq!(ws.tmux_socket, Some(f.own(&rt(&f))));
    assert_eq!(ws.slice.as_deref(), Some(SLICE));
}

// ---- a failed start (WS§6.3 item 6, item 11; D62 (u): each branch of the error arm) ----

#[test] // item 11: `systemd-run` fails and no session exists: the slice line, exit 1, the undo (phase `down`, no
        // `slice`, no `tmux_socket`)
fn slice_start_failing_systemd_run_is_undone() {
    let _g = serial();
    let f = fx(Some(SLICE));
    f.systemd_run(SR_FAILS);
    let (code, out, err) = f.run();
    assert_eq!((code, out.as_str()), (1, ""), "{err}");
    assert!(err.starts_with(START_FAILED) && err.contains(SR_FAILURE), "{err}");
    assert!(!err.contains("zygo: tmux: "), "{err}");
    let ws = f.state();
    assert_eq!(ws.phase, Phase::Down);
    assert_eq!(ws.slice, None);
    assert_eq!(ws.tmux_socket, None);
    assert!(f.new_sessions().is_empty());
}

#[test] // D62 (u): the start fails and the session exists and is ours: the slice line, exit 1, phase `building` (AU67)
fn slice_start_failed_start_of_our_session_prints_the_slice_line() {
    let _g = serial();
    let f = fx(Some(SLICE));
    f.systemd_run(SR_FAILS_AFTER);
    let (code, _, err) = f.run();
    assert_eq!(code, 1, "{err}");
    assert!(err.starts_with(START_FAILED) && err.contains(SR_FAILURE), "{err}");
    assert_eq!(count(&err, START_FAILED), 1, "{err}");
    let ws = f.state();
    assert_eq!(ws.phase, Phase::Building);
    assert_eq!(ws.slice.as_deref(), Some(SLICE));
}

#[test] // D62 (u): the start fails and the session exists with another owner: the slice line, then AU63 and the undo
fn slice_start_failed_start_of_another_owner_prints_the_slice_line() {
    let _g = serial();
    let f = fx(Some(SLICE));
    let tail = format!("\"$@\" >/dev/null\nprintf '%s' '{OTHER_ID}' > '{}'\n{SR_FAILS}", f.bt().join("ws-zygo-app").display());
    f.systemd_run(&tail);
    let (code, _, err) = f.run();
    assert_eq!(code, 1, "{err}");
    assert!(err.starts_with(START_FAILED) && err.contains(SR_FAILURE), "{err}");
    let au63 = "zygo: tmux session zygo-app does not belong to this workspace; rename it or run zygo ws forget -- app\n";
    assert!(err.ends_with(au63), "{err}");
    let ws = f.state();
    assert_eq!(ws.phase, Phase::Down);
    assert_eq!(ws.slice, None);
    assert_eq!(ws.tmux_socket, None);
}

// ---- no slice, and the wrapper on `new_session` only (item 15) ----

#[test] // item 15: with no slice there is no wrapper, also when `systemd-run` is found; tmux gets the arguments of today
fn slice_start_no_slice_has_no_wrapper() {
    let _g = serial();
    let mut f = fx(None);
    // WS§6.3 item 6: `TMUX` and `TMUX_PANE` are removed only from a start through the wrapper.
    f.o.vars.insert("TMUX".into(), "/nonexistent/zygo-ws5/s,1,0".into());
    f.o.vars.insert("TMUX_PANE".into(), "%3".into());
    let (code, _, err) = f.run();
    assert_eq!(code, 0, "{err}");
    assert!(f.sr_log().is_empty());
    let calls = f.new_sessions();
    assert_eq!(calls.len(), 1, "{calls:?}");
    let head = format!("-u new-session -d -P -F #{{window_index}} -s zygo-app -c {} -e ZYGO_WORKSPACE={} -x 200 -y 50 -- ", f.repo.display(), f.id());
    assert!(calls[0].starts_with(&head), "{}", calls[0]);
    let ws = f.state();
    assert_eq!(ws.slice, None);
    assert_eq!(ws.tmux_socket, Some(f.bt().join("sock/s")));
    let env = fs::read_to_string(f.bt().join("tmux.env")).unwrap();
    let env: Vec<&str> = env.lines().collect();
    assert!(env.contains(&"TMUX=/nonexistent/zygo-ws5/s,1,0"), "{env:?}");
    assert!(env.contains(&"TMUX_PANE=%3"), "{env:?}");
}

#[test] // WS§6.3 item 6: only `new_session` goes through the wrapper; each other call starts the tmux program
fn slice_start_wrapper_goes_only_on_new_session() {
    let _g = serial();
    let f = fx(Some(SLICE));
    let own = f.own(&rt(&f));
    let sr = f.o.systemd_run.clone().unwrap();
    let wrapper: Vec<OsString> = vec![sr.into(), "--user".into(), "--".into()];
    let mux = Tmux::new(f.o.tmux.clone(), Some(own)).with_start_wrapper(wrapper);
    assert!(matches!(mux.session_exists("zygo-app"), zygo_workspace::mux::SessionAnswer::Gone));
    let env = vec![(OsString::from("PATH"), std::env::var_os("PATH").unwrap_or_default())];
    let argv = vec![OsString::from("sh"), OsString::from("-c")];
    let spec = NewSession { name: "zygo-app", start_dir: &f.repo, width: 80, height: 24, env: &env, argv: &argv, owner: None };
    assert_eq!(mux.new_session(&spec).unwrap(), 0);
    mux.set_env("zygo-app", "A", "b").unwrap();
    mux.kill_session("zygo-app").unwrap();
    let log = f.sr_log();
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(log[0].iter().any(|a| a == "new-session"), "{log:?}");
    let calls = f.tmux_log();
    assert!(calls.len() >= 4, "{calls:?}");
    assert_eq!(calls.iter().filter(|c| c.contains("new-session")).count(), 1, "{calls:?}");
}
