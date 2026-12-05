//! The verb `mail`: the local forms of `zygo mail ls|read|send` and `/zygo:mail` (M§8; D1 to D5 of ML-12). The core
//! keeps the parse of the command line, the workspace lookup, `--file` and `--stdin`, `watch`, `sync` and the sends to
//! `<name>@<host>` until PH-22 and PH-23 move them; it calls this verb with the workspace id and the parsed values:
//!
//! - `ls <id>`: the member lines (`<key> <name or -> <unread>`), or `no members`; no trailing newline (the core adds
//!   the sync line).
//! - `ls <id> <member> <shown>`: the new messages of the one member `<member>` (`<shown>` is the value the person
//!   typed), or `no new messages`; no trailing newline.
//! - `read <id> key <key> <max>` or `read <id> name <member> <shown> <max>`: the messages, each line ended.
//! - `send <id> <pane or -> <to> <subject> <body>`: the `sent` lines on stdout, the refused lines on stderr.
//!
//! An error is its line on stderr with exit 1; a usage error has exit 2.

use std::path::Path;

use crate::store::{self, Paths, Workspace};
use crate::text::esc;
use crate::{mail, Host};

/// E§5.7: the end of the `sent` line for a direct member.
const NO_WAKE_TAIL: &str = " (no pane: zygo cannot wake it; it reads at its turn end or its next prompt)";

/// The output of a verb call.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

impl Output {
    fn out(text: String) -> Output {
        Output { stdout: text, ..Default::default() }
    }

    fn err(text: String, code: i32) -> Output {
        Output { stderr: text, code, ..Default::default() }
    }
}

/// The verb call `name` with `args`.
pub fn run(host: &dyn Host, root: &Path, name: &str, args: &[String]) -> Output {
    if name != "mail" {
        return Output::err(format!("zygo-mail has no verb {name}"), 1);
    }
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some(id) = a.get(1).copied() else { return usage() };
    let p = Paths { root, id };
    let ws = match p.read_workspace() {
        Ok(Some(ws)) => ws,
        Ok(None) => return Output::err(format!("zygo: no workspace with id {id}"), 1),
        Err(e) => return Output::err(e, 1),
    };
    match a.as_slice() {
        ["ls", _] => Output::out(ls_members(&p, &ws)),
        ["ls", _, member, shown] => match one_member(&ws, member, shown, "ls") {
            Ok(key) => match store::list(&p.mail_dir(), &key) {
                Ok(l) if l.is_empty() => Output::out("no new messages".into()),
                Ok(l) => Output::out(l.iter().map(|s| format!("{} {} {}", esc(&s.id), esc(&s.from), esc(&s.subject))).collect::<Vec<_>>().join("\n")),
                Err(e) => Output::err(e.to_string(), 1),
            },
            Err(o) => o,
        },
        ["read", _, "key", key, max] => read(host, &p, &ws, key, max),
        ["read", _, "name", member, shown, max] => match one_member(&ws, member, shown, "read") {
            Ok(key) => read(host, &p, &ws, &key, max),
            Err(o) => o,
        },
        ["send", _, pane, to, subject, body] => send(host, &p, (*pane != "-").then_some(*pane), to, subject, body),
        _ => usage(),
    }
}

fn usage() -> Output {
    Output::err("zygo-mail: the verb mail takes ls, read or send with the workspace id".into(), 2)
}

/// `ls` (D3, D4; M§8): per member in key order `<key> <name or -> <unread>`; `no members` when there is none.
fn ls_members(p: &Paths<'_>, ws: &Workspace) -> String {
    let dir = p.mail_dir();
    let lines: Vec<String> = mail::members(ws)
        .into_iter()
        .map(|t| {
            let unread = store::unread(&dir, &t.key).map_or_else(|_| "-".to_string(), |n| n.to_string());
            format!("{} {} {unread}", esc(&t.key), t.name.as_deref().map_or_else(|| "-".to_string(), esc))
        })
        .collect();
    if lines.is_empty() {
        "no members".into()
    } else {
        lines.join("\n")
    }
}

/// `<key> (<name>)`, or `<key>` for a member with no valid name.
fn member(ws: &Workspace, key: &str) -> String {
    match ws.members.get(key).and_then(|m| m.valid_name()) {
        Some(n) => format!("{} ({})", esc(key), esc(n)),
        None => esc(key),
    }
}

/// The one member `m` names (M§8): its pane key. More than one member is the usage error `zygo mail <verb>: <shown>
/// is not one member` (exit 2); an unknown name is the resolve error (exit 1).
fn one_member(ws: &Workspace, m: &str, shown: &str, verb: &str) -> Result<String, Output> {
    let mut t = mail::resolve(ws, m, None).map_err(|e| Output::err(e.to_string(), 1))?;
    if t.len() != 1 {
        return Err(Output::err(format!("zygo mail {verb}: {shown} is not one member"), 2));
    }
    Ok(t.remove(0).key)
}

/// `read` (D3, D4): at most `max` messages of `key`, each as `<id> <from> <sent_at> <subject>` and its body lines
/// indented by two spaces. A failed read names the member. `max` 0 reads nothing.
fn read(host: &dyn Host, p: &Paths<'_>, ws: &Workspace, key: &str, max: &str) -> Output {
    let Ok(max) = max.parse::<usize>() else { return usage() };
    if max == 0 {
        return Output::out("no new messages\n".into());
    }
    let got = match mail::read(host, p, key, max) {
        Ok(g) => g,
        Err(e) => return Output::err(format!("{e}; mail of {}\n", member(ws, key)), 1),
    };
    if got.is_empty() {
        return Output::out("no new messages\n".into());
    }
    let mut lines = Vec::new();
    for m in got {
        lines.push(format!("{} {} {} {}", esc(&m.id), esc(&m.from), esc(&m.sent_at), esc(&m.subject)));
        lines.extend(m.body.lines().map(|l| format!("  {}", esc(l))));
    }
    Output::out(format!("{}\n", lines.join("\n")))
}

/// The local `send` (ML-4): the lines use the state the send read under `mail/lock` (M§5 P1).
fn send(host: &dyn Host, p: &Paths<'_>, pane: Option<&str>, to: &str, subject: &str, body: &str) -> Output {
    let now = host.now_ms();
    let r = match mail::send(host, p, pane, to, subject, body, now) {
        Ok(r) => r,
        Err(e) => return Output::err(format!("{e}\n"), 1),
    };
    let mut o = Output::default();
    for s in &r.sent {
        let tail = if r.workspace.members.get(&s.key).is_some_and(|m| m.direct) { NO_WAKE_TAIL } else { "" };
        o.stdout.push_str(&format!("sent {} to {}{tail}\n", esc(&s.id), esc(&s.label)));
    }
    let keys: Vec<String> = r.sent.iter().map(|s| s.key.clone()).collect();
    if !keys.is_empty() {
        host.wake(p.id, &keys);
    }
    for (key, e) in &r.refused {
        o.stderr.push_str(&format!("{e}; to {}\n", member(&r.workspace, key)));
    }
    o.code = i32::from(!r.refused.is_empty());
    o
}
