//! zygo mail send|read|ls|watch and /zygo:mail (M§8; owner: nodes ML-12, ML-13); the command-start mail sweep (M§5, AU71);
//! zygo mail sync (mail sync design S§8.1-S§8.3; owner: node MS-17).

use std::ffi::OsStr;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{anyhow, bail};
use clap::{Args, Subcommand};
use zygo_config::{Config, SyncOff};
use zygo_core::esc;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_mail_sync::address::{resolve_to, To};
use zygo_mail_sync::env::{Env, NoSeam, SystemClock, TmuxWake};
use zygo_mail_sync::ops;
use zygo_mail_sync::outbox::{count, refused_count, send_remote_with};
use zygo_mail_sync::public::LsRemote;
use zygo_mail_sync::spawn::{trigger, ChildSpawner};
use zygo_mail_sync::state::{load as load_sync_state, SyncPaths};
use zygo_mail_sync::sync::{run_with, Mode, Opts, Report, SyncError};
use zygo_plugin_host::session::SessionOpts;
use zygo_plugin_host::{Call, ExecCall, ExecFn, Form, Outcome, Point, ProcessOutput, Reply};
use zygo_redact::secret::DeadlinePolicy;
use zygo_workspace::identity::{valid_ws_id, workspace_id};
use zygo_workspace::mail::sync_for_workspace;
use zygo_workspace::mail::{mail_dir, names, store, MailError, BODY_MAX};
use zygo_workspace::state::{list_all, Store, Workspace};
use zygo_workspace::up::{find_checkout, GIT_BOUND};

use super::verbs::VerbCtx;
use super::{cwd_error, cwd_or_exit, finish, op5, op5_exit, print_err, print_out, tmux_program, user_config, user_config_or_exit, UsageError};

/// The line when neither `ZYGO_WORKSPACE` nor the checkout of the current folder names a workspace: the text of
/// `zygo workspace`, with the `zygo: ` prefix of every mail CLI error line (FX-28 step 10; the slash form gives the
/// same line, N42).
const NO_WORKSPACE: &str = "zygo: no workspace for this session or folder";

/// The git bound of the `/zygo:mail` checkout lookup: the bound of `admin::status`, so `/zygo:mail` fits the 4.5 s
/// hook bound as `/zygo:workspace` does (`crates/zygo-workspace/src/admin.rs:29-30`, W§12). The CLI keeps `GIT_BOUND`.
const SLASH_GIT_BOUND: Duration = Duration::from_secs(2);

/// The time of a slash call of the plugin's verb outside the prompt hook (its 4.5 s bound, `HOOK_DEADLINE`).
const SLASH_BOUND: Duration = Duration::from_millis(4500);

/// The poll of `zygo mail watch` (A6): a send is seen within 1 s (M§13 #7).
const WATCH_POLL: Duration = Duration::from_millis(500);

/// S§7.1: the `zygo mail ls` line when sync is set for the workspace and `[mail] host` is not (the config check holds
/// the same text without `zygo: `, `crates/zygo-config/src/check.rs:15`).
const NO_HOST_LINE: &str = "zygo: set [mail] host to turn on mail sync; zygo does not publish the system host name";

/// S§8.3 step 3, D4: the CLI line when another sync of the workspace still holds the lock after `LOCK_WAIT`.
const BUSY_LINE: &str = "zygo: another mail sync of this workspace holds the lock; try again";

/// S§6.6 Limit, D4: the once-per-workspace note at the first `zygo mail sync` that ends without a stop.
const CI_NOTE: &str = "zygo: each mail sync push can start CI and webhooks on the forge. The commits hold [skip ci]; webhooks, other workflow events and CI systems that do not read [skip ci] still run. Exclude zygo/** in such CI configs.";

#[derive(Args)]
pub struct MailArgs {
    #[command(subcommand)]
    pub sub: Option<MailCmd>,
}

#[derive(Subcommand)]
pub enum MailCmd {
    /// Send a message to a member name, a pane key, all, or <name>@<host>
    Send {
        to: String,
        #[arg(long)]
        subject: Option<String>,
        /// Read the body from this file
        #[arg(long, conflicts_with = "stdin")]
        file: Option<PathBuf>,
        /// `-`: read the body from stdin
        #[arg(value_parser = ["-"])]
        stdin: Option<String>,
    },
    /// Read the new messages of this pane's member, or of --name
    Read {
        #[arg(long)]
        name: Option<String>,
        #[arg(long, default_value_t = 10)]
        max: usize,
    },
    /// Unread counts per member, or the new messages of one
    Ls { name: Option<String> },
    /// Wait for new mail of this pane's member, or of <name>; print one line per message
    Watch {
        name: Option<String>,
        #[arg(long, default_value = "25m")]
        timeout: String,
    },
    /// Sync this workspace's mail with the side branch of its remote
    Sync(SyncArgs),
    /// The hidden wake of the plugin `zygo-mail` after a send (M§7.3; PH-21): the core wake of `keys`.
    #[command(hide = true)]
    Wake {
        #[arg(long)]
        ws_id: String,
        keys: Vec<String>,
    },
}

// `zygo mail sync` (S§8.1 row 4); a plain comment, so the about text is the doc of `MailCmd::Sync`.
#[derive(Args)]
#[command(group(clap::ArgGroup::new("op").multiple(false).args(["prune", "take_host", "new_identity", "drop_host"])))]
pub struct SyncArgs {
    /// Workspace name; default: the workspace of this session or folder
    #[arg(long)]
    pub name: Option<String>,
    /// Prune the side branch in this sync
    #[arg(long)]
    pub prune: bool,
    /// Take the mail host name for this workspace (after the collision line)
    #[arg(long)]
    pub take_host: bool,
    /// Make a new mail identity for this workspace (after the twin line)
    #[arg(long)]
    pub new_identity: bool,
    /// Delete the waiting mail, registry and ack of a host that will never sync again
    #[arg(long, value_name = "host")]
    pub drop_host: Option<String>,
    /// Answer yes to the question of --drop-host
    #[arg(long, requires = "drop_host")]
    pub yes: bool,
    /// The hidden child form (S§8.1 child row, AU44): the workspace id the hook passes.
    #[arg(long, hide = true, requires = "background")]
    pub ws_id: Option<String>,
    /// The hidden child form (S§8.1 child row, AU44): silent, `Mode::Child`.
    #[arg(long, hide = true, requires = "ws_id", conflicts_with_all = ["name", "prune", "take_host", "new_identity", "drop_host", "yes"])]
    pub background: bool,
}

/// `zygo mail`: the OP5 check first; bare `zygo mail` is `zygo mail ls` (D1).
pub fn run(a: MailArgs) -> i32 {
    if let Some(code) = op5_exit() {
        return code;
    }
    if let Some(MailCmd::Sync(s)) = a.sub {
        return sync_run(s);
    }
    if let Some(MailCmd::Wake { ws_id, keys }) = a.sub {
        return wake_run(&ws_id, &keys);
    }
    let paths = Paths::from_env();
    let cwd = match cwd_or_exit() {
        Ok(c) => c,
        Err(code) => return code,
    };
    let ws = match workspace_of(&paths, &cwd, std::env::var_os("ZYGO_WORKSPACE").as_deref(), GIT_BOUND) {
        Ok(w) => w,
        Err(e) => return finish(Err(e)),
    };
    let pane = std::env::var("ZYGO_PANE").ok().filter(|k| !k.is_empty());
    match a.sub {
        None => finish(ls_text(&paths, None, &ws, None, Form::Cli)),
        Some(MailCmd::Ls { name }) => finish(ls_text(&paths, None, &ws, name.as_deref(), Form::Cli)),
        Some(MailCmd::Read { name, max }) => {
            let mut args = vec!["read".to_string(), ws.id.clone()];
            match (name, pane) {
                (Some(n), _) => match member_arg(&paths, &ws, &n) {
                    Ok(m) => args.extend(["name".to_string(), m, n]),
                    Err(e) => return finish(Err(e)),
                },
                (None, Some(k)) => args.extend(["key".to_string(), k]),
                (None, None) => return finish(Err(UsageError("zygo mail read: no member for this pane; pass --name".into()).into())),
            };
            args.push(max.to_string());
            match mail_verb(&paths, None, args, Form::Cli, None) {
                Ok(o) => {
                    print_out(&o.stdout);
                    print_err(&lined(&o.stderr));
                    o.code
                }
                Err(e) => {
                    print_err(&format!("{e}\n"));
                    1
                }
            }
        }
        Some(MailCmd::Watch { name, timeout }) => {
            let Some(d) = zygo_config::parse_duration(&timeout) else {
                print_err(&format!("zygo: bad --timeout value {}: use <n>s, <n>m, <n>h or <n>d\n", esc(&timeout)));
                return 2;
            };
            let key = match (name, pane) {
                (Some(n), _) => match one_member(&paths, &ws, &n, "watch") {
                    Ok(k) => k,
                    Err(e) => return finish(Err(e)),
                },
                (None, Some(k)) => k,
                (None, None) => return finish(Err(UsageError("zygo mail watch: no member for this pane; pass a name".into()).into())),
            };
            // S§8.1 row 3, S§8.4 (review F1/F3, round 2 F1): the sync child of this binary under the `last_start` rate
            // limit, before each look; no wait.
            let env = sync_env(paths.clone());
            let mut step = watch_sync_step(&env, &ws);
            watch_with(&mail_dir(&paths, &ws.id), &key, d, WATCH_POLL, &Instant::now, &mut std::io::stdout().lock(), &mut step)
        }
        Some(MailCmd::Sync(_) | MailCmd::Wake { .. }) => unreachable!("taken above"),
        Some(MailCmd::Send { to, subject, file, stdin }) => {
            let cfg = match user_config_or_exit(&paths, "mail") {
                Ok(c) => c,
                Err(code) => return code,
            };
            let body = match body_of(file.as_deref(), stdin.is_some(), &mut std::io::stdin().lock()) {
                Ok(b) => b,
                Err(e) => {
                    print_err(&format!("{e}\n"));
                    return 1;
                }
            };
            let (mut o, mut e) = (Vec::new(), Vec::new());
            let subject = subject.unwrap_or_default();
            let code = send_cli(&sync_env(paths.clone()), &ws, pane.as_deref(), &to, &subject, &body, &cfg, &mut o, &mut e);
            if !o.is_empty() {
                print_out(&String::from_utf8_lossy(&o));
            }
            if !e.is_empty() {
                print_err(&String::from_utf8_lossy(&e));
            }
            code
        }
    }
}

/// `zygo mail send` after the body is read (M§8; mail sync design S§7.2, S§8.1 row 1, S§8.6 "At send"). A `to` with
/// `@` is resolved against the host in force (none with sync off): a refused form is its line; `<name>@<own host>`
/// is the local send of `<name>`; a remote address goes through the S§7.2 rules and the send-time secret pass into
/// the outbox, then one sync child starts with no gap. A `to` with no `@` is the local send (ML-4), and its wake goes
/// through `env.wake`. The lines go to `out` and `err`; the result is the exit code.
#[allow(clippy::too_many_arguments)]
pub fn send_cli(
    env: &Env,
    ws: &Workspace,
    pane: Option<&str>,
    to: &str,
    subject: &str,
    body: &str,
    cfg: &Config,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let now = env.clock.now();
    let mut to = to.to_string();
    if to.contains('@') {
        let settings = sync_for_workspace(cfg, ws);
        let own: Vec<String> = settings.iter().map(|s| s.host.clone()).collect();
        match resolve_to(&to, &own) {
            Err(e) => {
                let _ = writeln!(err, "{}", e.line());
                return 1;
            }
            Ok(To::Local(n)) => to = n,
            Ok(To::All) => to = "all".into(),
            Ok(To::Remote(a)) => {
                let sp = match SyncPaths::new(&env.paths, &ws.id) {
                    Ok(sp) => sp,
                    Err(e) => {
                        let _ = writeln!(err, "{}", MailError::Io(e));
                        return 1;
                    }
                };
                let from = pane.and_then(|k| ws.members.get(k)).and_then(|m| m.valid_name());
                let sent = send_remote_with(&sp, settings.as_ref(), from, &a, subject, body, &cfg.redaction, &ws.main_root, now, &env.secret_policy);
                return match sent {
                    Err(e) => {
                        let _ = writeln!(err, "{}", e.line());
                        1
                    }
                    Ok(id) => {
                        let _ = writeln!(out, "sent {id} to {}@{}", esc(&a.name), esc(&a.host));
                        let store = Store::open(&env.paths, &ws.id);
                        trigger(env, &ws.id, None, &|t| store.log_error(&format!("mail send: {t}")));
                        0
                    }
                };
            }
        }
    }
    // The local send (ML-4) is the plugin's (PH-21): its `sent` and refused lines use the state its send read under
    // `mail/lock` (M§5 P1). Its wake (`zygo mail wake`) is `env.wake`, after the send, with that state.
    let woke: Arc<Mutex<Vec<(String, Vec<String>)>>> = Arc::new(Mutex::new(Vec::new()));
    let args = vec!["send".to_string(), ws.id.clone(), pane.unwrap_or("-").to_string(), to, subject.to_string(), body.to_string()];
    let o = match mail_verb(&env.paths, None, args, Form::Cli, Some(wake_recorder(Arc::clone(&woke)))) {
        Ok(o) => o,
        Err(e) => {
            let _ = writeln!(err, "{e}");
            return 1;
        }
    };
    let _ = out.write_all(o.stdout.as_bytes());
    for (id, keys) in woke.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
        if let Ok(Some(w)) = Store::open(&env.paths, &id).read() {
            env.wake.wake(&env.paths, &w, &keys, &cfg.mail, now);
        }
    }
    let _ = err.write_all(o.stderr.as_bytes());
    o.code
}

/// The line when the plugin `zygo-mail` of the default set is not loaded (PH-21).
const NO_PLUGIN: &str = "zygo mail: the plugin zygo-mail is not loaded; zygo plugins shows the plugins of the default set";

/// The output of the plugin's verb `mail`.
struct VerbOut {
    stdout: String,
    stderr: String,
    code: i32,
}

/// The verb `mail` of the plugin `zygo-mail` (PH-21; the protocol of `plugins/zygo-mail/src/verb.rs`), in the form
/// `form`, with the plugins of the session `session_dir` (else of `ZYGO_SESSION`, else of the user config). `seam`
/// takes the plugin's program starts (the wake). The verb is called whatever the toggle `mail`: the verb is a core
/// verb, which no toggle turns off (HC§6.3). `Err`: the line when the plugin is not loaded or faults.
fn mail_verb(paths: &Paths, session_dir: Option<&SessionDir>, args: Vec<String>, form: Form, seam: Option<ExecFn>) -> Result<VerbOut, String> {
    let from_env = SessionDir::from_env();
    let sd = session_dir.or(from_env.as_ref());
    // The session's set first; a session whose set has no `zygo-mail` (a launch before PH-21) falls back to the
    // selection of the user config, as outside a session.
    let mut tries = vec![sd];
    if sd.is_some() {
        tries.push(None);
    }
    for sd in tries {
        let opts = SessionOpts { exec_seam: seam.clone(), ..Default::default() };
        let Some(plugins) = super::plugin_verbs::open_with(paths, sd, &|| super::plugin_verbs::local_merged(paths), opts) else { continue };
        let (mut session, _scratch) = plugins.into_parts();
        let Some(c) = session.contributions(Point::Verb, &|_| true).into_iter().find(|c| c.plugin == "zygo-mail" && c.name == "mail") else {
            continue;
        };
        return match session.call_as(&c, Call::Verb { args, tty: false }, form) {
            Outcome::Contributed(Reply::Verb(o)) => Ok(VerbOut { stdout: o.stdout, stderr: o.stderr, code: o.code }),
            Outcome::Contributed(_) => Err("zygo mail: plugin zygo-mail: not a verb reply".into()),
            Outcome::Absent(kind) => Err(format!("zygo mail: plugin zygo-mail: verb fault ({}); no result", kind.as_str())),
        };
    }
    Err(NO_PLUGIN.into())
}

/// The seam of the plugin's program starts in a `zygo mail` call: `zygo mail wake --ws-id <id> <keys>` is recorded,
/// and the caller wakes after the call; no other program starts.
fn wake_recorder(woke: Arc<Mutex<Vec<(String, Vec<String>)>>>) -> ExecFn {
    Arc::new(move |c: &ExecCall| match c.args.as_slice() {
        [m, w, flag, id, keys @ ..] if c.program == "zygo" && m == "mail" && w == "wake" && flag == "--ws-id" => {
            woke.lock().unwrap_or_else(|e| e.into_inner()).push((id.clone(), keys.to_vec()));
            Ok(ProcessOutput { status: 0, stdout: Vec::new(), stderr: Vec::new() })
        }
        _ => Err(format!("zygo mail: the plugin may start only zygo mail wake here, not {}", esc(&c.program))),
    })
}

/// `text` ended by a newline when it is not empty.
fn lined(text: &str) -> String {
    if text.is_empty() || text.ends_with('\n') {
        text.to_string()
    } else {
        format!("{text}\n")
    }
}

/// The plugin's verb output as the result of a text verb: its stdout, or its stderr as the error (a usage error with
/// exit 2).
fn verb_result(r: Result<VerbOut, String>) -> anyhow::Result<String> {
    match r {
        Err(e) => Err(anyhow!(e)),
        Ok(o) if o.code == 0 => Ok(o.stdout),
        Ok(o) if o.code == 2 => Err(UsageError(o.stderr.trim_end().to_string()).into()),
        Ok(o) => Err(anyhow!(o.stderr.trim_end().to_string())),
    }
}

/// `zygo mail wake --ws-id <id> <keys>` (hidden; PH-21): the wake of M§7.3 after a send of the plugin `zygo-mail`, with
/// the state of the workspace and the `[mail]` config of the user config (the default when it does not load).
fn wake_run(ws_id: &str, keys: &[String]) -> i32 {
    let paths = Paths::from_env();
    if !valid_ws_id(ws_id) {
        print_err(&format!("zygo: invalid workspace id {}\n", esc(ws_id)));
        return 2;
    }
    let ws = match Store::open(&paths, ws_id).read() {
        Ok(Some(ws)) => ws,
        Ok(None) => {
            print_err(&format!("zygo: no workspace with id {ws_id}\n"));
            return 1;
        }
        Err(e) => {
            print_err(&format!("{e}\n"));
            return 1;
        }
    };
    let cfg = user_config(&paths).map(|c| c.mail).unwrap_or_default();
    zygo_workspace::mail::wake::after_send(&paths, &ws, &tmux_program(), keys, &cfg);
    0
}

/// `zygo mail watch` (M-G5, M§8): each `poll`, the count of files in `new/` of `key` under `dir`; when a file has
/// landed, one line `<id> <from> <subject>` per message that parses on `out` (none when no file parses), exit 0,
/// nothing moved. Exit 1 when `timeout` has passed since the first `now()` with no file (no line), on a read error
/// (its text on stderr), or when the write to `out` fails (A7). The count comes before the clock, so mail already in
/// `new/` returns 0 even with a zero timeout (A4).
pub fn watch(dir: &Path, key: &str, timeout: Duration, poll: Duration, now: &dyn Fn() -> Instant, out: &mut dyn Write) -> i32 {
    watch_with(dir, key, timeout, poll, now, out, &mut || {})
}

/// [`watch`] with `sync()` before each look at `new/` (mail sync design S§8.1 row 3): in `zygo mail watch` the step
/// of [`watch_sync_step`], which asks for the sync child under the S§8.4 rate limit when sync is on.
pub fn watch_with(
    dir: &Path,
    key: &str,
    timeout: Duration,
    poll: Duration,
    now: &dyn Fn() -> Instant,
    out: &mut dyn Write,
    sync: &mut dyn FnMut(),
) -> i32 {
    let start = now();
    loop {
        sync();
        match store::unread(dir, key).and_then(|n| if n > 0 { store::list(dir, key).map(Some) } else { Ok(None) }) {
            Err(e) => {
                print_err(&format!("{e}\n"));
                return 1;
            }
            Ok(Some(l)) => {
                let text: String = l.iter().map(|s| format!("{} {} {}\n", esc(&s.id), esc(&s.from), esc(&s.subject))).collect();
                if let Err(e) = out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
                    print_err(&format!("zygo mail watch: cannot write: {}\n", esc(&e.to_string())));
                    return 1;
                }
                return 0;
            }
            Ok(None) => {}
        }
        if now().duration_since(start) >= timeout {
            return 1;
        }
        std::thread::sleep(poll);
    }
}

/// S§8.1 row 3, S§8.4 (MS-18 review F1/F3, round 2 F1): the step of `zygo mail watch` for [`watch_with`]. With sync
/// on for `ws` in the user config of `env.paths`, it asks for the sync child before each look through
/// `spawn::trigger` with `sync_gap`: the per-workspace rate limit of `mail/sync/last_start`, shared with the hooks and
/// with every other watch, so a watch started within `sync_gap` of another start (a hook, another pane, a watch
/// started again) starts no child. It does not wait for the child (`env.spawner`; in production `ChildSpawner`,
/// whose `spawn_reaped` returns at once), so a slow or hanging sync never holds a look, and the child's import shows
/// at a later look. A child that does not start, or a `last_start` that cannot be written, gives one `errors.log`
/// line, as `trigger` does. A config that does not load, or sync off, makes the step do nothing; the config is read
/// once, when the step is made.
pub fn watch_sync_step<'a>(env: &'a Env, ws: &'a Workspace) -> impl FnMut() + 'a {
    let gap = user_config(&env.paths).ok().and_then(|c| sync_for_workspace(&c, ws).ok()).map(|s| s.sync_gap);
    let store = Store::open(&env.paths, &ws.id);
    move || {
        if let Some(gap) = gap {
            trigger(env, &ws.id, Some(gap), &|t| store.log_error(&format!("mail watch: {t}")));
        }
    }
}

/// `/zygo:mail [ls [<name>]]` (D2): lists only; any other args are a usage error and read nothing.
pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    op5()?;
    let name = match args {
        [] => None,
        [l] if l == "ls" => None,
        [l, n] if l == "ls" => Some(n.as_str()),
        _ => {
            // The slash arguments of the `mail` row (FM§6.7, D37).
            let hint = zygo_core::verbs::spec("mail").slash_args.expect("the `mail` row has slash arguments");
            return Err(UsageError(format!("usage: /zygo:mail {hint}")).into());
        }
    };
    let cwd = std::env::current_dir().map_err(|e| anyhow!(cwd_error(&e)))?;
    let ws = workspace_of(&ctx.paths, &cwd, std::env::var_os("ZYGO_WORKSPACE").as_deref(), SLASH_GIT_BOUND)?;
    // The slash form gets the time left of the hook bound (D43).
    let left = zygo_hooks::prompt::verb_time_left().unwrap_or(SLASH_BOUND);
    ls_text(&ctx.paths, ctx.session_dir.as_ref(), &ws, name, Form::Slash { left })
}

/// The command-start mail sweep (M§5, AU71): `cur/` files older than `[mail] keep` in each workspace, and the outbox
/// sweep of mail sync (S§9 last paragraph, D9): `outbox/refused/` files older than `keep` and `outbox/tmp/` files older
/// than 1 h; queued outbox files are kept. A user config
/// that does not load or a `keep` that does not parse gives no sweep (Open 2). A workspace folder or a `mail/` folder
/// that is a link is not opened (as `admin.rs:410`). Every error is ignored.
pub(crate) fn sweep(paths: &Paths, now: SystemTime) {
    let Ok(cfg) = user_config(paths) else { return };
    let Some(keep) = zygo_config::parse_duration(&cfg.mail.keep) else { return };
    let Ok(entries) = std::fs::read_dir(paths.workspaces_dir()) else { return };
    let real_dir = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(id) = name.to_str().filter(|s| valid_ws_id(s)) else { continue };
        let dir = mail_dir(paths, id);
        if !real_dir(&paths.workspaces_dir().join(id)) || !real_dir(&dir) {
            continue;
        }
        store::sweep(&dir, keep, now);
        if let Ok(sp) = SyncPaths::new(paths, id) {
            zygo_mail_sync::outbox::sweep(&sp, keep, now);
        }
    }
}

/// The production mail sync seams of the CLI (S§18; MS-18, MS-23): the system clock, the `git ls-remote` probe, no
/// seam, the `<zygo> mail sync --ws-id <id> --background` child of this binary (the binary rule of `ws run`), the
/// tmux wake and the default deadline policy of the secret pass (S§8.6).
pub fn sync_env(paths: Paths) -> Env {
    Env {
        paths,
        clock: Box::new(SystemClock),
        probe: Box::new(LsRemote),
        seam: Box::new(NoSeam),
        spawner: Box::new(production_spawner()),
        wake: Box::new(TmuxWake { tmux: tmux_program() }),
        secret_policy: DeadlinePolicy::default(),
    }
}

/// The spawner of [`sync_env`] (S§8.1; MS-18 review round 2 F2): `<zygo> mail sync --ws-id <id> --background`, where
/// `<zygo>` is this binary by the binary rule of `ws run`.
fn production_spawner() -> ChildSpawner {
    ChildSpawner { zygo: super::member::zygo_binary(&std::env::current_exe().and_then(std::fs::canonicalize)) }
}

/// S§8.3 step 1 (D3): the CLI line of sync off for workspace `ws_name`.
fn off_line(off: SyncOff, ws_name: &str) -> String {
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

/// E§7.2: the sync line of `zygo mail ls` for a state that a launch made and no person confirmed.
const UNCONFIRMED_LS_LINE: &str = "mail sync: off until the operator runs zygo mail sync or zygo up for this workspace";

/// D6: the workspace whose name is `name`, resolved as `ws forget-pane --name` resolves it
/// (`zygo_workspace::admin::named`): a readable state in a real state folder; a shared name is its line (exit 1).
fn workspace_named(paths: &Paths, name: &str) -> anyhow::Result<Workspace> {
    let all = list_all(paths);
    match zygo_workspace::admin::named(paths, &all, name, true) {
        Ok(Some(ws)) => Ok(ws.clone()),
        Ok(None) => Err(anyhow!("zygo: no workspace named {}", esc(name))),
        Err(line) => Err(anyhow!(line)),
    }
}

/// `zygo mail sync` (S§8.1 row 4): the workspace of `--name`, else of this session or folder; then the sync.
fn sync_run(a: SyncArgs) -> i32 {
    if a.background {
        return sync_background(Paths::from_env(), a.ws_id.as_deref().unwrap_or_default());
    }
    let paths = Paths::from_env();
    let ws = match &a.name {
        Some(n) => workspace_named(&paths, n),
        None => {
            let cwd = match cwd_or_exit() {
                Ok(c) => c,
                Err(code) => return code,
            };
            workspace_of(&paths, &cwd, std::env::var_os("ZYGO_WORKSPACE").as_deref(), GIT_BOUND)
        }
    };
    let mut ws = match ws {
        Ok(w) => w,
        Err(e) => return finish(Err(e)),
    };
    // E AU13: `zygo mail sync` by a person (no `ZYGO_SESSION`) confirms a state that a launch made; an agent's call
    // does not, and the pass then refuses with the `Unconfirmed` line.
    if ws.auto_enlisted && std::env::var_os("ZYGO_SESSION").is_none() {
        let cleared = Store::open(&paths, &ws.id).update_existing(zygo_workspace::enlist::WAIT, &mut |w| {
            w.auto_enlisted = false;
            Ok(())
        });
        match cleared {
            Ok(Some(w)) => ws = w,
            Ok(None) => {}
            Err(e) => return finish(Err(anyhow!("zygo: {e}"))),
        }
    }
    let (stdin, stdout, stderr) = (std::io::stdin(), std::io::stdout(), std::io::stderr());
    sync_cli(&sync_env(paths), &ws, &a, &mut stdin.lock(), &mut stdout.lock(), &mut stderr.lock())
}

/// `zygo mail sync --ws-id <id> --background` (S§8.1 child row, S§8.3; AU44, D7): one `Mode::Child` sync that
/// prints nothing on any path. A panic prints nothing either: the hook in place first writes the one `errors.log` line
/// `mail sync: stopped: panic` (C6, S-C2) when `ws_id` is a workspace id whose state folder is a real folder, else
/// nothing. An id that fails `valid_ws_id` stops at the gate (check `workspace`): exit 0, nothing written. The exit
/// code is that of `SyncError::exit_code(Mode::Child)`.
fn sync_background(paths: Paths, ws_id: &str) -> i32 {
    let real = valid_ws_id(ws_id) && std::fs::symlink_metadata(paths.workspaces_dir().join(ws_id)).is_ok_and(|m| m.is_dir());
    let store = real.then(|| Store::open(&paths, ws_id));
    std::panic::set_hook(Box::new(move |_| panic_line(store.as_ref(), &PANIC_LOGGED)));
    #[cfg(feature = "test-hooks")]
    if std::env::var_os("ZYGO_TEST_PANIC_SYNC").is_some() {
        panic!("test panic in mail sync --background");
    }
    match run_with(&sync_env(paths), ws_id, Mode::Child, &Opts::default()) {
        Ok(_) => 0,
        Err(e) => e.exit_code(Mode::Child),
    }
}

/// D7, C6: set once the hook of the hidden form has written its line in this process.
static PANIC_LOGGED: AtomicBool = AtomicBool::new(false);

/// D7, C6: the body of the hidden form's panic hook: the one `errors.log` line `mail sync: stopped: panic` to
/// `store`, at most once while `written` is false (a panic in a `std::thread::scope` thread panics again on the main
/// thread, and both reach the hook). No store: nothing.
fn panic_line(store: Option<&Store>, written: &AtomicBool) {
    if let Some(s) = store
        && !written.swap(true, Ordering::SeqCst)
    {
        s.log_error("mail sync: stopped: panic");
    }
}

/// S§7.6, S§8.2, S§8.3 (D1, D2, D5): `--drop-host` asks on `err` and reads the answer from `input`, and runs no
/// sync; `--take-host` and `--new-identity` run their operation and the sync; else one `Mode::Cli` sync of `ws`.
/// The lines go to `out` and `err`; the result is the exit code.
fn sync_cli(env: &Env, ws: &Workspace, a: &SyncArgs, input: &mut dyn BufRead, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    if let Some(host) = &a.drop_host {
        let dropped = {
            let mut ask = |prompt: &str| -> bool {
                if a.yes {
                    let _ = writeln!(err, "{prompt} y (--yes)");
                    return true;
                }
                let _ = write!(err, "{prompt} ");
                let _ = err.flush();
                super::plugins::confirm(input)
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

/// D1: the CI note on `out` when `r.ci_note` (S§6.6); each note on `err` as it is (fixed text, or text
/// `public::classify` already scrubbed and escaped); then the summary on `out`. Write errors are ignored.
fn print_report(r: &Report, out: &mut dyn Write, err: &mut dyn Write) {
    if r.ci_note {
        let _ = writeln!(out, "{CI_NOTE}");
    }
    for n in &r.notes {
        let _ = writeln!(err, "{n}");
    }
    let _ = writeln!(out, "zygo: mail sync: {} sent, {} delivered", r.pushed, r.delivered);
}

/// D2: the one stderr line of a sync that did not run to its end. Write errors are ignored.
fn print_error(e: &SyncError, ws_name: &str, err: &mut dyn Write) {
    let line = match e {
        SyncError::Off(o) => off_line(*o, ws_name),
        SyncError::Busy => BUSY_LINE.to_string(),
        SyncError::Stopped { line, .. } => line.clone(),
    };
    let _ = writeln!(err, "{line}");
}

/// The workspace of `ZYGO_WORKSPACE`, else of the checkout of `cwd`, with the error texts of `zygo workspace`
/// (`admin::status`); the two no-workspace lines carry the `zygo: ` prefix, as `zygo ws` and `zygo down` give
/// `zygo: no workspace with id <id>` (FX-28 step 10). A state folder that is a link reads as none.
pub(crate) fn workspace_of(paths: &Paths, cwd: &Path, zygo_workspace: Option<&OsStr>, git_bound: Duration) -> anyhow::Result<Workspace> {
    let (id, by_env) = match zygo_workspace {
        Some(v) => {
            let id = v.to_str().filter(|s| valid_ws_id(s)).ok_or_else(|| anyhow!("invalid workspace id {}", esc(&v.to_string_lossy())))?;
            (id.to_string(), true)
        }
        None => {
            let (co, _, _) = find_checkout(cwd, git_bound, &paths.workspace_cache_dir()).map_err(|_| anyhow!(NO_WORKSPACE))?;
            (workspace_id(&co.common_dir), false)
        }
    };
    let real = std::fs::symlink_metadata(paths.workspaces_dir().join(&id)).is_ok_and(|m| m.is_dir());
    let read = if real { Store::open(paths, &id).read().map_err(|e| anyhow!("{e}"))? } else { None };
    match read {
        Some(ws) => Ok(ws),
        None if by_env => bail!("zygo: no workspace with id {id}"),
        None => bail!(NO_WORKSPACE),
    }
}

/// `ls` (D3, D4; M§8): per member in key order `<key> <name or -> <unread>`, or with `name` each new message of the
/// one member it names as `<id> <from> <subject>`; nothing is moved. The lines are the plugin's (PH-21); the sync
/// line (S§10.3) stays in the core until PH-22.
fn ls_text(paths: &Paths, session_dir: Option<&SessionDir>, ws: &Workspace, name: Option<&str>, form: Form) -> anyhow::Result<String> {
    match name {
        None => {
            let mut text = verb_result(mail_verb(paths, session_dir, vec!["ls".into(), ws.id.clone()], form, None))?;
            if let Some(l) = sync_line(paths, ws) {
                text.push('\n');
                text.push_str(&l);
            }
            Ok(text)
        }
        Some(n) => {
            let m = member_arg(paths, ws, n)?;
            verb_result(mail_verb(paths, session_dir, vec!["ls".into(), ws.id.clone(), m, n.to_string()], form, None))
        }
    }
}

/// `secs` since the Unix epoch as RFC 3339 UTC (the `sent_at` form of M§5); `None` out of range.
fn rfc3339(secs: u64) -> Option<String> {
    time::OffsetDateTime::from_unix_timestamp(i64::try_from(secs).ok()?).ok()?.format(&time::format_description::well_known::Rfc3339).ok()
}

/// S§10.3, S§7.1 (P3): the last line of `zygo mail ls`. Sync set: `mail sync: last sync <time>, <n> in the outbox,
/// <m> refused[, last error <check>]`, with `<time>` RFC 3339 UTC or `never`, and `-` for a value that cannot be
/// read. No host: the S§7.1 line; another form error: its `off_line`. Sync not set, or a config that does not load:
/// no line. Reads config and files only (no git).
fn sync_line(paths: &Paths, ws: &Workspace) -> Option<String> {
    let cfg = user_config(paths).ok()?;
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
                    Some(t) => rfc3339(t).unwrap_or_else(|| "-".into()),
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
fn member_arg(paths: &Paths, ws: &Workspace, n: &str) -> anyhow::Result<String> {
    if !n.contains('@') {
        return Ok(n.to_string());
    }
    let own = user_config(paths).ok().and_then(|c| sync_for_workspace(&c, ws).ok()).map(|s| vec![s.host]).unwrap_or_default();
    match resolve_to(n, &own) {
        Ok(To::Local(name)) => Ok(name),
        _ => Err(anyhow!("zygo: {n} is not a local address; zygo mail read, ls and watch take a member of this machine")),
    }
}

/// The one member `n` names for `zygo mail watch` (M§8: "`<n>` is a member of this machine"; M§6 reserves `all`): its
/// pane key. A `n` that resolves to other than one member is the usage error `zygo mail <verb>: <n> is not one member`
/// (exit 2); an unknown name is the resolve error. `watch` stays in the core with its sync step until PH-22.
fn one_member(paths: &Paths, ws: &Workspace, n: &str, verb: &str) -> anyhow::Result<String> {
    let m = member_arg(paths, ws, n)?;
    let mut t = names::resolve(ws, &m, None)?;
    if t.len() != 1 {
        return Err(UsageError(format!("zygo mail {verb}: {n} is not one member")).into());
    }
    Ok(t.remove(0).key)
}

/// The body of `send` (D5): the file, else stdin when `stdin`, else empty. At most `BODY_MAX + 1` bytes are read; a
/// larger body is `BodyTooLarge`.
fn body_of(file: Option<&Path>, stdin: bool, input: &mut dyn Read) -> anyhow::Result<String> {
    let cap = BODY_MAX as u64 + 1;
    let mut buf = Vec::new();
    let (what, r) = match file {
        Some(p) => (esc(&p.to_string_lossy()), std::fs::File::open(p).and_then(|f| f.take(cap).read_to_end(&mut buf))),
        None if stdin => ("stdin".to_string(), input.take(cap).read_to_end(&mut buf)),
        None => return Ok(String::new()),
    };
    r.map_err(|e| anyhow!("zygo mail send: cannot read {what}: {}", esc(&e.to_string())))?;
    if buf.len() > BODY_MAX {
        return Err(MailError::BodyTooLarge.into());
    }
    String::from_utf8(buf).map_err(|_| anyhow!("zygo mail send: the body is not UTF-8"))
}

#[cfg(all(test, unix))]
mod tests {
    use super::verb;
    use crate::cmd::UsageError;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    /// M§8, O14: the slash form lists only; any other args are a usage error and read nothing.
    #[test]
    fn slash_takes_no_send_or_read_text() {
        let d = tempfile::TempDir::new().unwrap();
        let mut c = crate::cmd::compact::tests::ctx(d.path(), None);
        c.slash = true;
        for a in [&["send", "bob", "hi"][..], &["read"][..], &["ls", "a", "b"][..], &["bob"][..]] {
            let e = verb(&c, &v(a)).unwrap_err();
            assert!(e.downcast_ref::<UsageError>().is_some(), "{a:?}");
            assert_eq!(e.to_string(), "usage: /zygo:mail [ls [<name>]]", "{a:?}");
        }
    }

    /// M2: the slash checkout lookup has the 2 s bound of `admin::status`, so `/zygo:mail` fits the 4.5 s hook bound.
    #[test]
    fn slash_git_bound_is_that_of_workspace_status() {
        assert_eq!(super::SLASH_GIT_BOUND, std::time::Duration::from_secs(2));
        assert!(super::SLASH_GIT_BOUND < zygo_workspace::up::GIT_BOUND);
    }

    /// M§13 #7: a send is seen within 1 s, so the CLI poll is at most 1 s. Nothing waits.
    #[test]
    fn watch_poll_is_at_most_1s() {
        assert!(super::WATCH_POLL <= std::time::Duration::from_secs(1));
    }

    /// MS-18, MS-23: `sync_env` keeps the paths and the default secret-pass policy.
    #[test]
    fn sync_env_keeps_paths_and_default_policy() {
        // U3
        let p = zygo_core::paths::Paths::from_env();
        let e = super::sync_env(p.clone());
        assert_eq!(e.paths, p);
        assert_eq!(e.secret_policy, zygo_redact::secret::DeadlinePolicy::default());
    }

    /// MS-18 review round 2 F2: the spawner of `sync_env`, which `zygo mail watch` (and send and sync) use, is the
    /// child `<zygo> mail sync --ws-id <id> --background` of this binary, by the binary rule of `ws run`.
    #[test]
    fn production_spawner_starts_mail_sync_of_the_workspace() {
        let sp = super::production_spawner();
        let zygo = super::super::member::zygo_binary(&std::env::current_exe().and_then(std::fs::canonicalize));
        assert_eq!(sp.zygo, zygo);
        let cmd = sp.command("ws-1");
        assert_eq!(cmd.get_program(), zygo.as_os_str());
        let args: Vec<&std::ffi::OsStr> = cmd.get_args().collect();
        assert_eq!(args, ["mail", "sync", "--ws-id", "ws-1", "--background"]);
    }

    /// D2, D4 (review round 1, T1): a CLI sync that finds the lock held after the wait prints `BUSY_LINE` and exits 1.
    #[test]
    fn busy_is_the_busy_line_and_exit_1() {
        use zygo_mail_sync::sync::{Mode, SyncError};
        let mut err = Vec::new();
        super::print_error(&SyncError::Busy, "app", &mut err);
        assert_eq!(String::from_utf8(err).unwrap(), format!("{}\n", super::BUSY_LINE));
        assert_eq!(super::BUSY_LINE, "zygo: another mail sync of this workspace holds the lock; try again");
        assert_eq!(SyncError::Busy.exit_code(Mode::Cli), 1);
    }

    /// D7, C6 (review round 1, F3): a panic in a scoped thread panics again on the main thread; the hook body writes
    /// one `errors.log` line for both.
    #[test]
    fn panic_line_is_written_at_most_once() {
        let d = tempfile::TempDir::new().unwrap();
        let data = d.path().join("data");
        let cache = d.path().join("cache");
        let paths = zygo_core::paths::Paths {
            config_file: d.path().join("config.toml"),
            sessions_dir: cache.join("sessions"),
            marketplaces_dir: cache.join("marketplaces"),
            plugin_store: data.join("plugins"),
            approvals_file: data.join("approvals.toml"),
            usage_db: data.join("usage.db"),
            cache_dir: cache,
            data_dir: data,
        };
        let store = zygo_workspace::state::Store::open(&paths, "0123456789abcdef");
        let written = std::sync::atomic::AtomicBool::new(false);
        super::panic_line(Some(&store), &written);
        super::panic_line(Some(&store), &written);
        let log = std::fs::read_to_string(store.dir().join("errors.log")).unwrap();
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.ends_with(" mail sync: stopped: panic\n"), "{log}");
    }

    /// FX-13 review R1-3 (F4): `zygo mail send` labels its lines, wakes and names refused targets from the state that
    /// `send` read under `mail/lock`, not from the older read of the command.
    #[test]
    fn send_labels_and_wakes_from_the_read_under_the_lock() {
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, SystemTime};
        use zygo_config::{Config, MailConfig};
        use zygo_core::paths::Paths;
        use zygo_core::Agent;
        use zygo_workspace::mail::{mail_dir, store as mail_store, Message};
        use zygo_workspace::state::{MemberRecord, Phase, Workspace};

        type Seen = Arc<Mutex<Vec<Vec<(String, Option<String>)>>>>;
        /// The wake seam: records each woken key with its name in the state the wake is given.
        struct Rec(Seen);
        impl zygo_mail_sync::env::Wake for Rec {
            fn wake(&self, _: &Paths, w: &Workspace, keys: &[String], _: &MailConfig, _: SystemTime) {
                let names = keys.iter().map(|k| (k.clone(), w.members.get(k).and_then(|m| m.name.clone()))).collect();
                self.0.lock().unwrap().push(names);
            }
        }

        const ID: &str = "0123456789abcdef";
        let d = tempfile::TempDir::new().unwrap();
        let data = d.path().join("data");
        let cache = d.path().join("cache");
        let paths = Paths {
            config_file: d.path().join("config.toml"),
            sessions_dir: cache.join("sessions"),
            marketplaces_dir: cache.join("marketplaces"),
            plugin_store: data.join("plugins"),
            approvals_file: data.join("approvals.toml"),
            usage_db: data.join("usage.db"),
            cache_dir: cache,
            data_dir: data,
        };
        let named = |n: &str| MemberRecord { name: Some(n.into()), ..MemberRecord::new("claude-code".parse::<Agent>().unwrap()) };
        let store = zygo_workspace::state::Store::open(&paths, ID);
        let s5 = Duration::from_secs(5);
        store
            .update(s5, &mut |w| {
                w.name = "app".into();
                w.tmux_session = "zygo-app".into();
                w.phase = Phase::Up;
                w.members.insert("kaaaaaaaa".into(), named("lead"));
                w.members.insert("kbbbbbbbb".into(), named("bob"));
                Ok(())
            })
            .unwrap();
        // The command's read; then `bob` becomes `robert` and `carol` joins, with one unread message (full at 1).
        let stale: Workspace = store.read().unwrap().unwrap();
        store
            .update(s5, &mut |w| {
                w.members.insert("kbbbbbbbb".into(), named("robert"));
                w.members.insert("kcccccccc".into(), named("carol"));
                Ok(())
            })
            .unwrap();
        let m = Message::new("cli", "carol", "s", "b", SystemTime::now()).unwrap();
        mail_store::deliver(&mail_dir(&paths, ID), "kcccccccc", "carol", &m, 500).unwrap();
        let mut cfg = Config::default();
        cfg.mail.max_unread = 1;

        let seen: Seen = Arc::default();
        let mut env = super::sync_env(paths.clone());
        env.wake = Box::new(Rec(Arc::clone(&seen)));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = super::send_cli(&env, &stale, Some("kaaaaaaaa"), "all", "s", "b", &cfg, &mut out, &mut err);
        let (out, err) = (String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap());
        assert_eq!(code, 1, "{err}");
        let ids = mail_store::list(&mail_dir(&paths, ID), "kbbbbbbbb").unwrap();
        assert_eq!(ids.len(), 1);
        assert_eq!(out, format!("sent {} to robert\n", ids[0].id));
        assert_eq!(*seen.lock().unwrap(), vec![vec![("kbbbbbbbb".to_string(), Some("robert".to_string()))]]);
        assert!(err.ends_with("; to kcccccccc (carol)\n"), "{err}");
        assert_eq!(err.lines().count(), 1, "{err}");
    }
}

#[cfg(all(test, windows))]
mod op5_slash_mail {
    use super::verb;
    use crate::cmd::UsageError;

    #[test]
    fn op5_slash_mail() {
        let d = tempfile::TempDir::new().unwrap();
        let mut c = crate::cmd::compact::tests::ctx(d.path(), None);
        c.slash = true;
        let e = verb(&c, &[]).unwrap_err();
        assert!(e.downcast_ref::<UsageError>().is_some());
        assert_eq!(e.to_string(), "workspaces need tmux; run zygo in WSL");
    }
}
