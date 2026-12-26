//! Resolve a native conversation selection against the workspace's saved identities.

use zygo_core::{agent_name, ids::valid_member_name, Agent};

use crate::state::{Identity, MemberState, Workspace, IDENTITIES_MAX};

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
pub fn commit(ws: &mut Workspace, key: &str, zygo_session: &str, agent_session: &str, explicit: Option<&str>, fork: bool) -> Option<Identity> {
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
    let kind = member.launch.kind;
    let previous = ws.identities.iter().find(|i| i.kind == kind && i.agent_session == agent_session);
    if fork && previous.is_some() {
        return None;
    }
    let (name, derived) = if let Some(name) = explicit {
        (name.to_string(), false)
    } else if let Some(identity) = previous.filter(|_| !fork).filter(|i| valid_member_name(&i.name)) {
        (identity.name.clone(), identity.name_derived)
    } else {
        (member.valid_name()?.to_string(), member.name_derived)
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
    Some(identity)
}
