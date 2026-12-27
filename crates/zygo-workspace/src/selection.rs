//! Resolve a native conversation selection against the workspace's saved identities.

use std::fs;
use std::path::Path;

use anyhow::{anyhow, bail};
use serde_json::Value;
use zygo_core::{agent_name, ids::valid_member_name, paths::Paths, session_dir::SessionDir, session_view::SessionView, Agent};

use crate::identity::{valid_pane_key, valid_ws_id};
use crate::state::{Identity, MemberState, Store, Workspace, IDENTITIES_MAX};

/// Resolve an exact name or native identifier before trying generated aliases.
/// An ambiguous result contains the native identifiers for a retry.
pub fn saved(ws: &Workspace, kind: Agent, query: &str) -> Result<Option<Identity>, Vec<String>> {
    let candidates: Vec<_> = ws.identities.iter().filter(|i| i.kind == kind && valid_member_name(&i.name) && !i.agent_session.is_empty()).collect();
    let exact: Vec<_> = candidates.iter().copied().filter(|i| i.name == query || i.agent_session == query).collect();
    let matches = if exact.is_empty() {
        candidates.into_iter().filter(|i| agent_name::matches(&ws.name, &i.name, i.name_derived, query)).collect()
    } else {
        exact
    };
    let mut ids: Vec<String> = matches.iter().map(|i| i.agent_session.clone()).collect();
    ids.sort();
    ids.dedup();
    match ids.len() {
        0 => Ok(None),
        1 => Ok(matches.into_iter().find(|i| i.agent_session == ids[0]).cloned()),
        _ => Err(ids),
    }
}

/// Read selectors from parsed option occurrences, not from their value tokens.
/// The last native selector wins; a fork is independent of that selection.
pub fn effective(kind: Agent, args: &[String]) -> (bool, Option<String>, bool) {
    let mut resume = false;
    let mut session = None;
    let mut fork = false;
    for occurrence in crate::args::occurrences(kind, args) {
        match occurrence.name {
            "--fork" | "--fork-session" => fork = true,
            "--continue" => {
                resume = true;
                session = None;
            }
            "--resume" | "--conversation" | "--session" => {
                resume = true;
                session = occurrence.values.first().filter(|v| !v.is_empty()).cloned();
            }
            _ => {}
        }
    }
    (resume, session, fork)
}

/// Commit the main conversation selected by the current launcher.
/// A stale callback, invalid name, or conflicting active name makes no change.
/// A successful nameless selection returns `Some(None)` and creates no routable identity.
pub fn commit(
    ws: &mut Workspace,
    key: &str,
    zygo_session: &str,
    agent_session: &str,
    explicit: Option<&str>,
    fork: bool,
) -> Option<Option<Identity>> {
    if agent_session.is_empty() || agent_session.len() > 200 || agent_session.chars().any(char::is_control) {
        return None;
    }
    let member = ws.members.get(key)?;
    let owner = match &member.pending {
        Some(pending) => pending.zygo_session == zygo_session,
        None => member.zygo_session.as_deref() == Some(zygo_session),
    };
    if !owner || explicit.is_some_and(|name| !valid_member_name(name)) {
        return None;
    }
    if !fork {
        let confirmed = match &member.pending {
            Some(pending) if pending.own_session => pending.agent_session.as_deref(),
            Some(_) => None,
            None => member.agent_session.as_deref(),
        };
        if confirmed.is_some_and(|id| id != agent_session) {
            return None;
        }
    }
    let kind = member.launch.kind;
    let previous = ws.identities.iter().find(|i| i.kind == kind && i.agent_session == agent_session);
    if fork && previous.is_some() {
        return None;
    }
    let (name, derived) = if let Some(name) = explicit {
        (name.to_string(), false)
    } else if let Some(identity) = previous.filter(|_| !fork).filter(|i| valid_member_name(&i.name)) {
        (identity.name.clone(), identity.name_derived)
    } else if let Some(name) = member.valid_name() {
        (name.to_string(), member.name_derived)
    } else {
        if ws.members.iter().any(|(other_key, other)| {
            other_key != key
                && other.state != MemberState::Ended
                && other.launch.kind == kind
                && (other.agent_session.as_deref() == Some(agent_session)
                    || other.pending.as_ref().and_then(|p| p.agent_session.as_deref()) == Some(agent_session))
        }) {
            return None;
        }
        ws.members.get_mut(key)?.agent_session = Some(agent_session.to_string());
        return Some(None);
    };
    let source_key = previous.filter(|_| !fork).map(|identity| identity.key.as_str());
    let occupied = ws
        .members
        .iter()
        .any(|(other_key, other)| other_key != key && other.state != MemberState::Ended && other.valid_name() == Some(name.as_str()))
        || ws.saved_panes().any(|pane| pane.key != key && Some(pane.key.as_str()) != source_key && pane.valid_name() == Some(name.as_str()));
    if occupied {
        return None;
    }
    let member = ws.members.get_mut(key)?;
    member.name = Some(name.clone());
    member.name_derived = derived;
    member.agent_session = Some(agent_session.to_string());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let identity = Identity { kind, agent_session: agent_session.to_string(), name, name_derived: derived, key: key.to_string(), last_used: now };
    ws.identities.retain(|i| i.kind != kind || i.agent_session != agent_session);
    ws.identities.push(identity.clone());
    let excess = ws.identities.len().saturating_sub(IDENTITIES_MAX);
    ws.identities.drain(..excess);
    Some(Some(identity))
}

/// Check a saved checkout before selection, and record only a requested, observed checkout.
pub fn check_checkout(ws: &mut Workspace, kind: Agent, agent_session: &str, cwd: Option<&Path>, requested: bool) -> anyhow::Result<()> {
    if let Some(saved) = crate::checkout::saved(ws, kind, agent_session) {
        let expected = crate::checkout::verify(&ws.main_root, &saved)?;
        let actual = cwd.ok_or_else(|| anyhow!("cannot confirm saved checkout {}: no observed folder", saved.display()))?;
        let actual = crate::checkout::verify(&ws.main_root, actual)?;
        if actual != expected {
            bail!("saved checkout {} does not match observed folder {}", saved.display(), actual.display());
        }
    } else if requested {
        let actual = cwd.ok_or_else(|| anyhow!("cannot confirm requested checkout: no observed folder"))?;
        crate::checkout::remember(ws, kind, agent_session, actual)?;
    }
    Ok(())
}

/// A missing sidecar means that no selection is waiting. Read errors fail closed.
pub fn identity_pending(dir: &SessionDir) -> bool {
    match fs::read(dir.identity_selection_json()) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes).ok().and_then(|v| v.get("pending").and_then(Value::as_bool)).unwrap_or(true),
    }
}

/// Bind the first authoritative main conversation before producing identity text.
pub fn bind_identity(dir: &SessionDir, paths: &Paths, agent_session: &str) -> anyhow::Result<bool> {
    bind_identity_at(dir, paths, agent_session, None, false)
}

/// Bind a delayed selection only after its observed checkout has been checked.
pub fn bind_identity_at(dir: &SessionDir, paths: &Paths, agent_session: &str, cwd: Option<&Path>, requested: bool) -> anyhow::Result<bool> {
    if !identity_pending(dir) {
        return Ok(true);
    }
    if !dir.root.is_absolute() || !fs::symlink_metadata(&dir.root)?.file_type().is_dir() {
        bail!("invalid session folder");
    }
    let _lock = crate::state::lock_file(&dir.root.join("identity-selection.lock"), crate::snapshot::HOOK_WAIT)?
        .ok_or_else(|| anyhow!("identity selection lock busy"))?;
    if !identity_pending(dir) {
        return Ok(true);
    }
    let sidecar = dir.identity_selection_json();
    let data: Value = serde_json::from_slice(&fs::read(&sidecar)?)?;
    let pending = data.get("pending").and_then(Value::as_bool).ok_or_else(|| anyhow!("invalid identity selection"))?;
    let explicit = match data.get("explicit") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.as_str()),
        _ => bail!("invalid explicit identity"),
    };
    let fork = data.get("fork").and_then(Value::as_bool).ok_or_else(|| anyhow!("invalid identity fork"))?;
    match data.get("expected") {
        None | Some(Value::Null) => {}
        Some(Value::String(expected)) if expected == agent_session => {}
        Some(Value::String(_)) => bail!("identity selection refused"),
        _ => bail!("invalid expected identity"),
    }
    if !pending {
        return Ok(true);
    }
    let view = SessionView::load(dir)?;
    let member = &view.workspace.as_ref().ok_or_else(|| anyhow!("identity selection has no workspace"))?.member;
    if !valid_ws_id(&member.ws_id) || !valid_pane_key(&member.pane) {
        bail!("invalid identity workspace member");
    }
    let store = Store::open(paths, &member.ws_id);
    let result = store.update_existing(crate::snapshot::HOOK_WAIT, &mut |ws| {
        let kind = ws.members.get(&member.pane).ok_or_else(|| anyhow!("identity member missing"))?.launch.kind;
        check_checkout(ws, kind, agent_session, cwd, requested)?;
        let identity = commit(ws, &member.pane, &view.session, agent_session, explicit, fork).ok_or_else(|| anyhow!("identity selection refused"))?;
        let mut current = SessionView::load(dir)?;
        if current.session != view.session {
            bail!("session changed during identity selection");
        }
        let current_member = &mut current.workspace.as_mut().ok_or_else(|| anyhow!("identity workspace missing"))?.member;
        if current_member.ws_id != member.ws_id || current_member.pane != member.pane {
            bail!("workspace changed during identity selection");
        }
        current_member.name = identity.map(|identity| identity.name);
        current.save(dir)?;
        Ok(())
    })?;
    if result.is_none() {
        bail!("identity workspace missing");
    }
    if !fork {
        let kind =
            store.read()?.and_then(|ws| ws.members.get(&member.pane).map(|m| m.launch.kind)).ok_or_else(|| anyhow!("identity member missing"))?;
        crate::mail::restore(&store, &member.pane, &view.session, kind, agent_session)?;
    }
    match fs::remove_file(sidecar) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
    }
}
