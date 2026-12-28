//! The command line `zygo mail` (PH-21, D5): `zygo mail [ls [<name>]]`, `read`, `send`, `watch` and `sync`, as a person
//! types them in a shell. The core has no `mail` verb: its plugin verb fallback hands the tokens after `mail` to this
//! plugin in CLI mode (D42), with no call deadline. This module parses them, finds the workspace (`ZYGO_WORKSPACE`, else
//! the repository of the working folder), reads the body of `send`, polls for `watch`, and confirms a launch-made state
//! for `sync`. The mail itself is [`crate::verb`]: each command calls it with the workspace id and the parsed values
//! (the protocol of its module comment), so the lines and the exit codes are those of the verb.
//!
//! Exit codes: 0 done; 1 an error line on stderr; 2 a usage error; 11 the user config does not load (`send`).

use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::store::{self, valid_ws_id, Paths, Workspace, BODY_MAX};
use crate::sync::core::{Paths as SyncPaths, Store};
use crate::sync::sys::{self, Builder};
use crate::text::esc;
use crate::verb::{self, Output, Term};
use crate::wake::{Own, MAX_TRIES};
use crate::Host;

/// The line when neither `ZYGO_WORKSPACE` nor the repository of the working folder names a workspace (the text of
/// `zygo workspace`, with the `zygo: ` prefix of every mail line).
const NO_WORKSPACE: &str = "zygo: no workspace for this session or folder";

/// The poll of `zygo mail watch` (A6): a send is seen within 1 s (M§13 #7).
pub const WATCH_POLL: Duration = Duration::from_millis(500);

/// The bound of the git call that finds the repository of the working folder.
const GIT_BOUND: Duration = Duration::from_secs(5);

/// The bound of the wait for the lock of the workspace state when `sync` confirms a launch-made state.
const STATE_WAIT_MS: u32 = 2000;

/// The default of `--timeout` of `watch` (M§8).
const DEFAULT_TIMEOUT: &str = "25m";

/// The facts of the process that this command line needs.
pub trait Cli {
    /// A variable of zygo's environment that the manifest lists.
    fn env(&self, name: &str) -> Option<String>;
    /// The working folder of the zygo process.
    fn cwd(&self) -> String;
    /// The bytes of the file that the user named as an argument (`invocation.read-arg-file`), at most `max` and one more.
    fn read_arg_file(&self, path: &str, max: u64) -> Result<Vec<u8>, String>;
    /// A monotonic time.
    fn now(&self) -> Duration;
    /// Waits `d`.
    fn sleep(&self, d: Duration);
}

/// The usage text of the command line.
const USAGE: &str = "Workspace mail: send, read, ls, watch, sync, clear

Usage: zygo mail [COMMAND]

Commands:
  send   Send a message to a member name, a pane key, all, or <name>@<host>
  read   Read the new messages of this pane's member, or of --name
  ls     Unread counts per member, or the new messages of one
  watch  Wait for new mail of this pane's member, or of <name>; print one line per message
  sync   Sync this workspace's mail with the side branch of its remote
  clear  Delete all mail of this workspace; the members stay
";

const SEND_USAGE: &str = "Send a message to a member name, a pane key, all, or <name>@<host>

Usage: zygo mail send [OPTIONS] <TO> [-]

Arguments:
  <TO>  The member name, pane key, all, or <name>@<host>
  [-]   Read the body from stdin

Options:
      --subject <SUBJECT>
      --file <FILE>        Read the body from this file
";

const READ_USAGE: &str = "Read the new messages of this pane's member, or of --name

Usage: zygo mail read [OPTIONS]

Options:
      --name <NAME>
      --max <MAX>    [default: 10]
";

const LS_USAGE: &str = "Unread counts per member, or the new messages of one

Usage: zygo mail ls [NAME]
";

const WATCH_USAGE: &str = "Wait for new mail of this pane's member, or of <name>; print one line per message

Usage: zygo mail watch [OPTIONS] [NAME]

Options:
      --timeout <TIMEOUT>  [default: 25m]
";

const SYNC_USAGE: &str = "Sync this workspace's mail with the side branch of its remote

Usage: zygo mail sync [OPTIONS]

Options:
      --name <NAME>         Workspace name; default: the workspace of this session or folder
      --prune               Prune the side branch in this sync
      --take-host           Take the mail host name for this workspace (after the collision line)
      --new-identity        Make a new mail identity for this workspace (after the twin line)
      --drop-host <host>    Delete the waiting mail, registry and ack of a host that will never sync again
      --yes                 Answer yes to the question of --drop-host
";

/// The parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cmd {
    /// The text of `--help` of a command.
    Help(&'static str),
    Ls {
        name: Option<String>,
    },
    Read {
        name: Option<String>,
        max: usize,
    },
    Send {
        to: String,
        subject: Option<String>,
        file: Option<String>,
        stdin: bool,
    },
    Watch {
        name: Option<String>,
        timeout: String,
    },
    Sync(SyncCmd),
    /// The hidden `wake-own <ws-id> <key> (<try>|queue)`: the own-pane wake that the hook of `zygo-workspace` execs.
    WakeOwn {
        ws_id: String,
        key: String,
        own: String,
        /// `--budget-ms <n>`: the time that the hook has left for the child.
        budget_ms: Option<String>,
    },
}

/// The options of `zygo mail sync` (S§8.1 row 4) and its hidden child form.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncCmd {
    pub name: Option<String>,
    pub prune: bool,
    pub take_host: bool,
    pub new_identity: bool,
    pub drop_host: Option<String>,
    pub yes: bool,
    /// The hidden child form: `--ws-id <id> --background`.
    pub ws_id: Option<String>,
    pub background: bool,
}

/// A usage error of the command line: its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage(pub String);

fn bad<T>(text: impl Into<String>) -> Result<T, Usage> {
    Err(Usage(text.into()))
}

/// One token of the command line after the command word: a flag with its value taken, or a positional.
enum Tok {
    Flag(String, Option<String>),
    Pos(String),
}

/// The tokens of `args`: `--flag=value` is split; `--` makes each later token a positional; a lone `-` is a positional.
fn tokens(args: &[&str]) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut rest = false;
    for a in args {
        if rest || !a.starts_with("--") || *a == "--" {
            if !rest && *a == "--" {
                rest = true;
            } else {
                out.push(Tok::Pos((*a).to_string()));
            }
        } else if let Some((f, v)) = a.split_once('=') {
            out.push(Tok::Flag(f.to_string(), Some(v.to_string())));
        } else {
            out.push(Tok::Flag((*a).to_string(), None));
        }
    }
    out
}

/// The value of the flag `f`: its `=value`, else the next token as a positional.
fn value(f: &str, v: Option<String>, it: &mut std::iter::Peekable<std::vec::IntoIter<Tok>>) -> Result<String, Usage> {
    match v {
        Some(v) => Ok(v),
        None => match it.next() {
            Some(Tok::Pos(p)) => Ok(p),
            _ => bad(format!("a value is required for {f}")),
        },
    }
}

/// Parses `args`, the tokens after `zygo mail`.
pub fn parse(args: &[String]) -> Result<Cmd, Usage> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some((first, rest)) = a.split_first() else { return Ok(Cmd::Ls { name: None }) };
    if matches!(*first, "-h" | "--help") {
        return Ok(Cmd::Help(USAGE));
    }
    let help = rest.iter().any(|t| matches!(*t, "-h" | "--help"));
    match *first {
        "ls" if help => Ok(Cmd::Help(LS_USAGE)),
        "read" if help => Ok(Cmd::Help(READ_USAGE)),
        "send" if help => Ok(Cmd::Help(SEND_USAGE)),
        "watch" if help => Ok(Cmd::Help(WATCH_USAGE)),
        "sync" if help => Ok(Cmd::Help(SYNC_USAGE)),
        "ls" => {
            let mut name = None;
            for t in tokens(rest) {
                match t {
                    Tok::Pos(p) if name.is_none() => name = Some(p),
                    Tok::Pos(p) => return bad(format!("unexpected argument {p}")),
                    Tok::Flag(f, _) => return bad(format!("unexpected argument {f}")),
                }
            }
            Ok(Cmd::Ls { name })
        }
        "read" => {
            let (mut name, mut max) = (None, 10usize);
            let mut it = tokens(rest).into_iter().peekable();
            while let Some(t) = it.next() {
                match t {
                    Tok::Flag(f, v) if f == "--name" => name = Some(value(&f, v, &mut it)?),
                    Tok::Flag(f, v) if f == "--max" => {
                        let s = value(&f, v, &mut it)?;
                        max = s.parse().or_else(|_| bad(format!("invalid value {s} for --max")))?;
                    }
                    Tok::Flag(f, _) => return bad(format!("unexpected argument {f}")),
                    Tok::Pos(p) => return bad(format!("unexpected argument {p}")),
                }
            }
            Ok(Cmd::Read { name, max })
        }
        "send" => {
            let (mut subject, mut file, mut to, mut stdin) = (None, None, None, false);
            let mut it = tokens(rest).into_iter().peekable();
            while let Some(t) = it.next() {
                match t {
                    Tok::Flag(f, v) if f == "--subject" => subject = Some(value(&f, v, &mut it)?),
                    Tok::Flag(f, v) if f == "--file" => file = Some(value(&f, v, &mut it)?),
                    Tok::Flag(f, _) => return bad(format!("unexpected argument {f}")),
                    Tok::Pos(p) if to.is_none() => to = Some(p),
                    Tok::Pos(p) if p == "-" && !stdin => stdin = true,
                    Tok::Pos(p) => return bad(format!("unexpected argument {p}")),
                }
            }
            if file.is_some() && stdin {
                return bad("the argument --file cannot be used with -");
            }
            match to {
                Some(to) => Ok(Cmd::Send { to, subject, file, stdin }),
                None => bad("the argument <TO> is required"),
            }
        }
        "watch" => {
            let (mut name, mut timeout) = (None, DEFAULT_TIMEOUT.to_string());
            let mut it = tokens(rest).into_iter().peekable();
            while let Some(t) = it.next() {
                match t {
                    Tok::Flag(f, v) if f == "--timeout" => timeout = value(&f, v, &mut it)?,
                    Tok::Flag(f, _) => return bad(format!("unexpected argument {f}")),
                    Tok::Pos(p) if name.is_none() => name = Some(p),
                    Tok::Pos(p) => return bad(format!("unexpected argument {p}")),
                }
            }
            Ok(Cmd::Watch { name, timeout })
        }
        "sync" => parse_sync(rest).map(Cmd::Sync),
        "wake-own" => match rest {
            [ws_id, key, own, tail @ ..]
                if valid_ws_id(ws_id)
                    && store::valid_pane_key(key)
                    && Own::parse(own).is_some()
                    && matches!(tail, [] | ["--budget-ms", _])
                    && tail.get(1).is_none_or(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) =>
            {
                Ok(Cmd::WakeOwn {
                    ws_id: (*ws_id).to_string(),
                    key: (*key).to_string(),
                    own: (*own).to_string(),
                    budget_ms: tail.get(1).map(|n| (*n).to_string()),
                })
            }
            _ => bad(format!("wake-own takes a workspace id, a pane key and a try 1 to {MAX_TRIES} or queue")),
        },
        other => bad(format!("unrecognized command {other}")),
    }
}

/// The options of `sync`: at most one of `--prune`, `--take-host`, `--new-identity` and `--drop-host`; `--yes` needs
/// `--drop-host`; `--ws-id` and `--background` need each other and no other option.
fn parse_sync(rest: &[&str]) -> Result<SyncCmd, Usage> {
    let mut s = SyncCmd::default();
    let mut it = tokens(rest).into_iter().peekable();
    while let Some(t) = it.next() {
        match t {
            Tok::Flag(f, v) => match f.as_str() {
                "--name" => s.name = Some(value(&f, v, &mut it)?),
                "--prune" => s.prune = true,
                "--take-host" => s.take_host = true,
                "--new-identity" => s.new_identity = true,
                "--yes" => s.yes = true,
                "--drop-host" => s.drop_host = Some(value(&f, v, &mut it)?),
                "--ws-id" => s.ws_id = Some(value(&f, v, &mut it)?),
                "--background" => s.background = true,
                _ => return bad(format!("unexpected argument {f}")),
            },
            Tok::Pos(p) => return bad(format!("unexpected argument {p}")),
        }
    }
    let ops = [s.prune, s.take_host, s.new_identity, s.drop_host.is_some()].iter().filter(|b| **b).count();
    if ops > 1 {
        return bad("the options --prune, --take-host, --new-identity and --drop-host cannot be used together");
    }
    if s.yes && s.drop_host.is_none() {
        return bad("the option --yes requires --drop-host");
    }
    if s.background != s.ws_id.is_some() {
        return bad("the options --ws-id and --background require each other");
    }
    if s.background && (ops > 0 || s.yes || s.name.is_some()) {
        return bad("the options --ws-id and --background cannot be used with other options");
    }
    Ok(s)
}

/// `text` ended by a newline when it is not empty.
fn lined(text: &str) -> String {
    if text.is_empty() || text.ends_with('\n') {
        text.to_string()
    } else {
        format!("{text}\n")
    }
}

/// An error line on stderr with `code`.
fn fail(text: &str, code: i32) -> Output {
    Output { stderr: format!("{}\n", esc(text)), code, ..Default::default() }
}

/// The reply of a verb call that gives a text: its stdout and a newline, or its stderr as the error line (a usage error
/// has exit 2).
fn text_of(o: Output) -> Output {
    match o.code {
        0 if o.stdout.is_empty() => Output::default(),
        0 => Output { stdout: format!("{}\n", o.stdout), ..Default::default() },
        2 => fail(o.stderr.trim_end(), 2),
        _ => fail(o.stderr.trim_end(), 1),
    }
}

/// The reply of a verb call that prints its lines as they are (`read`, `send`).
fn lines_of(o: Output) -> Output {
    Output { stdout: o.stdout, stderr: lined(&o.stderr), code: o.code }
}

/// The verb of [`crate::verb`] with `args`.
fn call(host: &dyn Host, root: &Path, cache: &Path, term: &mut Term<'_>, args: &[&str]) -> Output {
    let args: Vec<String> = args.iter().map(|a| (*a).to_string()).collect();
    verb::run(host, root, cache, "mail", &args, term)
}

/// `zygo mail <args>`.
pub fn run(host: &dyn Host, cli: &dyn Cli, root: &Path, cache: &Path, args: &[String], term: &mut Term<'_>) -> Output {
    let cmd = match parse(args) {
        Ok(c) => c,
        Err(Usage(t)) => return Output::err(format!("zygo mail: {t}; zygo mail --help shows the usage\n"), 2),
    };
    match cmd {
        Cmd::Help(text) => Output::out(text.to_string()),
        Cmd::Sync(s) => sync_run(host, cli, root, cache, &s, term),
        // No call goes to `workspace_of`: the hook names the workspace by its id.
        Cmd::WakeOwn { ws_id, key, own, budget_ms } => {
            let mut args = vec!["wake-own", &ws_id, &key, &own];
            if let Some(b) = &budget_ms {
                args.extend(["--budget-ms", b]);
            }
            text_of(call(host, root, cache, term, &args))
        }
        Cmd::Ls { name } => {
            let ws = match workspace_of(cli, root) {
                Ok(w) => w,
                Err(o) => return o,
            };
            text_of(match name {
                None => call(host, root, cache, term, &["ls", &ws.id]),
                Some(n) => call(host, root, cache, term, &["ls", &ws.id, &n, &n]),
            })
        }
        Cmd::Read { name, max } => {
            let ws = match workspace_of(cli, root) {
                Ok(w) => w,
                Err(o) => return o,
            };
            let max = max.to_string();
            let o = match (name, pane(cli)) {
                // A value with `@` is resolved by the verb (S§7.2).
                (Some(n), _) => call(host, root, cache, term, &["read", &ws.id, "name", &n, &n, &max]),
                (None, Some(k)) => call(host, root, cache, term, &["read", &ws.id, "key", &k, &max]),
                (None, None) => return fail("zygo mail read: no member for this pane; pass --name", 2),
            };
            lines_of(o)
        }
        Cmd::Watch { name, timeout } => {
            let ws = match workspace_of(cli, root) {
                Ok(w) => w,
                Err(o) => return o,
            };
            watch(host, cli, root, cache, term, &ws, name, &timeout)
        }
        Cmd::Send { to, subject, file, stdin } => {
            let ws = match workspace_of(cli, root) {
                Ok(w) => w,
                Err(o) => return o,
            };
            send(host, cli, root, cache, term, &ws, &to, subject.unwrap_or_default(), file.as_deref(), stdin)
        }
    }
}

/// The pane key of this process, when `ZYGO_PANE` is set and not empty.
fn pane(cli: &dyn Cli) -> Option<String> {
    cli.env("ZYGO_PANE").filter(|k| !k.is_empty())
}

/// The workspace of `ZYGO_WORKSPACE`, else of the repository of the working folder, with the error texts of `zygo
/// workspace`; a state folder that is a link reads as none.
fn workspace_of(cli: &dyn Cli, root: &Path) -> Result<Workspace, Output> {
    let (id, by_env) = match cli.env("ZYGO_WORKSPACE") {
        Some(v) => {
            if !valid_ws_id(&v) {
                return Err(fail(&format!("invalid workspace id {}", esc(&v)), 1));
            }
            (v, true)
        }
        None => match checkout_id(&cli.cwd()) {
            Some(id) => (id, false),
            None => return Err(fail(NO_WORKSPACE, 1)),
        },
    };
    let real = std::fs::symlink_metadata(root.join(&id)).is_ok_and(|m| m.is_dir());
    let read = if real { Paths { root, id: &id }.read_workspace() } else { Ok(None) };
    match read {
        Err(e) => Err(fail(&e, 1)),
        Ok(Some(ws)) => Ok(ws),
        Ok(None) if by_env => Err(fail(&format!("zygo: no workspace with id {id}"), 1)),
        Ok(None) => Err(fail(NO_WORKSPACE, 1)),
    }
}

/// The workspace id (W§5) of the repository of `cwd`: the first 16 hex characters of the SHA-256 of the bytes of its
/// canonical git common folder; `None` when `cwd` is in no repository or git does not answer.
pub fn checkout_id(cwd: &str) -> Option<String> {
    let s = sys::get();
    let env = [("GIT_OPTIONAL_LOCKS", "0"), ("GIT_TERMINAL_PROMPT", "0")];
    let args = ["-c", "core.fsmonitor=false", "rev-parse", "--path-format=absolute", "--git-common-dir"];
    let out = s.git(Builder::Repo, Some(Path::new(cwd)), &args, &env, GIT_BOUND).ok().filter(|o| o.status == 0)?;
    let text = String::from_utf8(out.stdout).ok()?;
    let common = s.realpath(Path::new(text.lines().next()?))?;
    let mut id = hex::encode(Sha256::digest(common.as_os_str().as_encoded_bytes()));
    id.truncate(16);
    Some(id)
}

/// `zygo mail watch` (M-G5, M§8): each [`WATCH_POLL`], the sync child by the gap of S§8.4 when sync is on (before each
/// look, no wait), then the count of files in `new/` of the member; when a file has landed, one line `<id> <from>
/// <subject>` per message that parses, exit 0, nothing moved. Exit 1 when `timeout` has passed since the start with no
/// file (no line) or on a read error (its line on stderr). The count comes before the clock, so mail already in `new/`
/// returns 0 even with a zero timeout (A4).
#[allow(clippy::too_many_arguments)]
fn watch(
    host: &dyn Host,
    cli: &dyn Cli,
    root: &Path,
    cache: &Path,
    term: &mut Term<'_>,
    ws: &Workspace,
    name: Option<String>,
    timeout: &str,
) -> Output {
    let Some(limit) = parse_duration(timeout) else {
        return Output::err(format!("zygo: bad --timeout value {}: use <n>s, <n>m, <n>h or <n>d\n", esc(timeout)), 2);
    };
    let key = match (name, pane(cli)) {
        (Some(n), _) => {
            let o = call(host, root, cache, term, &["key", &ws.id, &n, "watch"]);
            if o.code != 0 {
                return text_of(o);
            }
            o.stdout
        }
        (None, Some(k)) => k,
        (None, None) => return fail("zygo mail watch: no member for this pane; pass a name", 2),
    };
    let p = Paths { root, id: &ws.id };
    let env = crate::sync::env::Env::production(SyncPaths { workspaces: root.to_path_buf(), cache: cache.to_path_buf() });
    let start = cli.now();
    loop {
        // S§8.1 row 3, S§8.4: the child under the `last_start` rate limit; the look does not wait for it.
        crate::sync::cli::sync_start(&env, ws, "watch");
        if let Err(e) = crate::mail::peer_intake(host, &p) {
            eprintln!("{e}");
        }
        let result = (|| {
            let (_lock, _) = crate::mail::checked_mail(host, &p, Some(&key))?;
            let dir = p.mail_dir();
            store::unread(&dir, &key).and_then(|n| if n > 0 { store::list(&dir, &key).map(Some) } else { Ok(None) })
        })();
        match result {
            Err(e) => return Output::err(format!("{e}\n"), 1),
            Ok(Some(l)) => {
                let text: String = l.iter().map(|s| format!("{} {} {}\n", esc(&s.id), esc(&s.from), esc(&s.subject))).collect();
                return Output::out(text);
            }
            Ok(None) => {}
        }
        if cli.now().saturating_sub(start) >= limit {
            return Output::err(String::new(), 1);
        }
        cli.sleep(WATCH_POLL);
    }
}

/// `<n>s`, `<n>m`, `<n>h` or `<n>d` (`zygo_config::parse_duration`).
fn parse_duration(s: &str) -> Option<Duration> {
    let unit = s.chars().last()?;
    let n: u64 = s[..s.len() - unit.len_utf8()].parse().ok()?;
    let mul = match unit {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        'd' => 86400,
        _ => return None,
    };
    n.checked_mul(mul).map(Duration::from_secs)
}

/// `zygo mail send` (M§8): the body from `--file`, else stdin when `-`, else empty.
#[allow(clippy::too_many_arguments)]
fn send(
    host: &dyn Host,
    cli: &dyn Cli,
    root: &Path,
    cache: &Path,
    term: &mut Term<'_>,
    ws: &Workspace,
    to: &str,
    subject: String,
    file: Option<&str>,
    stdin: bool,
) -> Output {
    if let Err(e) = config_loads() {
        return Output::err(format!("zygo mail: {}\n", esc(&e)), 11);
    }
    let body = match body_of(cli, file, stdin, term) {
        Ok(b) => b,
        Err(e) => return fail(&e, 1),
    };
    let pane = pane(cli);
    lines_of(call(host, root, cache, term, &["send", &ws.id, pane.as_deref().unwrap_or("-"), to, &subject, &body]))
}

/// `Err` with the load error when the user config does not load.
fn config_loads() -> Result<(), String> {
    crate::sync::core::load_config().map(|_| ())
}

/// The body of `send` (D5): the file, else stdin when `stdin`, else empty. At most `BODY_MAX + 1` bytes are read; a
/// larger body is [`store::MailError::BodyTooLarge`].
fn body_of(cli: &dyn Cli, file: Option<&str>, stdin: bool, term: &mut Term<'_>) -> Result<String, String> {
    let cap = BODY_MAX as u64 + 1;
    let (what, read) = match file {
        Some(p) => (esc(p), cli.read_arg_file(p, cap)),
        None if stdin => {
            let mut buf = Vec::new();
            ("stdin".to_string(), (&mut term.input).take(cap).read_to_end(&mut buf).map(|_| buf).map_err(|e| e.to_string()))
        }
        None => return Ok(String::new()),
    };
    let buf = read.map_err(|e| format!("zygo mail send: cannot read {what}: {}", esc(&e)))?;
    if buf.len() > BODY_MAX {
        return Err(store::MailError::BodyTooLarge.to_string());
    }
    String::from_utf8(buf).map_err(|_| "zygo mail send: the body is not UTF-8".to_string())
}

/// `zygo mail sync` (S§8.1 row 4): the workspace of `--name`, else of this session or folder; then the sync.
fn sync_run(host: &dyn Host, cli: &dyn Cli, root: &Path, cache: &Path, a: &SyncCmd, term: &mut Term<'_>) -> Output {
    if a.background {
        return sync_background(host, root, cache, term, a.ws_id.as_deref().unwrap_or_default());
    }
    let ws = match &a.name {
        Some(n) => workspace_named(root, n),
        None => workspace_of(cli, root),
    };
    let ws = match ws {
        Ok(w) => w,
        Err(o) => return o,
    };
    // E AU13: `zygo mail sync` by a person (no `ZYGO_SESSION`) confirms a state that a launch made; an agent's call
    // does not, and the pass then refuses with the `Unconfirmed` line.
    if ws.auto_enlisted
        && cli.env("ZYGO_SESSION").is_none()
        && let Err(e) = clear_auto_enlisted(host, root, &ws.id)
    {
        return fail(&format!("zygo: {e}"), 1);
    }
    let mut args = vec!["sync", ws.id.as_str()];
    if a.prune {
        args.push("--prune");
    }
    if a.take_host {
        args.push("--take-host");
    }
    if a.new_identity {
        args.push("--new-identity");
    }
    if let Some(h) = &a.drop_host {
        args.extend(["--drop-host", h.as_str()]);
    }
    if a.yes {
        args.push("--yes");
    }
    lines_of(call(host, root, cache, term, &args))
}

/// D6: the workspace whose name is `name`: a readable state in a real state folder; a shared name is its line (exit 1).
fn workspace_named(root: &Path, name: &str) -> Result<Workspace, Output> {
    let mut ids: Vec<String> = std::fs::read_dir(root)
        .map(|d| d.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).filter_map(|e| e.file_name().into_string().ok()).collect())
        .unwrap_or_default();
    ids.retain(|i| valid_ws_id(i));
    ids.sort();
    let mut found: Vec<Workspace> = Vec::new();
    for id in ids {
        if let Ok(Some(ws)) = (Paths { root, id: &id }).read_workspace()
            && ws.name == name
        {
            found.push(ws);
        }
    }
    match found.len() {
        0 => Err(fail(&format!("zygo: no workspace named {}", esc(name)), 1)),
        1 => Ok(found.remove(0)),
        _ => Err(fail(&format!("zygo: more than one workspace has the name {}; run in its checkout", esc(name)), 1)),
    }
}

/// Removes `auto_enlisted` from `workspace.json` under the state lock (E AU13); every other key and its order stay.
fn clear_auto_enlisted(host: &dyn Host, root: &Path, id: &str) -> Result<(), String> {
    let p = Paths { root, id };
    let _held = match host.lock(&p.lock_path("lock"), true, STATE_WAIT_MS) {
        Ok(Some(h)) => h,
        Ok(None) => return Err("workspace state is locked".into()),
        // The state folder is gone: nothing to confirm.
        Err(e) if e.starts_with("not found:") => return Ok(()),
        Err(e) => return Err(e),
    };
    let path = p.ws_dir().join("workspace.json");
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.to_string()),
    };
    let mut value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let Some(map) = value.as_object_mut() else { return Err("workspace state is not an object".into()) };
    if map.remove("auto_enlisted").is_none() {
        return Ok(());
    }
    let out = serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?;
    let tmp = p.ws_dir().join(format!("workspace.json.tmp-{:x}", host.random80() & 0xffff_ffff_ffff));
    store::write_synced(&tmp, &out).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// D7, C6: set once the hook of the hidden form has written its line in this process.
#[cfg(target_arch = "wasm32")]
static PANIC_LOGGED: AtomicBool = AtomicBool::new(false);

/// D7, C6: the one `errors.log` line `mail sync: stopped: panic` to `store`, at most once while `written` is false (a
/// panic in a `std::thread::scope` thread panics again on the main thread, and both reach the hook). No store: nothing.
pub fn panic_line(store: Option<&Store>, written: &AtomicBool) {
    if let Some(s) = store
        && !written.swap(true, Ordering::SeqCst)
    {
        s.log_error("mail sync: stopped: panic");
    }
}

/// `zygo mail sync --ws-id <id> --background` (S§8.1 child row, S§8.3; AU44, D7): one `Mode::Child` sync that prints
/// nothing on any path. A panic prints nothing either: the hook in place first writes the one `errors.log` line `mail
/// sync: stopped: panic` when `id` is a workspace id whose state folder is a real folder, else nothing. An id that
/// fails the check `workspace` stops at the gate: exit 0, nothing written.
fn sync_background(host: &dyn Host, root: &Path, cache: &Path, term: &mut Term<'_>, id: &str) -> Output {
    let real = valid_ws_id(id) && std::fs::symlink_metadata(root.join(id)).is_ok_and(|m| m.is_dir());
    let paths = SyncPaths { workspaces: root.to_path_buf(), cache: cache.to_path_buf() };
    let store = real.then(|| Store::open(&paths, id));
    // The component only: a native test keeps its own hook.
    #[cfg(target_arch = "wasm32")]
    std::panic::set_hook(Box::new(move |_| panic_line(store.as_ref(), &PANIC_LOGGED)));
    #[cfg(not(target_arch = "wasm32"))]
    let _ = store;
    let o = call(host, root, cache, term, &["sync-child", id]);
    Output { code: o.code, ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test] // M§8: bare `zygo mail` is `zygo mail ls`
    fn bare_is_ls() {
        assert_eq!(parse(&[]), Ok(Cmd::Ls { name: None }));
        assert_eq!(parse(&v(&["ls", "bob"])), Ok(Cmd::Ls { name: Some("bob".into()) }));
    }

    #[test] // M§8: read defaults to 10 and takes --name and --max, also as --max=3
    fn read_options() {
        assert_eq!(parse(&v(&["read"])), Ok(Cmd::Read { name: None, max: 10 }));
        assert_eq!(parse(&v(&["read", "--name", "n", "--max", "3"])), Ok(Cmd::Read { name: Some("n".into()), max: 3 }));
        assert_eq!(parse(&v(&["read", "--max=0"])), Ok(Cmd::Read { name: None, max: 0 }));
        assert!(parse(&v(&["read", "--max", "x"])).is_err());
    }

    #[test] // M§8, D5: send takes the target, --subject, --file or `-`, not both
    fn send_options() {
        assert_eq!(
            parse(&v(&["send", "bob", "--subject", "s", "--file", "f"])),
            Ok(Cmd::Send { to: "bob".into(), subject: Some("s".into()), file: Some("f".into()), stdin: false })
        );
        assert_eq!(parse(&v(&["send", "bob", "-"])), Ok(Cmd::Send { to: "bob".into(), subject: None, file: None, stdin: true }));
        assert!(parse(&v(&["send", "bob", "--file", "f", "-"])).is_err());
        assert!(parse(&v(&["send"])).is_err());
    }

    #[test] // M§8 default 25m
    fn watch_default_timeout_is_25m() {
        assert_eq!(parse(&v(&["watch"])), Ok(Cmd::Watch { name: None, timeout: "25m".into() }));
        assert_eq!(parse(&v(&["watch", "bob", "--timeout", "90s"])), Ok(Cmd::Watch { name: Some("bob".into()), timeout: "90s".into() }));
        assert_eq!(parse_duration("25m"), Some(Duration::from_secs(1500)));
        assert_eq!(parse_duration("0d"), Some(Duration::ZERO));
        assert_eq!(parse_duration("soon"), None);
        assert_eq!(parse_duration("5"), None);
    }

    #[test] // S§8.1 row 4: the sync groups of clap: one operation, --yes with --drop-host, the child form alone
    fn sync_rules() {
        assert!(parse(&v(&["sync", "--prune", "--take-host"])).is_err());
        assert!(parse(&v(&["sync", "--yes"])).is_err());
        assert!(parse(&v(&["sync", "--drop-host", "h", "--yes"])).is_ok());
        assert!(parse(&v(&["sync", "--ws-id", "x"])).is_err());
        assert!(parse(&v(&["sync", "--background"])).is_err());
        assert!(parse(&v(&["sync", "--ws-id", "x", "--background", "--prune"])).is_err());
        match parse(&v(&["sync", "--ws-id", "x", "--background"])) {
            Ok(Cmd::Sync(s)) => assert!(s.background && s.ws_id.as_deref() == Some("x")),
            other => panic!("{other:?}"),
        }
    }

    #[test] // AU44: the help of sync lists its options and hides the child form
    fn help_texts() {
        let Ok(Cmd::Help(sync)) = parse(&v(&["sync", "--help"])) else { panic!() };
        for f in ["--name", "--prune", "--take-host", "--new-identity", "--drop-host", "--yes"] {
            assert!(sync.contains(f), "{f}");
        }
        assert!(!sync.contains("--ws-id") && !sync.contains("--background"));
        let Ok(Cmd::Help(mail)) = parse(&v(&["--help"])) else { panic!() };
        assert!(mail.lines().any(|l| l.trim_start().starts_with("sync ")));
    }

    #[test] // D7, C6: a panic in a scoped thread panics again on the main thread; one line for both
    fn panic_line_is_written_once() {
        let d = std::env::temp_dir().join(format!("zygo-mail-panic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("0123456789abcdef")).unwrap();
        let paths = SyncPaths { workspaces: d.clone(), cache: d.join("cache") };
        let store = Store::open(&paths, "0123456789abcdef");
        let flag = AtomicBool::new(false);
        panic_line(None, &flag);
        assert!(!flag.load(Ordering::SeqCst));
        panic_line(Some(&store), &flag);
        panic_line(Some(&store), &flag);
        let log = std::fs::read_to_string(d.join("0123456789abcdef/errors.log")).unwrap();
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.ends_with(" mail sync: stopped: panic\n"), "{log}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
