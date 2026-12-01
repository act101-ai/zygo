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
//! No tmux call is made here. Nothing here reads a file of the repository: a derived member name comes from the name
//! of the worktree folder (M-C6, E§7.1).

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail};
use zygo_core::ids::valid_member_name;
use zygo_core::paths::Paths;
use zygo_core::Agent;

use crate::identity::{new_pane_key, slug, unique_name, workspace_id};
use crate::mail::{mail_dir, remove_maildir_held, store as mail_store, with_exclusive};
use crate::state::{list_all, valid_session_id, MemberRecord, MemberState, Store, Workspace};
use crate::up::find_checkout;

/// The longest member name (M§6).
const NAME_MAX: usize = 32;

/// The wait for `mail/lock` held exclusive (E§5.5, E§5.6), and for `lock` of the leave write.
pub const WAIT: Duration = Duration::from_secs(2);

/// The wait for `lock` of the join write (E§5.2: 5 s, as for launchers).
pub const LOCK_WAIT: Duration = Duration::from_secs(5);

/// The line of a `--name` launch outside a git repository (E§8).
pub const NAME_NEEDS_REPO: &str = "zygo: --name needs a git repository; nothing started";

/// The membership that [`join`] wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enlisted {
    pub ws_id: String,
    /// The member key: of the pane-key form, on no pane.
    pub key: String,
    /// None only when the derived name and its 98 numbered forms are all held (E AU5).
    pub name: Option<String>,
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

/// The member slug of a folder name (E§5.3): lower case; each character outside `[a-z0-9-]` as `-`; runs of `-` as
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

/// The candidates of a derived name (E§5.3), in order: the member slug of `folder`, then `<slug>-2` to `<slug>-99`,
/// with the slug cut so that each has at most 32 characters. A caller passes over one that fails
/// `valid_member_name` (a reserved word) or that is held.
pub fn name_candidates(folder: &str) -> Vec<String> {
    let base = member_slug(folder);
    let mut out = vec![base.clone()];
    for n in 2..=99u32 {
        let suffix = format!("-{n}");
        let cut: String = base.chars().take(NAME_MAX - suffix.len()).collect();
        out.push(format!("{}{suffix}", cut.trim_end_matches('-')));
    }
    out
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The key of the record or the pane that has the name `n`, and whether a new session may take it over: only the
/// record of a direct member whose launcher is not live (E§5.3 "Held"), and only when the sweep ran (`swept`), so the
/// mailbox that goes with the key holds no mail older than `[mail] keep`.
fn holder(store: &Store, ws: &Workspace, n: &str, swept: bool) -> Option<(String, bool)> {
    ws.members
        .iter()
        .find(|(_, m)| m.valid_name() == Some(n))
        .map(|(k, m)| (k.clone(), swept && m.direct && store.live_session(m).is_none()))
        .or_else(|| ws.panes.iter().find(|p| p.valid_name() == Some(n)).map(|p| (p.key.clone(), false)))
}

/// True when `new/` of `key` holds no message. An error of the read counts as mail, so nothing is removed.
fn no_unread(paths: &Paths, ws_id: &str, key: &str) -> bool {
    matches!(mail_store::unread(&mail_dir(paths, ws_id), key), Ok(0))
}

/// The sweep rule (E§5.6) on `ws`, for a caller that holds `mail/lock` exclusive and `lock`. A stale record is the
/// record of a direct member whose launcher is not live. The unread messages of a stale record that are older than
/// `keep` at `at` (the ULID time of the file name, no file is opened) are deleted; then a stale record with no unread
/// mail is removed from `ws`, and each other stale record is set to `ended`. A pane member record and a record whose
/// launcher is live do not change. Returns the removed keys, in key order: the caller removes their maildirs
/// (`remove_maildir_held`) after its write.
fn sweep_held(store: &Store, ws: &mut Workspace, keep: Duration, at: SystemTime) -> Vec<String> {
    let mail = store.dir().join("mail");
    let live = store.live_direct(ws);
    let stale: Vec<String> = ws.members.iter().filter(|(k, m)| m.direct && !live.contains(*k)).map(|(k, _)| k.clone()).collect();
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
    let Some(at) = UNIX_EPOCH.checked_add(Duration::from_secs(now)) else {
        return Vec::new();
    };
    with_exclusive(store, bound, |mail_held| {
        if !mail_held {
            return Vec::new();
        }
        let mut gone: Vec<String> = Vec::new();
        let written = store.update_existing(bound, &mut |ws| {
            gone = sweep_held(store, ws, keep, at);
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
/// - the name (E§5.3): `name`, else the first candidate of [`name_candidates`] for the folder of `top` that is a valid
///   member name and is not held. A name that a stale record has is taken with the key of that record, so its mailbox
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
    let failed = |t: String| JoinError::Failed(t);
    if !valid_session_id(session) {
        return Err(failed("invalid session id".into()));
    }
    let id = workspace_id(common_dir);
    let store = Store::open(paths, &id);
    // What a new state needs; none when the state exists. A state that cannot be read is never changed (E§5.2).
    let fresh = match store.read().map_err(|e| failed(e.to_string()))? {
        Some(_) => None,
        None => {
            let (co, _, main_root) = find_checkout(top, git_bound, &paths.workspace_cache_dir()).map_err(|e| failed(e.message))?;
            let taken: Vec<String> = list_all(paths).into_iter().filter(|(i, _)| *i != id).filter_map(|(_, r)| r.ok().map(|w| w.name)).collect();
            let folder = main_root.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            Some((unique_name(&slug(&folder), &|n| taken.iter().any(|t| t == n)), co.common_dir, main_root))
        }
    };
    let folder = top.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    with_exclusive(&store, mail_wait, |mail_held| {
        let mut out = None;
        let mut held_line = None;
        let mut gone: Vec<String> = Vec::new();
        let written = store.update(LOCK_WAIT, &mut |ws: &mut Workspace| {
            gone.clear();
            if ws.name.is_empty() {
                let Some((name, common_dir, main_root)) = &fresh else { bail!("no workspace state for {id}") };
                ws.name = name.clone();
                ws.tmux_session = format!("zygo-{name}");
                ws.common_dir = common_dir.clone();
                ws.main_root = main_root.clone();
                ws.phase_since = now_secs();
                ws.auto_enlisted = true;
            }
            if mail_held {
                gone = sweep_held(&store, ws, keep, SystemTime::now());
            }
            // The key of the stale record whose name this session takes, or none for a new key.
            let (taken_key, member_name) = match name {
                Some(n) => match holder(&store, ws, n, mail_held) {
                    None => (None, Some(n.to_string())),
                    Some((k, true)) => (Some(k), Some(n.to_string())),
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
                None => name_candidates(&folder)
                    .into_iter()
                    .filter(|c| valid_member_name(c))
                    .find_map(|c| match holder(&store, ws, &c, mail_held) {
                        None => Some((None, Some(c))),
                        Some((k, true)) => Some((Some(k), Some(c))),
                        Some((_, false)) => None,
                    })
                    .unwrap_or((None, None)),
            };
            let key = taken_key.unwrap_or_else(|| loop {
                let k = new_pane_key();
                if !ws.members.contains_key(&k) && !ws.panes.iter().any(|p| p.key == k) && !ws.fresh_members.contains(&k) {
                    break k;
                }
            });
            let mut rec = MemberRecord::new(kind);
            rec.zygo_session = Some(session.to_string());
            rec.first_started_at = Some(now_secs());
            rec.state = MemberState::Running;
            rec.name_derived = name.is_none() && member_name.is_some();
            rec.name = member_name.clone();
            rec.direct = true;
            ws.members.insert(key.clone(), rec);
            out = Some(Enlisted { ws_id: id.clone(), key, name: member_name });
            Ok(())
        });
        if let Some(line) = held_line {
            return Err(JoinError::NameHeld(line));
        }
        written.map_err(|e| failed(format!("could not write the member record: {e}")))?;
        for k in &gone {
            let _ = remove_maildir_held(&store, k);
        }
        out.ok_or_else(|| failed("could not write the member record".into()))
    })
}

/// The end of the session of [`join`] (E§5.5), under `mail/lock` held exclusive and then `lock`: the record of `e.key`,
/// when it is still the direct record of `session`, is removed with its maildir when `new/` holds no message; with
/// unread mail, or with `mail/lock` not taken, it is set to `ended`, so the next session with that name gets the mail
/// and the sweep removes it later. A state that is gone and a record of another session change nothing.
pub fn leave(paths: &Paths, e: &Enlisted, session: &str) -> anyhow::Result<()> {
    let store = Store::open(paths, &e.ws_id);
    with_exclusive(&store, WAIT, |mail_held| {
        let (mut own, mut removed) = (false, false);
        let written = store.update_existing(WAIT, &mut |ws| {
            removed = false;
            own = ws.members.get(&e.key).is_some_and(|m| m.direct && m.zygo_session.as_deref() == Some(session));
            if !own {
                bail!("not the record of this session");
            }
            if mail_held && no_unread(paths, &e.ws_id, &e.key) {
                ws.members.remove(&e.key);
                removed = true;
            } else if let Some(m) = ws.members.get_mut(&e.key) {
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
