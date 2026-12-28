//! `/zygo:mail` and the command-start mail sweep (M§5, AU71). The verb `mail` is the plugin `zygo-mail`'s (PH-21, PH-22,
//! D5): `zygo mail send|read|ls|watch|sync` is its command line (`clear`, `pair` and `unpair` are core), reached through
//! the plugin verb fallback (`plugin_verbs::run_code`) in CLI mode, and the hidden sync child is its start. The core keeps the slash form
//! `/zygo:mail [ls [<name>]]` (its workspace lookup and its call of the plugin's `ls` entry) and the sweep.

use std::ffi::OsStr;
use std::path::Path;
use std::time::{Duration, SystemTime};

use anyhow::{anyhow, bail};
use zygo_core::esc;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_hooks::mail_sync::SyncPaths;
use zygo_plugin_host::session::SessionOpts;
use zygo_plugin_host::{Call, Form, Outcome, Point, Reply};
use zygo_workspace::identity::{valid_ws_id, workspace_id};
use zygo_workspace::mail::{mail_dir, store, MAIL_LOCK_WAIT};
use zygo_workspace::state::{Store, Workspace};
use zygo_workspace::up::{find_checkout, GIT_BOUND};

use super::verbs::VerbCtx;
use super::{cwd_error, op5, user_config, UsageError};

pub(super) const VERB: &str = "mail";

/// The line when neither `ZYGO_WORKSPACE` nor the checkout of the current folder names a workspace: the text of
/// `zygo workspace`, with the `zygo: ` prefix of every mail CLI error line (FX-28 step 10; the slash form gives the
/// same line, N42).
const NO_WORKSPACE: &str = "zygo: no workspace for this session or folder";

/// The git bound of the `/zygo:mail` checkout lookup: the bound of `admin::status`, so `/zygo:mail` fits the 4.5 s
/// hook bound as `/zygo:workspace` does (`crates/zygo-workspace/src/admin.rs:29-30`, W§12).
const SLASH_GIT_BOUND: Duration = Duration::from_secs(2);
const _: () = assert!(SLASH_GIT_BOUND.as_millis() < GIT_BOUND.as_millis());

/// The time of a slash call of the plugin's verb outside the prompt hook (its 4.5 s bound, `HOOK_DEADLINE`).
const SLASH_BOUND: Duration = Duration::from_millis(4500);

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

/// The entry `args` of the verb `mail` of the plugin `zygo-mail` (PH-21; the protocol of
/// `plugins/zygo-mail/src/verb.rs`), in the form `form`, with the plugins of the session `session_dir` (else of
/// `ZYGO_SESSION`, else of the user config). The verb is called whatever the toggle `mail`: the verb is a core verb,
/// which no toggle turns off (HC§6.3). `Err`: the line when the plugin is not loaded or faults.
fn mail_verb(paths: &Paths, session_dir: Option<&SessionDir>, args: Vec<String>, form: Form) -> Result<VerbOut, String> {
    plugin_verb(paths, session_dir, args, form, SessionOpts::default())
}

/// [`mail_verb`] with the session options `opts`: the seam of the tests of the entries of the plugin (the clock, the
/// secret-pass policy and the program starts of the plugin; S-C9, D49). A call in the form `Form::Cli` is the command
/// line of a shell for the plugin (`zygo mail ...`); the entries take another form.
#[doc(hidden)]
pub fn plugin_verb(paths: &Paths, session_dir: Option<&SessionDir>, args: Vec<String>, form: Form, opts: SessionOpts) -> Result<VerbOut, String> {
    match MailPlugin::open(paths, session_dir, opts) {
        Some(mut plugin) => plugin.call(args, form),
        None => Err(NO_PLUGIN.into()),
    }
}

/// The first-party plugin `zygo-mail` with its verb `mail`, opened once for one or more calls.
struct MailPlugin {
    session: zygo_plugin_host::session::Session,
    verb: zygo_plugin_host::Contribution,
    /// The scratch session folder outside a session, which must live as long as the session.
    _scratch: Option<super::plugin_verbs::Scratch>,
}

impl MailPlugin {
    /// The plugins of the session `session_dir` (else of `ZYGO_SESSION`, else of the user config) with the options
    /// `opts`. The session's set first; a session whose set has no `zygo-mail` (a launch before PH-21) falls back to
    /// the selection of the user config, as outside a session. `None` when no set holds the first-party plugin (D64:
    /// never a plugin of that name from another source).
    fn open(paths: &Paths, session_dir: Option<&SessionDir>, opts: SessionOpts) -> Option<MailPlugin> {
        let from_env = SessionDir::from_env();
        let sd = session_dir.or(from_env.as_ref());
        let mut tries = vec![sd];
        if sd.is_some() {
            tries.push(None);
        }
        for sd in tries {
            let opts = opts.clone();
            let Some(plugins) = super::plugin_verbs::open_with(paths, sd, &|| super::plugin_verbs::local_merged(paths), opts) else { continue };
            let (session, _scratch) = plugins.into_parts();
            let Some(verb) = session.first_party_contribution(Point::Verb, "zygo-mail", VERB) else { continue };
            return Some(MailPlugin { session, verb, _scratch });
        }
        None
    }

    /// One call of the verb with `args` in the form `form`. `Err`: the line when the plugin faults.
    fn call(&mut self, args: Vec<String>, form: Form) -> Result<VerbOut, String> {
        match self.session.call_as(&self.verb, Call::Verb { args, tty: false }, form) {
            Outcome::Contributed(Reply::Verb(o)) => Ok(VerbOut { stdout: o.stdout, stderr: o.stderr, code: o.code }),
            Outcome::Contributed(_) => Err("zygo mail: plugin zygo-mail: not a verb reply".into()),
            Outcome::Absent(kind) => Err(format!("zygo mail: plugin zygo-mail: verb fault ({}); no result", kind.as_str())),
        }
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

/// `/zygo:mail [ls [<name>]]` (D2): lists only; any other args are a usage error and read nothing.
pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    op5()?;
    if args.first().is_some_and(|a| a == "pair" || a == "unpair") {
        return Err(anyhow!("Run zygo mail pair or zygo mail unpair in your own terminal."));
    }
    if args == ["pairs"] {
        let cwd = std::env::current_dir().map_err(|e| anyhow!(cwd_error(&e)))?;
        let ws = workspace_of(&ctx.paths, &cwd, std::env::var_os("ZYGO_WORKSPACE").as_deref(), SLASH_GIT_BOUND)?;
        return super::mail_pair::list_for(&ctx.paths, &ws.id);
    }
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

/// `zygo mail clear`: deletes all mail of the workspace of this session or folder; the maildirs and members stay.
pub(super) fn clear(paths: &Paths, args: &[String]) -> anyhow::Result<String> {
    op5()?;
    match args {
        [] => {}
        [h] if h == "--help" || h == "-h" => return Ok("Delete all mail of this workspace; the members stay\n\nUsage: zygo mail clear".into()),
        _ => return Err(UsageError("usage: zygo mail clear".into()).into()),
    }
    let cwd = std::env::current_dir().map_err(|e| anyhow!(cwd_error(&e)))?;
    let ws = workspace_of(paths, &cwd, std::env::var_os("ZYGO_WORKSPACE").as_deref(), GIT_BOUND)?;
    let n = store::clear(&Store::open(paths, &ws.id), MAIL_LOCK_WAIT)?;
    Ok(format!("zygo: cleared {n} messages"))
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
    verb_result(mail_verb(paths, session_dir, args, form))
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
