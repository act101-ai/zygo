//! The start of the mail sync child from the member hooks (mail sync design S§8.1 row 2, S§8.4, S§15
//! `mail/sync/last_start`, S§19 #22, S-C1, S-C9). The gate and the gap are the plugin `zygo-mail`'s (its entry `start`,
//! `plugins/zygo-mail/tests/hook_entries.rs`); the hook calls it after its output. Every test has an exec seam that
//! counts the starts and a fixed injected clock: no test waits and no test runs the real child. Workspaces need tmux
//! (OP5), so the file is unix only.
#![cfg(unix)]

mod common {
    pub mod mail_plugin;
}

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::mail_plugin::{self as mp, Out, Starts};
use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::{Member, ResumeNote, SessionView, ViewWorkspace};
use zygo_core::Agent;
use zygo_hooks::mail_sync::{read_last_start, SyncPaths};
use zygo_hooks::{mail, workspace};
use zygo_workspace::mail::mail_dir;
use zygo_workspace::state::{MemberRecord, Phase, Store};

const ID: &str = "0123456789abcdef";
const KEY: &str = "kaaaaaaaa";
const SID: &str = "01JTESTSESSIONAAAAAAAAAAAA";
const T: u64 = 1_800_000_000;
const S5: Duration = Duration::from_secs(5);
const L2: &str = "zygo: 2 new messages; read them with mail_read";

/// Sync on for the workspace `app`.
const ON: &str = "[mail]\nhost = \"studio\"\n\n[mail.workspace.app]\nsync = \"zygo/mail\"\n";
/// Mail on, sync off.
const OFF: &str = "[mail]\nhost = \"studio\"\n";

/// `data_dir` = `<p>/data` is not under `$HOME`, so the state folder is `<p>/data/state`.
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

struct Fx {
    _t: TempDir,
    paths: Paths,
    dir: SessionDir,
    zygo: PathBuf,
}

/// A member `KEY` of the workspace `app` (`ID`), phase `up`, whose record belongs to the session `SID`, so a
/// `session` call changes nothing and logs nothing; `config` is the user config.
fn fx(agent: Agent, config: &str) -> Fx {
    let t = TempDir::new().unwrap();
    let paths = paths(t.path());
    let dir = SessionDir::new(paths.sessions_dir.join(SID));
    dir.create().unwrap();
    let marker = ViewWorkspace { member: Member { ws_id: ID.into(), pane: KEY.into(), ..Default::default() }, ..Default::default() };
    SessionView { session: SID.into(), agent, main_role: "lead".into(), workspace: Some(marker), ..Default::default() }.save(&dir).unwrap();
    let mut rec = MemberRecord::new(agent);
    rec.zygo_session = Some(SID.into());
    let root = t.path().to_path_buf();
    Store::open(&paths, ID)
        .update(S5, &mut |w| {
            w.name = "app".into();
            w.tmux_session = "zygo-app".into();
            w.common_dir = root.join("app/.git");
            w.main_root = root.join("app");
            w.loadout = "solo".into();
            w.phase = Phase::Up;
            w.members.insert(KEY.into(), rec.clone());
            Ok(())
        })
        .unwrap();
    fs::write(&paths.config_file, config).unwrap();
    let zygo = t.path().join("missing");
    mp::save(&dir);
    Fx { _t: t, paths, dir, zygo }
}

fn sp(f: &Fx) -> SyncPaths {
    SyncPaths::new(&f.paths, ID).unwrap()
}

/// The lines of `errors.log` of the workspace, each without its `<secs> ` head.
fn errors(f: &Fx) -> Vec<String> {
    let Ok(text) = fs::read_to_string(f.paths.workspaces_dir().join(ID).join("errors.log")) else { return Vec::new() };
    text.lines().map(|l| l.split_once(' ').map_or(l, |(_, rest)| rest).to_string()).collect()
}

/// Writes `n` message files with body `{}` into `new/` of the member `KEY` (made when missing) and returns that folder.
fn put_new(f: &Fx, n: usize) -> PathBuf {
    let new = mail_dir(&f.paths, ID).join(KEY).join("new");
    fs::create_dir_all(&new).unwrap();
    for i in 0..n {
        fs::write(new.join(format!("01J{i:023}.json")), "{}").unwrap();
    }
    new
}

/// Sets `[features] mail` on in the view of `f` (M§8, M§8a), as the launcher writes it for a member with mail on.
fn mail_on(f: &Fx) {
    let mut v = SessionView::load(&f.dir).unwrap();
    v.mail = true;
    v.save(&f.dir).unwrap();
}
fn session() -> Value {
    json!({})
}
fn sub_session() -> Value {
    json!({"agent_id": "a1"})
}

/// The Claude Code member part of `SessionStart` (`session-start --event member`, W§9.1) with the session text
/// `TEXT`: the result and the bytes written to stdout.
fn session_start(f: &Fx, payload: &Value, secs: u64, fail: bool) -> (Option<String>, Vec<u8>, Starts) {
    let v = SessionView::load(&f.dir).unwrap();
    let mut out = Out::default();
    let starts = Starts::new(&out, fail);
    let r =
        workspace::session_start_with_sync(payload, &f.dir, &v, &f.paths, &f.zygo, &mut out, "TEXT", Some(starts.seam()), Some(mp::clock_at(secs)))
            .unwrap();
    (r, out.bytes(), starts)
}

/// Puts resume note inputs into the view of `f` (W§9.4).
fn note_on(f: &Fx) {
    let mut v = SessionView::load(&f.dir).unwrap();
    v.workspace.as_mut().unwrap().resume_note = Some(ResumeNote { clean_stop: true, closed_units: vec!["u1".into()], ..Default::default() });
    v.save(&f.dir).unwrap();
}

#[test] // S§8.1 row 2, S§10.2 item 2, W§9.1: Claude Code `SessionStart` is the member `session` event (review F1)
fn claude_code_session_start_starts_a_child_by_the_gap() {
    let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
    let (r, out, s) = session_start(&f, &session(), T, false);
    assert_eq!(r, None);
    assert!(!out.is_empty());
    assert_eq!(s.count(), 1);
    // S-C1: the child starts after the whole output is written.
    assert_eq!(s.started.lock().unwrap()[0], (ID.to_string(), out.len()));
    assert_eq!(read_last_start(&sp(&f)), Some(T));
    assert_eq!(session_start(&f, &session(), T + 59, false).2.count(), 0);
    assert_eq!(session_start(&f, &session(), T + 60, false).2.count(), 1);
    assert!(errors(&f).is_empty());
}

#[test] // S§8.1 row 1: `session` (main loop) (review F1)
fn a_subagent_session_start_starts_no_child() {
    let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
    let (.., s) = session_start(&f, &sub_session(), T, false);
    assert_eq!(s.count(), 0);
    assert!(!sp(&f).last_start.exists());
}

#[test] // S§8.1 row 2: a session with no plugin starts no child (D64)
fn a_session_with_no_plugin_starts_no_child() {
    let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
    fs::remove_file(f.dir.root.join("plugins.json")).unwrap();
    let (r, out, s) = session_start(&f, &session(), T, false);
    assert_eq!(r, None);
    assert!(!out.is_empty());
    assert_eq!(s.count(), 0);
    assert!(!sp(&f).last_start.exists());
}

/// Makes the member `KEY` of `f` a direct member (E AU1) of a state in phase `down`, in the record and in the view;
/// `confirmed` false: a launch made the state and no person confirmed it (`auto_enlisted`, E AU13).
fn enlist(f: &Fx, confirmed: bool) {
    Store::open(&f.paths, ID)
        .update(S5, &mut |w| {
            w.auto_enlisted = !confirmed;
            w.phase = Phase::Down;
            w.members.get_mut(KEY).unwrap().direct = true;
            Ok(())
        })
        .unwrap();
    let mut v = SessionView::load(&f.dir).unwrap();
    v.workspace.as_mut().unwrap().member.direct = true;
    v.save(&f.dir).unwrap();
}

#[test] // E AU13, E§7.2, E§11 step 9
fn enlist_session_start_starts_no_sync_child_for_an_enlisted_state() {
    let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
    enlist(&f, false);
    let (.., s) = session_start(&f, &session(), T, false);
    assert_eq!(s.count(), 0);
    assert!(!sp(&f).last_start.exists());
}

#[test] // S-C1 for the Claude Code session start: stdout, result and the resume note do not change (review F1)
fn a_failed_spawn_at_session_start_changes_nothing_but_one_error_line() {
    let a = fx("claude-code".parse::<Agent>().unwrap(), OFF);
    let b = fx("claude-code".parse::<Agent>().unwrap(), ON);
    for f in [&a, &b] {
        note_on(f);
        mail_on(f);
        put_new(f, 2);
    }
    let (ra, oa, sa) = session_start(&a, &session(), T, false);
    let (rb, ob, sb) = session_start(&b, &session(), T, true);
    assert_eq!((ra, &oa), (rb, &ob));
    let text = String::from_utf8(ob).unwrap();
    assert!(text.contains(L2), "{text}");
    assert!(text.contains("u1"), "{text}");
    let note = |f: &Fx| SessionView::load(&f.dir).unwrap().workspace.unwrap().resume_note;
    assert_eq!(note(&a), None);
    assert_eq!(note(&b), None);
    assert_eq!(sa.count(), 0);
    assert_eq!(sb.count(), 1);
    assert!(errors(&a).is_empty());
    let lines = errors(&b);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("hook: cannot start the mail sync child: "), "{lines:?}");
}

/// The member hook event `event` of the core (`zygo hook workspace --event <event>`) at `secs`: the start of the
/// child by `start_for_event`.
fn event_at(f: &Fx, event: &str, payload: &Value, secs: u64, fail: bool) -> Starts {
    let starts = Starts::new(&Out::default(), fail);
    mail::start_for_event(&f.dir, &f.paths, &f.zygo, event, payload, Some(starts.seam()), Some(mp::clock_at(secs)));
    starts
}

#[test] // S§19 #22, S§8.1: ten `tool-end` events start one child; the gap is 60 s
fn ten_tool_end_events_start_one_child() {
    let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
    let total: usize = (0..10).map(|_| event_at(&f, "tool-end", &json!({}), T, false).count()).sum();
    assert_eq!(total, 1);
    assert_eq!(read_last_start(&sp(&f)), Some(T));
    assert_eq!(event_at(&f, "tool-end", &json!({}), T + 59, false).count(), 0);
    assert_eq!(event_at(&f, "tool-end", &json!({}), T + 60, false).count(), 1);
    assert_eq!(read_last_start(&sp(&f)), Some(T + 60));
    assert!(errors(&f).is_empty());
}

#[test] // S§8.1 rows 1 and 2, S§8.4: `session`, `prompt` and `stop` start a child by the same gap
fn session_prompt_and_stop_start_a_child_by_the_same_gap() {
    for event in ["session", "prompt", "stop"] {
        let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
        assert_eq!(event_at(&f, event, &session(), T, false).count(), 1, "{event}");
        assert_eq!(event_at(&f, event, &session(), T + 59, false).count(), 0, "{event}");
        assert_eq!(event_at(&f, event, &session(), T + 60, false).count(), 1, "{event}");
        assert!(errors(&f).is_empty(), "{event}");
    }
}

#[test] // S§8.1 row 1: `session` (main loop) only; a subagent `tool-end` starts a child by the gap; other events none
fn a_subagent_session_starts_no_child_and_other_events_start_none() {
    let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
    assert_eq!(event_at(&f, "session", &sub_session(), T, false).count(), 0);
    assert!(!sp(&f).last_start.exists());
    for event in ["pre-tool", "message", "mail-wake", "session-end"] {
        assert_eq!(event_at(&f, event, &session(), T, false).count(), 0, "{event}");
    }
    assert!(!sp(&f).last_start.exists());
    assert_eq!(event_at(&f, "tool-end", &sub_session(), T, false).count(), 1);
}

#[test] // S§8.1: sync off or an unconfirmed state starts no child
fn sync_off_or_an_unconfirmed_state_starts_no_child() {
    let off = fx("claude-code".parse::<Agent>().unwrap(), OFF);
    assert_eq!(event_at(&off, "tool-end", &json!({}), T, false).count(), 0);
    assert!(!sp(&off).last_start.exists());
    let un = fx("claude-code".parse::<Agent>().unwrap(), ON);
    enlist(&un, false);
    assert_eq!(event_at(&un, "prompt", &json!({}), T, false).count(), 0);
    assert!(!sp(&un).last_start.exists());
}

#[test] // S-C1: a failed spawn gives one `errors.log` line and no other change
fn a_failed_spawn_gives_one_error_line() {
    let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
    assert_eq!(event_at(&f, "stop", &json!({}), T, true).count(), 1);
    let lines = errors(&f);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("hook: cannot start the mail sync child: "), "{lines:?}");
}

#[test] // S-C1, S§8.4: an unwritable `last_start` starts no child and gives one line
fn an_unwritable_last_start_gives_one_line_and_no_child() {
    use std::os::unix::fs::PermissionsExt;
    let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
    let sync = sp(&f).last_start.parent().unwrap().to_path_buf();
    fs::create_dir_all(&sync).unwrap();
    fs::set_permissions(&sync, fs::Permissions::from_mode(0o500)).unwrap();
    let count = event_at(&f, "tool-end", &json!({}), T, false).count();
    fs::set_permissions(&sync, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(count, 0);
    assert_eq!(errors(&f).len(), 1, "{:?}", errors(&f));
}
