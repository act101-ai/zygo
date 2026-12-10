//! The delivery of the tests: one message to each target of `to`, built from the parts the core keeps
//! ([`Delivery`], `names`, [`Message`]). The send of the binary is the plugin `zygo-mail`'s (`zygo mail send`, the tool
//! `mail_send`); the core has no send, so a test that needs a message in a maildir delivers it here.
#![allow(dead_code)]

use std::time::SystemTime;

use zygo_config::MailConfig;
use zygo_core::paths::Paths;
use zygo_workspace::mail::{names, Delivery, MailError, Message, BODY_MAX, MAIL_LOCK_WAIT, SUBJECT_MAX};
use zygo_workspace::state::{Store, Workspace};

/// One delivered message: its id, the pane key it went to and its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub id: String,
    pub key: String,
    pub label: String,
}

/// One target that got no message: its pane key and the error.
#[derive(Debug)]
pub struct Refused {
    pub key: String,
    pub error: MailError,
}

/// The messages delivered, the targets refused and the state read under `mail/lock`.
#[derive(Debug)]
pub struct SendReport {
    pub sent: Vec<Sent>,
    pub refused: Vec<Refused>,
    pub workspace: Workspace,
}

#[allow(clippy::too_many_arguments)]
pub fn send(
    paths: &Paths,
    ws: &Workspace,
    sender_key: Option<&str>,
    to: &str,
    subject: &str,
    body: &str,
    cfg: &MailConfig,
    now: SystemTime,
) -> Result<SendReport, MailError> {
    if subject.len() > SUBJECT_MAX {
        return Err(MailError::SubjectTooLong);
    }
    if body.len() > BODY_MAX {
        return Err(MailError::BodyTooLarge);
    }
    let d = Delivery::begin(&Store::open(paths, &ws.id), MAIL_LOCK_WAIT)?;
    let targets = names::resolve(d.workspace(), to, sender_key)?;
    let from = names::sender(d.workspace(), sender_key);
    let mut sent = Vec::with_capacity(targets.len());
    let mut refused = Vec::new();
    for t in targets {
        let label = t.name.unwrap_or_else(|| t.key.clone());
        let delivered =
            Message::new(&from, &label, subject, body, now).and_then(|msg| d.deliver(&t.key, &label, &msg, cfg.max_unread).map(|()| msg.id));
        match delivered {
            Ok(id) => sent.push(Sent { id, key: t.key, label }),
            Err(error) => refused.push(Refused { key: t.key, error }),
        }
    }
    Ok(SendReport { sent, refused, workspace: d.workspace().clone() })
}
