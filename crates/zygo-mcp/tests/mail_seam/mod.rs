//! The test seam of the mail tools: the plugin `zygo-mail` as the binary lists it (`zygo_mcp::tools::plugin::tools`),
//! with the clock, the program starts and the secret pass policy of the test given to its session (D49). The wake
//! after a send is the plugin's own: it asks `probe.idle` (a prober that says idle), checks `sessions.live` (a
//! live session folder, [`live_sessions`]) and runs `tmux`, which a stand-in answers and which records the keys typed
//! ([`Waker`]); the detached sync child (`zygo mail sync --ws-id <id> --background`) goes to a [`Spawner`]; no other
//! program starts.
#![allow(dead_code)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde_json::Value;
use zygo_config::MailConfig;
use zygo_core::file_lock::{FileLock, Mode};
use zygo_core::paths::Paths;
use zygo_plugin_host::session::{Session, SessionOpts};
use zygo_plugin_host::{ConfigScope, CoreConfig, ExecCall, ExecFn, IdleAnswer, IdleProbe, ProcessOutput};
use zygo_redact::DeadlinePolicy;
use zygo_workspace::state::Store;

use zygo_mcp::{McpCtx, Tool, ToolError};

/// The send time: a fixed time in the tests.
pub type Clock = Arc<dyn Fn() -> SystemTime + Send + Sync>;
/// The tmux stand-in of the workspace `ws_id`: the keys of the panes that got the wake text, in order.
#[derive(Clone)]
pub struct Waker {
    ws_id: String,
    typed: Arc<Mutex<Vec<String>>>,
}

impl Waker {
    pub fn new(ws_id: &str) -> Waker {
        Waker { ws_id: ws_id.to_string(), typed: Arc::default() }
    }

    /// The keys that got the wake text, in order.
    pub fn keys(&self) -> Vec<String> {
        self.typed.lock().unwrap().clone()
    }
}

/// The idle rules of the test: every session is idle (the rules themselves are tested in `tests/idle.rs`).
struct AlwaysIdle;

impl IdleProbe for AlwaysIdle {
    fn idle(&self, _: &str, _: Duration) -> Result<IdleAnswer, String> {
        Ok(IdleAnswer::Idle)
    }
}

/// A live session folder `<sessions_dir>/<id>` for each of `ids` (`token` and a held lock on `pid`, the live rule of
/// the core); the sessions are live while the returned locks are held.
pub fn live_sessions(paths: &Paths, ids: &[String]) -> Vec<FileLock> {
    ids.iter()
        .map(|id| {
            let dir = paths.sessions_dir.join(id);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("token"), "t").unwrap();
            let pid = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join("pid")).unwrap();
            FileLock::try_lock(pid, Mode::Exclusive).unwrap_or_else(|_| panic!("the pid lock of {id} is held"))
        })
        .collect()
}

/// Install the mail selection in the session that calls the tools.
pub fn activate_mail(paths: &Paths, dir: &zygo_core::session_dir::SessionDir) {
    zygo_plugins::testing::default_set_active(paths, &["mail"]).unwrap().save(dir).unwrap();
}

/// The start of the sync child of a workspace: a recorder.
pub trait Spawner: Send + Sync {
    fn spawn_sync(&self, ws_id: &str) -> std::io::Result<()>;
}

/// A spawner for a test that starts no child: a start is an error.
pub struct NoChild;

impl Spawner for NoChild {
    fn spawn_sync(&self, _: &str) -> std::io::Result<()> {
        Err(std::io::Error::other("seam: no child in this test"))
    }
}

/// The mail tools of the session of `ctx` from the plugin of the session's `plugins.json`: none with no session folder.
pub fn tools_with_sync(
    ctx: &McpCtx,
    paths: Paths,
    cfg: MailConfig,
    clock: Clock,
    wake: Waker,
    spawner: Box<dyn Spawner>,
    secret_policy: DeadlinePolicy,
) -> Vec<Box<dyn Tool>> {
    let Some(dir) = ctx.session_dir.as_ref() else { return Vec::new() };
    let seam = test_seam(paths.clone(), wake, spawner);
    let loader = zygo_plugin_host::session::config_loader(&paths, None);
    // `[mail]` of the session scope is the config of the test (`max_unread`); the user scope is the user config.
    let core_config: CoreConfig = Arc::new(move |name: &str, scope: ConfigScope| match (name, scope) {
        ("mail", ConfigScope::Session) => zygo_plugin_host::session::section_text(&cfg).map(Some),
        _ => loader(name, ConfigScope::User),
    });
    let opts = SessionOpts {
        clock: Some(clock),
        core_config: Some(core_config),
        exec_seam: Some(seam),
        idle: Some(Arc::new(AlwaysIdle)),
        secret_policy: Some(secret_policy),
        ..Default::default()
    };
    let session = Session::open_with(dir, &paths, zygo_mcp::tools::plugin::git_builder(), opts);
    // The tools of the other plugins of the default set are not under test here.
    zygo_mcp::tools::plugin::tools(ctx, session)
        .into_iter()
        .filter(|t| t.def().name.starts_with("mail_"))
        .map(|t| Box::new(t) as Box<dyn Tool>)
        .collect()
}

/// [`tools_with_sync`] with no sync child and the default secret pass policy.
pub fn tools_with(ctx: &McpCtx, paths: Paths, cfg: MailConfig, clock: Clock, wake: Waker) -> Vec<Box<dyn Tool>> {
    tools_with_sync(ctx, paths, cfg, clock, wake, Box::new(NoChild), DeadlinePolicy::default())
}

fn test_seam(paths: Paths, wake: Waker, spawner: Box<dyn Spawner>) -> ExecFn {
    Arc::new(move |c: &ExecCall| {
        let ok = ProcessOutput { status: 0, stdout: Vec::new(), stderr: Vec::new() };
        match c.args.as_slice() {
            args if c.program == "tmux" => tmux(&paths, &wake, args).map(|stdout| ProcessOutput { stdout: stdout.into_bytes(), ..ok }),
            [mail, s, flag, id, bg]
                if c.detached && c.program == "zygo" && mail == "mail" && s == "sync" && flag == "--ws-id" && bg == "--background" =>
            {
                spawner.spawn_sync(id).map(|()| ok).map_err(|e| e.to_string())
            }
            _ => Err(format!("{} {:?}: not a program of the test seam", c.program, c.args)),
        }
    })
}

/// The tmux of the workspace of `wake`: pane `%<n>` is the n-th member by key, with `@zygo-pane` its key and the
/// session option `@zygo-ws` the workspace id. `send-keys` of the wake text records the key of its pane.
fn tmux(paths: &Paths, wake: &Waker, args: &[String]) -> Result<String, String> {
    let members: Vec<String> = match Store::open(paths, &wake.ws_id).read() {
        Ok(Some(ws)) => ws.members.keys().cloned().collect(),
        _ => Vec::new(),
    };
    let pane_key = |id: &str| id.strip_prefix('%').and_then(|n| n.parse::<usize>().ok()).and_then(|n| members.get(n.checked_sub(1)?).cloned());
    let has = |w: &str| args.iter().any(|a| a == w);
    let after = |w: &str| args.iter().position(|a| a == w).and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
    if has("list-panes") {
        return Ok(members.iter().enumerate().map(|(i, k)| format!("%{}|{k}\n", i + 1)).collect());
    }
    if has("show-options") && has("-p") {
        return Ok(format!("{}\n", pane_key(&after("-t")).unwrap_or_default()));
    }
    if has("show-options") {
        return Ok(format!("{}\n", wake.ws_id));
    }
    if has("send-keys") && has("-l") {
        let key = pane_key(&after("-t")).ok_or_else(|| "no such pane".to_string())?;
        wake.typed.lock().unwrap().push(key);
    }
    Ok(String::new())
}

/// One call of the tool `name` of `t`: the reply is the JSON of the plugin's text (the wire text is the plugin's).
pub fn call(t: &[Box<dyn Tool>], name: &str, args: Value) -> Result<Value, ToolError> {
    let tool = t.iter().find(|t| t.def().name == name).unwrap_or_else(|| panic!("no tool {name}"));
    tool.call(args).map(|v| match v {
        Value::String(s) => serde_json::from_str(&s).unwrap_or(Value::String(s)),
        v => v,
    })
}
