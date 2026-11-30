//! Automatic enlistment (`zygo_workspace::enlist`): a session in a repository is a member with no pane of the
//! workspace of that repository. Every state folder is in a `TempDir`. No test runs tmux: each tmux program path names
//! no file, so a tmux call would fail the test.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use tempfile::TempDir;
use zygo_core::ids::valid_member_name;
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_work::repo::checkout;
use zygo_workspace::admin;
use zygo_workspace::enlist::{self, default_name, Enlisted};
use zygo_workspace::identity::{valid_pane_key, workspace_id};
use zygo_workspace::mail::wake::{self, Outcome, RealProbe};
use zygo_workspace::mail::{self, mail_dir, store as mail_store};
use zygo_workspace::mux::tmux::Tmux;
use zygo_workspace::state::{MemberRecord, MemberState, Pane, PaneKind, Phase, Store};

const S5: Duration = Duration::from_secs(5);
const SID: &str = "01M8AAAAAAAAAAAAAAAAAAAAK1";
const SID2: &str = "01M8AAAAAAAAAAAAAAAAAAAAK2";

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

/// `<parent>/<name>`: a repository on `main` with one commit; returns the canonical path.
fn repo(parent: &Path, name: &str) -> PathBuf {
    fs::create_dir_all(parent).unwrap();
    git(parent, &["init", "-q", "-b", "main", name]);
    git(&parent.join(name), &["commit", "-q", "--allow-empty", "-m", "a"]);
    parent.join(name).canonicalize().unwrap()
}

fn agent() -> Agent {
    "claude-code".parse().unwrap()
}

/// `enlist::join` as the launcher calls it: the top level and the common dir of `checkout(cwd)`.
fn join(p: &Paths, cwd: &Path, session: &str) -> Enlisted {
    let co = checkout(cwd, std::time::Instant::now() + S5).unwrap();
    enlist::join(p, &co.top, &co.common_dir, session, agent(), S5).unwrap()
}

/// A live session `<sessions_dir>/<id>`: `token` and a held `pid` lock, which lasts as long as the returned file.
fn live_session(p: &Paths, id: &str) -> fs::File {
    let dir = p.sessions_dir.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("token"), "t").unwrap();
    let f = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join("pid")).unwrap();
    fs4::FileExt::try_lock(&f).unwrap();
    f
}

/// A tmux program that does not exist: a call fails.
fn no_tmux(t: &Path) -> PathBuf {
    t.join("no-such-tmux")
}

#[test] // no state: the state is created with no tmux session, and the member has no pane
fn join_creates_the_state_and_a_member_with_no_pane() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let _live = live_session(&p, SID);
    let e = join(&p, &root, SID);
    assert_eq!(e.ws_id, workspace_id(&root.join(".git")));
    assert!(valid_pane_key(&e.key), "{}", e.key);
    assert_eq!(e.name, "app");
    let ws = Store::open(&p, &e.ws_id).read().unwrap().unwrap();
    assert_eq!((ws.name.as_str(), ws.tmux_session.as_str(), ws.phase), ("app", "zygo-app", Phase::Down));
    assert_eq!((ws.tmux_socket.clone(), ws.main_root.clone(), ws.common_dir.clone()), (None, root.clone(), root.join(".git")));
    assert!(ws.panes.is_empty() && ws.windows.is_empty());
    let m = &ws.members[&e.key];
    assert!(m.no_pane);
    assert_eq!((m.state, m.zygo_session.as_deref(), m.name.as_deref(), m.launch.kind), (MemberState::Running, Some(SID), Some("app"), agent()));
    // `zygo workspace` with the session environment, and from the folder: the status, with the member.
    for by_env in [Some(std::ffi::OsStr::new(&e.ws_id)), None] {
        let s = admin::status(&p, &root, by_env).unwrap();
        assert_eq!(s, format!("workspace app: down\n{} claude-code running -", e.key));
    }
    // `zygo ls`: one running agent, none saved, none detached.
    let rows = admin::list(&p, &no_tmux(t.path()));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].agents, Some((1, 0, 0)));
    // No pane launcher is live: `up`, `down` and the repair do not find the session of the member.
    let store = Store::open(&p, &e.ws_id);
    assert_eq!(store.live_launcher(&ws), None);
    assert_eq!(store.live_member(&ws), Some(e.key.clone()));
}

#[test] // the main checkout and a linked worktree are one workspace; two sessions have two names and two mailboxes
fn a_linked_worktree_joins_the_workspace_of_the_main_checkout() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    git(&root, &["worktree", "add", "-q", "-b", "side", ".claude/worktrees/phase-5"]);
    let side = root.join(".claude/worktrees/phase-5");
    let (_l1, _l2) = (live_session(&p, SID), live_session(&p, SID2));
    let a = join(&p, &side, SID);
    let b = join(&p, &root, SID2);
    assert_eq!(a.ws_id, b.ws_id);
    assert_eq!((a.name.as_str(), b.name.as_str()), ("phase-5", "app"));
    assert_ne!(a.key, b.key);
    let store = Store::open(&p, &a.ws_id);
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.main_root, root);
    assert_eq!(ws.members.len(), 2);
    // Mail from `b` to the name of `a` is in the mailbox of `a` only.
    let cfg = zygo_config::MailConfig::default();
    let r = mail::send(&p, &ws, Some(&b.key), "phase-5", "hello", "the body", &cfg, SystemTime::now()).unwrap();
    assert_eq!((r.sent.len(), r.refused.len()), (1, 0));
    let md = mail_dir(&p, &a.ws_id);
    let got = mail_store::list(&md, &a.key).unwrap();
    assert_eq!(got.iter().map(|s| (s.from.as_str(), s.subject.as_str())).collect::<Vec<_>>(), [("app", "hello")]);
    assert!(mail_store::list(&md, &b.key).unwrap().is_empty());
    assert_eq!((mail_store::unread(&md, &a.key).unwrap(), mail_store::unread(&md, &b.key).unwrap()), (1, 0));
    // The wake of an idle member with no pane is skipped: no tmux call (the program does not exist), no log line.
    let mux = Tmux::new(no_tmux(t.path()), None);
    assert_eq!(wake::wake(&store, &ws, &mux, &a.key, Duration::ZERO, &RealProbe, S5), Outcome::NoPane);
    assert!(!store.dir().join("errors.log").exists());
    // The end of `a`: its record and its maildir go; `b` stays.
    enlist::leave(&p, &a, SID).unwrap();
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.keys().collect::<Vec<_>>(), [&b.key]);
    assert!(!md.join(&a.key).exists());
}

#[test] // two sessions in one folder: the second name has the end of its session id
fn two_sessions_in_one_folder_have_different_names() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let (_l1, _l2) = (live_session(&p, SID), live_session(&p, SID2));
    let a = join(&p, &root, SID);
    let b = join(&p, &root, SID2);
    assert_eq!((a.name.as_str(), b.name.as_str()), ("app", "app-aak2"));
    let ws = Store::open(&p, &a.ws_id).read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 2);
}

#[test] // a record of a session that is not live (a killed launcher) goes at the next join; a pane member stays
fn a_stale_record_of_a_dead_session_goes_at_the_next_join() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    // SID has no live session folder: its launcher is dead.
    let a = join(&p, &root, SID);
    let store = Store::open(&p, &a.ws_id);
    // A member of a pane, not live: the join does not touch it.
    const PANE: &str = "kaaaaaaaa";
    store
        .update(S5, &mut |ws| {
            let mut m = MemberRecord::new(agent());
            m.state = MemberState::Resumable;
            m.name = Some("lead".into());
            ws.members.insert(PANE.into(), m);
            ws.panes.push(Pane { key: PANE.into(), kind: PaneKind::Agent(agent()), name: Some("lead".into()), ..Pane::default() });
            Ok(())
        })
        .unwrap();
    // Mail in the dead member's mailbox goes with its record.
    let ws = store.read().unwrap().unwrap();
    mail::send(&p, &ws, None, "app", "s", "b", &zygo_config::MailConfig::default(), SystemTime::now()).unwrap();
    let md = mail_dir(&p, &a.ws_id);
    assert!(md.join(&a.key).is_dir());
    let _live = live_session(&p, SID2);
    let b = join(&p, &root, SID2);
    assert_eq!(b.name, "app"); // the name of the dead member is free again
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.keys().map(String::as_str).collect::<Vec<_>>().len(), 2);
    assert!(ws.members.contains_key(PANE) && ws.members.contains_key(&b.key) && !ws.members.contains_key(&a.key));
    assert!(!md.join(&a.key).exists());
    // A leave of the dead session after that changes nothing.
    enlist::leave(&p, &a, SID).unwrap();
    assert_eq!(store.read().unwrap().unwrap().members.len(), 2);
    // A leave with another session id does not remove the record of `b`.
    enlist::leave(&p, &b, SID).unwrap();
    assert!(store.read().unwrap().unwrap().members.contains_key(&b.key));
}

#[test] // a state that `zygo up` wrote: the join adds the member and changes nothing else
fn join_keeps_an_existing_state() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let id = workspace_id(&root.join(".git"));
    let store = Store::open(&p, &id);
    store
        .update(S5, &mut |ws| {
            ws.name = "other".into();
            ws.tmux_session = "zygo-other".into();
            ws.main_root = root.clone();
            ws.common_dir = root.join(".git");
            ws.loadout = "solo".into();
            ws.phase = Phase::Up;
            ws.tmux_socket = Some(t.path().join("sock/s"));
            Ok(())
        })
        .unwrap();
    let before = store.read().unwrap().unwrap();
    let _live = live_session(&p, SID);
    let e = join(&p, &root, SID);
    let mut after = store.read().unwrap().unwrap();
    assert!(after.members.remove(&e.key).is_some_and(|m| m.no_pane));
    assert_eq!(after, before);
}

#[test] // M§6: every default name is a valid member name, also for a reserved or odd folder name
fn default_names_are_valid_member_names() {
    let free = |_: &str| false;
    assert_eq!(default_name("phase-5", SID, &free), "phase-5");
    assert_eq!(default_name("My Repo", SID, &free), "my-repo");
    assert_eq!(default_name("9lives", SID, &free), "s-9lives");
    // `zygo` is reserved (M§6): the end of the session id makes it a name.
    assert_eq!(default_name("zygo", SID, &free), "zygo-aak1");
    assert_eq!(default_name("", SID, &free), "ws");
    let long = "a".repeat(40);
    assert_eq!(default_name(&long, SID, &free), "a".repeat(32));
    assert_eq!(default_name(&long, SID, &|n| n == "a".repeat(32)), format!("{}-aak1", "a".repeat(27)));
    // The 4-character end is taken too: one character more.
    assert_eq!(default_name("app", SID, &|n| n == "app" || n == "app-aak1"), "app-aaak1");
    for folder in ["zygo", "all", "cli", "kaaaaaaaa", "-", "Ünï", &long] {
        let n = default_name(folder, SID, &free);
        assert!(valid_member_name(&n), "{folder} -> {n}");
    }
}

#[test] // outside a repository the launcher has no common dir and calls nothing; a state that cannot be read refuses
fn join_refuses_a_state_that_cannot_be_read() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let id = workspace_id(&root.join(".git"));
    let dir = p.workspaces_dir().join(&id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("workspace.json"), "{").unwrap();
    let co = checkout(&root, std::time::Instant::now() + S5).unwrap();
    assert!(enlist::join(&p, &co.top, &co.common_dir, SID, agent(), S5).is_err());
    assert_eq!(fs::read(dir.join("workspace.json")).unwrap(), b"{");
}
