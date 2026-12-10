//! The mail tools mail_send, mail_read, mail_list (M§8, M§8a item 2, M§9).

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use serde_json::{json, Value};
use zygo_config::MailConfig;
use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_core::session_view::{Member, SessionView};
use zygo_plugin_host::session::{Session, SessionOpts};
use zygo_plugin_host::{Call, ConfigScope, Contribution, CoreConfig, ExecCall, ExecFn, Outcome, Point, ProcessOutput, Reply};
use zygo_redact::DeadlinePolicy;
use zygo_workspace::state::{Store, Workspace};

use crate::tool::{McpCtx, Tool, ToolDef, ToolError};

/// The last sentence of each mail tool description (M§8a item 2).
pub const NO_POLL: &str = "Do not poll; zygo wakes you when mail arrives.";
/// The last sentence of each mail tool description for a direct member (automatic enlistment E§5.7), in place of
/// [`NO_POLL`]: it has no pane, so zygo cannot wake it.
pub const NO_WAKE: &str = "Do not poll in a loop.";

/// The send time: `SystemTime::now` in `tools`, a fixed time in the tests.
#[doc(hidden)]
pub type Clock = Arc<dyn Fn() -> SystemTime + Send + Sync>;
/// The wake after a send (M§7.3) with the keys sent to: a recorder in the tests (the plugin's `zygo mail wake` in
/// `tools`).
#[doc(hidden)]
pub type Waker = Arc<dyn Fn(&Paths, &Workspace, &[String], &MailConfig) + Send + Sync>;

/// S§8.1, S-C9: the start of the sync child of a workspace after a send to `<name>@<host>`: a recorder in the tests
/// (the plugin's `spawn.start` of `zygo mail sync --ws-id <id> --background` in `tools`).
#[doc(hidden)]
pub trait Spawner: Send + Sync {
    fn spawn_sync(&self, ws_id: &str) -> std::io::Result<()>;
}

/// The three mail tools of the plugin `zygo-mail` (PH-21, PH-22), only for a workspace member with mail on (A1,
/// AU58). The user config gives `[mail]`; a config that cannot be loaded lists no tool. The wake after a send is the
/// plugin's `zygo mail wake` and the sync child after a remote send is its `zygo mail sync --background` (children of
/// this binary).
pub fn tools(ctx: &McpCtx) -> Vec<Box<dyn Tool>> {
    if gate(ctx).is_none() {
        return Vec::new();
    }
    let paths = Paths::from_env();
    let Ok(merged) = zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }) else {
        return Vec::new();
    };
    open(ctx, paths, merged.config.mail, None, None, None)
}

/// `tools` with the paths, the `[mail]` config, the clock and the waker given; the sync child starts as in
/// production (`<zygo_program()> mail sync --ws-id <id> --background`, MS-19 D6).
#[doc(hidden)]
pub fn tools_with(ctx: &McpCtx, paths: Paths, cfg: MailConfig, clock: Clock, wake: Waker) -> Vec<Box<dyn Tool>> {
    tools_with_sync(ctx, paths, cfg, clock, wake, Box::new(ChildStart { zygo: zygo_program() }), DeadlinePolicy::default())
}

/// The production start of the sync child in a test seam: `<zygo> mail sync --ws-id <id> --background`, detached
/// (`zygo_plugin_host` `spawn.start`: no wait, stdin and output to the null device, a new session, cwd `/`).
struct ChildStart {
    zygo: PathBuf,
}

impl ChildStart {
    /// The command of the child: stdin, stdout and stderr to the null device, on unix in `/` and in a new session.
    fn command(&self, ws_id: &str) -> std::process::Command {
        let mut cmd = std::process::Command::new(&self.zygo);
        cmd.args(["mail", "sync", "--ws-id", ws_id, "--background"]);
        cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.current_dir("/");
            // SAFETY: the closure runs in the child between fork and exec and calls only `setsid`, which is
            // async-signal-safe; it allocates nothing.
            unsafe {
                cmd.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
            }
        }
        cmd
    }
}

impl Spawner for ChildStart {
    fn spawn_sync(&self, ws_id: &str) -> std::io::Result<()> {
        let mut child = self.command(ws_id).spawn()?;
        std::thread::Builder::new().name("zygo-sync-reap".into()).spawn(move || {
            let _ = child.wait();
        })?;
        Ok(())
    }
}

/// `tools_with` with the spawn of the sync child and the deadline policy of the send-time secret pass given
/// (mail sync design S§8.1, S§8.6).
#[doc(hidden)]
pub fn tools_with_sync(
    ctx: &McpCtx,
    paths: Paths,
    cfg: MailConfig,
    clock: Clock,
    wake: Waker,
    spawner: Box<dyn Spawner>,
    secret_policy: DeadlinePolicy,
) -> Vec<Box<dyn Tool>> {
    let seam = test_seam(paths.clone(), cfg.clone(), wake, spawner);
    open(ctx, paths, cfg, Some(clock), Some(seam), Some(secret_policy))
}

/// The test seam of the plugin's program starts (D49): `zygo mail wake --ws-id <id> <keys>` calls `wake` with the
/// state of the workspace as it is after the send (the state the send read under `mail/lock`, M§5 P1); the detached
/// `zygo mail sync --ws-id <id> --background` calls `spawner` (its error text is the plugin's); no other program
/// starts.
fn test_seam(paths: Paths, cfg: MailConfig, wake: Waker, spawner: Box<dyn Spawner>) -> ExecFn {
    Arc::new(move |c: &ExecCall| {
        let ok = ProcessOutput { status: 0, stdout: Vec::new(), stderr: Vec::new() };
        match c.args.as_slice() {
            [mail, w, flag, id, keys @ ..] if c.program == "zygo" && mail == "mail" && w == "wake" && flag == "--ws-id" => {
                if let Ok(Some(ws)) = Store::open(&paths, id).read() {
                    wake(&paths, &ws, keys, &cfg);
                }
                Ok(ok)
            }
            [mail, s, flag, id, bg]
                if c.detached && c.program == "zygo" && mail == "mail" && s == "sync" && flag == "--ws-id" && bg == "--background" =>
            {
                spawner.spawn_sync(id).map(|()| ok).map_err(|e| e.to_string())
            }
            _ => Err(format!("{} {:?}: not a program of the test seam", c.program, c.args)),
        }
    })
}

/// The tools of the plugin `zygo-mail` of the session's plugins for the member of `ctx`: none outside a member, with
/// no `plugins.json`, without the plugin, or when its tool list fails (one stderr line).
fn open(
    ctx: &McpCtx,
    paths: Paths,
    cfg: MailConfig,
    clock: Option<Clock>,
    exec_seam: Option<ExecFn>,
    secret_policy: Option<DeadlinePolicy>,
) -> Vec<Box<dyn Tool>> {
    if gate(ctx).is_none() {
        return Vec::new();
    }
    let Some(dir) = ctx.session_dir.as_ref() else { return Vec::new() };
    if !ActiveSet::load(dir).is_some_and(|s| s.plugins.iter().any(|p| p.name == PLUGIN)) {
        return Vec::new();
    }
    let mail_cfg = cfg;
    let loader = zygo_plugin_host::session::config_loader(&paths, None);
    // Today's sources: `[mail]` of the session scope is the config the tools got at their start (`max_unread`); the
    // user scope is the user config of each call (mail sync, MS-19 D2: a config that does not load refuses an
    // addressed send; `[redaction]` of the send-time secret pass, S§8.6).
    let core_config: CoreConfig = Arc::new(move |name: &str, scope: ConfigScope| match (name, scope) {
        ("mail", ConfigScope::Session) => zygo_plugin_host::session::section_text(&mail_cfg).map(Some),
        _ => loader(name, ConfigScope::User),
    });
    let idle = Some(crate::idle::core_idle(paths.sessions_dir.clone()));
    let opts = SessionOpts { clock, core_config: Some(core_config), exec_seam, secret_policy, idle, ..Default::default() };
    let mut session = Session::open_with(dir, &paths, super::plugin::git_builder(), opts);
    // D64: the first-party plugin only, never a plugin of that name from another source.
    if !session.is_first_party(PLUGIN) {
        return Vec::new();
    }
    let contributions: Vec<Contribution> = session.contributions(Point::Tool, &|_| true).into_iter().filter(|c| c.plugin == PLUGIN).collect();
    let Some(first) = contributions.first().cloned() else { return Vec::new() };
    let defs = match session.call(&first, Call::ToolList) {
        Outcome::Contributed(Reply::Tools(defs)) => defs,
        _ => {
            let _ = writeln!(std::io::stderr().lock(), "zygo mcp: plugin {PLUGIN}: tool list failed; its tools are not listed");
            return Vec::new();
        }
    };
    let m = Arc::new(Mail { pool: Arc::new(Mutex::new(session)) });
    let mut v: Vec<Box<dyn Tool>> = Vec::new();
    for c in contributions {
        let Some(d) = defs.iter().find(|d| d.name == c.name) else { continue };
        let Ok(input_schema) = serde_json::from_str::<Value>(&d.input_schema) else { continue };
        let def = ToolDef { name: c.name.clone(), description: d.description.clone(), input_schema };
        v.push(Box::new(MailTool { mail: Arc::clone(&m), contribution: c, def }));
    }
    v
}

/// The plugin of the mail tools.
const PLUGIN: &str = "zygo-mail";

/// The member marker when `[features] mail` is on, the session view reads, has `mail` on and has a marker (A1).
fn gate(ctx: &McpCtx) -> Option<Member> {
    if !ctx.features.mail {
        return None;
    }
    let view = SessionView::load(ctx.session_dir.as_ref()?).ok()?;
    if !view.mail {
        return None;
    }
    view.workspace.map(|w| w.member)
}

/// The zygo program that starts the sync child: the current executable (`zygo mcp`), canonical when `canonicalize`
/// succeeds, else the `current_exe` path as it is. The path is empty only when `current_exe` fails; a start of that
/// path then fails with one `errors.log` line (MS-19 D6).
fn zygo_program() -> PathBuf {
    match std::env::current_exe() {
        Ok(p) => std::fs::canonicalize(&p).unwrap_or(p),
        Err(_) => PathBuf::new(),
    }
}

struct Mail {
    /// The session of the plugin `zygo-mail`.
    pool: Arc<Mutex<Session>>,
}

impl Mail {
    /// The plugin's call of the tool of `c` with `args`. A reply is the parsed JSON of the plugin's text (D49: the
    /// wire text is the same); an error that starts with `Invalid params: ` is invalid params with the rest of the
    /// text, as today; a fault names the plugin (PH§6.5).
    fn plugin_call(&self, c: &Contribution, args: &Value) -> Result<Value, ToolError> {
        let mut session = self.pool.lock().unwrap_or_else(|e| e.into_inner());
        if session.is_off(PLUGIN) {
            return Err(ToolError::Failed(format!("plugin {PLUGIN} off: faults; tool {} has no result", c.name)));
        }
        match session.call(c, Call::ToolCall { args: args.to_string() }) {
            Outcome::Contributed(Reply::ToolResult(r)) if r.is_error => match r.text.strip_prefix(INVALID) {
                Some(rest) => Err(ToolError::InvalidParams(rest.to_string())),
                None => Err(ToolError::Failed(r.text)),
            },
            Outcome::Contributed(Reply::ToolResult(r)) => Ok(serde_json::from_str(&r.text).unwrap_or(Value::String(r.text))),
            Outcome::Contributed(_) => Err(ToolError::Failed(format!("plugin {PLUGIN}: tool {}: not a tool result", c.name))),
            Outcome::Absent(kind) => Err(ToolError::Failed(format!("plugin {PLUGIN}: tool {}: {}; no result", c.name, kind.as_str()))),
        }
    }
}

/// The marker of an argument error in a reply of the plugin.
const INVALID: &str = "Invalid params: ";

fn def(direct: bool, name: &str, text: &str, input_schema: Value) -> ToolDef {
    let end = if direct { NO_WAKE } else { NO_POLL };
    ToolDef { name: name.into(), description: format!("{text}{end}"), input_schema }
}

/// The definitions of the row, with no session (FM§6.15). `direct` (a direct member) changes only the end of each
/// description: [`NO_WAKE`] in place of [`NO_POLL`].
pub fn defs(direct: bool) -> Vec<ToolDef> {
    vec![send_def(direct), read_def(direct), list_def(direct)]
}

fn send_def(direct: bool) -> ToolDef {
    def(
        direct,
        "mail_send",
        "Send mail to members of this workspace. to is a member name, a pane key, or all (every other member). To a member on another machine, use `<name>@<host>`. Returns the message ids. ",
        json!({"type":"object","properties":{"to":{"type":"string"},"subject":{"type":"string"},"body":{"type":"string"}},"required":["to","subject","body"],"additionalProperties":false}),
    )
}

fn read_def(direct: bool) -> ToolDef {
    def(
        direct,
        "mail_read",
        "Read your new mail, oldest first: at most max messages (default 10). The messages returned are marked read. ",
        json!({"type":"object","properties":{"max":{"type":"integer","minimum":1}},"additionalProperties":false}),
    )
}

fn list_def(direct: bool) -> ToolDef {
    def(
        direct,
        "mail_list",
        "Show the count and the subjects of your unread mail, and the current members of this workspace, without marking anything read. ",
        json!({"type":"object","additionalProperties":false}),
    )
}

/// One mail tool of the plugin.
struct MailTool {
    mail: Arc<Mail>,
    contribution: Contribution,
    def: ToolDef,
}

impl Tool for MailTool {
    fn def(&self) -> ToolDef {
        self.def.clone()
    }

    fn call(&self, args: Value) -> Result<Value, ToolError> {
        // The sends to `<name>@<host>` and the `remote` field of `mail_list` are the plugin's (PH-22).
        self.mail.plugin_call(&self.contribution, &args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MS-19 review F2: in the test process `zygo_program` is the canonical current executable.
    #[test]
    fn zygo_program_is_the_canonical_current_exe() {
        let want = std::env::current_exe().expect("current_exe").canonicalize().expect("canonicalize");
        assert_eq!(zygo_program(), want);
    }

    /// MS-19 review F2: the spawner of `tools_with` starts `<zygo_program()> mail sync --ws-id <id> --background`.
    #[test]
    fn production_spawner_starts_mail_sync_of_the_workspace() {
        let sp = ChildStart { zygo: zygo_program() };
        assert_eq!(sp.zygo, zygo_program());
        let cmd = sp.command("ws-1");
        assert_eq!(cmd.get_program(), zygo_program().as_os_str());
        let args: Vec<&std::ffi::OsStr> = cmd.get_args().collect();
        assert_eq!(args, ["mail", "sync", "--ws-id", "ws-1", "--background"]);
    }
}
