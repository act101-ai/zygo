//! The mail sync parts of the verb `mail` and of the tools (PH-22): the sync line of `ls` (S§10.3, S§7.1), the member
//! value with `@` (S§7.2), the send to `<name>@<host>` (S§7.2, S§8.1 row 1, S§8.6 "At send"), `zygo mail sync`
//! (S§8.1 row 4, S§8.2, S§8.3) and its hidden child form. The texts are
//! those the core gave before the move.

use std::collections::HashSet;
use std::io::{BufRead, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::store::Workspace;
use crate::sync::address::{resolve_to, To};
use crate::sync::core::{self, load_config, sync_for_workspace, Paths, Store, SyncOff};
use crate::sync::env::Env;
use crate::sync::ops;
use crate::sync::outbox::{count, refused_count, send_remote};
use crate::sync::registry::read_cache;
use crate::sync::spawn::trigger;
use crate::sync::state::{load as load_sync_state, SyncPaths};
use crate::sync::sync::{run_with, Mode, Opts, Report, SyncError};
use crate::text::{esc, rfc3339};

/// S§7.1: the `zygo mail ls` line when sync is set for the workspace and `[mail] host` is not.
pub const NO_HOST_LINE: &str = "zygo: set [mail] host to turn on mail sync; zygo does not publish the system host name";
/// S§8.3 step 3, D4: the CLI line when another sync of the workspace still holds the lock after `LOCK_WAIT`.
pub const BUSY_LINE: &str = "zygo: another mail sync of this workspace holds the lock; try again";
/// S§6.6 Limit, D4: the once-per-workspace note at the first `zygo mail sync` that ends without a stop.
pub const CI_NOTE: &str = "zygo: each mail sync push can start CI and webhooks on the forge. The commits hold [skip ci]; webhooks, other workflow events and CI systems that do not read [skip ci] still run. Exclude zygo/** in such CI configs.";
/// E§7.2: the sync line of `zygo mail ls` for a state that a launch made and no person confirmed.
pub const UNCONFIRMED_LS_LINE: &str = "mail sync: off until the operator runs zygo mail sync or zygo up for this workspace";
/// MS-19 D2: the error of an addressed tool send when the config does not load (the text of the sync gate line).
pub const NO_CONFIG: &str = "zygo: mail sync cannot run: the config does not load";

/// S§8.3 step 1 (D3): the CLI line of sync off for workspace `ws_name`.
pub fn off_line(off: SyncOff, ws_name: &str) -> String {
    let name = esc(ws_name);
    match off {
        SyncOff::NotOn => {
            format!("zygo: mail sync is off for workspace {name}; set sync in [mail.workspace.{name}] of the user config")
        }
        SyncOff::NoHost => "zygo: mail sync is off: no mail host; set host in [mail] of the user config".into(),
        SyncOff::BadHost => "zygo: mail sync is off: the mail host is not 1 to 32 of a-z, 0-9 and -, starting with a letter or a digit".into(),
        SyncOff::BadBranch => {
            format!("zygo: mail sync is off: sync in [mail.workspace.{name}] is not zygo/ and 1 to 32 of a-z, 0-9 and -")
        }
        SyncOff::BadGap => "zygo: mail sync is off: sync_gap in [mail] is not <n>s, <n>m or <n>h".into(),
        SyncOff::Unconfirmed => format!("zygo: mail sync of {name} waits for the operator; run zygo mail sync or zygo up in a terminal"),
    }
}

/// S§10.3, S§7.1 (P3): the last line of `zygo mail ls`. Sync set: `mail sync: last sync <time>, <n> in the outbox,
/// <m> refused[, last error <check>]`, with `<time>` RFC 3339 UTC or `never`, and `-` for a value that cannot be
/// read. No host: the S§7.1 line; another form error: its `off_line`. Sync not set, or a config that does not load:
/// no line. Reads config and files only (no git).
pub fn sync_line(paths: &Paths, ws: &Workspace) -> Option<String> {
    let cfg = load_config().ok()?;
    match sync_for_workspace(&cfg, ws) {
        Err(SyncOff::NotOn) => None,
        Err(SyncOff::NoHost) => Some(NO_HOST_LINE.into()),
        Err(SyncOff::Unconfirmed) => Some(UNCONFIRMED_LS_LINE.into()),
        Err(o) => Some(off_line(o, &ws.name)),
        Ok(_) => {
            let sp = SyncPaths::new(paths, &ws.id).ok()?;
            let st = load_sync_state(&sp);
            let last = match &st {
                Ok(s) => match s.last_ok {
                    None => "never".to_string(),
                    Some(t) => rfc3339(t),
                },
                Err(_) => "-".into(),
            };
            let n = count(&sp).map_or_else(|_| "-".to_string(), |n| n.to_string());
            let m = refused_count(&sp).map_or_else(|_| "-".to_string(), |n| n.to_string());
            let mut line = format!("mail sync: last sync {last}, {n} in the outbox, {m} refused");
            if let Ok(s) = &st
                && let Some(c) = &s.last_error
            {
                line.push_str(&format!(", last error {}", esc(c)));
            }
            Some(line)
        }
    }
}

/// S§7.2 (P1, D4): the member value of `read`, `ls` and `watch`. A value with no `@` is kept as it is; a value with
/// `@` is resolved against the host in force (none with sync off or a config that does not load), and only
/// `<name>@<own host>` is taken, as `<name>`; any other value with `@` is the not-local error. Only a value with `@`
/// loads the config, so a local listing never fails on config.
pub fn member_arg(ws: &Workspace, n: &str) -> Result<String, String> {
    if !n.contains('@') {
        return Ok(n.to_string());
    }
    let own = load_config().ok().and_then(|c| sync_for_workspace(&c, ws).ok()).map(|s| vec![s.host]).unwrap_or_default();
    match resolve_to(n, &own) {
        Ok(To::Local(name)) => Ok(name),
        _ => Err(format!("zygo: {n} is not a local address; zygo mail read, ls and watch take a member of this machine")),
    }
}

/// Where a send goes after the S§7.2 resolve of a `to` with `@`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// The local send of this `to` (a member name or `all`).
    Local(String),
    /// A remote send went into the outbox: the id and the address.
    Sent { id: String, to: String },
}

/// S§7.2, S§8.1 row 1, S§8.6 "At send": a `to` with `@` is resolved against the host in force (none with sync off):
/// `<name>@<own host>` is the local send of `<name>`; a remote address goes through the S§7.2 rules and the send-time
/// secret pass into the outbox, then one sync child starts with no gap (its failure is one `errors.log` line with the
/// prefix `log`). `Err` is the refusal line; a config that does not load is [`NO_CONFIG`].
pub fn route(paths: &Paths, ws: &Workspace, pane: Option<&str>, to: &str, subject: &str, body: &str, log: &str) -> Result<Route, String> {
    let cfg = load_config().map_err(|_| NO_CONFIG.to_string())?;
    let settings = sync_for_workspace(&cfg, ws);
    let own: Vec<String> = settings.iter().map(|s| s.host.clone()).collect();
    let a = match resolve_to(to, &own) {
        Err(e) => return Err(e.line().to_string()),
        Ok(To::Local(n)) => return Ok(Route::Local(n)),
        Ok(To::All) => return Ok(Route::Local("all".into())),
        Ok(To::Remote(a)) => a,
    };
    let sp = SyncPaths::new(paths, &ws.id).map_err(|e| core::MailError::Io(e).to_string())?;
    let from = pane.and_then(|k| ws.members.get(k)).and_then(|m| m.valid_name());
    let env = Env::production(paths.clone());
    let now = env.clock.now();
    let id = send_remote(&sp, settings.as_ref(), from, &a, subject, body, &ws.main_root, now).map_err(|e| e.line())?;
    let store = Store::open(paths, &ws.id);
    trigger(&env, &ws.id, None, &|t| store.log_error(&format!("{log}: {t}")));
    Ok(Route::Sent { id: id.to_string(), to: format!("{}@{}", a.name, a.host) })
}

/// S§10.4: the addresses of the member cache, each once in host order; none when the config does not load or sync
/// is off for this workspace.
pub fn remote_addresses(paths: &Paths, ws: &Workspace) -> Vec<String> {
    let Ok(cfg) = load_config() else { return Vec::new() };
    if sync_for_workspace(&cfg, ws).is_err() {
        return Vec::new();
    }
    let Ok(sp) = SyncPaths::new(paths, &ws.id) else { return Vec::new() };
    let mut seen: HashSet<String> = HashSet::new();
    read_cache(&sp).addresses().into_iter().filter(|a| seen.insert(a.clone())).collect()
}

/// S§8.1 rows 2 and 3, S§8.4: starts the sync child by the gap, for a hook or `zygo mail watch`: one [`trigger`] with
/// the `sync_gap` of the workspace, when mail sync is on for it. A config that does not load, no `[mail.workspace.*]`
/// table or sync off: nothing. A failure of the start is one `errors.log` line with the prefix `origin` (S-C1).
pub fn sync_start(env: &Env, ws: &Workspace, origin: &str) {
    let Ok(cfg) = load_config() else { return };
    let Ok(s) = sync_for_workspace(&cfg, ws) else { return };
    let store = Store::open(&env.paths, &ws.id);
    trigger(env, &ws.id, Some(s.sync_gap), &|t| store.log_error(&format!("{origin}: {t}")));
}

/// The options of `zygo mail sync` that the core parsed (S§8.1 row 4): the verb arguments after the workspace id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncArgs {
    pub prune: bool,
    pub take_host: bool,
    pub new_identity: bool,
    pub drop_host: Option<String>,
    pub yes: bool,
}

impl SyncArgs {
    /// `--prune`, `--take-host`, `--new-identity`, `--drop-host <host>` and `--yes`, each at most once; `None` for
    /// any other word.
    pub fn parse(args: &[&str]) -> Option<SyncArgs> {
        let mut a = SyncArgs::default();
        let mut it = args.iter();
        while let Some(w) = it.next() {
            match *w {
                "--prune" => a.prune = true,
                "--take-host" => a.take_host = true,
                "--new-identity" => a.new_identity = true,
                "--yes" => a.yes = true,
                "--drop-host" => a.drop_host = Some((*it.next()?).to_string()),
                _ => return None,
            }
        }
        Some(a)
    }
}

/// `y` or `yes` (any case) on the line read from `input` (`crates/zygo/src/cmd/plugins.rs` `confirm`).
fn confirm(input: &mut dyn BufRead) -> bool {
    let mut s = String::new();
    input.read_line(&mut s).is_ok() && matches!(s.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// S§7.6, S§8.2, S§8.3 (D1, D2, D5): `--drop-host` asks on `ask` (the terminal's stderr) and reads the answer from
/// `input`, and runs no sync; with `--yes` the question and its answer are a line on `err`. `--take-host` and
/// `--new-identity` run their operation and the sync; else one `Mode::Cli` sync of `ws`. The lines go to `out` and
/// `err`; the result is the exit code.
pub fn sync_cli(
    env: &Env,
    ws: &Workspace,
    a: &SyncArgs,
    input: &mut dyn BufRead,
    ask: &mut dyn Write,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if let Some(host) = &a.drop_host {
        let dropped = {
            let mut ask = |prompt: &str| -> bool {
                if a.yes {
                    let _ = writeln!(err, "{prompt} y (--yes)");
                    return true;
                }
                let _ = write!(ask, "{prompt} ");
                let _ = ask.flush();
                confirm(input)
            };
            ops::drop_host(env, &ws.id, host, &mut ask)
        };
        return match dropped {
            Ok(None) => {
                let _ = writeln!(out, "zygo: host {} not dropped", esc(host));
                0
            }
            Ok(Some(n)) => {
                let _ = writeln!(out, "zygo: host {} dropped; {n} messages deleted", esc(host));
                0
            }
            Err(e) => {
                print_error(&e, &ws.name, err);
                e.exit_code(Mode::Cli)
            }
        };
    }
    let done = if a.take_host {
        ops::take_host(env, &ws.id)
    } else if a.new_identity {
        ops::new_identity(env, &ws.id)
    } else {
        run_with(env, &ws.id, Mode::Cli, &Opts { prune: a.prune })
    };
    match done {
        Ok(r) => {
            print_report(&r, out, err);
            0
        }
        Err(e) => {
            print_error(&e, &ws.name, err);
            e.exit_code(Mode::Cli)
        }
    }
}

/// `zygo mail sync --ws-id <id> --background` (S§8.1 child row, S§8.3; AU44, D7): one `Mode::Child` sync that prints
/// nothing. The exit code is that of `SyncError::exit_code(Mode::Child)`.
pub fn sync_child(env: &Env, ws_id: &str) -> i32 {
    match run_with(env, ws_id, Mode::Child, &Opts::default()) {
        Ok(_) => 0,
        Err(e) => e.exit_code(Mode::Child),
    }
}

/// D1: the CI note on `out` when `r.ci_note` (S§6.6); each note on `err` as it is (fixed text, or text
/// `public::classify` already scrubbed and escaped); then the summary on `out`. Write errors are ignored.
pub fn print_report(r: &Report, out: &mut dyn Write, err: &mut dyn Write) {
    if r.ci_note {
        let _ = writeln!(out, "{CI_NOTE}");
    }
    for n in &r.notes {
        let _ = writeln!(err, "{n}");
    }
    let _ = writeln!(out, "zygo: mail sync: {} sent, {} delivered", r.pushed, r.delivered);
}

/// D2: the one stderr line of a sync that did not run to its end. Write errors are ignored.
pub fn print_error(e: &SyncError, ws_name: &str, err: &mut dyn Write) {
    let line = match e {
        SyncError::Off(o) => off_line(*o, ws_name),
        SyncError::Busy => BUSY_LINE.to_string(),
        SyncError::Stopped { line, .. } => line.clone(),
    };
    let _ = writeln!(err, "{line}");
}

/// The whole seconds of `t` since the Unix epoch; `0` before it.
pub fn unix_secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_args_take_the_flags_the_core_parsed() {
        assert_eq!(SyncArgs::parse(&[]), Some(SyncArgs::default()));
        assert_eq!(SyncArgs::parse(&["--prune"]), Some(SyncArgs { prune: true, ..Default::default() }));
        assert_eq!(SyncArgs::parse(&["--drop-host", "b", "--yes"]), Some(SyncArgs { drop_host: Some("b".into()), yes: true, ..Default::default() }));
        assert_eq!(SyncArgs::parse(&["--drop-host"]), None);
        assert_eq!(SyncArgs::parse(&["--name"]), None);
    }

    /// D2, D4 (review round 1, T1; moved from `crates/zygo/src/cmd/mail.rs`): a CLI sync that finds the lock held
    /// after the wait prints `BUSY_LINE` and exits 1.
    #[test]
    fn busy_is_the_busy_line_and_exit_1() {
        let mut err = Vec::new();
        print_error(&SyncError::Busy, "app", &mut err);
        assert_eq!(String::from_utf8(err).unwrap(), format!("{BUSY_LINE}\n"));
        assert_eq!(BUSY_LINE, "zygo: another mail sync of this workspace holds the lock; try again");
        assert_eq!(SyncError::Busy.exit_code(Mode::Cli), 1);
    }
}
