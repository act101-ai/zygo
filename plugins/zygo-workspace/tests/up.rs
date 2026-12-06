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
