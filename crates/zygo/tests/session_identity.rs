#[cfg(unix)]
mod common;

use zygo_core::Agent;
use zygo_workspace::mail::names::resolve;
use zygo_workspace::state::{MemberRecord, Workspace};

fn member(name: &str, derived: bool) -> MemberRecord {
    let mut member = MemberRecord::new(Agent::DEFAULT);
    member.name = Some(name.to_string());
    member.name_derived = derived;
    member
}

#[test]
fn names_and_routes() {
    assert_eq!(zygo_core::agent_name::display("zygo", "zygo-nougat", true), "Nougat");
    assert_eq!(zygo_core::agent_name::display("zygo", "zygo-nougat", false), "zygo-nougat");
    assert!(!zygo_core::agent_name::matches("zygo", "zygo-nougat", false, "Nougat"));
    let long = "a-very-long-workspace-name-that-exceeds-the-limit";
    let generated = zygo_workspace::enlist::name_candidates(long, "workspace")[0].clone();
    let short = zygo_core::agent_name::display(long, &generated, true);
    assert_ne!(short, generated);
    assert!(zygo_core::agent_name::matches(long, &generated, true, &short));
    let mut ws = Workspace::new("workspace");
    ws.name = "zygo".into();
    ws.members.insert("%1".into(), member("zygo-nougat", true));
    assert_eq!(resolve(&ws, "zygo-nougat", None).unwrap()[0].key, "%1");
    assert_eq!(resolve(&ws, "nougat", None).unwrap()[0].key, "%1");
    assert_eq!(resolve(&ws, "Nougat", None).unwrap()[0].key, "%1");
    ws.members.insert("%2".into(), member("nougat", false));
    assert_eq!(resolve(&ws, "nougat", None).unwrap()[0].key, "%2");
    ws.members.insert("%3".into(), member("zygo-nougat", true));
    assert!(resolve(&ws, "Nougat", None).is_err());
    let mut other = Workspace::new("other");
    other.name = "elsewhere".into();
    other.members.insert("kaaaaaaaa".into(), member("zygo-nougat", false));
    assert!(resolve(&other, "Nougat", None).is_err());
    assert!(resolve(&other, "zygo-nougat", None).is_ok());
    assert!(resolve(&other, "../nougat", None).is_err());
    #[cfg(unix)]
    {
        std::thread::scope(|scope| {
            scope.spawn(|| cli_delivery(&common::workspace::Harness::no_tmux()));
            scope.spawn(|| controlled_launch(&common::workspace::Harness::no_tmux()));
            scope.spawn(controlled_other_clients);
            scope.spawn(loadout_launch);
            scope.spawn(automatic_tmux_launch);
        });
    }
}

#[cfg(unix)]
#[test]
fn unread_only_on_same_resume() {
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime};
    use zygo_core::session_dir::SessionDir;
    use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
    use zygo_workspace::mail::{self, store as messages, Delivery, Message, MAIL_LOCK_WAIT};

    const KEY: &str = "kaaaaaaaa";
    const WORKSPACE: &str = "1111111111111111";
    const OTHER: &str = "2222222222222222";
    const ID: &str = "original-conversation";
    const OLD: &str = "originallaunch";
    let h = ResumeHome::new();
    let store = h.store(WORKSPACE);
    let mail_dir = store.dir().join("mail");
    let record = |launch: &str, native: Option<&str>| {
        let mut m = member("repo-nougat", true);
        m.zygo_session = Some(launch.into());
        m.agent_session = native.map(str::to_owned);
        m.direct = true;
        m.state = zygo_workspace::state::MemberState::Running;
        m
    };
    h.seed(WORKSPACE, &mut |ws| {
        ws.members.insert(KEY.into(), record(OLD, Some(ID)));
    });
    let ws = store.read().unwrap().unwrap();
    assert!(mail::active(&ws, KEY, OLD));
    assert!(!mail::active(&ws, KEY, "stalelaunch"));
    assert_eq!(mail::recipient(&ws, KEY), Some((Agent::DEFAULT, ID.into())));
    assert_eq!(mail::recipient(&ws, "../invalid"), None);
    assert!(mail::retire(&store, "../invalid", OLD).is_err());

    let first = Message::new("cli", "repo-nougat", "first", "read", SystemTime::now()).unwrap();
    let second = Message::new("cli", "repo-nougat", "second", "unread", SystemTime::now()).unwrap();
    {
        let delivery = Delivery::begin(&store, MAIL_LOCK_WAIT).unwrap();
        delivery.deliver(KEY, "repo-nougat", &first, 500).unwrap();
        delivery.deliver(KEY, "repo-nougat", &second, 500).unwrap();
    }
    let read = messages::read(&mail_dir, KEY, 1).unwrap();
    assert_eq!(read.len(), 1);
    let remaining = messages::list(&mail_dir, KEY).unwrap();
    assert_eq!(remaining.len(), 1);
    let unread = remaining[0].id.clone();
    assert_ne!(read[0].id, unread);

    // A detach has no retirement callback: the same active delivery still sees the inbox.
    let delivery = Delivery::begin(&store, MAIL_LOCK_WAIT).unwrap();
    assert!(mail::active(delivery.workspace(), KEY, OLD));
    assert_eq!(messages::list(&mail_dir, KEY).unwrap().len(), 1);

    // Keep the delivery lock while exit starts. The accepted send belongs to OLD.
    let race = Message::new("cli", "repo-nougat", "during", "accepted", SystemTime::now()).unwrap();
    let (started_tx, started_rx) = mpsc::channel();
    let other = h.store(WORKSPACE);
    let exit = std::thread::spawn(move || {
        started_tx.send(()).unwrap();
        mail::retire(&other, KEY, OLD)
    });
    started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    delivery.deliver(KEY, "repo-nougat", &race, 500).unwrap();
    drop(delivery);
    exit.join().unwrap().unwrap();
    let stopped = store.read().unwrap().unwrap();
    assert!(!mail::active(&stopped, KEY, OLD));
    assert!(resolve(&stopped, "repo-nougat", None).is_err());
    let after_exit = Delivery::begin(&store, MAIL_LOCK_WAIT).unwrap();
    assert!(after_exit.deliver(KEY, "repo-nougat", &first, 500).is_err());
    drop(after_exit);

    // Remove the old member, reuse its key and name, and reject a stale exit.
    store
        .update(MAIL_LOCK_WAIT, &mut |ws| {
            ws.members.remove(KEY);
            ws.members.insert(KEY.into(), record("replacementlaunch", Some("replacement-conversation")));
            Ok(())
        })
        .unwrap();
    assert!(messages::list(&mail_dir, KEY).unwrap().is_empty());
    mail::retire(&store, KEY, OLD).unwrap();
    let replacement = store.read().unwrap().unwrap();
    assert!(mail::active(&replacement, KEY, "replacementlaunch"));
    assert!(messages::list(&mail_dir, KEY).unwrap().is_empty());
    let _ = mail::restore(&store, KEY, "replacementlaunch", Agent::DEFAULT, ID);
    assert!(messages::list(&mail_dir, KEY).unwrap().is_empty());

    // The pending selection has no confirmed native identity and must start empty.
    store
        .update(MAIL_LOCK_WAIT, &mut |ws| {
            ws.members.remove(KEY);
            ws.members.insert(KEY.into(), record("resumelaunch", None));
            Ok(())
        })
        .unwrap();
    assert_eq!(mail::recipient(&store.read().unwrap().unwrap(), KEY), None);
    assert!(messages::list(&mail_dir, KEY).unwrap().is_empty());
    let other_kind: Agent = "opencode".parse().unwrap();
    let _ = mail::restore(&store, KEY, "resumelaunch", other_kind, ID);
    assert!(messages::list(&mail_dir, KEY).unwrap().is_empty());
    h.seed(OTHER, &mut |ws| {
        ws.members.insert(KEY.into(), record("otherlaunch", Some(ID)));
    });
    let other_store = h.store(OTHER);
    let _ = mail::restore(&other_store, KEY, "otherlaunch", Agent::DEFAULT, ID);
    assert!(messages::list(&other_store.dir().join("mail"), KEY).unwrap().is_empty());
    let dir = SessionDir::new(h.root().join("late-session"));
    dir.create().unwrap();
    let mut view = SessionView::default();
    view.session = "resumelaunch".into();
    view.workspace = Some(ViewWorkspace {
        member: Member { ws_id: WORKSPACE.into(), pane: KEY.into(), direct: true, ..Member::default() },
        ..ViewWorkspace::default()
    });
    view.save(&dir).unwrap();
    std::fs::write(dir.identity_selection_json(), br#"{"pending":true,"explicit":"renamed","fork":true}"#).unwrap();
    assert!(zygo_workspace::selection::bind_identity(&dir, &h.paths, ID).is_err());
    assert!(messages::list(&mail_dir, KEY).unwrap().is_empty());
    assert!(dir.identity_selection_json().exists());
    std::fs::write(dir.identity_selection_json(), br#"{"pending":true,"explicit":"renamed","fork":false}"#).unwrap();
    assert!(zygo_workspace::selection::bind_identity(&dir, &h.paths, ID).unwrap());
    let restored = messages::list(&mail_dir, KEY).unwrap();
    let ids: std::collections::BTreeSet<_> = restored.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, [unread.as_str(), race.id.as_str()].into_iter().collect());
    assert!(!ids.contains(read[0].id.as_str()));
    mail::restore(&store, KEY, "resumelaunch", Agent::DEFAULT, ID).unwrap();
    assert_eq!(messages::list(&mail_dir, KEY).unwrap().len(), 2);
    unread_move_retry();
}

#[cfg(unix)]
fn unread_move_retry() {
    use std::collections::BTreeSet;
    use std::time::SystemTime;
    use zygo_workspace::mail::{self, store as messages, Delivery, Message, MAIL_LOCK_WAIT};
    use zygo_workspace::up::testing::hook;

    const KEY: &str = "kbbbbbbbb";
    const PARTIAL: &str = "3333333333333333";
    const NATIVE: &str = "pane-conversation";
    let h = ResumeHome::new();
    let store = h.store(PARTIAL);
    let mail_dir = store.dir().join("mail");
    let record = |owner: &str| {
        let mut m = member("repo-pane", false);
        m.zygo_session = Some(owner.into());
        m.agent_session = Some(NATIVE.into());
        m.direct = false;
        m.state = zygo_workspace::state::MemberState::Running;
        m
    };
    h.seed(PARTIAL, &mut |ws| {
        ws.members.insert(KEY.into(), record("panelaunch"));
    });
    let first = Message::new("cli", "repo-pane", "one", "one", SystemTime::now()).unwrap();
    let second = Message::new("cli", "repo-pane", "two", "two", SystemTime::now()).unwrap();
    let expected: BTreeSet<_> = [first.id.clone(), second.id.clone()].into_iter().collect();
    let delivery = Delivery::begin(&store, MAIL_LOCK_WAIT).unwrap();
    delivery.deliver(KEY, "repo-pane", &first, 500).unwrap();
    delivery.deliver(KEY, "repo-pane", &second, 500).unwrap();
    drop(delivery);

    hook(store.dir(), "mail_retire_after_move", Some(Box::new(|| Err("injected move failure".into()))));
    let failed = mail::retire(&store, KEY, "panelaunch");
    hook(store.dir(), "mail_retire_after_move", None);
    assert!(failed.is_err());
    assert!(store.read().unwrap().unwrap().members.contains_key(KEY));
    assert_eq!(messages::list(&mail_dir, KEY).unwrap().len(), 1);
    mail::retire(&store, KEY, "panelaunch").unwrap();
    assert!(messages::list(&mail_dir, KEY).unwrap().is_empty());
    assert!(!mail::active(&store.read().unwrap().unwrap(), KEY, "panelaunch"));

    store
        .update(MAIL_LOCK_WAIT, &mut |ws| {
            ws.members.insert(KEY.into(), record("paneresume"));
            Ok(())
        })
        .unwrap();
    hook(store.dir(), "mail_restore_after_move", Some(Box::new(|| Err("injected move failure".into()))));
    let failed = mail::restore(&store, KEY, "paneresume", Agent::DEFAULT, NATIVE);
    hook(store.dir(), "mail_restore_after_move", None);
    assert!(failed.is_err());
    assert_eq!(messages::list(&mail_dir, KEY).unwrap().len(), 1);
    mail::restore(&store, KEY, "paneresume", Agent::DEFAULT, NATIVE).unwrap();
    let restored: BTreeSet<_> = messages::list(&mail_dir, KEY).unwrap().into_iter().map(|m| m.id).collect();
    assert_eq!(restored, expected);
    assert_eq!(messages::read(&mail_dir, KEY, 10).unwrap().len(), 2);
    assert!(messages::list(&mail_dir, KEY).unwrap().is_empty());
}

#[test]
fn resume_before_first_text() {
    let agy: Agent = "agy".parse().unwrap();
    let args = ["--conversation", "old", "--continue"].map(str::to_owned);
    assert_eq!(zygo_workspace::selection::effective(agy, &args), (true, None, false));
    let args = ["--continue", "--conversation=new"].map(str::to_owned);
    assert_eq!(zygo_workspace::selection::effective(agy, &args), (true, Some("new".into()), false));
    let args = ["--conversation", "old", "--", "--resume", "new"].map(str::to_owned);
    assert_eq!(zygo_workspace::selection::effective(agy, &args), (true, Some("old".into()), false));
    use zygo_workspace::selection::{commit, effective, saved};
    use zygo_workspace::state::Identity;
    let opencode: Agent = "opencode".parse().unwrap();
    let args = ["--continue", "--session", "new", "--fork"].map(str::to_owned);
    assert_eq!(effective(opencode, &args), (true, Some("new".into()), true));
    let args = ["--conversation", "--continue", "--", "--fork"].map(str::to_owned);
    assert_eq!(effective(agy, &args), (true, Some("--continue".into()), false));
    let mut ws = Workspace::new("workspace");
    ws.name = "repo".into();
    let identity = |kind, id: &str, name: &str| Identity {
        kind,
        agent_session: id.into(),
        name: name.into(),
        name_derived: true,
        key: "kaaaaaaaa".into(),
        last_used: 0,
    };
    ws.identities.push(identity(agy, "one", "repo-nougat"));
    ws.identities.push(identity(agy, "two", "repo-nougat"));
    ws.identities.push(identity(Agent::DEFAULT, "other", "repo-nougat"));
    assert_eq!(saved(&ws, agy, "Nougat").unwrap_err(), vec!["one", "two"]);
    assert_eq!(saved(&ws, Agent::DEFAULT, "Nougat").unwrap().unwrap().agent_session, "other");
    assert!(saved(&Workspace::new("elsewhere"), agy, "Nougat").unwrap().is_none());
    assert_eq!(saved(&ws, agy, "one").unwrap().unwrap().agent_session, "one");
    let mut m = MemberRecord::new(agy);
    m.name = Some("repo-fresh".into());
    m.name_derived = true;
    m.zygo_session = Some("new-launch".into());
    ws.members.insert("kaaaaaaaa".into(), m);
    assert!(commit(&mut ws, "kaaaaaaaa", "stale-launch", "one", None, false).is_none());
    assert!(commit(&mut ws, "kaaaaaaaa", "new-launch", "one", None, true).is_none());
    assert_eq!(commit(&mut ws, "kaaaaaaaa", "new-launch", "one", Some("override"), false).unwrap().expect("named selection").name, "override");
    assert_eq!(commit(&mut ws, "kaaaaaaaa", "new-launch", "forked", None, true).unwrap().expect("named selection").name, "override");
    #[cfg(unix)]
    std::thread::scope(|scope| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(9);
        scope.spawn(move || saved_resume_launch(deadline));
        for client in ["opencode", "agy"] {
            scope.spawn(move || delayed_resume_launch(client, deadline));
        }
    });
}

#[cfg(unix)]
struct ResumeHome {
    home: tempfile::TempDir,
    paths: zygo_core::paths::Paths,
}

#[cfg(unix)]
impl ResumeHome {
    fn new() -> Self {
        use std::os::unix::fs::symlink;
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        let paths = common::home_paths(root);
        std::fs::write(&paths.config_file, common::NO_MARKETPLACE).unwrap();
        std::fs::create_dir(root.join("bin")).unwrap();
        std::fs::create_dir(root.join("repo")).unwrap();
        let git = std::env::split_paths(&std::env::var_os("PATH").unwrap()).map(|dir| dir.join("git")).find(|path| path.is_file()).unwrap();
        symlink(git, root.join("bin/git")).unwrap();
        symlink("/usr/bin/env", root.join("bin/env")).unwrap();
        let state = paths.data_dir.join("state");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(root.join(".local/state")).unwrap();
        symlink(state, root.join(".local/state/zygo")).unwrap();
        Self { home, paths }
    }

    fn root(&self) -> &std::path::Path {
        self.home.path()
    }
    fn repo(&self) -> std::path::PathBuf {
        self.root().join("repo")
    }
    fn store(&self, id: &str) -> zygo_workspace::state::Store {
        zygo_workspace::state::Store::open(&self.paths, id)
    }
    fn seed(&self, id: &str, f: &mut dyn FnMut(&mut Workspace)) {
        self.store(id)
            .update(std::time::Duration::from_secs(5), &mut |w| {
                w.name = "repo".into();
                w.common_dir = self.repo().join(".git");
                w.main_root = self.repo();
                w.loadout = "solo".into();
                w.phase = zygo_workspace::state::Phase::Up;
                w.tmux_socket = Some(self.root().join("tmux/s"));
                f(w);
                w.tmux_session = format!("zygo-{}", w.name);
                Ok(())
            })
            .unwrap();
    }
    fn zygo(&self, args: &[&str], extra: &[(&str, &std::ffi::OsStr)]) -> std::process::Command {
        let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_zygo"));
        cmd.env_clear().args(args);
        common::scratch_home(&mut cmd, self.root());
        cmd.env("PATH", self.root().join("bin"))
            .env("ZYGO_NO_UPDATE_CHECK", "1")
            .env("GIT_CEILING_DIRECTORIES", self.root().parent().unwrap())
            .envs(extra.iter().copied())
            .stdin(std::process::Stdio::null());
        cmd
    }
    fn stub(&self, kind: Agent, name: &str) -> (std::path::PathBuf, Vec<(&'static str, std::ffi::OsString)>) {
        let exe = option_env!("CARGO_BIN_EXE_zygo-stub-agent").map(std::path::PathBuf::from).unwrap_or_else(|| {
            let exe = std::env::current_exe().unwrap();
            common::stub_agent_in(exe.parent().unwrap().parent().unwrap()).unwrap()
        });
        std::os::unix::fs::symlink(exe, self.root().join("bin/claude")).unwrap();
        let out = self.root().join("out").join(name);
        let env = vec![
            ("ZYGO_STUB_OUT", out.clone().into_os_string()),
            ("ZYGO_STUB_VERSION", zygo_config::builtin::min_agent_version(kind).to_string().into()),
        ];
        (out, env)
    }
}

#[cfg(unix)]
fn saved_resume_launch(deadline: std::time::Instant) {
    use std::ffi::{OsStr, OsString};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    use zygo_workspace::state::Identity;

    let h = ResumeHome::new();
    let repo = h.repo();
    let mut init = Command::new("git").args(["init", "-q"]).current_dir(&repo).spawn().unwrap();
    let started = Instant::now();
    loop {
        if let Some(status) = init.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        if Instant::now() >= deadline || started.elapsed() >= Duration::from_secs(2) {
            let _ = init.kill();
            let _ = init.wait();
            panic!("git init exceeded two seconds");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let ws_id = zygo_workspace::identity::workspace_id(&repo.join(".git").canonicalize().unwrap());
    let native = "11111111-1111-4111-8111-111111111111";
    h.seed(&ws_id, &mut |w| {
        w.identities.push(Identity {
            kind: Agent::DEFAULT,
            agent_session: native.into(),
            name: "repo-nougat".into(),
            name_derived: true,
            key: "kaaaaaaaa".into(),
            last_used: 0,
        });
    });
    let (out, mut env) = h.stub(Agent::DEFAULT, "resume-saved");
    let ctl = h.root().join("resume-control");
    std::fs::create_dir_all(&ctl).unwrap();
    std::fs::write(ctl.join("steps"), "").unwrap();
    env.push(("ZYGO_STUB_CONTROL", OsString::from(&ctl)));
    let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let stderr_path = h.root().join("resume-stderr");
    let stderr = std::fs::File::create(&stderr_path).unwrap();
    let diagnostic = || std::fs::read_to_string(&stderr_path).unwrap_or_default();
    let mut child = h
        .zygo(&["claude", "--no-tmux", "--", "--resume", "Nougat"], &extra)
        .current_dir(&repo)
        .stdout(Stdio::null())
        .stderr(Stdio::from(stderr))
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if std::fs::read_to_string(ctl.join("done")).unwrap_or_default().contains("start ") {
            break;
        }
        if let Some(status) = child.try_wait().unwrap() {
            panic!("controlled resume exited early: {status}: {}", diagnostic());
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("controlled resume callback timed out: {}", diagnostic());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let env: serde_json::Value = serde_json::from_slice(&std::fs::read(out.join("env.json")).unwrap()).unwrap();
    let session_dir = std::path::Path::new(env["ZYGO_SESSION_DIR"].as_str().unwrap());
    let session = session_dir.file_name().unwrap().to_str().unwrap();
    let view: serde_json::Value = serde_json::from_slice(&std::fs::read(session_dir.join("view.json")).unwrap()).unwrap();
    let ws = h.store(&ws_id).read().unwrap().unwrap();
    assert_eq!(view.pointer("/workspace/member/name").and_then(|v| v.as_str()), Some("repo-nougat"));
    assert!(ws.members.values().any(|m| m.zygo_session.as_deref() == Some(session)
        && m.agent_session.as_deref() == Some(native)
        && m.name.as_deref() == Some("repo-nougat")));
    std::fs::write(ctl.join("steps"), "exit 0\n").unwrap();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "controlled resume failed: {status}: {}", diagnostic());
            break;
        }
        if Instant::now() >= deadline || start.elapsed() >= Duration::from_secs(6) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("controlled resume timed out: {}", diagnostic());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let args: Vec<String> = serde_json::from_slice(&std::fs::read(out.join("argv.json")).unwrap()).unwrap();
    let selections: Vec<_> = args.windows(2).filter(|p| p[0] == "--resume").collect();
    assert_eq!(selections.len(), 1, "{args:?}");
    assert_eq!(selections[0][1], native);
    let hooks = std::fs::read_to_string(out.join("hooks.jsonl")).unwrap();
    let first = hooks
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|r| r["event"] == "SessionStart")
        .expect("first session callback");
    assert_eq!(first["input"]["session_id"], native);
    let text = first["out"].as_str().unwrap();
    assert!(text.contains("You are agent Nougat in workspace repo"), "{text}");
    let ws = h.store(&ws_id).read().unwrap().unwrap();
    assert!(ws.identities.iter().any(|i| i.kind == Agent::DEFAULT && i.agent_session == native && i.name == "repo-nougat"));
}

#[cfg(unix)]
fn delayed_resume_launch(client: &str, deadline: std::time::Instant) {
    use std::os::unix::fs::PermissionsExt;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    use zygo_workspace::state::Identity;

    let h = ResumeHome::new();
    let repo = h.repo();
    let mut init = Command::new("git").args(["init", "-q"]).current_dir(&repo).spawn().unwrap();
    loop {
        if let Some(status) = init.try_wait().unwrap() {
            assert!(status.success(), "{client}: git init failed");
            break;
        }
        if Instant::now() >= deadline {
            let _ = init.kill();
            let _ = init.wait();
            panic!("{client}: git init timed out");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let ws_id = zygo_workspace::identity::workspace_id(&repo.join(".git").canonicalize().unwrap());
    let kind: Agent = client.parse().unwrap();
    let native = if client == "agy" { "11111111-1111-4111-8111-111111111111" } else { "ses_identity" };
    h.seed(&ws_id, &mut |w| {
        w.identities.push(Identity {
            kind,
            agent_session: native.into(),
            name: "repo-nougat".into(),
            name_derived: true,
            key: "kaaaaaaaa".into(),
            last_used: 0,
        });
    });
    let out = h.root().join("delayed");
    std::fs::create_dir_all(&out).unwrap();
    let callback = if client == "opencode" {
        format!("printf '%s' '{{\"input\":{{\"sessionID\":\"{native}\"}}}}' | '{}' hook session-start --agent opencode", env!("CARGO_BIN_EXE_zygo"))
    } else {
        format!("cmd=$(/usr/bin/python3 -c 'import json,os; print(json.load(open(os.environ[\"ZYGO_SESSION_DIR\"]+\"/agy/.agents/plugins/zygo/hooks.json\"))[\"zygo\"][\"SessionStart\"][0][\"command\"])')\nprintf '%s' '{{\"conversationId\":\"{native}\",\"rootConversationId\":\"{native}\"}}' | /bin/sh -c \"$cmd\"")
    };
    let status = if client == "agy" {
        format!("printf '%s' '{{\"session_id\":\"{native}\",\"conversation_id\":\"{native}\"}}' | '{}' hook statusline", env!("CARGO_BIN_EXE_zygo"))
    } else {
        ":".to_string()
    };
    let script = format!(
        r##"#!/bin/sh
set -e
if [ "$1" = --version ]; then printf '%s\n' '{}'; exit 0; fi
printf '%s\n' "$@" > "$IDENTITY_OUT/args"
printf '%s' "$ZYGO_SESSION_DIR" > "$IDENTITY_OUT/session-dir"
/bin/cp "$ZYGO_SESSION_DIR/view.json" "$IDENTITY_OUT/before-view"
{} > "$IDENTITY_OUT/before-status"
/bin/cp "$ZYGO_SESSION_DIR/view.json" "$IDENTITY_OUT/status-view"
{} > "$IDENTITY_OUT/context"
/bin/cp "$ZYGO_SESSION_DIR/view.json" "$IDENTITY_OUT/after-view"
{} > "$IDENTITY_OUT/after-status"
/bin/cp "$IDENTITY_STATE" "$IDENTITY_OUT/state"
"##,
        if client == "agy" { "1.6.2" } else { "2.4.3" },
        status,
        callback,
        status
    );
    let bin = h.root().join("bin").join(client);
    std::fs::write(&bin, script).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let state = h.store(&ws_id).dir().join("workspace.json");
    let stderr_path = out.join("stderr");
    let stderr = std::fs::File::create(&stderr_path).unwrap();
    let mut child = h
        .zygo(&[client, "--no-tmux", "--", "--continue"], &[("IDENTITY_OUT", out.as_os_str()), ("IDENTITY_STATE", state.as_os_str())])
        .current_dir(&repo)
        .stdout(Stdio::null())
        .stderr(Stdio::from(stderr))
        .spawn()
        .unwrap();
    let diagnostic = || std::fs::read_to_string(&stderr_path).unwrap_or_default();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "{client}: {status}: {}", diagnostic());
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{client}: launch timed out: {}", diagnostic());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap_or_else(|e| panic!("{client}: {name}: {e}: {}", diagnostic()));
    let args = read("args");
    assert!(args.lines().any(|arg| arg == "--continue" || arg == "-c"), "{client}: {args}: {}", diagnostic());
    let before: serde_json::Value = serde_json::from_str(&read("before-view")).unwrap();
    assert!(before.pointer("/workspace/member/name").is_none_or(|name| name.is_null()), "{client}: {before}: {}", diagnostic());
    let before_status = read("before-status");
    if client == "agy" {
        assert!(before_status.is_empty(), "{client}: pending status: {before_status}: {}", diagnostic());
    }
    if client == "agy" {
        let status_view: serde_json::Value = serde_json::from_str(&read("status-view")).unwrap();
        assert!(status_view.pointer("/workspace/member/name").is_none_or(|v| v.is_null()), "{client}: {status_view}: {}", diagnostic());
    }
    let context = read("context");
    assert!(context.contains("You are agent Nougat in workspace repo"), "{client}: {context}: {}", diagnostic());
    let after: serde_json::Value = serde_json::from_str(&read("after-view")).unwrap();
    assert_eq!(after.pointer("/workspace/member/name").and_then(|v| v.as_str()), Some("repo-nougat"), "{client}: {after}: {}", diagnostic());
    // The name segment is supplied by zygo-mail; NO_MARKETPLACE has no such plugin.
    // Capture the status without assuming that the name segment exists.
    let after_status = read("after-status");
    if client == "agy" {
        assert!(!after_status.trim().is_empty(), "{client}: empty status: {}", diagnostic());
    }
    let session_dir = read("session-dir");
    let session = std::path::Path::new(&session_dir).file_name().unwrap().to_str().unwrap();
    assert_ne!(session, native);
    let saved: Workspace = serde_json::from_str(&read("state")).unwrap();
    assert!(
        saved.members.values().any(|m| m.zygo_session.as_deref() == Some(session)
            && m.agent_session.as_deref() == Some(native)
            && m.name.as_deref() == Some("repo-nougat")),
        "{client}: {saved:?}: {}",
        diagnostic()
    );
    assert!(
        saved.identities.iter().any(|i| i.kind == kind && i.agent_session == native && i.name == "repo-nougat"),
        "{client}: {saved:?}: {}",
        diagnostic()
    );
}

#[cfg(unix)]
fn controlled_launch(h: &common::workspace::Harness) {
    use std::ffi::{OsStr, OsString};
    use std::process::Command;
    std::fs::write(&h.paths.config_file, common::workspace::NO_MARKETPLACE).unwrap();
    let repo = h.repo();
    let init = Command::new("git").args(["init", "-q"]).current_dir(&repo).output().unwrap();
    assert!(init.status.success());
    for (case, args) in [("generated", vec!["claude", "--no-tmux"]), ("explicit", vec!["claude", "--no-tmux", "--name", "repo-nougat"])] {
        let (out, mut env) = h.stub(Agent::DEFAULT, case);
        let ctl = h.root().join("control").join(case);
        std::fs::create_dir_all(&ctl).unwrap();
        std::fs::write(ctl.join("steps"), "exit 0\n").unwrap();
        env.push(("ZYGO_STUB_CONTROL", OsString::from(&ctl)));
        let extra: Vec<(&str, &OsStr)> = env.iter().map(|(key, value)| (*key, value.as_os_str())).collect();
        let mut cmd = h.zygo(&args, &extra);
        cmd.current_dir(&repo);
        let result = cmd.output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        let hooks = std::fs::read_to_string(out.join("hooks.jsonl")).unwrap();
        let records: Vec<serde_json::Value> = hooks.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        let first = records.iter().find(|r| r["event"] == "SessionStart").expect("first session event");
        let text = first["out"].as_str().expect("first session text");
        assert!(text.contains("You are agent ") && text.contains(" in workspace repo"), "{text}");
        if case == "explicit" {
            assert!(text.contains("You are agent repo-nougat in workspace repo"), "{text}");
        } else {
            let name = text.split("You are agent ").nth(1).unwrap().split(" in workspace repo").next().unwrap();
            assert!(name.chars().next().is_some_and(|c| c.is_ascii_uppercase()), "{text}");
            assert!(name.chars().all(|c| c.is_ascii_alphabetic()), "{text}");
        }
    }
}

#[cfg(unix)]
fn controlled_other_clients() {
    use std::os::unix::fs::PermissionsExt;
    let h = common::workspace::Harness::no_tmux();
    std::fs::write(&h.paths.config_file, common::workspace::NO_MARKETPLACE).unwrap();
    let repo = h.repo();
    std::os::unix::fs::symlink("/usr/bin/env", h.root().join("bin/env")).unwrap();
    assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    for client in ["opencode", "agy"] {
        let script = if client == "opencode" {
            format!("#!/bin/sh\nif [ \"$1\" = --version ]; then printf '2.4.3\\n'; exit 0; fi\nprintf '%s' '{{\"input\":{{\"sessionID\":\"ses_identity\"}}}}' | '{}' hook session-start --agent opencode > \"$HOME/{client}-text\"\n", env!("CARGO_BIN_EXE_zygo"))
        } else {
            format!("#!/bin/sh\nif [ \"$1\" = --version ]; then printf '1.6.2\\n'; exit 0; fi\ncmd=$(/usr/bin/python3 -c 'import json,os; print(json.load(open(os.environ[\"ZYGO_SESSION_DIR\"]+\"/agy/.agents/plugins/zygo/hooks.json\"))[\"zygo\"][\"SessionStart\"][0][\"command\"])')\nprintf '%s' '{{\"conversationId\":\"11111111-1111-4111-8111-111111111111\",\"rootConversationId\":\"11111111-1111-4111-8111-111111111111\"}}' | /bin/sh -c \"$cmd\" > \"$HOME/{client}-text\"\n")
        };
        let bin = h.root().join("bin").join(client);
        std::fs::write(&bin, script).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let name = if client == "agy" { "agy-identity" } else { "opencode-identity" };
        let out = h.zygo(&[client, "--no-tmux", "--name", name], &[]).current_dir(&repo).output().unwrap();
        assert!(out.status.success(), "{client}: {}", String::from_utf8_lossy(&out.stderr));
        let text = std::fs::read_to_string(h.root().join(format!("{client}-text"))).unwrap();
        assert!(text.contains(&format!("You are agent {name} in workspace repo")), "{client}: {text}");
    }
}

#[cfg(unix)]
fn loadout_launch() {
    use common::workspace::{Harness, WS_ID};
    use std::ffi::{OsStr, OsString};
    use zygo_workspace::state::{Pane, PaneKind};
    let h = Harness::no_tmux();
    std::fs::write(&h.paths.config_file, common::workspace::NO_MARKETPLACE).unwrap();
    let mut m = member("zygo-nougat", false);
    m.launch.kind = Agent::DEFAULT;
    h.seed(WS_ID, &mut |w| {
        w.name = "zygo".into();
        w.tmux_session = "zygo-zygo".into();
        w.panes = vec![Pane { key: "kaaaaaaaa".into(), cwd: h.repo(), kind: PaneKind::Agent(Agent::DEFAULT), ..Default::default() }];
        w.members.insert("kaaaaaaaa".into(), m.clone());
    });
    let (out, mut env) = h.stub(Agent::DEFAULT, "loadout");
    let ctl = h.root().join("loadout-control");
    std::fs::create_dir_all(&ctl).unwrap();
    std::fs::write(ctl.join("steps"), "exit 0\n").unwrap();
    env.push(("ZYGO_STUB_CONTROL", OsString::from(&ctl)));
    let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let result = h.zygo(&["ws", "run", "--ws-id", WS_ID, "--pane", "kaaaaaaaa"], &extra).output().unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let hooks = std::fs::read_to_string(out.join("hooks.jsonl")).unwrap();
    let first = hooks.lines().map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap()).find(|r| r["event"] == "SessionStart").unwrap();
    assert!(first["out"].as_str().unwrap().contains("You are agent zygo-nougat in workspace zygo"));
}

#[cfg(unix)]
fn automatic_tmux_launch() {
    use common::workspace::Harness;
    use std::ffi::{OsStr, OsString};
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    let h = Harness::new().expect("tmux 3.2 or later is required");
    std::fs::write(&h.paths.config_file, common::workspace::NO_MARKETPLACE).unwrap();
    let tmp = tempfile::Builder::new().prefix("identity-tmux-").tempdir_in("/tmp").unwrap();
    let repo = h.repo();
    assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    let (out, mut env) = h.stub(Agent::DEFAULT, "automatic");
    let ctl = h.root().join("automatic-control");
    std::fs::create_dir_all(&ctl).unwrap();
    std::fs::write(ctl.join("steps"), "exit 0\n").unwrap();
    env.push(("ZYGO_STUB_CONTROL", OsString::from(&ctl)));
    env.push(("TMUX_TMPDIR", tmp.path().into()));
    env.push(("TERM", "xterm".into()));
    let extra: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let mut master = 0;
    let mut slave = 0;
    let size = libc::winsize { ws_row: 40, ws_col: 120, ws_xpixel: 0, ws_ypixel: 0 };
    assert_eq!(unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null(), &size) }, 0);
    let (master, slave) = unsafe {
        libc::fcntl(master, libc::F_SETFD, libc::FD_CLOEXEC);
        libc::fcntl(slave, libc::F_SETFD, libc::FD_CLOEXEC);
        (std::fs::File::from_raw_fd(master), std::fs::File::from_raw_fd(slave))
    };
    let mut cmd = h.zygo(&["claude", "--name", "identity"], &extra);
    cmd.current_dir(&repo).stdin(Stdio::from(slave.try_clone().unwrap())).stdout(Stdio::from(slave.try_clone().unwrap())).stderr(Stdio::from(slave));
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            libc::ioctl(0, libc::TIOCSCTTY as _, 0);
            Ok(())
        });
    }
    let mut child = cmd.spawn().unwrap();
    drop(cmd);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(7);
    let (tx, rx) = std::sync::mpsc::channel();
    let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reader_finished = finished.clone();
    let flags = unsafe { libc::fcntl(master.as_raw_fd(), libc::F_GETFL) };
    assert!(flags >= 0 && unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) } == 0);
    std::thread::spawn(move || {
        use std::io::Read;
        let mut master = master;
        let mut screen = Vec::new();
        let mut buf = [0; 4096];
        loop {
            match master.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => screen.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if reader_finished.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
        let _ = tx.send(screen);
    });
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            unsafe { libc::killpg(child.id() as i32, libc::SIGKILL) };
            let _ = child.wait();
            panic!("automatic tmux launch did not exit in time");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    finished.store(true, std::sync::atomic::Ordering::Relaxed);
    let screen = rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()));
    if screen.is_err() {
        unsafe { libc::killpg(child.id() as i32, libc::SIGKILL) };
    }
    let screen = screen.expect("automatic tmux terminal reader did not finish in time");
    assert!(status.success(), "{}", String::from_utf8_lossy(&screen));
    let hooks = std::fs::read_to_string(out.join("hooks.jsonl")).unwrap();
    let first = hooks.lines().map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap()).find(|r| r["event"] == "SessionStart").unwrap();
    assert!(first["out"].as_str().unwrap().contains("You are agent identity in workspace repo"));
}

#[cfg(unix)]
#[test]
fn paired_cli_and_agent_delivery() {
    use std::process::{Command, Stdio};
    use std::time::Duration;
    use zygo_core::paths::Paths;
    use zygo_workspace::mail::peer;

    let home = tempfile::tempdir().unwrap();
    let root = home.path().canonicalize().unwrap();
    let source = root.join("zygo");
    let target = root.join("tools");
    for repo in [&source, &target] {
        std::fs::create_dir(repo).unwrap();
        assert!(Command::new("git").args(["init", "-q"]).current_dir(repo).status().unwrap().success());
    }
    let cache_dir = root.join(".cache/zygo");
    let data_dir = root.join(".local/share/zygo");
    let paths = Paths {
        config_file: root.join("config.toml"),
        sessions_dir: cache_dir.join("sessions"),
        marketplaces_dir: cache_dir.join("marketplaces"),
        plugin_store: data_dir.join("plugins"),
        approvals_file: data_dir.join("approvals.toml"),
        usage_db: data_dir.join("usage.db"),
        cache_dir,
        data_dir,
    };
    std::fs::create_dir_all(root.join(".local/state")).unwrap();
    std::fs::create_dir_all(paths.data_dir.join("state")).unwrap();
    std::os::unix::fs::symlink(paths.data_dir.join("state"), root.join(".local/state/zygo")).unwrap();
    let source_id = zygo_workspace::identity::workspace_id(&source.join(".git").canonicalize().unwrap());
    let target_id = zygo_workspace::identity::workspace_id(&target.join(".git").canonicalize().unwrap());
    let command = |repo: &std::path::Path, args: &[&str]| {
        let mut cmd = Command::new(common::workspace::zygo_exe());
        cmd.args(args)
            .current_dir(repo)
            .env_clear()
            .env("HOME", &root)
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("ZYGO_CONFIG", &paths.config_file)
            .env("ZYGO_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::null());
        cmd
    };
    let terminal = |repo: &std::path::Path, args: &[&str], answer: &str| {
        let script = r#"import os, pty, sys
pid, fd = pty.fork()
if pid == 0:
    os.execv(sys.argv[1], sys.argv[1:])
os.write(fd, (os.environ['ANSWER'] + '\n').encode())
while True:
    try:
        data = os.read(fd, 4096)
        if not data: break
        os.write(1, data)
    except OSError:
        break
_, status = os.waitpid(pid, 0)
sys.exit(os.waitstatus_to_exitcode(status))"#;
        Command::new("python3")
            .args(["-I", "-c", script])
            .arg(common::workspace::zygo_exe())
            .args(args)
            .current_dir(repo)
            .env_clear()
            .env("HOME", &root)
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("ZYGO_CONFIG", &paths.config_file)
            .env("ZYGO_NO_UPDATE_CHECK", "1")
            .env("ANSWER", answer)
            .output()
            .unwrap()
    };
    let bound = Duration::from_secs(1);
    let built = zygo_plugins::testing::built_plugins_dir();
    let market = zygo_plugins::testing::MARKETPLACE;
    let files = [".claude-plugin/plugin.json", "zygo/plugin.toml", "zygo/plugin.wasm"].map(String::from);
    let mut manifest = zygo_plugins::store::Manifest::default();
    manifest.marketplaces.insert(
        market.into(),
        zygo_plugins::store::PinEntry {
            source: built.to_string_lossy().into_owned(),
            git_ref: zygo_plugins::testing::TAG.into(),
            ..Default::default()
        },
    );
    let cache = zygo_plugin_host::session::cache_dir(&paths);
    std::fs::create_dir_all(&cache).unwrap();
    let shared_dir = built.with_file_name("plugins-cwasm");
    for name in ["zygo-mail", "zygo-workspace"] {
        let staged = zygo_plugins::store::stage(
            &paths.plugin_store,
            market,
            &built.join(name),
            &files,
            &Default::default(),
            std::time::Instant::now() + bound,
        )
        .unwrap();
        zygo_plugins::store::swap_in(&paths.plugin_store, &staged).unwrap();
        let digest = staged.entry.digest.as_deref().unwrap();
        zygo_plugins::approve::approve_in(&paths.approvals_file, market, name, digest).unwrap();
        let cached = zygo_plugin_host::cache::file_name(digest);
        if !shared_dir.join(&cached).is_file() {
            let host = zygo_plugin_host::Host::new(zygo_plugin_host::HostOpts {
                log: std::sync::Arc::new(zygo_plugin_host::MemoryLog::default()),
                epoch: zygo_plugin_host::Epoch::Manual,
            })
            .unwrap();
            let part = zygo_plugins::zygo_part::read(&paths.plugin_store, &staged.entry).unwrap().unwrap();
            let plugin = zygo_plugin_host::PluginSource { marketplace: market.into(), manifest: part.manifest, wasm: part.wasm, digest: part.digest };
            zygo_plugin_host::cache::Cache::new(&shared_dir).precompile(&host, &plugin).unwrap();
        }
        std::fs::copy(shared_dir.join(&cached), cache.join(&cached)).unwrap();
        manifest.plugins.push(staged.entry);
    }
    zygo_plugins::store::write_manifest(&paths.plugin_store, &manifest).unwrap();
    std::fs::write(&paths.config_file, zygo_plugins::testing::default_set_config(&built, &["zygo-mail".into(), "zygo-workspace".into()])).unwrap();
    let output = command(&source, &["mail", "--help"]).output().unwrap();
    assert!(output.status.success());
    let help = String::from_utf8_lossy(&output.stdout);
    for example in [
        "zygo mail pair ../tools",
        "zygo mail pairs",
        "zygo mail send Nougat@ws:tools --subject Review --file review.txt",
        "zygo mail unpair ../tools",
    ] {
        assert!(help.contains(example), "missing {example}: {help}");
    }
    for verb in ["pair", "unpair"] {
        let output = command(&source, &["mail", verb, "../tools"]).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{verb}: {}", String::from_utf8_lossy(&output.stderr));
        let output = command(&source, &["mail", verb, "../tools"]).env("ZYGO_SESSION_DIR", root.join("session")).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{verb}: {}", String::from_utf8_lossy(&output.stderr));
    }
    for (args, code) in [(vec!["mail", "pair", "../missing"], 2), (vec!["mail", "pair", "."], 1), (vec!["mail", "pair", "../tools", "--yes"], 2)] {
        let output = terminal(&source, &args, "yes");
        assert_eq!(output.status.code(), Some(code), "{}", String::from_utf8_lossy(&output.stdout));
    }
    assert!(Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "--allow-empty", "-qm", "fixture"])
        .current_dir(&source)
        .status()
        .unwrap()
        .success());
    assert!(Command::new("git").args(["worktree", "add", "-qb", "linked", "../linked"]).current_dir(&source).status().unwrap().success());
    let linked = terminal(&source, &["mail", "pair", "../linked"], "yes");
    assert_eq!(linked.status.code(), Some(1), "{}", String::from_utf8_lossy(&linked.stdout));
    let granted = |from: &str, to: &str| peer::granted(&paths, from, to, bound).unwrap();
    let output = terminal(&source, &["mail", "pair", "../tools"], "no");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    assert!(peer::list(&paths).unwrap().is_empty());
    let pair_file = paths.state_dir().join("mail-pairs.json");
    for invalid in [b"not json".as_slice(), br#"{"version":2,"grants":[]}"#.as_slice()] {
        std::fs::write(&pair_file, invalid).unwrap();
        let refused = terminal(&source, &["mail", "pair", "../tools"], "yes");
        assert_eq!(refused.status.code(), Some(1));
        assert_eq!(std::fs::read(&pair_file).unwrap(), invalid);
    }
    std::fs::remove_file(&pair_file).unwrap();
    let output = terminal(&source, &["mail", "pair", "../tools"], "yes");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    let grants = peer::list(&paths).unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!((&grants[0].from, &grants[0].to), (&source_id, &target_id));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&pair_file).unwrap().permissions().mode() & 0o777, 0o600);
    let mut pair_json: serde_json::Value = serde_json::from_slice(&std::fs::read(&pair_file).unwrap()).unwrap();
    pair_json["grants"][0]["future_field"] = "preserve".into();
    std::fs::write(&pair_file, serde_json::to_vec(&pair_json).unwrap()).unwrap();
    let unchanged = std::fs::read(&pair_file).unwrap();
    let duplicate = terminal(&source, &["mail", "pair", "../tools"], "yes");
    assert!(duplicate.status.success());
    assert_eq!(std::fs::read(&pair_file).unwrap(), unchanged);
    let output = command(&source, &["mail", "pairs"]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    use std::io::Write;
    use zygo_core::session_dir::SessionDir;
    use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
    use zygo_workspace::mail::{mail_dir, store};
    use zygo_workspace::state::{MemberState, Phase, Store};
    let source_store = Store::open(&paths, &source_id);
    let target_store = Store::open(&paths, &target_id);
    let source_key = "kaaaaaaaa";
    let target_key = "kbbbbbbbb";
    let seed = |store: &Store, repo: &std::path::Path, name: &str, key: &str, full: &str, owner: &str, native: &str| {
        store
            .update(bound, &mut |w| {
                w.name = name.into();
                w.tmux_session = format!("zygo-{name}");
                w.common_dir = repo.join(".git").canonicalize().unwrap();
                w.main_root = repo.into();
                w.phase = Phase::Up;
                let mut m = member(full, true);
                m.state = MemberState::Running;
                m.zygo_session = Some(owner.into());
                m.agent_session = Some(native.into());
                m.direct = true;
                w.members.insert(key.into(), m);
                Ok(())
            })
            .unwrap();
    };
    seed(&source_store, &source, "zygo", source_key, "zygo-cobra", "sourcesession", "00000000-0000-4000-8000-000000000001");
    seed(&target_store, &target, "tools", target_key, "tools-nougat", "targetsession", "00000000-0000-4000-8000-000000000002");
    let local_key = "kcccccccc";
    source_store
        .update_existing(bound, &mut |w| {
            let mut m = member("zygo-local", true);
            m.state = MemberState::Running;
            m.direct = true;
            m.zygo_session = Some("localsession".into());
            m.agent_session = Some("00000000-0000-4000-8000-000000000004".into());
            w.members.insert(local_key.into(), m);
            Ok(())
        })
        .unwrap();
    assert!(granted(&source_id, &target_id));
    assert!(!granted(&target_id, &source_id));
    let source_session = SessionDir::new(root.join("sourcesession"));
    let target_session = SessionDir::new(root.join("targetsession"));
    let setup_session = |sd: &SessionDir, ws: &str, key: &str, name: &str| {
        sd.create().unwrap();
        SessionView {
            session: sd.root.file_name().unwrap().to_string_lossy().into_owned(),
            agent: Agent::DEFAULT,
            transport: zygo_core::Transport::LocalOnly,
            mail: true,
            workspace: Some(ViewWorkspace {
                member: Member { ws_id: ws.into(), pane: key.into(), name: Some(name.into()), direct: true, ..Default::default() },
                ..Default::default()
            }),
            ..Default::default()
        }
        .save(sd)
        .unwrap();
        let mut active = zygo_plugins::testing::default_set_active(&paths, &["mail"]).unwrap();
        active.plugins.retain(|plugin| plugin.name == "zygo-mail" || plugin.name == "zygo-workspace");
        assert_eq!(active.plugins.len(), 2);
        active.save(sd).unwrap();
    };
    setup_session(&source_session, &source_id, source_key, "zygo-cobra");
    setup_session(&target_session, &target_id, target_key, "tools-nougat");
    let body = source.join("review.txt");
    std::fs::write(&body, "review body").unwrap();
    let send = command(&source, &["mail", "send", "Nougat@ws:tools", "--subject", "PeerReviewSubject", "--file", "review.txt"])
        .env("ZYGO_SESSION_DIR", &source_session.root)
        .env("ZYGO_WORKSPACE", &source_id)
        .env("ZYGO_PANE", source_key)
        .output()
        .unwrap();
    assert!(send.status.success(), "{}", String::from_utf8_lossy(&send.stderr));
    let dir = mail_dir(&paths, &target_id);
    assert_eq!(store::unread(&dir, target_key).unwrap(), 0);
    // The actual receiver hook must take in the staged message before counting it.
    let mut hook = command(&target, &["hook", "workspace", "--event", "prompt"])
        .env("ZYGO_SESSION_DIR", &target_session.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    hook.stdin
        .take()
        .unwrap()
        .write_all(br#"{"session_id":"00000000-0000-4000-8000-000000000002","hook_event_name":"UserPromptSubmit","prompt":"check"}"#)
        .unwrap();
    let notification = hook.wait_with_output().unwrap();
    assert!(notification.status.success());
    assert_eq!(store::unread(&dir, target_key).unwrap(), 1);
    assert_eq!(peer::intake(&target_store, bound).unwrap(), 0);
    assert!(
        String::from_utf8_lossy(&notification.stdout).contains("new messages; read them with mail_read"),
        "{}",
        String::from_utf8_lossy(&notification.stdout)
    );
    let mut read_tool = command(&target, &["mcp", "--agent", "claude-code"])
        .env("ZYGO_SESSION_DIR", &target_session.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    read_tool
        .stdin
        .take()
        .unwrap()
        .write_all(
            concat!(
                "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-06-18\"}}\n",
                "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
                "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"mail_list\",\"arguments\":{}}}\n",
                "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"mail_read\",\"arguments\":{}}}\n"
            )
            .as_bytes(),
        )
        .unwrap();
    let read_output = read_tool.wait_with_output().unwrap();
    assert!(read_output.status.success());
    let read_text = String::from_utf8_lossy(&read_output.stdout);
    assert!(read_text.contains("zygo-cobra@ws:zygo"), "{read_text}");
    assert!(read_text.contains("review body"), "{read_text}");
    assert_eq!(store::unread(&dir, target_key).unwrap(), 0);

    let mut mcp = command(&source, &["mcp", "--agent", "claude-code"])
        .env("ZYGO_SESSION_DIR", &source_session.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    mcp.stdin.take().unwrap().write_all(concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-06-18\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"mail_send\",\"arguments\":{\"to\":\"Nougat@ws:tools\",\"subject\":\"PeerToolSubject\",\"body\":\"tool body\"}}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"mail_list\",\"arguments\":{}}}\n"
    ).as_bytes()).unwrap();
    let tool = mcp.wait_with_output().unwrap();
    assert!(tool.status.success());
    let tool_text = String::from_utf8_lossy(&tool.stdout);
    assert!(tool_text.contains("sent"), "{tool_text}");
    assert!(tool_text.contains("ws:tools"), "{tool_text}");
    assert!(tool_text.contains("Nougat"), "{tool_text}");
    assert!(tool_text.contains("none"), "{tool_text}");
    assert_eq!(peer::intake(&target_store, bound).unwrap(), 1);
    let messages = store::read(&dir, target_key, 10).unwrap();
    assert!(messages.iter().any(|m| m.from == "zygo-cobra@ws:zygo" && m.body == "tool body"));
    let send_from = |repo: &std::path::Path, session: &SessionDir, ws: &str, key: &str, to: &str, subject: &str| {
        command(repo, &["mail", "send", to, "--subject", subject])
            .env("ZYGO_SESSION_DIR", &session.root)
            .env("ZYGO_WORKSPACE", ws)
            .env("ZYGO_PANE", key)
            .output()
            .unwrap()
    };
    for target_name in ["all@ws:tools", "cli@ws:tools", "zygo@ws:tools", "kbbbbbbbb@ws:tools", "missing@ws:tools", "Nougat@ws:"] {
        let output = send_from(&source, &source_session, &source_id, source_key, target_name, "refused");
        assert!(!output.status.success(), "{target_name}");
    }
    let no_pane = command(&source, &["mail", "send", "Nougat@ws:tools", "--subject", "unnamed"]).env("ZYGO_WORKSPACE", &source_id).output().unwrap();
    assert!(!no_pane.status.success());
    source_store
        .update_existing(bound, &mut |w| {
            w.members.get_mut(source_key).unwrap().name = None;
            Ok(())
        })
        .unwrap();
    let unnamed = send_from(&source, &source_session, &source_id, source_key, "Nougat@ws:tools", "unnamed");
    assert!(!unnamed.status.success());
    source_store
        .update_existing(bound, &mut |w| {
            w.members.get_mut(source_key).unwrap().name = Some("zygo-cobra".into());
            Ok(())
        })
        .unwrap();
    let staged_dir = target_store.dir().join("mail/peer/in").join(&source_id);
    let staged_count = || {
        std::fs::read_dir(&staged_dir)
            .map(|entries| entries.filter_map(Result::ok).filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json")).count())
            .unwrap_or(0)
    };
    let locked = send_from(&source, &source_session, &source_id, source_key, "Nougat@ws:tools", "locked retry");
    assert!(locked.status.success(), "{}", String::from_utf8_lossy(&locked.stderr));
    assert_eq!(staged_count(), 1);
    let lock_file = std::fs::OpenOptions::new().read(true).write(true).open(target_store.dir().join("mail/lock")).unwrap();
    let lock = zygo_core::file_lock::FileLock::lock(lock_file, zygo_core::file_lock::Mode::Exclusive).unwrap();
    assert!(peer::intake(&target_store, Duration::from_millis(20)).is_err());
    assert_eq!(staged_count(), 1);
    drop(lock);
    assert_eq!(peer::intake(&target_store, bound).unwrap(), 1);
    assert!(store::read(&dir, target_key, 10).unwrap().iter().any(|m| m.subject == "locked retry"));

    let config = std::fs::read_to_string(&paths.config_file).unwrap();
    std::fs::write(&paths.config_file, format!("[mail]\nmax_unread = 1\n{config}")).unwrap();
    let capped = send_from(&source, &source_session, &source_id, source_key, "Nougat@ws:tools", "full one");
    assert!(capped.status.success(), "{}", String::from_utf8_lossy(&capped.stderr));
    let overflow = send_from(&source, &source_session, &source_id, source_key, "Nougat@ws:tools", "staging overflow");
    assert!(!overflow.status.success());
    assert!(String::from_utf8_lossy(&overflow.stderr).contains("wait for delivery"));
    assert_eq!(staged_count(), 1);
    assert_eq!(peer::intake(&target_store, bound).unwrap(), 1);
    assert_eq!(staged_count(), 0);
    let next = send_from(&source, &source_session, &source_id, source_key, "Nougat@ws:tools", "full two");
    assert!(next.status.success(), "{}", String::from_utf8_lossy(&next.stderr));
    assert_eq!(staged_count(), 1);
    assert_eq!(peer::intake(&target_store, bound).unwrap(), 0);
    assert_eq!(staged_count(), 1);
    assert_eq!(store::read(&dir, target_key, 10).unwrap().len(), 1);
    assert_eq!(peer::intake(&target_store, bound).unwrap(), 1);
    assert_eq!(staged_count(), 0);
    assert_eq!(store::read(&dir, target_key, 10).unwrap().len(), 1);
    std::fs::write(&paths.config_file, config).unwrap();

    let reverse = send_from(&target, &target_session, &target_id, target_key, "Cobra@ws:zygo", "denied reply");
    assert!(!reverse.status.success());
    assert_eq!(store::unread(&mail_dir(&paths, &source_id), source_key).unwrap(), 0);
    let output = terminal(&source, &["mail", "pair", "../tools", "--both"], "yes");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    assert!(granted(&target_id, &source_id));
    let pair_json: serde_json::Value = serde_json::from_slice(&std::fs::read(&pair_file).unwrap()).unwrap();
    assert!(pair_json["grants"].as_array().unwrap().iter().any(|grant| grant["future_field"] == "preserve"));
    let reverse = send_from(&target, &target_session, &target_id, target_key, "Cobra@ws:zygo", "reply");
    assert!(reverse.status.success(), "{}", String::from_utf8_lossy(&reverse.stderr));
    assert_eq!(peer::intake(&source_store, bound).unwrap(), 1);
    assert!(store::read(&mail_dir(&paths, &source_id), source_key, 10).unwrap().iter().any(|m| m.from == "tools-nougat@ws:tools"));

    let replacement = send_from(&source, &source_session, &source_id, source_key, "Nougat@ws:tools", "replacement");
    assert!(replacement.status.success(), "{}", String::from_utf8_lossy(&replacement.stderr));
    target_store
        .update_existing(bound, &mut |w| {
            let member = w.members.get_mut(target_key).unwrap();
            member.zygo_session = Some("replacementowner".into());
            member.agent_session = Some("00000000-0000-4000-8000-000000000003".into());
            Ok(())
        })
        .unwrap();
    assert_eq!(peer::intake(&target_store, bound).unwrap(), 0);
    assert_eq!(store::unread(&dir, target_key).unwrap(), 0);
    target_store
        .update_existing(bound, &mut |w| {
            let member = w.members.get_mut(target_key).unwrap();
            member.zygo_session = Some("targetsession".into());
            member.agent_session = Some("00000000-0000-4000-8000-000000000002".into());
            Ok(())
        })
        .unwrap();
    let moved = send_from(&source, &source_session, &source_id, source_key, "Nougat@ws:tools", "moved");
    assert!(moved.status.success(), "{}", String::from_utf8_lossy(&moved.stderr));
    let moved_source = root.join("zygo-moved");
    std::fs::rename(&source, &moved_source).unwrap();
    assert_eq!(peer::intake(&target_store, bound).unwrap(), 0);
    assert_eq!(store::unread(&dir, target_key).unwrap(), 0);
    std::fs::rename(&moved_source, &source).unwrap();
    assert_eq!(peer::intake(&target_store, bound).unwrap(), 0);
    let pending = send_from(&source, &source_session, &source_id, source_key, "Nougat@ws:tools", "PeerRevokedSubject");
    assert!(pending.status.success(), "{}", String::from_utf8_lossy(&pending.stderr));
    let revoked_id = std::fs::read_dir(&staged_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "json"))
        .unwrap()
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let output = terminal(&source, &["mail", "unpair", "../tools"], "yes");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    assert!(!granted(&source_id, &target_id));
    assert!(granted(&target_id, &source_id));
    assert_eq!(peer::intake(&target_store, bound).unwrap(), 0);
    assert_eq!(peer::intake(&target_store, bound).unwrap(), 0);
    assert_eq!(store::unread(&dir, target_key).unwrap(), 0);
    let denied = send_from(&source, &source_session, &source_id, source_key, "Nougat@ws:tools", "denied");
    assert!(!denied.status.success());
    let local = send_from(&source, &source_session, &source_id, source_key, "all", "local broadcast");
    assert!(local.status.success(), "{}", String::from_utf8_lossy(&local.stderr));
    let local_messages = store::read(&mail_dir(&paths, &source_id), local_key, 10).unwrap();
    assert!(local_messages.iter().any(|m| m.subject == "local broadcast"));
    let sync = send_from(&source, &source_session, &source_id, source_key, "nougat@remote", "machine sync");
    assert!(!sync.status.success());
    assert!(String::from_utf8_lossy(&sync.stderr).contains("mail sync is off for this workspace"), "{}", String::from_utf8_lossy(&sync.stderr));
    let error_log = target_store.dir().join("errors.log");
    let logged = std::fs::read_to_string(&error_log).unwrap();
    assert!(logged.lines().any(|line| line.contains(&revoked_id) && line.contains("no grant")), "{logged}");
    let mut metadata = vec![pair_file.clone(), source_store.dir().join("workspace.json"), target_store.dir().join("workspace.json"), error_log];
    for optional in [source_store.dir().join("errors.log"), paths.usage_db.clone()] {
        if optional.try_exists().unwrap() {
            metadata.push(optional);
        }
    }
    for path in metadata {
        let bytes = std::fs::read(&path).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        for private in ["PeerReviewSubject", "review body", "PeerToolSubject", "tool body", "PeerRevokedSubject"] {
            assert!(!text.contains(private), "message content in {}", path.display());
        }
    }
    let output = terminal(&target, &["mail", "unpair", "../zygo"], "yes");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    assert!(peer::list(&paths).unwrap().is_empty());
    std::thread::scope(|scope| {
        let forward = scope.spawn(|| terminal(&source, &["mail", "pair", "../tools"], "yes"));
        let backward = scope.spawn(|| terminal(&target, &["mail", "pair", "../zygo"], "yes"));
        let forward = forward.join().unwrap();
        let backward = backward.join().unwrap();
        assert!(forward.status.success(), "{}", String::from_utf8_lossy(&forward.stdout));
        assert!(backward.status.success(), "{}", String::from_utf8_lossy(&backward.stdout));
    });
    assert!(granted(&source_id, &target_id));
    assert!(granted(&target_id, &source_id));
    assert_eq!(peer::list(&paths).unwrap().len(), 2);
}

#[cfg(unix)]
fn cli_delivery(h: &common::workspace::Harness) {
    use common::workspace::WS_ID;
    use std::ffi::OsStr;
    use zygo_workspace::mail::{mail_dir, store};

    h.seed(WS_ID, &mut |w| {
        w.name = "zygo".into();
        w.tmux_session = "zygo-zygo".into();
        let mut m = member("zygo-nougat", true);
        m.state = zygo_workspace::state::MemberState::Running;
        m.zygo_session = Some("session".into());
        m.agent_session = Some("00000000-0000-4000-8000-000000000001".into());
        m.direct = true;
        w.members.insert("kaaaaaaaa".into(), m);
    });
    use std::io::Write;
    use std::process::Stdio;
    use zygo_core::session_dir::SessionDir;
    use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
    let sd = SessionDir::new(h.root().join("session"));
    sd.create().unwrap();
    SessionView {
        session: "session".into(),
        agent: Agent::DEFAULT,
        transport: zygo_core::Transport::LocalOnly,
        mail: true,
        workspace: Some(ViewWorkspace {
            member: Member { ws_id: WS_ID.into(), pane: "kaaaaaaaa".into(), name: Some("zygo-nougat".into()), direct: true, ..Default::default() },
            ..Default::default()
        }),
        ..Default::default()
    }
    .save(&sd)
    .unwrap();
    let mut active = zygo_plugins::testing::default_set_active(&h.paths, &["mail"]).unwrap();
    active.plugins.retain(|plugin| plugin.name == "zygo-mail");
    assert_eq!(active.plugins.len(), 1);
    active.save(&sd).unwrap();
    let mut hook = h.zygo(&["hook", "session-start"], &[("ZYGO_SESSION_DIR", sd.root.as_os_str())]);
    hook.stdin(Stdio::piped());
    let mut hook = hook.spawn().unwrap();
    hook.stdin
        .take()
        .unwrap()
        .write_all(br#"{"session_id":"00000000-0000-4000-8000-000000000001","hook_event_name":"SessionStart","source":"startup"}"#)
        .unwrap();
    let output = hook.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("You are agent Nougat in workspace zygo"));
    let mut view = SessionView::load(&sd).unwrap();
    view.mail = false;
    view.save(&sd).unwrap();
    for (input, expected) in [
        (br#"{"session_id":"00000000-0000-4000-8000-000000000001","hook_event_name":"SessionStart","source":"startup"}"#.as_slice(), true),
        (
            br#"{"session_id":"00000000-0000-4000-8000-000000000001","hook_event_name":"SubagentStart","agent_id":"child","agent_type":"worker"}"#
                .as_slice(),
            false,
        ),
    ] {
        let mut hook = h.zygo(&["hook", "session-start"], &[("ZYGO_SESSION_DIR", sd.root.as_os_str())]);
        hook.stdin(Stdio::piped());
        let mut hook = hook.spawn().unwrap();
        hook.stdin.take().unwrap().write_all(input).unwrap();
        let out = hook.wait_with_output().unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).contains("You are agent Nougat in workspace zygo"), expected);
    }
    view.mail = true;
    view.save(&sd).unwrap();
    let mut mcp = h.zygo(&["mcp", "--agent", "claude-code"], &[("ZYGO_SESSION_DIR", sd.root.as_os_str())]);
    mcp.stdin(Stdio::piped());
    let mut mcp = mcp.spawn().unwrap();
    mcp.stdin.take().unwrap().write_all(concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-06-18\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"mail_send\",\"arguments\":{\"to\":\"Nougat\",\"subject\":\"tool\",\"body\":\"tool\"}}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"mail_send\",\"arguments\":{\"to\":\"nougat\",\"subject\":\"tool\",\"body\":\"tool\"}}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"mail_send\",\"arguments\":{\"to\":\"zygo-nougat\",\"subject\":\"tool\",\"body\":\"tool\"}}}\n"
    ).as_bytes()).unwrap();
    let output = mcp.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("zygo-nougat"));
    let send = |to: &str| {
        h.zygo(&["mail", "send", to, "--subject", "test"], &[("ZYGO_WORKSPACE", OsStr::new(WS_ID)), ("ZYGO_SESSION_DIR", sd.root.as_os_str())])
            .output()
            .unwrap()
    };
    for spelling in ["zygo-nougat", "Nougat", "nougat"] {
        let out = send(spelling);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    let dir = mail_dir(&h.paths, WS_ID);
    let messages = store::read(&dir, "kaaaaaaaa", 10).unwrap();
    assert_eq!(messages.len(), 6);
    assert!(messages.iter().all(|m| m.to == "zygo-nougat"));
    h.store(WS_ID)
        .update_existing(std::time::Duration::from_secs(1), &mut |w| {
            w.members.insert("kbbbbbbbb".into(), member("zygo-nougat", true));
            Ok(())
        })
        .unwrap();
    let out = send("Nougat");
    assert!(!out.status.success());
    let error = String::from_utf8_lossy(&out.stderr);
    for expected in ["ambiguous", "zygo-nougat (kaaaaaaaa)", "zygo-nougat (kbbbbbbbb)", "retry with zygo mail send <pane-key>"] {
        assert!(error.contains(expected), "{error}");
    }
    assert_eq!(store::unread(&dir, "kaaaaaaaa").unwrap(), 0);
    assert_eq!(store::unread(&dir, "kbbbbbbbb").unwrap(), 0);
    assert!(send("kbbbbbbbb").status.success());
    assert_eq!(store::read(&dir, "kbbbbbbbb", 10).unwrap().len(), 1);
    h.store(WS_ID)
        .update_existing(std::time::Duration::from_secs(1), &mut |w| {
            w.members.insert("kcccccccc".into(), member("nougat", false));
            w.members.insert("kdddddddd".into(), member("zygo-truffle", false));
            Ok(())
        })
        .unwrap();
    let exact = send("nougat");
    assert!(exact.status.success(), "{}", String::from_utf8_lossy(&exact.stderr));
    let messages = store::read(&dir, "kcccccccc", 10).unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].to, "nougat");
    assert!(!send("Truffle").status.success());
    assert!(send("zygo-truffle").status.success());
    assert_eq!(store::read(&dir, "kdddddddd", 10).unwrap().len(), 1);
    assert_eq!(store::unread(&dir, "kaaaaaaaa").unwrap(), 0);
    assert_eq!(store::unread(&dir, "kbbbbbbbb").unwrap(), 0);
}

#[cfg(unix)]
fn branch_exists(repo: &std::path::Path, name: &str) -> bool {
    let branch = format!("refs/heads/{name}");
    std::process::Command::new("git").args(["show-ref", "--verify", "-q", &branch]).current_dir(repo).status().unwrap().success()
}

#[cfg(unix)]
#[test]
fn worktree_create_reuse_resume() {
    use std::os::unix::fs::PermissionsExt;
    let h = ResumeHome::new();
    let repo = h.repo();
    assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap().success());
    let client = h.root().join("bin/claude");
    std::fs::write(repo.join("tracked"), "original").unwrap();
    for args in [
        vec!["config", "user.name", "Test"],
        vec!["config", "user.email", "test@example.invalid"],
        vec!["add", "tracked"],
        vec!["commit", "-qm", "initial"],
    ] {
        assert!(std::process::Command::new("git").args(args).current_dir(&repo).status().unwrap().success());
    }
    let script = format!("#!/bin/sh\nif [ \"$1\" = --version ]; then printf '%s\\n' '{}'; exit 0; fi\npwd > \"$HOME/client-cwd\"\nprintf '%s\\n' \"$@\" > \"$HOME/client-args\"\nprintf '%s' \"${{ZYGO_CHECKOUT_REQUESTED-unset}}\" > \"$HOME/checkout-requested\"\nnative=11111111-1111-4111-8111-111111111111\nnext=\nfor arg in \"$@\"; do\n  if [ -n \"$next\" ]; then native=$arg; next=; continue; fi\n  case \"$arg\" in --session-id|--resume) next=1;; --session-id=*|--resume=*) native=${{arg#*=}};; esac\ndone\nprintf '%s' \"$native\" > \"$HOME/client-session\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = --worktree ]; then shift; git worktree add -qb \"native-$1\" \".claude/worktrees/$1\" || exit 1; cd \".claude/worktrees/$1\" || exit 1; break; fi\n  shift\ndone\nprintf '{{\"session_id\":\"%s\",\"cwd\":\"%s\",\"hook_event_name\":\"SessionStart\",\"source\":\"startup\"}}' \"$native\" \"$PWD\" | '{}' hook session-start --event member >/dev/null\n", zygo_config::builtin::min_agent_version(Agent::DEFAULT), env!("CARGO_BIN_EXE_zygo"));
    std::fs::write(&client, script).unwrap();
    std::fs::set_permissions(&client, std::fs::Permissions::from_mode(0o755)).unwrap();
    let result = h.zygo(&["claude", "--no-tmux", "--worktree", "named-checkout"], &[]).current_dir(&repo).output().unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert!(String::from_utf8_lossy(&result.stderr).contains("zygo: preparing worktree named-checkout"));
    let args = std::fs::read_to_string(h.root().join("client-args")).unwrap();
    assert!(args.contains("--worktree\nnamed-checkout\n"), "{args}");
    assert_eq!(std::fs::read_to_string(h.root().join("client-cwd")).unwrap().trim(), repo.to_str().unwrap());
    let checkout = repo.join(".claude/worktrees/named-checkout");
    assert!(checkout.join(".git").is_file());
    let ws_id = zygo_workspace::identity::workspace_id(&repo.join(".git").canonicalize().unwrap());
    let ws = h.store(&ws_id).read().unwrap().expect("workspace after native callback");
    let native_value = std::fs::read_to_string(h.root().join("client-session")).unwrap();
    let native = native_value.trim();
    let requested = std::fs::read_to_string(h.root().join("checkout-requested")).unwrap();
    assert_eq!(ws.main_root, repo);
    assert_eq!(
        zygo_workspace::checkout::saved(&ws, Agent::DEFAULT, native).as_deref(),
        Some(checkout.as_path()),
        "native session={native}, checkout requested={requested}, matching session owner={}, identities={}, stderr={}",
        ws.identities.iter().any(|i| i.kind == Agent::DEFAULT && i.agent_session == native),
        ws.identities.len(),
        String::from_utf8_lossy(&result.stderr),
    );
    std::fs::write(checkout.join("untracked"), "keep me").unwrap();
    std::fs::write(checkout.join("tracked"), "dirty").unwrap();
    let result = h.zygo(&["claude", "--no-tmux", "--worktree", "named-checkout"], &[]).current_dir(&repo).output().unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(std::fs::read_to_string(h.root().join("client-cwd")).unwrap().trim(), checkout.to_str().unwrap());
    let args = std::fs::read_to_string(h.root().join("client-args")).unwrap();
    assert!(!args.contains("--worktree"), "{args}");
    assert_eq!(std::fs::read_to_string(checkout.join("untracked")).unwrap(), "keep me");
    assert_eq!(std::fs::read_to_string(checkout.join("tracked")).unwrap(), "dirty");

    h.seed(&ws_id, &mut |w| {
        if !w.identities.iter().any(|i| i.kind == Agent::DEFAULT && i.agent_session == native) {
            w.identities.push(zygo_workspace::state::Identity {
                kind: Agent::DEFAULT,
                agent_session: native.into(),
                name: "repo-cobra".into(),
                name_derived: true,
                key: "kaaaaaaaa".into(),
                last_used: 0,
            });
        }
        let identity = w.identities.iter_mut().find(|i| i.kind == Agent::DEFAULT && i.agent_session == native).unwrap();
        identity.name = "repo-cobra".into();
        identity.name_derived = true;
        w.members.clear();
        zygo_workspace::checkout::remember(w, Agent::DEFAULT, "other-session", &checkout).unwrap();
    });
    let ws = h.store(&ws_id).read().unwrap().unwrap();
    assert_eq!(ws.main_root, repo);
    assert_eq!(zygo_workspace::checkout::saved(&ws, Agent::DEFAULT, native).as_deref(), Some(checkout.as_path()));
    for selection in ["repo-cobra", native] {
        let result = h.zygo(&["claude", "--no-tmux", "--", "--resume", selection], &[]).current_dir(&repo).output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        assert_eq!(std::fs::read_to_string(h.root().join("client-cwd")).unwrap().trim(), checkout.to_str().unwrap());
        let args = std::fs::read_to_string(h.root().join("client-args")).unwrap();
        assert!(!args.contains("--worktree"), "{args}");
    }
    let ws = h.store(&ws_id).read().unwrap().unwrap();
    assert_eq!(ws.main_root, repo);
    assert_eq!(zygo_workspace::checkout::saved(&ws, Agent::DEFAULT, native).as_deref(), Some(checkout.as_path()));
    let second = repo.join(".worktrees/named-checkout");
    assert!(std::process::Command::new("git").args(["worktree", "add", "-qb", "second"]).arg(&second).current_dir(&repo).status().unwrap().success());
    std::fs::remove_file(h.root().join("client-cwd")).unwrap();
    let result = h.zygo(&["claude", "--no-tmux", "--worktree", "named-checkout"], &[]).current_dir(&checkout).output().unwrap();
    assert!(!result.status.success());
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(error.contains(checkout.to_str().unwrap()) && error.contains(second.to_str().unwrap()), "{error}");
    assert!(!h.root().join("client-cwd").exists());

    std::fs::rename(&checkout, repo.join("moved-checkout")).unwrap();
    let result = h.zygo(&["claude", "--no-tmux", "--", "--resume", native], &[]).current_dir(&repo).output().unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains(checkout.to_str().unwrap()));
    assert!(!h.root().join("client-cwd").exists());

    let blocked = repo.join(".worktrees/occupied");
    std::fs::create_dir_all(&blocked).unwrap();
    std::fs::write(blocked.join("keep"), "untouched").unwrap();
    for (client, version) in [("opencode", "2.4.3"), ("agy", "1.6.2")] {
        let path = h.root().join("bin").join(client);
        let script = format!("#!/bin/sh\nif [ \"$1\" = --version ]; then printf '{version}\\n'; exit 0; fi\npwd > \"$HOME/{client}-cwd\"\nprintf '%s\\n' \"$@\" > \"$HOME/{client}-args\"\nfor arg in \"$@\"; do\n case \"$arg\" in --worktree=*) name=${{arg#--worktree=}}; git worktree add -qb \"native-$name\" \".worktrees/$name\" || exit 1;; esac\ndone\n");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let launch = if client == "opencode" {
            vec![client, "--no-tmux", "--name", "repo-cobra", "--worktree", "--", "run"]
        } else {
            vec![client, "--no-tmux", "--name", "repo-cobra", "--worktree"]
        };
        let result = h.zygo(&launch, &[]).current_dir(&repo).output().unwrap();
        assert!(result.status.success(), "{client}: {}", String::from_utf8_lossy(&result.stderr));
        let cwd = std::fs::read_to_string(h.root().join(format!("{client}-cwd"))).unwrap();
        let args = std::fs::read_to_string(h.root().join(format!("{client}-args"))).unwrap();
        let name = if client == "opencode" {
            assert_eq!(cwd.trim(), repo.to_str().unwrap());
            args.lines().find_map(|arg| arg.strip_prefix("--worktree=")).expect("native creation name").to_owned()
        } else {
            assert!(!args.contains("--worktree"), "{args}");
            std::path::Path::new(cwd.trim()).file_name().unwrap().to_str().unwrap().to_owned()
        };
        let adjective = name.strip_suffix("-cobra").expect("generated name ends in agent slug");
        assert!(zygo_workspace::checkout::ADJECTIVES.contains(&adjective), "{name}");
        let made = repo.join(".worktrees").join(&name);
        let stderr = String::from_utf8_lossy(&result.stderr);
        if client == "opencode" {
            // Native creation: the worktree is not zygo's, so it stays. Remove it, else agy can generate the same name.
            assert!(made.join(".git").is_file());
            assert!(!stderr.contains("worktree remove") && !stderr.contains("zygo: kept worktree"), "{stderr}");
            assert!(std::process::Command::new("git").args(["worktree", "remove"]).arg(&made).current_dir(&repo).status().unwrap().success());
        } else {
            assert!(!made.exists(), "{stderr}");
            assert!(!branch_exists(&repo, &name), "{stderr}");
            assert!(stderr.contains(&format!("zygo: removed unused worktree {name}\n")), "{stderr}");
        }
    }
    let agy = h.root().join("bin/agy");
    std::fs::write(&agy, "#!/bin/sh\nif [ \"$1\" = --version ]; then printf '1.6.2\\n'; exit 0; fi\necho work > left-behind\n").unwrap();
    let result = h.zygo(&["agy", "--no-tmux", "--worktree", "agy-changed"], &[]).current_dir(&repo).output().unwrap();
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{stderr}");
    let changed = repo.join(".worktrees/agy-changed");
    assert!(changed.join("left-behind").is_file() && branch_exists(&repo, "agy-changed"), "{stderr}");
    assert!(stderr.contains(&format!("zygo: kept worktree {}\n", changed.display())), "{stderr}");
    // A print launch: zygo creates the worktree, the hook saves its record, and the removal takes the record too.
    let result = h.zygo(&["claude", "--no-tmux", "--worktree", "printed", "--", "-p", "hi"], &[]).current_dir(&repo).output().unwrap();
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{stderr}");
    assert_eq!(std::fs::read_to_string(h.root().join("client-cwd")).unwrap().trim(), repo.join(".worktrees/printed").to_str().unwrap());
    assert_eq!(std::fs::read_to_string(h.root().join("checkout-requested")).unwrap(), "1");
    assert!(stderr.contains("zygo: removed unused worktree printed\n"), "{stderr}");
    let printed = std::fs::read_to_string(h.root().join("client-session")).unwrap();
    let ws = h.store(&ws_id).read().unwrap().unwrap();
    assert!(ws.identities.iter().any(|i| i.agent_session == printed.trim()), "{stderr}");
    assert_eq!(zygo_workspace::checkout::saved(&ws, Agent::DEFAULT, printed.trim()), None);
    std::fs::remove_file(h.root().join("agy-cwd")).unwrap();
    let result = h.zygo(&["agy", "--no-tmux", "--worktree", "occupied"], &[]).current_dir(&repo).output().unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains(blocked.to_str().unwrap()));
    assert!(!h.root().join("agy-cwd").exists());
    assert_eq!(std::fs::read_to_string(blocked.join("keep")).unwrap(), "untouched");
}

#[cfg(unix)]
#[test]
fn exit_in_calling_terminal() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    let h = ResumeHome::new();
    let tmux = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("tmux"))
        .find(|path| path.is_file())
        .expect("tmux 3.2 or later is required");
    let version = Command::new(&tmux).arg("-V").output().unwrap();
    let version_text = String::from_utf8_lossy(&version.stdout);
    let version_number = version_text.split_whitespace().nth(1).unwrap_or("");
    let mut parts = version_number.split('.');
    let major = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<u32>().ok()).unwrap_or(0);
    assert!(version.status.success() && (major, minor) >= (3, 2), "tmux 3.2 or later is required: {version_text}");
    std::os::unix::fs::symlink(tmux, h.root().join("bin/tmux")).unwrap();
    let mut git = Command::new(h.root().join("bin/git"));
    git.env_clear();
    common::scratch_home(&mut git, h.root());
    assert!(git.args(["init", "-q"]).current_dir(h.repo()).status().unwrap().success());
    let tmp = tempfile::Builder::new().prefix("identity-exit-").tempdir_in("/tmp").unwrap();
    let agent = h.root().join("bin/claude");
    std::fs::write(
        &agent,
        format!(
            r#"#!/bin/sh
if [ "$1" = "--version" ]; then
    printf '%s\n' '{}'
    exit 0
fi
read -r case_name < "$HOME/case"
id=
while [ "$#" -gt 0 ]; do
    case "$1" in
        --session-id) shift; id=$1 ;;
        --session-id=*) id=${{1#*=}} ;;
    esac
    shift
done
printf '%s\n%s\n%s\n' "$TMUX" "$TMUX_PANE" "$id" > "$HOME/$case_name.ready.tmp"
mv "$HOME/$case_name.ready.tmp" "$HOME/$case_name.ready"
case "$case_name" in fast|direct*) ;; *) read -r release < "$HOME/$case_name.fifo" ;; esac
case "$case_name" in *fail*) printf 'agent-failed\n' >&2; exit 7 ;; *) exit 0 ;; esac
"#,
            zygo_config::builtin::min_agent_version(Agent::DEFAULT)
        ),
    )
    .unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let shell = h.root().join("shell.sh");
    std::fs::write(&shell, "#!/bin/sh\nif [ \"$1\" = -c ]; then shift; exec /bin/sh -c \"$1\"; fi\nprintf 'shell-ready:%s\\n' \"$TMUX_PANE\"\nread -r release < \"$HOME/shell.fifo\"\n").unwrap();
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths([h.root().join("bin"), "/usr/bin".into(), "/bin".into()]).unwrap();
    let mut command = Command::new("/usr/bin/python3");
    command.env_clear();
    common::scratch_home(&mut command, h.root());
    let output = command
        .args([
            "-I",
            "-c",
            r#"
import errno, os, pty, select, signal, subprocess, sys, time, termios

home = os.environ['HOME']
binary = sys.argv[1]
deadline = time.monotonic() + 8.7
callers = []
fifos = {}
stage = "setup"

def pump():
    remaining = deadline - time.monotonic()
    assert remaining > 0, 'deadline expired: ' + repr([(c['name'], c['out']) for c in callers])
    fds = [c['fd'] for c in callers if c['fd'] is not None]
    ready, _, _ = select.select(fds, [], [], min(remaining, .02))
    for c in callers:
        if c['fd'] in ready:
            try:
                data = os.read(c['fd'], 65536)
            except OSError as e:
                if e.errno != errno.EIO:
                    raise
                data = b''
            if data:
                c['out'] += data
            else:
                os.close(c['fd'])
                c['fd'] = None

def wait(predicate):
    while not predicate():
        pump()

def start(name, *flags):
    with open(os.path.join(home, 'case'), 'w') as f:
        f.write(name + "\n")
    if not (name == 'fast' or name.startswith('direct')):
        path = os.path.join(home, name + '.fifo')
        os.mkfifo(path)
        fifos[name] = os.open(path, os.O_RDWR | os.O_NONBLOCK)
    pid, fd = pty.fork()
    if pid == 0:
        termios.tcsetwinsize(0, (48, 200))
        os.execv(binary, [binary, 'claude', '--name', name, *flags])
    os.set_blocking(fd, False)
    c = dict(name=name, pid=pid, fd=fd, out=b'', status=None)
    callers.append(c)
    path = os.path.join(home, name + '.ready')
    wait(lambda: os.path.exists(path) or exited(c))
    if not os.path.exists(path):
        raise AssertionError((name, finish(c)))
    with open(path) as f:
        c['tmux'], c['pane'], c['id'] = f.read().splitlines()
    assert c['id'], (name, c)
    return c

def tmux(c, *args):
    sock = c['tmux'].rsplit(',', 2)[0]
    return subprocess.run(['tmux', '-S', sock, *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=max(.1, deadline-time.monotonic()))

def release(name):
    os.write(fifos[name], b'go\n')

def exited(c):
    if c['status'] is None:
        pid, status = os.waitpid(c['pid'], os.WNOHANG)
        if pid:
            c['status'] = os.waitstatus_to_exitcode(status)
    return c['status'] is not None

def finish(c):
    wait(lambda: exited(c) and c['fd'] is None)
    return c['out']

def summary(c, out):
    needle = ('--resume=' + c['id']).encode()
    assert out.count(needle) == 1, (c['name'], out.count(needle), out[-450:])
    return out.index(needle)

def pane_closed(c):
    result = tmux(c, 'list-panes', '-a', '-F', '#{pane_id}')
    if result.returncode == 0:
        return c['pane'].encode() not in result.stdout.splitlines()
    message = result.stderr.decode(errors='replace').strip()
    if message.startswith(('no server running on ', 'error connecting to ')) and ('No such file or directory' in message or message.startswith('no server running on ')):
        return True
    if message == 'server exited unexpectedly':
        return False  # Confirm absence on the next query of this private socket.
    raise AssertionError('list-panes failed: ' + message)

try:
    stage = 'overlapping callers'
    a = start('a')
    b = start('b')
    assert a['tmux'] and b['tmux'] and a['pane'] != b['pane']
    assert a['tmux'].rsplit(',', 2)[0] == b['tmux'].rsplit(',', 2)[0]
    wait(lambda: len(tmux(a, 'list-clients', '-F', '#{client_tty}').stdout.splitlines()) >= 2)
    release('a')
    out = finish(a)
    assert a['status'] == 0 and b['id'].encode() not in out, out
    pos = summary(a, out)
    assert b'\x1b[?1049l' in out[:pos], out
    panes = tmux(b, 'list-panes', '-a', '-F', '#{pane_id}')
    assert panes.returncode == 0, panes.stderr
    assert a['pane'].encode() not in panes.stdout.splitlines()
    assert b['pane'].encode() in panes.stdout.splitlines()
    clients = tmux(b, 'list-clients', '-F', '#{client_tty}').stdout.decode().splitlines()
    assert len(clients) == 1, clients
    assert tmux(b, 'detach-client', '-t', clients[0]).returncode == 0
    out = finish(b)
    assert b'--resume=' not in out, out
    release('b')
    wait(lambda: pane_closed(b))

    stage = 'fast exit'
    fast = start('fast')
    out = finish(fast)
    assert fast['status'] == 0
    pos = summary(fast, out)
    if b'\x1b[?1049l' in out:
        assert b'\x1b[?1049l' in out[:pos], out

    stage = 'failure pane'
    os.mkfifo(os.path.join(home, 'shell.fifo'))
    fifos['shell'] = os.open(os.path.join(home, 'shell.fifo'), os.O_RDWR | os.O_NONBLOCK)
    fail = start('fail')
    release('fail')
    marker = ('shell-ready:' + fail['pane']).encode()
    def shell_visible():
        global pane
        capture = tmux(fail, 'capture-pane', '-p', '-J', '-S', '-', '-t', fail['pane'])
        assert capture.returncode == 0, capture.stderr
        pane = capture.stdout
        return marker in pane
    wait(shell_visible)
    assert pane.index(b'agent-failed') < summary(fail, pane) < pane.index(marker), pane[-450:]
    release('shell')
    out = finish(fail)
    assert b'--resume=' not in out.split(b'\x1b[?1049l')[-1]

    stage = 'direct exit'
    for name, code in [('direct', 0), ('direct-fail', 7)]:
        c = start(name, '--no-tmux')
        out = finish(c)
        assert c['status'] == code, (name, c['status'], out)
        assert not c['tmux'] and not c['pane']
        summary(c, out)
except Exception as e:
    print(f'{stage}: {type(e).__name__}: {str(e)[-500:]}', file=sys.stderr)
    sys.exit(1)
finally:
    for fd in fifos.values():
        os.close(fd)
    for sock in {c['tmux'].rsplit(',', 2)[0] for c in callers if c.get('tmux')}:
        subprocess.run(['tmux', '-S', sock, 'kill-server'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=1)
    for c in callers:
        if not exited(c):
            try:
                os.kill(c['pid'], signal.SIGKILL)
                os.waitpid(c['pid'], 0)
            except ProcessLookupError:
                pass
        if c['fd'] is not None:
            os.close(c['fd'])
"#,
            env!("CARGO_BIN_EXE_zygo"),
        ])
        .env("PATH", path)
        .env("SHELL", &shell)
        .env("ZYGO_NO_UPDATE_CHECK", "1")
        .env("GIT_CEILING_DIRECTORIES", h.root().parent().unwrap())
        .env("TERM", "xterm-256color")
        .env("TMUX_TMPDIR", tmp.path())
        .current_dir(h.repo())
        .output()
        .unwrap();
    assert!(output.status.success(), "stdout: {}\nstderr: {}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}
