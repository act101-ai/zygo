//! The mail tools mail_send, mail_read, mail_list (M§8, M§8a item 2, M§9).

use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use serde_json::{json, Map, Value};
use zygo_config::{LoadContext, MailConfig};
use zygo_core::paths::Paths;
use zygo_core::plugin_set::ActiveSet;
use zygo_core::session_view::{Member, SessionView};
use zygo_mail_sync::address::{resolve_to, To};
use zygo_mail_sync::env::{Env, NoSeam, Spawner, SystemClock, TmuxWake};
use zygo_mail_sync::outbox::send_remote_with;
use zygo_mail_sync::public::LsRemote;
use zygo_mail_sync::registry::read_cache;
use zygo_mail_sync::spawn::{trigger, ChildSpawner};
use zygo_mail_sync::state::SyncPaths;
use zygo_plugin_host::session::{Session, SessionOpts};
use zygo_plugin_host::{Call, ConfigScope, Contribution, CoreConfig, ExecCall, ExecFn, Outcome, Point, ProcessOutput, Reply};
use zygo_redact::DeadlinePolicy;
use zygo_workspace::mail;
use zygo_workspace::state::{Phase, Store, Workspace};

use crate::tool::{McpCtx, Tool, ToolDef, ToolError};

/// The last sentence of each mail tool description (M§8a item 2).
pub const NO_POLL: &str = "Do not poll; zygo wakes you when mail arrives.";
/// The last sentence of each mail tool description for a direct member (automatic enlistment E§5.7), in place of
/// [`NO_POLL`]: it has no pane, so zygo cannot wake it.
pub const NO_WAKE: &str = "Do not poll in a loop.";

/// The error of `mail_send` while the workspace stops (M§9, AU86).
const STOPPING: &str = "zygo: workspace is stopping";
/// The error of an addressed send when the config does not load (MS-19 D2; the text of the sync gate line).
const NO_CONFIG: &str = "zygo: mail sync cannot run: the config does not load";

/// The send time: `SystemTime::now` in `tools`, a fixed time in the tests.
#[doc(hidden)]
pub type Clock = Arc<dyn Fn() -> SystemTime + Send + Sync>;
/// The wake after a send (M§7.3) with the keys sent to: a recorder in the tests (the plugin's `zygo mail wake` in
/// `tools`).
#[doc(hidden)]
pub type Waker = Arc<dyn Fn(&Paths, &Workspace, &[String], &MailConfig) + Send + Sync>;

/// The three mail tools of the plugin `zygo-mail` (PH-21), only for a workspace member with mail on (A1, AU58). The
/// user config gives `[mail]`; a config that cannot be loaded lists no tool. The wake after a send is the plugin's
/// `zygo mail wake` (a child of this binary).
pub fn tools(ctx: &McpCtx) -> Vec<Box<dyn Tool>> {
    if gate(ctx).is_none() {
        return Vec::new();
    }
    let paths = Paths::from_env();
    let Ok(merged) = zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }) else {
        return Vec::new();
    };
    open(ctx, paths, merged.config.mail, None, None, Box::new(production_spawner()), DeadlinePolicy::default())
}

/// `tools` with the paths, the `[mail]` config, the clock and the waker given.
#[doc(hidden)]
pub fn tools_with(ctx: &McpCtx, paths: Paths, cfg: MailConfig, clock: Clock, wake: Waker) -> Vec<Box<dyn Tool>> {
    tools_with_sync(ctx, paths, cfg, clock, wake, Box::new(production_spawner()), DeadlinePolicy::default())
}

/// The spawner of `tools_with`: the sync child is `<zygo_program()> mail sync --ws-id <id> --background` (MS-19 D6).
fn production_spawner() -> ChildSpawner {
    ChildSpawner { zygo: zygo_program() }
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
    let seam = wake_seam(paths.clone(), cfg.clone(), wake);
    open(ctx, paths, cfg, Some(clock), Some(seam), spawner, secret_policy)
}

/// The test seam of the plugin's program starts (D49): `zygo mail wake --ws-id <id> <keys>` calls `wake` with the
/// state of the workspace as it is after the send (the state the send read under `mail/lock`, M§5 P1); no other
/// program starts.
fn wake_seam(paths: Paths, cfg: MailConfig, wake: Waker) -> ExecFn {
    Arc::new(move |c: &ExecCall| {
        let ok = ProcessOutput { status: 0, stdout: Vec::new(), stderr: Vec::new() };
        match c.args.as_slice() {
            [mail, w, flag, id, keys @ ..] if c.program == "zygo" && mail == "mail" && w == "wake" && flag == "--ws-id" => {
                if let Ok(Some(ws)) = Store::open(&paths, id).read() {
                    wake(&paths, &ws, keys, &cfg);
                }
                Ok(ok)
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
    spawner: Box<dyn Spawner>,
    secret_policy: DeadlinePolicy,
) -> Vec<Box<dyn Tool>> {
    let Some(member) = gate(ctx) else { return Vec::new() };
    let Some(dir) = ctx.session_dir.as_ref() else { return Vec::new() };
    if !ActiveSet::load(dir).is_some_and(|s| s.plugins.iter().any(|p| p.name == PLUGIN)) {
        return Vec::new();
    }
    let mail_cfg = cfg.clone();
    // The `[mail]` section is the config the tools got (today's source); the plugin declares no other section.
    let core_config: CoreConfig = Arc::new(move |name: &str, _scope: ConfigScope| match name {
        "mail" => zygo_plugin_host::session::section_text(&mail_cfg).map(Some),
        _ => Ok(None),
    });
    let opts = SessionOpts { clock: clock.clone(), core_config: Some(core_config), exec_seam, ..Default::default() };
    let mut session = Session::open_with(dir, &paths, super::plugin::git_builder(), opts);
    let contributions: Vec<Contribution> = session.contributions(Point::Tool, &|_| true).into_iter().filter(|c| c.plugin == PLUGIN).collect();
    let Some(first) = contributions.first().cloned() else { return Vec::new() };
    let defs = match session.call(&first, Call::ToolList) {
        Outcome::Contributed(Reply::Tools(defs)) => defs,
        _ => {
            let _ = writeln!(std::io::stderr().lock(), "zygo mcp: plugin {PLUGIN}: tool list failed; its tools are not listed");
            return Vec::new();
        }
    };
    let sync = Env {
        paths: paths.clone(),
        clock: Box::new(SystemClock),
        probe: Box::new(LsRemote),
        seam: Box::new(NoSeam),
        spawner,
        wake: Box::new(TmuxWake { tmux: tmux_program() }),
        secret_policy,
    };
    let clock = clock.unwrap_or_else(|| Arc::new(SystemTime::now));
    let m = Arc::new(Mail { paths, ws_id: member.ws_id, pane: member.pane, clock, sync, pool: Arc::new(Mutex::new(session)) });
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

/// The first `<entry>/tmux` over the absolute entries of `PATH` that is an executable file, else `/dev/null/tmux`
/// (rule D2 of `crates/zygo/src/cmd/mod.rs`).
fn tmux_program() -> PathBuf {
    let found =
        std::env::var_os("PATH").and_then(|v| std::env::split_paths(&v).filter(|p| p.is_absolute()).map(|p| p.join("tmux")).find(|p| executable(p)));
    found.unwrap_or_else(|| PathBuf::from("/dev/null/tmux"))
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

fn executable(p: &std::path::Path) -> bool {
    let Ok(meta) = std::fs::metadata(p) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    meta.is_file()
}

struct Mail {
    paths: Paths,
    ws_id: String,
    pane: String,
    clock: Clock,
    /// The seams of the sync child start after a remote send (S§8.1 row 1).
    sync: Env,
    /// The session of the plugin `zygo-mail`.
    pool: Arc<Mutex<Session>>,
}

/// Where `mail_send` sends: a local `to` for the plugin's send, or the result of a remote send (S§7.2).
enum Route {
    Local(String),
    Sent(Value),
}

impl Mail {
    /// `workspace.json` of this member's workspace (A3).
    fn workspace(&self) -> Result<Workspace, ToolError> {
        match Store::open(&self.paths, &self.ws_id).read() {
            Ok(Some(ws)) => Ok(ws),
            Ok(None) => Err(ToolError::Failed(format!("zygo: workspace {} has no state", self.ws_id))),
            Err(e) => Err(ToolError::Failed(format!("zygo: workspace {}: {e}", self.ws_id))),
        }
    }

    /// The merged config, read at each call; `None` when it does not load (MS-19 D2).
    fn config(&self) -> Option<zygo_config::Config> {
        zygo_config::load(&LoadContext { paths: self.paths.clone(), repo: None, team: None }).ok().map(|m| m.config)
    }

    /// S§10.4: the addresses of the member cache, each once in host order; none when the config does not load or
    /// sync is off for this workspace.
    fn remote(&self, ws: &Workspace) -> Vec<String> {
        let Some(cfg) = self.config() else { return Vec::new() };
        if mail::sync_for_workspace(&cfg, ws).is_err() {
            return Vec::new();
        }
        let Ok(sp) = SyncPaths::new(&self.paths, &self.ws_id) else { return Vec::new() };
        let mut seen: HashSet<String> = HashSet::new();
        read_cache(&sp).addresses().into_iter().filter(|a| seen.insert(a.clone())).collect()
    }

    /// S§7.2: a `to` with `@` resolves against the host in force with sync on; a remote address goes through the S§7.2
    /// rules and the S§8.6 send-time pass into the outbox, then the sync child starts with no gap (S§8.1 row 1). The
    /// mail sync moves with PH-22; until then this route stays in the core.
    fn route(&self, ws: &Workspace, to: &str, subject: &str, body: &str) -> Result<Route, ToolError> {
        let Some(cfg) = self.config() else { return Err(ToolError::Failed(NO_CONFIG.into())) };
        let settings = mail::sync_for_workspace(&cfg, ws);
        let own: Vec<String> = settings.iter().map(|s| s.host.clone()).collect();
        let a = match resolve_to(to, &own) {
            Err(e) => return Err(ToolError::Failed(e.line().into())),
            Ok(To::Local(n)) => return Ok(Route::Local(n)),
            Ok(To::All) => return Ok(Route::Local("all".into())),
            Ok(To::Remote(a)) => a,
        };
        let sp = SyncPaths::new(&self.paths, &self.ws_id).map_err(|e| failed(mail::MailError::Io(e)))?;
        let from = ws.members.get(&self.pane).and_then(|r| r.valid_name());
        let id = send_remote_with(
            &sp,
            settings.as_ref(),
            from,
            &a,
            subject,
            body,
            &cfg.redaction,
            &ws.main_root,
            (self.clock)(),
            &self.sync.secret_policy,
        )
        .map_err(|e| ToolError::Failed(e.line()))?;
        let store = Store::open(&self.paths, &self.ws_id);
        trigger(&self.sync, &self.ws_id, None, &|t| store.log_error(&format!("mail_send: {t}")));
        Ok(Route::Sent(json!({"sent": [{"id": id.to_string(), "to": format!("{}@{}", a.name, a.host)}], "refused": []})))
    }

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

fn failed(e: mail::MailError) -> ToolError {
    ToolError::Failed(e.to_string())
}

/// The argument object; a key outside `keys` is `InvalidParams` naming it (A6).
fn object<'a>(args: &'a Value, keys: &[&str]) -> Result<&'a Map<String, Value>, ToolError> {
    let Some(obj) = args.as_object() else {
        return Err(ToolError::InvalidParams("arguments must be an object".into()));
    };
    if let Some(k) = obj.keys().find(|k| !keys.contains(&k.as_str())) {
        return Err(ToolError::InvalidParams(format!("unknown key `{k}`")));
    }
    Ok(obj)
}

fn string<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a str, ToolError> {
    match obj.get(key) {
        Some(Value::String(s)) => Ok(s),
        Some(_) => Err(ToolError::InvalidParams(format!("{key} must be a string"))),
        None => Err(ToolError::InvalidParams(format!("{key} is required"))),
    }
}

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
        let m = &self.mail;
        match self.contribution.name.as_str() {
            "mail_send" if args.get("to").and_then(Value::as_str).is_some_and(|to| to.contains('@')) => {
                // A send to `<name>@<host>` (S§7.2): the checks of the plugin, in its order, then the core route.
                let obj = object(&args, &["to", "subject", "body"])?;
                let (to, subject, body) = (string(obj, "to")?, string(obj, "subject")?, string(obj, "body")?);
                let ws = m.workspace()?;
                // AU86 with AU83: stopping blocks only while `down` holds `op.lock`.
                if ws.phase == Phase::Stopping && !Store::open(&m.paths, &m.ws_id).op_lock_free() {
                    return Err(ToolError::Failed(STOPPING.into()));
                }
                match m.route(&ws, to, subject, body)? {
                    Route::Sent(v) => Ok(v),
                    Route::Local(n) => m.plugin_call(&self.contribution, &json!({"to": n, "subject": subject, "body": body})),
                }
            }
            "mail_list" => {
                let mut v = m.plugin_call(&self.contribution, &args)?;
                // S§10.4: the remote addresses of the member cache (the mail sync moves with PH-22).
                if let Some(obj) = v.as_object_mut() {
                    let remote = m.workspace().map(|ws| m.remote(&ws)).unwrap_or_default();
                    obj.insert("remote".into(), json!(remote));
                }
                Ok(v)
            }
            _ => m.plugin_call(&self.contribution, &args),
        }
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
        let sp = production_spawner();
        assert_eq!(sp.zygo, zygo_program());
        let cmd = sp.command("ws-1");
        assert_eq!(cmd.get_program(), zygo_program().as_os_str());
        let args: Vec<&std::ffi::OsStr> = cmd.get_args().collect();
        assert_eq!(args, ["mail", "sync", "--ws-id", "ws-1", "--background"]);
    }
}
