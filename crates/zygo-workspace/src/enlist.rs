//! Automatic enlistment: a session that `zygo claude` or `zygo opencode` starts in a git repository, outside a pane
//! of the workspace's tmux session, is a member of that repository's workspace with no pane. The launcher calls
//! [`join`] before it writes the session view and [`leave`] when its agent ended.
//!
//! The workspace is the one of the git common dir (W§5), so the main checkout and each linked worktree are one
//! workspace. When no state exists, `join` creates it in the form that `zygo up` reads: phase `down`, no tmux socket,
//! no windows and no panes; the name is the one `zygo up` would give, and `tmux_session` is `zygo-<name>` (AU84)
//! although no tmux session exists. The record has `no_pane = true` and a new pane key that is on no pane, so the
//! mailbox, the hooks and the mail tools use it as they use every member key.
//!
//! No tmux call is made here. Nothing here reads a file of the repository: the default member name comes from the
//! name of the worktree folder and from the session id (M-C6).

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail};
use zygo_core::ids::valid_member_name;
use zygo_core::paths::Paths;
use zygo_core::Agent;

use crate::identity::{new_pane_key, slug, unique_name, workspace_id};
use crate::state::{list_all, valid_session_id, MemberRecord, MemberState, Store, Workspace};
use crate::up::find_checkout;

/// The longest member name (M§6).
const NAME_MAX: usize = 32;

/// The wait for `lock` of the join and leave writes, and for `mail/lock` of a maildir removal.
pub const WAIT: Duration = Duration::from_secs(2);

/// The membership that [`join`] wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enlisted {
    pub ws_id: String,
    /// The member key: a pane key that is on no pane.
    pub key: String,
    pub name: String,
}

/// The default name of a member with no pane: the slug of `folder` (the name of the worktree folder), with `s-` before
/// a slug that does not start with a letter. When that name is not a valid member name (a reserved word) or `taken`
/// holds it, `<name>-<end of the session id>` with the last 4 characters of `session` in lower case, then 5, 6, … until
/// the name is free. Every result passes `valid_member_name`.
pub fn default_name(folder: &str, session: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let mut base = slug(folder);
    if !base.starts_with(|c: char| c.is_ascii_lowercase()) {
        base = format!("s-{base}");
    }
    let cut = |n: usize| -> String { base.chars().take(n).collect::<String>().trim_end_matches('-').to_string() };
    let plain = cut(NAME_MAX);
    if valid_member_name(&plain) && !taken(&plain) {
        return plain;
    }
    let id: Vec<char> = session.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect();
    for n in 4..=id.len().min(NAME_MAX - 2) {
        let suffix: String = id[id.len() - n..].iter().collect();
        let name = format!("{}-{suffix}", cut(NAME_MAX - 1 - n));
        if valid_member_name(&name) && !taken(&name) {
            return name;
        }
    }
    unique_name(&format!("s-{}", cut(NAME_MAX - 2)), &|n| !valid_member_name(n) || taken(n))
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Makes the zygo session `session` (client `kind`) a member with no pane of the workspace of `common_dir`, the
/// canonical git common dir of the checkout whose top level is `top`. One write under `lock` (at most [`WAIT`]):
///
/// - no state: the state is created (see the module text); the name and the main worktree come from one `git worktree
///   list` at `top`, bounded by `git_bound`;
/// - each record with no pane whose session is not live (a launcher that did not reach [`leave`]) is removed, and
///   its maildir after the write;
/// - the new record: state `running`, `zygo_session`, `no_pane`, the default name ([`default_name`]) that no other
///   member and no pane holds.
///
/// A state that cannot be read, a git failure for a new state or a lock that stays held is an `Err`, and nothing is
/// written; the caller starts the agent without a membership.
pub fn join(paths: &Paths, top: &Path, common_dir: &Path, session: &str, kind: Agent, git_bound: Duration) -> anyhow::Result<Enlisted> {
    if !valid_session_id(session) {
        bail!("invalid session id");
    }
    let id = workspace_id(common_dir);
    let store = Store::open(paths, &id);
    // What a new state needs; none when the state exists.
    let fresh = match store.read().map_err(|e| anyhow!("{e}"))? {
        Some(_) => None,
        None => {
            let (co, _, main_root) = find_checkout(top, git_bound, &paths.workspace_cache_dir()).map_err(|e| anyhow!("{}", e.message))?;
            let taken: Vec<String> = list_all(paths).into_iter().filter(|(i, _)| *i != id).filter_map(|(_, r)| r.ok().map(|w| w.name)).collect();
            let folder = main_root.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            Some((unique_name(&slug(&folder), &|n| taken.iter().any(|t| t == n)), co.common_dir, main_root))
        }
    };
    let folder = top.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let mut out = None;
    let mut stale: Vec<String> = Vec::new();
    store
        .update(WAIT, &mut |ws: &mut Workspace| {
            stale.clear();
            if ws.name.is_empty() {
                let Some((name, common_dir, main_root)) = &fresh else { bail!("the workspace state went away") };
                ws.name = name.clone();
                ws.tmux_session = format!("zygo-{name}");
                ws.common_dir = common_dir.clone();
                ws.main_root = main_root.clone();
                ws.phase_since = now_secs();
            }
            let dead: Vec<String> = ws.members.iter().filter(|(_, m)| m.no_pane && store.live_session(m).is_none()).map(|(k, _)| k.clone()).collect();
            for k in dead {
                ws.members.remove(&k);
                stale.push(k);
            }
            let key = loop {
                let k = new_pane_key();
                if !ws.members.contains_key(&k) && !ws.panes.iter().any(|p| p.key == k) && !ws.fresh_members.contains(&k) {
                    break k;
                }
            };
            let name = default_name(&folder, session, &|n| {
                ws.members.values().any(|m| m.valid_name() == Some(n)) || ws.panes.iter().any(|p| p.valid_name() == Some(n))
            });
            let mut rec = MemberRecord::new(kind);
            rec.zygo_session = Some(session.to_string());
            rec.first_started_at = Some(now_secs());
            rec.state = MemberState::Running;
            rec.name = Some(name.clone());
            rec.no_pane = true;
            ws.members.insert(key.clone(), rec);
            out = Some(Enlisted { ws_id: id.clone(), key, name });
            Ok(())
        })
        .map_err(|e| anyhow!("{e}"))?;
    for k in &stale {
        let _ = crate::mail::remove_maildir(&store, k, WAIT);
    }
    out.ok_or_else(|| anyhow!("no member record written"))
}

/// The end of the session of [`join`]: removes the record of `e.key` when it still has no pane and belongs to
/// `session`, then its maildir. A state that is gone, a record of another session and a lock that stays held change
/// nothing; the next [`join`] of the workspace removes a record that stayed.
pub fn leave(paths: &Paths, e: &Enlisted, session: &str) -> anyhow::Result<()> {
    let store = Store::open(paths, &e.ws_id);
    let mut removed = false;
    let written = store.update_existing(WAIT, &mut |ws| {
        removed = ws.members.get(&e.key).is_some_and(|m| m.no_pane && m.zygo_session.as_deref() == Some(session));
        if !removed {
            bail!("not the record of this session");
        }
        ws.members.remove(&e.key);
        Ok(())
    });
    if !removed {
        return Ok(());
    }
    written.map_err(|e| anyhow!("{e}"))?;
    let _ = crate::mail::remove_maildir(&store, &e.key, WAIT);
    Ok(())
}
