//! The engine, the load of a plugin set and the call of a contribution within its limits (PH§6.2 to PH§6.5).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use wasmtime::component::{Component, ComponentExportIndex, Instance, InstancePre, Linker};
use wasmtime::{Config, Engine, Store, Trap};
use zygo_core::module::order;

use crate::faults::{FaultSink, LogSink, OFF_AFTER};
use crate::imports::{self, Grant, HostEnv, PluginState};
use crate::manifest::{Manifest, PluginSource};
use crate::point::*;

/// The majors of `zygo:host` that this zygo supports (PH§6.4).
pub const HOST_INTERFACE: &[u32] = &[1];

/// The memory limit of one instance (D13): 64 MiB.
pub const MEMORY_LIMIT: usize = 64 << 20;

/// The time of one epoch tick. A deadline is a number of ticks (PH§6.2).
pub const TICK: Duration = Duration::from_millis(5);

/// The most instances of one stage plugin in one session, for a plugin that declares `concurrent` with a stage
/// contribution (D4, D18). Any other plugin has one. A `concurrent` plugin runs its calls at other points one at a time.
pub const POOL_MAX: usize = 4;

/// The bound of the creation of an instance, apart from the limit of the call that makes it.
const INSTANCE_LIMIT: Duration = Duration::from_secs(2);

/// The default set, in the order of the table of PH§6.1. It orders the contributions whose names the order lists of
/// `zygo_core::module::order` do not hold.
pub const DEFAULT_SET: &[&str] = &["zygo-shaping", "zygo-hud", "zygo-work", "zygo-compact", "zygo-workspace", "zygo-mail"];

/// How the epoch advances.
pub enum Epoch {
    /// A thread of the host ticks once each [`TICK`].
    Ticker,
    /// Only [`EpochHandle::tick`] advances the epoch: the tests drive it by hand (PH-C5).
    Manual,
}

/// The options of a host.
pub struct HostOpts {
    /// Where the fault lines, the off lines and the plugins' own log lines go.
    pub log: Arc<dyn LogSink>,
    pub epoch: Epoch,
}

/// A handle that advances the epoch of a host by one tick.
#[derive(Clone)]
pub struct EpochHandle(Engine);

impl EpochHandle {
    pub fn tick(&self) {
        self.0.increment_epoch();
    }
}

/// Stops the ticker thread when the last host or set that holds it is gone.
struct TickerGuard(Arc<AtomicBool>);

impl Drop for TickerGuard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// The plugin host: the engine with the component model and the linker of the `zygo:host` imports.
pub struct Host {
    engine: Engine,
    linker: Linker<PluginState>,
    log: Arc<dyn LogSink>,
    ticker: Option<Arc<TickerGuard>>,
    env: Option<Arc<HostEnv>>,
    check_rights: bool,
}

impl Host {
    pub fn new(opts: HostOpts) -> anyhow::Result<Host> {
        let mut config = Config::new();
        config.wasm_component_model(true);
        config.epoch_interruption(true);
        let engine = Engine::new(&config).map_err(|e| anyhow::anyhow!("plugin engine: {e:#}"))?;
        let mut linker = Linker::new(&engine);
        imports::define(&mut linker).map_err(|e| anyhow::anyhow!("plugin host imports: {e:#}"))?;
        let ticker = match opts.epoch {
            Epoch::Manual => None,
            Epoch::Ticker => {
                let stop = Arc::new(AtomicBool::new(false));
                let (thread_stop, thread_engine) = (stop.clone(), engine.clone());
                std::thread::Builder::new().name("zygo-plugin-epoch".into()).spawn(move || {
                    while !thread_stop.load(Ordering::SeqCst) {
                        std::thread::sleep(TICK);
                        thread_engine.increment_epoch();
                    }
                })?;
                Some(Arc::new(TickerGuard(stop)))
            }
        };
        Ok(Host { engine, linker, log: opts.log, ticker, env: None, check_rights: true })
    }

    /// The host with the environment of the session's plugins: their config, roots, result store, session facts and
    /// git builder (PH§6.4, PH§6.6). Without it the imports that need it answer as empty or not available.
    pub fn with_env(mut self, env: HostEnv) -> Host {
        self.env = Some(Arc::new(env));
        self
    }

    /// The host that skips the check of a component against its manifest at load (PH§6.7), so a test can drive the
    /// guard of each host function with a component that imports more than its manifest grants. Not for the launcher.
    #[doc(hidden)]
    pub fn without_rights_check(mut self) -> Host {
        self.check_rights = false;
        self
    }

    /// The engine: the precompiled cache compiles with it (PH-2).
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// The sink of the host's log lines.
    pub(crate) fn log(&self) -> &Arc<dyn LogSink> {
        &self.log
    }

    /// A handle that advances the epoch by hand.
    pub fn epoch(&self) -> EpochHandle {
        EpochHandle(self.engine.clone())
    }

    /// Load a plugin set. A plugin that lists no supported interface major, that is not a component, that imports
    /// outside `zygo:host` or that does not export a point it declares is refused; so is a second contribution of
    /// one name. Each refusal is one line of `LoadedSet.lines`.
    pub fn load_set(&self, plugins: Vec<PluginSource>, faults: Box<dyn FaultSink>) -> LoadedSet {
        self.load_set_with(plugins, faults, &|src| Component::new(&self.engine, &src.wasm).map_err(|e| anyhow::anyhow!("{e}")))
    }

    /// The component of `src`, compiled with this host's engine. A caller that loads one set many times compiles
    /// once and keeps the result (a [`Compiled`] clone is one reference count): see [`Host::load_set_compiled`].
    pub fn compile(&self, src: &PluginSource) -> anyhow::Result<Compiled> {
        Component::new(&self.engine, &src.wasm).map(Compiled).map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// [`Host::load_set`] with the component of each plugin from `compiled`, which the caller got from
    /// [`Host::compile`] of this host (a component of another engine does not instantiate).
    pub fn load_set_compiled(
        &self,
        plugins: Vec<PluginSource>,
        faults: Box<dyn FaultSink>,
        compiled: &dyn Fn(&PluginSource) -> anyhow::Result<Compiled>,
    ) -> LoadedSet {
        self.load_set_with(plugins, faults, &|src| compiled(src).map(|c| c.0))
    }

    /// [`Host::load_set`] with the component of each plugin from `compile`: the precompiled cache gives a component
    /// from its file (PH-2).
    pub(crate) fn load_set_with(
        &self,
        mut plugins: Vec<PluginSource>,
        faults: Box<dyn FaultSink>,
        compile: &dyn Fn(&PluginSource) -> anyhow::Result<Component>,
    ) -> LoadedSet {
        plugins.sort_by_key(|p| plugin_rank(&p.manifest.name));
        let mut lines = Vec::new();
        let mut loaded: Vec<Loaded> = Vec::new();
        for src in plugins {
            match self.load(&src, &loaded, compile) {
                Ok(l) => loaded.push(l),
                Err(line) => lines.push(line),
            }
        }

        let custom_filters = custom_shaping_filters(self.env.as_deref());
        let mut given: HashMap<(Point, &str), &str> = HashMap::new();
        let mut entries = Vec::new();
        for (plugin, l) in loaded.iter().enumerate() {
            for point in Point::ALL {
                for (index, name) in l.manifest.contributes.names(*point).iter().enumerate() {
                    if let Some(owner) = (*point == Point::Hook).then(|| crate::first_party::hook_owner(name)).flatten() {
                        if !(l.first_party && l.manifest.name == owner) {
                            lines.push(format!(
                                "plugin {}: hook {name} is only for the first-party plugin {owner}; refused",
                                zygo_core::esc(&l.label)
                            ));
                            continue;
                        }
                    }
                    if let Some(first) = given.get(&(*point, name.as_str())) {
                        lines.push(format!(
                            "plugin {}: {} {name} is already given by plugin {}; refused",
                            zygo_core::esc(&l.label),
                            point.as_str(),
                            zygo_core::esc(first)
                        ));
                        continue;
                    }
                    given.insert((*point, name.as_str()), l.label.as_str());
                    entries.push(Entry { point: *point, plugin, index, name: name.clone() });
                }
                if *point == Point::Filter && l.manifest.name == zygo_config::filters_file::SHAPING_PLUGIN && l.exports.contains_key(&Point::Filter) {
                    let base = l.manifest.contributes.names(Point::Filter).len();
                    for (offset, name) in custom_filters.iter().enumerate() {
                        if given.contains_key(&(Point::Filter, name.as_str())) {
                            continue;
                        }
                        given.insert((Point::Filter, name.as_str()), l.label.as_str());
                        entries.push(Entry { point: Point::Filter, plugin, index: base + offset, name: name.clone() });
                    }
                }
            }
        }

        LoadedSet {
            lines,
            engine: self.engine.clone(),
            log: self.log.clone(),
            env: self.env.clone(),
            faults,
            plugins: loaded,
            entries,
            _ticker: self.ticker.clone(),
        }
    }

    fn load(&self, src: &PluginSource, loaded: &[Loaded], compile: &dyn Fn(&PluginSource) -> anyhow::Result<Component>) -> Result<Loaded, String> {
        let label = src.label();
        let m = &src.manifest;
        if !m.interface.iter().any(|major| HOST_INTERFACE.contains(major)) {
            return Err(format!("plugin {label}: needs host interface {}, zygo has {}; plugin off", majors(&m.interface), majors(HOST_INTERFACE)));
        }
        if let Some(refused) = m.refusals().first() {
            return Err(format!("plugin {label}: {refused}; plugin off"));
        }
        let first_party = crate::first_party::is_first_party(&src.marketplace, &m.name, &src.digest);
        if m.work_units && !(first_party && m.name == crate::first_party::WORK_UNITS) {
            return Err(format!(
                "plugin {label}: right work_units is only for {}:{}; plugin off",
                crate::first_party::MARKETPLACE,
                crate::first_party::WORK_UNITS
            ));
        }
        if let Some(other) = loaded.iter().find(|l| l.manifest.name == m.name) {
            return Err(format!("plugin {label}: plugin {} has the same name; plugin off", other.label));
        }
        let component = compile(src).map_err(|e| format!("plugin {label}: not a valid component: {e}; plugin off"))?;
        let ty = component.component_type();
        if let Some((name, _)) = ty.imports(&self.engine).find(|(name, _)| !imports::is_allowed_import(name)) {
            return Err(format!("plugin {label}: imports {name}, {}; plugin off", imports::refusal(name)));
        }
        let mut exports = HashMap::new();
        for point in Point::ALL {
            if m.contributes.names(*point).is_empty() {
                continue;
            }
            let prefix = format!("zygo:host/{}@", point.interface());
            let found = ty.exports(&self.engine).map(|(name, _)| name).find(|name| name.strip_prefix(prefix.as_str()).is_some_and(supported_major));
            match found {
                Some(name) => exports.insert(*point, name.to_string()),
                None => {
                    return Err(format!(
                        "plugin {label}: declares {} contributions and does not export zygo:host/{}; plugin off",
                        point.as_str(),
                        point.interface()
                    ));
                }
            };
        }
        // PH§6.7: the check of the component against its manifest, from the names already read for the checks above; a
        // cache edited after the approval step gives no undeclared import.
        let inspected = crate::inspect::Inspected {
            exports: ty.exports(&self.engine).map(|(name, _)| name.to_string()).collect(),
            imports: ty.imports(&self.engine).map(|(name, _)| name.to_string()).collect(),
        };
        if let Some(error) = self.check_rights.then(|| crate::rights::check(m, &inspected)).as_ref().and_then(|e| e.first()) {
            return Err(format!("plugin {}: {}; plugin off", zygo_core::esc(&label), zygo_core::esc(error)));
        }
        let pre = self.linker.instantiate_pre(&component).map_err(|e| format!("plugin {label}: does not link: {e}; plugin off"))?;
        let cap = if m.concurrent && !m.contributes.names(Point::ProxyStage).is_empty() { POOL_MAX } else { 1 };
        Ok(Loaded {
            label,
            manifest: Arc::new(m.clone()),
            first_party,
            pre,
            exports,
            pool: Arc::new(Pool::new(cap)),
            gate: Arc::new(Mutex::new(())),
            off: None,
        })
    }
}

/// Whether the major of a WIT package version (`<major>.<minor>.<patch>`) is in [`HOST_INTERFACE`].
pub(crate) fn supported_major(version: &str) -> bool {
    version.split('.').next().and_then(|major| major.parse::<u32>().ok()).is_some_and(|major| HOST_INTERFACE.contains(&major))
}

/// `n` or `n or m`: the majors of a mismatch line.
fn majors(list: &[u32]) -> String {
    list.iter().map(u32::to_string).collect::<Vec<_>>().join(" or ")
}

/// The load order of plugins: the default set in its order, then the other plugins by name.
fn plugin_rank(name: &str) -> (usize, String) {
    match DEFAULT_SET.iter().position(|d| *d == name) {
        Some(i) => (i, String::new()),
        None => (DEFAULT_SET.len(), name.to_string()),
    }
}

/// The order list of `zygo_core::module::order` for a point, if it has one.
fn order_list(point: Point) -> Vec<&'static str> {
    match point {
        Point::Tool => order::TOOLS.to_vec(),
        Point::Verb => order::VERBS.to_vec(),
        Point::Sentence => order::SENTENCES.to_vec(),
        Point::Guard => order::GUARDS.to_vec(),
        Point::Doctor => order::DOCTOR.to_vec(),
        Point::Config => order::CONFIG.to_vec(),
        Point::Segment => order::LINE_1.iter().chain(order::LINE_2.iter()).flat_map(|g| g.iter().copied()).collect(),
        Point::ProxyStage | Point::Hook | Point::Filter | Point::Metric => Vec::new(),
    }
}

/// The number of epoch ticks of a deadline, rounded up.
fn ticks(deadline: Duration) -> u64 {
    deadline.as_nanos().div_ceil(TICK.as_nanos()) as u64
}

/// One loaded plugin.
struct Loaded {
    label: String,
    manifest: Arc<Manifest>,
    /// True for the first-party identity of the plugin (review R3, R4).
    first_party: bool,
    pre: InstancePre<PluginState>,
    /// The export name of each declared point's interface, for example `zygo:host/hook@1.0.0`.
    exports: HashMap<Point, String>,
    /// The instances; made at a call that finds none free, below the cap, and dropped after a fault.
    pool: Arc<Pool>,
    /// The one-slot gate of the calls of a `concurrent` plugin at the points other than the proxy stage.
    gate: Arc<Mutex<()>>,
    /// The kind of the fault that turned the plugin off.
    off: Option<FaultKind>,
}

/// The sort key of a contribution: the tier (0 core-listed, 1 default set, 2 other), the list or default-set index,
/// the plugin name and the manifest index.
type OrderKey = (u8, usize, String, usize);

/// One accepted contribution: its point, the index of its plugin, its index in the manifest list and its name.
struct Entry {
    point: Point,
    plugin: usize,
    index: usize,
    name: String,
}

/// A compiled plugin component. A clone shares the compiled code.
#[derive(Clone)]
pub struct Compiled(Component);

/// A loaded plugin set: its contributions and their calls.
pub struct LoadedSet {
    /// One line for each plugin or contribution refused at load.
    pub lines: Vec<String>,
    engine: Engine,
    log: Arc<dyn LogSink>,
    env: Option<Arc<HostEnv>>,
    faults: Box<dyn FaultSink>,
    plugins: Vec<Loaded>,
    entries: Vec<Entry>,
    _ticker: Option<Arc<TickerGuard>>,
}

impl LoadedSet {
    /// The contributions to a point, in the order of PH§6.3: the names that the order list of the point holds, in
    /// its order; then the default set in the order of PH§6.1; then the other plugins by name. Inside one plugin the
    /// manifest order holds.
    pub fn contributions(&self, point: Point) -> Vec<Contribution> {
        let list = order_list(point);
        let mut keyed: Vec<(OrderKey, &Entry)> = self
            .entries
            .iter()
            .filter(|e| e.point == point)
            .map(|e| {
                let plugin = &self.plugins[e.plugin].manifest.name;
                let key = match (list.iter().position(|n| *n == e.name), DEFAULT_SET.iter().position(|d| d == plugin)) {
                    (Some(i), _) => (0, i, String::new(), 0),
                    (None, Some(d)) => (1, d, String::new(), e.index),
                    (None, None) => (2, 0, plugin.clone(), e.index),
                };
                (key, e)
            })
            .collect();
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        keyed.into_iter().map(|(_, e)| Contribution { plugin: self.plugins[e.plugin].manifest.name.clone(), point, name: e.name.clone() }).collect()
    }

    /// The manifest of the plugin of `c` marks it `ungated` (D56): its `toggle` does not gate it.
    pub fn is_ungated(&self, c: &Contribution) -> bool {
        self.plugins.iter().any(|p| p.manifest.name == c.plugin && p.manifest.is_ungated(c.point, &c.name))
    }

    /// Whether the faults turned `plugin` off.
    pub fn is_off(&self, plugin: &str) -> bool {
        self.plugins.iter().any(|p| p.manifest.name == plugin && p.off.is_some())
    }

    /// Whether the loaded plugin named `plugin` is its first-party identity ([`crate::first_party::is_first_party`]):
    /// the core routes a call that it makes to a first-party plugin by name only when this is true (D64), so a plugin
    /// of that name from another source never gets it. False when no plugin of that name is loaded.
    pub fn is_first_party(&self, plugin: &str) -> bool {
        self.plugins.iter().any(|p| p.manifest.name == plugin && p.first_party)
    }

    /// The hook contributions `name` of the first-party plugin `plugin` (D64), and one line for each hook `name` of
    /// another plugin, which is dropped: the core routes the hook `work` to `zygo-work` only.
    pub fn first_party_hooks(&self, plugin: &str, name: &str) -> (Vec<Contribution>, Vec<String>) {
        let (mut kept, mut lines) = (Vec::new(), Vec::new());
        for c in self.contributions(Point::Hook).into_iter().filter(|c| c.name == name) {
            if c.plugin == plugin && self.is_first_party(plugin) {
                kept.push(c);
            } else if let Some(l) = self.plugins.iter().find(|l| l.manifest.name == c.plugin) {
                lines.push(format!("plugin {}: hook {name} is only for the first-party plugin {plugin}; dropped", zygo_core::esc(&l.label)));
            }
        }
        (kept, lines)
    }

    /// Call a contribution within the deadline of its point and the memory limit. A trap, a deadline miss or the
    /// memory limit gives `Absent` with one log line and one fault in the sink; the third fault of the session turns
    /// the plugin off, and a plugin that is off is not called. A deadline miss at a 50 ms point (stage, guard, segment,
    /// filter) gives `Absent` and the log line, but is not a fault in the sink and never counts toward off (D13).
    pub fn call(&mut self, c: &Contribution, call: Call) -> Outcome {
        self.call_as(c, call, Form::Normal)
    }

    /// [`LoadedSet::call`] in the form `form` (D42, D43): a verb call in CLI mode has no time limit and zygo's stdio;
    /// a slash verb call has the time `left` of the hook bound.
    pub fn call_as(&mut self, c: &Contribution, call: Call, form: Form) -> Outcome {
        match self.begin(c, &call, form) {
            Ok(ticket) => {
                let result = ticket.run(call);
                self.finish(c, result)
            }
            Err(outcome) => outcome,
        }
    }

    /// The first step of a call: the checks of [`LoadedSet::call_as`] (the plugin is loaded, the call is of the point,
    /// the plugin is not off). It never waits. `Err` is the outcome of a call that does not run. The caller runs the
    /// ticket with [`Ticket::run`], which needs no lock on the set, then gives the result to [`LoadedSet::finish`].
    pub fn begin(&mut self, c: &Contribution, call: &Call, form: Form) -> Result<Ticket, Outcome> {
        let Some(idx) = self.plugins.iter().position(|p| p.manifest.name == c.plugin) else {
            self.log.line(&format!("plugin {}: not loaded; {} {} absent", c.plugin, c.point.as_str(), c.name));
            return Err(Outcome::Absent(FaultKind::Trap));
        };
        let p = &self.plugins[idx];
        if call.point() != c.point {
            self.log.line(&format!("plugin {}: {} {}: a {} call; contribution absent", p.label, c.point.as_str(), c.name, call.point().as_str()));
            return Err(Outcome::Absent(FaultKind::Trap));
        }
        if let Some(kind) = p.off {
            return Err(Outcome::Absent(kind));
        }
        let gated = p.manifest.concurrent && c.point != Point::ProxyStage;
        Ok(Ticket {
            pool: p.pool.clone(),
            gate: gated.then(|| p.gate.clone()),
            pre: p.pre.clone(),
            engine: self.engine.clone(),
            log: self.log.clone(),
            env: self.env.clone(),
            manifest: p.manifest.clone(),
            first_party: p.first_party,
            label: p.label.clone(),
            export: p.exports[&c.point].clone(),
            name: c.name.clone(),
            point: c.point,
            form,
            limit: call_limit(&p.manifest, c, form),
        })
    }

    /// The last step of a call: the log line, the D13 rule, the fault record and the off state, for the result of
    /// [`Ticket::run`]. The instance of a fault is already dropped by the ticket.
    pub fn finish(&mut self, c: &Contribution, result: Result<Reply, FaultKind>) -> Outcome {
        let kind = match result {
            Ok(reply) => return Outcome::Contributed(reply),
            Err(kind) => kind,
        };
        let Some(p) = self.plugins.iter_mut().find(|p| p.manifest.name == c.plugin) else { return Outcome::Absent(kind) };
        self.log.line(&format!("plugin {}: {} {}: {}; contribution absent", p.label, c.point.as_str(), c.name, kind.as_str()));
        // D13: a deadline miss at a 50 ms point is load, not a defect of the plugin: it is not counted.
        if kind == FaultKind::Deadline && c.point.is_hot() {
            return Outcome::Absent(kind);
        }
        if self.faults.record(&p.manifest.name, c.point, kind) >= OFF_AFTER {
            p.off = Some(kind);
            self.log.line(&format!("plugin {} off: faults", p.label));
        }
        Outcome::Absent(kind)
    }

    /// The most instances of `plugin` in use at one time in this set.
    #[cfg(any(test, feature = "test-support"))]
    pub fn pool_high_water(&self, plugin: &str) -> usize {
        self.plugins.iter().find(|p| p.manifest.name == plugin).map_or(0, |p| p.pool.lock().high)
    }
}

/// The instances of one plugin (PH§6.2). `cap` is [`POOL_MAX`] for a `concurrent` plugin, else 1.
struct Pool {
    cap: usize,
    state: Mutex<PoolState>,
    freed: Condvar,
}

struct PoolState {
    free: Vec<(Store<PluginState>, Instance)>,
    /// The instances that exist or are being made: free, in use, or on their way.
    live: usize,
    used: usize,
    high: usize,
}

/// What a call got from the pool.
enum Slot {
    Free(Store<PluginState>, Instance),
    /// A slot below the cap: the caller makes the instance.
    New,
}

impl Pool {
    fn new(cap: usize) -> Pool {
        Pool { cap, state: Mutex::new(PoolState { free: Vec::new(), live: 0, used: 0, high: 0 }), freed: Condvar::new() }
    }

    /// A poisoned lock still holds a usable count: the lease that panicked frees its slot in its `Drop`.
    fn lock(&self) -> MutexGuard<'_, PoolState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A free instance, else a slot to make one below the cap, else wait for a lease to end.
    fn take(self: &Arc<Self>) -> (Lease, Slot) {
        let mut st = self.lock();
        loop {
            let slot = if let Some((store, instance)) = st.free.pop() {
                Slot::Free(store, instance)
            } else if st.live < self.cap {
                st.live += 1;
                Slot::New
            } else {
                st = self.freed.wait(st).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            st.used += 1;
            st.high = st.high.max(st.used);
            return (Lease { pool: self.clone(), instance: None, keep: false }, slot);
        }
    }
}

/// The slot of one call. On a call that succeeded (`keep`) the instance goes back to the pool; on a fault or a panic
/// it is dropped and its slot frees.
struct Lease {
    pool: Arc<Pool>,
    instance: Option<(Store<PluginState>, Instance)>,
    keep: bool,
}

impl Drop for Lease {
    fn drop(&mut self) {
        let instance = self.instance.take();
        let mut st = self.pool.lock();
        st.used -= 1;
        match instance {
            Some(i) if self.keep => st.free.push(i),
            _ => st.live -= 1,
        }
        drop(st);
        self.pool.freed.notify_one();
    }
}

/// One call that [`LoadedSet::begin`] cleared: it holds all that [`Ticket::run`] needs, so it runs with no lock on the
/// set.
pub struct Ticket {
    pool: Arc<Pool>,
    /// The gate of a call of a `concurrent` plugin at a point other than the proxy stage: one such call at a time.
    gate: Option<Arc<Mutex<()>>>,
    pre: InstancePre<PluginState>,
    engine: Engine,
    log: Arc<dyn LogSink>,
    env: Option<Arc<HostEnv>>,
    manifest: Arc<Manifest>,
    first_party: bool,
    label: String,
    export: String,
    name: String,
    point: Point,
    form: Form,
    limit: Option<Duration>,
}

impl Ticket {
    /// Take an instance (a free one, a new one below the cap, or wait for one), then call the function of `call` under
    /// the call's time limit. The wait and the making of an instance do not use the time of the call.
    pub fn run(self, call: Call) -> Result<Reply, FaultKind> {
        // A poisoned gate still gates: the guard holds no data.
        let _gate = self.gate.as_ref().map(|g| g.lock().unwrap_or_else(|e| e.into_inner()));
        let (mut lease, slot) = self.pool.take();
        let (mut store, instance) = match slot {
            Slot::Free(store, instance) => (store, instance),
            Slot::New => self.make()?,
        };
        // The call's one end (D43): the host calls that wait or run a program stop at it. The call's time starts here.
        let deadline = self.limit.map_or(u64::MAX / 2, ticks);
        store.set_epoch_deadline(deadline);
        store.data_mut().end = self.limit.and_then(|l| Instant::now().checked_add(l));
        store.data_mut().cli = self.form == Form::Cli && self.point == Point::Verb;
        if let Call::Verb { args, .. } = &call {
            store.data_mut().args = args.clone();
        }
        let func = instance
            .get_export_index(&mut store, None, &self.export)
            .and_then(|i| instance.get_export_index(&mut store, Some(&i), call.function()))
            .ok_or(FaultKind::Trap);
        let r = match func {
            Ok(func) => run(&mut store, &instance, &func, self.name, call).map_err(|e| classify(&store, &e)),
            Err(kind) => Err(kind),
        };
        store.data_mut().end_call();
        if r.is_ok() {
            lease.keep = true;
        }
        // On a fault the pair is dropped with the lease, and the slot frees.
        lease.instance = Some((store, instance));
        r
    }

    /// Make an instance. It has its own bound: its creation, with the start function, does not use the time of the call.
    fn make(&self) -> Result<(Store<PluginState>, Instance), FaultKind> {
        let grant = self.env.as_ref().map(|e| Grant::new(&self.manifest, self.first_party, e.clone()));
        let state = PluginState::new(self.label.clone(), self.log.clone(), MEMORY_LIMIT, grant, self.limit).map_err(|e| {
            self.log.line(&format!("plugin {}: {e}", self.label));
            FaultKind::Trap
        })?;
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        store.epoch_deadline_trap();
        store.set_epoch_deadline(ticks(INSTANCE_LIMIT));
        let instance = self.pre.instantiate(&mut store).map_err(|e| classify(&store, &e))?;
        Ok((store, instance))
    }
}

/// The form of a call (D42, D43).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// The limit of the point, raised by the manifest's `[limits]` up to the point's cap.
    Normal,
    /// A verb call from `zygo <verb>`: CLI mode, no time limit.
    Cli,
    /// A verb call of the slash form: the time left of the hook bound, less the reply reserve.
    Slash { left: Duration },
}

/// The time limit of a call of `c` (D43): `None` is no limit. A verb in CLI mode has none and a slash verb the time
/// given; any other call has the manifest's `[limits]` value for `<point>.<name>`, at most the point's cap, else the
/// point's limit.
pub fn call_limit(m: &Manifest, c: &Contribution, form: Form) -> Option<Duration> {
    match (c.point, form) {
        (Point::Verb, Form::Cli) => return None,
        (Point::Verb, Form::Slash { left }) => return Some(left),
        _ => {}
    }
    let declared = m.limits.get(&format!("{}.{}", c.point.as_str(), c.name)).map(|ms| Duration::from_millis(*ms));
    match (declared, c.point.limit_cap()) {
        (Some(d), Some(cap)) => Some(d.min(cap)),
        _ => Some(c.point.deadline()),
    }
}

/// Call one typed function and lift its reply.
fn run(store: &mut Store<PluginState>, instance: &Instance, func: &ComponentExportIndex, name: String, call: Call) -> wasmtime::Result<Reply> {
    macro_rules! typed {
        ($params:ty, $results:ty, $args:expr) => {{
            let f = instance.get_typed_func::<$params, $results>(&mut *store, func)?;
            f.call(&mut *store, $args)?
        }};
    }
    Ok(match call {
        Call::StageRequest { meta, body } => {
            let (r,) = typed!((String, RequestMeta, Vec<u8>), (StageResult,), (name, meta, body));
            Reply::Stage(r)
        }
        Call::StageResponse { meta, events } => {
            let (r,) = typed!((String, ResponseMeta, Vec<String>), (StageResult,), (name, meta, events));
            Reply::Stage(r)
        }
        Call::Hook { event, payload } => {
            let (r,) = typed!((String, String, String), (Option<String>,), (name, event, payload));
            Reply::Hook(r)
        }
        Call::Guard { call, level } => {
            let (r,) = typed!((String, ToolCall, Level), (Verdict,), (name, call, level));
            Reply::Guard(r)
        }
        Call::Segment { status, width } => {
            let (r,) = typed!((String, String, u32), (Option<SegmentText>,), (name, status, width));
            Reply::Segment(r)
        }
        Call::FilterMatches { command } => {
            let (r,) = typed!((String, String), (bool,), (name, command));
            Reply::Matches(r)
        }
        Call::FilterShape { command, output } => {
            let (r,) = typed!((String, String, String), (Option<String>,), (name, command, output));
            Reply::Shape(r)
        }
        Call::ToolList => {
            let (r,) = typed!((), (Vec<ToolDef>,), ());
            Reply::Tools(r)
        }
        Call::ToolCall { args } => {
            let (r,) = typed!((String, String), (ToolResult,), (name, args));
            Reply::ToolResult(r)
        }
        Call::Verb { args, tty } => {
            let (r,) = typed!((String, Vec<String>, bool), (VerbOutput,), (name, args, tty));
            Reply::Verb(r)
        }
        Call::Sentence { facts } => {
            let (r,) = typed!((String, String), (Option<String>,), (name, facts));
            Reply::Sentence(r)
        }
        Call::Doctor => {
            let (r,) = typed!((String,), (CheckResult,), (name,));
            Reply::Doctor(r)
        }
        Call::Config { config } => {
            let (r,) = typed!((String, String), (Vec<String>,), (name, config));
            Reply::ConfigErrors(r)
        }
        Call::Metric { rows } => {
            let (r,) = typed!((String, String), (Vec<Count>,), (name, rows));
            Reply::Metric(r)
        }
    })
}

/// The kind of a fault: `Memory` when the limiter stopped a growth, `Deadline` for an epoch interrupt, else `Trap`.
fn classify(store: &Store<PluginState>, e: &wasmtime::Error) -> FaultKind {
    if store.data().limits.hit {
        FaultKind::Memory
    } else if e.downcast_ref::<Trap>() == Some(&Trap::Interrupt) {
        FaultKind::Deadline
    } else {
        FaultKind::Trap
    }
}

/// Active custom filter names configured for `zygo-shaping` (`HostEnv::config`), validated against the
/// `filters.toml` schema. Built-in manifest filters stay in manifest order; `disabled = true` filters are skipped.
fn custom_shaping_filters(env: Option<&HostEnv>) -> Vec<String> {
    let Some(tbl) = env.and_then(|e| e.config.get(zygo_config::filters_file::SHAPING_PLUGIN)).and_then(toml::Value::as_table) else {
        return Vec::new();
    };
    if zygo_config::filters_file::validate_filters_table(zygo_config::filters_file::SHAPING_PLUGIN, tbl).is_err() {
        return Vec::new();
    }
    zygo_config::filters_file::filter_names(tbl).into_iter().filter_map(|(name, disabled)| (!disabled).then_some(name)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn pool_fifth_take_waits_until_a_lease_drops() {
        let pool = Arc::new(Pool::new(POOL_MAX));
        let mut leases: Vec<Lease> = (0..POOL_MAX).map(|_| pool.take().0).collect();
        assert_eq!(pool.lock().high, POOL_MAX);

        let (tx, rx) = mpsc::channel();
        let waiter = {
            let pool = pool.clone();
            std::thread::spawn(move || {
                let (lease, slot) = pool.take();
                tx.send(matches!(slot, Slot::New)).unwrap();
                drop(lease);
            })
        };
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err(), "the fifth take returned with four leases held");

        leases.pop();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(true), "the fifth take did not return after a lease dropped");
        waiter.join().unwrap();
        assert_eq!(pool.lock().high, POOL_MAX);
    }

    /// A `concurrent` plugin as the load makes it, with the rights check off (as `Host::without_rights_check`), with
    /// a proxy stage or with a tool only: the pool size of its `Loaded`.
    fn pool_cap_of_concurrent(with_stage: bool) -> usize {
        let stages = if with_stage { "stages = [\"s\"]\n" } else { "" };
        let text = format!(
            "name = \"alpha\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\nconcurrent = true\n\n[contributes]\n{stages}tools = [\"t\"]\n"
        );
        let tool_only =
            "(module (memory (export \"memory\") 1) (func (export \"cabi_realloc\") (param i32 i32 i32 i32) (result i32) i32.const 4096) \
             (func (export \"zygo:host/tool@1.0.0#list\") (result i32) i32.const 1024) \
             (func (export \"zygo:host/tool@1.0.0#call\") (param i32 i32 i32 i32) (result i32) i32.const 1024))";
        let wat = if with_stage { include_str!("../tests/fixtures/spin_tool.wat") } else { tool_only };
        let src = PluginSource {
            marketplace: "zygo".to_string(),
            manifest: toml::from_str(&text).expect("manifest"),
            wasm: crate::testing::component(wat),
            digest: "digest-alpha".to_string(),
        };
        let host = Host::new(HostOpts { log: Arc::new(crate::MemoryLog::default()), epoch: Epoch::Manual }).expect("host").without_rights_check();
        let set = host.load_set(vec![src], Box::new(Arc::new(crate::MemoryFaults::default())));
        assert_eq!(set.lines, Vec::<String>::new());
        set.plugins[0].pool.cap
    }

    #[test] // D4, D18: with no rights check, a `concurrent` plugin with no stage still has one instance
    fn a_concurrent_plugin_without_a_stage_loads_with_a_pool_of_one_when_the_rights_check_is_off() {
        assert_eq!(pool_cap_of_concurrent(false), 1);
        assert_eq!(pool_cap_of_concurrent(true), POOL_MAX);
    }

    #[test]
    fn custom_shaping_filters_in_host_env_are_contributed_and_disabled_ones_skipped() {
        use crate::SessionFacts;
        use std::collections::BTreeMap;
        use std::path::Path;

        let t = tempfile::tempdir().unwrap();
        let text = "name = \"zygo-shaping\"\nversion = \"1.0.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n\n[contributes]\nfilters = [\"cargo-test\", \"cargo-build\"]\n";
        let wat = r#"(module
            (memory (export "memory") 1)
            (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) i32.const 4096)
            (func (export "zygo:host/filter@1.0.0#matches") (param i32 i32 i32 i32) (result i32) i32.const 0)
            (func (export "zygo:host/filter@1.0.0#shape") (param i32 i32 i32 i32 i32 i32) (result i32) i32.const 1024)
        )"#;
        let src = PluginSource {
            marketplace: "zygo-default-set".to_string(),
            manifest: toml::from_str(text).expect("manifest"),
            wasm: crate::testing::component(wat),
            digest: "digest-shaping".to_string(),
        };
        let cfg: toml::Table = toml::from_str(
            r#"
[zygo-shaping]
schema_version = 1

[zygo-shaping.filters.cargo-build]
commands = [{ program = "cargo" }]
confirm_summary = ["^Finished"]
hide_lines = ["^Compiling"]
note_label = "crates"

[zygo-shaping.filters.my-custom]
commands = [{ program = "mytool" }]
confirm_summary = ["^Done\\."]
hide_lines = ["^info: "]
note_label = "my custom"

[zygo-shaping.filters.my-disabled]
disabled = true
"#,
        )
        .unwrap();
        let mut env = HostEnv {
            data_dir: t.path().join("data"),
            session_dir: t.path().join("session"),
            repo: None,
            workspace: None,
            workspace_cache: None,
            config: cfg,
            session: SessionFacts { id: "S1".into(), ..Default::default() },
            results_dir: t.path().join("results"),
            git: Arc::new(|d: &Path| {
                let mut c = std::process::Command::new("git");
                c.current_dir(d);
                c
            }),
            exec_path: None,
            moved: BTreeMap::new(),
            clock: HostEnv::system_clock(),
            core_config: None,
            secret_policy: Default::default(),
            cli: false,
            exec_seam: None,
            zygo_program: None,
            sessions_dir: None,
            approvals_file: None,
            proxy_status: None,
            session_files: Vec::new(),
            repository_loadout: None,
            user_sets: None,
            team_limit: None,
            usage_db: None,
            work_facts: None,
            text_secret: None,
            idle: None,
        };
        let host = Host::new(HostOpts { log: Arc::new(crate::MemoryLog::default()), epoch: Epoch::Manual }).expect("host").with_env(env.clone());
        let set = host.load_set(vec![src.clone()], Box::new(Arc::new(crate::MemoryFaults::default())));
        let names: Vec<String> = set.contributions(Point::Filter).into_iter().map(|c| c.name).collect();
        assert_eq!(names, vec!["cargo-test", "cargo-build", "my-custom"]);

        // Invalid filter config (e.g. shadowing placed filter) does not panic or drop built-in filters.
        env.config = toml::from_str("[zygo-shaping]\nschema_version = 1\n[zygo-shaping.filters.cargo-test]\ndisabled = true\n").unwrap();
        let host_bad = Host::new(HostOpts { log: Arc::new(crate::MemoryLog::default()), epoch: Epoch::Manual }).expect("host").with_env(env);
        let set_bad = host_bad.load_set(vec![src], Box::new(Arc::new(crate::MemoryFaults::default())));
        let names_bad: Vec<String> = set_bad.contributions(Point::Filter).into_iter().map(|c| c.name).collect();
        assert_eq!(names_bad, vec!["cargo-test", "cargo-build"]);
    }
}
