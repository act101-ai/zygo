//! The test seam of the mail tools: the plugin `zygo-mail` as the binary lists it (`zygo_mcp::tools::plugin::tools`),
//! with the clock, the program starts and the secret pass policy of the test given to its session (D49). The wake
//! after a send (`zygo mail wake --ws-id <id> <keys>`) goes to a recorder and the detached sync child
//! (`zygo mail sync --ws-id <id> --background`) to a [`Spawner`]; no other program starts.
#![allow(dead_code)]

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::Value;
use zygo_config::MailConfig;
use zygo_core::paths::Paths;
use zygo_plugin_host::session::{Session, SessionOpts};
use zygo_plugin_host::{ConfigScope, CoreConfig, ExecCall, ExecFn, ProcessOutput};
use zygo_redact::DeadlinePolicy;
use zygo_workspace::state::{Store, Workspace};

use zygo_mcp::{McpCtx, Tool, ToolError};

/// The send time: a fixed time in the tests.
pub type Clock = Arc<dyn Fn() -> SystemTime + Send + Sync>;
/// The wake after a send with the keys sent to: a recorder.
pub type Waker = Arc<dyn Fn(&Paths, &Workspace, &[String], &MailConfig) + Send + Sync>;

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
    let seam = test_seam(paths.clone(), cfg.clone(), wake, spawner);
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

/// One call of the tool `name` of `t`: the reply is the JSON of the plugin's text (the wire text is the plugin's).
pub fn call(t: &[Box<dyn Tool>], name: &str, args: Value) -> Result<Value, ToolError> {
    let tool = t.iter().find(|t| t.def().name == name).unwrap_or_else(|| panic!("no tool {name}"));
    tool.call(args).map(|v| match v {
        Value::String(s) => serde_json::from_str(&s).unwrap_or(Value::String(s)),
        v => v,
    })
}
