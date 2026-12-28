//! Automatic enlistment (automatic enlistment design, E§5): a session that `zygo claude` or `zygo opencode` starts in
//! a git repository, outside a pane of the workspace's tmux session, is a direct member of that repository's
//! workspace: a member with no pane. The launcher calls [`join`] before it writes the session view and [`leave`] when
//! its agent ended.
//!
//! The workspace is the one of the git common dir (W§5), so the main checkout and each linked worktree are one
//! workspace. When no state exists, `join` creates it in the form that `zygo up` reads (E AU3): phase `down`, no tmux
//! socket, no windows and no panes, `auto_enlisted = true`; the name is the one `zygo up` would give, and
//! `tmux_session` is `zygo-<name>` (AU84) although no tmux session exists. The record has `direct = true` and a key of
//! the pane-key form that is on no pane (E AU4), so the mailbox, the hooks and the mail tools use it as they use every
//! member key.
//!
//! No tmux call is made here. Nothing here reads a file of the repository: a derived member name is the workspace name
//! and a word of the theme of the workspace id (`names`; M-C6, E§7.1).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail};
use zygo_core::paths::Paths;
use zygo_core::Agent;

use crate::identity::{new_pane_key, slug, unique_name, valid_pane_key, workspace_id};
use crate::mail::{mail_dir, remove_maildir_held, store as mail_store, store::make_maildir, with_exclusive};
use crate::names::words;
use crate::state::{list_all, valid_session_id, MemberRecord, MemberState, Pending, Store, Workspace};
use crate::up::find_checkout;
use zygo_core::ids::valid_member_name;

/// The longest member name (M§6).
const NAME_MAX: usize = 32;

/// The wait for `mail/lock` held exclusive (E§5.5, E§5.6), and for `lock` of the leave write.
pub const WAIT: Duration = Duration::from_secs(2);

/// The wait for `lock` of the join write (E§5.2: 5 s, as for launchers).
pub const LOCK_WAIT: Duration = Duration::from_secs(5);

/// The line of a `--name` launch outside a git repository (E§8).
pub const NAME_NEEDS_REPO: &str = "zygo: --name needs a git repository; nothing started";

/// The membership that [`join`] wrote.
#[derive(Debug, Clone, PartialEq)]
pub struct Enlisted {
    pub ws_id: String,
    /// The member key: of the pane-key form, on no pane.
    pub key: String,
    /// None only when each derived name ([`name_candidates`]) is held (E AU5).
    pub name: Option<String>,
    /// The write made the state (E§5.2), so the sync notice of E§7.2 applies.
    pub created: bool,
    /// The workspace name of the state after the write.
    pub ws_name: String,
    /// The record that the write put under `key`.
    pub written: MemberRecord,
    /// The record that `key` had before the write (a stale record whose name and key this session took), else none:
    /// [`undo`] puts it back (E§5.5).
    pub previous: Option<MemberRecord>,
    /// A line for the user ([`name_gone_line`]).
    pub note: Option<String>,
}

/// The checkout of a direct start (E§5.1 step 3, E AU2), as `direct_start` found it with one `find_checkout`: the top
/// level, the canonical git common dir (the workspace id) and the main worktree. `state_seen`: a state of that id
/// existed (or could not be read) when `direct_start` looked, so the write makes no state again (E§8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub top: PathBuf,
    pub common_dir: PathBuf,
    pub main_root: PathBuf,
    pub state_seen: bool,
}

/// What the record of a direct member holds from its start (E§5.5): `launch = { kind, events_off }`, `config_dir` and
/// `program`. `args` are the launch arguments as typed: only the own session argument is read from them (W-C9, E§5.4),
/// and none is written (E AU12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinStart {
    pub kind: Agent,
    pub events_off: bool,
    pub config_dir: Option<PathBuf>,
    pub program: Option<PathBuf>,
    pub args: Vec<String>,
}

impl JoinStart {
    /// A start of `kind` with no other field.
    pub fn of(kind: Agent) -> JoinStart {
        JoinStart { kind, events_off: false, config_dir: None, program: None, args: Vec::new() }
    }
}

/// Why [`join`] wrote no record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinError {
    /// The `--name` value is held (E§5.3): the whole line; the launch stops.
    NameHeld(String),
    /// The reason of `zygo: this session is not in the workspace: <reason>` (E§8); the launch goes on as a plain
    /// launch, except with `--name`.
    Failed(String),
}

/// The member slug of a name (E§5.3): lower case; each character outside `[a-z0-9-]` as `-`; runs of `-` as
/// one; no `-` at either end; `w-` before a first character that is not a letter; `session` when nothing is left; at
/// most 32 characters with no `-` at the end.
pub fn member_slug(folder: &str) -> String {
    let mut s = String::with_capacity(folder.len());
    for c in folder.chars() {
        let c = c.to_ascii_lowercase();
        let c = if c.is_ascii_lowercase() || c.is_ascii_digit() { c } else { '-' };
        if c != '-' || !s.ends_with('-') {
            s.push(c);
        }
    }
    let s = s.trim_matches('-');
    let s = match s.chars().next() {
        None => "session".to_string(),
        Some(c) if c.is_ascii_lowercase() => s.to_string(),
        Some(_) => format!("w-{s}"),
    };
    let s: String = s.chars().take(NAME_MAX).collect();
    s.trim_end_matches('-').to_string()
}

/// The candidates of a derived name (E§5.3) of the workspace `ws_name` with the id `ws_id`, in order:
/// `<workspace>-<word>` for each word of the theme of `ws_id` in its order ([`words`]), then `<workspace>-<word>-2` to
/// `<workspace>-<word>-99` in the same order. `<workspace>` is the member slug of `ws_name`, cut so that the whole has
/// at most 32 characters, with no `-` at its end; the word is never cut. No candidate is `ws_name`, and each is a valid
/// member name. A caller passes over one that is held.
pub fn name_candidates(ws_name: &str, ws_id: &str) -> Vec<String> {
    let base = member_slug(ws_name);
    let (_, words) = words(ws_id);
    let mut out = Vec::with_capacity(words.len() * 99);
    for n in 1..=99u32 {
        let round = if n == 1 { String::new() } else { format!("-{n}") };
        for word in &words {
            let suffix = format!("-{word}{round}");
            let cut: String = base.chars().take(NAME_MAX - suffix.len()).collect();
            out.push(format!("{}{suffix}", cut.trim_end_matches('-')));
        }
    }
    out.retain(|c| c != ws_name);
    out
}

/// The derived name of a new session with no `--name`: the first of `names` ([`name_candidates`]), from the counter
/// `name_next` of the state on and round to the start, that no record, saved pane, set-aside pane or listed identity
/// holds. The counter moves past it, so a later session of the workspace gets another name until the list ends. The
/// caller writes `ws` in the locked write that makes the record or reserves the name for a pane.
pub fn next_name(ws: &mut Workspace, names: &[String]) -> Option<String> {
    let start = (ws.name_next % names.len().max(1) as u64) as usize;
    let held = |n: &str| {
        ws.members.values().any(|m| m.valid_name() == Some(n))
            || ws.saved_panes().any(|p| p.valid_name() == Some(n))
            || ws.identities.iter().any(|i| i.name == n)
    };
    let at = (0..names.len()).map(|o| (start + o) % names.len()).find(|&i| !held(&names[i]))?;
    ws.name_next = at as u64 + 1;
    Some(names[at].clone())
}

/// The agent session that a launch with the arguments `args` resumes: the value of its own session argument. A fork is
/// a new identity.
pub fn resume_of(kind: Agent, args: &[String]) -> Option<String> {
    let (resume, session, fork) = crate::selection::effective(kind, args);
    if resume && !fork {
        session
    } else {
        None
    }
}

/// What a resume of a listed agent session gets back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resumed {
    pub name: String,
    pub name_derived: bool,
    /// The key that had the name ([`key_free`]).
    pub key: String,
    /// A record of another session, or a saved pane of one, has the name now.
    pub held: bool,
}

/// The launch that currently owns a member, including an unconfirmed start.
pub fn owner(m: &MemberRecord) -> Option<&str> {
    m.pending.as_ref().map(|p| p.zygo_session.as_str()).or(m.zygo_session.as_deref())
}

/// Check that no member was replaced while the mail lock was held.
pub fn same_owners(before: &Workspace, after: &Workspace) -> bool {
    before.members.len() == after.members.len()
        && before.members.iter().all(|(key, member)| after.members.get(key).is_some_and(|current| owner(member) == owner(current)))
}

/// [`with_exclusive`] for the start write of a launch. `write` sets its flag when another launch changed the members
/// between its read and its write ([`same_owners`]); then it runs again, for at most [`WAIT`], and reads them anew. The
/// lock does not keep the other launch out while the workspace has no `mail/`, as at two first launches at one time.
pub fn start_write<T>(store: &Store, bound: Duration, mut write: impl FnMut(bool, &mut bool) -> T) -> T {
    let until = Instant::now() + WAIT;
    loop {
        let mut changed = false;
        let done = with_exclusive(store, bound, |held| write(held, &mut changed));
        if !changed || Instant::now() >= until {
            return done;
        }
    }
}

/// A record of the agent session `own` of client `kind`.
fn of_session(m: &MemberRecord, kind: Agent, own: &str) -> bool {
    m.launch.kind == kind && m.agent_session.as_deref() == Some(own)
}

/// The listed identity of the agent session `own`.
pub fn resumed(ws: &Workspace, kind: Agent, own: &str) -> Option<Resumed> {
    let i = ws.identities.iter().find(|i| i.kind == kind && i.agent_session == own)?;
    if !valid_member_name(&i.name) || !valid_pane_key(&i.key) {
        return None;
    }
    let own_key = |k: &str| k == i.key || ws.members.get(k).is_some_and(|m| of_session(m, kind, own));
    let held = ws.members.values().any(|m| m.valid_name() == Some(i.name.as_str()) && !of_session(m, kind, own))
        || ws.saved_panes().any(|p| p.valid_name() == Some(i.name.as_str()) && !own_key(&p.key));
    Some(Resumed { name: i.name.clone(), name_derived: i.name_derived, key: i.key.clone(), held })
}

/// True when the resume of `own` can have the key `key` again: no open pane (`on_pane`), no saved or set-aside pane and
/// no record of another session has it, and a record of `own` there is `ended` or stale direct and not live.
pub fn key_free(store: &Store, ws: &Workspace, kind: Agent, own: &str, key: &str, on_pane: &[String]) -> bool {
    !on_pane.iter().any(|k| k == key)
        && !ws.saved_panes().any(|p| p.key == key)
        && !ws.fresh_members.iter().any(|k| k == key)
        && ws
            .members
            .get(key)
            .is_none_or(|m| of_session(m, kind, own) && (m.state == MemberState::Ended || m.direct) && store.live_session(m).is_none())
}

/// Takes the name from each record of the session `own` under another key than `key` that is `ended` or stale direct
/// and not `live`, and returns their keys: their unread mail goes to `key` with [`move_mail`], after the write.
pub fn take_from_old(ws: &mut Workspace, kind: Agent, own: &str, key: &str, live: &dyn Fn(&MemberRecord) -> bool) -> Vec<String> {
    let mut from = Vec::new();
    for (k, m) in ws.members.iter_mut() {
        if k != key && of_session(m, kind, own) && (m.state == MemberState::Ended || m.direct) && !live(m) {
            m.name = None;
            m.name_derived = false;
            from.push(k.clone());
        }
    }
    from
}

/// Moves the unread messages of each key of `from` to `to`, for a caller that holds `mail/lock` exclusive. One rename
/// for each message, so none is lost or doubled: one that does not move stays with its old record.
pub fn move_mail(store: &Store, from: &[String], to: &str) {
    let mail = store.dir().join("mail");
    for key in from.iter().filter(|k| valid_pane_key(k)) {
        let Ok(entries) = std::fs::read_dir(mail.join(key).join("new")) else { continue };
        if make_maildir(&mail, to).is_err() {
            return;
        }
        for e in entries.flatten() {
            let _ = std::fs::rename(e.path(), mail.join(to).join("new").join(e.file_name()));
        }
    }
}

/// The line of a resume whose earlier name another session has now.
pub fn name_gone_line(name: &str) -> String {
    format!("zygo: the name {name} of this session is in use; it gets a new name")
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The key of the record or the pane that has the `--name` value `n`, and whether a new session may take it over: only the
/// record of a direct member whose launcher is not live (E§5.3 "Held"), and only when the sweep ran (`swept`), so the
/// mailbox that goes with the key holds no mail older than `[mail] keep`.
fn holder(store: &Store, ws: &Workspace, n: &str, swept: bool) -> Option<(String, bool)> {
    ws.members
        .iter()
        .find(|(_, m)| m.valid_name() == Some(n))
        .map(|(k, m)| (k.clone(), swept && m.direct && store.live_session(m).is_none()))
        .or_else(|| ws.saved_panes().find(|p| p.valid_name() == Some(n)).map(|p| (p.key.clone(), false)))
}

/// True when `new/` of `key` holds no message. An error of the read counts as mail, so nothing is removed.
fn no_unread(paths: &Paths, ws_id: &str, key: &str) -> bool {
    matches!(mail_store::unread(&mail_dir(paths, ws_id), key), Ok(0))
}

/// The sweep rule (E§5.6) on `ws`, for a caller that holds `mail/lock` exclusive and `lock`. A stale record is the
/// record of a direct member whose launcher is not live. The unread messages of a stale record that are older than
/// `keep` at `at` (the ULID time of the file name, no file is opened) are deleted; then a stale record with no unread
/// mail is removed from `ws`, and each other stale record is set to `ended`. A pane member record and a record whose
/// launcher is live do not change; with `closed`, the record of a pane member that is `ended`, not live and on no
/// saved pane is stale too (nothing can resume it). Returns the removed keys, in key order: the caller removes their maildirs
/// (`remove_maildir_held`) after its write.
fn sweep_held(store: &Store, ws: &mut Workspace, keep: Duration, at: SystemTime, closed: bool) -> Vec<String> {
    let mail = store.dir().join("mail");
    let live = store.live_direct(ws);
    let gone_pane = |k: &String, m: &MemberRecord| {
        closed
            && m.state == MemberState::Ended
            && store.live_session(m).is_none()
            && !ws.saved_panes().any(|p| p.key == *k)
            && !ws.fresh_members.contains(k)
    };
    let stale: Vec<String> =
        ws.members.iter().filter(|(k, m)| if m.direct { !live.contains(*k) } else { gone_pane(k, m) }).map(|(k, _)| k.clone()).collect();
    let mut gone = Vec::new();
    for k in stale {
        // Mail older than `[mail] keep` is not handed to a later session: it goes first.
        let _ = mail_store::drop_unread_older(&mail, &k, keep, at);
        // An error of the read counts as mail, so nothing is removed.
        if matches!(mail_store::unread(&mail, &k), Ok(0)) {
            ws.members.remove(&k);
            gone.push(k);
        } else if let Some(m) = ws.members.get_mut(&k) {
            m.state = MemberState::Ended;
        }
    }
    gone
}

/// The sweep of stale records (E§5.6; the rule: `sweep_held`), under `mail/lock` held exclusive and then `lock` (each
/// at most `bound`), at `now` (unix seconds). Returns the removed keys, in key order; their maildirs are removed after
/// the write. With `mail/lock` not taken, with `lock` not taken, or with no state, it changes nothing and returns none.
/// The same for a `now` that `SystemTime` cannot hold: no lock is taken. `Store` holds the sessions directory of its
/// `Paths`, so `sessions_dir` is not read (the signature is of E§11).
pub fn sweep(store: &Store, _sessions_dir: &Path, keep: Duration, now: u64, bound: Duration) -> Vec<String> {
    sweep_with(store, keep, now, bound, false)
}

/// [`sweep`] that also removes the record of each closed pane: `ended`, on no saved pane, not live, no unread mail
/// (auto-tmux M5). A wrapped launch runs it, because each of its clean exits leaves one.
pub fn sweep_closed(store: &Store, keep: Duration, now: u64, bound: Duration) -> Vec<String> {
    sweep_with(store, keep, now, bound, true)
}

fn sweep_with(store: &Store, keep: Duration, now: u64, bound: Duration, closed: bool) -> Vec<String> {
    let Some(at) = UNIX_EPOCH.checked_add(Duration::from_secs(now)) else {
        return Vec::new();
    };
    with_exclusive(store, bound, |mail_held| {
        if !mail_held {
            return Vec::new();
        }
        let Ok(Some(ws)) = store.read() else { return Vec::new() };
        for (key, member) in &ws.members {
            if store.live_session(member).is_none()
                && (member.direct
                    || (closed
                        && member.state == MemberState::Ended
                        && !ws.saved_panes().any(|pane| pane.key == *key)
                        && !ws.fresh_members.contains(key)))
                && let Some(owner) = owner(member)
                && crate::mail::retire_locked(store, key, owner).is_err()
            {
                return Vec::new();
            }
        }
        let mut gone: Vec<String> = Vec::new();
        let written = store.update_existing(bound, &mut |current| {
            if !same_owners(&ws, current) {
                bail!("workspace members changed during mail retirement");
            }
            gone = sweep_held(store, current, keep, at, closed);
            Ok(())
        });
        if !matches!(written, Ok(Some(_))) {
            return Vec::new();
        }
        for k in &gone {
            let _ = remove_maildir_held(store, k);
        }
        gone
    })
}

/// Makes the zygo session `session` (client `kind`) a direct member of the workspace of `common_dir`, the canonical
/// git common dir of the checkout whose top level is `top` (E§5). `name` is the `--name` of the launch. Under
/// `mail/lock` held exclusive (at most [`WAIT`]) and then `lock` (at most [`LOCK_WAIT`]), in one write:
///
/// - no state: the state is created (see the module text); the name and the main worktree come from one `git worktree
///   list` at `top`, bounded by `git_bound`;
/// - the sweep (E§5.6): for each stale record (a direct member whose launcher is not live), the unread messages older
///   than `keep` (`[mail] keep`, by the ULID time of the file name) are deleted; then a record with no unread mail is
///   removed, and its maildir after the write, and one with unread mail is set to `ended`. With `mail/lock` not taken
///   there is no sweep, and no stale record gives its key to this session;
/// - the name (E§5.3): `name`, else the first candidate of [`name_candidates`] for the workspace name and id that is
///   not held. A name that a stale record has is taken with the key of that record, so its mailbox
///   goes to this session;
/// - the record: new, with `direct`, state `running`, `zygo_session`, the name and `name_derived`. It holds no
///   argument of the launch (E AU12).
///
/// An `Err` writes nothing: a state that cannot be read, a git failure for a new state, a lock that stays held, or a
/// `name` that a pane member or a running direct member holds.
pub fn join(
    paths: &Paths,
    top: &Path,
    common_dir: &Path,
    session: &str,
    kind: Agent,
    name: Option<&str>,
    git_bound: Duration,
    keep: Duration,
) -> Result<Enlisted, JoinError> {
    join_within(paths, top, common_dir, session, kind, name, git_bound, keep, WAIT)
}

/// [`join`] with the bound of `mail/lock` given (`join` gives [`WAIT`]). A test that holds `mail/lock` gives zero, so
/// it waits for nothing.
pub fn join_within(
    paths: &Paths,
    top: &Path,
    common_dir: &Path,
    session: &str,
    kind: Agent,
    name: Option<&str>,
    git_bound: Duration,
    keep: Duration,
    mail_wait: Duration,
) -> Result<Enlisted, JoinError> {
    if !valid_session_id(session) {
        return Err(JoinError::Failed("invalid session id".into()));
    }
    let store = Store::open(paths, &workspace_id(common_dir));
    // The main worktree is read only for a new state; a state that cannot be read is never changed (E§5.2).
    let main_root = match store.read().map_err(|e| JoinError::Failed(e.to_string()))? {
        Some(_) => top.to_path_buf(),
        None => find_checkout(top, git_bound, &paths.workspace_cache_dir()).map_err(|e| JoinError::Failed(e.message))?.2,
    };
    let found = Found { top: top.to_path_buf(), common_dir: common_dir.to_path_buf(), main_root, state_seen: false };
    join_at(paths, &found, session, &JoinStart::of(kind), name, keep, mail_wait)
}

/// The own session argument of a start (AU94): the value of a session flag of the client
/// (`ClientSpec::session_id_flags`) with exactly one value, by the walk of AU30.
fn own_session(kind: Agent, args: &[String]) -> Option<String> {
    let names = kind.spec().session_id_flags;
    crate::args::occurrences(kind, args)
        .into_iter()
        .find(|o| names.contains(&o.name) && o.values.len() == 1)
        .and_then(|o| o.values.into_iter().next())
}

/// W-C9 (E§5.4): the key of a record, not `ended` and not stale, whose agent session is `own`: its committed
/// `agent_session`, or the `agent_session` of its `pending` while the launcher of that start is live. A stale record is
/// the record of a direct member whose launcher is not live (E§5.6).
fn session_holder(store: &Store, ws: &Workspace, own: &str) -> Option<String> {
    let pending_live = |m: &MemberRecord| store.live_session(&MemberRecord { zygo_session: None, ..m.clone() }).is_some();
    ws.members
        .iter()
        .filter(|(_, m)| m.state != MemberState::Ended && !(m.direct && store.live_session(m).is_none()))
        .find(|(_, m)| {
            m.agent_session.as_deref() == Some(own) || (m.pending.as_ref().and_then(|p| p.agent_session.as_deref()) == Some(own) && pending_live(m))
        })
        .map(|(k, _)| k.clone())
}

/// The write of a direct start (E§5.2, E§5.3, E§5.4, E§5.5), with no git call: the checkout is `found`. Under `mail/lock`
/// held exclusive (at most `mail_wait`) and then `lock` (at most [`LOCK_WAIT`]), in one write:
///
/// - no state, and none seen before (`found.state_seen`): the state is created (see the module text) with the name of
///   AU2 from the folder of `found.main_root`. A state that was seen and is gone now makes no state again: the reason
///   is `no workspace state for <id>` (E§8);
/// - the sweep (E§5.6) as in [`join`];
/// - W-C9 (E§5.4): the own session argument of `start.args` held by another record ([`session_holder`]) gives the
///   reason `agent session <id> belongs to pane <key>` (the caller escapes it) and writes nothing;
/// - the name (E§5.3) as in [`join`], from the name of the state;
/// - the record (E§5.5): new, with `direct`, state `running`, `launch = { kind, events_off }`, `pending` (this zygo
///   session, the own session argument, the start time), the committed `zygo_session`, `config_dir`, `program`, the
///   name and `name_derived`. It holds no argument of the launch (E AU12).
#[allow(clippy::too_many_arguments)]
pub fn join_at(
    paths: &Paths,
    found: &Found,
    session: &str,
    start: &JoinStart,
    name: Option<&str>,
    keep: Duration,
    mail_wait: Duration,
) -> Result<Enlisted, JoinError> {
    join_at_inner(paths, found, session, start, name, keep, mail_wait, false)
}

/// Joins for a launcher that confirms the selected session through its callback.
#[allow(clippy::too_many_arguments)]
pub fn join_at_deferred(
    paths: &Paths,
    found: &Found,
    session: &str,
    start: &JoinStart,
    name: Option<&str>,
    keep: Duration,
    mail_wait: Duration,
) -> Result<Enlisted, JoinError> {
    join_at_inner(paths, found, session, start, name, keep, mail_wait, true)
}

#[allow(clippy::too_many_arguments)]
fn join_at_inner(
    paths: &Paths,
    found: &Found,
    session: &str,
    start: &JoinStart,
    name: Option<&str>,
    keep: Duration,
    mail_wait: Duration,
    defer_confirmation: bool,
) -> Result<Enlisted, JoinError> {
    let trust_selection = !defer_confirmation || start.events_off;
    let failed = |t: String| JoinError::Failed(t);
    if !valid_session_id(session) {
        return Err(failed("invalid session id".into()));
    }
    let id = workspace_id(&found.common_dir);
    let store = Store::open(paths, &id);
    // A state that cannot be read is never changed (E§5.2). A state seen here or by the caller is not made again.
    let seen = store.read().map_err(|e| failed(e.to_string()))?.is_some() || found.state_seen;
    // The name of a new state (AU2).
    let fresh = (!seen).then(|| {
        let taken: Vec<String> = list_all(paths).into_iter().filter(|(i, _)| *i != id).filter_map(|(_, r)| r.ok().map(|w| w.name)).collect();
        let folder = found.main_root.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        unique_name(&slug(&folder), &|n| taken.iter().any(|t| t == n))
    });
    let gone_line = format!("no workspace state for {id}");
    let own = own_session(start.kind, &start.args);
    let resume = resume_of(start.kind, &start.args);
    let enlisted = start_write(&store, mail_wait, |mail_held, changed| {
        if !mail_held {
            return Err(failed("mail lock busy".into()));
        }
        let before = store.read().map_err(|e| failed(e.to_string()))?;
        if let Some(ws) = &before {
            for (key, member) in &ws.members {
                if member.direct
                    && store.live_session(member).is_none()
                    && let Some(owner) = owner(member)
                {
                    crate::mail::retire_locked(&store, key, owner).map_err(|e| failed(e.to_string()))?;
                }
            }
        }
        let mut out = None;
        let mut held_line = None;
        let mut reason = None;
        let mut gone: Vec<String> = Vec::new();
        let mut note = None;
        let mut write = |ws: &mut Workspace| {
            if before.as_ref().is_some_and(|old| !same_owners(old, ws)) {
                *changed = true;
                bail!("workspace members changed during mail retirement");
            }
            gone.clear();
            let mut created = false;
            if ws.name.is_empty() {
                let Some(name) = &fresh else {
                    reason = Some(gone_line.clone());
                    bail!("{gone_line}")
                };
                ws.name = name.clone();
                ws.tmux_session = format!("zygo-{name}");
                ws.common_dir = found.common_dir.clone();
                ws.main_root = found.main_root.clone();
                ws.phase_since = now_secs();
                ws.auto_enlisted = true;
                created = true;
            }
            if mail_held {
                gone = sweep_held(&store, ws, keep, SystemTime::now(), false);
            }
            if let Some(own) = own.as_deref()
                && let Some(other) = session_holder(&store, ws, own)
            {
                reason = Some(format!("agent session {own} belongs to pane {other}"));
                bail!("W-C9");
            }
            // Only a confirmed resume can recover an earlier key; a reused name gets a fresh key.
            let mut back: Option<Resumed> = None;
            let (taken_key, member_name) = match name {
                Some(n) => match holder(&store, ws, n, mail_held) {
                    None => (None, Some(n.to_string())),
                    Some((_k, true)) => (None, Some(n.to_string())),
                    Some((k, false)) => {
                        let line = if ws.members.get(&k).is_some_and(|m| m.direct) {
                            format!("zygo: name {n} belongs to a running session ({k}); nothing started")
                        } else {
                            format!("zygo: name {n} belongs to pane {k}; nothing started")
                        };
                        held_line = Some(line);
                        bail!("the name is held");
                    }
                },
                None => {
                    let listed = resume.as_deref().and_then(|o| resumed(ws, start.kind, o));
                    match listed {
                        Some(r) if !r.held => {
                            let free = key_free(&store, ws, start.kind, resume.as_deref().unwrap_or_default(), &r.key, &[]);
                            let name = r.name.clone();
                            back = Some(r);
                            (free.then(|| back.as_ref().map(|r| r.key.clone())).flatten(), Some(name))
                        }
                        r => {
                            note = r.map(|r| name_gone_line(&r.name));
                            (None, next_name(ws, &name_candidates(&ws.name, &id)))
                        }
                    }
                }
            };
            let key = taken_key.unwrap_or_else(|| loop {
                let k = new_pane_key();
                if !ws.members.contains_key(&k)
                    && !before.as_ref().is_some_and(|old| old.members.contains_key(&k))
                    && !ws.saved_panes().any(|p| p.key == k)
                    && !ws.fresh_members.contains(&k)
                {
                    break k;
                }
            });
            let now = now_secs();
            let mut rec = MemberRecord::new(start.kind);
            rec.launch.events_off = start.events_off;
            rec.pending = Some(Pending {
                zygo_session: session.to_string(),
                agent_session: own.clone(),
                own_session: own.is_some(),
                started_at: now,
                ..Default::default()
            });
            rec.zygo_session = Some(session.to_string());
            rec.first_started_at = Some(now);
            rec.config_dir = start.config_dir.clone();
            rec.program = start.program.clone();
            rec.state = MemberState::Running;
            rec.name_derived = back.as_ref().map_or(name.is_none() && member_name.is_some(), |r| r.name_derived);
            // A deferred selection is confirmed only by the callback.
            rec.agent_session = trust_selection.then(|| resume.clone()).flatten();
            rec.name = member_name.clone();
            rec.direct = true;
            if trust_selection && let Some(own) = back.as_ref().and_then(|_| resume.as_deref()) {
                take_from_old(ws, start.kind, own, &key, &|m| store.live_session(m).is_some());
            }
            let previous = ws.members.insert(key.clone(), rec.clone());
            if trust_selection
                && note.is_none()
                && let Some(selected) = resume.as_deref()
            {
                if crate::selection::commit(ws, &key, session, selected, name, false).is_none() {
                    held_line = Some("zygo: the selected session identity is already in use; nothing started".to_string());
                    bail!("the selected session identity is already in use");
                }
                rec = ws.members.get(&key).cloned().unwrap_or(rec);
            }
            let member_name = rec.name.clone();
            out = Some(Enlisted {
                ws_id: id.clone(),
                key,
                name: member_name,
                created,
                ws_name: ws.name.clone(),
                written: rec,
                previous,
                note: note.clone(),
            });
            Ok(())
        };
        // A state seen before is written only while it exists: one that went away is not made again (E§8).
        let written = if seen {
            match store.update_existing(LOCK_WAIT, &mut write) {
                Ok(None) => return Err(failed(gone_line.clone())),
                r => r.map(|_| ()),
            }
        } else {
            store.update(LOCK_WAIT, &mut write).map(|_| ())
        };
        if let Some(line) = held_line {
            return Err(JoinError::NameHeld(line));
        }
        if let Some(r) = reason {
            return Err(failed(r));
        }
        written.map_err(|e| failed(format!("could not write the member record: {e}")))?;
        for k in &gone {
            let _ = remove_maildir_held(&store, k);
        }
        out.ok_or_else(|| failed("could not write the member record".into()))
    })?;
    if trust_selection
        && let Some(selected) = resume.as_deref()
        && let Err(err) = crate::mail::restore(&store, &enlisted.key, session, start.kind, selected)
    {
        let message = match leave(paths, &enlisted, session) {
            Ok(()) => err.to_string(),
            Err(cleanup) => format!("{err}; could not clean up failed launch: {cleanup}"),
        };
        return Err(failed(message));
    }
    Ok(enlisted)
}

/// The commit of the exit write (E§5.5, as `record_exit` of the member wrapper): a `pending` of `session` that no hook
/// committed becomes the committed start: `zygo_session`, `first_started_at` when absent or 0 (and its time is not 0),
/// and its `agent_session` only when it is not the user's own session argument, which only a hook commits.
fn commit_pending(m: &mut MemberRecord, session: &str) {
    if !m.pending.as_ref().is_some_and(|p| p.zygo_session == session) {
        return;
    }
    let Some(p) = m.pending.take() else { return };
    if m.first_started_at.unwrap_or(0) == 0 && p.started_at != 0 {
        m.first_started_at = Some(p.started_at);
    }
    m.zygo_session = Some(p.zygo_session);
    if p.agent_session.is_some() && !p.own_session {
        m.agent_session = p.agent_session;
    }
}

/// The undo of a direct start whose agent was not spawned (E§5.5, the rule of `undo_start` of the member wrapper),
/// under `lock` (at most [`WAIT`]): when the record of `e.key` is still exactly `e.written`, the record of `e.previous`
/// comes back, or the key loses its record when there was none. A record that another write changed since, and a state
/// that is gone, do not change. Restored mail is retired before the record is reverted.
pub fn undo(paths: &Paths, e: &Enlisted) -> anyhow::Result<()> {
    let store = Store::open(paths, &e.ws_id);
    with_exclusive(&store, WAIT, |mail_held| {
        if !mail_held {
            bail!("mail lock busy");
        }
        if !store.read()?.is_some_and(|ws| ws.members.get(&e.key) == Some(&e.written)) {
            return Ok(());
        }
        let mut expected = e.written.clone();
        if expected.agent_session.is_some()
            && let Some(session) = owner(&expected).map(str::to_owned)
        {
            crate::mail::retire_locked(&store, &e.key, &session)?;
            expected.extra.insert("mail_retired".into(), serde_json::Value::String(session));
        }
        let mut same = false;
        let written = store.update_existing(WAIT, &mut |ws| {
            same = ws.members.get(&e.key) == Some(&expected);
            if !same {
                bail!("the record changed");
            }
            match &e.previous {
                Some(r) => {
                    ws.members.insert(e.key.clone(), r.clone());
                }
                None if no_unread(paths, &e.ws_id, &e.key) => {
                    ws.members.remove(&e.key);
                }
                None => {
                    if let Some(m) = ws.members.get_mut(&e.key) {
                        m.state = MemberState::Ended;
                    }
                }
            }
            Ok(())
        });
        match written {
            Ok(_) => Ok(()),
            Err(_) if !same => Ok(()),
            Err(err) => Err(anyhow!("{err}")),
        }
    })
}

/// The end of the session of [`join`] (E§5.5), under `mail/lock` held exclusive and then `lock`: the record of `e.key`,
/// when it is still the direct record of `session`, is removed with its maildir when `new/` holds no message; with
/// unread mail, or with `mail/lock` not taken, it is set to `ended`, so a resume of that session gets the mail
/// and the sweep removes it later. A state that is gone and a record of another session change nothing.
pub fn leave(paths: &Paths, e: &Enlisted, session: &str) -> anyhow::Result<()> {
    let store = Store::open(paths, &e.ws_id);
    crate::mail::retire(&store, &e.key, session)?;
    with_exclusive(&store, WAIT, |mail_held| {
        let (mut own, mut removed) = (false, false);
        let written = store.update_existing(WAIT, &mut |ws| {
            removed = false;
            own = ws.members.get(&e.key).is_some_and(|m| {
                m.direct && (m.zygo_session.as_deref() == Some(session) || m.pending.as_ref().is_some_and(|p| p.zygo_session == session))
            });
            if !own {
                bail!("not the record of this session");
            }
            if mail_held && no_unread(paths, &e.ws_id, &e.key) {
                ws.members.remove(&e.key);
                removed = true;
            } else if let Some(m) = ws.members.get_mut(&e.key) {
                commit_pending(m, session);
                m.state = MemberState::Ended;
            }
            Ok(())
        });
        match written {
            // A state that is gone, or a record of another session: nothing to do.
            Ok(None) => return Ok(()),
            Err(_) if !own => return Ok(()),
            Err(err) => return Err(anyhow!("{err}")),
            Ok(Some(_)) => {}
        }
        if removed {
            let _ = remove_maildir_held(&store, &e.key);
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Launch, Pending};
    use std::fs;
    use std::path::PathBuf;
    use tempfile::TempDir;
    use zygo_core::file_lock::{FileLock, Mode};

    const SID: &str = "01JTESTSESSIONAAAAAAAAAAAA";
    const OTHER: &str = "01JTESTSESSIONBBBBBBBBBBBB";
    const DEAD: &str = "01JTESTSESSIONCCCCCCCCCCCC";
    const OWN: &str = "11111111-1111-4111-8111-111111111111";
    const KEEP: Duration = Duration::from_secs(30 * 86_400);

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

    fn agent() -> Agent {
        "claude-code".parse().unwrap()
    }

    /// The checkout `<t>/app` with the common dir `<t>/app/.git`; no git call is made.
    fn found(t: &Path, state_seen: bool) -> Found {
        let top = t.join("app");
        Found { top: top.clone(), common_dir: top.join(".git"), main_root: top, state_seen }
    }

    fn start(args: &[&str]) -> JoinStart {
        JoinStart {
            kind: agent(),
            events_off: false,
            config_dir: Some(PathBuf::from("/cfg")),
            program: Some(PathBuf::from("/bin/claude")),
            args: args.iter().map(|a| a.to_string()).collect(),
        }
    }

    fn join(p: &Paths, f: &Found, s: &JoinStart) -> Result<Enlisted, JoinError> {
        join_at(p, f, SID, s, None, KEEP, Duration::ZERO)
    }

    /// A live session `<sessions_dir>/<id>`: `token` and a held lock on `pid` (unlock, then close, at the drop).
    fn live(p: &Paths, id: &str) -> FileLock {
        let d = p.sessions_dir.join(id);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("token"), "t").unwrap();
        let f = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(d.join("pid")).unwrap();
        FileLock::try_lock(f, Mode::Exclusive).unwrap_or_else(|_| panic!("the pid lock of {id} is held"))
    }

    /// The state of `f`, made by one write with `members`.
    fn seed(p: &Paths, f: &Found, members: &[(&str, MemberRecord)]) -> Store {
        let store = Store::open(p, &workspace_id(&f.common_dir));
        store
            .update(LOCK_WAIT, &mut |ws| {
                ws.name = "app".into();
                ws.tmux_session = "zygo-app".into();
                ws.common_dir = f.common_dir.clone();
                ws.main_root = f.main_root.clone();
                for (k, m) in members {
                    ws.members.insert((*k).into(), m.clone());
                }
                Ok(())
            })
            .unwrap();
        store
    }

    fn rec(direct: bool, state: MemberState, zygo: Option<&str>, agent_session: Option<&str>) -> MemberRecord {
        let mut r = MemberRecord::new(agent());
        r.direct = direct;
        r.state = state;
        r.zygo_session = zygo.map(String::from);
        r.agent_session = agent_session.map(String::from);
        r
    }

    /// One unread message, new now, in the maildir of `key`.
    fn unread_mail(p: &Paths, ws_id: &str, key: &str) {
        let new = mail_dir(p, ws_id).join(key).join("new");
        fs::create_dir_all(&new).unwrap();
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
        fs::write(new.join(format!("{}.json", ulid::Ulid::from_parts(ms, 1))), "{}").unwrap();
    }

    #[test] // no `mail/`, so no `mail/lock` keeps one start out of the write of another
    fn joins_at_one_time_in_a_new_workspace_all_get_a_record() {
        let t = TempDir::new().unwrap();
        let (p, f) = (paths(t.path()), found(t.path(), true));
        let store = seed(&p, &f, &[]);
        let ids: Vec<String> = (0..8).map(|n| format!("01JTESTSESSIONDDDDDDDDDDD{n}")).collect();
        let _live: Vec<FileLock> = ids.iter().map(|id| live(&p, id)).collect();
        let gate = std::sync::Barrier::new(ids.len());
        std::thread::scope(|s| {
            for id in &ids {
                let (p, f, gate) = (&p, &f, &gate);
                s.spawn(move || {
                    gate.wait();
                    join_at(p, f, id, &start(&[]), None, KEEP, Duration::ZERO).unwrap();
                });
            }
        });
        assert_eq!(store.read().unwrap().unwrap().members.len(), ids.len());
    }

    #[test] // E§5.5: the record of the callback write
    fn enlist_join_at_writes_the_record_fields_of_e5_5() {
        let t = TempDir::new().unwrap();
        let p = paths(t.path());
        let f = found(t.path(), false);
        let mut s = start(&["--model", "x", "--resume", OWN]);
        s.events_off = true;
        let e = join(&p, &f, &s).unwrap();
        assert!(e.created);
        assert_eq!((e.ws_name.as_str(), e.previous.clone()), ("app", None));
        let ws = Store::open(&p, &e.ws_id).read().unwrap().unwrap();
        let m = &ws.members[&e.key];
        assert_eq!(m, &e.written);
        assert_eq!(m.launch, Launch { events_off: true, ..Launch::new(agent()) }); // no argument (E AU12)
        assert_eq!(
            (m.state, m.direct, m.name_derived, m.name.as_deref()),
            (MemberState::Running, true, true, Some(name_candidates("app", &e.ws_id)[0].as_str()))
        );
        assert_eq!((m.zygo_session.as_deref(), m.agent_session.as_deref()), (Some(SID), Some(OWN)));
        let pd = m.pending.clone().unwrap();
        assert_eq!((pd.zygo_session.as_str(), pd.agent_session.as_deref(), pd.own_session), (SID, Some(OWN), true));
        assert_ne!(pd.started_at, 0);
        assert_eq!((m.config_dir.clone(), m.program.clone()), (Some(PathBuf::from("/cfg")), Some(PathBuf::from("/bin/claude"))));
        // With no session argument: no agent session in `pending`.
        let e2 = join_at(&p, &f, OTHER, &start(&[]), None, KEEP, Duration::ZERO).unwrap();
        assert!(!e2.created);
        let pd = e2.written.pending.clone().unwrap();
        assert_eq!((pd.zygo_session.as_str(), pd.agent_session, pd.own_session), (OTHER, None, false));
    }

    #[test] // W-C9 (E§5.4): the own session argument is held by a record of another key
    fn enlist_join_at_w_c9_names_the_other_key() {
        let t = TempDir::new().unwrap();
        let p = paths(t.path());
        let f = found(t.path(), true);
        let _l = live(&p, OTHER);
        // A pane record with the committed id; a live direct record with the id in `pending`.
        let mut pending = rec(true, MemberState::Running, None, None);
        pending.pending = Some(Pending { zygo_session: OTHER.into(), agent_session: Some("p-1".into()), started_at: 1, ..Default::default() });
        let store = seed(&p, &f, &[("kaaaaaaaa", rec(false, MemberState::Running, None, Some(OWN))), ("kbbbbbbbb", pending)]);
        let before = fs::read(store.dir().join("workspace.json")).unwrap();
        for (id, other) in [(OWN, "kaaaaaaaa"), ("p-1", "kbbbbbbbb")] {
            let s = start(&["--resume", id]);
            assert_eq!(join(&p, &f, &s), Err(JoinError::Failed(format!("agent session {id} belongs to pane {other}"))));
            let s = start(&["--session-id", id]);
            assert_eq!(join(&p, &f, &s), Err(JoinError::Failed(format!("agent session {id} belongs to pane {other}"))));
        }
        assert_eq!(fs::read(store.dir().join("workspace.json")).unwrap(), before);
        // Another id, or a value after `--`, is no conflict.
        assert!(join(&p, &f, &start(&["--", "--resume", OWN])).is_ok());
        join(&p, &f, &start(&["--resume", "22222222-2222-4222-8222-222222222222"])).unwrap();
    }

    #[test] // W-C9 (E§5.4): an ended record and a stale record hold no id
    fn enlist_join_at_w_c9_passes_over_an_ended_or_stale_record() {
        let t = TempDir::new().unwrap();
        let p = paths(t.path());
        let f = found(t.path(), true);
        let mut pending = rec(false, MemberState::Running, None, None);
        pending.pending = Some(Pending { zygo_session: DEAD.into(), agent_session: Some("p-2".into()), started_at: 1, ..Default::default() });
        let mut stale = rec(true, MemberState::Running, Some(DEAD), Some(OWN));
        stale.name = Some("old".into());
        let store = seed(&p, &f, &[("kaaaaaaaa", rec(false, MemberState::Ended, None, Some(OWN))), ("kbbbbbbbb", stale), ("kcccccccc", pending)]);
        unread_mail(&p, &workspace_id(&f.common_dir), "kbbbbbbbb");
        for id in [OWN, "p-2"] {
            let e = join(&p, &f, &start(&["--resume", id])).unwrap();
            assert!(store.read().unwrap().unwrap().members[&e.key].direct, "{id}");
        }
    }

    #[test] // E§8: the state went away (`zygo ws forget`): the reason only, and no state is made again
    fn enlist_join_at_after_the_state_went_away_gives_only_the_reason() {
        let t = TempDir::new().unwrap();
        let p = paths(t.path());
        let f = found(t.path(), true);
        let id = workspace_id(&f.common_dir);
        assert_eq!(join(&p, &f, &start(&[])), Err(JoinError::Failed(format!("no workspace state for {id}"))));
        assert!(!Store::open(&p, &id).dir().exists());
        // A state folder with no `workspace.json`: the same.
        fs::create_dir_all(Store::open(&p, &id).dir()).unwrap();
        assert_eq!(join(&p, &f, &start(&[])), Err(JoinError::Failed(format!("no workspace state for {id}"))));
        assert!(!Store::open(&p, &id).dir().join("workspace.json").exists());
    }

    #[test] // E§5.5: the agent was not spawned: the record that the key had comes back
    fn enlist_undo_puts_the_previous_record_back() {
        let t = TempDir::new().unwrap();
        let p = paths(t.path());
        let f = found(t.path(), true);
        let mut stale = rec(true, MemberState::Ended, Some(DEAD), Some("c-1"));
        stale.name = Some(name_candidates("app", &workspace_id(&f.common_dir)).remove(0));
        stale.name_derived = true;
        let store = seed(&p, &f, &[("kaaaaaaaa", stale.clone())]);
        unread_mail(&p, &workspace_id(&f.common_dir), "kaaaaaaaa");
        let e = join(&p, &f, &start(&[])).unwrap();
        assert_eq!(e.previous, None);
        undo(&p, &e).unwrap();
        assert!(!store.read().unwrap().unwrap().members.contains_key(&e.key));
    }

    #[test] // E§5.5: a new record goes; a record that another write changed since stays
    fn enlist_undo_removes_a_new_record_and_keeps_a_changed_one() {
        let t = TempDir::new().unwrap();
        let p = paths(t.path());
        let f = found(t.path(), false);
        let e = join(&p, &f, &start(&[])).unwrap();
        let store = Store::open(&p, &e.ws_id);
        undo(&p, &e).unwrap();
        let ws = store.read().unwrap().unwrap();
        assert!(ws.members.is_empty());
        assert_eq!(ws.name, "app"); // the state stays
        let e = join(&p, &f, &start(&[])).unwrap();
        store
            .update_existing(LOCK_WAIT, &mut |ws| {
                ws.members.get_mut(&e.key).unwrap().agent_session = Some("c-2".into());
                Ok(())
            })
            .unwrap();
        let changed = store.read().unwrap().unwrap().members[&e.key].clone();
        undo(&p, &e).unwrap();
        assert_eq!(store.read().unwrap().unwrap().members[&e.key], changed);
        // A state that is gone: nothing to do.
        fs::remove_dir_all(store.dir()).unwrap();
        undo(&p, &e).unwrap();
        assert!(!store.dir().exists());
    }

    #[test] // Exit removes the active record and retains unread mail privately.
    fn enlist_leave_retains_unread_mail_privately() {
        let t = TempDir::new().unwrap();
        let p = paths(t.path());
        let f = found(t.path(), false);
        let e = join(&p, &f, &start(&["--resume", OWN])).unwrap();
        unread_mail(&p, &e.ws_id, &e.key);
        // A record with only `pending` naming this session is still its record.
        let store = Store::open(&p, &e.ws_id);
        store
            .update_existing(LOCK_WAIT, &mut |ws| {
                ws.members.get_mut(&e.key).unwrap().zygo_session = None;
                Ok(())
            })
            .unwrap();
        leave(&p, &e, SID).unwrap();
        assert!(!store.read().unwrap().unwrap().members.contains_key(&e.key));
        assert!(!mail_dir(&p, &e.ws_id).join(&e.key).exists());
        let retained = mail_dir(&p, &e.ws_id).join("retained");
        let owners: Vec<_> = fs::read_dir(retained).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(owners.len(), 1);
        let messages: Vec<_> = fs::read_dir(&owners[0]).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(messages.len(), 1);
        assert_eq!(fs::read(&messages[0]).unwrap(), b"{}");
        // A leave of another session changes nothing.
        let before = fs::read(store.dir().join("workspace.json")).unwrap();
        leave(&p, &e, OTHER).unwrap();
        assert_eq!(fs::read(store.dir().join("workspace.json")).unwrap(), before);
    }
}
