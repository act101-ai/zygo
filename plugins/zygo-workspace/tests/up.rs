//! The verb `up` of the plugin (PH-23): the protocol of the core's call, the reads before `up::run`, and the tests that
//! moved with the code of `zygo up` out of `crates/zygo/src/cmd/up.rs`, with their assertions.

use std::cell::RefCell;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use zygo_workspace::verb::{max_members_line, up_cli, up_opts, Ctx, UpArgs, UpReads};
use zygo_workspace::zc::Config;
use zygo_workspace::zcore::paths::Paths;

fn paths(t: &Path) -> Paths {
    Paths {
        config_file: t.join("config.toml"),
        cache_dir: t.join("cache"),
        data_dir: t.join("data"),
        sessions_dir: t.join("cache/sessions"),
        marketplaces_dir: t.join("cache/marketplaces"),
        plugin_store: t.join("data/plugins"),
        approvals_file: t.join("data/approvals.toml"),
        usage_db: t.join("data/usage.db"),
    }
}

fn no_team() -> Result<(u32, Vec<String>), String> {
    Ok((8, Vec::new()))
}

fn never_set(_: &str) -> Result<bool, String> {
    Ok(false)
}

fn reads<'a>(team: &'a dyn Fn() -> Result<(u32, Vec<String>), String>) -> UpReads<'a> {
    UpReads { team, user_sets: &never_set, vars: Default::default(), systemd_run: None }
}

fn unset(_: &str) -> Option<OsString> {
    None
}

/// A CLI call in the folder `t` with the user config `user_config`.
fn ctx<'a>(t: &Path, user_config: &'a dyn Fn() -> Result<Config, String>) -> Ctx<'a> {
    Ctx {
        slash: false,
        save: false,
        paths: paths(t),
        cwd: Ok(t.to_path_buf()),
        env: &unset,
        user_config,
        tmux: PathBuf::from("/dev/null/tmux"),
        zygo: Ok(t.join("zygo")),
        session_dir: None,
    }
}

/// `up_cli` with `args`: the exit code, stdout and stderr.
fn run(c: &Ctx, r: &UpReads, args: &[&str]) -> (i32, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let code = up_cli(c, r, &args, &mut out, &mut err);
    (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
}

/// The core passes `--loadout <l>`, `--reset`, `--no-attach`, `--all`, `-- <name>` in that order; any other list is not
/// a call of the core (exit 2).
#[test]
fn up_args_read_the_tokens_of_the_core() {
    let a = UpArgs { name: Some("app".into()), loadout: Some("pair".into()), reset: true, no_attach: true, all: false };
    assert_eq!(a.tokens(), ["--loadout", "pair", "--reset", "--no-attach", "--", "app"]);
    assert_eq!(UpArgs::parse(&a.tokens()), Some(a));
    assert_eq!(UpArgs::parse(&[]), Some(UpArgs::default()));
    assert_eq!(UpArgs::parse(&["--all".to_string()]), Some(UpArgs { all: true, ..Default::default() }));
    assert_eq!(UpArgs::parse(&["--reset".to_string(), "--loadout".to_string(), "x".to_string()]), None);
    assert_eq!(UpArgs::parse(&["--loadout".to_string()]), None);
    let t = tempfile::tempdir().unwrap();
    let cfg = || Ok(Config::default());
    assert_eq!(run(&ctx(t.path(), &cfg), &reads(&no_team), &["--frob"]), (2, String::new(), "zygo up: not a call of the core\n".into()));
}

/// D3: a user config that does not load ends `up` with its line and exit 11 (`ExitCode::ConfigInvalid`), before the
/// team read.
#[test]
fn a_user_config_that_does_not_load_is_exit_11() {
    let t = tempfile::tempdir().unwrap();
    let cfg = || Err("config.toml: expected `]`".to_string());
    let called = RefCell::new(false);
    let team = || {
        *called.borrow_mut() = true;
        no_team()
    };
    assert_eq!(run(&ctx(t.path(), &cfg), &reads(&team), &[]), (11, String::new(), "zygo up: config.toml: expected `]`\n".into()));
    assert!(!*called.borrow(), "the team read ran");
}

/// R§9.4, R§12, FX-17: the lines of the team read come first on stderr, and its `max_members` is the value of the range
/// check: out of 1-32 ends `up` with the check line and exit 1, nothing started.
#[test]
fn the_team_value_is_checked_after_its_lines() {
    let t = tempfile::tempdir().unwrap();
    let cfg = || Ok(Config::default());
    let team = || Ok((0, vec!["zygo: [loadout] and [workspace] are read from user config only; ignored".to_string()]));
    assert_eq!(
        run(&ctx(t.path(), &cfg), &reads(&team), &[]),
        (
            1,
            String::new(),
            "zygo: [loadout] and [workspace] are read from user config only; ignored\nzygo: limits.max_members: must be 1-32; nothing started\n"
                .into()
        )
    );
}

/// A team read that the host refuses gives the line of a team layer that is not read, and the user value stays (here
/// out of range, so `up` ends there).
#[test]
fn a_refused_team_read_keeps_the_user_value() {
    let t = tempfile::tempdir().unwrap();
    let cfg = || {
        let mut c = Config::default();
        c.limits.max_members = 33;
        Ok(c)
    };
    let team = || Err("the team read of the caller is not available".to_string());
    let (code, out, err) = run(&ctx(t.path(), &cfg), &reads(&team), &[]);
    assert_eq!((code, out), (1, String::new()));
    assert_eq!(
        err,
        "zygo up: team config not read (the team read of the caller is not available); [limits] max_members from user config\n\
         zygo: limits.max_members: must be 1-32; nothing started\n"
    );
}

// The tests of `crates/zygo/src/cmd/up.rs`, moved with the code (PH-23).

/// R§9.4 bullet 1, FX-17: the line is the `config check` rule `limits.max_members` with `; nothing started`, for a
/// value outside 1-32 only; the built-in default 8 gives none. Kills: an off-by-one range and a line that differs from
/// `config check`.
#[test]
fn max_members_line_is_the_config_check_rule() {
    for v in [0, 33, u32::MAX] {
        let mut c = Config::default();
        c.limits.max_members = v;
        assert_eq!(max_members_line(&c).as_deref(), Some("zygo: limits.max_members: must be 1-32; nothing started"), "{v}");
    }
    for v in [1, 8, 32] {
        let mut c = Config::default();
        c.limits.max_members = v;
        assert_eq!(max_members_line(&c), None, "{v}");
    }
    assert_eq!(Config::default().limits.max_members, 8);
    assert_eq!(max_members_line(&Config::default()), None);
}

/// R§9.4 bullet 1, FX-17 review F1: only the `limits.max_members` rule refuses; another check error of the config with
/// `max_members` in range gives no line. The plugin's config holds the sections of the moved code only (no
/// `[redaction]`), so the other error is a `[mail]` one (`wake_gap` that does not parse). Kills: the first error of any
/// path.
#[test]
fn max_members_line_ignores_other_check_errors() {
    let mut c = Config::default();
    c.mail.wake_gap = "x".into();
    assert!(zygo_workspace::zc::check::check("mail", &c, zygo_workspace::zc::check::RepositoryLoadout::NotRead)
        .iter()
        .any(|v| v.path.starts_with("mail.")));
    for v in [1, 8, 32] {
        c.limits.max_members = v;
        assert_eq!(max_members_line(&c), None, "{v}");
    }
}

/// D8 (M1 review round 3, F3): `zygo up` gives the library `ZYGO_SESSION` as it is. An empty value is `Some("")`: the
/// library counts it as set for each "inside an agent" decision (AU64, AU95). Kills: `zygo up` filtering an empty
/// value.
#[test]
fn zygo_up_passes_zygo_session_as_it_is() {
    let t = tempfile::tempdir().unwrap();
    let a = UpArgs::default();
    fn with(v: &'static str) -> impl Fn(&str) -> Option<OsString> {
        move |k: &str| if k == "ZYGO_SESSION" { Some(OsString::from(v)) } else { None }
    }
    let r = reads(&no_team);
    let make = |env: &dyn Fn(&str) -> Option<OsString>| {
        up_opts(&a, t.path().into(), t.path().join("zygo"), paths(t.path()), Config::default(), env, PathBuf::from("/dev/null/tmux"), &r)
    };
    assert_eq!(make(&with("")).zygo_session, Some("".into()));
    assert_eq!(make(&|_: &str| None).zygo_session, None);
    assert_eq!(make(&with("s01")).zygo_session, Some("s01".into()));
}

/// D62 (l): `runtime_dir` is `XDG_RUNTIME_DIR` as given (an empty value too, which `up` refuses as relative);
/// `proc_dir` is `None`.
#[test]
fn runtime_dir_is_xdg_runtime_dir_as_given() {
    let t = tempfile::tempdir().unwrap();
    let a = UpArgs::default();
    fn with(v: &'static str) -> impl Fn(&str) -> Option<OsString> {
        move |k: &str| if k == "XDG_RUNTIME_DIR" { Some(OsString::from(v)) } else { None }
    }
    let r = reads(&no_team);
    let make = |env: &dyn Fn(&str) -> Option<OsString>| {
        up_opts(&a, t.path().into(), t.path().join("zygo"), paths(t.path()), Config::default(), env, PathBuf::from("/dev/null/tmux"), &r)
    };
    assert_eq!(make(&with("/run/user/1000")).runtime_dir, Some("/run/user/1000".into()));
    assert_eq!(make(&with("")).runtime_dir, Some("".into()));
    assert_eq!(make(&|_: &str| None).runtime_dir, None);
    assert_eq!(make(&|_: &str| None).proc_dir, None);
}

/// An executable `systemd-run` in `dir`.
fn put(dir: &Path) {
    let f = dir.join("systemd-run");
    std::fs::write(&f, "#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// WS§6.3 item 1: the first `systemd-run` in the absolute entries of `PATH` (`sys::program`; in the component
/// `spawn.which`).
#[test]
fn systemd_run_is_found_in_an_absolute_path_entry() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    put(b.path());
    let path = std::env::join_paths([a.path(), b.path()]).unwrap();
    let found = zygo_workspace::sys::program_in("systemd-run", Some(&path)).map(|p| p.canonicalize().unwrap());
    assert_eq!(found, Some(b.path().join("systemd-run").canonicalize().unwrap()));
}

/// A relative or empty entry of `PATH` is not searched.
#[test]
fn systemd_run_skips_relative_path_entries() {
    let a = tempfile::tempdir().unwrap();
    put(a.path());
    assert_eq!(zygo_workspace::sys::program_in("systemd-run", Some(OsStr::new("."))), None);
    assert_eq!(zygo_workspace::sys::program_in("systemd-run", Some(OsStr::new(""))), None);
    assert_eq!(zygo_workspace::sys::program_in("systemd-run", None), None);
}

#[test]
fn systemd_run_none_when_no_entry_has_it() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let path = std::env::join_paths([a.path(), b.path()]).unwrap();
    assert_eq!(zygo_workspace::sys::program_in("systemd-run", Some(&path)), None);
}

/// `sys::cgroup_text` (the build-machine form of `probe.cgroup`): the text of `<proc>/<pid>/cgroup`, at most 64 KiB and
/// UTF-8; each other case is `None`.
#[test]
fn cgroup_text_reads_a_file_up_to_64_kib_and_nothing_else() {
    let t = tempfile::tempdir().unwrap();
    let put = |pid: &str, bytes: &[u8]| {
        std::fs::create_dir_all(t.path().join(pid)).unwrap();
        std::fs::write(t.path().join(pid).join("cgroup"), bytes).unwrap();
    };
    let read = |pid: &str| zygo_workspace::sys::cgroup_text(t.path(), pid);
    put("1", b"0::/a.slice\n");
    assert_eq!(read("1").as_deref(), Some("0::/a.slice\n"));
    put("2", &vec![b'a'; 64 * 1024]);
    assert_eq!(read("2").map(|s| s.len()), Some(64 * 1024));
    put("3", &vec![b'a'; 64 * 1024 + 1]);
    assert_eq!(read("3"), None);
    put("4", b"0::/\xff\n");
    assert_eq!(read("4"), None);
    assert_eq!(read("5"), None);
}

/// The cgroup checks of WS§6.3 items 7 and 8 on a live session (`[phase5:110]`): a tmux error and a stale stored pane
/// are faults of their own kind, a server or pane outside the slice is the not-in-slice refusal, and `up` kills
/// nothing and writes nothing in each case. The test has a `proc` folder and a `tmux` stand-in.
#[cfg(unix)]
mod live_session {
    use std::collections::BTreeMap;
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use zygo_workspace::identity::workspace_id;
    use zygo_workspace::state::{Phase, Store};
    use zygo_workspace::up::{self, UpOpts};
    use zygo_workspace::zc::{Config, Loadout, LoadoutPane, LoadoutWindow};

    const SLICE: &str = "capped.slice";
    const SERVER_PID: &str = "4242";
    const PANE_PID: &str = "4343";
    const IN_SLICE: &str = "0::/user.slice/user-1000.slice/user@1000.service/capped.slice/run-p1.scope\n";
    const OUT_OF_SLICE: &str = "0::/user.slice/user-1000.slice/user@1000.service/other.slice/run-p1.scope\n";

    /// A tmux with no server that answers a full `up`: the session is the file `up-<session>`. `server.err`,
    /// `pane.gone` and `pane.err` (files of `@D`) make `list-sessions` fail with a tmux error, the pane read fail
    /// with `can't find pane`, and the pane read fail with another tmux error.
    const TMUX: &str = r##"d='@D'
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
if [ "$sub" = display-message ] && [ "$last" = '#{pane_pid}' ]; then
  [ -f "$d/up-$s" ] || gone
  [ -f "$d/pane.gone" ] && { echo "can't find pane: 7" >&2; exit 1; }
  [ -f "$d/pane.err" ] && { echo 'tmux exploded' >&2; exit 1; }
  echo 4343
  exit 0
fi
case "$sub" in
  new-session) printf '%s' "$id" > "$d/ws-$s"; : > "$d/up-$s"; echo 0 ;;
  has-session) [ -f "$d/up-$s" ] || gone ;;
  show-options) [ -f "$d/up-$s" ] || gone; cat "$d/ws-$s" ;;
  list-sessions)
    ls "$d"/up-* >/dev/null 2>&1 || gone
    [ -f "$d/server.err" ] && { echo 'error connecting to /x (Permission denied)' >&2; exit 1; }
    echo 4242
    echo 1 ;;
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

    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let f = dir.join(name);
        fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
        f
    }

    fn folder(p: &Path, mode: u32) -> PathBuf {
        fs::create_dir_all(p).unwrap();
        fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
        p.to_path_buf()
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

    struct Fx {
        _td: tempfile::TempDir,
        t: PathBuf,
        repo: PathBuf,
        o: UpOpts,
    }

    impl Fx {
        fn bt(&self) -> PathBuf {
            self.t.join("bt")
        }

        fn store(&self) -> Store {
            Store::open(&self.o.paths, &workspace_id(&self.repo.join(".git").canonicalize().unwrap()))
        }

        fn log(&self) -> String {
            fs::read_to_string(self.bt().join("tmux.log")).unwrap_or_default()
        }

        fn run(&self) -> (i32, String, String) {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let code = up::testing::run_with(&self.o, &mut out, &mut err);
            (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
        }

        fn mark(&self, name: &str) {
            fs::write(self.bt().join(name), b"").unwrap();
        }

        fn cgroup(&self, pid: &str, text: &str) {
            let d = self.o.proc_dir.as_ref().unwrap().join(pid);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("cgroup"), text).unwrap();
        }
    }

    /// A workspace of the repository `app` with a loadout of one shell pane in `capped.slice`, started and up; the
    /// second `up` (no loadout) is the call of each test.
    fn started() -> Fx {
        let td = tempfile::tempdir().unwrap();
        let t = td.path().canonicalize().unwrap();
        git(&t, &["init", "-q", "-b", "main", "app"]);
        git(&t.join("app"), &["commit", "-q", "--allow-empty", "-m", "a"]);
        let repo = t.join("app").canonicalize().unwrap();
        let bt = t.join("bt");
        folder(&bt.join("sock"), 0o700);
        let tmux = script(&bt, "btmux", &TMUX.replace("@D", &bt.display().to_string()));
        let sr = script(&t.join("sr"), "systemd-run", "while [ $# -gt 0 ]; do a=$1; shift; [ \"$a\" = -- ] && break; done\nexec \"$@\"");
        let mut c = Config::default();
        let window = vec![LoadoutWindow { name: None, layout: None, pane: vec![LoadoutPane { kind: "shell".into(), ..LoadoutPane::default() }] }];
        c.loadout.insert("team".into(), Loadout { slice: Some(SLICE.into()), window });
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
            paths: super::paths(&t),
            config: c,
            default_loadout_set: false,
            git: None,
            runtime_dir: Some(folder(&t.join("rt"), 0o700)),
            systemd_run: Some(sr),
            proc_dir: Some(t.join("proc")),
        };
        let mut f = Fx { _td: td, t, repo, o };
        f.cgroup(SERVER_PID, IN_SLICE);
        f.cgroup(PANE_PID, IN_SLICE);
        let (code, out, err) = f.run();
        assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
        f.o.loadout = None;
        f
    }

    /// The second `up`: exit 1 and a line that `want` accepts; no `kill-session`, the session kept, the state file as
    /// it was.
    fn refused(f: &Fx, want: &dyn Fn(&str) -> bool) -> String {
        let file = f.store().dir().join("workspace.json");
        let before = fs::read(&file).unwrap();
        let (code, out, err) = f.run();
        assert_eq!((code, out.as_str()), (1, ""), "{err}");
        assert!(want(&err), "{err}");
        assert!(!f.log().contains("kill-session"), "{}", f.log());
        assert!(f.bt().join("up-zygo-app").exists());
        assert_eq!(fs::read(&file).unwrap(), before);
        err
    }

    fn not_in_slice(e: &str) -> bool {
        e == "zygo: app: its tmux server is not in slice capped.slice; run zygo down -- app, then zygo up\n"
    }

    #[test]
    fn a_live_session_in_the_slice_goes_on() {
        let f = started();
        let (code, out, err) = f.run();
        assert_eq!((code, out.as_str()), (0, "zygo: app is up\n"), "{err}");
    }

    #[test]
    fn a_server_outside_the_slice_is_the_not_in_slice_refusal() {
        let f = started();
        f.cgroup(SERVER_PID, OUT_OF_SLICE);
        refused(&f, &not_in_slice);
    }

    /// D4: a slice part at any depth is not enough; it must follow a `user@<digits>.service` part.
    #[test]
    fn a_slice_not_below_the_user_manager_is_the_not_in_slice_refusal() {
        for path in [
            "0::/system.slice/capped.slice/run.scope\n",
            "0::/capped.slice/user@1000.service/run.scope\n",
            "0::/user@x.service/capped.slice/run.scope\n",
            "0::/user@.service/capped.slice/run.scope\n",
        ] {
            for pid in [SERVER_PID, PANE_PID] {
                let f = started();
                f.cgroup(pid, path);
                refused(&f, &not_in_slice);
            }
        }
    }

    #[test]
    fn a_pane_outside_the_slice_is_the_not_in_slice_refusal() {
        let f = started();
        f.cgroup(PANE_PID, OUT_OF_SLICE);
        refused(&f, &not_in_slice);
    }

    #[test]
    fn a_tmux_error_on_the_server_pid_is_not_the_not_in_slice_refusal() {
        let f = started();
        f.mark("server.err");
        let err = refused(&f, &|e| e.contains("tmux: error connecting to /x (Permission denied)") && !e.contains("not in slice"));
        assert!(!err.contains("zygo down"), "{err}");
    }

    #[test]
    fn a_tmux_error_on_the_pane_pid_is_not_the_not_in_slice_refusal() {
        let f = started();
        f.mark("pane.err");
        let err = refused(&f, &|e| e.contains("tmux: tmux exploded") && !e.contains("not in slice"));
        assert!(!err.contains("zygo down"), "{err}");
    }

    #[test]
    fn a_stale_stored_pane_is_not_the_not_in_slice_refusal() {
        let f = started();
        f.mark("pane.gone");
        refused(&f, &|e| e.contains("its stored pane =zygo-app:0.0 is not in the tmux session") && !e.contains("not in slice"));
    }

    #[test]
    fn a_state_with_no_stored_pane_is_not_the_not_in_slice_refusal() {
        let f = started();
        f.store()
            .update(std::time::Duration::from_secs(5), &mut |c| {
                c.panes.clear();
                c.phase = Phase::Up;
                Ok(())
            })
            .unwrap();
        refused(&f, &|e| e.contains("the state stores no pane") && !e.contains("not in slice"));
    }
}

#[test]
fn repository_members_and_profiles_support_learn_capture() {
    use std::collections::BTreeMap;
    use zygo_workspace::zc::repo_def::{apply_to_config, parse, Files};
    use zygo_workspace::zc::{Loadout, LoadoutPane, LoadoutWindow};
    let files = Files {
        full_ref: None,
        commit: "1".repeat(40),
        workspace: Some(b"version = 1\n[members.lead]\nkind = \"claude-code\"\njob = \"orchestrator\"\nlearn_capture = true\n".to_vec()),
        profiles: BTreeMap::from([("p".into(), b"learn_capture = false\n[overrides]\n".to_vec())]),
        ignored: Vec::new(),
    };
    let def = parse(&files).expect("workspace.toml and profile with learn_capture should parse");
    let mut cfg = Config::default();
    let applied = apply_to_config(&mut cfg, &def);
    assert!(applied.loadout);
    assert_eq!(cfg.profile["p"].learn_capture, Some(toml::Value::Boolean(false)));
    let plan = zygo_workspace::loadout::resolve(&cfg, Some("repository"), Path::new("/repo"), &[]).unwrap();
    let pane = &plan.windows[0].panes[0];
    assert_eq!(pane.name.as_deref(), Some("lead"));
    assert_eq!(pane.learn_capture, Some(true));
    let m = zygo_workspace::up::testing::fresh_member("claude-code".parse().unwrap(), pane);
    assert_eq!(m.launch.learn_capture, Some(true));

    // Non-boolean pane learn_capture produces one warning and falls back to None.
    let mut bad_cfg = Config::default();
    bad_cfg.loadout.insert(
        "bad".into(),
        Loadout {
            slice: None,
            window: vec![LoadoutWindow {
                name: None,
                layout: None,
                pane: vec![LoadoutPane {
                    kind: "claude-code".into(),
                    learn_capture: Some(toml::Value::String("yes".into())),
                    ..LoadoutPane::default()
                }],
            }],
        },
    );
    let bad_plan = zygo_workspace::loadout::resolve(&bad_cfg, Some("bad"), Path::new("/repo"), &[]).unwrap();
    assert_eq!(bad_plan.windows[0].panes[0].learn_capture, None);
    assert_eq!(bad_plan.warnings, ["loadout pane learn_capture ignored: must be true or false"]);
}
