//! Automatic enlistment (`zygo_workspace::enlist`, automatic enlistment design E§5): a session in a repository is a
//! direct member (a member with no pane) of the workspace of that repository. Every state folder is in a `TempDir`. No
//! test runs tmux: each tmux program path names no file, so a tmux call would fail the test.
#![cfg(unix)]

use std::collections::HashSet;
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
use zygo_workspace::enlist::{self, member_slug, name_candidates, Enlisted, Found, JoinError, JoinStart};
use zygo_workspace::identity::{valid_pane_key, workspace_id};
use zygo_workspace::names::{words, THEMES};
mod mail_send;
use zygo_workspace::mail::{mail_dir, store as mail_store};
use zygo_workspace::state::{MemberRecord, MemberState, Pane, PaneKind, Phase, Store, Workspace};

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

/// The derived names of the workspace `app` of the repository at `root`, in order.
fn app_names(root: &Path) -> Vec<String> {
    name_candidates("app", &workspace_id(&root.join(".git")))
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

fn assert_retained(md: &Path, subject: &str) {
    let entries: Vec<_> = fs::read_dir(md.join("retained"))
        .unwrap()
        .flat_map(|dir| fs::read_dir(dir.unwrap().path()).unwrap().map(|file| fs::read_to_string(file.unwrap().path()).unwrap()).collect::<Vec<_>>())
        .collect();
    assert_eq!(entries.len(), 1);
    assert!(entries[0].contains(subject));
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
    let name = app_names(&root).remove(0);
    assert_eq!(e.name.as_deref(), Some(name.as_str()));
    let ws = Store::open(&p, &e.ws_id).read().unwrap().unwrap();
    assert_eq!((ws.name.as_str(), ws.tmux_session.as_str(), ws.phase), ("app", "zygo-app", Phase::Down));
    assert_eq!((ws.tmux_socket.clone(), ws.main_root.clone(), ws.common_dir.clone()), (None, root.clone(), root.join(".git")));
    assert!(ws.panes.is_empty() && ws.windows.is_empty());
    assert!(ws.auto_enlisted);
    assert_eq!((ws.version, ws.id.as_str(), ws.loadout.as_str()), (zygo_workspace::state::VERSION, e.ws_id.as_str(), ""));
    assert_ne!(ws.phase_since, 0);
    let m = &ws.members[&e.key];
    assert!(m.direct && m.name_derived);
    assert_eq!(
        (m.state, m.zygo_session.as_deref(), m.name.as_deref(), m.launch.kind),
        (MemberState::Running, Some(SID), Some(name.as_str()), agent())
    );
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
    let names = app_names(&root);
    let a = join(&p, &side, SID);
    let b = join(&p, &root, SID2);
    assert_eq!(a.ws_id, b.ws_id);
    assert_eq!((a.name.as_deref(), b.name.as_deref()), (Some(names[0].as_str()), Some(names[1].as_str())));
    assert_ne!(a.key, b.key);
    let store = Store::open(&p, &a.ws_id);
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.main_root, root);
    assert_eq!(ws.members.len(), 2);
    // Mail from `b` to the name of `a` is in the mailbox of `a` only.
    send(&p, &store, Some(&b.key), &names[0], "hello");
    let md = mail_dir(&p, &a.ws_id);
    let got = mail_store::list(&md, &a.key).unwrap();
    assert_eq!(got.iter().map(|s| (s.from.as_str(), s.subject.as_str())).collect::<Vec<_>>(), [(names[1].as_str(), "hello")]);
    assert!(mail_store::list(&md, &b.key).unwrap().is_empty());
    assert_eq!((mail_store::unread(&md, &a.key).unwrap(), mail_store::unread(&md, &b.key).unwrap()), (1, 0));
    // E§5.5: the end of `b`, which has no unread mail: its record and its maildir go.
    enlist::leave(&p, &b, SID2).unwrap();
    assert_eq!(store.read().unwrap().unwrap().members.keys().collect::<Vec<_>>(), [&a.key]);
    assert!(!md.join(&b.key).exists());
    hooked(&store, &a.key, "conversation-a");
    // The end of `a` retains its unread mail privately.
    enlist::leave(&p, &a, SID).unwrap();
    let ws = store.read().unwrap().unwrap();
    assert!(!ws.members.contains_key(&a.key));
    assert_eq!(mail_store::unread(&md, &a.key).unwrap(), 0);
    // E§5.3: the next session in that worktree is a new identity; the mail stays with the record of `a`.
    drop(_l1);
    let _l3 = live_session(&p, SID3);
    let c = join(&p, &side, SID3);
    assert_ne!(c.key, a.key);
    assert_eq!(c.name.as_deref(), Some(names[2].as_str()));
    assert_eq!(mail_store::unread(&md, &c.key).unwrap(), 0);
    let resumed = join_with(&p, &side, SID, agent(), &["--resume", "conversation-a"], None);
    assert_eq!(mail_store::list(&md, &resumed.key).unwrap().iter().map(|m| m.subject.as_str()).collect::<Vec<_>>(), ["hello"]);
}

#[test] // E§5.3: two sessions in one folder have two names: the second gets the next word
fn enlist_choose_passes_over_a_live_direct_name() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let (_l1, _l2, _l3) = (live_session(&p, SID), live_session(&p, SID2), live_session(&p, SID3));
    let names = app_names(&root);
    let a = join(&p, &root, SID);
    let b = join(&p, &root, SID2);
    let c = join(&p, &root, SID3);
    assert_eq!(
        (a.name.as_deref(), b.name.as_deref(), c.name.as_deref()),
        (Some(names[0].as_str()), Some(names[1].as_str()), Some(names[2].as_str()))
    );
    assert!(names[..3].iter().all(|n| n.starts_with("app-")));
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
    send(&p, &store, None, &app_names(&root)[0], "s");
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
    assert_eq!(b.name.as_ref(), Some(&app_names(&root)[1])); // the name of the removed record is not given again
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
    let live = live_session(&p, SID);
    let a = join(&p, &root, SID);
    let store = Store::open(&p, &a.ws_id);
    hooked(&store, &a.key, "sweep-conversation");
    send(&p, &store, None, &app_names(&root)[0], "kept");
    drop(live);
    let _live = live_session(&p, SID2);
    let b = try_join(&p, &root.join("side"), SID2, Some("side")).unwrap(); // `--name`: not the stale name
    let ws = store.read().unwrap().unwrap();
    assert!(!ws.members.contains_key(&a.key));
    assert_eq!(ws.members[&b.key].state, MemberState::Running);
    let md = mail_dir(&p, &a.ws_id);
    assert_eq!(mail_store::unread(&md, &b.key).unwrap(), 0);
    let resumed = join_with(&p, &root, SID, agent(), &["--resume", "sweep-conversation"], None);
    assert_eq!(mail_store::list(&md, &resumed.key).unwrap().iter().map(|m| m.subject.as_str()).collect::<Vec<_>>(), ["kept"]);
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
    let names = app_names(&root);
    store
        .update(S5, &mut |ws| {
            ws.members.get_mut(PANE).unwrap().name = Some(names[0].clone());
            Ok(())
        })
        .unwrap();
    assert_eq!(join(&p, &root, SID2).name.as_ref(), Some(&names[1]));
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
    assert_eq!(std::mem::take(&mut after.name_next), 1);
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
}

#[test] // E§5.3: each theme: 100 or more words, `[a-z]`, at most 10 characters, none twice, none reserved or a command
fn enlist_word_tables() {
    const NOT_A_NAME: &str = "add all attach auth chat cli compact completions config decision doctor down gc guards help hook init
        kill learn list loadout ls mail marketplace mcp member models pass plan plugin plugins profile read redaction remove
        results restore run send serve session start status statusline stop transport units up update usage verbs verify
        watch work workspace ws zygo claude agy codex gemini opencode agent admin everyone nobody none";
    assert!(THEMES.len() >= 5);
    for (label, text) in THEMES {
        let w: Vec<&str> = text.split_ascii_whitespace().collect();
        assert!(w.len() >= 100, "{label}: {}", w.len());
        assert_eq!(w.iter().collect::<HashSet<_>>().len(), w.len(), "{label}");
        for x in w {
            assert!(!x.is_empty() && x.len() <= 10 && x.bytes().all(|c| c.is_ascii_lowercase()), "{label}: {x}");
            assert!(!NOT_A_NAME.split_ascii_whitespace().any(|n| n == x), "{label}: {x}");
        }
    }
}

#[test] // E§5.3: the theme and the order of the words come from the workspace id only
fn enlist_theme_and_order_are_fixed_by_the_workspace_id() {
    let ids: Vec<String> = (0..200).map(|i| format!("{i:016x}")).collect();
    let mut themes = HashSet::new();
    for id in &ids {
        let (label, w) = words(id);
        assert_eq!(words(id), (label, w.clone()));
        let table: Vec<&str> = THEMES.iter().find(|t| t.0 == label).unwrap().1.split_ascii_whitespace().collect();
        assert_eq!(w.iter().collect::<HashSet<_>>(), table.iter().collect::<HashSet<_>>());
        themes.insert(label);
    }
    assert_eq!(themes.len(), THEMES.len());
    // Two workspaces with one theme have two orders.
    let first = words(&ids[0]);
    let other = ids[1..].iter().map(|i| words(i)).find(|w| w.0 == first.0).unwrap();
    assert_ne!(first.1, other.1);
    // A fixed value: a change of the rule changes each later name, so it has to be on purpose.
    assert_eq!(name_candidates("zygo", "0123456789abcdef")[..3], ["zygo-yellow", "zygo-violet", "zygo-charcoal"]);
}

#[test] // E§5.3, M§6: `<workspace>-<word>`, then `-2` to `-99`; each valid, at most 32 characters, never the workspace
fn enlist_candidates_are_workspace_dash_word() {
    let id = "0123456789abcdef";
    let long = "a".repeat(40);
    let cut = format!("{}-{}", "a".repeat(20), "b".repeat(19));
    for ws in ["zygo", "app", "all", "kaaaaaaaa", "2026-plan", "-", long.as_str(), cut.as_str()] {
        let (_, w) = words(id);
        let c = name_candidates(ws, id);
        assert_eq!(c.len(), w.len() * 99, "{ws}");
        assert_eq!(c.iter().collect::<HashSet<_>>().len(), c.len(), "{ws}");
        for (i, n) in c.iter().enumerate() {
            let (word, round) = (w[i % w.len()], i / w.len() + 1);
            let tail = if round == 1 { format!("-{word}") } else { format!("-{word}-{round}") };
            assert!(valid_member_name(n) && n.len() <= 32 && !n.contains("--") && n != ws, "{ws}: {n}");
            // The workspace part is cut, never the word.
            let base = n.strip_suffix(&tail).unwrap_or_else(|| panic!("{ws}: {n} has no {tail}"));
            assert!(!base.is_empty() && member_slug(ws).starts_with(base), "{ws}: {n}");
        }
    }
    let word = words(id).1[0];
    assert_eq!(name_candidates("zygo", id)[0], format!("zygo-{word}"));
    assert_eq!(name_candidates(&long, id)[0], format!("{}-{word}", "a".repeat(31 - word.len())));
    assert!(name_candidates("2026-plan", id)[0].starts_with("w-2026-plan-"));
    // A workspace name that already ends in `-<word>` at 32 characters is not given as it is.
    let same = format!("{}-{word}", "a".repeat(31 - word.len()));
    assert!(!name_candidates(&same, id).contains(&same));
}

#[test] // E§5.3: the workspace `zygo` gives `zygo-<word>`, the next word to each later session
fn enlist_choose_derives_the_next_name_each_time() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "zygo");
    let names = name_candidates("zygo", &workspace_id(&root.join(".git")));
    for (sid, want) in [SID, SID2].into_iter().zip(&names) {
        let _live = live_session(&p, sid);
        let e = join(&p, &root, sid);
        assert_eq!(e.name.as_deref(), Some(want.as_str()));
        assert!(want.starts_with("zygo-"));
        enlist::leave(&p, &e, sid).unwrap();
    }
}

#[test] // E§5.3: a candidate that no record has: the name, with a new key
fn enlist_choose_takes_the_free_base() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let _live = live_session(&p, SID);
    let e = join(&p, &root, SID);
    let name = app_names(&root).remove(0);
    assert_eq!(e.name.as_deref(), Some(name.as_str()));
    assert!(valid_pane_key(&e.key), "{}", e.key);
    let ws = Store::open(&p, &e.ws_id).read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 1);
    let m = &ws.members[&e.key];
    assert_eq!((m.name.as_deref(), m.name_derived, m.direct), (Some(name.as_str()), true, true));
}

#[test] // E§5.3 "Held": the name of a pane, and the name of a pane member record whose launcher is not live
fn enlist_choose_passes_over_a_pane_member_name() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let (_l1, _l2) = (live_session(&p, SID), live_session(&p, SID2));
    let a = try_join(&p, &root, SID, Some("seed")).unwrap();
    let names = app_names(&root);
    Store::open(&p, &a.ws_id)
        .update(S5, &mut |ws| {
            ws.panes.push(Pane { key: PANE.into(), kind: PaneKind::Agent(agent()), name: Some(names[0].clone()), ..Pane::default() });
            let mut m = MemberRecord::new(agent());
            m.name = Some(names[1].clone());
            ws.members.insert("kaaaaaaab".into(), m);
            Ok(())
        })
        .unwrap();
    assert_eq!(join(&p, &root, SID2).name.as_ref(), Some(&names[2]));
}

/// A stale direct record with one unread message (so the sweep keeps it) and a field of its old session; then a new
/// session with the same `--name`.
fn takes_a_stale_record(name: &str) {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let (expect, name) = (name, Some(name));
    let live = live_session(&p, SID);
    let a = try_join(&p, &root, SID, name).unwrap();
    let store = Store::open(&p, &a.ws_id);
    hooked(&store, &a.key, "11111111-1111-4111-8111-111111111111");
    send(&p, &store, None, expect, "kept");
    drop(live);
    let _live = live_session(&p, SID2);
    let b = try_join(&p, &root, SID2, name).unwrap();
    assert_ne!(b.key, a.key);
    assert_eq!(b.name.as_deref(), Some(expect));
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 1);
    let m = &ws.members[&b.key];
    // The record is new: no field of the old session stays.
    assert_eq!((m.state, m.zygo_session.as_deref(), m.agent_session.as_deref()), (MemberState::Running, Some(SID2), None));
    assert_eq!((m.direct, m.name_derived, m.name.as_deref()), (true, false, Some(expect)));
    // The new owner cannot read the retired mail. The original session can restore it.
    assert_eq!(mail_store::unread(&mail_dir(&p, &a.ws_id), &b.key).unwrap(), 0);
    let resumed = join_with(&p, &root, SID3, agent(), &["--resume", "11111111-1111-4111-8111-111111111111"], None);
    assert_eq!(mail_store::unread(&mail_dir(&p, &a.ws_id), &resumed.key).unwrap(), 1);
}

#[test] // E§5.3: `--name` with a name that a stale record has is not held
fn enlist_choose_explicit_name_takes_a_stale_record() {
    takes_a_stale_record("elena");
}

#[test] // E§5.3: each word is held: the second form `<workspace>-<word>-2`
fn enlist_choose_goes_to_the_second_form_when_each_word_is_held() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let (_l1, _l2) = (live_session(&p, SID), live_session(&p, SID2));
    let a = try_join(&p, &root, SID, Some("seed")).unwrap();
    let store = Store::open(&p, &a.ws_id);
    let n = words(&a.ws_id).1.len();
    let names = app_names(&root);
    store
        .update(S5, &mut |ws| {
            for (i, name) in names[..n].iter().enumerate() {
                let mut m = MemberRecord::new(agent()); // a pane member record
                m.name = Some(name.clone());
                ws.members.insert(format!("kaaaaaa{}{}", (b'a' + (i / 26) as u8) as char, (b'a' + (i % 26) as u8) as char), m);
            }
            Ok(())
        })
        .unwrap();
    let b = join(&p, &root, SID2);
    assert_eq!(b.name, Some(format!("{}-2", names[0])));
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

#[test] // `[mail] keep`: mail older than the keep age does not pass to the session that takes a stale record's mailbox
fn enlist_old_mail_of_a_stale_record_is_not_handed_over() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    git(&root, &["worktree", "add", "-q", "-b", "side", "side"]);
    git(&root, &["worktree", "add", "-q", "-b", "third", "third"]);
    let cfg = zygo_config::MailConfig::default();
    let old = SystemTime::now() - Duration::from_secs(40 * 86_400);
    // Populate both mailboxes while their launches are live.
    let (live_a, live_b) = (live_session(&p, SID), live_session(&p, SID2));
    let a = join(&p, &root, SID);
    let store = Store::open(&p, &a.ws_id);
    hooked(&store, &a.key, "expiry-conversation");
    let b = try_join(&p, &root.join("side"), SID2, Some("side")).unwrap();
    let post = |to: &str, subject: &str, at: SystemTime| {
        let ws = store.read().unwrap().unwrap();
        let r = mail_send::send(&p, &ws, None, to, subject, "the body", &cfg, at).unwrap();
        assert_eq!((r.sent.len(), r.refused.len()), (1, 0));
    };
    let names = app_names(&root);
    post(&names[0], "old-a", old);
    post(&names[0], "new-a", SystemTime::now());
    post("side", "old-b", old);
    let md = mail_dir(&p, &a.ws_id);
    // Expire old unread mail before the launches are retired.
    assert_eq!(mail_store::drop_unread_older(&md, &a.key, KEEP, SystemTime::now()).unwrap(), 1);
    assert_eq!(mail_store::drop_unread_older(&md, &b.key, KEEP, SystemTime::now()).unwrap(), 1);
    drop((live_a, live_b));
    let _live = live_session(&p, SID3);
    let c = try_join(&p, &root, SID3, Some(&names[0])).unwrap();
    assert_ne!(c.key, a.key);
    assert_eq!(c.name.as_deref(), Some(names[0].as_str()));
    assert!(mail_store::list(&md, &c.key).unwrap().is_empty());
    let ws = store.read().unwrap().unwrap();
    assert!(!ws.members.contains_key(&b.key) && !md.join(&b.key).exists());
    let resumed = join_with(&p, &root, SID, agent(), &["--resume", "expiry-conversation"], None);
    assert_eq!(mail_store::list(&md, &resumed.key).unwrap().iter().map(|m| m.subject.as_str()).collect::<Vec<_>>(), ["new-a"]);
    assert!(mail_store::list(&md, &c.key).unwrap().is_empty());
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
    let live = live_session(&p, SID);
    let a = join(&p, &root, SID);
    let store = Store::open(&p, &a.ws_id);
    let names = app_names(&root);
    send(&p, &store, None, &names[0], "kept");
    drop(live);
    let before = store.read().unwrap().unwrap().members[&a.key].clone();
    let lock = fs::OpenOptions::new().read(true).write(true).open(store.dir().join("mail/lock")).unwrap();
    fs4::FileExt::try_lock(&lock).unwrap();
    let (_l2, _l3) = (live_session(&p, SID2), live_session(&p, SID3));
    let co = checkout(&root, std::time::Instant::now() + S5).unwrap();
    // The bound of `mail/lock` is zero, so the join does not wait for the held lock.
    assert!(matches!(enlist::join_within(&p, &co.top, &co.common_dir, SID2, agent(), None, S5, KEEP, Duration::ZERO), Err(JoinError::Failed(_))));
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 1);
    // No sweep: the stale record is as it was.
    assert_eq!(ws.members[&a.key], before);
    // `--name` with the name of the stale record is refused, as today.
    assert!(matches!(
        enlist::join_within(&p, &co.top, &co.common_dir, SID3, agent(), Some(&names[0]), S5, KEEP, Duration::ZERO),
        Err(JoinError::Failed(_))
    ));
    drop(lock);
    // With the lock free, the name can be used with a fresh key.
    let c = try_join(&p, &root, SID3, Some(&names[0])).unwrap();
    assert_ne!(c.key, a.key);
    assert_eq!(c.name.as_deref(), Some(names[0].as_str()));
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
    let r = mail_send::send(p, &ws, None, to, to, "the body", &zygo_config::MailConfig::default(), at).unwrap();
    assert_eq!((r.sent.len(), r.refused.len()), (1, 0));
}

#[test] // E§5.6: "older than keep" is by the time of the file name; a record with no maildir has no unread mail
fn enlist_sweep_removes_a_stale_record_whose_unread_mail_is_older_than_keep() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let (live_a, live_b) = (live_session(&p, SID), live_session(&p, SID2));
    let store = state(&p, &[("kaaaaaaab", direct(SID, "old")), ("kaaaaaaac", direct(SID2, "edge")), ("kaaaaaaad", direct(SID3, "none"))]);
    post(&p, &store, "old", T0); // age at the sweep: keep + 1 s
    post(&p, &store, "edge", T0 + 1); // age at the sweep: keep, which is not older
    let md = mail_dir(&p, WS);
    let now = T0 + KEEP.as_secs() + 1;
    assert_eq!(mail_store::drop_unread_older(&md, "kaaaaaaab", KEEP, SystemTime::UNIX_EPOCH + Duration::from_secs(now)).unwrap(), 1);
    drop((live_a, live_b));
    assert_eq!(enlist::sweep(&store, &p.sessions_dir, KEEP, now, S5), ["kaaaaaaab", "kaaaaaaac", "kaaaaaaad"]);
    let ws = store.read().unwrap().unwrap();
    assert!(ws.members.is_empty());
    assert!(!md.join("kaaaaaaab").exists());
    assert_eq!(mail_store::unread(&md, "kaaaaaaac").unwrap(), 0);
    assert_retained(&md, "edge");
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

#[test] // auto-tmux M5: an ended pane record on no saved pane goes; on a saved or set-aside pane, or with mail, it stays
fn enlist_sweep_removes_ended_pane_records_that_no_layout_holds() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let ended = |name: &str| {
        let mut m = MemberRecord::new(agent());
        m.state = MemberState::Running;
        m.name = Some(name.into());
        m
    };
    let store =
        state(&p, &[("kaaaaaaaa", ended("gone")), ("kaaaaaaab", ended("saved")), ("kaaaaaaac", ended("aside")), ("kaaaaaaad", ended("mail"))]);
    store
        .update(S5, &mut |ws| {
            ws.panes.push(Pane { key: "kaaaaaaab".into(), ..Pane::default() });
            ws.aside_panes.push(Pane { key: "kaaaaaaac".into(), ..Pane::default() });
            Ok(())
        })
        .unwrap();
    post(&p, &store, "mail", T0);
    store
        .update(S5, &mut |ws| {
            for member in ws.members.values_mut() {
                member.state = MemberState::Ended;
            }
            Ok(())
        })
        .unwrap();
    assert!(enlist::sweep(&store, &p.sessions_dir, KEEP, T0, S5).is_empty(), "E§5.6 keeps pane records");
    assert_eq!(enlist::sweep_closed(&store, KEEP, T0, S5), ["kaaaaaaaa"]);
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.keys().map(String::as_str).collect::<Vec<_>>(), ["kaaaaaaab", "kaaaaaaac", "kaaaaaaad"]);
}

#[test]
fn enlist_sweep_closed_does_not_retire_saved_pane_mail() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let mut member = direct(SID, "saved");
    member.direct = false;
    member.agent_session = Some("session-1".into());
    let store = state(&p, &[(PANE, member)]);
    post(&p, &store, "saved", T0);
    store
        .update(S5, &mut |ws| {
            ws.members.get_mut(PANE).unwrap().state = MemberState::Ended;
            ws.panes.push(Pane { key: PANE.into(), ..Pane::default() });
            Ok(())
        })
        .unwrap();
    assert!(enlist::sweep_closed(&store, KEEP, T0, S5).is_empty());
    let ws = store.read().unwrap().unwrap();
    assert!(!ws.members[PANE].extra.contains_key("mail_retired"));
    assert_eq!(mail_store::unread(&mail_dir(&p, WS), PANE).unwrap(), 1);
}

/// Ends the launch of `e`: its record loses the live launcher and stays only for unread mail.
fn end(p: &Paths, e: &Enlisted, session: &str) {
    enlist::leave(p, e, session).unwrap();
}

#[test] // a new session is a new identity: another name, another key and an empty mailbox; the old mail stays
fn enlist_a_later_session_never_takes_an_earlier_name_or_mail() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(t.path(), "app");
    let names = app_names(&root);
    let a = join(&p, &root, SID);
    let store = Store::open(&p, &a.ws_id);
    hooked(&store, &a.key, "later-conversation");
    send(&p, &store, None, &names[0], "old");
    end(&p, &a, SID);
    let md = mail_dir(&p, &a.ws_id);
    let b = join(&p, &root, SID2);
    assert_eq!((b.name.as_deref(), b.previous.as_ref()), (Some(names[1].as_str()), None));
    assert_ne!(b.key, a.key);
    assert_eq!((mail_store::unread(&md, &a.key).unwrap(), mail_store::unread(&md, &b.key).unwrap()), (0, 0));
    assert!(!store.read().unwrap().unwrap().members.contains_key(&a.key));
    let resumed = join_with(&p, &root, SID, agent(), &["--resume", "later-conversation"], None);
    assert_eq!(mail_store::list(&md, &resumed.key).unwrap().iter().map(|m| m.subject.as_str()).collect::<Vec<_>>(), ["old"]);
    assert_eq!(mail_store::unread(&md, &b.key).unwrap(), 0);
    // With no unread mail the record goes, and its name is still not given again.
    end(&p, &b, SID2);
    assert!(!store.read().unwrap().unwrap().members.contains_key(&b.key));
    assert_eq!(join(&p, &root, SID3).name.as_deref(), Some(names[2].as_str()));
}

#[test] // the counter goes round at the end of the list and still passes over held names
fn enlist_next_name_goes_round_and_passes_over_held_names() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let mut held = MemberRecord::new(agent());
    held.name = Some("a".into());
    let store = state(&p, &[("kaaaaaaaa", held)]);
    let mut ws = store.read().unwrap().unwrap();
    ws.panes.push(Pane { key: "kaaaaaaab".into(), name: Some("b".into()), ..Pane::default() });
    ws.aside_panes.push(Pane { key: "kaaaaaaac".into(), name: Some("c".into()), ..Pane::default() });
    let names: Vec<String> = ["a", "b", "c", "d", "e"].map(String::from).into();
    let got: Vec<_> = (0..3).map(|_| enlist::next_name(&mut ws, &names)).collect();
    assert_eq!(got, ["d", "e", "d"].map(|n| Some(n.to_string())));
    assert_eq!(ws.name_next, 4);
    assert_eq!(enlist::next_name(&mut ws, &names[..3]), None);
    assert_eq!(enlist::next_name(&mut ws, &[]), None);
}

#[test] // a state file with no counter loads, and a zero counter is not written
fn enlist_the_name_counter_is_optional_in_the_state_file() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let store = state(&p, &[]);
    let text = fs::read_to_string(store.dir().join("workspace.json")).unwrap();
    assert!(!text.contains("name_next"), "{text}");
    assert_eq!(store.read().unwrap().unwrap().name_next, 0);
}

#[test] // the resume of an ended session's own agent session keeps its name, key and mailbox, and takes no new word
fn enlist_a_resume_of_the_same_agent_session_keeps_its_identity() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(t.path(), "app");
    let names = app_names(&root);
    let a = join(&p, &root, SID);
    let store = Store::open(&p, &a.ws_id);
    store
        .update(S5, &mut |ws| {
            ws.members.get_mut(&a.key).unwrap().agent_session = Some("sess-1".into());
            Ok(())
        })
        .unwrap();
    send(&p, &store, None, &names[0], "kept");
    end(&p, &a, SID);
    let co = checkout(&root, std::time::Instant::now() + S5).unwrap();
    let start = JoinStart { args: vec!["--resume".into(), "sess-1".into()], ..JoinStart::of(agent()) };
    let found = Found { top: co.top.clone(), common_dir: co.common_dir, main_root: co.top, state_seen: true };
    let b = enlist::join_at(&p, &found, SID2, &start, None, KEEP, S5).unwrap();
    assert_eq!((b.key.as_str(), b.name.as_deref()), (a.key.as_str(), Some(names[0].as_str())));
    assert_eq!(mail_store::unread(&mail_dir(&p, &a.ws_id), &b.key).unwrap(), 1);
    assert_eq!(store.read().unwrap().unwrap().name_next, 1);
}

/// `join_at` of a repository that has a state, with the launch arguments `args` of client `kind`.
fn join_with(p: &Paths, root: &Path, session: &str, kind: Agent, args: &[&str], name: Option<&str>) -> Enlisted {
    let co = checkout(root, std::time::Instant::now() + S5).unwrap();
    let start = JoinStart { args: args.iter().map(|a| a.to_string()).collect(), ..JoinStart::of(kind) };
    let found = Found { top: co.top.clone(), common_dir: co.common_dir, main_root: co.top, state_seen: false };
    enlist::join_at(p, &found, session, &start, name, KEEP, S5).unwrap()
}

/// Gives the record of `key` the agent session `id`, as a hook does.
fn hooked(store: &Store, key: &str, id: &str) {
    store
        .update(S5, &mut |ws| {
            ws.members.get_mut(key).unwrap().agent_session = Some(id.into());
            Ok(())
        })
        .unwrap();
}

#[test] // a resume gets the earlier name and key back also when the record is swept, for each client's argument
fn enlist_a_resume_gets_the_listed_identity_back_after_the_record_is_gone() {
    for (kind, args) in [
        ("claude-code", vec!["--resume", "s-1"]),
        ("claude-code", vec!["-r", "s-1"]),
        ("opencode", vec!["--session=s-1"]),
        ("agy", vec!["--conversation", "s-1"]),
    ] {
        let kind: Agent = kind.parse().unwrap();
        let t = TempDir::new().unwrap();
        let p = paths(t.path());
        let root = repo(t.path(), "app");
        let names = app_names(&root);
        let a = join_with(&p, &root, SID, kind, &[], None);
        let store = Store::open(&p, &a.ws_id);
        hooked(&store, &a.key, "s-1");
        end(&p, &a, SID);
        assert!(store.read().unwrap().unwrap().members.is_empty());
        let other = join(&p, &root, SID2);
        assert_eq!(other.name.as_ref(), Some(&names[1]));
        let b = join_with(&p, &root, SID3, kind, &args, None);
        assert_eq!((b.key.as_str(), b.name.as_deref(), b.note.as_deref()), (a.key.as_str(), Some(names[0].as_str()), None), "{args:?}");
        let ws = store.read().unwrap().unwrap();
        assert!(ws.members[&b.key].name_derived && ws.name_next == 2, "{args:?}");
    }
}

#[test] // a fork and `--continue` are new identities; an explicit name wins over the list
fn enlist_a_fork_a_continue_and_an_explicit_name_do_not_take_the_listed_name() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(t.path(), "app");
    let names = app_names(&root);
    let a = join(&p, &root, SID);
    let store = Store::open(&p, &a.ws_id);
    hooked(&store, &a.key, "s-1");
    end(&p, &a, SID);
    let fork = join_with(&p, &root, SID, agent(), &["--resume", "s-1", "--fork-session"], None);
    assert_eq!((fork.name.as_ref(), fork.note.as_ref()), (Some(&names[1]), None));
    end(&p, &fork, SID);
    let go_on = join_with(&p, &root, SID, agent(), &["--continue"], None);
    assert_eq!(go_on.name.as_ref(), Some(&names[2]));
    end(&p, &go_on, SID);
    let named = join_with(&p, &root, SID, agent(), &["--resume", "s-1"], Some("elena"));
    assert_eq!(named.name.as_deref(), Some("elena"));
    // `elena` is the name of the session from here on.
    hooked(&store, &named.key, "s-1");
    end(&p, &named, SID);
    assert_eq!(join_with(&p, &root, SID, agent(), &["--resume", "s-1"], None).name.as_deref(), Some("elena"));
}

#[test] // the earlier key is on a saved pane of another session: the name stays, with a new key, and the mail moves
fn enlist_a_resume_with_a_taken_key_moves_the_unread_mail() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(t.path(), "app");
    let a = join(&p, &root, SID);
    let store = Store::open(&p, &a.ws_id);
    hooked(&store, &a.key, "s-1");
    send(&p, &store, None, a.name.as_deref().unwrap(), "kept");
    end(&p, &a, SID);
    store
        .update(S5, &mut |ws| {
            ws.panes.push(Pane { key: a.key.clone(), ..Pane::default() });
            Ok(())
        })
        .unwrap();
    let b = join_with(&p, &root, SID2, agent(), &["--resume", "s-1"], None);
    assert_ne!(b.key, a.key);
    assert_eq!(b.name, a.name);
    let md = mail_dir(&p, &a.ws_id);
    assert_eq!((mail_store::unread(&md, &a.key).unwrap(), mail_store::unread(&md, &b.key).unwrap()), (0, 1));
    assert!(store.read().unwrap().unwrap().members.get(&a.key).and_then(|m| m.name.as_ref()).is_none());
    // Undo retires the mail again; only the same conversation can restore it.
    enlist::undo(&p, &b).unwrap();
    assert_eq!(mail_store::unread(&md, &b.key).unwrap(), 0);
    let other = join(&p, &root, SID3);
    assert_eq!(mail_store::unread(&md, &other.key).unwrap(), 0);
    let resumed = join_with(&p, &root, SID2, agent(), &["--resume", "s-1"], None);
    assert_eq!(mail_store::unread(&md, &resumed.key).unwrap(), 1);
    assert_eq!(mail_store::unread(&md, &other.key).unwrap(), 0);
}

#[test]
fn enlist_deferred_resume_waits_for_confirmation_before_restoring_mail() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(t.path(), "app");
    let a = join(&p, &root, SID);
    let store = Store::open(&p, &a.ws_id);
    hooked(&store, &a.key, "s-1");
    send(&p, &store, None, a.name.as_deref().unwrap(), "kept");
    end(&p, &a, SID);
    let co = checkout(&root, std::time::Instant::now() + S5).unwrap();
    let found = Found { top: co.top.clone(), common_dir: co.common_dir, main_root: co.top, state_seen: true };
    let start = JoinStart { args: vec!["--resume".into(), "s-1".into()], ..JoinStart::of(agent()) };
    let b = enlist::join_at_deferred(&p, &found, SID2, &start, None, KEEP, S5).unwrap();
    assert_eq!(mail_store::unread(&mail_dir(&p, &a.ws_id), &b.key).unwrap(), 0);
    assert_eq!(store.read().unwrap().unwrap().members[&b.key].agent_session, None);
    enlist::undo(&p, &b).unwrap();
    let resumed = join_with(&p, &root, SID3, agent(), &["--resume", "s-1"], None);
    assert_eq!(mail_store::unread(&mail_dir(&p, &a.ws_id), &resumed.key).unwrap(), 1);
}

#[test] // another member has the name now: a new derived name and one line
fn enlist_a_resume_whose_name_is_in_use_gets_a_new_name_and_says_so() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(t.path(), "app");
    let names = app_names(&root);
    let a = join(&p, &root, SID);
    let store = Store::open(&p, &a.ws_id);
    hooked(&store, &a.key, "s-1");
    end(&p, &a, SID);
    let _live = live_session(&p, SID2);
    try_join(&p, &root, SID2, Some(&names[0])).unwrap();
    let b = join_with(&p, &root, SID3, agent(), &["--resume", "s-1"], None);
    assert_eq!(b.name.as_ref(), Some(&names[1]));
    assert_eq!(b.note, Some(format!("zygo: the name {} of this session is in use; it gets a new name", names[0])));
    // The list keeps the earlier name for the next resume.
    hooked(&store, &b.key, "s-1");
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.identities.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), [names[0].as_str()]);
}

#[test] // the list: a listed name is not derived again, a new name by `zygo name` replaces it, and it is bounded
fn enlist_the_identity_list_holds_names_and_is_bounded() {
    let mut ws = Workspace::new(WS);
    let record = |name: &str, session: &str, derived: bool| {
        let mut m = MemberRecord::new(agent());
        m.name = Some(name.into());
        m.name_derived = derived;
        m.agent_session = Some(session.into());
        m
    };
    ws.members.insert("kaaaaaaaa".into(), record("a", "s-1", true));
    ws.remember();
    ws.members.clear();
    let names: Vec<String> = ["a", "b"].map(String::from).into();
    assert_eq!(enlist::next_name(&mut ws, &names).as_deref(), Some("b"));
    ws.members.insert("kaaaaaaab".into(), record("renamed", "s-1", false));
    ws.remember();
    assert_eq!(ws.identities.iter().map(|i| (i.name.as_str(), i.key.as_str())).collect::<Vec<_>>(), [("renamed", "kaaaaaaab")]);
    for n in 0..510 {
        ws.members.clear();
        ws.members.insert("kaaaaaaab".into(), record("x", &format!("t-{n}"), true));
        ws.remember();
    }
    assert_eq!(ws.identities.len(), 500);
    assert_eq!(ws.identities.last().unwrap().agent_session, "t-509");
    assert!(!ws.identities.iter().any(|i| i.agent_session == "s-1"));
}
