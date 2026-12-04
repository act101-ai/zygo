//! The host functions of the imports of PH§6.4 and PH§6.6, and WASI preview 2 with the file roots as the only
//! preopened folders. `log` and `clock` need nothing; the other imports need the plugin's grant (its environment,
//! rights and roots, [`HostEnv`]). With no environment set on the host they answer as empty or not available, and
//! WASI has no folder.

mod env;
mod process;
mod roots;

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use wasmtime::component::ResourceTable;
use wasmtime::component::{ComponentType, Lift, Linker, Lower};
use wasmtime::{ResourceLimiter, StoreContextMut};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

pub(crate) use env::Grant;
pub use env::{GitBuilder, HostEnv, SessionFacts};

use crate::faults::LogSink;

/// The interfaces of `zygo:host` that a plugin may import.
pub(crate) const IMPORTS: &[&str] = &["log", "config", "state", "results", "session", "clock", "process", "exec", "git"];

/// The data of the store of one plugin instance.
pub(crate) struct PluginState {
    /// `<marketplace>:<name>`.
    pub label: String,
    pub log: Arc<dyn LogSink>,
    pub start: Instant,
    pub limits: Limits,
    /// What the plugin may reach; `None` when the host has no environment.
    pub grant: Option<Grant>,
    /// The deadline of the current call: a program that `exec` or `git` runs is stopped at it.
    pub deadline: Duration,
    /// The WASI context: the preopened roots, no network, no environment, no arguments, no stdio.
    pub wasi: WasiCtx,
    pub table: ResourceTable,
}

impl PluginState {
    /// The store data of a new instance. An error names a root that could not be opened.
    pub fn new(label: String, log: Arc<dyn LogSink>, memory: usize, grant: Option<Grant>, deadline: Duration) -> Result<PluginState, String> {
        let wasi = roots::wasi_ctx(grant.as_ref())?;
        Ok(PluginState {
            label,
            log,
            start: Instant::now(),
            limits: Limits { memory, hit: false },
            grant,
            deadline,
            wasi,
            table: ResourceTable::new(),
        })
    }
}

impl WasiView for PluginState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

/// The memory limit of one instance (D13). `hit` records that the limit stopped a growth, so a fault is `Memory`.
pub(crate) struct Limits {
    pub memory: usize,
    pub hit: bool,
}

/// The most table elements an instance may have.
const TABLE_LIMIT: usize = 100_000;

impl ResourceLimiter for Limits {
    fn memory_growing(&mut self, _current: usize, desired: usize, _maximum: Option<usize>) -> wasmtime::Result<bool> {
        if desired > self.memory {
            self.hit = true;
            wasmtime::bail!("plugin memory past the limit of {} bytes", self.memory);
        }
        Ok(true)
    }

    fn table_growing(&mut self, _current: usize, desired: usize, _maximum: Option<usize>) -> wasmtime::Result<bool> {
        Ok(desired <= TABLE_LIMIT)
    }
}

/// `process.output`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct ProcessOutput {
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

fn name(interface: &str) -> String {
    format!("zygo:host/{interface}@1.0.0")
}

type Cx<'a> = StoreContextMut<'a, PluginState>;

/// Define every import of `zygo:host`, and WASI preview 2, in the linker. The WASI sockets are linked but deny
/// every use, and a component that imports them is refused at load ([`is_allowed_import`]).
pub(crate) fn define(linker: &mut Linker<PluginState>) -> wasmtime::Result<()> {
    wasmtime_wasi::p2::add_to_linker_sync(linker)?;

    let mut log = linker.instance(&name("log"))?;
    log.func_wrap("write", |cx: Cx<'_>, (line,): (String,)| {
        let s = cx.data();
        s.log.line(&format!("plugin {} log: {line}", s.label));
        Ok(())
    })?;

    let mut config = linker.instance(&name("config"))?;
    config.func_wrap("table", |cx: Cx<'_>, (): ()| Ok((cx.data().grant.as_ref().map(Grant::config_text).unwrap_or_default(),)))?;

    let mut state = linker.instance(&name("state"))?;
    state.func_wrap("get", |cx: Cx<'_>, (key,): (String,)| {
        let got = granted(&cx).and_then(|g| roots::read(g, &roots::state_path(&key)?));
        Ok((got.ok(),))
    })?;
    state.func_wrap("set", |cx: Cx<'_>, (key, value): (String, Vec<u8>)| {
        Ok((granted(&cx).and_then(|g| roots::write(g, &roots::state_path(&key)?, &value)),))
    })?;
    state.func_wrap("remove", |cx: Cx<'_>, (key,): (String,)| Ok((granted(&cx).and_then(|g| roots::remove(g, &roots::state_path(&key)?)),)))?;

    let mut results = linker.instance(&name("results"))?;
    results.func_wrap("save", |cx: Cx<'_>, (command, output): (String, String)| {
        let saved = granted(&cx).and_then(|g| {
            zygo_results::Store::put(&g.env.results_dir, &command, Some(&g.env.session.id), output.as_bytes())
                .map(|s| s.id)
                .map_err(|e| format!("results: {e:#}"))
        });
        Ok((saved,))
    })?;
    results.func_wrap("read", |cx: Cx<'_>, (id,): (String,)| {
        let got = granted(&cx).ok().and_then(|g| zygo_results::Store::get(&g.env.results_dir, &id).ok()).map(|s| s.text());
        Ok((got,))
    })?;

    let mut session = linker.instance(&name("session"))?;
    session.func_wrap("get", |cx: Cx<'_>, (): ()| Ok((cx.data().grant.as_ref().map(|g| g.env.session.clone()).unwrap_or_default(),)))?;

    let mut clock = linker.instance(&name("clock"))?;
    clock.func_wrap("wall-ms", |_: Cx<'_>, (): ()| {
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        Ok((ms,))
    })?;
    clock.func_wrap("monotonic-ns", |cx: Cx<'_>, (): ()| Ok((cx.data().start.elapsed().as_nanos() as u64,)))?;

    linker.instance(&name("process"))?;

    let mut exec = linker.instance(&name("exec"))?;
    exec.func_wrap("run", |cx: Cx<'_>, (program, args, stdin): (String, Vec<String>, Vec<u8>)| {
        let deadline = cx.data().deadline;
        Ok((granted(&cx).and_then(|g| process::exec(g, &program, &args, stdin, deadline)),))
    })?;

    let mut git = linker.instance(&name("git"))?;
    git.func_wrap("run", |cx: Cx<'_>, (dir, args): (String, Vec<String>)| {
        let deadline = cx.data().deadline;
        Ok((granted(&cx).and_then(|g| process::git(g, &dir, &args, deadline)),))
    })?;
    Ok(())
}

/// The grant of the plugin of a call, or the error of a host with no environment.
fn granted<'a>(cx: &'a Cx<'_>) -> Result<&'a Grant, String> {
    cx.data().grant.as_ref().ok_or_else(|| "the plugin environment is not set".to_string())
}

/// Whether an import name is an interface of `zygo:host` at a supported major:
/// `zygo:host/<interface>@<major>.<minor>.<patch>`.
pub(crate) fn is_host_import(import: &str) -> bool {
    let Some(rest) = import.strip_prefix("zygo:host/") else { return false };
    let Some((interface, version)) = rest.split_once('@') else { return false };
    IMPORTS.contains(&interface) && crate::host::supported_major(version)
}

/// The WASI packages that give a network: a component that imports them is refused (PH§6.2).
pub(crate) const NETWORK: &[&str] = &["wasi:sockets/", "wasi:http/"];

/// Whether an import name is a WASI interface other than the network.
pub(crate) fn is_wasi_import(import: &str) -> bool {
    import.starts_with("wasi:") && !NETWORK.iter().any(|n| import.starts_with(n))
}

/// Whether a plugin may import an interface: `zygo:host` at a supported major, or WASI other than the network.
pub(crate) fn is_allowed_import(import: &str) -> bool {
    is_host_import(import) || is_wasi_import(import)
}

/// Why an import that [`is_allowed_import`] refuses is refused.
pub(crate) fn refusal(import: &str) -> &'static str {
    if NETWORK.iter().any(|n| import.starts_with(n)) {
        "a WASI network interface: plugins get no network"
    } else {
        "outside zygo:host"
    }
}
