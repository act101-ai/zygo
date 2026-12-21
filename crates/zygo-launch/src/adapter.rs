//! What each agent supplies to the launcher (§8.2 step 4): its program, its config builder and its preflight.

use std::any::Any;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use zygo_config::profile::Profile;
use zygo_config::Merged;
use zygo_core::client::PluginForm;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_plugins::select::{Selection, NAV_PLUGINS};
use zygo_plugins::snapshot::{delivered_in, missing_commands, snapshot_in_with_work_size, Snapshot};
use zygo_plugins::style::{self, ResolvedStyle, ResolvedStyleChoice};
use zygo_plugins::work_size::{self, WorkSize};
use zygo_proxy::client::WindowArg;
use zygo_proxy::session::{LaunchMode, SessionConfig};
use zygo_proxy::Url;
use zygo_work::WorkItem;

use crate::env::Env;

/// The connection supplied only when the launch uses a proxy.
#[derive(Clone)]
pub struct ProxyConnection {
    pub url: Url,
    pub token: String,
    pub mode: LaunchMode,
}

pub trait AgentAdapter {
    fn agent(&self) -> Agent;
    /// The program name looked up on `PATH` (`claude`, `opencode`).
    fn program(&self) -> &str;
    /// Printed verbatim on exit 13.
    fn install_hint(&self) -> &str;
    /// The role the user's model flag picks, the agent's aliases resolved to role names (§8.5: `--model opus` → `lead`);
    /// any other value as given; `None` when no model flag is present.
    fn picked_model(&self, args: &[String]) -> Option<String>;
    /// [`Self::picked_model`] with an alias whose role the session lacks redirected as the agent redirects it.
    fn picked_role(&self, args: &[String], _cfg: &SessionConfig) -> Option<String> {
        self.picked_model(args)
    }
    /// [`Self::picked_model`] with the pin of the model flag kept (`<name>@<provider>`, A§5.3): the value that the
    /// launch mode resolves (A§5.4). By default the picked model, which has no pin.
    fn picked_pin(&self, args: &[String]) -> Option<String> {
        self.picked_model(args)
    }
    fn build(&self, ctx: &LaunchCtx) -> anyhow::Result<ChildSpec>;
    fn preflight(&self, ctx: &LaunchCtx) -> Result<(), Preflight>;
    /// Work that changes files outside the session directory, run once the preflight passed and before the child starts
    /// (so a refused launch changes nothing). Returns warning lines to print; none by default.
    fn after_preflight(&self, _ctx: &LaunchCtx) -> Vec<String> {
        vec![]
    }
    /// A launch the agent's arguments or settings refuse with exit 2 and this text (§12.3); checked before build.
    fn refusal(&self, _ctx: &LaunchCtx) -> Option<String> {
        None
    }
    /// Whether `args` hold a session argument of the agent (W§8.3, AU30); `false` for an agent with none.
    fn has_session_arg(&self, _args: &[String]) -> bool {
        false
    }
    /// The arguments that start a fresh session with the id `id` (W§8.3); empty for an agent with no pre-assign. The
    /// launcher inserts them before the user's arguments, so before any `--`; for `opencode run`, right after `run`
    /// (`LaunchOpts.agent_session`).
    fn preassign_args(&self, _id: &str) -> Vec<String> {
        vec![]
    }
    /// The arguments that resume the session `id` (AU3); empty for an agent that cannot resume by id. The launcher
    /// inserts them before the user's arguments, so before any `--`; for `opencode run`, right after `run`
    /// (`LaunchOpts.agent_session`).
    fn resume_args(&self, _id: &str) -> Vec<String> {
        vec![]
    }
    /// The session's plugins in the client's form (K§6.1.3); by default the delivery of the descriptor's
    /// `plugin_form`.
    fn deliver_plugins(&self, req: &PluginRequest<'_>) -> PluginDelivery {
        match self.agent().spec().plugin_form {
            PluginForm::Snapshot => snapshot_delivery(self.agent(), req),
            PluginForm::Converted => converted_delivery(req),
            PluginForm::Unavailable => {
                clear_work_size(req.session_dir);
                PluginDelivery::default()
            }
        }
    }
    /// The client's child environment (§8.4): the parent rows without the common denylist and the descriptor's
    /// denylist rows and without the names of `set`, then `set`; the second value is the removed names that are not
    /// in `set`.
    fn env_rows(&self, parent: &Env, cfg: &Merged, set: &[(String, String)], transport: zygo_core::Transport) -> (Env, Vec<String>) {
        if transport == zygo_core::Transport::LocalOnly {
            crate::env::local_child_env(parent, set)
        } else {
            crate::env::child_env(parent, cfg, self.agent().spec(), set)
        }
    }
    /// What the launcher holds from just before the agent starts to just after it ends, and drops then: its `Drop`
    /// runs on every end path, so the agent's end-of-session cleanup of the user's files goes there. `env` is the
    /// child environment; `cache` is zygo's cache folder; `log` gets a line and whether it also goes to stderr. By default none.
    fn end_guard(&self, _cfg: &SessionConfig, _env: &Env, _cache: &Path, _log: Box<dyn Fn(&str, bool)>) -> Option<Box<dyn Any>> {
        None
    }
    /// The client's resume preparation (W§8.3, AU61, D8); by default none.
    fn prepare_resume(&self, _r: &mut ResumeCtx<'_>) -> Resumed {
        Resumed::Keep
    }
}

/// What `prepare_resume` reads and changes at a member resume (W§8.3, AU61, D8).
pub struct ResumeCtx<'a> {
    /// The launch environment; the adapter may change it.
    pub env: &'a mut Env,
    pub cwd: &'a Path,
    /// The config folder saved at the member start (AU61, PW16).
    pub config_dir: Option<&'a Path>,
    /// The program saved at the member start (AU61).
    pub program: Option<&'a Path>,
}

/// The outcome of `prepare_resume`.
pub enum Resumed {
    /// Launch with this adapter as it is.
    Keep,
    /// Launch with this adapter instead (the saved program).
    Adapter(Box<dyn AgentAdapter>),
    /// Launch with this adapter and the folder of this saved program at the end of `PATH` (D8); the caller makes the
    /// folder in the workspace cache.
    ProgramFolder(PathBuf),
}

/// The delivered plugins of one launch, as the adapter's own type (`Snapshot`, `Delivered`), carried type-erased in
/// the launch context; empty when nothing was delivered. The launcher drops the context after preflight, which frees
/// a store lock that the value holds (K§6.1.3).
#[derive(Default)]
pub struct PluginValue(Option<Box<dyn Any + Send>>, Option<ResolvedStyle>);

impl PluginValue {
    pub fn none() -> PluginValue {
        PluginValue(None, None)
    }
    pub fn new<T: Any + Send>(value: T) -> PluginValue {
        PluginValue(Some(Box::new(value)), None)
    }
    pub fn with_style(style: Option<ResolvedStyle>) -> PluginValue {
        PluginValue(None, style)
    }
    pub fn resolved_style(&self) -> Option<&ResolvedStyle> {
        self.1.as_ref()
    }
    /// The value when it is a `T`.
    pub fn get<T: Any>(&self) -> Option<&T> {
        self.0.as_deref().and_then(|v| v.downcast_ref::<T>())
    }
    pub fn is_none(&self) -> bool {
        self.0.is_none()
    }
}

/// What an adapter reads to deliver the session's plugins (§15.3).
pub struct PluginRequest<'a> {
    pub paths: &'a Paths,
    pub session_dir: &'a SessionDir,
    pub selection: &'a Selection,
    /// The launch `PATH`, for the commands that a plugin needs.
    pub search: Option<&'a OsStr>,
    pub deadline: Instant,
    /// Resolved optional work-size definition ID (`<marketplace>:<plugin>:<name>`).
    pub work_size: Option<&'a str>,
}

/// The delivered plugins: the launch lines, the navigation plugin (navigation plugin choice design NP§6.3), and the
/// value for `LaunchCtx::plugins`.
#[derive(Default)]
pub struct PluginDelivery {
    pub lines: Vec<String>,
    /// Navigation present (§10.5, NP§6.3): a navigation plugin is delivered with its MCP server; true exactly when
    /// `navigation_plugin` is set.
    pub navigation: bool,
    /// The navigation plugin (`act101` or `act-lite`, `zygo_plugins::select::NAV_PLUGINS`); `None` when there is none.
    pub navigation_plugin: Option<&'static str>,
    pub value: PluginValue,
}

/// The navigation plugin of the session (MK§6.6, NP§6.3): `act101` when a delivered plugin of that name has its MCP
/// server (`user_act101`) or the client holds its own (`own_act101`); else `act-lite` when it is delivered with its
/// MCP server (`lite`); else none.
fn navigation_plugin(user_act101: bool, own_act101: bool, lite: bool) -> Option<&'static str> {
    let (lite_id, act101) = NAV_PLUGINS;
    if user_act101 || own_act101 {
        Some(act101)
    } else {
        lite.then_some(lite_id.1)
    }
}

pub(crate) fn clear_work_size(session_dir: &SessionDir) {
    let _ = std::fs::remove_file(session_dir.work_size_json());
}

fn write_work_size(session_dir: &SessionDir, work_size: Option<&WorkSize>) -> anyhow::Result<()> {
    match work_size {
        Some(ws) => {
            let bytes = serde_json::to_vec(ws)?;
            zygo_core::session_dir::write_atomic(&session_dir.work_size_json(), &bytes)
        }
        None => match std::fs::remove_file(session_dir.work_size_json()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound || e.kind() == std::io::ErrorKind::NotADirectory => Ok(()),
            Err(e) => Err(e.into()),
        },
    }
}

/// Retains `<session>/work-size.json` only when its owning plugin ID is in `installed`.
pub(crate) fn retain_work_size_from(session_dir: &SessionDir, installed: &std::collections::BTreeSet<String>) {
    let path = session_dir.work_size_json();
    let Ok(bytes) = std::fs::read(&path) else { return };
    let keep = serde_json::from_slice::<WorkSize>(&bytes)
        .ok()
        .and_then(|ws| ws.id.rsplit_once(':').map(|(plugin, _)| installed.contains(plugin)))
        .unwrap_or(false);
    if !keep {
        clear_work_size(session_dir);
    }
}

/// The session snapshot (§15.3, D3) of `agent`: the snapshot's lines, or `plugins: partial` (then the not-applied line of an
/// explicit style request) and an empty snapshot when it fails.
pub fn snapshot_delivery(agent: Agent, req: &PluginRequest<'_>) -> PluginDelivery {
    let (lines, snap, resolved) =
        match snapshot_in_with_work_size(req.paths, &req.session_dir.root, agent, req.selection, req.search, req.deadline, req.work_size) {
            Ok(mut s) => {
                let mut lines = s.lines.clone();
                // PS§6.6: the output style of the session, or its not-applied line.
                let resolved = match style::resolve_snapshot(&req.selection.output_style, &s.plugins) {
                    ResolvedStyleChoice::Apply(v) => {
                        s.output_style = Some(v.native_name.clone());
                        Some(v)
                    }
                    ResolvedStyleChoice::NotApplied(l) => {
                        lines.push(l);
                        None
                    }
                    ResolvedStyleChoice::None => None,
                };
                if let Err(e) = write_work_size(req.session_dir, s.work_size.as_ref()) {
                    s.work_size = None;
                    lines.push(format!("work size: cannot write session definition: {e}"));
                }
                (lines, s, resolved)
            }
            Err(_) => {
                clear_work_size(req.session_dir);
                let mut lines = vec!["plugins: partial".to_string()];
                // PS§6.6: no plugin is delivered, so an explicit request still gets its not-applied line.
                if let ResolvedStyleChoice::NotApplied(l) = style::resolve_snapshot(&req.selection.output_style, &[]) {
                    lines.push(l);
                }
                (lines, Snapshot::default(), None)
            }
        };
    let (lite_id, act101) = NAV_PLUGINS;
    let with_server =
        |m: Option<&str>, n: &str| snap.plugins.iter().any(|p| m.is_none_or(|m| p.marketplace == m) && p.name == n && !p.mcp.is_empty());
    let navigation_plugin =
        navigation_plugin(with_server(None, act101), req.selection.client_act101.is_some(), with_server(Some(lite_id.0), lite_id.1));
    PluginDelivery { lines, navigation: navigation_plugin.is_some(), navigation_plugin, value: PluginValue(Some(Box::new(snap)), resolved) }
}

/// The approved store plugins under the shared store lock (§15.3); empty when the lock was not obtained.
pub fn converted_delivery(req: &PluginRequest<'_>) -> PluginDelivery {
    let d = delivered_in(req.paths, req.selection, req.search, req.deadline).ok();
    let (lite_id, act101) = NAV_PLUGINS;
    let with_server = |m: Option<&str>, n: &str| {
        d.iter().flat_map(|d| &d.plugins).any(|p| {
            m.is_none_or(|m| p.id.marketplace == m)
                && p.id.plugin == n
                && p.entry.files.contains_key(".mcp.json")
                && missing_commands(&p.dir, req.search).is_empty()
        })
    };
    let navigation_plugin = navigation_plugin(with_server(None, act101), false, with_server(Some(lite_id.0), lite_id.1));
    let choice = match &d {
        Some(delivered) => style::resolve_delivered(&req.selection.output_style, req.paths, delivered),
        None => style::resolve_snapshot(&req.selection.output_style, &[]),
    };
    let (mut lines, resolved) = match choice {
        ResolvedStyleChoice::Apply(style) => (vec![], Some(style)),
        ResolvedStyleChoice::NotApplied(line) => (vec![line], None),
        ResolvedStyleChoice::None => (vec![], None),
    };
    let work_size = match (&d, req.work_size) {
        (Some(delivered), Some(id)) => work_size::from_delivered(req.paths, &delivered.plugins, id),
        _ => None,
    };
    if let Err(e) = write_work_size(req.session_dir, work_size.as_ref()) {
        lines.push(format!("work size: cannot write session definition: {e}"));
    }
    let mut value = d.map_or_else(PluginValue::none, PluginValue::new);
    value.1 = resolved;
    PluginDelivery { lines, navigation: navigation_plugin.is_some(), navigation_plugin, value }
}

/// The agent's arguments, its environment rows (added after the denylist), stderr lines and session-log lines.
pub struct ChildSpec {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub lines: Vec<String>,
    pub log: Vec<String>,
}

/// A settings file that sets a key the launch cannot run with (§8.4): exit 2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preflight {
    pub file: PathBuf,
    pub key: String,
}

/// Everything an adapter reads to build the agent's session config. No `Debug`: it holds the session token.
pub struct LaunchCtx {
    pub agent: Agent,
    pub program: PathBuf,
    pub agent_version: String,
    pub cfg: Arc<Merged>,
    pub profile: Option<Profile>,
    pub session: String,
    pub session_dir: SessionDir,
    /// Resolved transport for this launch.
    pub transport: zygo_core::Transport,
    /// Connection to the proxy, absent for a local-only session.
    pub proxy: Option<ProxyConnection>,
    /// Resolved per-role reasoning effort for this launch (D15, D17).
    pub role_effort: BTreeMap<String, zygo_core::RoleEffort>,
    pub config: SessionConfig,
    pub view: SessionView,
    pub effective_role: Option<String>,
    pub repo: Option<String>,
    /// The work item at launch. It is fixed: a later change of branch or setting does not change it (D6).
    pub work: Option<WorkItem>,
    /// The delivered plugins (`AgentAdapter::deliver_plugins`); the OpenCode value holds the shared store lock until the
    /// context is dropped.
    pub plugins: PluginValue,
    pub args: Vec<String>,
    pub yolo: bool,
    pub compact: Option<WindowArg>,
    pub cwd: PathBuf,
    /// The git checkout top of cwd, when there is one.
    pub repo_root: Option<PathBuf>,
    pub env: Env,
    pub paths: Paths,
}
