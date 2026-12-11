//! The plugin proxy stage (plugin host design PH§6.3 row "Proxy stage", PH§6.2 "Instances", PH§6.12, PH-C7): the row
//! after `redaction`. It calls each proxy-stage contribution of the session's plugins, in the order of PH§6.3, with
//! the redacted request; a plugin never sees a secret, a key or an auth token. A local session gets its plugins from
//! the launcher ([`PluginAttach`]); a session of `zygo serve` gets the stages of the team config's plugins only
//! ([`TeamStages`]).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use serde_json::Value;
use zygo_config::Merged;
use zygo_core::session_dir::SessionDir;
use zygo_plugin_host::session::Session as PluginSession;
use zygo_plugin_host::usage_faults::UsageFaults;
use zygo_plugin_host::{
    Call, Compiled, Contribution, Epoch, FaultKind, FaultSink, Form, Host, HostOpts, LoadedSet, LogSink, MemoryFaults, Outcome, PluginSource, Point,
    Reply, RequestMeta, ResponseMeta, StageResult, Ticket, HOST_INTERFACE,
};
use zygo_usage::{plugin_set_id, PluginSetRow, Store};

use crate::errors::ZygoError;
use crate::pipeline::{RequestCtx, ResponseCtx, Stage};
use crate::server::App;
use crate::tee::SseLine;

/// The loader of the team's plugins in `zygo serve` (PH§6.12, D24): the proxy-stage plugins of the team config
/// `cfg`, read from the server's own plugin store. It runs at start and at each reload.
pub type TeamPlugins = Arc<dyn Fn(&Merged) -> Vec<PluginSource> + Send + Sync>;

/// A poisoned lock still holds a usable set: a call that panicked left an instance that the next fault drops.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The plugins of one session.
enum Set {
    /// A local session: the active set that the launcher wrote to `plugins.json`.
    Local(PluginSession),
    /// A session of `zygo serve`: the team's plugins; `toggles` holds the `[features]` key of each plugin that has one.
    Team { set: LoadedSet, toggles: HashMap<String, String> },
}

impl Set {
    fn contributions(&self, on: &dyn Fn(&str) -> bool) -> Vec<Contribution> {
        match self {
            Set::Local(s) => s.contributions(Point::ProxyStage, on),
            Set::Team { set, toggles } => set
                .contributions(Point::ProxyStage)
                .into_iter()
                .filter(|c| !set.is_off(&c.plugin))
                .filter(|c| toggles.get(&c.plugin).is_none_or(|k| on(k)))
                .collect(),
        }
    }

    fn begin(&mut self, c: &Contribution, call: &Call) -> Result<Ticket, Outcome> {
        match self {
            Set::Local(s) => s.begin(c, call, Form::Normal),
            Set::Team { set, .. } => set.begin(c, call, Form::Normal),
        }
    }

    fn finish(&mut self, c: &Contribution, result: Result<Reply, FaultKind>) -> Outcome {
        match self {
            Set::Local(s) => s.finish(c, result),
            Set::Team { set, .. } => set.finish(c, result),
        }
    }
}

/// The instances of a session's plugins (PH§6.2: the proxy keeps a pool for each plugin and session). The set lock
/// holds for the contribution list, the start and the end of a call, not for the call (D4). A plugin that declares
/// `concurrent` has at most [`zygo_plugin_host::POOL_MAX`] instances; any other has one, and the requests take it in
/// turn.
pub struct SessionStages {
    set: Mutex<Set>,
    /// The session log of a local session, for a changed body that the stage refuses.
    log: Option<SessionDir>,
}

impl SessionStages {
    /// The stages of a local session: `plugins` opened on the session directory `dir`.
    pub fn local(plugins: PluginSession, dir: SessionDir) -> SessionStages {
        SessionStages { set: Mutex::new(Set::Local(plugins)), log: Some(dir) }
    }

    /// The plugins and contributions that the load refused, one line each.
    #[cfg(feature = "test-hooks")]
    pub fn refusals(&self) -> Vec<String> {
        match &*lock(&self.set) {
            Set::Local(s) => s.lines().to_vec(),
            Set::Team { set, .. } => set.lines.clone(),
        }
    }

    /// The most instances of `plugin` in use at one time in this session.
    #[cfg(feature = "test-hooks")]
    pub fn pool_high_water(&self, plugin: &str) -> usize {
        match &*lock(&self.set) {
            Set::Local(s) => s.pool_high_water(plugin),
            Set::Team { set, .. } => set.pool_high_water(plugin),
        }
    }

    /// One call of `c`: the set lock holds for the start and the end, and the call runs with no lock, so two requests
    /// of the session can run a `concurrent` plugin at the same time.
    fn call(&self, c: &Contribution, call: Call) -> Outcome {
        let ticket = lock(&self.set).begin(c, &call);
        match ticket {
            Ok(ticket) => {
                let result = ticket.run(call);
                lock(&self.set).finish(c, result)
            }
            Err(outcome) => outcome,
        }
    }

    fn line(&self, line: &str) {
        if let Some(d) = &self.log {
            d.append_log(line);
        }
    }
}

/// The team's plugins of one served config (PH§6.12): the set id, and the sources that each new session loads.
pub struct TeamStages {
    pub set_id: String,
    sources: Vec<PluginSource>,
    /// One engine for the sessions of this config; `None` when it did not start (no stage runs).
    host: Option<Host>,
    /// The compiled component of each team plugin, by name and digest: the first session that loads it compiles it,
    /// and each later session gets a clone (D8). A refusal is kept as its text, so each session gets the same line.
    compiled: Mutex<HashMap<(String, String), Result<Compiled, String>>>,
}

/// The digest of each compile, for the count seam of the tests.
#[cfg(feature = "test-hooks")]
static COMPILES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// How many times a team component with `digest` was compiled in this process.
#[cfg(feature = "test-hooks")]
pub fn team_compiles(digest: &str) -> usize {
    lock(&COMPILES).iter().filter(|d| *d == digest).count()
}

/// The log of a team server's plugins. A plugin's own lines can quote the request, and a server log line carries no
/// request text (C3), so no line is kept; the faults go to the usage store.
struct NoLog;

impl LogSink for NoLog {
    fn line(&self, _line: &str) {}
}

impl TeamStages {
    /// The team's plugins of `cfg` from `load`; the set rows go to the usage store at `usage_db` when it opens (PH§6.8).
    pub fn load(load: &TeamPlugins, cfg: &Merged, usage_db: Option<&std::path::Path>) -> TeamStages {
        let sources = load(cfg);
        let rows: Vec<PluginSetRow> = sources
            .iter()
            .map(|s| PluginSetRow {
                plugin: s.manifest.name.clone(),
                version: s.manifest.version.clone(),
                digest: s.digest.clone(),
                interface: s.manifest.interface.iter().copied().filter(|i| HOST_INTERFACE.contains(i)).max().unwrap_or(0),
            })
            .collect();
        let set_id = plugin_set_id(&rows);
        if let Some(Ok(s)) = usage_db.map(Store::open) {
            let _ = s.insert_plugin_set(&rows);
        }
        let host = Host::new(HostOpts { log: Arc::new(NoLog), epoch: Epoch::Ticker }).ok();
        TeamStages { set_id, sources, host, compiled: Mutex::default() }
    }

    /// The stages of a new session `session`: its own instances, its faults in the usage store at `usage_db` (in
    /// memory without one). The first session compiles the team's components and keeps them; the caller runs it on a
    /// blocking thread.
    pub(crate) fn session(&self, session: &str, usage_db: Option<&std::path::Path>) -> Option<SessionStages> {
        let host = self.host.as_ref()?;
        let faults: Box<dyn FaultSink> = match usage_db {
            Some(db) => Box::new(UsageFaults::new(db, session)),
            None => Box::new(MemoryFaults::default()),
        };
        let toggles = self.sources.iter().filter_map(|s| s.manifest.toggle.clone().map(|t| (s.manifest.name.clone(), t))).collect();
        let set = host.load_set_compiled(self.sources.clone(), faults, &|src| self.component(host, src));
        Some(SessionStages { set: Mutex::new(Set::Team { set, toggles }), log: None })
    }
}

#[cfg(feature = "test-hooks")]
impl TeamStages {
    /// [`TeamStages::session`] for the tests.
    pub fn session_for_test(&self, session: &str, usage_db: Option<&std::path::Path>) -> Option<SessionStages> {
        self.session(session, usage_db)
    }
}

impl TeamStages {
    /// The compiled component of `src`: the kept one, else compiled outside the global map lock so sessions with
    /// already-cached components are not blocked behind another plugin's Cranelift compile.
    fn component(&self, host: &Host, src: &PluginSource) -> anyhow::Result<Compiled> {
        let key = (src.manifest.name.clone(), src.digest.clone());
        if let Some(kept) = lock(&self.compiled).get(&key) {
            return kept.clone().map_err(|e| anyhow::anyhow!(e));
        }
        #[cfg(feature = "test-hooks")]
        lock(&COMPILES).push(src.digest.clone());
        let built = host.compile(src).map_err(|e| e.to_string());
        let mut map = lock(&self.compiled);
        let kept = map.entry(key).or_insert(built);
        kept.clone().map_err(|e| anyhow::anyhow!(e))
    }
}

/// The launcher's handle on its local proxy: it gives a session its plugin set once `plugins.json` is written.
#[derive(Clone)]
pub struct PluginAttach(pub(crate) Weak<App>);

impl PluginAttach {
    /// Session `session` writes `set_id` on each request row from now on and runs the stages of `stages`. False when
    /// the proxy or the session is gone.
    pub fn attach(&self, session: &str, set_id: &str, stages: Option<SessionStages>) -> bool {
        self.attach_shared(session, set_id, stages.map(Arc::new))
    }

    /// [`PluginAttach::attach`] for stages that the caller keeps a handle on, for the tests to read the pool.
    #[cfg(feature = "test-hooks")]
    pub fn attach_for_test(&self, session: &str, set_id: &str, stages: Arc<SessionStages>) -> bool {
        self.attach_shared(session, set_id, Some(stages))
    }

    fn attach_shared(&self, session: &str, set_id: &str, stages: Option<Arc<SessionStages>>) -> bool {
        let Some(app) = self.0.upgrade() else { return false };
        let Some(s) = app.sessions.get(session) else { return false };
        s.set_plugins(Some(set_id.to_string()), stages);
        true
    }
}

/// The body as the next stage gets it: serialized again when a stage changed it, else as received (§7.3).
fn body_bytes(ctx: &RequestCtx) -> Vec<u8> {
    if ctx.changed {
        serde_json::to_vec(&ctx.body).unwrap_or_else(|_| ctx.raw.to_vec())
    } else {
        ctx.raw.to_vec()
    }
}

/// The row after `redaction` (PH§6.3, PH-C7).
pub struct PluginStage;

impl Stage for PluginStage {
    /// Each contribution gets the request as the stages before it left it: `pass` keeps it, `changed` gives the next
    /// body. A changed body that is not a JSON object is refused with a line in the session log. A fault (trap,
    /// deadline, memory) keeps the body; the host counts it (PH§6.5).
    fn on_request(&self, ctx: &mut RequestCtx) -> Result<(), ZygoError> {
        let Some(stages) = ctx.session.stages() else { return Ok(()) };
        let features = ctx.session.features();
        let on = |k: &str| features.toggle(k) == Some(true);
        let list = lock(&stages.set).contributions(&on);
        if list.is_empty() {
            return Ok(());
        }
        ctx.plugin_line_mode = true;
        let meta = RequestMeta {
            provider: ctx.candidates.first().map(|c| c.provider.name.clone()).unwrap_or_default(),
            model: ctx.resolved.as_ref().map(|r| r.model.clone()).unwrap_or_default(),
            path: ctx.route.client_path().to_string(),
        };
        for c in &list {
            let call = Call::StageRequest { meta: meta.clone(), body: body_bytes(ctx) };
            if let Outcome::Contributed(Reply::Stage(StageResult::Changed(b))) = stages.call(c, call) {
                match serde_json::from_slice::<Value>(&b) {
                    Ok(v) if v.is_object() => {
                        ctx.body = v;
                        ctx.changed = true;
                    }
                    _ => stages.line(&format!("plugin {}: stage {}: the changed body is not a JSON object; body kept", c.plugin, c.name)),
                }
            }
        }
        Ok(())
    }

    /// Called only in line mode. Each line that is not empty goes to `on-response` as one event; `changed` gives the
    /// line the client gets.
    fn on_response_line(&self, ctx: &mut ResponseCtx, line: &mut SseLine) {
        if line.0.is_empty() {
            return;
        }
        let Some(stages) = ctx.session.stages() else { return };
        let features = ctx.session.features();
        let on = |k: &str| features.toggle(k) == Some(true);
        let list = lock(&stages.set).contributions(&on);
        if list.is_empty() {
            return;
        }
        let meta = ResponseMeta { status: ctx.status.as_u16(), model: ctx.resolved.model.clone() };
        for c in &list {
            let Ok(event) = std::str::from_utf8(&line.0) else { return };
            let call = Call::StageResponse { meta: meta.clone(), events: vec![event.to_string()] };
            if let Outcome::Contributed(Reply::Stage(StageResult::Changed(b))) = stages.call(c, call) {
                if b.contains(&b'\n') {
                    stages.line(&format!("plugin {}: stage {}: the changed event holds a line break; event kept", c.plugin, c.name));
                    continue;
                }
                line.0 = b;
            }
        }
    }
}
