//! Automatic enlistment (`zygo_workspace::enlist`, automatic enlistment design E§5): a session in a repository is a
//! direct member (a member with no pane) of the workspace of that repository. Every state folder is in a `TempDir`. No
//! test runs tmux: each tmux program path names no file, so a tmux call would fail the test.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use tempfile::TempDir;
use zygo_config::SyncOff;
use zygo_core::ids::valid_member_name;
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_work::repo::checkout;
use zygo_workspace::admin;
use zygo_workspace::enlist::{self, member_slug, name_candidates, Enlisted, JoinError};
use zygo_workspace::identity::{valid_pane_key, workspace_id};
use zygo_workspace::mail::wake::{self, Outcome, RealProbe};
mod mail_send;
use zygo_workspace::mail::{mail_dir, store as mail_store, sync_for_workspace};
use zygo_workspace::mux;
use zygo_workspace::state::{MemberRecord, MemberState, Pane, PaneKind, Phase, Store};

const S5: Duration = Duration::from_secs(5);
const SID: &str = "01M8AAAAAAAAAAAAAAAAAAAAK1";
const SID2: &str = "01M8AAAAAAAAAAAAAAAAAAAAK2";
const SID3: &str = "01M8AAAAAAAAAAAAAAAAAAAAK3";
const PANE: &str = "kaaaaaaaa";
/// The built-in `[mail] keep`.
const KEEP: Duration = Duration::from_secs(30 * 86_400);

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
fn try_join(p: &Paths, cwd: &Path, session: &str, name: Option<&str>) -> Result<Enlisted, JoinError> {
    let co = checkout(cwd, std::time::Instant::now() + S5).unwrap();
    enlist::join(p, &co.top, &co.common_dir, session, agent(), name, S5, KEEP)
}

fn join(p: &Paths, cwd: &Path, session: &str) -> Enlisted {
    try_join(p, cwd, session, None).unwrap()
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

fn send(p: &Paths, store: &Store, from: Option<&str>, to: &str, subject: &str) {
    let ws = store.read().unwrap().unwrap();
    let r = mail_send::send(p, &ws, from, to, subject, "the body", &zygo_config::MailConfig::default(), SystemTime::now()).unwrap();
    assert_eq!((r.sent.len(), r.refused.len()), (1, 0));
}

#[test] // E AU3, E AU4: no state: the state is created with no tmux session, and the member has no pane
fn enlist_new_state_is_down_with_no_tmux_field_and_passes_the_read_check() {
    assert_eq!((enlist::LOCK_WAIT, enlist::WAIT), (Duration::from_secs(5), Duration::from_secs(2)));
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let _live = live_session(&p, SID);
    let e = join(&p, &root, SID);
    assert_eq!(e.ws_id, workspace_id(&root.join(".git")));
    assert!(valid_pane_key(&e.key), "{}", e.key);
    assert_eq!(e.name.as_deref(), Some("app"));
    let ws = Store::open(&p, &e.ws_id).read().unwrap().unwrap();
    assert_eq!((ws.name.as_str(), ws.tmux_session.as_str(), ws.phase), ("app", "zygo-app", Phase::Down));
    assert_eq!((ws.tmux_socket.clone(), ws.main_root.clone(), ws.common_dir.clone()), (None, root.clone(), root.join(".git")));
    assert!(ws.panes.is_empty() && ws.windows.is_empty());
    assert!(ws.auto_enlisted);
    assert_eq!((ws.version, ws.id.as_str(), ws.loadout.as_str()), (zygo_workspace::state::VERSION, e.ws_id.as_str(), ""));
    assert_ne!(ws.phase_since, 0);
    let m = &ws.members[&e.key];
    assert!(m.direct && m.name_derived);
    assert_eq!((m.state, m.zygo_session.as_deref(), m.name.as_deref(), m.launch.kind), (MemberState::Running, Some(SID), Some("app"), agent()));
    assert!(m.launch.args.is_empty()); // E AU12: no argument of the launch
                                       // `zygo workspace` with the session environment, and from the folder: the status, with the member.
    for by_env in [Some(std::ffi::OsStr::new(&e.ws_id)), None] {
        let s = admin::status(&p, &root, by_env).unwrap();
        assert_eq!(s, format!("workspace app: down\n{} claude-code running - direct", e.key));
    }
    // `zygo ls`: the row, with no pane agent, one direct member.
    let rows = admin::list(&p, &no_tmux(t.path()));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].agents, Some((0, 0, 0)));
    assert_eq!(rows[0].direct, Some(1));
    // E AU8: no pane launcher is live, so `up`, `down`, `ls`, `attach` and the repair do not see one; `ws forget` does.
    let store = Store::open(&p, &e.ws_id);
    assert_eq!(store.live_launcher(&ws), None);
    assert_eq!(store.live_member(&ws), Some(e.key.clone()));
}

#[test] // OP2: the main checkout and a linked worktree are one workspace; two sessions have two names and two mailboxes
fn enlist_a_linked_worktree_joins_the_workspace_of_the_main_checkout() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    git(&root, &["worktree", "add", "-q", "-b", "side", ".claude/worktrees/phase-5"]);
    let side = root.join(".claude/worktrees/phase-5");
    let (_l1, _l2) = (live_session(&p, SID), live_session(&p, SID2));
    let a = join(&p, &side, SID);
    let b = join(&p, &root, SID2);
    assert_eq!(a.ws_id, b.ws_id);
    assert_eq!((a.name.as_deref(), b.name.as_deref()), (Some("phase-5"), Some("app")));
    assert_ne!(a.key, b.key);
    let store = Store::open(&p, &a.ws_id);
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.main_root, root);
    assert_eq!(ws.members.len(), 2);
    // Mail from `b` to the name of `a` is in the mailbox of `a` only.
    send(&p, &store, Some(&b.key), "phase-5", "hello");
    let md = mail_dir(&p, &a.ws_id);
    let got = mail_store::list(&md, &a.key).unwrap();
    assert_eq!(got.iter().map(|s| (s.from.as_str(), s.subject.as_str())).collect::<Vec<_>>(), [("app", "hello")]);
    assert!(mail_store::list(&md, &b.key).unwrap().is_empty());
    assert_eq!((mail_store::unread(&md, &a.key).unwrap(), mail_store::unread(&md, &b.key).unwrap()), (1, 0));
    // E§5.7: the wake of a direct member is `NoPane` before any tmux call (the program does not exist) and any log line.
    let mux = mux::open(no_tmux(t.path()), None);
    assert_eq!(wake::wake(&store, &ws, &mux, &a.key, Duration::ZERO, &RealProbe, S5), Outcome::NoPane);
    assert!(!store.dir().join("errors.log").exists());
    // E§5.5: the end of `b`, which has no unread mail: its record and its maildir go.
    enlist::leave(&p, &b, SID2).unwrap();
    assert_eq!(store.read().unwrap().unwrap().members.keys().collect::<Vec<_>>(), [&a.key]);
    assert!(!md.join(&b.key).exists());
    // The end of `a`, which has unread mail: the record stays `ended` with its mailbox.
    enlist::leave(&p, &a, SID).unwrap();
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members[&a.key].state, MemberState::Ended);
    assert_eq!(mail_store::unread(&md, &a.key).unwrap(), 1);
    // E§5.3: the next session in that worktree takes the name and the key, so it gets the mail.
    drop(_l1);
    let _l3 = live_session(&p, SID3);
    let c = join(&p, &side, SID3);
    assert_eq!((c.key.as_str(), c.name.as_deref()), (a.key.as_str(), Some("phase-5")));
    let ws = store.read().unwrap().unwrap();
    assert_eq!((ws.members[&c.key].state, ws.members[&c.key].zygo_session.as_deref()), (MemberState::Running, Some(SID3)));
    assert_eq!(mail_store::unread(&md, &c.key).unwrap(), 1);
}

#[test] // E§5.3: two sessions in one folder have two names: the second gets `-2`
fn enlist_choose_passes_over_a_live_direct_name() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let (_l1, _l2, _l3) = (live_session(&p, SID), live_session(&p, SID2), live_session(&p, SID3));
    let a = join(&p, &root, SID);
    let b = join(&p, &root, SID2);
    let c = join(&p, &root, SID3);
    assert_eq!((a.name.as_deref(), b.name.as_deref(), c.name.as_deref()), (Some("app"), Some("app-2"), Some("app-3")));
    let ws = Store::open(&p, &a.ws_id).read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 3);
}

#[test] // E§5.6: the sweep at a join removes a stale record with no unread mail; a pane member stays
fn enlist_sweep_removes_a_stale_record_with_no_unread_mail() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    git(&root, &["worktree", "add", "-q", "-b", "side", "side"]);
    // SID has no live session folder: its launcher is dead. Its maildir exists and holds no unread mail.
    let a = join(&p, &root, SID);
    let store = Store::open(&p, &a.ws_id);
    send(&p, &store, None, "app", "s");
    let md = mail_dir(&p, &a.ws_id);
    assert_eq!(mail_store::read(&md, &a.key, 10).unwrap().len(), 1);
    assert!(md.join(&a.key).is_dir());
    // A member of a pane, not live: the sweep does not touch it.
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
    // The next launch, in another worktree, succeeds and sweeps the stale record with its maildir.
    let _live = live_session(&p, SID2);
    let b = join(&p, &root.join("side"), SID2);
    assert_eq!(b.name.as_deref(), Some("side"));
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 2);
    assert!(ws.members.contains_key(PANE) && ws.members.contains_key(&b.key) && !ws.members.contains_key(&a.key));
    assert!(!md.join(&a.key).exists());
    // A leave of the dead session after that changes nothing; a leave with another session id removes no record.
    enlist::leave(&p, &a, SID).unwrap();
    enlist::leave(&p, &b, SID).unwrap();
    assert_eq!(store.read().unwrap().unwrap(), ws);
}

#[test] // E§5.6: a stale record with unread mail stays, `ended`, with its mailbox, also after a sweep
fn enlist_sweep_keeps_a_stale_record_with_unread_mail_as_ended() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    git(&root, &["worktree", "add", "-q", "-b", "side", "side"]);
    let a = join(&p, &root, SID); // dead: no session folder
    let store = Store::open(&p, &a.ws_id);
    send(&p, &store, None, "app", "kept");
    let _live = live_session(&p, SID2);
    let b = join(&p, &root.join("side"), SID2);
    let ws = store.read().unwrap().unwrap();
    assert_eq!((ws.members[&a.key].state, ws.members[&b.key].state), (MemberState::Ended, MemberState::Running));
    assert_eq!(mail_store::unread(&mail_dir(&p, &a.ws_id), &a.key).unwrap(), 1);
}

#[test] // E AU5, E§5.3: `--name` is the name; a name that a pane member or a running direct member holds stops the launch
fn enlist_choose_refuses_a_held_explicit_name() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let (_l1, _l2) = (live_session(&p, SID), live_session(&p, SID2));
    let a = try_join(&p, &root, SID, Some("elena")).unwrap();
    assert_eq!(a.name.as_deref(), Some("elena"));
    let store = Store::open(&p, &a.ws_id);
    let m = store.read().unwrap().unwrap().members[&a.key].clone();
    assert!(m.direct && !m.name_derived);
    store
        .update(S5, &mut |ws| {
            let mut m = MemberRecord::new(agent());
            m.name = Some("lead".into());
            ws.members.insert(PANE.into(), m);
            Ok(())
        })
        .unwrap();
    let before = store.read().unwrap().unwrap();
    assert_eq!(
        try_join(&p, &root, SID2, Some("elena")),
        Err(JoinError::NameHeld(format!("zygo: name elena belongs to a running session ({}); nothing started", a.key)))
    );
    assert_eq!(try_join(&p, &root, SID2, Some("lead")), Err(JoinError::NameHeld(format!("zygo: name lead belongs to pane {PANE}; nothing started"))));
    assert_eq!(store.read().unwrap().unwrap(), before);
    // A derived name passes over a name that a pane member holds.
    store
        .update(S5, &mut |ws| {
            ws.members.get_mut(PANE).unwrap().name = Some("app".into());
            Ok(())
        })
        .unwrap();
    assert_eq!(join(&p, &root, SID2).name.as_deref(), Some("app-2"));
}

#[test] // E§5.2: a state that `zygo up` wrote: the join adds the member and changes nothing else
fn enlist_join_keeps_an_existing_state() {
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
    assert!(after.members.remove(&e.key).is_some_and(|m| m.direct));
    assert_eq!(after, before);
    assert!(!after.auto_enlisted);
}

#[test] // E§5.3, M§6: the member slug and the candidates; every name that a join takes is a valid member name
fn enlist_slug_table() {
    assert_eq!(member_slug("Phase-5"), "phase-5");
    assert_eq!(member_slug("my repo"), "my-repo");
    assert_eq!(member_slug("2026-plan"), "w-2026-plan");
    assert_eq!(member_slug("---"), "session");
    // 40 characters; character 32 is `-`: cut to 32, then no `-` at the end
    assert_eq!(member_slug(&format!("{}-{}", "a".repeat(31), "b".repeat(8))), "a".repeat(31));
    assert_eq!(member_slug("phase-5"), "phase-5");
    assert_eq!(member_slug("My Repo"), "my-repo");
    assert_eq!(member_slug("9lives"), "w-9lives");
    assert_eq!(member_slug(""), "session");
    assert_eq!(member_slug("--"), "session");
    assert_eq!(member_slug(&"a".repeat(40)), "a".repeat(32));
    let c = name_candidates("zygo");
    assert_eq!((c.len(), c[0].as_str(), c[1].as_str(), c[98].as_str()), (99, "zygo", "zygo-2", "zygo-99"));
    // `zygo` is reserved (M§6), so the first valid candidate is `zygo-2`.
    assert_eq!(c.iter().find(|n| valid_member_name(n)).map(String::as_str), Some("zygo-2"));
    let long = name_candidates(&"a".repeat(40));
    assert_eq!((long[1].clone(), long[98].clone()), (format!("{}-2", "a".repeat(30)), format!("{}-99", "a".repeat(29))));
    for folder in ["all", "cli", "kaaaaaaaa", "-", "Ünï", "app"] {
        let c = name_candidates(folder);
        assert!(c.iter().all(|n| n.len() <= 32), "{folder}");
        assert!(c[1..].iter().all(|n| valid_member_name(n)), "{folder}: {c:?}");
    }
}

#[test] // E§5.3, M§6: `zygo` is reserved, so the main checkout `zygo` gives `zygo-2`
fn enlist_choose_passes_over_a_reserved_name() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "zygo");
    let _live = live_session(&p, SID);
    assert_eq!(join(&p, &root, SID).name.as_deref(), Some("zygo-2"));
}

#[test] // E§5.3: a candidate that no record has: the name, with a new key
fn enlist_choose_takes_the_free_base() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let _live = live_session(&p, SID);
    let e = join(&p, &root, SID);
    assert_eq!(e.name.as_deref(), Some("app"));
    assert!(valid_pane_key(&e.key), "{}", e.key);
    let ws = Store::open(&p, &e.ws_id).read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 1);
    let m = &ws.members[&e.key];
    assert_eq!((m.name.as_deref(), m.name_derived, m.direct), (Some("app"), true, true));
}

#[test] // E§5.3 "Held": the name of a pane, and the name of a pane member record whose launcher is not live
fn enlist_choose_passes_over_a_pane_member_name() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let (_l1, _l2) = (live_session(&p, SID), live_session(&p, SID2));
    let a = try_join(&p, &root, SID, Some("seed")).unwrap();
    Store::open(&p, &a.ws_id)
        .update(S5, &mut |ws| {
            ws.panes.push(Pane { key: PANE.into(), kind: PaneKind::Agent(agent()), name: Some("app".into()), ..Pane::default() });
            let mut m = MemberRecord::new(agent());
            m.name = Some("app-2".into());
            ws.members.insert("kaaaaaaab".into(), m);
            Ok(())
        })
        .unwrap();
    assert_eq!(join(&p, &root, SID2).name.as_deref(), Some("app-3"));
}

/// A stale direct record with one unread message (so the sweep keeps it) and a field of its old session; then a new
/// session with the same name. `name`: the `--name` of both launches.
fn takes_a_stale_record(name: Option<&str>, expect: &str, derived: bool) {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let a = try_join(&p, &root, SID, name).unwrap(); // no session folder: the launcher is not live
    let store = Store::open(&p, &a.ws_id);
    send(&p, &store, None, expect, "kept");
    store
        .update(S5, &mut |ws| {
            ws.members.get_mut(&a.key).unwrap().agent_session = Some("old".into());
            Ok(())
        })
        .unwrap();
    let _live = live_session(&p, SID2);
    let b = try_join(&p, &root, SID2, name).unwrap();
    assert_eq!((b.key.as_str(), b.name.as_deref()), (a.key.as_str(), Some(expect)));
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 1);
    let m = &ws.members[&b.key];
    // The record is new: no field of the old session stays.
    assert_eq!((m.state, m.zygo_session.as_deref(), m.agent_session.as_deref()), (MemberState::Running, Some(SID2), None));
    assert_eq!((m.direct, m.name_derived, m.name.as_deref()), (true, derived, Some(expect)));
    // The mailbox goes with the key.
    assert_eq!(mail_store::unread(&mail_dir(&p, &a.ws_id), &b.key).unwrap(), 1);
}

#[test] // E§5.3: a candidate that a stale record has: the name and the key of that record
fn enlist_choose_takes_the_key_of_a_stale_record() {
    takes_a_stale_record(None, "app", true);
}

#[test] // E§5.3: `--name` with a name that a stale record has is not held
fn enlist_choose_explicit_name_takes_a_stale_record() {
    takes_a_stale_record(Some("elena"), "elena", false);
}

#[test] // E§5.3: the base and `-2` to `-99` are all held: the member has no name
fn enlist_choose_gives_no_name_after_99() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let (_l1, _l2) = (live_session(&p, SID), live_session(&p, SID2));
    let a = try_join(&p, &root, SID, Some("seed")).unwrap();
    let store = Store::open(&p, &a.ws_id);
    store
        .update(S5, &mut |ws| {
            for (i, n) in name_candidates("app").into_iter().enumerate() {
                let mut m = MemberRecord::new(agent()); // a pane member record
                m.name = Some(n);
                ws.members.insert(format!("kaaaaaa{}{}", (b'a' + (i / 26) as u8) as char, (b'a' + (i % 26) as u8) as char), m);
            }
            Ok(())
        })
        .unwrap();
    let b = join(&p, &root, SID2);
    assert_eq!(b.name, None);
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 101);
    let m = &ws.members[&b.key];
    assert_eq!((m.name.as_deref(), m.name_derived, m.direct), (None, false, true));
}

#[test] // E§5.2, E AU11: a state that cannot be read is not changed, and the join gives the reason
fn enlist_join_refuses_a_state_that_cannot_be_read() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let id = workspace_id(&root.join(".git"));
    let dir = p.workspaces_dir().join(&id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("workspace.json"), "{").unwrap();
    assert!(matches!(try_join(&p, &root, SID, None), Err(JoinError::Failed(_))));
    assert!(matches!(try_join(&p, &root, SID, Some("elena")), Err(JoinError::Failed(_))));
    assert_eq!(fs::read(dir.join("workspace.json")).unwrap(), b"{");
}

#[test] // E AU13, S-G6: a state that a launch made does not sync until `zygo up` or `zygo mail sync` confirms it
fn enlist_sync_for_workspace_is_unconfirmed_for_an_enlisted_state() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let _live = live_session(&p, SID);
    let e = join(&p, &root, SID);
    let store = Store::open(&p, &e.ws_id);
    let mut ws = store.read().unwrap().unwrap();
    assert!(ws.auto_enlisted);
    // No sync key: not on, as for every workspace.
    let off = zygo_config::Config::default();
    assert_eq!(sync_for_workspace(&off, &ws).err(), Some(SyncOff::NotOn));
    // The sync key of a workspace with this name: off until a person confirms the state.
    let mut on = zygo_config::Config::default();
    on.mail.host = Some("box".into());
    on.mail.workspace.entry("app".into()).or_default().sync = Some("zygo/mail".into());
    assert_eq!(sync_for_workspace(&on, &ws).err(), Some(SyncOff::Unconfirmed));
    ws.auto_enlisted = false;
    assert!(sync_for_workspace(&on, &ws).is_ok());
}

#[test] // `[mail] keep`: mail older than the keep age does not pass to the session that takes a stale record's mailbox
fn enlist_old_mail_of_a_stale_record_is_not_handed_over() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    git(&root, &["worktree", "add", "-q", "-b", "side", "side"]);
    git(&root, &["worktree", "add", "-q", "-b", "third", "third"]);
    let cfg = zygo_config::MailConfig::default();
    let old = SystemTime::now() - Duration::from_secs(40 * 86_400);
    // Two dead sessions: `a` with one old and one new message, `b` with one old message only.
    let a = join(&p, &root, SID);
    let store = Store::open(&p, &a.ws_id);
    let post = |to: &str, subject: &str, at: SystemTime| {
        let ws = store.read().unwrap().unwrap();
        let r = mail_send::send(&p, &ws, None, to, subject, "the body", &cfg, at).unwrap();
        assert_eq!((r.sent.len(), r.refused.len()), (1, 0));
    };
    post("app", "old", old);
    post("app", "new", SystemTime::now());
    let b = join(&p, &root.join("side"), SID2);
    post("side", "old", old);
    let md = mail_dir(&p, &a.ws_id);
    // The sweep at the join of `b` already deleted the old message of `a`.
    assert_eq!((mail_store::unread(&md, &a.key).unwrap(), mail_store::unread(&md, &b.key).unwrap()), (1, 1));
    // A new session in the main checkout takes the key of `a` and sees only the new message.
    let _live = live_session(&p, SID3);
    let c = join(&p, &root, SID3);
    assert_eq!((c.key.as_str(), c.name.as_deref()), (a.key.as_str(), Some("app")));
    let got = mail_store::list(&md, &c.key).unwrap();
    assert_eq!(got.iter().map(|s| s.subject.as_str()).collect::<Vec<_>>(), ["new"]);
    // All mail of `b` was older: its record and its maildir are gone.
    let ws = store.read().unwrap().unwrap();
    assert!(!ws.members.contains_key(&b.key) && !md.join(&b.key).exists());
}

#[test] // `zygo up`: a pane name that a live direct member holds refuses the plan with one line
fn enlist_up_refuses_a_pane_name_that_a_live_direct_member_holds() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let _live = live_session(&p, SID);
    let a = try_join(&p, &root, SID, Some("lead")).unwrap();
    let dead = try_join(&p, &root, SID2, Some("review")).unwrap(); // no live session folder
    let store = Store::open(&p, &a.ws_id);
    let ws = store.read().unwrap().unwrap();
    let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let line = |n: &str, k: &str| {
        format!(
            "zygo: loadout pane name {n} is the name of session {k} of this workspace; rename it with zygo ws name {k} <new name>, or end that session, or run zygo ws forget-pane {k} when it has ended"
        )
    };
    assert_eq!(zygo_workspace::up::direct_name_clash(&store, &ws, &names(&["worker", "lead"])), Some(line("lead", &a.key)));
    // E§5.8: the name of a direct record whose launcher is not live refuses too, with its key.
    assert_eq!(zygo_workspace::up::direct_name_clash(&store, &ws, &names(&["worker", "review"])), Some(line("review", &dead.key)));
    assert!(ws.members.contains_key(&dead.key));
    // A free name: no refusal.
    assert_eq!(zygo_workspace::up::direct_name_clash(&store, &ws, &names(&["worker"])), None);
    // A pane member with that name is not a direct member: `up` keeps its own rules for it.
    let mut ws2 = ws.clone();
    ws2.members.get_mut(&a.key).unwrap().direct = false;
    assert_eq!(zygo_workspace::up::direct_name_clash(&store, &ws2, &names(&["lead"])), None);
}

#[test] // the guard of `join`: with `mail/lock` not taken there is no sweep, and no stale record gives its key
fn enlist_join_does_not_take_a_stale_key_while_mail_lock_is_held() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let a = join(&p, &root, SID); // no session folder: the launcher is not live
    let store = Store::open(&p, &a.ws_id);
    send(&p, &store, None, "app", "kept");
    let before = store.read().unwrap().unwrap().members[&a.key].clone();
    let lock = fs::OpenOptions::new().read(true).write(true).open(store.dir().join("mail/lock")).unwrap();
    fs4::FileExt::try_lock(&lock).unwrap();
    let (_l2, _l3) = (live_session(&p, SID2), live_session(&p, SID3));
    let co = checkout(&root, std::time::Instant::now() + S5).unwrap();
    // The bound of `mail/lock` is zero, so the join does not wait for the held lock.
    let b = enlist::join_within(&p, &co.top, &co.common_dir, SID2, agent(), None, S5, KEEP, Duration::ZERO).unwrap();
    assert_ne!(b.key, a.key);
    assert_eq!(b.name.as_deref(), Some("app-2"));
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 2);
    // No sweep: the stale record is as it was.
    assert_eq!(ws.members[&a.key], before);
    // `--name` with the name of the stale record is refused, as today.
    assert!(matches!(
        enlist::join_within(&p, &co.top, &co.common_dir, SID3, agent(), Some("app"), S5, KEEP, Duration::ZERO),
        Err(JoinError::NameHeld(_))
    ));
    drop(lock);
    // With `mail/lock` free, the next join takes the key and the name of the stale record.
    let c = join(&p, &root, SID3);
    assert_eq!((c.key.as_str(), c.name.as_deref()), (a.key.as_str(), Some("app")));
}

const WS: &str = "0123456789abcdef";
/// Unix seconds: the time of the oldest message of the sweep tests.
const T0: u64 = 1_700_000_000;

/// A state `app` (phase `down`, no pane) with these member records.
fn state(p: &Paths, members: &[(&str, MemberRecord)]) -> Store {
    let store = Store::open(p, WS);
    store
        .update(S5, &mut |ws| {
            ws.name = "app".into();
            ws.tmux_session = "zygo-app".into();
            ws.members = members.iter().map(|(k, m)| (k.to_string(), m.clone())).collect();
            Ok(())
        })
        .unwrap();
    store
}

/// The record of a direct member `name` of the zygo session `session`, state `running`.
fn direct(session: &str, name: &str) -> MemberRecord {
    let mut m = MemberRecord::new(agent());
    m.direct = true;
    m.state = MemberState::Running;
    m.zygo_session = Some(session.into());
    m.name = Some(name.into());
    m
}

/// One message to `to`, sent at the unix second `at`.
fn post(p: &Paths, store: &Store, to: &str, at: u64) {
    let ws = store.read().unwrap().unwrap();
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(at);
    let r = mail_send::send(p, &ws, None, to, "s", "the body", &zygo_config::MailConfig::default(), at).unwrap();
    assert_eq!((r.sent.len(), r.refused.len()), (1, 0));
}

#[test] // E§5.6: "older than keep" is by the time of the file name; a record with no maildir has no unread mail
fn enlist_sweep_removes_a_stale_record_whose_unread_mail_is_older_than_keep() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    // No session folder: each launcher is not live.
    let store = state(&p, &[("kaaaaaaab", direct(SID, "old")), ("kaaaaaaac", direct(SID2, "edge")), ("kaaaaaaad", direct(SID3, "none"))]);
    post(&p, &store, "old", T0); // age at the sweep: keep + 1 s
    post(&p, &store, "edge", T0 + 1); // age at the sweep: keep, which is not older
    let md = mail_dir(&p, WS);
    let now = T0 + KEEP.as_secs() + 1;
    assert_eq!(enlist::sweep(&store, &p.sessions_dir, KEEP, now, S5), ["kaaaaaaab", "kaaaaaaad"]);
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.keys().map(String::as_str).collect::<Vec<_>>(), ["kaaaaaaac"]);
    assert_eq!(ws.members["kaaaaaaac"].state, MemberState::Ended);
    assert!(!md.join("kaaaaaaab").exists());
    assert_eq!(mail_store::unread(&md, "kaaaaaaac").unwrap(), 1);
    // A second sweep at the same time removes nothing.
    assert!(enlist::sweep(&store, &p.sessions_dir, KEEP, now, S5).is_empty());
    assert_eq!(store.read().unwrap().unwrap(), ws);
}

#[test] // E§5.6: never a pane member record, never a record whose launcher is live; no state: nothing is made
fn enlist_sweep_does_not_change_pane_members_or_live_direct_members() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let _live = live_session(&p, SID);
    let mut pane = MemberRecord::new(agent()); // a pane member record, launcher not live, no mail
    pane.state = MemberState::Resumable;
    pane.zygo_session = Some(SID2.into());
    pane.name = Some("lead".into());
    let store = state(&p, &[(PANE, pane), ("kaaaaaaab", direct(SID, "app"))]);
    let before = store.read().unwrap().unwrap();
    assert!(enlist::sweep(&store, &p.sessions_dir, KEEP, T0, S5).is_empty());
    assert_eq!(store.read().unwrap().unwrap(), before);
    let none = Store::open(&p, "fedcba9876543210");
    assert!(enlist::sweep(&none, &p.sessions_dir, KEEP, T0, S5).is_empty());
    assert!(!none.dir().exists());
}

#[test] // E§5.6: a `mail/lock` that is not taken skips the sweep. The bound is zero, so the test waits for nothing.
fn enlist_sweep_does_nothing_while_mail_lock_is_held() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let store = state(&p, &[("kaaaaaaab", direct(SID, "app"))]); // not live, no mail
    let before = store.read().unwrap().unwrap();
    fs::create_dir_all(store.dir().join("mail")).unwrap();
    let f = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(store.dir().join("mail/lock")).unwrap();
    // FileLock unlocks before the close: a child of a parallel test can hold a copy of the
    // descriptor, and a close alone then leaves the flock held (zygo-core file_lock.rs).
    let lock = zygo_core::file_lock::FileLock::try_lock(f, zygo_core::file_lock::Mode::Exclusive).unwrap();
    assert!(enlist::sweep(&store, &p.sessions_dir, KEEP, T0, Duration::ZERO).is_empty());
    assert_eq!(store.read().unwrap().unwrap(), before);
    drop(lock); // unlock, then close
    assert_eq!(enlist::sweep(&store, &p.sessions_dir, KEEP, T0, Duration::ZERO), ["kaaaaaaab"]);
    assert!(store.read().unwrap().unwrap().members.is_empty());
}

#[test] // a `now` that `SystemTime` cannot hold: no panic, no change, no removed key
fn enlist_sweep_with_a_time_outside_the_range_changes_nothing() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let store = state(&p, &[("kaaaaaaab", direct(SID, "app"))]); // not live, no mail
    let before = store.read().unwrap().unwrap();
    assert!(enlist::sweep(&store, &p.sessions_dir, KEEP, u64::MAX, S5).is_empty());
    assert_eq!(store.read().unwrap().unwrap(), before);
}
