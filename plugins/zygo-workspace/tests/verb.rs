//! The verbs of the plugin (PH-23): the tests of the protocol of the core's calls, and the tests that moved with the
//! code of `zygo down` out of `crates/zygo/src/cmd/down.rs`, with their assertions.

/// The argument list of the core: the form, then `save` or `-`, then the tokens after the verb.
#[test]
fn split_reads_the_form_and_the_save_flag() {
    let s = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let a = s(&["slash", "save", "x", "--yes"]);
    assert_eq!(zygo_workspace::verb::split(&a), Some((true, true, &a[2..])));
    let a = s(&["cli", "-"]);
    assert_eq!(zygo_workspace::verb::split(&a), Some((false, false, &a[2..])));
    assert_eq!(zygo_workspace::verb::split(&s(&["cli"])), None);
    assert_eq!(zygo_workspace::verb::split(&s(&["other", "-"])), None);
}

// The tests of `crates/zygo/src/cmd/down.rs` (`/zygo:down` and the CLI form), moved with the code (PH-23). The
// session folder and its `view.json` are built as files; the plugin reads them as the component reads them.

mod down {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use zygo_workspace::down::DownTarget;
    use zygo_workspace::verb::{cli_opts, down_reply as reply, down_slash, session_of, slash_opts, Ctx, DownArgs};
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

    fn user_config() -> Result<Config, String> {
        Ok(Config::default())
    }

    /// A slash call with no session folder, `env` and the folder `t`.
    fn ctx<'a>(t: &Path, env: &'a dyn Fn(&str) -> Option<OsString>) -> Ctx<'a> {
        Ctx {
            slash: true,
            save: false,
            paths: paths(t),
            cwd: Ok(t.to_path_buf()),
            env,
            user_config: &user_config,
            tmux: PathBuf::from("/dev/null/tmux"),
            zygo: Ok(t.join("zygo")),
            session_dir: None,
        }
    }

    /// The session folder `<t>/<name>` with a `view.json` whose `session` is `session` and, for `Some(id)`, a
    /// membership marker of the workspace `id`.
    fn view_dir(t: &Path, name: &str, session: &str, ws_id: Option<&str>) -> PathBuf {
        let sd = t.join(name);
        std::fs::create_dir_all(&sd).unwrap();
        let mut v = serde_json::json!({ "session": session });
        if let Some(id) = ws_id {
            v["workspace"] = serde_json::json!({ "member": { "ws_id": id, "pane": "kaaaaaaaa" } });
        }
        std::fs::write(sd.join("view.json"), serde_json::to_vec(&v).unwrap()).unwrap();
        sd
    }

    /// `env` with `ZYGO_SESSION` set to `v` and no other variable.
    fn with(v: &'static str) -> impl Fn(&str) -> Option<OsString> {
        move |k: &str| if k == "ZYGO_SESSION" { Some(OsString::from(v)) } else { None }
    }

    fn unset(_: &str) -> Option<OsString> {
        None
    }

    /// `env` with the slash gate of a member (`ZYGO_WORKSPACE`) set and no other variable.
    fn member_env(k: &str) -> Option<OsString> {
        (k == "ZYGO_WORKSPACE").then(|| OsString::from("0123456789abcdef"))
    }

    /// D5, D8 (F18): an empty `ZYGO_SESSION` counts as unset, so the session folder gives the id; an empty
    /// `session_id(sd)` also counts as no id. Kills: `session_of` passing `Some("")`.
    #[test]
    fn slash_down_counts_an_empty_zygo_session_as_unset() {
        let t = tempfile::tempdir().unwrap();
        let sd = t.path().join("s01");
        assert_eq!(session_of(&with(""), Some(&sd)), Some("s01".into()));
        assert_eq!(session_of(&unset, Some(&sd)), Some("s01".into()));
        assert_eq!(session_of(&with("x"), Some(&sd)), Some("x".into()));
        assert_eq!(session_of(&with(""), None), None);
        // no view and no folder name: `session_id` gives ""
        assert_eq!(session_of(&unset, Some(Path::new("/"))), None);
    }

    /// D5 (F18): the slash form never waits, with or without a session folder.
    #[test]
    fn slash_down_always_runs_detached() {
        let t = tempfile::tempdir().unwrap();
        let mut c = ctx(t.path(), &unset);
        let make = |c: &Ctx<'_>, now: bool| slash_opts(c, now, t.path().into(), t.path().join("zygo"), Config::default());
        let o = make(&c, false);
        assert!(!o.wait);
        assert_eq!(o.timeout, None);
        assert_eq!(o.zygo_session, None);
        assert!(matches!(o.target, DownTarget::Session(None)));
        c.session_dir = Some(t.path().join("s01"));
        let o = make(&c, false);
        assert!(!o.wait);
        assert_eq!(o.zygo_session, Some("s01".into()));
        assert!(matches!(o.target, DownTarget::Session(None)), "no view file: no marker");
        let o = make(&c, true);
        assert!(o.now && !o.wait);
    }

    /// D5 (review round 1, fix 2): the target is the `ws_id` of the membership marker in `view.json`, and the slash
    /// form does not wait.
    #[test]
    fn slash_down_targets_the_workspace_of_the_marker() {
        let t = tempfile::tempdir().unwrap();
        let mut c = ctx(t.path(), &member_env);
        c.session_dir = Some(view_dir(t.path(), "s01", "s01", Some("0123456789abcdef")));
        let o = slash_opts(&c, false, t.path().into(), t.path().join("zygo"), Config::default());
        assert_eq!(o.target, DownTarget::Session(Some("0123456789abcdef".into())));
        assert!(!o.wait);
        assert_eq!(o.zygo_session, Some("s01".into()));
    }

    /// M4, decision 2026-11-23: `/zygo:down` reads its marker by the rule of the mirror (`verb_member`): no
    /// `ZYGO_WORKSPACE`, or a `view.json` that is a link, is no marker.
    #[cfg(unix)]
    #[test]
    fn slash_down_reads_the_marker_by_the_hook_rule() {
        let t = tempfile::tempdir().unwrap();
        let sd = view_dir(t.path(), "s01", "s01", Some("0123456789abcdef"));
        let make = |sd: &Path, env: &dyn Fn(&str) -> Option<OsString>| {
            let mut c = ctx(t.path(), env);
            c.session_dir = Some(sd.to_path_buf());
            slash_opts(&c, false, t.path().into(), t.path().join("zygo"), Config::default())
        };
        assert_eq!(make(&sd, &unset).target, DownTarget::Session(None), "no gate");
        let real = view_dir(t.path(), "real", "s02", Some("0123456789abcdef"));
        let linked = t.path().join("s02");
        std::fs::create_dir_all(&linked).unwrap();
        std::os::unix::fs::symlink(real.join("view.json"), linked.join("view.json")).unwrap();
        assert_eq!(make(&linked, &member_env).target, DownTarget::Session(None), "linked view");
    }

    /// D5 (review round 1, fix 5): a `view.json` whose `session` is empty gives the session folder's name; a `session`
    /// that is not empty wins over the folder name.
    #[test]
    fn slash_down_takes_the_folder_name_when_the_view_session_is_empty() {
        let t = tempfile::tempdir().unwrap();
        let sd = view_dir(t.path(), "s02", "", Some("0123456789abcdef"));
        assert_eq!(session_of(&unset, Some(&sd)), Some("s02".into()));
        assert_eq!(session_of(&with(""), Some(&sd)), Some("s02".into()));
        assert_eq!(session_of(&with("x"), Some(&sd)), Some("x".into()));
        let sd = view_dir(t.path(), "s03", "v03", None);
        assert_eq!(session_of(&unset, Some(&sd)), Some("v03".into()));
    }

    /// D10 (review round 1, fix 6): `/zygo:down` reads the current folder only to make a relative zygo path absolute,
    /// and the zygo path is absolute, so a current folder that cannot be read does not fail it. In the plugin the folder
    /// is a fact of the call, so no child process is needed: the call has a folder that cannot be read.
    #[test]
    fn slash_down_does_not_need_the_current_folder() {
        let t = tempfile::tempdir().unwrap();
        let mut c = ctx(t.path(), &unset);
        c.cwd = Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        let e = down_slash(&c, &[]).unwrap_err();
        assert_eq!(e.to_string(), "this session is not in a workspace");
    }

    /// D8: an empty `ZYGO_SESSION` counts as unset in the CLI form too.
    #[test]
    fn cli_down_counts_an_empty_zygo_session_as_unset() {
        let t = tempfile::tempdir().unwrap();
        let a = DownArgs { now: false, timeout: None, wait: false, all: false, name: None };
        let make = |env: &dyn Fn(&str) -> Option<OsString>| {
            cli_opts(&a, None, t.path().into(), t.path().join("zygo"), paths(t.path()), Config::default(), env, PathBuf::from("/dev/null/tmux"))
        };
        assert_eq!(make(&with("")).zygo_session, None);
        assert_eq!(make(&unset).zygo_session, None);
        assert_eq!(make(&with("s01")).zygo_session, Some("s01".into()));
    }

    #[test]
    fn reply_joins_out_and_err_and_drops_the_prefix() {
        assert_eq!(reply("zygo: a\n", "zygo: b\n"), "a\nb");
        assert_eq!(reply("a", "b"), "a\nb");
        assert_eq!(reply("", "zygo: b\n\n"), "b");
        assert_eq!(reply("x zygo: y\n", ""), "x zygo: y");
    }

    /// The argument list of `zygo down` that the core passes reads back as given.
    #[test]
    fn down_args_read_back() {
        let a = DownArgs { now: true, timeout: Some("5m".into()), wait: true, all: false, name: Some("-x".into()) };
        assert_eq!(DownArgs::parse(&a.tokens()), Some(a));
        let all = DownArgs { all: true, ..DownArgs::default() };
        assert_eq!(DownArgs::parse(&all.tokens()), Some(all));
        assert_eq!(DownArgs::parse(&["--bogus".to_string()]), None);
    }
}
