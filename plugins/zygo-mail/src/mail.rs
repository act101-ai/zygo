//! The mail operations: the send under `mail/lock` (M§5 P1), the read, the names (M§6, M§8) and the stopping check
//! (M§9, AU86) (`zygo_workspace::mail`).

use std::collections::BTreeSet;

#[path = "../../../crates/zygo-core/src/agent_name.rs"]
mod agent_name;
use std::io::ErrorKind;

use crate::store::{self, MailError, Message, Paths, Workspace, BODY_MAX, MAIL_LOCK_WAIT_MS, SUBJECT_MAX};
use crate::text::{rfc3339, ulid};
use crate::Host;

/// One member a message can go to: its pane key and its valid name, if any (AU84).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub key: String,
    pub name: Option<String>,
}

/// Every member in key order, each with its valid name.
pub fn members(ws: &Workspace) -> Vec<Target> {
    ws.members
        .iter()
        .filter(|(_, rec)| rec.addressable())
        .map(|(key, rec)| Target { key: key.clone(), name: rec.valid_name().map(String::from) })
        .collect()
}

/// The targets of `to` (M§8): `all` is every member but the sender; a pane key that is a member is that member;
/// any other `to` is the members with that valid name. No target gives `UnknownTarget` with the valid names.
pub fn resolve(ws: &Workspace, to: &str, sender_key: Option<&str>) -> Result<Vec<Target>, MailError> {
    let all = members(ws);
    if to == "all" {
        return Ok(all.into_iter().filter(|t| Some(t.key.as_str()) != sender_key).collect());
    }
    let mut found: Vec<Target> = if store::valid_pane_key(to) && ws.members.contains_key(to) {
        all.iter().filter(|t| t.key == to).cloned().collect()
    } else {
        all.iter().filter(|t| t.name.as_deref() == Some(to)).cloned().collect()
    };
    if found.is_empty() {
        found = all
            .iter()
            .filter(|t| {
                ws.members
                    .get(&t.key)
                    .is_some_and(|rec| t.name.as_deref().is_some_and(|name| agent_name::matches(&ws.name, name, rec.name_derived, to)))
            })
            .cloned()
            .collect();
    }
    if found.len() > 1 {
        return Err(MailError::AmbiguousTarget {
            choices: found.iter().map(|t| format!("{} ({})", t.name.as_deref().unwrap_or(&t.key), t.key)).collect(),
        });
    }
    if found.is_empty() {
        let known: BTreeSet<String> = all.into_iter().filter_map(|t| t.name).collect();
        return Err(MailError::UnknownTarget { known: known.into_iter().collect() });
    }
    Ok(found)
}

/// The `from` of a message (M§8): the sender's valid name, its pane key when it has none, or `cli`.
pub fn sender(ws: &Workspace, key: Option<&str>) -> String {
    match key.and_then(|k| ws.members.get_key_value(k)) {
        Some((k, rec)) => rec.valid_name().unwrap_or(k).to_string(),
        None => "cli".to_string(),
    }
}

/// One delivered message: its id, its pane key and its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub id: String,
    pub key: String,
    pub label: String,
}

/// What one send did, and the state it read under `mail/lock`.
#[derive(Debug)]
pub struct SendReport {
    pub sent: Vec<Sent>,
    pub refused: Vec<(String, MailError)>,
    pub workspace: Workspace,
}

/// The lock error of `lock.acquire` as a mail error: a missing folder or a moved file is `NoWorkspace`.
fn lock_error(e: String) -> MailError {
    if e.starts_with("not found:") || e.starts_with("moved:") {
        MailError::NoWorkspace
    } else {
        MailError::Io(e)
    }
}

/// Check a session member against state read under the mail lock. An operator has no member marker.
pub(crate) fn check_caller(host: &dyn Host, p: &Paths<'_>, ws: &Workspace, key: Option<&str>) -> Result<(), MailError> {
    if let (Some(member), Some(session)) = (host.member(), host.launch_session()) {
        if member.workspace != p.id || key.is_some_and(|k| k != member.pane) || !ws.members.get(&member.pane).is_some_and(|r| r.active(&session)) {
            return Err(MailError::NoRecord { key: member.pane });
        }
    }
    Ok(())
}

/// Take the mail lock and validate the caller against the current workspace.
pub(crate) fn checked_mail(host: &dyn Host, p: &Paths<'_>, key: Option<&str>) -> Result<(crate::Held, Workspace), MailError> {
    store::make_dir(&p.mail_dir(), false).map_err(|e| if e.kind() == ErrorKind::NotFound { MailError::NoWorkspace } else { e.into() })?;
    let held = host.lock(&p.lock_path("mail/lock"), false, MAIL_LOCK_WAIT_MS).map_err(lock_error)?.ok_or(MailError::Busy)?;
    let ws = p.read_workspace().map_err(MailError::Io)?.ok_or(MailError::NoWorkspace)?;
    check_caller(host, p, &ws, key)?;
    Ok((held, ws))
}

/// Sends one message to each target of `to` (M§5, M§8; `zygo_workspace::mail::send`): the limits, then `mail/lock`
/// shared and the state read under it, then the resolve and one file for each target. `now` (ms) is the send time,
/// read by the caller before the send (the core reads its clock before `send`).
pub fn send(
    host: &dyn Host,
    p: &Paths<'_>,
    sender_key: Option<&str>,
    to: &str,
    subject: &str,
    body: &str,
    now: u64,
) -> Result<SendReport, MailError> {
    if subject.len() > SUBJECT_MAX {
        return Err(MailError::SubjectTooLong);
    }
    if body.len() > BODY_MAX {
        return Err(MailError::BodyTooLarge);
    }
    let ws_dir = p.ws_dir();
    match std::fs::symlink_metadata(&ws_dir) {
        Ok(m) if m.file_type().is_symlink() || !m.is_dir() => {
            return Err(MailError::Io(format!("workspace/{} is a link or not a folder", p.id)));
        }
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(MailError::NoWorkspace),
        Err(e) => return Err(e.into()),
    }
    let mail = p.mail_dir();
    match store::make_dir(&mail, false) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(MailError::NoWorkspace),
        Err(e) => return Err(e.into()),
    }
    let _lock = match host.lock(&p.lock_path("mail/lock"), false, MAIL_LOCK_WAIT_MS) {
        Ok(Some(h)) => h,
        Ok(None) => return Err(MailError::Busy),
        Err(e) => return Err(lock_error(e)),
    };
    let ws = match p.read_workspace() {
        Ok(Some(ws)) => ws,
        Ok(None) => return Err(MailError::NoWorkspace),
        Err(e) => return Err(MailError::Io(e)),
    };
    check_caller(host, p, &ws, sender_key)?;
    let targets = resolve(&ws, to, sender_key)?;
    let from = sender(&ws, sender_key);
    let max_unread = host.max_unread();
    let mut sent = Vec::with_capacity(targets.len());
    let mut refused = Vec::new();
    for t in targets {
        let label = t.name.clone().unwrap_or_else(|| t.key.clone());
        let msg = Message {
            version: 1,
            id: ulid(now, host.random80()),
            from: from.clone(),
            to: label.clone(),
            sent_at: rfc3339(now / 1000),
            subject: subject.to_string(),
            body: body.to_string(),
            extra: serde_json::Map::new(),
        };
        let delivered = if ws.members.contains_key(&t.key) {
            store::deliver(&mail, &t.key, &label, &msg, max_unread)
        } else {
            Err(MailError::NoRecord { key: t.key.clone() })
        };
        match delivered {
            Ok(()) => sent.push(Sent { id: msg.id, key: t.key, label }),
            Err(e) => refused.push((t.key, e)),
        }
    }
    Ok(SendReport { sent, refused, workspace: ws })
}

/// Send a peer message through the private outgoing handoff.
pub fn peer_send(host: &dyn Host, p: &Paths<'_>, key: Option<&str>, to: &str, subject: &str, body: &str) -> Result<serde_json::Value, String> {
    use std::io::Write;
    let (name, workspace) = to.split_once("@ws:").ok_or("zygo: not a peer address; send to <member>@ws:<workspace>")?;
    if ["all", "cli", "zygo"].contains(&name) {
        return Err("zygo: all, cli and zygo have no address in another workspace; send to <member>@ws:<workspace>".into());
    }
    // A generated short name can start with a capital. Preserve its spelling for
    // resolution against the actual recipient, including explicit-name rules.
    if !crate::sync::core::valid_member_name(&name.to_ascii_lowercase())
        || store::valid_pane_key(name)
        || workspace.is_empty()
        || workspace.len() > 32
        || !workspace.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return Err("zygo: not a peer address; send to <member>@ws:<workspace>".into());
    }
    if subject.len() > SUBJECT_MAX {
        return Err(MailError::SubjectTooLong.to_string());
    }
    if body.len() > BODY_MAX {
        return Err(MailError::BodyTooLarge.to_string());
    }
    let key = key.ok_or("zygo: mail to another workspace needs a sender name; give this member a name in the loadout or with --name")?;
    let (lock, ws) = checked_mail(host, p, Some(key)).map_err(|e| e.to_string())?;
    if ws.phase == "stopping" && !op_lock_free(host, p) {
        return Err("zygo: workspace is stopping".into());
    }
    let from = ws
        .members
        .get(key)
        .filter(|r| r.addressable())
        .and_then(|r| r.valid_name())
        .ok_or("zygo: mail to another workspace needs a sender name; give this member a name in the loadout or with --name")?;
    let now = host.now_ms();
    let msg = Message {
        version: 1,
        id: ulid(now, host.random80()),
        from: from.into(),
        to: to.into(),
        sent_at: rfc3339(now / 1000),
        subject: subject.into(),
        body: body.into(),
        extra: serde_json::Map::new(),
    };
    let peer = p.mail_dir().join("peer");
    store::make_dir(&peer, false).map_err(|e| e.to_string())?;
    let out = peer.join("out");
    store::make_dir(&out, false).map_err(|e| e.to_string())?;
    let path = out.join(format!("{}.json", msg.id));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| e.to_string())?;
    let result = (|| -> Result<(), String> {
        serde_json::to_writer(&mut file, &msg).map_err(|e| e.to_string())?;
        file.flush().map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())
    })();
    drop(file);
    drop(lock);
    if let Err(e) = result {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    let args = ["mail", "peer-send", "--ws-id", p.id, "--from-key", key, &msg.id].map(String::from);
    let result = host.peer_command(&args, 10000);
    let _ = std::fs::remove_file(&path);
    let text = result?;
    serde_json::from_str(&text).map_err(|_| "zygo: invalid peer send reply".into())
}

/// Intake staged messages before looking at the mailbox.
pub fn peer_intake(host: &dyn Host, p: &Paths<'_>) -> Result<(), String> {
    let dir = p.mail_dir().join("peer/in");
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.to_string()),
    };
    let pending = entries.flatten().any(|entry| {
        entry.file_name() != "tmp" && entry.path().is_dir() && std::fs::read_dir(entry.path()).is_ok_and(|mut files| files.next().is_some())
    });
    if pending {
        host.peer_command(&["mail".into(), "peer-intake".into(), "--ws-id".into(), p.id.into()], 1000)?;
    }
    Ok(())
}

/// At most `max` new messages of `key`, moved to `cur/` (M§5; `store::read`): no `mail/` reads nothing and takes no
/// lock; `mail/lock` held shared for the read, waiting at most `MAIL_LOCK_WAIT`.
pub fn read(host: &dyn Host, p: &Paths<'_>, key: &str, max: usize) -> Result<Vec<Message>, MailError> {
    if !store::valid_pane_key(key) {
        return Err(MailError::BadKey);
    }
    let mail = p.mail_dir();
    if !store::real_dir(&mail)? {
        return Ok(Vec::new());
    }
    let _lock = match host.lock(&p.lock_path("mail/lock"), false, MAIL_LOCK_WAIT_MS) {
        Ok(Some(h)) => h,
        Ok(None) => return Err(MailError::Busy),
        Err(e) if e.starts_with("not found:") || e.starts_with("moved:") => return Ok(Vec::new()),
        Err(e) => return Err(MailError::Io(e)),
    };
    let ws = p.read_workspace().map_err(MailError::Io)?.ok_or(MailError::NoWorkspace)?;
    check_caller(host, p, &ws, Some(key))?;
    store::read_held(&mail, key, max, host.now_ms())
}

/// `false` only while another holder has `op.lock` (AU83; `Store::op_lock_free`): a missing `op.lock`, or one that is
/// not a regular file, is free and nothing is made.
pub fn op_lock_free(host: &dyn Host, p: &Paths<'_>) -> bool {
    let path = p.ws_dir().join("op.lock");
    if !std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
        return true;
    }
    !matches!(host.lock(&p.lock_path("op.lock"), true, 0), Ok(None))
}
