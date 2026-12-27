//! The verb `mail`: `zygo mail ls|read|send|sync` and `/zygo:mail` (M§8; D1 to D5 of ML-12; mail sync design S§8.1).
//! The command line of a shell (`zygo mail ...`: the parse, the workspace lookup, `--file` and `-`, the poll of `watch`,
//! the confirmation of a launch-made state by `sync`, E AU13) is [`crate::command`]; it calls this verb with the
//! workspace id and the parsed values. The core calls it for `/zygo:mail` and the hooks call `remote` and `start`:
//!
//! - `ls <id>`: the member lines (`<key> <name or -> <unread>`), or `no members`, then the sync line (S§10.3) when
//!   there is one; no trailing newline.
//! - `ls <id> <member> <shown>`: the new messages of the one member `<member>` (`<shown>` is the value the person
//!   typed; a value with `@` is resolved as S§7.2 says), or `no new messages`; no trailing newline.
//! - `key <id> <member> <verb>`: the pane key of the one member `<member>` names (S§7.2 for a value with `@`), for
//!   `zygo mail <verb>` (`watch`); no trailing newline.
//! - `read <id> key <key> <max>` or `read <id> name <member> <shown> <max>`: the messages, each line ended.
//! - `send <id> <pane or -> <to> <subject> <body>`: the `sent` lines on stdout, the refused lines on stderr; a `to`
//!   with `@` is the S§7.2 send.
//! - `sync <id> [--prune | --take-host | --new-identity | --drop-host <host> [--yes]]`: `zygo mail sync`: its lines
//!   on stdout and stderr; the question of `--drop-host` goes to the terminal (CLI mode) and reads its answer there.
//! - `sync-child <id>`: the hidden `zygo mail sync --ws-id <id> --background` ([`crate::command`]); it prints nothing.
//! - `remote <id>`: the remote addresses of the member cache when sync is on for the workspace, each once, one on each
//!   line (S§10.4); the session-start hook calls it.
//! - `start <id> <origin>`: the start of the sync child by the gap of S§8.4 when sync is on for the workspace; it prints
//!   nothing, and a failure is one `errors.log` line that starts with `<origin>` (the hooks call it; `zygo mail watch` calls the same start in the plugin).
//! - `wake-own <id> <key> <try> [--budget-ms <n>]` or `wake-own <id> <key> queue [--budget-ms <n>]`: the own-pane wake of a member hook (M§7.3; the plugin
//!   `zygo-workspace` execs it): try 1 to `MAX_TRIES` wakes now and settles, `queue` queues try 1 with no delay. It
//!   gives one outcome word (`woken`, `busy`, `gap`, `quiet`, `no-pane`, `not-live`, `deferred`, `failed`; no trailing
//!   newline) and exits 0; a bad key or try exits 2 and wakes nothing. `zygo mail wake-own` ([`crate::command`]) is the
//!   same entry on the command line, with the word on one stdout line.
//!
//! An error is its line on stderr with exit 1; a usage error has exit 2.

use std::io::{BufRead, Write};

use std::path::Path;

use crate::store::{self, Paths, Workspace};
use crate::sync::cli::{self, Route, SyncArgs};
use crate::sync::env::Env;
use crate::text::esc;
use crate::wake::{Own, MAX_TRIES};
use crate::{mail, Host};

/// The terminal of a CLI verb call (CLI mode, D42): the question of `zygo mail sync --drop-host` goes to `ask` (the
/// terminal's stderr) and reads its answer from `input`. The lines of `sync` go to the output of the call.
pub struct Term<'a> {
    pub input: &'a mut dyn BufRead,
    pub ask: &'a mut dyn Write,
}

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
    pub(crate) fn out(text: String) -> Output {
        Output { stdout: text, ..Default::default() }
    }

    pub(crate) fn err(text: String, code: i32) -> Output {
        Output { stderr: text, code, ..Default::default() }
    }
}

/// The verb call `name` with `args`; `cache` is the root of the workspace caches (the side-branch worktree).
pub fn run(host: &dyn Host, root: &Path, cache: &Path, name: &str, args: &[String], term: &mut Term<'_>) -> Output {
    if name != "mail" {
        return Output::err(format!("zygo-mail has no verb {name}"), 1);
    }
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some(id) = a.get(1).copied() else { return usage() };
    let sync_paths = crate::sync::core::Paths { workspaces: root.to_path_buf(), cache: cache.to_path_buf() };
    if let ["sync-child", _] = a.as_slice() {
        // The gate checks the id (check `workspace`): exit 0, nothing written (D7).
        return Output { code: cli::sync_child(&Env::production(sync_paths), id), ..Default::default() };
    }
    let p = Paths { root, id };
    let ws = match p.read_workspace() {
        Ok(Some(ws)) => ws,
        // A remote send reads the state under the lock (S§7.2 step 3): no state is its refusal.
        Ok(None) if matches!(a.as_slice(), ["send", _, _, to, _, _] if to.contains('@')) => {
            return Output::err(format!("{}\n", crate::sync::core::MailError::NoWorkspace), 1)
        }
        Ok(None) => return Output::err(format!("zygo: no workspace with id {id}"), 1),
        Err(e) => return Output::err(e, 1),
    };
    if matches!(a.first(), Some(&"ls" | &"read")) {
        if let Err(e) = mail::peer_intake(host, &p) {
            eprintln!("{e}");
        }
    }
    match a.as_slice() {
        ["pairs", _] => match host.peer_command(&["mail".into(), "pairs".into(), "--ws-id".into(), id.into()], 2000) {
            Ok(text) => Output::out(text),
            Err(e) => Output::err(e, 1),
        },
        ["pair" | "unpair", _, ..] => Output::err("zygo: run pairing changes in your own shell with zygo mail pair or zygo mail unpair\n".into(), 1),
        ["ls", _] => {
            let (_lock, ws) = match mail::checked_mail(host, &p, None) {
                Ok(pair) => pair,
                Err(e) => return Output::err(e.to_string(), 1),
            };
            let mut text = ls_members(&p, &ws);
            drop(_lock);
            if let Some(l) = cli::sync_line(&sync_paths, &ws) {
                text.push('\n');
                text.push_str(&l);
            }
            Output::out(text)
        }
        ["ls", _, member, shown] => {
            let (_lock, current) = match mail::checked_mail(host, &p, None) {
                Ok(pair) => pair,
                Err(e) => return Output::err(e.to_string(), 1),
            };
            match one_member(&current, member, shown, "ls") {
                Ok(key) => {
                    if let Err(e) = mail::check_caller(host, &p, &current, Some(&key)) {
                        return Output::err(e.to_string(), 1);
                    }
                    match store::list(&p.mail_dir(), &key) {
                        Ok(l) if l.is_empty() => Output::out("no new messages".into()),
                        Ok(l) => Output::out(
                            l.iter().map(|s| format!("{} {} {}", esc(&s.id), esc(&s.from), esc(&s.subject))).collect::<Vec<_>>().join("\n"),
                        ),
                        Err(e) => Output::err(e.to_string(), 1),
                    }
                }
                Err(o) => o,
            }
        }
        ["key", _, member, verb] => match one_member(&ws, member, member, verb) {
            Ok(key) => Output::out(key),
            Err(o) => o,
        },
        ["read", _, "key", key, max] => read(host, &p, &ws, key, max),
        ["read", _, "name", member, shown, max] => match one_member(&ws, member, shown, "read") {
            Ok(key) => read(host, &p, &ws, &key, max),
            Err(o) => o,
        },
        ["send", _, pane, to, subject, body] => {
            let pane = (*pane != "-").then_some(*pane);
            let mut to = to.to_string();
            if to.split_once('@').is_some_and(|(_, host)| host.starts_with("ws:")) {
                return match mail::peer_send(host, &p, pane, &to, subject, body) {
                    Ok(reply) => {
                        match reply.get("sent").and_then(|s| s.as_array()).and_then(|s| s.first()).and_then(|s| s.get("id")).and_then(|s| s.as_str())
                        {
                            Some(id) => Output::out(format!("sent {} to {}\n", esc(id), esc(&to))),
                            None => Output::err("zygo: invalid peer send reply\n".into(), 1),
                        }
                    }
                    Err(e) => Output::err(format!("{e}\n"), 1),
                };
            }
            if to.contains('@') {
                {
                    let (_lock, _) = match mail::checked_mail(host, &p, pane) {
                        Ok(pair) => pair,
                        Err(e) => return Output::err(format!("{e}\n"), 1),
                    };
                }
                match cli::route(&sync_paths, &ws, pane, &to, subject, body, "mail send") {
                    Err(e) => return Output::err(format!("{e}\n"), 1),
                    Ok(Route::Sent { id, to }) => {
                        let (name, host) = to.split_once('@').unwrap_or((&to, ""));
                        return Output::out(format!("sent {id} to {}@{}\n", esc(name), esc(host)));
                    }
                    Ok(Route::Local(n)) => to = n,
                }
            }
            send(host, &p, pane, &to, subject, body)
        }
        ["remote", _] => {
            // The remote addresses of the session text (S§10.4): the plugin's gate and list, one address on each line.
            let list = cli::remote_addresses(&sync_paths, &ws);
            Output::out(list.iter().map(|a| format!("{a}\n")).collect())
        }
        ["start", _, origin] if valid_origin(origin) => {
            // The start of the sync child by the gap (S§8.1 rows 2 and 3, S§8.4): it prints nothing.
            cli::sync_start(&Env::production(sync_paths), &ws, origin);
            Output::default()
        }
        ["wake-own", _, key, own, rest @ ..] => match (store::valid_pane_key(key), Own::parse(own), budget_of(rest)) {
            // The own-pane wake of a member hook (M§7.3): one outcome word; a bad key, try or budget wakes nothing.
            (true, Some(own), Some(budget)) => Output::out(host.wake_own(&p, &ws, key, own, budget).word().to_string()),
            _ => Output::err(format!("zygo-mail: wake-own takes a pane key and a try 1 to {} or queue\n", MAX_TRIES), 2),
        },
        ["sync", _, flags @ ..] => {
            let Some(sa) = SyncArgs::parse(flags) else { return usage() };
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let code = cli::sync_cli(&Env::production(sync_paths), &ws, &sa, term.input, term.ask, &mut out, &mut err);
            Output { stdout: String::from_utf8_lossy(&out).into_owned(), stderr: String::from_utf8_lossy(&err).into_owned(), code }
        }
        _ => usage(),
    }
}

/// The tail of `wake-own`: none, or `--budget-ms <n>` (the time that the hook has left). `None`: not that form.
fn budget_of(rest: &[&str]) -> Option<Option<u32>> {
    match rest {
        [] => Some(None),
        [flag, n] if *flag == "--budget-ms" && n.bytes().all(|b| b.is_ascii_digit()) => n.parse().ok().map(Some),
        _ => None,
    }
}

/// The origin of a `start` call: the prefix of its `errors.log` line, 1 to 16 of a-z and `-`.
fn valid_origin(o: &str) -> bool {
    (1..=16).contains(&o.len()) && o.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
}

fn usage() -> Output {
    Output::err("zygo-mail: the verb mail takes ls, key, read, send, sync, remote, start, wake-own or sync-child with the workspace id".into(), 2)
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

/// The one member `m` names (M§8; a value with `@` is resolved as S§7.2 says, `cli::member_arg`): its pane key. More
/// than one member is the usage error `zygo mail <verb>: <shown> is not one member` (exit 2); an unknown name is the
/// resolve error (exit 1).
fn one_member(ws: &Workspace, m: &str, shown: &str, verb: &str) -> Result<String, Output> {
    let m = cli::member_arg(ws, m).map_err(|e| Output::err(e, 1))?;
    let mut t = mail::resolve(ws, &m, None).map_err(|e| match e {
        store::MailError::AmbiguousTarget { .. } => Output::err(format!("zygo mail {verb}: {shown} is not one member"), 2),
        e => Output::err(e.to_string(), 1),
    })?;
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
