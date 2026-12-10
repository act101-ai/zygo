//! zygo mail send|read|ls|watch and /zygo:mail (M§8; owner: nodes ML-12, ML-13); the command-start mail sweep (M§5, AU71);
//! zygo mail sync (mail sync design S§8.1-S§8.3; owner: node MS-17). The mail and mail sync are the plugin `zygo-mail`'s
//! (PH-21, PH-22); the core keeps the command line, the workspace lookup, the poll of `watch`, the confirmation of a
//! launch-made state (E AU13), the panic line of the hidden child form and the hidden wake.

use std::ffi::OsStr;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{anyhow, bail};
use clap::{Args, Subcommand};
use zygo_config::{Config, MailConfig};
use zygo_core::esc;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_hooks::mail_sync::{trigger, ChildSpawner, Env, Spawner, SyncPaths, SystemClock};
use zygo_plugin_host::session::SessionOpts;
use zygo_plugin_host::{Call, ExecCall, ExecFn, Form, Outcome, Point, ProcessOutput, Reply};
use zygo_workspace::identity::{valid_ws_id, workspace_id};
use zygo_workspace::mail::sync_for_workspace;
use zygo_workspace::mail::{mail_dir, store, MailError, BODY_MAX};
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
                // A value with `@` is resolved by the plugin (S§7.2).
                (Some(n), _) => args.extend(["name".to_string(), n.clone(), n]),
                (None, Some(k)) => args.extend(["key".to_string(), k]),
                (None, None) => return finish(Err(UsageError("zygo mail read: no member for this pane; pass --name".into()).into())),
            };
            args.push(max.to_string());
            match mail_verb(&paths, None, args, Form::Cli, None, false) {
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
                (Some(n), _) => {
                    match verb_result(mail_verb(&paths, None, vec!["key".into(), ws.id.clone(), n, "watch".into()], Form::Cli, None, false)) {
                        Ok(k) => k,
                        Err(e) => return finish(Err(e)),
                    }
                }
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
            let code = send_cli(&SendEnv::production(paths.clone()), &ws, pane.as_deref(), &to, &subject, &body, &cfg, &mut o, &mut e);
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

/// `zygo mail send` after the body is read (M§8; mail sync design S§7.2, S§8.1 row 1, S§8.6 "At send"): the plugin's
/// send (PH-21, PH-22). Its `sent` and refused lines use the state its send read under `mail/lock` (M§5 P1). A `to`
/// with `@` is the plugin's S§7.2 send: a remote address goes through the S§7.2 rules and the send-time secret pass
/// into the outbox, and the plugin asks for one sync child with no gap. The plugin's program starts are taken here
/// (`wake_recorder`): after the call, each wake (`zygo mail wake`) is `wake` with the state as it is after the send,
/// and each sync child is `spawner` (a child that does not start is one `errors.log` line `mail send: <text>`). The
/// lines go to `out` and `err`; the result is the exit code.
#[allow(clippy::too_many_arguments)]
pub fn send_cli(
    env: &SendEnv,
    ws: &Workspace,
    pane: Option<&str>,
    to: &str,
    subject: &str,
    body: &str,
    cfg: &Config,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let (paths, wake, spawner) = (&env.paths, &env.wake, &env.spawner);
    let now = env.clock.as_ref().map_or_else(SystemTime::now, |c| c());
    let starts = Starts::default();
    let args = vec!["send".to_string(), ws.id.clone(), pane.unwrap_or("-").to_string(), to.to_string(), subject.to_string(), body.to_string()];
    let opts = SessionOpts {
        exec_seam: Some(wake_recorder(starts.clone())),
        clock: env.clock.clone(),
        secret_policy: env.secret_policy.clone(),
        ..Default::default()
    };
    let o = match plugin_verb(paths, None, args, Form::Cli, opts) {
        Ok(o) => o,
        Err(e) => {
            let _ = writeln!(err, "{e}");
            return 1;
        }
    };
    let _ = out.write_all(o.stdout.as_bytes());
    for (id, keys) in starts.woke.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
        if let Ok(Some(w)) = Store::open(paths, &id).read() {
            wake(paths, &w, &keys, &cfg.mail, now);
        }
    }
    for id in starts.synced.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
        if let Err(e) = spawner.spawn_sync(&id) {
            Store::open(paths, &id).log_error(&format!("mail send: cannot start the mail sync child: {e}"));
        }
    }
    let _ = err.write_all(o.stderr.as_bytes());
    o.code
}

/// The seams of [`send_cli`] (S§18, S-C9): the paths, the wake after a local send, the start of the sync child after a
/// remote send, and the clock and the secret-pass policy of the plugin (`None`: the system clock and the default
/// policy).
pub struct SendEnv {
    pub paths: Paths,
    /// The wake of the keys of a local send with the state after the send and the send time (the clock's).
    pub wake: Box<dyn Fn(&Paths, &Workspace, &[String], &MailConfig, SystemTime)>,
    pub spawner: Box<dyn Spawner>,
    pub clock: Option<zygo_plugin_host::Clock>,
    pub secret_policy: Option<zygo_redact::secret::DeadlinePolicy>,
}

impl SendEnv {
    /// The production seams of `paths`: the tmux wake (M§7.3), the `<zygo> mail sync --ws-id <id> --background`
    /// child of this binary, the system clock and the default policy.
    pub fn production(paths: Paths) -> SendEnv {
        SendEnv {
            paths,
            wake: Box::new(|p: &Paths, w: &Workspace, keys: &[String], c: &MailConfig, _: SystemTime| {
                zygo_workspace::mail::wake::after_send(p, w, &tmux_program(), keys, c)
            }),
            spawner: Box::new(production_spawner()),
            clock: None,
            secret_policy: None,
        }
    }
}

/// The program starts of the plugin in a `zygo mail send` call, done by the caller after the call.
#[derive(Clone, Default)]
struct Starts {
    /// Each `zygo mail wake --ws-id <id> <keys>`.
    woke: Arc<Mutex<Vec<(String, Vec<String>)>>>,
    /// Each detached `zygo mail sync --ws-id <id> --background`.
    synced: Arc<Mutex<Vec<String>>>,
}

/// The line when the plugin `zygo-mail` of the default set is not loaded (PH-21).
const NO_PLUGIN: &str = "zygo mail: the plugin zygo-mail is not loaded; zygo plugins shows the plugins of the default set";

/// The output of the plugin's verb `mail`.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerbOut {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

/// The verb `mail` of the plugin `zygo-mail` (PH-21; the protocol of `plugins/zygo-mail/src/verb.rs`), in the form
/// `form`, with the plugins of the session `session_dir` (else of `ZYGO_SESSION`, else of the user config). `seam`
/// takes the plugin's program starts (the wake, the sync child). `cli`: the plugin runs in CLI mode with zygo's stdin,
/// stdout and stderr (D42; `zygo mail sync`). The verb is called whatever the toggle `mail`: the verb is a core verb,
/// which no toggle turns off (HC§6.3). `Err`: the line when the plugin is not loaded or faults.
fn mail_verb(
    paths: &Paths,
    session_dir: Option<&SessionDir>,
    args: Vec<String>,
    form: Form,
    seam: Option<ExecFn>,
    cli: bool,
) -> Result<VerbOut, String> {
    plugin_verb(paths, session_dir, args, form, SessionOpts { exec_seam: seam, cli, ..Default::default() })
}

/// [`mail_verb`] with the session options `opts` (a test seam: the clock and the secret-pass policy of the plugin;
/// S-C9).
#[doc(hidden)]
pub fn plugin_verb(paths: &Paths, session_dir: Option<&SessionDir>, args: Vec<String>, form: Form, opts: SessionOpts) -> Result<VerbOut, String> {
    let from_env = SessionDir::from_env();
    let sd = session_dir.or(from_env.as_ref());
    // The session's set first; a session whose set has no `zygo-mail` (a launch before PH-21) falls back to the
    // selection of the user config, as outside a session.
    let mut tries = vec![sd];
    if sd.is_some() {
        tries.push(None);
    }
    for sd in tries {
        let opts = opts.clone();
        let Some(plugins) = super::plugin_verbs::open_with(paths, sd, &|| super::plugin_verbs::local_merged(paths), opts) else { continue };
        let (mut session, _scratch) = plugins.into_parts();
        // D64: the first-party `zygo-mail` only, never a plugin of that name from another source.
        let Some(c) = session.first_party_contribution(Point::Verb, "zygo-mail", "mail") else {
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

/// The seam of the plugin's program starts in a `zygo mail send` call: `zygo mail wake --ws-id <id> <keys>` and the
/// detached `zygo mail sync --ws-id <id> --background` are recorded in `starts`, and the caller does them after the
/// call; no other program starts.
fn wake_recorder(starts: Starts) -> ExecFn {
    Arc::new(move |c: &ExecCall| {
        let ok = ProcessOutput { status: 0, stdout: Vec::new(), stderr: Vec::new() };
        match c.args.as_slice() {
            [m, w, flag, id, keys @ ..] if c.program == "zygo" && m == "mail" && w == "wake" && flag == "--ws-id" => {
                starts.woke.lock().unwrap_or_else(|e| e.into_inner()).push((id.clone(), keys.to_vec()));
                Ok(ok)
            }
            [m, s, flag, id, bg] if c.detached && c.program == "zygo" && m == "mail" && s == "sync" && flag == "--ws-id" && bg == "--background" => {
                starts.synced.lock().unwrap_or_else(|e| e.into_inner()).push(id.clone());
                Ok(ok)
            }
            _ => Err(format!("zygo mail: the plugin may start only zygo mail wake and zygo mail sync here, not {}", esc(&c.program))),
        }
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
            zygo_hooks::mail_sync::sweep_outbox(&sp, keep, now);
        }
    }
}

/// The production seams of the sync step of `zygo mail watch` (S§18; MS-18, MS-23): the system clock and the
/// `<zygo> mail sync --ws-id <id> --background` child of this binary (the binary rule of `ws run`).
pub fn sync_env(paths: Paths) -> Env {
    Env { paths, clock: Box::new(SystemClock), spawner: Box::new(production_spawner()) }
}

/// The spawner of [`sync_env`] and of `zygo mail send` (S§8.1; MS-18 review round 2 F2): `<zygo> mail sync --ws-id
/// <id> --background`, where `<zygo>` is this binary by the binary rule of `ws run`.
fn production_spawner() -> ChildSpawner {
    ChildSpawner { zygo: super::member::zygo_binary(&std::env::current_exe().and_then(std::fs::canonicalize)) }
}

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
    // The sync is the plugin's, in CLI mode: the question of `--drop-host` and the lines are on the terminal.
    let mut args = vec!["sync".to_string(), ws.id.clone()];
    if a.prune {
        args.push("--prune".into());
    }
    if a.take_host {
        args.push("--take-host".into());
    }
    if a.new_identity {
        args.push("--new-identity".into());
    }
    if let Some(h) = &a.drop_host {
        args.extend(["--drop-host".to_string(), h.clone()]);
    }
    if a.yes {
        args.push("--yes".into());
    }
    match mail_verb(&paths, None, args, Form::Cli, None, true) {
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

/// `zygo mail sync --ws-id <id> --background` (S§8.1 child row, S§8.3; AU44, D7): one `Mode::Child` sync of the
/// plugin that prints nothing on any path. A panic prints nothing either: the hook in place first writes the one
/// `errors.log` line `mail sync: stopped: panic` (C6, S-C2) when `ws_id` is a workspace id whose state folder is a real
/// folder, else nothing; a fault of the plugin (the panic of the moved sync code) writes that line too. An id that
/// fails `valid_ws_id` stops at the gate (check `workspace`): exit 0, nothing written. The exit code is that of
/// `SyncError::exit_code(Mode::Child)`; a plugin that is not loaded or faults gives 1.
fn sync_background(paths: Paths, ws_id: &str) -> i32 {
    let real = valid_ws_id(ws_id) && std::fs::symlink_metadata(paths.workspaces_dir().join(ws_id)).is_ok_and(|m| m.is_dir());
    let store = real.then(|| Store::open(&paths, ws_id));
    std::panic::set_hook(Box::new(move |_| panic_line(store.as_ref(), &PANIC_LOGGED)));
    #[cfg(feature = "test-hooks")]
    if std::env::var_os("ZYGO_TEST_PANIC_SYNC").is_some() {
        panic!("test panic in mail sync --background");
    }
    match mail_verb(&paths, None, vec!["sync-child".into(), ws_id.to_string()], Form::Cli, None, true) {
        Ok(o) => o.code,
        Err(e) => {
            if e != NO_PLUGIN {
                let store = (valid_ws_id(ws_id) && std::fs::symlink_metadata(paths.workspaces_dir().join(ws_id)).is_ok_and(|m| m.is_dir()))
                    .then(|| Store::open(&paths, ws_id));
                panic_line(store.as_ref(), &PANIC_LOGGED);
            }
            1
        }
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

/// `ls` (D3, D4; M§8): per member in key order `<key> <name or -> <unread>` and the sync line (S§10.3), or with
/// `name` each new message of the one member it names as `<id> <from> <subject>`; nothing is moved. The lines are the
/// plugin's (PH-21, PH-22); a `name` with `@` is resolved by the plugin (S§7.2).
fn ls_text(paths: &Paths, session_dir: Option<&SessionDir>, ws: &Workspace, name: Option<&str>, form: Form) -> anyhow::Result<String> {
    let args = match name {
        None => vec!["ls".into(), ws.id.clone()],
        Some(n) => vec!["ls".into(), ws.id.clone(), n.to_string(), n.to_string()],
    };
    verb_result(mail_verb(paths, session_dir, args, form, None, false))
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

    /// MS-18: `sync_env` keeps the paths. (The secret-pass policy is the host's `secrets.check` now, PH-22.)
    #[test]
    fn sync_env_keeps_paths() {
        // U3
        let p = zygo_core::paths::Paths::from_env();
        let e = super::sync_env(p.clone());
        assert_eq!(e.paths, p);
    }

    /// MS-18, MS-23: the production seams of `zygo mail send` leave the secret-pass policy and the clock to the plugin
    /// host (PH-22): `None` is the default policy (`DeadlinePolicy::default()`, 200 ms and 50 ms per MiB) and the
    /// system clock, where `SessionOpts` turns `None` into the default (`zygo-plugin-host` `session.rs`).
    #[test]
    fn production_send_env_uses_the_default_secret_policy() {
        let e = super::SendEnv::production(zygo_core::paths::Paths::from_env());
        assert_eq!(e.secret_policy, None);
        assert!(e.clock.is_none());
        let d = zygo_redact::secret::DeadlinePolicy::default();
        assert_eq!((d.base, d.per_mib, d.expire_after_scans), (std::time::Duration::from_millis(200), std::time::Duration::from_millis(50), None));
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
        /// The spawn seam: no sync child in this test.
        struct NoChild;
        impl zygo_hooks::mail_sync::Spawner for NoChild {
            fn spawn_sync(&self, _: &str) -> std::io::Result<()> {
                Err(std::io::Error::other("no child in this test"))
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
        // PH-22: `send` runs in the plugin zygo-mail, which reads the user config, so the home holds the default set
        // and the config file holds the limit of `cfg` below.
        std::fs::write(&paths.config_file, "[mail]\nmax_unread = 1\n").unwrap();
        zygo_plugins::testing::install_default_set(&paths).unwrap();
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
        let rec = Arc::clone(&seen);
        let mut env = super::SendEnv::production(paths.clone());
        // The wake seam: records each woken key with its name in the state the wake is given.
        env.wake = Box::new(move |_: &Paths, w: &Workspace, keys: &[String], _: &MailConfig, _: SystemTime| {
            let names = keys.iter().map(|k| (k.clone(), w.members.get(k).and_then(|m| m.name.clone()))).collect();
            rec.lock().unwrap().push(names);
        });
        env.spawner = Box::new(NoChild);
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
