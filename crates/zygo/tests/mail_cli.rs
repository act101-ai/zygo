//! ML-12, ML-13: zygo mail send|read|ls|watch and the command-start mail sweep (M§5, M§8, M§10, M§13; W OP5, AU71).
mod common;

#[cfg(unix)]
#[path = "common/e2e.rs"]
mod e2e;

#[cfg(unix)]
mod unix {
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};
    use std::process::{Output, Stdio};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use zygo_core::Agent;
    use zygo_workspace::mail::{mail_dir, store, BODY_MAX};
    use zygo_workspace::state::{MemberRecord, Workspace};

    use crate::common::workspace::{Harness, WS_ID};
    use crate::common::write_stdin;
    use crate::e2e::set_mtime;

    const KEY: &str = "kaaaaaaaa";
    const KEY2: &str = "kbbbbbbbb";
    const DAY: Duration = Duration::from_secs(86400);

    fn t0() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    /// The workspace `WS_ID` with `elena` (`KEY`) and `bob` (`KEY2`).
    fn ws(h: &Harness) -> Workspace {
        h.seed(WS_ID, &mut |w| {
            for (k, n) in [(KEY, "elena"), (KEY2, "bob")] {
                w.members
                    .insert(k.to_string(), MemberRecord { name: Some(n.to_string()), ..MemberRecord::new("claude-code".parse::<Agent>().unwrap()) });
            }
        })
    }

    fn dir(h: &Harness) -> PathBuf {
        mail_dir(&h.paths, WS_ID)
    }

    /// Fixture mail from `cli` at `T0 + n s`; returns the id.
    fn put(h: &Harness, w: &Workspace, to: &str, subject: &str, body: &str, n: u64) -> String {
        let d = zygo_workspace::mail::Delivery::begin(&zygo_workspace::state::Store::open(&h.paths, &w.id), zygo_workspace::mail::MAIL_LOCK_WAIT)
            .unwrap();
        let sender = zygo_workspace::mail::names::sender(d.workspace(), None);
        let targets = zygo_workspace::mail::names::resolve(d.workspace(), to, None).unwrap();
        let ids: Vec<String> = targets
            .into_iter()
            .map(|t| {
                let label = t.name.unwrap_or_else(|| t.key.clone());
                let m = zygo_workspace::mail::Message::new(&sender, &label, subject, body, t0() + Duration::from_secs(n)).unwrap();
                d.deliver(&t.key, &label, &m, zygo_config::MailConfig::default().max_unread).unwrap();
                m.id
            })
            .collect();
        ids[0].clone()
    }

    /// `zygo <args>` in the workspace `WS_ID`, with `extra` set.
    fn run(h: &Harness, args: &[&str], extra: &[(&str, &OsStr)]) -> Output {
        let mut env = vec![("ZYGO_WORKSPACE", OsStr::new(WS_ID))];
        env.extend_from_slice(extra);
        h.zygo(args, &env).output().unwrap()
    }

    /// `run` with `input` on stdin.
    fn run_in(h: &Harness, args: &[&str], extra: &[(&str, &OsStr)], input: &[u8]) -> Output {
        let mut env = vec![("ZYGO_WORKSPACE", OsStr::new(WS_ID))];
        env.extend_from_slice(extra);
        let mut c = h.zygo(args, &env);
        c.stdin(Stdio::piped());
        let mut child = c.spawn().unwrap();
        write_stdin(child.stdin.take().unwrap(), input);
        child.wait_with_output().unwrap()
    }

    fn out(o: &Output) -> String {
        String::from_utf8_lossy(&o.stdout).into_owned()
    }

    fn err(o: &Output) -> String {
        String::from_utf8_lossy(&o.stderr).into_owned()
    }

    #[test]
    fn send_file_stdin_and_subject_deliver_as_cli() {
        let h = Harness::no_tmux();
        ws(&h);
        let body = h.root().join("body.txt");
        std::fs::write(&body, "line1\nline2").unwrap();
        let o = run(&h, &["mail", "send", "elena", "--subject", "hi", "--file", body.to_str().unwrap()], &[]);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        let m = store::read(&dir(&h), KEY, 10).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].from.as_str(), m[0].to.as_str(), m[0].subject.as_str(), m[0].body.as_str()), ("cli", "elena", "hi", "line1\nline2"));
        assert_eq!(out(&o), format!("sent {} to elena\n", m[0].id));
        let o = run_in(&h, &["mail", "send", "elena", "-"], &[], b"from stdin");
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        let m = store::read(&dir(&h), KEY, 10).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].body.as_str(), m[0].subject.as_str()), ("from stdin", ""));
    }

    #[test]
    fn clear_prints_the_count_and_keeps_the_members() {
        let h = Harness::no_tmux();
        let w = ws(&h);
        put(&h, &w, "elena", "a", "b", 1);
        put(&h, &w, "bob", "a", "b", 2);
        let o = run(&h, &["mail", "clear"], &[]);
        assert_eq!((o.status.code(), out(&o)), (Some(0), "zygo: cleared 2 messages\n".to_string()), "{}", err(&o));
        assert_eq!((store::unread(&dir(&h), KEY).unwrap(), store::unread(&dir(&h), KEY2).unwrap()), (0, 0));
        put(&h, &w, "elena", "a", "b", 3);
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 1);
    }

    /// Writes `bin/tmux` again as a stub that records each call in `<root>/tmux-calls` and fails; returns that path.
    fn rec_tmux(h: &Harness) -> PathBuf {
        let calls = h.root().join("tmux-calls");
        let t = h.bin.join("tmux");
        std::fs::write(&t, format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexit 1\n", calls.display())).unwrap();
        std::fs::set_permissions(&t, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        crate::common::workspace::ready_exe(&t);
        // The `--version` call of `ready_exe` wrote one line.
        let _ = std::fs::remove_file(&calls);
        calls
    }

    /// The workspace `WS_ID` with `elena` (`KEY`, a direct member, session `s1`) and `bob` (`KEY2`, a pane member).
    fn ws_direct(h: &Harness) -> Workspace {
        h.seed(WS_ID, &mut |w| {
            for (k, n, direct) in [(KEY, "elena", true), (KEY2, "bob", false)] {
                w.members.insert(
                    k.to_string(),
                    MemberRecord { name: Some(n.to_string()), direct, ..MemberRecord::new("claude-code".parse::<Agent>().unwrap()) },
                );
            }
            let member = w.members.get_mut(KEY).unwrap();
            member.zygo_session = Some("s1".into());
            member.state = zygo_workspace::state::MemberState::Running;
        })
    }

    /// Makes the session `s1` live and idle: `token`, a held `pid` lock (it lasts as long as the returned file), an
    /// `activity.json` that is not busy, and a proxy status with no request state (AU26 rule 3 skipped). A wake of a
    /// member of `s1` without the direct check would then go to tmux.
    fn live_idle_s1(h: &Harness) -> std::fs::File {
        let d = h.paths.sessions_dir.join("s1");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("token"), "t").unwrap();
        std::fs::write(d.join("activity.json"), r#"{"version":1,"busy":false}"#).unwrap();
        std::fs::write(d.join("url"), format!("http://127.0.0.1:{}/", crate::e2e::old_status_server("s1"))).unwrap();
        let pid = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(d.join("pid")).unwrap();
        fs4::FileExt::try_lock(&pid).unwrap();
        pid
    }

    #[test] // E§5.7, E§11 step 7
    fn enlist_cli_send_line_says_no_wake_for_a_direct_member() {
        let h = Harness::no_tmux();
        ws_direct(&h);
        let _live = live_idle_s1(&h);
        let calls = rec_tmux(&h);
        let o = run_in(&h, &["mail", "send", "elena", "--subject", "s", "-"], &[], b"b");
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        let m = store::read(&dir(&h), KEY, 10).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(out(&o), format!("sent {} to elena (no pane: zygo cannot wake it; it reads at its turn end or its next prompt)\n", m[0].id));
        // E§13 item 5: no tmux call.
        assert!(!calls.exists(), "{:?}", std::fs::read_to_string(&calls));
    }

    /// D6: the wake is the plugin's own (`probe.idle`); the hidden verb `zygo mail wake` is gone, so `wake` is an
    /// unknown subcommand of the plugin's verb: a non-zero exit with its usage line, no wake and no tmux call.
    #[test]
    fn mail_wake_is_an_unknown_subcommand() {
        let h = Harness::no_tmux();
        ws(&h);
        let calls = rec_tmux(&h);
        let o = run(&h, &["mail", "wake"], &[]);
        assert_eq!(o.status.code(), Some(2), "{}", out(&o));
        assert!(err(&o).starts_with("zygo mail: unrecognized command wake"), "{}", err(&o));
        // The form that the plugin used to run: it is refused too and types nothing.
        let o = run(&h, &["mail", "wake", "--ws-id", WS_ID, KEY], &[]);
        assert_ne!(o.status.code(), Some(0), "{}", out(&o));
        assert!(!calls.exists(), "{:?}", std::fs::read_to_string(&calls));
        assert!(!dir(&h).join(KEY).join("wake.json").exists());
    }

    /// The folder of the store copy of the plugin `zygo-mail`.
    fn mail_plugin_dir(h: &Harness) -> PathBuf {
        let state = zygo_plugins::store::state(&h.paths.plugin_store);
        state.plugins.into_iter().find(|p| p.entry.plugin == "zygo-mail").expect("zygo-mail is in the store").dir
    }

    /// PH-21, D5: with the plugin `zygo-mail` of the default set in the store but not loaded (its program is gone), `zygo
    /// mail` is one line that names the plugin and a non-zero exit; it neither sends nor reads.
    #[test]
    fn mail_with_the_plugin_not_loaded_names_the_plugin() {
        let h = Harness::no_tmux();
        ws(&h);
        std::fs::remove_file(mail_plugin_dir(&h).join("zygo").join("plugin.wasm")).unwrap();
        for args in [&["mail", "ls"][..], &["mail", "send", "elena", "--subject", "s"][..], &["mail", "watch", "elena", "--timeout", "0s"][..]] {
            let o = run(&h, args, &[]);
            assert_eq!((o.status.code(), out(&o)), (Some(1), String::new()), "{args:?}: {}", err(&o));
            let last = err(&o).lines().last().unwrap().to_string();
            assert_eq!(last, "zygo mail: the plugin zygo-mail is not loaded; zygo plugins shows the plugins of the default set", "{args:?}");
        }
        assert!(!dir(&h).join(KEY).join("new").exists() || store::unread(&dir(&h), KEY).unwrap() == 0);
    }

    /// A session folder in the harness whose set is the default set with `edit` applied, and the env that names it.
    fn session_env(h: &Harness, edit: &dyn Fn(&mut zygo_core::plugin_set::ActiveSet)) -> Vec<(&'static str, std::ffi::OsString)> {
        let sd = zygo_core::session_dir::SessionDir::new(h.root.join("session"));
        sd.create().unwrap();
        let mut set = zygo_plugins::testing::default_set_active(&h.paths, &["mail"]).unwrap();
        edit(&mut set);
        set.save(&sd).unwrap();
        vec![("ZYGO_SESSION_DIR", sd.root.clone().into_os_string()), ("ZYGO_SESSION", "01TESTSESSION".into())]
    }

    fn run_env(h: &Harness, args: &[&str], env: &[(&'static str, std::ffi::OsString)]) -> Output {
        let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
        run(h, args, &extra)
    }

    /// D64, H1: a plugin named `zygo-mail` of another marketplace does not serve `zygo mail`.
    #[test]
    fn a_same_named_plugin_of_another_marketplace_does_not_serve_mail() {
        let h = Harness::no_tmux();
        ws(&h);
        // No user-config selection, so the fallback to it finds nothing either.
        std::fs::write(&h.paths.config_file, crate::common::workspace::NO_MARKETPLACE).unwrap();
        let env = session_env(&h, &|set| set.plugins.iter_mut().filter(|p| p.name == "zygo-mail").for_each(|p| p.marketplace = "aaa".into()));
        let o = run_env(&h, &["mail", "ls"], &env);
        assert_eq!((o.status.code(), out(&o)), (Some(1), String::new()), "{}", err(&o));
        assert_eq!(
            err(&o).lines().last().unwrap(),
            "zygo mail: the plugin zygo-mail is not loaded; zygo plugins shows the plugins of the default set"
        );
    }

    /// D64, H1: with no first-party `zygo-mail` in the plugin store, a plugin of another name that declares the verb
    /// `mail` does not serve `zygo mail`.
    #[test]
    fn a_plugin_of_another_name_does_not_serve_mail_without_the_first_party_one() {
        let h = Harness::no_tmux();
        ws(&h);
        std::fs::write(&h.paths.config_file, crate::common::workspace::NO_MARKETPLACE).unwrap();
        let other = h.root.join("other-plugin");
        let env = session_env(&h, &|set| {
            for p in set.plugins.iter_mut().filter(|p| p.name == "zygo-mail") {
                copy_dir(&p.store_dir, &other);
                let m = other.join("zygo/plugin.toml");
                std::fs::write(&m, std::fs::read_to_string(&m).unwrap().replacen("name = \"zygo-mail\"", "name = \"other\"", 1)).unwrap();
                p.name = "other".into();
                p.marketplace = "aaa".into();
                p.store_dir = other.clone();
            }
        });
        std::fs::remove_dir_all(&h.paths.plugin_store).unwrap();
        let o = run_env(&h, &["mail", "ls"], &env);
        assert_eq!((o.status.code(), out(&o)), (Some(1), String::new()), "{}", err(&o));
        assert_eq!(
            err(&o).lines().last().unwrap(),
            "zygo mail: the plugin zygo-mail is not loaded; zygo plugins shows the plugins of the default set"
        );
    }

    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap() {
            let e = e.unwrap();
            let t = to.join(e.file_name());
            if e.file_type().unwrap().is_dir() {
                copy_dir(&e.path(), &t);
            } else {
                std::fs::copy(e.path(), t).unwrap();
            }
        }
    }

    /// HC§6.3, M1: the verb `mail` runs with the toggle `mail` off.
    #[test]
    fn mail_runs_with_the_mail_toggle_off() {
        let h = Harness::no_tmux();
        ws(&h);
        h.config("[features]\nmail = false");
        let env = session_env(&h, &|set| set.toggles.clear());
        let o = run_env(&h, &["mail", "ls"], &env);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    }

    /// M2: a session set with no `zygo-mail` falls back to the selection of the user config.
    #[test]
    fn a_session_set_without_zygo_mail_falls_back_to_the_user_config() {
        let h = Harness::no_tmux();
        ws(&h);
        let env = session_env(&h, &|set| set.plugins.retain(|p| p.name != "zygo-mail"));
        let o = run_env(&h, &["mail", "ls"], &env);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    }

    /// M3, R2: a failed write of the verb's stdout is not a success.
    #[cfg(target_os = "linux")]
    #[test]
    fn watch_exits_1_when_the_write_fails() {
        let h = Harness::no_tmux();
        let w = ws(&h);
        put(&h, &w, "elena", "s1", "b1", 1);
        let full = std::fs::OpenOptions::new().write(true).open("/dev/full").unwrap();
        let mut c = h.zygo(&["mail", "watch", "elena", "--timeout", "1500s"], &[("ZYGO_WORKSPACE", OsStr::new(WS_ID))]);
        let o = c.stdout(Stdio::from(full)).output().unwrap();
        assert_eq!(o.status.code(), Some(1), "{}", err(&o));
        assert!(err(&o).contains("cannot write"), "{}", err(&o));
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 1);
    }

    /// H1: with an empty plugin store, `zygo mail` still names `zygo-mail` as the plugin that is not loaded (exit 1).
    #[test]
    fn mail_with_an_empty_store_names_the_plugin_that_is_not_loaded() {
        let h = Harness::no_tmux();
        std::fs::remove_dir_all(&h.paths.plugin_store).unwrap();
        let o = run(&h, &["mail", "ls"], &[]);
        assert_eq!(o.status.code(), Some(1), "{}", err(&o));
        assert_eq!(
            err(&o).lines().last().unwrap(),
            "zygo mail: the plugin zygo-mail is not loaded; zygo plugins shows the plugins of the default set"
        );
    }

    #[test] // E§5.7, E§11 step 7
    fn enlist_cli_send_line_for_a_pane_member_is_as_before() {
        let h = Harness::no_tmux();
        ws_direct(&h);
        rec_tmux(&h);
        let o = run_in(&h, &["mail", "send", "bob", "--subject", "s", "-"], &[], b"b");
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        let m = store::read(&dir(&h), KEY2, 10).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(out(&o), format!("sent {} to bob\n", m[0].id));
    }

    #[test]
    fn send_as_member_when_zygo_pane_is_set() {
        let h = Harness::no_tmux();
        ws(&h);
        let o = run_in(&h, &["mail", "send", "elena", "--subject", "s", "-"], &[("ZYGO_PANE", OsStr::new(KEY2))], b"b");
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        let m = store::read(&dir(&h), KEY, 10).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].from, "bob");
    }

    #[test]
    fn send_to_unknown_name_exits_1_naming_known_names() {
        let h = Harness::no_tmux();
        ws(&h);
        let o = run(&h, &["mail", "send", "nobody", "--subject", "s"], &[]);
        assert_eq!(o.status.code(), Some(1));
        assert_eq!(err(&o), "zygo: unknown target; known names: bob, elena\n");
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 0);
        assert_eq!(store::unread(&dir(&h), KEY2).unwrap(), 0);
    }

    #[test]
    fn send_body_over_1_mib_is_refused() {
        let h = Harness::no_tmux();
        ws(&h);
        let big = h.root().join("big.txt");
        std::fs::write(&big, vec![b'a'; BODY_MAX + 1]).unwrap();
        let o = run(&h, &["mail", "send", "elena", "--file", big.to_str().unwrap()], &[]);
        assert_eq!(o.status.code(), Some(1));
        assert_eq!(err(&o), "zygo: body is larger than 1 MiB\n");
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 0);
    }

    #[test]
    fn read_defaults_to_this_pane_and_takes_name_and_max() {
        let h = Harness::no_tmux();
        let w = ws(&h);
        let id1 = put(&h, &w, "elena", "s1", "b1", 1);
        put(&h, &w, "elena", "s2", "b2", 2);
        put(&h, &w, "bob", "s3", "b3", 3);
        let pane = [("ZYGO_PANE", OsStr::new(KEY))];
        let o = run(&h, &["mail", "read", "--max", "1"], &pane);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        let text = out(&o);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert!(lines[0].starts_with(&format!("{id1} cli ")), "{text}");
        assert!(lines[0].ends_with(" s1"), "{text}");
        assert_eq!(lines[1], "  b1");
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 1);
        let o = run(&h, &["mail", "read", "--name", "bob"], &pane);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        assert!(out(&o).contains(" s3"), "{}", out(&o));
        assert_eq!(store::unread(&dir(&h), KEY2).unwrap(), 0);
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 1);
        let o = run(&h, &["mail", "read"], &[]);
        assert_eq!(o.status.code(), Some(2));
        assert_eq!(err(&o), "zygo mail read: no member for this pane; pass --name\n");
        let o = run(&h, &["mail", "read", "--name", "bob"], &pane);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        assert_eq!(out(&o), "no new messages\n");
    }

    #[test]
    fn ls_counts_per_member_or_subjects_for_one() {
        let h = Harness::no_tmux();
        let w = ws(&h);
        let id1 = put(&h, &w, "elena", "s1", "b1", 1);
        let id2 = put(&h, &w, "elena", "s2", "b2", 2);
        for args in [&["mail", "ls"][..], &["mail"][..]] {
            let o = run(&h, args, &[]);
            assert_eq!(o.status.code(), Some(0), "{args:?}: {}", err(&o));
            assert_eq!(out(&o), "kaaaaaaaa elena 2\nkbbbbbbbb bob 0\n", "{args:?}");
        }
        let o = run(&h, &["mail", "ls", "elena"], &[]);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        assert_eq!(out(&o), format!("{id1} cli s1\n{id2} cli s2\n"));
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 2);
        let id = put(&h, &w, "bob", "a\u{1b}b", "x", 3);
        let o = run(&h, &["mail", "ls", "bob"], &[]);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        assert_eq!(out(&o), format!("{id} cli a\\u{{1b}}b\n"));
    }

    /// `dir/KEY/<sub>/<name>` with `{}`, its folders made with mode 0700.
    fn file_at(h: &Harness, sub: &str, name: &str) -> PathBuf {
        use std::os::unix::fs::DirBuilderExt;
        let d = dir(h).join(KEY).join(sub);
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&d).unwrap();
        let p = d.join(name);
        std::fs::write(&p, "{}").unwrap();
        p
    }

    fn zygo_plain(h: &Harness, args: &[&str]) -> Output {
        h.zygo(args, &[]).output().unwrap()
    }

    fn config(h: &Harness, body: &str) {
        h.config(body);
    }

    fn exists(p: &Path) -> bool {
        std::fs::symlink_metadata(p).is_ok()
    }

    #[test] // M§5, AU71
    fn sweep_at_command_start_deletes_old_cur_files() {
        let h = Harness::no_tmux();
        let old = file_at(&h, "cur", "01J0000000000000000000000A.json");
        let fresh = file_at(&h, "cur", "01J0000000000000000000000B.json");
        let new_old = file_at(&h, "new", "01J0000000000000000000000C.json");
        let now = SystemTime::now();
        set_mtime(&old, now - 31 * DAY);
        set_mtime(&new_old, now - 31 * DAY);
        set_mtime(&fresh, now - 29 * DAY);
        let o = zygo_plain(&h, &["hook", "bogus"]);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        assert!(exists(&old), "hook swept mail");
        let _ = zygo_plain(&h, &["ws", "name", KEY, "x", "--workspace", "nope"]);
        assert!(exists(&old), "ws swept mail");
        let o = zygo_plain(&h, &["help"]);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        assert!(!exists(&old), "help did not sweep");
        assert!(exists(&fresh) && exists(&new_old));
        config(&h, "[mail]\nkeep = \"1d\"\n");
        let o = zygo_plain(&h, &["help"]);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        assert!(!exists(&fresh), "keep 1d did not sweep");
        assert!(exists(&new_old), "the sweep touched new/");
    }

    /// Old `cur/` and `tmp/` files of `KEY` under the mail folder `m`, made with mode 0700; returns the files.
    fn old_mail_at(m: &Path) -> Vec<PathBuf> {
        use std::os::unix::fs::DirBuilderExt;
        let mut out = Vec::new();
        for (sub, name) in [("cur", "01J0000000000000000000000A.json"), ("tmp", "01J0000000000000000000000B.json")] {
            let d = m.join(KEY).join(sub);
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&d).unwrap();
            let p = d.join(name);
            std::fs::write(&p, "{}").unwrap();
            set_mtime(&p, SystemTime::now() - 400 * DAY);
            out.push(p);
        }
        out
    }

    #[test] // H1: a workspace folder or a `mail/` folder that is a link is never opened (admin.rs:410)
    fn sweep_does_not_follow_a_linked_workspace_or_mail_folder() {
        let h = Harness::no_tmux();
        let control = file_at(&h, "cur", "01J0000000000000000000000A.json");
        set_mtime(&control, SystemTime::now() - 400 * DAY);
        let wss = h.paths.workspaces_dir();
        let t1 = h.root().join("target-ws");
        let mut kept = old_mail_at(&t1.join("mail"));
        std::os::unix::fs::symlink(&t1, wss.join("1111111111111111")).unwrap();
        let t2 = h.root().join("target-mail");
        kept.extend(old_mail_at(&t2));
        std::fs::create_dir_all(wss.join("2222222222222222")).unwrap();
        std::os::unix::fs::symlink(&t2, wss.join("2222222222222222").join("mail")).unwrap();
        let o = zygo_plain(&h, &["help"]);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        assert!(!exists(&control), "help did not sweep");
        for p in &kept {
            assert!(exists(p), "the sweep followed a link to {}", p.display());
        }
    }

    #[test] // M1: a member whose mail cannot be read is named; nothing is printed or moved
    fn read_of_one_member_names_it_when_its_mail_cannot_be_read() {
        use std::os::unix::fs::PermissionsExt;
        let h = Harness::no_tmux();
        let w = ws(&h);
        put(&h, &w, "bob", "s2", "b2", 2);
        let new = dir(&h).join(KEY2).join("new");
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o000)).unwrap();
        let o = run(&h, &["mail", "read", "--name", "bob"], &[]);
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(o.status.code(), Some(1), "{}", err(&o));
        assert_eq!(out(&o), "");
        let e = err(&o);
        assert!(e.ends_with("; mail of kbbbbbbbb (bob)\n") && e.lines().count() == 1, "{e}");
        assert_eq!(store::unread(&dir(&h), KEY2).unwrap(), 1);
    }

    #[test] // FX-36 (M§8, M§6): `read` takes one member, as `watch` does; `all` and a shared name are refused
    fn read_refuses_a_name_that_is_not_one_member() {
        let h = Harness::no_tmux();
        let w = ws(&h);
        put(&h, &w, "elena", "s1", "b1", 1);
        put(&h, &w, "bob", "s2", "b2", 2);
        let o = run(&h, &["mail", "read", "--name", "all"], &[]);
        assert_eq!(o.status.code(), Some(2), "{}", err(&o));
        assert_eq!(err(&o), "zygo mail read: all is not one member\n");
        assert_eq!(out(&o), "");
        assert_eq!((store::unread(&dir(&h), KEY).unwrap(), store::unread(&dir(&h), KEY2).unwrap()), (1, 1));

        let h = Harness::no_tmux();
        // Hand starts can give one name to two panes; the record holds nothing more than the name.
        let w = h.seed(WS_ID, &mut |w| {
            for k in [KEY, KEY2] {
                w.members
                    .insert(k.to_string(), MemberRecord { name: Some("twin".into()), ..MemberRecord::new("claude-code".parse::<Agent>().unwrap()) });
            }
        });
        put(&h, &w, KEY, "s1", "b1", 1);
        put(&h, &w, KEY2, "s2", "b2", 2);
        let o = run(&h, &["mail", "read", "--name", "twin"], &[]);
        assert_eq!(o.status.code(), Some(2), "{}", err(&o));
        assert_eq!(err(&o), "zygo mail read: twin is not one member\n");
        assert_eq!(out(&o), "");
        assert_eq!((store::unread(&dir(&h), KEY).unwrap(), store::unread(&dir(&h), KEY2).unwrap()), (1, 1));
    }

    /// The workspace `WS_ID` where `KEY` and `KEY2` both hold the name `twin` (hand starts can do this), one message
    /// to each by key; returns the two ids, `KEY`'s first.
    fn twins(h: &Harness) -> (String, String) {
        let w = h.seed(WS_ID, &mut |w| {
            for k in [KEY, KEY2] {
                w.members
                    .insert(k.to_string(), MemberRecord { name: Some("twin".into()), ..MemberRecord::new("claude-code".parse::<Agent>().unwrap()) });
            }
        });
        (put(h, &w, KEY, "s1", "b1", 1), put(h, &w, KEY2, "s2", "b2", 2))
    }

    #[test] // FX-36 review 3: a pane key names one member even when its name is shared
    fn read_by_pane_key_reads_only_that_twin() {
        let h = Harness::no_tmux();
        let (id1, _) = twins(&h);
        let o = run(&h, &["mail", "read", "--name", KEY], &[]);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        let text = out(&o);
        assert!(text.starts_with(&format!("{id1} cli ")) && text.ends_with(" s1\n  b1\n"), "{text}");
        assert_eq!((store::unread(&dir(&h), KEY).unwrap(), store::unread(&dir(&h), KEY2).unwrap()), (0, 1));
    }

    #[test] // FX-36 review 3: M§6 `cli` and `zygo` have no inbox; they are no member
    fn read_of_cli_or_zygo_is_an_unknown_target() {
        let h = Harness::no_tmux();
        let w = ws(&h);
        put(&h, &w, "elena", "s1", "b1", 1);
        for n in ["cli", "zygo"] {
            let o = run(&h, &["mail", "read", "--name", n], &[]);
            assert_eq!(o.status.code(), Some(1), "{n}: {}", err(&o));
            assert_eq!(err(&o), "zygo: unknown target; known names: bob, elena\n", "{n}");
            assert_eq!(out(&o), "", "{n}");
        }
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 1);
    }

    #[test] // FX-36 review 3: S§7.2 `all@<own host>` is no member address
    fn read_of_all_at_the_own_host_is_not_local() {
        let h = Harness::no_tmux();
        config(&h, "[mail]\nhost = \"a\"\n[mail.workspace.app]\nsync = \"zygo/mail\"\n");
        let w = ws(&h);
        put(&h, &w, "elena", "s1", "b1", 1);
        // The own host is in force: `elena@a` reads `elena`; `all@a` is refused.
        let o = run(&h, &["mail", "read", "--name", "all@a"], &[]);
        assert_eq!(o.status.code(), Some(1), "{}", err(&o));
        assert_eq!(err(&o), "zygo: all@a is not a local address; zygo mail read, ls and watch take a member of this machine\n");
        assert_eq!(out(&o), "");
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 1);
        let o = run(&h, &["mail", "read", "--name", "elena@a"], &[]);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 0);
    }

    #[test] // FX-36 review 3: `all` with no members resolves to no target
    fn read_refuses_all_in_a_workspace_with_no_members() {
        let h = Harness::no_tmux();
        h.seed(WS_ID, &mut |_| {});
        let o = run(&h, &["mail", "read", "--name", "all"], &[]);
        assert_eq!(o.status.code(), Some(2), "{}", err(&o));
        assert_eq!(err(&o), "zygo mail read: all is not one member\n");
        assert_eq!(out(&o), "");
    }

    #[test] // FX-36 review 2: `--max 0` reads nothing: no store read, no `cur/`
    fn read_max_0_reads_nothing() {
        let h = Harness::no_tmux();
        let w = ws(&h);
        put(&h, &w, "elena", "s1", "b1", 1);
        // A send makes `cur/`; a read makes a missing `cur/` before it moves a file (store.rs), so with `cur/` removed
        // its absence after the read shows that no store read ran.
        let cur = dir(&h).join(KEY).join("cur");
        std::fs::remove_dir(&cur).unwrap();
        let o = run(&h, &["mail", "read", "--name", "elena", "--max", "0"], &[]);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        assert_eq!((out(&o), err(&o)), ("no new messages\n".to_string(), String::new()));
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 1);
        assert!(!exists(&cur), "--max 0 made cur/");
    }

    #[test] // FX-36 review 1: M§8 `ls <n>` lists the subjects of one member; `all` and a shared name are refused
    fn ls_refuses_a_name_that_is_not_one_member() {
        let h = Harness::no_tmux();
        let w = ws(&h);
        put(&h, &w, "elena", "s1", "b1", 1);
        put(&h, &w, "bob", "s2", "b2", 2);
        let o = run(&h, &["mail", "ls", "all"], &[]);
        assert_eq!(o.status.code(), Some(2), "{}", err(&o));
        assert_eq!((out(&o), err(&o)), (String::new(), "zygo mail ls: all is not one member\n".to_string()));
        let h = Harness::no_tmux();
        let (id1, _) = twins(&h);
        let o = run(&h, &["mail", "ls", "twin"], &[]);
        assert_eq!(o.status.code(), Some(2), "{}", err(&o));
        assert_eq!((out(&o), err(&o)), (String::new(), "zygo mail ls: twin is not one member\n".to_string()));
        let o = run(&h, &["mail", "ls", KEY], &[]);
        assert_eq!((o.status.code(), out(&o)), (Some(0), format!("{id1} cli s1\n")), "{}", err(&o));
        let o = run(&h, &["mail", "ls"], &[]);
        assert_eq!((o.status.code(), out(&o)), (Some(0), "kaaaaaaaa twin 1\nkbbbbbbbb twin 1\n".to_string()), "{}", err(&o));
        assert_eq!((store::unread(&dir(&h), KEY).unwrap(), store::unread(&dir(&h), KEY2).unwrap()), (1, 1));
    }

    #[test] // FX-36 review 1: `/zygo:mail ls <n>` takes one member as `zygo mail ls <n>` does
    fn slash_ls_refuses_a_name_that_is_not_one_member() {
        let h = Harness::no_tmux();
        let (id1, _) = twins(&h);
        unsafe { std::env::set_var("ZYGO_WORKSPACE", WS_ID) };
        let ctx = zygo::cmd::verbs::VerbCtx { slash: true, save: false, session_dir: None, paths: h.paths.clone() };
        for n in ["all", "twin"] {
            let e = zygo::cmd::mail::verb(&ctx, &["ls".to_string(), n.to_string()]).unwrap_err();
            assert!(e.downcast_ref::<zygo::cmd::UsageError>().is_some(), "{n}: {e}");
            assert_eq!(e.to_string(), format!("zygo mail ls: {n} is not one member"));
        }
        assert_eq!(slash(&h, &["ls", KEY]), format!("{id1} cli s1"));
        assert_eq!(slash(&h, &["ls"]), "kaaaaaaaa twin 1\nkbbbbbbbb twin 1");
    }

    #[test] // L1: a refused send names the target key and member name
    fn refused_send_names_the_member() {
        let h = Harness::no_tmux();
        let w = ws(&h);
        put(&h, &w, "elena", "s1", "b1", 1);
        config(&h, "[mail]\nmax_unread = 1\n");
        let o = run(&h, &["mail", "send", "elena", "--subject", "s"], &[]);
        assert_eq!(o.status.code(), Some(1), "{}", err(&o));
        assert_eq!(err(&o), "zygo: elena has 1 unread messages; to kaaaaaaaa (elena)\n");
    }

    /// The `/zygo:mail` reply through `cmd::mail::verb`.
    fn slash(h: &Harness, args: &[&str]) -> String {
        // Every caller sets the same value; the other tests run zygo with a cleared environment.
        unsafe { std::env::set_var("ZYGO_WORKSPACE", WS_ID) };
        let ctx = zygo::cmd::verbs::VerbCtx { slash: true, save: false, session_dir: None, paths: h.paths.clone() };
        let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        zygo::cmd::mail::verb(&ctx, &a).unwrap()
    }

    #[test] // M§8: `/zygo:mail ls` and `/zygo:mail ls <name>` reply as `zygo mail ls`
    fn slash_ls_replies_with_counts_and_subjects() {
        let h = Harness::no_tmux();
        let w = ws(&h);
        let id1 = put(&h, &w, "elena", "s1", "b1", 1);
        assert_eq!(slash(&h, &[]), "kaaaaaaaa elena 1\nkbbbbbbbb bob 0");
        assert_eq!(slash(&h, &["ls"]), "kaaaaaaaa elena 1\nkbbbbbbbb bob 0");
        assert_eq!(slash(&h, &["ls", "elena"]), format!("{id1} cli s1"));
        assert_eq!(slash(&h, &["ls", "bob"]), "no new messages");
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 1);
    }

    #[test] // Open 2
    fn sweep_skips_a_keep_that_does_not_parse() {
        let h = Harness::no_tmux();
        let old = file_at(&h, "cur", "01J0000000000000000000000A.json");
        set_mtime(&old, SystemTime::now() - 400 * DAY);
        config(&h, "[mail]\nkeep = \"soon\"\n");
        let o = zygo_plain(&h, &["help"]);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        assert!(exists(&old));
    }
    #[test] // M§8; esc
    fn watch_prints_one_line_per_new_message_and_keeps_them_in_new() {
        let h = Harness::no_tmux();
        let w = ws(&h);
        let id1 = put(&h, &w, "elena", "s1", "b1", 1);
        let id2 = put(&h, &w, "elena", "a\u{1b}b", "b2", 2);
        let o = run(&h, &["mail", "watch", "elena", "--timeout", "1500s"], &[]);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        assert_eq!(out(&o), format!("{id1} cli s1\n{id2} cli a\\u{{1b}}b\n"));
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 2);
    }

    #[test] // M§8 exit 1; M§13 #7 timeout part (the send part is `m13_7` of workspace_mail)
    fn watch_exits_1_at_the_timeout_with_no_line() {
        let h = Harness::no_tmux();
        let _w = ws(&h);
        let o = run(&h, &["mail", "watch", "elena", "--timeout", "1s"], &[]);
        assert_eq!((o.status.code(), out(&o), err(&o)), (Some(1), String::new(), String::new()));
    }

    #[test] // `--timeout` takes the `parse_duration` forms; no wait (A4)
    fn watch_cli_takes_duration_forms_a_name_or_this_pane() {
        let h = Harness::no_tmux();
        let w = ws(&h);
        for t in ["0s", "0m", "0h", "0d"] {
            let o = run(&h, &["mail", "watch", "elena", "--timeout", t], &[]);
            assert_eq!(o.status.code(), Some(1), "{t}: {}", err(&o));
            assert_eq!(out(&o), "", "{t}");
        }
        let id = put(&h, &w, "bob", "s", "b", 1);
        let o = run(&h, &["mail", "watch", "bob", "--timeout", "0s"], &[]);
        assert_eq!((o.status.code(), out(&o)), (Some(0), format!("{id} cli s\n")), "{}", err(&o));
        let o = run(&h, &["mail", "watch", KEY2, "--timeout", "0s"], &[]);
        assert_eq!((o.status.code(), out(&o)), (Some(0), format!("{id} cli s\n")), "{}", err(&o));
        let o = run(&h, &["mail", "watch", "--timeout", "0s"], &[("ZYGO_PANE", OsStr::new(KEY2))]);
        assert_eq!((o.status.code(), out(&o)), (Some(0), format!("{id} cli s\n")), "{}", err(&o));
        assert_eq!(store::unread(&dir(&h), KEY2).unwrap(), 1);
    }

    #[test] // A1, A2, A3
    fn watch_cli_refuses_a_bad_timeout_no_member_and_an_unknown_name() {
        let h = Harness::no_tmux();
        let _w = ws(&h);
        let o = run(&h, &["mail", "watch", "elena", "--timeout", "soon"], &[]);
        assert_eq!(o.status.code(), Some(2));
        assert_eq!(err(&o), "zygo: bad --timeout value soon: use <n>s, <n>m, <n>h or <n>d\n");
        let o = run(&h, &["mail", "watch", "--timeout", "0s"], &[]);
        assert_eq!(o.status.code(), Some(2));
        assert_eq!(err(&o), "zygo mail watch: no member for this pane; pass a name\n");
        let o = run(&h, &["mail", "watch", "nobody", "--timeout", "0s"], &[]);
        assert_eq!(o.status.code(), Some(1));
        assert_eq!(err(&o), "zygo: unknown target; known names: bob, elena\n");
        let o = run(&h, &["mail", "watch", "all", "--timeout", "0s"], &[]);
        assert_eq!(o.status.code(), Some(2));
        assert_eq!(err(&o), "zygo mail watch: all is not one member\n");
        assert_eq!(out(&o), "");
    }

    #[test] // A5
    fn watch_read_error_exits_1_with_one_stderr_line() {
        use std::os::unix::fs::PermissionsExt;
        let h = Harness::no_tmux();
        let w = ws(&h);
        put(&h, &w, "elena", "s1", "b1", 1);
        let new = dir(&h).join(KEY).join("new");
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o000)).unwrap();
        let o = run(&h, &["mail", "watch", "elena", "--timeout", "0s"], &[]);
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(o.status.code(), Some(1));
        assert_eq!(out(&o), "");
        assert!(err(&o).starts_with("zygo: mail: ") && err(&o).ends_with('\n') && err(&o).lines().count() == 1, "{}", err(&o));
    }
    #[test] // R1: M§8 "until a file lands in new/": a file that does not parse ends the watch with no line
    fn watch_exits_0_with_no_line_on_a_malformed_file_alone() {
        let h = Harness::no_tmux();
        let _w = ws(&h);
        let bad = file_at(&h, "new", "01J0000000000000000000000A.json");
        std::fs::write(&bad, "not json").unwrap();
        // A watch that skipped the file would wait out its timeout and exit 1.
        let o = run(&h, &["mail", "watch", "elena", "--timeout", "1500s"], &[]);
        assert_eq!((o.status.code(), out(&o)), (Some(0), String::new()), "{}", err(&o));
        assert!(exists(&bad));
    }

    #[test] // R1: only the parsed message is printed
    fn watch_prints_only_the_valid_line_next_to_a_malformed_file() {
        let h = Harness::no_tmux();
        let w = ws(&h);
        let id = put(&h, &w, "elena", "s1", "b1", 1);
        std::fs::write(file_at(&h, "new", "01J0000000000000000000000A.json"), "not json").unwrap();
        let o = run(&h, &["mail", "watch", "elena", "--timeout", "1500s"], &[]);
        assert_eq!((o.status.code(), out(&o)), (Some(0), format!("{id} cli s1\n")), "{}", err(&o));
        assert_eq!(store::unread(&dir(&h), KEY).unwrap(), 2);
    }

    #[test] // R6 (A2): two hand-started members share one name
    fn watch_cli_refuses_a_name_of_two_members() {
        let h = Harness::no_tmux();
        // Hand starts can give one name to two panes; the record holds nothing more than the name.
        h.seed(WS_ID, &mut |w| {
            for k in [KEY, KEY2] {
                w.members
                    .insert(k.to_string(), MemberRecord { name: Some("twin".into()), ..MemberRecord::new("claude-code".parse::<Agent>().unwrap()) });
            }
        });
        let o = run(&h, &["mail", "watch", "twin", "--timeout", "0s"], &[]);
        assert_eq!(o.status.code(), Some(2));
        assert_eq!(err(&o), "zygo mail watch: twin is not one member\n");
        assert_eq!(out(&o), "");
    }

    #[test] // R6 (A2): `all` with no members resolves to no target
    fn watch_cli_refuses_all_in_a_workspace_with_no_members() {
        let h = Harness::no_tmux();
        h.seed(WS_ID, &mut |_| {});
        let o = run(&h, &["mail", "watch", "all", "--timeout", "0s"], &[]);
        assert_eq!(o.status.code(), Some(2));
        assert_eq!(err(&o), "zygo mail watch: all is not one member\n");
        assert_eq!(out(&o), "");
    }
}

#[cfg(windows)]
#[test]
fn op5_every_mail_verb() {
    let home = tempfile::tempdir().unwrap();
    for args in [&["mail"][..], &["mail", "ls"][..], &["mail", "read"][..], &["mail", "send", "x", "-"][..], &["mail", "watch"][..]] {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_zygo"));
        common::scratch_home(&mut c, home.path());
        let o = c.args(args).stdin(std::process::Stdio::null()).output().unwrap();
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&o.stderr), "workspaces need tmux; run zygo in WSL\n", "{args:?}");
    }
}
